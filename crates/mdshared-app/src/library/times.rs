//! The times of a library's notes: when each file last changed, when it was made, and when an app
//! of the family last opened it. They are what the library is sorted by ([`super::order`]) and
//! what a pane writes beside a note inside a group, "2 h" or "3 d" ([`Times::age`]).
//!
//! [`Times::read`] takes them all at once, one look at the disk per note and one read of the
//! opened log, when the library itself is read; after that a pane asks [`Times`] every frame and
//! the disk nothing. Who keeps them current is the app: [`Times::refresh`] after it saves a note,
//! [`Times::opened`] beside [`record_open`] when it opens one.
//!
//! **Last opened** is kept in the library folder, in [`OPENED_FILE`] beside the group files, so
//! every app of the family that shows the library writes the same log and it travels with the
//! folder as the groups do. Its lines are `opened=<seconds since 1970> <path>`, newest first, at
//! most [`OPENED_MAX`] of them and never more bytes than its reader takes; a path inside the
//! library folder is written relative to it, with forward slashes, as a note's link is. It is not
//! a `.md` file, so no reader of the library takes it for a group (mdedit 1.7.1 and mdview 1.3.0
//! included), and [`super::Library::changed`] does not see it change.
//!
//! **Created** is the file system's creation time. Windows keeps one, and mdedit's saves keep it
//! (they replace the file with `ReplaceFileW`). macOS keeps one, but a save that renames a new
//! file over the old one, as mdedit's does there and on Linux, gives the note a new one, so it
//! reads as the last such save. Where the system keeps none at all (a Linux file system or kernel
//! without a birth time), it is the last change.
//!
//! Deliberately not here: a watch of the notes (the app's `dirwatch` or `watch` says when to
//! [`Times::refresh`]), a clock (every "now" is the caller's), and the words of a sort menu.

use super::Library;
use super::own::{self, Own};
use super::tree::lexical;
use crate::{files, fmt, paths, settings};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The log of opens, in the library folder beside the group files.
pub const OPENED_FILE: &str = "opened.ini";

/// The most notes the log of opens remembers; an open past this many pushes the oldest out, and
/// that note sorts as never opened.
pub const OPENED_MAX: usize = 1_000;

/// The log is read at most this far, and never written larger; a larger one is read as empty,
/// and the next open writes it small again when it is a log of ours ([`OPENED_SCAN`]) and
/// refuses it otherwise.
const OPENED_BYTES: usize = 256 * 1024;

/// The section header of the log.
const SECTION: &str = "opened";

/// The key of each line of the log.
const KEY: &str = "opened";

/// The most a log is read to be written again: past [`OPENED_BYTES`], since a log of ours that
/// an older version wrote past that (review of mdedit #53, F15) is recognised and written small.
const OPENED_SCAN: usize = 4 * 1024 * 1024;

/// What a log of ours holds, for [`record_open`] to tell one from another program's file.
const OWN: Own = Own {
    name: OPENED_FILE,
    section: SECTION,
    keys: &[KEY],
    max: OPENED_SCAN,
};

/// The three times of one note. Each is `None` when it is not known: a note that is not on disk
/// has no change or creation time, and one no app has opened since the log began has no opened
/// time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileTimes {
    /// The file's last change.
    pub changed: Option<SystemTime>,
    /// When the file was made, or its last change where the system keeps no creation time (see
    /// the module's notes).
    pub created: Option<SystemTime>,
    /// When an app of the family last opened it, from [`OPENED_FILE`].
    pub opened: Option<SystemTime>,
}

/// The times of every note of a library, taken once ([`Times::read`]). Asked by the note's path
/// as the library lists it ([`super::Entry::path`], a pane row's `Kind::Note` path), so a pane's
/// question is one hash look-up.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Times {
    notes: HashMap<PathBuf, FileTimes>,
}

impl Times {
    /// The times of every note of `library`: one look at the disk per note (a note listed twice is
    /// looked at once) and one read of the library folder's [`OPENED_FILE`]. A note that cannot
    /// be looked at has no change or creation time; a log that is not there, cannot be read or is
    /// not one gives no opened times. Called where the library is read, so it is never on the
    /// launch path and never in a frame.
    pub fn read(library: &Library) -> Times {
        let log = read_log(&library.dir);
        let opened: HashMap<String, SystemTime> = log
            .iter()
            .map(|(when, path)| (norm(&super::resolve(path, &library.dir)), *when))
            .rev() // The newest line of a note wins: it is first in the file.
            .collect();
        let mut notes = HashMap::new();
        for (_, entry) in library.entries() {
            notes.entry(entry.path.clone()).or_insert_with(|| {
                let mut times = disk_times(&entry.path);
                times.opened = opened.get(&norm(&entry.path)).copied();
                times
            });
        }
        Times { notes }
    }

    /// Times made up by a test, with no disk.
    #[cfg(test)]
    pub(super) fn of(notes: impl IntoIterator<Item = (PathBuf, FileTimes)>) -> Times {
        Times {
            notes: notes.into_iter().collect(),
        }
    }

    /// The times of the note at `note`, as the library lists it; `None` for a path the library
    /// did not list when the times were read.
    pub fn get(&self, note: &Path) -> Option<FileTimes> {
        self.notes.get(note).copied()
    }

    /// How long ago the note at `note` last changed, as [`fmt::age`] writes it ("2 h", "3 d"), at
    /// the moment `now`: what a pane draws beside a note inside a group (D-307 in mdedit). `None`
    /// when the note is not on disk or was not listed. No disk is read, so it can be asked for
    /// every row of every frame.
    pub fn age(&self, note: &Path, now: SystemTime) -> Option<String> {
        let changed = self.get(note)?.changed?;
        let secs = now.duration_since(changed).map_or(0, |d| d.as_secs());
        Some(fmt::age(secs))
    }

    /// Looks at the note at `note` on disk again, after the app saved it, and keeps its opened
    /// time: every listing of that file is updated (the paths may be spelled differently). A path
    /// the library does not list is left out, so a file saved elsewhere costs nothing.
    pub fn refresh(&mut self, note: &Path) {
        let mut fresh = None;
        for (path, times) in &mut self.notes {
            if super::tree::same_note(path, note) {
                let disk = *fresh.get_or_insert_with(|| disk_times(path));
                times.changed = disk.changed;
                times.created = disk.created;
            }
        }
    }

    /// Notes in these times that the note at `note` was opened at `when`, beside
    /// [`record_open`], which writes it down: the times taken before then do not have to be read
    /// again for the "last opened" sort to show it.
    pub fn opened(&mut self, note: &Path, when: SystemTime) {
        for (path, times) in &mut self.notes {
            if super::tree::same_note(path, note) {
                times.opened = Some(when);
            }
        }
    }
}

/// Writes down that the note at `note` was opened at `when`, in the log of the library folder
/// `dir` ([`OPENED_FILE`]): its line goes to the top, an older line of the same note goes, and the
/// log keeps the [`OPENED_MAX`] newest, fewer when their lines would be more bytes than
/// [`Times::read`] takes (the oldest go). An error, and nothing written, when the note's own line
/// is more than that. Pass the note's path as the library lists it (the entry
/// [`super::tree::listing`] finds for the file the app opened), and only for a note the library
/// lists, so the log holds nothing else. It is written by that path, with no link followed, so
/// [`Times::read`] finds it again under it.
///
/// A log that is there is written over only when it is recognised as one of ours (every line
/// blank, `[opened]` or an `opened=` line, as every one this module has written is); a log that
/// is not there is made new. A file of that name that holds anything else, is not UTF-8 text,
/// is not a file or cannot be read is left as it is, and the error says so in words an app can
/// show (review of mdedit #53, F17). The log is read and written whole, through a temporary
/// file and a rename ([`settings::write_atomic`]). Calls in the same process are serialized.
/// Use [`record_open_coordinated`] when multiple applications write the same log. When the log
/// already holds a later open of the note, the later one is kept, and the log stays newest first.
/// A `when` before 1970 is written as 1970.
pub fn record_open(dir: &Path, note: &Path, when: SystemTime) -> io::Result<()> {
    let lock = open_log_lock(dir);
    let _held = lock.lock().unwrap_or_else(|e| e.into_inner());
    write_open(dir, note, when)
}

fn open_log_lock(dir: &Path) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> = OnceLock::new();
    let key = norm(&paths::canonical_or_absolute(dir));
    LOCKS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(key)
        .or_default()
        .clone()
}

/// Records an open under the shared library lock. On [`io::ErrorKind::WouldBlock`],
/// keep the original timestamp and retry from the caller's worker or event loop.
pub fn record_open_coordinated(dir: &Path, note: &Path, when: SystemTime) -> io::Result<()> {
    let _lock = super::LibraryLock::for_update(dir)?;
    let lock = open_log_lock(dir);
    let _held = match lock.try_lock() {
        Ok(held) => held,
        Err(std::sync::TryLockError::Poisoned(error)) => error.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return Err(io::ErrorKind::WouldBlock.into()),
    };
    write_open(dir, note, when)
}

fn write_open(dir: &Path, note: &Path, when: SystemTime) -> io::Result<()> {
    let written = written(&log_path(dir, note));
    let key = norm(&super::resolve(&written, dir));
    own::update(dir, &OWN, |now| {
        let mut log = now.map(parse_log).unwrap_or_default();
        #[cfg(test)]
        tests::meanwhile();
        // The newer of this open and one already written for the note wins, so an open that
        // reaches the log late never hides a later one.
        let mut when = when;
        log.retain(|(at, path)| {
            let same = norm(&super::resolve(path, dir)) == key;
            if same && *at > when {
                when = *at;
            }
            !same
        });
        let at = log
            .iter()
            .position(|(at, _)| *at <= when)
            .unwrap_or(log.len());
        log.insert(at, (when, written.clone()));
        log.truncate(OPENED_MAX);
        if fit(&mut log) == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the note's path is too long for the log of opens",
            ));
        }
        Ok(log_text(&log))
    })
}

/// Drops the oldest lines of `log` until its text is no larger than the reader takes
/// ([`OPENED_BYTES`]), so a log of long paths is never written past what [`Times::read`] reads,
/// which would read it as no log at all (review of mdedit #53, F15). Gives how many are kept.
fn fit(log: &mut Vec<(SystemTime, String)>) -> usize {
    let mut size = log_text(&[]).len();
    let keep = log
        .iter()
        .take_while(|(when, path)| {
            size += log_line(*when, path).len();
            size <= OPENED_BYTES
        })
        .count();
    log.truncate(keep);
    keep
}

/// The path the log writes the note at `note` under: relative to the library folder `dir` when
/// it is inside it, as it is otherwise, by the text of the two paths alone (`.` and `..` folded,
/// [`paths::NAMES_IGNORE_CASE`] for the folder's part), with no link followed. So it is the path
/// the library lists, the one [`Times::read`] looks the note up by; a note listed through a link
/// was written under the file the link leads to and was never found again (review of mdedit #53,
/// F16).
fn log_path(dir: &Path, note: &Path) -> PathBuf {
    let (dir, note) = (lexical(dir), lexical(note));
    let mut parts = note.components();
    for part in dir.components() {
        match parts.next() {
            Some(p) if paths::same_path(Path::new(p.as_os_str()), Path::new(part.as_os_str())) => {}
            _ => return note,
        }
    }
    let inside = parts.as_path();
    if inside.as_os_str().is_empty() {
        note
    } else {
        inside.to_path_buf()
    }
}

/// The change and creation times of one file on disk, none when it cannot be looked at.
fn disk_times(path: &Path) -> FileTimes {
    match std::fs::metadata(path) {
        Ok(m) => {
            let changed = m.modified().ok();
            FileTimes {
                changed,
                created: m.created().ok().or(changed),
                opened: None,
            }
        }
        Err(_) => FileTimes::default(),
    }
}

/// A path as the log writes it: forward slashes, as a note's link is written.
fn written(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// A path as the log and the library compare it: `.` and `..` folded away, one separator, and the
/// platform's idea of case.
fn norm(path: &Path) -> String {
    let text = lexical(path).to_string_lossy().replace('\\', "/");
    if paths::NAMES_IGNORE_CASE {
        text.to_lowercase()
    } else {
        text
    }
}

/// The lines of the log of `dir`, in the order written (newest first): when, and the path as
/// written. Nothing when there is no log, it cannot be read, or it is larger than any this module
/// writes. A line that is not one is left out.
fn read_log(dir: &Path) -> Vec<(SystemTime, String)> {
    let Ok(loaded) = files::read_stable(&dir.join(OPENED_FILE), OPENED_BYTES) else {
        return Vec::new();
    };
    let text = files::decode(&loaded.bytes).0.into_owned();
    parse_log(&text)
}

/// The lines of a log's text: `opened=<seconds> <path>`, with the path escaped as a settings value
/// is. A line with no number, no path, or a number no clock can hold is not one.
fn parse_log(text: &str) -> Vec<(SystemTime, String)> {
    settings::pairs(text)
        .filter(|(key, _)| *key == KEY)
        .filter_map(|(_, value)| {
            let (secs, path) = value.trim_start().split_once(' ')?;
            let when = UNIX_EPOCH.checked_add(Duration::from_secs(secs.parse().ok()?))?;
            let path = settings::unescape(path);
            (!path.trim().is_empty()).then_some((when, path))
        })
        .take(OPENED_MAX)
        .collect()
}

/// The text of a log: its section header, then [`log_line`] for each line.
fn log_text(log: &[(SystemTime, String)]) -> String {
    let mut out = settings::Writer::new(SECTION).finish();
    for (when, path) in log {
        out.push_str(&log_line(*when, path));
    }
    out
}

/// One line of a log, its line ending included: `opened=<seconds> <path>`, the path escaped as a
/// settings value is, a time before 1970 written as 1970.
fn log_line(when: SystemTime, path: &str) -> String {
    let secs = when.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    // As `settings::Writer::line` writes a line.
    format!("{KEY}={secs} {}\n", settings::escape(path))
}

#[cfg(test)]
#[path = "times_tests.rs"]
mod tests;
