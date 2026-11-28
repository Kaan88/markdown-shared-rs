//! The installation's update lock, held only while touching its files. Both locking
//! routes use the same claim name. Only Linux process identities can prove that a
//! fallback owner on this machine is gone; a different machine's claim stays manual.

use super::{owned, swap::denotes};
use std::fs::{self, DirBuilder, File, Metadata, OpenOptions};
use std::io::{self, Error, ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

/// The claim drops before the advisory lock, when there is one.
pub(crate) struct UpdateLock {
    _claim: Claim,
    _file: File,
}

impl UpdateLock {
    #[cfg(test)]
    pub(crate) fn file_mut(&mut self) -> &mut File {
        &mut self._file
    }
}

enum Claim {
    Advisory(PathBuf),
    Exclusive(Published),
}

impl Drop for Claim {
    fn drop(&mut self) {
        match self {
            Self::Advisory(path) => _ = fs::remove_dir(path),
            Self::Exclusive(claim) => claim.unlink(),
        }
    }
}

/// Locks the verified installation. The advisory lock file is permanent and writable
/// (NFS can require write access for an exclusive lock). A filesystem without flock
/// uses an atomically published owner record instead of the advisory claim directory.
pub(crate) fn lock_update(image: &Path) -> io::Result<UpdateLock> {
    lock_update_with(image, |file| file.try_lock().map_err(Error::from))
}

fn lock_update_with(
    image: &Path,
    try_lock: impl FnOnce(&File) -> io::Result<()>,
) -> io::Result<UpdateLock> {
    let lock_path = sibling(image, ".lck");
    let claim_path = sibling(image, ".lku");
    let lock = open_advisory(&lock_path).map_err(|e| named(&lock_path, e))?;
    let claim = match try_lock(&lock) {
        Ok(()) => claim_under_flock(&claim_path),
        Err(e)
            if matches!(
                e.raw_os_error(),
                Some(libc::ENOLCK | libc::EOPNOTSUPP | libc::ENOSYS)
            ) =>
        {
            claim_without_flock(&claim_path)
        }
        Err(e) => return Err(named(&lock_path, e)),
    }
    .map_err(|e| named(&claim_path, e))?;
    Ok(UpdateLock {
        _claim: claim,
        _file: lock,
    })
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    name.into()
}

fn named(path: &Path, error: Error) -> Error {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    Error::new(error.kind(), format!("{name}: {error}"))
}

fn open_advisory(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options
        .read(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    let file = match options.create_new(true).open(path) {
        Err(e) if e.kind() == ErrorKind::AlreadyExists => options.create_new(false).open(path),
        result => result,
    }?;
    let info = file.metadata()?;
    if !private(&info) || !info.is_file() || info.nlink() != 1 {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "not an owner-private regular lock file with one link",
        ));
    }
    Ok(file)
}

fn private(info: &Metadata) -> bool {
    owned(info) && info.mode() & 0o077 == 0
}

fn claim_under_flock(path: &Path) -> io::Result<Claim> {
    let mut builder = DirBuilder::new();
    builder.mode(0o700);
    if let Err(e) = builder.create(path) {
        if e.kind() != ErrorKind::AlreadyExists {
            return Err(e);
        }
        match fs::symlink_metadata(path) {
            Ok(info) if info.is_dir() && private(&info) => {
                match fs::remove_dir(path) {
                    Ok(()) => {}
                    Err(e)
                        if matches!(
                            e.kind(),
                            ErrorKind::DirectoryNotEmpty | ErrorKind::AlreadyExists
                        ) =>
                    {
                        // Holding flock proves a directory from this route is abandoned.
                        // Preserve unknown contents rather than deleting them.
                        move_aside(path)?;
                    }
                    Err(e) => return Err(e),
                }
            }
            Ok(_) => reclaim(path, &Owner::current()?)?,
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        builder.create(path).map_err(already_held)?;
    }
    Ok(Claim::Advisory(path.to_path_buf()))
}

fn move_aside(path: &Path) -> io::Result<()> {
    let aside = path.with_file_name(format!(".mdshared-abandoned-{}", token()?));
    DirBuilder::new().mode(0o700).create(&aside)?;
    let result = fs::rename(path, aside.join("claim"));
    if result.is_err() {
        _ = fs::remove_dir(aside);
    }
    result
}

fn claim_without_flock(path: &Path) -> io::Result<Claim> {
    let owner = Owner::current()?;
    match Published::create(path, &owner) {
        Ok(claim) => Ok(Claim::Exclusive(claim)),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            reclaim(path, &owner)?;
            Published::create(path, &owner)
                .map(Claim::Exclusive)
                .map_err(already_held)
        }
        Err(e) => Err(e),
    }
}

fn already_held(e: Error) -> Error {
    if e.kind() == ErrorKind::AlreadyExists {
        blocked("another update took the claim")
    } else {
        e
    }
}

fn blocked(message: &str) -> Error {
    Error::new(ErrorKind::WouldBlock, message)
}

/// A fully written owner record with a handle that prevents its inode from being reused.
struct Published {
    path: PathBuf,
    file: File,
}

impl Published {
    fn create(path: &Path, owner: &Owner) -> io::Result<Self> {
        let nonce = token()?;
        let draft = path.with_file_name(format!(".mdshared-update-{nonce}"));
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&draft)?;
        let result = (|| {
            let Owner {
                machine,
                boot,
                namespace,
                pid,
                start,
            } = owner;
            writeln!(file, "1 {machine} {boot} {namespace} {pid} {start} {nonce}")?;
            file.sync_all()?;
            // Unlike opening the final name first, a crash cannot expose an empty claim.
            match fs::hard_link(&draft, path) {
                Err(_) if denotes(path, &file) => Ok(()),
                result => result,
            }
        })();
        if denotes(&draft, &file) {
            _ = fs::remove_file(draft);
        }
        result?;
        Ok(Self {
            path: path.to_path_buf(),
            file,
        })
    }

    fn read(path: &Path) -> io::Result<(Self, Owner, String)> {
        Self::read_with_owner(path, owned)
    }

    fn read_with_owner(
        path: &Path,
        is_owner: impl Fn(&Metadata) -> bool,
    ) -> io::Result<(Self, Owner, String)> {
        let private = |info: &Metadata| is_owner(info) && info.mode() & 0o077 == 0;
        let named = fs::symlink_metadata(path)?;
        if named.is_dir() && private(&named) {
            return Err(blocked(
                "an advisory claim directory needs flock to recover; remove it only when all hosts are idle",
            ));
        }
        if !private(&named) || !named.is_file() {
            return Err(untrusted_claim());
        }
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)?;
        let held = file.metadata()?;
        if !private(&held)
            || !held.is_file()
            || (held.dev(), held.ino()) != (named.dev(), named.ino())
        {
            return Err(untrusted_claim());
        }
        let mut record = String::new();
        let (owner, nonce) = (&file)
            .take(256)
            .read_to_string(&mut record)
            .ok()
            .filter(|&len| len < 256)
            .and_then(|_| Owner::parse(&record))
            .ok_or_else(|| {
                blocked("unrecognized claim; remove it only after confirming all hosts are idle")
            })?;
        Ok((
            Self {
                path: path.to_path_buf(),
                file,
            },
            owner,
            nonce,
        ))
    }

    fn unlink(&self) {
        if denotes(&self.path, &self.file) {
            _ = fs::remove_file(&self.path);
        }
    }
}

fn untrusted_claim() -> Error {
    Error::new(
        ErrorKind::PermissionDenied,
        "claim is not a regular owner-private file owned by this account; left untouched",
    )
}

/// Serializes removal of this specific claim. Each generation is published exclusively.
/// A dead reclaimer's record is skipped, not replaced: the next generation can therefore
/// recover a crash without introducing another permanent lock or a race deleting its name.
fn reclaim(path: &Path, current: &Owner) -> io::Result<()> {
    let (old, owner, nonce) = match Published::read(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        result => result?,
    };
    owner.confirm_gone(current)?;
    let mut dead = Vec::new();
    let guard = loop {
        let marker = path.with_file_name(format!(".mdshared-reclaim-{nonce}-{}", dead.len()));
        match Published::create(&marker, current) {
            Ok(guard) => break guard,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                let (stale, owner, _) = Published::read(&marker)?;
                owner.confirm_gone(current)?;
                dead.push(stale);
            }
            Err(e) => return Err(e),
        }
    };

    let result = if denotes(path, &old.file) {
        fs::remove_file(path)
    } else {
        Ok(())
    };
    // Older generations must stay in place while this claim still exists. With its
    // inode gone, a late reclaimer for this nonce cannot remove the replacement.
    if result.is_ok() {
        for stale in dead {
            stale.unlink();
        }
    }
    guard.unlink();
    result
}

#[derive(Clone, Debug)]
struct Owner {
    machine: String,
    boot: String,
    namespace: u64,
    pid: u32,
    start: u64,
}

impl Owner {
    fn current() -> io::Result<Self> {
        let machine = ["/etc/machine-id", "/var/lib/dbus/machine-id"]
            .into_iter()
            .find_map(|path| fs::read_to_string(path).ok().and_then(|s| id(s.trim())))
            .ok_or_else(|| Error::other("no usable Linux machine ID"))?;
        let boot = kernel_id("/proc/sys/kernel/random/boot_id")?;
        let pid = std::process::id();
        let namespace = fs::metadata("/proc/self/ns/pid")?.ino();
        let stat = fs::read_to_string("/proc/self/stat")?;
        // A procfs mounted in a different PID namespace would not prove liveness.
        if stat.split_once(' ').and_then(|(p, _)| p.parse().ok()) != Some(pid) {
            return Err(Error::other("procfs does not report this process's PID"));
        }
        let start = start_time(&stat)?;
        Ok(Self {
            machine,
            boot,
            namespace,
            pid,
            start,
        })
    }

    fn parse(record: &str) -> Option<(Self, String)> {
        let mut words = record.split_ascii_whitespace();
        if words.next()? != "1" {
            return None;
        }
        let owner = Self {
            machine: id(words.next()?)?,
            boot: id(words.next()?)?,
            namespace: words.next()?.parse().ok()?,
            pid: words.next()?.parse().ok()?,
            start: words.next()?.parse().ok()?,
        };
        let nonce = id(words.next()?)?;
        (words.next().is_none() && owner.pid > 0).then_some((owner, nonce))
    }

    fn confirm_gone(&self, current: &Self) -> io::Result<()> {
        if self.machine != current.machine {
            return Err(blocked(
                "claim belongs to another machine; remove it only after confirming that host is idle",
            ));
        }
        if self.boot != current.boot {
            return Ok(());
        }
        if self.namespace != current.namespace {
            return Err(blocked(
                "cannot verify the claim owner in another PID namespace",
            ));
        }
        match fs::read_to_string(format!("/proc/{}/stat", self.pid)) {
            Ok(stat) if start_time(&stat)? == self.start => {
                Err(blocked("claim owner is still running"))
            }
            Ok(_) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        }
    }
}

fn start_time(stat: &str) -> io::Result<u64> {
    // The command in parentheses can contain blanks and closing parentheses.
    // The remaining fields begin with field 3 (state); start time is field 22.
    stat.rsplit_once(") ")
        .and_then(|(_, fields)| fields.split_ascii_whitespace().nth(19))
        .and_then(|number| number.parse().ok())
        .ok_or_else(|| Error::other("cannot read the Linux process start time"))
}

fn token() -> io::Result<String> {
    kernel_id("/proc/sys/kernel/random/uuid")
}

fn kernel_id(path: &str) -> io::Result<String> {
    let text = fs::read_to_string(path)?;
    id(&text.trim().replace('-', "")).ok_or_else(|| Error::other("invalid Linux identifier"))
}

fn id(text: &str) -> Option<String> {
    (text.len() == 32 && text.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| text.to_ascii_lowercase())
}

#[cfg(test)]
pub(super) fn test_dir() -> PathBuf {
    loop {
        let path = std::env::temp_dir().join(format!("mdshared-update-test-{}", token().unwrap()));
        match fs::create_dir(&path) {
            Ok(()) => return path,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => panic!("cannot make an update test directory: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    fn fallback(image: &Path, errno: i32) -> io::Result<UpdateLock> {
        lock_update_with(image, |_| Err(Error::from_raw_os_error(errno)))
    }

    fn refusal(result: io::Result<UpdateLock>, kind: ErrorKind, name: &str, reason: &str) {
        let error = result.err().expect("the claim must not be taken");
        assert_eq!(error.kind(), kind, "{error}");
        let text = error.to_string();
        assert!(text.starts_with(name) && text.contains(reason), "{text}");
        assert!(!text.contains('/'), "diagnostics name a basename: {text}");
    }

    #[test]
    fn only_unsupported_flock_falls_back_and_both_routes_respect_live_claims() {
        let dir = test_dir();
        let image = dir.join("app");
        let claim = dir.join("app.lku");
        for (errno, kind) in [
            (libc::EWOULDBLOCK, ErrorKind::WouldBlock),
            (libc::EACCES, ErrorKind::PermissionDenied),
        ] {
            refusal(fallback(&image, errno), kind, "app.lck", "");
            assert!(!claim.exists());
        }
        let normal = lock_update(&image).unwrap();
        assert!(claim.is_dir());
        refusal(
            fallback(&image, libc::ENOLCK),
            ErrorKind::WouldBlock,
            "app.lku",
            "advisory claim directory",
        );
        drop(normal);
        assert!(!claim.exists());

        for errno in [libc::ENOLCK, libc::EOPNOTSUPP, libc::ENOSYS] {
            let active = fallback(&image, errno).unwrap();
            assert!(claim.is_file());
            for result in [fallback(&image, errno), lock_update(&image)] {
                refusal(result, ErrorKind::WouldBlock, "app.lku", "still running");
            }
            drop(active);
            assert!(!claim.exists());
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_dead_pid_a_reused_pid_and_a_previous_boot_can_each_be_reclaimed() {
        let dir = test_dir();
        let image = dir.join("app");
        let path = dir.join("app.lku");
        let now = Owner::current().unwrap();
        for (old, advisory) in [
            (
                Owner {
                    pid: i32::MAX as u32,
                    ..now.clone()
                },
                false,
            ),
            (
                Owner {
                    start: now.start + 1,
                    ..now.clone()
                },
                false,
            ),
            (
                Owner {
                    boot: token().unwrap(),
                    ..now.clone()
                },
                false,
            ),
            (
                Owner {
                    boot: token().unwrap(),
                    ..now
                },
                true,
            ),
        ] {
            let stale = Published::create(&path, &old).unwrap();
            let held = if advisory {
                lock_update(&image).unwrap()
            } else {
                fallback(&image, libc::ENOLCK).unwrap()
            };
            assert!(!denotes(&path, &stale.file));
            drop(held);
            assert!(!path.exists());
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn another_machine_and_another_accounts_claim_are_left_untouched() {
        let dir = test_dir();
        let image = dir.join("app");
        let path = dir.join("app.lku");
        let owner = Owner {
            machine: token().unwrap(),
            ..Owner::current().unwrap()
        };
        let foreign = Published::create(&path, &owner).unwrap();
        refusal(
            fallback(&image, libc::ENOLCK),
            ErrorKind::WouldBlock,
            "app.lku",
            "another machine",
        );
        let error = Published::read_with_owner(&path, |info| !owned(info))
            .err()
            .unwrap();
        assert_eq!(error.kind(), ErrorKind::PermissionDenied);
        assert!(error.to_string().contains("owned by this account"));
        assert!(denotes(&path, &foreign.file));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_nonempty_abandoned_advisory_directory_is_moved_aside_without_losing_contents() {
        let dir = test_dir();
        let image = dir.join("app");
        let path = dir.join("app.lku");
        DirBuilder::new().mode(0o700).create(&path).unwrap();
        fs::write(path.join("keep"), b"unknown contents").unwrap();
        let lock = lock_update(&image).unwrap();
        assert!(path.is_dir() && !path.join("keep").exists());
        let aside = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| {
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with(".mdshared-abandoned-")
            })
            .unwrap();
        assert_eq!(
            fs::read(aside.join("claim/keep")).unwrap(),
            b"unknown contents"
        );
        drop(lock);
        assert!(!path.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_abandoned_reclaim_marker_is_skipped_but_two_live_reclaimers_cannot_win() {
        let dir = test_dir();
        let path = dir.join("app.lku");
        let now = Owner::current().unwrap();
        let dead = Owner {
            pid: i32::MAX as u32,
            ..now.clone()
        };
        let old = Published::create(&path, &dead).unwrap();
        let (_, _, nonce) = Published::read(&path).unwrap();
        let marker = dir.join(format!(".mdshared-reclaim-{nonce}-0"));
        Published::create(&marker, &dead).unwrap();
        let timeout = Duration::from_secs(5);
        let (start, ready) = mpsc::channel();
        let (report, finished) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let won = std::thread::scope(|scope| {
            let path = &path;
            let other = scope.spawn(move || {
                ready.recv_timeout(timeout).unwrap();
                let result = claim_without_flock(path);
                report.send(result.is_ok()).unwrap();
                held.recv_timeout(timeout).unwrap();
            });
            start.send(()).unwrap();
            let result = claim_without_flock(path);
            let other_won = finished.recv_timeout(timeout).unwrap();
            release.send(()).unwrap();
            other.join().unwrap();
            usize::from(result.is_ok()) + usize::from(other_won)
        });
        assert_eq!(won, 1);
        assert!(!denotes(&path, &old.file));
        assert!(!marker.exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
