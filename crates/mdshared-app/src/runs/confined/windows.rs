//! [`super`] on Windows: the folders from the library down are each opened as themselves, checked
//! not to be links, and held so that nobody can rename, remove or replace them until the write
//! is done. Everything here is the standard library's; there is no `unsafe`.

use super::{TEMP_TRIES, temporary};
use std::ffi::{OsStr, OsString};
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

/// A folder inside the library, with every folder from the library down to it held open.
pub(super) struct Folder {
    /// Where the folder is. The path stays true while `_held` lives.
    at: PathBuf,
    /// The library folder and each folder below it, open with no leave to delete: a folder
    /// held so cannot be renamed or removed, so no link can be put in its place.
    _held: Vec<File>,
}

/// Opens the folder `dir` as itself (a link is opened, not followed) for as long as the handle
/// lives, sharing reads and writes but not deletion, and refuses anything that is not a plain
/// folder. It asks to read the folder: an open that asks for nothing but attributes takes no
/// part in sharing, and would hold nothing.
fn hold(dir: &Path) -> io::Result<File> {
    let held = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir)?;
    let attributes = held.metadata()?.file_attributes();
    if attributes & FILE_ATTRIBUTE_DIRECTORY == 0 || attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
    {
        return Err(io::Error::other("a link, or not a folder"));
    }
    Ok(held)
}

impl Folder {
    /// The folder `steps` below `root`, each step a folder's name, none of them a link.
    pub(super) fn open(root: &Path, steps: &[OsString]) -> io::Result<Folder> {
        let mut at = root.to_path_buf();
        let mut held = vec![hold(&at)?];
        for step in steps {
            at.push(step);
            held.push(hold(&at)?);
        }
        Ok(Folder { at, _held: held })
    }

    /// A new file in the folder. A link under the name, even one that leads nowhere, is a
    /// name that is taken: the file is opened as itself, never through it.
    fn new_file(&self, name: &OsStr) -> io::Result<(File, PathBuf)> {
        let path = self.at.join(name);
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&path)?;
        Ok((file, path))
    }

    pub(super) fn create_new(&self, name: &OsStr, bytes: &[u8]) -> io::Result<()> {
        let (mut file, path) = self.new_file(name)?;
        let written = file.write_all(bytes).and_then(|()| file.sync_all());
        drop(file);
        if written.is_err() {
            let _ = std::fs::remove_file(&path);
        }
        written
    }

    pub(super) fn replace(&self, name: &OsStr, bytes: &[u8]) -> io::Result<()> {
        let path = self.at.join(name);
        let meta = std::fs::symlink_metadata(&path)?;
        if !meta.is_file() {
            return Err(io::Error::other("not a plain file"));
        }
        if meta.permissions().readonly() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("the file is read-only: {}", path.display()),
            ));
        }
        let mut last = io::Error::from(io::ErrorKind::AlreadyExists);
        for attempt in 0..TEMP_TRIES {
            let (mut file, temp) = match self.new_file(&temporary(name, attempt)) {
                Ok(made) => made,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    last = e;
                    continue;
                }
                Err(e) => return Err(e),
            };
            let written = file.write_all(bytes).and_then(|()| file.sync_all());
            drop(file);
            // The rename takes the place of whatever has the name: were it a link by now, the
            // link is what goes, not the file it leads to.
            let done = written.and_then(|()| std::fs::rename(&temp, &path));
            if done.is_err() {
                let _ = std::fs::remove_file(&temp);
            }
            return done;
        }
        Err(last)
    }
}
