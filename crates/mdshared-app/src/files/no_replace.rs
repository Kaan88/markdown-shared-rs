//! A rename that never replaces a file: the last step of [`super::create_new`], which puts a
//! finished temporary under its name only while nothing has that name, in one step the file
//! system takes (review of mdedit #51, finding 1).
//!
//! - **Windows:** `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING`, which fails when the name
//!   is taken, on every file system Windows writes to (FAT and exFAT included). A path long
//!   enough to need it is given in its `\\?\` form.
//! - **Linux:** `renameat2` with `RENAME_NOREPLACE`, made as a system call so that no C library
//!   of a given age is needed to load the program (the call is in glibc only from 2.28). Linux
//!   3.15 and later have it on ext4, XFS, Btrfs, tmpfs and most others; a file system without
//!   it says `EINVAL`.
//! - **macOS:** `renamex_np` with `RENAME_EXCL` (APFS and HFS+).
//!
//! Where the system or the file system cannot do it, the answer is
//! [`io::ErrorKind::Unsupported`], and the caller tries the next way (a hard link). Deliberately
//! not here: the temporary, the checks before the rename and the clean-up, which are
//! [`super::create_new`]'s.

use std::io;
use std::path::Path;

/// What is said when this system or this file system has no rename that refuses a taken name.
fn unsupported() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "this file system has no rename that refuses a taken name",
    )
}

/// Renames the file `from` to `to` only when nothing has the name `to`.
/// [`io::ErrorKind::AlreadyExists`] when the name is taken (and nothing changed);
/// [`io::ErrorKind::Unsupported`] when there is no such rename here; any other error as the
/// system gave it.
#[cfg(windows)]
pub(super) fn rename(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{
        ERROR_FILENAME_EXCED_RANGE, ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER,
        ERROR_NOT_SUPPORTED,
    };
    use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW};
    let wide = |path: &Path| -> io::Result<Vec<u16>> {
        let mut units: Vec<u16> = verbatim(path).as_os_str().encode_wide().collect();
        if units.contains(&0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a path holds a NUL character",
            ));
        }
        units.push(0);
        Ok(units)
    };
    let (from, to) = (wide(from)?, wide(to)?);
    // SAFETY: both arguments are NUL-terminated UTF-16 strings that live across the call, and
    // the flags ask for no replace: the call reads the two strings and nothing else of ours.
    let moved = unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH) };
    if moved != 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    let code = error.raw_os_error().and_then(|c| u32::try_from(c).ok());
    match code {
        Some(
            ERROR_INVALID_FUNCTION
            | ERROR_INVALID_PARAMETER
            | ERROR_NOT_SUPPORTED
            | ERROR_FILENAME_EXCED_RANGE,
        ) => Err(unsupported()),
        _ => Err(error),
    }
}

/// `path` in its `\\?\` form when it is absolute and can be written so, which lifts the old
/// limit of 260 characters on a path; as it was otherwise (a relative path, one already in
/// that form, or one with a `..` in it, which that form would not resolve).
#[cfg(windows)]
fn verbatim(path: &Path) -> std::path::PathBuf {
    use std::path::{Component, Prefix};
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return path.to_path_buf();
    };
    let mut out = match prefix.kind() {
        Prefix::Disk(letter) => format!(r"\\?\{}:", char::from(letter)),
        Prefix::UNC(server, share) => format!(
            r"\\?\UNC\{}\{}",
            server.to_string_lossy(),
            share.to_string_lossy()
        ),
        _ => return path.to_path_buf(),
    };
    if !matches!(components.next(), Some(Component::RootDir)) {
        return path.to_path_buf();
    }
    let mut any = false;
    for component in components {
        match component {
            Component::Normal(name) => match name.to_str() {
                Some(name) => {
                    out.push('\\');
                    out.push_str(name);
                    any = true;
                }
                None => return path.to_path_buf(),
            },
            Component::CurDir => {}
            _ => return path.to_path_buf(),
        }
    }
    if !any {
        return path.to_path_buf();
    }
    std::path::PathBuf::from(out)
}

/// The C string of a path, or `InvalidInput` when it holds a NUL byte.
#[cfg(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    target_os = "macos"
))]
fn c_path(path: &Path) -> io::Result<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a path holds a NUL character"))
}

/// [`rename`] on Linux: `renameat2(RENAME_NOREPLACE)`.
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
pub(super) fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let (from, to) = (c_path(from)?, c_path(to)?);
    // SAFETY: the system call takes two folder descriptors (the current folder's stand-in),
    // two NUL-terminated paths that live across the call, and a flag word; it reads the paths
    // and writes nothing of ours.
    let done = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if done == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::EINVAL | libc::ENOSYS | libc::EOPNOTSUPP) => Err(unsupported()),
        _ => Err(error),
    }
}

/// [`rename`] on macOS: `renamex_np(RENAME_EXCL)`.
#[cfg(target_os = "macos")]
pub(super) fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let (from, to) = (c_path(from)?, c_path(to)?);
    // SAFETY: two NUL-terminated paths that live across the call and a flag word; the call
    // reads the paths and writes nothing of ours.
    let done = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) };
    if done == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::EINVAL | libc::ENOTSUP | libc::ENOSYS) => Err(unsupported()),
        _ => Err(error),
    }
}

/// [`rename`] elsewhere: none, so the caller tries a hard link.
#[cfg(not(any(
    windows,
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    target_os = "macos"
)))]
pub(super) fn rename(_from: &Path, _to: &Path) -> io::Result<()> {
    Err(unsupported())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mdshared-no-replace-{}-{label}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The rename refuses a taken name and leaves both files as they were; a free name takes
    /// the file. Where the system has no such rename, it says so and changes nothing.
    #[test]
    fn the_rename_refuses_a_taken_name_and_takes_a_free_one() {
        let dir = scratch("rename");
        let from = dir.join("from.part");
        let taken = dir.join("taken.md");
        std::fs::write(&from, "new").unwrap();
        std::fs::write(&taken, "theirs").unwrap();
        match rename(&from, &taken) {
            Err(e) if e.kind() == io::ErrorKind::Unsupported => {
                assert_eq!(std::fs::read(&taken).unwrap(), b"theirs");
                let _ = std::fs::remove_dir_all(&dir);
                return;
            }
            Err(e) => assert_eq!(e.kind(), io::ErrorKind::AlreadyExists, "{e}"),
            Ok(()) => panic!("the taken name was replaced"),
        }
        assert_eq!(std::fs::read(&taken).unwrap(), b"theirs");
        assert_eq!(std::fs::read(&from).unwrap(), b"new");
        let free = dir.join("free.md");
        rename(&from, &free).unwrap();
        assert_eq!(std::fs::read(&free).unwrap(), b"new");
        assert!(!from.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Windows: a path past 260 characters is given in its `\\?\` form, and one that cannot be
    /// (relative, or with `..`) as it was.
    #[cfg(windows)]
    #[test]
    fn a_long_absolute_path_is_written_in_its_verbatim_form() {
        assert_eq!(
            verbatim(Path::new(r"C:\a\b.md")),
            std::path::PathBuf::from(r"\\?\C:\a\b.md")
        );
        assert_eq!(
            verbatim(Path::new("C:/a/./b.md")),
            std::path::PathBuf::from(r"\\?\C:\a\b.md")
        );
        assert_eq!(
            verbatim(Path::new(r"\\server\share\b.md")),
            std::path::PathBuf::from(r"\\?\UNC\server\share\b.md")
        );
        for kept in [r"a\b.md", r"C:\a\..\b.md", r"\\?\C:\a\b.md", r"C:\"] {
            assert_eq!(verbatim(Path::new(kept)), std::path::PathBuf::from(kept));
        }
    }
}
