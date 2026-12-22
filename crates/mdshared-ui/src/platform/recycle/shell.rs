//! One file into Windows' Recycle Bin, through the shell's own transfer source.
//!
//! `ITransferSource::RecycleItem` only recycles: a file the bin does not take stays where it is
//! and the call says why. The better known `IFileOperation::DeleteItem` is not used on purpose: it
//! deletes a file it cannot recycle, or asks about it in a dialog that no flag turns off. The
//! `trash` crate, which this replaced, came to the same call.

use std::ffi::OsString;
use std::os::windows::ffi::OsStrExt;
use std::path::{Component, Path, Prefix};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize, IBindCtx,
};
use windows::Win32::UI::Shell::{
    BHID_Transfer, FOLDERID_RecycleBinFolder, IShellItem, ITransferSource, KF_FLAG_DEFAULT,
    SHCreateItemFromParsingName, SHGetKnownFolderItem, SIGDN_FILESYSPATH, TSF_NORMAL,
};
use windows::core::{Error, HRESULT, PCWSTR};

/// Puts the regular file at `path` in the bin. Call it on a thread that has not started COM.
pub(super) fn send(path: &Path) -> Result<(), String> {
    // The name as the disk has it: links in the folders followed, short names written out.
    let real = std::fs::canonicalize(path).map_err(|e| e.to_string())?;
    let name = plain(&real).ok_or("the system cannot be given this file's name")?;
    // SAFETY: a call with no pointers; undone below on the same thread when it succeeded.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
        .ok()
        .map_err(|e| reason(&e))?;
    // Every COM object is dropped inside `recycle_item`, before COM is ended.
    let result = recycle_item(&name);
    // SAFETY: it pairs with the successful start above.
    unsafe { CoUninitialize() };
    result
}

fn recycle_item(name: &[u16]) -> Result<(), String> {
    let mut wide = name.to_vec();
    wide.push(0);
    // SAFETY: `wide` ends with a NUL and outlives the call.
    let item: IShellItem = unsafe { SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None) }
        .map_err(|e| reason(&e))?;
    // The shell reads names its own way. What it found must be the file that was asked for.
    if !same_name(&path_of(&item).map_err(|e| reason(&e))?, name) {
        return Err("the system took this file's name for another".to_string());
    }
    move_to_bin(&item).map_err(|e| reason(&e))
}

fn move_to_bin(item: &IShellItem) -> windows::core::Result<()> {
    // SAFETY: COM is started on this thread, and every interface lives through its calls.
    unsafe {
        let bin: IShellItem =
            SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None)?;
        let source: ITransferSource = item
            .GetParent()?
            .BindToHandler(None::<&IBindCtx>, &BHID_Transfer)?;
        let _in_the_bin = source.RecycleItem(item, &bin, TSF_NORMAL.0 as u32)?;
    }
    Ok(())
}

/// The path the shell has for `item`.
fn path_of(item: &IShellItem) -> windows::core::Result<Vec<u16>> {
    // SAFETY: the text is the system's, ends with a NUL, and is given back once copied.
    unsafe {
        let text = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let copy = text.as_wide().to_vec();
        CoTaskMemFree(Some(text.0 as *const _));
        Ok(copy)
    }
}

fn same_name(a: &[u16], b: &[u16]) -> bool {
    let lower = |c: u16| u8::try_from(c).map_or(c, |b| u16::from(b.to_ascii_lowercase()));
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| lower(*x) == lower(*y))
}

/// `real`, a path as `canonicalize` gives it (`\\?\C:\...`), in the ordinary form the shell
/// takes. `None` when it is not on a drive with a letter, or when a name in it means something
/// else there: a dot or a space at its end is dropped.
fn plain(real: &Path) -> Option<Vec<u16>> {
    let mut parts = real.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return None;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return None;
    };
    let mut out = OsString::from(format!("{}:", letter as char));
    for part in parts {
        match part {
            Component::RootDir => {}
            Component::Normal(name) => {
                if matches!(name.as_encoded_bytes().last(), None | Some(b'.' | b' ')) {
                    return None;
                }
                out.push("\\");
                out.push(name);
            }
            _ => return None,
        }
    }
    Some(out.encode_wide().collect())
}

/// Why it failed, in words. The system has none of its own for the shell's copy codes.
fn reason(e: &Error) -> String {
    match copy_reason(e.code()) {
        Some(why) => why.to_string(),
        None => format!("the system answered: {e}"),
    }
}

/// The codes of `sherrors.h` a person can do something about.
fn copy_reason(code: HRESULT) -> Option<&'static str> {
    use windows::Win32::UI::Shell as f;
    Some(match code {
        f::COPYENGINE_E_SHARING_VIOLATION_SRC => "another program has the file open",
        f::COPYENGINE_E_ACCESS_DENIED_SRC => "access to the file is denied",
        f::COPYENGINE_E_REQUIRES_ELEVATION => "it needs administrator rights",
        f::COPYENGINE_E_PATH_NOT_FOUND_SRC => "the file is no longer there",
        f::COPYENGINE_E_PATH_TOO_DEEP_SRC | f::COPYENGINE_E_RECYCLE_PATH_TOO_LONG => {
            "its path is too long for the Recycle Bin"
        }
        f::COPYENGINE_E_RECYCLE_SIZE_TOO_BIG => "the file is too large for the Recycle Bin",
        f::COPYENGINE_E_RECYCLE_FORCE_NUKE | f::COPYENGINE_E_RECYCLE_BIN_NOT_FOUND => {
            "this drive's Recycle Bin is not available"
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::ffi::OsStringExt;

    fn text(path: &str) -> Option<String> {
        plain(Path::new(path)).map(|w| OsString::from_wide(&w).into_string().unwrap())
    }

    #[test]
    fn a_real_path_becomes_the_one_the_shell_takes_or_is_refused() {
        assert_eq!(text(r"\\?\C:\a b\c.txt").as_deref(), Some(r"C:\a b\c.txt"));
        assert_eq!(text(r"D:\x\ş.md").as_deref(), Some(r"D:\x\ş.md"));
        for no in [
            r"\\?\C:\a\c.",
            r"\\?\C:\a \c.txt",
            r"\\?\UNC\server\share\c.txt",
            r"\\server\share\c.txt",
            r"\\?\Volume{0}\c.txt",
            r"a\c.txt",
            r"\a\c.txt",
            "",
        ] {
            assert_eq!(text(no), None, "{no}");
        }
    }

    #[test]
    fn names_are_the_same_but_for_the_case_of_plain_letters() {
        let w = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        assert!(same_name(&w(r"C:\Ab\ş"), &w(r"c:\aB\ş")));
        assert!(!same_name(&w(r"C:\ab"), &w(r"C:\ab.")));
        assert!(!same_name(&w(r"C:\ab"), &w(r"C:\ac")));
    }

    #[test]
    fn the_shells_own_codes_are_told_in_words_and_others_by_the_system() {
        use windows::Win32::{
            Foundation::E_ACCESSDENIED, UI::Shell::COPYENGINE_E_SHARING_VIOLATION_SRC,
        };
        let say = |c: HRESULT| reason(&Error::from(c));
        assert_eq!(
            say(COPYENGINE_E_SHARING_VIOLATION_SRC),
            "another program has the file open"
        );
        assert!(say(E_ACCESSDENIED).contains("0x80070005"));
    }

    #[test]
    fn a_file_that_is_not_there_is_an_error() {
        let gone = std::env::temp_dir().join("mdshared-recycle-nothing-here");
        assert!(send(&gone).is_err());
    }
}
