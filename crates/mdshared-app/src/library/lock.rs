//! One operating-system lock for writers sharing a library folder. The writer owns the
//! read, checks and writes, and holds the guard until they finish. The lock file stays in
//! the folder so every writer opens the same file. The system releases the lock on exit.

use crate::files;
use std::fs::File;
use std::io;
use std::path::Path;

/// Holds the write lock for one library folder until dropped. The lock is shared by the
/// coordinated order, opened-log and note writers. Group edits composed by an
/// application take it themselves, before the first read they depend on.
#[derive(Debug)]
#[must_use = "hold the lock until the library edits finish"]
pub struct LibraryLock {
    _file: File,
}

impl Drop for LibraryLock {
    fn drop(&mut self) {
        let _ = self._file.unlock();
    }
}

impl LibraryLock {
    pub(crate) fn for_update(dir: &Path) -> io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        Self::try_acquire(dir)
    }

    pub(crate) fn for_move(dir: &Path) -> io::Result<Self> {
        files::create_move_parents(dir)?;
        let new = dir
            .join(".library.lock")
            .symlink_metadata()
            .is_err_and(|error| error.kind() == io::ErrorKind::NotFound);
        let lock = Self::try_acquire(dir)?;
        if new {
            files::sync_move_directory(dir)?;
        }
        Ok(lock)
    }

    /// Tries to take the library's write lock without waiting for another writer. When
    /// the folder is busy, returns [`io::ErrorKind::WouldBlock`]. The caller can retry
    /// the whole edit once the lock is free. The library folder must already exist.
    ///
    /// Hold one guard across all group files involved in the same edit. Drop it before
    /// calling a library function that takes the lock itself. Leave `.library.lock` in
    /// place after use so no writers can lock different files for the same library.
    pub fn try_acquire(dir: &Path) -> io::Result<Self> {
        let path = dir.join(".library.lock");
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "The library lock is not a regular file.",
            )
        };
        match path.symlink_metadata() {
            Ok(meta) if !meta.is_file() => return Err(invalid()),
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let mut options = File::options();
        options.read(true).write(true).create(true).truncate(false);
        files::set_regular_open_flags(&mut options, false);
        let file = options.open(path)?;
        if !file.metadata()?.is_file() {
            return Err(invalid());
        }
        match file.try_lock() {
            Ok(()) => Ok(Self { _file: file }),
            Err(std::fs::TryLockError::WouldBlock) => Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "The library is busy. Try the edit again.",
            )),
            Err(e) => Err(e.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{order::Order, put, times};
    use std::fs;
    use std::time::{Duration, Instant, SystemTime};

    #[test]
    fn library_writers_see_the_same_lock_in_another_process_and_can_retry() {
        const DIR: &str = "MDSHARED_TEST_LOCKED_LIBRARY_DIR";
        if let Some(dir) = std::env::var_os(DIR) {
            let dir = std::path::PathBuf::from(dir);
            let note = dir.join("notes/Note.md");
            let group = dir.join("Group.md");
            let order = Order::default();
            assert_eq!(
                order
                    .write_merged_coordinated(&dir, &order)
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::WouldBlock
            );
            assert!(matches!(
                put::put_note_coordinated(&group, &[], &note, &dir),
                Err(put::CoordinatedPutError::Lock(error)) if error.kind() == io::ErrorKind::WouldBlock
            ));
            assert_eq!(
                times::record_open_coordinated(&dir, &note, SystemTime::UNIX_EPOCH)
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::WouldBlock
            );
            return;
        }
        let dir =
            std::env::temp_dir().join(format!("mdshared-library-lock-{}", std::process::id()));
        let note = dir.join("notes/Note.md");
        let group = dir.join("Group.md");
        fs::create_dir_all(note.parent().unwrap()).unwrap();
        fs::write(&note, "# Note\n").unwrap();
        fs::write(&group, "# Group\n").unwrap();
        let order = Order::default();
        order.write(&dir).unwrap();
        let lock = LibraryLock::try_acquire(&dir).unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .env(DIR, &dir)
            .args(["--exact", "library::lock::tests::library_writers_see_the_same_lock_in_another_process_and_can_retry"])
            .spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                child.wait().unwrap();
                panic!("library-lock child did not finish");
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(status.success(), "{status}");
        assert_eq!(fs::read_to_string(&group).unwrap(), "# Group\n");
        assert!(!dir.join(times::OPENED_FILE).exists());
        drop(lock);
        assert!(dir.join(".library.lock").is_file());
        order.write_merged_coordinated(&dir, &order).unwrap();
        put::put_note_coordinated(&group, &[], &note, &dir).unwrap();
        times::record_open_coordinated(&dir, &note, SystemTime::UNIX_EPOCH).unwrap();
        assert!(fs::read_to_string(&group).unwrap().contains("[Note]"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn legacy_writers_do_not_use_the_shared_lock_until_the_caller_opts_in() {
        let dir =
            std::env::temp_dir().join(format!("mdshared-legacy-writers-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let note = dir.join("note.txt");
        fs::write(&note, "# Note\n").unwrap();
        let group = dir.join("Group.md");
        fs::write(&group, "# Group\n").unwrap();
        let order = Order::default();
        let _guard = LibraryLock::try_acquire(&dir).unwrap();
        order.write(&dir).unwrap();
        order.write_merged(&dir, &order).unwrap();
        put::put_note(&group, &[], &note, &dir).unwrap();
        times::record_open(&dir, &note, SystemTime::UNIX_EPOCH).unwrap();
        assert_eq!(
            order.write_coordinated(&dir).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        drop(_guard);
        fs::remove_dir_all(dir).unwrap();
    }
}
