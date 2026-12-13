//! [`super`] on Windows: every folder below the library folder, and the file, are opened
//! relative to the handle of the folder before, by one name, as themselves and never as what
//! they link to. No path is looked up twice, so nothing done to the names afterwards changes
//! where the bytes go. This is what `openat` is on Unix; on Windows it is `NtCreateFile` with a
//! root directory, which the standard library does not offer, and a rename and a removal by
//! handle (`SetFileInformationByHandle`). Those calls are the `unsafe` here.
//!
//! The folders are also held while the write is done: opened sharing reads only, so nobody
//! can open one to write to it (which is what turning an empty folder into a junction takes),
//! rename it or remove it. That is a second line. The first is that nothing here goes by path:
//! a folder that became a link all the same would not lead the write anywhere, because the
//! file is made in the folder that was opened and not in whatever its name means now.
//!
//! The library folder itself is opened by its path, once, and then asked where it is
//! (`GetFinalPathNameByHandleW`): it must be the folder that path named a moment before, or a
//! junction put on the way in between is refused (review finding C9).

use super::{TEMP_TRIES, read_at_most, temporary};
use std::ffi::{OsStr, OsString};
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::mem::{offset_of, size_of};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Wdk::Foundation::OBJECT_ATTRIBUTES;
use windows_sys::Wdk::Storage::FileSystem::{
    FILE_CREATE, FILE_DIRECTORY_FILE, FILE_NON_DIRECTORY_FILE, FILE_OPEN,
    FILE_OPEN_FOR_BACKUP_INTENT, FILE_OPEN_REPARSE_POINT, FILE_RENAME_INFORMATION,
    FILE_SYNCHRONOUS_IO_NONALERT, FileRenameInformation, NtCreateFile, NtSetInformationFile,
};
use windows_sys::Win32::Foundation::{
    ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, HANDLE,
    RtlNtStatusToDosError, UNICODE_STRING,
};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_READONLY,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TAG_INFO, FILE_DISPOSITION_FLAG_DELETE,
    FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE, FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
    FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_GENERIC_WRITE, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_READ_DATA,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TRAVERSE, FileAttributeTagInfo,
    FileDispositionInfo, FileDispositionInfoEx, GetFileInformationByHandleEx,
    GetFinalPathNameByHandleW, SYNCHRONIZE, SetFileInformationByHandle,
};
use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

/// The flag of `OBJECT_ATTRIBUTES` that compares names as Windows does, whatever their case.
const OBJ_CASE_INSENSITIVE: u32 = 0x40;

/// What a folder on the way is opened for: to be a root for the next name, and to be asked
/// what it is. It is opened to list it, which is a read: an open that asks for attributes
/// alone takes no part in sharing and would hold nothing.
const FOLDER_ACCESS: u32 = FILE_LIST_DIRECTORY | FILE_TRAVERSE | FILE_READ_ATTRIBUTES;

/// A folder inside the library, open, with every folder from the library down to it held.
pub(super) struct Folder {
    dir: File,
    /// The folders above it, open sharing reads only until the write is done.
    _held: Vec<File>,
}

/// A name that is one step and nothing else: not empty, not `.` or `..`, with no separator
/// that would walk on through folders (and through links), and no `:` that would name a
/// stream. The names here come from the disk's own spelling of a path, so this refuses only
/// what should never arrive.
fn one_name(name: &OsStr) -> io::Result<Vec<u16>> {
    let wide: Vec<u16> = name.encode_wide().collect();
    let odd = |c: &u16| [0, u16::from(b'\\'), u16::from(b'/'), u16::from(b':')].contains(c);
    if wide.is_empty() || name == "." || name == ".." || wide.iter().any(odd) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a single file name",
        ));
    }
    Ok(wide)
}

/// Opens or makes `name` in the folder `dir`, relative to its handle: `NtCreateFile` with
/// `dir` as the root directory. The name is opened as itself, never as what it links to
/// (`FILE_OPEN_REPARSE_POINT` is always added).
fn open_at(
    dir: &File,
    name: &OsStr,
    access: u32,
    share: u32,
    disposition: u32,
    options: u32,
) -> io::Result<File> {
    let wide = one_name(name)?;
    let bytes = u16::try_from(wide.len() * 2)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "the name is too long"))?;
    let unicode = UNICODE_STRING {
        Length: bytes,
        MaximumLength: bytes,
        Buffer: wide.as_ptr().cast_mut(),
    };
    let attributes = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: dir.as_raw_handle(),
        ObjectName: &unicode,
        Attributes: OBJ_CASE_INSENSITIVE,
        SecurityDescriptor: null(),
        SecurityQualityOfService: null(),
    };
    let mut handle: HANDLE = null_mut();
    // SAFETY: an all-zero status block is a valid one for the call to fill.
    let mut status_block: IO_STATUS_BLOCK = unsafe { std::mem::zeroed() };
    // SAFETY: `attributes` points to `unicode`, which points to `wide`; all three and `dir`'s
    // handle live through the call, which only reads them (the buffer's `*mut` is the type's,
    // nothing is written through it). `handle` and `status_block` are live and written by the
    // call. No extended attributes and no allocation size are passed (null, 0).
    let status = unsafe {
        NtCreateFile(
            &mut handle,
            access | SYNCHRONIZE,
            &attributes,
            &mut status_block,
            null(),
            FILE_ATTRIBUTE_NORMAL,
            share,
            disposition,
            options | FILE_SYNCHRONOUS_IO_NONALERT | FILE_OPEN_REPARSE_POINT,
            null(),
            0,
        )
    };
    if status < 0 {
        // SAFETY: the call takes a status by value and returns a number.
        let code = unsafe { RtlNtStatusToDosError(status) };
        return Err(io::Error::from_raw_os_error(code as i32));
    }
    // SAFETY: the call succeeded, so `handle` is a new handle that nothing else owns. It was
    // opened for synchronous use, which is what `File` expects.
    Ok(unsafe { File::from_raw_handle(handle) })
}

/// What an open file or folder is: its attributes, and its reparse tag (0 when it has none).
fn attributes_of(file: &File) -> io::Result<(u32, u32)> {
    let mut info = FILE_ATTRIBUTE_TAG_INFO {
        FileAttributes: 0,
        ReparseTag: 0,
    };
    // SAFETY: `file`'s handle is live, and `info` is a live struct of the size passed, which
    // is the one this information class fills.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileAttributeTagInfo,
            (&raw mut info).cast(),
            size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((info.FileAttributes, info.ReparseTag))
}

/// The bit of a reparse tag that says the file stands for another name ("name surrogate"),
/// as `IsReparseTagNameSurrogate` reads it.
const NAME_SURROGATE: u32 = 0x2000_0000;

/// The reparse tags without that bit that lead somewhere else all the same.
const IO_REPARSE_TAG_DFS: u32 = 0x8000_000A;
const IO_REPARSE_TAG_DFSR: u32 = 0x8000_0012;
const IO_REPARSE_TAG_APPEXECLINK: u32 = 0x8000_001B;

/// Whether a reparse point with this tag sends whoever opens it somewhere else.
///
/// A reparse point is not always a link. Files and folders of a cloud drive that are not on the
/// disk yet (OneDrive and the other users of the cloud files API), compressed and deduplicated
/// files, and projected folders carry a tag and are the file or folder itself: refusing them
/// would refuse a library kept in OneDrive. The tags refused are those that stand for another
/// name, which Windows marks with one bit:
///
/// - `IO_REPARSE_TAG_MOUNT_POINT` (a junction, a mounted volume) and `IO_REPARSE_TAG_SYMLINK`;
/// - `IO_REPARSE_TAG_GLOBAL_REPARSE`, `IO_REPARSE_TAG_LX_SYMLINK` (a link made by the Linux
///   subsystem), `IO_REPARSE_TAG_WCI_LINK` and `IO_REPARSE_TAG_WCI_LINK_1` (container layers),
///   `IO_REPARSE_TAG_PROJFS_TOMBSTONE`, and any tag of another maker with that bit;
///
/// and three without the bit: `IO_REPARSE_TAG_DFS` and `IO_REPARSE_TAG_DFSR` (a folder that is
/// served from another server) and `IO_REPARSE_TAG_APPEXECLINK` (a file that starts another).
/// A tag of another maker without the bit is taken as the file itself: what its filter does
/// with it cannot be known from here.
fn redirects(tag: u32) -> bool {
    tag & NAME_SURROGATE != 0
        || [
            IO_REPARSE_TAG_DFS,
            IO_REPARSE_TAG_DFSR,
            IO_REPARSE_TAG_APPEXECLINK,
        ]
        .contains(&tag)
}

/// Whether what was opened is a link: a reparse point whose tag [`redirects`].
fn is_link(attributes: u32, tag: u32) -> bool {
    attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 && redirects(tag)
}

/// Where the open file or folder is, as the disk spells it: the call `std::fs::canonicalize`
/// makes, with the same flags (the volume as a drive letter, the name as the disk has it), so
/// for one folder the two give the same text.
fn final_path(file: &File) -> io::Result<PathBuf> {
    let mut buffer = vec![0u16; 512];
    loop {
        let room = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        // SAFETY: `file`'s handle is live, and `buffer` is a live, writable buffer of `room`
        // UTF-16 units, the length passed; the call writes at most that many and keeps nothing.
        let wrote = unsafe {
            GetFinalPathNameByHandleW(file.as_raw_handle(), buffer.as_mut_ptr(), room, 0)
        } as usize;
        if wrote == 0 {
            return Err(io::Error::last_os_error());
        }
        if wrote < buffer.len() {
            buffer.truncate(wrote);
            return Ok(PathBuf::from(OsString::from_wide(&buffer)));
        }
        // Too small: `wrote` is the room it needs, the closing zero counted.
        if wrote > 32 * 1024 + 1 {
            return Err(io::Error::other("the folder's path is too long"));
        }
        buffer.resize(wrote, 0);
    }
}

/// Refuses an open folder that is a link, or not a folder.
fn plain_folder(dir: File) -> io::Result<File> {
    let (attributes, tag) = attributes_of(&dir)?;
    if attributes & FILE_ATTRIBUTE_DIRECTORY == 0 || is_link(attributes, tag) {
        return Err(io::Error::other("a link, or not a folder"));
    }
    Ok(dir)
}

/// Removes an open file or empty folder, as the standard library's removals do: the name goes
/// as soon as this handle closes, though others have it open (with delete sharing: a preview, a
/// virus scanner, a reader), and the read-only attribute does not stand in the way. A system or
/// file system that does not know that way ([`removes_the_old_way`]) is asked the old way,
/// where the name stays until the last handle closes and a read-only file is refused.
fn remove_on_close(file: &File) -> io::Result<()> {
    or_the_old_way(remove_posix(file), || remove_when_last_closed(file))
}

/// What `first` gave, or what `old` gives when `first` says the way it asked is not known here.
fn or_the_old_way(first: io::Result<()>, old: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    match first {
        Err(e) if removes_the_old_way(&e) => old(),
        other => other,
    }
}

/// Whether the failure says the information class or one of its flags is not known: a Windows
/// before 10 version 1809, or a file system (FAT, many network shares) without it. A driver
/// that does not implement the call at all (WinFsp, Dokan, cloud filters, VM shares) says
/// `ERROR_INVALID_FUNCTION`, which the standard library also takes this way.
fn removes_the_old_way(e: &io::Error) -> bool {
    [
        ERROR_INVALID_PARAMETER,
        ERROR_NOT_SUPPORTED,
        ERROR_INVALID_FUNCTION,
    ]
    .iter()
    .any(|&code| e.raw_os_error() == Some(code as i32))
}

/// `FileDispositionInfoEx`: delete, with POSIX semantics, whatever the read-only attribute says.
fn remove_posix(file: &File) -> io::Result<()> {
    let info = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_FLAG_DELETE
            | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS
            | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE,
    };
    // SAFETY: `file`'s handle is live and was opened with `DELETE`; `info` is a live struct of
    // the size passed, which is the one this information class reads.
    let ok = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfoEx,
            (&raw const info).cast(),
            size_of::<FILE_DISPOSITION_INFO_EX>() as u32,
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// `FileDispositionInfo`: marks the file to be removed when its last handle closes.
fn remove_when_last_closed(file: &File) -> io::Result<()> {
    let info = FILE_DISPOSITION_INFO { DeleteFile: 1 };
    // SAFETY: `file`'s handle is live and was opened with `DELETE`; `info` is a live struct of
    // the size passed, which is the one this information class reads.
    let ok = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&raw const info).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Renames the open file to `name` in the folder it is in, taking the place of whatever has
/// that name. A link under `name` is what goes, not the file it leads to.
///
/// This is the system's own call (`NtSetInformationFile`), for which a name with no root
/// directory and no separator means the file's own folder. Microsoft's page for
/// `FILE_RENAME_INFORMATION` says so: "A simple file name. (The RootDirectory member is NULL.)
/// In this case, the file is simply renamed within the same directory." The Win32 call over it
/// (`SetFileInformationByHandle`) is not used: it turns such a name into a path first, relative
/// to the process's current directory, and the file would be moved there.
///
/// The folder's handle is not passed as the root directory: that form names a target folder,
/// which the system then opens to write to it, and the hold on the folder ([`Folder::open`],
/// sharing reads only) refuses that with a sharing violation.
fn rename_in_place(file: &File, name: &OsStr) -> io::Result<()> {
    let wide = one_name(name)?;
    let name_bytes = wide.len() * 2;
    let size = offset_of!(FILE_RENAME_INFORMATION, FileName) + name_bytes + 2;
    // Whole `u64`s, so the buffer is aligned for the struct at its start, and zeroed.
    let mut buffer = vec![0u64; size.div_ceil(8)];
    let info = buffer.as_mut_ptr().cast::<FILE_RENAME_INFORMATION>();
    // SAFETY: `buffer` is at least `size` bytes, zeroed and aligned for the struct. The
    // fields written lie inside it, and the name is copied to `FileName`, where `name_bytes`
    // more bytes were reserved; `wide` holds that many and does not overlap.
    unsafe {
        (*info).Anonymous.ReplaceIfExists = 1;
        (*info).RootDirectory = null_mut();
        (*info).FileNameLength = name_bytes as u32;
        std::ptr::copy_nonoverlapping(
            wide.as_ptr(),
            (&raw mut (*info).FileName).cast::<u16>(),
            wide.len(),
        );
    }
    // SAFETY: an all-zero status block is a valid one for the call to fill.
    let mut status_block: IO_STATUS_BLOCK = unsafe { std::mem::zeroed() };
    // SAFETY: `file`'s handle is live and was opened with `DELETE`; `status_block` is live and
    // written by the call; `info` points to `size` live bytes laid out as this information
    // class reads them.
    let status = unsafe {
        NtSetInformationFile(
            file.as_raw_handle(),
            &mut status_block,
            info.cast_const().cast(),
            size as u32,
            FileRenameInformation,
        )
    };
    if status < 0 {
        // SAFETY: the call takes a status by value and returns a number.
        let code = unsafe { RtlNtStatusToDosError(status) };
        return Err(io::Error::from_raw_os_error(code as i32));
    }
    Ok(())
}

impl Folder {
    /// The library folder as the disk spells it, opened by that path once, to be the root of
    /// every later [`Folder::open`]. It is held for all of undo, so it is shared for reads and
    /// writes (the application and undo itself keep changing what is in it), but not for
    /// deletion: while it is held it cannot be renamed or removed.
    ///
    /// The open follows a junction on the way to the last name, as every open by path does;
    /// so the folder opened is asked where it is, and must be at `path`, the folder as the
    /// disk spelled it a moment before. Should a folder above the library have been swapped for
    /// a junction in between, the handle would name another folder than `path`, and every
    /// write would go there: that is refused (review finding C9).
    pub(super) fn root(path: &Path) -> io::Result<File> {
        let root = plain_folder(
            OpenOptions::new()
                .access_mode(FOLDER_ACCESS | SYNCHRONIZE)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | 0x0020_0000)
                .open(path)?,
        )?;
        if final_path(&root)? != path {
            return Err(io::Error::other(
                "the folder opened is not the one its path named a moment before",
            ));
        }
        Ok(root)
    }

    /// The folder at `path`, opened by that path as a removal by path would reach it (following
    /// junctions and links on the way), for the removals of a signed record
    /// ([`super::remove_checked_at`]). It is not held: it shares everything.
    pub(super) fn at(path: &Path) -> io::Result<Folder> {
        let dir = OpenOptions::new()
            .access_mode(FOLDER_ACCESS | SYNCHRONIZE)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)?;
        let (attributes, _) = attributes_of(&dir)?;
        if attributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
            return Err(io::Error::other("not a folder"));
        }
        Ok(Folder {
            dir,
            _held: Vec::new(),
        })
    }

    /// The file `name` in the folder, opened as itself with `access` and sharing `share`: a
    /// file, not a folder, and not a link.
    fn open_plain(&self, name: &OsStr, access: u32, share: u32) -> io::Result<File> {
        let file = open_at(
            &self.dir,
            name,
            access | FILE_READ_ATTRIBUTES,
            share,
            FILE_OPEN,
            FILE_NON_DIRECTORY_FILE,
        )?;
        let (attributes, tag) = attributes_of(&file)?;
        if is_link(attributes, tag) {
            return Err(io::Error::other("not a plain file"));
        }
        Ok(file)
    }

    pub(super) fn read(&self, name: &OsStr, max: u64) -> io::Result<Vec<u8>> {
        let shared = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        read_at_most(&mut self.open_plain(name, FILE_READ_DATA, shared)?, max)
    }

    /// Removes the file `name` only while it holds bytes `accept` takes: it is opened once, to
    /// read and to remove, sharing reads only, and removed by that handle (review finding C8).
    /// While it is open nobody can write to it, rename it, or rename another file over it (that
    /// takes opening it to remove it, which is not shared), so the bytes read are the bytes
    /// removed. `Ok(false)` when `accept` refuses them, and the file is then where it was. A
    /// file another program has open to write to or to remove cannot be opened this way: it
    /// is kept, with the system's reason.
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
        let mut file = self.open_plain(name, FILE_READ_DATA | DELETE, FILE_SHARE_READ)?;
        let bytes = read_at_most(&mut file, max)?;
        super::before_removing();
        if !accept(&file, &bytes) {
            return Ok(false);
        }
        remove_on_close(&file)?;
        Ok(true)
    }

    /// The folder `steps` below `root`, each step a folder's name, none of them a link; every
    /// step is opened relative to the folder before.
    pub(super) fn open(root: &File, steps: &[OsString]) -> io::Result<Folder> {
        let mut dir = root.try_clone()?;
        let mut held = Vec::new();
        for step in steps {
            let next = plain_folder(open_at(
                &dir,
                step,
                FOLDER_ACCESS,
                FILE_SHARE_READ,
                FILE_OPEN,
                FILE_DIRECTORY_FILE | FILE_OPEN_FOR_BACKUP_INTENT,
            )?)?;
            held.push(std::mem::replace(&mut dir, next));
        }
        Ok(Folder { dir, _held: held })
    }

    /// A new file in the folder, for writing, that can be renamed and removed by its handle.
    /// A link under the name, even one that leads nowhere, is a name that is taken.
    fn new_file(&self, name: &OsStr) -> io::Result<File> {
        open_at(
            &self.dir,
            name,
            FILE_GENERIC_WRITE | DELETE,
            FILE_SHARE_READ,
            FILE_CREATE,
            FILE_NON_DIRECTORY_FILE,
        )
    }

    /// Writes `bytes` to a file just made, and takes it away again when they cannot all be
    /// written.
    fn fill(mut file: File, bytes: &[u8]) -> io::Result<File> {
        match file.write_all(bytes).and_then(|()| file.sync_all()) {
            Ok(()) => Ok(file),
            Err(e) => {
                let _ = remove_on_close(&file);
                Err(e)
            }
        }
    }

    /// Removes `name` from the folder: a file, or with `folder` an empty folder. It is opened
    /// by handle as itself and removed by that handle ([`remove_on_close`]), so a link under
    /// the name is what goes, not what it leads to.
    pub(super) fn remove(&self, name: &OsStr, folder: bool) -> io::Result<()> {
        let options = if folder {
            FILE_DIRECTORY_FILE | FILE_OPEN_FOR_BACKUP_INTENT
        } else {
            FILE_NON_DIRECTORY_FILE
        };
        let doomed = open_at(
            &self.dir,
            name,
            DELETE | FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            FILE_OPEN,
            options,
        )?;
        remove_on_close(&doomed)
    }

    pub(super) fn create_new(&self, name: &OsStr, bytes: &[u8]) -> io::Result<()> {
        Folder::fill(self.new_file(name)?, bytes).map(drop)
    }

    pub(super) fn replace(
        &self,
        name: &OsStr,
        bytes: &[u8],
        check: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        // Opened only to ask what it is, sharing everything, and closed before the rename.
        let old = open_at(
            &self.dir,
            name,
            FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            FILE_OPEN,
            FILE_NON_DIRECTORY_FILE,
        )?;
        let (attributes, tag) = attributes_of(&old)?;
        drop(old);
        if is_link(attributes, tag) {
            return Err(io::Error::other("not a plain file"));
        }
        if attributes & FILE_ATTRIBUTE_READONLY != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the file is read-only",
            ));
        }
        let mut last = io::Error::from(io::ErrorKind::AlreadyExists);
        for attempt in 0..TEMP_TRIES {
            let file = match self.new_file(&temporary(name, attempt)) {
                Ok(file) => file,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    last = e;
                    continue;
                }
                Err(e) => return Err(e),
            };
            let file = Folder::fill(file, bytes)?;
            return check()
                .and_then(|()| rename_in_place(&file, name))
                .inspect_err(|_| {
                    let _ = remove_on_close(&file);
                });
        }
        Err(last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::IO::DeviceIoControl;

    const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
    const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
    const ERROR_SHARING_VIOLATION: i32 = 32;

    fn scratch(tag: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "mdshared-runs-confined-win-{tag}-{}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch folder");
        std::fs::canonicalize(&dir).expect("there")
    }

    /// Turns the empty folder `dir` into a junction to `target`, as another program would: the
    /// folder opened with `access`, sharing everything, and `FSCTL_SET_REPARSE_POINT` with a
    /// mount point's data. `Err` is the system's error code for whichever step refused.
    fn make_junction(dir: &Path, target: &Path, access: u32) -> Result<(), i32> {
        let folder = OpenOptions::new()
            .access_mode(access)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | 0x0020_0000)
            .open(dir)
            .map_err(|e| e.raw_os_error().unwrap_or(-1))?;
        let plain = target.to_string_lossy();
        let plain = plain.strip_prefix(r"\\?\").unwrap_or(&plain).to_string();
        let substitute: Vec<u16> = format!(r"\??\{plain}").encode_utf16().collect();
        let print: Vec<u16> = plain.encode_utf16().collect();
        let (sub_bytes, print_bytes) = (substitute.len() * 2, print.len() * 2);
        let mut data: Vec<u8> = Vec::new();
        for unit in substitute
            .iter()
            .chain([0u16].iter())
            .chain(&print)
            .chain([0u16].iter())
        {
            data.extend_from_slice(&unit.to_le_bytes());
        }
        let mut buffer: Vec<u8> = Vec::new();
        buffer.extend_from_slice(&IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
        for field in [data.len() + 8, 0, 0, sub_bytes, sub_bytes + 2, print_bytes] {
            buffer.extend_from_slice(&(field as u16).to_le_bytes());
        }
        buffer.extend_from_slice(&data);
        let mut returned = 0u32;
        // SAFETY: the handle is live; `buffer` is a live slice of the length passed, which the
        // call only reads; there is no output buffer (null, 0); `returned` is live; the call
        // is synchronous (no overlapped structure).
        let ok = unsafe {
            DeviceIoControl(
                folder.as_raw_handle(),
                FSCTL_SET_REPARSE_POINT,
                buffer.as_ptr().cast(),
                buffer.len() as u32,
                null_mut(),
                0,
                &mut returned,
                null_mut(),
            )
        };
        if ok == 0 {
            Err(io::Error::last_os_error().raw_os_error().unwrap_or(-1))
        } else {
            Ok(())
        }
    }

    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_WRITE_ATTRIBUTES: u32 = 0x100;

    /// The helper does make a junction of a folder nobody holds, so a refusal below is the
    /// hold's doing and not the helper's.
    #[test]
    fn the_helper_turns_an_empty_folder_nobody_holds_into_a_junction() {
        let dir = scratch("helper");
        let (empty, target) = (dir.join("empty"), dir.join("target"));
        std::fs::create_dir_all(&empty).unwrap();
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("seen.txt"), "through").unwrap();
        make_junction(&empty, &target, GENERIC_WRITE | FILE_WRITE_ATTRIBUTES).expect("converted");
        assert_eq!(
            std::fs::read_to_string(empty.join("seen.txt")).unwrap(),
            "through"
        );
        let _ = std::fs::remove_dir(&empty);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The second review's proof, as a test: an empty folder that is held cannot be opened to
    /// write to it, so it cannot be made a junction by the way the reviewer's script did it.
    /// And whatever another program manages all the same, a file made through the held folder
    /// is made in that folder and never where a link leads.
    #[test]
    fn an_empty_folder_that_is_held_cannot_be_made_a_junction_and_leads_nowhere_else() {
        let dir = scratch("held");
        let (library, target) = (dir.join("library"), dir.join("target"));
        std::fs::create_dir_all(library.join("Sub").join("Empty")).unwrap();
        std::fs::create_dir_all(&target).unwrap();
        let steps = [OsString::from("Sub"), OsString::from("Empty")];
        let held = Folder::open(&Folder::root(&library).expect("root"), &steps).expect("reached");
        let empty = library.join("Sub").join("Empty");
        // As the reviewer's script opened it: to write data and attributes.
        assert_eq!(
            make_junction(&empty, &target, GENERIC_WRITE | FILE_WRITE_ATTRIBUTES),
            Err(ERROR_SHARING_VIOLATION)
        );
        // With the least that could do it: attributes alone, an access that takes no part in
        // sharing, so no hold can refuse it. Where the system lets that turn the folder into a
        // junction (Windows 11 does), the hold has not kept the folder what it was; the file
        // still does not go where the junction leads, because it is made in the folder that
        // was opened, by its handle, and that folder now refuses a new name.
        let converted = make_junction(&empty, &target, FILE_WRITE_ATTRIBUTES);
        let made = held.create_new(OsStr::new("new.md"), b"planted");
        assert_eq!(converted.is_ok(), made.is_err(), "{converted:?} {made:?}");
        assert!(
            std::fs::read_dir(&target).unwrap().next().is_none(),
            "nothing is made where a link would lead: {converted:?} {made:?}"
        );
        // The folders above it are held too, and none can be renamed away.
        assert!(std::fs::rename(library.join("Sub"), library.join("Renamed")).is_err());
        drop(held);
        if converted.is_err() {
            assert_eq!(
                std::fs::read_to_string(empty.join("new.md")).unwrap(),
                "planted"
            );
        }
        let _ = std::fs::remove_dir(&empty);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Sets a reparse point of another maker's on the empty folder `dir`: a tag with a
    /// maker's identifier and no data, as a cloud or archive product would.
    fn set_foreign_tag(dir: &Path, tag: u32) -> Result<(), i32> {
        let folder = OpenOptions::new()
            .access_mode(GENERIC_WRITE)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | 0x0020_0000)
            .open(dir)
            .map_err(|e| e.raw_os_error().unwrap_or(-1))?;
        let mut buffer: Vec<u8> = Vec::new();
        buffer.extend_from_slice(&tag.to_le_bytes());
        buffer.extend_from_slice(&0u16.to_le_bytes());
        buffer.extend_from_slice(&0u16.to_le_bytes());
        buffer.extend_from_slice(b"mdshared-testtag");
        let mut returned = 0u32;
        // SAFETY: as in `make_junction`: a live handle, a live input slice of the length
        // passed, no output buffer, a live count, and a synchronous call.
        let ok = unsafe {
            DeviceIoControl(
                folder.as_raw_handle(),
                FSCTL_SET_REPARSE_POINT,
                buffer.as_ptr().cast(),
                buffer.len() as u32,
                null_mut(),
                0,
                &mut returned,
                null_mut(),
            )
        };
        if ok == 0 {
            Err(io::Error::last_os_error().raw_os_error().unwrap_or(-1))
        } else {
            Ok(())
        }
    }

    #[test]
    fn a_read_only_file_is_removed() {
        let dir = scratch("read-only");
        let file = dir.join("note.md");
        std::fs::write(&file, "x").unwrap();
        let mut permissions = std::fs::metadata(&file).expect("there").permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&file, permissions).expect("read-only");
        let folder = Folder::open(&Folder::root(&dir).expect("root"), &[]).expect("reached");
        folder
            .remove(OsStr::new("note.md"), false)
            .expect("removed");
        assert!(std::fs::symlink_metadata(&file).is_err());
        drop(folder);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// As a preview or a virus scanner holds it: the name is gone at once all the same, so the
    /// folder it was in is empty and can be removed while the other handle is still open.
    #[test]
    fn a_file_another_has_open_is_gone_by_name_at_once_and_its_folder_can_be_removed() {
        let dir = scratch("open-elsewhere");
        let sub = dir.join("Sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("note.md"), "x").unwrap();
        let reader = File::open(sub.join("note.md")).expect("opened");
        let inside = Folder::open(&Folder::root(&dir).expect("root"), &[OsString::from("Sub")])
            .expect("reached");
        inside
            .remove(OsStr::new("note.md"), false)
            .expect("removed");
        assert_eq!(std::fs::read_dir(&sub).unwrap().count(), 0);
        drop(inside);
        let top = Folder::open(&Folder::root(&dir).expect("root"), &[]).expect("reached");
        top.remove(OsStr::new("Sub"), true).expect("the folder");
        assert!(!sub.exists());
        drop(reader);
        drop(top);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The old way is taken for the three codes that say the new one is not known, and for no
    /// other; when it is taken, it does remove.
    #[test]
    fn the_old_way_of_removing_is_taken_only_where_the_new_one_is_not_known() {
        let dir = scratch("old-way");
        for code in [
            ERROR_INVALID_PARAMETER,
            ERROR_NOT_SUPPORTED,
            ERROR_INVALID_FUNCTION,
        ] {
            let path = dir.join("note.md");
            std::fs::write(&path, "x").unwrap();
            let doomed = OpenOptions::new()
                .access_mode(DELETE)
                .open(&path)
                .expect("opened");
            let refused = Err(io::Error::from_raw_os_error(code as i32));
            or_the_old_way(refused, || remove_when_last_closed(&doomed)).expect("the old way");
            drop(doomed);
            assert!(!path.exists(), "{code}");
        }
        for e in [
            io::Error::from_raw_os_error(5),
            io::Error::from_raw_os_error(145),
            io::Error::other("no code"),
        ] {
            let kind = e.kind();
            let got = or_the_old_way(Err(e), || panic!("not the old way"));
            assert_eq!(got.expect_err("as it was").kind(), kind);
        }
        or_the_old_way(Ok(()), || panic!("not the old way")).expect("done already");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_tags_that_lead_elsewhere_are_links() {
        // Links: a junction, a symbolic link, the other name surrogates, and the three named.
        for tag in [
            0xA000_0003u32,
            0xA000_000C,
            0xA000_0019,
            0xA000_001D,
            0xA000_0027,
            0xA000_1027,
            0xA000_0022,
            0x2000_1234,
            0x8000_000A,
            0x8000_0012,
            0x8000_001B,
        ] {
            assert!(redirects(tag), "{tag:#x}");
            assert!(is_link(FILE_ATTRIBUTE_REPARSE_POINT, tag), "{tag:#x}");
            // Without the attribute there is no reparse point, whatever the number says.
            assert!(!is_link(FILE_ATTRIBUTE_DIRECTORY, tag), "{tag:#x}");
        }
        // The file itself: cloud files (OneDrive), compression, deduplication, projected
        // files, a Unix socket, a container layer's file, another maker's tag, and none.
        for tag in [
            0x9000_001Au32,
            0x9000_101A,
            0x9000_F01A,
            0x8000_0021,
            0x8000_0017,
            0x8000_0013,
            0x9000_001C,
            0x8000_0023,
            0x8000_0018,
            0x8000_001E,
            0x0000_1234,
            0,
        ] {
            assert!(!redirects(tag), "{tag:#x}");
            assert!(!is_link(FILE_ATTRIBUTE_REPARSE_POINT, tag), "{tag:#x}");
        }
    }

    /// On the disk: a folder with a reparse point that is no link is walked through like any
    /// folder, and one that is a junction is refused.
    #[test]
    fn a_folder_with_a_tag_that_is_no_link_is_reached_and_a_junction_is_not() {
        let dir = scratch("tags");
        let (tagged, junction, target) = (dir.join("Tagged"), dir.join("Junction"), dir.join("t"));
        for folder in [&tagged, &junction, &target] {
            std::fs::create_dir_all(folder).unwrap();
        }
        set_foreign_tag(&tagged, 0x0000_1234).expect("tagged");
        make_junction(&junction, &target, GENERIC_WRITE).expect("a junction");
        let reached = Folder::open(
            &Folder::root(&dir).expect("root"),
            &[OsString::from("Tagged")],
        )
        .expect("reached");
        let (attributes, tag) = attributes_of(&reached.dir).expect("asked");
        assert_ne!(attributes & FILE_ATTRIBUTE_REPARSE_POINT, 0);
        assert_eq!(tag, 0x0000_1234);
        drop(reached);
        assert!(
            Folder::open(
                &Folder::root(&dir).expect("root"),
                &[OsString::from("Junction")]
            )
            .is_err()
        );
        assert!(Folder::open(&Folder::root(&dir).expect("root"), &[OsString::from("t")]).is_ok());
        let _ = std::fs::remove_dir(&junction);
        let _ = std::fs::remove_dir(&tagged);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_name_that_is_more_than_one_step_is_refused() {
        let dir = scratch("names");
        std::fs::create_dir_all(dir.join("Sub")).unwrap();
        std::fs::write(dir.join("Sub").join("note.md"), "old").unwrap();
        let folder = Folder::open(&Folder::root(&dir).expect("root"), &[]).expect("reached");
        for name in [
            "",
            ".",
            "..",
            "Sub\\new.md",
            "Sub/new.md",
            "new.md:stream",
            "..\\x",
        ] {
            assert!(
                folder.create_new(OsStr::new(name), b"x").is_err(),
                "{name:?}"
            );
            assert!(
                folder.replace(OsStr::new(name), b"x", || Ok(())).is_err(),
                "{name:?}"
            );
        }
        assert!(
            Folder::open(
                &Folder::root(&dir).expect("root"),
                &[OsString::from("Sub\\..")]
            )
            .is_err()
        );
        assert_eq!(std::fs::read_dir(dir.join("Sub")).unwrap().count(), 1);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        // A name in another case is the same file, as everywhere on Windows. The name is one
        // no file of the process's current folder has, to see that nothing is put there: a
        // rename by handle with no root directory would move the file to that folder.
        drop(folder);
        let odd = format!("NOTE-{}.MD", std::process::id());
        std::fs::rename(dir.join("Sub").join("note.md"), dir.join("Sub").join(&odd)).unwrap();
        let sub = Folder::open(&Folder::root(&dir).expect("root"), &[OsString::from("SUB")])
            .expect("reached");
        sub.replace(OsStr::new(&odd.to_lowercase()), b"new", || Ok(()))
            .expect("replaced");
        let here = std::env::current_dir().expect("a current folder");
        assert!(!here.join(&odd).exists(), "nothing in {}", here.display());
        assert_eq!(std::fs::read_dir(dir.join("Sub")).unwrap().count(), 1);
        drop(sub);
        std::fs::rename(dir.join("Sub").join(&odd), dir.join("Sub").join("note.md")).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("Sub").join("note.md")).unwrap(),
            "new"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
