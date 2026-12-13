//! The notes a run of parts makes (mdedit's `docs/ai-tasks-next-plan.md` 3.4 and 3.6): where
//! they may be, how the record lists them, and how undo takes them away.
//!
//! **Where.** A new note is a `.md` file in the source's own folder, named by the plan of parts
//! ([`crate::parts::new_note_file_name`]). It is written with [`crate::files::create_new`], which
//! refuses a name that is taken, so a run never writes over a file. When a library file lists the
//! source, the note gets one link line there, in the source's section; otherwise no library
//! file is touched.
//!
//! **The record.** [`start_parts_new`] saves the record before anything is written, at
//! [`super::RECORD_VERSION_NEW_NOTES`], with each planned note's path, the digest of the text it
//! will be written with, its source line ranges and its link line, all marked not made. A note is
//! marked made ([`Record::mark_note_made`]) only after its file exists with those bytes, so a run
//! that dies in between leaves a note undo does not touch: its lines are in the source and in the
//! note, never in neither. [`Record::save_parts_outcome`] drops the notes that were not made.
//!
//! **Undo.** A made note is taken away only when the source is back (or still holds its
//! original), the note still holds the bytes the run wrote, and no library line lists it once the
//! run's own line is out. One changed since is kept and listed. It goes through the
//! application's bin, as a split's notes do. A record that says it made a file anywhere else, or a
//! record at the older version that says it made one, is not acted on at all.

use super::{
    Bin, Failure, Gate, Kind, Link, LinkRemoval, NoteRec, Original, PartsNote,
    RECORD_VERSION_NEW_NOTES, Reach, Record, RewriteFile, Sent, State, UndoPlan, UndoReport,
    UndoWork, count, digest_of, has_extension, has_parent_dir, list_library_with_size_policy, load,
    named_in, parts_source_still_whole, same_file, seal, sections_eq,
};
use crate::paths::same_path;
use std::io;
use std::path::{Path, PathBuf};

/// One new note a run of parts plans to make: where, with what, and how it is listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartsNewNote {
    /// Absolute, in the source's folder, ending in `.md`: the source's folder joined with the
    /// plan's [`crate::parts::NewNoteEdit::file_name`].
    pub path: PathBuf,
    /// The whole text it will be written with ([`crate::parts::NewNoteEdit::text`]); the record
    /// keeps its digest, not the text.
    pub text: String,
    /// The source lines it takes, 1-based and inclusive, one per part.
    pub ranges: Vec<(usize, usize)>,
    /// Its first line is the app's title ([`crate::parts::NewNoteEdit::title_added`]).
    pub title_added: bool,
    /// The section of the library file it is listed in, outermost first (the source's).
    pub sections: Vec<String>,
    /// The link line the application will write for it, or empty when it is not listed.
    pub line: String,
}

/// [`super::start_parts`], with new notes: the record is made at
/// [`super::RECORD_VERSION_NEW_NOTES`] and lists `new_notes`, not yet made, after the
/// destinations. `listed_in` is the library file the notes' link lines go to (the one that lists
/// the source), required when any note has a line; it must be a `.md` file directly in the
/// library folder. Each new note must be an absolute `.md` path in the source's folder, with
/// no `..`, and not the source, a destination or another new note. With no new note this is
/// [`super::start_parts`], at [`super::RECORD_VERSION`].
///
/// Write each note with [`crate::files::create_new`] and then call [`Record::mark_note_made`];
/// then the library's lines, the destinations, [`Record::save_parts_outcome`], and the source
/// last.
pub fn start_parts_new(
    library: &Path,
    instruction: &str,
    sent: Option<Sent>,
    source: &RewriteFile,
    notes: &[PartsNote],
    new_notes: &[PartsNewNote],
    listed_in: Option<&Path>,
) -> io::Result<(PathBuf, Record)> {
    start_parts_with_kept(
        library,
        instruction,
        sent,
        source,
        notes,
        PartsOptions {
            new_notes,
            listed_in,
            kept: &[],
        },
    )
}

/// The optional new notes, their listing and the ranges copied while staying in the source.
#[derive(Default)]
pub struct PartsOptions<'a> {
    /// Planned new notes, as in [`start_parts_new`].
    pub new_notes: &'a [PartsNewNote],
    /// The library file that lists them.
    pub listed_in: Option<&'a Path>,
    /// The one-based, inclusive ranges of planned copies. Each must match a planned part.
    pub kept: &'a [(usize, usize)],
}

/// Starts [`start_parts_new`]'s record and also records the planned copies. The keep ranges
/// describe the choice in review. The source replacement and undo still use the file digests.
pub fn start_parts_with_kept(
    library: &Path,
    instruction: &str,
    sent: Option<Sent>,
    source: &RewriteFile,
    notes: &[PartsNote],
    options: PartsOptions<'_>,
) -> io::Result<(PathBuf, Record)> {
    super::start_parts_of(library, instruction, sent, source, notes, options)
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

/// The folder a new note of `source` must be in.
fn folder_of(source: &Path) -> Option<PathBuf> {
    source.parent().map(crate::paths::canonical_or_absolute)
}

/// Whether `note` is a file a run of parts makes beside `source`.
fn beside(source: &Path, note: &Path) -> bool {
    note.is_absolute()
        && !has_parent_dir(note)
        && has_extension(note, &["md"])
        && note.file_name().is_some()
        && match (folder_of(source), note.parent()) {
            (Some(folder), Some(parent)) => {
                same_path(&folder, &crate::paths::canonical_or_absolute(parent))
            }
            _ => false,
        }
}

/// The checks of [`start_parts_new`]'s new notes, after the source's and the destinations'.
/// `taken` holds the source's and the destinations' paths as they were compared.
pub(super) fn check_planned(
    library: &Path,
    source: &RewriteFile,
    new_notes: &[PartsNewNote],
    listed_in: Option<&Path>,
    taken: &[PathBuf],
) -> io::Result<()> {
    let mut seen: Vec<PathBuf> = taken.to_vec();
    for note in new_notes {
        let path = &note.path;
        if path.to_str().is_none_or(|text| text.contains('\0')) || !beside(&source.path, path) {
            return Err(invalid(format!(
                "A new note must be a .md file in the source's folder: {}.",
                path.display()
            )));
        }
        if note
            .ranges
            .iter()
            .any(|&(first, last)| first == 0 || first > last)
        {
            return Err(invalid(
                "A part needs a nonempty range of source lines, numbered from one.".to_string(),
            ));
        }
        let canonical = crate::paths::canonical_or_absolute(path);
        if seen.iter().any(|other| same_path(&canonical, other)) {
            return Err(invalid(format!(
                "The run names the same file twice: {}.",
                path.display()
            )));
        }
        seen.push(canonical);
    }
    if new_notes.iter().any(|note| !note.line.is_empty()) {
        let reach = Reach {
            library: library.to_path_buf(),
            home: None,
        };
        if !listed_in.is_some_and(|file| reach.is_library_file(file)) {
            return Err(invalid(
                "The new notes' lines need a library file directly in the library folder."
                    .to_string(),
            ));
        }
    }
    Ok(())
}

/// Puts the planned new notes into a record being started. A note whose link line the library
/// file `listed_in` already holds, the same line under the same section, keeps no line in the
/// record: that line is not the run's, so [`Record::link_made_notes`] does not add it again
/// and undo does not take it out (review of toolkit #369, finding 7: undo counted on the one
/// line it found, which could be the owner's last one).
pub(super) fn plan_into(
    record: &mut Record,
    library: &Path,
    new_notes: &[PartsNewNote],
    listed_in: Option<&Path>,
) {
    record.version = RECORD_VERSION_NEW_NOTES;
    if let Some(file) = listed_in {
        record.group.file = file.to_path_buf();
        record.group.name = file
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
    } else {
        record.group.file = library.to_path_buf();
    }
    // The library file as it is before the run: a planned line it holds already is not the
    // run's (review of toolkit #369, finding 7).
    let there = listed_in.and_then(|file| {
        let text = super::library_text_of(file)?;
        let base = file.parent().unwrap_or(library).to_path_buf();
        Some((text, base))
    });
    for note in new_notes {
        let held = there.as_ref().is_some_and(|(text, base)| {
            !note.line.is_empty() && holds_line(text, base, &note.path, &note.sections, &note.line)
        });
        record.notes.push(NoteRec {
            path: note.path.clone(),
            created: false,
            sha256: crate::update::sha256_hex(note.text.as_bytes()),
            ranges: note.ranges.clone(),
            heading_shift: 0,
            title_added: note.title_added,
            sections: note.sections.clone(),
            line: if held {
                String::new()
            } else {
                note.line.clone()
            },
        });
    }
}

/// Whether the library file's `text` holds, under `sections`, a line that reads `line` and
/// lists `path`: the line undo would take out for a run's note ([`plan_made`]), the same test
/// [`super::with_links_removed`] makes. `base` is the library file's folder.
fn holds_line(text: &str, base: &Path, path: &Path, sections: &[String], line: &str) -> bool {
    let target = super::link_target(path, base);
    crate::library::parse(text, base).entries.iter().any(|e| {
        same_file(&e.path, &target)
            && sections_eq(&e.sections, sections)
            && text
                .lines()
                .nth(e.line.saturating_sub(1))
                .is_some_and(|l| l.trim_end() == line.trim_end())
    })
}

/// The new notes a record of [`start_parts_new`] says its run made: marked made, at the version
/// that makes them, and not one of its destinations. None for any other record.
pub(super) fn made_notes(record: &Record) -> impl Iterator<Item = &NoteRec> {
    record.notes.iter().filter(move |n| {
        record.kind == Kind::Parts
            && record.version == RECORD_VERSION_NEW_NOTES
            && n.created
            && !has_original(&record.originals, &n.path)
    })
}

/// The new notes `record` says its run made ([`made_notes`]) that do not hold the bytes it
/// wrote now, each read once: changed, gone or unreadable.
pub(super) fn made_notes_changed(record: &Record) -> Vec<PathBuf> {
    made_notes(record)
        .filter(|note| !digest_of(&note.path).is_some_and(|d| d.eq_ignore_ascii_case(&note.sha256)))
        .map(|note| note.path.clone())
        .collect()
}

/// Whether the record holds an original for `path`: a destination's, not a new note's.
pub(super) fn has_original(originals: &[Original], path: &Path) -> bool {
    originals.iter().any(|o| same_path(&o.path, path))
}

impl Record {
    /// Marks the new note `note` as made by this run, in one record write: call it right after
    /// [`crate::files::create_new`] wrote it. It refuses (and changes nothing) unless this is a
    /// writing record of [`start_parts_new`] whose source digest is not saved yet, the record
    /// on disk is this one, `note` is one of its planned new notes, and the file there is a
    /// regular file with the bytes the record names. A note that is not marked is never removed
    /// by undo.
    pub fn mark_note_made(&mut self, path: &Path, library: &Path, note: &Path) -> io::Result<()> {
        let refuse = |why: &str| Err(invalid(why.to_string()));
        if self.kind != Kind::Parts
            || self.version != RECORD_VERSION_NEW_NOTES
            || self.state != State::Writing
        {
            return refuse("This is not the writing record of a run that makes notes.");
        }
        if self.originals.first().is_none_or(|s| !s.written.is_empty()) {
            return refuse("The run's notes are made before its outcome is saved.");
        }
        let lock = super::RunLock::for_write(path)?;
        if load(path, library).as_ref() != Some(&*self) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The parts record on disk is missing, unreadable, or has changed.",
            ));
        }
        let Some(at) = self.notes.iter().position(|n| {
            same_path(&n.path, note) && !n.created && !has_original(&self.originals, &n.path)
        }) else {
            return refuse("This run did not plan to make that note, or it is marked already.");
        };
        let Some(rec) = self.notes.get(at) else {
            return refuse("This run did not plan to make that note.");
        };
        if !digest_of(note).is_some_and(|d| d.eq_ignore_ascii_case(&rec.sha256)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "{} does not hold the text this run planned for it.",
                    note.display()
                ),
            ));
        }
        let mut saved = self.clone();
        if let Some(rec) = saved.notes.get_mut(at) {
            rec.created = true;
        }
        saved.close_locked(path, library, &lock)?;
        *self = saved;
        Ok(())
    }
}

impl Record {
    /// Step 3 of the plan's 3.6, recorded: adds the link lines of the new notes this run made
    /// ([`Record::mark_note_made`]) to the library file that lists the source (the `listed_in`
    /// of [`start_parts_new`]), through the application's `gate`, and keeps in the record what
    /// that add really did (review of mdedit #51, finding 7). Gives the notes linked, in the
    /// record's order; nothing to link gives an empty list and writes nothing.
    ///
    /// - When the gate adds them, the file's text from before the add is kept beside the text
    ///   the add left ([`super::Added`], as a run of Write notes keeps it), when the file then
    ///   holds exactly those lines added to it; undo, while the file still holds what the add
    ///   left, gives it back byte for byte (its line ends, its last line, its blank lines).
    /// - When the gate refuses, the record forgets those notes' lines, in one record write,
    ///   and the gate's words are the error ([`io::ErrorKind::Other`]): undo then takes no line
    ///   out for them, so a line that was there before the run, the same as this run's, stays,
    ///   and so does the note it lists. Before this, a record kept every planned line whether
    ///   or not it was written.
    ///
    /// Call it after the notes are made and marked, and before the destinations and
    /// [`Record::save_parts_outcome`]; it refuses (and changes nothing) unless this is a
    /// writing record of [`start_parts_new`] whose outcome is not saved and the record on disk
    /// is this one.
    ///
    /// Before the gate is asked, the record is written without these notes' lines. After a
    /// successful add, the lines and any available group receipt are saved. Approved undo
    /// checks that receipt before treating a line as the run's own. A record that cannot be written
    /// is the error, as the system gave it: before the gate, the gate is not asked and nothing
    /// is added; after it, the lines are in the library file and the record does not claim
    /// them, so undo leaves them, and the notes they list. Either way the application stops
    /// the run there (the record it would go on writing is not writable).
    pub fn link_made_notes(
        &mut self,
        path: &Path,
        library: &Path,
        gate: &mut dyn Gate,
    ) -> io::Result<Vec<PathBuf>> {
        let base = super::record_library(library);
        let library = base.as_ref();
        if self.kind != Kind::Parts
            || self.version != RECORD_VERSION_NEW_NOTES
            || self.state != State::Writing
            || self.originals.first().is_none_or(|s| !s.written.is_empty())
        {
            return Err(invalid(
                "This is not the writing record of a run that makes notes.".to_string(),
            ));
        }
        let lock = super::RunLock::for_write(path)?;
        if load(path, library).as_ref() != Some(&*self) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The parts record on disk is missing, unreadable, or has changed.",
            ));
        }
        let noted: Vec<&NoteRec> = made_notes(self).filter(|n| !n.line.is_empty()).collect();
        if noted.is_empty() {
            return Ok(Vec::new());
        }
        let file = self.group.file.clone();
        let reach = Reach {
            library: library.to_path_buf(),
            home: None,
        };
        if !reach.is_library_file(&file) {
            return Err(invalid(format!(
                "{} is not a library file directly in the library folder.",
                file.display()
            )));
        }
        // Each link leads where the recorded line leads, written as that line writes it (a
        // path relative to the library file stays relative), so the line the gate writes is the
        // line the record keeps and undo finds its own line (review of toolkit #369, finding 9).
        // A line whose target is not the note is written with the note's own path, as before.
        let base = file.parent().unwrap_or(library).to_path_buf();
        let notes: Vec<PathBuf> = noted.iter().map(|n| n.path.clone()).collect();
        let link_of = |n: &NoteRec| {
            let (title, written) = super::link_parts(&n.line);
            let written = PathBuf::from(written);
            let path = if same_file(&super::link_target(&written, &base), &n.path) {
                written
            } else {
                n.path.clone()
            };
            Link {
                path,
                title,
                sections: n.sections.clone(),
                line: n.line.clone(),
            }
        };
        // A note whose line the file holds already, as recorded or as the library's writer
        // writes it, is not added again: the file did not hold it when the run started
        // ([`plan_into`]), so it is this run's from an earlier call (review of toolkit #371,
        // finding 7: a second call added every line twice).
        let now = super::library_text_of(&file);
        let held = |n: &NoteRec| {
            now.as_ref().is_some_and(|text| {
                let link = link_of(n);
                let written = crate::library::link_line(&link.title, &link.path);
                [n.line.as_str(), written.as_str()]
                    .iter()
                    .any(|line| holds_line(text, &base, &n.path, &n.sections, line))
            })
        };
        let links: Vec<Link> = noted
            .iter()
            .filter(|n| !held(n))
            .map(|n| link_of(n))
            .collect();
        if links.is_empty() {
            return Ok(notes);
        }
        let linked = |path: &Path| notes.iter().any(|n| same_path(n, path));
        // Before the gate is asked, the record on disk stops claiming the lines: it claims
        // them again only once the gate has added them (review of toolkit #369, finding 4).
        // A record that cannot be written here is the answer, and the gate is not asked.
        let mut unclaimed = self.clone();
        for note in unclaimed
            .notes
            .iter_mut()
            .filter(|n| n.created && linked(&n.path))
        {
            note.line.clear();
        }
        unclaimed.close_locked(path, library, &lock)?;
        let claimed = std::mem::replace(self, unclaimed);
        // The text the add started from, as the gate says it, or as read just before when that
        // cannot be mistaken (review of toolkit #369, finding 8).
        let before = super::add_through(gate, &file, &links).map_err(io::Error::other)?;
        let mut saved = claimed;
        // Each line as the add wrote it: the library's writer spells a path its own way (`<>`
        // around one with a space), so a planned `notes/a%20b.md` is written `<notes/a b.md>`.
        // The record keeps the line the file holds, so undo finds it (review of toolkit #371,
        // finding 7).
        if let Some(text) = super::library_text_of(&file) {
            for link in &links {
                let written = crate::library::link_line(&link.title, &link.path);
                let Some(note) = saved.notes.iter_mut().find(|n| {
                    n.created && linked(&n.path) && n.line == link.line && !n.line.is_empty()
                }) else {
                    continue;
                };
                if written != note.line
                    && !holds_line(&text, &base, &note.path, &note.sections, &note.line)
                    && holds_line(&text, &base, &note.path, &note.sections, &written)
                {
                    note.line = written;
                }
            }
        }
        saved.keep_added(&file, before, &links, library);
        saved.close_locked(path, library, &lock)?;
        *self = saved;
        Ok(notes)
    }
}

/// Why undo does not act on a record of parts at all because of a note it says it made: one
/// that is not a new note beside the source, a made note in a record at the older version, or
/// a link line in a file that is not a library file.
pub(super) fn check_made(record: &Record, library: &Path) -> Result<(), String> {
    let made: Vec<&NoteRec> = record.notes.iter().filter(|n| n.created).collect();
    if made.is_empty() {
        return Ok(());
    }
    let foreign = |path: &Path| {
        format!(
            "{} is not a file a run of parts makes, so this run is not undone.",
            path.display()
        )
    };
    for note in &made {
        if record.version != RECORD_VERSION_NEW_NOTES
            || has_original(&record.originals, &note.path)
            || !beside(&record.source.path, &note.path)
        {
            return Err(foreign(&note.path));
        }
    }
    if made.iter().any(|n| !n.line.is_empty()) {
        let reach = Reach {
            library: library.to_path_buf(),
            home: None,
        };
        if !reach.is_library_file(&record.group.file) {
            return Err(foreign(&record.group.file));
        }
        if let Some(why) = seal::library_files_refusal(record, library) {
            return Err(why);
        }
    }
    Ok(())
}

/// Why undo does not take a made note or its line now: the library could not be read in full.
const INCOMPLETE: &str = "The library could not be read in full, so there is no telling which \
     notes a line still lists. Nothing was removed.";

/// What undo would do with the notes the run made, added to `plan`, which the source's and
/// the destinations' have already filled. A note goes when it holds the bytes the run wrote and
/// nothing lists it once the run's line is out; one changed since is kept with its line.
pub(super) fn plan_made(record: &Record, library: &Path, plan: &mut UndoPlan) {
    let made: Vec<&NoteRec> = record.notes.iter().filter(|n| n.created).collect();
    if made.is_empty() {
        return;
    }
    let listed = list_library_with_size_policy(library, true);
    // A library that could not be read in full cannot say which lines still list a note: undo
    // does nothing at all then, as undo of every other run does (review of mdedit #51,
    // finding 8). The source is not put back either, so the run is whole as it was.
    if !listed.complete {
        plan.refusal = Some(INCOMPLETE.to_string());
        return;
    }
    // What a later run made under the same names, and the lines it wrote for them: that run's,
    // not this one's (review of mdedit #51, finding 4).
    let later = super::claimed_later(record, library);
    plan.later_unread = later.unread.clone();
    let confirmed = lines_confirmed(record);
    let mut removals = Vec::new();
    for note in made {
        // A line the record cannot show the gate added is not the run's to take out.
        let unconfirmed;
        let note = if confirmed || note.line.is_empty() {
            note
        } else {
            unconfirmed = NoteRec {
                line: String::new(),
                ..note.clone()
            };
            &unconfirmed
        };
        if later.claims(&note.path) {
            plan.later.push(note.path.clone());
            // The note is the later run's; this run's own line beside its line is not
            // (review of toolkit #369, finding 10).
            if later.leaves_own_line(&listed, &record.group.file, note) {
                removals.push(LinkRemoval {
                    path: note.path.clone(),
                    sections: note.sections.clone(),
                    line: note.line.clone(),
                });
            }
            continue;
        }
        let named = named_in(&listed, &note.path);
        let in_group: Vec<_> = named
            .iter()
            .filter(|l| same_file(&l.file, &record.group.file))
            .collect();
        let exact = !note.line.is_empty()
            && in_group.iter().any(|l| {
                sections_eq(&l.sections, &note.sections)
                    && l.line.trim_end() == note.line.trim_end()
            });
        let file_goes = if note.path.symlink_metadata().is_err() {
            plan.gone.push(note.path.clone());
            false
        } else if digest_of(&note.path).is_some_and(|d| d.eq_ignore_ascii_case(&note.sha256)) {
            true
        } else {
            // Changed since: the note is the owner's now, and so is its line.
            plan.kept.push(note.path.clone());
            continue;
        };
        if exact {
            removals.push(LinkRemoval {
                path: note.path.clone(),
                sections: note.sections.clone(),
                line: note.line.clone(),
            });
        } else if !in_group.is_empty() {
            plan.links_kept.push(note.path.clone());
        } else if !note.line.is_empty() {
            plan.links_gone += 1;
        }
        if file_goes {
            let left = named.len() - usize::from(exact);
            if left == 0 && listed.complete {
                plan.notes.push(note.path.clone());
            } else {
                plan.held.push(note.path.clone());
            }
        }
    }
    if !removals.is_empty() {
        plan.links.push((record.group.file.clone(), removals));
    }
}

/// Whether the link lines `record` keeps for its made notes are lines the run added, as far as
/// the record can show (review of toolkit #371, finding 4). The record keeps each planned line
/// from its start, and the same field holds it once the gate has added it
/// ([`Record::link_made_notes`]), so a run that died, or whose record could not be written,
/// between marking a note made and that add leaves a record that names a line nobody wrote; an
/// identical line of the owner's would then be taken out by undo, and the note with it. The
/// lines are the run's once its outcome is saved ([`Record::save_parts_outcome`], called only
/// after the lines are added or forgotten), or when the record keeps what the gate's add did
/// to the library file ([`super::Added`], kept only when the file holds exactly that add).
/// Before either, undo takes out no line of a made note, and a note a line lists stays.
fn lines_confirmed(record: &Record) -> bool {
    record
        .originals
        .first()
        .is_some_and(|source| !source.written.is_empty())
        || record
            .added
            .iter()
            .any(|added| same_file(&added.file, &record.group.file))
}

/// What undo needs for the notes a run of parts made: the application's gate for the library
/// file, its bin, and the way the bin is used for this record.
pub(super) struct Undo<'a, 'b> {
    pub(super) gate: &'a mut dyn Gate,
    pub(super) bin: &'a mut dyn Bin,
    pub(super) disposal: &'a mut seal::Disposal<'b>,
}

impl Undo<'_, '_> {
    /// Takes the run's lines out, then each made note the plan lets go, checked again now.
    /// Called only once the source holds its original.
    pub(super) fn run(
        self,
        record: &Record,
        source: &Original,
        plan: &UndoPlan,
        report: &mut UndoReport,
        work: &mut UndoWork<'_>,
    ) {
        let library = work.library;
        report.kept.extend(plan.kept.iter().cloned());
        report.links_kept.extend(plan.links_kept.iter().cloned());
        report.held_back.extend(plan.held.iter().cloned());
        report.later.extend(plan.later.iter().cloned());
        // Read again now: the source is back, and the plan was made a while ago. A library that
        // cannot be read in full now keeps every line and every note, and the run stays to be
        // undone again (finding 8).
        if (!plan.links.is_empty() || !plan.notes.is_empty())
            && !list_library_with_size_policy(library, true).complete
        {
            report.held_back.extend(plan.notes.iter().cloned());
            report
                .failures
                .push(Failure::new(library, INCOMPLETE.to_string()));
            return;
        }
        for (file, removals) in &plan.links {
            if !parts_source_still_whole(source, report)
                || !work.remove_links(self.gate, file, removals, &[], report)
            {
                return;
            }
        }
        if plan.notes.is_empty() {
            return;
        }
        let _lock = match crate::library::LibraryLock::try_acquire(library) {
            Ok(lock) => lock,
            Err(e) => {
                report.held_back.extend(plan.notes.iter().cloned());
                report.failures.push(Failure::new(library, e.to_string()));
                return;
            }
        };
        let listed = list_library_with_size_policy(library, true);
        // A library that cannot be read in full now keeps every note, and that is a failure:
        // the run stays to be undone again, not marked undone with its notes left (review of
        // toolkit #369, finding 11).
        if !listed.complete {
            report.held_back.extend(plan.notes.iter().cloned());
            report
                .failures
                .push(Failure::new(library, INCOMPLETE.to_string()));
            return;
        }
        for note in &plan.notes {
            if !named_in(&listed, note).is_empty() {
                report.held_back.push(note.clone());
                continue;
            }
            let own = record.notes.iter().find(|n| {
                n.created
                    && same_path(&n.path, note)
                    && beside(&record.source.path, note)
                    && digest_of(note).is_some_and(|d| d.eq_ignore_ascii_case(&n.sha256))
            });
            let Some(own) = own else {
                report.kept.push(note.clone());
                continue;
            };
            if !parts_source_still_whole(source, report) {
                return;
            }
            let source_is_whole = || {
                if digest_of(&source.path).is_some_and(|d| d.eq_ignore_ascii_case(&source.sha256)) {
                    Ok(())
                } else {
                    Err("The source changed before the made note could be removed.".into())
                }
            };
            match self
                .disposal
                .dispose_checked(self.bin, note, &own.sha256, &source_is_whole)
            {
                Ok(()) => {
                    report.removed_notes.push(note.clone());
                    if !work.note_removed(note, report) {
                        return;
                    }
                }
                Err(why) => {
                    report.bin_failures.push(Failure::new(note, why));
                    report.kept.push(note.clone());
                }
            }
        }
    }
}

/// The question's words for the notes a run of parts made, after its originals'.
pub(super) fn sentence(plan: &UndoPlan, group: &str, s: &mut String) {
    if !plan.notes.is_empty() {
        let named: Vec<String> = plan.notes.iter().map(|p| p.display().to_string()).collect();
        s.push_str(&format!(
            " Removes {} this run made: {}.",
            count(plan.notes.len(), "new note", "new notes"),
            named.join(", ")
        ));
    }
    let lines: usize = plan.links.iter().map(|(_, l)| l.len()).sum();
    if lines > 0 {
        s.push_str(&format!(
            " Takes {} out of {group}.",
            count(lines, "link line", "link lines")
        ));
    }
    if !plan.kept.is_empty() {
        s.push_str(&format!(
            " {} this run made {} changed since and {} kept.",
            count(plan.kept.len(), "new note", "new notes"),
            if plan.kept.len() == 1 { "was" } else { "were" },
            if plan.kept.len() == 1 { "is" } else { "are" },
        ));
    }
    if !plan.held.is_empty() {
        s.push_str(&format!(
            " {} this run made {}, because a line in the library lists {}.",
            count(plan.held.len(), "new note", "new notes"),
            if plan.held.len() == 1 {
                "stays"
            } else {
                "stay"
            },
            if plan.held.len() == 1 { "it" } else { "them" },
        ));
    }
    if !plan.later.is_empty() {
        s.push_str(&format!(
            " {} this run made {} a later run's now, with {} line, and {}.",
            count(plan.later.len(), "new note", "new notes"),
            if plan.later.len() == 1 { "is" } else { "are" },
            if plan.later.len() == 1 {
                "its"
            } else {
                "their"
            },
            if plan.later.len() == 1 {
                "stays"
            } else {
                "stay"
            },
        ));
        super::unread_sentence(plan, s);
    }
}
