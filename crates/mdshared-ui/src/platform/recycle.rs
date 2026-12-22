//! The Recycle Bin (D-046): one file put in the system's bin, and the question whether a file's
//! drive has one. Built only with the feature `recycle`.
//!
//! Each system has its own way in: the shell on Windows (`shell`), the Finder on macOS
//! (`finder`), the Trash folder of the home on Linux and the like (`freedesktop`). None of them
//! ever deletes a file that the bin does not take.
//!
//! Deliberately not here: folders, several files at once, listing the bin, and taking a file out
//! of it again.
//!
//! Nothing here runs at start: the question is asked when a plan offers the box, and the bin is
//! used by a write the owner asked for.

use std::path::Path;

#[cfg(any(test, target_os = "macos"))]
mod finder;
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
mod freedesktop;
#[cfg(windows)]
mod shell;

/// Why a file cannot be put in the Recycle Bin, as the plan card says it (mdedit's plan 5.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BinRefusal {
    /// The file is not on a local fixed drive: on a network share or a removable drive a
    /// "recycle" may become a delete or an error, so the box is not offered there.
    NoBin,
    /// The system has no bin to offer here, and why.
    Unavailable(String),
}

impl BinRefusal {
    /// The reason in the card's words.
    pub fn text(&self) -> String {
        match self {
            BinRefusal::NoBin => "This drive has no Recycle Bin".to_string(),
            BinRefusal::Unavailable(why) => {
                format!("The Recycle Bin is not available here: {why}")
            }
        }
    }
}

/// Why `path` cannot go to the Recycle Bin; `None` when it can. It reads the disk and the
/// system's settings and changes nothing.
pub fn recycle_refusal(path: &Path) -> Option<BinRefusal> {
    if !path.is_absolute() {
        return Some(BinRefusal::Unavailable(
            "the file's place on disk is not known".to_string(),
        ));
    }
    imp::refusal(path)
}

/// Puts the file at `path` in the Recycle Bin. `Err` says why it did not go; the file is then
/// where it was. (On Linux a network drive may lose the answer to a move that took place: the
/// text then says to look in the Trash.) Only a regular file is taken, and only where [`recycle_refusal`] has nothing
/// against it. It returns once the file is no longer at `path`.
pub fn recycle(path: &Path) -> Result<(), String> {
    if let Some(no) = recycle_refusal(path) {
        return Err(match no {
            BinRefusal::NoBin => "this drive has no Recycle Bin".to_string(),
            BinRefusal::Unavailable(why) => why,
        });
    }
    let meta = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("it is not a file".to_string());
    }
    let owned = path.to_path_buf();
    // A thread of its own, every time: on Windows the call needs COM started in one way, and the
    // caller's thread may have started it in another. A new thread has not started it at all.
    let worker = std::thread::Builder::new()
        .name("recycle".to_string())
        .spawn(move || imp::send(&owned))
        .map_err(|e| format!("the system could not be asked: {e}"))?;
    worker
        .join()
        .map_err(|_| "the system's Recycle Bin call failed".to_string())??;
    if path.symlink_metadata().is_ok() {
        return Err("it is still where it was".to_string());
    }
    Ok(())
}

/// Why a file of `len` bytes cannot go to a Recycle Bin that holds `max_mb` megabytes (Windows'
/// `MaxCapacity`, a drive's own setting): Windows deletes a file larger than its bin at once,
/// and the call still succeeds (audit 4, D4). `None` when it fits, or when no size is set.
#[cfg(any(test, windows))]
fn larger_than_bin(len: u64, max_mb: Option<u32>) -> Option<String> {
    let mb = max_mb?;
    (len > u64::from(mb).saturating_mul(1024 * 1024))
        .then(|| format!("the file is larger than this drive's Recycle Bin, which holds {mb} MB"))
}

/// Opens the Recycle Bin in the file manager. Windows only; elsewhere it does nothing and says
/// so with false.
pub fn open_recycle_bin() -> bool {
    imp::open_bin()
}

#[cfg(windows)]
mod imp {
    use super::BinRefusal;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Component, Path, Prefix};
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Storage::FileSystem::{
        GetDriveTypeW, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
    };
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW,
    };
    use windows_sys::Win32::UI::Shell::{SHQUERYRBINFO, SHQueryRecycleBinW};

    /// `GetDriveTypeW`'s answer for a hard disk or a flash drive the system counts as fixed.
    const DRIVE_FIXED: u32 = 3;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// The text up to the first NUL.
    fn text_of(buf: &[u16]) -> String {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
    }

    fn reg_dword(root: HKEY, subkey: &str, name: &str) -> Option<u32> {
        let sub = wide(subkey);
        let nm = wide(name);
        let mut val: u32 = 0;
        let mut size: u32 = 4;
        // SAFETY: the strings are NUL-terminated; `val` and `size` are valid for 4 bytes.
        let rc = unsafe {
            RegGetValueW(
                root,
                sub.as_ptr(),
                nm.as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                &mut val as *mut u32 as *mut _,
                &mut size,
            )
        };
        (rc == 0).then_some(val)
    }

    pub(super) fn refusal(path: &Path) -> Option<BinRefusal> {
        // A share is never a local drive, and the disk is not asked about it.
        if let Some(Component::Prefix(p)) = path.components().next()
            && matches!(p.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
        {
            return Some(BinRefusal::NoBin);
        }
        let target: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut root = [0u16; 1024];
        // SAFETY: `target` is NUL-terminated; `root` holds as many characters as it is told.
        let ok = unsafe { GetVolumePathNameW(target.as_ptr(), root.as_mut_ptr(), 1024) };
        if ok == 0 {
            // SAFETY: no preconditions.
            let code = unsafe { GetLastError() };
            return Some(BinRefusal::Unavailable(format!(
                "the file's drive could not be found ({})",
                std::io::Error::from_raw_os_error(code as i32)
            )));
        }
        // SAFETY: `root` is NUL-terminated by the call above.
        if unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED {
            return Some(BinRefusal::NoBin);
        }
        let policy = "Software\\Microsoft\\Windows\\CurrentVersion\\Policies\\Explorer";
        if reg_dword(HKEY_CURRENT_USER, policy, "NoRecycleFiles") == Some(1)
            || reg_dword(HKEY_LOCAL_MACHINE, policy, "NoRecycleFiles") == Some(1)
        {
            return Some(BinRefusal::Unavailable(
                "a policy on this PC deletes files instead".to_string(),
            ));
        }
        // The drive's own setting, "Don't move files to the Recycle Bin".
        let mut volume = [0u16; 64];
        // SAFETY: `root` is NUL-terminated; `volume` holds as many characters as it is told.
        let named =
            unsafe { GetVolumeNameForVolumeMountPointW(root.as_ptr(), volume.as_mut_ptr(), 64) };
        if named != 0 {
            let name = text_of(&volume);
            if let (Some(a), Some(b)) = (name.find('{'), name.find('}'))
                && a < b
            {
                let key = format!(
                    "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\BitBucket\\Volume\\{}",
                    &name[a..=b]
                );
                if reg_dword(HKEY_CURRENT_USER, &key, "NukeOnDelete") == Some(1) {
                    return Some(BinRefusal::Unavailable(
                        "this drive is set to delete files at once".to_string(),
                    ));
                }
                let len = std::fs::symlink_metadata(path).map_or(0, |m| m.len());
                let max = reg_dword(HKEY_CURRENT_USER, &key, "MaxCapacity");
                if let Some(why) = super::larger_than_bin(len, max) {
                    return Some(BinRefusal::Unavailable(why));
                }
            }
        }
        let mut info = SHQUERYRBINFO {
            cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
            i64Size: 0,
            i64NumItems: 0,
        };
        // SAFETY: `root` is NUL-terminated; `info` has its size set.
        let hr = unsafe { SHQueryRecycleBinW(root.as_ptr(), &mut info) };
        if hr < 0 {
            return Some(BinRefusal::Unavailable(format!(
                "the system answered {:#010x} for {}",
                hr as u32,
                text_of(&root)
            )));
        }
        None
    }

    pub(super) fn send(path: &Path) -> Result<(), String> {
        super::shell::send(path)
    }

    pub(super) fn open_bin() -> bool {
        std::process::Command::new("explorer.exe")
            .arg("shell:RecycleBinFolder")
            .spawn()
            .is_ok()
    }
}

#[cfg(unix)]
mod imp {
    use super::BinRefusal;
    use std::os::unix::fs::MetadataExt;
    use std::path::{Path, PathBuf};

    /// Where the bin of the owner's home is: `$XDG_DATA_HOME/Trash` on Linux (`~/.local/share`
    /// when that is not set), `~/.Trash` on macOS.
    fn home_bin() -> Option<PathBuf> {
        // A relative HOME is none: it would put the bin under the working folder.
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())?;
        if cfg!(target_os = "macos") {
            return Some(home.join(".Trash"));
        }
        let data = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".local").join("share"));
        Some(data.join("Trash"))
    }

    /// The device of `path`, or of the nearest folder above it that is there.
    fn device(path: &Path) -> Option<u64> {
        path.ancestors()
            .find_map(|p| std::fs::metadata(p).ok())
            .map(|m| m.dev())
    }

    pub(super) fn refusal(path: &Path) -> Option<BinRefusal> {
        let Some(bin) = home_bin() else {
            return Some(BinRefusal::Unavailable(
                "the home folder is not known".to_string(),
            ));
        };
        let file = match std::fs::metadata(path) {
            Ok(m) => m.dev(),
            Err(e) => return Some(BinRefusal::Unavailable(e.to_string())),
        };
        // Only a file on the drive of the home's own bin: elsewhere the bin is a folder at the top
        // of that drive, which a network or removable drive may not have.
        if device(&bin) != Some(file) {
            return Some(BinRefusal::NoBin);
        }
        None
    }

    #[cfg(target_os = "macos")]
    pub(super) fn send(path: &Path) -> Result<(), String> {
        super::finder::send(path)
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn send(path: &Path) -> Result<(), String> {
        let bin = home_bin().ok_or("the home folder is not known")?;
        let name = path.file_name().ok_or("the file has no name")?;
        let folder = path.parent().ok_or("the file has no folder")?;
        // The folder without links in its name: what the Trash gives back must not depend on them.
        let real = std::fs::canonicalize(folder)
            .map_err(|e| e.to_string())?
            .join(name);
        super::freedesktop::send(&real, &bin).map_err(|e| e.to_string())
    }

    pub(super) fn open_bin() -> bool {
        false
    }
}

#[cfg(not(any(windows, unix)))]
mod imp {
    use super::BinRefusal;
    use std::path::Path;

    pub(super) fn refusal(_path: &Path) -> Option<BinRefusal> {
        Some(BinRefusal::Unavailable(
            "this system has none the program knows".to_string(),
        ))
    }

    pub(super) fn send(_path: &Path) -> Result<(), String> {
        Err("this system has none the program knows".to_string())
    }

    pub(super) fn open_bin() -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Audit 4, D4: a file larger than the drive's bin is refused, as Windows would delete it.
    #[test]
    fn a_file_larger_than_the_bin_is_refused() {
        let mb = 1024 * 1024;
        assert_eq!(larger_than_bin(10 * mb, None), None, "no size set");
        assert_eq!(
            larger_than_bin(10 * mb, Some(10)),
            None,
            "it fits to the byte"
        );
        assert_eq!(
            larger_than_bin(10 * mb + 1, Some(10)).as_deref(),
            Some("the file is larger than this drive's Recycle Bin, which holds 10 MB")
        );
        assert!(larger_than_bin(1, Some(0)).is_some());
        assert!(larger_than_bin(u64::MAX, Some(u32::MAX)).is_some());
    }

    #[test]
    fn recycle_refuses_a_relative_path_and_touches_nothing() {
        let r = recycle_refusal(Path::new("notes/a.md"));
        assert!(matches!(r, Some(BinRefusal::Unavailable(_))), "{r:?}");
        assert!(recycle(Path::new("notes/a.md")).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn recycle_refusal_says_a_share_has_no_bin_without_asking_the_network() {
        assert_eq!(
            recycle_refusal(Path::new(r"\\server\share\notes\a.md")),
            Some(BinRefusal::NoBin)
        );
        assert_eq!(
            recycle_refusal(Path::new(r"\\?\UNC\server\share\a.md")),
            Some(BinRefusal::NoBin)
        );
    }

    #[test]
    fn recycle_refusal_reads_in_the_cards_words() {
        assert_eq!(BinRefusal::NoBin.text(), "This drive has no Recycle Bin");
        assert_eq!(
            BinRefusal::Unavailable("off".into()).text(),
            "The Recycle Bin is not available here: off"
        );
    }

    /// The real Recycle Bin, by hand: `cargo test -p mdshared-ui --features recycle -- --ignored
    /// recycle_puts_a_temporary_file`. It makes a file of its own in the temporary folder and puts
    /// it in the bin; nothing of the owner's is touched. The file stays in the bin.
    #[test]
    #[ignore]
    fn recycle_puts_a_temporary_file_of_its_own_in_the_bin() {
        let dir = std::env::temp_dir().join(format!("mdshared-recycle-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the folder");
        let file = dir.join("mdshared recycle test.txt");
        std::fs::write(&file, b"made by mdshared-ui's recycle test").expect("the file");
        if let Some(no) = recycle_refusal(&file) {
            let _ = std::fs::remove_dir_all(&dir);
            panic!("this temporary folder has no bin: {no:?}");
        }
        recycle(&file).expect("it goes to the bin");
        assert!(!file.exists(), "it is no longer where it was");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// By hand like the one above, and nothing reaches the bin when it passes: a file another
    /// program holds open is refused in words and stays.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn recycle_leaves_a_file_that_is_open_elsewhere_where_it_is() {
        use std::os::windows::fs::OpenOptionsExt;
        let file =
            std::env::temp_dir().join(format!("mdshared-recycle-open-{}.txt", std::process::id()));
        std::fs::write(&file, b"open").expect("the file");
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&file)
            .expect("held open");
        let answer = recycle(&file);
        drop(held);
        let kept = std::fs::read(&file);
        let _ = std::fs::remove_file(&file);
        assert_eq!(answer, Err("another program has the file open".to_string()));
        assert_eq!(kept.expect("it is still there"), b"open");
    }
}
