//! The three system calls a bundle's installation needs that `std` does not offer. Each takes
//! paths and gives a plain answer; nothing else is here.

use std::ffi::CString;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

fn c_path(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))
}

/// Exchanges what is at `a` and at `b` in one step. Both must exist, on one volume.
pub(super) fn swap(a: &Path, b: &Path) -> io::Result<()> {
    let (a, b) = (c_path(a)?, c_path(b)?);
    // SAFETY: both are live NUL-terminated pathnames, which the call only reads.
    let status = unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) };
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Whether the volume `path` is on is mounted read-only. False when the system cannot say.
pub(crate) fn read_only_volume(path: &Path) -> bool {
    let Ok(path) = c_path(path) else {
        return false;
    };
    let mut info = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: path is a live NUL-terminated pathname and info has room for one statfs.
    if unsafe { libc::statfs(path.as_ptr(), info.as_mut_ptr()) } != 0 {
        return false;
    }
    // SAFETY: a statfs that returned 0 has filled the structure.
    let info = unsafe { info.assume_init() };
    info.f_flags & libc::MNT_RDONLY as u32 != 0
}

/// Removes the extended attribute `name` of `path` itself (not of what a link names). Not
/// having it is no error.
pub(super) fn remove_attribute(path: &Path, name: &str) -> io::Result<()> {
    let path = c_path(path)?;
    let name = CString::new(name).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    // SAFETY: both are live NUL-terminated strings, which the call only reads.
    let status = unsafe { libc::removexattr(path.as_ptr(), name.as_ptr(), libc::XATTR_NOFOLLOW) };
    if status == 0 {
        return Ok(());
    }
    let e = io::Error::last_os_error();
    if e.raw_os_error() == Some(libc::ENOATTR) {
        Ok(())
    } else {
        Err(e)
    }
}
