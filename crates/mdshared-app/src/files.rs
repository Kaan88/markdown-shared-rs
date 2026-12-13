//! Reading files from disk: change stamps, a read that waits out a half-finished save, text
//! decoding, writing a new file that never replaces one, and replacing a file of the owner's
//! through a temporary name that cannot be one of the owner's. The rename that never replaces
//! a file is the system's own, in `files/no_replace.rs` (feature `full`).

use std::fmt;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[cfg(feature = "full")]
mod no_replace;

/// What the change detector compares: a missing file is a state of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileStamp {
    Missing,
    Present {
        modified: Option<SystemTime>,
        size: u64,
    },
}

pub fn stamp(path: &Path) -> FileStamp {
    match std::fs::metadata(path) {
        Ok(m) => FileStamp::Present {
            modified: m.modified().ok(),
            size: m.len(),
        },
        Err(_) => FileStamp::Missing,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    TooLarge,
    StillChanging,
    Io(String),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::TooLarge => f.write_str("File exceeds the size limit"),
            LoadError::StillChanging => {
                f.write_str("File is still changing; wait for the save to finish and retry")
            }
            LoadError::Io(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for LoadError {}

const READ_ATTEMPTS: u32 = 3;
const RETRY_DELAY: Duration = Duration::from_millis(40);

pub struct Loaded {
    pub bytes: Vec<u8>,
    pub stamp: FileStamp,
}

/// Reads a file of at most `max_bytes`, retrying while it changes underneath the read so a
/// half-finished save is not shown.
pub fn read_stable(path: &Path, max_bytes: usize) -> Result<Loaded, LoadError> {
    let mut last_valid = None;
    for attempt in 0..READ_ATTEMPTS {
        if attempt > 0 {
            std::thread::sleep(RETRY_DELAY);
        }
        let before = stamp(path);
        let bytes = read_limited(path, max_bytes)?;
        let after = stamp(path);
        let unchanged = before == after
            && matches!(after, FileStamp::Present { size, .. } if size == bytes.len() as u64);
        if !unchanged {
            continue;
        }
        // Invalid UTF-8 can also mean a save caught mid-write, so it gets the same retries.
        let valid = has_valid_encoding(&bytes);
        last_valid = Some(Loaded {
            bytes,
            stamp: after,
        });
        if valid {
            break;
        }
    }
    last_valid.ok_or(LoadError::StillChanging)
}

fn read_limited(path: &Path, max_bytes: usize) -> Result<Vec<u8>, LoadError> {
    read_bounded(path, max_bytes).map_err(|e| match e.kind() {
        io::ErrorKind::FileTooLarge => LoadError::TooLarge,
        _ => LoadError::Io(e.to_string()),
    })
}

/// The bytes of the file `path` when it holds at most `max_bytes`, read once and never further
/// than one byte past the limit: the file is opened, its length asked of the open file, and the
/// read itself stops at `max_bytes + 1`, so a file that grows after its length was asked (or
/// one whose length the system does not tell) still costs no more memory than the limit. A
/// larger file is [`io::ErrorKind::FileTooLarge`]; a file that is not there or cannot be read
/// is the system's own error, kind kept ([`io::ErrorKind::NotFound`] for no file).
/// The open file must be regular. Unix opens nonblocking so a FIFO cannot delay that check.
///
/// This is one read with no waiting: [`read_stable`] is the read that waits out a save in
/// progress, for a file that is shown.
pub fn read_bounded(path: &Path, max_bytes: usize) -> io::Result<Vec<u8>> {
    read_bounded_with(path, max_bytes, true)
}

pub(crate) fn read_bounded_with(
    path: &Path,
    max_bytes: usize,
    follow: bool,
) -> io::Result<Vec<u8>> {
    let too_large = || {
        io::Error::new(
            io::ErrorKind::FileTooLarge,
            format!("the file holds more than {max_bytes} bytes"),
        )
    };
    let file = open_regular(path, follow)?;
    let len = file.metadata()?.len();
    if len > max_bytes as u64 {
        return Err(too_large());
    }
    #[cfg(test)]
    note_content_read(path);
    let mut bytes = Vec::with_capacity(len as usize);
    file.take((max_bytes as u64).saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() > max_bytes {
        return Err(too_large());
    }
    Ok(bytes)
}

#[cfg(test)]
type ContentReadHook = Box<dyn Fn(&Path)>;

#[cfg(test)]
thread_local! {
    pub(crate) static CONTENT_READ: std::cell::RefCell<Option<ContentReadHook>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn note_content_read(path: &Path) {
    CONTENT_READ.with(|hook| {
        if let Some(hook) = hook.borrow().as_ref() {
            hook(path);
        }
    });
}

/// Opens outside text through a regular-file descriptor. On Unix a FIFO that appears
/// before the open cannot hold the reader waiting for a writer.
pub(crate) fn open_regular(path: &Path, follow: bool) -> io::Result<std::fs::File> {
    if !follow && !path.symlink_metadata()?.is_file() {
        return Err(not_a_file(path));
    }
    let mut options = std::fs::File::options();
    options.read(true);
    set_regular_open_flags(&mut options, follow);
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(not_a_file(path));
    }
    Ok(file)
}

pub(crate) fn set_regular_open_flags(options: &mut std::fs::OpenOptions, follow: bool) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | if follow { 0 } else { libc::O_NOFOLLOW });
    }
    #[cfg(windows)]
    if !follow {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    #[cfg(not(any(unix, windows)))]
    let _ = (options, follow);
}

fn has_valid_encoding(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xFF, 0xFE])
        || bytes.starts_with(&[0xFE, 0xFF])
        || std::str::from_utf8(bytes).is_ok()
}

/// Whether [`decode`] reads `bytes` as UTF-16: a UTF-16 byte order mark at the start, or just
/// after a UTF-8 one. A writer that takes only UTF-8 refuses such bytes, since written back as
/// UTF-8 every letter would change (review of the audit 4 fixes, RB5).
pub fn utf16_marked(bytes: &[u8]) -> bool {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF])
}

/// Decodes file bytes to text with any BOM removed. The flag reports replaced invalid input.
pub fn decode(bytes: &[u8]) -> (std::borrow::Cow<'_, str>, bool) {
    use std::borrow::Cow;
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return decode_utf16(rest, u16::from_le_bytes);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return decode_utf16(rest, u16::from_be_bytes);
    }
    match String::from_utf8_lossy(bytes) {
        Cow::Borrowed(s) => (Cow::Borrowed(s), false),
        Cow::Owned(s) => (Cow::Owned(s), true),
    }
}

fn decode_utf16(bytes: &[u8], read: fn([u8; 2]) -> u16) -> (std::borrow::Cow<'_, str>, bool) {
    let units = bytes.as_chunks::<2>().0.iter().map(|c| read(*c));
    let mut invalid = !bytes.len().is_multiple_of(2);
    let text: String = char::decode_utf16(units)
        .map(|r| {
            r.unwrap_or_else(|_| {
                invalid = true;
                char::REPLACEMENT_CHARACTER
            })
        })
        .collect();
    (text.into(), invalid)
}

/// How many temporary names are tried before giving up when each is already taken.
const TEMP_TRIES: u32 = 8;

/// Creates `path` holding `bytes`, and refuses if the name is taken, so no file is ever replaced.
///
/// The bytes go to a temporary name beside the target first — `name.part`, or a name with the
/// process id in it when that one is already taken — and are flushed and synced to the disk
/// there. Only then is the temporary renamed onto the target, so a crash or a power cut leaves
/// either no file at the target or the whole of it, never half of it. The temporary is removed
/// on every way out of this function, a refusal included; a process killed while it writes
/// leaves its `.part` behind, as nothing of ours runs then, and the next attempt takes the next
/// name rather than that one.
///
/// When the name is taken it returns [`io::ErrorKind::AlreadyExists`], and the file that is
/// there is not opened, changed or read.
///
/// The last step puts the temporary under its name only while nothing has that name, in one
/// step the file system takes, so a file another program makes under the name at the last
/// instant is never replaced: that is [`io::ErrorKind::AlreadyExists`] too, the other file is
/// left as it is, and the temporary is removed (review of mdedit #51, finding 1). The step is,
/// in turn, the first of these the system and the file system can do:
///
/// 1. With the `full` feature, a rename that refuses a taken name: `MoveFileExW` without
///    `MOVEFILE_REPLACE_EXISTING` on Windows, `renameat2(RENAME_NOREPLACE)` on Linux (x86-64
///    and ARM64), `renamex_np(RENAME_EXCL)` on macOS.
/// 2. A hard link from the name to the temporary, which fails when the name is taken, and then
///    the temporary's own name removed (a removal that fails leaves that second name behind,
///    and the file is made all the same). Without the `full` feature this is the first way.
///
/// Each way goes on to the next only when the system says it cannot do it here (the few
/// "not supported" answers of each system, nothing else): any other failure of the rename or
/// of the link (a refused permission, a full disk, a broken network) is the answer, as the
/// system gave it. Where neither way exists (a file system with no hard links and no such
/// rename, say FAT without the `full` feature, or an old network share), nothing is written:
/// the answer is [`io::ErrorKind::Unsupported`], in words an application can show. There is
/// no way left that could replace a file (review of toolkit #369, finding 1: the check and
/// plain rename that was the last way before could replace a file made between the two).
///
/// Two calls of this function in one process cannot collide with each other: each writes a
/// temporary of its own.
///
/// The folder is not made: a missing parent is [`io::ErrorKind::NotFound`]. The bytes are
/// written as given, with no BOM added and no line ending changed.
pub fn create_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    create_new_checked(path, bytes, |_staged| {
        #[cfg(feature = "full")]
        observe_move_stage(path, bytes, _staged)?;
        Ok(())
    })
}

pub(crate) fn create_new_checked(
    path: &Path,
    bytes: &[u8],
    before_publish: impl FnOnce(&std::fs::File) -> io::Result<()>,
) -> io::Result<()> {
    use std::io::Write;
    // Refuse before writing anything, so a taken name costs no temporary file at all.
    match std::fs::symlink_metadata(path) {
        Ok(_) => return Err(already_exists(path)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let (mut file, temp) = create_temporary(path, None)?;
    let written = file
        .write_all(bytes)
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_all())
        .and_then(|()| before_publish(&file));
    drop(file);
    if let Err(e) = written {
        let _ = std::fs::remove_file(&temp);
        return Err(e);
    }
    // A second early refusal: the name may have been taken while the bytes were being written.
    // The real one is the step below, which refuses a taken name by itself.
    match std::fs::symlink_metadata(path) {
        Ok(_) => {
            let _ = std::fs::remove_file(&temp);
            return Err(already_exists(path));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => {
            let _ = std::fs::remove_file(&temp);
            return Err(e);
        }
    }
    #[cfg(test)]
    if let Some(now) = BEFORE_PUBLISH.with(|hook| hook.borrow_mut().take()) {
        now();
    }
    #[cfg(test)]
    let published = match WAYS.with(|ways| ways.borrow_mut().take()) {
        Some(ways) => ways(&temp, path),
        None => publish(&temp, path),
    };
    #[cfg(not(test))]
    let published = publish(&temp, path);
    if let Err(e) = published {
        let _ = std::fs::remove_file(&temp);
        return Err(match e.kind() {
            io::ErrorKind::AlreadyExists => already_exists(path),
            _ => e,
        });
    }
    // The rename itself, on systems where a folder can be synced.
    #[cfg(unix)]
    if let Some(dir) = path.parent()
        && let Ok(d) = std::fs::File::open(dir)
    {
        let _ = d.sync_all();
    }
    Ok(())
}

/// A way of putting a temporary under its name, as a test gives it to [`create_new`].
#[cfg(test)]
type Way = Box<dyn FnOnce(&Path, &Path) -> io::Result<()>>;

#[cfg(test)]
thread_local! {
    /// A test's moment in [`create_new`] between its last check that the name is free and the
    /// step that puts the file under it: what another program making the same name might do
    /// just then.
    static BEFORE_PUBLISH: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
    /// A test's stand-in for [`publish`] in [`create_new`]: usually [`publish_with`] with each
    /// way's answer chosen, as a system might give it.
    static WAYS: std::cell::RefCell<Option<Way>> = const { std::cell::RefCell::new(None) };
}

/// Puts the finished temporary `temp` under the name `path`, never over a file: the first of
/// the ways [`create_new`] lists that this system and file system can do. `AlreadyExists` when
/// the name is taken, `Unsupported` when no way here refuses a taken name, and the temporary
/// is then still there for the caller to remove.
fn publish(temp: &Path, path: &Path) -> io::Result<()> {
    publish_with(temp, path, native_rename, publish_by_link)
}

/// [`publish`] with its two ways given, so a test can make each answer what a system might.
/// The second way is tried only when the first says `Unsupported`; when both do, the answer is
/// [`no_safe_way`], and nothing has been written under `path`.
fn publish_with(
    temp: &Path,
    path: &Path,
    native: impl FnOnce(&Path, &Path) -> io::Result<()>,
    link: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    match native(temp, path) {
        Err(e) if e.kind() == io::ErrorKind::Unsupported => {}
        done => return done,
    }
    match link(temp, path) {
        Err(e) if e.kind() == io::ErrorKind::Unsupported => Err(no_safe_way(path, &e)),
        done => done,
    }
}

/// What [`create_new`] says when the file system has no way to add a file that refuses a
/// taken name: nothing was written, and why, in words an application can show, with what the
/// system said of the hard link (`link`) after them, so its own cause (a Linux `EPERM` has more
/// than one) is not lost (review of toolkit #371, finding 10). The error inside is `link`'s,
/// for an application that reads it ([`std::error::Error::source`]).
fn no_safe_way(path: &Path, link: &io::Error) -> io::Error {
    let said = link
        .get_ref()
        .map_or_else(|| link.to_string(), ToString::to_string);
    io::Error::new(
        io::ErrorKind::Unsupported,
        NoSafeWay {
            words: format!(
                "this drive cannot add a file without the risk of replacing one of the same \
                 name (it has no hard links and no rename that refuses a taken name), so \
                 nothing was written: {} (the system said: {said})",
                path.display()
            ),
            link: io::Error::new(link.kind(), said),
        },
    )
}

/// The error of [`no_safe_way`]: its words, and the hard link's own error as its source.
#[derive(Debug)]
struct NoSafeWay {
    words: String,
    link: io::Error,
}

impl std::fmt::Display for NoSafeWay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.words)
    }
}

impl std::error::Error for NoSafeWay {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.link)
    }
}

/// The first way of [`publish`]: the system's rename that refuses a taken name, with the
/// `full` feature; `Unsupported` without it.
fn native_rename(temp: &Path, path: &Path) -> io::Result<()> {
    #[cfg(feature = "full")]
    return no_replace::rename(temp, path);
    #[cfg(not(feature = "full"))]
    {
        let _ = (temp, path);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "no rename that refuses a taken name without the full feature",
        ))
    }
}

/// The second way of [`publish`]: a hard link from `path` to `temp`, which the system refuses
/// when the name is taken, and then `temp`'s own name removed. `Unsupported` only when the
/// system says this file system has no hard links ([`no_hard_links`]); every other failure as
/// the system gave it.
fn publish_by_link(temp: &Path, path: &Path) -> io::Result<()> {
    link_answer(std::fs::hard_link(temp, path))?;
    // The file is under its name, whole; a temporary name left behind is only clutter, and the
    // answer stays that the file is made: an error here would have the caller think it was not
    // (review of toolkit #371, finding 11; ROADMAP has what saying so would need).
    let _ = remove_temporary(temp);
    Ok(())
}

/// Removes the temporary name `temp` that [`publish_by_link`] leaves beside a made file. A test
/// can make it fail ([`TEMPORARY_STAYS`]), as a scanner holding the file open does on Windows.
fn remove_temporary(temp: &Path) -> io::Result<()> {
    #[cfg(test)]
    if TEMPORARY_STAYS.with(std::cell::Cell::get) {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    std::fs::remove_file(temp)
}

#[cfg(test)]
thread_local! {
    /// Whether [`remove_temporary`] fails in this test.
    static TEMPORARY_STAYS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// What a hard link's answer means for [`publish_by_link`]: a refusal that says the file
/// system has no hard links becomes `Unsupported`, so the caller knows no way is left; a taken
/// name and every other error stay as they are.
fn link_answer(linked: io::Result<()>) -> io::Result<()> {
    match linked {
        Err(e) if no_hard_links(&e) => Err(io::Error::new(io::ErrorKind::Unsupported, e)),
        other => other,
    }
}

/// Whether a hard link's error is the system saying that this file system has no hard links,
/// and nothing else: `ERROR_INVALID_FUNCTION` and `ERROR_NOT_SUPPORTED` on Windows (FAT,
/// exFAT, some shares); `EPERM` and `EOPNOTSUPP` on Linux (`link(2)` gives `EPERM` for a file
/// system that has none; for the temporary, a file this process just made, its other causes,
/// a folder or an immutable file, cannot be); `ENOTSUP` and `EOPNOTSUPP` on macOS. Rust's own
/// `Unsupported` (no such call on this system) too. The numbers are written out because
/// `libc` is there only with the `full` feature.
fn no_hard_links(e: &io::Error) -> bool {
    if e.kind() == io::ErrorKind::Unsupported {
        return true;
    }
    let Some(code) = e.raw_os_error() else {
        return false;
    };
    #[cfg(windows)]
    let codes: &[i32] = &[1, 50]; // ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED
    #[cfg(target_os = "linux")]
    let codes: &[i32] = &[1, 95]; // EPERM, EOPNOTSUPP
    #[cfg(target_os = "macos")]
    let codes: &[i32] = &[45, 102]; // ENOTSUP, EOPNOTSUPP
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    let codes: &[i32] = &[];
    codes.contains(&code)
}

/// Writes `bytes` over the file at `path`, or makes it when it is not there: the write for a
/// file of the owner's (a rewrite, its undo, a library file, a moved note). With the `full`
/// feature, `settings::write_atomic` is the write for the application's own settings files.
///
/// The bytes go to a temporary name of this function's own beside the file (`name.part`, or a
/// name with the process id in it), made with `create_new`, so a file of the owner's called
/// `name.tmp` or `name.part` is never opened, truncated or renamed away. They are flushed and
/// synced, the file's permissions are put on the temporary (so a file only its owner may read
/// stays so, and a script keeps its executable bit), and the temporary is renamed over the
/// file. The temporary is removed on every way out but the last, and a failed rename leaves the
/// file as it was.
///
/// A read-only file is refused ([`io::ErrorKind::PermissionDenied`]), on every system alike: on
/// Windows the rename would fail, and elsewhere it would replace the file anyway. A link is
/// written through: the file it leads to is the one replaced, and the link stays. Anything that
/// is not a file is refused. The folder is not made. A hard link to the file is split by the
/// rename (the other name keeps the old bytes); so are what a rename never carries, a Windows
/// file's own access list and its alternate streams.
pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    replace_inner(path, bytes, true, false, |_| Ok(()))
}

/// Replaces an existing file under the same nonblocking target locks as run publication.
/// Returns `WouldBlock` when another toolkit writer owns the target. The file itself stays
/// available to readers and to independent editors while the lock is held.
#[cfg(feature = "full")]
pub fn replace_coordinated(path: &Path, bytes: &[u8]) -> io::Result<()> {
    replace_checked(path, bytes, |_| Ok(()))
}

#[cfg(feature = "full")]
pub(crate) fn identity(file: &std::fs::File) -> io::Result<String> {
    identity_for(file, true)
}

#[cfg(feature = "full")]
fn identity_for(file: &std::fs::File, durable: bool) -> io::Result<String> {
    #[cfg(test)]
    if durable && NO_TEST_FILE_GENERATION.with(std::cell::Cell::get) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "The filesystem does not give this file a stable generation.",
        ));
    }
    let _ = durable;
    #[cfg(unix)]
    let id = {
        use std::os::unix::fs::MetadataExt;
        let meta = file.metadata()?;
        let created = meta.created().ok();
        if durable && created.is_none() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "The filesystem does not give this file a stable generation.",
            ));
        }
        format!("unix:{}:{}:{:?}", meta.dev(), meta.ino(), created)
    };
    #[cfg(windows)]
    let id = format!(
        "windows:{:?}",
        crate::runs::file_id_windows::of_file(file)
            .ok_or_else(|| io::Error::other("The filesystem did not supply a file identity."))?
    );
    #[cfg(not(any(unix, windows)))]
    let id = return Err(io::ErrorKind::Unsupported.into());
    Ok(crate::update::sha256_hex(id.as_bytes()))
}

#[cfg(all(test, feature = "full"))]
thread_local! {
    pub(crate) static NO_TEST_FILE_GENERATION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static AFTER_TARGET_UNLOCK: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const {
        std::cell::RefCell::new(None)
    };
}

#[cfg(feature = "full")]
pub(crate) fn directory_identity(path: &Path) -> io::Result<String> {
    identity(&open_directory(path)?)
}

#[cfg(feature = "full")]
fn open_directory(path: &Path) -> io::Result<std::fs::File> {
    if !path.symlink_metadata()?.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    let mut options = std::fs::File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        };
        options.custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
    }
    #[cfg(unix)]
    set_regular_open_flags(&mut options, false);
    let file = options.open(path)?;
    if !file.metadata()?.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    Ok(file)
}

/// Asks the filesystem how it compares names in this directory.
#[cfg(all(feature = "full", any(windows, target_os = "macos")))]
pub(crate) fn move_directory_ignores_case(path: &Path) -> Option<bool> {
    let directory = open_directory(path).ok()?;
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            FileCaseSensitiveInfo, GetFileInformationByHandleEx,
        };
        // FILE_CASE_SENSITIVE_INFO consists of one ULONG for the flags.
        let mut flags = 0u32;
        // SAFETY: The directory handle stays open and flags has the required size and alignment.
        let found = unsafe {
            GetFileInformationByHandleEx(
                directory.as_raw_handle(),
                FileCaseSensitiveInfo,
                (&raw mut flags).cast(),
                size_of::<u32>() as u32,
            )
        };
        (found != 0).then_some(flags == 0)
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        // SAFETY: The directory descriptor stays open and the selector is a Darwin path query.
        let sensitive = unsafe { libc::fpathconf(directory.as_raw_fd(), libc::_PC_CASE_SENSITIVE) };
        match sensitive {
            0 => Some(true),
            1 => Some(false),
            _ => None,
        }
    }
}

/// A stable name that can be found from the journal's directory intent after a crash.
#[cfg(feature = "full")]
pub(crate) fn move_directory_staging(path: &Path) -> Option<PathBuf> {
    let digest = crate::update::sha256_hex(path.file_name()?.as_encoded_bytes());
    Some(path.with_file_name(format!(".mdshared-dir-{}.part", &digest[..20])))
}

/// Identifies a privately created directory before publishing its final name.
#[cfg(feature = "full")]
pub(crate) fn create_move_directory(path: &Path) -> io::Result<String> {
    publish_move_directory(path, |_staging| {
        #[cfg(test)]
        if let Some(hook) = MOVE_DIRECTORY_STAGED.with(|slot| slot.borrow_mut().take()) {
            hook(_staging)?;
        }
        Ok(())
    })
}

#[cfg(feature = "full")]
const MOVE_DIR_PENDING: &str = ".mdshared-move-directory-sync";

#[cfg(feature = "full")]
fn publish_move_directory(
    path: &Path,
    staged: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<String> {
    let target = move_directory_staging(path).ok_or(io::ErrorKind::InvalidInput)?;
    let kept = |error: io::Error| {
        if target.symlink_metadata().is_ok() {
            io::Error::new(
                error.kind(),
                format!(
                    "Directory staging was kept at {}: {error}",
                    target.display()
                ),
            )
        } else {
            error
        }
    };
    std::fs::create_dir(&target).map_err(kept)?;
    staged(&target).map_err(kept)?;
    let opened = open_directory(&target).map_err(kept)?;
    let owner = identity(&opened).map_err(kept)?;
    let marker = target.join(MOVE_DIR_PENDING);
    // Publish the retry marker with the directory, so a failed parent sync cannot
    // leave a new name that the next move takes for an established directory.
    {
        use std::io::Write;
        let mut file = std::fs::File::create_new(&marker).map_err(kept)?;
        file.write_all(owner.as_bytes()).map_err(kept)?;
        file.sync_all().map_err(kept)?;
    }
    sync_move_directory(&target).map_err(kept)?;
    if let Err(error) = no_replace::rename(&target, path) {
        return Err(
            if directory_identity(&target).is_ok_and(|found| found == owner)
                && std::fs::remove_file(&marker).is_ok()
                && std::fs::remove_dir(&target).is_ok()
            {
                error
            } else {
                kept(error)
            },
        );
    }
    finish_move_directory(path)?;
    Ok(owner)
}

#[cfg(feature = "full")]
fn finish_move_directory(path: &Path) -> io::Result<()> {
    let marker = path.join(MOVE_DIR_PENDING);
    match marker.symlink_metadata() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
        Ok(meta) if !meta.is_file() => return Err(io::ErrorKind::InvalidData.into()),
        Ok(_) => {}
    }
    let owner = directory_identity(path)?;
    if read_bounded(&marker, owner.len())? != owner.as_bytes() {
        return Err(io::Error::other(
            "The move directory's pending sync marker has changed.",
        ));
    }
    sync_move_directory(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    std::fs::remove_file(marker)
}

/// Retries outstanding parent syncs. Looking for a marker requires only search
/// permission on an ancestor. An established ancestor is never opened for sync.
#[cfg(feature = "full")]
pub(crate) fn finish_move_parents(dir: &Path) -> io::Result<()> {
    let ancestors: Vec<_> = dir.ancestors().collect();
    for path in ancestors.into_iter().rev() {
        finish_move_directory(path)?;
    }
    Ok(())
}

#[cfg(all(test, feature = "full"))]
type StageDirectoryHook = Box<dyn FnOnce(&Path) -> io::Result<()>>;

#[cfg(all(test, feature = "full"))]
thread_local! {
    pub(crate) static MOVE_DIRECTORY_STAGED: std::cell::RefCell<Option<StageDirectoryHook>> =
        const { std::cell::RefCell::new(None) };
    pub(crate) static FAIL_MOVE_DIR_SYNC: std::cell::RefCell<Option<PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(feature = "full")]
pub(crate) fn sync_move_directory(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        (|| -> io::Result<()> {
            let directory = open_directory(&std::fs::canonicalize(path)?)?;
            #[cfg(test)]
            let directory = if fail_move_dir_sync(path) {
                // fsync on this descriptor fails at the real syscall.
                let (socket, _) = std::os::unix::net::UnixStream::pair()?;
                std::fs::File::from(std::os::fd::OwnedFd::from(socket))
            } else {
                directory
            };
            sync_move_directory_handle(directory)
        })()
        .map_err(|error| move_directory_sync_error(path, error))
    }
    #[cfg(not(unix))]
    {
        #[cfg(test)]
        if fail_move_dir_sync(path) {
            // FlushFileBuffers on a handle opened with read access alone fails.
            return open_directory(path)
                .and_then(sync_move_directory_handle)
                .map_err(|error| move_directory_sync_error(path, error));
        }
        // The Windows no-replace publisher requests MOVEFILE_WRITE_THROUGH. Win32
        // does not document an equivalent to fsync on each directory.
        let _ = path;
        Ok(())
    }
}

#[cfg(all(test, feature = "full"))]
fn fail_move_dir_sync(path: &Path) -> bool {
    FAIL_MOVE_DIR_SYNC.with(|slot| {
        slot.borrow().as_ref().is_some_and(|expected| {
            crate::paths::canonical_or_absolute(expected)
                == crate::paths::canonical_or_absolute(path)
        })
    })
}

#[cfg(all(feature = "full", any(unix, test)))]
fn sync_move_directory_handle(directory: std::fs::File) -> io::Result<()> {
    directory.sync_all()
}

#[cfg(all(feature = "full", any(unix, test)))]
fn move_directory_sync_error(path: &Path, error: io::Error) -> io::Error {
    io::Error::new(
        error.kind(),
        format!("Could not sync directory {}: {error}", path.display()),
    )
}

/// Makes a move's setup directories and persists the entries this call creates.
#[cfg(feature = "full")]
pub(crate) fn create_move_parents(dir: &Path) -> io::Result<()> {
    finish_move_parents(dir)?;
    let mut missing = Vec::new();
    for path in dir.ancestors() {
        match std::fs::metadata(path) {
            Ok(meta) if meta.is_dir() => break,
            Ok(_) => return Err(io::ErrorKind::NotADirectory.into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => missing.push(path),
            Err(error) => return Err(error),
        }
    }
    for path in missing.into_iter().rev() {
        match publish_move_directory(path, |_| Ok(())) {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && path.is_dir() => {
                finish_move_directory(path)?;
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[cfg(feature = "full")]
pub(crate) fn replace_move_path(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        no_replace::replace(from, to)
    }
    #[cfg(not(windows))]
    {
        std::fs::rename(from, to)
    }
}

/// Persists the surviving file and the namespace entries that lead to it.
#[cfg(feature = "full")]
pub(crate) fn sync_move_copy(file: &std::fs::File, path: &Path) -> io::Result<()> {
    file.sync_all().map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("Could not flush {}: {error}", path.display()),
        )
    })?;
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    finish_move_parents(parent)?;
    sync_move_directory(parent)
}

/// Detects a Windows handle that denies deletion or renaming before Undo starts.
#[cfg(all(feature = "full", windows))]
pub(crate) fn check_move_delete_sharing(path: &Path) -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{DELETE, FILE_FLAG_OPEN_REPARSE_POINT};
    std::fs::File::options()
        .access_mode(DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map(drop)
}

#[cfg(feature = "full")]
pub(crate) fn pin_surviving_copy(path: &Path) -> io::Result<std::fs::File> {
    #[cfg(not(windows))]
    {
        open_regular(path, false)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        if !path.symlink_metadata()?.is_file() {
            return Err(not_a_file(path));
        }
        let file = std::fs::File::options()
            .read(true)
            .write(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        if file.metadata()?.is_file() {
            Ok(file)
        } else {
            Err(not_a_file(path))
        }
    }
}

/// Locks the resolved pathname and the current file identity, in that order. The name
/// remains protected across replacement and the identity also covers hard-link aliases.
#[cfg(feature = "full")]
#[must_use = "hold the target lock until publication and its bookkeeping finish"]
pub struct TargetLock {
    target: std::path::PathBuf,
    identity: String,
    _descriptors: [LockedTargetFile; 3],
}

#[cfg(feature = "full")]
pub(crate) struct LockedTargetFile(std::fs::File);

#[cfg(feature = "full")]
impl Drop for LockedTargetFile {
    fn drop(&mut self) {
        let _ = self.0.unlock();
        #[cfg(test)]
        if let Some(test) = AFTER_TARGET_UNLOCK.with(|hook| hook.borrow_mut().take()) {
            test();
        }
    }
}

#[cfg(feature = "full")]
fn lock_target_file(namespace: &str, key: &str) -> io::Result<LockedTargetFile> {
    lock_target_file_mode(namespace, key, false)
}

#[cfg(feature = "full")]
pub(crate) fn lock_target_file_mode(
    namespace: &str,
    key: &str,
    shared: bool,
) -> io::Result<LockedTargetFile> {
    let dir = crate::runs::target_lock_folder().ok_or(io::ErrorKind::NotFound)?;
    std::fs::create_dir_all(&dir)?;
    let name = dir.join(format!("{namespace}-{key}.lock"));
    let mut options = std::fs::File::options();
    options.create(true).read(true).write(true).truncate(false);
    set_regular_open_flags(&mut options, false);
    let lock = options.open(name)?;
    if !lock.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if shared {
        lock.try_lock_shared().map_err(io::Error::from)?;
    } else {
        lock.try_lock().map_err(io::Error::from)?;
    }
    Ok(LockedTargetFile(lock))
}

#[cfg(all(test, feature = "full"))]
thread_local! {
    pub(crate) static MOVE_ADMISSION_SCOPE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Small writers coexist under a shared guard. Large moves take just its exclusive guard,
/// avoiding the platform's open-descriptor limit while still excluding coordinated writers.
#[cfg(feature = "full")]
fn lock_move_admission(shared: bool) -> io::Result<LockedTargetFile> {
    #[cfg(test)]
    if let Some(key) = MOVE_ADMISSION_SCOPE.with(|slot| slot.borrow().clone()) {
        return lock_target_file_mode("batch", &key, shared);
    }
    lock_target_file_mode("batch", "account", shared)
}

#[cfg(feature = "full")]
fn target_name_key(target: &Path) -> String {
    let spelling = target.to_string_lossy();
    let spelling = if cfg!(windows) {
        spelling.to_lowercase()
    } else {
        spelling.into_owned()
    };
    crate::update::sha256_hex(spelling.as_bytes())
}

/// Reserves all move endpoints before a mutation. Names stay reserved across a rename,
/// even when no file occupied the name at the time of acquisition.
#[cfg(feature = "full")]
pub(crate) struct MoveTargets {
    resolutions: std::collections::BTreeMap<PathBuf, (PathBuf, PathBuf)>,
    _guards: Vec<LockedTargetFile>,
}

/// Keep space for application and filesystem handles under a 256-descriptor limit.
#[cfg(feature = "full")]
pub(crate) const MOVE_LOCK_BUDGET: usize = 192;

#[cfg(all(test, unix, feature = "full"))]
pub(crate) fn test_at_low_descriptor_limit(name: &str) -> bool {
    if std::env::var_os("MDSHARED_MOVE_LOW_FD_CHILD").is_some() {
        return false;
    }
    // Set the soft limit in a child so concurrently running tests retain their limit.
    let mut child = std::process::Command::new("sh")
        .args([
            "-c",
            "ulimit -Sn 256 && exec \"$@\"",
            "move-descriptor-limit",
        ])
        .arg(std::env::current_exe().unwrap())
        .args(["--exact", name])
        .env("MDSHARED_MOVE_LOW_FD_CHILD", "1")
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "{status}");
            return true;
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            child.wait().unwrap();
            panic!("the limited-descriptor move test did not finish");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[cfg(feature = "full")]
impl MoveTargets {
    pub(crate) fn acquire<'a>(
        paths: impl IntoIterator<Item = &'a Path>,
        reviewed: &std::collections::BTreeMap<PathBuf, PathBuf>,
        history_handles: usize,
    ) -> io::Result<Self> {
        use std::collections::BTreeSet;
        let paths: Vec<_> = paths.into_iter().collect();
        let target_budget = MOVE_LOCK_BUDGET.saturating_sub(history_handles);
        let individual_possible = paths.len() <= target_budget;
        let mut admission = lock_move_admission(individual_possible)?;
        let mut names = BTreeSet::new();
        let mut identities = BTreeSet::new();
        let mut resolved = Vec::new();
        let mut resolutions = std::collections::BTreeMap::new();
        let mut parents = std::collections::BTreeMap::new();
        for path in paths {
            let spelled_parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
            let parent = match parents.entry(spelled_parent) {
                std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(crate::paths::canonical_parent_join(spelled_parent)?)
                }
            };
            if reviewed
                .get(path)
                .is_some_and(|expected| expected != parent)
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "A move parent changed after containment was checked.",
                ));
            }
            let (target, owner) = match std::fs::canonicalize(path) {
                Ok(target) => {
                    let file = open_regular(&target, false)?;
                    let owner = if individual_possible {
                        let owner = identity_for(&file, false)?;
                        identities.insert(owner.clone());
                        Some(owner)
                    } else {
                        None
                    };
                    (target, owner)
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => (
                    parent.join(path.file_name().ok_or(io::ErrorKind::InvalidInput)?),
                    None,
                ),
                Err(e) => return Err(e),
            };
            if individual_possible {
                names.insert(target_name_key(&target));
                resolved.push((path, target, owner, parent.clone()));
            } else {
                resolutions.insert(path.to_path_buf(), (target, parent.clone()));
            }
        }
        let individual = individual_possible && names.len() + identities.len() <= target_budget;
        if individual_possible && !individual {
            // Drop the shared admission before trying exclusive admission. The
            // resolutions below are rechecked after acquiring the new guard.
            drop(admission);
            admission = lock_move_admission(false)?;
        }
        let mut guards = vec![admission];
        if individual {
            for key in &names {
                guards.push(lock_target_file("name", key)?);
            }
            for key in &identities {
                guards.push(lock_target_file("file", key)?);
            }
        }
        for (path, target, owner, parent) in resolved {
            let current = std::fs::canonicalize(path);
            let same = match (owner, current) {
                (Some(owner), Ok(current)) => {
                    current == target
                        && identity_for(&open_regular(&current, false)?, false)? == owner
                }
                (None, Err(e)) if e.kind() == io::ErrorKind::NotFound => {
                    crate::paths::canonical_parent_join(path)? == target
                }
                _ => false,
            };
            if !same
                || crate::paths::canonical_parent_join(path.parent().unwrap_or(Path::new("")))?
                    != parent
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "A move target changed during lock acquisition.",
                ));
            }
            resolutions.insert(path.to_path_buf(), (target, parent));
        }
        Ok(Self {
            resolutions,
            _guards: guards,
        })
    }

    pub(crate) fn check_parents(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.checked_parent(from)?;
        self.checked_parent(to)?;
        Ok(())
    }

    pub(crate) fn checked_parent(&self, path: &Path) -> io::Result<&Path> {
        let (_, parent) = self
            .resolutions
            .get(path)
            .ok_or(io::ErrorKind::InvalidInput)?;
        let current = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        if crate::paths::canonical_parent_join(current)? != *parent {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "A reserved move parent changed.",
            ));
        }
        Ok(parent)
    }

    pub(crate) fn replace(
        &self,
        path: &Path,
        bytes: &[u8],
        check: impl FnOnce(&Path) -> io::Result<()>,
        staged: impl FnOnce(&std::fs::File) -> io::Result<()>,
    ) -> io::Result<()> {
        let target = std::fs::canonicalize(path)?;
        self.check_parents(path, path)?;
        if self
            .resolutions
            .get(path)
            .is_none_or(|(expected, _)| expected != &target)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The replacement target is outside the move's locks.",
            ));
        }
        replace_inner(&target, bytes, false, true, |temp| {
            staged(temp)?;
            before_checked_publish(path);
            self.check_parents(path, path)?;
            if std::fs::canonicalize(path)? != target {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "The replacement target changed.",
                ));
            }
            check(&target)?;
            self.check_parents(path, path)?;
            if std::fs::canonicalize(path)? == target {
                Ok(())
            } else {
                Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "The replacement target changed.",
                ))
            }
        })
    }
}

#[cfg(feature = "full")]
impl TargetLock {
    /// Tries to lock an existing regular file without waiting. Hold the returned
    /// guard across checks, staging and rename. A competing writer gives
    /// [`io::ErrorKind::WouldBlock`].
    pub fn try_acquire(path: &Path) -> io::Result<Self> {
        let admission = lock_move_admission(true)?;
        let target = std::fs::canonicalize(path)?;
        let name_lock = lock_target_file("name", &target_name_key(&target))?;
        let identity = identity_for(&open_regular(&target, false)?, false)?;
        let id_lock = lock_target_file("file", &identity)?;
        let lock = Self {
            target,
            identity,
            _descriptors: [name_lock, id_lock, admission],
        };
        lock.check_current(path)?;
        Ok(lock)
    }

    /// The canonical name to use when staging and publishing a replacement.
    pub fn target(&self) -> &Path {
        &self.target
    }

    /// Checks immediately before publication that the caller's name still resolves
    /// to the locked file. An independent save can still race a subsequent rename.
    pub fn check_current(&self, path: &Path) -> io::Result<()> {
        if std::fs::canonicalize(path)? == self.target
            && identity_for(&open_regular(&self.target, false)?, false)? == self.identity
        {
            Ok(())
        } else {
            Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The replacement target changed.",
            ))
        }
    }
}

/// Legacy gates and disk adapters may delegate to `replace` or `create_new`.
/// Checkpoint their actual staged handle before publication.
#[cfg(feature = "full")]
struct ReplaceReceipt {
    path: std::path::PathBuf,
    digest: String,
    published: Option<String>,
    defer_note: Option<bool>,
    staged: Option<StageMoveReceipt>,
}

#[cfg(feature = "full")]
type StageMoveReceipt = Box<dyn FnOnce(&str) -> io::Result<()>>;

#[cfg(feature = "full")]
thread_local! {
    static REPLACE_RECEIPT: std::cell::RefCell<Option<ReplaceReceipt>> = const {
        std::cell::RefCell::new(None)
    };
}

#[cfg(feature = "full")]
pub(crate) fn with_replace_receipt<T>(
    path: &Path,
    digest: &str,
    staged: impl FnOnce(&str) -> io::Result<()> + 'static,
    action: impl FnOnce() -> T,
) -> (T, Option<String>) {
    struct Scope(Option<ReplaceReceipt>);
    impl Drop for Scope {
        fn drop(&mut self) {
            REPLACE_RECEIPT.with(|slot| *slot.borrow_mut() = self.0.take());
        }
    }
    let _scope = Scope(REPLACE_RECEIPT.with(|slot| {
        slot.replace(Some(ReplaceReceipt {
            path: crate::paths::canonical_or_absolute(path),
            digest: digest.to_string(),
            published: None,
            defer_note: None,
            staged: Some(Box::new(staged)),
        }))
    }));
    let result = action();
    let id =
        REPLACE_RECEIPT.with(|slot| slot.borrow_mut().as_mut().and_then(|r| r.published.take()));
    (result, id)
}

#[cfg(feature = "full")]
fn observe_move_stage(
    path: &Path,
    bytes: &[u8],
    file: &std::fs::File,
) -> io::Result<Option<String>> {
    let callback = REPLACE_RECEIPT.with(|slot| {
        let mut slot = slot.borrow_mut();
        let receipt = slot.as_mut()?;
        if receipt.staged.is_some()
            && crate::paths::same_path(&receipt.path, &crate::paths::canonical_or_absolute(path))
            && receipt.digest == crate::update::sha256_hex(bytes)
        {
            receipt.staged.take()
        } else {
            None
        }
    });
    let Some(checkpoint) = callback else {
        return Ok(None);
    };
    let id = identity(file)?;
    checkpoint(&id)?;
    Ok(Some(id))
}

/// Lets an inherited whole-note writer request the move's publisher after the
/// overriding gate has returned successfully. Outside a move the call writes normally.
#[cfg(feature = "full")]
pub(crate) fn with_deferred_move_note(
    action: impl FnOnce() -> Result<(), String>,
    publish: &mut dyn FnMut() -> Result<(), String>,
) -> Result<(), String> {
    REPLACE_RECEIPT.with(|slot| {
        if let Some(receipt) = slot.borrow_mut().as_mut() {
            receipt.defer_note = Some(false);
        }
    });
    let result = action();
    let deferred = REPLACE_RECEIPT.with(|slot| {
        slot.borrow_mut()
            .as_mut()
            .and_then(|receipt| receipt.defer_note.take())
            == Some(true)
    });
    result?;
    if deferred { publish() } else { Ok(()) }
}

#[cfg(feature = "full")]
pub(crate) fn defer_move_note(path: &Path, after: &str) -> bool {
    REPLACE_RECEIPT.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(receipt) = slot.as_mut().filter(|receipt| receipt.defer_note.is_some()) else {
            return false;
        };
        if !crate::paths::same_path(&receipt.path, &crate::paths::canonical_or_absolute(path))
            || receipt.digest != crate::update::sha256_hex(after.as_bytes())
        {
            return false;
        }
        receipt.defer_note = Some(true);
        true
    })
}

#[cfg(feature = "full")]
pub(crate) fn can_defer_move_note() -> bool {
    REPLACE_RECEIPT.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|receipt| receipt.defer_note.is_some())
    })
}

/// Stages the replacement in full before asking whether it can still be published. On
/// refusal the temporary goes away. The check reads the same resolved target that will
/// be renamed over. The caller's path must still refer to it before publication.
#[cfg(feature = "full")]
pub(crate) fn replace_checked(
    path: &Path,
    bytes: &[u8],
    check: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let lock = TargetLock::try_acquire(path)?;
    replace_guarded(path, bytes, &lock, check, |_| Ok(()))
}

#[cfg(feature = "full")]
pub(crate) fn replace_guarded(
    path: &Path,
    bytes: &[u8],
    lock: &TargetLock,
    check: impl FnOnce(&Path) -> io::Result<()>,
    staged: impl FnOnce(&std::fs::File) -> io::Result<()>,
) -> io::Result<()> {
    replace_inner(lock.target(), bytes, false, false, |temp| {
        staged(temp)?;
        before_checked_publish(path);
        lock.check_current(path)?;
        check(lock.target())?;
        lock.check_current(path)
    })
}

fn replace_inner(
    path: &Path,
    bytes: &[u8],
    follow: bool,
    move_write: bool,
    check: impl FnOnce(&std::fs::File) -> io::Result<()>,
) -> io::Result<()> {
    use std::io::Write;
    let target = match std::fs::symlink_metadata(path) {
        Ok(m) if follow && m.file_type().is_symlink() => std::fs::canonicalize(path)?,
        Ok(m) if !m.is_file() => return Err(not_a_file(path)),
        Ok(_) => path.to_path_buf(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => path.to_path_buf(),
        Err(e) => return Err(e),
    };
    let old = match std::fs::metadata(&target) {
        Ok(m) if !m.is_file() => return Err(not_a_file(path)),
        Ok(m) => Some(m.permissions()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    if old.as_ref().is_some_and(std::fs::Permissions::readonly) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("the file is read-only: {}", path.display()),
        ));
    }
    let (mut file, temp) = create_temporary(&target, old.as_ref())?;
    #[cfg(feature = "full")]
    let mut staged_receipt = None;
    let written = file
        .write_all(bytes)
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_all());
    let done = written
        .and_then(|()| match old {
            Some(permissions) => std::fs::set_permissions(&temp, permissions),
            None => Ok(()),
        })
        .and_then(|()| check(&file));
    #[cfg(feature = "full")]
    let done = done.and_then(|()| {
        if move_write {
            Ok(())
        } else {
            observe_move_stage(&target, bytes, &file).map(|receipt| staged_receipt = receipt)
        }
    });
    drop(file);
    #[cfg(feature = "full")]
    let move_write = move_write || staged_receipt.is_some();
    let done = done.and_then(|()| {
        #[cfg(feature = "full")]
        if move_write {
            return replace_move_path(&temp, &target);
        }
        std::fs::rename(&temp, &target)
    });
    if let Err(e) = done {
        let _ = std::fs::remove_file(&temp);
        return Err(e);
    }
    #[cfg(feature = "full")]
    if move_write {
        sync_move_directory(target.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    }
    #[cfg(feature = "full")]
    if let Some(id) = staged_receipt {
        REPLACE_RECEIPT.with(|slot| {
            if let Some(receipt) = slot.borrow_mut().as_mut() {
                receipt.published = Some(id);
            }
        });
    }
    if move_write {
        return Ok(());
    }
    // The rename itself, on systems where a folder can be synced.
    #[cfg(unix)]
    if let Some(dir) = target.parent()
        && let Ok(d) = std::fs::File::open(dir)
    {
        let _ = d.sync_all();
    }
    Ok(())
}

#[cfg(feature = "full")]
pub(crate) fn before_checked_publish(path: &Path) {
    #[cfg(test)]
    if let Some(hook) = BEFORE_CHECKED_PUBLISH.with(|hook| hook.borrow_mut().take()) {
        hook(path);
    }
    let _ = path;
}

#[cfg(all(test, feature = "full"))]
type PublishHook = Box<dyn FnOnce(&Path)>;

#[cfg(all(test, feature = "full"))]
thread_local! {
    pub(crate) static BEFORE_CHECKED_PUBLISH: std::cell::RefCell<Option<PublishHook>> =
        const { std::cell::RefCell::new(None) };
}

fn not_a_file(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("it is not a file: {}", path.display()),
    )
}

fn already_exists(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::AlreadyExists,
        format!("the file already exists: {}", path.display()),
    )
}

/// Opens a temporary file beside `path` that did not exist, or says why none could be made.
/// On Unix, with `like`, it is made with that file's mode bits from the start (less what the
/// process's umask takes away), so a file only its owner may read is never written out under
/// a mode others may read, not even until its permissions are put on it.
fn create_temporary(
    path: &Path,
    like: Option<&std::fs::Permissions>,
) -> io::Result<(std::fs::File, PathBuf)> {
    let mut last = None;
    for attempt in 0..TEMP_TRIES {
        let Some(temp) = temporary_name(path, attempt) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the path has no file name to write the temporary beside",
            ));
        };
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        if let Some(like) = like {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            options.mode(like.mode() & 0o777);
        }
        #[cfg(not(unix))]
        let _ = like;
        match options.open(&temp) {
            Ok(file) => return Ok((file, temp)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => last = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or_else(|| {
        io::Error::new(
            io::ErrorKind::AlreadyExists,
            "no temporary name beside the file was free",
        )
    }))
}

/// `name.part`, then a name carrying the process id, so two writers do not take each other's.
/// A name too long to carry the ending (a name is at most [`NAME_MAX`] long, on Windows and
/// elsewhere) gets a short temporary of its own, `~<process>.<attempt>.part` (review of the
/// audit 4 fixes, RB3).
fn temporary_name(path: &Path, attempt: u32) -> Option<PathBuf> {
    let mut name = path.file_name()?.to_os_string();
    let ending = if attempt == 0 {
        ".part".to_string()
    } else {
        format!(".{}.{attempt}.part", std::process::id())
    };
    // The encoded length is the bytes on Unix, and on Windows never less than its UTF-16 units.
    if name.as_encoded_bytes().len() + ending.len() > NAME_MAX {
        return Some(path.with_file_name(format!("~{}.{attempt}.part", std::process::id())));
    }
    name.push(ending);
    Some(path.with_file_name(name))
}

/// The longest file name the systems take: 255 UTF-16 units on Windows, 255 bytes on Linux and
/// macOS.
const NAME_MAX: usize = 255;

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(windows, feature = "full"))]
    #[test]
    fn move_reservation_compares_canonical_parent_spellings_exactly() {
        let dir = scratch("move-parent-case");
        let parent = dir.join("Trip");
        std::fs::create_dir(&parent).unwrap();
        let path = parent.join("note.md");
        let resolution = std::fs::canonicalize(&parent).unwrap();
        let reviewed = [(path.clone(), resolution.with_file_name("trip"))].into();
        let refusal = MoveTargets::acquire([path.as_path()], &reviewed, 0)
            .err()
            .unwrap();
        assert!(
            refusal
                .to_string()
                .contains("after containment was checked")
        );
    }

    #[cfg(feature = "full")]
    #[test]
    fn directory_creation_reports_no_kept_staging_path_if_nothing_was_created() {
        let dir = scratch("move-directory-not-created");
        let path = dir.join("missing/new");
        let failure = create_move_directory(&path).unwrap_err();
        assert_eq!(failure.kind(), io::ErrorKind::NotFound);
        assert!(!failure.to_string().contains("staging was kept"));
        assert!(!move_directory_staging(&path).unwrap().exists());
    }

    #[cfg(all(windows, feature = "full"))]
    #[test]
    fn move_edit_and_checkpoint_replacements_request_write_through() {
        use windows_sys::Win32::Storage::FileSystem::{
            MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };

        let dir = scratch("move-write-through");
        let edit = dir.join("note.md");
        std::fs::write(&edit, "before").unwrap();
        let targets = MoveTargets::acquire([edit.as_path()], &Default::default(), 0).unwrap();
        let expected = MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH;
        no_replace::LAST_MOVE_FLAGS.set(0);
        targets
            .replace(&edit, b"after", |_| Ok(()), |_| Ok(()))
            .unwrap();
        assert_eq!(no_replace::LAST_MOVE_FLAGS.get(), expected);
        assert_eq!(std::fs::read(&edit).unwrap(), b"after");

        let checkpoint = dir.join("move.json");
        std::fs::write(&checkpoint, "before").unwrap();
        no_replace::LAST_MOVE_FLAGS.set(0);
        crate::settings::write_move_checkpoint(&checkpoint, "after").unwrap();
        assert_eq!(no_replace::LAST_MOVE_FLAGS.get(), expected);
        assert_eq!(std::fs::read(&checkpoint).unwrap(), b"after");
    }

    #[cfg(unix)]
    #[test]
    fn fifo_reads_fail_without_waiting_for_a_writer() {
        use std::sync::mpsc;
        let dir = std::env::temp_dir().join(format!("mdshared-read-fifo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fifo = dir.join("Title.md");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        for (name, check) in [
            (
                "bounded",
                (|p: &Path| read_bounded(p, 128).is_err()) as fn(&Path) -> bool,
            ),
            ("stable", |p| read_stable(p, 128).is_err()),
            #[cfg(feature = "full")]
            ("library title", |p| {
                crate::library::title_of(p) == "Title.md"
            }),
        ] {
            let path = fifo.clone();
            let (send, receive) = mpsc::channel();
            let reader = std::thread::spawn(move || send.send(check(&path)).unwrap());
            assert!(
                receive.recv_timeout(Duration::from_secs(2)).expect(name),
                "{name}"
            );
            reader.join().unwrap();
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Release review, finding 1: the bounded read gives a file at the limit, refuses one a
    /// byte larger without reading it whole, and keeps the kind of a missing file's error.
    #[test]
    fn a_bounded_read_gives_at_most_the_limit_and_says_what_it_refused() {
        let dir =
            std::env::temp_dir().join(format!("mdshared-bounded-read-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.txt");
        assert_eq!(
            read_bounded(&path, 8).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        std::fs::write(&path, b"12345678").unwrap();
        assert_eq!(read_bounded(&path, 8).unwrap(), b"12345678");
        assert_eq!(read_bounded(&path, 100).unwrap(), b"12345678");
        assert_eq!(
            read_bounded(&path, 7).unwrap_err().kind(),
            io::ErrorKind::FileTooLarge
        );
        assert_eq!(
            read_bounded(&path, 0).unwrap_err().kind(),
            io::ErrorKind::FileTooLarge
        );
        std::fs::write(&path, b"").unwrap();
        assert_eq!(read_bounded(&path, 0).unwrap(), b"");
        assert!(read_bounded(&dir, 8).is_err(), "a folder is no file");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// RB3: a file whose name is too long to carry `.part` is still replaced, through a short
    /// temporary that is gone after; a name that can carry it uses `name.part` as before.
    #[test]
    fn a_file_with_a_name_too_long_for_the_ending_is_replaced() {
        let dir = std::env::temp_dir().join(format!("mdshared-files-long-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for len in [250usize, 251, 255] {
            let file = dir.join(format!("{}.md", "a".repeat(len - 3)));
            std::fs::write(&file, "old").unwrap();
            replace(&file, b"new").unwrap_or_else(|e| panic!("{len}: {e}"));
            assert_eq!(std::fs::read(&file).unwrap(), b"new", "{len}");
            let names: Vec<_> = std::fs::read_dir(&dir)
                .unwrap()
                .map(|e| e.unwrap().file_name())
                .collect();
            assert_eq!(names.len(), 1, "{len}: {names:?}");
            std::fs::remove_file(&file).unwrap();
        }
        let short = dir.join("note.md");
        assert_eq!(temporary_name(&short, 0), Some(dir.join("note.md.part")));
        let long = dir.join(format!("{}.md", "a".repeat(248)));
        let temp = temporary_name(&long, 0).unwrap();
        assert!(temp.file_name().unwrap().len() < 32, "{temp:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// RB5: a UTF-16 mark after a UTF-8 one is read as UTF-16 by `decode`, and is said to be.
    #[test]
    fn a_utf16_mark_is_found_after_a_utf8_one_too() {
        assert!(utf16_marked(&[0xFF, 0xFE, b'a', 0]));
        assert!(utf16_marked(&[0xFE, 0xFF, 0, b'a']));
        assert!(utf16_marked(&[0xEF, 0xBB, 0xBF, 0xFF, 0xFE, b'a', 0]));
        assert!(utf16_marked(&[0xEF, 0xBB, 0xBF, 0xFE, 0xFF, 0, b'a']));
        assert!(!utf16_marked(&[0xEF, 0xBB, 0xBF, b'a']));
        assert!(!utf16_marked(b"plain"));
        assert!(!utf16_marked(&[]));
        let (text, invalid) = decode(&[0xEF, 0xBB, 0xBF, 0xFF, 0xFE, b'a', 0]);
        assert_eq!((text.as_ref(), invalid), ("a", false));
    }

    #[test]
    fn decode_strips_a_bom_and_reads_utf16() {
        assert_eq!(decode(b"\xEF\xBB\xBFhi"), ("hi".into(), false));
        assert_eq!(decode(b"\xFF\xFEh\0i\0"), ("hi".into(), false));
        assert_eq!(decode(b"\xFE\xFF\0h\0i"), ("hi".into(), false));
        assert!(decode(b"a\xFFb").1);
    }

    #[test]
    fn read_stable_enforces_the_limit() {
        let dir = std::env::temp_dir().join(format!("mdshared-files-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.txt");
        std::fs::write(&path, "12345").unwrap();
        assert_eq!(read_stable(&path, 5).unwrap().bytes, b"12345");
        assert_eq!(read_stable(&path, 4).err(), Some(LoadError::TooLarge));
        assert!(matches!(
            read_stable(&dir.join("gone.txt"), 5),
            Err(LoadError::Io(_))
        ));
        _ = std::fs::remove_dir_all(&dir);
    }

    /// A folder of this test's own, so tests running at the same time do not share files.
    fn scratch(label: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "mdshared-create-new-{}-{n}-{label}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(feature = "full")]
    #[test]
    fn a_ninety_note_move_reserves_one_handle_with_a_small_descriptor_budget() {
        #[cfg(unix)]
        if test_at_low_descriptor_limit(
            "files::tests::a_ninety_note_move_reserves_one_handle_with_a_small_descriptor_budget",
        ) {
            return;
        }
        let dir = scratch("mid-sized-move-targets");
        let endpoints: Vec<_> = (0..90)
            .flat_map(|i| {
                let source = dir.join(format!("source-{i}.md"));
                std::fs::write(&source, b"note").unwrap();
                [source, dir.join(format!("destination-{i}.md"))]
            })
            .collect();
        MOVE_ADMISSION_SCOPE
            .with(|slot| *slot.borrow_mut() = Some("mid-sized-move-targets".into()));
        let held = MoveTargets::acquire(
            endpoints.iter().map(PathBuf::as_path),
            &Default::default(),
            0,
        )
        .unwrap();
        assert_eq!(held._guards.len(), 1);
        drop(held);
        MOVE_ADMISSION_SCOPE.with(|slot| *slot.borrow_mut() = None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "full")]
    #[test]
    fn seven_hundred_move_sources_share_one_guard_and_exclude_other_writers() {
        let dir = scratch("bulk-move-targets");
        let paths: Vec<_> = (0..700)
            .flat_map(|i| {
                let source = dir.join(format!("source-{i}.md"));
                std::fs::write(&source, b"note").unwrap();
                [source, dir.join(format!("destination-{i}.md"))]
            })
            .collect();
        MOVE_ADMISSION_SCOPE.with(|slot| *slot.borrow_mut() = Some("bulk-move-targets".into()));
        let held = MoveTargets::acquire(paths.iter().map(PathBuf::as_path), &Default::default(), 0)
            .unwrap();
        assert_eq!(held._guards.len(), 1);
        assert_eq!(
            TargetLock::try_acquire(&paths[0]).err().unwrap().kind(),
            io::ErrorKind::WouldBlock
        );
        drop(held);
        assert!(TargetLock::try_acquire(&paths[0]).is_ok());
        MOVE_ADMISSION_SCOPE.with(|slot| *slot.borrow_mut() = None);
    }

    #[cfg(feature = "full")]
    #[test]
    fn a_partial_target_acquisition_unlocks_the_name_before_closing_its_handle() {
        let dir = scratch("partial-target");
        let path = dir.join("note.md");
        std::fs::write(&path, b"note").unwrap();
        let target = std::fs::canonicalize(&path).unwrap();
        let owner = identity_for(&open_regular(&target, false).unwrap(), false).unwrap();
        let _held_identity = lock_target_file("file", &owner).unwrap();
        let name = target_name_key(&target);
        let observed = std::rc::Rc::new(std::cell::Cell::new(false));
        let ran = observed.clone();
        AFTER_TARGET_UNLOCK.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move || {
                let _other =
                    lock_target_file("name", &name).expect("the name was explicitly unlocked");
                ran.set(true);
            }))
        });
        assert_eq!(
            TargetLock::try_acquire(&path).err().unwrap().kind(),
            io::ErrorKind::WouldBlock
        );
        assert!(observed.get());
    }

    /// The names directly in `dir`, sorted, to show what was left behind.
    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn create_new_writes_the_file() {
        let dir = scratch("writes");
        let path = dir.join("note.md");
        create_new(&path, b"one\ntwo\n").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"one\ntwo\n");
        assert_eq!(names(&dir), vec!["note.md"]);
        _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn create_new_refuses_a_taken_name_without_touching_the_file_there() {
        let dir = scratch("taken");
        let path = dir.join("note.md");
        std::fs::write(&path, "the one that is there").unwrap();
        let err = create_new(&path, b"the new one").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&path).unwrap(), b"the one that is there");
        _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn create_new_leaves_no_temporary_file_behind_on_either_path() {
        let dir = scratch("temp");
        let free = dir.join("free.md");
        create_new(&free, b"x").unwrap();
        let taken = dir.join("taken.md");
        std::fs::write(&taken, "kept").unwrap();
        assert_eq!(
            create_new(&taken, b"y").unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(names(&dir), vec!["free.md", "taken.md"]);
        _ = std::fs::remove_dir_all(&dir);
    }

    /// Review of mdedit #51, finding 1: a file another program makes under the name after the
    /// last check and before the file is put there is not replaced. `create_new` refuses with
    /// `AlreadyExists`, the other file keeps its bytes, and no temporary is left behind.
    #[test]
    fn create_new_does_not_replace_a_file_made_at_the_last_instant() {
        let dir = scratch("last-instant");
        let path = dir.join("note.md");
        let theirs = path.clone();
        BEFORE_PUBLISH.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move || {
                std::fs::write(&theirs, "made by another program").unwrap();
            }))
        });
        let err = create_new(&path, b"ours").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists, "{err}");
        assert_eq!(std::fs::read(&path).unwrap(), b"made by another program");
        assert_eq!(names(&dir), vec!["note.md"]);
        _ = std::fs::remove_dir_all(&dir);
    }

    /// Review of toolkit #369, finding 16: a file another program makes under the name at the
    /// last instant, just before the way that puts ours there, whichever way that is (the
    /// system's rename, or the hard link after a rename this system does not have), is not
    /// replaced: the answer is `AlreadyExists` (or `Unsupported` where the file system has no
    /// hard links), the other file keeps its bytes, and no temporary is left.
    #[test]
    fn create_new_does_not_replace_a_file_made_just_before_either_way() {
        let ways: [fn(&Path, &Path) -> io::Result<()>; 2] = [
            |temp, to| {
                std::fs::write(to, "made by another program").unwrap();
                publish_with(temp, to, native_rename, publish_by_link)
            },
            |temp, to| {
                publish_with(
                    temp,
                    to,
                    |_, _| Err(io::Error::from(io::ErrorKind::Unsupported)),
                    |temp, to| {
                        std::fs::write(to, "made by another program").unwrap();
                        publish_by_link(temp, to)
                    },
                )
            },
        ];
        for (i, way) in ways.into_iter().enumerate() {
            let dir = scratch("last-race");
            let path = dir.join("note.md");
            WAYS.with(|ways| *ways.borrow_mut() = Some(Box::new(way)));
            let err = create_new(&path, b"ours").unwrap_err();
            assert!(
                matches!(
                    err.kind(),
                    io::ErrorKind::AlreadyExists | io::ErrorKind::Unsupported
                ),
                "{i}: {err}"
            );
            assert_eq!(std::fs::read(&path).unwrap(), b"made by another program");
            assert_eq!(names(&dir), vec!["note.md"], "{i}");
            _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// The hard link way refuses a taken name and leaves both files; given a free one it puts
    /// the file there and the temporary's name goes.
    #[test]
    fn the_hard_link_way_refuses_a_taken_name_and_takes_a_free_one() {
        let dir = scratch("link-way");
        let temp = dir.join("note.md.part");
        std::fs::write(&temp, "ours").unwrap();
        let taken = dir.join("taken.md");
        std::fs::write(&taken, "theirs").unwrap();
        let err = publish_by_link(&temp, &taken).unwrap_err();
        // A file system with no hard links says so, and nothing changed (review of toolkit
        // #369, finding 16: this test assumed hard links).
        if err.kind() == io::ErrorKind::Unsupported {
            assert_eq!(std::fs::read(&taken).unwrap(), b"theirs");
            assert_eq!(std::fs::read(&temp).unwrap(), b"ours");
            _ = std::fs::remove_dir_all(&dir);
            return;
        }
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists, "{err}");
        assert_eq!(std::fs::read(&taken).unwrap(), b"theirs");
        assert_eq!(std::fs::read(&temp).unwrap(), b"ours");
        let free = dir.join("note.md");
        publish_by_link(&temp, &free).unwrap();
        assert_eq!(std::fs::read(&free).unwrap(), b"ours");
        assert_eq!(names(&dir), vec!["note.md", "taken.md"]);
        _ = std::fs::remove_dir_all(&dir);
    }

    /// The answer of a way, as a system might give it, for [`WAYS`].
    fn answer(kind: io::ErrorKind) -> io::Result<()> {
        Err(io::Error::new(kind, "as the test says"))
    }

    /// Runs `create_new` with [`publish_with`]'s two ways answering as given (`None`: the real
    /// hard link), and says whether each way was asked.
    fn create_new_with(
        path: &Path,
        native: io::Result<()>,
        link: Option<io::Result<()>>,
    ) -> (io::Result<()>, bool) {
        let asked = std::rc::Rc::new(std::cell::Cell::new(false));
        let told = asked.clone();
        WAYS.with(|ways| {
            *ways.borrow_mut() = Some(Box::new(move |temp: &Path, to: &Path| {
                publish_with(
                    temp,
                    to,
                    |_, _| native,
                    |temp: &Path, to: &Path| {
                        told.set(true);
                        match link {
                            Some(answer) => answer,
                            None => publish_by_link(temp, to),
                        }
                    },
                )
            }))
        });
        let made = create_new(path, b"ours");
        (made, asked.get())
    }

    /// Review of toolkit #369, finding 1: when neither the rename nor the hard link can refuse
    /// a taken name here, nothing is written and the answer says so (`Unsupported`, in words
    /// an application can show), with no temporary left. Before, a check and a plain rename
    /// made the file, and could replace one made between the two.
    #[test]
    fn create_new_writes_nothing_when_no_way_refuses_a_taken_name() {
        let dir = scratch("no-way");
        let path = dir.join("note.md");
        let (made, asked) = create_new_with(
            &path,
            answer(io::ErrorKind::Unsupported),
            Some(answer(io::ErrorKind::Unsupported)),
        );
        assert!(asked);
        let err = made.unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Unsupported, "{err}");
        assert!(err.to_string().contains("nothing was written"), "{err}");
        assert!(names(&dir).is_empty(), "{:?}", names(&dir));
        _ = std::fs::remove_dir_all(&dir);
    }

    /// Review of toolkit #371, findings 11 and 13: the hard link made the file and its
    /// temporary name could not be removed after. The file is made, whole, and that is the
    /// answer; the temporary name stays beside it with the same bytes, the one thing left. A
    /// later `create_new` of that name takes another temporary and leaves the old one alone.
    #[test]
    fn a_temporary_name_that_cannot_be_removed_after_the_link_stays_and_the_file_is_made() {
        let dir = scratch("link-cleanup");
        let path = dir.join("note.md");
        TEMPORARY_STAYS.with(|s| s.set(true));
        let (made, asked) = create_new_with(&path, answer(io::ErrorKind::Unsupported), None);
        TEMPORARY_STAYS.with(|s| s.set(false));
        assert!(asked);
        made.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"ours");
        let left = names(&dir);
        assert_eq!(left.len(), 2, "{left:?}");
        let part = left.iter().find(|n| n.as_str() != "note.md").unwrap();
        assert!(
            part.starts_with("note.md") && part.ends_with(".part"),
            "{left:?}"
        );
        assert_eq!(std::fs::read(dir.join(part)).unwrap(), b"ours");
        // The name made free again is made again; the old temporary is not touched.
        std::fs::remove_file(&path).unwrap();
        create_new(&path, b"again").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"again");
        assert_eq!(std::fs::read(dir.join(part)).unwrap(), b"ours");
        assert_eq!(names(&dir).len(), 2, "{:?}", names(&dir));
        _ = std::fs::remove_dir_all(&dir);
    }

    /// Review of toolkit #371, finding 10: the hard link's own refusal, which said the drive has
    /// none (a Linux `EPERM`, which can mean more), is kept in the answer's words and as its
    /// source, not lost behind "no safe way".
    #[test]
    fn no_safe_way_keeps_what_the_system_said_of_the_link() {
        let dir = scratch("no-way-cause");
        let path = dir.join("note.md");
        let cause = io::Error::new(
            io::ErrorKind::Unsupported,
            io::Error::other("Operation not permitted (os error 1)"),
        );
        let (made, _) =
            create_new_with(&path, answer(io::ErrorKind::Unsupported), Some(Err(cause)));
        let err = made.unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Unsupported, "{err}");
        assert!(err.to_string().contains("nothing was written"), "{err}");
        assert!(
            err.to_string()
                .contains("Operation not permitted (os error 1)"),
            "{err}"
        );
        let source = std::error::Error::source(err.get_ref().unwrap()).map(ToString::to_string);
        assert_eq!(
            source.as_deref(),
            Some("Operation not permitted (os error 1)")
        );
        _ = std::fs::remove_dir_all(&dir);
    }

    /// Finding 1: each way's answer, through `create_new`. A rename that refuses the name, or
    /// fails for a reason of its own, is the answer and no link is tried; a rename the system
    /// does not have goes on to the link, whose refusal or own failure is the answer; a link
    /// that works makes the file. No temporary is left on any of these ways, and a file that
    /// is there keeps its bytes.
    #[test]
    fn create_new_gives_each_ways_answer() {
        use io::ErrorKind::{AlreadyExists, PermissionDenied, Unsupported};
        let dir = scratch("each-way");
        let path = dir.join("note.md");
        // The rename refuses: the link is not asked.
        let (made, asked) = create_new_with(&path, answer(AlreadyExists), None);
        assert_eq!(made.unwrap_err().kind(), AlreadyExists);
        assert!(!asked);
        // The rename fails for a reason of its own: that is the answer.
        let (made, asked) = create_new_with(&path, answer(PermissionDenied), None);
        assert_eq!(made.unwrap_err().kind(), PermissionDenied);
        assert!(!asked);
        // No rename here, and the link refuses the name.
        let (made, asked) =
            create_new_with(&path, answer(Unsupported), Some(answer(AlreadyExists)));
        assert_eq!(made.unwrap_err().kind(), AlreadyExists);
        assert!(asked);
        // No rename here, and the link fails for a reason of its own.
        let (made, _) = create_new_with(&path, answer(Unsupported), Some(answer(PermissionDenied)));
        assert_eq!(made.unwrap_err().kind(), PermissionDenied);
        assert!(names(&dir).is_empty(), "{:?}", names(&dir));
        // No rename here, and the real link makes the file.
        let (made, asked) = create_new_with(&path, answer(Unsupported), None);
        made.unwrap();
        assert!(asked);
        assert_eq!(std::fs::read(&path).unwrap(), b"ours");
        assert_eq!(names(&dir), vec!["note.md"]);
        // No rename here, and the real link finds the name taken: the file keeps its bytes.
        let (made, _) = create_new_with(&path, answer(Unsupported), None);
        assert_eq!(made.unwrap_err().kind(), AlreadyExists);
        assert_eq!(std::fs::read(&path).unwrap(), b"ours");
        assert_eq!(names(&dir), vec!["note.md"]);
        _ = std::fs::remove_dir_all(&dir);
    }

    /// Finding 1: a hard link's failure is `Unsupported` only when the system says the file
    /// system has no hard links; a refused permission or a failing disk is the answer as it
    /// came, so it is not taken for a missing way. A taken name stays `AlreadyExists`.
    #[test]
    fn only_a_file_system_without_hard_links_makes_the_link_way_unsupported() {
        let kind = |e: io::Error| link_answer(Err(e)).unwrap_err().kind();
        assert_eq!(
            kind(io::Error::from(io::ErrorKind::AlreadyExists)),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(
            kind(io::Error::from(io::ErrorKind::PermissionDenied)),
            io::ErrorKind::PermissionDenied
        );
        assert_eq!(
            kind(io::Error::other("a disk that fails")),
            io::ErrorKind::Other
        );
        assert_eq!(
            kind(io::Error::from(io::ErrorKind::Unsupported)),
            io::ErrorKind::Unsupported
        );
        #[cfg(windows)]
        {
            // ERROR_INVALID_FUNCTION and ERROR_NOT_SUPPORTED: no hard links here.
            for code in [1, 50] {
                assert_eq!(
                    kind(io::Error::from_raw_os_error(code)),
                    io::ErrorKind::Unsupported
                );
            }
            // ERROR_ACCESS_DENIED, ERROR_DISK_FULL, ERROR_INVALID_PARAMETER: real failures.
            for code in [5, 112, 87] {
                assert_ne!(
                    kind(io::Error::from_raw_os_error(code)),
                    io::ErrorKind::Unsupported,
                    "{code}"
                );
            }
        }
        #[cfg(target_os = "linux")]
        {
            for code in [1, 95] {
                assert_eq!(
                    kind(io::Error::from_raw_os_error(code)),
                    io::ErrorKind::Unsupported
                );
            }
            // EACCES, ENOSPC, EIO.
            for code in [13, 28, 5] {
                assert_ne!(
                    kind(io::Error::from_raw_os_error(code)),
                    io::ErrorKind::Unsupported,
                    "{code}"
                );
            }
        }
        #[cfg(target_os = "macos")]
        {
            for code in [45, 102] {
                assert_eq!(
                    kind(io::Error::from_raw_os_error(code)),
                    io::ErrorKind::Unsupported
                );
            }
            // EPERM, EACCES, ENOSPC, EIO.
            for code in [1, 13, 28, 5] {
                assert_ne!(
                    kind(io::Error::from_raw_os_error(code)),
                    io::ErrorKind::Unsupported,
                    "{code}"
                );
            }
        }
    }

    /// Review of toolkit #369, finding 13: on Windows a name given with a trailing dot or space
    /// names the file the system names for it everywhere else, without them, in a short path
    /// as in a long one, not a file only a verbatim path can reach; and the taken name is
    /// refused as such.
    #[cfg(all(windows, feature = "full"))]
    #[test]
    fn create_new_names_the_file_the_system_names_for_a_trailing_dot() {
        let dir = scratch("trailing-dot");
        create_new(&dir.join("note.md."), b"ours").unwrap();
        assert_eq!(names(&dir), vec!["note.md"]);
        assert_eq!(
            create_new(&dir.join("note.md "), b"again")
                .unwrap_err()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        let deep = dir.join("d".repeat(200)).join("e".repeat(60));
        std::fs::create_dir_all(&deep).unwrap();
        create_new(&deep.join("note.md."), b"ours").unwrap();
        assert_eq!(names(&deep), vec!["note.md"]);
        _ = std::fs::remove_dir_all(&dir);
    }

    /// A new file whose name is as long as a name can be (255) is made, past the old limit of
    /// 260 characters on a whole path on Windows.
    #[test]
    fn create_new_makes_a_file_with_the_longest_name() {
        let dir = scratch("long-new");
        let path = dir.join(format!("{}.md", "a".repeat(252)));
        create_new(&path, b"x").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"x");
        assert_eq!(names(&dir).len(), 1);
        _ = std::fs::remove_dir_all(&dir);
    }

    /// Audit 4, D1 (audit 3, C9): a file of the owner's called `<name>.tmp`, or `<name>.part`,
    /// beside the one replaced is never touched, and nothing is left behind.
    #[test]
    fn replace_leaves_the_owners_tmp_and_part_files_alone() {
        let dir = scratch("replace-tmp");
        let path = dir.join("notes.txt");
        std::fs::write(&path, "old\n").unwrap();
        std::fs::write(dir.join("notes.txt.tmp"), "the owner's tmp\n").unwrap();
        std::fs::write(dir.join("notes.txt.part"), "the owner's part\n").unwrap();
        replace(&path, b"new\n").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new\n");
        assert_eq!(
            std::fs::read(dir.join("notes.txt.tmp")).unwrap(),
            b"the owner's tmp\n"
        );
        assert_eq!(
            std::fs::read(dir.join("notes.txt.part")).unwrap(),
            b"the owner's part\n"
        );
        assert_eq!(
            names(&dir),
            vec!["notes.txt", "notes.txt.part", "notes.txt.tmp"]
        );
        _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn replace_makes_a_file_that_is_not_there() {
        let dir = scratch("replace-new");
        let path = dir.join("new.md");
        replace(&path, b"x").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"x");
        assert_eq!(names(&dir), vec!["new.md"]);
        _ = std::fs::remove_dir_all(&dir);
    }

    /// A read-only file is refused and left as it was, with no temporary beside it: on Windows
    /// the rename fails, and the old write left its `.tmp` there (audit 4, B6).
    #[test]
    fn replace_refuses_a_read_only_file_and_leaves_nothing_behind() {
        let dir = scratch("replace-ro");
        let path = dir.join("locked.md");
        std::fs::write(&path, "kept\n").unwrap();
        let mut p = std::fs::metadata(&path).unwrap().permissions();
        p.set_readonly(true);
        std::fs::set_permissions(&path, p).unwrap();
        let err = replace(&path, b"lost\n").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        // It says so in its own words, whatever the system's refusal would have said.
        assert!(err.to_string().contains("read-only"), "{err}");
        assert_eq!(std::fs::read(&path).unwrap(), b"kept\n");
        assert_eq!(names(&dir), vec!["locked.md"]);
        let mut p = std::fs::metadata(&path).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        std::fs::set_permissions(&path, p).unwrap();
        _ = std::fs::remove_dir_all(&dir);
    }

    /// Audit 4, W3: a rename that fails (on Windows, a file another program holds open without
    /// letting it be replaced) leaves the file as it was and takes the temporary away again.
    #[cfg(windows)]
    #[test]
    fn replace_whose_rename_fails_leaves_no_temporary() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = scratch("replace-held");
        let path = dir.join("held.md");
        std::fs::write(&path, "kept\n").unwrap();
        // Read sharing only: no other handle may write it, rename over it or delete it.
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap();
        assert!(replace(&path, b"lost\n").is_err());
        drop(held);
        assert_eq!(std::fs::read(&path).unwrap(), b"kept\n");
        assert_eq!(names(&dir), vec!["held.md"]);
        _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn replace_refuses_a_folder() {
        let dir = scratch("replace-dir");
        let sub = dir.join("sub.md");
        std::fs::create_dir_all(&sub).unwrap();
        assert_eq!(
            replace(&sub, b"x").unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert!(sub.is_dir());
        _ = std::fs::remove_dir_all(&dir);
    }

    /// Audit 4, W3: the file keeps its mode, so a note only its owner may read stays so and a
    /// script keeps its executable bit.
    #[cfg(unix)]
    #[test]
    fn replace_keeps_the_files_mode() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("replace-mode");
        for mode in [0o600, 0o755] {
            let path = dir.join(format!("f{mode:o}"));
            std::fs::write(&path, "old").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
            replace(&path, b"new").unwrap();
            let now = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(now, mode);
        }
        _ = std::fs::remove_dir_all(&dir);
    }

    /// A link is written through: the file it leads to gets the bytes and the link stays.
    #[cfg(unix)]
    #[test]
    fn replace_writes_through_a_link() {
        let dir = scratch("replace-link");
        let real = dir.join("real.md");
        std::fs::write(&real, "old").unwrap();
        let link = dir.join("link.md");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        replace(&link, b"new").unwrap();
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(std::fs::read(&real).unwrap(), b"new");
        _ = std::fs::remove_dir_all(&dir);
    }

    /// A link that leads nowhere is not written through: `replace` says the file is not found,
    /// makes no file where the link leads, leaves no temporary, and the link stays as it was
    /// (review of the audit 4 fixes, T6).
    #[cfg(unix)]
    #[test]
    fn replace_through_a_dangling_link_writes_nothing() {
        let dir = scratch("replace-dangling");
        let real = dir.join("gone.md");
        let link = dir.join("link.md");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let err = replace(&link, b"new").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound, "{err}");
        assert!(!real.exists());
        assert_eq!(std::fs::read_link(&link).unwrap(), real);
        let names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("link.md")]);
        _ = std::fs::remove_dir_all(&dir);
    }
}
