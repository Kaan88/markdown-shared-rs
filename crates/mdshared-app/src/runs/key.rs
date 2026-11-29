//! The key a run's record is signed with (ROADMAP I14): 32 random bytes, one per user account,
//! made the first time a record is signed or checked and kept outside every library folder.
//!
//! A record lies in `<library>/.runs`, and a library is a folder that is shared, synced and
//! unzipped. The key therefore lives where someone who can write a library cannot: in a folder of
//! the account's own.
//!
//! - **Windows:** `%LOCALAPPDATA%\mdshared\runs.key`, holding the key protected by the Data
//!   Protection API ([`windows`]). The folder's access list already keeps other accounts out; the
//!   protection adds that a copy of the file (a backup, a disk read from another system) does not
//!   give the key away. The Credential Manager would do the same with more calls and a size cap.
//! - **macOS:** `~/Library/Application Support/mdshared/runs.key`, a file only its owner may read
//!   (mode 0600, in a folder of mode 0700), holding the key in hex. The folder and the file must
//!   be this user's: a folder that is another user's is not used, and one the group or everyone
//!   may write is tightened first. A folder that is a symbolic link (a dotfile manager's) is
//!   used when the link is the user's and leads to a folder of the user's that nobody else may
//!   write. Not the Keychain: it is
//!   reached through Security.framework's dictionaries, which here would mean a new dependency
//!   or a good deal of hand-written FFI, and it asks the owner for leave whenever a binary that
//!   is not signed the same way reads the item.
//! - **Linux and the rest:** `$XDG_CONFIG_HOME/mdshared/runs.key`, or `~/.config/mdshared/`, the
//!   same file with the same modes. Not the secret service: it is a desktop service that may be
//!   absent or locked, and a key that is sometimes there would make undo sometimes refuse.
//!
//! Everything fails soft: with no folder, no random bytes or a disk that refuses, there is no
//! key, records are written without a signature, and [`super::seal`] says what undo does then.
//!
//! A key file that is there and plainly does not hold a key (cut short, edited, not a key at
//! all) is set aside as `runs.key.bad-<seconds>` and a new key is made: the records signed with
//! the lost key are no longer undone, and new runs are signed with the new one. Nothing set
//! aside is ever replaced or removed. A file that cannot be read (the disk refuses), or that
//! the system cannot give back for a reason that is not the bytes (on Windows every failure of
//! the Data Protection API but "the data is bad": another account, a master key that is not
//! there just now), is left alone and there is no key for now, so a passing fault never
//! replaces a good key.
//!
//! Deliberately not here: what is signed and how (`seal`), and any way to export, rotate or
//! share the key between computers.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

/// The signing key.
pub(super) type Key = [u8; 32];

/// The folder of the key, in the account's own folder for settings.
const FOLDER: &str = "mdshared";
const FILE: &str = "runs.key";
/// How the name of a key file that held no key begins once it is set aside ([`free_aside`]), so
/// that nothing is deleted for good.
const SET_ASIDE: &str = "runs.key.bad";
/// The lock's file ([`Lock`]), and how long a process waits for the lock.
const LOCK: &str = "runs.key.lock";
const LOCK_WAIT: Duration = Duration::from_secs(2);
/// A key file of more than this is not one of ours.
const FILE_MAX: u64 = 4096;

/// How long a failure to get the key is remembered before the disk and the system are asked
/// again. Getting the key may wait for another process ([`LOCK_WAIT`]), and it is asked for at
/// every record read and written: without this, a window listing twenty runs while the key is
/// not to be had would wait that long twenty times.
const RETRY_AFTER: Duration = Duration::from_secs(5);

/// What is remembered of the key in this process.
struct Kept {
    /// The key once it was read or made, so the disk and the system are asked once.
    key: Option<Key>,
    /// The last failure to get it, and when: not tried again before [`RETRY_AFTER`] is up.
    failed: Option<(Instant, String)>,
}

static KEY: Mutex<Kept> = Mutex::new(Kept {
    key: None,
    failed: None,
});

/// The key from what is `kept`, or from `load` when there is nothing fresh enough: a key is
/// kept for good, and a failure until [`RETRY_AFTER`] after `now` was when it happened.
fn remembered(
    kept: &mut Kept,
    now: Instant,
    load: impl FnOnce() -> Result<Key, String>,
) -> Result<Key, String> {
    if let Some(key) = kept.key {
        return Ok(key);
    }
    if let Some((at, why)) = &kept.failed
        && now.saturating_duration_since(*at) < RETRY_AFTER
    {
        return Err(why.clone());
    }
    match load() {
        Ok(key) => {
            kept.key = Some(key);
            kept.failed = None;
            Ok(key)
        }
        Err(why) => {
            kept.failed = Some((now, why.clone()));
            Err(why)
        }
    }
}

#[cfg(test)]
thread_local! {
    /// What [`key`] gives on this thread in a test: a fixed key unless the test sets another, so
    /// that no test reads or writes the key of whoever runs the tests. `None` asks the disk.
    pub(super) static FORCED: std::cell::Cell<Option<Option<Key>>> =
        const { std::cell::Cell::new(Some(Some([0x4B; 32]))) };
}

#[cfg(test)]
thread_local! {
    /// A test's stand-in for the system failing to give a stored key back for a reason that is
    /// not the stored bytes (on Windows, the account's master key not being there to be had).
    static UNWRAP_FAILS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The account's key, read or made on first use; `None` when there is none to be had now.
pub(super) fn key() -> Option<Key> {
    key_or_why().ok()
}

/// [`key`], or why there is none, in words for a person.
pub(super) fn key_or_why() -> Result<Key, String> {
    #[cfg(test)]
    if let Some(forced) = FORCED.with(std::cell::Cell::get) {
        return forced.ok_or_else(|| "a test has taken the key away".to_string());
    }
    let mut kept = KEY.lock().unwrap_or_else(|e| e.into_inner());
    remembered(&mut kept, Instant::now(), || {
        let dir = folder_from(|name| std::env::var_os(name)).ok_or_else(|| {
            "the account's own folder for settings is not known, so there is nowhere to \
             keep the key"
                .to_string()
        })?;
        load_or_create(&dir).map_err(|e| e.to_string())
    })
}

/// The folder the key is kept in, from the variables `var` gives; each only when it holds an
/// absolute path, since a relative one would put the key in whatever folder the application was
/// started from, which may be a library.
pub(super) fn folder_from(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    let env = |name: &str| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let base = if cfg!(windows) {
        env("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|h| h.join(".config")))
    };
    base.map(|b| b.join(FOLDER))
}

/// What the key's file holds.
enum Stored {
    Absent,
    Key(Key),
    /// A file that is there and is not a key this account can read.
    Corrupt,
}

/// The key in `dir`, made when there is none. `Err` when the disk or the system refuses: the
/// caller then has no key, and nothing was replaced.
pub(super) fn load_or_create(dir: &Path) -> io::Result<Key> {
    load_or_create_within(dir, LOCK_WAIT)
}

/// [`load_or_create`], waiting at most `wait` for another process that is making the key.
///
/// A key that is there is read with no lock. Making one, and setting a corrupt file aside, is
/// done by one process at a time ([`Lock`]), and what the lock's holder finds is read again
/// under it. So two processes that start together agree on one key, and neither sets aside
/// the key the other has just made.
fn load_or_create_within(dir: &Path, wait: Duration) -> io::Result<Key> {
    let path = dir.join(FILE);
    own_folder(dir)?;
    // Read with no lock, a file may be caught while the lock's holder moves it aside or links
    // it into place: whatever is not a key here, an error too, is looked at again under the
    // lock, where it holds still.
    if let Ok((Stored::Key(key), _)) = read(&path) {
        return Ok(key);
    }
    make_folder(dir)?;
    own_folder(dir)?;
    let _lock = Lock::take(dir, wait)?;
    match read(&path)? {
        (Stored::Key(key), _) => return Ok(key),
        (Stored::Corrupt, bytes) => {
            // Only the very file that was read and found corrupt is moved: read once more, it
            // must still hold those bytes.
            if std::fs::read(&path)? != bytes {
                return Err(io::Error::other("the key's file changed while it was read"));
            }
            std::fs::rename(&path, free_aside(dir)?)?;
        }
        (Stored::Absent, _) => {}
    }
    let mut key = [0u8; 32];
    random(&mut key)?;
    if key == [0u8; 32] {
        return Err(io::Error::other("the system gave no random bytes"));
    }
    match write_new(&path, &wrap(&key)?) {
        Ok(()) => {}
        // A process that does not take the lock (an older build) made the key meanwhile: the
        // name is never replaced, so its key is the account's.
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    // What the file holds is the key, whoever wrote it.
    match read(&path)?.0 {
        Stored::Key(key) => Ok(key),
        _ => Err(io::Error::other("the key could not be read back")),
    }
}

/// The one process that may make the key or set its file aside: a lock of the system's on the
/// file `runs.key.lock` beside it ([`std::fs::File::try_lock`]: `LockFileEx` on Windows, `flock`
/// elsewhere), held while the work is done, which takes milliseconds.
///
/// The system lets the lock go when its holder closes the file or dies, whatever way it dies.
/// So there is no lock a dead process left behind, nothing that grows stale, and nothing to
/// take over or to steal: an earlier version kept the lock as a file that was made and
/// removed, and had to guess from its age whether its maker was alive. The lock's file is
/// never removed: it is empty, and removing it is where two processes could come to hold "the"
/// lock on two files of the same name.
struct Lock(std::fs::File);

impl Lock {
    fn take(dir: &Path, wait: Duration) -> io::Result<Lock> {
        let mut options = std::fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(dir.join(LOCK))?;
        let begun = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Lock(file)),
                Err(std::fs::TryLockError::WouldBlock) => {}
                // Any other refusal is not a lock that is held, and is not waited for.
                Err(std::fs::TryLockError::Error(e)) => return Err(e),
            }
            if begun.elapsed() >= wait {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "another process is making the key",
                ));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // Closing the file lets the lock go too; this only says so.
        let _ = self.0.unlock();
    }
}

/// A name for a key file that is set aside, which no file has: `runs.key.bad-<seconds>`, with a
/// number after it when that is taken. A file set aside earlier is never replaced or removed:
/// if this program was wrong to call a key corrupt, the key is still there to be put back.
fn free_aside(dir: &Path) -> io::Result<PathBuf> {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    (0..1000)
        .map(|n| match n {
            0 => dir.join(format!("{SET_ASIDE}-{secs}")),
            n => dir.join(format!("{SET_ASIDE}-{secs}-{n}")),
        })
        .find(|name| std::fs::symlink_metadata(name).is_err())
        .ok_or_else(|| io::Error::other("no name is free to set the key's file aside"))
}

/// What the key's file holds, and its bytes as they were read.
fn read(path: &Path) -> io::Result<(Stored, Vec<u8>)> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((Stored::Absent, Vec::new())),
        Err(e) => return Err(e),
    };
    // A link or a folder under the key's name is not followed and not moved away.
    if !meta.is_file() {
        return Err(io::Error::other("the key's name is not a file"));
    }
    own_file(&meta)?;
    let bytes = std::fs::read(path)?;
    if bytes.len() as u64 > FILE_MAX {
        return Ok((Stored::Corrupt, bytes));
    }
    keep_private(path, &meta);
    // `Err` here is the system not giving the key back for a reason that is not the bytes: the
    // file is left as it is, and there is no key for now.
    let stored = unwrap(&bytes)?
        .filter(|key| key != &[0u8; 32])
        .map_or(Stored::Corrupt, Stored::Key);
    Ok((stored, bytes))
}

/// Takes away what others may do with the key's file, when its mode gives them anything.
#[cfg(unix)]
fn keep_private(path: &Path, meta: &std::fs::Metadata) {
    use std::os::unix::fs::PermissionsExt;
    if meta.permissions().mode() & 0o077 != 0 {
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
}

#[cfg(not(unix))]
fn keep_private(_path: &Path, _meta: &std::fs::Metadata) {}

/// What is to be done about the key's folder, from who owns it and its mode.
#[cfg(any(unix, test))]
#[derive(Debug, PartialEq, Eq)]
enum FolderIs {
    /// The user's own, and only the user may write it.
    Private,
    /// The user's own, but its group or everyone may write it: the mode is to be tightened.
    Loose,
    /// Another user's: whoever owns it can put a key there, so it is not used.
    Foreign,
}

#[cfg(any(unix, test))]
fn folder_is(owner: u32, user: u32, mode: u32) -> FolderIs {
    if owner != user {
        FolderIs::Foreign
    } else if mode & 0o022 != 0 {
        FolderIs::Loose
    } else {
        FolderIs::Private
    }
}

/// Whether a key's folder that is a symbolic link may be used: the link is the user's own, and
/// what it leads to is a folder of the user's that nobody else may write. People who keep
/// their settings in one place and link them into the account (GNU Stow and the other dotfile
/// managers) have exactly this. A target that is loose is refused and not tightened: changing
/// the mode of whatever a link leads to is not this program's to do.
#[cfg(any(unix, test))]
fn linked_folder_is_usable(link_owner: u32, user: u32, target: &FolderIs) -> bool {
    link_owner == user && *target == FolderIs::Private
}

/// Checks that the key's folder, when it is there, is this user's and that only this user may
/// write it.
///
/// - A real folder of the user's is used, and the write bits of the group and of everyone are
///   taken away when it has them.
/// - A symbolic link is used only when [`linked_folder_is_usable`] says so.
/// - A folder, or a link's target, that is another user's gives an error: there is then no
///   key, and nothing there is read or written. So does anything that is not a folder.
/// - A folder that is not there is fine: it will be made.
#[cfg(unix)]
fn own_folder(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let meta = match std::fs::symlink_metadata(dir) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let user = unix::effective_user();
    let foreign = || {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the key's folder is not this user's own",
        )
    };
    if meta.file_type().is_symlink() {
        // What the link leads to: a link to nothing, or to something that is no folder, is
        // not a folder to keep a key in.
        let target = std::fs::metadata(dir)?;
        if !target.is_dir() {
            return Err(io::Error::other("the key's folder is not a folder"));
        }
        let target_is = folder_is(target.uid(), user, target.mode());
        return if linked_folder_is_usable(meta.uid(), user, &target_is) {
            Ok(())
        } else {
            Err(foreign())
        };
    }
    if !meta.is_dir() {
        return Err(io::Error::other("the key's folder is not a folder"));
    }
    match folder_is(meta.uid(), user, meta.mode()) {
        FolderIs::Private => Ok(()),
        FolderIs::Loose => std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)),
        FolderIs::Foreign => Err(foreign()),
    }
}

/// On Windows the folder is under the account's own `%LOCALAPPDATA%`, whose access list the
/// system keeps, and the key is protected for the account besides.
#[cfg(not(unix))]
fn own_folder(_dir: &Path) -> io::Result<()> {
    Ok(())
}

/// Checks that the key's file is this user's: a key another user wrote is not used.
#[cfg(unix)]
fn own_file(meta: &std::fs::Metadata) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    if meta.uid() == unix::effective_user() {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the key's file belongs to another user",
        ))
    }
}

#[cfg(not(unix))]
fn own_file(_meta: &std::fs::Metadata) -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn make_folder(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
}

#[cfg(not(unix))]
fn make_folder(dir: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dir)
}

/// Writes the key's file only when the name is free, whole or not at all: under a name of this
/// process's own (on Unix with mode 0600 from the start), then hard-linked to the real name,
/// which fails when the name was taken meanwhile and never replaces a file. A file system with
/// no hard links gives an error, and then there is no key.
fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let temp = path.with_file_name(format!("{FILE}.{}.new", std::process::id()));
    let _ = std::fs::remove_file(&temp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temp)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let done = written.and_then(|()| std::fs::hard_link(&temp, path));
    let _ = std::fs::remove_file(&temp);
    done
}

#[cfg(windows)]
fn random(out: &mut Key) -> io::Result<()> {
    windows::random(out)
}

#[cfg(windows)]
fn wrap(key: &Key) -> io::Result<Vec<u8>> {
    windows::protect(key)
}

/// The key a file's bytes hold; `Ok(None)` when they are plainly not a key; `Err` when the
/// system could not say.
#[cfg(windows)]
fn unwrap(bytes: &[u8]) -> io::Result<Option<Key>> {
    #[cfg(test)]
    if UNWRAP_FAILS.with(std::cell::Cell::get) {
        return Err(io::Error::from_raw_os_error(0x8009_000B_u32 as i32));
    }
    Ok(match windows::unprotect(bytes)? {
        windows::Unprotected::Plain(plain) => plain.try_into().ok(),
        windows::Unprotected::Malformed => None,
    })
}

/// The kernel's generator, as a file: no call that needs `libc`.
#[cfg(not(windows))]
fn random(out: &mut Key) -> io::Result<()> {
    use std::io::Read;
    std::fs::File::open("/dev/urandom")?.read_exact(out)
}

#[cfg(not(windows))]
fn wrap(key: &Key) -> io::Result<Vec<u8>> {
    Ok(format!("{}\n", super::seal::hex(key)).into_bytes())
}

/// The key a file's bytes hold; `Ok(None)` when they are not 64 hex digits. The `Err` is
/// Windows's, where the system may fail to give a key back; here only a test makes one.
#[cfg(not(windows))]
fn unwrap(bytes: &[u8]) -> io::Result<Option<Key>> {
    #[cfg(test)]
    if UNWRAP_FAILS.with(std::cell::Cell::get) {
        return Err(io::Error::other("the system could not say"));
    }
    Ok(std::str::from_utf8(bytes)
        .ok()
        .and_then(|text| super::seal::unhex(text.trim_end())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    fn scratch(tag: &str) -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "mdshared-runs-key-{tag}-{}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_key_is_made_on_first_use_and_is_the_same_key_ever_after() {
        let dir = scratch("first").join("deeper").join(FOLDER);
        let first = load_or_create(&dir).expect("a key");
        assert_ne!(first, [0u8; 32]);
        assert_eq!(load_or_create(&dir).expect("the key again"), first);
        // The file does not hold the key as it is used.
        let held = std::fs::read(dir.join(FILE)).expect("the key's file");
        if cfg!(windows) {
            assert!(!held.windows(32).any(|w| w == first));
        }
        let other = scratch("first-other");
        assert_ne!(load_or_create(&other).expect("another key"), first);
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(other);
    }

    #[cfg(unix)]
    #[test]
    fn the_key_and_its_folder_are_the_owners_alone_and_a_loose_mode_is_tightened() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("mode").join(FOLDER);
        let key = load_or_create(&dir).expect("a key");
        let mode = |p: &Path| std::fs::metadata(p).expect("there").permissions().mode() & 0o777;
        assert_eq!(mode(&dir.join(FILE)), 0o600);
        assert_eq!(mode(&dir), 0o700);
        std::fs::set_permissions(dir.join(FILE), std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(load_or_create(&dir).expect("the key"), key);
        assert_eq!(mode(&dir.join(FILE)), 0o600);
        // No temporary is left beside it: the key, and the lock's file, which is the user's
        // alone too.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        assert_eq!(mode(&dir.join(LOCK)), 0o600);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_folder_is_private_only_when_it_is_the_users_and_no_one_else_may_write_it() {
        for mode in [0o700, 0o755, 0o500, 0o40700, 0o711, 0] {
            assert_eq!(folder_is(1000, 1000, mode), FolderIs::Private, "{mode:o}");
        }
        for mode in [0o770, 0o775, 0o777, 0o702, 0o720, 0o40777, 0o1777] {
            assert_eq!(folder_is(1000, 1000, mode), FolderIs::Loose, "{mode:o}");
        }
        for (owner, user) in [(0, 1000), (1000, 0), (1000, 1001), (u32::MAX, 0)] {
            assert_eq!(folder_is(owner, user, 0o700), FolderIs::Foreign);
            assert_eq!(folder_is(owner, user, 0o777), FolderIs::Foreign);
        }
        assert_eq!(folder_is(0, 0, 0o700), FolderIs::Private);
    }

    #[test]
    fn a_linked_folder_is_usable_only_when_link_and_target_are_the_users_own_and_private() {
        assert!(linked_folder_is_usable(1000, 1000, &FolderIs::Private));
        assert!(!linked_folder_is_usable(1000, 1000, &FolderIs::Loose));
        assert!(!linked_folder_is_usable(1000, 1000, &FolderIs::Foreign));
        // A link someone else made, even to the user's own private folder.
        assert!(!linked_folder_is_usable(0, 1000, &FolderIs::Private));
        assert!(!linked_folder_is_usable(1001, 1000, &FolderIs::Private));
        assert!(linked_folder_is_usable(0, 0, &FolderIs::Private));
    }

    /// A folder that was there with a mode that lets the group or everyone write it is made
    /// the user's alone before the key is read from it or written to it.
    #[cfg(unix)]
    #[test]
    fn a_folder_others_may_write_is_tightened() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).expect("there").permissions().mode() & 0o777;
        for loose in [0o777, 0o775, 0o722] {
            let dir = scratch("loose");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(loose)).unwrap();
            let key = load_or_create(&dir).expect("a key");
            assert_eq!(mode(&dir), 0o700, "{loose:o}");
            // Loosened again with the key there, it is tightened before the key is read.
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(loose)).unwrap();
            assert_eq!(load_or_create(&dir).expect("the key"), key);
            assert_eq!(mode(&dir), 0o700, "{loose:o}");
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// A key folder that is a link, as a dotfile manager makes it: used when the link and its
    /// target are the user's and the target is private; refused, and the target's mode left
    /// alone, when the target is loose; refused when it leads to nothing or to a file.
    #[cfg(unix)]
    #[test]
    fn a_linked_key_folder_of_the_users_own_is_used_and_a_loose_or_broken_one_is_not() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).expect("there").permissions().mode() & 0o777;
        let real = scratch("linked-real");
        let key = load_or_create(&real).expect("a key");
        let link = scratch("linked");
        std::os::unix::fs::symlink(&real, &link).expect("a link");
        assert_eq!(load_or_create(&link).expect("through the link"), key);
        assert_eq!(load_or_create(&real).expect("the key"), key);
        // A key is made through a link to an empty folder too.
        let empty = scratch("linked-empty");
        std::fs::create_dir_all(&empty).unwrap();
        std::fs::set_permissions(&empty, std::fs::Permissions::from_mode(0o700)).unwrap();
        let empty_link = scratch("linked-empty-link");
        std::os::unix::fs::symlink(&empty, &empty_link).expect("a link");
        let made = load_or_create(&empty_link).expect("made through the link");
        assert_eq!(load_or_create(&empty).expect("the same key"), made);
        // Loose target: refused, and not tightened through the link.
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o775)).unwrap();
        assert!(load_or_create(&link).is_err());
        assert_eq!(mode(&real), 0o775);
        // A link to nothing, and a link to a file.
        let nowhere = scratch("linked-nowhere");
        std::os::unix::fs::symlink(real.join("none"), &nowhere).expect("a link");
        assert!(load_or_create(&nowhere).is_err());
        let to_file = scratch("linked-file");
        std::os::unix::fs::symlink(real.join(FILE), &to_file).expect("a link");
        assert!(load_or_create(&to_file).is_err());
        for l in [&link, &empty_link, &nowhere, &to_file] {
            let _ = std::fs::remove_file(l);
        }
        let _ = std::fs::remove_dir_all(real);
        let _ = std::fs::remove_dir_all(empty);
    }

    /// A failure is remembered for five seconds and the key for good, so the disk and the
    /// system are not asked at every record.
    #[test]
    fn a_failure_to_get_the_key_is_not_tried_again_for_a_while_and_a_key_is_kept() {
        let mut kept = Kept {
            key: None,
            failed: None,
        };
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let asked = std::cell::Cell::new(0);
        let ask = |kept: &mut Kept, now: Instant, gives: Result<Key, String>| {
            remembered(kept, now, || {
                asked.set(asked.get() + 1);
                gives
            })
        };
        let refused = || Err("the lock is held".to_string());
        assert_eq!(ask(&mut kept, at(0), refused()), refused());
        // Asked again within the five seconds: the same answer, and nothing was tried, even
        // when it would now succeed.
        for seconds in [0, 1, 4] {
            assert_eq!(ask(&mut kept, at(seconds), Ok([7; 32])), refused());
        }
        assert_eq!(asked.get(), 1);
        // A clock that reads earlier than the failure does not make it old.
        assert_eq!(ask(&mut kept, start, Ok([7; 32])), refused());
        assert_eq!(asked.get(), 1);
        // After five seconds it is tried again; a second failure starts the wait anew.
        let other = || Err("the disk refuses".to_string());
        assert_eq!(ask(&mut kept, at(5), other()), other());
        assert_eq!(asked.get(), 2);
        assert_eq!(ask(&mut kept, at(9), Ok([7; 32])), other());
        assert_eq!(asked.get(), 2);
        assert_eq!(ask(&mut kept, at(10), Ok([7; 32])), Ok([7; 32]));
        assert_eq!(asked.get(), 3);
        // A key is kept for good: nothing is asked again, whatever it would say.
        for seconds in [10, 11, 100_000] {
            assert_eq!(ask(&mut kept, at(seconds), refused()), Ok([7; 32]));
        }
        assert_eq!(asked.get(), 3);
        assert!(kept.failed.is_none());
    }

    /// A refusal that is not "the lock is held" is not waited for: a folder in the lock's
    /// place refuses at once, though the wait allowed is long.
    #[test]
    fn a_lock_that_cannot_be_opened_is_refused_at_once() {
        let dir = scratch("lock-refused");
        std::fs::create_dir_all(dir.join(LOCK)).unwrap();
        let begun = Instant::now();
        assert!(Lock::take(&dir, Duration::from_secs(30)).is_err());
        assert!(load_or_create_within(&dir, Duration::from_secs(30)).is_err());
        assert!(begun.elapsed() < Duration::from_secs(10));
        assert!(dir.join(LOCK).is_dir());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_lost_key_is_replaced_by_a_new_one() {
        let dir = scratch("lost");
        let first = load_or_create(&dir).expect("a key");
        std::fs::remove_file(dir.join(FILE)).expect("removed");
        let second = load_or_create(&dir).expect("a new key");
        assert_ne!(second, first);
        assert_eq!(load_or_create(&dir).expect("the new key again"), second);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_that_holds_no_key_is_set_aside_and_a_new_key_is_made() {
        for (i, nonsense) in [
            &b""[..],
            b"\0",
            b"not a key",
            &[0xFF; 100],
            &[b'0'; 64],
            &[b'a'; 63],
            &[b'z'; 64],
            &[0u8; 5000],
        ]
        .into_iter()
        .enumerate()
        {
            let dir = scratch("corrupt");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(FILE), nonsense).unwrap();
            let key = load_or_create(&dir).unwrap_or_else(|e| panic!("case {i}: {e}"));
            assert_ne!(key, [0u8; 32], "case {i}");
            assert_eq!(set_aside(&dir), vec![nonsense.to_vec()], "case {i}");
            assert_eq!(load_or_create(&dir).expect("the same key"), key, "case {i}");
            // A second bad file is set aside beside the first, which stays.
            std::fs::write(dir.join(FILE), b"again").unwrap();
            assert_ne!(load_or_create(&dir).expect("a third key"), key, "case {i}");
            let mut expected = vec![nonsense.to_vec(), b"again".to_vec()];
            expected.sort();
            assert_eq!(set_aside(&dir), expected, "case {i}");
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// What the files set aside in `dir` hold, sorted.
    fn set_aside(dir: &Path) -> Vec<Vec<u8>> {
        let mut held: Vec<Vec<u8>> = std::fs::read_dir(dir)
            .expect("the folder")
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(SET_ASIDE))
            .map(|e| std::fs::read(e.path()).expect("a file set aside"))
            .collect();
        held.sort();
        held
    }

    /// The reviewer's case: the system cannot give the key back just now (another account
    /// started with this one's folders, a password changed). The key's file is not corrupt: it
    /// is left exactly as it is, however often that happens, and is the key again afterwards.
    #[test]
    fn a_key_the_system_cannot_give_back_now_is_left_alone_and_is_the_key_again_later() {
        let dir = scratch("unreadable-now");
        let key = load_or_create(&dir).expect("a key");
        let held = std::fs::read(dir.join(FILE)).expect("the key's file");
        UNWRAP_FAILS.with(|f| f.set(true));
        for _ in 0..3 {
            assert!(load_or_create(&dir).is_err());
            assert_eq!(std::fs::read(dir.join(FILE)).expect("still there"), held);
            assert!(set_aside(&dir).is_empty());
        }
        UNWRAP_FAILS.with(|f| f.set(false));
        assert_eq!(load_or_create(&dir).expect("the key"), key);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Whatever was set aside before stays: ten bad files in a row are ten files set aside.
    #[test]
    fn a_file_set_aside_is_never_replaced_or_removed() {
        let dir = scratch("aside");
        std::fs::create_dir_all(&dir).unwrap();
        let mut expected = Vec::new();
        for n in 0..10u8 {
            let bad = vec![b'x'; usize::from(n) + 1];
            std::fs::write(dir.join(FILE), &bad).unwrap();
            load_or_create(&dir).expect("a new key");
            expected.push(bad);
        }
        assert_eq!(set_aside(&dir), expected);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Many at once, as two applications started together: with no key file, and with a
    /// corrupt one. Everyone gets the same key, the corrupt file is set aside once, and no
    /// fresh key is set aside by a latecomer.
    #[test]
    fn processes_that_start_together_agree_on_one_key_and_set_aside_only_the_corrupt_file() {
        for corrupt in [false, true] {
            let dir = scratch("together");
            std::fs::create_dir_all(&dir).unwrap();
            if corrupt {
                std::fs::write(dir.join(FILE), b"not a key").unwrap();
            }
            let gate = std::sync::Arc::new(std::sync::Barrier::new(12));
            let threads: Vec<_> = (0..12)
                .map(|_| {
                    let (dir, gate) = (dir.clone(), gate.clone());
                    std::thread::spawn(move || {
                        gate.wait();
                        load_or_create_within(&dir, Duration::from_secs(20))
                    })
                })
                .collect();
            let keys: Vec<Key> = threads
                .into_iter()
                .map(|t| t.join().expect("no panic").expect("a key"))
                .collect();
            assert!(keys.iter().all(|k| k == &keys[0]), "corrupt: {corrupt}");
            assert_eq!(load_or_create(&dir).expect("the key"), keys[0]);
            let expected: Vec<Vec<u8>> = if corrupt {
                vec![b"not a key".to_vec()]
            } else {
                Vec::new()
            };
            assert_eq!(set_aside(&dir), expected, "corrupt: {corrupt}");
            // Nothing is left but the key, the lock's file and what was set aside.
            let left = std::fs::read_dir(&dir).unwrap().count();
            assert_eq!(left, 2 + expected.len(), "corrupt: {corrupt}");
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// Another holder of the lock, as another process would be: its own open of the file.
    fn hold_lock(dir: &Path) -> std::fs::File {
        let file = std::fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join(LOCK))
            .expect("the lock's file");
        file.try_lock().expect("locked");
        file
    }

    #[test]
    fn a_lock_another_holds_gives_no_key_and_changes_nothing_until_it_is_let_go() {
        let dir = scratch("locked");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(FILE), b"not a key").unwrap();
        let held = hold_lock(&dir);
        let refused = load_or_create_within(&dir, Duration::from_millis(30)).expect_err("held");
        assert_eq!(refused.kind(), io::ErrorKind::WouldBlock);
        assert_eq!(std::fs::read(dir.join(FILE)).unwrap(), b"not a key");
        assert!(set_aside(&dir).is_empty());
        // A key that is there is read whoever holds the lock.
        let other = scratch("locked-read");
        let key = load_or_create(&other).expect("a key");
        let other_held = hold_lock(&other);
        assert_eq!(
            load_or_create_within(&other, Duration::ZERO).expect("read"),
            key
        );
        drop(other_held);
        // Let go, by the holder closing its file, which is also what its death does.
        drop(held);
        assert!(load_or_create_within(&dir, Duration::ZERO).is_ok());
        assert_eq!(set_aside(&dir), vec![b"not a key".to_vec()]);
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(other);
    }

    /// The second review's two cases, which a lock that was a file had and a lock of the
    /// system's has not: a lock's file left behind by a process that died holds nothing,
    /// however old or new its time is (a clock set back leaves one "from the future"); and
    /// one holder cannot take away, or be let go by, another.
    #[test]
    fn a_lock_file_left_behind_holds_nothing_and_no_holder_lets_another_go() {
        let dir = scratch("lock-left");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(LOCK);
        let now = std::time::SystemTime::now();
        for (seconds, ahead) in [
            (0u64, false),
            (60, false),
            (86_400 * 400, false),
            (3600, true),
        ] {
            std::fs::write(&path, b"left by a process that died").unwrap();
            let span = Duration::from_secs(seconds);
            std::fs::File::options()
                .write(true)
                .open(&path)
                .and_then(|f| f.set_modified(if ahead { now + span } else { now - span }))
                .expect("its time set");
            let taken = Lock::take(&dir, Duration::ZERO);
            assert!(taken.is_ok(), "{seconds}s, ahead: {ahead}");
        }
        // Held by one, it is refused to the next, at once and after a wait.
        let first = Lock::take(&dir, Duration::ZERO).expect("taken");
        assert!(Lock::take(&dir, Duration::ZERO).is_err());
        assert!(Lock::take(&dir, Duration::from_millis(30)).is_err());
        // A try that failed and went away did not let the holder's lock go.
        assert!(Lock::take(&dir, Duration::ZERO).is_err(), "still held");
        drop(first);
        let second = Lock::take(&dir, Duration::ZERO).expect("free again");
        drop(second);
        assert!(path.is_file(), "the lock's file stays");
        // Twelve at once: one holder at a time, and every one gets its turn.
        let holding = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let threads: Vec<_> = (0..12)
            .map(|_| {
                let (dir, holding) = (dir.clone(), holding.clone());
                std::thread::spawn(move || {
                    use std::sync::atomic::Ordering;
                    let lock = Lock::take(&dir, Duration::from_secs(60)).expect("in turn");
                    let others = holding.fetch_add(1, Ordering::SeqCst);
                    std::thread::yield_now();
                    holding.fetch_sub(1, Ordering::SeqCst);
                    drop(lock);
                    others
                })
            })
            .collect();
        let overlaps: usize = threads
            .into_iter()
            .map(|t| t.join().expect("no panic"))
            .sum();
        assert_eq!(overlaps, 0, "two held the lock at once");
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            1,
            "only the lock's file"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The name is never replaced: a key that appears while this one is being written wins.
    #[test]
    fn writing_the_key_never_replaces_a_file_that_has_its_name() {
        let dir = scratch("no-replace");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE);
        write_new(&path, b"first").expect("written");
        let taken = write_new(&path, b"second").expect_err("taken");
        assert_eq!(taken.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&path).unwrap(), b"first");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no temporary");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_folder_under_the_keys_name_gives_no_key_and_is_left_alone() {
        let dir = scratch("folder");
        std::fs::create_dir_all(dir.join(FILE).join("kept")).unwrap();
        assert!(load_or_create(&dir).is_err());
        assert!(dir.join(FILE).join("kept").is_dir());
        assert!(set_aside(&dir).is_empty());
        // A folder that cannot be made (a file is in the way) gives none either.
        let blocked = scratch("blocked");
        std::fs::write(&blocked, b"a file").unwrap();
        assert!(load_or_create(&blocked.join(FOLDER)).is_err());
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_file(blocked);
    }

    #[test]
    fn the_folder_is_the_accounts_own_and_a_relative_variable_counts_as_not_set() {
        let abs = std::env::temp_dir();
        let with = |pairs: &[(&str, PathBuf)]| {
            let pairs: Vec<(String, OsString)> = pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone().into_os_string()))
                .collect();
            folder_from(move |name| {
                pairs
                    .iter()
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| v.clone())
            })
        };
        assert_eq!(with(&[]), None);
        let all = [
            ("LOCALAPPDATA", abs.join("local")),
            ("XDG_CONFIG_HOME", abs.join("xdg")),
            ("HOME", abs.join("home")),
        ];
        let expected = if cfg!(windows) {
            abs.join("local").join(FOLDER)
        } else if cfg!(target_os = "macos") {
            abs.join("home/Library/Application Support").join(FOLDER)
        } else {
            abs.join("xdg").join(FOLDER)
        };
        assert_eq!(with(&all), Some(expected));
        if cfg!(all(unix, not(target_os = "macos"))) {
            assert_eq!(
                with(&[("HOME", abs.join("home"))]),
                Some(abs.join("home/.config").join(FOLDER))
            );
        }
        let relative = [
            ("LOCALAPPDATA", PathBuf::from("local")),
            ("XDG_CONFIG_HOME", PathBuf::from("xdg")),
            ("HOME", PathBuf::from("home")),
        ];
        assert_eq!(with(&relative), None);
    }

    #[test]
    fn a_test_is_given_a_fixed_key_and_never_the_accounts() {
        assert_eq!(key(), Some([0x4B; 32]));
        FORCED.with(|f| f.set(Some(None)));
        assert_eq!(key(), None);
        assert!(key_or_why().is_err_and(|why| !why.is_empty()));
        FORCED.with(|f| f.set(Some(Some([1; 32]))));
        assert_eq!(key(), Some([1; 32]));
    }
}
