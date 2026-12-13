//! A run that writes notes: its record, the order of the write, and undo
//! (`docs/ai-library-plan.md` 4.3, 4.4, 4.5).
//!
//! A split cannot overwrite, move, rename or delete a file it did not write. A note and a
//! picture are created with [`crate::files::create_new`]: a name that is taken is refused
//! before a byte is written, and the bytes reach the name by a rename that never replaces a file.
//! A folder is only ever created, inside the library folder or the group's folder. The one
//! deletion is undo's, and it goes only to what the record says this run created (`created`: set
//! after the fact, except for a note whose name was free when the run began, which is marked
//! before it is written and put right after; never a file the run found there), only inside the
//! library folder or the home the group's library file declares now, only a regular file with the
//! extension a run writes, only while it is byte for byte the one it wrote, and only when no
//! library file lists it any more. When undo removes a file itself (not through the application's
//! bin), the bytes are checked and the file removed through one handle, so a file saved over it
//! in between is kept ([`Bin::removes_for_good`]); a file of a record with no signature outside
//! the library folder goes only to a bin that can give it back ([`Bin::recoverable`]).
//!
//! The order is the one of 4.3, and every prefix of it is a state that can be lived with: the
//! record first, then folders, pictures, notes, the read-back, the links, the closed record, and
//! the Recycle Bin last (not built: phase T). Nothing is linked before it exists, and the source
//! document is never touched by a split. Rewrites and runs that file a note's parts instead
//! replace existing files and keep their original text for undo. The caller owns the order of
//! the writes for a run of parts; its record must be saved before any of them.

use crate::files::create_new;
use crate::library::{self, Parsed};
use crate::paths::same_path;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

mod confined;
#[cfg(windows)]
pub(crate) mod file_id_windows;
mod key;
mod made;
mod seal;

pub use key::{KeyStatus, key_status};
pub use made::{PartsNewNote, PartsOptions, start_parts_new, start_parts_with_kept};
pub(crate) use seal::move_refusal;
pub use seal::{RECORD_NOT_CHECKED, Standing, UNSIGNED_MOVE, standing};
#[cfg(test)]
pub(crate) use seal::{forget, without_signature};

/// The folder of the records, inside the library folder. The reader takes only the `.md` files
/// directly in the library folder, so nothing in here is ever read as a group.
pub const RUNS_DIR: &str = ".runs";

/// The newest records kept, and the days kept when they are more.
pub const KEEP_RUNS: usize = 20;
pub const KEEP_DAYS: u64 = 90;

/// A record bigger than this is not one of ours.
pub(crate) const RECORD_MAX: u64 = 4 * 1024 * 1024;
/// Move journals store two directions of transfer and rewrite receipts for a full group.
pub(crate) const MOVE_RECORD_MAX: u64 = 32 * 1024 * 1024;

#[cfg(test)]
type MoveRecordHook = Box<dyn FnOnce(&Path)>;

#[cfg(test)]
thread_local! {
    pub(crate) static MOVE_RECORD_PUBLISHED: std::cell::RefCell<Option<MoveRecordHook>> =
        const { std::cell::RefCell::new(None) };
}

/// The record format this program writes and reads. A record of a later version is not read, not
/// acted on, and never deleted: it is shown as written by a newer version.
pub const RECORD_VERSION: u32 = 1;

/// The version of a record of parts that makes new notes ([`start_parts_new`]). Every other
/// record keeps [`RECORD_VERSION`]. A reader from before it (mdedit 1.7.x) does not read such a
/// record: it lists it as a newer version's and never acts on it, so its undo cannot put the
/// source back and leave the new notes, which would be half an undo. This version reads it
/// only for [`Kind::Parts`].
pub const RECORD_VERSION_NEW_NOTES: u32 = 2;

/// Move records with persisted ownership evidence. Older readers leave them alone.
pub const RECORD_VERSION_MOVE_OWNERS: u32 = 3;

/// The most of one file undo reads to compare it with its recorded digest, whatever the record
/// says about it. A note or a source of more is not checked, so it is not removed and undo is not
/// run against it: a path in a record is not allowed to make the window read without end.
pub const DIGEST_MAX_BYTES: u64 = 64 * 1024 * 1024;

/// The most library files undo reads to find out whether one still lists a note.
const LISTING_MAX_FILES: usize = 4096;

/// The pictures a run copies: the only extensions undo removes besides a note's `.md`. This is
/// the one list: "Copy them in" and "Move them in" take a file along as a picture by it
/// (`moves_links.rs`), and undo reads their records by it, so a picture a run copied is never
/// one its own undo calls foreign (review of mdedit #63, finding 2: `.ico` was copied and then
/// refused, which left the whole run with no undo).
pub(crate) const PICTURE_EXTENSIONS: [&str; 11] = [
    "png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "ico", "avif", "tif", "tiff",
];

// ---- time -----------------------------------------------------------------------------------------

/// Seconds since 1970 and `2026-11-21T14:03:11Z`, in UTC.
pub fn now_utc() -> (u64, String) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    (secs, utc(secs))
}

/// `YYYY-MM-DDTHH:MM:SSZ` for seconds since 1970, UTC.
pub fn utc(secs: u64) -> String {
    let (y, m, d, hh, mm, ss) = civil(secs);
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}

/// The day number and the seconds of the day, as a civil date and time, UTC.
fn civil(secs: u64) -> (i64, u32, u32, u64, u64, u64) {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d, rem / 3600, rem / 60 % 60, rem % 60)
}

/// The seconds since 1970 of a `YYYY-MM-DDTHH:MM:SSZ` stamp, when it reads as one.
fn secs_of(stamp: &str) -> Option<u64> {
    let b = stamp.as_bytes();
    if b.len() != 20
        || b.get(4) != Some(&b'-')
        || b.get(7) != Some(&b'-')
        || b.get(10) != Some(&b'T')
        || b.get(13) != Some(&b':')
        || b.get(16) != Some(&b':')
        || b.get(19) != Some(&b'Z')
    {
        return None;
    }
    let num = |from: usize, to: usize| -> Option<u64> { stamp.get(from..to)?.parse().ok() };
    let (y, m, d) = (num(0, 4)? as i64, num(5, 7)? as u32, num(8, 10)? as u32);
    let (hh, mm, ss) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || hh > 23 || mm > 59 || ss > 60 {
        return None;
    }
    let days = days_from_civil(y, m, d);
    if days < 0 {
        return None;
    }
    Some(days as u64 * 86_400 + hh * 3600 + mm * 60 + ss)
}

/// Days since 1970 of a civil date, UTC.
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = i64::from(if m > 2 { m - 3 } else { m + 9 });
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The name a record has at `secs`: `2026-11-21T14-03-11Z-split`. A colon is not a character
/// Windows allows in a file name, so the clock is written with hyphens. The `started` field
/// inside keeps the ISO stamp.
fn stamp(secs: u64, kind: Kind) -> String {
    let name = utc(secs).replace(':', "-");
    let stem = name.strip_suffix('Z').unwrap_or(&name);
    format!("{stem}Z-{}", kind.as_str())
}

/// The most records of one second and kind: the highest number a record's name takes.
const RECORD_NUMBERS: u32 = 99;

/// A record's file name: `<stem>.json` for the first of its second and kind, `<stem>-<n>.json`
/// after it ([`Record::create`]).
fn record_name(stem: &str, n: u32) -> String {
    if n <= 1 {
        format!("{stem}.json")
    } else {
        format!("{stem}-{n}.json")
    }
}

/// The number a file name in the runs folder holds as a record of `stem` (a second and a kind,
/// [`stamp`]): 1 for `<stem>.json`, `n` for `<stem>-<n>.json`, letters of either case; `None`
/// for any other name.
fn number_of(name: &str, stem: &str) -> Option<u32> {
    let body = name.get(..name.len().checked_sub(5)?)?;
    if !name.get(body.len()..)?.eq_ignore_ascii_case(".json") {
        return None;
    }
    let head = body.get(..stem.len())?;
    if !head.eq_ignore_ascii_case(stem) {
        return None;
    }
    let rest = body.get(stem.len()..)?;
    if rest.is_empty() {
        return Some(1);
    }
    let digits = rest.strip_prefix('-')?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// Every toolkit writer holds this OS lock while checking the revision and writing. The
/// empty lock file stays in place so no two writers can lock different files for one run.
pub(crate) struct RunLock {
    _file: std::fs::File,
    _history: RunHistoryLock,
    /// The lock file, for [`prune`] to remove with the record it belongs to.
    file_path: PathBuf,
}

/// Shared by ordinary run writers. A move with many histories takes it
/// exclusively so it can reserve the histories without opening every run lock.
#[derive(Clone)]
pub(crate) struct RunHistoryLock {
    _guard: std::sync::Arc<crate::files::LockedTargetFile>,
    exclusive: bool,
}

#[cfg(test)]
thread_local! {
    pub(crate) static HISTORY_ADMISSION_SCOPE: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

impl RunHistoryLock {
    fn acquire(exclusive: bool) -> io::Result<Self> {
        #[cfg(test)]
        let scope = HISTORY_ADMISSION_SCOPE.with(|value| value.borrow().clone());
        #[cfg(not(test))]
        let scope: Option<String> = None;
        let guard = crate::files::lock_target_file_mode(
            "history",
            scope.as_deref().unwrap_or("account"),
            !exclusive,
        )?;
        Ok(Self {
            _guard: std::sync::Arc::new(guard),
            exclusive,
        })
    }

    pub(crate) fn for_move(histories: usize) -> io::Result<Self> {
        Self::acquire(histories.saturating_mul(2) > crate::files::MOVE_LOCK_BUDGET - 2)
    }

    pub(crate) fn is_exclusive(&self) -> bool {
        self.exclusive
    }

    pub(crate) fn handles_for_move(&self, histories: usize) -> usize {
        // Admission, the move's own record lock, and both names of each individually held history.
        if self.exclusive {
            2
        } else {
            histories.saturating_mul(2).saturating_add(2)
        }
    }
}

impl Drop for RunLock {
    fn drop(&mut self) {
        // A child forked before exec may briefly hold a copy of this open file
        // description. Release the lock now instead of waiting for its last close.
        let _ = self._file.unlock();
        #[cfg(test)]
        if let Some(before_close) = AFTER_RUN_UNLOCK.with(|hook| hook.borrow_mut().take()) {
            before_close();
        }
    }
}

/// What a writer is told on a system, or a file system, that has no file locks: the run is not
/// changed, and the reason is not mistaken for another writer being at work.
pub const LOCK_UNSUPPORTED: &str = "This system cannot lock the run's record here, so the run \
    is not changed. Move the library to a disk that supports file locks.";

/// The error of a lock that was not taken: another holder's stays as the system says it
/// ([`io::ErrorKind::WouldBlock`]); a system with no locks says [`LOCK_UNSUPPORTED`].
fn lock_error(error: std::fs::TryLockError) -> io::Error {
    match io::Error::from(error) {
        e if e.kind() == io::ErrorKind::Unsupported => {
            io::Error::new(io::ErrorKind::Unsupported, LOCK_UNSUPPORTED)
        }
        e => e,
    }
}

impl RunLock {
    fn acquire(path: &Path) -> io::Result<Self> {
        Self::acquire_admitted(path, &RunHistoryLock::acquire(false)?)
    }

    fn acquire_admitted(path: &Path, history: &RunHistoryLock) -> io::Result<Self> {
        #[cfg(test)]
        if let Some(before_lock) = BEFORE_RUN_LOCK.with(|hook| hook.borrow_mut().take()) {
            before_lock();
        }
        let folder = path.parent().ok_or_else(record_changed)?;
        let library = match std::fs::canonicalize(folder) {
            Ok(runs) => runs.parent().ok_or_else(record_changed)?.to_path_buf(),
            Err(error)
                if error.kind() == io::ErrorKind::NotFound
                    && folder.file_name().is_some_and(|name| name == RUNS_DIR) =>
            {
                std::fs::canonicalize(folder.parent().ok_or_else(record_changed)?)?
            }
            Err(error) => return Err(error),
        };
        let name = path.file_name().ok_or_else(record_changed)?;
        let dir = library.join(".run-locks");
        match std::fs::create_dir(&dir) {
            Ok(()) => {}
            Err(e)
                if e.kind() == io::ErrorKind::AlreadyExists && dir.symlink_metadata()?.is_dir() => {
            }
            Err(e) => return Err(e),
        }
        let lock = dir.join(name).with_extension("lock");
        match lock.symlink_metadata() {
            Ok(meta) if meta.is_file() => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
            Ok(_) => return Err(io::Error::other("The run lock is not a regular file.")),
        }
        let mut options = std::fs::File::options();
        options.create(true).truncate(false).read(true).write(true);
        crate::files::set_regular_open_flags(&mut options, false);
        // The standard library opens Unix descriptors close-on-exec.
        let file = options.open(&lock)?;
        if !file.metadata()?.is_file() {
            return Err(io::Error::other("The run lock is not a regular file."));
        }
        file.try_lock().map_err(lock_error)?;
        // Prune may have removed the previous lock between this open and acquisition.
        // A writer holding that detached file would not coordinate with the next open.
        if !current_run_lock(&lock, &file) {
            return Err(lock_error(std::fs::TryLockError::WouldBlock));
        }
        Ok(Self {
            _file: file,
            _history: history.clone(),
            file_path: lock,
        })
    }

    /// Removes the lock file of a record that is gone, while the lock is still held, so no
    /// other writer can have taken it. Failure leaves an empty file behind and nothing else.
    fn remove_file(self) {
        let _ = std::fs::remove_file(&self.file_path);
    }

    pub(crate) fn for_write(path: &Path) -> io::Result<Self> {
        let lock = Self::acquire(path)?;
        Self::check_for_write(path)?;
        Ok(lock)
    }

    pub(crate) fn for_write_admitted(path: &Path, history: &RunHistoryLock) -> io::Result<Self> {
        let lock = Self::acquire_admitted(path, history)?;
        Self::check_for_write(path)?;
        Ok(lock)
    }

    pub(crate) fn check_for_write(path: &Path) -> io::Result<()> {
        if let Some(recovery) = undo_recovery(path) {
            return Err(io::Error::other(format!(
                "{UNCERTAIN_UNDO} {}",
                recovery.marker.display()
            )));
        }
        Ok(())
    }
}

fn current_run_lock(path: &Path, file: &std::fs::File) -> bool {
    let (Ok(named), Ok(opened)) = (path.symlink_metadata(), file.metadata()) else {
        return false;
    };
    if !named.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (named.dev(), named.ino()) == (opened.dev(), opened.ino())
    }
    #[cfg(windows)]
    {
        let _ = opened;
        file_id_windows::of_file(file).is_none_or(|id| file_id_windows::read(path) == Some(id))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = opened;
        true
    }
}

/// The highest number of a record of `stem` in the runs folder `dir`, 0 for none. Any entry
/// that cannot be read is the error: a number it hid could be higher.
fn highest_number(dir: &Path, stem: &str) -> io::Result<u32> {
    let mut highest = 0;
    for entry in std::fs::read_dir(dir)? {
        let name = entry?.file_name();
        if let Some(n) = name.to_str().and_then(|name| number_of(name, stem)) {
            highest = highest.max(n);
        }
    }
    Ok(highest)
}

// ---- the record -----------------------------------------------------------------------------------

/// What a run did to the owner's files.
///
/// A kind is part of the file format (D-072): a version that has no word for one lists the record
/// and never touches it, so adding one is a change older copies see only as "written by a newer
/// version". [`Kind::Move`] was added after the format's first version and did not need a new
/// `version`: the older readers already treat an unknown kind that way. [`Kind::Markdown`] came
/// the same way (phase 5, `docs/ai-library-plan.md` 5.8): one note whose text a model wrote, from
/// a text file that is never changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Split,
    Move,
    /// A text file rewritten in place (`docs/ai-library-plan.md` 5.6, D-074): the record holds
    /// the original text of every file the run overwrote (D-076).
    Rewrite,
    /// Parts of one note filed into existing notes (D-297). One record holds every original,
    /// and undo puts the notes back only after the source is back.
    Parts,
    Markdown,
    /// Files linked into a library file and nothing else (the task window's "File them", a
    /// folder added to the library): no note is written, no file is read or changed but the
    /// library file. Its notes are all `created: false`, so undo takes out their lines and never
    /// touches a file; it has no source.
    Links,
    /// Files copied into the library's folder and linked there ("Copy them in", D-209): the
    /// lines lead to the copies. Its notes are the copies this run made (`created: true`, any
    /// extension, removed by undo only while they are the bytes written and nothing else lists
    /// them) and the files linked as they were (`created: false`); its pictures are the pictures
    /// a Markdown file took along, each with the original it was copied from. It has no source:
    /// nothing of the owner's was changed.
    Copies,
    /// Write notes (mdedit's `docs/ai-pictures-plan.md` section 10): notes a model wrote from
    /// pictures and text files, and copies of the pictures beside them. Its notes are `.md` files
    /// this run made; its pictures are the copies, each with the original it was made from and
    /// that file's digest, or with none for a picture pasted from the clipboard, whose file was
    /// in a temp folder that goes with the window. It has no source: no file was cut, and every
    /// original is read and never changed. Undo removes a copy only while it is what was
    /// written, its original (when it names one) is where it was with that digest, and no note
    /// undo keeps shows it ([`UndoPlan::shown`]); it never touches an original.
    Notes,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Split => "split",
            Kind::Move => "move",
            Kind::Rewrite => "rewrite",
            Kind::Parts => "parts",
            Kind::Markdown => "markdown",
            Kind::Links => "links",
            Kind::Copies => "copies",
            Kind::Notes => "notes",
        }
    }

    fn parse(text: &str) -> Option<Kind> {
        match text {
            "split" => Some(Kind::Split),
            "move" => Some(Kind::Move),
            "rewrite" => Some(Kind::Rewrite),
            "parts" => Some(Kind::Parts),
            "markdown" => Some(Kind::Markdown),
            "links" => Some(Kind::Links),
            "copies" => Some(Kind::Copies),
            "notes" => Some(Kind::Notes),
            _ => None,
        }
    }
}

/// Where a run is in the order of 4.3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// The record is made; nothing else was done.
    Writing,
    /// The notes are written, but a library file could not be updated.
    LinksPending,
    /// Everything was done and the record was closed.
    Done,
    /// The run was cancelled between files.
    Stopped,
    /// Undo ran.
    Undone,
    /// Undo ran and could not do all of it: a library file kept its lines, or the bin would
    /// not take a note. Undo is offered again; Finish is not, since the owner asked for the run
    /// to go (audit 4, A F2 and F3). A version before this one reads the word as a later
    /// version's and leaves the record alone.
    UndoPending,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Writing => "writing",
            State::LinksPending => "links pending",
            State::Done => "done",
            State::Stopped => "stopped",
            State::Undone => "undone",
            State::UndoPending => "undo pending",
        }
    }

    fn parse(text: &str) -> Option<State> {
        match text {
            "writing" => Some(State::Writing),
            "links pending" => Some(State::LinksPending),
            "done" => Some(State::Done),
            "stopped" => Some(State::Stopped),
            "undone" => Some(State::Undone),
            "undo pending" => Some(State::UndoPending),
            _ => None,
        }
    }

    /// The state whose word is the longest: what a record is measured in when it must still
    /// read back after whatever state it is closed with.
    fn longest() -> State {
        [
            State::Writing,
            State::LinksPending,
            State::Done,
            State::Stopped,
            State::Undone,
            State::UndoPending,
        ]
        .into_iter()
        .max_by_key(|s| s.as_str().len())
        .unwrap_or(State::LinksPending)
    }

    /// A run Finish can take further: one whose notes are written and whose links were not all
    /// written, or that stopped before they were. Not one an undo has begun on.
    pub fn finishable(self) -> bool {
        matches!(self, State::Writing | State::LinksPending | State::Stopped)
    }

    /// A run that can be undone, or finished.
    pub fn live(self) -> bool {
        !matches!(self, State::Undone)
    }
}

/// What was sent to the AI, when anything was. A split at headings sends nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sent {
    pub connection: String,
    pub model: String,
    pub bytes: u64,
    pub requests: u64,
}

/// The document that was split: its path, its length and its digest, so step 8 and undo can tell
/// whether it is still the file that was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub path: PathBuf,
    pub len: u64,
    pub sha256: String,
    /// Undo refuses while this is true and the file is not back. Nothing sets it before phase T.
    pub recycled: bool,
}

/// The group the notes went to: its name, its library file, whether the run made it, and its
/// folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// The name the owner sees, which is what a new library file's heading holds.
    pub name: String,
    pub file: PathBuf,
    /// In a [`Request`]: the file is to be made. In a [`Record`]: this run made it, which is set
    /// only after the file was created, so a file that was there is never marked.
    pub created: bool,
    pub home: PathBuf,
}

/// One note the record holds: where it went, what it holds, and the line that lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteRec {
    pub path: PathBuf,
    /// This run created the file. False for a note that was there already with the same bytes
    /// (it is linked, and undo takes its line out, but never the file) and for one that was not
    /// written. Set after the write; a record with no such field says false.
    pub created: bool,
    pub sha256: String,
    /// The lines of the source, 1-based and inclusive.
    pub ranges: Vec<(usize, usize)>,
    pub heading_shift: u8,
    pub title_added: bool,
    pub sections: Vec<String>,
    /// The link line as it was written into the library file.
    pub line: String,
}

/// One picture the run copied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PictureRec {
    pub path: PathBuf,
    /// This run created the file: see [`NoteRec::created`].
    pub created: bool,
    pub sha256: String,
    /// The file this one is a copy of, for a picture "Copy them in" took along with a Markdown
    /// file ([`Kind::Copies`]): undo removes the copy only while this is where it was with the
    /// digest it had, so the copy is never the only one. `None` for every other run's picture,
    /// and the record then does not write it.
    pub original: Option<PathBuf>,
    pub original_sha256: String,
}

/// What a run's links did to one library file: the text it held before them, and the digest of
/// the text they left, so undo can give the file back byte for byte while nothing else changed
/// it since: its blank lines, its line ends and its last line as they were (review of the audit 4
/// fixes, S3). Kept only when the add was exactly the run's links on that text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Added {
    pub file: PathBuf,
    /// The file's text before the run's first add, without a byte order mark.
    pub before: String,
    /// The digest of the text the run's last add left in it, without a byte order mark.
    pub written: String,
}

/// One file a run overwrote or planned to overwrite: the original text (D-076), and the
/// digests before and after, so undo can tell the rewritten file from one changed since.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Original {
    pub path: PathBuf,
    /// The file's digest before the run.
    pub sha256: String,
    /// The digest of the run's replacement text. Undo puts the original back only while the
    /// file holds this text. A parts source has no digest here until its outcome is saved.
    pub written: String,
    /// The original's length in bytes. A move's note edit records the length of
    /// the replacement instead, so Undo can reopen the proved revision.
    pub len: u64,
    /// The original began with a UTF-8 byte order mark; undo writes it back with one.
    pub bom: bool,
    /// The original text, as it was read.
    pub text: String,
}

/// One run's record, in memory with absolute paths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub version: u32,
    pub kind: Kind,
    pub started: String,
    /// Not written: what `started` means as a number, for the list's age.
    pub started_secs: u64,
    pub state: State,
    pub instruction: String,
    pub sent: Option<Sent>,
    pub source: Source,
    pub group: Group,
    /// The folders this run made, parents first: not the folders its notes use, only the ones
    /// that were not there when it started.
    pub folders: Vec<PathBuf>,
    pub notes: Vec<NoteRec>,
    pub pictures: Vec<PictureRec>,
    /// The section headings the run wrote into a library file, outermost first, so undo can take
    /// them out when nothing is under them. Parts runs also store tagged line ranges here,
    /// exposed by [`Record::parts_kept`] and stored as `kept_parts` in JSON.
    pub sections_added: Vec<Vec<String>>,
    /// What a [`Kind::Move`] did: the files it moved, the lines it rewrote and the folders it
    /// removed. `None` for a split, whose record has no such part.
    pub moved: Option<crate::moves::Moved>,
    /// The original text of each file rewritten or planned for replacement (D-076, D-297).
    /// For [`Kind::Parts`], the source is first, followed by the destination notes.
    pub originals: Vec<Original>,
    /// What the run's links did to each library file ([`Added`]). Empty for a run that wrote
    /// no link, and for a record written before this field existed: undo then takes the lines
    /// out as [`with_removals`] does.
    pub added: Vec<Added>,
    /// The copies a [`Kind::Copies`] run made of the owner's files: each copy with the file it is
    /// a copy of and that file's digest, so undo removes a copy only while its original is where
    /// it was (Fable's review of C1). Empty for every other kind.
    pub copied: Vec<PictureRec>,
    /// The originals a "Move them in" run took away (phase C2, D-210): `path` is where each
    /// was and `sha256` its digest; `original` is the copy that holds its bytes now. Undo puts
    /// one back only at that path, only while nothing is there, only with those bytes (the
    /// copy's, or its text in `originals` when the copy's links were rewritten). Empty for every
    /// other run.
    pub removed: Vec<PictureRec>,
}

/// A record read from disk.
#[derive(Clone, Debug)]
pub struct Run {
    pub record: Record,
    pub path: PathBuf,
    pub library: PathBuf,
}

// ---- paths in a record -----------------------------------------------------------------------------

pub(crate) fn stored(path: &Path, library: &Path) -> String {
    stored_on(path, library, cfg!(windows))
}

pub(crate) fn resolved(text: &str, library: &Path) -> PathBuf {
    resolved_on(text, library, cfg!(windows))
}

/// A record is written with `/` between the parts of a path, so a library carried between
/// machines reads the same everywhere. Only Windows separates with `\`: everywhere else a
/// backslash is an ordinary character of a file's name, and turning it into a separator would
/// make the record name a different file. `windows` is the platform, taken as an argument so a
/// test can try both on either (and it is why the record's paths broke on Linux and a Mac).
fn stored_on(path: &Path, library: &Path, windows: bool) -> String {
    let shown = path.strip_prefix(library).unwrap_or(path);
    let text = shown.to_string_lossy();
    if windows {
        text.replace('\\', "/")
    } else {
        text.into_owned()
    }
}

/// What [`stored_on`] wrote, read back on the platform that is reading it.
fn resolved_on(text: &str, library: &Path, windows: bool) -> PathBuf {
    let p = if windows {
        PathBuf::from(text.replace('/', "\\"))
    } else {
        PathBuf::from(text)
    };
    if p.is_absolute() || library.as_os_str().is_empty() {
        p
    } else {
        library.join(p)
    }
}

// ---- JSON ------------------------------------------------------------------------------------------

/// A small JSON value, enough for a record and no more. Nothing here recurses without a depth
/// bound, so a hostile file cannot exhaust the stack; the release build aborts on a panic, so
/// every index is checked.
pub(crate) enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub(crate) fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(items) => items.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub(crate) fn str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }

    pub(crate) fn num(&self) -> Option<f64> {
        match self {
            Json::Num(n) if n.is_finite() => Some(*n),
            _ => None,
        }
    }

    pub(crate) fn uint(&self) -> Option<u64> {
        let n = self.num()?;
        (n >= 0.0 && n <= u64::MAX as f64).then_some(n as u64)
    }

    pub(crate) fn usize(&self) -> Option<usize> {
        let n = self.uint()?;
        usize::try_from(n).ok()
    }

    pub(crate) fn bool(&self) -> Option<bool> {
        match self {
            Json::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub(crate) fn arr(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(items) => Some(items),
            _ => None,
        }
    }
}

const JSON_DEPTH: u8 = 32;

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(text: &'a str) -> Reader<'a> {
        Reader {
            b: text.as_bytes(),
            at: 0,
        }
    }

    fn skip(&mut self) {
        while let Some(&c) = self.b.get(self.at) {
            if c == b' ' || c == b'\t' || c == b'\r' || c == b'\n' {
                self.at += 1;
            } else {
                break;
            }
        }
    }

    fn eat(&mut self, c: u8) -> bool {
        self.skip();
        if self.b.get(self.at) == Some(&c) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn word(&mut self, word: &str) -> bool {
        self.skip();
        let end = self.at.saturating_add(word.len());
        if self.b.get(self.at..end) == Some(word.as_bytes()) {
            self.at = end;
            true
        } else {
            false
        }
    }

    fn value(&mut self, depth: u8) -> Option<Json> {
        if depth == 0 {
            return None;
        }
        self.skip();
        match *self.b.get(self.at)? {
            b'n' => self.word("null").then_some(Json::Null),
            b't' => self.word("true").then_some(Json::Bool(true)),
            b'f' => self.word("false").then_some(Json::Bool(false)),
            b'"' => self.string().map(Json::Str),
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                self.skip();
                if self.eat(b']') {
                    return Some(Json::Arr(items));
                }
                loop {
                    items.push(self.value(depth - 1)?);
                    if self.eat(b']') {
                        return Some(Json::Arr(items));
                    }
                    if !self.eat(b',') {
                        return None;
                    }
                }
            }
            b'{' => {
                self.at += 1;
                let mut items: Vec<(String, Json)> = Vec::new();
                self.skip();
                if self.eat(b'}') {
                    return Some(Json::Obj(items));
                }
                loop {
                    self.skip();
                    if self.b.get(self.at) != Some(&b'"') {
                        return None;
                    }
                    let key = self.string()?;
                    if !self.eat(b':') {
                        return None;
                    }
                    let value = self.value(depth - 1)?;
                    items.push((key, value));
                    if self.eat(b'}') {
                        return Some(Json::Obj(items));
                    }
                    if !self.eat(b',') {
                        return None;
                    }
                }
            }
            _ => self.number(),
        }
    }

    fn number(&mut self) -> Option<Json> {
        self.skip();
        let start = self.at;
        if self.b.get(self.at) == Some(&b'-') {
            self.at += 1;
        }
        let mut digits = false;
        while self.b.get(self.at).is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
            digits = true;
        }
        if self.b.get(self.at) == Some(&b'.') {
            self.at += 1;
            while self.b.get(self.at).is_some_and(|c| c.is_ascii_digit()) {
                self.at += 1;
            }
        }
        if matches!(self.b.get(self.at), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.b.get(self.at), Some(b'+' | b'-')) {
                self.at += 1;
            }
            while self.b.get(self.at).is_some_and(|c| c.is_ascii_digit()) {
                self.at += 1;
            }
        }
        if !digits {
            return None;
        }
        let text = std::str::from_utf8(self.b.get(start..self.at)?).ok()?;
        text.parse().ok().map(Json::Num)
    }

    fn string(&mut self) -> Option<String> {
        if self.b.get(self.at) != Some(&b'"') {
            return None;
        }
        self.at += 1;
        let mut out = String::new();
        loop {
            let c = *self.b.get(self.at)?;
            self.at += 1;
            match c {
                b'"' => return Some(out),
                b'\\' => {
                    let e = *self.b.get(self.at)?;
                    self.at += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hi = self.hex4()?;
                            let ch = if (0xD800..0xDC00).contains(&hi) {
                                // A surrogate pair, when the second half is there.
                                let save = self.at;
                                if self.b.get(self.at) == Some(&b'\\')
                                    && self.b.get(self.at + 1) == Some(&b'u')
                                {
                                    self.at += 2;
                                    match self.hex4() {
                                        Some(lo) if (0xDC00..0xE000).contains(&lo) => {
                                            char::from_u32(
                                                0x1_0000 + ((hi - 0xD800) << 10) + (lo - 0xDC00),
                                            )
                                            .unwrap_or('\u{FFFD}')
                                        }
                                        _ => {
                                            self.at = save;
                                            '\u{FFFD}'
                                        }
                                    }
                                } else {
                                    '\u{FFFD}'
                                }
                            } else {
                                char::from_u32(hi).unwrap_or('\u{FFFD}')
                            };
                            out.push(ch);
                        }
                        _ => return None,
                    }
                }
                c if c < 0x20 => return None,
                c if c < 0x80 => out.push(c as char),
                _ => {
                    // A UTF-8 character's bytes, from its first byte's length.
                    let len = if c < 0xE0 {
                        2
                    } else if c < 0xF0 {
                        3
                    } else {
                        4
                    };
                    let from = self.at - 1;
                    let end = from + len;
                    let bytes = self.b.get(from..end)?;
                    out.push_str(std::str::from_utf8(bytes).ok()?);
                    self.at = end;
                }
            }
        }
    }

    fn hex4(&mut self) -> Option<u32> {
        let mut n = 0u32;
        for _ in 0..4 {
            let c = *self.b.get(self.at)?;
            self.at += 1;
            n = n * 16 + (c as char).to_digit(16)?;
        }
        Some(n)
    }
}

pub(crate) fn parse_json(text: &str) -> Option<Json> {
    let mut r = Reader::new(text);
    let value = r.value(JSON_DEPTH)?;
    r.skip();
    Some(value)
}

pub(crate) fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

// ---- the record's files ----------------------------------------------------------------------------

impl Record {
    /// The JSON this record is written as, with the library folder's paths relative to it.
    pub fn to_json(&self, library: &Path) -> String {
        if self.kind == Kind::Move {
            return crate::moves::record_json(self, library);
        }
        let mut s = String::new();
        s.push_str("{\n");
        s.push_str(&format!("  \"version\": {},\n", self.version));
        s.push_str(&format!("  \"kind\": \"{}\",\n", esc(self.kind.as_str())));
        s.push_str(&format!("  \"started\": \"{}\",\n", esc(&self.started)));
        s.push_str(&format!("  \"state\": \"{}\",\n", esc(self.state.as_str())));
        s.push_str(&format!(
            "  \"instruction\": \"{}\",\n",
            esc(&self.instruction)
        ));
        match &self.sent {
            Some(sent) => s.push_str(&format!(
                "  \"sent\": {{\"connection\": \"{}\", \"model\": \"{}\", \"bytes\": {}, \"requests\": {}}},\n",
                esc(&sent.connection),
                esc(&sent.model),
                sent.bytes,
                sent.requests
            )),
            None => s.push_str("  \"sent\": null,\n"),
        }
        s.push_str(&format!(
            "  \"source\": {{\"path\": \"{}\", \"len\": {}, \"sha256\": \"{}\", \"recycled\": {}}},\n",
            esc(&stored(&self.source.path, library)),
            self.source.len,
            esc(&self.source.sha256),
            self.source.recycled
        ));
        s.push_str(&format!(
            "  \"group\": {{\"name\": \"{}\", \"file\": \"{}\", \"created\": {}, \"home\": \"{}\"}},\n",
            esc(&self.group.name),
            esc(&stored(&self.group.file, library)),
            self.group.created,
            esc(&stored(&self.group.home, library))
        ));
        let folders: Vec<String> = self
            .folders
            .iter()
            .map(|f| format!("\"{}\"", esc(&stored(f, library))))
            .collect();
        s.push_str(&format!("  \"folders\": [{}],\n", folders.join(", ")));
        s.push_str("  \"notes\": [");
        for (i, n) in self.notes.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let ranges: Vec<String> = n
                .ranges
                .iter()
                .map(|(a, b)| format!("[{a}, {b}]"))
                .collect();
            let sections: Vec<String> = n
                .sections
                .iter()
                .map(|x| format!("\"{}\"", esc(x)))
                .collect();
            s.push_str(&format!(
                "\n    {{\"path\": \"{}\", \"created\": {}, \"sha256\": \"{}\", \"ranges\": [{}], \"heading_shift\": {}, \"title_added\": {}, \"sections\": [{}], \"line\": \"{}\"}}",
                esc(&stored(&n.path, library)),
                n.created,
                esc(&n.sha256),
                ranges.join(", "),
                n.heading_shift,
                n.title_added,
                sections.join(", "),
                esc(&n.line)
            ));
        }
        if !self.notes.is_empty() {
            s.push_str("\n  ");
        }
        s.push_str("],\n");
        let parts = self.kind == Kind::Parts;
        if parts {
            let kept: Vec<_> = self
                .parts_kept()
                .map(|(a, b)| format!("[{a}, {b}]"))
                .collect();
            if !kept.is_empty() {
                s.push_str(&format!("  \"kept_parts\": [{}],\n", kept.join(", ")));
            }
        }
        let headings: Vec<String> = self
            .sections_added
            .iter()
            .filter(|path| !parts || kept_part_range(path).is_none())
            .map(|path| {
                let names: Vec<String> = path.iter().map(|x| format!("\"{}\"", esc(x))).collect();
                format!("[{}]", names.join(", "))
            })
            .collect();
        s.push_str(&format!(
            "  \"sections_added\": [{}],\n",
            headings.join(", ")
        ));
        let pictures: Vec<String> = self
            .pictures
            .iter()
            .map(|p| picture_json(p, library))
            .collect();
        s.push_str(&format!("  \"pictures\": [{}],\n", pictures.join(", ")));
        if !self.copied.is_empty() {
            let copied: Vec<String> = self
                .copied
                .iter()
                .map(|p| picture_json(p, library))
                .collect();
            s.push_str(&format!("  \"copied\": [{}],\n", copied.join(", ")));
        }
        if !self.removed.is_empty() {
            let removed: Vec<String> = self
                .removed
                .iter()
                .map(|p| picture_json(p, library))
                .collect();
            s.push_str(&format!("  \"removed\": [{}],\n", removed.join(", ")));
        }
        let added: Vec<String> = self
            .added
            .iter()
            .map(|a| {
                format!(
                    "{{\"file\": \"{}\", \"before\": \"{}\", \"written\": \"{}\"}}",
                    esc(&stored(&a.file, library)),
                    esc(&a.before),
                    esc(&a.written)
                )
            })
            .collect();
        s.push_str(&format!("  \"added\": [{}],\n", added.join(", ")));
        let originals: Vec<String> = self
            .originals
            .iter()
            .map(|o| {
                format!(
                    "{{\"path\": \"{}\", \"sha256\": \"{}\", \"written\": \"{}\", \"len\": {}, \"bom\": {}, \"text\": \"{}\"}}",
                    esc(&stored(&o.path, library)),
                    esc(&o.sha256),
                    esc(&o.written),
                    o.len,
                    o.bom,
                    esc(&o.text)
                )
            })
            .collect();
        s.push_str(&format!("  \"originals\": [{}]\n", originals.join(", ")));
        s.push_str("}\n");
        s
    }

    /// The record a JSON text holds, its paths resolved against `library`; `None` when it is not
    /// a record this program wrote.
    pub fn from_json(text: &str, library: &Path) -> Option<Record> {
        let json = parse_json(text)?;
        let version = u32::try_from(json.get("version")?.uint()?).ok()?;
        let kind = Kind::parse(json.get("kind")?.str()?)?;
        if !record_version_supported(u64::from(version), Some(kind)) {
            return None;
        }
        let started = json.get("started")?.str()?.to_string();
        let started_secs = secs_of(&started).unwrap_or(0);
        let state = State::parse(json.get("state")?.str()?)?;
        let instruction = json
            .get("instruction")
            .and_then(Json::str)
            .unwrap_or_default()
            .to_string();
        if kind == Kind::Move {
            return crate::moves::record_from_json(
                &json,
                library,
                (version, started, started_secs, state, instruction),
            );
        }
        let sent = json.get("sent").and_then(|s| {
            Some(Sent {
                connection: s.get("connection")?.str()?.to_string(),
                model: s
                    .get("model")
                    .and_then(Json::str)
                    .unwrap_or_default()
                    .to_string(),
                bytes: s.get("bytes").and_then(Json::uint).unwrap_or(0),
                requests: s.get("requests").and_then(Json::uint).unwrap_or(0),
            })
        });
        let src = json.get("source")?;
        let source = Source {
            path: resolved(src.get("path")?.str()?, library),
            len: src.get("len")?.uint()?,
            sha256: src
                .get("sha256")
                .and_then(Json::str)
                .unwrap_or_default()
                .to_string(),
            recycled: src.get("recycled").and_then(Json::bool).unwrap_or(false),
        };
        let g = json.get("group")?;
        let file = resolved(g.get("file")?.str()?, library);
        let group = Group {
            name: g
                .get("name")
                .and_then(Json::str)
                .map(str::to_string)
                .unwrap_or_else(|| {
                    file.file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default()
                }),
            file,
            created: g.get("created").and_then(Json::bool).unwrap_or(false),
            home: resolved(
                g.get("home").and_then(Json::str).unwrap_or_default(),
                library,
            ),
        };
        let folders = json
            .get("folders")
            .and_then(Json::arr)
            .map(|a| {
                a.iter()
                    .filter_map(Json::str)
                    .map(|s| resolved(s, library))
                    .collect()
            })
            .unwrap_or_default();
        let notes: Vec<NoteRec> = json
            .get("notes")
            .and_then(Json::arr)
            .map(|a| {
                a.iter()
                    .filter_map(|n| {
                        let path = resolved(n.get("path")?.str()?, library);
                        let ranges = n
                            .get("ranges")
                            .and_then(Json::arr)
                            .map(|r| {
                                r.iter()
                                    .filter_map(|pair| {
                                        let pair = pair.arr()?;
                                        let a = pair.first()?.usize()?;
                                        let b = pair.get(1)?.usize()?;
                                        (a >= 1 && a <= b).then_some((a, b))
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        let sections = n
                            .get("sections")
                            .and_then(Json::arr)
                            .map(|s| s.iter().filter_map(Json::str).map(str::to_string).collect())
                            .unwrap_or_default();
                        Some(NoteRec {
                            path,
                            created: n.get("created").and_then(Json::bool).unwrap_or(false),
                            sha256: n
                                .get("sha256")
                                .and_then(Json::str)
                                .unwrap_or_default()
                                .to_string(),
                            ranges,
                            heading_shift: n
                                .get("heading_shift")
                                .and_then(Json::uint)
                                .unwrap_or(0)
                                .min(8) as u8,
                            title_added: n.get("title_added").and_then(Json::bool).unwrap_or(false),
                            sections,
                            line: n
                                .get("line")
                                .and_then(Json::str)
                                .unwrap_or_default()
                                .to_string(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut sections_added: Vec<_> = json
            .get("sections_added")
            .and_then(Json::arr)
            .map(|a| {
                a.iter()
                    .filter_map(|path| {
                        let names: Vec<String> = path
                            .arr()?
                            .iter()
                            .filter_map(Json::str)
                            .map(str::to_string)
                            .collect();
                        (!names.is_empty()).then_some(names)
                    })
                    .collect()
            })
            .unwrap_or_default();
        if kind == Kind::Parts {
            sections_added.extend(
                json.get("kept_parts")
                    .and_then(Json::arr)
                    .into_iter()
                    .flatten()
                    .take(crate::parts::MAX_PARTS)
                    .filter_map(|pair| {
                        let pair = pair.arr()?;
                        let a = pair.first()?.usize()?;
                        let b = pair.get(1)?.usize()?;
                        (a >= 1 && a <= b && notes.iter().any(|n| n.ranges.contains(&(a, b))))
                            .then(|| kept_part((a, b)))
                    }),
            );
        }
        let pictures = json
            .get("pictures")
            .and_then(Json::arr)
            .map(|a| a.iter().filter_map(|p| picture_of(p, library)).collect())
            .unwrap_or_default();
        let copied = json
            .get("copied")
            .and_then(Json::arr)
            .map(|a| a.iter().filter_map(|p| picture_of(p, library)).collect())
            .unwrap_or_default();
        let removed = json
            .get("removed")
            .and_then(Json::arr)
            .map(|a| a.iter().filter_map(|p| picture_of(p, library)).collect())
            .unwrap_or_default();
        let originals = json
            .get("originals")
            .and_then(Json::arr)
            .map(|a| {
                a.iter()
                    .filter_map(|o| {
                        let text = o.get("text")?.str()?.to_string();
                        Some(Original {
                            path: resolved(o.get("path")?.str()?, library),
                            sha256: o
                                .get("sha256")
                                .and_then(Json::str)
                                .unwrap_or_default()
                                .to_string(),
                            written: o
                                .get("written")
                                .and_then(Json::str)
                                .unwrap_or_default()
                                .to_string(),
                            len: o.get("len").and_then(Json::uint).unwrap_or(0),
                            bom: o.get("bom").and_then(Json::bool).unwrap_or(false),
                            text,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let added = json
            .get("added")
            .and_then(Json::arr)
            .map(|a| {
                a.iter()
                    .filter_map(|x| {
                        Some(Added {
                            file: resolved(x.get("file")?.str()?, library),
                            before: x.get("before")?.str()?.to_string(),
                            written: x.get("written")?.str()?.to_string(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(Record {
            version,
            kind,
            started,
            started_secs,
            state,
            instruction,
            sent,
            source,
            group,
            folders,
            notes,
            pictures,
            sections_added,
            moved: None,
            originals,
            added,
            copied,
            removed,
        })
    }

    /// Keeps what an add of `links` did to `file`, read before it (`before`) and now: only when
    /// the file now holds exactly those links added to that text, so the record never holds a
    /// text the run did not start from. A second add to a file that still held what the first
    /// left keeps the first text, so undo goes back to before the run's first add. Nothing is
    /// kept when the record would no longer read back with it ([`RECORD_MAX`]).
    fn keep_added(&mut self, file: &Path, before: Option<String>, links: &[Link], library: &Path) {
        let Some(before) = before else {
            return;
        };
        let Some(now) = library_text_of(file) else {
            return;
        };
        if with_links_added(&before, links) != now {
            return;
        }
        let written = crate::update::sha256_hex(now.as_bytes());
        let was = crate::update::sha256_hex(before.as_bytes());
        let at = self.added.iter().position(|a| same_path(&a.file, file));
        let entry = match at.and_then(|i| self.added.get(i)) {
            Some(a) if a.written.eq_ignore_ascii_case(&was) => Added {
                file: file.to_path_buf(),
                before: a.before.clone(),
                written,
            },
            _ => Added {
                file: file.to_path_buf(),
                before,
                written,
            },
        };
        self.added.retain(|a| !same_path(&a.file, file));
        let mut probe = self.clone();
        probe.added.push(entry.clone());
        if reads_back(&mut probe, library) {
            self.added.push(entry);
        }
    }

    /// Writes the record as a new file in `<library>/.runs`, and gives its path. A name that is
    /// taken is another run's record, and no file is ever replaced.
    ///
    /// The name is the run's second and kind, numbered after the highest number the runs
    /// folder holds for that second and kind: `<stamp>-<kind>.json` when it holds none, then
    /// `-2`, `-3`, and so on. A number freed since (a record taken away) is never used again
    /// while a higher one is there, so of two records of one second and kind the higher number
    /// was made later (review of toolkit #371, finding 1: the lowest free number gave a newer run
    /// the name of an older one that was gone, and undo then read it as the earlier run). A
    /// runs folder that cannot be listed in full is the error, and nothing is written: the
    /// number could not be known to come after the others.
    ///
    /// The file is signed with the account's key when there is one (`runs/seal.rs`), and the
    /// record is [`Standing::Signed`] from here on.
    pub fn create(&self, library: &Path) -> io::Result<PathBuf> {
        self.create_locked(library).map(|(path, _lock)| path)
    }

    pub(crate) fn create_locked(&self, library: &Path) -> io::Result<(PathBuf, RunLock)> {
        self.create_locked_reporting(library, &mut None, &RunHistoryLock::acquire(false)?)
    }

    pub(crate) fn create_locked_reporting(
        &self,
        library: &Path,
        published: &mut Option<PathBuf>,
        history: &RunHistoryLock,
    ) -> io::Result<(PathBuf, RunLock)> {
        let base = record_library(library);
        let library = base.as_ref();
        let dir = library.join(RUNS_DIR);
        let stem = stamp(self.started_secs, self.kind);
        let text = if self.version == RECORD_VERSION_MOVE_OWNERS {
            let text = seal::move_checkpoint(self.to_json(library))?;
            crate::files::create_move_parents(&dir)?;
            crate::files::sync_move_directory(&dir)?;
            text
        } else {
            std::fs::create_dir_all(&dir)?;
            seal::for_new(self, library, self.to_json(library))
        };
        for n in highest_number(&dir, &stem)?.saturating_add(1)..=RECORD_NUMBERS {
            let path = dir.join(record_name(&stem, n));
            let lock = match RunLock::acquire_admitted(&path, history) {
                Ok(lock) => lock,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                Err(e) => return Err(e),
            };
            if undo_recovery(&path).is_some() {
                continue;
            }
            match create_new(&path, text.as_bytes()) {
                Ok(()) => {
                    if self.version == RECORD_VERSION_MOVE_OWNERS {
                        *published = Some(path.clone());
                        #[cfg(test)]
                        MOVE_RECORD_PUBLISHED.with(|hook| {
                            if let Some(hook) = hook.borrow_mut().take() {
                                hook(&path);
                            }
                        });
                        crate::files::sync_move_directory(&dir)?;
                    }
                    return Ok((path, lock));
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "the runs folder holds that name already",
        ))
    }

    /// Writes the record again in place. The file is the run's own, named when step 1 made it,
    /// so this replaces it with the same run's newer state.
    ///
    /// It is signed again only when the file it replaces is a genuine record: one written over
    /// a record with no signature, or with one that is not this account's, has none.
    pub fn close(&self, path: &Path, library: &Path) -> io::Result<()> {
        let expected = close_revision(path)?;
        let lock = RunLock::for_write(path)?;
        let current = close_revision(path)?;
        if current != expected
            || current
                .as_deref()
                .and_then(|text| Record::from_json(text, library))
                .is_some_and(|on_disk| {
                    matches!(on_disk.state, State::UndoPending | State::Undone)
                        && !same_revision(self, &on_disk, library)
                })
        {
            return Err(record_changed());
        }
        self.close_locked(path, library, &lock)
    }

    /// Replaces the run at `path` with this record only if it still holds `expected`, the
    /// revision the caller read or last wrote. The comparison and replacement share the
    /// run lock. Returns [`io::ErrorKind::InvalidData`] if the revision is missing or
    /// changed, and [`io::ErrorKind::WouldBlock`] if a writer holds the lock.
    pub fn close_if_current(
        &self,
        path: &Path,
        library: &Path,
        expected: &Record,
    ) -> io::Result<()> {
        let lock = RunLock::for_write(path)?;
        check_written_record(path, library, expected, &lock)?;
        self.close_locked(path, library, &lock)
    }

    /// Removes this revision of the record and its step log, under the run lock. A
    /// missing or changed revision is [`io::ErrorKind::InvalidData`], and an active
    /// writer or an unresolved undo intent prevents removal.
    pub fn remove_if_current(&self, path: &Path, library: &Path) -> io::Result<()> {
        let lock = RunLock::for_write(path)?;
        check_written_record(path, library, self, &lock)?;
        remove_locked(path, lock)
    }

    /// Closes a record only while its exact reviewed bytes are current. Returns the
    /// revision of the bytes written by this checkpoint, for the next close or cleanup.
    pub fn close_if_revision(
        &self,
        path: &Path,
        library: &Path,
        expected: &RecordRevision,
    ) -> io::Result<RecordRevision> {
        let lock = RunLock::for_write(path)?;
        self.close_revision_locked(path, library, expected, &lock)
    }

    pub(crate) fn close_revision_locked(
        &self,
        path: &Path,
        library: &Path,
        expected: &RecordRevision,
        lock: &RunLock,
    ) -> io::Result<RecordRevision> {
        expected.check(path, lock)?;
        let text = self.write_closed(path, library, lock)?;
        Ok(RecordRevision::of(path, &text))
    }

    pub(crate) fn close_locked(
        &self,
        path: &Path,
        library: &Path,
        lock: &RunLock,
    ) -> io::Result<()> {
        self.write_closed(path, library, lock).map(drop)
    }

    fn write_closed(&self, path: &Path, library: &Path, _lock: &RunLock) -> io::Result<String> {
        let base = record_library(library);
        let library = base.as_ref();
        let json = self.to_json(library);
        let limit = if self.version == RECORD_VERSION_MOVE_OWNERS {
            MOVE_RECORD_MAX
        } else {
            RECORD_MAX
        };
        if json.len() as u64 > limit {
            return Err(io::Error::new(
                io::ErrorKind::FileTooLarge,
                "The checkpoint exceeds the run record limit.",
            ));
        }
        if self.version == RECORD_VERSION_MOVE_OWNERS {
            require_signed_move(path)?;
            return self.write_move_closed(path, json);
        }
        let text = seal::for_close(self, path, library, json);
        crate::settings::write_atomic(path, &text)?;
        Ok(text)
    }

    fn write_move_closed(&self, path: &Path, json: String) -> io::Result<String> {
        let text = seal::move_checkpoint(json)?;
        crate::settings::write_move_checkpoint(path, &text)?;
        if close_revision(path)?.as_deref() != Some(&text) {
            return Err(record_changed());
        }
        seal::after_read(path, &text, self);
        Ok(text)
    }

    /// Publishes the first signed checkpoint after explicit review of an unsigned v1 move.
    pub(crate) fn adopt_legacy_move_locked(
        &self,
        path: &Path,
        library: &Path,
        previous: &Record,
        expected: &RecordRevision,
        lock: &RunLock,
    ) -> io::Result<RecordRevision> {
        expected.check(path, lock)?;
        if self.version != RECORD_VERSION_MOVE_OWNERS
            || self.kind != Kind::Move
            || self.state != State::UndoPending
            || !expected.legacy_move_is_unsigned(previous, library)?
        {
            return Err(record_changed());
        }
        let text = self.write_move_closed(path, self.to_json(&record_library(library)))?;
        Ok(RecordRevision::of(path, &text))
    }

    /// Appends one line to the `<same name>.done` beside the record.
    pub fn note_done(&self, path: &Path, line: &str) {
        if let Ok(lock) = RunLock::for_write(path) {
            self.note_done_locked(path, line, &lock);
        }
    }

    pub(crate) fn note_done_locked(&self, path: &Path, line: &str, lock: &RunLock) {
        self.note_done_lines_locked(path, &[line], lock);
    }

    pub(crate) fn note_done_lines_locked(
        &self,
        path: &Path,
        lines: &[impl AsRef<str>],
        _lock: &RunLock,
    ) {
        if lines.is_empty() {
            return;
        }
        let done = path.with_extension("done");
        let mut options = std::fs::OpenOptions::new();
        options.create(true).append(true);
        crate::files::set_regular_open_flags(&mut options, false);
        if let Ok(mut file) = options.open(&done)
            && file.metadata().is_ok_and(|meta| meta.is_file())
        {
            let stamp = utc(now_utc().0);
            if lines.len() == 1 {
                let _ = writeln!(file, "{stamp} {}", lines[0].as_ref());
            } else {
                let mut buffer = std::io::BufWriter::new(file);
                for line in lines {
                    let _ = writeln!(buffer, "{stamp} {}", line.as_ref());
                }
                let _ = buffer.flush();
            }
        }
    }

    /// The group's name as the list shows it: its library file's stem.
    pub fn group_name(&self) -> String {
        self.group
            .file
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// The source's name.
    pub fn source_name(&self) -> String {
        self.source
            .path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Whether this is a rewrite's record (5.6, D-074).
    pub fn is_rewrite(&self) -> bool {
        self.kind == Kind::Rewrite
    }

    /// The copied parts' one-based, inclusive source ranges. While a run is writing these are
    /// planned copies. Saving the outcome drops the ranges of destinations that failed.
    /// Older records and other run kinds have none.
    pub fn parts_kept(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.sections_added
            .iter()
            .filter(|_| self.kind == Kind::Parts)
            .filter_map(|entry| kept_part_range(entry))
    }

    /// The row in "AI runs…" for a run of parts, or `None` for another kind. The counts come
    /// from the record's destination notes and source line ranges, not from today's files.
    /// In a writing record they describe what was planned, not necessarily what was written.
    /// After undo, [`UndoReport::restore_kept`] names destinations left as edited. The
    /// application can use those paths to explain that undo did not take their filed lines out.
    /// The notes a run of [`start_parts_new`] made, or planned to make, are counted among the
    /// notes and said again: `→ 3 notes (1 new)`.
    pub fn parts_sentence(&self) -> Option<String> {
        (self.kind == Kind::Parts).then(|| {
            let parts = self.notes.iter().map(|note| note.ranges.len()).sum();
            let label = if self.state == State::Writing {
                "Parts planned"
            } else {
                "Parts filed"
            };
            let new = self
                .notes
                .iter()
                .filter(|note| !made::has_original(&self.originals, &note.path))
                .count();
            let new = if new == 0 {
                String::new()
            } else {
                format!(" ({new} new)")
            };
            format!(
                "{label} · {} → {}{new} · {}",
                self.source_name(),
                count(self.notes.len(), "note", "notes"),
                count(parts, "part", "parts")
            )
        })
    }

    /// The files a writing run of parts gave lines to that do not hold now the bytes it wrote
    /// there: each new note marked made ([`Record::mark_note_made`]) that does not hold its
    /// digest, and each destination still in the record that holds neither what the run wrote
    /// ([`Original::written`]) nor its original; gone or unreadable ones included. A destination
    /// that holds its original is not named while the outcome is not saved: the application
    /// may not have written it (and then gave no receipt for it), which only it knows. Once
    /// [`Record::save_parts_outcome`] has dropped the failed ones, every destination left was
    /// written, so one that holds its original (a sync client put it back) is named too
    /// (review of toolkit #369, finding 6). Empty for a record that is not a run of parts. [`Record::save_parts_outcome`]
    /// refuses while it names any but the failed destinations; call it again just before the
    /// source is written, and leave the source whole when it names any: their lines would
    /// otherwise be in no file but the record (review of mdedit #51, finding 6). It reads each
    /// file once and changes nothing.
    pub fn parts_receipts_changed(&self) -> Vec<PathBuf> {
        let Some((source, notes)) = parts_originals(self).filter(|_| self.kind == Kind::Parts)
        else {
            return Vec::new();
        };
        // Once the outcome is saved, every destination left in the record is one the
        // application said it wrote: it must hold what the run wrote, and its original is a
        // change too (review of toolkit #369, finding 6).
        let confirmed = !source.written.is_empty();
        let mut changed: Vec<PathBuf> = notes
            .iter()
            .filter(|note| match digest_of(&note.path) {
                Some(d) => {
                    !d.eq_ignore_ascii_case(&note.written)
                        && (confirmed || !d.eq_ignore_ascii_case(&note.sha256))
                }
                None => true,
            })
            .map(|note| note.path.clone())
            .collect();
        changed.extend(made::made_notes_changed(self));
        changed
    }

    /// Saves the actual source replacement's digest and drops the failed destinations'
    /// originals and listing rows, in one record write. Give the paths as they were passed to
    /// [`start_parts`] and `source_after` without the byte order mark, which the record keeps.
    /// Call this once, after attempting the notes and before writing the source. It refuses a
    /// record already sealed with a source digest, a stale copy of the record, and a failed note
    /// that cannot be checked or that holds the run's replacement rather than its original. It
    /// refuses too, with [`io::ErrorKind::InvalidData`] and the files named, while a new note
    /// marked made, or a destination not among `failed_notes`, holds bytes the run did not
    /// leave there ([`Record::parts_receipts_changed`]), its original included: a destination
    /// not passed as failed must hold what the run wrote (review of toolkit #369, finding 6).
    /// It changes neither the state nor any source or note file. If the save fails, the record
    /// in memory is left as it was and the caller must not write the source.
    ///
    /// **Use [`Record::write_parts_source`] instead.** This call releases the run's lock
    /// when it returns, so an undo can run between it and the caller's own write of the
    /// source: undo then finds the source whole, puts the destinations back, and the cut
    /// that follows leaves their lines in no file but the record. Undo's later look at the
    /// source narrows that and does not close it. This call stays for callers that have
    /// not moved; it is not safe against a concurrent undo.
    pub fn save_parts_outcome(
        &mut self,
        path: &Path,
        library: &Path,
        source_after: &str,
        failed_notes: &[PathBuf],
    ) -> io::Result<()> {
        self.parts_outcome_open()?;
        let lock = RunLock::for_write(path)?;
        self.save_parts_outcome_locked(path, library, source_after, failed_notes, &lock)
    }

    /// [`Record::save_parts_outcome`], the source's replacement and the record's close, as one
    /// step under one run lock: call this in place of `save_parts_outcome`, the application's
    /// own write of the source and [`Record::close`] (review of mdedit #63, finding 1). Between
    /// those three calls nothing held the lock, so an undo that ran after the outcome was
    /// saved found the source still holding its original, put the destinations back, marked
    /// the run undone, and the application then cut the source: the lines were in no file.
    /// Here undo ([`undo`], [`undo_with`], [`undo_with_approved`]) is refused from before the
    /// outcome is saved until the record is closed, and changes nothing.
    ///
    /// The arguments are `save_parts_outcome`'s. In order, and stopping at the first that
    /// fails: the source must hold its original bytes (else [`io::ErrorKind::InvalidData`],
    /// with nothing written, so the call can be made again); the outcome is saved as
    /// `save_parts_outcome` saves it, with its refusals; the source is read again and must
    /// still hold its original (else `InvalidData`: it is left as it is, and the record is
    /// written back as it was before the outcome, so the call can be made again); the source
    /// is replaced with `source_after`, with its byte order mark when it had one
    /// ([`crate::files::replace`]); and the record is closed as [`State::Done`]. When the
    /// close fails the source is cut and the record on disk still says "writing" with the
    /// outcome saved: undo puts everything back from that. `self` holds what the record on
    /// disk holds after each step that succeeded. The last digest check runs after the
    /// replacement is staged and synced, immediately before rename. Another program
    /// can still change the source between check and rename. The run lock coordinates
    /// record writers and cannot serialize a program that writes the source independently.
    pub fn write_parts_source(
        &mut self,
        path: &Path,
        library: &Path,
        source_after: &str,
        failed_notes: &[PathBuf],
    ) -> io::Result<()> {
        self.parts_outcome_open()?;
        let lock = RunLock::for_write(path)?;
        let _library_lock = library::LibraryLock::try_acquire(library)?;
        let whole = |source: &Original| {
            digest_of(&source.path).is_some_and(|d| d.eq_ignore_ascii_case(&source.sha256))
        };
        let changed = |record: &Record| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "{} changed since this run read it, so it is left as it is.",
                    record.source_name()
                ),
            )
        };
        let Some(source) = self.originals.first().filter(|source| whole(source)) else {
            return Err(changed(self));
        };
        // Lock the source before committing an outcome. An account-wide move may
        // be busy even when this Parts run belongs to a different library.
        let target = crate::files::TargetLock::try_acquire(&source.path)?;
        let before = self.clone();
        self.save_parts_outcome_locked(path, library, source_after, failed_notes, &lock)?;
        #[cfg(test)]
        if let Some(now) = BEFORE_PARTS_SOURCE.with(|hook| hook.borrow_mut().take()) {
            now();
        }
        // Read again just before it is cut: the notes were checked a moment ago, and only a
        // source that is still the one they were cut from is written over. The record goes
        // back to what it was before the outcome, so the call can be made again; when that
        // write fails it keeps the outcome, and `self` says so.
        let Some(source) = self.originals.first() else {
            return Err(io::Error::other("The run's record has no source original."));
        };
        let mut refused = false;
        let written = crate::files::replace_guarded(
            &source.path,
            &encoded(source_after, source.bom),
            &target,
            |target| {
                let receipts = self.parts_receipts_changed();
                let result = if !receipts.is_empty() {
                    Err(receipts_changed(&receipts))
                } else if !digest_of(target).is_some_and(|d| d.eq_ignore_ascii_case(&source.sha256))
                {
                    Err(changed(self))
                } else {
                    Ok(())
                };
                refused = result.is_err();
                result
            },
            |_| Ok(()),
        );
        if (refused || (written.is_err() && !whole(source)))
            && before.close_locked(path, library, &lock).is_ok()
        {
            *self = before;
        }
        written?;
        let mut done = self.clone();
        done.state = State::Done;
        done.close_locked(path, library, &lock)?;
        *self = done;
        Ok(())
    }

    /// Whether this is a writing record of parts whose outcome is not saved yet: what
    /// [`Record::save_parts_outcome`] refuses before it takes the run's lock.
    fn parts_outcome_open(&self) -> io::Result<()> {
        let Some((source, _)) = parts_originals(self).filter(|_| self.kind == Kind::Parts) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "This is not a usable record of a parts run.",
            ));
        };
        if self.state != State::Writing || !source.written.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "The parts outcome can only be saved before the source digest is recorded.",
            ));
        }
        Ok(())
    }

    /// [`Record::save_parts_outcome`] once [`Record::parts_outcome_open`] passed, under the
    /// run's lock, which the caller keeps.
    fn save_parts_outcome_locked(
        &mut self,
        path: &Path,
        library: &Path,
        source_after: &str,
        failed_notes: &[PathBuf],
        lock: &RunLock,
    ) -> io::Result<()> {
        let Some((source, notes)) = parts_originals(self) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "This is not a usable record of a parts run.",
            ));
        };
        if load(path, library).as_ref() != Some(self) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The parts record on disk is missing, unreadable, or has changed.",
            ));
        }
        for failed in failed_notes {
            let Some(note) = notes.iter().find(|note| same_path(&note.path, failed)) else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("This run did not plan to write {}.", failed.display()),
                ));
            };
            let digest = digest_of(&note.path).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("Could not check the bytes of {}.", note.path.display()),
                )
            })?;
            if digest.eq_ignore_ascii_case(&note.written)
                && !digest.eq_ignore_ascii_case(&note.sha256)
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "{} holds the text this run wrote; its original must stay.",
                        note.path.display()
                    ),
                ));
            }
        }
        let failed = |path: &Path| failed_notes.iter().any(|note| same_path(path, note));
        // Each receipt checked again, just before the source is cut: a note another program
        // (a sync client) replaced since this run wrote it may no longer hold the lines, and
        // the source would then be the only place left that has them (review of mdedit #51,
        // finding 6). A destination not among the failed ones is a success the application
        // confirms: it must hold what the run wrote, its original included as a change (one
        // written and then put back by a sync client; review of toolkit #369, finding 6). Each
        // is read once and that one read is compared with what the run wrote: two reads with a
        // test each could pass a file that held its original at the first and nothing at the
        // second (review of toolkit #371, finding 2).
        let mut changed: Vec<PathBuf> = notes
            .iter()
            .filter(|note| !failed(&note.path))
            .filter(|note| {
                !digest_of(&note.path).is_some_and(|d| d.eq_ignore_ascii_case(&note.written))
            })
            .map(|note| note.path.clone())
            .collect();
        changed.extend(made::made_notes_changed(self));
        if !changed.is_empty() {
            return Err(receipts_changed(&changed));
        }
        let mut saved = self.clone();
        let Some(saved_source) = saved.originals.first_mut() else {
            return Err(io::Error::other("The run's record has no source original."));
        };
        saved_source.written = crate::update::sha256_hex(&encoded(source_after, source.bom));
        saved.originals.retain(|original| !failed(&original.path));
        saved.notes.retain(|note| !failed(&note.path));
        // A new note that was not made is not one the record lists ([`Record::mark_note_made`]).
        let originals = saved.originals.clone();
        saved
            .notes
            .retain(|note| note.created || made::has_original(&originals, &note.path));
        saved.sections_added.retain(|entry| {
            kept_part_range(entry)
                .is_none_or(|range| saved.notes.iter().any(|note| note.ranges.contains(&range)))
        });
        saved.close_locked(path, library, lock)?;
        *self = saved;
        Ok(())
    }
}

// Record has public struct literals. Tag these internally so the existing storage can hold
// both headings and kept ranges while their JSON keys remain distinct.
const KEPT_PART: &str = "\0kept_part";

fn kept_part((first, last): (usize, usize)) -> Vec<String> {
    vec![KEPT_PART.into(), first.to_string(), last.to_string()]
}

fn kept_part_range(entry: &[String]) -> Option<(usize, usize)> {
    let [tag, first, last] = entry else {
        return None;
    };
    if tag != KEPT_PART {
        return None;
    }
    let first = first.parse().ok()?;
    let last = last.parse().ok()?;
    (first > 0 && first <= last).then_some((first, last))
}

/// A text file's before and after text, and whether its original began with a UTF-8 byte order
/// mark: one file of a rewrite run (5.6, D-074).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RewriteFile {
    pub path: PathBuf,
    /// The text the file held when the review was made.
    pub before: String,
    /// The text to write: what the owner accepted.
    pub after: String,
    pub bom: bool,
}

/// Starts a rewrite run's record, before its first file is touched. The record goes in the
/// library's `.runs` (D-076); its `source` is the first file, and its originals grow as files
/// are written.
pub fn start_rewrite(
    library: &Path,
    instruction: &str,
    sent: Option<Sent>,
    first: &Path,
) -> io::Result<(PathBuf, Record)> {
    let bytes = read_regular(first, DIGEST_MAX_BYTES, false).unwrap_or_default();
    let (secs, started) = now_utc();
    let record = Record {
        version: RECORD_VERSION,
        kind: Kind::Rewrite,
        started,
        started_secs: secs,
        state: State::Writing,
        instruction: instruction.to_string(),
        sent,
        source: Source {
            path: first.to_path_buf(),
            len: bytes.len() as u64,
            sha256: crate::update::sha256_hex(&bytes),
            recycled: false,
        },
        group: Group {
            name: String::new(),
            file: PathBuf::new(),
            created: false,
            home: PathBuf::new(),
        },
        folders: Vec::new(),
        notes: Vec::new(),
        pictures: Vec::new(),
        sections_added: Vec::new(),
        moved: None,
        originals: Vec::new(),
        added: Vec::new(),
        copied: Vec::new(),
        removed: Vec::new(),
    };
    let path = record.create(library)?;
    Ok((path, record))
}

/// One destination of a run that files a note's parts. The line ranges are from the source,
/// 1-based and inclusive, one per part. They are for the run's listing, not for undo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartsNote {
    pub file: RewriteFile,
    pub ranges: Vec<(usize, usize)>,
}

/// Saves a single `writing` record for a run of parts, with the source and every destination
/// original. The paths must be absolute UTF-8 paths to distinct regular files. Symbolic links
/// are refused. On Unix and Windows, file identities also catch hard links. On Windows, the
/// older file index is used only if the filesystem does not support the 128-bit file ID.
/// Only the path is compared when Windows cannot supply an identity: on a share without file
/// IDs, for example, or when the file ID or volume serial number is zero. This also applies to
/// paths that explicitly name a data stream.
/// A drive that cannot return a canonical path is compared using its best available absolute
/// name. If the record would not fit in 4 MiB in any state, including with the source's actual
/// digest, the error gives both byte counts and no record is made.
///
/// This does not read or replace the files' text. The caller checks each file's type and bytes
/// again before replacing it, writing the notes first. It must then call [`Record::save_parts_outcome`]
/// to drop failed note originals and save the actual source replacement's digest together.
/// The caller replaces the source only after that save succeeds. File identities are checked
/// only when this first record is saved. The caller's byte check before replacing the source
/// catches a later hard-link substitution if it changes the source bytes, but it does not
/// detect new links that leave the bytes unchanged. The first record's originals still let
/// undo recover writes made before a run was interrupted.
pub fn start_parts(
    library: &Path,
    instruction: &str,
    sent: Option<Sent>,
    source: &RewriteFile,
    notes: &[PartsNote],
) -> io::Result<(PathBuf, Record)> {
    start_parts_of(
        library,
        instruction,
        sent,
        source,
        notes,
        PartsOptions::default(),
    )
}

/// [`start_parts`], and [`start_parts_new`]'s planned new notes (none for `start_parts`).
fn start_parts_of(
    library: &Path,
    instruction: &str,
    sent: Option<Sent>,
    source: &RewriteFile,
    notes: &[PartsNote],
    options: PartsOptions<'_>,
) -> io::Result<(PathBuf, Record)> {
    let base = record_library(library);
    let library = base.as_ref();
    let PartsOptions {
        new_notes,
        listed_in,
        kept,
    } = options;
    if notes
        .iter()
        .flat_map(|note| &note.ranges)
        .any(|&(first, last)| first == 0 || first > last)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "A part needs a nonempty range of source lines, numbered from one.",
        ));
    }
    let mut paths: Vec<PathBuf> = Vec::new();
    #[cfg(any(unix, windows))]
    let mut ids = std::collections::HashSet::new();
    for file in std::iter::once(source).chain(notes.iter().map(|note| &note.file)) {
        let path = &file.path;
        if !path.is_absolute() || path.to_str().is_none_or(|text| text.contains('\0')) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("The run needs an absolute UTF-8 path: {}.", path.display()),
            ));
        }
        let metadata = std::fs::symlink_metadata(path).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!(
                    "Could not check that {} is a regular file: {error}",
                    path.display()
                ),
            )
        })?;
        if !metadata.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "{} is not a regular file. Symbolic links are not allowed.",
                    path.display()
                ),
            ));
        }
        let canonical = crate::paths::canonical_or_absolute(path);
        #[cfg(unix)]
        let duplicate_id = {
            use std::os::unix::fs::MetadataExt;
            !ids.insert((metadata.dev(), metadata.ino()))
        };
        #[cfg(windows)]
        let duplicate_id = file_id_windows::read(path).is_some_and(|id| !ids.insert(id));
        #[cfg(not(any(unix, windows)))]
        let duplicate_id = false;
        if duplicate_id || paths.iter().any(|other| same_path(&canonical, other)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("The run names the same file twice: {}.", path.display()),
            ));
        }
        paths.push(canonical);
    }
    if !new_notes.is_empty() {
        made::check_planned(library, source, new_notes, listed_in, &paths)?;
    }
    if kept.len() > crate::parts::MAX_PARTS
        || kept.iter().any(|range| {
            !notes.iter().any(|note| note.ranges.contains(range))
                && !new_notes.iter().any(|note| note.ranges.contains(range))
        })
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "A kept range must belong to a planned part.",
        ));
    }
    let original = original_of(source);
    let (secs, started) = now_utc();
    let mut record = Record {
        version: RECORD_VERSION,
        kind: Kind::Parts,
        started,
        started_secs: secs,
        state: State::longest(),
        instruction: instruction.to_string(),
        sent,
        source: Source {
            path: original.path.clone(),
            len: original.len,
            sha256: original.sha256.clone(),
            recycled: false,
        },
        group: Group {
            name: String::new(),
            file: library.to_path_buf(),
            created: false,
            home: library.to_path_buf(),
        },
        folders: Vec::new(),
        notes: Vec::new(),
        pictures: Vec::new(),
        sections_added: kept.iter().copied().map(kept_part).collect(),
        moved: None,
        originals: vec![original],
        added: Vec::new(),
        copied: Vec::new(),
        removed: Vec::new(),
    };
    for note in notes {
        let original = original_of(&note.file);
        record.notes.push(NoteRec {
            path: original.path.clone(),
            created: false,
            sha256: original.written.clone(),
            ranges: note.ranges.clone(),
            heading_shift: 0,
            title_added: false,
            sections: Vec::new(),
            line: String::new(),
        });
        record.originals.push(original);
    }
    if !new_notes.is_empty() {
        made::plan_into(&mut record, library, new_notes, listed_in);
    }
    // Reserve room for the actual source digest, then leave it empty on disk until the
    // outcome is saved. The planned digest has the same length as the eventual one.
    // And room for the signature the file is written with (`runs/seal.rs`).
    let size = record.to_json(library).len() as u64 + undo_growth(&record) + seal::SIGNATURE;
    if size > RECORD_MAX {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("This run's record needs {size} bytes; a record holds {RECORD_MAX} bytes."),
        ));
    }
    if let Some(source) = record.originals.first_mut() {
        source.written.clear();
    }
    record.state = State::Writing;
    let path = record.create(library)?;
    Ok((path, record))
}

/// The record of a run that only linked files into `group.file` ([`Kind::Links`]), made after
/// the links are in: `before` is the library file's text before them (for a file the run made,
/// which `group.created` then says, the heading it was made with). Each link becomes a note the run did not make, so
/// undo takes its line out and never the file; the headings `before` did not have are the run's
/// own; and when the file holds exactly `before` plus the links, that is kept too, so undo can
/// give the file back byte for byte while nothing else changed it.
pub fn links_record(
    library: &Path,
    instruction: &str,
    group: Group,
    links: &[Link],
    before: &str,
) -> io::Result<(PathBuf, Record)> {
    let record = links_record_of(library, instruction, group, links, before);
    let path = record.create(library)?;
    Ok((path, record))
}

/// The record [`links_record`] writes, not yet written.
fn links_record_of(
    library: &Path,
    instruction: &str,
    group: Group,
    links: &[Link],
    before: &str,
) -> Record {
    let base = group.file.parent().unwrap_or(Path::new("")).to_path_buf();
    let old = Some(library::parse(before, &base));
    let mut sections_added: Vec<Vec<String>> = Vec::new();
    for link in links {
        for n in 1..=link.sections.len() {
            let path: Vec<String> = link.sections[..n].to_vec();
            let known = old
                .as_ref()
                .is_some_and(|p| p.sections.iter().any(|s| sections_eq(s, &path)));
            if !known && !sections_added.iter().any(|s| sections_eq(s, &path)) {
                sections_added.push(path);
            }
        }
    }
    let (secs, started) = now_utc();
    let mut record = Record {
        version: RECORD_VERSION,
        kind: Kind::Links,
        started,
        started_secs: secs,
        state: State::Done,
        instruction: instruction.to_string(),
        sent: None,
        source: Source {
            path: PathBuf::new(),
            len: 0,
            sha256: String::new(),
            recycled: false,
        },
        group: group.clone(),
        folders: Vec::new(),
        notes: links
            .iter()
            .map(|l| NoteRec {
                path: link_target(&l.path, &base),
                created: false,
                sha256: String::new(),
                ranges: Vec::new(),
                heading_shift: 0,
                title_added: false,
                sections: l.sections.clone(),
                line: l.line.clone(),
            })
            .collect(),
        pictures: Vec::new(),
        sections_added,
        moved: None,
        originals: Vec::new(),
        added: Vec::new(),
        copied: Vec::new(),
        removed: Vec::new(),
    };
    record.keep_added(&group.file, Some(before.to_string()), links, library);
    record
}

/// The record of a "Copy them in" run ([`Kind::Copies`]), made as [`links_record`] makes its
/// own, after the copies are written and the links are in: `written` is what
/// [`crate::moves::copy_in::write`] made. A line that leads to a copy this run made marks that
/// copy as the run's own, with its digest; every other line is a file linked as it was.
pub fn copies_record(
    library: &Path,
    instruction: &str,
    group: Group,
    links: &[Link],
    before: &str,
    written: &crate::moves::copy_in::Written,
) -> io::Result<(PathBuf, Record)> {
    let record = copies_record_of(library, instruction, group, links, before, written);
    let path = record.create(library)?;
    Ok((path, record))
}

/// The record of a "Move them in" run (phase C2, D-210): [`copies_record`]'s, with the originals
/// the move will take away and the library notes it will rewrite, written before either is done
/// so undo can put back whatever was done of it. A rewritten note's text before is kept as a
/// rewrite's original is; an original whose copy's text differs keeps its own text too.
pub fn move_in_record(
    library: &Path,
    instruction: &str,
    group: Group,
    links: &[Link],
    before: &str,
    written: &crate::moves::copy_in::Written,
    moving: &crate::moves::copy_in::MovePlan,
) -> io::Result<(PathBuf, Record)> {
    let mut record = copies_record_of(library, instruction, group, links, before, written);
    let sha = |t: &str| crate::update::sha256_hex(t.as_bytes());
    for r in &moving.removes {
        record.removed.push(PictureRec {
            path: r.path.clone(),
            created: false,
            sha256: r.sha256.clone(),
            original: Some(r.copy.clone()),
            original_sha256: r.copy_sha256.clone(),
        });
        if let Some(text) = &r.text {
            record.originals.push(Original {
                path: r.path.clone(),
                sha256: r.sha256.clone(),
                written: String::new(),
                len: text.len() as u64,
                bom: false,
                text: text.clone(),
            });
        }
    }
    for n in &moving.relinks {
        record.originals.push(Original {
            path: n.path.clone(),
            sha256: sha(&n.before),
            written: sha(&n.after),
            len: n.before.len() as u64,
            bom: false,
            text: n.before.clone(),
        });
    }
    // A record this program could not read back would leave the move with no undo: then nothing
    // is moved, and the caller writes the copies' record instead (Fable's review of C2, 2).
    if !reads_back(&mut record.clone(), library) {
        return Err(io::Error::new(
            io::ErrorKind::FileTooLarge,
            crate::moves::copy_in::RECORD_FULL,
        ));
    }
    let path = record.create(library)?;
    Ok((path, record))
}

fn copies_record_of(
    library: &Path,
    instruction: &str,
    group: Group,
    links: &[Link],
    before: &str,
    written: &crate::moves::copy_in::Written,
) -> Record {
    let mut record = links_record_of(library, instruction, group, links, before);
    record.kind = Kind::Copies;
    for note in &mut record.notes {
        if let Some(f) = written
            .files
            .iter()
            .find(|f| same_path(&f.path, &note.path))
        {
            note.created = f.created;
            note.sha256 = if f.created {
                f.sha256.clone()
            } else {
                String::new()
            };
        }
    }
    record.copied = written
        .files
        .iter()
        .filter(|f| f.created && record.notes.iter().any(|n| same_path(&n.path, &f.path)))
        .cloned()
        .collect();
    record.pictures = written.pictures.clone();
    record.folders = written.folders.clone();
    record
}

/// Writes one file of a rewrite run (`file.after`) and keeps `file.before` in the record first
/// (D-074, D-076): the record is written before the file, so a crash between them leaves the
/// original where undo can find it.
///
/// The file is rewritten only while it still holds `file.before` to the byte: a file changed
/// since the review is refused, not overwritten. The last check runs after the replacement
/// is staged and immediately before rename. A separate editor can still save between those
/// operations. Only UTF-8 text is taken, because the record
/// holds the original as text; a file with a byte order mark keeps it. `Error` says why.
pub fn rewrite_into(
    record_path: &Path,
    record: &mut Record,
    library: &Path,
    file: &RewriteFile,
) -> Result<(), String> {
    if record.kind != Kind::Rewrite {
        return Err("This record is not a rewrite's.".to_string());
    }
    let lock = RunLock::for_write(record_path)
        .and_then(|lock| record_revision(record_path, record, library, &lock).map(|_| lock))
        .map_err(|e| format!("The record could not be written, so nothing was: {e}"))?;
    let _library_lock = library::LibraryLock::try_acquire(library).map_err(|e| {
        let e = if e.kind() == io::ErrorKind::WouldBlock {
            io::Error::from(io::ErrorKind::WouldBlock)
        } else {
            e
        };
        format!("The record could not be written, so nothing was: {e}")
    })?;
    let bytes = read_regular(&file.path, DIGEST_MAX_BYTES, false)
        .ok_or_else(|| "The file could not be read. It was not rewritten.".to_string())?;
    let (bom, body) = match bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        Some(rest) => (true, rest),
        None => (false, &bytes[..]),
    };
    let now = std::str::from_utf8(body)
        .map_err(|_| "The file is not UTF-8 text. It was not rewritten.".to_string())?;
    if bom != file.bom || now != file.before {
        return Err(
            "The file changed since it was read. Nothing was taken from the review.".to_string(),
        );
    }
    // A record this program could not read back would keep the original where no undo finds
    // it (audit 4, B2 and D2): it is refused before the file is touched.
    if !rewrite_fits(record, library, file) {
        return Err(RECORD_FULL.to_string());
    }
    let after = encoded(&file.after, file.bom);
    record.originals.push(original_of(file));
    // Whatever fails after this point takes the original out of the record again, in memory and
    // on disk, so the record never names a file it did not rewrite (audit 4, B6).
    if let Err(e) = record.close_locked(record_path, library, &lock) {
        record.originals.pop();
        return Err(format!(
            "The record could not be written, so nothing was: {e}"
        ));
    }
    if let Err(e) = crate::files::replace_checked(&file.path, &after, |target| {
        if read_regular(target, DIGEST_MAX_BYTES, false).as_deref() == Some(bytes.as_slice()) {
            Ok(())
        } else {
            Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The file changed since it was read.",
            ))
        }
    }) {
        record.originals.pop();
        let _ = record.close_locked(record_path, library, &lock);
        return Err(format!("The file could not be written: {e}"));
    }
    Ok(())
}

/// What [`rewrite_into`] says when the record has no room for one more original: the caller
/// closes this record and starts another for the file.
pub const RECORD_FULL: &str =
    "The run's record has no room for this file's original. Nothing was written.";

/// Whether the record, with `file`'s original added, is still one this program reads back
/// ([`RECORD_MAX`]). A rewrite run whose next file does not fit is given a new record
/// ([`start_rewrite`]) for it, so that every original stays where undo can find it.
///
/// It is measured in the longest state the record can be closed with, not the one it has now: a
/// record that fits as "writing" and passes the cap as "undo pending" would lose its undo the
/// moment an undo was refused (review of the audit 4 fixes, S1).
pub fn rewrite_fits(record: &Record, library: &Path, file: &RewriteFile) -> bool {
    let mut with = record.clone();
    with.originals.push(original_of(file));
    reads_back(&mut with, library)
}

/// Whether `record` is one this program reads back ([`RECORD_MAX`]) in whatever state it is
/// closed with, signed: its JSON and the signature its file ends with (`runs/seal.rs`) fit
/// together, so a version from before signing reads the file too, and the source digest a run
/// of parts has still to save. Its state is left as the longest.
fn reads_back(record: &mut Record, library: &Path) -> bool {
    // A run of parts whose source digest is not saved yet will grow by it
    // ([`Record::save_parts_outcome`]): a record that fits only without it would lose its
    // signature then (review of toolkit #369, finding 12).
    let pending = if record.kind == Kind::Parts
        && record
            .originals
            .first()
            .is_some_and(|s| s.written.is_empty())
    {
        SOURCE_DIGEST
    } else {
        0
    };
    record.state = State::longest();
    record.to_json(library).len() as u64 + pending + undo_growth(record) + seal::SIGNATURE
        <= RECORD_MAX
}

/// The bytes undo's checkpoints can add to `record`: one for each claim it spends, a `true`
/// written again as `false`. Every other field a checkpoint changes keeps its length or
/// shrinks. A record is made only with this much room left ([`reads_back`]), so its undo is
/// never refused for want of it (review of mdedit #63, finding 7).
fn undo_growth(record: &Record) -> u64 {
    u64::from(record.group.created)
        + record.notes.iter().filter(|n| n.created).count() as u64
        + record.pictures.iter().filter(|p| p.created).count() as u64
}

/// The length of a digest in a record: SHA-256, in hexadecimal.
const SOURCE_DIGEST: u64 = 64;

/// The record's entry for one file of a rewrite: its original text, and the digests before and
/// after.
fn original_of(file: &RewriteFile) -> Original {
    let before = encoded(&file.before, file.bom);
    let after = encoded(&file.after, file.bom);
    Original {
        path: file.path.clone(),
        sha256: crate::update::sha256_hex(&before),
        written: crate::update::sha256_hex(&after),
        len: before.len() as u64,
        bom: file.bom,
        text: file.before.clone(),
    }
}

/// A text as the bytes a file holds: a byte order mark when it had one, then UTF-8.
fn encoded(text: &str, bom: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + 3);
    if bom {
        out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    }
    out.extend_from_slice(text.as_bytes());
    out
}

fn receipts_changed(changed: &[PathBuf]) -> io::Error {
    let names: Vec<_> = changed.iter().map(|p| p.display().to_string()).collect();
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "{} changed after this run wrote {}, so the source is left whole.",
            names.join(", "),
            if changed.len() == 1 { "it" } else { "them" }
        ),
    )
}

/// Reads one record. `None` when the file is not a record of ours; nothing here can panic.
pub fn load(path: &Path, library: &Path) -> Option<Record> {
    inspect(path, library).ok()
}

/// A record file this version could not use: another version wrote it, or it is not a record.
/// It is listed and never acted on, and never deleted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unread {
    pub path: PathBuf,
    /// A later version of this program wrote it: a version this one does not know, or a kind or
    /// a state it has no word for.
    pub newer: bool,
    /// When it was written, from its name (`2026-11-21T14:03:11Z`), or empty.
    pub started: String,
}

fn close_revision(path: &Path) -> io::Result<Option<String>> {
    use std::io::Read;
    let mut file = match crate::files::open_regular(path, false) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
        Ok(file) => file,
    };
    let len = file.metadata()?.len();
    if len > MOVE_RECORD_MAX {
        return Err(record_changed());
    }
    let mut text = String::new();
    let limit = if len > RECORD_MAX {
        // Only this toolkit's move checkpoint format gets the larger budget.
        let prefix =
            format!("{{\n  \"version\": {RECORD_VERSION_MOVE_OWNERS},\n  \"kind\": \"move\",");
        let mut first = vec![0; prefix.len()];
        file.read_exact(&mut first)?;
        if first != prefix.as_bytes() {
            return Err(record_changed());
        }
        text = prefix;
        MOVE_RECORD_MAX
    } else {
        RECORD_MAX
    };
    let rest = limit - text.len() as u64;
    file.take(rest + 1).read_to_string(&mut text)?;
    if text.len() as u64 > limit {
        return Err(record_changed());
    }
    Ok(Some(text))
}

/// The digest of the exact on-disk record at the path the caller reviewed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordRevision {
    path: PathBuf,
    digest: String,
}

impl RecordRevision {
    pub(crate) fn of(path: &Path, text: &str) -> Self {
        Self {
            path: crate::paths::canonical_or_absolute(path),
            digest: crate::update::sha256_hex(text.as_bytes()),
        }
    }

    pub(crate) fn check(&self, path: &Path, _lock: &RunLock) -> io::Result<()> {
        if close_revision(path)?.is_some_and(|text| Self::of(path, &text) == *self) {
            Ok(())
        } else {
            Err(record_changed())
        }
    }

    /// Check actual journal bytes. A malformed or foreign signature cannot enter the
    /// unsigned adoption path, even if the parsed record has been seen before.
    pub(crate) fn legacy_move_is_unsigned(
        &self,
        record: &Record,
        library: &Path,
    ) -> io::Result<bool> {
        let library = record_library(library);
        let text = close_revision(&self.path)?.ok_or_else(record_changed)?;
        if Self::of(&self.path, &text) != *self
            || record.version != RECORD_VERSION
            || record.kind != Kind::Move
            || !record.originals.is_empty()
            || Record::from_json(&text, &library).as_ref() != Some(record)
        {
            return Err(record_changed());
        }
        if seal::verified_move_checkpoint(&text) {
            return Ok(false);
        }
        if record.state != State::Done {
            return Err(record_changed());
        }
        if parse_json(&text).is_none_or(|json| json.get("signature").is_some()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                seal::RECORD_NOT_CHECKED,
            ));
        }
        let run_folder = crate::paths::canonical_or_absolute(&library).join(RUNS_DIR);
        if self.path.parent() != Some(run_folder.as_path()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "An unsigned legacy move must be reviewed in its library's run folder.",
            ));
        }
        Ok(true)
    }
}

pub(crate) fn require_signed_move(path: &Path) -> io::Result<()> {
    if close_revision(path)?.is_some_and(|text| seal::verified_move_checkpoint(&text)) {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "The move journal's signature could not be verified on disk.",
        ))
    }
}

#[cfg(test)]
pub(crate) fn with_no_run_key<T>(action: impl FnOnce() -> T) -> T {
    key::FORCED.with(|forced| {
        let previous = forced.replace(Some(None));
        let result = action();
        forced.set(previous);
        result
    })
}

#[cfg(test)]
pub(crate) fn sign_test_run(text: &str) -> String {
    seal::signed_with(text, &key::key().unwrap())
}

#[cfg(test)]
pub(crate) fn before_test_run_lock(hook: impl FnOnce() + 'static) {
    BEFORE_RUN_LOCK.with(|before| *before.borrow_mut() = Some(Box::new(hook)));
}

pub(crate) fn target_lock_folder() -> Option<PathBuf> {
    #[cfg(test)]
    let root =
        Some(std::env::temp_dir().join(format!("mdshared-target-locks-{}", std::process::id())));
    #[cfg(not(test))]
    let root = key::folder_from(|name| std::env::var_os(name));
    root.map(|dir| dir.join("target-locks"))
}

pub(crate) fn remove_move_file(
    path: &Path,
    accept: &dyn Fn(&std::fs::File, &[u8]) -> bool,
) -> io::Result<()> {
    confined::remove_checked_handle(path, DIGEST_MAX_BYTES, accept)
}

/// Loads a run and captures the exact bytes that supplied the parsed record, including
/// formatting and fields this reader may ignore. Keep the token with the reviewed record.
pub fn load_with_revision(path: &Path, library: &Path) -> Option<(Record, RecordRevision)> {
    let (record, text) = inspect_text(path, library).ok()?;
    Some((record, RecordRevision::of(path, &text)))
}

/// Deletes the record and step log only while the reviewed revision is current.
pub fn remove_if_revision(path: &Path, expected: &RecordRevision) -> io::Result<()> {
    let lock = RunLock::for_write(path)?;
    expected.check(path, &lock)?;
    remove_locked(path, lock)
}

pub(crate) fn check_written_record(
    path: &Path,
    library: &Path,
    expected: &Record,
    _lock: &RunLock,
) -> io::Result<()> {
    let library = record_library(library);
    if close_revision(path)?
        .is_some_and(|text| seal::matches_written(&text, &expected.to_json(&library)))
    {
        Ok(())
    } else {
        Err(record_changed())
    }
}

fn record_changed() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "The run record is missing, unreadable, or has changed.",
    )
}

fn same_revision(record: &Record, current: &Record, library: &Path) -> bool {
    record == current || record.to_json(library) == current.to_json(library)
}

/// Reads the caller's expected revision while the caller holds the run lock.
pub(crate) fn record_revision(
    path: &Path,
    record: &Record,
    library: &Path,
    _lock: &RunLock,
) -> io::Result<String> {
    match inspect_text(path, library) {
        Ok((current, text)) if same_revision(record, &current, library) => Ok(text),
        _ => Err(record_changed()),
    }
}

/// Reads one record; `Err(newer)` when it cannot be used, saying whether a later version wrote it.
fn inspect(path: &Path, library: &Path) -> Result<Record, bool> {
    inspect_text(path, library).map(|(record, _)| record)
}

/// [`inspect`], with the file's text.
fn inspect_text(path: &Path, library: &Path) -> Result<(Record, String), bool> {
    let base = record_library(library);
    let library = base.as_ref();
    let text = close_revision(path).ok().flatten().ok_or(false)?;
    match Record::from_json(&text, library) {
        Some(record) => {
            seal::after_read(path, &text, &record);
            Ok((record, text))
        }
        None => Err(written_by_newer(&text)),
    }
}

/// Whether what a record, read from `text` as `record`, claims can be taken at its
/// word by [`claimed_later`] (review of toolkit #371, finding 5). A reader forgives much in a
/// record, which is right for listing it and undoing it, and wrong for trusting it to say what
/// it does not own: a note row that does not parse is dropped, a missing `created` reads as
/// not made, a start time that does not read is 0 (so the run reads as earlier than every
/// other). Such a record says less than its run did. So a record is taken at its word only
/// when its signature, if it has one, is this account's over its text; its start time reads;
/// and every row of its notes, pictures and originals was
/// read, each note and picture saying whether its run made it. Any other record claims
/// everything, as one that cannot be read does.
fn claims_whole(text: &str, record: &Record) -> bool {
    if seal::standing(record) == Standing::Refused {
        return false;
    }
    if secs_of(&record.started).is_none() {
        return false;
    }
    // A move's record is read by its own reader, and names no note a run made.
    if record.kind == Kind::Move {
        return true;
    }
    let Some(json) = parse_json(text) else {
        return false;
    };
    let rows = |key: &str| json.get(key).and_then(Json::arr);
    let made_said = |rows: &[Json]| {
        rows.iter()
            .all(|row| row.get("created").and_then(Json::bool).is_some())
    };
    let notes_whole =
        rows("notes").is_some_and(|notes| notes.len() == record.notes.len() && made_said(notes));
    let pictures_whole = match rows("pictures") {
        Some(pictures) => pictures.len() == record.pictures.len() && made_said(pictures),
        None => json.get("pictures").is_none() && record.pictures.is_empty(),
    };
    let originals_whole = match rows("originals") {
        Some(originals) => originals.len() == record.originals.len(),
        None => json.get("originals").is_none() && record.originals.is_empty(),
    };
    notes_whole && pictures_whole && originals_whole
}

/// Whether a text that is not a record of this version is one of a later version: valid JSON
/// whose version is past [`RECORD_VERSION`] (and is not a record of parts at
/// [`RECORD_VERSION_NEW_NOTES`]), or whose kind or state this version has no word for.
fn record_version_supported(version: u64, kind: Option<Kind>) -> bool {
    version <= u64::from(RECORD_VERSION)
        || (version == u64::from(RECORD_VERSION_NEW_NOTES) && kind == Some(Kind::Parts))
        || (version == u64::from(RECORD_VERSION_MOVE_OWNERS) && kind == Some(Kind::Move))
}

fn written_by_newer(text: &str) -> bool {
    let Some(json) = parse_json(text) else {
        return false;
    };
    let version = json.get("version").and_then(Json::uint);
    let kind = json.get("kind").and_then(Json::str).and_then(Kind::parse);
    version.is_some_and(|v| !record_version_supported(v, kind))
        || (version.is_some()
            && (json
                .get("kind")
                .and_then(Json::str)
                .is_some_and(|k| Kind::parse(k).is_none())
                || json
                    .get("state")
                    .and_then(Json::str)
                    .is_some_and(|s| State::parse(s).is_none())))
}

/// The time a record's file name holds: `2026-11-21T14-03-11Z-split.json`, as an ISO stamp.
fn name_stamp(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let parts = (|| {
        let head = stem.get(..20)?;
        Some(format!(
            "{}:{}:{}",
            head.get(..13)?,
            head.get(14..16)?,
            head.get(17..)?
        ))
    })();
    parts
        .filter(|iso| secs_of(iso).is_some())
        .unwrap_or_default()
}

/// Every record in `library/.runs`, newest first. The folder is read only when this is asked
/// for: never at start.
pub fn list(library: &Path) -> Vec<Run> {
    list_all(library).0
}

/// [`list`], and with it the record files this version cannot use, newest first by the time in
/// their names, so a window can say that they are there.
pub fn list_all(library: &Path) -> (Vec<Run>, Vec<Unread>) {
    let base = record_library(library);
    let library = base.as_ref();
    let dir = library.join(RUNS_DIR);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return (Vec::new(), Vec::new());
    };
    let mut runs: Vec<Run> = Vec::new();
    let mut unread: Vec<Unread> = Vec::new();
    for path in entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("json"))
        })
    {
        match inspect(&path, library) {
            Ok(record) => runs.push(Run {
                record,
                path,
                library: library.to_path_buf(),
            }),
            Err(newer) => unread.push(Unread {
                started: name_stamp(&path),
                path,
                newer,
            }),
        }
    }
    runs.sort_by(|a, b| b.record.started.cmp(&a.record.started));
    unread.sort_by(|a, b| b.started.cmp(&a.started).then_with(|| a.path.cmp(&b.path)));
    (runs, unread)
}

/// Deletes the records older than the newest [`KEEP_RUNS`] and older than [`KEEP_DAYS`]. Their
/// notes and their `.done` files beside them go only when the record goes. A file that does not
/// load as a record of this version is not counted among the newest and is never deleted: it may
/// be the record of a later version, and its undo with it. A record with an unresolved undo
/// intent is also kept, along with its step log. A record's lock file goes with it.
pub fn prune(library: &Path, now: u64) {
    let base = record_library(library);
    let library = base.as_ref();
    let dir = library.join(RUNS_DIR);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    let mut all: Vec<_> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("json"))
        })
        .filter_map(|p| {
            let (record, text) = inspect_text(&p, library).ok()?;
            if record.kind == Kind::Move
                && !record.originals.is_empty()
                && matches!(
                    record.state,
                    State::Writing | State::LinksPending | State::UndoPending
                )
            {
                return None;
            }
            Some((
                record.started_secs,
                p,
                crate::update::sha256_hex(text.as_bytes()),
            ))
        })
        .collect();
    all.sort_by_key(|(secs, _, _)| std::cmp::Reverse(*secs));
    for (i, (secs, path, revision)) in all.into_iter().enumerate() {
        let old = i >= KEEP_RUNS && (now.saturating_sub(secs)) > KEEP_DAYS * 86_400;
        if old
            && let Ok(lock) = RunLock::for_write(&path)
            && close_revision(&path)
                .ok()
                .flatten()
                .is_some_and(|text| crate::update::sha256_hex(text.as_bytes()) == revision)
        {
            let _ = remove_locked(&path, lock);
        }
    }
}

fn remove_locked(path: &Path, lock: RunLock) -> io::Result<()> {
    std::fs::remove_file(path)?;
    let _ = std::fs::remove_file(path.with_extension("done"));
    lock.remove_file();
    Ok(())
}

// ---- what to write --------------------------------------------------------------------------------

/// One note the run writes: the exact bytes, where they go, and the line that lists it.
#[derive(Clone, Debug)]
pub struct NewNote {
    pub path: PathBuf,
    pub text: String,
    /// The same note as the plan made it from the source's lines. Step 5 compares the file with
    /// this: in the program it is the same text as `text`; a writer that wrote anything else is
    /// caught here.
    pub from_source: String,
    pub title: String,
    /// The note's path as the library file links it: relative to the library when it is inside.
    pub link_path: PathBuf,
    pub sections: Vec<String>,
    pub ranges: Vec<(usize, usize)>,
    pub heading_shift: u8,
    pub title_added: bool,
    /// The file was there with these bytes when the plan was made (3.9).
    pub already: bool,
}

/// One picture the run copies.
#[derive(Clone, Debug)]
pub struct NewPicture {
    pub source: PathBuf,
    /// The folder it goes in; its name is made from the source's own name.
    pub folder: PathBuf,
}

/// Everything a write does, worked out before step 1.
#[derive(Clone, Debug)]
pub struct Request {
    pub library: PathBuf,
    pub source: PathBuf,
    pub instruction: String,
    pub sent: Option<Sent>,
    pub group: Group,
    /// The folders to make, parents first, all of them inside the library or the group's folder.
    pub folders: Vec<PathBuf>,
    pub notes: Vec<NewNote>,
    pub pictures: Vec<NewPicture>,
}

/// A link as the library file holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub path: PathBuf,
    pub title: String,
    pub sections: Vec<String>,
    pub line: String,
}

impl Link {
    pub fn new(note: &NewNote) -> Link {
        Link {
            path: note.link_path.clone(),
            title: note.title.clone(),
            sections: note.sections.clone(),
            line: library::link_line(&note.title, &note.link_path),
        }
    }
}

/// A link undo takes out: the line as it was recorded, so a line the owner edited is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkRemoval {
    pub path: PathBuf,
    pub sections: Vec<String>,
    pub line: String,
}

/// What the notes and the library write through: the window's own gate, which refuses a library
/// file that is open with unsaved changes, re-reads it, checks the result and writes it at once.
pub trait Gate {
    /// Adds every link of one library file in one atomic write.
    fn add_links(&mut self, file: &Path, links: &[Link]) -> Result<(), String>;

    /// [`Gate::add_links`], and what that add read and wrote ([`LinksAdded`]) when the gate
    /// says so: the record then keeps the text the add really started from, so undo gives the
    /// file back as it was just before the add, a change another editor made between the
    /// run's own read and the add included (review of toolkit #369, finding 8). The trait's
    /// own does the add and says nothing (`None`): the record then keeps the text it read just
    /// before, only when no text that differs from it by a final line end would give the same
    /// add ([`text_before_add`]).
    fn add_links_read(
        &mut self,
        file: &Path,
        links: &[Link],
    ) -> Result<Option<LinksAdded>, String> {
        self.add_links(file, links).map(|()| None)
    }

    /// Takes every removal out of one library file in one atomic write, and then the section
    /// headings the run wrote that have nothing under them. Return an error only when no
    /// removal was written.
    fn remove_links(
        &mut self,
        file: &Path,
        links: &[LinkRemoval],
        headings: &[Vec<String>],
    ) -> Result<(), String>;

    /// [`Gate::remove_links`] for a library file whose add the record holds (`added`). A gate
    /// that composes with [`with_removals_added`] gives the file back byte for byte while it
    /// still holds what the add wrote (review of the audit 4 fixes, S3); one that does not takes
    /// the lines out as `remove_links` does.
    fn remove_links_added(
        &mut self,
        file: &Path,
        links: &[LinkRemoval],
        headings: &[Vec<String>],
        added: &Added,
    ) -> Result<(), String> {
        let _ = added;
        self.remove_links(file, links, headings)
    }

    /// Takes out approved links using the receipt's expected group digest. The gate must
    /// use the text it reads for the actual write and pass it to [`with_removals_verified`]. A changed
    /// file must return an error before writing. An error leaves the removal uncommitted.
    /// The default refuses so that a gate using
    /// ordinary link removal cannot perform a verified unlink.
    fn remove_links_verified(
        &mut self,
        _file: &Path,
        _links: &[LinkRemoval],
        _headings: &[Vec<String>],
        _added: &Added,
    ) -> Result<(), String> {
        Err("This editor does not support verified link removal.".to_string())
    }
}

/// What one add of links read and wrote ([`Gate::add_links_read`]): the library file's text the
/// add started from and the text it wrote, both whole. A byte order mark at the start of either
/// is not counted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinksAdded {
    pub before: String,
    pub after: String,
}

/// Adds `links` to `file` through `gate`, and gives the file's text from before the add that
/// the record may keep for undo ([`Record::keep_added`]), or `None` when there is none it can
/// trust. With the gate's own word ([`Gate::add_links_read`]) that is the text the add read,
/// when what it wrote is that text with exactly these links added. Without it, the text read
/// here just before the add, when no text that differs from it by a final line end would give
/// the same add: the library's writer smooths that difference over, so a line end another
/// editor added or took between this read and the add would otherwise be undone with the run.
fn add_through(gate: &mut dyn Gate, file: &Path, links: &[Link]) -> Result<Option<String>, String> {
    add_reading(gate, file, links).map(|added| added.kept)
}

/// What [`add_reading`] knows of the text an add started from.
struct AddRead {
    /// The text the record may keep for undo ([`add_through`]'s answer).
    kept: Option<String>,
    /// The text the add started from, as near as can be known, for the section headings it
    /// had: the gate's own word, or the text read just before the gate was asked. `None` when
    /// the file could not be read.
    started: Option<String>,
}

/// [`add_through`], with the text the headings the run wrote are judged by (review of toolkit
/// #371, finding 8): the text the gate says its add read, or the text read here just before the
/// gate was asked, never a read made earlier, which another editor's heading added in between
/// would make the run's own.
fn add_reading(gate: &mut dyn Gate, file: &Path, links: &[Link]) -> Result<AddRead, String> {
    let read = library_text_of(file);
    let strip = |t: String| match t.strip_prefix('\u{FEFF}') {
        Some(rest) => rest.to_string(),
        None => t,
    };
    Ok(match gate.add_links_read(file, links)? {
        Some(seen) => {
            let (before, after) = (strip(seen.before), strip(seen.after));
            AddRead {
                kept: (with_links_added(&before, links) == after).then(|| before.clone()),
                started: Some(before),
            }
        }
        None => AddRead {
            kept: read.clone().filter(|before| text_before_add(before, links)),
            started: read,
        },
    })
}

/// The section headings `links` need that the library file's text `before` does not have, as
/// heading paths from the outermost, each once and in the order first needed, leaving out those
/// `known` names: the headings an add of `links` to `before` writes, which are the run's own
/// for undo. `base` is the library file's folder. No text known gives every heading the links
/// need.
fn headings_added(
    before: Option<&str>,
    base: &Path,
    links: &[Link],
    known: &[Vec<String>],
) -> Vec<Vec<String>> {
    let parsed = before.map(|text| library::parse(text, base));
    let mut added: Vec<Vec<String>> = Vec::new();
    for link in links {
        for n in 1..=link.sections.len() {
            let path: Vec<String> = link.sections[..n].to_vec();
            let had = parsed
                .as_ref()
                .is_some_and(|p| p.sections.iter().any(|s| sections_eq(s, &path)));
            if !had
                && !added.iter().any(|s| sections_eq(s, &path))
                && !known.iter().any(|s| sections_eq(s, &path))
            {
                added.push(path);
            }
        }
    }
    added
}

/// Whether `before` is the only text, among it and the texts that differ from it by a final
/// line end or by one blank line beside a place the add wrote, that adding `links` turns into
/// what it turns `before` into ([`add_through`]). The library's writer puts a blank line
/// between a note and a heading when there is none, so a blank line another editor added or
/// took there between this read and the add gives the same add (review of toolkit #371,
/// finding 8); without the gate's word, the text read cannot be told from that one.
fn text_before_add(before: &str, links: &[Link]) -> bool {
    let added = with_links_added(before, links);
    let mut others = vec![format!("{before}\n"), format!("{before}\r\n")];
    if let Some(less) = before
        .strip_suffix("\r\n")
        .or_else(|| before.strip_suffix('\n'))
    {
        others.push(less.to_string());
    }
    others.extend(blank_line_variants(before, &added));
    !others
        .iter()
        .any(|other| other != before && with_links_added(other, links) == added)
}

/// The texts that differ from `before` by one blank line put in or taken out beside a place
/// where `added` (an add to `before`, which only puts lines in) has lines `before` does not:
/// within a line of each such place. Line ends are kept as `before` writes them.
fn blank_line_variants(before: &str, added: &str) -> Vec<String> {
    let pieces: Vec<&str> = before.split_inclusive('\n').collect();
    let line = |piece: &str| piece.trim_end_matches(['\r', '\n']).to_string();
    let old: Vec<String> = pieces.iter().map(|p| line(p)).collect();
    let new: Vec<String> = added.split_inclusive('\n').map(line).collect();
    // Where the add put lines in, as places between `before`'s lines.
    let mut places: Vec<usize> = Vec::new();
    let (mut i, mut j) = (0, 0);
    while j < new.len() {
        if i < old.len() && old[i] == new[j] {
            i += 1;
        } else if places.last() != Some(&i) {
            places.push(i);
        }
        j += 1;
    }
    let eol = if before.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let ended = before.is_empty() || before.ends_with('\n');
    let mut variants: Vec<String> = Vec::new();
    for &place in &places {
        for at in place.saturating_sub(1)..=(place + 1).min(pieces.len()) {
            // A blank line put in before the line `at` (at the end only after a line end).
            if at < pieces.len() || ended {
                let mut text: String = pieces[..at].concat();
                text.push_str(eol);
                text.push_str(&pieces[at..].concat());
                variants.push(text);
            }
            // The blank line `at` taken out.
            if old.get(at).is_some_and(|l| l.trim().is_empty()) {
                let mut text: String = pieces[..at].concat();
                text.push_str(&pieces[at + 1..].concat());
                variants.push(text);
            }
        }
    }
    variants
}

/// Why one file was left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub path: PathBuf,
    pub why: String,
}

impl Failure {
    fn new(path: &Path, why: impl Into<String>) -> Failure {
        Failure {
            path: path.to_path_buf(),
            why: why.into(),
        }
    }
}

/// What a write did.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub record: Option<Record>,
    pub record_path: Option<PathBuf>,
    /// Step 1 failed: nothing at all was done.
    pub start_error: Option<String>,
    pub notes_written: Vec<PathBuf>,
    pub notes_present: Vec<PathBuf>,
    pub pictures_written: Vec<PathBuf>,
    pub note_failures: Vec<Failure>,
    pub picture_failures: Vec<Failure>,
    pub check_failures: Vec<Failure>,
    pub folder_failures: Vec<Failure>,
    /// The group's library file could not be made.
    pub group_failure: Option<Failure>,
    /// The library files that could not be updated, and why.
    pub link_failures: Vec<Failure>,
    /// The library files that were.
    pub linked: Vec<PathBuf>,
    /// Step 7 was reached.
    pub closed: bool,
    pub close_error: Option<String>,
}

impl Report {
    /// How many notes are on disk: written now, or there already.
    pub fn notes(&self) -> usize {
        self.notes_written.len() + self.notes_present.len()
    }

    /// Whether the run counts as done, even with a file or two left out.
    pub fn state(&self) -> Option<State> {
        self.record.as_ref().map(|r| r.state)
    }
}

// ---- the write -----------------------------------------------------------------------------------

/// Splits `req` into its files, in the order of 4.3, with the clock read now.
pub fn write(req: &Request, gate: &mut dyn Gate) -> Report {
    let (secs, started) = now_utc();
    write_at(req, gate, secs, &started)
}

/// [`write`] with the clock given, so a test can know the record's name.
pub fn write_at(req: &Request, gate: &mut dyn Gate, secs: u64, started: &str) -> Report {
    write_of(req, Kind::Split, gate, secs, started)
}

/// A text file's Markdown note (5.8): the same order of 4.3, with [`Kind::Markdown`] in the
/// record. Its notes hold the text a model wrote, not line ranges of the source, so the caller
/// composes each note and passes the same text as [`NewNote::from_source`]; the source is read for
/// its digest and never written. Undo takes the note and its line out as it does for a split.
pub fn write_note(req: &Request, gate: &mut dyn Gate) -> Report {
    let (secs, started) = now_utc();
    write_of(req, Kind::Markdown, gate, secs, &started)
}

fn write_of(req: &Request, kind: Kind, gate: &mut dyn Gate, secs: u64, started: &str) -> Report {
    let mut report = Report::default();
    // The source as it is now: its length and digest go in the record, and step 8 compares the
    // file with them before it would move it anywhere.
    let source = match crate::files::read_bounded(&req.source, DIGEST_MAX_BYTES as usize) {
        Ok(bytes) => Source {
            path: req.source.clone(),
            len: bytes.len() as u64,
            sha256: crate::update::sha256_hex(&bytes),
            recycled: false,
        },
        Err(e) => {
            report.start_error = Some(format!("The run could not start: {e}"));
            return report;
        }
    };
    if let Some(why) = outside(req) {
        report.start_error = Some(format!("The run could not start: {why}"));
        return report;
    }
    // 1. The record, state "writing", holding the whole plan. No folder and no group file is
    // marked as made by this run until it was made. A note whose name is free now is marked as
    // the run's before it is written, so that a run that dies while it writes its notes leaves a
    // record that owns them (audit 4, A F9 and W5): undo removes such a note only while it holds,
    // byte for byte, the text this run planned for it, and never a note it finds missing. Step 4
    // puts the mark right for every note once it knows, and the record is written again after
    // step 5.
    let mut record = planned(req, kind, secs, started, source);
    let (record_path, lock) = match record.create_locked(&req.library) {
        Ok(created) => created,
        Err(e) => {
            report.start_error = Some(format!("The run could not start: {e}"));
            return report;
        }
    };
    report.record_path = Some(record_path.clone());
    record.note_done_locked(&record_path, "started", &lock);

    // 2. Folders. A folder that cannot be made fails the notes that needed it, at 4.
    for folder in &req.folders {
        if !inside_any(folder, req) {
            report.folder_failures.push(Failure::new(
                folder,
                "it is outside the library and the group's folder",
            ));
            continue;
        }
        // The folders that are not there yet, deepest first: the ones this run makes. A folder
        // that was there is never in the record, so undo never removes it.
        let mut missing: Vec<PathBuf> = Vec::new();
        let mut at = Some(folder.as_path());
        while let Some(dir) = at {
            if dir.symlink_metadata().is_ok() || !inside_any(dir, req) {
                break;
            }
            missing.push(dir.to_path_buf());
            at = dir.parent();
        }
        let made = std::fs::create_dir_all(folder);
        for dir in missing.into_iter().rev() {
            if dir.is_dir() && !record.folders.iter().any(|f| same_path(f, &dir)) {
                record.folders.push(dir);
            }
        }
        if let Err(e) = made {
            report
                .folder_failures
                .push(Failure::new(folder, e.to_string()));
        }
    }

    // 3. Pictures: each copied to a new file, never over one.
    for picture in &req.pictures {
        let bytes = match crate::files::read_bounded(&picture.source, DIGEST_MAX_BYTES as usize) {
            Ok(bytes) => bytes,
            Err(e) => {
                report
                    .picture_failures
                    .push(Failure::new(&picture.source, e.to_string()));
                continue;
            }
        };
        let stem = picture
            .source
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "picture".to_string());
        let ext = picture
            .source
            .extension()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        match create_copy(&picture.folder, &stem, &ext, &bytes) {
            Ok((path, true)) => {
                record.pictures.push(PictureRec {
                    path: path.clone(),
                    created: true,
                    sha256: crate::update::sha256_hex(&bytes),
                    original: None,
                    original_sha256: String::new(),
                });
                report.pictures_written.push(path.clone());
                record.note_done_locked(&record_path, &format!("picture {path:?}"), &lock);
            }
            Ok((path, false)) => {
                // The same bytes are already there: the picture counts as copied, and the file
                // is not written again. It is not this run's file, so undo leaves it.
                record.pictures.push(PictureRec {
                    path: path.clone(),
                    created: false,
                    sha256: crate::update::sha256_hex(&bytes),
                    original: None,
                    original_sha256: String::new(),
                });
                report.pictures_written.push(path);
            }
            Err(e) => {
                report
                    .picture_failures
                    .push(Failure::new(&picture.source, e.to_string()));
            }
        }
    }

    // The folders and the pictures are the run's from here on: a run that dies while it writes
    // its notes leaves a record that owns them too (audit 4, W5).
    if !record.folders.is_empty() || !record.pictures.is_empty() {
        let _ = record.close_locked(&record_path, &req.library, &lock);
    }
    if dies_at("before the notes") {
        return report;
    }

    // 4. Notes: each created at the name the plan gave it, never over a file. A note is the
    // run's only when this write made it; step 1's mark is put right for every other one.
    let mut written: Vec<usize> = Vec::new();
    for (i, note) in req.notes.iter().enumerate() {
        if let Some(rec) = record.notes.get_mut(i) {
            rec.created = false;
        }
        if !inside_any(&note.path, req) {
            report.note_failures.push(Failure::new(
                &note.path,
                "it is outside the library and the group's folder",
            ));
            continue;
        }
        match create_new(&note.path, note.text.as_bytes()) {
            Ok(()) => {
                written.push(i);
                if let Some(rec) = record.notes.get_mut(i) {
                    rec.created = true;
                }
                report.notes_written.push(note.path.clone());
                record.note_done_locked(
                    &record_path,
                    &format!("note {}", shown(&note.path)),
                    &lock,
                );
                if dies_at("after a note") {
                    return report;
                }
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                // 3.9: the same name with the same bytes is the note, already there. A file
                // with other bytes is never touched, and the note is reported.
                let present = match crate::files::read_bounded(&note.path, note.text.len()) {
                    Err(e) if e.kind() == io::ErrorKind::FileTooLarge => Ok(false),
                    result => result.map(|bytes| bytes == note.text.as_bytes()),
                };
                match present {
                    Ok(true) => {
                        written.push(i);
                        report.notes_present.push(note.path.clone());
                    }
                    Ok(false) => report.note_failures.push(Failure::new(
                        &note.path,
                        "a file of that name is there with other contents",
                    )),
                    Err(e) => report
                        .note_failures
                        .push(Failure::new(&note.path, e.to_string())),
                }
            }
            Err(e) => report
                .note_failures
                .push(Failure::new(&note.path, e.to_string())),
        }
    }

    // 5. The read-back: each note read again and compared with the lines it was made from. A
    // note that does not read back is neither linked nor counted, and stops the Recycle Bin
    // step ([`recycle_source`]).
    let mut sound: Vec<usize> = Vec::new();
    for &i in &written {
        let note = &req.notes[i];
        match verify(&note.path, &note.from_source) {
            Ok(()) => sound.push(i),
            Err(why) => {
                report.check_failures.push(Failure::new(&note.path, why));
                record.note_done_locked(
                    &record_path,
                    &format!("check failed {}", shown(&note.path)),
                    &lock,
                );
            }
        }
    }

    // What the run has made so far goes into the record now, before any library file is touched:
    // a run that stops after this point can be undone, and undo knows exactly which folders and
    // notes are its own. A failure to write it again is reported by step 7, which tries once more.
    let _ = record.close_locked(&record_path, &req.library, &lock);

    // 6. The library: the group's file, then each file's links in one atomic write.
    if !sound.is_empty() {
        let group_ready = if req.group.created {
            match create_group(req) {
                Ok(()) => {
                    record.group.created = true;
                    let _ = record.close_locked(&record_path, &req.library, &lock);
                    record.note_done_locked(
                        &record_path,
                        &format!("group {}", shown(&req.group.file)),
                        &lock,
                    );
                    true
                }
                Err(e) => {
                    report.group_failure = Some(Failure::new(&req.group.file, e.to_string()));
                    false
                }
            }
        } else {
            true
        };
        if group_ready {
            let links: Vec<Link> = sound.iter().map(|&i| Link::new(&req.notes[i])).collect();
            // The headings the file does not have yet are the run's own, for undo: judged by
            // the text the add started from, not by a read before it (review of toolkit #371,
            // finding 8).
            let base = req
                .group
                .file
                .parent()
                .unwrap_or(Path::new(""))
                .to_path_buf();
            match add_reading(gate, &req.group.file, &links) {
                Ok(read) => {
                    record.sections_added =
                        headings_added(read.started.as_deref(), &base, &links, &[]);
                    record.keep_added(&req.group.file, read.kept, &links, &req.library);
                    report.linked.push(req.group.file.clone());
                    record.note_done_locked(
                        &record_path,
                        &format!("links {} in {}", links.len(), shown(&req.group.file)),
                        &lock,
                    );
                }
                Err(why) => report
                    .link_failures
                    .push(Failure::new(&req.group.file, why)),
            }
        }
    }

    // 7. The record is closed. A run that could not update a library file says so.
    record.state = if report.link_failures.is_empty() && report.group_failure.is_none() {
        State::Done
    } else {
        State::LinksPending
    };
    match record.close_locked(&record_path, &req.library, &lock) {
        Ok(()) => {
            report.closed = true;
            record.note_done_locked(&record_path, record.state.as_str(), &lock);
        }
        Err(e) => report.close_error = Some(e.to_string()),
    }
    // What the run wrote, when it knows: the notes that were sound and linked keep the digest
    // of their bytes; a note that failed keeps the digest it was planned with.
    if report.closed {
        prune(&req.library, secs);
    }
    report.record = Some(record);
    report
}

#[cfg(test)]
thread_local! {
    /// The step a test makes [`write_of`] stop at, as a process that died there would: what is
    /// on disk then is what a crash leaves.
    static DIES_AT: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// What a test does to a file just before [`digest_of`] reads it.
#[cfg(test)]
pub(crate) type DigestHook = Box<dyn FnMut(&Path)>;

#[cfg(test)]
thread_local! {
    /// What a test does to a file just before [`digest_of`] reads it: another program changing
    /// it between two reads.
    pub(crate) static BEFORE_DIGEST: std::cell::RefCell<Option<DigestHook>> =
        const { std::cell::RefCell::new(None) };
    /// A test's moment inside [`Record::write_parts_source`], after the outcome is saved and
    /// before the source is cut: what another window's undo might try just then.
    pub(crate) static BEFORE_PARTS_SOURCE: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
    static BEFORE_RUN_LOCK: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
    static AFTER_RUN_UNLOCK: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

/// Whether a test asked [`write_of`] to stop at `step`; never in a build of the program.
fn dies_at(step: &str) -> bool {
    #[cfg(test)]
    {
        DIES_AT.with(|d| d.get() == Some(step))
    }
    #[cfg(not(test))]
    {
        let _ = step;
        false
    }
}

/// Step 1's record of a write: the whole plan, state "writing", with every note whose name is
/// free now marked as the run's ([`write_of`] puts the marks right as it writes).
fn planned(req: &Request, kind: Kind, secs: u64, started: &str, source: Source) -> Record {
    Record {
        version: RECORD_VERSION,
        kind,
        started: started.to_string(),
        started_secs: secs,
        state: State::Writing,
        instruction: req.instruction.clone(),
        sent: req.sent.clone(),
        source,
        group: Group {
            created: false,
            ..req.group.clone()
        },
        folders: Vec::new(),
        notes: req
            .notes
            .iter()
            .map(|n| NoteRec {
                path: n.path.clone(),
                created: n.path.symlink_metadata().is_err(),
                // The digest of the bytes this note will hold, known before they are written.
                sha256: crate::update::sha256_hex(n.text.as_bytes()),
                ranges: n.ranges.clone(),
                heading_shift: n.heading_shift,
                title_added: n.title_added,
                sections: n.sections.clone(),
                line: library::link_line(&n.title, &n.link_path),
            })
            .collect(),
        pictures: Vec::new(),
        sections_added: Vec::new(),
        moved: None,
        originals: Vec::new(),
        added: Vec::new(),
        copied: Vec::new(),
        removed: Vec::new(),
    }
}

/// The text a note must hold, read from disk; `Err` says it does not read back the same.
pub fn verify(path: &Path, expected: &str) -> Result<(), String> {
    let bytes = crate::files::read_bounded(path, expected.len()).map_err(|e| {
        if e.kind() == io::ErrorKind::FileTooLarge {
            "does not read back the same".to_string()
        } else {
            e.to_string()
        }
    })?;
    if bytes == expected.as_bytes() {
        Ok(())
    } else {
        Err("does not read back the same".to_string())
    }
}

/// Writes `bytes` as `stem.ext`, or `stem 2.ext` when that is taken, and never over a file. The
/// second value is false when a file with exactly these bytes was there already.
fn create_copy(folder: &Path, stem: &str, ext: &str, bytes: &[u8]) -> io::Result<(PathBuf, bool)> {
    for n in 1..=999 {
        let name = if ext.is_empty() {
            if n == 1 {
                stem.to_string()
            } else {
                format!("{stem} {n}")
            }
        } else if n == 1 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem} {n}.{ext}")
        };
        let path = folder.join(name);
        match create_new(&path, bytes) {
            Ok(()) => return Ok((path, true)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                if crate::files::read_bounded(&path, bytes.len()).is_ok_and(|old| old == bytes) {
                    return Ok((path, false));
                }
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "every name for it is taken",
    ))
}

/// Makes the group's library file, refusing when the library already holds as many library files
/// as the reader takes. The file is created exclusively: an existing file is never replaced.
fn create_group(req: &Request) -> io::Result<()> {
    let _library_lock = library::LibraryLock::try_acquire(&req.library)?;
    if let Ok(entries) = std::fs::read_dir(&req.library) {
        let count = entries
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.path()
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("md"))
            })
            .count();
        if count >= library::MAX_FILES {
            return Err(io::Error::other(format!(
                "The library already has {} files.",
                library::MAX_FILES
            )));
        }
    }
    let name = req.group.name.trim();
    let text = group_text(&req.group, &req.library)
        .ok_or_else(|| io::Error::other("the group has no name"))?;
    let read = library::parse(&text, &req.library);
    if read.name.as_deref() != Some(name) || read.home.is_none() {
        return Err(io::Error::other(
            "the file would not read back as its notes",
        ));
    }
    create_new(&req.group.file, text.as_bytes())
}

/// The text [`create_group`] makes a group's library file with: its heading and its `home:`
/// line. `None` when the group names no folder. Undo works it out again from the record to
/// tell the file the run made from one the owner has written in since.
fn group_text(group: &Group, library: &Path) -> Option<String> {
    let name = group.name.trim();
    let home = written_home(&group.home, library);
    library::set_group_home(&format!("# {name}\n"), &home)
}

/// A folder as a library file writes it: relative to the library when it is inside it, so the
/// library can be moved as a whole.
fn written_home(home: &Path, library: &Path) -> PathBuf {
    match home.strip_prefix(library) {
        Ok(inside) if !inside.as_os_str().is_empty() => inside.to_path_buf(),
        _ => home.to_path_buf(),
    }
}

impl Group {
    /// The name the library file is made from: its file name without `.md`.
    pub fn file_stem(&self) -> String {
        self.file
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

pub(crate) fn shown(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Whether `path` is in the library folder or in the group's folder. Nothing is written outside
/// those, and undo removes nothing outside them either: the one rule, in one place.
///
/// No library folder, or no home, is nothing: an empty path is not a folder that holds
/// everything. A path is compared as the disk compares names (part by part, in the platform's
/// case), after the disk has been asked where its links lead.
pub(crate) fn inside(library: &Path, home: &Path, path: &Path) -> bool {
    if library.as_os_str().is_empty() {
        return false;
    }
    // Compared in one spelling, whatever their length (audit 4, N2).
    let path = crate::paths::comparable(path);
    let library = crate::paths::comparable(library);
    if under(&path, &library) && !same_path(&path, &library) {
        return true;
    }
    if home.as_os_str().is_empty() {
        return false;
    }
    under(&path, &crate::paths::comparable(home))
}

/// Whether `path` is `base` or lies below it, part by part, with the case rule of
/// [`same_path`]. No disk is asked.
pub(crate) fn under(path: &Path, base: &Path) -> bool {
    let mut parts = path.components();
    base.components().all(|b| {
        parts
            .next()
            .is_some_and(|p| same_path(Path::new(p.as_os_str()), Path::new(b.as_os_str())))
    })
}

/// [`inside`] for a request's two folders.
fn inside_any(path: &Path, req: &Request) -> bool {
    inside(&req.library, &req.group.home, path)
}

/// Why the request must not be written, or `None`.
fn outside(req: &Request) -> Option<String> {
    for folder in &req.folders {
        if !inside_any(folder, req) {
            return Some(format!(
                "{} is outside the library and the group's folder.",
                folder.display()
            ));
        }
    }
    for note in &req.notes {
        if !inside_any(&note.path, req) {
            return Some(format!(
                "{} is outside the library and the group's folder.",
                note.path.display()
            ));
        }
    }
    for picture in &req.pictures {
        if !inside_any(&picture.folder, req) {
            return Some(format!(
                "{} is outside the library and the group's folder.",
                picture.folder.display()
            ));
        }
    }
    // The group's file is a library file: a `.md` directly in the library folder, whatever the
    // home is. A home that is the library folder itself waived the check before (audit 4, N1).
    let library_file = Reach {
        library: req.library.clone(),
        home: None,
    }
    .is_library_file(&req.group.file);
    if !library_file {
        return Some(format!(
            "{} is outside the library folder.",
            req.group.file.display()
        ));
    }
    None
}

/// The library text with every link added, in the order given, one call of the library's own
/// writer per link. A note under no section goes in the group's own notes, before the first
/// section heading; those are written first, so a heading another link makes is made below them.
/// Undo removes them in the reverse order.
pub fn with_links_added(text: &str, links: &[Link]) -> String {
    let mut out = text.to_string();
    let mut ordered: Vec<&Link> = links.iter().filter(|l| l.sections.is_empty()).collect();
    ordered.extend(links.iter().filter(|l| !l.sections.is_empty()));
    for link in ordered {
        out = library::add_note_in_group(&out, &link.sections, &link.title, &link.path);
    }
    out
}

/// Whether `new` is exactly `old`'s notes plus `links`, each under its section: the check step 6
/// makes before an atomic write. A count is not enough. `base` resolves a link's written path the
/// way the library file does.
pub fn check_links_added(old: &Parsed, new: &Parsed, links: &[Link], base: &Path) -> bool {
    let same = |e: &library::Entry, l: &Link| {
        let target = link_target(&l.path, base);
        same_path(&e.path, &target)
            && sections_eq(&e.sections, &l.sections)
            && e.title.trim() == l.title.trim().replace(['[', ']'], "").trim()
    };
    if new.entries.len() != old.entries.len() + links.len() {
        return false;
    }
    // Every note the file had is still there, once per occurrence.
    let mut left: Vec<&library::Entry> = new.entries.iter().collect();
    for e in &old.entries {
        let at = left.iter().position(|n| {
            same_path(&n.path, &e.path) && n.sections == e.sections && n.title == e.title
        });
        match at {
            Some(i) => {
                left.remove(i);
            }
            None => return false,
        }
    }
    // And each planned link is among what is left, under its section.
    for l in links {
        let at = left.iter().position(|n| same(n, l));
        match at {
            Some(i) => {
                left.remove(i);
            }
            None => return false,
        }
    }
    left.is_empty()
}

/// The library text with every recorded link taken out: only a line that is still exactly the
/// recorded line under the recorded section goes. `None` when not one of them was found.
pub fn with_links_removed(text: &str, links: &[LinkRemoval], base: &Path) -> Option<String> {
    let mut out = text.to_string();
    let mut removed = false;
    for link in links {
        let parsed = library::parse(&out, base);
        let target = link_target(&link.path, base);
        let at = parsed.entries.iter().find(|e| {
            same_file(&e.path, &target)
                && sections_eq(&e.sections, &link.sections)
                && out
                    .lines()
                    .nth(e.line.saturating_sub(1))
                    .is_some_and(|line| line.trim_end() == link.line.trim_end())
        });
        if let Some(e) = at
            && let Some(new) = library::remove_note(&out, e.line)
        {
            out = new;
            removed = true;
        }
    }
    removed.then_some(out)
}

/// Whether `new` is `old` without exactly the removals: the check step 2 of undo makes.
pub fn check_links_removed(
    old: &Parsed,
    new: &Parsed,
    removals: &[LinkRemoval],
    base: &Path,
) -> bool {
    if new.entries.len() + removals.len() != old.entries.len() {
        return false;
    }
    let mut left: Vec<&library::Entry> = old.entries.iter().collect();
    for e in &new.entries {
        let at = left.iter().position(|n| {
            same_path(&n.path, &e.path) && n.sections == e.sections && n.title == e.title
        });
        match at {
            Some(i) => {
                left.remove(i);
            }
            None => return false,
        }
    }
    // What is left is the removals, each of them, under its section.
    for l in removals {
        let target = link_target(&l.path, base);
        let at = left
            .iter()
            .position(|n| same_file(&n.path, &target) && sections_eq(&n.sections, &l.sections));
        match at {
            Some(i) => {
                left.remove(i);
            }
            None => return false,
        }
    }
    left.is_empty()
}

/// The library text with the section headings the run wrote taken out, when nothing is under
/// them: deepest first, and only a heading whose path and place are still there.
///
/// "Nothing under it" means no note under it or under a heading inside it, and no line of
/// anything else before the next heading of its level or above (or the end of the file): a
/// sub-heading, a paragraph or a list of the owner's keeps the heading, so what they wrote is not
/// left under the section before it (audit 3, C6; audit 4, A F5).
pub fn with_headings_removed(text: &str, headings: &[Vec<String>], base: &Path) -> Option<String> {
    let mut out = text.to_string();
    let mut changed = false;
    let mut ordered = headings.to_vec();
    ordered.sort_by_key(|h| std::cmp::Reverse(h.len()));
    for heading in ordered {
        let parsed = library::parse(&out, base);
        let under = parsed
            .entries
            .iter()
            .any(|e| sections_eq(&e.sections[..e.sections.len().min(heading.len())], &heading));
        if under {
            continue;
        }
        let Some(line) = library::section_line(&out, &heading) else {
            continue;
        };
        let Some(text_line) = out.lines().nth(line.saturating_sub(1)) else {
            continue;
        };
        let Some(level) = atx_level(text_line) else {
            continue;
        };
        let owned = out
            .lines()
            .skip(line)
            .find(|l| !l.trim().is_empty())
            .is_some_and(|next| atx_level(next).is_none_or(|l| l > level));
        if owned {
            continue;
        }
        let mut lines: Vec<&str> = out.lines().collect();
        if line == 0 || line > lines.len() {
            continue;
        }
        lines.remove(line - 1);
        // The file's own line ending, found the way `crate::library`'s writers find it,
        // so a CRLF file stays CRLF and a file that ended with no newline keeps none.
        let eol = if out.contains("\r\n") { "\r\n" } else { "\n" };
        let mut new = lines.join(eol);
        if out.ends_with('\n') {
            new.push_str(eol);
        }
        out = new;
        changed = true;
    }
    changed.then_some(out)
}

/// The level of an ATX heading line (`## Tokyo` is 2), the way Markdown reads one: at most three
/// spaces before one to six `#`, then a space or the end of the line.
fn atx_level(line: &str) -> Option<usize> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let hashes = rest.len() - rest.trim_start_matches('#').len();
    let after = &rest[hashes..];
    ((1..=6).contains(&hashes) && (after.is_empty() || after.starts_with([' ', '\t'])))
        .then_some(hashes)
}

pub(crate) fn sections_eq(a: &[String], b: &[String]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| x.trim().eq_ignore_ascii_case(y.trim()))
}

/// A link's path as the library file resolves it.
pub(crate) fn link_target(path: &Path, base: &Path) -> PathBuf {
    resolved(&path.to_string_lossy(), base)
}

// ---- step 8: the original in the Recycle Bin (5.4) ----------------------------------------------

/// What puts a file in the Recycle Bin. The application's is the system's bin
/// (`mdshared_ui::platform::recycle`, behind its feature `recycle`); a test's records the call
/// and touches no bin.
pub trait Bin {
    /// Puts the file at `path` in the bin; `Err` says why it did not go, and it is then where it
    /// was.
    fn recycle(&mut self, path: &Path) -> Result<(), String>;

    /// Whether undo may write the file at `path` again (a note a move rewrote): `Err` says why
    /// not, and it is then kept as it is. The default lets every file be written; the
    /// application's refuses one a tab holds with changes not saved (Fable's review of C2, 3).
    fn may_write(&mut self, path: &Path) -> Result<(), String> {
        let _ = path;
        Ok(())
    }

    /// Whether [`Bin::recycle`] removes the file for good, rather than putting it where it can
    /// be taken back from. Undo hands such a bin no note and no picture: it asks
    /// [`Bin::may_remove`], and then removes the file itself, through the handle it reads the
    /// file by, so the file removed is the one whose bytes it checked and not one an editor
    /// saved over it in between (review finding C8). For a record with no signature it does so
    /// only inside the library folder, and keeps the others (OH2). The default is `false`;
    /// [`Delete`] says `true`.
    fn removes_for_good(&self) -> bool {
        false
    }

    /// Whether every file [`Bin::recycle`] takes can be taken back from where it goes: the
    /// system's Recycle Bin, which refuses a file where it has no bin rather than delete it.
    /// For a record with no signature undo hands a file outside the library folder (in the
    /// folder a group's library file names) only to a bin that says so; with any other bin the
    /// file is kept, with the reason in `bin_failures` (review finding C10). Files inside the
    /// library folder, and every file of a signed record, go to the bin as before, whatever
    /// this says.
    ///
    /// The default is `false`, so a bin of an application that does not know of this method
    /// is taken as one that may delete: a file of an unsigned record outside the library is
    /// then kept where, before this method, it was handed to the bin. An application whose bin
    /// is the system's Recycle Bin says `true` to have those files recycled again. [`Delete`]
    /// says `false`.
    fn recoverable(&self) -> bool {
        false
    }

    /// Whether undo may remove the file at `path` in place of a bin that removes for good
    /// ([`Bin::removes_for_good`]), which is not handed it: asked just before, and `Err` says
    /// why not, and the file is then kept and listed with the reason in `bin_failures`. This is
    /// where such a bin refuses a file it would have refused in [`Bin::recycle`] (review
    /// finding C10). The default asks [`Bin::may_write`]: a file the application would not let
    /// undo write again (one a tab holds with changes not saved) is not removed either.
    fn may_remove(&mut self, path: &Path) -> Result<(), String> {
        self.may_write(path)
    }

    /// Whether [`Bin::recycle`] would remove the file at `path` for good, though it puts other
    /// files where they can be taken back from: the system's Recycle Bin on a drive that has
    /// none. Undo then does not hand it that file: it asks [`Bin::may_remove`] and removes the
    /// file itself, through the handle it read the bytes by, as for a bin that removes for
    /// good ([`Bin::removes_for_good`]), and for a record with no signature only inside the
    /// library folder (OH2). So an application need not delete a file by its path in its own
    /// bin, where a file saved over it in between would go for good (review of mdedit #51,
    /// finding 2); its bin can then refuse ([`Bin::recycle`]'s `Err`) every file it cannot
    /// take for another reason, and undo keeps those and stays pending.
    ///
    /// Asked of each file just before it is disposed of. The default is
    /// [`Bin::removes_for_good`], so a bin that does not know of this method is used as before.
    fn removes_for_good_at(&self, path: &Path) -> bool {
        let _ = path;
        self.removes_for_good()
    }
}

/// The "bin" that removes the file: what undo did before the Recycle Bin was built (D-071), and
/// what [`undo`] still does. Undo never calls its `recycle`: it says it removes for good, so
/// undo removes each file itself, by the handle it checked the file through
/// ([`Bin::removes_for_good`]). Its `recycle` removes by path, as it always did, for a caller
/// of its own.
pub struct Delete;

impl Bin for Delete {
    fn recycle(&mut self, path: &Path) -> Result<(), String> {
        std::fs::remove_file(path).map_err(|e| e.to_string())
    }

    fn removes_for_good(&self) -> bool {
        true
    }
}

/// Step 8 of 4.3: the source of a written split goes to the Recycle Bin, last, and only when the
/// run is whole and the source is still the file that was read. Every ticked note was written or
/// was there already, read back the same and was linked; the record is closed as "done"; and the
/// source has the length and SHA-256 the record holds. Then `bin` takes it, and the record says
/// `recycled`, so undo asks for it back before it removes a note (4.5, rule 1).
///
/// `Err` is the reason in words that follow "could not be put in the Recycle Bin: ", and the
/// source is then where it was. A record that could not be written again after the bin took the
/// source is reported in `report.close_error`; undo still refuses, because the source is gone.
pub fn recycle_source(
    report: &mut Report,
    req: &Request,
    library: &Path,
    bin: &mut dyn Bin,
) -> Result<(), String> {
    let (Some(record), Some(record_path)) = (report.record.as_mut(), report.record_path.clone())
    else {
        return Err("the run did not start".to_string());
    };
    let whole = report.start_error.is_none()
        && report.note_failures.is_empty()
        && report.picture_failures.is_empty()
        && report.check_failures.is_empty()
        && report.folder_failures.is_empty()
        && report.group_failure.is_none()
        && report.link_failures.is_empty()
        && report.notes_written.len() + report.notes_present.len() == req.notes.len()
        && !req.notes.is_empty()
        && report.linked.iter().any(|f| same_path(f, &req.group.file));
    if !whole {
        return Err("not every note was written, read back and listed".to_string());
    }
    if record.kind != Kind::Split || record.state != State::Done || !report.closed {
        return Err("the run's record is not closed as done".to_string());
    }
    if !same_path(&record.source.path, &req.source) {
        return Err("the run's record names another file".to_string());
    }
    let lock = RunLock::for_write(&record_path).map_err(|e| e.to_string())?;
    record_revision(&record_path, record, library, &lock).map_err(|e| e.to_string())?;
    match source_state(&record.source) {
        SourceState::Same => {}
        SourceState::Gone => return Err("it is not where it was".to_string()),
        SourceState::Changed => {
            return Err("it has changed since the notes were cut from it".to_string());
        }
        SourceState::TooLarge => return Err("it is too large to be checked".to_string()),
    }
    bin.recycle(&record.source.path)?;
    record.source.recycled = true;
    if let Err(e) = record.close_locked(&record_path, library, &lock) {
        report.close_error = Some(e.to_string());
    }
    record.note_done_locked(&record_path, "recycled", &lock);
    Ok(())
}

/// The groups whose library files list `path` now, by their names: read from the files, as undo
/// reads them. The report says a recycled source that is itself a note "will show as missing".
pub fn listed_in(library: &Path, path: &Path) -> Vec<String> {
    let listed = list_library(library);
    let mut groups: Vec<String> = Vec::new();
    let mut seen: Vec<PathBuf> = Vec::new();
    for l in named_in(&listed, path) {
        if seen.iter().any(|f| same_path(f, &l.file)) {
            continue;
        }
        seen.push(l.file.clone());
        let name = read_regular(&l.file, library::MAX_FILE_BYTES as u64, true)
            .and_then(|bytes| library::parse(&crate::files::decode(&bytes).0, library).name)
            .unwrap_or_else(|| {
                l.file
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default()
            });
        groups.push(name);
    }
    groups
}

// ---- undo ------------------------------------------------------------------------------------------

/// What undo would do to one run, worked out from the record and the disk as they are now.
#[derive(Clone, Debug, Default)]
pub struct UndoPlan {
    /// Why undo cannot run at all.
    pub refusal: Option<String>,
    /// The links to take out, per library file.
    pub links: Vec<(PathBuf, Vec<LinkRemoval>)>,
    /// Lines that are gone already: nothing to do.
    pub links_gone: usize,
    /// Notes whose line the owner edited or moved since: the line is kept, and so is the note.
    pub links_kept: Vec<PathBuf>,
    /// Notes that stay because a library line still lists them after this run's lines are out.
    pub held: Vec<PathBuf>,
    /// Files the run found there already, with the bytes it would have written: they are linked,
    /// undo takes their lines out, and the files are not its own to remove.
    pub before: Vec<PathBuf>,
    /// The files this run wrote, with the digest they had: removed only while it matches.
    pub notes: Vec<PathBuf>,
    pub pictures: Vec<PathBuf>,
    /// Files changed since: kept, and listed.
    pub kept: Vec<PathBuf>,
    /// Notes kept after a split or copy (5.9), or destinations whose saved original a parts
    /// undo could not read.
    pub notes_kept: Vec<PathBuf>,
    /// Pictures kept, so the question can name each kind.
    pub pictures_kept: Vec<PathBuf>,
    pub gone: Vec<PathBuf>,
    /// The group's file, when the run made it.
    pub group_file: Option<PathBuf>,
    /// The folders the run made, deepest first.
    pub folders: Vec<PathBuf>,
    /// The originals that would be put back: the file still holds what the run wrote.
    pub restore: Vec<PathBuf>,
    /// Originals changed since the run: kept, and listed.
    pub restore_kept: Vec<PathBuf>,
    /// Files that are gone or could not be read. Rewrites also count already original files here
    /// for compatibility; parts runs put them in [`UndoPlan::restore_already_original`].
    pub restore_gone: usize,
    /// Files in a parts run that already hold their original bytes and need no write.
    pub restore_already_original: usize,
    /// What a "Move them in" run took away and will be put back where it was: its originals,
    /// and the library's notes whose links it changed (D-210).
    pub put_back: Vec<PathBuf>,
    /// What of it cannot be put back (a file is where an original was, a note changed since):
    /// kept, and listed.
    pub put_back_kept: Vec<PathBuf>,
    /// Copies "Copy them in" made that stay because their original is gone or changed since, so
    /// the copy may be the only one (D-217). Also in `kept`.
    pub copies_kept: Vec<PathBuf>,
    /// Notes and pictures this record marks as its own that a run started later names as its
    /// own too: this run died before it wrote them, and the later run found the names free and
    /// wrote them. They are that run's, and stay with their lines (review of the audit 4 fixes,
    /// S2).
    pub later: Vec<PathBuf>,
    /// Record files named as started in this run's second or after that could not be read
    /// (damaged, or of a later version): what their runs made is not known, so everything
    /// this run made stays, in [`UndoPlan::later`] (review of toolkit #369, finding 3).
    pub later_unread: Vec<PathBuf>,
    /// Files a run of parts rewrote (its destinations) that hold what it wrote, and that a
    /// later run made again after the owner took them away: they are that run's now, and the
    /// original is not put back over them (review of toolkit #369, finding 5). Empty for every
    /// other kind.
    pub restore_later: Vec<PathBuf>,
    /// Copies a [`Kind::Notes`] run made that stay because a note undo keeps (changed since,
    /// still listed, there before the run, a later run's) shows them: removing one would break
    /// that note's picture (plan section 10). Also in `kept`. Empty for every other kind.
    pub shown: Vec<PathBuf>,
}

impl UndoPlan {
    /// Whether anything would happen.
    pub fn acts(&self) -> bool {
        self.refusal.is_none()
            && (!self.notes.is_empty()
                || !self.pictures.is_empty()
                || !self.links.is_empty()
                || self.group_file.is_some()
                || !self.folders.is_empty()
                || !self.restore.is_empty()
                || !self.put_back.is_empty())
    }

    /// The question's sentence: what goes, and what stays.
    pub fn sentence(&self, group: &str) -> String {
        if let Some(why) = &self.refusal {
            return why.clone();
        }
        if !self.restore.is_empty()
            || !self.restore_kept.is_empty()
            || self.restore_gone > 0
            || self.restore_already_original > 0
        {
            // Each file is named where it is: a rewrite's record may name a file anywhere, so the
            // question says which (audit 4, A F8).
            let mut s = if self.restore.is_empty() {
                "Nothing of this run is left to put back.".to_string()
            } else {
                let named: Vec<String> = self
                    .restore
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect();
                format!(
                    "Puts back the original of {} this run rewrote: {}.",
                    count(self.restore.len(), "file", "files"),
                    named.join(", ")
                )
            };
            if !self.restore_kept.is_empty() {
                s.push_str(&format!(
                    " {} changed since and {} kept.",
                    count(self.restore_kept.len(), "file was", "files were"),
                    if self.restore_kept.len() == 1 {
                        "is"
                    } else {
                        "are"
                    }
                ));
            }
            if self.restore_gone > 0 {
                s.push_str(&format!(
                    " {} gone already.",
                    count(self.restore_gone, "file is", "files are")
                ));
            }
            if self.restore_already_original > 0 {
                s.push_str(&format!(
                    " {}.",
                    count(
                        self.restore_already_original,
                        "file already holds its original",
                        "files already hold their originals"
                    )
                ));
            }
            if !self.restore_later.is_empty() {
                s.push_str(&format!(
                    " {} this run rewrote {} made again by a later run and {}.",
                    count(self.restore_later.len(), "file", "files"),
                    if self.restore_later.len() == 1 {
                        "was"
                    } else {
                        "were"
                    },
                    if self.restore_later.len() == 1 {
                        "stays"
                    } else {
                        "stay"
                    }
                ));
                if self.later.is_empty() {
                    unread_sentence(self, &mut s);
                }
            }
            for note in &self.notes_kept {
                s.push_str(&format!(
                    " The saved original of {} could not be read; that note is kept.",
                    note.display()
                ));
            }
            made::sentence(self, group, &mut s);
            return s;
        }
        let mut goes: Vec<String> = Vec::new();
        if !self.notes.is_empty() {
            goes.push(count(self.notes.len(), "note", "notes"));
        }
        let back = if self.put_back.is_empty() {
            String::new()
        } else {
            // Each file is named: the record says where, and a record can be carried to another
            // computer (Fable's review of C2, 4; audit 4, A F8).
            let named: Vec<String> = self
                .put_back
                .iter()
                .map(|p| p.display().to_string())
                .collect();
            format!(
                "Puts back {} this run moved or changed, where {} were: {}. ",
                count(self.put_back.len(), "file", "files"),
                if self.put_back.len() == 1 {
                    "it"
                } else {
                    "they"
                },
                named.join(", ")
            )
        };
        if !self.pictures.is_empty() {
            goes.push(count(self.pictures.len(), "picture", "pictures"));
        }
        let mut s = if goes.is_empty() && self.links.is_empty() {
            "Nothing of this run is left to remove.".to_string()
        } else {
            let mut s;
            if goes.is_empty() {
                s = "Removes the lines this run added".to_string();
            } else {
                s = format!("Removes {} this run wrote", goes.join(" and "));
            }
            if !self.links.is_empty() {
                let lines: usize = self.links.iter().map(|(_, l)| l.len()).sum();
                if goes.is_empty() {
                    s.push_str(&format!(": {lines} in {group}"));
                } else {
                    s.push_str(&format!(
                        ", with {} in {group}",
                        count(lines, "line", "lines")
                    ));
                }
            }
            if !self.folders.is_empty() {
                s.push_str(&format!(
                    ", and {} if {} empty",
                    count(self.folders.len(), "folder", "folders"),
                    if self.folders.len() == 1 {
                        "it is"
                    } else {
                        "they are"
                    }
                ));
            }
            s.push('.');
            s
        };
        s = format!("{back}{s}");
        if !self.put_back_kept.is_empty() {
            s.push_str(&format!(
                " {} cannot be put back, {} changed or taken since, and {} kept.",
                count(self.put_back_kept.len(), "file", "files"),
                if self.put_back_kept.len() == 1 {
                    "its place"
                } else {
                    "their places"
                },
                if self.put_back_kept.len() == 1 {
                    "is"
                } else {
                    "are"
                }
            ));
        }
        if !self.copies_kept.is_empty() {
            s.push_str(&format!(
                " {} kept: {} gone or changed since, so the copy may be the only one.",
                count(self.copies_kept.len(), "copy is", "copies are"),
                if self.copies_kept.len() == 1 {
                    "its original is"
                } else {
                    "their originals are"
                }
            ));
        }
        let changed = self.notes_kept.len() + self.pictures_kept.len();
        if changed > 0 {
            let mut said: Vec<String> = Vec::new();
            if !self.notes_kept.is_empty() {
                said.push(format!(
                    "{} changed since",
                    count(self.notes_kept.len(), "note was", "notes were")
                ));
            }
            if !self.pictures_kept.is_empty() {
                said.push(format!(
                    "{} changed since",
                    count(self.pictures_kept.len(), "picture was", "pictures were")
                ));
            }
            s.push_str(&format!(
                " {} and {} kept.",
                said.join(", "),
                if changed == 1 { "is" } else { "are" }
            ));
        }
        if !self.shown.is_empty() {
            s.push_str(&if self.shown.len() == 1 {
                " 1 picture stays with the note that shows it.".to_string()
            } else {
                format!(
                    " {} pictures stay with the notes that show them.",
                    self.shown.len()
                )
            });
        }
        if !self.links_kept.is_empty() {
            s.push_str(&format!(
                " {} edited or moved since and {} kept, with {}.",
                count(self.links_kept.len(), "line was", "lines were"),
                if self.links_kept.len() == 1 {
                    "is"
                } else {
                    "are"
                },
                if self.links_kept.len() == 1 {
                    "its note"
                } else {
                    "their notes"
                }
            ));
        }
        let other: Vec<&PathBuf> = self
            .held
            .iter()
            .filter(|h| !self.links_kept.iter().any(|k| same_path(k, h)))
            .collect();
        if !other.is_empty() {
            s.push_str(&if other.len() == 1 {
                " 1 note stays, because another line in the library lists it.".to_string()
            } else {
                format!(
                    " {} notes stay, because other lines in the library list them.",
                    other.len()
                )
            });
        }
        if !self.before.is_empty() {
            s.push_str(&format!(
                " {} there before this run and {} kept.",
                count(self.before.len(), "file was", "files were"),
                if self.before.len() == 1 { "is" } else { "are" }
            ));
        }
        if !self.later.is_empty() {
            s.push_str(&format!(
                " {} a later run's and {}.",
                count(self.later.len(), "file is", "files are"),
                if self.later.len() == 1 {
                    "stays"
                } else {
                    "stay"
                }
            ));
            unread_sentence(self, &mut s);
        }
        s
    }
}

/// The question's words for later records that could not be read ([`UndoPlan::later_unread`]),
/// after the sentence of what is a later run's.
fn unread_sentence(plan: &UndoPlan, s: &mut String) {
    if plan.later_unread.is_empty() {
        return;
    }
    let named: Vec<String> = plan
        .later_unread
        .iter()
        .map(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| p.display().to_string())
        })
        .collect();
    s.push_str(&format!(
        " A run started at the same time or later may have made {}: its record cannot be read ({}).",
        if plan.later.len() == 1 { "it" } else { "them" },
        named.join(", ")
    ));
}

fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// The text of a regular file of at most `max` bytes, read whole and no further; `None` when it
/// is not a regular file, is bigger, or cannot be read. With `follow` a link is followed, as it
/// is for a source document; without it a link is not a regular file, which is what undo wants
/// of anything it is about to delete.
pub(crate) fn read_regular(path: &Path, max: u64, follow: bool) -> Option<Vec<u8>> {
    crate::files::read_bounded_with(path, usize::try_from(max).unwrap_or(usize::MAX), follow).ok()
}

pub(crate) fn digest_of(path: &Path) -> Option<String> {
    #[cfg(test)]
    BEFORE_DIGEST.with(|hook| {
        if let Some(hook) = hook.borrow_mut().as_mut() {
            hook(path);
        }
    });
    let bytes = read_regular(path, DIGEST_MAX_BYTES, false)?;
    Some(crate::update::sha256_hex(&bytes))
}

pub(crate) fn has_parent_dir(path: &Path) -> bool {
    path.components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
}

pub(crate) fn has_extension(path: &Path, allowed: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| allowed.iter().any(|a| e.eq_ignore_ascii_case(a)))
}

/// Where the document a run was cut from stands now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SourceState {
    /// The file has the recorded length and digest.
    Same,
    Gone,
    /// There is a file, and it is not the recorded one.
    Changed,
    /// It is the recorded length, and too large to be compared.
    TooLarge,
}

fn source_state(source: &Source) -> SourceState {
    let Ok(meta) = std::fs::metadata(&source.path) else {
        return SourceState::Gone;
    };
    if !meta.is_file() || meta.len() != source.len {
        return SourceState::Changed;
    }
    if source.len > DIGEST_MAX_BYTES {
        return SourceState::TooLarge;
    }
    match read_regular(&source.path, DIGEST_MAX_BYTES, true) {
        Some(bytes) if crate::update::sha256_hex(&bytes).eq_ignore_ascii_case(&source.sha256) => {
            SourceState::Same
        }
        Some(_) => SourceState::Changed,
        None => SourceState::Gone,
    }
}

/// Why undo does not run when the original is not the file the run was cut from. The notes may
/// be the only copy of its text, and undo is the one thing here that deletes.
fn source_refusal(record: &Record, state: SourceState) -> String {
    let name = record.source_name();
    if record.source.recycled {
        return format!("Put \u{2018}{name}\u{2019} back from the Recycle Bin first, then undo.");
    }
    let what = match state {
        SourceState::Gone => format!(
            "\u{2018}{name}\u{2019}, the file these notes were cut from, is not where it was"
        ),
        SourceState::Changed => {
            format!("\u{2018}{name}\u{2019} is not the file these notes were cut from any more")
        }
        _ => format!("\u{2018}{name}\u{2019} is too large to be checked against this run"),
    };
    format!(
        "{what}, so these notes may be the only copy of its text. Undo will not remove them. \
         Put the original back, or delete the notes yourself if you do not need them."
    )
}

// ---- what a record may reach -------------------------------------------------------------------

/// What a record may name, and so what undo and finish may touch for it: the library folder, and
/// the home the group's library file declares now. A record is a file on disk like any other, so
/// it is not given more than write access to the library folder gives: a path in it is never
/// taken as it stands, and the home is read from the library file and not from the record.
pub(crate) struct Reach {
    pub(crate) library: PathBuf,
    pub(crate) home: Option<PathBuf>,
}

impl Reach {
    /// The reach of `record` in `library`, or the sentence that says which path of the record is
    /// outside it, so that none of the record is acted on.
    fn of(record: &Record, library: &Path) -> Result<Reach, String> {
        if !library.is_absolute() {
            return Err("The library folder is not known, so this run is not undone.".to_string());
        }
        let reach = Reach {
            library: library.to_path_buf(),
            home: declared_home(&record.group.file, library),
        };
        // A group's file that is not there declares no folder, so a note in a folder outside the
        // library cannot be checked against one: the sentence says that, and not that the record
        // names a place it should not (audit 4, W2). Nothing is acted on either way.
        let missing = record.group.file.symlink_metadata().is_err();
        let outside = |path: &Path| {
            if missing {
                format!(
                    "The group's library file {} is not there, so the folder {} is in cannot be \
                     checked, and this run is not undone or finished. Its notes are on disk as \
                     they were; make the group again with that folder, or remove them yourself.",
                    record.group.file.display(),
                    path.display()
                )
            } else {
                format!(
                    "{} is outside the library and the group's folder, so this run is not undone.",
                    path.display()
                )
            }
        };
        let foreign = |path: &Path| {
            format!(
                "{} is not a file a run writes, so this run is not undone.",
                path.display()
            )
        };
        let file = record.group.file.as_path();
        if !reach.is_library_file(file) {
            return Err(outside(file));
        }
        // A run of links names files anywhere: they are the owner's, linked where they are, and
        // undo never touches them, only their lines. So a record that says it made a file, a
        // folder or a picture is not one a run of links writes, and none of it is acted on.
        if record.kind == Kind::Links {
            if let Some(note) = record.notes.iter().find(|n| n.created) {
                return Err(foreign(&note.path));
            }
            if let Some(folder) = record.folders.first() {
                return Err(foreign(folder));
            }
            if let Some(picture) = record.pictures.first() {
                return Err(foreign(&picture.path));
            }
            return Ok(reach);
        }
        for folder in &record.folders {
            if !reach.allows(folder) {
                return Err(outside(folder));
            }
        }
        // A run of copies links the owner's files where they are as well as its copies: those
        // are never touched, so only the copies it made must be inside the library's reach. A
        // copy may have any extension (the owner's file had it); a picture it took along must
        // name the original it is a copy of.
        if record.kind == Kind::Copies {
            for note in record.notes.iter().filter(|n| n.created) {
                if !reach.allows(&note.path) {
                    return Err(outside(&note.path));
                }
            }
            for copy in &record.copied {
                if !reach.allows(&copy.path) {
                    return Err(outside(&copy.path));
                }
                if copy.original.is_none() {
                    return Err(foreign(&copy.path));
                }
            }
            // An original a move took away is put back only where it was, which is outside the
            // library (D-210): an absolute path with no `..`, whose bytes are in a copy inside.
            for r in &record.removed {
                let Some(copy) = &r.original else {
                    return Err(foreign(&r.path));
                };
                if !reach.allows(copy) {
                    return Err(outside(copy));
                }
                if !r.path.is_absolute() || has_parent_dir(&r.path) {
                    return Err(foreign(&r.path));
                }
                // Only a file of the kind its copy is, and only while that copy is one the
                // record says the run made (Fable's review of C2, 4).
                let ext = |p: &Path| {
                    p.extension()
                        .map(|e| e.to_string_lossy().to_lowercase())
                        .unwrap_or_default()
                };
                let own = record.copied.iter().any(|c| same_path(&c.path, copy))
                    || record.pictures.iter().any(|c| same_path(&c.path, copy))
                    || record.notes.iter().any(|n| same_path(&n.path, copy));
                if ext(&r.path) != ext(copy) || !own {
                    return Err(foreign(&r.path));
                }
            }
            for o in &record.originals {
                if was_removed(record, &o.path) {
                    continue;
                }
                if !reach.allows(&o.path) {
                    return Err(outside(&o.path));
                }
                if !has_extension(&o.path, &["md", "markdown"]) {
                    return Err(foreign(&o.path));
                }
            }
            for picture in &record.pictures {
                if !reach.allows(&picture.path) {
                    return Err(outside(&picture.path));
                }
                if !has_extension(&picture.path, &PICTURE_EXTENSIONS)
                    || (picture.created && picture.original.is_none())
                {
                    return Err(foreign(&picture.path));
                }
            }
            return Ok(reach);
        }
        for note in &record.notes {
            if !reach.allows(&note.path) {
                return Err(outside(&note.path));
            }
            if !has_extension(&note.path, &["md"]) {
                return Err(foreign(&note.path));
            }
        }
        for picture in &record.pictures {
            if !reach.allows(&picture.path) {
                return Err(outside(&picture.path));
            }
            if !has_extension(&picture.path, &PICTURE_EXTENSIONS) {
                return Err(foreign(&picture.path));
            }
        }
        Ok(reach)
    }

    /// A path with no `..`, inside the library folder (not the folder itself) or inside the home.
    pub(crate) fn allows(&self, path: &Path) -> bool {
        !has_parent_dir(path)
            && inside(
                &self.library,
                self.home.as_deref().unwrap_or(Path::new("")),
                path,
            )
    }

    /// A `.md` file directly in the library folder: where a group's library file is, and the one
    /// place undo writes besides the files a run made.
    pub(crate) fn is_library_file(&self, path: &Path) -> bool {
        !has_parent_dir(path)
            && has_extension(path, &["md"])
            && path.parent().is_some_and(|dir| {
                same_path(
                    &crate::paths::canonical_or_absolute(dir),
                    &crate::paths::canonical_or_absolute(&self.library),
                )
            })
    }
}

/// The group's folder as undo will see it ([`declared_home`]), empty when it names none: the
/// reach a run must stay inside for its undo to act on what it wrote (Fable's review of C2, nit).
pub fn undo_home(group_file: &Path, library: &Path) -> PathBuf {
    declared_home(group_file, library).unwrap_or_default()
}

/// The folder the group's library file names with `home:` as it reads now; `None` when the file
/// is not there, names none, names one with a `..` in it, or names the library folder or a folder
/// that holds it.
pub(crate) fn declared_home(group_file: &Path, library: &Path) -> Option<PathBuf> {
    let bytes = read_regular(group_file, library::MAX_FILE_BYTES as u64, true)?;
    let text = crate::files::decode(&bytes).0.into_owned();
    let home = library::parse(&text, library).home?;
    if home.as_os_str().is_empty() || has_parent_dir(&home) {
        return None;
    }
    let held = under(
        &crate::paths::canonical_or_absolute(library),
        &crate::paths::canonical_or_absolute(&home),
    );
    (!held).then_some(home)
}

// ---- what the library lists --------------------------------------------------------------------

/// One note line of one library file, as the file holds it now.
pub(crate) struct Listing {
    pub(crate) file: PathBuf,
    pub(crate) path: PathBuf,
    pub(crate) sections: Vec<String>,
    /// The line's text, as it is in the file.
    pub(crate) line: String,
}

/// Every note line of every library file, read from the files and not from what the window has
/// in memory.
pub(crate) struct Listed {
    /// False when the library could not be read in full, so that what is not listed may only be
    /// what was not seen.
    pub(crate) complete: bool,
    pub(crate) entries: Vec<Listing>,
    identities: std::cell::OnceCell<ListingIdentities>,
}

#[derive(Default)]
struct ListingIdentities {
    paths: std::collections::HashMap<PathBuf, Option<library::tree::FileIdentity>>,
    entries: std::collections::HashMap<library::tree::FileIdentity, Vec<usize>>,
    unknown: std::collections::HashMap<PathBuf, Vec<usize>>,
}

fn listing_resolution(path: &Path) -> PathBuf {
    let path = crate::paths::comparable(path);
    if crate::paths::NAMES_IGNORE_CASE {
        PathBuf::from(path.to_string_lossy().to_lowercase())
    } else {
        path
    }
}

/// Reads the library folder again: every `.md` file directly in it, as the reader takes them, a
/// file of more than the reader's cap as the reader takes it (it lists nothing). The reader keeps
/// at most [`library::MAX_FILES`] files; this looks at more, so a note listed by the 513th file is
/// still seen, and says it is not complete past [`LISTING_MAX_FILES`].
///
/// An entry of the folder that cannot be read, or a `.md` name whose kind cannot be asked for
/// any reason but its being gone, makes the listing not complete: what it hides may list a note
/// (review of toolkit #371, finding 3). A name gone since the folder was read lists nothing.
pub(crate) fn list_library(library: &Path) -> Listed {
    list_library_with_size_policy(library, false)
}

/// The original move card and writer use the same size cutoff as the displayed library.
pub(crate) fn list_library_with_size_policy(library: &Path, skip_oversized: bool) -> Listed {
    let base = record_library(library);
    let library = base.as_ref();
    match std::fs::read_dir(library) {
        Ok(dir) => listed_from(
            library,
            dir.map(|e| e.map(|e| e.path())),
            |path| std::fs::metadata(path).map(|m| m.is_file()),
            skip_oversized,
        ),
        Err(_) => Listed {
            complete: false,
            entries: Vec::new(),
            identities: Default::default(),
        },
    }
}

/// [`list_library`] from the folder's `entries` as read, with `is_file` the question asked of
/// each `.md` name: whether it leads to a file.
fn listed_from(
    library: &Path,
    entries: impl IntoIterator<Item = io::Result<PathBuf>>,
    is_file: impl Fn(&Path) -> io::Result<bool>,
    skip_oversized: bool,
) -> Listed {
    listed_with_budget(
        library,
        entries,
        is_file,
        16 * library::MAX_FILE_BYTES,
        skip_oversized,
    )
}

fn listed_with_budget(
    library: &Path,
    entries: impl IntoIterator<Item = io::Result<PathBuf>>,
    is_file: impl Fn(&Path) -> io::Result<bool>,
    mut budget: usize,
    skip_oversized: bool,
) -> Listed {
    let mut listed = Listed {
        complete: true,
        entries: Vec::new(),
        identities: Default::default(),
    };
    let mut files: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let Ok(path) = entry else {
            listed.complete = false;
            continue;
        };
        if !has_extension(&path, &["md"]) {
            continue;
        }
        match is_file(&path) {
            Ok(true) if files.len() < LISTING_MAX_FILES => files.push(path),
            Ok(true) => {
                listed.complete = false;
                break;
            }
            Ok(false) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(_) => listed.complete = false,
        }
    }
    files.sort();
    for file in files {
        let too_large =
            std::fs::metadata(&file).is_ok_and(|m| m.len() > library::MAX_FILE_BYTES as u64);
        if too_large {
            listed.complete &= skip_oversized;
            continue;
        }
        let Some(bytes) = read_regular(&file, library::MAX_FILE_BYTES as u64, true) else {
            listed.complete = false;
            continue;
        };
        let text = crate::files::decode(&bytes).0.into_owned();
        let lines: Vec<&str> = text.lines().collect();
        let Ok(parsed) = library::parse_checked(&text, library) else {
            listed.complete = false;
            continue;
        };
        for e in parsed.entries {
            let line = lines
                .get(e.line.saturating_sub(1))
                .copied()
                .unwrap_or_default();
            let cost = [file.as_os_str().len(), e.path.as_os_str().len(), line.len()]
                .into_iter()
                .fold(std::mem::size_of::<Listing>(), usize::saturating_add);
            let cost = e.sections.iter().fold(cost, |sum, section| {
                sum.saturating_add(section.len() + std::mem::size_of::<String>())
            });
            let Some(left) = budget.checked_sub(cost) else {
                listed.complete = false;
                return listed;
            };
            budget = left;
            listed.entries.push(Listing {
                line: line.to_string(),
                file: file.clone(),
                path: e.path,
                sections: e.sections,
            });
        }
    }
    listed
}

pub(crate) fn lower_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// The lines of listed that name path.
pub(crate) fn named_in<'a>(listed: &'a Listed, path: &Path) -> Vec<&'a Listing> {
    use library::tree::file_identity;
    let identities = listed.identities.get_or_init(|| {
        let mut identities = ListingIdentities::default();
        for (i, entry) in listed.entries.iter().enumerate() {
            if let Some(id) = identities
                .paths
                .entry(entry.path.clone())
                .or_insert_with(|| file_identity(&entry.path))
            {
                #[cfg(unix)]
                let id = *id;
                #[cfg(not(unix))]
                let id = id.clone();
                identities.entries.entry(id).or_default().push(i);
            } else {
                identities
                    .unknown
                    .entry(listing_resolution(&entry.path))
                    .or_default()
                    .push(i);
            }
        }
        identities
    });
    let wanted = identities
        .paths
        .get(path)
        .cloned()
        .unwrap_or_else(|| file_identity(path));
    let by_identity = wanted
        .as_ref()
        .and_then(|id| identities.entries.get(id))
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut matches = by_identity.to_vec();
    if !identities.unknown.is_empty()
        && let Some(unknown) = identities.unknown.get(&listing_resolution(path))
    {
        matches.extend_from_slice(unknown);
        matches.sort_unstable();
    }
    matches.into_iter().map(|i| &listed.entries[i]).collect()
}

/// Whether two paths name one file, including aliases with different names.
pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    same_path(a, b) || library::tree::resolved_match(a)(b)
}

/// Works out what undo would do, reading the disk and never writing it.
pub fn prepare(record: &Record, library: &Path) -> UndoPlan {
    plan_of(record, &record_library(library)).0
}

/// Resolve a root alias before using it as the base of a record's relative paths.
fn record_library(library: &Path) -> std::borrow::Cow<'_, Path> {
    if library.is_absolute() && has_parent_dir(library) {
        std::borrow::Cow::Owned(crate::paths::comparable(library))
    } else {
        std::borrow::Cow::Borrowed(library)
    }
}

fn plan_of(record: &Record, library: &Path) -> (UndoPlan, Option<Reach>) {
    let mut plan = UndoPlan::default();
    if record.state == State::Undone {
        plan.refusal = Some("This run is undone already.".to_string());
        return (plan, None);
    }
    // A move holds files that were carried from one place to another, not files a run made: the
    // rules below would read it as a split with no notes. It has its own undo (`moves::undo`).
    if record.kind == Kind::Move {
        plan.refusal = Some("A move is undone by its own command.".to_string());
        return (plan, None);
    }
    // A record whose signature is not this account's is not acted on, and one with no signature
    // only where it writes nothing outside the library folder (`runs/seal.rs`).
    if let Some(why) = seal::refusal_of(record, library) {
        plan.refusal = Some(why);
        return (plan, None);
    }
    if record.kind == Kind::Parts {
        return (plan_parts(record, library), None);
    }
    // A rewrite touches only the files it names, and puts back what each held: there is no
    // library in it, and nothing is created or removed. Each file goes back only while it still
    // holds the text this run wrote.
    // A file the run rewrote twice has two originals: it goes back to the first one, while it
    // holds what the last one wrote (audit 4, W1).
    if record.kind == Kind::Rewrite {
        for (first, last) in rewrite_chains(record) {
            if last.written.is_empty() {
                continue;
            }
            match digest_of(&first.path) {
                None => plan.restore_gone += 1,
                Some(d) if d.eq_ignore_ascii_case(&last.written) => {
                    plan.restore.push(first.path.clone())
                }
                Some(d) if d.eq_ignore_ascii_case(&first.sha256) => plan.restore_gone += 1,
                Some(_) => plan.restore_kept.push(first.path.clone()),
            }
        }
        return (plan, None);
    }
    // Every path the record names must be one a write could have made, and is checked against
    // the library folder and the home the group's library file declares now, never against the
    // record's own word (4.1, 6.2). One that is not makes it a record this program did not
    // write: none of it is acted on, and nothing is removed.
    let reach = match Reach::of(record, library) {
        Ok(reach) => reach,
        Err(why) => {
            plan.refusal = Some(why);
            return (plan, None);
        }
    };
    // For a record with no signature, the library files undo would rewrite must lead inside
    // the library folder too: a name there can be a link (`runs/seal.rs`).
    if let Some(why) = seal::library_files_refusal(record, library) {
        plan.refusal = Some(why);
        return (plan, None);
    }
    // The original. Undo is the one thing that deletes, so it does not run unless the notes can
    // not be the only copy: the original is where it was, with the length and the digest it had.
    // A source in the Recycle Bin must be back for the same reason.
    // A run of links has no source: nothing was cut from a file, so nothing can be its only copy.
    // Nor has a run of Write notes: its originals are read and never changed, and each copy is
    // checked against its own original below.
    let state = if matches!(record.kind, Kind::Links | Kind::Copies | Kind::Notes) {
        SourceState::Same
    } else {
        source_state(&record.source)
    };
    if state != SourceState::Same {
        plan.refusal = Some(source_refusal(record, state));
        return (plan, None);
    }
    let listed = list_library_with_size_policy(library, true);
    if !listed.complete {
        plan.refusal = Some(
            "The library could not be read in full, so there is no telling which notes a line \
             still lists. Nothing was removed."
                .to_string(),
        );
        return (plan, None);
    }
    // A move's originals and the notes it rewrote: what undo will put back (D-210).
    if record.kind == Kind::Copies {
        put_back_plan(record, &mut plan);
    }
    // What a later run wrote under the names this one marked: not this run's to take.
    // Read for every run that names anything: a later run may count on a line this run
    // added, the group file it made or a folder it made, not only on a file it wrote (review of
    // toolkit #371, finding 6).
    let later = if record.notes.is_empty()
        && record.pictures.is_empty()
        && !record.group.created
        && record.folders.is_empty()
    {
        Later::default()
    } else {
        claimed_later(record, library)
    };
    plan.later_unread = later.unread.clone();
    let later_run_wrote = |path: &Path| later.claims(path);
    // Each recorded note: its line, then its file.
    let mut removals: Vec<LinkRemoval> = Vec::new();
    for note in &record.notes {
        if record.state == State::UndoPending && !note.created && note.line.is_empty() {
            continue;
        }
        if note.created && later_run_wrote(&note.path) {
            plan.later.push(note.path.clone());
            continue;
        }
        let named = named_in(&listed, &note.path);
        let in_group: Vec<&&Listing> = named
            .iter()
            .filter(|l| same_file(&l.file, &record.group.file))
            .collect();
        let exact = !note.line.is_empty()
            && in_group.iter().any(|l| {
                sections_eq(&l.sections, &note.sections)
                    && l.line.trim_end() == note.line.trim_end()
            });
        // A note that was there before: only its line is the run's, and not while the lines
        // later runs record for it are all the ones there (review of toolkit #371, finding 6).
        if !note.created && exact && !later.leaves_own_line(&listed, &record.group.file, note) {
            plan.later.push(note.path.clone());
            continue;
        }
        // The file first: a note changed since is kept, and so is its line.
        let mut file_goes = false;
        if !note.created {
            plan.before.push(note.path.clone());
        } else if note.path.symlink_metadata().is_err() {
            plan.gone.push(note.path.clone());
        } else if !copy_may_go(record, &note.path, &plan.put_back) {
            // A copy whose original is gone or changed may be the only one left: it stays, and
            // so does its line.
            plan.kept.push(note.path.clone());
            plan.copies_kept.push(note.path.clone());
            continue;
        } else if digest_of(&note.path).is_some_and(|d| d.eq_ignore_ascii_case(&note.sha256)) {
            file_goes = true;
        } else {
            plan.kept.push(note.path.clone());
            plan.notes_kept.push(note.path.clone());
            continue;
        }
        if exact {
            removals.push(LinkRemoval {
                path: note.path.clone(),
                sections: note.sections.clone(),
                line: note.line.clone(),
            });
        } else if in_group.is_empty() {
            // Not in the file: the line is gone, or the notes were never linked.
            plan.links_gone += 1;
        } else {
            // The line is there and is not the recorded one, or is under another section: the
            // owner edited or moved it, and it is kept.
            plan.links_kept.push(note.path.clone());
        }
        // Whatever still lists the note after the removals keeps it: the line of the owner's,
        // a line in another library file, a second line of the same file.
        let left = named.len() - usize::from(exact);
        if file_goes {
            if left == 0 {
                plan.notes.push(note.path.clone());
            } else {
                plan.held.push(note.path.clone());
            }
        }
    }
    for picture in &record.pictures {
        if picture.created && later_run_wrote(&picture.path) {
            plan.later.push(picture.path.clone());
        } else if !picture.created {
            plan.before.push(picture.path.clone());
        } else if picture.path.symlink_metadata().is_err() {
            plan.gone.push(picture.path.clone());
        } else if !original_there(picture)
            && !picture
                .original
                .as_ref()
                .is_some_and(|o| plan.put_back.iter().any(|r| same_path(r, o)))
        {
            // A copy whose original is gone or changed may be the only one left: it stays.
            plan.kept.push(picture.path.clone());
            plan.copies_kept.push(picture.path.clone());
        } else if digest_of(&picture.path).is_some_and(|d| d.eq_ignore_ascii_case(&picture.sha256))
        {
            plan.pictures.push(picture.path.clone());
        } else {
            plan.kept.push(picture.path.clone());
            plan.pictures_kept.push(picture.path.clone());
        }
    }
    // A copy a note that stays shows stays with it.
    if matches!(record.kind, Kind::Notes | Kind::Copies)
        && (!plan.pictures.is_empty() || plan.notes.iter().any(|p| primary_picture(record, p)))
    {
        let shows = KeptNotes::of(record, &plan.notes);
        let mut keep_if_shown = |picture: &PathBuf| {
            if shows.show(picture) {
                plan.shown.push(picture.clone());
                false
            } else {
                true
            }
        };
        plan.pictures.retain(&mut keep_if_shown);
        plan.notes
            .retain(|p| !primary_picture(record, p) || keep_if_shown(p));
        plan.kept.extend(plan.shown.iter().cloned());
    }
    if !removals.is_empty() {
        plan.links = vec![(record.group.file.clone(), removals)];
    }
    // The group's file when this run made it, and the folders this run made, deepest first:
    // not one a later run made again or counts on, which is that run's (review of toolkit
    // #371, finding 6). A group file kept so is not in the plan, as one the run did not make.
    if record.group.created && record.group.file.is_file() && !later.counts_on(&record.group.file) {
        plan.group_file = Some(record.group.file.clone());
    }
    let mut folders: Vec<PathBuf> = record
        .folders
        .iter()
        .filter(|f| !later.counts_on(f))
        .cloned()
        .collect();
    folders.sort_by_key(|f| std::cmp::Reverse(f.components().count()));
    plan.folders = folders;
    (plan, Some(reach))
}

/// What the runs started after `record` claim: the names they mark as their own, and the
/// record files that may be of such a run and could not be read ([`claimed_later`]).
#[derive(Debug, Default)]
pub(crate) struct Later {
    /// The notes and pictures later runs name as their own.
    pub(crate) paths: Vec<PathBuf>,
    /// Of those, the files later runs wrote themselves (made, not found there and linked).
    pub(crate) written: Vec<PathBuf>,
    /// The link lines later runs record for the names they claim: the library file it is in,
    /// the note, its sections and its line, one entry per line.
    pub(crate) lines: Vec<(PathBuf, PathBuf, Vec<String>, String)>,
    /// Record files named as started no earlier than `record` that could not be read (damaged,
    /// or of a later version): what they claim is not known, so they claim everything.
    pub(crate) unread: Vec<PathBuf>,
    /// The library files later runs wrote their lines into, and the folders they made.
    pub(crate) places: Vec<PathBuf>,
}

impl Later {
    /// Whether no later run claims anything.
    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.paths.is_empty() && self.unread.is_empty()
    }

    /// Whether a later run may own `path`: it names it, or a later record cannot be read.
    pub(crate) fn claims(&self, path: &Path) -> bool {
        !self.unread.is_empty() || self.paths.iter().any(|p| same_file(p, path))
    }

    /// Whether this run's own line for `note`, a name a later run claims, is in `listed` beside
    /// the lines later runs record for it: the library file of `group` holds more lines that
    /// read as this run's, under its sections, than later runs say are theirs. Then one of
    /// them is this run's, and undo may take one out; the note itself stays (review of toolkit
    /// #369, finding 10). Never while a later record cannot be read.
    pub(crate) fn leaves_own_line(&self, listed: &Listed, group: &Path, note: &NoteRec) -> bool {
        if !self.unread.is_empty() || note.line.is_empty() {
            return false;
        }
        let same = |sections: &[String], line: &str| {
            sections_eq(sections, &note.sections) && line.trim_end() == note.line.trim_end()
        };
        let there = named_in(listed, &note.path)
            .iter()
            .filter(|l| same_file(&l.file, group) && same(&l.sections, &l.line))
            .count();
        // Only the lines later runs record in the same library file: a line of theirs in
        // another file is not one of these (review of toolkit #371, finding 7).
        let theirs = self
            .lines
            .iter()
            .filter(|(file, path, sections, line)| {
                same_file(file, group) && same_file(path, &note.path) && same(sections, line)
            })
            .count();
        there > theirs
    }

    /// Whether a later run counts on the library file or the folder at `path`: it wrote its
    /// lines into that file or made that folder, a note or picture it names is inside that
    /// folder, or a later record cannot be read.
    pub(crate) fn counts_on(&self, path: &Path) -> bool {
        !self.unread.is_empty()
            || self.places.iter().any(|p| same_file(p, path))
            || self.paths.iter().any(|p| p.starts_with(path))
    }

    /// Whether a later run may have written the file at `path` itself: it made it, or a later
    /// record cannot be read. A later run that only linked a file there does not own its bytes.
    pub(crate) fn made(&self, path: &Path) -> bool {
        !self.unread.is_empty() || self.written.iter().any(|p| same_file(p, path))
    }
}

/// A second spelling to try when looking for the caller's record. The group file can use a
/// different spelling of the library folder even when the record was saved with this one.
fn alternate_record_library<'a>(record: &'a Record, library: &Path) -> Option<&'a Path> {
    record.group.file.parent().filter(|parent| {
        !parent.as_os_str().is_empty()
            && !same_path(parent, library)
            && same_path(
                &crate::paths::comparable(parent),
                &crate::paths::comparable(library),
            )
    })
}

/// The notes and pictures that the runs started after `record` name, from the records in
/// `library/.runs` that are not undone. A run that died before its notes had marked them as its
/// own (A F9); a later run of the same plan found the names free and wrote them, so they are that
/// run's; or it found them there with its bytes and listed them, and counts on them (review of
/// the audit 4 fixes, S2). Undo of the earlier run leaves them. Only the records named as
/// started later are read. Rewrites and moves make no notes, so undo's question does not read
/// them. Of a later run of parts only the new notes it made count ([`start_parts_new`]), with
/// their link lines: its destinations were there before it (review of mdedit #51, finding 4).
///
/// **Order within one second** (review of toolkit #369, finding 3). A record's name holds the
/// second its run started, then its kind, then a number when that name was taken: `-2`, `-3`,
/// and so on, after the highest one there ([`Record::create`]; the lowest free one before the
/// review of toolkit #371). Two runs of one kind started in one second are ordered by that
/// number: the higher one was made later, but only while every number below `record`'s own is
/// there; with one missing, a lower number may be a run of an older version that took a freed
/// number after `record`, and orders nothing (review of toolkit #371, finding 1). Runs of different kinds
/// in one second, or any run of `record`'s second when `record`'s own file is not found among
/// them, cannot be ordered: each counts as a later run, so what it names stays. A record named
/// as started in `record`'s second or after that cannot be read counts as a later run whose
/// claims are not known ([`Later::unread`]), so everything `record` made stays; a runs folder
/// that cannot be listed counts as one such record.
fn claimed_later(record: &Record, library: &Path) -> Later {
    let runs = library.join(RUNS_DIR);
    match std::fs::read_dir(&runs) {
        Ok(entries) => claimed_later_from(record, library, entries.map(|e| e.map(|e| e.path()))),
        Err(_) => Later {
            unread: vec![runs],
            ..Later::default()
        },
    }
}

/// [`claimed_later`] from the runs folder's entries as read. An entry that cannot be read may
/// be a later record: the runs folder then counts as one that cannot be read (review of toolkit
/// #371, finding 13). Of two or more records that read as `record` (a run's record copied, or
/// two runs whose records are alike to the byte), none can be told to be the one undone, so its
/// number orders nothing, and the others count as later runs.
fn claimed_later_from(
    record: &Record,
    library: &Path,
    entries: impl IntoIterator<Item = io::Result<PathBuf>>,
) -> Later {
    let runs = library.join(RUNS_DIR);
    let mut later = Later::default();
    let mut paths: Vec<PathBuf> = Vec::new();
    for entry in entries {
        match entry {
            Ok(path) => paths.push(path),
            Err(_) => {
                if !later.unread.iter().any(|p| same_path(p, &runs)) {
                    later.unread.push(runs.clone());
                }
            }
        }
    }
    let mine = record.started_secs;
    let stem = stamp(mine, record.kind);
    // The numbers the runs folder holds for `record`'s second and kind, to find a gap below
    // its own.
    let mut numbers: Vec<u32> = Vec::new();
    // The record files named in `record`'s second or after, that may claim a name.
    let mut named: Vec<(PathBuf, u64)> = Vec::new();
    for path in paths {
        if let Some(n) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| number_of(n, &stem))
        {
            numbers.push(n);
        }
        let Some(secs) = record_secs(&path) else {
            continue;
        };
        if !(secs >= mine && named_as_parts(&path)) && !can_claim_by_name(&path, mine) {
            continue;
        }
        named.push((path, secs));
    }
    // `record`'s own file, so the others of its second can be ordered against it.
    // The same record, or one that writes the same text (a path the record keeps empty reads
    // back as the library folder).
    let text = record.to_json(library);
    let same_start = |other: &Record| other.kind == record.kind && other.started == record.started;
    let is_own =
        |other: &Record| other == record || (same_start(other) && other.to_json(library) == text);
    let alternate = alternate_record_library(record, library);
    let matches_through_alias = |other: &Record, text: &str| {
        same_start(other)
            && alternate.is_some_and(|base| {
                Record::from_json(text, base).is_some_and(|other| {
                    other == *record || other.to_json(base) == record.to_json(base)
                })
            })
    };
    // A record whose claims cannot be taken at their word is one that cannot be read
    // ([`claims_whole`]), unless it is `record`'s own file, found below.
    let mut read: Vec<(PathBuf, u64, Result<Record, bool>)> = named
        .into_iter()
        .map(|(path, secs)| {
            let other = inspect_text(&path, library);
            let other = match other {
                Ok((other, text)) => {
                    if is_own(&other) {
                        Ok(other)
                    } else if matches_through_alias(&other, &text) {
                        Ok(record.clone())
                    } else if claims_whole(&text, &other) {
                        Ok(other)
                    } else {
                        Err(false)
                    }
                }
                Err(newer) => Err(newer),
            };
            (path, secs, other)
        })
        .collect();
    let alike = read
        .iter()
        .filter(|(_, _, other)| other.as_ref().is_ok_and(is_own))
        .count();
    let own = read
        .iter()
        .position(|(_, _, other)| other.as_ref().is_ok_and(is_own));
    let own = own.map(|i| read.remove(i));
    let own_number = own
        .filter(|(_, secs, _)| *secs == mine && alike == 1)
        .and_then(|(path, _, _)| number_in_name(&path, record.kind));
    for (path, secs, other) in read {
        let other = match other {
            Ok(other) => other,
            Err(_) => {
                later.unread.push(path);
                continue;
            }
        };
        if !other.state.live() || other.started_secs < mine {
            continue;
        }
        if secs == mine && other.started_secs == mine {
            // Of one kind, the higher number is the later run; anything else is unordered. A
            // number missing below `record`'s own is a record taken away, whose number a run
            // of an older version may have taken again after `record` was made: then a lower
            // number orders nothing (review of toolkit #371, finding 1).
            let earlier = other.kind == record.kind
                && own_number.is_some_and(|own| {
                    (1..own).all(|k| numbers.contains(&k))
                        && number_in_name(&path, other.kind).is_some_and(|n| n < own)
                });
            if earlier {
                continue;
            }
        }
        let file = other.group.file.clone();
        let line = |n: &NoteRec| {
            (
                file.clone(),
                n.path.clone(),
                n.sections.clone(),
                n.line.clone(),
            )
        };
        if !other.group.file.as_os_str().is_empty() && !same_path(&other.group.file, library) {
            later.places.push(other.group.file.clone());
        }
        later.places.extend(other.folders.iter().cloned());
        if other.kind == Kind::Parts {
            let made: Vec<PathBuf> = made::made_notes(&other).map(|n| n.path.clone()).collect();
            later.lines.extend(
                made::made_notes(&other)
                    .filter(|n| !n.line.is_empty())
                    .map(line),
            );
            later.written.extend(made.iter().cloned());
            later.paths.extend(made);
            continue;
        }
        later
            .lines
            .extend(other.notes.iter().filter(|n| !n.line.is_empty()).map(line));
        later.paths.extend(
            other
                .notes
                .iter()
                .filter(|n| other.state != State::UndoPending || n.created || !n.line.is_empty())
                .map(|n| n.path.clone()),
        );
        later
            .paths
            .extend(other.pictures.iter().map(|p| p.path.clone()));
        later.written.extend(
            other
                .notes
                .iter()
                .filter(|n| n.created)
                .map(|n| n.path.clone()),
        );
        later.written.extend(
            other
                .pictures
                .iter()
                .filter(|p| p.created)
                .map(|p| p.path.clone()),
        );
    }
    later
}

/// The second a record's file name holds, when it is named as a record (`.json`, a stamp).
fn record_secs(path: &Path) -> Option<u64> {
    if !path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("json"))
    {
        return None;
    }
    secs_of(&name_stamp(path))
}

/// Whether a file is worth opening for [`claimed_later`]'s claims of runs other than parts:
/// named as a record started in the second `started_secs` or later, and not a rewrite's or a
/// move's, which make no notes. Parts records with their ordinary names, including the
/// numbered names used on a collision, are skipped without parsing: [`claimed_later`] opens
/// those by [`named_as_parts`], for their made notes alone.
fn can_claim_by_name(path: &Path, started_secs: u64) -> bool {
    if record_secs(path).is_none_or(|secs| secs < started_secs) {
        return false;
    }
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let kind = stem.get(21..).unwrap_or_default();
    !(kind.starts_with(Kind::Rewrite.as_str())
        || kind.starts_with(Kind::Move.as_str())
        || named_as_parts(path))
}

/// The number a record's file name holds after its kind: 1 for `<stamp>-<kind>.json`, `n` for
/// `<stamp>-<kind>-<n>.json` ([`Record::create`]); `None` for a name of another kind or shape.
fn number_in_name(path: &Path, kind: Kind) -> Option<u32> {
    let stem = path.file_stem()?.to_str()?;
    let rest = stem.get(21..)?.strip_prefix(kind.as_str())?;
    if rest.is_empty() {
        return Some(1);
    }
    let digits = rest.strip_prefix('-')?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// Whether `path` has a parts record's ordinary name, a numbered one included.
fn named_as_parts(path: &Path) -> bool {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let kind = stem.get(21..).unwrap_or_default();
    kind == Kind::Parts.as_str()
        || kind
            .strip_prefix("parts-")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|byte| byte.is_ascii_digit()))
}

/// An undo whose last step needs reconciliation before the run can be changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UndoRecovery {
    /// The intent file to check against the run record and the library.
    pub marker: PathBuf,
}

/// What undo did.
#[derive(Clone, Debug, Default)]
pub struct UndoReport {
    /// An outstanding intent that must be reconciled before retrying.
    pub recovery: Option<UndoRecovery>,
    pub refusal: Option<String>,
    pub plan: Option<UndoPlan>,
    pub removed_notes: Vec<PathBuf>,
    pub removed_pictures: Vec<PathBuf>,
    pub removed_links: usize,
    pub kept: Vec<PathBuf>,
    pub links_kept: Vec<PathBuf>,
    /// Notes this run did not create: they were there already, and stay.
    pub before: Vec<PathBuf>,
    /// Notes and pictures a later run wrote under names this run had marked: they stay
    /// ([`UndoPlan::later`]).
    pub later: Vec<PathBuf>,
    /// Notes kept because a library file still lists them, whether the line could not be taken
    /// out, the owner edited or moved it, or another file lists the note too.
    pub held_back: Vec<PathBuf>,
    pub group_removed: bool,
    pub group_kept: bool,
    pub folders_removed: Vec<PathBuf>,
    pub folders_kept: Vec<PathBuf>,
    /// Files that could not be updated or whose saved originals could not be read, and why.
    pub failures: Vec<Failure>,
    /// Notes and pictures the bin would not take ([`undo_with`]), and why: they are kept.
    pub bin_failures: Vec<Failure>,
    /// Originals put back.
    pub restored: Vec<PathBuf>,
    /// Originals changed since the run: kept.
    pub restore_kept: Vec<PathBuf>,
    /// Copies a move made that stay because a note undo kept as the move left it still leads to
    /// them. Also in `kept`.
    pub led_to: Vec<PathBuf>,
    /// Copies a [`Kind::Notes`] run made that stay because a note undo kept shows them
    /// ([`UndoPlan::shown`]), worked out again after the notes went. Also in `kept`.
    pub shown: Vec<PathBuf>,
    /// The record was marked "undone".
    pub marked: bool,
    pub mark_error: Option<String>,
}

/// The library text with the run's lines taken out and then the section headings the run wrote
/// that have nothing under them: both removals in one text, `Some` when either changed
/// anything. The one composition every gate uses, the window's and the tests', so that what the
/// tests check is what the program does.
pub fn with_removals(
    text: &str,
    links: &[LinkRemoval],
    headings: &[Vec<String>],
    base: &Path,
) -> Option<String> {
    let without = with_links_removed(text, links, base);
    let swept = with_headings_removed(without.as_deref().unwrap_or(text), headings, base);
    swept
        .or(without)
        .map(|new| without_new_trailing_blanks(text, new))
}

/// [`with_removals`] for a library file whose add the record holds. While the file holds byte
/// for byte the text the add left (`added.written`) and taking the run's lines out leaves the
/// notes and the sections it had before, the text it had before comes back whole: its blank
/// lines, its line ends and its last line as they were (review of the audit 4 fixes, S3).
/// Otherwise (the file changed since, or some of the run's lines stay) the lines are taken out
/// as `with_removals` does. A byte order mark at the start of `text` is kept.
pub fn with_removals_added(
    text: &str,
    links: &[LinkRemoval],
    headings: &[Vec<String>],
    base: &Path,
    added: &Added,
) -> Option<String> {
    let (bom, body) = match text.strip_prefix('\u{FEFF}') {
        Some(rest) => ("\u{FEFF}", rest),
        None => ("", text),
    };
    with_removals_added_body(body, links, headings, base, added)
        .map(|removed| format!("{bom}{removed}"))
}

fn with_removals_added_body(
    body: &str,
    links: &[LinkRemoval],
    headings: &[Vec<String>],
    base: &Path,
    added: &Added,
) -> Option<String> {
    let removed = with_removals(body, links, headings, base)?;
    let unchanged = group_digest(body).eq_ignore_ascii_case(&added.written);
    if unchanged {
        let was = library::parse(&added.before, base);
        let now = library::parse(&removed, base);
        let same_notes = was.entries.len() == now.entries.len()
            && was.entries.iter().zip(&now.entries).all(|(a, b)| {
                same_path(&a.path, &b.path) && a.sections == b.sections && a.title == b.title
            });
        let same_sections = was.sections.len() == now.sections.len()
            && was
                .sections
                .iter()
                .zip(&now.sections)
                .all(|(a, b)| sections_eq(a, b));
        if same_notes && same_sections {
            return Some(added.before.clone());
        }
    }
    Some(removed)
}

/// Composes an approved unlink from the group text the gate will actually replace.
/// If the text no longer has the expected digest in the add receipt, returns None.
/// A byte order mark is excluded from the digest and is kept in the output.
pub fn with_removals_verified(
    text: &str,
    links: &[LinkRemoval],
    headings: &[Vec<String>],
    base: &Path,
    added: &Added,
) -> Option<String> {
    let (bom, body) = text
        .strip_prefix('\u{FEFF}')
        .map_or(("", text), |body| ("\u{FEFF}", body));
    with_removals_verified_body(body, links, headings, base, added)
        .map(|removed| format!("{bom}{removed}"))
}

/// Composes a verified unlink from the decoded body returned by
/// [`library::read_text_bounded`]. The receipt covers every byte of `body`, including a
/// leading U+FEFF that is part of the text. Encode the returned body with the byte order
/// mark flag from the original read. Returns `None` if the receipt or the removal fails.
pub fn with_removals_verified_body(
    body: &str,
    links: &[LinkRemoval],
    headings: &[Vec<String>],
    base: &Path,
    added: &Added,
) -> Option<String> {
    group_digest(body)
        .eq_ignore_ascii_case(&added.written)
        .then(|| with_removals_added_body(body, links, headings, base, added))
        .flatten()
}

fn group_digest(body: &str) -> String {
    crate::update::sha256_hex(body.as_bytes())
}

/// A library file's text as its writers read it: the bytes without a UTF-8 byte order mark,
/// when they are UTF-8 and no bigger than the reader takes; `None` otherwise.
fn library_text_of(file: &Path) -> Option<String> {
    library::read_text_bounded(file).ok().map(|(body, _)| body)
}

/// `new` without the blank lines at its end when `old` ended with a line of text: a blank line
/// that is last only because the lines after it were taken out, as the one a run's first link
/// is written below (audit 4, C11). Blank lines the file ended with before are kept.
fn without_new_trailing_blanks(old: &str, new: String) -> String {
    let ended_blank = |t: &str| t.lines().last().is_some_and(|l| l.trim().is_empty());
    if ended_blank(old) || !ended_blank(&new) {
        return new;
    }
    let eol = if new.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<&str> = new.lines().collect();
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    let mut out = lines.join(eol);
    if !out.is_empty() {
        out.push_str(eol);
    }
    out
}

/// Undoes one run: the links, then the files, then the group's file, then the folders, and the
/// record is marked "undone" and kept. A run whose links could not be taken out is not undone:
/// the notes those lines name stay, and the record says "links pending" so it can be tried again.
/// A note is removed only when, after the links step, no library file lists it: the library is
/// read again for that, so whatever kept a line (an edit, a move, a refusal) keeps its note.
///
/// The notes and pictures are removed for good ([`Delete`]), each through the handle it was
/// read by when its bytes were checked, so a file an editor saved over the note in between is
/// kept, not removed (review finding C8). For a record with no signature they are removed only
/// inside the library folder, reached without crossing a link (`runs/confined.rs`); those in
/// the group's folder outside the library are kept, with the reason in `bin_failures`, since
/// there is no Recycle Bin here to put them in (OH2). Pass the system's bin to [`undo_with`] to
/// have them recycled.
///
/// The record is marked as a signed record always was, by path. For one with no signature it
/// is written again only inside the library's runs folder, reached from the library folder
/// opened before the plan; a runs folder that is a link by then is not written through
/// (review finding C7), and the report says so in `mark_error`.
pub fn undo(path: &Path, record: &Record, library: &Path, gate: &mut dyn Gate) -> UndoReport {
    undo_with(path, record, library, gate, &mut Delete)
}

/// [`undo`], with the notes and the pictures it removes handed to `bin`: the Recycle Bin, once
/// it is built (4.5, rule 3; D-071). A file the bin refuses is kept, and listed with the reason
/// in `bin_failures`. Which files the bin is handed:
///
/// - A bin that removes for good ([`Bin::removes_for_good`], [`Delete`]) is handed none: undo
///   asks its [`Bin::may_remove`] and removes each file itself, through the handle it checked
///   the bytes through (C8); for a record with no signature only inside the library folder,
///   and the others are kept (OH2).
/// - For a record with no signature, a file outside the library folder goes only to a bin that
///   says what it takes can be taken back ([`Bin::recoverable`]); with any other bin it is kept
///   (C10). Its empty folders outside the library are kept whatever the bin.
/// - Otherwise each file is handed to the bin by path, as before, and read again just before:
///   one that no longer holds the bytes undo checked is kept, with the reason in
///   `bin_failures` (review of mdedit #51, finding 9). A save in the instant between that read
///   and the bin's own open is not seen, and what the bin takes then goes where the bin puts
///   it. A file the bin says it would remove for good ([`Bin::removes_for_good_at`]) is not
///   handed to it: undo removes it itself, as for a bin that removes for good.
pub fn undo_with(
    path: &Path,
    record: &Record,
    library: &Path,
    gate: &mut dyn Gate,
    bin: &mut dyn Bin,
) -> UndoReport {
    undo_checked(path, record, library, gate, bin, None)
}

/// Runs undo with the actions from a previously approved [`prepare`] plan as an upper bound.
/// Pass the record and plan the application used for confirmation. The toolkit reads the
/// library again and refuses before applying the plan if the record changed, the approved plan was
/// refused, or the new plan would remove any additional link, note, picture, group file or
/// folder, or put back any additional original. The actual plan may do less if a file changed.
/// Link removals require an add receipt that matches the group file and proves the run added
/// each occurrence. Lines in a file that cannot prove them (it changed since the add, or the
/// record keeps no receipt) are kept, in [`UndoReport::links_kept`], with the notes they list
/// in [`UndoReport::held_back`]; the rest of the undo is done, the file is named in
/// [`UndoReport::failures`] with the way out, and the run stays to be undone again. The gate
/// verifies the receipt again at unlink time, after any earlier restore steps. An unresolved
/// intent is returned in [`UndoReport::recovery`].
pub fn undo_with_approved(
    path: &Path,
    record: &Record,
    library: &Path,
    gate: &mut dyn Gate,
    bin: &mut dyn Bin,
    approved: &UndoPlan,
) -> UndoReport {
    undo_checked(path, record, library, gate, bin, Some(approved))
}

/// Links are counted individually because a library file can hold an identical line twice.
fn within_approval(plan: &UndoPlan, approved: &UndoPlan) -> bool {
    let subset = |paths: &[PathBuf], allowed: &[PathBuf]| paths.iter().all(|p| allowed.contains(p));
    let mut links: Vec<_> = approved
        .links
        .iter()
        .flat_map(|(f, lines)| lines.iter().map(move |line| (f, line)))
        .collect();
    approved.refusal.is_none()
        && subset(&plan.notes, &approved.notes)
        && subset(&plan.pictures, &approved.pictures)
        && subset(&plan.folders, &approved.folders)
        && subset(&plan.restore, &approved.restore)
        && subset(&plan.put_back, &approved.put_back)
        && (plan.group_file.is_none() || plan.group_file == approved.group_file)
        && plan.links.iter().all(|(file, lines)| {
            lines.iter().all(|line| {
                let Some(at) = links.iter().position(|entry| *entry == (file, line)) else {
                    return false;
                };
                links.swap_remove(at);
                true
            })
        })
}

/// Apply only the claims that a checkpoint is allowed to spend, then compare the
/// result with the record on disk. Everything else still has to identify the same run.
fn same_undo_run(expected: &Record, current: &Record, library: &Path) -> bool {
    fn adopt(left: &mut PathBuf, right: &Path, library: &Path) {
        let normalized =
            |p: &Path| crate::paths::comparable(if p.as_os_str().is_empty() { library } else { p });
        if same_path(left, right) || same_path(&normalized(left), &normalized(right)) {
            *left = right.to_path_buf();
        }
    }
    let path = |left: &mut PathBuf, right: &Path| adopt(left, right, library);
    let mut check = expected.clone();
    if check.state == State::Undone && current.state != State::Undone {
        return false;
    }
    check.state = current.state;
    check.started_secs = current.started_secs;
    check.group.created &= current.group.created;
    path(&mut check.source.path, &current.source.path);
    path(&mut check.group.file, &current.group.file);
    path(&mut check.group.home, &current.group.home);
    check.folders.retain_mut(|old| {
        current.folders.iter().any(|new| {
            path(old, new);
            old == new
        })
    });
    let mut spent_link = false;
    for (old, new) in check.notes.iter_mut().zip(&current.notes) {
        path(&mut old.path, &new.path);
        old.created &= new.created;
        if new.line.is_empty() && !old.line.is_empty() {
            old.line.clear();
            spent_link = true;
        }
    }
    if spent_link && current.sections_added.is_empty() {
        check.sections_added.clear();
    }
    for (old, new) in check.added.iter_mut().zip(&current.added) {
        path(&mut old.file, &new.file);
        if spent_link {
            old.written.clone_from(&new.written);
        }
    }
    let picture_paths = |old: &mut PictureRec, new: &PictureRec| {
        path(&mut old.path, &new.path);
        if let (Some(old), Some(new)) = (&mut old.original, &new.original) {
            path(old, new);
        }
    };
    for (old, new) in check.pictures.iter_mut().zip(&current.pictures) {
        picture_paths(old, new);
        old.created &= new.created;
    }
    for (old, new) in check.copied.iter_mut().zip(&current.copied) {
        picture_paths(old, new);
    }
    for (old, new) in check.removed.iter_mut().zip(&current.removed) {
        picture_paths(old, new);
        old.created |= new.created;
    }
    for (old, new) in check.originals.iter_mut().zip(&current.originals) {
        path(&mut old.path, &new.path);
        let spent = if check.kind == Kind::Parts {
            &old.sha256
        } else {
            ""
        };
        if new.written == spent {
            old.written.clone_from(&new.written);
        }
    }
    check == *current
}

/// An approval says which links may go. The add receipt still has to prove the run put
/// them there. A matching line already in the before-text is the owner's unless the
/// number of matching occurrences increased.
fn unproven_link_file<'a>(record: &Record, plan: &'a UndoPlan) -> Option<&'a Path> {
    plan.links.iter().find_map(|(file, removals)| {
        let proven = record
            .added
            .iter()
            .find(|a| same_file(&a.file, file))
            .and_then(|added| {
                let after = library_text_of(file)?;
                group_digest(&after)
                    .eq_ignore_ascii_case(&added.written)
                    .then_some((&added.before, after))
            })
            .is_some_and(|(before, after)| {
                let base = file.parent().unwrap_or(Path::new(""));
                let old = library::parse(before, base);
                let new = library::parse(&after, base);
                let old_lines: Vec<_> = before.lines().collect();
                let new_lines: Vec<_> = after.lines().collect();
                removals.iter().enumerate().all(|(i, removal)| {
                    let target = link_target(&removal.path, base);
                    let count_in = |parsed: &Parsed, lines: &[&str]| {
                        parsed
                            .entries
                            .iter()
                            .filter(|entry| {
                                same_file(&entry.path, &target)
                                    && sections_eq(&entry.sections, &removal.sections)
                                    && lines.get(entry.line.saturating_sub(1)).is_some_and(|line| {
                                        line.trim_end() == removal.line.trim_end()
                                    })
                            })
                            .count()
                    };
                    let requested = removals[..=i]
                        .iter()
                        .filter(|other| {
                            same_file(&link_target(&other.path, base), &target)
                                && sections_eq(&other.sections, &removal.sections)
                                && other.line.trim_end() == removal.line.trim_end()
                        })
                        .count();
                    // With a matching occurrence already present, the gate could remove
                    // the owner's physical line and leave the run's in another position.
                    count_in(&old, &old_lines) == 0 && count_in(&new, &new_lines) >= requested
                })
            });
        (!proven).then_some(file.as_path())
    })
}

/// Takes out of an approved `plan` the lines the record cannot prove the run added
/// ([`unproven_link_file`]: the library file changed since the add, or the record keeps no
/// receipt of it), so that the rest of the undo is done and not refused with them (review of
/// mdedit #63, finding 5). The lines stay ([`UndoPlan::links_kept`]), and so does each note
/// they list ([`UndoPlan::held`]). For a run whose notes show the pictures it copied and
/// which has no later look at what a kept note shows (a split), the pictures stay too. Each
/// such file is a failure, which names the way out; the caller reports them once undo has
/// begun (they say the rest was undone, which is not so of an undo refused before its first
/// step), so the run is not marked undone and can be undone again once the lines are gone.
fn keep_unproven_links(record: &Record, plan: &mut UndoPlan) -> Vec<Failure> {
    let mut failures = Vec::new();
    while let Some(file) = unproven_link_file(record, plan).map(Path::to_path_buf) {
        let Some(at) = plan.links.iter().position(|(f, _)| *f == file) else {
            break;
        };
        let (_, removals) = plan.links.remove(at);
        for removal in &removals {
            if !plan.links_kept.iter().any(|p| same_path(p, &removal.path)) {
                plan.links_kept.push(removal.path.clone());
            }
            if let Some(i) = plan.notes.iter().position(|n| same_path(n, &removal.path)) {
                let note = plan.notes.remove(i);
                plan.held.push(note);
            }
        }
        if !matches!(record.kind, Kind::Notes | Kind::Copies) {
            let pictures = std::mem::take(&mut plan.pictures);
            plan.kept.extend(pictures.iter().cloned());
            plan.pictures_kept.extend(pictures);
        }
        failures.push(Failure::new(
            &file,
            format!(
                "The run's link additions cannot be verified here: the file changed since the \
                 run added them, or the record keeps no receipt of the add. Its {} and the \
                 notes they list were kept, and the rest was undone. Take the lines out by \
                 hand and undo again to remove those notes.",
                count(removals.len(), "line", "lines")
            ),
        ));
    }
    failures
}

const UNCERTAIN_UNDO: &str = "An undo intent is still present. Reconcile the previous undo, \
    clear the intent (runs::clear_undo_intent), and try again.";

const INTENT_MAX_BYTES: usize = 4096;
const INTENT_TOKEN: &str = "undo-token: ";

/// The marker and record shown for one recovery confirmation. Keep this snapshot until
/// the user approves clearing the intent, then pass it to [`clear_undo_intent_if_current`].
pub struct UndoIntentApproval {
    path: PathBuf,
    marker: Vec<u8>,
    record: String,
}

fn intent_bytes(path: &Path) -> io::Result<Vec<u8>> {
    crate::files::read_bounded_with(&path.with_extension("undo-intent"), INTENT_MAX_BYTES, false)
}

fn fresh_intent(mut text: Vec<u8>) -> io::Result<Vec<u8>> {
    let mut token = [0; 32];
    key::random(&mut token)?;
    if !text.ends_with(b"\n") {
        text.push(b'\n');
    }
    writeln!(text, "{INTENT_TOKEN}{}", seal::hex(&token))?;
    if text.len() > INTENT_MAX_BYTES {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(text)
}

/// Reads the current recovery marker and run revision together under the run lock. A
/// marker written by an older toolkit can still be reviewed. Call this when opening the
/// confirmation. A busy run returns [`io::ErrorKind::WouldBlock`].
pub fn read_undo_intent(path: &Path) -> io::Result<UndoIntentApproval> {
    let _lock = RunLock::acquire(path)?;
    let record = close_revision(path)?.ok_or_else(record_changed)?;
    let mut marker = intent_bytes(path)?;
    let has_token = std::str::from_utf8(&marker).ok().is_some_and(|text| {
        text.lines()
            .last()
            .and_then(|line| line.strip_prefix(INTENT_TOKEN))
            .is_some_and(|token| token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()))
    });
    if !has_token {
        let upgraded = fresh_intent(marker.clone())?;
        crate::files::replace_checked(&path.with_extension("undo-intent"), &upgraded, |target| {
            if crate::files::read_bounded_with(target, INTENT_MAX_BYTES, false)? != marker {
                return Err(record_changed());
            }
            Ok(())
        })?;
        marker = upgraded;
    }
    Ok(UndoIntentApproval {
        path: path.to_path_buf(),
        marker,
        record,
    })
}

/// Clears only the intent and run revision captured at review. Both comparisons and the
/// unlink happen under the same run lock. A changed or missing marker or record calls
/// for a fresh review. A busy run returns [`io::ErrorKind::WouldBlock`].
pub fn clear_undo_intent_if_current(path: &Path, approved: &UndoIntentApproval) -> io::Result<()> {
    let _lock = RunLock::acquire(path)?;
    if approved.path != path
        || close_revision(path)?.as_deref() != Some(&approved.record)
        || intent_bytes(path)? != approved.marker
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "The undo intent or run record changed. Review the recovery again.",
        ));
    }
    std::fs::remove_file(path.with_extension("undo-intent"))
}

/// Removes the undo intent beside the record at `path` ([`UndoRecovery::marker`]), under the
/// run's lock: the way out of an undo that stopped where a step may have taken effect without
/// its checkpoint. Until it is cleared, undo, Finish and every other writer of the run refuse.
/// Call it once the owner (or the application) has looked at the record, the library files it
/// names and the bin, and settled what the stopped undo did; undo then goes on from the record
/// on disk, and takes only what that record still claims and the files still prove.
///
/// It refuses, with the system's error ([`io::ErrorKind::WouldBlock`]), while another writer
/// holds the run's lock: that undo has not stopped. No intent to remove is not an error. It
/// changes nothing but the intent file. For a recovery confirmation use
/// [`read_undo_intent`] and [`clear_undo_intent_if_current`] to bind it to the reviewed run.
pub fn clear_undo_intent(path: &Path) -> io::Result<()> {
    let _lock = RunLock::acquire(path)?;
    match std::fs::remove_file(path.with_extension("undo-intent")) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn undo_recovery(path: &Path) -> Option<UndoRecovery> {
    let marker = path.with_extension("undo-intent");
    if marker
        .symlink_metadata()
        .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
    {
        None
    } else {
        Some(UndoRecovery { marker })
    }
}

fn undo_checked(
    path: &Path,
    record: &Record,
    library: &Path,
    gate: &mut dyn Gate,
    bin: &mut dyn Bin,
    approved: Option<&UndoPlan>,
) -> UndoReport {
    let changed =
        || "The run or its undo plan changed. Review the new plan before undoing.".to_string();
    let _lock = match RunLock::acquire(path) {
        Ok(lock) => lock,
        Err(e) => {
            return UndoReport {
                refusal: Some(e.to_string()),
                ..UndoReport::default()
            };
        }
    };
    if let Some(recovery) = undo_recovery(path) {
        return UndoReport {
            refusal: Some(UNCERTAIN_UNDO.to_string()),
            recovery: Some(recovery),
            ..UndoReport::default()
        };
    }
    let requested_base = library;
    let base = record_library(library);
    let library = base.as_ref();
    let Ok((current, snapshot)) = inspect_text(path, library) else {
        return UndoReport {
            refusal: Some(changed()),
            ..UndoReport::default()
        };
    };
    let matches = |on_disk: &Record, base: &Path| same_revision(record, on_disk, base);
    let matches_at = |base: &Path| {
        Record::from_json(&snapshot, base).is_some_and(|on_disk| matches(&on_disk, base))
    };
    let exact = matches(&current, library)
        || (!same_path(library, requested_base) && matches_at(requested_base))
        || alternate_record_library(record, library).is_some_and(matches_at);
    let can_resume = approved.is_none()
        && matches!(current.state, State::UndoPending | State::Undone)
        && same_undo_run(record, &current, library);
    if !exact && !can_resume {
        return UndoReport {
            refusal: Some(changed()),
            ..UndoReport::default()
        };
    }
    let record = &current;
    let mut report = UndoReport::default();
    // Pin the folder before planning for unsigned records, as with the legacy entry point.
    let pinned = seal::pin(record, library);
    let (plan, reach) = plan_of(record, library);
    if let Some(why) = &plan.refusal {
        report.refusal = Some(why.clone());
        report.plan = Some(plan);
        return report;
    }
    let writes = seal::Writes::of(record, library, pinned);
    let mut plan = plan;
    let mut unproven = Vec::new();
    if let Some(approved) = approved {
        if !within_approval(&plan, approved)
            || !read_regular(path, RECORD_MAX, true).is_some_and(|now| now == snapshot.as_bytes())
        {
            report.refusal = Some(changed());
            report.plan = Some(plan);
            return report;
        }
        unproven = keep_unproven_links(record, &mut plan);
    }
    let mut disposal = seal::Disposal::of(record, library, bin);
    let mut work = UndoWork::new(path, record, library, &writes, snapshot, approved.is_some());
    if !work.begin(&mut report) {
        report.plan = Some(plan);
        return report;
    }
    report.failures.append(&mut unproven);
    if record.kind == Kind::Rewrite {
        return undo_rewrite(record, plan, report, work);
    }
    if record.kind == Kind::Parts {
        let made = made::Undo {
            gate,
            bin,
            disposal: &mut disposal,
        };
        return undo_parts_making(record, plan, report, work, Some(made));
    }
    let Some(reach) = reach else {
        report.refusal = Some(changed());
        return work.finish(plan, report);
    };
    // 1b. A move's originals back where they were, and the notes it rewrote, before anything of
    //     the copies goes: a copy goes only while its original is there again (D-210).
    if record.kind == Kind::Copies {
        put_back(record, &plan, &mut report, bin, &mut work);
        if report.mark_error.is_some() {
            return work.finish(plan, report);
        }
    }
    // Even a note restored in a previous attempt can now refer to a copy. Keep the
    // dependency paths after retiring the restore claims, and read what they hold today.
    let kept_notes = KeptNotes::of_paths(
        record
            .originals
            .iter()
            .map(|o| &o.path)
            .chain(record.removed.iter().map(|r| &r.path)),
        &[],
    );
    let led_to = |copy: &Path| kept_notes.links_to(copy);
    // 2. The links first, so the pane never shows a link to a file that is gone.
    for (file, removals) in &plan.links {
        let headings = if same_file(file, &record.group.file) {
            record.sections_added.as_slice()
        } else {
            &[]
        };
        if !work.remove_links(gate, file, removals, headings, &mut report) {
            return work.finish(plan, report);
        }
    }
    // 3. The library again, from the files: a note is removed only if no library file lists it
    //    now. The lines the links step could not take out, a line moved or edited since the
    //    plan was made and a second library file that lists the note all keep it here.
    let disposal_lock = if plan.notes.is_empty() && plan.pictures.is_empty() {
        None
    } else {
        match library::LibraryLock::try_acquire(library) {
            Ok(lock) => Some(lock),
            Err(e) => {
                report.held_back.extend(plan.notes.iter().cloned());
                report.failures.push(Failure::new(library, e.to_string()));
                return work.finish(plan, report);
            }
        }
    };
    let listed = list_library_with_size_policy(library, true);
    for held in &plan.held {
        report.held_back.push(held.clone());
    }
    let created_note = |p: &Path| {
        record
            .notes
            .iter()
            .find(|n| n.created && same_path(&n.path, p))
    };
    let is_picture = |path: &PathBuf| primary_picture(record, path);
    let (pictures, notes): (Vec<_>, Vec<_>) = plan.notes.iter().partition(|p| is_picture(p));
    let mut shows = None;
    for note in notes.into_iter().chain(pictures) {
        if is_picture(note)
            && shows
                .get_or_insert_with(|| KeptNotes::of(record, &report.removed_notes))
                .show(note)
        {
            report.shown.push(note.clone());
            report.kept.push(note.clone());
            continue;
        }
        let still_listed = !listed.complete || !named_in(&listed, note).is_empty();
        if still_listed {
            report.held_back.push(note.clone());
            continue;
        }
        if led_to(note) {
            report.led_to.push(note.clone());
            report.kept.push(note.clone());
            continue;
        }
        let matches = created_note(note).filter(|n| {
            reach.allows(note)
                && (record.kind == Kind::Copies || has_extension(note, &["md"]))
                && copy_may_go(record, note, &[])
                && digest_of(note).is_some_and(|d| d.eq_ignore_ascii_case(&n.sha256))
        });
        let Some(n) = matches else {
            report.kept.push(note.clone());
            continue;
        };
        match disposal.dispose(bin, note, &n.sha256) {
            Ok(()) => {
                report.removed_notes.push(note.clone());
                if !work.note_removed(note, &mut report) {
                    return work.finish(plan, report);
                }
            }
            Err(why) => {
                report.bin_failures.push(Failure::new(note, why));
                report.kept.push(note.clone());
            }
        }
    }
    // The notes that stay, read again now that the others went: a copy one of them shows stays.
    for picture in &plan.pictures {
        if !listed.complete || !named_in(&listed, picture).is_empty() {
            report.held_back.push(picture.clone());
            continue;
        }
        if matches!(record.kind, Kind::Notes | Kind::Copies)
            && shows
                .get_or_insert_with(|| KeptNotes::of(record, &report.removed_notes))
                .show(picture)
        {
            report.shown.push(picture.clone());
            report.kept.push(picture.clone());
            continue;
        }
        if led_to(picture) {
            report.led_to.push(picture.clone());
            report.kept.push(picture.clone());
            continue;
        }
        let matches = record
            .pictures
            .iter()
            .find(|p| p.created && same_path(&p.path, picture))
            .filter(|p| {
                reach.allows(picture)
                    && has_extension(picture, &PICTURE_EXTENSIONS)
                    && original_there(p)
                    && digest_of(picture).is_some_and(|d| d.eq_ignore_ascii_case(&p.sha256))
            });
        let Some(p) = matches else {
            report.kept.push(picture.clone());
            continue;
        };
        match disposal.dispose(bin, picture, &p.sha256) {
            Ok(()) => {
                report.removed_pictures.push(picture.clone());
                if !work.save(&mut report, |remaining| {
                    for claim in remaining
                        .pictures
                        .iter_mut()
                        .filter(|p| same_path(&p.path, picture))
                    {
                        claim.created = false;
                    }
                }) {
                    return work.finish(plan, report);
                }
            }
            Err(why) => {
                report.bin_failures.push(Failure::new(picture, why));
                report.kept.push(picture.clone());
            }
        }
    }
    drop(disposal_lock);
    // 4. The group's library file, only when this run made it and it holds again exactly what
    //    it was made with: the heading and the `home:` line `create_group` wrote, worked out
    //    again from the record, or the text a run of links recorded. A file that only has that
    //    shape (another heading, another folder) is the owner's now and stays (review of
    //    mdedit #63, finding 3). It is read and removed through one handle: on Windows a
    //    save between the two is refused and the saving program must retry, on Unix it lands
    //    and the file is kept. Not while a note the bin would not take is
    //    still on disk: its `home:` is what lets the next undo reach that note (audit 4, A F2).
    if let Some(file) = &plan.group_file {
        if !report.bin_failures.is_empty() {
            report.group_kept = true;
        } else if reach.is_library_file(file) {
            let as_made = |bytes: &[u8]| group_as_made(record, library, file, bytes);
            let max = library::MAX_FILE_BYTES as u64;
            match library::LibraryLock::try_acquire(library) {
                Ok(_library_lock) => {
                    if writes.remove_file_checked(file, max, &as_made).is_ok() {
                        report.group_removed = true;
                        if !work.save(&mut report, |remaining| remaining.group.created = false) {
                            return work.finish(plan, report);
                        }
                    } else {
                        report.group_kept = true;
                    }
                }
                Err(e) => {
                    report.group_kept = true;
                    report.failures.push(Failure::new(file, e.to_string()));
                }
            }
        } else {
            report.group_kept = true;
        }
    }
    // 5. The folders this run made, only while empty, and never a link to one.
    for folder in &plan.folders {
        let real = folder
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink());
        if real && reach.allows(folder) && writes.remove_dir(folder, reach.home.as_deref()).is_ok()
        {
            report.folders_removed.push(folder.clone());
            if !work.save(&mut report, |remaining| {
                remaining.folders.retain(|f| !same_path(f, folder));
            }) {
                return work.finish(plan, report);
            }
        } else {
            report.folders_kept.push(folder.clone());
        }
    }
    report.kept.extend(plan.kept.iter().cloned());
    report.links_kept = plan.links_kept.clone();
    report.before = plan.before.clone();
    report.later = plan.later.clone();
    let mut shown = plan.shown.clone();
    shown.append(&mut report.shown);
    report.shown = shown;
    work.finish(plan, report)
}

/// The source's original and the note originals. A hand-edited record without the source,
/// or with two entries for it, cannot say that the source will get its original lines back.
fn parts_originals(record: &Record) -> Option<(&Original, &[Original])> {
    let (source, notes) = record.originals.split_first()?;
    (same_path(&source.path, &record.source.path)
        && source.len == record.source.len
        && source.sha256.eq_ignore_ascii_case(&record.source.sha256)
        && !notes.iter().any(|note| same_path(&note.path, &source.path)))
    .then_some((source, notes))
}

/// The recorded bytes are usable only when they really are the original the record names.
fn checked_original(original: &Original) -> Option<Vec<u8>> {
    let bytes = encoded(&original.text, original.bom);
    (bytes.len() as u64 == original.len
        && crate::update::sha256_hex(&bytes).eq_ignore_ascii_case(&original.sha256))
    .then_some(bytes)
}

/// Whether undo must put the source back (`true`), or it is already back (`false`). No note
/// can be put back if the source cannot be verified in one of those two states.
fn parts_source_needs_restore(source: &Original) -> Result<bool, &'static str> {
    match digest_of(&source.path) {
        Some(d) if d.eq_ignore_ascii_case(&source.sha256) => Ok(false),
        Some(d) if d.eq_ignore_ascii_case(&source.written) => Ok(true),
        Some(_) => Err("was changed since this run"),
        None => Err("is gone or could not be read"),
    }
}

fn parts_refusal(record: &Record, reason: &str) -> String {
    format!(
        "{} {reason}, so nothing is put back: the notes would lose the lines it gave them.",
        record.source_name()
    )
}

fn plan_parts(record: &Record, library: &Path) -> UndoPlan {
    let mut plan = UndoPlan::default();
    // The notes the run made are checked first: a record that names one no run of parts makes
    // is not acted on at all.
    if let Err(why) = made::check_made(record, library) {
        plan.refusal = Some(why);
        return plan;
    }
    let Some((source, notes)) = parts_originals(record) else {
        plan.refusal = Some(parts_refusal(
            record,
            "has no usable original in the record",
        ));
        return plan;
    };
    if checked_original(source).is_none() {
        plan.refusal = Some(parts_refusal(
            record,
            "has no usable original in the record",
        ));
        return plan;
    }
    match parts_source_needs_restore(source) {
        Ok(true) => plan.restore.push(source.path.clone()),
        Ok(false) => plan.restore_already_original += 1,
        Err(why) => {
            plan.refusal = Some(parts_refusal(record, why));
            return plan;
        }
    }
    // A destination the owner took away and a later run made again, with the very bytes this
    // run wrote there, is that run's note now: putting this run's original over it would take
    // the later run's lines away (review of toolkit #369, finding 5).
    let later = if notes.is_empty() {
        Later::default()
    } else {
        claimed_later(record, library)
    };
    for note in notes {
        if checked_original(note).is_none() {
            plan.notes_kept.push(note.path.clone());
            continue;
        }
        match digest_of(&note.path) {
            Some(d) if d.eq_ignore_ascii_case(&note.sha256) => plan.restore_already_original += 1,
            Some(d) if d.eq_ignore_ascii_case(&note.written) && later.made(&note.path) => {
                plan.later_unread.clone_from(&later.unread);
                plan.restore_later.push(note.path.clone());
            }
            Some(d) if d.eq_ignore_ascii_case(&note.written) => {
                plan.restore.push(note.path.clone());
            }
            Some(_) => plan.restore_kept.push(note.path.clone()),
            None => plan.restore_gone += 1,
        }
    }
    made::plan_made(record, library, &mut plan);
    plan
}

/// The source goes back first. Even if undo is interrupted, no destination loses its lines
/// before the source has them. A failed source write blocks all the notes and can be retried.
/// Undo itself calls [`undo_parts_making`]; this is its form without new notes, for tests.
#[cfg(test)]
fn undo_parts(
    path: &Path,
    record: &Record,
    library: &Path,
    plan: UndoPlan,
    mut report: UndoReport,
    writes: &seal::Writes,
) -> UndoReport {
    let revision = writes.record_text(path).expect("the test run record");
    let mut work = UndoWork::new(path, record, library, writes, revision, false);
    if !work.begin(&mut report) {
        report.plan = Some(plan);
        return report;
    }
    undo_parts_making(record, plan, report, work, None)
}

/// [`undo_parts`], and then the notes the run made ([`start_parts_new`]) with the application's
/// gate and bin, only once the source holds its original again.
fn undo_parts_making(
    record: &Record,
    plan: UndoPlan,
    mut report: UndoReport,
    mut work: UndoWork<'_>,
    made: Option<made::Undo<'_, '_>>,
) -> UndoReport {
    let Some((source, notes)) = parts_originals(record) else {
        report.refusal = Some(parts_refusal(
            record,
            "has no usable original in the record",
        ));
        return work.finish(plan, report);
    };
    let _source_lock = match crate::files::TargetLock::try_acquire(&source.path) {
        Ok(lock) => lock,
        Err(error) => {
            report.refusal = Some(parts_refusal(record, &error.to_string()));
            return work.finish(plan, report);
        }
    };
    match parts_source_needs_restore(source) {
        Ok(false) => {}
        Ok(true)
            if plan
                .restore
                .first()
                .is_some_and(|p| same_path(p, &source.path)) =>
        {
            let result = checked_original(source)
                .ok_or_else(|| io::Error::other("The record does not hold the original text."))
                .and_then(|bytes| {
                    work.writes.restore_guarded(
                        &source.path,
                        &bytes,
                        &source.written,
                        &_source_lock,
                        || Ok(()),
                    )
                });
            if let Err(error) = result {
                report
                    .failures
                    .push(Failure::new(&source.path, error.to_string()));
                report.refusal = Some(parts_refusal(record, "could not be put back"));
                return work.finish(plan, report);
            }
            report.restored.push(source.path.clone());
        }
        // An original that now holds the replacement was not offered in the question.
        Ok(true) => {
            report.refusal = Some(parts_refusal(
                record,
                "changed while undo was being prepared",
            ));
            return work.finish(plan, report);
        }
        Err(why) => {
            report.refusal = Some(parts_refusal(record, why));
            return work.finish(plan, report);
        }
    }
    report.kept.extend(plan.restore_kept.iter().cloned());
    report.restore_kept = plan.restore_kept.clone();
    report.kept.extend(plan.restore_later.iter().cloned());
    report.later.extend(plan.restore_later.iter().cloned());
    for note in &plan.notes_kept {
        report.kept.push(note.clone());
        report.failures.push(Failure::new(
            note,
            "The saved original could not be read.".to_string(),
        ));
    }
    for note in notes {
        if plan.restore.iter().any(|p| same_path(p, &note.path)) {
            if !parts_source_still_whole(source, &mut report) {
                return work.finish(plan, report);
            }
            if restore_original(note, note, &mut report, work.writes, Some(source))
                && !work.original_restored(&note.path, &mut report)
            {
                return work.finish(plan, report);
            }
        }
    }
    if let Some(made) = made
        && parts_source_still_whole(source, &mut report)
    {
        made.run(record, source, &plan, &mut report, &mut work);
    }
    #[cfg(test)]
    AFTER_PARTS_DISPOSAL.with(|hook| {
        if let Some(check) = hook.borrow_mut().take() {
            check();
        }
    });
    work.finish(plan, report)
}

#[cfg(test)]
thread_local! {
    static AFTER_PARTS_DISPOSAL: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

fn parts_source_still_whole(source: &Original, report: &mut UndoReport) -> bool {
    if digest_of(&source.path).is_some_and(|d| d.eq_ignore_ascii_case(&source.sha256)) {
        return true;
    }
    report.failures.push(Failure::new(
        &source.path,
        "It changed while undo was putting the notes back. Undo it again to put it back.",
    ));
    false
}

/// Undo of a rewrite (5.6, D-074): puts each original back while the file still holds what the
/// run wrote, and keeps any file changed since. Nothing is removed, and nothing is written to a
/// path the record does not name.
fn undo_rewrite(
    record: &Record,
    plan: UndoPlan,
    mut report: UndoReport,
    mut work: UndoWork<'_>,
) -> UndoReport {
    report.kept.extend(plan.restore_kept.iter().cloned());
    report.restore_kept = plan.restore_kept.clone();
    for (first, last) in rewrite_chains(record) {
        if plan.restore.iter().any(|p| same_path(p, &first.path))
            && restore_original(first, last, &mut report, work.writes, None)
            && !work.original_restored(&first.path, &mut report)
        {
            break;
        }
    }
    work.finish(plan, report)
}

fn restore_original(
    first: &Original,
    last: &Original,
    report: &mut UndoReport,
    writes: &seal::Writes,
    source: Option<&Original>,
) -> bool {
    // Read again just before writing: the file may have changed since the plan was made.
    if !digest_of(&first.path).is_some_and(|d| d.eq_ignore_ascii_case(&last.written)) {
        report.restore_kept.push(first.path.clone());
        report.kept.push(first.path.clone());
        return false;
    }
    let bytes = encoded(&first.text, first.bom);
    match writes.restore_checked(&first.path, &bytes, &last.written, || {
        if let Some(source) = source
            && !parts_source_still_whole(source, report)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The source changed before restoring this destination.",
            ));
        }
        Ok(())
    }) {
        Ok(()) => {
            report.restored.push(first.path.clone());
            true
        }
        Err(e) => {
            report
                .failures
                .push(Failure::new(&first.path, e.to_string()));
            false
        }
    }
}

/// The record that a retry will read. Each successful step spends its claim before the next
/// step starts, so an identical file or line the owner puts back belongs to the owner.
struct UndoWork<'a> {
    path: &'a Path,
    library: &'a Path,
    writes: &'a seal::Writes<'a>,
    remaining: Record,
    revision: String,
    intent: Vec<u8>,
    verified: bool,
    uncertain: bool,
}

impl<'a> UndoWork<'a> {
    fn new(
        path: &'a Path,
        record: &Record,
        library: &'a Path,
        writes: &'a seal::Writes<'a>,
        revision: String,
        verified: bool,
    ) -> Self {
        let mut remaining = record.clone();
        remaining.state = State::UndoPending;
        Self {
            path,
            library,
            writes,
            remaining,
            revision,
            intent: Vec::new(),
            verified,
            uncertain: false,
        }
    }

    fn begin(&mut self, report: &mut UndoReport) -> bool {
        match self.writes.record_text(self.path) {
            Ok(text) if text == self.revision => {}
            Ok(_) => {
                report.mark_error = Some(record_changed().to_string());
                return false;
            }
            Err(e) => {
                report.mark_error = Some(e.to_string());
                return false;
            }
        }
        // Each true -> false claim adds a byte. Successful steps shrink or keep the size of
        // every other field, including the fixed-length digests and the final "undone" state.
        let growth = undo_growth(&self.remaining);
        if self.remaining.to_json(self.library).len() as u64 + seal::SIGNATURE + growth > RECORD_MAX
        {
            report.refusal = Some("The run record has no room for undo checkpoints.".into());
            return false;
        }
        let intent = self.path.with_extension("undo-intent");
        self.intent = match fresh_intent(
            b"Undo started. Check the library and run record before clearing this intent.\n"
                .to_vec(),
        ) {
            Ok(intent) => intent,
            Err(e) => {
                report.mark_error = Some(e.to_string());
                return false;
            }
        };
        if let Err(e) = self.writes.create_new(&intent, &self.intent) {
            report.recovery = undo_recovery(self.path);
            if e.kind() == io::ErrorKind::AlreadyExists {
                report.refusal = Some(UNCERTAIN_UNDO.to_string());
            } else {
                report.mark_error = Some(e.to_string());
            }
            return false;
        }
        true
    }

    /// Save the spent claims. On failure the intent remains in place.
    fn save(&mut self, report: &mut UndoReport, consume: impl FnOnce(&mut Record)) -> bool {
        self.uncertain = true;
        consume(&mut self.remaining);
        self.checkpoint(report)
    }

    fn checkpoint(&mut self, report: &mut UndoReport) -> bool {
        match self
            .writes
            .checkpoint(&self.remaining, self.path, self.library, &self.revision)
        {
            Ok(revision) => {
                self.revision = revision;
                self.uncertain = false;
                true
            }
            Err(e) => {
                report.mark_error = Some(e.to_string());
                false
            }
        }
    }

    /// Take a group's lines out together. A gate refusal leaves the claims available to retry.
    /// A record-write failure after a successful removal stops undo before the next step.
    fn remove_links(
        &mut self,
        gate: &mut dyn Gate,
        file: &Path,
        removals: &[LinkRemoval],
        headings: &[Vec<String>],
        report: &mut UndoReport,
    ) -> bool {
        let receipt = self
            .remaining
            .added
            .iter()
            .position(|a| same_file(&a.file, file));
        let added = receipt.and_then(|i| self.remaining.added.get(i));
        let base = file.parent().unwrap_or(Path::new(""));
        let expected_after = added.and_then(|added| {
            let text = library_text_of(file)?;
            with_removals_verified_body(&text, removals, headings, base, added)
        });
        let removed = if !self.writes.may_rewrite(file) {
            Err(confined::outside(file).to_string())
        } else if self.verified {
            match added {
                Some(added) if expected_after.is_some() => {
                    gate.remove_links_verified(file, removals, headings, added)
                }
                _ => Err("The group changed before its links could be removed.".to_string()),
            }
        } else {
            match added {
                Some(added) => gate.remove_links_added(file, removals, headings, added),
                None => gate.remove_links(file, removals, headings),
            }
        };
        if let Err(why) = removed {
            report.failures.push(Failure::new(file, why));
            return !self.verified;
        }
        report.removed_links += removals.len();
        let matched_after = expected_after
            .filter(|expected| library_text_of(file).is_some_and(|text| text == *expected));
        if self.verified && matched_after.is_none() {
            self.uncertain = true;
            report.mark_error = Some(
                "The group changed during its verified unlink. Reconcile the undo before retrying."
                    .into(),
            );
            return false;
        }
        self.save(report, |remaining| {
            if let Some((at, after)) = receipt.zip(matched_after) {
                remaining.added[at].written = group_digest(&after);
            }
            if same_file(&remaining.group.file, file) {
                remaining.sections_added.clear();
                for removal in removals {
                    let Some(at) = remaining.notes.iter().position(|note| {
                        same_file(&note.path, &removal.path)
                            && sections_eq(&note.sections, &removal.sections)
                            && note.line.trim_end() == removal.line.trim_end()
                    }) else {
                        continue;
                    };
                    remaining.notes[at].line.clear();
                }
            }
        })
    }

    fn note_removed(&mut self, note: &Path, report: &mut UndoReport) -> bool {
        self.save(report, |remaining| {
            for claim in remaining
                .notes
                .iter_mut()
                .filter(|n| same_path(&n.path, note))
            {
                claim.created = false;
                claim.line.clear();
            }
        })
    }

    fn original_restored(&mut self, path: &Path, report: &mut UndoReport) -> bool {
        self.save(report, |remaining| {
            if remaining.kind == Kind::Parts {
                // Keep the originals for the parts record, which still needs to check the
                // source before removing notes. The former replacement no longer earns a write.
                for original in remaining
                    .originals
                    .iter_mut()
                    .filter(|o| same_path(&o.path, path))
                {
                    original.written.clone_from(&original.sha256);
                }
            } else {
                for original in remaining
                    .originals
                    .iter_mut()
                    .filter(|o| same_path(&o.path, path))
                {
                    original.written.clear();
                }
                // On a removed-original row, this flag records that undo created the
                // original again. Keep the row as a dependency for other restores.
                for removed in remaining
                    .removed
                    .iter_mut()
                    .filter(|r| same_path(&r.path, path))
                {
                    removed.created = true;
                }
            }
        })
    }

    fn finish(mut self, plan: UndoPlan, mut report: UndoReport) -> UndoReport {
        if report.mark_error.is_none() && (report.refusal.is_none() || !report.failures.is_empty())
        {
            if report.failures.is_empty() && report.bin_failures.is_empty() {
                let whole = self.remaining.kind != Kind::Parts
                    || self.remaining.originals.first_mut().is_some_and(|source| {
                        if parts_source_still_whole(source, &mut report) {
                            source.written.clone_from(&source.sha256);
                            true
                        } else {
                            false
                        }
                    });
                if whole {
                    self.remaining.state = State::Undone;
                }
            }
            report.marked = self.checkpoint(&mut report);
        }
        if !self.uncertain {
            let removed = match intent_bytes(self.path) {
                Ok(marker) if marker == self.intent => self
                    .writes
                    .remove_file(&self.path.with_extension("undo-intent"), None),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e),
                Ok(_) => Err(io::Error::other("The undo intent changed during undo.")),
            };
            if let Err(e) = removed {
                report.mark_error.get_or_insert_with(|| e.to_string());
            }
        }
        report.recovery = undo_recovery(self.path);
        report.plan = Some(plan);
        report
    }
}

/// A rewrite's originals, one pair per file in the order they were first written: the original
/// undo puts back, and the last one (whose `written` the file holds when nothing changed it
/// since). For a file rewritten more than once the first is the earliest original of the unbroken
/// chain that ends at the last, each one written over what the one before it wrote: a text the
/// owner put in the file between two of the run's writes is the farthest back undo goes, so an
/// edit of the owner's is never undone with the run.
fn rewrite_chains(record: &Record) -> Vec<(&Original, &Original)> {
    let mut chains: Vec<(&Original, &Original)> = Vec::new();
    for original in &record.originals {
        match chains
            .iter_mut()
            .find(|(first, _)| same_path(&first.path, &original.path))
        {
            Some((first, last)) => {
                if !original.sha256.eq_ignore_ascii_case(&last.written) {
                    *first = original;
                }
                *last = original;
            }
            None => chains.push((original, original)),
        }
    }
    chains
}

/// One picture (or copy) of a record as JSON: its original only when it has one.
fn picture_json(p: &PictureRec, library: &Path) -> String {
    let original = match &p.original {
        Some(o) => format!(
            ", \"original\": \"{}\", \"original_sha256\": \"{}\"",
            esc(&stored(o, library)),
            esc(&p.original_sha256)
        ),
        None => String::new(),
    };
    format!(
        "{{\"path\": \"{}\", \"created\": {}, \"sha256\": \"{}\"{original}}}",
        esc(&stored(&p.path, library)),
        p.created,
        esc(&p.sha256)
    )
}

/// One picture (or copy) read back from a record; `None` without a path.
fn picture_of(p: &Json, library: &Path) -> Option<PictureRec> {
    Some(PictureRec {
        path: resolved(p.get("path")?.str()?, library),
        created: p.get("created").and_then(Json::bool).unwrap_or(false),
        sha256: p
            .get("sha256")
            .and_then(Json::str)
            .unwrap_or_default()
            .to_string(),
        original: p
            .get("original")
            .and_then(Json::str)
            .map(|o| resolved(o, library)),
        original_sha256: p
            .get("original_sha256")
            .and_then(Json::str)
            .unwrap_or_default()
            .to_string(),
    })
}

/// Whether a note a run made may go as far as its original is concerned: any note but a copy
/// "Copy them in" made, and such a copy only while the record names its original and that file
/// is where it was with the digest it had, so undo never removes the only copy (Fable's review
/// of C1).
fn copy_may_go(record: &Record, note: &Path, back: &[PathBuf]) -> bool {
    record.kind != Kind::Copies
        || record
            .copied
            .iter()
            .find(|c| same_path(&c.path, note))
            .is_some_and(|c| {
                c.original
                    .as_ref()
                    .is_some_and(|o| original_there(c) || back.iter().any(|b| same_path(b, o)))
            })
}

/// Whether a "Move them in" record took the file at `path` away.
fn was_removed(record: &Record, path: &Path) -> bool {
    record.removed.iter().any(|r| same_path(&r.path, path))
}

/// The bytes a moved original is put back with: its text the record kept, or its copy's bytes
/// while they are the original's; `None` when neither is the file that was taken.
fn removed_bytes(record: &Record, r: &PictureRec) -> Option<Vec<u8>> {
    let bytes = match record
        .originals
        .iter()
        .find(|o| same_path(&o.path, &r.path))
    {
        Some(o) => encoded(&o.text, o.bom),
        None => read_regular(r.original.as_deref()?, DIGEST_MAX_BYTES, false)?,
    };
    crate::update::sha256_hex(&bytes)
        .eq_ignore_ascii_case(&r.sha256)
        .then_some(bytes)
}

/// What undo of a move puts back: each original whose path is free and whose bytes it has, in a
/// folder that is still there; each note it rewrote while it holds what the run wrote. One that
/// is there already as it was needs nothing; one changed since is kept, and listed.
fn put_back_plan(record: &Record, plan: &mut UndoPlan) {
    for r in record.removed.iter().filter(|r| !r.created) {
        match std::fs::symlink_metadata(&r.path) {
            Ok(_) if digest_of(&r.path).is_some_and(|d| d.eq_ignore_ascii_case(&r.sha256)) => {}
            Ok(_) => plan.put_back_kept.push(r.path.clone()),
            Err(_) => {
                let folder = r.path.parent().is_some_and(Path::is_dir);
                if folder && removed_bytes(record, r).is_some() {
                    plan.put_back.push(r.path.clone());
                } else {
                    plan.put_back_kept.push(r.path.clone());
                }
            }
        }
    }
    for o in &record.originals {
        if o.written.is_empty() || was_removed(record, &o.path) {
            continue;
        }
        match digest_of(&o.path) {
            Some(d) if d.eq_ignore_ascii_case(&o.written) => plan.put_back.push(o.path.clone()),
            Some(d) if d.eq_ignore_ascii_case(&o.sha256) => {}
            None => {}
            Some(_) => plan.put_back_kept.push(o.path.clone()),
        }
    }
}

/// Puts back what [`put_back_plan`] said, each read again just before: the originals first,
/// each made new where it was (never over a file), then the notes, each only while it holds what
/// the run wrote.
fn put_back(
    record: &Record,
    plan: &UndoPlan,
    report: &mut UndoReport,
    bin: &mut dyn Bin,
    work: &mut UndoWork<'_>,
) {
    let planned = |p: &Path| plan.put_back.iter().any(|r| same_path(r, p));
    for r in record.removed.iter().filter(|r| planned(&r.path)) {
        let Some(bytes) = removed_bytes(record, r) else {
            report.restore_kept.push(r.path.clone());
            report.kept.push(r.path.clone());
            continue;
        };
        match work.writes.create_new(&r.path, &bytes) {
            Ok(()) => {
                report.restored.push(r.path.clone());
                if !work.original_restored(&r.path, report) {
                    return;
                }
            }
            Err(e)
                if e.kind() == io::ErrorKind::AlreadyExists
                    || r.path
                        .symlink_metadata()
                        .is_err_and(|e| e.kind() == io::ErrorKind::NotFound) =>
            {
                report.failures.push(Failure::new(&r.path, e.to_string()));
            }
            Err(e) => {
                work.uncertain = true;
                report.mark_error = Some(format!(
                    "Restoring {} may have left a partial file: {e}",
                    r.path.display()
                ));
                return;
            }
        }
    }
    for o in record
        .originals
        .iter()
        .filter(|o| !was_removed(record, &o.path))
    {
        if !planned(&o.path) {
            continue;
        }
        // A note goes back to leading to an original only once that original is there again:
        // else it keeps leading to the copy, which is kept (Fable's review of C2, nit).
        let base = o.path.parent().unwrap_or(Path::new(""));
        let leads_to_one_not_back = record.removed.iter().any(|r| {
            !digest_of(&r.path).is_some_and(|d| d.eq_ignore_ascii_case(&r.sha256))
                && crate::moves::links_to(&o.text, base, &r.path)
        });
        if leads_to_one_not_back
            || bin.may_write(&o.path).is_err()
            || !digest_of(&o.path).is_some_and(|d| d.eq_ignore_ascii_case(&o.written))
        {
            report.restore_kept.push(o.path.clone());
            report.kept.push(o.path.clone());
            continue;
        }
        match work
            .writes
            .restore(&o.path, &encoded(&o.text, o.bom), &o.written)
        {
            Ok(()) => {
                report.restored.push(o.path.clone());
                if !work.original_restored(&o.path, report) {
                    return;
                }
            }
            Err(e) => report.failures.push(Failure::new(&o.path, e.to_string())),
        }
    }
    report
        .restore_kept
        .extend(plan.put_back_kept.iter().cloned());
    report.kept.extend(plan.put_back_kept.iter().cloned());
}

fn primary_picture(record: &Record, path: &Path) -> bool {
    record.kind == Kind::Copies && has_extension(path, &PICTURE_EXTENSIONS)
}

/// The notes of a [`Kind::Notes`] run that stay on disk after undo: every note the record names
/// but those in `going`, as each reads now. A note that is there and cannot be read as text (not a
/// regular file, too large, not UTF-8) may show any copy, so then every copy stays.
struct KeptNotes {
    /// Each note's path, its text, and its text in lower case.
    texts: Vec<(PathBuf, String, String)>,
    unreadable: bool,
}

impl KeptNotes {
    fn of(record: &Record, going: &[PathBuf]) -> Self {
        Self::of_paths(record.notes.iter().map(|note| &note.path), going)
    }

    fn of_paths<'a>(paths: impl Iterator<Item = &'a PathBuf>, going: &[PathBuf]) -> Self {
        let mut kept = KeptNotes {
            texts: Vec::new(),
            unreadable: false,
        };
        for path in paths.filter(|path| has_extension(path, &["md", "markdown"])) {
            if going.iter().any(|g| same_path(g, path))
                || kept.texts.iter().any(|(p, _, _)| same_path(p, path))
                || path
                    .symlink_metadata()
                    .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
            {
                continue;
            }
            match read_regular(path, DIGEST_MAX_BYTES, false)
                .and_then(|b| String::from_utf8(b).ok())
            {
                Some(text) => {
                    let lower = text.to_lowercase();
                    kept.texts.push((path.clone(), text, lower));
                }
                None => kept.unreadable = true,
            }
        }
        kept
    }

    fn links_to(&self, copy: &Path) -> bool {
        self.unreadable
            || self.texts.iter().any(|(note, text, _)| {
                crate::moves::links_to(text, note.parent().unwrap_or(Path::new("")), copy)
            })
    }

    /// Whether a note that stays shows `copy`: a Markdown link or picture that leads to it, or,
    /// so that a link written another way (HTML, a reference the reader does not take) never
    /// breaks, its file name anywhere in the note's text, as it is or with its spaces as `%20`.
    fn show(&self, copy: &Path) -> bool {
        if self.unreadable {
            return true;
        }
        let name = lower_name(copy);
        let encoded = name.replace(' ', "%20");
        self.texts.iter().any(|(note, text, lower)| {
            crate::moves::links_to(text, note.parent().unwrap_or(Path::new("")), copy)
                || (!name.is_empty() && (lower.contains(&name) || lower.contains(&encoded)))
        })
    }
}

/// Whether the file a picture was copied from is where it was, with the digest it had: always
/// for a picture that names no original.
fn original_there(picture: &PictureRec) -> bool {
    match &picture.original {
        None => true,
        Some(o) => digest_of(o).is_some_and(|d| d.eq_ignore_ascii_case(&picture.original_sha256)),
    }
}

/// Whether a library file holds nothing but its group's heading and its `home:` line.
/// A run of links makes a group from the library's template (heading, `home:` and the lines
/// that say what the file is), and records that text as the file's text before its links. Its
/// group goes when the file holds that text exactly again: nothing the owner wrote is in it.
fn holds_what_it_was_made_with(record: &Record, file: &Path, bytes: &[u8]) -> bool {
    if !matches!(record.kind, Kind::Links | Kind::Copies) || !record.group.created {
        return false;
    }
    let Some(added) = record.added.iter().find(|a| same_path(&a.file, file)) else {
        return false;
    };
    let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    std::str::from_utf8(body).is_ok_and(|now| now == added.before)
}

/// Whether `bytes`, the group's library file `file` as it reads now, are what this run made
/// the file with, so that removing it removes nothing of the owner's: its lines that are not
/// blank are exactly the heading and the `home:` line [`create_group`] wrote, worked out again
/// from the record's group ([`group_text`]), or the file is a run of links' whole text from
/// before its links ([`holds_what_it_was_made_with`]). A heading or a folder the owner changed
/// is a difference, and the file stays (review of mdedit #63, finding 3: any heading over any
/// `home:` line used to pass).
fn group_as_made(record: &Record, library: &Path, file: &Path, bytes: &[u8]) -> bool {
    fn lines(text: &str) -> Vec<&str> {
        text.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect()
    }
    let text = crate::files::decode(bytes).0;
    let made = group_text(&record.group, library);
    made.is_some_and(|made| lines(&made) == lines(&text))
        || holds_what_it_was_made_with(record, file, bytes)
}

// ---- finishing -----------------------------------------------------------------------------

/// What Finish did: the links it added, and the record it closed.
#[derive(Clone, Debug, Default)]
pub struct FinishReport {
    /// Undo needs reconciliation before Finish can change this run.
    pub recovery: Option<UndoRecovery>,
    pub added: usize,
    /// Notes the library file lists already: nothing to add for them.
    pub present: usize,
    /// Notes that are not on disk with the bytes the run wrote: gone, or changed since. They
    /// cannot be written again from the record, and are left out (audit 3, C4).
    pub left_out: Vec<PathBuf>,
    pub failures: Vec<Failure>,
    pub state: Option<State>,
    pub error: Option<String>,
}

/// Finishes a run that stopped before its links were written: every recorded note that is on
/// disk with the right bytes is linked, and the record is closed. A note that is not there
/// cannot be written again from the record (it holds ranges, not text), and is left out.
///
/// A record with no signature is written again as undo writes one: only inside the library's
/// runs folder, reached from the library folder opened when Finish starts, never through a
/// link put there since (review finding C7).
pub fn finish(path: &Path, record: &Record, library: &Path, gate: &mut dyn Gate) -> FinishReport {
    let mut report = FinishReport::default();
    let base = record_library(library);
    let library = base.as_ref();
    let lock = match RunLock::acquire(path) {
        Ok(lock) => lock,
        Err(e) => {
            report.error = Some(e.to_string());
            return report;
        }
    };
    if let Some(recovery) = undo_recovery(path) {
        report.recovery = Some(recovery);
        report.error = Some(UNCERTAIN_UNDO.to_string());
        return report;
    }
    if !record.state.live() {
        report.error = Some("This run is undone already.".to_string());
        return report;
    }
    if record.state == State::UndoPending {
        report.error =
            Some("This run is being undone: Undo it again to take the rest of it out.".to_string());
        return report;
    }
    if record.kind == Kind::Move {
        report.error = Some("A move has nothing to finish: it is put back or undone.".to_string());
        return report;
    }
    if record.kind == Kind::Rewrite {
        report.error = Some(
            "A rewrite has nothing to finish: its files are written or left alone.".to_string(),
        );
        return report;
    }
    if record.kind == Kind::Parts {
        report.error = Some("A run of parts cannot be finished from its record.".to_string());
        return report;
    }
    // Finish writes into the group's library file, so it reaches no further than undo does.
    let pinned = seal::pin(record, library);
    if let Err(why) = Reach::of(record, library) {
        report.error = Some(why);
        return report;
    }
    let expected = match record_revision(path, record, library, &lock) {
        Ok(expected) => expected,
        Err(e) => {
            report.error = Some(e.to_string());
            return report;
        }
    };
    let writes = seal::Writes::of(record, library, pinned);
    let present = read_regular(&record.group.file, library::MAX_FILE_BYTES as u64, true)
        .map(|b| library::parse(&crate::files::decode(&b).0, library));
    let mut links: Vec<Link> = Vec::new();
    for note in &record.notes {
        if !digest_of(&note.path).is_some_and(|d| d.eq_ignore_ascii_case(&note.sha256)) {
            report.left_out.push(note.path.clone());
            continue;
        }
        let already = present.as_ref().is_some_and(|p| {
            p.entries
                .iter()
                .any(|e| same_path(&e.path, &note.path) && sections_eq(&e.sections, &note.sections))
        });
        if already {
            report.present += 1;
            continue;
        }
        // The link is the recorded line, with the path as the line spells it: the same text a
        // write of the run would have put in the file, so that undo finds it as the run's own.
        let (title, written) = link_parts(&note.line);
        let path = if title.is_empty() || written.is_empty() {
            note.path.clone()
        } else {
            PathBuf::from(written)
        };
        links.push(Link {
            path,
            title,
            sections: note.sections.clone(),
            line: note.line.clone(),
        });
    }
    if !writes.record_text(path).is_ok_and(|text| text == expected) {
        report.error = Some(record_changed().to_string());
        return report;
    }
    let mut closed = record.clone();
    if !links.is_empty() {
        match add_reading(gate, &record.group.file, &links) {
            Ok(read) => {
                report.added = links.len();
                // The headings the file did not have when the add started: the run's own, so
                // undo takes them out again with its lines (audit 4, A F4), judged by the text
                // the add started from (review of toolkit #371, finding 8).
                closed.sections_added.extend(headings_added(
                    read.started.as_deref(),
                    library,
                    &links,
                    &record.sections_added,
                ));
                closed.keep_added(&record.group.file, read.kept, &links, library);
            }
            Err(why) => report.failures.push(Failure::new(&record.group.file, why)),
        }
    }
    closed.state = if report.failures.is_empty() {
        State::Done
    } else {
        State::LinksPending
    };
    match writes.checkpoint(&closed, path, library, &expected) {
        Ok(_) => report.state = Some(closed.state),
        Err(e) => report.error = Some(e.to_string()),
    }
    report
}

/// A recorded link line as its title and its path text: `- [Title](<path>)`.
fn link_parts(line: &str) -> (String, String) {
    let t = line.trim().trim_start_matches("- ").trim();
    if let Some(rest) = t.strip_prefix('[')
        && let Some((title, after)) = rest.split_once("](")
        && let Some(path) = after.strip_suffix(')')
    {
        let path = path.trim();
        let path = path
            .strip_prefix('<')
            .and_then(|p| p.strip_suffix('>'))
            .unwrap_or(path);
        return (title.to_string(), path.replace("%20", " "));
    }
    (String::new(), t.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    // In `runs/tests/`, where a module of this inline one is looked for: a `#[path]` that
    // climbs out of that directory with `..` resolves on Windows only, where it need not exist.
    mod copies;
    mod disposal;
    mod notes;
    mod parts_claims;
    mod parts_new;
    mod parts_review;
    mod parts_run;
    mod review_63;
    mod review_63_fixes;
    mod signed;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    pub(super) fn scratch(tag: &str) -> PathBuf {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("mdshared-runs-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch folder");
        dir
    }

    /// Audit 4, N2: a note whose path is 260 characters or more is inside its library; the
    /// long path is not read as outside it for its spelling.
    #[cfg(windows)]
    #[test]
    fn a_long_path_inside_the_library_is_inside_it() {
        let library = scratch("long");
        let note = library
            .join("a".repeat(100))
            .join("b".repeat(100))
            .join(format!("{}.md", "c".repeat(60)));
        write_file(&note, "# Long\n");
        assert!(note.as_os_str().len() >= 260, "{}", note.display());
        assert!(inside(&library, Path::new(""), &note));
        assert!(!inside(&library.join("a"), Path::new(""), &note));
        let _ = std::fs::remove_dir_all(&library);
    }

    fn write_file(path: &Path, text: &str) {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).expect("its folder");
        }
        std::fs::write(path, text).expect("a file");
    }

    /// The window's gate, without a window: the same library writers, the same checks, one
    /// atomic write. A test can make it refuse.
    struct TestGate {
        refusals: Vec<PathBuf>,
        added: Vec<(PathBuf, usize)>,
        removed: Vec<(PathBuf, usize)>,
        /// A gate that has not opted in to [`Gate::remove_links_added`]: the trait's own.
        plain: bool,
    }

    impl TestGate {
        fn new() -> TestGate {
            TestGate {
                refusals: Vec::new(),
                added: Vec::new(),
                removed: Vec::new(),
                plain: false,
            }
        }
    }

    impl Gate for TestGate {
        fn add_links(&mut self, file: &Path, links: &[Link]) -> Result<(), String> {
            self.add(file, links).map(|_| ())
        }

        fn add_links_read(
            &mut self,
            file: &Path,
            links: &[Link],
        ) -> Result<Option<LinksAdded>, String> {
            if self.plain {
                return self.add_links(file, links).map(|()| None);
            }
            self.add(file, links)
                .map(|(before, after)| Some(LinksAdded { before, after }))
        }

        fn remove_links(
            &mut self,
            file: &Path,
            links: &[LinkRemoval],
            headings: &[Vec<String>],
        ) -> Result<(), String> {
            if self.refusals.iter().any(|p| same_path(p, file)) {
                return Err("The group's library file has unsaved changes.".to_string());
            }
            self.remove_with(file, links, |text, base| {
                with_removals(text, links, headings, base)
            })
        }

        fn remove_links_added(
            &mut self,
            file: &Path,
            links: &[LinkRemoval],
            headings: &[Vec<String>],
            added: &Added,
        ) -> Result<(), String> {
            if self.plain {
                return self.remove_links(file, links, headings);
            }
            if self.refusals.iter().any(|p| same_path(p, file)) {
                return Err("The group's library file has unsaved changes.".to_string());
            }
            self.remove_with(file, links, |text, base| {
                with_removals_added(text, links, headings, base, added)
            })
        }

        fn remove_links_verified(
            &mut self,
            file: &Path,
            links: &[LinkRemoval],
            headings: &[Vec<String>],
            added: &Added,
        ) -> Result<(), String> {
            if self.refusals.iter().any(|p| same_path(p, file)) {
                return Err("The group's library file has unsaved changes.".to_string());
            }
            self.remove_with(file, links, |text, base| {
                with_removals_verified(text, links, headings, base, added)
            })
        }
    }

    impl TestGate {
        /// One add, checked and written as the window's gate does: gives the text it read and
        /// the text it wrote.
        fn add(&mut self, file: &Path, links: &[Link]) -> Result<(String, String), String> {
            if self.refusals.iter().any(|p| same_path(p, file)) {
                return Err("The group's library file has unsaved changes.".to_string());
            }
            let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
            let base = file.parent().unwrap_or(Path::new(""));
            let new = with_links_added(&text, links);
            if !check_links_added(
                &library::parse(&text, base),
                &library::parse(&new, base),
                links,
                base,
            ) {
                return Err(format!(
                    "the file would not read back as its notes: old {:?} new {:?} links {:?} text {:?}",
                    library::parse(&text, base)
                        .entries
                        .iter()
                        .map(|e| (&e.path, &e.sections, &e.title))
                        .collect::<Vec<_>>(),
                    library::parse(&new, base)
                        .entries
                        .iter()
                        .map(|e| (&e.path, &e.sections, &e.title))
                        .collect::<Vec<_>>(),
                    links
                        .iter()
                        .map(|l| (&l.path, &l.sections, &l.title))
                        .collect::<Vec<_>>(),
                    new
                ));
            }
            crate::settings::write_atomic(file, &new).map_err(|e| e.to_string())?;
            self.added.push((file.to_path_buf(), links.len()));
            Ok((text, new))
        }

        /// One removal, composed by `change`, checked and written as the window's gate does.
        fn remove_with(
            &mut self,
            file: &Path,
            links: &[LinkRemoval],
            change: impl FnOnce(&str, &Path) -> Option<String>,
        ) -> Result<(), String> {
            let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
            let base = file.parent().unwrap_or(Path::new(""));
            let new = change(&text, base).ok_or_else(|| "the file was not changed".to_string())?;
            if !check_links_removed(
                &library::parse(&text, base),
                &library::parse(&new, base),
                links,
                base,
            ) {
                return Err("the file would not read back as its notes".to_string());
            }
            crate::settings::write_atomic(file, &new).map_err(|e| e.to_string())?;
            self.removed.push((file.to_path_buf(), links.len()));
            Ok(())
        }
    }

    /// A plan of three notes in `library/Trip`, and a new group `Trip.md`.
    fn plan(library: &Path, source: &Path, notes: &[(&str, &str, &[&str])]) -> Request {
        let home = library.join("Trip");
        let mut items = Vec::new();
        for (i, (name, text, sections)) in notes.iter().enumerate() {
            let sections: Vec<String> = sections.iter().map(|s| s.to_string()).collect();
            let folder = library::note_folder(&home, &sections);
            let path = folder.join(format!("{name}.md"));
            items.push(NewNote {
                link_path: path
                    .strip_prefix(library)
                    .map(Path::to_path_buf)
                    .unwrap_or(path.clone()),
                path,
                text: text.to_string(),
                from_source: text.to_string(),
                title: name.to_string(),
                sections,
                ranges: vec![(i + 1, i + 1)],
                heading_shift: 0,
                title_added: false,
                already: false,
            });
        }
        let mut folders: Vec<PathBuf> = items
            .iter()
            .filter_map(|n| n.path.parent().map(Path::to_path_buf))
            .collect();
        folders.push(home.clone());
        folders.sort_by_key(|f| f.components().count());
        folders.dedup();
        Request {
            library: library.to_path_buf(),
            source: source.to_path_buf(),
            instruction: String::new(),
            sent: None,
            group: Group {
                name: "Trip".to_string(),
                file: library.join("Trip.md"),
                created: true,
                home,
            },
            folders,
            notes: items,
            pictures: Vec::new(),
        }
    }

    fn source(dir: &Path) -> PathBuf {
        let path = dir.join("Trip journal.md");
        write_file(&path, "# Japan\n\none\n\n## Asakusa\n\ntwo\n");
        path
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap_or_default()
    }

    #[test]
    fn a_write_makes_the_folders_the_notes_the_links_and_the_record() {
        let dir = scratch("ok");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let req = plan(
            &library,
            &source,
            &[
                ("Asakusa", "# Asakusa\n", &["Tokyo"]),
                ("Nara", "# Nara\n", &[]),
            ],
        );
        let mut gate = TestGate::new();
        let report = write_at(
            &req,
            &mut gate,
            secs_of("2026-11-21T14:03:11Z").expect("the stamp"),
            "2026-11-21T14:03:11Z",
        );
        assert_eq!(report.start_error, None);
        assert_eq!(report.notes(), 2);
        assert!(
            report.note_failures.is_empty(),
            "{:?}",
            report.note_failures
        );
        assert!(
            report.check_failures.is_empty(),
            "{:?}",
            report.check_failures
        );
        assert!(
            report.link_failures.is_empty(),
            "{:?}",
            report.link_failures
        );
        assert_eq!(report.state(), Some(State::Done));
        assert_eq!(read(&library.join("Trip/Tokyo/Asakusa.md")), "# Asakusa\n");
        let group = read(&library.join("Trip.md"));
        assert!(group.starts_with("# Trip\n"), "{group}");
        assert!(group.contains("home:"), "{group}");
        assert!(
            group.contains("- [Asakusa](Trip/Tokyo/Asakusa.md)"),
            "{group}"
        );
        // The record, its done file, and the digest of what was written.
        let record_path = report.record_path.expect("a record");
        assert!(record_path.ends_with("2026-11-21T14-03-11Z-split.json"));
        let text = read(&record_path);
        assert!(text.contains("\"state\": \"done\""), "{text}");
        assert!(text.contains("\"kind\": \"split\""), "{text}");
        let loaded = load(&record_path, &library).expect("the record reads");
        assert_eq!(loaded.notes.len(), 2);
        assert_eq!(
            loaded.notes[0].sha256,
            crate::update::sha256_hex(b"# Asakusa\n")
        );
        assert_eq!(loaded.state, State::Done);
        assert_eq!(
            loaded.source.sha256,
            crate::update::sha256_hex(&std::fs::read(&source).expect("the source"))
        );
        assert!(record_path.with_extension("done").is_file());
        // The source is untouched.
        assert_eq!(read(&source), "# Japan\n\none\n\n## Asakusa\n\ntwo\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_markdown_run_writes_the_model_text_and_undo_takes_it_out_again() {
        let dir = scratch("markdown");
        let library = dir.join("library");
        std::fs::create_dir_all(library.join("Notes")).expect("the library");
        let source = dir.join("pasta notes.txt");
        write_file(&source, "PASTA\n\nboil it.\n");
        let group = library.join("Notes.md");
        write_file(&group, "# Notes\nhome: Notes\n");
        let note = library.join("Notes/pasta-notes.md");
        let model = "# Pasta\n\n- Boil it.\n";
        let req = Request {
            library: library.clone(),
            source: source.clone(),
            instruction: "Format this text as Markdown".to_string(),
            sent: Some(Sent {
                connection: "claude-code".to_string(),
                model: "a model".to_string(),
                bytes: 20,
                requests: 1,
            }),
            group: Group {
                name: "Notes".to_string(),
                file: group.clone(),
                created: false,
                home: library.join("Notes"),
            },
            folders: Vec::new(),
            notes: vec![NewNote {
                link_path: PathBuf::from("Notes/pasta-notes.md"),
                path: note.clone(),
                text: model.to_string(),
                from_source: model.to_string(),
                title: "pasta notes".to_string(),
                sections: Vec::new(),
                ranges: Vec::new(),
                heading_shift: 0,
                title_added: false,
                already: false,
            }],
            pictures: Vec::new(),
        };
        let mut gate = TestGate::new();
        let report = write_note(&req, &mut gate);
        assert_eq!(report.start_error, None);
        assert_eq!(report.notes(), 1);
        assert!(
            report.note_failures.is_empty(),
            "{:?}",
            report.note_failures
        );
        assert_eq!(report.state(), Some(State::Done));
        // The note holds the model's text, and the group lists it in its own notes.
        assert_eq!(read(&note), model);
        assert_eq!(
            read(&group),
            "# Notes\nhome: Notes\n\n- [pasta notes](Notes/pasta-notes.md)\n"
        );
        // The source was read and never written.
        assert_eq!(read(&source), "PASTA\n\nboil it.\n");
        let record_path = report.record_path.clone().expect("a record");
        let record_name = record_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        assert!(record_name.ends_with("-markdown.json"), "{record_path:?}");
        let text = read(&record_path);
        assert!(text.contains("\"kind\": \"markdown\""), "{text}");
        let loaded = load(&record_path, &library).expect("the record reads");
        assert_eq!(loaded.kind, Kind::Markdown);
        assert_eq!(
            loaded.notes[0].sha256,
            crate::update::sha256_hex(model.as_bytes())
        );
        assert!(loaded.notes[0].created);
        // Undo: the line first, then the note, and the source is still there.
        let plan = prepare(&loaded, &library);
        assert!(plan.refusal.is_none(), "{:?}", plan.refusal);
        assert!(plan.acts(), "something to undo");
        let mut gate = TestGate::new();
        let undone = undo(&record_path, &loaded, &library, &mut gate);
        assert_eq!(undone.refusal, None);
        assert_eq!(undone.removed_notes, vec![note.clone()]);
        assert!(!note.exists());
        // The blank line the link was written after stays, as it does for a split's undo.
        assert_eq!(read(&group).trim_end(), "# Notes\nhome: Notes");
        assert_eq!(read(&source), "PASTA\n\nboil it.\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_markdown_run_refuses_a_name_that_is_taken_with_other_bytes() {
        let dir = scratch("markdown-taken");
        let library = dir.join("library");
        std::fs::create_dir_all(library.join("Notes")).expect("the library");
        let source = dir.join("pasta notes.txt");
        write_file(&source, "PASTA\n");
        let group = library.join("Notes.md");
        write_file(&group, "# Notes\nhome: Notes\n");
        let note = library.join("Notes/pasta-notes.md");
        write_file(&note, "# Somebody else's note\n");
        let req = Request {
            library: library.clone(),
            source,
            instruction: String::new(),
            sent: None,
            group: Group {
                name: "Notes".to_string(),
                file: group.clone(),
                created: false,
                home: library.join("Notes"),
            },
            folders: Vec::new(),
            notes: vec![NewNote {
                link_path: PathBuf::from("Notes/pasta-notes.md"),
                path: note.clone(),
                text: "# Pasta\n".to_string(),
                from_source: "# Pasta\n".to_string(),
                title: "pasta notes".to_string(),
                sections: Vec::new(),
                ranges: Vec::new(),
                heading_shift: 0,
                title_added: false,
                already: false,
            }],
            pictures: Vec::new(),
        };
        let mut gate = TestGate::new();
        let report = write_note(&req, &mut gate);
        assert_eq!(report.notes(), 0);
        assert_eq!(report.note_failures.len(), 1, "{:?}", report.note_failures);
        // The file is not replaced and no line is written for it.
        assert_eq!(read(&note), "# Somebody else's note\n");
        assert_eq!(read(&group), "# Notes\nhome: Notes\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn step_one_leaves_nothing_at_all_when_the_record_cannot_be_written() {
        let dir = scratch("step1");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        // A file where the records' folder would go.
        write_file(&library.join(RUNS_DIR), "not a folder");
        let source = source(&dir);
        let req = plan(&library, &source, &[("Asakusa", "# Asakusa\n", &[])]);
        let mut gate = TestGate::new();
        let report = write_at(&req, &mut gate, 1, "2026-11-21T14:03:11Z");
        let why = report.start_error.clone().expect("the run did not start");
        assert!(why.starts_with("The run could not start: "), "{why}");
        // Nothing: no folder, no note, no group, no link.
        let names: Vec<String> = std::fs::read_dir(&library)
            .expect("the library")
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec![RUNS_DIR], "{names:?}");
        assert!(!library.join("Trip").exists());
        assert!(gate.added.is_empty());
        assert_eq!(read(&source), "# Japan\n\none\n\n## Asakusa\n\ntwo\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn step_two_leaves_the_notes_that_needed_a_folder_it_could_not_make() {
        let dir = scratch("step2");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        // The group's folder is a file: no folder can be made inside it.
        write_file(&library.join("Trip"), "in the way");
        let source = source(&dir);
        let req = plan(&library, &source, &[("Asakusa", "# Asakusa\n", &["Tokyo"])]);
        let mut gate = TestGate::new();
        let report = write_at(&req, &mut gate, 2, "2026-11-21T14:03:11Z");
        assert!(!report.folder_failures.is_empty());
        assert_eq!(report.notes(), 0);
        assert_eq!(report.note_failures.len(), 1);
        assert!(report.linked.is_empty(), "nothing is linked");
        // What is left: the file that was in the way, and a record saying what failed.
        assert_eq!(read(&library.join("Trip")), "in the way");
        let record = read(&report.record_path.clone().expect("a record"));
        assert!(record.contains("\"state\": \"done\""), "{record}");
        // The library file was made and holds no link.
        let group = read(&library.join("Trip.md"));
        assert!(!group.contains("Asakusa"), "{group}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn step_three_leaves_the_picture_out_and_writes_the_note_anyway() {
        let dir = scratch("step3");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let mut req = plan(&library, &source, &[("Asakusa", "# Asakusa\n", &[])]);
        req.pictures.push(NewPicture {
            source: dir.join("missing.png"),
            folder: library.join("Trip"),
        });
        let mut gate = TestGate::new();
        let report = write_at(&req, &mut gate, 3, "2026-11-21T14:03:11Z");
        assert_eq!(report.picture_failures.len(), 1);
        assert!(!report.notes_written.is_empty());
        assert!(library.join("Trip/Asakusa.md").is_file());
        assert!(!library.join("Trip/missing.png").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn step_four_writes_the_others_and_never_replaces_the_file_that_was_there() {
        let dir = scratch("step4");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let req = plan(
            &library,
            &source,
            &[("One", "# One\n", &[]), ("Two", "# Two\n", &[])],
        );
        // A file of the same name, holding the owner's words.
        write_file(&library.join("Trip/One.md"), "# Mine\n");
        let mut gate = TestGate::new();
        let report = write_at(&req, &mut gate, 4, "2026-11-21T14:03:11Z");
        assert_eq!(report.note_failures.len(), 1);
        assert!(report.note_failures[0].why.contains("other contents"));
        assert_eq!(
            read(&library.join("Trip/One.md")),
            "# Mine\n",
            "never replaced"
        );
        assert_eq!(read(&library.join("Trip/Two.md")), "# Two\n");
        // Only the note that was written is linked.
        let group = read(&library.join("Trip.md"));
        assert!(!group.contains("One"), "{group}");
        assert!(group.contains("Two"), "{group}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn step_five_reports_a_note_that_does_not_read_back_and_leaves_the_file() {
        let dir = scratch("step5");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let mut req = plan(&library, &source, &[("One", "# Written\n", &[])]);
        // The text that was written and the lines it was made from do not agree: the check
        // catches what a broken writer would do.
        req.notes[0].from_source = "# Made from the source\n".to_string();
        let mut gate = TestGate::new();
        let report = write_at(&req, &mut gate, 5, "2026-11-21T14:03:11Z");
        assert_eq!(report.check_failures.len(), 1);
        assert_eq!(report.check_failures[0].why, "does not read back the same");
        // What is left: the note as it was written, unlinked.
        assert_eq!(read(&library.join("Trip/One.md")), "# Written\n");
        let group = read(&library.join("Trip.md"));
        assert!(!group.contains("[One]"), "{group}");
        assert!(gate.added.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn step_six_leaves_the_notes_unlinked_and_the_record_says_links_pending() {
        let dir = scratch("step6");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let req = plan(
            &library,
            &source,
            &[("One", "# One\n", &[]), ("Two", "# Two\n", &[])],
        );
        let mut gate = TestGate::new();
        gate.refusals.push(library.join("Trip.md"));
        let report = write_at(&req, &mut gate, 6, "2026-11-21T14:03:11Z");
        assert_eq!(report.state(), Some(State::LinksPending));
        assert_eq!(report.link_failures.len(), 1);
        // The notes are there, and the library file names neither.
        assert!(library.join("Trip/One.md").is_file());
        assert!(library.join("Trip/Two.md").is_file());
        let group = read(&library.join("Trip.md"));
        assert!(!group.contains("[One]"), "{group}");
        assert!(!group.contains("[Two]"), "{group}");
        // Finish links them, and closes the record.
        let record_path = report.record_path.clone().expect("a record");
        let record = load(&record_path, &library).expect("the record");
        let mut gate = TestGate::new();
        let done = finish(&record_path, &record, &library, &mut gate);
        assert_eq!(done.added, 2, "{:?}", done.failures);
        assert_eq!(done.state, Some(State::Done));
        let group = read(&library.join("Trip.md"));
        assert!(group.contains("[One]"), "{group}");
        let again = load(&record_path, &library).expect("the record");
        assert_eq!(again.state, State::Done);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn step_seven_leaves_the_run_whole_and_its_undo_refused_for_the_reason() {
        let dir = scratch("step7");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let runs = library.join(RUNS_DIR);
        std::fs::create_dir_all(&runs).expect("the runs folder");
        // The record can be made, and not written again.
        let _refused =
            crate::settings::refused::writes_to(&runs.join("2026-11-21T14-03-11Z-split.json"));
        let source = source(&dir);
        let req = plan(&library, &source, &[("One", "# One\n", &[])]);
        let mut gate = TestGate::new();
        let secs = secs_of("2026-11-21T14:03:11Z").expect("the stamp");
        let report = write_at(&req, &mut gate, secs, "2026-11-21T14:03:11Z");
        assert!(report.close_error.is_some(), "the close failed");
        assert!(!report.closed);
        // The run still counts: the note, the link, and the record at "writing".
        assert!(library.join("Trip/One.md").is_file());
        assert!(read(&library.join("Trip.md")).contains("[One]"));
        let record_path = report.record_path.clone().expect("a record");
        let record = load(&record_path, &library).expect("the record");
        assert_eq!(record.state, State::Writing);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_source_in_the_recycle_bin_that_is_not_back_refuses_undo_and_keeps_every_note() {
        let dir = scratch("undo-source");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let req = plan(&library, &source, &[("One", "# One\n", &[])]);
        let mut gate = TestGate::new();
        let report = write_at(&req, &mut gate, 7, "2026-11-21T14:03:11Z");
        let record_path = report.record_path.clone().expect("a record");
        let mut record = load(&record_path, &library).expect("the record");
        // As if phase T had put the source away.
        record.source.recycled = true;
        record.source.sha256 = crate::update::sha256_hex(b"another file");
        let plan = prepare(&record, &library);
        let why = plan.refusal.clone().expect("refused");
        assert_eq!(
            why,
            "Put \u{2018}Trip journal.md\u{2019} back from the Recycle Bin first, then undo."
        );
        assert!(plan.notes.is_empty(), "nothing would be removed");
        let mut gate = TestGate::new();
        let done = undo(&record_path, &record, &library, &mut gate);
        assert!(done.refusal.is_some());
        assert!(library.join("Trip/One.md").is_file(), "the note stays");
        assert!(read(&library.join("Trip.md")).contains("[One]"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A bin of the test's own: a folder it moves files into, and the calls it was given. No
    /// system bin is touched.
    struct TestBin {
        into: PathBuf,
        calls: Vec<PathBuf>,
        refuse: Option<String>,
    }

    impl TestBin {
        fn new(dir: &Path) -> TestBin {
            let into = dir.join("bin");
            std::fs::create_dir_all(&into).expect("the bin");
            TestBin {
                into,
                calls: Vec::new(),
                refuse: None,
            }
        }
        /// Where `path` went.
        fn held(&self, path: &Path) -> PathBuf {
            self.into.join(path.file_name().unwrap_or_default())
        }
    }

    impl Bin for TestBin {
        fn recycle(&mut self, path: &Path) -> Result<(), String> {
            self.calls.push(path.to_path_buf());
            if let Some(why) = &self.refuse {
                return Err(why.clone());
            }
            std::fs::rename(path, self.held(path)).map_err(|e| e.to_string())
        }
    }

    /// A written run of one note, ready for step 8.
    fn written(tag: &str) -> (PathBuf, PathBuf, PathBuf, Request, Report) {
        let dir = scratch(tag);
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let req = plan(
            &library,
            &source,
            &[("One", "# One\n", &[]), ("Two", "# Two\n", &["Tokyo"])],
        );
        let mut gate = TestGate::new();
        let report = write_at(&req, &mut gate, 9, "2026-11-21T14:03:11Z");
        assert_eq!(report.state(), Some(State::Done));
        (dir, library, source, req, report)
    }

    #[test]
    fn step_eight_puts_the_source_in_the_bin_last_and_the_record_says_so() {
        let (dir, library, source, req, mut report) = written("step8");
        let mut bin = TestBin::new(&dir);
        assert_eq!(
            recycle_source(&mut report, &req, &library, &mut bin),
            Ok(())
        );
        assert_eq!(bin.calls, vec![source.clone()]);
        assert!(!source.exists(), "the original is in the bin");
        assert!(bin.held(&source).is_file());
        // The record on disk says so, and undo asks for it back before anything goes.
        let record_path = report.record_path.clone().expect("a record");
        let record = load(&record_path, &library).expect("the record");
        assert!(record.source.recycled);
        assert_eq!(record.state, State::Done);
        assert!(read(&record_path.with_extension("done")).contains("recycled"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn step_eight_is_cancelled_by_a_note_that_was_not_written() {
        let dir = scratch("step8-note");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let req = plan(
            &library,
            &source,
            &[("One", "# One\n", &[]), ("Two", "# Two\n", &[])],
        );
        // The owner's file where the second note would go: that note is not written.
        write_file(&library.join("Trip/Two.md"), "# Mine\n");
        let mut gate = TestGate::new();
        let mut report = write_at(&req, &mut gate, 10, "2026-11-21T14:03:11Z");
        assert_eq!(report.note_failures.len(), 1);
        let mut bin = TestBin::new(&dir);
        let why = recycle_source(&mut report, &req, &library, &mut bin).expect_err("cancelled");
        assert_eq!(why, "not every note was written, read back and listed");
        assert!(bin.calls.is_empty(), "the bin is never asked");
        assert!(source.is_file(), "the original is where it was");
        let record =
            load(&report.record_path.clone().expect("a record"), &library).expect("the record");
        assert!(!record.source.recycled);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn step_eight_is_cancelled_by_a_note_that_does_not_read_back() {
        let dir = scratch("step8-check");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let mut req = plan(&library, &source, &[("One", "# Written\n", &[])]);
        req.notes[0].from_source = "# Made from the source\n".to_string();
        let mut gate = TestGate::new();
        let mut report = write_at(&req, &mut gate, 11, "2026-11-21T14:03:11Z");
        let mut bin = TestBin::new(&dir);
        assert!(recycle_source(&mut report, &req, &library, &mut bin).is_err());
        assert!(bin.calls.is_empty());
        assert!(source.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn step_eight_is_cancelled_when_the_library_file_was_not_updated() {
        let dir = scratch("step8-links");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let req = plan(&library, &source, &[("One", "# One\n", &[])]);
        let mut gate = TestGate::new();
        gate.refusals.push(library.join("Trip.md"));
        let mut report = write_at(&req, &mut gate, 12, "2026-11-21T14:03:11Z");
        let mut bin = TestBin::new(&dir);
        assert!(recycle_source(&mut report, &req, &library, &mut bin).is_err());
        assert!(bin.calls.is_empty());
        assert!(source.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn step_eight_is_cancelled_by_a_source_changed_between_reading_and_writing() {
        let (dir, library, source, req, mut report) = written("step8-changed");
        // The owner saved the document while the notes were being written.
        write_file(&source, "# Japan\n\none, and a line more\n");
        let mut bin = TestBin::new(&dir);
        let why = recycle_source(&mut report, &req, &library, &mut bin).expect_err("cancelled");
        assert_eq!(why, "it has changed since the notes were cut from it");
        assert!(bin.calls.is_empty());
        assert_eq!(read(&source), "# Japan\n\none, and a line more\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn step_eight_that_the_bin_refuses_leaves_the_source_and_the_record_as_they_were() {
        let (dir, library, source, req, mut report) = written("step8-refused");
        let mut bin = TestBin::new(&dir);
        bin.refuse = Some("the item is too large for the Recycle Bin".to_string());
        let why = recycle_source(&mut report, &req, &library, &mut bin).expect_err("refused");
        assert_eq!(why, "the item is too large for the Recycle Bin");
        assert!(source.is_file());
        let record =
            load(&report.record_path.clone().expect("a record"), &library).expect("the record");
        assert!(!record.source.recycled);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn undo_is_refused_while_the_recycled_source_is_away_and_runs_once_it_is_back() {
        let (dir, library, source, req, mut report) = written("step8-undo");
        let mut bin = TestBin::new(&dir);
        recycle_source(&mut report, &req, &library, &mut bin).expect("recycled");
        let record_path = report.record_path.clone().expect("a record");
        let record = load(&record_path, &library).expect("the record");
        // Away: refused, and every note stays.
        let mut gate = TestGate::new();
        let done = undo(&record_path, &record, &library, &mut gate);
        assert_eq!(
            done.refusal.as_deref(),
            Some("Put \u{2018}Trip journal.md\u{2019} back from the Recycle Bin first, then undo.")
        );
        assert!(library.join("Trip/One.md").is_file());
        // Restored by the owner: undo runs.
        std::fs::rename(bin.held(&source), &source).expect("restored");
        let mut gate = TestGate::new();
        let done = undo(&record_path, &record, &library, &mut gate);
        assert_eq!(done.refusal, None);
        assert_eq!(done.removed_notes.len(), 2);
        assert!(!library.join("Trip/One.md").exists());
        assert!(source.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn undo_with_a_bin_hands_it_the_notes_and_keeps_one_it_refuses() {
        let (dir, library, _source, _req, report) = written("undo-bin");
        let record_path = report.record_path.clone().expect("a record");
        let record = load(&record_path, &library).expect("the record");
        let mut bin = TestBin::new(&dir);
        let mut gate = TestGate::new();
        let done = undo_with(&record_path, &record, &library, &mut gate, &mut bin);
        assert_eq!(done.refusal, None);
        assert_eq!(done.removed_notes.len(), 2);
        assert_eq!(bin.calls.len(), 2, "both notes went through the bin");
        assert!(bin.held(&library.join("Trip/One.md")).is_file());
        assert!(!library.join("Trip/One.md").exists());

        // A bin that refuses keeps the note, and says why.
        let (dir2, library2, _s, _r, report2) = written("undo-bin-refused");
        let record_path2 = report2.record_path.clone().expect("a record");
        let record2 = load(&record_path2, &library2).expect("the record");
        let mut bin2 = TestBin::new(&dir2);
        bin2.refuse = Some("blocked by policy".to_string());
        let mut gate = TestGate::new();
        let done = undo_with(&record_path2, &record2, &library2, &mut gate, &mut bin2);
        assert!(done.removed_notes.is_empty());
        assert_eq!(done.bin_failures.len(), 2);
        assert_eq!(done.bin_failures[0].why, "blocked by policy");
        assert!(library2.join("Trip/One.md").is_file(), "kept");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn listed_in_names_the_groups_that_list_a_file() {
        let dir = scratch("listed-in");
        let library = dir.join("library");
        let note = dir.join("Trip journal.md");
        write_file(&note, "# Japan\n");
        write_file(
            &library.join("Trips.md"),
            &format!("# Trips\n\n- [Journal]({})\n", note.display()),
        );
        write_file(&library.join("Other.md"), "# Other\n\n- [Else](else.md)\n");
        assert_eq!(listed_in(&library, &note), vec!["Trips".to_string()]);
        assert!(listed_in(&library, &dir.join("nowhere.md")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn undo_takes_the_links_out_first_then_the_notes_the_group_and_the_folders() {
        let dir = scratch("undo");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let req = plan(
            &library,
            &source,
            &[("One", "# One\n", &["Tokyo"]), ("Two", "# Two\n", &[])],
        );
        let mut gate = TestGate::new();
        let report = write_at(&req, &mut gate, 8, "2026-11-21T14:03:11Z");
        assert_eq!(report.state(), Some(State::Done));
        let record_path = report.record_path.clone().expect("a record");
        let record = load(&record_path, &library).expect("the record");
        let mut gate = TestGate::new();
        let done = undo(&record_path, &record, &library, &mut gate);
        assert_eq!(done.refusal, None);
        assert_eq!(done.removed_notes.len(), 2);
        assert_eq!(done.removed_links, 2);
        assert!(done.group_removed);
        assert_eq!(done.folders_removed.len(), 2, "{:?}", done.folders_removed);
        // Everything the run made is gone; the source is where it was.
        assert!(!library.join("Trip").exists());
        assert!(!library.join("Trip.md").exists());
        assert!(source.is_file());
        // The record is marked and stays.
        let again = load(&record_path, &library).expect("the record stays");
        assert_eq!(again.state, State::Undone);
        assert!(prepare(&again, &library).refusal.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_large_unrelated_root_note_does_not_block_split_undo() {
        let dir = scratch("undo-large-loose-note");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).unwrap();
        let source = source(&dir);
        let req = plan(&library, &source, &[("One", "# One\n", &[])]);
        let report = write_at(&req, &mut TestGate::new(), 9, "2026-11-21T14:03:11Z");
        let path = report.record_path.unwrap();
        let loose = library.join("Loose.md");
        let bytes = "x".repeat(crate::library::MAX_FILE_BYTES + 1);
        write_file(&loose, &bytes);
        let record = load(&path, &library).unwrap();
        assert_eq!(prepare(&record, &library).notes.len(), 1);
        let done = undo(&path, &record, &library, &mut TestGate::new());
        assert_eq!(done.removed_notes.len(), 1, "{:?}", done.refusal);
        assert_eq!(load(&path, &library).unwrap().state, State::Undone);
        assert!(read(&loose) == bytes);
    }

    #[test]
    fn undo_keeps_a_note_the_owner_changed_and_a_link_the_owner_edited() {
        let dir = scratch("undo-kept");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let req = plan(
            &library,
            &source,
            &[("One", "# One\n", &[]), ("Two", "# Two\n", &[])],
        );
        let mut gate = TestGate::new();
        let report = write_at(&req, &mut gate, 9, "2026-11-21T14:03:11Z");
        let record_path = report.record_path.clone().expect("a record");
        // The owner changes one note and edits the other's line in the library file.
        write_file(&library.join("Trip/One.md"), "# One, changed\n");
        let group = read(&library.join("Trip.md"));
        let edited = group.replace("[Two]", "[Two, renamed]");
        write_file(&library.join("Trip.md"), &edited);
        let record = load(&record_path, &library).expect("the record");
        let plan = prepare(&record, &library);
        assert_eq!(plan.kept.len(), 1, "{:?}", plan.kept);
        assert_eq!(plan.notes_kept.len(), 1, "{:?}", plan.notes_kept);
        assert_eq!(plan.links_kept.len(), 1, "{:?}", plan.links_kept);
        let words = plan.sentence("Trip");
        assert!(
            words.contains("1 note was changed since and is kept."),
            "{words}"
        );
        assert!(
            words.contains("1 line was edited or moved since and is kept, with its note."),
            "{words}"
        );
        let mut gate = TestGate::new();
        let done = undo(&record_path, &record, &library, &mut gate);
        // The line the owner edited is kept, and a note a library line still lists is kept with
        // it: no line is left naming a file that undo removed.
        assert!(done.removed_notes.is_empty(), "{:?}", done.removed_notes);
        assert_eq!(read(&library.join("Trip/Two.md")), "# Two\n");
        assert_eq!(read(&library.join("Trip/One.md")), "# One, changed\n");
        let group = read(&library.join("Trip.md"));
        assert!(
            group.contains("[One]"),
            "the kept note's line stays: {group}"
        );
        assert!(group.contains("[Two, renamed]"), "{group}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `prepare` reads the disk and `undo` reads it again, which looks like the same question
    /// asked twice until the file changes between them: the editor asks, the owner saves over a
    /// note while the question is on screen, and the answer is already stale. The second hash is
    /// the one that decides, so a note written to between the two calls is kept.
    #[test]
    fn a_note_changed_after_undo_was_worked_out_is_still_kept() {
        let dir = scratch("undo-raced");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let req = plan(
            &library,
            &source,
            &[("One", "# One\n", &[]), ("Two", "# Two\n", &[])],
        );
        let mut gate = TestGate::new();
        let report = write_at(&req, &mut gate, 9, "2026-11-21T14:03:11Z");
        let record_path = report.record_path.clone().expect("a record");
        let record = load(&record_path, &library).expect("the record");
        // Worked out while both notes are untouched: undo would remove both.
        let plan = prepare(&record, &library);
        assert_eq!(plan.notes.len(), 2, "{:?}", plan.notes);
        assert!(plan.kept.is_empty(), "{:?}", plan.kept);
        // The owner saves over one of them before pressing Undo.
        let one = library.join("Trip").join("One.md");
        write_file(&one, "# One, saved while the question was up\n");
        let mut gate = TestGate::new();
        let done = undo(&record_path, &record, &library, &mut gate);
        assert_eq!(
            done.removed_notes,
            vec![library.join("Trip/Two.md")],
            "only the note that is still ours goes"
        );
        assert_eq!(
            read(&one),
            "# One, saved while the question was up\n",
            "the note written between the two reads is kept, whatever the plan said"
        );
        assert!(
            done.kept.iter().any(|p| same_path(p, &one)),
            "{:?}",
            done.kept
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn undo_leaves_a_group_file_that_holds_more_than_its_heading_and_its_home() {
        let dir = scratch("undo-group");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let req = plan(&library, &source, &[("One", "# One\n", &[])]);
        let mut gate = TestGate::new();
        let report = write_at(&req, &mut gate, 10, "2026-11-21T14:03:11Z");
        let record_path = report.record_path.clone().expect("a record");
        // The owner writes something of their own into the group's file.
        let group = format!("{}Mine to keep.\n", read(&library.join("Trip.md")));
        write_file(&library.join("Trip.md"), &group);
        let record = load(&record_path, &library).expect("the record");
        let mut gate = TestGate::new();
        let done = undo(&record_path, &record, &library, &mut gate);
        assert!(done.group_kept && !done.group_removed);
        let group = read(&library.join("Trip.md"));
        assert!(group.contains("Mine to keep."), "{group}");
        assert!(!group.contains("[One]"), "{group}");
        // The folder held no file of the owner's own, so it went.
        assert!(done.folders_removed.contains(&library.join("Trip")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A record is a file in `.runs`, and undo deletes and writes what it names. One that names
    /// a path outside the library folder and the group's folder is not a record this program
    /// wrote (the write refuses those, 4.1 and 6.2), so undo acts on none of it.
    #[test]
    fn undo_removes_nothing_when_the_record_names_a_path_outside_the_library_and_the_groups_folder()
    {
        let dir = scratch("undo-outside");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let req = plan(&library, &source, &[("One", "# One\n", &[])]);
        let mut gate = TestGate::new();
        let report = write_at(&req, &mut gate, 13, "2026-11-21T14:03:11Z");
        let record_path = report.record_path.clone().expect("a record");
        let good = load(&record_path, &library).expect("the record");
        // The owner's own files, with the digests a hostile record would carry: what it takes is
        // the path, not the hash.
        let mine = dir.join("My own notes.md");
        write_file(&mine, "words I wrote\n");
        let own_group = dir.join("My own group.md");
        write_file(&own_group, "# Mine\nhome: Mine\n");
        let outside_folder = dir.join("work");
        std::fs::create_dir_all(&outside_folder).expect("the folder");
        let digest = |text: &str| crate::update::sha256_hex(text.as_bytes());
        // The record a hostile `.runs` file holds: the owner's own note, with its real digest.
        let mut note = good.clone();
        note.notes[0].path = mine.clone();
        note.notes[0].sha256 = digest("words I wrote\n");
        // Undo refuses, and removes neither the owner's file nor the run's own note, which it
        // would otherwise take.
        let mut gate = TestGate::new();
        let done = undo(&record_path, &note, &library, &mut gate);
        assert!(done.refusal.is_some());
        assert!(gate.removed.is_empty(), "{:?}", gate.removed);
        assert_eq!(
            read(&mine),
            "words I wrote\n",
            "the owner's file is untouched"
        );
        assert_eq!(
            read(&library.join("Trip/One.md")),
            "# One\n",
            "and the run's own note is not removed either"
        );
        assert!(read(&library.join("Trip.md")).contains("[One]"));
        assert_eq!(
            load(&record_path, &library).expect("the record").state,
            State::Done
        );
        // The same refusal for a picture, a folder and the group's library file, and nothing is
        // planned for any of them either: the confinement is decided before any removal.
        let mut picture = good.clone();
        picture.pictures.push(PictureRec {
            path: mine.clone(),
            created: true,
            sha256: digest("words I wrote\n"),
            original: None,
            original_sha256: String::new(),
        });
        let mut folder = good.clone();
        folder.folders = vec![outside_folder.clone()];
        let mut group = good.clone();
        group.group.file = own_group.clone();
        for record in [&note, &picture, &folder, &group] {
            let plan = prepare(record, &library);
            let why = plan.refusal.clone().expect("refused");
            assert!(
                why.ends_with(
                    "is outside the library and the group's folder, so this run is not undone."
                ),
                "{why}"
            );
            assert!(plan.notes.is_empty(), "{:?}", plan.notes);
            assert!(plan.pictures.is_empty(), "{:?}", plan.pictures);
            assert!(plan.folders.is_empty(), "{:?}", plan.folders);
            assert!(plan.links.is_empty(), "{:?}", plan.links);
            assert!(plan.group_file.is_none(), "{:?}", plan.group_file);
        }
        assert_eq!(read(&own_group), "# Mine\nhome: Mine\n");
        assert!(outside_folder.is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A library file the owner's editor wrote with CRLF comes back with CRLF: undo's own
    /// removal of a section heading keeps the file's endings, as every writer in
    /// `crate::library` does.
    #[test]
    fn undo_keeps_the_line_endings_of_a_crlf_library_file() {
        let dir = scratch("undo-crlf");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        // A group that is there already, so undo keeps its file and takes the heading out of it.
        write_file(&library.join("Trip.md"), "# Trip\nhome: Trip\n");
        let mut req = plan(&library, &source, &[("One", "# One\n", &["Tokyo"])]);
        req.group.created = false;
        let mut gate = TestGate::new();
        let report = write_at(&req, &mut gate, 14, "2026-11-21T14:03:11Z");
        let record_path = report.record_path.clone().expect("a record");
        let lf = read(&library.join("Trip.md"));
        assert!(lf.contains("\n\n## Tokyo\n"), "{lf:?}");
        // The file with the endings the owner's editor gives it.
        write_file(&library.join("Trip.md"), &lf.replace('\n', "\r\n"));
        let record = load(&record_path, &library).expect("the record");
        let mut gate = TestGate::new();
        let done = undo(&record_path, &record, &library, &mut gate);
        assert_eq!(done.removed_links, 1);
        assert_eq!(done.removed_notes.len(), 1);
        let after = String::from_utf8(
            std::fs::read(library.join("Trip.md")).expect("the group's file stays"),
        )
        .expect("utf-8");
        assert!(
            !after.replace("\r\n", "").contains('\n'),
            "every line keeps CRLF: {after:?}"
        );
        assert!(after.starts_with("# Trip\r\nhome: Trip\r\n"), "{after:?}");
        assert!(!after.contains("## Tokyo"), "{after:?}");
        assert!(!after.contains("[One]"), "{after:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The group's library file is open with unsaved changes, so the gate refuses to take the
    /// lines out. The notes must stay, because their lines are still in the file, and the record
    /// must not say "undone": the press can be made again.
    #[test]
    fn an_undo_whose_links_could_not_be_taken_out_keeps_the_notes_and_is_not_undone() {
        let dir = scratch("undo-refused");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let req = plan(
            &library,
            &source,
            &[("One", "# One\n", &[]), ("Two", "# Two\n", &[])],
        );
        let mut gate = TestGate::new();
        let report = write_at(&req, &mut gate, 12, "2026-11-21T14:03:11Z");
        let record_path = report.record_path.clone().expect("a record");
        let record = load(&record_path, &library).expect("the record");
        let mut gate = TestGate::new();
        gate.refusals.push(library.join("Trip.md"));
        let done = undo(&record_path, &record, &library, &mut gate);
        assert_eq!(done.removed_links, 0);
        assert!(done.removed_notes.is_empty(), "{:?}", done.removed_notes);
        assert_eq!(done.held_back.len(), 2, "{:?}", done.held_back);
        assert_eq!(done.failures.len(), 1, "{:?}", done.failures);
        // Exactly what is left: both notes, both lines, and a record that can be tried again.
        assert_eq!(read(&library.join("Trip/One.md")), "# One\n");
        assert_eq!(read(&library.join("Trip/Two.md")), "# Two\n");
        let group = read(&library.join("Trip.md"));
        assert!(group.contains("[One]"), "{group}");
        assert!(group.contains("[Two]"), "{group}");
        let again = load(&record_path, &library).expect("the record stays");
        // "Undo pending", not "links pending": the owner asked for the run to go, so Finish is
        // not what comes next (audit 4, A F3).
        assert_eq!(again.state, State::UndoPending);
        assert!(again.state.live(), "Undo is offered again");
        assert!(!again.state.finishable());
        let mut gate = TestGate::new();
        let finished = finish(&record_path, &again, &library, &mut gate);
        assert!(finished.error.is_some(), "{finished:?}");
        assert_eq!(
            load(&record_path, &library).expect("the record").state,
            State::UndoPending
        );
        // With the file saved or closed, the same press finishes the job.
        let mut gate = TestGate::new();
        let done = undo(&record_path, &again, &library, &mut gate);
        assert!(done.failures.is_empty(), "{:?}", done.failures);
        assert_eq!(done.removed_links, 2);
        assert_eq!(done.removed_notes.len(), 2);
        assert!(done.marked);
        assert!(!library.join("Trip/One.md").exists());
        assert!(!library.join("Trip/Two.md").exists());
        assert_eq!(
            load(&record_path, &library)
                .expect("the record stays")
                .state,
            State::Undone
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_record_reads_back_with_its_paths_and_survives_a_hostile_file() {
        let dir = scratch("json");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let record = Record {
            version: 1,
            kind: Kind::Split,
            started: "2026-11-21T14:03:11Z".to_string(),
            started_secs: secs_of("2026-11-21T14:03:11Z").expect("the stamp"),
            state: State::Done,
            instruction: "one note per chapter".to_string(),
            sent: None,
            source: Source {
                path: dir.join("A \"quoted\" \\ file.md"),
                len: 12,
                sha256: "abc".to_string(),
                recycled: false,
            },
            group: Group {
                name: "Group".to_string(),
                file: library.join("Group.md"),
                created: true,
                home: library.join("Group"),
            },
            folders: vec![library.join("Group").join("Tokyo")],
            notes: vec![NoteRec {
                path: library.join("Group").join("Tokyo").join("One.md"),
                created: true,
                sha256: "def".to_string(),
                ranges: vec![(1, 5), (7, 9)],
                heading_shift: 1,
                title_added: false,
                sections: vec!["Tokyo".to_string()],
                line: "- [One](Group/Tokyo/One.md)".to_string(),
            }],
            pictures: Vec::new(),
            sections_added: vec![vec!["Tokyo".to_string()]],
            moved: None,
            originals: Vec::new(),
            added: Vec::new(),
            copied: Vec::new(),
            removed: Vec::new(),
        };
        let text = record.to_json(&library);
        let back = Record::from_json(&text, &library).expect("it reads");
        // The source's name holds a quote and a backslash. On Windows a backslash separates
        // the parts of a path; everywhere else it is a character of the name and must survive
        // the round trip as one.
        assert_eq!(back, record);
        assert!(text.contains("\"path\": \"Group/Tokyo/One.md\""), "{text}");
        // Nothing that is not a record, and no depth that can end the process.
        assert!(Record::from_json("", &library).is_none());
        assert!(Record::from_json("{}", &library).is_none());
        assert!(Record::from_json("[1,2,3]", &library).is_none());
        let deep = "[".repeat(10_000) + &"]".repeat(10_000);
        assert!(Record::from_json(&deep, &library).is_none());
        assert!(Record::from_json("{\"version\":1,\"kind\":\"split\"", &library).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_path_written_into_a_record_reads_back_as_the_same_path() {
        // A `Path` is the host's: only this machine's rule decides what is absolute and where
        // one part ends, so the round trip is tried with the host's own paths and names. What
        // *is* tried both ways is the one thing the record decides for itself — which
        // character separates the parts in the text it writes.
        let library = scratch("paths").join("library");
        let group = library.join("Group");
        // On Windows `\` separates the parts, so a name cannot hold one; everywhere else it is
        // an ordinary character of the name.
        let odd = if cfg!(windows) {
            "A 'quoted' file.md"
        } else {
            "A \\ file.md"
        };
        for name in ["One.md", odd] {
            let path = group.join(name);
            let text = stored(&path, &library);
            assert_eq!(resolved(&text, &library), path, "from {text}");
        }
        // The parts are written with `/` between them whatever this platform separates with,
        // so a library carried to another machine reads the same there.
        assert_eq!(stored(&group.join("One.md"), &library), "Group/One.md");

        // And the rule itself, both ways, on whatever machine runs this. Only a platform that
        // separates with `\` may turn one into `/`: where a backslash is part of a name,
        // writing it as `/` would make the record name a different file. A `Path` on Windows
        // reads `/` and `\` alike and would hide that, so the text is compared directly.
        let both = Path::new("/library/Group/A \\ file.md");
        let root = Path::new("/library");
        assert_eq!(stored_on(both, root, false), "Group/A \\ file.md");
        assert_eq!(stored_on(both, root, true), "Group/A / file.md");
        assert_eq!(
            resolved_on("Group/One.md", root, false),
            root.join("Group/One.md")
        );
        assert_eq!(
            resolved_on("Group/One.md", root, true),
            root.join("Group\\One.md")
        );
    }

    #[test]
    fn the_clock_writes_iso_and_a_name_windows_takes() {
        let (_, stamp_text) = now_utc();
        assert_eq!(stamp_text.len(), 20, "{stamp_text}");
        assert!(stamp_text.ends_with('Z'));
        assert_eq!(utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc(1_800_000_000), "2027-01-15T08:00:00Z");
        assert_eq!(secs_of("2027-01-15T08:00:00Z"), Some(1_800_000_000));
        assert_eq!(secs_of("not a stamp"), None);
        let name = stamp(1_800_000_000, Kind::Split);
        assert_eq!(name, "2027-01-15T08-00-00Z-split");
        assert!(!name.contains(':'), "{name}");
    }

    #[test]
    fn a_newer_record_sorts_first_and_the_old_ones_go_after_a_run() {
        let dir = scratch("list");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let req = plan(&library, &source, &[("One", "# One\n", &[])]);
        let mut gate = TestGate::new();
        let a = write_at(&req, &mut gate, 1, "2026-11-21T14:00:01Z");
        let b = write_at(&req, &mut gate, 2, "2026-11-21T14:00:02Z");
        let runs = list(&library);
        assert_eq!(runs.len(), 2);
        assert_eq!(
            runs[0].path,
            b.record_path.clone().expect("the second record")
        );
        assert_eq!(runs[1].path, a.record_path.expect("the first record"));
        // Pruning keeps the newest twenty and everything of the last ninety days.
        let base = runs[0].record.clone();
        let mut paths = Vec::new();
        for secs in 1..=21u64 {
            let old = Record {
                started: utc(secs),
                started_secs: secs,
                ..base.clone()
            };
            paths.push(old.create(&library).expect("an old record"));
        }
        let now = 200 * 86_400;
        prune(&library, now);
        for path in &paths[..3] {
            assert!(!path.exists(), "the three oldest went");
        }
        for path in &paths[3..] {
            assert!(path.exists(), "the newest twenty stayed");
        }
        assert!(runs[0].path.exists(), "the new ones stayed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_link_is_added_under_its_section_and_read_back_exactly() {
        let base = if cfg!(windows) {
            Path::new(r"C:\lib")
        } else {
            Path::new("/lib")
        };
        let text = "# Group\n\nhome: Group\n";
        let link = Link {
            path: PathBuf::from("Group/Tokyo/One.md"),
            title: "One".to_string(),
            sections: vec!["Tokyo".to_string()],
            line: "- [One](Group/Tokyo/One.md)".to_string(),
        };
        let new = with_links_added(text, std::slice::from_ref(&link));
        assert!(new.contains("## Tokyo"), "{new}");
        assert!(new.contains(&link.line), "{new}");
        let old_p = library::parse(text, base);
        let new_p = library::parse(&new, base);
        assert!(check_links_added(
            &old_p,
            &new_p,
            std::slice::from_ref(&link),
            base,
        ));
        // A line that was edited is not removed.
        let edited = new.replace("[One]", "[One, edited]");
        let removal = LinkRemoval {
            path: link.path.clone(),
            sections: link.sections.clone(),
            line: link.line.clone(),
        };
        assert_eq!(
            with_links_removed(&edited, std::slice::from_ref(&removal), base),
            None
        );
        let removed =
            with_links_removed(&new, std::slice::from_ref(&removal), base).expect("removed");
        assert!(!removed.contains("[One]"), "{removed}");
    }

    #[test]
    fn nothing_is_written_outside_the_library_or_the_groups_folder() {
        let dir = scratch("outside");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let mut req = plan(&library, &source, &[("One", "# One\n", &[])]);
        req.notes[0].path = dir.join("Somewhere else.md");
        let mut gate = TestGate::new();
        let report = write_at(&req, &mut gate, 11, "2026-11-21T14:03:11Z");
        let why = report.start_error.expect("refused");
        assert!(why.contains("outside the library"), "{why}");
        assert!(!dir.join("Somewhere else.md").exists());
        assert!(!library.join(RUNS_DIR).exists(), "not even a record");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A path with `..` in it is not taken as it stands, even where folding it would land inside
    /// the library: a run never writes one, so a record that holds one is not a record of a run.
    #[test]
    fn a_record_path_with_dots_in_it_is_refused_even_when_it_folds_to_a_path_inside() {
        let dir = scratch("dots-inside");
        let library = dir.join("library");
        write_file(&library.join("Trip/One.md"), "# One\n");
        let reach = Reach {
            library: library.clone(),
            home: None,
        };
        assert!(reach.allows(&library.join("Trip/One.md")));
        assert!(
            !reach.allows(&library.join("Trip/Other/../One.md")),
            "it names the note, and still it is refused"
        );
        assert!(!reach.allows(&library.join("..").join("library").join("Trip/One.md")));
        assert!(
            !reach.allows(&library),
            "the library folder itself is not a path of a run"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// File names compare as the disk compares them: `C:\Notes` and `c:\notes` are one folder on
    /// Windows and macOS, so a record that spells the library in another case is not refused for
    /// it, and `Trip` is not `Trips`.
    #[test]
    fn a_path_is_under_a_folder_part_by_part_in_the_case_the_disk_uses() {
        assert!(under(Path::new("/lib/Trip/One.md"), Path::new("/lib")));
        assert!(under(Path::new("/lib"), Path::new("/lib")));
        assert!(!under(Path::new("/library/One.md"), Path::new("/lib")));
        assert!(!under(Path::new("/lib"), Path::new("/lib/Trip")));
        if crate::paths::NAMES_IGNORE_CASE {
            assert!(under(Path::new("/LIB/trip/One.md"), Path::new("/lib/Trip")));
        } else {
            assert!(!under(
                Path::new("/LIB/trip/One.md"),
                Path::new("/lib/Trip")
            ));
        }
    }

    // ---- a rewrite's record (5.6, D-074, D-076) -------------------------------------------

    /// A rewrite of one file: the record made, the file written, and the record closed.
    fn rewrite_one(tag: &str, before: &str, after: &str) -> (PathBuf, PathBuf, PathBuf) {
        let dir = scratch(tag);
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let file = dir.join("notes.md");
        write_file(&file, before);
        let (path, mut record) =
            start_rewrite(&library, "shorten it", None, &file).expect("a record");
        rewrite_into(
            &path,
            &mut record,
            &library,
            &RewriteFile {
                path: file.clone(),
                before: before.to_string(),
                after: after.to_string(),
                bom: false,
            },
        )
        .expect("the write");
        record.state = State::Done;
        record.close(&path, &library).expect("closed");
        (dir, library, path)
    }

    #[test]
    fn a_rewrite_record_holds_the_original_and_undo_puts_it_back() {
        let (dir, library, path) = rewrite_one("rewrite", "one\ntwo\n", "ONE\nTWO\n");
        assert_eq!(read(&dir.join("notes.md")), "ONE\nTWO\n");
        let text = std::fs::read_to_string(&path).expect("the record");
        assert!(text.contains("\"kind\": \"rewrite\""), "{text}");
        assert!(text.contains("\"originals\""), "{text}");
        assert!(
            text.contains("one\\ntwo\\n"),
            "the original is in the record"
        );
        let record = load(&path, &library).expect("it reads");
        assert_eq!(record.kind, Kind::Rewrite);
        assert_eq!(record.originals.len(), 1);
        assert_eq!(record.originals[0].text, "one\ntwo\n");
        assert!(!record.originals[0].bom);
        // Undo puts the text back, and marks the record.
        let plan = prepare(&record, &library);
        assert!(plan.refusal.is_none(), "{:?}", plan.refusal);
        assert_eq!(plan.restore, vec![dir.join("notes.md")]);
        assert!(plan.acts());
        let mut gate = TestGate::new();
        let report = undo(&path, &record, &library, &mut gate);
        assert_eq!(report.refusal, None);
        assert_eq!(report.restored, vec![dir.join("notes.md")]);
        assert_eq!(read(&dir.join("notes.md")), "one\ntwo\n");
        let after = load(&path, &library).expect("it still reads");
        assert_eq!(after.state, State::Undone);
        // A second undo says it is done already.
        let again = prepare(&after, &library);
        assert_eq!(
            again.refusal.as_deref(),
            Some("This run is undone already.")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_rewrite_undo_keeps_a_file_changed_since_the_run() {
        let (dir, library, path) = rewrite_one("rewrite-kept", "one\n", "ONE\n");
        let file = dir.join("notes.md");
        write_file(&file, "the owner's newer text\n");
        let record = load(&path, &library).expect("it reads");
        let plan = prepare(&record, &library);
        assert!(plan.restore.is_empty());
        assert_eq!(plan.restore_kept, vec![file.clone()]);
        assert!(!plan.acts(), "nothing to put back");
        assert!(
            plan.sentence("").contains("1 file was"),
            "{}",
            plan.sentence("")
        );
        let mut gate = TestGate::new();
        let report = undo(&path, &record, &library, &mut gate);
        assert_eq!(read(&file), "the owner's newer text\n", "kept to the byte");
        assert_eq!(report.restored.len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_rewrite_refuses_a_file_changed_before_it_is_written() {
        let dir = scratch("rewrite-changed");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let file = dir.join("notes.md");
        write_file(&file, "one\n");
        let (path, mut record) =
            start_rewrite(&library, "shorten it", None, &file).expect("a record");
        write_file(&file, "somebody else\n");
        let why = rewrite_into(
            &path,
            &mut record,
            &library,
            &RewriteFile {
                path: file.clone(),
                before: "one\n".to_string(),
                after: "ONE\n".to_string(),
                bom: false,
            },
        )
        .expect_err("changed");
        assert!(why.contains("changed since"), "{why}");
        assert_eq!(read(&file), "somebody else\n");
        let record = load(&path, &library).expect("the record reads");
        assert!(record.originals.is_empty(), "nothing was recorded");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_rewrite_keeps_the_byte_order_mark_it_found() {
        let dir = scratch("rewrite-bom");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let file = dir.join("notes.md");
        std::fs::write(&file, [0xEF, 0xBB, 0xBF, b'o', b'n', b'e', b'\n']).expect("a file");
        let (path, mut record) =
            start_rewrite(&library, "shorten it", None, &file).expect("a record");
        rewrite_into(
            &path,
            &mut record,
            &library,
            &RewriteFile {
                path: file.clone(),
                before: "one\n".to_string(),
                after: "ONE\n".to_string(),
                bom: true,
            },
        )
        .expect("the write");
        assert_eq!(
            std::fs::read(&file).expect("bytes"),
            [0xEF, 0xBB, 0xBF, b'O', b'N', b'E', b'\n']
        );
        let mut gate = TestGate::new();
        let undone = undo(&path, &record, &library, &mut gate);
        assert_eq!(undone.restored, vec![file.clone()]);
        assert_eq!(
            std::fs::read(&file).expect("bytes"),
            [0xEF, 0xBB, 0xBF, b'o', b'n', b'e', b'\n']
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_rewrite_record_reads_originals_back_from_its_json() {
        let (dir, library, path) = rewrite_one("rewrite-json", "a \"quoted\" line\n", "A\n");
        let record = load(&path, &library).expect("it reads");
        assert_eq!(record.originals.len(), 1);
        assert_eq!(record.originals[0].text, "a \"quoted\" line\n");
        assert_eq!(
            record.originals[0].len as usize,
            "a \"quoted\" line\n".len()
        );
        let json = record.to_json(&library);
        let back = Record::from_json(&json, &library).expect("it reads");
        assert_eq!(back.originals, record.originals);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_rewrite_record_is_not_confined_to_the_library_its_files_are_anywhere() {
        // A file outside the library folder is the owner's choice in the task window, and undo
        // follows the record's own path: the confinement of 4.1 is for notes a run makes.
        let dir = scratch("rewrite-outside");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let file = dir.join("outside/notes.md");
        write_file(&file, "one\n");
        let (path, mut record) =
            start_rewrite(&library, "shorten it", None, &file).expect("a record");
        rewrite_into(
            &path,
            &mut record,
            &library,
            &RewriteFile {
                path: file.clone(),
                before: "one\n".to_string(),
                after: "ONE\n".to_string(),
                bom: false,
            },
        )
        .expect("the write");
        record.state = State::Done;
        record.close(&path, &library).expect("closed");
        let record = load(&path, &library).expect("it reads");
        let mut gate = TestGate::new();
        let undone = undo(&path, &record, &library, &mut gate);
        assert_eq!(undone.refusal, None);
        assert_eq!(read(&file), "one\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- audit 4 -------------------------------------------------------------------------

    fn rewrite_file(path: &Path, before: &str, after: &str) -> RewriteFile {
        RewriteFile {
            path: path.to_path_buf(),
            before: before.to_string(),
            after: after.to_string(),
            bom: false,
        }
    }

    /// A F2 (W4): a note the bin refuses at undo keeps the run live ("undo pending") and keeps
    /// the group's file that reaches it, so a second undo takes the note out.
    #[test]
    fn a_note_the_bin_refuses_keeps_the_run_to_be_undone_again() {
        let dir = scratch("a4-bin-refuses");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let req = plan(&library, &source, &[("One", "# One\n", &[])]);
        let mut gate = TestGate::new();
        let report = write_at(&req, &mut gate, 3, "2026-11-21T14:03:11Z");
        let path = report.record_path.clone().expect("a record");
        let record = load(&path, &library).expect("the record");
        let mut bin = TestBin::new(&dir);
        bin.refuse = Some("the file is in use".to_string());
        let done = undo_with(&path, &record, &library, &mut gate, &mut bin);
        assert_eq!(done.bin_failures.len(), 1);
        assert!(library.join("Trip/One.md").is_file(), "the note is kept");
        assert!(
            library.join("Trip.md").is_file(),
            "the group's file stays while a note of the run is on disk"
        );
        assert!(done.group_kept);
        let again = load(&path, &library).expect("the record");
        assert_eq!(again.state, State::UndoPending);
        assert_eq!(prepare(&again, &library).refusal, None);
        // The bin takes it the second time.
        let mut bin = TestBin::new(&dir);
        let done = undo_with(&path, &again, &library, &mut gate, &mut bin);
        assert!(done.bin_failures.is_empty(), "{:?}", done.bin_failures);
        assert_eq!(done.removed_notes, vec![library.join("Trip/One.md")]);
        assert!(!library.join("Trip/One.md").exists());
        assert!(done.group_removed, "{done:?}");
        assert_eq!(
            load(&path, &library).expect("the record").state,
            State::Undone
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A F4 (W6): Finish records the headings it wrote, so undo takes them out with the lines,
    /// and the group's file the run made goes too.
    #[test]
    fn finish_records_its_headings_and_undo_takes_them_and_the_groups_file_out() {
        let dir = scratch("a4-finish-headings");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let req = plan(&library, &source, &[("One", "# One\n", &["Tokyo"])]);
        let mut refusing = TestGate::new();
        refusing.refusals.push(library.join("Trip.md"));
        let report = write_at(&req, &mut refusing, 3, "2026-11-21T14:03:11Z");
        assert_eq!(report.state(), Some(State::LinksPending));
        let path = report.record_path.clone().expect("a record");
        let record = load(&path, &library).expect("the record");
        assert!(record.sections_added.is_empty());
        let mut gate = TestGate::new();
        let finished = finish(&path, &record, &library, &mut gate);
        assert_eq!(finished.added, 1, "{:?}", finished.failures);
        let record = load(&path, &library).expect("the record");
        assert_eq!(record.sections_added, vec![vec!["Tokyo".to_string()]]);
        assert!(read(&library.join("Trip.md")).contains("## Tokyo"));
        let done = undo(&path, &record, &library, &mut gate);
        assert_eq!(done.removed_notes.len(), 1);
        assert!(done.group_removed, "{done:?}");
        assert!(!library.join("Trip.md").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Audit 3 C4: Finish says what it left out, and links nothing for a note that is gone.
    #[test]
    fn finish_says_which_notes_it_left_out() {
        let dir = scratch("a4-finish-left-out");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let req = plan(
            &library,
            &source,
            &[("One", "# One\n", &[]), ("Two", "# Two\n", &[])],
        );
        let mut refusing = TestGate::new();
        refusing.refusals.push(library.join("Trip.md"));
        let report = write_at(&req, &mut refusing, 3, "2026-11-21T14:03:11Z");
        let path = report.record_path.clone().expect("a record");
        let record = load(&path, &library).expect("the record");
        std::fs::remove_file(library.join("Trip/Two.md")).expect("gone");
        let mut gate = TestGate::new();
        let finished = finish(&path, &record, &library, &mut gate);
        assert_eq!(finished.added, 1);
        assert_eq!(finished.present, 0);
        assert_eq!(finished.left_out, vec![library.join("Trip/Two.md")]);
        // Finished again, the note it linked is counted as there already.
        let record = load(&path, &library).expect("the record");
        let again = finish(&path, &record, &library, &mut gate);
        assert_eq!(again.added, 0);
        assert_eq!(again.present, 1);
        assert_eq!(again.left_out, vec![library.join("Trip/Two.md")]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A F5 (audit 3, C6): a heading the run wrote stays while the owner wrote anything under it,
    /// and goes when nothing is.
    #[test]
    fn a_heading_the_owner_wrote_under_is_kept() {
        let base = Path::new("C:/lib");
        let tokyo = vec!["Tokyo".to_string()];
        let sub = "# Trip\nhome: Trip\n\n## Tokyo\n\n### My own plans\n\n";
        assert_eq!(
            with_headings_removed(sub, std::slice::from_ref(&tokyo), base),
            None
        );
        let prose = "# Trip\nhome: Trip\n\n## Tokyo\n\nTrains leave at nine.\n\n## Kyoto\n";
        assert_eq!(
            with_headings_removed(prose, std::slice::from_ref(&tokyo), base),
            None
        );
        let empty = "# Trip\nhome: Trip\n\n## Tokyo\n\n## Kyoto\n";
        assert_eq!(
            with_headings_removed(empty, std::slice::from_ref(&tokyo), base).as_deref(),
            Some("# Trip\nhome: Trip\n\n\n## Kyoto\n")
        );
        let last = "# Trip\nhome: Trip\n\n## Tokyo\n\n";
        assert_eq!(
            with_headings_removed(last, std::slice::from_ref(&tokyo), base).as_deref(),
            Some("# Trip\nhome: Trip\n\n\n")
        );
        // A deeper heading of the run's own, emptied too, goes first and its parent after it.
        let nested = "# Trip\n\n## Japan\n\n### Tokyo\n\n";
        let both = [
            vec!["Japan".to_string()],
            vec!["Japan".to_string(), "Tokyo".to_string()],
        ];
        assert_eq!(
            with_headings_removed(nested, &both, base).as_deref(),
            Some("# Trip\n\n\n\n")
        );
    }

    /// C11: undo of a note added to a group that was there leaves its file as it was, byte for
    /// byte, and not with the blank line the first link was written below.
    #[test]
    fn undo_leaves_a_group_file_it_did_not_make_as_it_was() {
        let base = Path::new("C:/lib");
        let before = "# Recipes\nhome: Recipes\n";
        let link = Link {
            path: PathBuf::from("Recipes/pasta.md"),
            title: "pasta".to_string(),
            sections: Vec::new(),
            line: library::link_line("pasta", Path::new("Recipes/pasta.md")),
        };
        let written = with_links_added(before, std::slice::from_ref(&link));
        assert_ne!(written, before);
        let removal = LinkRemoval {
            path: link.path.clone(),
            sections: Vec::new(),
            line: link.line.clone(),
        };
        assert_eq!(
            with_removals(&written, std::slice::from_ref(&removal), &[], base).as_deref(),
            Some(before)
        );
        // A file that ends with blank lines of its own keeps them.
        let owned = format!("{written}\n");
        assert_eq!(
            with_removals(&owned, &[removal], &[], base).as_deref(),
            Some("# Recipes\nhome: Recipes\n\n\n")
        );
    }

    /// B2 and D2: a rewrite's record that would pass the reader's cap is refused before the file
    /// is touched, so every original the record holds can be read back and undone.
    #[test]
    fn a_rewrite_record_never_grows_past_what_can_be_read_back() {
        let dir = scratch("a4-record-full");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        // Short lines escape to two bytes each: twenty files of 200 KB pass 4 MiB.
        let text: String = "a\r\n".repeat(66_000);
        let mut files = Vec::new();
        for i in 0..20 {
            let file = dir.join(format!("f{i}.txt"));
            write_file(&file, &text);
            files.push(file);
        }
        let (path, mut record) =
            start_rewrite(&library, "shorten", None, &files[0]).expect("a record");
        let mut refused = None;
        for (i, file) in files.iter().enumerate() {
            let one = rewrite_file(file, &text, "gone\n");
            let fits = rewrite_fits(&record, &library, &one);
            match rewrite_into(&path, &mut record, &library, &one) {
                Ok(()) => assert!(fits),
                Err(why) => {
                    assert!(!fits);
                    assert_eq!(why, RECORD_FULL);
                    assert_eq!(read(file), text, "the file is not touched");
                    refused = Some(i);
                    break;
                }
            }
        }
        let refused = refused.expect("the cap is reached before the twentieth file");
        assert!(refused > 0);
        assert!(std::fs::metadata(&path).expect("the record").len() <= RECORD_MAX);
        let (runs, unread) = list_all(&library);
        assert!(unread.is_empty());
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].record.originals.len(), refused);
        let mut gate = TestGate::new();
        let done = undo(&path, &runs[0].record, &library, &mut gate);
        assert_eq!(done.restored.len(), refused);
        assert_eq!(read(&files[0]), text);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// B6 and N8: a file that cannot be written leaves no original in the record, in memory or
    /// on disk, and no temporary beside it; a `<name>.tmp` of the owner's is never touched (D1).
    #[test]
    fn a_rewrite_that_cannot_write_its_file_leaves_no_trace() {
        let dir = scratch("a4-rewrite-fails");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let file = dir.join("notes.txt");
        write_file(&file, "one\n");
        write_file(&dir.join("notes.txt.tmp"), "the owner's\n");
        let (path, mut record) = start_rewrite(&library, "x", None, &file).expect("a record");
        let mut p = std::fs::metadata(&file).expect("there").permissions();
        p.set_readonly(true);
        std::fs::set_permissions(&file, p).expect("read-only");
        let failed = rewrite_into(
            &path,
            &mut record,
            &library,
            &rewrite_file(&file, "one\n", "ONE\n"),
        );
        assert!(failed.is_err());
        assert!(record.originals.is_empty());
        assert!(
            load(&path, &library)
                .expect("the record")
                .originals
                .is_empty()
        );
        assert_eq!(read(&file), "one\n");
        assert_eq!(read(&dir.join("notes.txt.tmp")), "the owner's\n");
        let mut p = std::fs::metadata(&file).expect("there").permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        std::fs::set_permissions(&file, p).expect("writable");
        rewrite_into(
            &path,
            &mut record,
            &library,
            &rewrite_file(&file, "one\n", "ONE\n"),
        )
        .expect("the write");
        assert_eq!(read(&file), "ONE\n");
        assert_eq!(read(&dir.join("notes.txt.tmp")), "the owner's\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// W1: a file rewritten twice in one record goes back to what it held before the run, and
    /// the run is undone.
    #[test]
    fn a_file_rewritten_twice_in_one_record_is_undone_to_its_first_text() {
        let dir = scratch("a4-twice");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let file = dir.join("notes.txt");
        write_file(&file, "zero\n");
        let (path, mut record) = start_rewrite(&library, "x", None, &file).expect("a record");
        rewrite_into(
            &path,
            &mut record,
            &library,
            &rewrite_file(&file, "zero\n", "one\n"),
        )
        .expect("first");
        rewrite_into(
            &path,
            &mut record,
            &library,
            &rewrite_file(&file, "one\n", "two\n"),
        )
        .expect("second");
        record.state = State::Done;
        record.close(&path, &library).expect("closed");
        let record = load(&path, &library).expect("it reads");
        let plan = prepare(&record, &library);
        assert_eq!(plan.restore, vec![file.clone()]);
        assert!(plan.restore_kept.is_empty());
        let mut gate = TestGate::new();
        let done = undo(&path, &record, &library, &mut gate);
        assert_eq!(done.restored, vec![file.clone()]);
        assert_eq!(read(&file), "zero\n");
        assert_eq!(
            load(&path, &library).expect("the record").state,
            State::Undone
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// W1: a text the owner put in the file between two of the run's writes is as far back as
    /// undo goes.
    #[test]
    fn undo_of_a_file_rewritten_twice_stops_at_an_edit_of_the_owners() {
        let dir = scratch("a4-twice-edited");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let file = dir.join("notes.txt");
        write_file(&file, "zero\n");
        let (path, mut record) = start_rewrite(&library, "x", None, &file).expect("a record");
        rewrite_into(
            &path,
            &mut record,
            &library,
            &rewrite_file(&file, "zero\n", "one\n"),
        )
        .expect("first");
        write_file(&file, "one, and the owner's line\n");
        rewrite_into(
            &path,
            &mut record,
            &library,
            &rewrite_file(&file, "one, and the owner's line\n", "two\n"),
        )
        .expect("second");
        let mut gate = TestGate::new();
        let done = undo(&path, &record, &library, &mut gate);
        assert_eq!(done.restored, vec![file.clone()]);
        assert_eq!(read(&file), "one, and the owner's line\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A F8: the question names each file a rewrite would put back, where it is.
    #[test]
    fn the_rewrite_question_names_its_files() {
        let dir = scratch("a4-named");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let file = dir.join("elsewhere/notes.txt");
        write_file(&file, "one\n");
        let (path, mut record) = start_rewrite(&library, "x", None, &file).expect("a record");
        rewrite_into(
            &path,
            &mut record,
            &library,
            &rewrite_file(&file, "one\n", "ONE\n"),
        )
        .expect("the write");
        let sentence = prepare(&record, &library).sentence("");
        assert!(sentence.contains(&file.display().to_string()), "{sentence}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T6: the rewrite question's words, whole: what it puts back, the file kept and the file
    /// gone.
    #[test]
    fn the_rewrite_question_says_what_it_puts_back_in_these_words() {
        let dir = scratch("review-t6");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let files: Vec<PathBuf> = ["a.txt", "b.txt", "c.txt", "d.txt"]
            .iter()
            .map(|n| dir.join("elsewhere").join(n))
            .collect();
        for f in &files {
            write_file(f, "one\n");
        }
        let (path, mut record) = start_rewrite(&library, "x", None, &files[0]).expect("a record");
        for f in &files {
            rewrite_into(
                &path,
                &mut record,
                &library,
                &rewrite_file(f, "one\n", "ONE\n"),
            )
            .expect("the write");
        }
        let one = |p: &PathBuf| p.display().to_string();
        assert_eq!(
            prepare(&record, &library).sentence(""),
            format!(
                "Puts back the original of 4 files this run rewrote: {}, {}, {}, {}.",
                one(&files[0]),
                one(&files[1]),
                one(&files[2]),
                one(&files[3])
            )
        );
        write_file(&files[1], "changed\n");
        std::fs::remove_file(&files[2]).expect("gone");
        write_file(&files[3], "one\n");
        assert_eq!(
            prepare(&record, &library).sentence(""),
            format!(
                "Puts back the original of 1 file this run rewrote: {}. 1 file was changed since \
                 and is kept. 2 files are gone already.",
                one(&files[0])
            )
        );
        write_file(&files[0], "changed\n");
        write_file(&files[2], "changed\n");
        assert_eq!(
            prepare(&record, &library).sentence(""),
            "Nothing of this run is left to put back. 3 files were changed since and are kept. \
             1 file is gone already."
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// W2: a run whose group file was never made, its home outside the library, says so, and
    /// neither undo nor finish acts on it.
    #[test]
    fn a_run_whose_group_file_was_never_made_says_so() {
        let dir = scratch("a4-no-group-file");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let mut req = plan(&library, &source, &[("One", "# One\n", &[])]);
        let home = dir.join("Notes/Trip");
        req.group.home = home.clone();
        req.folders = vec![home.clone()];
        req.notes[0].path = home.join("One.md");
        req.notes[0].link_path = home.join("One.md");
        // The library is full, so the group's file is not made.
        for i in 0..library::MAX_FILES {
            write_file(&library.join(format!("g{i:03}.md")), "# G\n");
        }
        let mut gate = TestGate::new();
        let report = write_at(&req, &mut gate, 3, "2026-11-21T14:03:11Z");
        assert!(report.group_failure.is_some());
        assert!(home.join("One.md").is_file());
        let path = report.record_path.clone().expect("a record");
        let record = load(&path, &library).expect("the record");
        let why = prepare(&record, &library).refusal.expect("refused");
        assert!(why.contains("is not there"), "{why}");
        let finished = finish(&path, &record, &library, &mut gate);
        assert!(
            finished
                .error
                .as_deref()
                .is_some_and(|e| e.contains("is not there")),
            "{finished:?}"
        );
        assert!(home.join("One.md").is_file(), "nothing is removed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// N1: a group's file that is not directly in the library folder is refused, also when the
    /// home is the library folder itself.
    #[test]
    fn a_group_file_outside_the_library_folder_is_refused_whatever_the_home() {
        let dir = scratch("a4-group-outside");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let mut req = plan(&library, &source, &[("One", "# One\n", &[])]);
        req.group.home = library.clone();
        req.group.file = dir.join("elsewhere/Trip.md");
        let mut gate = TestGate::new();
        let report = write_at(&req, &mut gate, 3, "2026-11-21T14:03:11Z");
        assert!(
            report
                .start_error
                .as_deref()
                .is_some_and(|e| e.contains("outside the library folder")),
            "{:?}",
            report.start_error
        );
        assert!(!dir.join("elsewhere/Trip.md").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A F9 and W5: the record made before anything is written owns every note whose name is
    /// free, so a run that dies while it writes leaves a record whose undo can take them out;
    /// a name that is taken is never the run's.
    #[test]
    fn the_first_record_owns_the_notes_whose_names_are_free() {
        let dir = scratch("a4-planned");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let req = plan(
            &library,
            &source,
            &[("One", "# One\n", &[]), ("Two", "# Two\n", &[])],
        );
        write_file(&library.join("Trip/Two.md"), "# Two\n");
        let src = Source {
            path: source.clone(),
            len: 0,
            sha256: String::new(),
            recycled: false,
        };
        let record = planned(&req, Kind::Split, 3, "2026-11-21T14:03:11Z", src.clone());
        assert!(record.notes[0].created, "a free name is the run's");
        assert!(!record.notes[1].created, "a taken name is never the run's");
        // And a run that finished puts the marks right: Two was there with the same bytes.
        let mut gate = TestGate::new();
        let report = write_at(&req, &mut gate, 3, "2026-11-21T14:03:11Z");
        let record = report.record.expect("the record");
        assert!(record.notes[0].created);
        assert!(!record.notes[1].created);
        let _ = std::fs::remove_dir_all(&dir);

        // A note whose name was free but that could not be written is not the run's either.
        let dir = scratch("a4-planned-failed");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = self::source(&dir);
        let req = plan(
            &library,
            &source,
            &[
                ("One", "# One\n", &[]),
                ("Three", "# Three\n", &["Blocked"]),
            ],
        );
        // A file where the note's folder would go.
        write_file(&library.join("Trip/Blocked"), "a file of the owner's\n");
        let record = planned(&req, Kind::Split, 3, "2026-11-21T14:03:11Z", src);
        assert!(record.notes[1].created, "its name is free");
        let report = write_at(&req, &mut gate, 3, "2026-11-21T14:03:11Z");
        assert_eq!(report.note_failures.len(), 1, "{:?}", report.note_failures);
        let record = report.record.expect("the record");
        assert!(record.notes[0].created);
        assert!(!record.notes[1].created, "it was never written");
        assert_eq!(
            read(&library.join("Trip/Blocked")),
            "a file of the owner's\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// W5: a run that dies after it made its folders, before its notes, leaves a record that
    /// owns those folders, so undo takes them away again.
    #[test]
    fn a_run_that_dies_before_its_notes_owns_the_folders_it_made() {
        let dir = scratch("a4-dies-folders");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let req = plan(&library, &source, &[("One", "# One\n", &["Tokyo"])]);
        DIES_AT.with(|d| d.set(Some("before the notes")));
        let report = write_at(&req, &mut TestGate::new(), 3, "2026-11-21T14:03:11Z");
        DIES_AT.with(|d| d.set(None));
        assert!(library.join("Trip/Tokyo").is_dir());
        assert!(!library.join("Trip/Tokyo/One.md").exists());
        let path = report.record_path.expect("a record");
        let record = load(&path, &library).expect("the record a crash leaves");
        assert_eq!(record.state, State::Writing);
        assert!(
            record
                .folders
                .iter()
                .any(|f| same_path(f, &library.join("Trip/Tokyo"))),
            "{:?}",
            record.folders
        );
        let done = undo(&path, &record, &library, &mut TestGate::new());
        assert_eq!(done.refusal, None);
        assert!(!library.join("Trip").exists(), "{done:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A F9: a run that dies after it wrote a note, before the record was written again, leaves
    /// a record that owns the note: undo takes it out, and does not look for the note it never
    /// wrote.
    #[test]
    fn a_run_that_dies_while_it_writes_its_notes_can_be_undone() {
        let dir = scratch("a4-dies-notes");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let req = plan(
            &library,
            &source,
            &[("One", "# One\n", &[]), ("Two", "# Two\n", &[])],
        );
        DIES_AT.with(|d| d.set(Some("after a note")));
        let report = write_at(&req, &mut TestGate::new(), 3, "2026-11-21T14:03:11Z");
        DIES_AT.with(|d| d.set(None));
        assert!(library.join("Trip/One.md").is_file());
        assert!(!library.join("Trip/Two.md").exists());
        let path = report.record_path.expect("a record");
        let record = load(&path, &library).expect("the record a crash leaves");
        let done = undo(&path, &record, &library, &mut TestGate::new());
        assert_eq!(done.refusal, None);
        assert_eq!(done.removed_notes, vec![library.join("Trip/One.md")]);
        assert!(!library.join("Trip/One.md").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A F14 on the write's own check: a note's path with a `..` after a folder that is not
    /// there is where the `..` leads, so one that leads out of the library is outside it.
    #[test]
    fn a_dot_dot_after_a_missing_folder_is_where_it_leads() {
        let dir = scratch("a4-dotdot");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let none = Path::new("");
        let escape = library
            .join("Trip")
            .join("..")
            .join("..")
            .join("elsewhere")
            .join("x.md");
        assert!(!inside(&library, none, &escape));
        let back_in = library.join("Trip").join("..").join("Tokyo").join("x.md");
        assert!(inside(&library, none, &back_in));
        // The library folder itself, reached by `..`, is not inside it.
        assert!(!inside(&library, none, &library.join("Trip").join("..")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// D1: undo of a rewrite puts the original back through `files::replace`, so a file of the
    /// owner's called `<name>.tmp` beside it is never touched.
    #[test]
    fn undo_of_a_rewrite_leaves_the_owners_tmp_file_alone() {
        let dir = scratch("a4-undo-tmp");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let file = dir.join("notes.txt");
        write_file(&file, "one\n");
        let (path, mut record) = start_rewrite(&library, "x", None, &file).expect("a record");
        rewrite_into(
            &path,
            &mut record,
            &library,
            &rewrite_file(&file, "one\n", "ONE\n"),
        )
        .expect("the write");
        write_file(&dir.join("notes.txt.tmp"), "the owner's\n");
        let done = undo(&path, &record, &library, &mut TestGate::new());
        assert_eq!(done.restored, vec![file.clone()]);
        assert_eq!(read(&file), "one\n");
        assert_eq!(read(&dir.join("notes.txt.tmp")), "the owner's\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A F2 for a rewrite: a file undo could not write back keeps the run to be undone again
    /// ("undo pending"), and the next undo, once it can, finishes it.
    #[test]
    fn a_rewrite_undo_that_cannot_write_its_file_is_left_to_be_undone_again() {
        let dir = scratch("a4-undo-ro");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let file = dir.join("notes.txt");
        write_file(&file, "one\n");
        let (path, mut record) = start_rewrite(&library, "x", None, &file).expect("a record");
        rewrite_into(
            &path,
            &mut record,
            &library,
            &rewrite_file(&file, "one\n", "ONE\n"),
        )
        .expect("the write");
        let set_readonly = |on: bool| {
            let mut p = std::fs::metadata(&file).expect("there").permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            p.set_readonly(on);
            std::fs::set_permissions(&file, p).expect("its permissions");
        };
        set_readonly(true);
        let done = undo(&path, &record, &library, &mut TestGate::new());
        assert_eq!(done.failures.len(), 1, "{done:?}");
        assert_eq!(read(&file), "ONE\n");
        let again = load(&path, &library).expect("the record");
        assert_eq!(again.state, State::UndoPending);
        assert!(again.state.live() && !again.state.finishable());
        set_readonly(false);
        let done = undo(&path, &again, &library, &mut TestGate::new());
        assert_eq!(done.restored, vec![file.clone()]);
        assert_eq!(read(&file), "one\n");
        assert_eq!(
            load(&path, &library).expect("the record").state,
            State::Undone
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// N8: a rewrite whose record cannot be written writes nothing, and leaves no original in
    /// the record it holds.
    #[test]
    fn a_rewrite_whose_record_cannot_be_written_writes_nothing() {
        let dir = scratch("a4-record-fails");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let file = dir.join("notes.txt");
        write_file(&file, "one\n");
        let (path, mut record) = start_rewrite(&library, "x", None, &file).expect("a record");
        // A folder where the record is: it cannot be written over.
        std::fs::remove_file(&path).expect("the record goes");
        std::fs::create_dir_all(path.join("in the way")).expect("a folder");
        let failed = rewrite_into(
            &path,
            &mut record,
            &library,
            &rewrite_file(&file, "one\n", "ONE\n"),
        );
        assert!(
            failed
                .as_ref()
                .is_err_and(|e| e.contains("The record could not be written")),
            "{failed:?}"
        );
        assert!(record.originals.is_empty());
        assert_eq!(read(&file), "one\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A F11a: the question counts a run's lines in words, beside its notes: "with 1 line", not
    /// "their 1 lines".
    #[test]
    fn the_undo_question_counts_the_lines_in_words() {
        let none: &[&str] = &[];
        for (notes, words) in [
            (
                vec![("One", "# One\n", none)],
                "Removes 1 note this run wrote, with 1 line in Trip",
            ),
            (
                vec![("One", "# One\n", none), ("Two", "# Two\n", none)],
                "Removes 2 notes this run wrote, with 2 lines in Trip",
            ),
        ] {
            let dir = scratch("a4-sentence");
            let library = dir.join("library");
            std::fs::create_dir_all(&library).expect("the library");
            let source = source(&dir);
            let req = plan(&library, &source, &notes);
            let report = write_at(&req, &mut TestGate::new(), 3, "2026-11-21T14:03:11Z");
            let path = report.record_path.expect("a record");
            let record = load(&path, &library).expect("the record");
            let sentence = prepare(&record, &library).sentence("Trip");
            assert!(sentence.starts_with(words), "{sentence}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// Review of toolkit #369, finding 3, for a split: a record named as started after this
    /// run that cannot be read may be of a run that wrote the same notes, so undo keeps every
    /// note this run wrote, and names the record. Without it, the notes go.
    #[test]
    fn undo_of_a_split_keeps_its_notes_while_a_later_record_cannot_be_read() {
        let none: &[&str] = &[];
        let dir = scratch("review369-unread");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let req = plan(
            &library,
            &source,
            &[("One", "# One\n", none), ("Two", "# Two\n", none)],
        );
        let report = write_at(&req, &mut TestGate::new(), 3, "1970-01-01T00:00:03Z");
        let path = report.record_path.expect("a record");
        let record = load(&path, &library).expect("the record");
        let unread = path.with_file_name(format!("{}.json", stamp(9, Kind::Split)));
        std::fs::write(&unread, "not a record").expect("the damaged record");
        let plan = prepare(&record, &library);
        assert_eq!(plan.later_unread, std::slice::from_ref(&unread), "{plan:?}");
        assert_eq!(plan.later.len(), 2, "{plan:?}");
        assert!(plan.notes.is_empty() && plan.links.is_empty(), "{plan:?}");
        assert!(plan.sentence("Trip").contains("its record cannot be read"));
        let done = undo(&path, &record, &library, &mut TestGate::new());
        assert!(done.removed_notes.is_empty(), "{done:?}");
        std::fs::remove_file(&unread).expect("the damaged record goes");
        let plan = prepare(&record, &library);
        assert_eq!(plan.notes.len(), 2, "{plan:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- the review of the audit 4 fixes -----------------------------------------------------

    /// S1: a rewrite's record that just fits when its file is written still reads back in every
    /// state it can be closed with, "undo pending" among them, so a refused undo can be tried
    /// again.
    #[test]
    fn a_rewrite_record_that_just_fits_still_reads_back_after_its_undo_is_refused() {
        let dir = scratch("review-s1");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let file = dir.join("notes.txt");
        write_file(&file, "one\n");
        let (path, mut record) = start_rewrite(&library, "x", None, &file).expect("a record");
        // The longest original that still fits: one more byte would not.
        let fits = |n: usize| {
            rewrite_fits(
                &record,
                &library,
                &rewrite_file(&file, &"a".repeat(n), "b\n"),
            )
        };
        let (mut low, mut high) = (0usize, RECORD_MAX as usize);
        while low + 1 < high {
            let mid = (low + high) / 2;
            if fits(mid) { low = mid } else { high = mid }
        }
        assert!(fits(low) && !fits(low + 1), "{low}");
        let before = "a".repeat(low);
        write_file(&file, &before);
        rewrite_into(
            &path,
            &mut record,
            &library,
            &rewrite_file(&file, &before, "b\n"),
        )
        .expect("the write");
        assert_eq!(load(&path, &library).map(|r| r.state), Some(State::Writing));
        // Every state the record can be closed with reads back.
        let lock = RunLock::for_write(&path).unwrap();
        for state in [
            State::Writing,
            State::LinksPending,
            State::Done,
            State::Stopped,
            State::Undone,
            State::UndoPending,
        ] {
            let mut closed = record.clone();
            closed.state = state;
            closed
                .close_locked(&path, &library, &lock)
                .expect("written");
            assert_eq!(
                load(&path, &library).map(|r| r.state),
                Some(state),
                "{} bytes",
                std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0)
            );
        }
        record
            .close_locked(&path, &library, &lock)
            .expect("written");
        drop(lock);
        // And the probe's way: an undo that cannot write the file leaves "undo pending", which
        // is read back and undone again once it can.
        let set_readonly = |on: bool| {
            let mut p = std::fs::metadata(&file).expect("there").permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            p.set_readonly(on);
            std::fs::set_permissions(&file, p).expect("its permissions");
        };
        set_readonly(true);
        let done = undo(&path, &record, &library, &mut TestGate::new());
        set_readonly(false);
        assert_eq!(done.failures.len(), 1, "{done:?}");
        let again = load(&path, &library).expect("the record reads back");
        assert_eq!(again.state, State::UndoPending);
        let done = undo(&path, &again, &library, &mut TestGate::new());
        assert_eq!(done.restored, vec![file.clone()]);
        assert_eq!(read(&file), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// S2: a run that died before its notes left a record that marks them as its own. A later
    /// run of the same plan wrote them; undo of the dead run leaves that run's notes and lines,
    /// and the later run's undo takes them out.
    #[test]
    fn undo_of_a_dead_run_leaves_the_notes_a_later_run_wrote() {
        let dir = scratch("review-s2");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let none: &[&str] = &[];
        let req = plan(
            &library,
            &source,
            &[("One", "# One\n", none), ("Two", "# Two\n", none)],
        );
        // The clock as a run reads it: the record's name and its `started` say the same time.
        let at = |secs: u64| (secs, utc(secs));
        let (secs, started) = at(1_795_000_000);
        DIES_AT.with(|d| d.set(Some("before the notes")));
        let dead = write_at(&req, &mut TestGate::new(), secs, &started);
        DIES_AT.with(|d| d.set(None));
        let dead_path = dead.record_path.expect("a record");
        let dead_record = load(&dead_path, &library).expect("the record a crash leaves");
        assert!(dead_record.notes.iter().all(|n| n.created));
        let (secs, started) = at(1_795_000_060);
        let later = write_at(&req, &mut TestGate::new(), secs, &started);
        assert_eq!(later.state(), Some(State::Done));
        let later_path = later.record_path.expect("a record");
        let one = library.join("Trip/One.md");
        let two = library.join("Trip/Two.md");
        let group = read(&library.join("Trip.md"));
        assert!(one.is_file() && two.is_file());
        let plan_of_dead = prepare(&dead_record, &library);
        assert!(plan_of_dead.notes.is_empty(), "{plan_of_dead:?}");
        assert!(plan_of_dead.links.is_empty(), "{plan_of_dead:?}");
        assert_eq!(plan_of_dead.later.len(), 2, "{plan_of_dead:?}");
        let sentence = plan_of_dead.sentence("Trip");
        assert!(
            sentence.contains("2 files are a later run's and stay."),
            "{sentence}"
        );
        let done = undo(&dead_path, &dead_record, &library, &mut TestGate::new());
        assert!(done.removed_notes.is_empty(), "{done:?}");
        assert_eq!(done.removed_links, 0, "{done:?}");
        assert!(one.is_file() && two.is_file());
        assert_eq!(read(&library.join("Trip.md")), group);
        // The later run is still its own, and its undo takes its notes and lines.
        let later_record = load(&later_path, &library).expect("the later record");
        assert_eq!(later_record.state, State::Done);
        let done = undo(&later_path, &later_record, &library, &mut TestGate::new());
        assert_eq!(done.removed_notes.len(), 2, "{done:?}");
        assert!(!one.exists() && !two.exists());
        // An undone run names nothing any more.
        assert!(prepare(&dead_record, &library).later.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// S3: undo gives a library file back byte for byte when it still holds what the run's add
    /// wrote, whatever its shape: the owner's blank lines at its end, a link written above a
    /// heading, no newline at its end, CRLF or mixed line ends, a heading the run made.
    #[test]
    fn undo_gives_the_library_file_back_byte_for_byte_whatever_its_shape() {
        let none: &[&str] = &[];
        let shapes = [
            "# Trip\n",
            "# Trip\n\n- [a](a.md)\n\n",
            "# Trip\n\n## S\n\n- [b](b.md)\n\n",
            "# Trip\n\n## S\n\n- [b](b.md)\n",
            "# Trip",
            "# Trip\n\n- [a](a.md)",
            "# Trip\r\n\r\n- [a](a.md)\r\n",
            "# Trip\r\n\r\n- [a](a.md)\r\n\r\n",
            "# Trip\n\n- [a](a.md)\r\n## S\r\n",
            "# Trip\n\n\n\n",
            "# Trip\nhome: Trip\n\nA line of the owner's.\n\n## S\n\n### Deeper\n\n- [b](b.md)\n\n\n",
        ];
        let notes: [&[(&str, &str, &[&str])]; 3] = [
            &[("One", "# One\n", none)],
            &[("One", "# One\n", none), ("Two", "# Two\n", &["S"])],
            &[("Two", "# Two\n", &["New", "Deeper"])],
        ];
        let mut wrong = Vec::new();
        for (i, shape) in shapes.iter().enumerate() {
            for (j, notes) in notes.iter().enumerate() {
                let dir = scratch("review-s3");
                let library = dir.join("library");
                std::fs::create_dir_all(&library).expect("the library");
                let source = source(&dir);
                let group = library.join("Trip.md");
                write_file(&group, shape);
                let mut req = plan(&library, &source, notes);
                req.group.created = false;
                let report = write_at(&req, &mut TestGate::new(), 3, "2026-11-21T14:03:11Z");
                assert_eq!(report.state(), Some(State::Done), "{i} {j} {report:?}");
                assert_ne!(read(&group), *shape, "{i} {j}: the links are in");
                let path = report.record_path.expect("a record");
                let record = load(&path, &library).expect("the record");
                let done = undo(&path, &record, &library, &mut TestGate::new());
                assert!(done.failures.is_empty(), "{i} {j} {done:?}");
                assert_eq!(done.removed_notes.len(), notes.len(), "{i} {j} {done:?}");
                let back = std::fs::read(&group).expect("the file");
                if back != shape.as_bytes() {
                    wrong.push(format!(
                        "{i} {j}: {shape:?} came back as {:?}",
                        String::from_utf8_lossy(&back)
                    ));
                }
                let _ = std::fs::remove_dir_all(&dir);
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// S3, the rest: what the add did is in the record and read back; a file changed since, a
    /// line that stays, a gate that has not opted in and a record without it all take the lines
    /// out as before, and the owner's change is kept.
    #[test]
    fn undo_takes_the_lines_out_as_before_when_the_file_changed_since_the_add() {
        let none: &[&str] = &[];
        let shape = "# Trip\n\nA line of the owner's.\n\n";
        let setup = |tag: &str| {
            let dir = scratch(tag);
            let library = dir.join("library");
            std::fs::create_dir_all(&library).expect("the library");
            let source = source(&dir);
            let group = library.join("Trip.md");
            write_file(&group, shape);
            let mut req = plan(
                &library,
                &source,
                &[("One", "# One\n", none), ("Two", "# Two\n", none)],
            );
            req.group.created = false;
            let report = write_at(&req, &mut TestGate::new(), 3, "2026-11-21T14:03:11Z");
            assert_eq!(report.state(), Some(State::Done), "{report:?}");
            let path = report.record_path.expect("a record");
            let record = load(&path, &library).expect("the record");
            (dir, library, group, path, record)
        };
        // The record holds the text before the add and the digest of the one after it.
        let (dir, library, group, path, record) = setup("review-s3-record");
        assert_eq!(record.added.len(), 1, "{record:?}");
        assert!(same_path(&record.added[0].file, &group));
        assert_eq!(record.added[0].before, shape);
        assert_eq!(
            record.added[0].written,
            crate::update::sha256_hex(read(&group).as_bytes())
        );
        assert_eq!(
            Record::from_json(&record.to_json(&library), &library),
            Some(record.clone())
        );
        let done = undo(&path, &record, &library, &mut TestGate::new());
        assert_eq!(done.removed_links, 2);
        assert_eq!(read(&group), shape);
        let _ = std::fs::remove_dir_all(&dir);
        // A line of the owner's added since: the run's lines go, the owner's line stays, and the
        // text before the run is not put back over it.
        let (dir, library, group, path, record) = setup("review-s3-changed");
        let changed = read(&group).replace(
            "A line of the owner's.",
            "A line of the owner's.\nAnd one more.",
        );
        std::fs::write(&group, &changed).expect("the owner's edit");
        let done = undo(&path, &record, &library, &mut TestGate::new());
        assert_eq!(done.removed_links, 2, "{done:?}");
        let now = read(&group);
        assert!(now.contains("And one more."), "{now:?}");
        assert!(!now.contains("[One]") && !now.contains("[Two]"), "{now:?}");
        let _ = std::fs::remove_dir_all(&dir);
        // A note changed since keeps its line: the file is not the one before the run.
        let (dir, library, group, path, record) = setup("review-s3-kept");
        std::fs::write(library.join("Trip/Two.md"), "# Two, edited\n").expect("the edit");
        let done = undo(&path, &record, &library, &mut TestGate::new());
        assert_eq!(done.removed_links, 1, "{done:?}");
        let now = read(&group);
        assert!(!now.contains("[One]") && now.contains("[Two]"), "{now:?}");
        let _ = std::fs::remove_dir_all(&dir);
        // A gate that has not opted in, and a record from before the field, take the lines out
        // the way they did, through `remove_links`.
        for old in [false, true] {
            let (dir, library, group, path, mut record) = setup("review-s3-plain");
            let mut gate = TestGate::new();
            if old {
                record.added.clear();
                record
                    .close(&path, &library)
                    .expect("a record from before receipts");
            } else {
                gate.plain = true;
            }
            let heuristic = with_removals(
                &read(&group),
                &record
                    .notes
                    .iter()
                    .map(|n| LinkRemoval {
                        path: n.path.clone(),
                        sections: n.sections.clone(),
                        line: n.line.clone(),
                    })
                    .collect::<Vec<_>>(),
                &record.sections_added,
                &library,
            )
            .expect("the lines are there");
            let done = undo(&path, &record, &library, &mut gate);
            assert_eq!(done.removed_links, 2, "{done:?}");
            assert_eq!(read(&group), heuristic);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// S3 for Finish: the links Finish writes are recorded the same way, and undo gives the file
    /// back byte for byte.
    #[test]
    fn undo_after_finish_gives_the_library_file_back_byte_for_byte() {
        let none: &[&str] = &[];
        let dir = scratch("review-s3-finish");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let group = library.join("Trip.md");
        let shape = "# Trip\r\n\r\n## S\r\n\r\n- [b](b.md)\r\n\r\n";
        write_file(&group, shape);
        let mut req = plan(
            &library,
            &source,
            &[("One", "# One\n", none), ("Two", "# Two\n", &["S"])],
        );
        req.group.created = false;
        let mut gate = TestGate::new();
        gate.refusals.push(group.clone());
        let report = write_at(&req, &mut gate, 3, "2026-11-21T14:03:11Z");
        assert_eq!(report.state(), Some(State::LinksPending));
        let path = report.record_path.expect("a record");
        let record = load(&path, &library).expect("the record");
        assert!(record.added.is_empty());
        let done = finish(&path, &record, &library, &mut TestGate::new());
        assert_eq!(done.added, 2, "{done:?}");
        let record = load(&path, &library).expect("the record");
        assert_eq!(record.added.len(), 1, "{record:?}");
        let done = undo(&path, &record, &library, &mut TestGate::new());
        assert_eq!(done.removed_links, 2, "{done:?}");
        assert_eq!(std::fs::read(&group).expect("the file"), shape.as_bytes());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// S3: a library file whose text would take the record past what is read back is not kept
    /// in it; the record still reads back, and undo takes the lines out as before.
    #[test]
    fn a_library_file_too_big_for_the_record_is_not_kept_in_it() {
        let none: &[&str] = &[];
        let dir = scratch("review-s3-big");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let group = library.join("Trip.md");
        // Each control character is six bytes in the record: 700,000 of them pass 4 MiB.
        let shape = format!("# Trip\n\n{}\n", "\u{1}".repeat(700_000));
        write_file(&group, &shape);
        let mut req = plan(&library, &source, &[("One", "# One\n", none)]);
        req.group.created = false;
        let report = write_at(&req, &mut TestGate::new(), 3, "2026-11-21T14:03:11Z");
        assert_eq!(
            report.state(),
            Some(State::Done),
            "{:?}",
            report.link_failures
        );
        let path = report.record_path.expect("a record");
        assert!(std::fs::metadata(&path).expect("the record").len() <= RECORD_MAX);
        let record = load(&path, &library).expect("the record reads back");
        assert!(record.added.is_empty());
        let done = undo(&path, &record, &library, &mut TestGate::new());
        assert_eq!(done.removed_links, 1, "{done:?}");
        assert!(!read(&group).contains("[One]"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// S3, the keeping itself: a second add to a file that still holds what the first left
    /// keeps the text before the first, a file changed between them starts again from the
    /// second, and a file that does not hold exactly the links on the text read before keeps
    /// nothing.
    #[test]
    fn what_an_add_did_is_kept_only_when_the_file_holds_exactly_it() {
        let dir = scratch("review-s3-keep");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let file = library.join("Trip.md");
        let link = |name: &str| Link {
            path: PathBuf::from(format!("Trip/{name}.md")),
            title: name.to_string(),
            sections: Vec::new(),
            line: format!("- [{name}](Trip/{name}.md)"),
        };
        let mut record = Record {
            version: 1,
            kind: Kind::Split,
            started: "2026-11-21T14:03:11Z".to_string(),
            started_secs: 3,
            state: State::Writing,
            instruction: String::new(),
            sent: None,
            source: Source {
                path: dir.join("Trip.md"),
                len: 0,
                sha256: String::new(),
                recycled: false,
            },
            group: Group {
                name: "Trip".to_string(),
                file: file.clone(),
                created: false,
                home: library.join("Trip"),
            },
            folders: Vec::new(),
            notes: Vec::new(),
            pictures: Vec::new(),
            sections_added: Vec::new(),
            moved: None,
            originals: Vec::new(),
            added: Vec::new(),
            copied: Vec::new(),
            removed: Vec::new(),
        };
        let t0 = "# Trip\n\nThe owner's line.\n\n";
        let t1 = with_links_added(t0, &[link("One")]);
        write_file(&file, &t1);
        record.keep_added(&file, Some(t0.to_string()), &[link("One")], &library);
        assert_eq!(record.added.len(), 1);
        assert_eq!(record.added[0].before, t0);
        let t2 = with_links_added(&t1, &[link("Two")]);
        write_file(&file, &t2);
        record.keep_added(&file, Some(t1.clone()), &[link("Two")], &library);
        assert_eq!(record.added.len(), 1, "{:?}", record.added);
        assert_eq!(record.added[0].before, t0, "the text before the first add");
        assert_eq!(
            record.added[0].written,
            crate::update::sha256_hex(t2.as_bytes())
        );
        // Changed between the adds: the first text is not what this one started from.
        let t2b = format!("{t2}The owner again.\n");
        let t3 = with_links_added(&t2b, &[link("Three")]);
        write_file(&file, &t3);
        record.keep_added(&file, Some(t2b.clone()), &[link("Three")], &library);
        assert_eq!(record.added.len(), 1);
        assert_eq!(record.added[0].before, t2b);
        // The file holds something else than the links on the text read before: nothing kept.
        let mut other = record.clone();
        other.added.clear();
        write_file(&file, &format!("{t3}And a line written meanwhile.\n"));
        other.keep_added(&file, Some(t2b), &[link("Three")], &library);
        assert!(other.added.is_empty(), "{:?}", other.added);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// S2, a run that died after a note: the later run found that note there with its bytes
    /// and listed it, and the picture too; it counts on them, so undo of the dead run leaves
    /// them as well as the note the later run wrote.
    #[test]
    fn undo_of_a_dead_run_leaves_what_a_later_run_found_there_and_listed() {
        let dir = scratch("review-s2-found");
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        let source = source(&dir);
        let none: &[&str] = &[];
        let mut req = plan(
            &library,
            &source,
            &[("One", "# One\n", none), ("Two", "# Two\n", none)],
        );
        let picture = dir.join("map.png");
        std::fs::write(&picture, b"a picture").expect("the picture");
        req.pictures.push(NewPicture {
            source: picture,
            folder: library.join("Trip"),
        });
        let at = |secs: u64| (secs, utc(secs));
        let (secs, started) = at(1_795_000_000);
        DIES_AT.with(|d| d.set(Some("after a note")));
        let dead = write_at(&req, &mut TestGate::new(), secs, &started);
        DIES_AT.with(|d| d.set(None));
        let dead_path = dead.record_path.expect("a record");
        let dead_record = load(&dead_path, &library).expect("the record a crash leaves");
        let one = library.join("Trip/One.md");
        let two = library.join("Trip/Two.md");
        let map = library.join("Trip/map.png");
        assert!(one.is_file() && !two.exists() && map.is_file());
        assert!(dead_record.pictures.iter().all(|p| p.created));
        let (secs, started) = at(1_795_000_060);
        let later = write_at(&req, &mut TestGate::new(), secs, &started);
        assert_eq!(later.state(), Some(State::Done), "{later:?}");
        let later_record = load(&later.record_path.expect("a record"), &library).expect("it");
        assert!(!later_record.notes[0].created && later_record.notes[1].created);
        assert!(later_record.pictures.iter().all(|p| !p.created));
        let plan_of_dead = prepare(&dead_record, &library);
        assert!(plan_of_dead.notes.is_empty(), "{plan_of_dead:?}");
        assert!(plan_of_dead.pictures.is_empty(), "{plan_of_dead:?}");
        assert_eq!(plan_of_dead.later.len(), 3, "{plan_of_dead:?}");
        let group = read(&library.join("Trip.md"));
        let done = undo(&dead_path, &dead_record, &library, &mut TestGate::new());
        assert!(done.removed_notes.is_empty(), "{done:?}");
        assert!(done.removed_pictures.is_empty(), "{done:?}");
        assert_eq!(done.later.len(), 3, "{done:?}");
        assert!(one.is_file() && two.is_file() && map.is_file());
        assert_eq!(read(&library.join("Trip.md")), group);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn links_of(base: &Path, files: &[(&Path, &str, &[&str])]) -> Vec<Link> {
        let _ = base;
        files
            .iter()
            .map(|(path, title, sections)| Link {
                path: path.to_path_buf(),
                title: title.to_string(),
                sections: sections.iter().map(|s| s.to_string()).collect(),
                line: library::link_line(title, path),
            })
            .collect()
    }

    /// The task window's "File them" and a folder added to the library write links only: their
    /// record is a run of links, and its undo gives the library file back and never touches a
    /// file it linked (the pictures plan, section 14).
    #[test]
    fn a_run_of_links_is_undone_to_the_byte_and_its_files_are_left_alone() {
        let dir = scratch("links-undo");
        let library = dir.join("library");
        let group = library.join("food.md");
        write_file(
            &group,
            "# Food

- [Old](old.md)
",
        );
        write_file(
            &library.join("old.md"),
            "# Old
",
        );
        let pasta = dir.join("elsewhere").join("pasta.md");
        write_file(
            &pasta, "# Pasta
",
        );
        let menu = dir.join("elsewhere").join("menu.pdf");
        write_file(
            &menu,
            "%PDF-1.4
",
        );
        let links = links_of(
            &library,
            &[(&pasta, "Pasta", &["Dinner"]), (&menu, "Menu", &[])],
        );
        let before = read(&group);
        std::fs::write(&group, with_links_added(&before, &links)).expect("the add");
        let g = Group {
            name: "Food".to_string(),
            file: group.clone(),
            created: false,
            home: library.clone(),
        };
        let (path, record) = links_record(&library, "by dish", g, &links, &before).expect("made");
        assert_eq!(record.kind, Kind::Links);
        assert_eq!(record.state, State::Done);
        assert!(record.notes.iter().all(|n| !n.created));
        assert_eq!(record.sections_added, vec![vec!["Dinner".to_string()]]);
        assert_eq!(record.added.len(), 1, "the add is kept to the byte");
        let loaded = load(&path, &library).expect("it reads back");
        assert_eq!(loaded.kind, Kind::Links);
        assert_eq!(loaded.notes.len(), 2);

        let plan = prepare(&loaded, &library);
        assert!(plan.refusal.is_none(), "{:?}", plan.refusal);
        let mut gate = TestGate::new();
        let report = undo(&path, &loaded, &library, &mut gate);
        assert_eq!(read(&group), before, "{report:?}");
        assert_eq!(
            read(&pasta),
            "# Pasta
",
            "a linked file is never touched"
        );
        assert_eq!(
            read(&menu),
            "%PDF-1.4
"
        );
        assert_eq!(load(&path, &library).map(|r| r.state), Some(State::Undone));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_run_of_links_that_says_it_made_a_file_is_not_acted_on() {
        let dir = scratch("links-foreign");
        let library = dir.join("library");
        let group = library.join("food.md");
        write_file(
            &group, "# Food
",
        );
        let pasta = dir.join("pasta.md");
        write_file(
            &pasta, "# Pasta
",
        );
        let links = links_of(&library, &[(&pasta, "Pasta", &[])]);
        let before = read(&group);
        std::fs::write(&group, with_links_added(&before, &links)).expect("the add");
        let g = Group {
            name: "Food".to_string(),
            file: group.clone(),
            created: false,
            home: library.clone(),
        };
        let (_, mut record) = links_record(&library, "", g, &links, &before).expect("made");
        record.notes[0].created = true;
        let plan = prepare(&record, &library);
        assert!(plan.refusal.is_some(), "a run of links makes no file");
        assert!(!plan.acts());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_run_of_links_that_made_its_group_takes_the_group_away() {
        let dir = scratch("links-group");
        let library = dir.join("library");
        let group = library.join("trips.md");
        let pasta = dir.join("japan.md");
        write_file(
            &pasta, "# Japan
",
        );
        let links = links_of(&library, &[(&pasta, "Japan", &["Asia"])]);
        let made = library::new_group_with_home("Trips", Some(Path::new("trips"))).expect("made");
        let made = made.as_str();
        write_file(&group, &with_links_added(made, &links));
        let g = Group {
            name: "Trips".to_string(),
            file: group.clone(),
            created: true,
            home: library.clone(),
        };
        let (path, record) = links_record(&library, "", g, &links, made).expect("made");
        let mut gate = TestGate::new();
        let report = undo(&path, &record, &library, &mut gate);
        assert!(
            !group.exists(),
            "the group the run made goes: {:?} {:?}",
            std::fs::read_to_string(&group),
            record.added
        );
        let _ = report;
        assert_eq!(
            read(&pasta),
            "# Japan
"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
