//! [`super`] on Unix: every folder and the file are opened relative to the folder before, by
//! name, with `openat` and `O_NOFOLLOW`, so no path is looked up twice and no link is crossed.
//! The library folder itself is reached the same way, from `/` down, one name at a time, so
//! the descriptor held is the folder its path names and not one a link put on the way
//! (review finding C9). The three calls the standard library does not make (`openat`,
//! `renameat`, `unlinkat`) are the `unsafe` here; everything done with a descriptor once it is
//! open is the library's.

use super::{TEMP_TRIES, read_at_most, temporary};
use std::ffi::{CString, OsStr, OsString};
use std::fs::{File, Metadata};
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Component, Path};

/// A folder inside the library, open.
pub(super) struct Folder {
    dir: OwnedFd,
}

fn c_name(name: &OsStr) -> io::Result<CString> {
    CString::new(name.as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a name with a NUL in it"))
}

/// Opens `name` in the folder `dir`, never through a link: `O_NOFOLLOW` is always added, and
/// `O_CLOEXEC`, so a program started meanwhile does not inherit the descriptor.
fn open_at(dir: &OwnedFd, name: &OsStr, flags: libc::c_int, mode: u32) -> io::Result<OwnedFd> {
    let name = c_name(name)?;
    let flags = flags | libc::O_NOFOLLOW | libc::O_CLOEXEC;
    // SAFETY: `dir` is an open descriptor for the length of the call, `name` is a
    // NUL-terminated string that outlives it, and the mode is passed as the unsigned int the
    // variadic call reads. The call returns a new descriptor or -1 and keeps neither pointer.
    let fd = unsafe { libc::openat(dir.as_raw_fd(), name.as_ptr(), flags, mode as libc::c_uint) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` was just returned by `openat` and is owned by nothing else.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// Renames `from` to `to`, both names in the folder `dir`. A link under `to` is replaced
/// itself, not followed.
fn rename_at(dir: &OwnedFd, from: &OsStr, to: &OsStr) -> io::Result<()> {
    let (from, to) = (c_name(from)?, c_name(to)?);
    // SAFETY: `dir` is an open descriptor and both names are NUL-terminated strings that
    // outlive the call, which keeps neither.
    let done =
        unsafe { libc::renameat(dir.as_raw_fd(), from.as_ptr(), dir.as_raw_fd(), to.as_ptr()) };
    if done == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Removes the file `name` from the folder `dir`; a link is removed itself.
fn unlink_at(dir: &OwnedFd, name: &OsStr) {
    if let Ok(name) = c_name(name) {
        // SAFETY: `dir` is an open descriptor and `name` a NUL-terminated string that outlives
        // the call, which keeps neither. The result is not needed: this only tidies up.
        unsafe { libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), 0) };
    }
}

/// Removes `name` from the folder `dir`: a file, or with `folder` an empty folder. A link under
/// a file's name is removed itself; one under a folder's name is refused.
fn remove_at(dir: &OwnedFd, name: &OsStr, folder: bool) -> io::Result<()> {
    let name = c_name(name)?;
    let flags = if folder { libc::AT_REMOVEDIR } else { 0 };
    // SAFETY: `dir` is an open descriptor and `name` a NUL-terminated string that outlives the
    // call, which keeps neither.
    let done = unsafe { libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), flags) };
    if done == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    // A name asked for as a folder that is not one (a link to a folder, or a file) is refused,
    // not removed as what it is now: asking what it is and then removing it are two calls, and
    // the name can be replaced by a plain file in between, which `unlinkat` would then take
    // (review finding A1). Windows removes a folder link by the handle it checked; Unix has no
    // such call, so here the link stays and undo says so.
    if folder && error.raw_os_error() == Some(libc::ENOTDIR) {
        return Err(io::Error::other(
            "not a folder: a link or a file has its name",
        ));
    }
    Err(error)
}

/// How a folder above the library folder is opened on the way down to it: only to look up the
/// next name in it. Linux has `O_PATH` for that, which needs no leave to read the folder (a
/// home folder that others may pass through but not list). Apple, FreeBSD and NetBSD use
/// `O_SEARCH`; platforms without it fall back to reading the folder.
#[cfg(any(target_os = "linux", target_os = "android"))]
const ON_THE_WAY: libc::c_int = libc::O_PATH;
#[cfg(any(target_vendor = "apple", target_os = "freebsd", target_os = "netbsd"))]
const ON_THE_WAY: libc::c_int = libc::O_SEARCH;
#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple",
    target_os = "freebsd",
    target_os = "netbsd"
)))]
const ON_THE_WAY: libc::c_int = libc::O_RDONLY;

/// Whether `before` and `after`, two looks at one open file, say nothing was written to it in
/// between: the same length, and the same times of its last change of content and of state.
fn unchanged(before: &Metadata, after: &Metadata) -> bool {
    (before.len(), before.mtime(), before.mtime_nsec())
        == (after.len(), after.mtime(), after.mtime_nsec())
        && (before.ctime(), before.ctime_nsec()) == (after.ctime(), after.ctime_nsec())
}

impl Folder {
    /// The folder at `path`, opened once to be the root of every later [`Folder::open`].
    ///
    /// `path` is the folder as the disk spelled it a moment ago (`canonicalize`), so it holds no
    /// link. It is not opened by that path, which would follow a link put in place of one of its
    /// folders since (review finding C9): `/` is opened, then each folder below it by name, with
    /// `O_NOFOLLOW` and `O_DIRECTORY`, so a link anywhere on the way is refused and the
    /// descriptor kept is the folder `path` names.
    pub(super) fn root(path: &Path) -> io::Result<File> {
        let mut parts = path.components();
        if parts.next() != Some(Component::RootDir) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the library folder is not an absolute path",
            ));
        }
        let names = parts
            .map(|part| match part {
                Component::Normal(name) => Ok(name),
                _ => Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "the library folder's path is not plain",
                )),
            })
            .collect::<io::Result<Vec<&OsStr>>>()?;
        let mut dir = OwnedFd::from(File::open("/")?);
        for (at, name) in names.iter().enumerate() {
            let how = if at + 1 == names.len() {
                libc::O_RDONLY
            } else {
                ON_THE_WAY
            };
            dir = open_at(&dir, name, how | libc::O_DIRECTORY, 0)?;
            let file = File::from(dir);
            if !file.metadata()?.is_dir() {
                return Err(io::Error::other("a link, or not a folder, is on the way"));
            }
            dir = OwnedFd::from(file);
        }
        Ok(File::from(dir))
    }

    /// The folder at `path`, opened by that path as a removal by path would reach it (following
    /// links on the way), for the removals of a signed record ([`super::remove_checked_at`]).
    pub(super) fn at(path: &Path) -> io::Result<Folder> {
        let dir = File::open(path)?;
        if !dir.metadata()?.is_dir() {
            return Err(io::Error::other("not a folder"));
        }
        Ok(Folder {
            dir: OwnedFd::from(dir),
        })
    }

    /// The file `name` in the folder, opened to be read: a plain file, never a link (that is
    /// refused by `O_NOFOLLOW`) and never a pipe that would wait (`O_NONBLOCK`).
    fn open_plain(&self, name: &OsStr) -> io::Result<File> {
        let file = File::from(open_at(
            &self.dir,
            name,
            libc::O_RDONLY | libc::O_NONBLOCK,
            0,
        )?);
        if !file.metadata()?.is_file() {
            return Err(io::Error::other("not a plain file"));
        }
        Ok(file)
    }

    pub(super) fn read(&self, name: &OsStr, max: u64) -> io::Result<Vec<u8>> {
        read_at_most(&mut self.open_plain(name)?, max)
    }

    /// Removes the file `name` only while it holds bytes `accept` takes, read through one open
    /// descriptor (review finding C8). `Ok(false)` when it does not, or when it did not stay
    /// the file that was read: written to while it was read (its length or its times moved),
    /// or no longer under the name (a save that wrote a new file and renamed it over this one).
    ///
    /// Unix removes by name only, so the last look at the name and the removal are two calls:
    /// a rename over the name in between them, a moment of two system calls, is not seen.
    pub(super) fn remove_checked(
        &self,
        name: &OsStr,
        max: u64,
        accept: &dyn Fn(&[u8]) -> bool,
    ) -> io::Result<bool> {
        self.remove_checked_handle(name, max, &|_, bytes| accept(bytes))
    }

    pub(super) fn remove_checked_handle(
        &self,
        name: &OsStr,
        max: u64,
        accept: &dyn Fn(&File, &[u8]) -> bool,
    ) -> io::Result<bool> {
        let mut file = self.open_plain(name)?;
        let before = file.metadata()?;
        let bytes = read_at_most(&mut file, max)?;
        super::before_removing();
        let after = file.metadata()?;
        if !accept(&file, &bytes) || !unchanged(&before, &after) {
            return Ok(false);
        }
        let now = self.open_plain(name)?.metadata()?;
        if (now.dev(), now.ino()) != (after.dev(), after.ino()) {
            return Ok(false);
        }
        remove_at(&self.dir, name, false)?;
        self.sync();
        Ok(true)
    }

    /// The folder `steps` below `root`, each step a folder's name, none of them a link.
    pub(super) fn open(root: &File, steps: &[OsString]) -> io::Result<Folder> {
        let mut dir = OwnedFd::from(root.try_clone()?);
        for step in steps {
            dir = open_at(&dir, step, libc::O_RDONLY | libc::O_DIRECTORY, 0)?;
        }
        Ok(Folder { dir })
    }

    /// Writes `bytes` to a file just made under `name`, and takes the file away again when
    /// they cannot all be written.
    fn fill(&self, made: OwnedFd, name: &OsStr, bytes: &[u8], mode: Option<u32>) -> io::Result<()> {
        let mut file = File::from(made);
        let written = file
            .write_all(bytes)
            .and_then(|()| match mode {
                // What the process's umask took off the mode is put back.
                Some(mode) => file.set_permissions(std::fs::Permissions::from_mode(mode)),
                None => Ok(()),
            })
            .and_then(|()| file.sync_all());
        if written.is_err() {
            unlink_at(&self.dir, name);
        }
        written
    }

    /// Syncs the folder, so the new name is on the disk; a failure of this is not one of the
    /// write.
    fn sync(&self) {
        if let Ok(dir) = self.dir.try_clone() {
            let _ = File::from(dir).sync_all();
        }
    }

    pub(super) fn remove(&self, name: &OsStr, folder: bool) -> io::Result<()> {
        remove_at(&self.dir, name, folder)?;
        self.sync();
        Ok(())
    }

    pub(super) fn create_new(&self, name: &OsStr, bytes: &[u8]) -> io::Result<()> {
        let flags = libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL;
        let made = open_at(&self.dir, name, flags, 0o666)?;
        self.fill(made, name, bytes, None)?;
        self.sync();
        Ok(())
    }

    pub(super) fn replace(
        &self,
        name: &OsStr,
        bytes: &[u8],
        check: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        // Opened only to ask what it is; `O_NONBLOCK` so a pipe under the name does not wait.
        let old = File::from(open_at(
            &self.dir,
            name,
            libc::O_RDONLY | libc::O_NONBLOCK,
            0,
        )?);
        let meta = old.metadata()?;
        if !meta.is_file() {
            return Err(io::Error::other("not a plain file"));
        }
        if meta.permissions().readonly() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the file is read-only",
            ));
        }
        let mode = meta.permissions().mode() & 0o777;
        let flags = libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL;
        let mut last = io::Error::from(io::ErrorKind::AlreadyExists);
        for attempt in 0..TEMP_TRIES {
            let temp = temporary(name, attempt);
            let made = match open_at(&self.dir, &temp, flags, mode) {
                Ok(made) => made,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    last = e;
                    continue;
                }
                Err(e) => return Err(e),
            };
            self.fill(made, &temp, bytes, Some(mode))?;
            if let Err(e) = check().and_then(|()| rename_at(&self.dir, &temp, name)) {
                unlink_at(&self.dir, &temp);
                return Err(e);
            }
            self.sync();
            return Ok(());
        }
        Err(last)
    }
}
