//! The order a library is shown in: the sort chosen for it, and in the manual sort the order the
//! owner dragged its groups and notes into. Kept with the library itself, so that it travels with
//! the folder:
//!
//! - **The order of the notes** is the order their lines are written in their group's file, as
//!   it always was. A drag rewrites the file ([`move_note_before`], [`add_note_before`], and for
//!   the end of a section the older [`super::move_note`] and [`super::add_note_in_group`]); a note
//!   added later is written at the end of its section, so it shows at the end of its group.
//! - **The order of the groups and the sort** are of the whole library, which has no file of its
//!   own, so they are in [`FILE`] beside the group files: `sort=<key>` and one `group=<file name>`
//!   line per group, in order. A group whose file is not named there (one added later) comes after
//!   the named ones, in file-name order; with no file at all the library reads in file-name order
//!   with its notes as written, which is how every library read before this module. The file is
//!   not a `.md` file, so no reader of the library takes it for a group (mdedit 1.7.1 and mdview
//!   1.3.0 included).
//!
//! [`arranged`] gives the library in the chosen order, to hand to [`super::tree::rows`] or to a
//! search in place of the library as read. The sorts other than [`Sort::Manual`] order the notes
//! inside each section and the groups; the sections keep the order they are written in, since
//! they are the owner's structure and not a list of files.
//!
//! Deliberately not here: the drag itself (the app's, with `mdshared-ui`'s `dnd`), the words of
//! a sort menu (the app's; [`Sort::label`] is the English the apps use), and a reverse order.

use super::times::Times;
use super::{Library, Row, Text, link_line};
use crate::fmt::natural_cmp;
use crate::{files, paths, settings};
use std::cmp::Ordering;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The file in the library folder that holds the sort and the order of the groups.
pub const FILE: &str = "library.ini";

/// The file is read at most this far; a larger one (not written here) reads as no file.
const FILE_BYTES: usize = 256 * 1024;

/// Its section header.
const SECTION: &str = "library";

/// What a [`FILE`] of ours holds, for [`Order::write`] to tell one from another program's file.
const OWN: super::own::Own = super::own::Own {
    name: FILE,
    section: SECTION,
    keys: &["sort", "group"],
    max: FILE_BYTES,
};

/// How a library's notes and groups are ordered. A sort may be added later, so a `match` on it
/// needs a `_` arm; [`Sort::ALL`] and [`Sort::label`] list them all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Sort {
    /// By title, and the groups by name, in the order a person expects names in
    /// ([`natural_cmp`]).
    Name,
    /// The note whose file changed last first; a group by its newest note.
    Changed,
    /// The note an app of the family opened last first ([`super::times::record_open`]); a group
    /// by the note opened last in it. A note never opened comes after the others.
    Opened,
    /// The note made last first; a group by its newest note. See [`super::times`] for what
    /// "made" is where the system keeps no creation time.
    Created,
    /// The order the owner dragged them into: the notes as their files write them, the groups
    /// as [`FILE`] lists them. What a library with no such file reads as.
    #[default]
    Manual,
}

impl Sort {
    /// Every sort, in the order a menu lists them.
    pub const ALL: [Sort; 5] = [
        Sort::Name,
        Sort::Changed,
        Sort::Opened,
        Sort::Created,
        Sort::Manual,
    ];

    /// The word [`FILE`] keeps it by.
    pub fn key(self) -> &'static str {
        match self {
            Sort::Name => "name",
            Sort::Changed => "changed",
            Sort::Opened => "opened",
            Sort::Created => "created",
            Sort::Manual => "manual",
        }
    }

    /// The sort a word of [`FILE`] names, in any case and with spaces around it; `None` for any
    /// other word.
    pub fn from_key(key: &str) -> Option<Sort> {
        let key = key.trim();
        Sort::ALL
            .into_iter()
            .find(|s| s.key().eq_ignore_ascii_case(key))
    }

    /// Its name in a menu, in English: "Name", "Last changed", "Last opened", "Created",
    /// "Manual".
    pub fn label(self) -> &'static str {
        match self {
            Sort::Name => "Name",
            Sort::Changed => "Last changed",
            Sort::Opened => "Last opened",
            Sort::Created => "Created",
            Sort::Manual => "Manual",
        }
    }

    /// The time of a note this sort goes by; `None` for the sorts that go by no time.
    fn time(self, times: &Times, note: &Path) -> Option<SystemTime> {
        let t = times.get(note)?;
        match self {
            Sort::Changed => t.changed,
            Sort::Opened => t.opened,
            Sort::Created => t.created,
            Sort::Name | Sort::Manual => None,
        }
    }
}

/// A library's sort and the order of its groups, as [`FILE`] keeps them. The default is what a
/// library with no such file has: [`Sort::Manual`], with the groups in file-name order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Order {
    /// The sort chosen for the library. Set it and [`Order::write`] to keep it.
    pub sort: Sort,
    /// The groups' file names in the order dragged; empty until a group is moved.
    groups: Vec<PathBuf>,
}

impl Order {
    /// The sort and order of the library in the folder `dir`, from its [`FILE`]. No file, one that
    /// cannot be read or one larger than any this module writes is the default; a line it does
    /// not know is left out, a sort it does not know is [`Sort::Manual`].
    pub fn read(dir: &Path) -> Order {
        match files::read_stable(&dir.join(FILE), FILE_BYTES) {
            Ok(loaded) => Order::parse(&files::decode(&loaded.bytes).0),
            Err(_) => Order::default(),
        }
    }

    /// Writes [`FILE`] in the library folder `dir`, whole, through a temporary file and a rename
    /// ([`settings::write_atomic`]); a library folder with no such file has it made new, never
    /// over a file that appears meanwhile.
    ///
    /// A [`FILE`] that is there is written over only when it is recognised as one of ours: every
    /// line blank, `[library]`, or a `sort=` or `group=` line, as every one this module has
    /// written is. One that holds anything else, is not UTF-8 text, is larger than any this
    /// module writes, is not a file or cannot be read belongs to someone else or cannot be
    /// checked: it is left as it is and the error says so, in words an app can show (review of
    /// mdedit #53, F17). [`Order::read`] still reads such a file as the default order.
    ///
    /// The file is written whole from this value, whatever it holds now: a sort or a group
    /// order another app wrote since this value was read is written over. An app that shares
    /// the library folder with another writes with [`Order::write_merged`] instead.
    pub fn write(&self, dir: &Path) -> io::Result<()> {
        super::own::update(dir, &OWN, |_| Ok(self.to_text()))
    }

    /// Writes to [`FILE`] only what this value changes from `read`, the order as the caller
    /// last read or wrote it, onto the file as it is at the moment of the write, and gives the
    /// order written: keep it as the next `read`, and show it. So a sort or a group order
    /// another app wrote since `read` is kept when the caller did not change that part
    /// itself, where [`Order::write`] would write the caller's older copy over it (release
    /// review, finding 3).
    ///
    /// The file is read again inside the write and [`Order::merged`] is written; which files
    /// are written over and how is as [`Order::write`] says, and so are the errors. A file
    /// that is not there counts as the default order. When the file already holds the merged
    /// order it is written again all the same, as [`Order::write`] does.
    pub fn write_merged(&self, dir: &Path, read: &Order) -> io::Result<Order> {
        let mut written = self.clone();
        super::own::update(dir, &OWN, |now| {
            let now = now.map(Order::parse).unwrap_or_default();
            written = self.merged(read, &now);
            Ok(written.to_text())
        })?;
        Ok(written)
    }

    /// [`Order::write`] with the shared library lock. A busy writer gives
    /// [`io::ErrorKind::WouldBlock`] immediately.
    pub fn write_coordinated(&self, dir: &Path) -> io::Result<()> {
        let _lock = super::LibraryLock::for_update(dir)?;
        self.write(dir)
    }

    /// [`Order::write_merged`] with the shared library lock held across the read, merge
    /// and write. A busy writer gives [`io::ErrorKind::WouldBlock`] immediately.
    pub fn write_merged_coordinated(&self, dir: &Path, read: &Order) -> io::Result<Order> {
        let _lock = super::LibraryLock::for_update(dir)?;
        self.write_merged(dir, read)
    }

    /// `now` with what this value changes from `read` put onto it, part by part: the sort is
    /// this value's when it differs from `read`'s and `now`'s otherwise, and the same for the
    /// order of the groups as a whole. A part both changed is this value's: the caller's
    /// change is the later one. With `now` equal to `read` it is this value.
    pub fn merged(&self, read: &Order, now: &Order) -> Order {
        Order {
            sort: if self.sort != read.sort {
                self.sort
            } else {
                now.sort
            },
            groups: if self.groups != read.groups {
                self.groups.clone()
            } else {
                now.groups.clone()
            },
        }
    }

    /// The order a [`FILE`]'s text holds: the first `sort=` line that names a sort, and every
    /// `group=` line's file name once, in the order written. A name with a folder in it is no
    /// group's (groups are the files of the library folder itself) and is left out.
    pub fn parse(text: &str) -> Order {
        let mut order = Order::default();
        let mut sorted = false;
        for (key, value) in settings::pairs(text) {
            match key {
                "sort" if !sorted => {
                    if let Some(sort) = Sort::from_key(value) {
                        order.sort = sort;
                        sorted = true;
                    }
                }
                "group" => {
                    let name = settings::decode_path(value);
                    let one_name = name.file_name().is_some_and(|n| n == name.as_os_str());
                    if one_name
                        && order.groups.len() < 4 * super::MAX_FILES
                        && !order.groups.iter().any(|g| paths::same_path(g, &name))
                    {
                        order.groups.push(name);
                    }
                }
                _ => {}
            }
        }
        order
    }

    /// The text of its [`FILE`].
    pub fn to_text(&self) -> String {
        let mut out = settings::Writer::new(SECTION);
        out.line("sort", self.sort.key());
        for name in &self.groups {
            out.line("group", &settings::encode_path(name));
        }
        out.finish()
    }

    /// The groups' file names in the order dragged, as [`FILE`] lists them: empty until a group
    /// has been moved. Names of files that are gone are kept until the next move.
    pub fn groups(&self) -> &[PathBuf] {
        &self.groups
    }

    /// The groups of `library` in the manual order, as indices into `library.groups`: those
    /// [`FILE`] names first, in its order, then the rest in the order the library has them (by
    /// file name, as it is read). Every group is in it once.
    pub fn manual(&self, library: &Library) -> Vec<usize> {
        let mut out = Vec::with_capacity(library.groups.len());
        for name in &self.groups {
            if let Some(i) = library.groups.iter().position(|g| is_named(&g.file, name))
                && !out.contains(&i)
            {
                out.push(i);
            }
        }
        let rest: Vec<usize> = (0..library.groups.len())
            .filter(|i| !out.contains(i))
            .collect();
        out.extend(rest);
        out
    }

    /// Moves the group whose file is `file` to just before the group whose file is `before` (to the
    /// end when it is `None`), in the manual order of `library`, and keeps every group's place in
    /// the order from then on. Gives whether the order changed: `false` when `file` or `before` is
    /// no group of `library`, or the group is already there. [`Order::write`] keeps it.
    pub fn move_group(&mut self, library: &Library, file: &Path, before: Option<&Path>) -> bool {
        let mut files: Vec<&Path> = self
            .manual(library)
            .into_iter()
            .map(|i| library.groups[i].file.as_path())
            .collect();
        let Some(from) = files.iter().position(|f| paths::same_path(f, file)) else {
            return false;
        };
        let to = match before {
            Some(b) => match files.iter().position(|f| paths::same_path(f, b)) {
                Some(to) => to,
                None => return false,
            },
            None => files.len(),
        };
        // Before itself, or before the group after it, is where it already is.
        if to == from || to == from + 1 {
            return false;
        }
        let moved = files.remove(from);
        files.insert(if to > from { to - 1 } else { to }, moved);
        self.groups = files
            .iter()
            .filter_map(|f| f.file_name().map(PathBuf::from))
            .collect();
        true
    }
}

/// Whether the group file `file` is the one [`FILE`] names `name`.
fn is_named(file: &Path, name: &Path) -> bool {
    file.file_name()
        .is_some_and(|n| paths::same_path(Path::new(n), name))
}

/// `library` in the order `order` chooses, to list or search in place of the library as read:
/// the same groups and notes, each with its file, its line and its sections, only in another
/// order. `times` gives the times the time sorts go by ([`Times::read`]); the manual and name
/// sorts do not look at it, so `&Times::default()` does for them.
///
/// - [`Sort::Manual`]: the groups in [`Order::manual`]'s order, the notes as written.
/// - [`Sort::Name`]: the groups by name, the notes by title, both as [`natural_cmp`] orders names.
/// - The time sorts: the newest first; a group by its newest note. A note with no such time (not
///   on disk, never opened) comes after those with one, and so does a group with none.
///
/// Every sort is stable: what it cannot tell apart keeps the manual order. Only the order of the
/// notes inside one section means anything to a tree ([`super::tree::rows`] lists each section's
/// notes in the order they come here); the sections keep the order they are written in.
pub fn arranged(library: &Library, order: &Order, times: &Times) -> Library {
    let mut groups: Vec<_> = order
        .manual(library)
        .into_iter()
        .map(|i| library.groups[i].clone())
        .collect();
    match order.sort {
        Sort::Manual => {}
        Sort::Name => {
            for g in &mut groups {
                g.entries.sort_by(|a, b| natural_cmp(&a.title, &b.title));
            }
            groups.sort_by(|a, b| natural_cmp(&a.name, &b.name));
        }
        sort @ (Sort::Changed | Sort::Opened | Sort::Created) => {
            let time = |path: &Path| sort.time(times, path);
            for g in &mut groups {
                g.entries
                    .sort_by(|a, b| newest_first(time(&a.path), time(&b.path)));
            }
            let newest: Vec<Option<SystemTime>> = groups
                .iter()
                .map(|g| g.entries.iter().filter_map(|e| time(&e.path)).max())
                .collect();
            let mut keyed: Vec<_> = newest.into_iter().zip(groups).collect();
            keyed.sort_by(|(a, _), (b, _)| newest_first(*a, *b));
            groups = keyed.into_iter().map(|(_, g)| g).collect();
        }
    }
    Library {
        dir: library.dir.clone(),
        groups,
        omitted: library.omitted,
    }
}

/// The later time first, and no time after any time.
fn newest_first(a: Option<SystemTime>, b: Option<SystemTime>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => b.cmp(&a),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// Moves the note written on `line` to just above the note written on `before`, in the same
/// library file, the line exactly as it is written, and gives the new text: the manual sort's
/// drop of a note between two others. The note takes the section of the note it now stands above.
/// `None` when either line is not a note (a heading, prose, a line inside a code fence), when they
/// are the same line, or when the note is already just above it. To the end of a section, use
/// [`super::move_note`] (or [`super::move_note_in_group`] for the group's own notes); between two
/// files, [`add_note_before`] in the new one and [`super::remove_note`] in the old.
pub fn move_note_before(text: &str, line: usize, before: usize) -> Option<String> {
    let mut doc = Text::new(text);
    let (from, to) = (line.checked_sub(1)?, before.checked_sub(1)?);
    let is_note = |i: usize| matches!(doc.rows.get(i), Some(Row::Note(_)));
    if !is_note(from) || !is_note(to) || from == to || from + 1 == to {
        return None;
    }
    let moved = doc.lines.remove(from);
    doc.lines.insert(if to > from { to - 1 } else { to }, moved);
    Some(doc.into_text())
}

/// Writes a note just above the note written on `before` and gives the new text: the manual
/// sort's drop of a note from another group between two notes of this one. It is written as
/// [`super::add_note`] writes one, with the list marker and indentation of the note it stands
/// above when that one has a marker. `None` when `before` is not a note line.
pub fn add_note_before(text: &str, before: usize, title: &str, path: &Path) -> Option<String> {
    let mut doc = Text::new(text);
    let at = before.checked_sub(1)?;
    let Some(Row::Note(next)) = doc.rows.get(at) else {
        return None;
    };
    let link = link_line(title, path);
    let marked = next.lead.trim_end().ends_with(['-', '*', '+']);
    let line = match (marked, link.strip_prefix("- ")) {
        (true, Some(rest)) => format!("{}{rest}", next.lead),
        _ => link,
    };
    doc.lines.insert(at, line.into());
    Some(doc.into_text())
}

/// Writes the note `written` just above the note written on `before` and gives the new text: the
/// manual sort's drop of a note from another group between two notes of this one, the note
/// written exactly as it was in its own file ([`super::written_note`]) and not rebuilt from its
/// title and path as [`add_note_before`] writes one (review of mdedit #53, F5). `written` is the
/// source line, whole or less its marker; it takes the list marker and indentation of the note it
/// stands above when that one has a marker, `- ` otherwise. A relative target reads as the same
/// file here, as every group file of a library takes one from the library folder. `None` when
/// `before` is not a note line or `written` is not one note line.
pub fn add_written_before(text: &str, before: usize, written: &str) -> Option<String> {
    let body = super::note_body(written)?;
    let mut doc = Text::new(text);
    let at = before.checked_sub(1)?;
    let Some(Row::Note(next)) = doc.rows.get(at) else {
        return None;
    };
    let marked = next.lead.trim_end().ends_with(['-', '*', '+']);
    let line = if marked {
        format!("{}{body}", next.lead)
    } else {
        format!("- {body}")
    };
    doc.lines.insert(at, line.into());
    Some(doc.into_text())
}

#[cfg(test)]
#[path = "order_tests.rs"]
mod tests;
