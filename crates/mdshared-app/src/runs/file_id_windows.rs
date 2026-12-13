//! Reads Windows file identities. The caller checks that the path names a
//! regular file and compares paths when an identity is unavailable. Deliberately not here:
//! comparing file contents or changing how paths are compared elsewhere in the crate.

use std::fs::{File, OpenOptions};
use std::io;
use std::mem::{MaybeUninit, size_of};
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use std::path::Path;
use windows_sys::Win32::Foundation::{
    ERROR_CALL_NOT_IMPLEMENTED, ERROR_INVALID_FUNCTION, ERROR_INVALID_LEVEL,
    ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED,
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_ID_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileIdInfo,
    GetFileInformationByHandle, GetFileInformationByHandleEx,
};

/// The volume serial number and the file number, in the format the filesystem supports.
/// The two formats are not assumed to assign matching numbers.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum FileId {
    Extended(u64, [u8; 16]),
    Legacy(u32, u64),
}

impl FileId {
    fn extended(volume: u64, id: [u8; 16]) -> Option<Self> {
        (volume != 0 && id != [0; 16]).then_some(Self::Extended(volume, id))
    }

    fn legacy(volume: u32, high: u32, low: u32) -> Option<Self> {
        let index = (u64::from(high) << 32) | u64::from(low);
        (volume != 0 && index != 0).then_some(Self::Legacy(volume, index))
    }
}

/// Opens the path for a metadata query without asking to read or write its contents, or
/// blocking another open for reading, writing or deleting. If the final component was swapped
/// for a link since the caller checked the path, opens the link itself. Returns no identity
/// if the query fails or returns zeros in place of an identity. Explicit stream paths also
/// give no identity: an NTFS file number identifies the file, not the individual data stream.
pub(crate) fn read(path: &Path) -> Option<FileId> {
    read_with(path, FILE_FLAG_OPEN_REPARSE_POINT)
}

pub(crate) fn read_following(path: &Path) -> Option<FileId> {
    read_with(path, 0)
}

fn read_with(path: &Path, flags: u32) -> Option<FileId> {
    if path.file_name()?.to_str()?.contains(':') {
        return None;
    }
    let file = OpenOptions::new()
        .access_mode(0)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | flags)
        .open(path)
        .ok()?;
    of_file(&file)
}

pub(crate) fn of_file(file: &File) -> Option<FileId> {
    match extended_id(file) {
        Ok(id) => id,
        Err(error) if unsupported(&error) => legacy_id(file),
        Err(_) => None,
    }
}

fn unsupported(error: &io::Error) -> bool {
    error.raw_os_error().is_some_and(|code| {
        matches!(
            code as u32,
            ERROR_INVALID_FUNCTION
                | ERROR_NOT_SUPPORTED
                | ERROR_INVALID_PARAMETER
                | ERROR_INVALID_LEVEL
                | ERROR_CALL_NOT_IMPLEMENTED
        )
    })
}

fn extended_id(file: &File) -> io::Result<Option<FileId>> {
    let mut info = MaybeUninit::<FILE_ID_INFO>::zeroed();
    // SAFETY: The file owns the live handle; FileIdInfo writes at most the size of this
    // zero-filled FILE_ID_INFO buffer. Its fields are integers and an array of bytes.
    let info = unsafe {
        if GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            info.as_mut_ptr().cast(),
            size_of::<FILE_ID_INFO>() as u32,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        info.assume_init()
    };
    Ok(FileId::extended(
        info.VolumeSerialNumber,
        info.FileId.Identifier,
    ))
}

fn legacy_id(file: &File) -> Option<FileId> {
    let mut info = MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::zeroed();
    // SAFETY: The file owns the live handle, and the buffer is the correct size and alignment.
    // Its fields are integers or structs of integers, so even a partial write is valid.
    let info = unsafe {
        if GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) == 0 {
            return None;
        }
        info.assume_init()
    };
    FileId::legacy(
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runs::tests::scratch;
    use std::fs;
    use std::path::PathBuf;

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn reading_a_file_id_matches_its_hard_link_but_not_its_copy_or_stream() {
        let dir = Scratch(scratch("file-id"));
        let path = dir.0.join("note.md");
        let link = dir.0.join("hard-link.md");
        let copy = dir.0.join("copy.md");
        let stream = dir.0.join("note.md:s");
        fs::write(&path, b"note").unwrap();
        fs::hard_link(&path, &link).unwrap();
        fs::copy(&path, &copy).unwrap();
        fs::write(&stream, b"stream").unwrap();

        let id = read(&path);
        assert!(matches!(id, Some(FileId::Extended(..))), "{id:?}");
        assert_eq!(read(&link), id);
        let copy_id = read(&copy);
        assert!(matches!(copy_id, Some(FileId::Extended(..))), "{copy_id:?}");
        assert_ne!(copy_id, id);
        assert!(read(&stream).is_none());
    }

    #[test]
    fn reading_a_file_id_does_not_follow_a_junction_in_the_last_component() {
        let dir = Scratch(scratch("file-id-junction"));
        let target = dir.0.join("target");
        let link = dir.0.join("junction");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("note.md"), b"note").unwrap();
        let output = std::process::Command::new("cmd")
            .args(["/D", "/C", "mklink", "/J", "junction", "target"])
            .current_dir(&dir.0)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );

        let link_id = read(&link);
        assert!(link_id.is_some());
        assert_ne!(link_id, read(&target));
        let note_id = read(&target.join("note.md"));
        assert!(note_id.is_some());
        assert_eq!(read(&link.join("note.md")), note_id);
    }

    #[test]
    fn zero_file_ids_or_volume_serial_numbers_are_not_identities() {
        assert!(FileId::extended(1, [0; 16]).is_none());
        assert!(FileId::extended(0, [1; 16]).is_none());
        assert!(FileId::legacy(1, 0, 0).is_none());
        assert!(FileId::legacy(0, 1, 0).is_none());
    }

    #[test]
    fn identities_compare_the_volume_and_all_file_id_bytes_in_each_format() {
        let id = [1; 16];
        let mut other_id = id;
        other_id[15] = 2;
        assert_ne!(FileId::extended(1, id), FileId::extended(1, other_id));
        assert_ne!(FileId::extended(1, id), FileId::extended(2, id));
        let legacy = FileId::legacy(1, 2, 3);
        assert_eq!(legacy, Some(FileId::Legacy(1, 0x0000_0002_0000_0003)));
        assert_ne!(legacy, FileId::legacy(2, 2, 3));
        assert_ne!(legacy, FileId::legacy(1, 1, 3));
        assert_ne!(legacy, FileId::legacy(1, 2, 4));
        assert_ne!(legacy, FileId::extended(1, id));
    }

    #[test]
    fn only_an_unsupported_query_requests_the_legacy_format() {
        for code in [
            ERROR_INVALID_FUNCTION,
            ERROR_NOT_SUPPORTED,
            ERROR_INVALID_PARAMETER,
            ERROR_INVALID_LEVEL,
            ERROR_CALL_NOT_IMPLEMENTED,
        ] {
            assert!(unsupported(&io::Error::from_raw_os_error(code as i32)));
        }
        assert!(!unsupported(&io::Error::from_raw_os_error(
            windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED as i32
        )));
    }
}
