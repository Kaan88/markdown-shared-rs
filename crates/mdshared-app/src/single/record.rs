//! One fresh key per listener. Publish a complete, private file by rename; never truncate
//! an existing file (it might be an older build's world-readable port file or a link).

use std::borrow::Cow;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

#[cfg(windows)]
#[path = "private_windows.rs"]
mod os;

#[cfg(unix)]
#[path = "private_unix.rs"]
mod os;

#[cfg(all(test, windows))]
pub(super) use os::create_legacy_fixture_dir;
pub(super) use os::legacy_file;
#[cfg(windows)]
pub(super) use os::legacy_lock_privacy;
#[cfg(windows)]
pub(super) use os::legacy_locked;
#[cfg(unix)]
pub(super) use os::retire_legacy;
pub(super) use os::runtime_bases;

pub(super) const LOCK: &str = "instance.lock";
pub(super) const PORT: &str = "instance.port";
const GATE: &str = "publishing.lock";
const LOCKS: [&str; 2] = [GATE, LOCK];

// Resolve the scope once per opened directory. A transient macOS UUID failure can
// use the hostname this time, but must not mix scoped names in one registration.
pub(super) struct Directory {
    inner: os::Directory,
    scope: Cow<'static, str>,
}

impl Directory {
    pub(super) fn open(path: &Path, create: bool) -> Option<Self> {
        let scope = local_scope()?;
        Some(Self {
            inner: os::Directory::open(path, create)?,
            scope,
        })
    }

    #[cfg(all(unix, test))]
    pub(super) fn open_as_other_owner(path: &Path, create: bool) -> Option<Self> {
        Some(Self {
            inner: os::Directory::open_as_other_owner(path, create)?,
            scope: local_scope()?,
        })
    }

    fn name(&self, base: &'static str) -> Cow<'static, str> {
        scoped_name(base, &self.scope)
    }

    fn probe_file(&self, base: &'static str) -> io::Result<File> {
        self.inner.read_file(OsStr::new(self.name(base).as_ref()))
    }

    pub(super) fn existing_locks(&self) -> [bool; 2] {
        LOCKS.map(|name| !missing(self.probe_file(name)))
    }

    /// A record, a held lock or an unreadable existing lock could belong to a
    /// primary listener. A failed first claim may itself have created lock files.
    pub(super) fn clear_for_fallback(&self, existing: [bool; 2]) -> bool {
        let has_lifetime = !missing(self.probe_file(LOCK));
        missing(self.probe_file(PORT))
            && LOCKS.into_iter().zip(existing).all(|(name, existed)| {
                match self.probe_file(name) {
                    Ok(file) if os::private(&file) => match file.try_lock_shared() {
                        Ok(()) => true,
                        Err(fs::TryLockError::WouldBlock) => false,
                        Err(fs::TryLockError::Error(e)) => {
                            // A backend that cannot lock may leave only its gate
                            // behind on every attempt. A listener must have a
                            // lifetime file as well.
                            (!existed || (name == GATE && !has_lifetime)) && locking_unsupported(&e)
                        }
                    },
                    other => missing(other),
                }
            })
    }
}

fn missing<T>(result: io::Result<T>) -> bool {
    result.is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
}

fn locking_unsupported(error: &io::Error) -> bool {
    #[cfg(unix)]
    if matches!(
        error.raw_os_error(),
        Some(libc::ENOLCK | libc::EOPNOTSUPP | libc::ENOSYS)
    ) {
        return true;
    }
    error.kind() == io::ErrorKind::Unsupported
}

/// When the directory could not be opened, inspect names only. An error other
/// than a missing entry cannot prove the primary is free.
pub(super) fn unopened_primary_is_clear(path: &Path) -> bool {
    let Some(scope) = local_scope() else {
        return false;
    };
    [PORT, GATE, LOCK].into_iter().all(|name| {
        fs::symlink_metadata(path.join(scoped_name(name, &scope).as_ref())).is_err_and(|e| {
            matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            )
        })
    })
}

fn local_scope() -> Option<Cow<'static, str>> {
    #[cfg(any(target_os = "linux", windows))]
    return os::host_id().map(Cow::Borrowed);
    #[cfg(target_os = "macos")]
    return os::host_id();
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    Some(Cow::Borrowed(""))
}

#[cfg(test)]
pub(super) fn file_name(base: &'static str) -> Cow<'static, str> {
    scoped_name(base, &local_scope().unwrap_or_default())
}

fn scoped_name(base: &'static str, scope: &str) -> Cow<'static, str> {
    if scope.is_empty() {
        Cow::Borrowed(base)
    } else {
        Cow::Owned(format!("{base}.{scope}"))
    }
}

pub(super) fn lock(dir: &Directory, create: bool) -> Option<File> {
    named_lock(dir, LOCK, create)
}

pub(super) fn gate(dir: &Directory, create: bool) -> Option<File> {
    named_lock(dir, GATE, create)
}

fn named_lock(dir: &Directory, base: &'static str, create: bool) -> Option<File> {
    let name = dir.name(base);
    let name = OsStr::new(name.as_ref());
    let dir = &dir.inner;
    let file = if create {
        match dir.open_lock(name) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                dir.create_file(name).or_else(|e| {
                    if e.kind() == std::io::ErrorKind::AlreadyExists {
                        dir.open_lock(name)
                    } else {
                        Err(e)
                    }
                })
            }
            other => other,
        }
    } else {
        dir.read_file(name)
    }
    .ok()?;
    os::private(&file).then_some(file)
}

pub(super) fn random() -> Option<[u8; 32]> {
    os::random()
}

pub(super) struct Record {
    pub port: u16,
    pub key: [u8; 32],
}

impl Record {
    pub(super) fn clear(dir: &Directory) -> Option<()> {
        match dir.inner.remove(OsStr::new(dir.name(PORT).as_ref())) {
            Ok(()) => Some(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(()),
            Err(_) => None,
        }
    }

    pub fn publish(dir: &Directory, port: u16) -> Option<Self> {
        let key = random()?;
        // The temporary name is independent of the key, even in a listable folder.
        let nonce = random()?;
        let tmp = format!(
            ".instance-{:032x}",
            u128::from_ne_bytes(nonce[..16].try_into().ok()?)
        );
        let tmp = OsStr::new(&tmp);
        let mut file = dir.inner.create_file(tmp).ok()?;
        let result = (|| {
            if !os::private(&file) {
                return None;
            }
            file.write_all(&port.to_be_bytes()).ok()?;
            file.write_all(&key).ok()?;
            drop(file);
            dir.inner
                .rename(tmp, OsStr::new(dir.name(PORT).as_ref()))
                .then_some(())?;
            Some(Self { port, key })
        })();
        if result.is_none() {
            _ = dir.inner.remove(tmp);
        }
        result
    }

    pub fn load(dir: &Directory) -> Option<Self> {
        let mut file = dir
            .inner
            .read_file(OsStr::new(dir.name(PORT).as_ref()))
            .ok()?;
        if !os::private(&file) || file.metadata().ok()?.len() != 34 {
            return None;
        }
        let mut port = [0; 2];
        let mut key = [0; 32];
        file.read_exact(&mut port).ok()?;
        file.read_exact(&mut key).ok()?;
        let port = u16::from_be_bytes(port);
        (port != 0).then_some(Self { port, key })
    }
}

#[cfg(all(test, windows))]
#[test]
fn different_machines_can_publish_in_the_same_settings_directory() {
    use crate::single::registration::{Discovery, discover, hold_lock};

    let path = std::env::temp_dir().join(format!("mdshared-smb-scopes-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let endpoint = path.join("instance-v2");
    let first = Directory::open(&endpoint, true).unwrap();
    assert_ne!(first.name(PORT), PORT);
    let mut second = Directory::open(&endpoint, false).unwrap();
    second.scope = Cow::Borrowed("other-machine");
    let a = hold_lock(&first, |_| panic!("first machine")).unwrap();
    let b = hold_lock(&second, |_| panic!("different machine")).unwrap();
    let (a, _) = a.publish(&first, 12345).unwrap();
    let (b, _) = b.publish(&second, 12346).unwrap();
    assert!(matches!(discover(&first), Discovery::Ready(record) if record.port == 12345));
    assert!(matches!(discover(&second), Discovery::Ready(record) if record.port == 12346));
    drop((a, b, first, second));
    std::fs::remove_dir_all(path).unwrap();
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn an_inherited_macos_read_grant_defeats_mode_0600_and_the_record_is_refused() {
    use std::fs::{self, DirBuilder};
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
    use std::process::Command;

    let path = std::env::temp_dir().join(format!("mdshared-acl-{}", std::process::id()));
    DirBuilder::new().mode(0o700).create(&path).unwrap();
    let dir = Directory::open(&path, false).unwrap();
    // Apply the grant after opening the directory to exercise both file checks even though
    // a subsequent directory lookup also rejects this ACL. Only new files inherit the grant.
    assert!(
        Command::new("/bin/chmod")
            .args(["+a", "group:everyone allow read,file_inherit,only_inherit"])
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    assert!(Record::publish(&dir, 12345).is_none());
    assert_eq!(fs::read_dir(&path).unwrap().count(), 0);
    let mut file = File::options()
        .mode(0o600)
        .write(true)
        .create_new(true)
        .open(path.join(dir.name(PORT).as_ref()))
        .unwrap();
    file.write_all(&[1; 34]).unwrap();
    assert_eq!(file.metadata().unwrap().mode() & 0o777, 0o600);
    assert!(Record::load(&dir).is_none());
    fs::remove_dir_all(path).unwrap();
}
