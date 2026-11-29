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
//!   (mode 0600, in a folder of mode 0700), holding the key in hex. Not the Keychain: it is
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
//! A key file that is there and does not hold a key (cut short, edited, protected by another
//! account) is set aside as `runs.key.bad` and a new key is made: the records signed with the
//! lost key are no longer undone, and new runs are signed with the new one. A file that cannot
//! be read at all (the disk refuses) is left alone and there is no key for now, so a passing
//! fault never replaces a good key.
//!
//! Deliberately not here: what is signed and how (`seal`), and any way to export, rotate or
//! share the key between computers.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[cfg(windows)]
mod windows;

/// The signing key.
pub(super) type Key = [u8; 32];

/// The folder of the key, in the account's own folder for settings.
const FOLDER: &str = "mdshared";
const FILE: &str = "runs.key";
/// Where a key file that held no key is put, so that nothing is deleted for good.
const SET_ASIDE: &str = "runs.key.bad";
/// A key file of more than this is not one of ours.
const FILE_MAX: u64 = 4096;

/// The key once it was read or made, so the disk and the system are asked once a process.
static KEY: Mutex<Option<Key>> = Mutex::new(None);

#[cfg(test)]
thread_local! {
    /// What [`key`] gives on this thread in a test: a fixed key unless the test sets another, so
    /// that no test reads or writes the key of whoever runs the tests. `None` asks the disk.
    pub(super) static FORCED: std::cell::Cell<Option<Option<Key>>> =
        const { std::cell::Cell::new(Some(Some([0x4B; 32]))) };
}

/// The account's key, read or made on first use; `None` when there is none to be had now.
pub(super) fn key() -> Option<Key> {
    #[cfg(test)]
    if let Some(forced) = FORCED.with(std::cell::Cell::get) {
        return forced;
    }
    let mut kept = KEY.lock().unwrap_or_else(|e| e.into_inner());
    if kept.is_none() {
        *kept =
            folder_from(|name| std::env::var_os(name)).and_then(|dir| load_or_create(&dir).ok());
    }
    *kept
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
    let path = dir.join(FILE);
    match read(&path)? {
        Stored::Key(key) => return Ok(key),
        Stored::Corrupt => {
            let aside = dir.join(SET_ASIDE);
            let _ = std::fs::remove_file(&aside);
            std::fs::rename(&path, &aside)?;
        }
        Stored::Absent => {}
    }
    make_folder(dir)?;
    let mut key = [0u8; 32];
    random(&mut key)?;
    if key == [0u8; 32] {
        return Err(io::Error::other("the system gave no random bytes"));
    }
    match write_new(&path, &wrap(&key)?) {
        Ok(()) => {}
        // Another process made the key at the same moment: its key is the account's.
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    // What the file holds is the key, whoever wrote it.
    match read(&path)? {
        Stored::Key(key) => Ok(key),
        _ => Err(io::Error::other("the key could not be read back")),
    }
}

fn read(path: &Path) -> io::Result<Stored> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Stored::Absent),
        Err(e) => return Err(e),
    };
    // A link or a folder under the key's name is not followed and not moved away.
    if !meta.is_file() {
        return Err(io::Error::other("the key's name is not a file"));
    }
    if meta.len() > FILE_MAX {
        return Ok(Stored::Corrupt);
    }
    let bytes = std::fs::read(path)?;
    keep_private(path, &meta);
    Ok(unwrap(&bytes)
        .filter(|key| key != &[0u8; 32])
        .map_or(Stored::Corrupt, Stored::Key))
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
/// process's own with mode 0600 from the start, then linked to the real name, which fails when
/// the name was taken meanwhile.
#[cfg(unix)]
fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let temp = path.with_file_name(format!("{FILE}.{}.new", std::process::id()));
    let _ = std::fs::remove_file(&temp);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)?;
    let done = file
        .write_all(bytes)
        .and_then(|()| file.sync_all())
        .and_then(|()| std::fs::hard_link(&temp, path));
    let _ = std::fs::remove_file(&temp);
    done
}

/// Writes the key's file only when the name is free ([`crate::files::create_new`]). The folder's
/// access list is the account's, and the bytes are protected besides.
#[cfg(not(unix))]
fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    crate::files::create_new(path, bytes)
}

#[cfg(windows)]
fn random(out: &mut Key) -> io::Result<()> {
    windows::random(out)
}

#[cfg(windows)]
fn wrap(key: &Key) -> io::Result<Vec<u8>> {
    windows::protect(key)
}

#[cfg(windows)]
fn unwrap(bytes: &[u8]) -> Option<Key> {
    windows::unprotect(bytes)?.try_into().ok()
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

#[cfg(not(windows))]
fn unwrap(bytes: &[u8]) -> Option<Key> {
    super::seal::unhex(std::str::from_utf8(bytes).ok()?.trim_end())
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
        // No temporary is left beside it.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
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
            assert_eq!(std::fs::read(dir.join(SET_ASIDE)).unwrap(), nonsense);
            assert_eq!(load_or_create(&dir).expect("the same key"), key, "case {i}");
            // A second bad file takes the place of the first one set aside.
            std::fs::write(dir.join(FILE), b"again").unwrap();
            assert_ne!(load_or_create(&dir).expect("a third key"), key, "case {i}");
            assert_eq!(std::fs::read(dir.join(SET_ASIDE)).unwrap(), b"again");
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn a_folder_under_the_keys_name_gives_no_key_and_is_left_alone() {
        let dir = scratch("folder");
        std::fs::create_dir_all(dir.join(FILE).join("kept")).unwrap();
        assert!(load_or_create(&dir).is_err());
        assert!(dir.join(FILE).join("kept").is_dir());
        assert!(!dir.join(SET_ASIDE).exists());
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
        FORCED.with(|f| f.set(Some(Some([1; 32]))));
        assert_eq!(key(), Some([1; 32]));
    }
}
