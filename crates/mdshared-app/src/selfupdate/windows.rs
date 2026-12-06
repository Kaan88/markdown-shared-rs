//! Windows replacement of a regular file while keeping its installed name present.
//! The caller supplies sibling paths and deals with retiring any earlier backup, locking
//! the installation, and deciding which files to roll back when a companion fails.

use super::{Swapped, rename_into_place, retired, staged};
use crate::runs::file_id_windows;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::mem::{offset_of, size_of};
use std::os::windows::{ffi::OsStrExt, fs::MetadataExt, fs::OpenOptionsExt, io::AsRawHandle};
use std::path::Path;
use std::ptr;
use windows_sys::Wdk::Storage::FileSystem::{
    FILE_RENAME_POSIX_SEMANTICS, FILE_RENAME_REPLACE_IF_EXISTS,
};
use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_CALL_NOT_IMPLEMENTED, ERROR_INVALID_FUNCTION, ERROR_INVALID_LEVEL,
    ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, ERROR_TOO_MANY_LINKS,
};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_RENAME_INFO,
    FileRenameInfoEx, SetFileInformationByHandle,
};

pub(super) fn swap(target: &Path, stage: &Path, backup: &Path) -> io::Result<Swapped> {
    swap_with(target, stage, backup, rename_posix)
}

fn swap_with(
    target: &Path,
    stage: &Path,
    backup: &Path,
    replace: impl FnOnce(&File, &Path) -> io::Result<()>,
) -> io::Result<Swapped> {
    if replace_with_backup(target, stage, backup, replace)? {
        Ok(Swapped::Replaced)
    } else {
        rename_into_place(target, stage, backup, true)
    }
}

pub(super) fn rollback(target: &Path) -> io::Result<bool> {
    // Keep the new file at .new, then put .old back over the installed name in one step.
    replace_with_backup(target, &retired(target), &staged(target), rename_posix)
}

/// Returns false if the paths or the filesystem need the older rename sequence. If the
/// replacement fails, remove the extra name before the caller can attempt that sequence.
fn replace_with_backup(
    target: &Path,
    source: &Path,
    backup: &Path,
    replace: impl FnOnce(&File, &Path) -> io::Result<()>,
) -> io::Result<bool> {
    let target_info = fs::symlink_metadata(target)?;
    // The original rename supports read-only targets. The POSIX call and cleanup of the
    // extra link can both fail for those files, so leave them to the old sequence.
    if !plain_file(&target_info)
        || target_info.permissions().readonly()
        || !plain_file(&fs::symlink_metadata(source)?)
        || [target, source].iter().any(|path| {
            path.file_name()
                .is_some_and(|name| name.as_encoded_bytes().contains(&b':'))
        })
    {
        return Ok(false);
    }
    // A rename between two names for the same file can be a no-op. Keep the old sequence
    // for this case so that the staged name still goes away.
    if let Some(id) = file_id_windows::read(target)
        && file_id_windows::read(source) == Some(id)
    {
        return Ok(false);
    }
    // POSIX replacement can bypass the destination's delete sharing. Hold a DELETE handle
    // to honor the sharing restrictions the old rename would have observed.
    let _target = open_for_rename(target)?;
    let source = open_for_rename(source)?;

    // Keeping a second link allows Windows to replace the installed name while the original
    // image is mapped. Until the rename succeeds, both names still refer to the original.
    match fs::hard_link(target, backup) {
        Ok(()) => {}
        Err(e) if unavailable(&e) || e.raw_os_error() == Some(ERROR_TOO_MANY_LINKS as i32) => {
            return Ok(false);
        }
        Err(e) => return Err(e),
    }
    match replace(&source, target) {
        Ok(()) => Ok(true),
        Err(e) => {
            fs::remove_file(backup)?;
            if unavailable(&e) { Ok(false) } else { Err(e) }
        }
    }
}

fn plain_file(info: &fs::Metadata) -> bool {
    info.is_file() && info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
}

fn unavailable(error: &io::Error) -> bool {
    error.raw_os_error().is_some_and(|code| {
        matches!(
            code as u32,
            ERROR_INVALID_FUNCTION
                | ERROR_NOT_SUPPORTED
                | ERROR_INVALID_PARAMETER
                | ERROR_INVALID_LEVEL
                | ERROR_CALL_NOT_IMPLEMENTED
                // Some filesystems refuse this kind of replacement with access denied,
                // even after the caller has acquired delete access to the installed file.
                | ERROR_ACCESS_DENIED
        )
    })
}

fn open_for_rename(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

fn rename_posix(source: &File, target: &Path) -> io::Result<()> {
    let name: Vec<u16> = std::path::absolute(target)?
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    let name_offset = offset_of!(FILE_RENAME_INFO, FileName);
    let len = name_offset + name.len() * size_of::<u16>();
    let buffer_size =
        u32::try_from(len).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    let mut buffer = vec![0usize; len.div_ceil(size_of::<usize>())];
    let info = buffer.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    // SAFETY: The aligned zeroed buffer holds the header (including a null directory handle)
    // and the full UTF-16 name. The open source handle and the buffer live through the call.
    let renamed = unsafe {
        (*info).Anonymous.Flags = FILE_RENAME_REPLACE_IF_EXISTS | FILE_RENAME_POSIX_SEMANTICS;
        (*info).FileNameLength = ((name.len() - 1) * size_of::<u16>()) as u32;
        ptr::copy_nonoverlapping(
            name.as_ptr(),
            info.cast::<u8>().add(name_offset).cast(),
            name.len(),
        );
        SetFileInformationByHandle(
            source.as_raw_handle(),
            FileRenameInfoEx,
            info.cast(),
            buffer_size,
        )
    };
    if renamed == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unsupported_replace_releases_the_link_and_uses_the_old_rename_sequence() {
        let dir = super::super::tests::dir("fallback");
        let app = dir.join("app.exe");
        let stage = staged(&app);
        let backup = retired(&app);
        for code in [ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED] {
            fs::write(&app, b"old").unwrap();
            fs::write(&stage, b"new").unwrap();
            let swapped = swap_with(&app, &stage, &backup, |_, target| {
                assert_eq!(fs::read(target).unwrap(), b"old");
                assert_eq!(
                    file_id_windows::read(target),
                    file_id_windows::read(&backup)
                );
                assert_eq!(fs::read(&stage).unwrap(), b"new");
                Err(io::Error::from_raw_os_error(code as i32))
            })
            .unwrap();
            assert_eq!(swapped, Swapped::MovedAside);
            assert_eq!(fs::read(&app).unwrap(), b"new");
            assert_eq!(fs::read(&backup).unwrap(), b"old");
            assert!(!stage.exists());
            fs::remove_file(&backup).unwrap();
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
