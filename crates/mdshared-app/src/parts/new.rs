//! New notes: a part may name a new note by one title line, and the note is made from the
//! source's own lines under it ([`super::parse_new`]).
//!
//! What the model gives is the words of a title and nothing else. The words are cleaned as a new
//! heading's are; the file name is made from them by [`new_note_file_name`]; the note's text is
//! the title line, a blank line and the parts in source order, one blank line between them
//! (a single line break where two consecutive parts join as one tight list, `joins_tight`)
//! ([`Plan::compose_new_note`]); and before the text is handed out it is proved: taking the title
//! line and the app's line breaks out of it gives the source's lines of its ticked parts, byte for
//! byte, and the title line and the file name, made again from the words, are the same.
//!
//! The application owns the folder listing (names only, given to [`super::parse_new`]), where
//! the note is written (beside the source, with a write that refuses a taken name), its link
//! line, and the record. Deliberately not here: paths, I/O, or any second spelling of a taken
//! name (`gardening-2.md` is never made: a taken name is refused on its row).

use super::compose::{consume, contains_part, eol, finish};
use super::{
    Check, HeadingFault, MAX_NEW_NOTES, MAX_NOTES, Note, Part, PlacedParts, Plan, ProofError,
    heading, scan, update_open_blocks,
};
use crate::runs::Json;
use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::Arc;

/// One proposed new note, with its own tick separate from all its parts' ticks. It is made
/// only when it is ticked, not taken, and has at least one ticked part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewNote {
    /// The cleaned words of the title, shown and edited in review, without escapes.
    pub words: String,
    /// The file name made from the words by [`new_note_file_name`], `.md` included.
    pub file_name: String,
    /// Whether the note will be made if it has a ticked part. A taken note is never ticked.
    pub ticked: bool,
    /// A file of this name was in the source's folder when the plan was made: the note cannot
    /// be ticked until it is renamed ([`Plan::rename_new_note`]).
    pub taken: bool,
    key: heading::Key,
    /// Named in review ([`Plan::put_part`]), not proposed by the answer: its title is the
    /// owner's words.
    named: bool,
}

impl NewNote {
    /// A ticked row named in review ([`Plan::put_part`]): the words cleaned, the file name made
    /// from them and free.
    pub(super) fn named(words: String, file_name: String, key: heading::Key) -> Self {
        Self {
            words,
            file_name,
            ticked: true,
            taken: false,
            key,
            named: true,
        }
    }

    /// Whether the note was named in review ("Put in…" with a new name, [`Plan::put_part`]):
    /// its title line is then the owner's words, not the answer's.
    pub fn by_hand(&self) -> bool {
        self.named
    }

    /// The title line as it will be written (without a break): `# ` and the escaped words.
    /// It is not written when the note's first part starts with a level-1 heading of its own
    /// ([`NewNoteEdit::title_added`]).
    pub fn line(&self) -> String {
        heading::line(1, &self.words)
    }
}

/// What the new-note checks found about one part, for its row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewCheck {
    /// The answer gave both `note` and `new`: the sent note won. `proposed` is the answer's
    /// words on one line, at most 200 characters, as it was given (it is never written).
    NoteWon { proposed: String },
    /// The proposed title named the sent note `note` (by its name, its first heading or its
    /// file name), so the part goes to the end of that note. `proposed` is the cleaned words.
    SentNote { note: usize, proposed: String },
    /// The proposed words could not be a title. The part stays in the source.
    NoTitle(TitleFault),
    /// The plan already had [`MAX_NEW_NOTES`] new notes. The part stays in the source.
    Limit,
}

/// Why no new note could be made from a proposal or a rename.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleFault {
    /// The `new` field was present but was not a string.
    NotString,
    /// No letter or digit was left after cleaning.
    NoWords,
    /// The cleaned words contained an address marker.
    Address,
    /// The words gave no file name.
    NoName,
    /// A file of that name is in the source's folder (a rename only; a proposal gives a row
    /// that cannot be ticked instead).
    Taken,
    /// The row does not exist or was merged into another.
    UnknownRow,
}

impl TitleFault {
    pub(super) fn of(fault: HeadingFault) -> Self {
        match fault {
            HeadingFault::NotString => Self::NotString,
            HeadingFault::Address => Self::Address,
            _ => Self::NoWords,
        }
    }
}

/// Where a renamed new note's parts went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renamed {
    /// They are in this new-note row: the renamed one, or the earlier row it merged with.
    Row(usize),
    /// The new words named this sent note: the parts go to its end, and the row is gone.
    Note(usize),
}

/// A checked new note: its file name and its whole text, proved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewNoteEdit {
    /// The file name, the same as the row's: write it beside the source, never over a file.
    pub file_name: String,
    /// The whole text: the title line (unless `title_added` is false), a blank line, then the
    /// parts in source order with one blank line between them, ending in a line break. The line
    /// breaks are the source's. There is no byte order mark. Two consecutive parts that
    /// `joins_tight` joins as one tight list get a single line break between them instead of
    /// the blank line.
    pub text: String,
    /// The first line is the app's title line, made from the model's words. False when the
    /// first part starts with a level-1 heading, which then is the title.
    pub title_added: bool,
    /// The receipt for these exact contents. Keep it only if the note was made.
    pub placed: PlacedParts,
}

/// The file name of a new note titled `words`: the split's [`crate::split::note_slug`] (lower
/// case, a hyphen for each run of spaces), leading dots taken off so the file is not hidden,
/// a `.md` the words ended in taken off so it is not doubled, the library's
/// [`crate::library::folder_name`] (no character a file system refuses, no device name, at
/// most 64 characters), and `.md`. `None` when no letter or digit is left of the words.
pub fn new_note_file_name(words: &str) -> Option<String> {
    let slug = crate::split::note_slug(words);
    let slug = slug.trim_start_matches('.');
    let stem = slug
        .strip_suffix(".markdown")
        .or_else(|| slug.strip_suffix(".md"))
        .unwrap_or(slug);
    if !stem.chars().any(char::is_alphanumeric) {
        return None;
    }
    let mut stem = crate::library::folder_name(stem);
    // The slug is lower case, so the capital `Untitled` is the empty name's stand-in.
    if stem == "Untitled" {
        return None;
    }
    // A name is at most 255 bytes on Linux and macOS (and 255 UTF-16 units on Windows, never
    // more than its UTF-8 bytes): 64 characters of four bytes each would pass it, so the stem
    // is cut to leave room for `.md`, at a character's edge, and again before any space or dot
    // the cut left at its end (review of mdedit #51, finding 17).
    if stem.len() > NAME_MAX_BYTES - 3 {
        let mut cut = NAME_MAX_BYTES - 3;
        while !stem.is_char_boundary(cut) {
            cut -= 1;
        }
        stem.truncate(cut);
        stem.truncate(stem.trim_end_matches([' ', '.']).len());
        if !stem.chars().any(char::is_alphanumeric) {
            return None;
        }
    }
    Some(format!("{stem}.md"))
}

/// The longest file name, in bytes, [`new_note_file_name`] gives, `.md` included.
const NAME_MAX_BYTES: usize = 255;

/// The names a new note's words are compared with, for each sent note.
#[derive(Debug)]
struct SentName {
    name: heading::Key,
    first: Option<heading::Key>,
    file: String,
}

/// A name's last component: a path given by mistake names its file.
fn leaf(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or_default()
}

/// What [`super::parse_new`] knows before it reads the answer.
#[derive(Debug)]
pub(super) struct Context {
    taken: HashSet<String>,
    sent: Vec<SentName>,
}

impl Context {
    pub(super) fn new<S: AsRef<str>>(source: Note<'_>, notes: &[Note<'_>], folder: &[S]) -> Self {
        let mut taken: HashSet<String> = folder
            .iter()
            .map(|name| leaf(name.as_ref()).to_lowercase())
            .collect();
        taken.insert(leaf(source.name).to_lowercase());
        let sent = notes
            .iter()
            .take(MAX_NOTES)
            .map(|note| {
                let file = leaf(note.name);
                let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
                let doc = super::Snapshot::new(note.text);
                let first = scan::scan(&doc, note.headings)
                    .headings
                    .first()
                    .and_then(|h| doc.line(h.line))
                    .map(|line| {
                        let words = crate::split::answer::heading_words(line);
                        heading::key(&words.replace("&lt;", "<").replace("&amp;", "&"))
                    });
                SentName {
                    name: heading::key(&stem.replace(['-', '_'], " ")),
                    first,
                    file: file.to_lowercase(),
                }
            })
            .collect();
        Self { taken, sent }
    }
}

/// The new notes of a plan. Empty and off for a plan made by [`super::parse`].
#[derive(Debug, Default)]
pub(super) struct State {
    on: bool,
    rows: Vec<Option<NewNote>>,
    taken: HashSet<String>,
    sent: Vec<SentName>,
    /// The source's level-1 heading lines, zero-based and sorted.
    titles: Vec<usize>,
    /// The proposals past the limit, one per title, while the answer is read.
    over: Vec<NewNote>,
    over_count: usize,
}

impl State {
    pub(super) fn with(context: Context, titles: Vec<usize>) -> Self {
        Self {
            on: true,
            taken: context.taken,
            sent: context.sent,
            titles,
            ..Self::default()
        }
    }

    pub(super) fn on(&self) -> bool {
        self.on
    }

    pub(super) fn row(&self, row: usize) -> Option<&NewNote> {
        self.rows.get(row)?.as_ref()
    }

    pub(super) fn rows(&self) -> usize {
        self.rows.len()
    }

    /// Adds a row at the end; gives its number.
    pub(super) fn push_row(&mut self, note: NewNote) -> usize {
        self.rows.push(Some(note));
        self.rows.len() - 1
    }

    /// Retires a row: it is gone from [`Plan::new_notes`] and its number is not used again.
    pub(super) fn retire_row(&mut self, row: usize) {
        if let Some(slot) = self.rows.get_mut(row) {
            *slot = None;
        }
    }

    pub(super) fn close(&mut self) {
        self.over_count = self.over.len();
        self.over = Vec::new();
    }

    pub(super) fn sent_note(&self, key: &heading::Key, file: &str) -> Option<usize> {
        self.sent.iter().position(|sent| {
            sent.name.matches(key)
                || sent.first.as_ref().is_some_and(|first| first.matches(key))
                || sent.file == file
        })
    }

    pub(super) fn is_taken(&self, file: &str) -> bool {
        self.taken.contains(&file.to_lowercase())
    }

    /// The open-block, confidence and tick of a part that goes to a new note or stays.
    pub(super) fn finish_part(
        &self,
        part: &mut Part,
        source_open: Option<scan::Open>,
        confidence: Option<f64>,
    ) {
        if part.new_note.is_none() {
            return;
        }
        if let Some(open) = source_open.filter(|open| part.range.contains(&open.line())) {
            part.checks.push(match open {
                scan::Open::Fence(_) => Check::OpenSourceFence,
                scan::Open::Html(_) => Check::OpenSourceHtml,
            });
        }
        let sure = confidence.is_some_and(|n| n >= super::SURE);
        if !sure {
            part.checks.push(Check::NotSure);
        }
        part.ticked = sure && part.can_tick();
    }
}

pub(super) fn same_group(row: Option<&NewNote>, key: &heading::Key, file: &str) -> bool {
    row.is_some_and(|n| n.key.matches(key) || n.file_name == file)
}

/// What [`read`] did with an entry.
pub(super) enum Read {
    /// No `new` to read, or `note` won: file it as [`super::parse`] does.
    Note,
    /// The title named this sent note: file the part at its end.
    Sent(usize),
    /// The part goes to a new note ([`Part::new_note`]).
    Row,
    /// The part stays in the source ([`NewCheck::NoTitle`], [`NewCheck::Limit`]).
    Stays,
}

/// Checks 1 to 6 of an entry's `new`.
pub(super) fn read(plan: &mut Plan, part: &mut Part, entry: &Json) -> Read {
    let present = |name: &str| entry.get(name).filter(|v| !matches!(v, Json::Null));
    let Some(raw) = present("new") else {
        return Read::Note;
    };
    if present("note").is_some() {
        part.new_checks.push(NewCheck::NoteWon {
            proposed: heading::one_line(raw.str().unwrap_or_default(), 200),
        });
        return Read::Note;
    }
    let words = match raw
        .str()
        .ok_or(TitleFault::NotString)
        .and_then(|words| heading::clean(words).map_err(TitleFault::of))
    {
        Ok(words) => words,
        Err(fault) => {
            part.new_checks.push(NewCheck::NoTitle(fault));
            return Read::Stays;
        }
    };
    let Some(file) = new_note_file_name(&words) else {
        part.new_checks.push(NewCheck::NoTitle(TitleFault::NoName));
        return Read::Stays;
    };
    let key = heading::key(&words);
    let state = &mut plan.new;
    if let Some(note) = state.sent_note(&key, &file) {
        part.new_checks.push(NewCheck::SentNote {
            note,
            proposed: words,
        });
        return Read::Sent(note);
    }
    if let Some(row) = state
        .rows
        .iter()
        .position(|row| same_group(row.as_ref(), &key, &file))
    {
        part.new_note = Some(row);
        return Read::Row;
    }
    if state.rows.len() < MAX_NEW_NOTES {
        let taken = state.is_taken(&file);
        part.new_note = Some(state.rows.len());
        state.rows.push(Some(NewNote {
            words,
            file_name: file,
            ticked: !taken,
            taken,
            key,
            named: false,
        }));
        return Read::Row;
    }
    if !state
        .over
        .iter()
        .any(|row| same_group(Some(row), &key, &file))
    {
        state.over.push(NewNote {
            words,
            file_name: file,
            ticked: false,
            taken: false,
            key,
            named: false,
        });
    }
    part.new_checks.push(NewCheck::Limit);
    Read::Stays
}

/// Whether consecutive ticked parts `a` then `b` of one new note are written with a single
/// line break between them instead of a blank line, so items that were a tight list in the
/// source stay one tight list in the note. All three rules must hold, and anything else
/// keeps the blank line, which is never wrong Markdown.
///
/// First, the seam sits inside one list. The last line of `a` and the first line of `b`
/// are each a list item by [`scan::list_item`] with the same mark (a bullet `-`, `*` or
/// `+`, or an ordered delimiter `.` or `)`) and the same content column, so in the note
/// they are two items of one list at one level. A quote marker, four spaces of indent, a
/// different mark, a deeper or shallower item, or a part that ends or begins in anything
/// but an item (a paragraph, a heading, a fence) keeps the blank line. The mark being
/// equal is the whole kind check by the owner's decision: an ordered join is not compared
/// by its numbers, and CommonMark reads the note's numbering as it reads any list.
///
/// Second, no line of either part is blank, so far as each part shows it, its run of items
/// was uninterrupted in the source. A blank line inside a part means the list it came from
/// was loose, or the part holds more than one block; the note keeps the blank. The parts
/// are the whole extent this rule sees: what the source held above, between or after them
/// is not read, so this can only refuse a join, never invent one.
///
/// Third, the source line directly before `b`'s first line is not blank. When the parts
/// are adjacent that line is `a`'s last item, so the first rule already covers it. A blank
/// directly before the joined item was a blank between two items of the source's list,
/// and a blank between items is what makes a list loose: the note keeps it.
///
/// Deliberately conservative: the whole source list is never reconstructed. Two items the
/// source held in two lists of the same kind and indent (each tight) do join, which is the
/// owner's case of a wiki dump filed by topic; everything a rule cannot see refuses.
fn joins_tight(source: &super::Snapshot, a: &Part, b: &Part) -> bool {
    let Some(last) = a.range.end.checked_sub(1) else {
        return false;
    };
    let first = b.range.start;
    let (Some(left), Some(right)) = (
        source.line(last).and_then(scan::list_item),
        source.line(first).and_then(scan::list_item),
    ) else {
        return false;
    };
    if left.mark != right.mark || left.column != right.column {
        return false;
    }
    let unbroken = |part: &Part| part.range.clone().all(|i| !source.is_blank(i));
    unbroken(a)
        && unbroken(b)
        && first
            .checked_sub(1)
            .is_some_and(|before| !source.is_blank(before))
}

impl Plan {
    /// The live new-note rows with stable row numbers ([`super::parse_new`] only). A rename can
    /// merge or retire a row; other row numbers do not change.
    pub fn new_notes(&self) -> impl Iterator<Item = (usize, &NewNote)> {
        self.new
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| Some((i, row.as_ref()?)))
    }

    /// The distinct titles past [`MAX_NEW_NOTES`], whose parts stay in the source.
    pub fn over_new_notes(&self) -> usize {
        self.new.over_count
    }

    /// Sets just the new note's tick; its parts' ticks are not changed, so ticking it again
    /// brings them back. Returns false for an unknown or retired row, and when ticking a taken
    /// one.
    pub fn set_new_note_ticked(&mut self, row: usize, ticked: bool) -> bool {
        let Some(Some(note)) = self.new.rows.get_mut(row) else {
            return false;
        };
        if ticked && note.taken {
            return false;
        }
        note.ticked = ticked;
        true
    }

    /// Unticks every new note ("Untick the new notes"); their parts stay in the source.
    pub fn untick_new_notes(&mut self) {
        for note in self.new.rows.iter_mut().flatten() {
            note.ticked = false;
        }
    }

    /// Renames a new note with the checks of a proposal (1 to 5 of [`super::parse_new`]). Bad
    /// words, or a file name the folder has, leave the row as it was. Words that name a sent
    /// note send the parts to its end and retire the row; words other rows have (by their key or
    /// their file name) merge them all into the earliest of them, which keeps its spelling and
    /// tick, so no two live rows ever share a file name. A taken row that is renamed to
    /// a free name is ticked. The parts keep their own ticks throughout.
    pub fn rename_new_note(&mut self, row: usize, words: &str) -> Result<Renamed, TitleFault> {
        let Some(Some(old)) = self.new.rows.get(row) else {
            return Err(TitleFault::UnknownRow);
        };
        let words = heading::clean(words).map_err(TitleFault::of)?;
        let file = new_note_file_name(&words).ok_or(TitleFault::NoName)?;
        let key = heading::key(&words);
        if let Some(id) = self.new.sent_note(&key, &file) {
            let dest = self.notes.get(id).ok_or(TitleFault::UnknownRow)?;
            for part in self.parts.iter_mut().filter(|p| p.new_note == Some(row)) {
                part.new_note = None;
                part.note = Some(id);
                part.under = None;
                part.heading = None;
                part.new_checks.push(NewCheck::SentNote {
                    note: id,
                    proposed: words.clone(),
                });
                if contains_part(dest, &self.source, part.range.clone()) {
                    part.checks.push(Check::AlreadyThere);
                }
                update_open_blocks(part, dest, self.source_open);
            }
            if let Some(slot) = self.new.rows.get_mut(row) {
                *slot = None;
            }
            return Ok(Renamed::Note(id));
        }
        if self.new.is_taken(&file) {
            return Err(TitleFault::Taken);
        }
        let new = NewNote {
            ticked: old.ticked || old.taken,
            taken: false,
            words,
            file_name: file,
            key,
            named: old.named,
        };
        // Every other row the new words match, by key or by file name, found before anything
        // changes: one row can match by its key and another by its file name, and merging only
        // the first left two live rows with one file name (review of mdedit #51, finding 5).
        let others: Vec<usize> = self
            .new_notes()
            .filter(|&(i, n)| i != row && same_group(Some(n), &new.key, &new.file_name))
            .map(|(i, _)| i)
            .collect();
        // Rows were made in source order, and a merge always keeps the earliest.
        let kept = others.iter().copied().fold(row, usize::min);
        for retired in std::iter::once(row)
            .chain(others.iter().copied())
            .filter(|&i| i != kept)
        {
            for part in self
                .parts
                .iter_mut()
                .filter(|p| p.new_note == Some(retired))
            {
                part.new_note = Some(kept);
            }
            if let Some(slot) = self.new.rows.get_mut(retired) {
                *slot = None;
            }
        }
        if kept == row
            && let Some(slot) = self.new.rows.get_mut(row)
        {
            *slot = Some(new);
        }
        Ok(Renamed::Row(kept))
    }

    /// Composes and proves a new note's text (checks 7 and 8). `None` means it will not be made:
    /// it is unticked, taken, or has no ticked part. An unknown row or a failed proof is an
    /// error, never an edit.
    pub fn compose_new_note(&self, row: usize) -> Result<Option<NewNoteEdit>, ProofError> {
        let note = self.new.row(row).ok_or(ProofError::UnknownNote)?;
        let parts: Vec<usize> = self
            .parts
            .iter()
            .enumerate()
            .filter_map(|(i, p)| (p.ticked && p.new_note == Some(row)).then_some(i))
            .collect();
        if !note.ticked || note.taken || parts.is_empty() {
            return Ok(None);
        }
        let mut text = String::new();
        let title_added = self.walk_new_note(row, |piece| {
            text.push_str(&piece);
            Ok(())
        })?;
        self.prove_new_note(row, &note.file_name, &text)?;
        Ok(Some(NewNoteEdit {
            file_name: note.file_name.clone(),
            text,
            title_added,
            placed: PlacedParts {
                plan: Arc::clone(&self.receipt_id),
                note: row,
                parts,
                new: true,
            },
        }))
    }

    /// Checks a proposed new note against the current ticks and the source: the file name is
    /// the row's and is made again from its words; the title line, made again from the words,
    /// is the one in the text; and the rest is the source's lines of the ticked parts, in order,
    /// byte for byte, with only the app's line breaks between them. Refuses extra bytes.
    pub fn prove_new_note(
        &self,
        row: usize,
        file_name: &str,
        mut text: &str,
    ) -> Result<(), ProofError> {
        let note = self.new.row(row).ok_or(ProofError::UnknownNote)?;
        if note.file_name != file_name {
            return Err(ProofError::DifferentText);
        }
        self.walk_new_note(row, |piece| consume(&mut text, &piece))?;
        finish(text)
    }

    /// Visits the new note's text piece by piece; gives whether a title line was written.
    fn walk_new_note(
        &self,
        row: usize,
        mut visit: impl FnMut(Cow<'_, str>) -> Result<(), ProofError>,
    ) -> Result<bool, ProofError> {
        let note = self.new.row(row).ok_or(ProofError::UnknownNote)?;
        if !note.ticked
            || note.taken
            || heading::clean(&note.words).as_ref() != Ok(&note.words)
            || new_note_file_name(&note.words).as_deref() != Some(note.file_name.as_str())
        {
            return Err(ProofError::InvalidPlan);
        }
        let parts: Vec<&Part> = self
            .parts
            .iter()
            .filter(|p| p.ticked && p.new_note == Some(row))
            .collect();
        let total = self.source.total();
        let first = parts.first().ok_or(ProofError::InvalidPlan)?;
        if parts
            .iter()
            .any(|p| !p.can_tick() || p.note.is_some() || p.range.is_empty() || p.range.end > total)
        {
            return Err(ProofError::InvalidPlan);
        }
        let eol = eol(&self.source);
        let title = self.new.titles.binary_search(&first.range.start).is_err();
        if title {
            visit(Cow::Owned(note.line()))?;
            visit(Cow::Borrowed(eol))?;
            visit(Cow::Borrowed(eol))?;
        }
        for (j, part) in parts.iter().enumerate() {
            if j > 0 {
                visit(Cow::Borrowed(eol))?;
                // One blank line between parts, unless the two join as one tight list
                // (`joins_tight`), which takes only the line break just written.
                if !joins_tight(&self.source, parts[j - 1], part) {
                    visit(Cow::Borrowed(eol))?;
                }
            }
            for (k, line) in part.range.clone().enumerate() {
                if k > 0 {
                    visit(Cow::Borrowed(eol))?;
                }
                visit(Cow::Borrowed(
                    self.source.line(line).ok_or(ProofError::InvalidPlan)?,
                ))?;
            }
        }
        visit(Cow::Borrowed(eol))?;
        Ok(title)
    }
}
