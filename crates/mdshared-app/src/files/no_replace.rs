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
    move_file(from, to, 0)
}

/// Replaces a move's published file with the same write-through request.
#[cfg(all(windows, feature = "full"))]
pub(super) fn replace(from: &Path, to: &Path) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::MOVEFILE_REPLACE_EXISTING;
    move_file(from, to, MOVEFILE_REPLACE_EXISTING)
}

#[cfg(all(test, windows, feature = "full"))]
thread_local! {
    pub(super) static LAST_MOVE_FLAGS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

#[cfg(windows)]
fn move_file(from: &Path, to: &Path, flags: u32) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW};
    let wide = |path: &Path| -> io::Result<Vec<u16>> {
        let mut units: Vec<u16> = verbatim(path)?.as_os_str().encode_wide().collect();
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
    let flags = flags | MOVEFILE_WRITE_THROUGH;
    #[cfg(all(test, feature = "full"))]
    LAST_MOVE_FLAGS.set(flags);
    // SAFETY: both arguments are NUL-terminated UTF-16 strings that live across the call, and
    // the call reads the two strings and nothing else of ours.
    let moved = unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), flags) };
    if moved != 0 {
        return Ok(());
    }
    answer(io::Error::last_os_error())
}

/// Whether the system's error `code` says that this system or this file system has no rename
/// that refuses a taken name, and nothing else (review of toolkit #369, finding 2): every other
/// error, a bad parameter or a path too long among them, is a real failure and is given as
/// it came, not hidden behind the next way.
///
/// - Windows: `ERROR_INVALID_FUNCTION` and `ERROR_NOT_SUPPORTED`, what a file system or a
///   share that cannot do the move says.
/// - Linux: `EINVAL` (the documented answer of `renameat2` for a flag the file system does not
///   take; for a file's rename its other causes, a folder moved into itself, cannot be),
///   `ENOSYS` (a kernel before 3.15) and `EOPNOTSUPP`.
/// - macOS: `ENOTSUP` (the documented answer of `renamex_np` for a flag the file system does
///   not take) and `ENOSYS`; not `EINVAL`.
#[cfg(any(
    windows,
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    target_os = "macos"
))]
fn not_supported(code: i32) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED};
        u32::try_from(code).is_ok_and(|c| c == ERROR_INVALID_FUNCTION || c == ERROR_NOT_SUPPORTED)
    }
    #[cfg(target_os = "linux")]
    {
        matches!(code, libc::EINVAL | libc::ENOSYS | libc::EOPNOTSUPP)
    }
    #[cfg(target_os = "macos")]
    {
        matches!(code, libc::ENOTSUP | libc::ENOSYS)
    }
}

/// The answer of [`rename`] for the system's error: [`unsupported`] when it says there is no
/// such rename here ([`not_supported`]), the error as it came otherwise.
#[cfg(any(
    windows,
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    target_os = "macos"
))]
fn answer(error: io::Error) -> io::Result<()> {
    match error.raw_os_error() {
        Some(code) if not_supported(code) => Err(unsupported()),
        _ => Err(error),
    }
}

/// `path` as the system's own calls take it, written as the standard library writes a long one
/// (review of toolkit #369, finding 13). A path whose whole form is shorter than 248 UTF-16
/// units goes as it was given, so the system reads it as it reads every path: trailing dots and
/// spaces of a name dropped, `.` and `..` resolved, a relative path against the current folder.
/// A longer one is made whole first by the system (`GetFullPathNameW`, which does the same
/// reading), and only then given the `\\?\` form (`\\?\UNC\` for a share), which lifts the
/// old limit of 260 characters and is read as it is written. The UTF-16 units are kept as they
/// are, a name that is not valid Unicode included. A path already in that form, or a device
/// path (`\\.\`), goes as it was. A path the system cannot make whole (empty, say) is the
/// system's error: it is not given as it was, which would leave the system to read it some
/// other way (review of toolkit #371, finding 10).
#[cfg(windows)]
fn verbatim(path: &Path) -> io::Result<std::path::PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    /// The standard library's threshold: a folder's path must leave room for an 8.3 name.
    const LONG: usize = 248;
    let starts = |units: &[u16], with: &str| {
        let with: Vec<u16> = with.encode_utf16().collect();
        units.starts_with(&with)
    };
    let given: Vec<u16> = path.as_os_str().encode_wide().collect();
    if starts(&given, r"\\?\") || starts(&given, r"\\.\") {
        return Ok(path.to_path_buf());
    }
    let whole = std::path::absolute(path)?;
    let whole: Vec<u16> = whole.as_os_str().encode_wide().collect();
    if whole.len() < LONG {
        return Ok(path.to_path_buf());
    }
    let mut out: Vec<u16>;
    if starts(&whole, r"\\?\") || starts(&whole, r"\\.\") {
        out = whole;
    } else if starts(&whole, r"\\") {
        out = r"\\?\UNC\".encode_utf16().collect();
        out.extend_from_slice(whole.get(2..).unwrap_or_default());
    } else if whole.get(1) == Some(&u16::from(b':')) {
        out = r"\\?\".encode_utf16().collect();
        out.extend_from_slice(&whole);
    } else {
        return Ok(path.to_path_buf());
    }
    Ok(std::path::PathBuf::from(OsString::from_wide(&out)))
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
    answer(io::Error::last_os_error())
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
    answer(io::Error::last_os_error())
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

    /// Review of toolkit #369, finding 2: only the system's "not supported here" answers make
    /// the rename unsupported; a bad parameter, a path too long, a refused permission are
    /// failures of their own and are given as they came.
    #[cfg(any(
        windows,
        all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ),
        target_os = "macos"
    ))]
    #[test]
    fn only_a_not_supported_answer_falls_back_to_the_next_way() {
        let kind = |code: i32| match answer(io::Error::from_raw_os_error(code)) {
            Err(e) => e.kind(),
            Ok(()) => panic!("an error is not a rename"),
        };
        #[cfg(windows)]
        {
            // ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED.
            for code in [1, 50] {
                assert_eq!(kind(code), io::ErrorKind::Unsupported, "{code}");
            }
            // ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, ERROR_FILENAME_EXCED_RANGE,
            // ERROR_SHARING_VIOLATION.
            for code in [5, 87, 206, 32] {
                assert_ne!(kind(code), io::ErrorKind::Unsupported, "{code}");
            }
        }
        #[cfg(target_os = "linux")]
        {
            for code in [libc::EINVAL, libc::ENOSYS, libc::EOPNOTSUPP] {
                assert_eq!(kind(code), io::ErrorKind::Unsupported, "{code}");
            }
            for code in [libc::EACCES, libc::EPERM, libc::ENAMETOOLONG, libc::EIO] {
                assert_ne!(kind(code), io::ErrorKind::Unsupported, "{code}");
            }
        }
        #[cfg(target_os = "macos")]
        {
            for code in [libc::ENOTSUP, libc::ENOSYS] {
                assert_eq!(kind(code), io::ErrorKind::Unsupported, "{code}");
            }
            for code in [libc::EINVAL, libc::EACCES, libc::EPERM, libc::ENAMETOOLONG] {
                assert_ne!(kind(code), io::ErrorKind::Unsupported, "{code}");
            }
        }
    }

    /// Windows: a path whose whole form is long is given in its `\\?\` form, made whole by the
    /// system first (relative, `.` and `..` resolved, a share's form); a short one as it was,
    /// so the system reads it as it reads every path (review of toolkit #369, finding 13).
    #[cfg(windows)]
    #[test]
    fn only_a_long_path_is_written_in_its_verbatim_form() {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        let long = "a".repeat(250);
        assert_eq!(
            verbatim(Path::new(&format!(r"C:\x\{long}\b.md"))).unwrap(),
            std::path::PathBuf::from(format!(r"\\?\C:\x\{long}\b.md"))
        );
        assert_eq!(
            verbatim(Path::new(&format!("C:/x/./y/../{long}/b.md"))).unwrap(),
            std::path::PathBuf::from(format!(r"\\?\C:\x\{long}\b.md"))
        );
        assert_eq!(
            verbatim(Path::new(&format!(r"\\server\share\{long}\b.md"))).unwrap(),
            std::path::PathBuf::from(format!(r"\\?\UNC\server\share\{long}\b.md"))
        );
        // The system drops a trailing dot of a name in a long path as in a short one.
        assert_eq!(
            verbatim(Path::new(&format!(r"C:\x\{long}\b.md."))).unwrap(),
            std::path::PathBuf::from(format!(r"\\?\C:\x\{long}\b.md"))
        );
        // A long relative path is made whole against the current folder.
        let relative = verbatim(Path::new(&format!(r"{long}\b.md"))).unwrap();
        assert!(
            relative.to_string_lossy().starts_with(r"\\?\"),
            "{relative:?}"
        );
        // A share's name that is not valid Unicode keeps its units.
        let mut units: Vec<u16> = r"\\server\sh".encode_utf16().collect();
        units.push(0xD800);
        units.extend(format!(r"re\{long}\b.md").encode_utf16());
        let odd = std::path::PathBuf::from(std::ffi::OsString::from_wide(&units));
        let wide: Vec<u16> = verbatim(&odd).unwrap().as_os_str().encode_wide().collect();
        assert!(wide.contains(&0xD800), "{:?}", verbatim(&odd));
        // Short paths, and paths already in a verbatim or device form, go as they were.
        for kept in [
            r"C:\a\b.md",
            r"C:\a\b.md.",
            r"a\b.md",
            r"C:\a\..\b.md",
            r"\\server\share\b.md",
            r"\\?\C:\a\b.md",
            r"\\.\pipe\x",
        ] {
            assert_eq!(
                verbatim(Path::new(kept)).unwrap(),
                std::path::PathBuf::from(kept)
            );
        }
    }

    /// Windows: a path the system cannot make whole is the system's error, not a path given as
    /// it was (review of toolkit #371, finding 10).
    #[cfg(windows)]
    #[test]
    fn a_path_the_system_cannot_make_whole_is_an_error() {
        assert!(verbatim(Path::new("")).is_err());
        assert!(rename(Path::new("a.part"), Path::new("")).is_err());
    }
}
