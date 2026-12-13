//! Moving notes that exist (`docs/ai-library-plan.md` 5.12): a group's notes into its folder, the
//! notes to match the headings, and the library itself into another folder. One machine; the
//! three differ only in the rows a plan opens with.
//!
//! What this module never does, whatever the plan says:
//!
//! - **Copy and delete.** A file is renamed. Where the rename crosses a volume it is copied
//!   (created exclusively, flushed, read back and compared), and the source is removed only after
//!   the library lines that name it have been written.
//! - **Overwrite.** A name that is taken is refused before the first file moves, and again as it
//!   moves; there is no "2" to make it fit.
//! - **Leave a dangling link behind a refusal.** Every library file that lists a moved note is
//!   rewritten by the window's own gate ([`MoveGate`]), which refuses a file that is open with
//!   unsaved changes. All the rewrites of one run are one unit: if one is refused, the ones
//!   written are written back and every file is put back.
//! - **Forget.** The record is written first (`runs::Record`, kind `move`), so a move is listed
//!   in "AI runs…" and is undone by the same machine run the other way, under the rules of
//!   D-069 to D-072: the record says what happened, every path in it is confined, and a file is
//!   put back only while it is still the file the run moved.
//!
//! Everything that can be refused is refused by [`preflight`] before the first file moves.

use crate::library::{self, Parsed};
use crate::paths::{canonical_or_absolute, same_path};
use crate::runs::{
    self, DIGEST_MAX_BYTES, Failure, Json, Kind, Reach, Record, State, esc, has_extension,
    has_parent_dir, read_regular, sections_eq, shown, stored,
};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

#[path = "moves_links.rs"]
mod links;

#[path = "moves_unsigned.rs"]
mod unsigned;

/// "Copy them in" (D-209): files copied into a group's folder, with the pictures they show.
#[path = "moves_copy.rs"]
pub mod copy_in;

/// The longest a note's whole path may be after it moves (the plan's 240).
pub const PATH_MAX_CHARS: usize = 240;

/// The most records of earlier runs a library move carries along.
pub const RECORDS_MAX: usize = 400;

/// The most entries of the old library folder looked at to say how many files stay behind.
const WALK_MAX: usize = 20_000;

/// The most library files looked at: the number the undo's listing reads.
const LIBRARY_FILES_MAX: usize = 4096;

// ---- what a plan is made of --------------------------------------------------------------------

/// Where a plan started from: the three moves of 5.12.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// A group's notes that are not in its folder.
    Group,
    /// A group whose notes are in its folder, in folders that disagree with their headings.
    Headings,
    /// The library folder changed, and the library goes with it.
    Library,
}

impl Start {
    pub fn as_str(self) -> &'static str {
        match self {
            Start::Group => "group",
            Start::Headings => "headings",
            Start::Library => "library",
        }
    }

    fn parse(text: &str) -> Option<Start> {
        match text {
            "group" => Some(Start::Group),
            "headings" => Some(Start::Headings),
            "library" => Some(Start::Library),
            _ => None,
        }
    }
}

/// What a moved file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// A note a library file lists.
    Note,
    /// A library file: a `.md` directly in the library folder.
    Library,
    /// A record of an earlier run, or its journal.
    Record,
    /// A file only a moved note links to, which goes with it (D-091). Never a `.md`.
    Carried,
}

impl FileKind {
    pub fn as_str(self) -> &'static str {
        match self {
            FileKind::Note => "note",
            FileKind::Library => "library",
            FileKind::Record => "record",
            FileKind::Carried => "carried",
        }
    }

    fn parse(text: &str) -> Option<FileKind> {
        match text {
            "note" => Some(FileKind::Note),
            "library" => Some(FileKind::Library),
            "record" => Some(FileKind::Record),
            "carried" => Some(FileKind::Carried),
            _ => None,
        }
    }

    /// Whether a file of this kind may have the extension of `path`.
    fn fits(self, path: &Path) -> bool {
        match self {
            FileKind::Note | FileKind::Library => has_extension(path, &["md"]),
            FileKind::Record => has_extension(path, &["json", "done"]),
            FileKind::Carried => !has_extension(path, &["md", "markdown"]),
        }
    }
}

/// Why a row can or cannot be ticked, and what it says in place of its size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Ready,
    /// A note outside the library's own area: the row says where it lives. Not blocked, but it
    /// comes unticked, because the move would take a file the owner keeps elsewhere.
    Outside(String),
    /// "There is already a file called this."
    Taken,
    Missing,
    NotAFile,
    TooLarge,
    /// The library lists the note this many times, not once: a move could not keep every link.
    Listed(usize),
    TooLong(usize),
    /// A file is where one of its folders would go.
    InTheWay(String),
    /// A file the note carries would go where a file of that name already is: its name.
    CarriedTaken(String),
    /// The group lists another group's library file as a note: moving it would take that group,
    /// and every note it lists, out of the library (audit 4, A F6).
    LibraryFile,
}

impl Verdict {
    /// A blocked row is never ticked and never moved.
    pub fn blocked(&self) -> bool {
        !matches!(self, Verdict::Ready | Verdict::Outside(_))
    }

    /// What the row says about itself; empty for a row with nothing to say.
    pub fn text(&self) -> String {
        match self {
            Verdict::Ready => String::new(),
            Verdict::Outside(dir) => format!(
                "lives in {dir}, outside the library: moving it takes a file you keep elsewhere"
            ),
            Verdict::Taken => "there is already a file called this".to_string(),
            Verdict::Missing => "the file is not there".to_string(),
            Verdict::NotAFile => "not a plain file: it is a link or a folder".to_string(),
            Verdict::TooLarge => "too large to be checked after a copy".to_string(),
            Verdict::Listed(n) => {
                format!("the library lists it {n} times, so a move could not keep every link")
            }
            Verdict::TooLong(n) => format!("the new path would be {n} characters long"),
            Verdict::InTheWay(name) => format!("{name} is a file where its folder would go"),
            Verdict::LibraryFile => "it is a library file of its own, so moving it would take \
                                     its group out of the library"
                .to_string(),
            Verdict::CarriedTaken(name) => format!(
                "there is already a file called {name} where its {} would go",
                if links::is_picture(Path::new(name)) {
                    "picture"
                } else {
                    "file"
                }
            ),
        }
    }
}

/// A file only one moved note links to: it goes with the note, to the same place beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Carried {
    pub from: PathBuf,
    pub to: PathBuf,
    pub len: u64,
    pub sha256: String,
}

/// What a note's links do in a move (D-091): the files that go with it, and how many of its
/// links to files that stay are rewritten.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Carry {
    pub files: Vec<Carried>,
    /// Links to files that stay (other notes or files use them too, or they are outside the
    /// note's folder) whose text changes so they still lead there.
    pub rewrites: usize,
}

impl Carry {
    /// What the note takes with it: "and 2 pictures", "and 1 picture and 1 file"; empty for
    /// nothing.
    pub fn carried_text(&self) -> String {
        let pictures = self
            .files
            .iter()
            .filter(|c| links::is_picture(&c.to))
            .count();
        let others = self.files.len() - pictures;
        let count = |n: usize, one: &str, many: &str| {
            if n == 1 {
                format!("1 {one}")
            } else {
                format!("{n} {many}")
            }
        };
        match (pictures, others) {
            (0, 0) => String::new(),
            (p, 0) => format!("and {}", count(p, "picture", "pictures")),
            (0, o) => format!("and {}", count(o, "file", "files")),
            (p, o) => format!(
                "and {} and {}",
                count(p, "picture", "pictures"),
                count(o, "other file", "other files")
            ),
        }
    }

    /// What it rewrites: "1 link rewritten"; empty for none.
    pub fn rewrites_text(&self) -> String {
        match self.rewrites {
            0 => String::new(),
            1 => "1 link rewritten".to_string(),
            n => format!("{n} links rewritten"),
        }
    }
}

/// One file the plan would move.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub kind: FileKind,
    pub from: PathBuf,
    pub to: PathBuf,
    /// What the library calls it.
    pub title: String,
    pub sections: Vec<String>,
    /// Why it moves.
    pub why: String,
    pub verdict: Verdict,
    pub ticked: bool,
    pub len: u64,
    pub sha256: String,
    pub outside: bool,
    /// What the note's links do when it moves, once [`carry`] has looked (D-091). `None`: its
    /// links are not looked at, as before D-091.
    pub carry: Option<Carry>,
}

/// The group a plan is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupRef {
    pub name: String,
    pub file: PathBuf,
    pub home: PathBuf,
}

/// The rows a move opens with, and what is known about them.
#[derive(Clone, Debug)]
pub struct Plan {
    pub start: Start,
    /// The library folder the plan writes into and records in: the current one.
    pub library: PathBuf,
    /// The folder the library moves from, for [`Start::Library`].
    pub from_library: Option<PathBuf>,
    pub group: Option<GroupRef>,
    pub label: String,
    pub rows: Vec<Row>,
    /// The whole plan cannot be written, and why.
    pub blocked: Option<String>,
    /// Notes the library lists that are not on disk: not rows, and left as they are.
    pub missing: usize,
    /// Files in the old library folder that are not rows and stay there (a library move).
    pub others: usize,
    pub others_capped: bool,
    /// Library files beyond the reader's limit, which a library move leaves.
    pub omitted: usize,
}

impl Plan {
    fn empty(start: Start, library: &Path, label: String) -> Plan {
        Plan {
            start,
            library: library.to_path_buf(),
            from_library: None,
            group: None,
            label,
            rows: Vec::new(),
            blocked: None,
            missing: 0,
            others: 0,
            others_capped: false,
            omitted: 0,
        }
    }

    fn block(mut self, why: impl Into<String>) -> Plan {
        self.blocked = Some(why.into());
        self
    }

    /// How many rows are ticked.
    pub fn ticked(&self) -> usize {
        self.rows.iter().filter(|r| r.ticked).count()
    }

    /// Ticks or unticks a row. A blocked row stays unticked.
    pub fn set_ticked(&mut self, i: usize, on: bool) {
        if let Some(r) = self.rows.get_mut(i) {
            r.ticked = on && !r.verdict.blocked();
        }
    }

    pub fn tick_all(&mut self) {
        for r in &mut self.rows {
            r.ticked = !r.verdict.blocked() && !matches!(r.verdict, Verdict::Outside(_));
        }
    }

    pub fn untick_all(&mut self) {
        for r in &mut self.rows {
            r.ticked = false;
        }
    }

    /// The ticked rows, as a write takes them.
    pub fn request(&self) -> Request {
        Request {
            start: self.start,
            library: self.library.clone(),
            from_library: self.from_library.clone(),
            group: self.group.clone(),
            label: self.label.clone(),
            rows: self
                .rows
                .iter()
                .filter(|r| r.ticked && !r.verdict.blocked())
                .cloned()
                .collect(),
        }
    }
}

/// What a write is asked to do: the ticked rows.
#[derive(Clone, Debug)]
pub struct Request {
    pub start: Start,
    pub library: PathBuf,
    pub from_library: Option<PathBuf>,
    pub group: Option<GroupRef>,
    pub label: String,
    pub rows: Vec<Row>,
}

// ---- reading the disk for a plan ---------------------------------------------------------------

fn canon(path: &Path) -> PathBuf {
    canonical_or_absolute(path)
}

/// `path` as a library file at `base` writes it: relative when it is inside `base`, as it is
/// otherwise (`library_pane::link_path`'s rule, for a path that may not exist yet).
fn written(base: &Path, path: &Path) -> PathBuf {
    let (b, p) = (canon(base), canon(path));
    p.strip_prefix(&b)
        .ok()
        .filter(|relative| !relative.as_os_str().is_empty())
        .unwrap_or(path)
        .to_path_buf()
}

/// What lies below `base` on the way to `path`: `path` with `base`'s components taken off.
fn below(base: &Path, path: &Path) -> Option<PathBuf> {
    let (b, p) = (canon(base), canon(path));
    p.strip_prefix(&b)
        .ok()
        .filter(|relative| !relative.as_os_str().is_empty())
        .map(Path::to_path_buf)
}

fn chars(path: &Path) -> usize {
    path.to_string_lossy().chars().count()
}

/// `.md` files directly in `dir`, as the reader takes them: regular files, by name.
fn library_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| has_extension(p, &["md"]) && p.is_file())
        .collect();
    files.sort();
    files.truncate(LIBRARY_FILES_MAX);
    files
}

fn is_plain_file(path: &Path) -> Option<Result<u64, Verdict>> {
    match std::fs::symlink_metadata(path) {
        Err(_) => Some(Err(Verdict::Missing)),
        Ok(m) if m.file_type().is_symlink() || !m.is_file() => Some(Err(Verdict::NotAFile)),
        Ok(m) if m.len() > DIGEST_MAX_BYTES => Some(Err(Verdict::TooLarge)),
        Ok(m) => Some(Ok(m.len())),
    }
}

/// The first existing ancestor of `dir` that is not a folder: a file where a folder should go.
fn in_the_way(dir: &Path) -> Option<String> {
    for a in dir.ancestors() {
        match std::fs::symlink_metadata(a) {
            Ok(m) if m.is_dir() => return None,
            Ok(_) => {
                return Some(
                    a.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| a.display().to_string()),
                );
            }
            Err(_) => {}
        }
    }
    None
}

fn journal_paths<'a>(
    library: &Path,
    paths: impl IntoIterator<Item = &'a Path>,
) -> Result<(), String> {
    for path in paths {
        if !path.as_os_str().is_empty()
            && (path.to_str().is_none()
                || path
                    .components()
                    .ne(runs::resolved(&stored(path, library), library).components()))
        {
            return Err(format!(
                "{} cannot be stored exactly in a move journal.",
                shown(path)
            ));
        }
    }
    Ok(())
}

/// A row for `from` going to `to`, with everything the disk can say about it. Checks a row can
/// fail, in the order a person would want them said.
#[allow(clippy::too_many_arguments)]
fn make_row(
    kind: FileKind,
    from: &Path,
    to: &Path,
    title: &str,
    sections: &[String],
    why: String,
    taken: &[PathBuf],
    listed: Option<usize>,
) -> Row {
    let mut row = Row {
        kind,
        from: from.to_path_buf(),
        to: to.to_path_buf(),
        title: title.to_string(),
        sections: sections.to_vec(),
        why,
        verdict: Verdict::Ready,
        ticked: false,
        len: 0,
        sha256: String::new(),
        outside: false,
        carry: None,
    };
    row.verdict = match is_plain_file(from) {
        Some(Err(v)) => v,
        Some(Ok(len)) => {
            row.len = len;
            if let Some(n) = listed.filter(|&n| n != 1) {
                Verdict::Listed(n)
            } else if std::fs::symlink_metadata(to).is_ok()
                || taken.iter().any(|t| same_path(t, to))
            {
                Verdict::Taken
            } else if chars(to) > PATH_MAX_CHARS {
                Verdict::TooLong(chars(to))
            } else if let Some(name) = to.parent().and_then(in_the_way) {
                Verdict::InTheWay(name)
            } else {
                Verdict::Ready
            }
        }
        None => Verdict::Missing,
    };
    if !row.verdict.blocked() {
        match runs::digest_of(from) {
            Some(d) => row.sha256 = d,
            None => row.verdict = Verdict::Missing,
        }
    }
    row
}

/// The plan for one group: the notes it lists that are not where its folder and its headings put
/// them (`library::note_folder(home, sections)`). Nothing is written.
pub fn plan_group(library_dir: &Path, group: &library::Group) -> Plan {
    let label = format!("the notes of {}", group.name);
    let mut plan = Plan::empty(Start::Headings, library_dir, label);
    if !library_dir.is_absolute() {
        return plan.block("There is no library folder to move the notes within.");
    }
    let Some(home) = group.home.clone().filter(|h| !h.as_os_str().is_empty()) else {
        return plan.block(format!(
            "{} has no folder for its notes to go to. Set the group's folder first.",
            group.name
        ));
    };
    plan.group = Some(GroupRef {
        name: group.name.clone(),
        file: group.file.clone(),
        home: home.clone(),
    });
    if has_parent_dir(&home) || !home.is_absolute() {
        return plan.block(format!(
            "{} is not a folder this can move into.",
            home.display()
        ));
    }
    let (home_c, lib_c) = (canon(&home), canon(library_dir));
    if lib_c.starts_with(&home_c) {
        return plan.block(format!(
            "{} is the library folder or holds it, so the notes would be library files. \
             Choose another folder for the group.",
            home.display()
        ));
    }
    let listed = runs::list_library_with_size_policy(library_dir, true);
    if !listed.complete {
        return plan.block(
            "The library could not be read in full, so there is no telling which lines list \
             which notes.",
        );
    }
    let mut taken: Vec<PathBuf> = Vec::new();
    let mut outside_home = false;
    for entry in &group.entries {
        let Some(name) = entry.path.file_name() else {
            continue;
        };
        let target = library::note_folder(&home, &entry.sections);
        if entry
            .path
            .parent()
            .is_some_and(|d| canon(d) == canon(&target))
        {
            continue;
        }
        if entry.missing || !entry.path.exists() {
            plan.missing += 1;
            continue;
        }
        let to = target.join(name);
        let source = canon(&entry.path);
        let in_home = source.starts_with(&home_c);
        outside_home |= !in_home;
        let why = if !in_home {
            "not in the group's folder".to_string()
        } else if entry.sections.is_empty() {
            "it has no section, so it belongs in the group's own folder".to_string()
        } else {
            format!("its section is {}", entry.sections.join(" \u{203A} "))
        };
        let n = runs::named_in(&listed, &entry.path).len();
        let mut row = make_row(
            FileKind::Note,
            &entry.path,
            &to,
            &entry.title,
            &entry.sections,
            why,
            &taken,
            Some(n),
        );
        taken.push(to);
        if !row.verdict.blocked() && is_group_file(library_dir, &entry.path) {
            row.verdict = Verdict::LibraryFile;
        }
        if !row.verdict.blocked() && !move_parent_inside(&source, &lib_c, Some(&home_c)) {
            let dir = entry
                .path
                .parent()
                .map(|d| d.display().to_string())
                .unwrap_or_default();
            row.verdict = Verdict::Outside(dir);
            row.outside = true;
        }
        row.ticked = !row.verdict.blocked() && !row.outside;
        plan.rows.push(row);
    }
    plan.start = if outside_home {
        Start::Group
    } else {
        Start::Headings
    };
    plan.label = match plan.start {
        Start::Headings => format!("the notes of {} to match the headings", group.name),
        _ => format!("the notes of {} into their folder", group.name),
    };
    plan
}

/// Whether `path` is a `.md` directly in the library folder that the library reads as a group
/// of its own: one that lists notes or names a folder with `home:`. A flat note there, with
/// neither, is not.
fn is_group_file(library_dir: &Path, path: &Path) -> bool {
    let in_library = path
        .parent()
        .is_some_and(|d| canon(d) == canon(library_dir));
    in_library && has_group_content(library_dir, path)
}

fn has_group_content(library_dir: &Path, path: &Path) -> bool {
    if !runs::has_extension(path, &["md"]) {
        return false;
    }
    let Some(bytes) = runs::read_regular(path, library::MAX_FILE_BYTES as u64, true) else {
        return false;
    };
    let read = library::parse(&crate::files::decode(&bytes).0, library_dir);
    !read.entries.is_empty() || read.home.is_some()
}

/// The plan for the library itself: its library files, the notes they list that are inside the
/// old folder, and the records of earlier runs, from `old` into `new` (the current library
/// folder). Nothing outside `old` is a row.
pub fn plan_library(old: &Path, new: &Path) -> Plan {
    let label = format!("the library from {}", old.display());
    let mut plan = Plan::empty(Start::Library, new, label);
    plan.from_library = Some(old.to_path_buf());
    if !old.is_absolute() || !new.is_absolute() {
        return plan.block("The library folders are not known.");
    }
    if !old.is_dir() {
        return plan.block(format!(
            "{} is not a folder, so there is nothing to move.",
            old.display()
        ));
    }
    let (oc, nc) = (canon(old), canon(new));
    if oc == nc {
        return plan.block("The library is in that folder already.");
    }
    if nc.starts_with(&oc) || oc.starts_with(&nc) {
        return plan.block(
            "One of the two folders is inside the other, so the notes could not be told \
             from the ones that are there.",
        );
    }
    let listed = runs::list_library_with_size_policy(old, true);
    if !listed.complete {
        return plan.block(
            "The old library could not be read in full, so there is no telling which lines \
             list which notes.",
        );
    }
    let mut taken: Vec<PathBuf> = Vec::new();
    // The library files.
    let mut files = library_files(old);
    if files.len() > library::MAX_FILES {
        plan.omitted = files.len() - library::MAX_FILES;
        files.truncate(library::MAX_FILES);
    }
    for file in &files {
        let Some(name) = file.file_name() else {
            continue;
        };
        let to = new.join(name);
        let stem = file
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut row = make_row(
            FileKind::Library,
            file,
            &to,
            &stem,
            &[],
            "a library file".to_string(),
            &taken,
            None,
        );
        // A note that lives directly in the library folder is a library file as far as the
        // reader goes, and is listed by another: its links are the lines that are rewritten.
        let n = runs::named_in(&listed, file).len();
        if n > 1 && !row.verdict.blocked() {
            row.verdict = Verdict::Listed(n);
        }
        taken.push(to);
        row.ticked = !row.verdict.blocked();
        plan.rows.push(row);
    }
    // The notes inside the old folder that those files list.
    let lib = library::read(old);
    let mut seen: Vec<PathBuf> = files.clone();
    for group in &lib.groups {
        for entry in &group.entries {
            let Some(rel) = below(old, &entry.path) else {
                continue;
            };
            if seen.iter().any(|s| same_path(s, &entry.path)) || rel.starts_with(runs::RUNS_DIR) {
                continue;
            }
            seen.push(entry.path.clone());
            if !entry.path.exists() {
                plan.missing += 1;
                continue;
            }
            let to = new.join(&rel);
            let n = runs::named_in(&listed, &entry.path).len();
            let sections = entry.sections.clone();
            let mut row = make_row(
                FileKind::Note,
                &entry.path,
                &to,
                &entry.title,
                &sections,
                if sections.is_empty() {
                    "it is in the library's folder".to_string()
                } else {
                    format!("its section is {}", sections.join(" \u{203A} "))
                },
                &taken,
                Some(n),
            );
            taken.push(to);
            row.ticked = !row.verdict.blocked();
            plan.rows.push(row);
        }
    }
    // The records of earlier runs, so "AI runs…" keeps its history in the new folder.
    let runs_dir = old.join(runs::RUNS_DIR);
    let mut records: Vec<PathBuf> = std::fs::read_dir(&runs_dir)
        .map(|d| {
            d.flatten()
                .map(|e| e.path())
                .filter(|p| has_extension(p, &["json", "done"]) && p.is_file())
                .collect()
        })
        .unwrap_or_default();
    // Their names start with the time, so the newest are the last: those are the ones kept.
    records.sort();
    let mut past = records.len().saturating_sub(RECORDS_MAX);
    if past > 0
        && records.get(past).is_some_and(|path| {
            same_path(
                &path.with_extension("json"),
                &records[past - 1].with_extension("json"),
            )
        })
    {
        past += 1;
    }
    records.drain(..past);
    for file in &records {
        let Some(name) = file.file_name() else {
            continue;
        };
        let to = new.join(runs::RUNS_DIR).join(name);
        let mut row = make_row(
            FileKind::Record,
            file,
            &to,
            &name.to_string_lossy(),
            &[],
            "the record of an earlier run".to_string(),
            &taken,
            None,
        );
        taken.push(to);
        row.ticked = !row.verdict.blocked();
        plan.rows.push(row);
    }
    // What stays behind, so the footer can say so.
    let (mut count, mut stack, mut visited) = (0usize, vec![old.to_path_buf()], 0usize);
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            visited += 1;
            if visited > WALK_MAX {
                plan.others_capped = true;
                stack.clear();
                break;
            }
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() {
                stack.push(e.path());
            } else if t.is_file() {
                count += 1;
            }
        }
    }
    plan.others = count.saturating_sub(plan.rows.len());
    plan
}

/// The `.md` files directly in `dir`, up to `max`.
fn md_files_in(dir: &Path, max: usize) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .take(WALK_MAX)
        .map(|e| e.path())
        .filter(|p| has_extension(p, &["md", "markdown"]) && p.is_file())
        .take(max)
        .collect()
}

/// Looks at each note row's links (D-091): a file that only this note links to, inside the
/// note's folder, goes with it to the same place beside it; a file other notes or files also
/// link to stays, and the note's link to it is rewritten when it moves. Who else links is read
/// from every library file, every note the library lists, and every `.md` in the folders the
/// notes and their files are in. A file that would land on a name that is taken makes its row
/// say so, unticked. A row is opted in by this: a plan it has not seen moves as before D-091.
pub fn carry(plan: &mut Plan) {
    if plan.blocked.is_some() {
        return;
    }
    // Each note that can move, its text and its links.
    let mut notes: Vec<(usize, String, Vec<links::Link>)> = Vec::new();
    let mut folders: Vec<PathBuf> = Vec::new();
    for (i, row) in plan.rows.iter().enumerate() {
        if row.kind != FileKind::Note || row.verdict.blocked() {
            continue;
        }
        let Some(base) = row.from.parent() else {
            continue;
        };
        // A note that is not UTF-8 is not rewritten: its links stay as they are.
        let Some(text) = links::note_text(&row.from) else {
            continue;
        };
        let found = links::links(&text, base);
        folders.push(base.to_path_buf());
        folders.extend(
            found
                .iter()
                .filter_map(|l| l.target.parent().map(Path::to_path_buf)),
        );
        notes.push((i, text, found));
    }
    // Who else links to what.
    let mut users: Vec<PathBuf> = library_files(&plan.library);
    let mut libraries = vec![plan.library.clone()];
    if let Some(from) = &plan.from_library {
        users.extend(library_files(from));
        libraries.push(from.clone());
    }
    for dir in &libraries {
        for group in library::read(dir).groups {
            users.extend(group.entries.into_iter().map(|e| e.path));
        }
    }
    folders.sort();
    folders.dedup_by(|a, b| same_path(a, b));
    for dir in &folders {
        users.extend(md_files_in(dir, links::USERS_MAX));
    }
    let index = links::Users::read(&users);
    let runs_dir = canon(&plan.library.join(runs::RUNS_DIR));
    // Every name the plan already takes, so two files never go to one.
    let mut taken: Vec<PathBuf> = plan.rows.iter().map(|r| r.to.clone()).collect();
    let place_of_rows: Vec<(PathBuf, PathBuf)> = plan
        .rows
        .iter()
        .filter(|r| !r.verdict.blocked())
        .map(|r| (r.from.clone(), r.to.clone()))
        .collect();
    for (i, text, found) in notes {
        let (from, to) = (plan.rows[i].from.clone(), plan.rows[i].to.clone());
        let (Some(from_dir), Some(to_dir)) = (from.parent(), to.parent()) else {
            continue;
        };
        let mut carry = Carry::default();
        let mut verdict: Option<Verdict> = None;
        for link in &found {
            let t = &link.target;
            if carry.files.iter().any(|c| same_path(&c.from, t)) {
                continue;
            }
            let plain = std::fs::symlink_metadata(t).is_ok_and(|m| {
                m.is_file() && !m.file_type().is_symlink() && m.len() <= DIGEST_MAX_BYTES
            });
            let Some(rel) = below(from_dir, t) else {
                continue;
            };
            let sole = index.complete
                && plain
                && FileKind::Carried.fits(t)
                && !canon(t).starts_with(&runs_dir)
                && !index.others(t, &from);
            if !sole {
                continue;
            }
            let Some(sha256) = runs::digest_of(t) else {
                continue;
            };
            let dest = to_dir.join(&rel);
            if verdict.is_none() {
                let name = shown(t);
                if std::fs::symlink_metadata(&dest).is_ok()
                    || taken.iter().any(|p| same_path(p, &dest))
                {
                    verdict = Some(Verdict::CarriedTaken(name));
                } else if chars(&dest) > PATH_MAX_CHARS {
                    verdict = Some(Verdict::TooLong(chars(&dest)));
                } else if let Some(blocker) = dest.parent().and_then(in_the_way) {
                    verdict = Some(Verdict::InTheWay(blocker));
                }
            }
            taken.push(dest.clone());
            carry.files.push(Carried {
                from: t.clone(),
                to: dest,
                len: std::fs::symlink_metadata(t).map_or(0, |m| m.len()),
                sha256,
            });
        }
        // How many of its links change: those to what stays, and to notes that move too.
        let place = |p: &Path| -> PathBuf {
            if let Some(c) = carry.files.iter().find(|c| same_path(&c.from, p)) {
                return c.to.clone();
            }
            match place_of_rows.iter().find(|(f, _)| same_path(f, p)) {
                Some((_, t)) => t.clone(),
                None => p.to_path_buf(),
            }
        };
        carry.rewrites = links::rewrite(&text, from_dir, to_dir, &place).1;
        let row = &mut plan.rows[i];
        if let Some(v) = verdict {
            row.verdict = v;
            row.ticked = false;
        }
        row.carry = Some(carry);
    }
}

// ---- the disk, as a trait so a test can make any step fail --------------------------------------

/// What the machine does to the disk. [`Disk`] is the real one; a test wraps it to make one step
/// fail and asserts what is left.
pub trait Files {
    /// Opts in to exclusive directory creation and verified cross-volume copies.
    /// Override all three proof-aware hooks alongside this method.
    fn provides_move_proofs(&self) -> bool {
        false
    }

    /// Renames `from` to `to`, never replacing a file at `to`. `ErrorKind::CrossesDevices` says
    /// the two are on different volumes.
    fn rename_new(&mut self, from: &Path, to: &Path) -> io::Result<()>;
    /// Creates `to` holding `bytes`, flushed, and refuses a name that is taken.
    fn create_new(&mut self, to: &Path, bytes: &[u8]) -> io::Result<()>;
    /// Offers the staged file's handle for an ownership checkpoint before publishing
    /// its name. Cross-volume moves require an adapter that supplies this proof.
    fn create_move_copy(
        &mut self,
        _to: &Path,
        _bytes: &[u8],
        _checkpoint: &mut dyn FnMut(&std::fs::File) -> io::Result<()>,
    ) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    /// A regular file, read whole, up to [`DIGEST_MAX_BYTES`].
    fn read(&mut self, path: &Path) -> io::Result<Vec<u8>>;
    fn remove_file(&mut self, path: &Path) -> io::Result<()>;
    /// Removes the file examined through the handle, if the ownership and survivor
    /// checks both pass. A refusal leaves the file under its original name.
    fn remove_move_copy(
        &mut self,
        _path: &Path,
        _accept: &dyn Fn(&std::fs::File, &[u8]) -> bool,
    ) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn create_dir_all(&mut self, path: &Path) -> io::Result<()>;
    /// Creates one directory exclusively. Move recovery uses the receipt-bearing
    /// hook to establish ownership.
    fn create_move_dir(&mut self, _path: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    /// Creates a directory and returns the identity of the directory this call published.
    /// Forward the receipt from the disk backend after any adapter-specific checks.
    fn create_move_dir_with_receipt(&mut self, _path: &Path) -> io::Result<MoveDirectoryReceipt> {
        Err(io::ErrorKind::Unsupported.into())
    }
    /// Removes a folder only while it is empty.
    fn remove_dir(&mut self, path: &Path) -> io::Result<()>;
}

/// Evidence captured by the directory creator before publishing the final name.
pub struct MoveDirectoryReceipt(String);

/// The real disk. `rename` is the platform's rename that refuses an existing name: the window
/// passes the one that asks the system not to replace; [`Disk::portable`] looks first.
pub struct Disk {
    pub rename: fn(&Path, &Path) -> io::Result<()>,
}

impl Disk {
    /// A rename that looks before it moves. The pair is not atomic against another program
    /// creating the name in between, as `create_new`'s is not; the window uses the atomic one.
    pub fn portable() -> Disk {
        Disk {
            rename: |from, to| {
                if std::fs::symlink_metadata(to).is_ok() {
                    return Err(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        "the file already exists",
                    ));
                }
                std::fs::rename(from, to)
            },
        }
    }
}

impl Files for Disk {
    fn provides_move_proofs(&self) -> bool {
        true
    }

    fn rename_new(&mut self, from: &Path, to: &Path) -> io::Result<()> {
        (self.rename)(from, to)
    }

    fn create_new(&mut self, to: &Path, bytes: &[u8]) -> io::Result<()> {
        crate::files::create_new(to, bytes)
    }

    fn create_move_copy(
        &mut self,
        to: &Path,
        bytes: &[u8],
        checkpoint: &mut dyn FnMut(&std::fs::File) -> io::Result<()>,
    ) -> io::Result<()> {
        crate::files::create_new_checked(to, bytes, checkpoint)
    }

    fn read(&mut self, path: &Path) -> io::Result<Vec<u8>> {
        read_regular(path, DIGEST_MAX_BYTES, false)
            .ok_or_else(|| io::Error::other("it is not a plain file, or it is too large"))
    }

    fn remove_file(&mut self, path: &Path) -> io::Result<()> {
        std::fs::remove_file(path)
    }

    fn remove_move_copy(
        &mut self,
        path: &Path,
        accept: &dyn Fn(&std::fs::File, &[u8]) -> bool,
    ) -> io::Result<()> {
        runs::remove_move_file(path, accept)
    }

    fn create_dir_all(&mut self, path: &Path) -> io::Result<()> {
        std::fs::create_dir_all(path)
    }

    fn create_move_dir(&mut self, path: &Path) -> io::Result<()> {
        std::fs::create_dir(path)
    }

    fn create_move_dir_with_receipt(&mut self, path: &Path) -> io::Result<MoveDirectoryReceipt> {
        crate::files::create_move_directory(path).map(MoveDirectoryReceipt)
    }

    fn remove_dir(&mut self, path: &Path) -> io::Result<()> {
        std::fs::remove_dir(path)
    }
}

// ---- library lines: what changes in a library file when a note moves --------------------------

/// What a line is: a note's link, or the group's `home:` line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Note,
    Home,
    /// A line of a moved note whose links were rewritten (D-091): the file is the note.
    Link,
}

impl ChangeKind {
    fn as_str(self) -> &'static str {
        match self {
            ChangeKind::Note => "note",
            ChangeKind::Home => "home",
            ChangeKind::Link => "link",
        }
    }

    fn parse(text: &str) -> Option<ChangeKind> {
        match text {
            "note" => Some(ChangeKind::Note),
            "home" => Some(ChangeKind::Home),
            "link" => Some(ChangeKind::Link),
            _ => None,
        }
    }
}

/// One line of a library file, as it was and as it becomes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub kind: ChangeKind,
    /// The group sections for a listing edit, or the one-based line number for a
    /// note link edit in a move journal.
    pub sections: Vec<String>,
    pub before: String,
    pub after: String,
}

impl Edit {
    fn note_line(&self) -> Option<usize> {
        let [line] = self.sections.as_slice() else {
            return None;
        };
        line.parse().ok()
    }
}

/// A note as the file must list it once it is written: its title and sections as they were, and
/// the path the line must lead to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Want {
    pub title: String,
    pub sections: Vec<String>,
    pub path: PathBuf,
}

/// What a library file must read back as. A count is not enough: every note, in order, under its
/// section, leading to where the note is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Expected {
    pub entries: Vec<Want>,
    pub home: Option<PathBuf>,
    /// When set, the new text must be exactly this: a line put back to what it said.
    pub exact: Option<String>,
}

impl Expected {
    /// Converts a raw expectation to the decoded body used by `apply_edits_body`.
    /// Pass the byte order mark flag from the same read that supplied the raw text.
    pub fn for_body(&self, bom: bool) -> Self {
        let mut body = self.clone();
        if bom && let Some(raw) = &self.exact {
            body.exact = Some(library_body(raw).to_string());
        }
        body
    }
}

/// The text with every edit made: each edit replaces the first line that is exactly its `before`
/// (a note's line only under its own sections), keeping the file's line ending. `None` when a
/// line is not found, so a file that changed since the plan was made is refused, not guessed at.
pub fn with_edits(text: &str, edits: &[Edit], base: &Path) -> Option<String> {
    let body = library_body(text);
    let new = with_edits_body(body, edits, base, false)?;
    Some(if body.len() != text.len() {
        format!("\u{FEFF}{new}")
    } else {
        new
    })
}

fn library_body(text: &str) -> &str {
    text.strip_prefix('\u{FEFF}').unwrap_or(text)
}

fn with_edits_body(text: &str, edits: &[Edit], base: &Path, exact: bool) -> Option<String> {
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();
    let parsed = library::parse_checked(text, base).ok()?;
    let home = edits
        .iter()
        .any(|edit| edit.kind == ChangeKind::Home)
        .then(|| library::home_row(text))
        .flatten();
    let mut used = vec![false; lines.len()];
    for edit in edits {
        let mut matches = lines.iter().enumerate().filter(|(j, line)| {
            let body = line.trim_end_matches(['\r', '\n']);
            !used[*j]
                && if exact {
                    body == edit.before
                } else {
                    body.trim_end() == edit.before.trim_end()
                }
                && match edit.kind {
                    ChangeKind::Home => home == Some(*j),
                    ChangeKind::Link => true,
                    ChangeKind::Note => parsed
                        .entries
                        .iter()
                        .any(|e| e.line == j + 1 && sections_eq(&e.sections, &edit.sections)),
                }
        });
        let (at, _) = matches.next()?;
        if exact && matches.next().is_some() {
            return None;
        }
        let body_len = lines[at].trim_end_matches(['\r', '\n']).len();
        let eol = lines[at][body_len..].to_string();
        lines[at] = format!("{}{}", edit.after, eol);
        used[at] = true;
    }
    Some(lines.concat())
}

/// Whether `new` reads as `expect` says.
fn reads_as(new: &Parsed, expect: &Expected) -> bool {
    new.entries.len() == expect.entries.len()
        && new.entries.iter().zip(&expect.entries).all(|(e, w)| {
            e.title == w.title && e.sections == w.sections && same_path(&e.path, &w.path)
        })
        && match (&new.home, &expect.home) {
            (Some(a), Some(b)) => same_path(a, b),
            (None, None) => true,
            _ => false,
        }
}

/// The text with the edits made, checked against what it must read back as: what a gate
/// writes, so the window's and the tests' are one. `base` is the folder the file's paths resolve
/// against once it is where it will be.
pub fn apply_edits(
    text: &str,
    edits: &[Edit],
    expect: &Expected,
    base: &Path,
) -> Result<String, String> {
    let body = library_body(text);
    let new = apply_body(body, edits, base)?;
    let raw = if body.len() != text.len() {
        format!("\u{FEFF}{new}")
    } else {
        new.clone()
    };
    match &expect.exact {
        Some(exact) if raw != *exact => Err("the file would not read back as it was".into()),
        None if !reads_as(&library::parse_checked(&new, base)?, expect) => {
            Err("the file would not read back as its notes".into())
        }
        _ => Ok(raw),
    }
}

/// Applies move edits to a group body read with [`library::read_text_bounded`].
/// An exact expectation also holds a decoded body. The caller retains the byte order
/// mark flag and writes it with the returned body.
pub fn apply_edits_body(
    body: &str,
    edits: &[Edit],
    expect: &Expected,
    base: &Path,
) -> Result<String, String> {
    let new = apply_body(body, edits, base)?;
    match &expect.exact {
        Some(exact) => {
            if new != *exact {
                return Err("the file would not read back as it was".to_string());
            }
        }
        None => {
            if !reads_as(&library::parse_checked(&new, base)?, expect) {
                return Err("the file would not read back as its notes".to_string());
            }
        }
    }
    Ok(new)
}

fn apply_body(body: &str, edits: &[Edit], base: &Path) -> Result<String, String> {
    library::parse_checked(body, base)?;
    with_edits_body(body, edits, base, false).ok_or_else(|| {
        "a line it names is not in the file as it was when the plan was made".to_string()
    })
}

/// Where each moved file is going, for working out what a library file must say.
struct Mapping {
    /// The row, where the file was and where it goes: only the files that did move.
    pairs: Vec<(usize, PathBuf, PathBuf)>,
    /// The library folder the files leave and the one they go to, for a `home:` line.
    dirs: Option<(PathBuf, PathBuf)>,
    exact: bool,
}

impl Mapping {
    fn same(&self, a: &Path, b: &Path) -> bool {
        if self.exact {
            crate::paths::comparable(a) == crate::paths::comparable(b)
        } else {
            same_path(a, b)
        }
    }

    fn path(&self, p: &Path) -> (PathBuf, Option<usize>) {
        let found = if self.exact {
            let target = canon(p);
            self.pairs.iter().find(|(_, from, _)| from == &target)
        } else {
            self.pairs
                .iter()
                .find(|(_, from, _)| from == p)
                .or_else(|| self.pairs.iter().find(|(_, from, _)| same_path(from, p)))
        };
        match found {
            Some((i, _, to)) => (to.clone(), Some(*i)),
            None => (p.to_path_buf(), None),
        }
    }

    fn dir(&self, p: &Path) -> PathBuf {
        if let Some((from, to)) = &self.dirs
            && let Some(rel) = below(from, p)
        {
            return to.join(rel);
        }
        p.to_path_buf()
    }
}

/// What one library file needs.
struct Planned {
    edits: Vec<Edit>,
    /// The row each edit belongs to, in step with `edits`.
    edit_rows: Vec<Option<usize>>,
    expect: Expected,
    /// The rows whose notes this file lists: they stay moved while this file says so.
    rows: BTreeSet<usize>,
    /// The folder the file's paths resolve against once it is where it will be.
    base: PathBuf,
}

/// The lines a library file needs so that every note it lists, and its home, lead to where they
/// are once the files in `map` have moved. `text` is the file as it is; `base_before` is the
/// folder its paths resolve against now, `base_after` the one they will once it is where it will
/// be. `None` when it needs nothing.
fn plan_edits(
    text: &str,
    base_before: &Path,
    base_after: &Path,
    map: &Mapping,
    prefer: &[Edit],
    own: Option<usize>,
) -> Result<Option<Planned>, String> {
    let text = library_body(text);
    let before = library::parse_checked(text, base_before)?;
    let after = library::parse_checked(text, base_after)?;
    if before.entries.len() != after.entries.len() {
        return Err("the file reads differently where it is going".to_string());
    }
    let mut new_text = text.to_string();
    let mut rows = BTreeSet::new();
    let mut entries = Vec::new();
    let mut by_line: Vec<(usize, Option<usize>)> = Vec::new();
    let line_of = |t: &str, line: usize| {
        t.lines()
            .nth(line.saturating_sub(1))
            .unwrap_or("")
            .to_string()
    };
    for (b, a) in before.entries.iter().zip(&after.entries) {
        let (want, hit) = map.path(&b.path);
        if let Some(i) = hit {
            rows.insert(i);
        }
        by_line.push((b.line, hit));
        // A line this run wrote goes back to the words it had, when those lead where the note
        // is now, whether or not the words it has now would still lead there.
        let now = line_of(&new_text, b.line);
        let old_words = prefer
            .iter()
            .filter(|p| p.kind == ChangeKind::Note && sections_eq(&p.sections, &b.sections))
            .find(|p| p.after.trim_end() == now.trim_end())
            .and_then(|p| set_line(&new_text, b.line, &p.before))
            .filter(|t| {
                library::parse_checked(t, base_after).is_ok_and(|parsed| {
                    parsed
                        .entries
                        .iter()
                        .any(|e| e.line == b.line && map.same(&e.path, &want))
                })
            });
        if let Some(t) = old_words {
            new_text = t;
        } else if !map.same(&a.path, &want) {
            new_text = library::set_note_path(&new_text, b.line, &written(base_after, &want))
                .ok_or_else(|| {
                    format!(
                        "the line for \u{2018}{}\u{2019} could not be rewritten",
                        b.title
                    )
                })?;
        }
        entries.push(Want {
            title: b.title.clone(),
            sections: b.sections.clone(),
            path: want,
        });
    }
    let home = before.home.as_ref().map(|h| map.dir(h));
    if let (Some(want), Some(now)) = (&home, &after.home) {
        let old_words = library::home_row(text)
            .and_then(|j| {
                let l = text.lines().nth(j)?;
                let p = prefer
                    .iter()
                    .find(|p| p.kind == ChangeKind::Home && p.after.trim_end() == l.trim_end())?;
                set_line(&new_text, j + 1, &p.before)
            })
            .filter(|t| {
                library::parse_checked(t, base_after)
                    .is_ok_and(|parsed| parsed.home.is_some_and(|h| map.same(&h, want)))
            });
        if let Some(t) = old_words {
            new_text = t;
        } else if !map.same(now, want) {
            new_text = library::set_group_home(&new_text, &written(base_after, want))
                .ok_or_else(|| "the group's folder line could not be rewritten".to_string())?;
        }
    }
    if new_text == text {
        return Ok(None);
    }
    let old_lines: Vec<&str> = text.lines().collect();
    let new_lines: Vec<&str> = new_text.lines().collect();
    if old_lines.len() != new_lines.len() {
        return Err("the file would change in more than its lines".to_string());
    }
    let mut edits = Vec::new();
    let mut edit_rows = Vec::new();
    for (j, (o, n)) in old_lines.iter().zip(&new_lines).enumerate() {
        if o == n {
            continue;
        }
        match before.entries.iter().find(|e| e.line == j + 1) {
            Some(e) => {
                edits.push(Edit {
                    kind: ChangeKind::Note,
                    sections: e.sections.clone(),
                    before: (*o).to_string(),
                    after: (*n).to_string(),
                });
                edit_rows.push(
                    by_line
                        .iter()
                        .find(|(l, _)| *l == j + 1)
                        .and_then(|(_, r)| *r),
                );
            }
            None => {
                edits.push(Edit {
                    kind: ChangeKind::Home,
                    sections: Vec::new(),
                    before: (*o).to_string(),
                    after: (*n).to_string(),
                });
                edit_rows.push(own);
            }
        }
    }
    let expect = Expected {
        entries,
        home,
        exact: None,
    };
    // The dry run: what a gate will do, done here, so the refusal comes before any file moves.
    apply_edits_body(text, &edits, &expect, base_after)?;
    Ok(Some(Planned {
        edits,
        edit_rows,
        expect,
        rows,
        base: base_after.to_path_buf(),
    }))
}

/// The text with line `line` (1-based) made `new`, keeping its line ending.
fn set_line(text: &str, line: usize, new: &str) -> Option<String> {
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();
    let at = lines.get_mut(line.checked_sub(1)?)?;
    let body_len = at.trim_end_matches(['\r', '\n']).len();
    let eol = at[body_len..].to_string();
    *at = format!("{new}{eol}");
    Some(lines.concat())
}

/// What the caller's gate for a move does: the library writer every other command uses. `free`
/// says no to a file open with unsaved changes; `edit` rewrites one library file in one atomic
/// write with [`apply_edits`]. See [`GateLocking`] for who holds the locks during calls.
pub trait MoveGate {
    fn free(&mut self, file: &Path) -> Result<(), String>;
    fn edit(
        &mut self,
        file: &Path,
        base: &Path,
        edits: &[Edit],
        expect: &Expected,
    ) -> Result<(), String>;

    /// Rewrites a moved note whose links change (D-091), in one atomic write: the file must say
    /// `before` now. The default is [`rewrite_note`]; a window that keeps the file open in a tab
    /// adds its own refusal first.
    fn rewrite(&mut self, file: &Path, before: &str, after: &str) -> Result<(), String> {
        rewrite_note(file, before, after)
    }

    /// An editor that can delegate the actual write calls `publish` after its buffer
    /// checks. The toolkit can then checkpoint the staged file's identity before it
    /// becomes visible. The default calls the original edit method.
    fn edit_with_publication(
        &mut self,
        file: &Path,
        base: &Path,
        edits: &[Edit],
        expect: &Expected,
        _publish: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<(), String> {
        self.edit(file, base, edits, expect)
    }

    /// The whole-note counterpart of [`Self::edit_with_publication`].
    fn rewrite_with_publication(
        &mut self,
        file: &Path,
        before: &str,
        after: &str,
        publish: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<(), String> {
        crate::files::with_deferred_move_note(|| self.rewrite(file, before, after), publish)
    }
}

/// Whether `text`, a note in `base`, has a link that leads to `path`.
pub(crate) fn links_to(text: &str, base: &Path, path: &Path) -> bool {
    let names = library::tree::resolved_match(path);
    links::links(text, base).iter().any(|l| names(&l.target))
}

/// A note's text made `after` in one atomic write, only while it says `before`.
pub fn rewrite_note(file: &Path, before: &str, after: &str) -> Result<(), String> {
    let mut limit = links::TEXT_MAX;
    if before.len() as u64 > limit && crate::files::can_defer_move_note() {
        limit = (before.len() as u64).min(links::RECOVERY_TEXT_MAX);
    }
    match links::note_text_up_to(file, limit) {
        Some(now) if now == before && crate::files::defer_move_note(file, after) => Ok(()),
        Some(now) if now == before && now.len() as u64 <= links::TEXT_MAX => {
            crate::files::replace_checked(file, after.as_bytes(), |target| {
                if links::note_text(target).as_deref() == Some(before) {
                    Ok(())
                } else {
                    Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "the note changed before publication",
                    ))
                }
            })
            .map_err(|e| e.to_string())
        }
        Some(_) => Err(format!(
            "{} changed while its links were rewritten",
            shown(file)
        )),
        None => Err(format!("{} could not be read", shown(file))),
    }
}

// ---- the record --------------------------------------------------------------------------------

/// One file a move carried, as its record holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovedFile {
    pub kind: FileKind,
    pub from: PathBuf,
    pub to: PathBuf,
    /// This run moved it: set only after it was moved, so a run that stopped before holds files
    /// it never touched.
    pub done: bool,
    pub len: u64,
    /// The digest of what was moved, so undo moves it back only while it is the same file.
    pub sha256: String,
    /// The plan said it lived outside the library's own area, and the owner ticked it anyway.
    pub outside: bool,
    pub sections: Vec<String>,
    /// A note whose links the move keeps (D-091): its links are rewritten when it moves, and
    /// put back when it goes back.
    pub links: bool,
    /// A carried file: the index of the note it goes with, in [`Moved::files`].
    pub with: Option<usize>,
}

/// One line of a library file the run rewrote. Undo reads the file, so a line that is neither
/// `after` (to put back) nor `before` (already so) is the owner's, and is kept with its note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// The library file as it was after the run: where it is.
    pub file: PathBuf,
    pub edit: Edit,
    /// The file the line belongs to, as an index into [`Moved::files`].
    pub row: Option<usize>,
}

/// What a [`Kind::Move`] record holds besides the header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moved {
    pub start: Start,
    pub library_from: Option<PathBuf>,
    pub files: Vec<MovedFile>,
    pub changes: Vec<Change>,
    /// The folders the run removed because it left them empty, so undo can make them again, and
    /// nothing else.
    pub emptied: Vec<PathBuf>,
}

/// What a record says of itself in "AI runs…": `Move · the notes of Work · 5 files`.
pub fn headline(record: &Record) -> String {
    let n = record
        .moved
        .as_ref()
        .map_or(0, |m| m.files.iter().filter(|f| f.done).count());
    format!(
        "Move \u{00B7} {} \u{00B7} {}",
        record.instruction,
        if n == 1 {
            "1 file".to_string()
        } else {
            format!("{n} files")
        }
    )
}

fn stored_opt(path: &Path, library: &Path) -> String {
    if path.as_os_str().is_empty() {
        String::new()
    } else {
        stored(path, library)
    }
}

fn resolved_opt(text: &str, library: &Path) -> PathBuf {
    if text.is_empty() {
        PathBuf::new()
    } else {
        runs::resolved(text, library)
    }
}

fn strings_json(items: &[String]) -> String {
    let parts: Vec<String> = items.iter().map(|s| format!("\"{}\"", esc(s))).collect();
    format!("[{}]", parts.join(", "))
}

/// The JSON of a move's record. Paths inside the library folder are relative to it.
pub(crate) fn record_json(rec: &Record, library: &Path) -> String {
    let none = Moved {
        start: Start::Library,
        library_from: None,
        files: Vec::new(),
        changes: Vec::new(),
        emptied: Vec::new(),
    };
    let m = rec.moved.as_ref().unwrap_or(&none);
    let mut s = String::from("{\n");
    s.push_str(&format!("  \"version\": {},\n", rec.version));
    s.push_str("  \"kind\": \"move\",\n");
    s.push_str(&format!("  \"started\": \"{}\",\n", esc(&rec.started)));
    s.push_str(&format!("  \"state\": \"{}\",\n", esc(rec.state.as_str())));
    s.push_str(&format!(
        "  \"instruction\": \"{}\",\n",
        esc(&rec.instruction)
    ));
    s.push_str(&format!(
        "  \"group\": {{\"name\": \"{}\", \"file\": \"{}\", \"home\": \"{}\"}},\n",
        esc(&rec.group.name),
        esc(&stored_opt(&rec.group.file, library)),
        esc(&stored_opt(&rec.group.home, library))
    ));
    let folders: Vec<String> = rec
        .folders
        .iter()
        .map(|f| format!("\"{}\"", esc(&stored(f, library))))
        .collect();
    s.push_str(&format!("  \"folders\": [{}],\n", folders.join(", ")));
    s.push_str("  \"move\": {\n");
    s.push_str(&format!("    \"start\": \"{}\",\n", m.start.as_str()));
    match &m.library_from {
        Some(p) => s.push_str(&format!(
            "    \"library_from\": \"{}\",\n",
            esc(&stored(p, library))
        )),
        None => s.push_str("    \"library_from\": null,\n"),
    }
    s.push_str("    \"files\": [");
    for (i, f) in m.files.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        // `links` and `with` only when set, so a record of a move without them reads as before.
        let mut extra = String::new();
        if f.links {
            extra.push_str(", \"links\": true");
        }
        if let Some(w) = f.with {
            extra.push_str(&format!(", \"with\": {w}"));
        }
        s.push_str(&format!(
            "\n      {{\"kind\": \"{}\", \"from\": \"{}\", \"to\": \"{}\", \"done\": {}, \"len\": {}, \"sha256\": \"{}\", \"outside\": {}, \"sections\": {}{extra}}}",
            f.kind.as_str(),
            esc(&stored(&f.from, library)),
            esc(&stored(&f.to, library)),
            f.done,
            f.len,
            esc(&f.sha256),
            f.outside,
            strings_json(&f.sections)
        ));
    }
    s.push_str(if m.files.is_empty() {
        "],\n"
    } else {
        "\n    ],\n"
    });
    s.push_str("    \"changes\": [");
    for (i, c) in m.changes.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let row = c.row.map_or_else(|| "null".to_string(), |r| r.to_string());
        s.push_str(&format!(
            "\n      {{\"file\": \"{}\", \"kind\": \"{}\", \"sections\": {}, \"before\": \"{}\", \"after\": \"{}\", \"row\": {}}}",
            esc(&stored(&c.file, library)),
            c.edit.kind.as_str(),
            strings_json(&c.edit.sections),
            esc(&c.edit.before),
            esc(&c.edit.after),
            row
        ));
    }
    s.push_str(if m.changes.is_empty() {
        "],\n"
    } else {
        "\n    ],\n"
    });
    let emptied: Vec<String> = m
        .emptied
        .iter()
        .map(|f| format!("\"{}\"", esc(&stored(f, library))))
        .collect();
    s.push_str(&format!("    \"emptied\": [{}]", emptied.join(", ")));
    if !rec.originals.is_empty() {
        s.push_str(",\n    \"progress\": [");
        for (i, step) in rec.originals.iter().enumerate() {
            if i != 0 {
                s.push(',');
            }
            s.push_str(&format!(
                "\n      {{\"path\": \"{}\", \"step\": \"{}\", \"before\": \"{}\", \"after\": \"{}\"",
                esc(&stored(&step.path, library)), esc(&step.text), esc(&step.sha256), esc(&step.written)
            ));
            if step.len != 0 {
                s.push_str(&format!(", \"len\": {}", step.len));
            }
            s.push('}');
        }
        s.push_str("\n    ]");
    }
    s.push('\n');
    s.push_str("  }\n}\n");
    s
}

/// A move's record read back. Strict where a split's is lenient: an entry that does not parse
/// makes the whole file "not a record this version can read", because an index into the files
/// that shifted would tie a line to the wrong note.
pub(crate) fn record_from_json(
    json: &Json,
    library: &Path,
    head: (u32, String, u64, State, String),
) -> Option<Record> {
    let (version, started, started_secs, state, instruction) = head;
    let body = json.get("move")?;
    let start = Start::parse(body.get("start")?.str()?)?;
    let library_from = match body.get("library_from") {
        Some(j) => j.str().map(|s| runs::resolved(s, library)),
        None => None,
    };
    let strings = |j: &Json| -> Option<Vec<String>> {
        j.arr()?
            .iter()
            .map(|s| s.str().map(str::to_string))
            .collect()
    };
    let files: Vec<MovedFile> = body
        .get("files")?
        .arr()?
        .iter()
        .map(|f| {
            Some(MovedFile {
                kind: FileKind::parse(f.get("kind")?.str()?)?,
                from: runs::resolved(f.get("from")?.str()?, library),
                to: runs::resolved(f.get("to")?.str()?, library),
                done: f.get("done").and_then(Json::bool).unwrap_or(false),
                len: f.get("len").and_then(Json::uint).unwrap_or(0),
                sha256: f
                    .get("sha256")
                    .and_then(Json::str)
                    .unwrap_or_default()
                    .to_string(),
                outside: f.get("outside").and_then(Json::bool).unwrap_or(false),
                sections: f.get("sections").and_then(strings).unwrap_or_default(),
                links: f.get("links").and_then(Json::bool).unwrap_or(false),
                with: f.get("with").and_then(Json::usize),
            })
        })
        .collect::<Option<_>>()?;
    let changes: Vec<Change> = body
        .get("changes")?
        .arr()?
        .iter()
        .map(|c| {
            let row = match c.get("row") {
                Some(r) if r.str().is_none() => r.usize().filter(|&i| i < files.len()),
                _ => None,
            };
            Some(Change {
                file: runs::resolved(c.get("file")?.str()?, library),
                edit: Edit {
                    kind: ChangeKind::parse(c.get("kind")?.str()?)?,
                    sections: c.get("sections").and_then(strings).unwrap_or_default(),
                    before: c.get("before")?.str()?.to_string(),
                    after: c.get("after")?.str()?.to_string(),
                },
                row,
            })
        })
        .collect::<Option<_>>()?;
    let emptied: Vec<PathBuf> = body
        .get("emptied")
        .and_then(Json::arr)
        .map(|a| {
            a.iter()
                .filter_map(Json::str)
                .map(|s| runs::resolved(s, library))
                .collect()
        })
        .unwrap_or_default();
    let g = json.get("group");
    let text = |k: &str| {
        g.and_then(|g| g.get(k))
            .and_then(Json::str)
            .unwrap_or_default()
            .to_string()
    };
    let folders = json
        .get("folders")
        .and_then(Json::arr)
        .map(|a| {
            a.iter()
                .filter_map(Json::str)
                .map(|s| runs::resolved(s, library))
                .collect()
        })
        .unwrap_or_default();
    let digest = |text: &str| {
        (text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit())).then(|| text.to_string())
    };
    let originals = match body.get("progress") {
        None => Vec::new(),
        Some(progress) => progress
            .arr()?
            .iter()
            .map(|step| {
                let tag = step.get("step")?.str()?;
                if !matches!(
                    tag,
                    "forward"
                        | "forward-copied"
                        | "forward-renamed"
                        | "forward-batch"
                        | "reverse"
                        | "reverse-copied"
                        | "reverse-renamed"
                        | "forward-edit"
                        | "reverse-edit"
                        | "forward-source"
                        | "forward-reviewed-source"
                        | "legacy-resolved-path"
                        | "reverse-source"
                        | "forward-copy-owner"
                        | "reverse-copy-owner"
                        | "forward-edit-before-owner"
                        | "reverse-edit-before-owner"
                        | "forward-edit-owner"
                        | "reverse-edit-owner"
                        | "forward-cleanup"
                        | "reverse-cleanup"
                        | "reverse-original"
                        | "forward-folder-made"
                        | "reverse-folder-made"
                        | "forward-folder-legacy"
                        | "forward-copy-digest"
                        | "reverse-copy-digest"
                        | "forward-rollback-return"
                        | "reverse-rollback-return"
                        | "conflict"
                ) {
                    return None;
                }
                Some(runs::Original {
                    path: runs::resolved(step.get("path")?.str()?, library),
                    sha256: digest(step.get("before")?.str()?)?,
                    written: digest(step.get("after")?.str()?)?,
                    text: tag.to_string(),
                    len: step.get("len").and_then(Json::uint).unwrap_or(0),
                    bom: false,
                })
            })
            .collect::<Option<Vec<_>>>()?,
    };
    Some(Record {
        version,
        kind: Kind::Move,
        started,
        started_secs,
        state,
        instruction,
        sent: None,
        source: runs::Source {
            path: PathBuf::new(),
            len: 0,
            sha256: String::new(),
            recycled: false,
        },
        group: runs::Group {
            name: text("name"),
            file: resolved_opt(&text("file"), library),
            created: false,
            home: resolved_opt(&text("home"), library),
        },
        folders,
        notes: Vec::new(),
        pictures: Vec::new(),
        sections_added: Vec::new(),
        moved: Some(Moved {
            start,
            library_from,
            files,
            changes,
            emptied,
        }),
        originals,
        added: Vec::new(),
        copied: Vec::new(),
        removed: Vec::new(),
    })
}

// ---- the report --------------------------------------------------------------------------------

/// What a write, or an undo, did.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub record: Option<Record>,
    pub record_path: Option<PathBuf>,
    /// Nothing was done, and why ("The run could not start: …" for a write).
    pub start_error: Option<String>,
    /// The files that moved and stay moved: where they were, and where they are.
    pub moved: Vec<(PathBuf, PathBuf)>,
    /// Files that could not be moved. They are where they were, and nothing names them anew.
    pub failed: Vec<Failure>,
    /// The library files rewritten.
    pub edited: Vec<PathBuf>,
    /// How many lines were rewritten.
    pub lines: usize,
    /// The moved notes whose own links were rewritten (D-091), where they are now.
    pub rewritten: Vec<PathBuf>,
    /// How many links in them changed.
    pub links: usize,
    /// Files that went with a note because only it linked to them: where they were, and are.
    pub carried: Vec<(PathBuf, PathBuf)>,
    /// A library file was refused or could not be written, so every move was put back.
    pub rolled_back: Option<Failure>,
    pub put_back: Vec<PathBuf>,
    /// Files that could not be put back, and files the rollback could not restore: they are
    /// where the message says, and the record says so too.
    pub not_put_back: Vec<Failure>,
    /// The old copy of a file that crossed a volume could not be removed: it is in two places.
    pub leftovers: Vec<Failure>,
    pub emptied: Vec<PathBuf>,
    /// Files an undo left where they are, and why.
    pub kept: Vec<(PathBuf, String)>,
    pub closed: bool,
    pub close_error: Option<String>,
}

impl Report {
    pub fn state(&self) -> Option<State> {
        self.record.as_ref().map(|r| r.state)
    }
}

// ---- running a move ------------------------------------------------------------------------------

/// One file as the machine moves it.
#[derive(Clone, Debug)]
struct ExecRow {
    from: PathBuf,
    to: PathBuf,
    sha256: String,
    /// A note whose links are kept: rewritten once it has moved (D-091).
    links: bool,
    /// A carried file: the row of its note, which moves first. It does not move without it.
    with: Option<usize>,
    /// A previous Undo attempt already moved or copied this file back.
    resumed: Option<Resumed>,
    reviewed_source: Option<Proof>,
    history: bool,
    paired_history: bool,
    group: bool,
}

impl ExecRow {
    fn is_history_log(&self) -> bool {
        self.history && has_extension(&self.from, &["done"])
    }

    fn needs_copy_receipt(&self) -> bool {
        self.group || self.links || self.paired_history
    }
}

#[derive(Clone, Debug)]
struct Resumed {
    via: Via,
    source: Option<Proof>,
    back: Proof,
    /// An intact original left by the forward copy already needs no edits.
    original_copy: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Proof {
    owner: String,
    digest: String,
}

impl Proof {
    fn read(path: &Path) -> Option<Self> {
        Self::read_bytes(path, DIGEST_MAX_BYTES).map(|(proof, _)| proof)
    }

    fn read_bytes(path: &Path, limit: u64) -> Option<(Self, Vec<u8>)> {
        use std::io::Read;
        #[cfg(test)]
        MOVE_PROOF_READ.with(|slot| {
            if let Some(read) = slot.borrow().as_ref() {
                read(path);
            }
        });
        let mut file = crate::files::open_regular(path, false).ok()?;
        let owner = crate::files::identity(&file).ok()?;
        if file.metadata().ok()?.len() > limit {
            return None;
        }
        #[cfg(test)]
        crate::files::note_content_read(path);
        let mut bytes = Vec::new();
        (&mut file).take(limit + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > limit
            || crate::files::identity(&crate::files::open_regular(path, false).ok()?).ok()? != owner
        {
            return None;
        }
        let proof = Self {
            owner,
            digest: crate::update::sha256_hex(&bytes),
        };
        Some((proof, bytes))
    }

    fn is_at(&self, path: &Path) -> bool {
        Self::read(path).as_ref() == Some(self)
    }

    fn for_text(path: &Path, text: &str) -> Option<Self> {
        let digest = crate::update::sha256_hex(text.as_bytes());
        Self::read(path).filter(|proof| proof.digest == digest)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Via {
    Renamed,
    Copied,
    DigestCopy,
}

/// What the machine needs besides the rows and the disk.
struct Setup<'a> {
    library: &'a Path,
    other_library: Option<&'a Path>,
    /// The library folder the files leave and the one they go to, for `home:` lines.
    dirs: Option<(PathBuf, PathBuf)>,
    /// The library files, where they are now.
    library_files: Vec<PathBuf>,
    skip_oversized: bool,
    reviewed_groups: Vec<(PathBuf, Proof)>,
    /// Lines a record says were written, so that putting them back uses the words they had.
    changes: &'a [Change],
    /// Whether a folder left empty may be removed.
    removable: &'a dyn Fn(&Path) -> bool,
}

impl Setup<'_> {
    fn edits_for(&self, file: &Path) -> Vec<Edit> {
        self.changes
            .iter()
            .filter(|change| same_path(&change.file, file))
            .map(|change| change.edit.clone())
            .collect()
    }
}

/// Who acquires the library lock while a move calls its application's gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GateLocking {
    /// The gate can take the library lock itself. This is the legacy calling convention.
    Gate,
    /// The toolkit keeps the library locks through gate calls. The gate uses its
    /// in-lock writer or delegates publication to the toolkit.
    Toolkit,
}

struct MoveLocks<'a> {
    library: &'a Path,
    other: Option<&'a Path>,
    mode: GateLocking,
    guards: Vec<library::LibraryLock>,
}

impl<'a> MoveLocks<'a> {
    fn take(library: &'a Path, other: Option<&'a Path>, mode: GateLocking) -> io::Result<Self> {
        Ok(Self {
            library,
            other,
            mode,
            guards: lock_move_libraries(library, other)?,
        })
    }

    fn call<R>(&mut self, callback: impl FnOnce() -> R) -> io::Result<R> {
        if self.mode == GateLocking::Gate {
            self.guards.clear();
        }
        let result = callback();
        if self.mode == GateLocking::Gate {
            self.guards = lock_move_libraries(self.library, self.other)?;
        }
        Ok(result)
    }
}

/// One library file's rewrite: where the file is, what it said, what it needs.
struct Job {
    at: PathBuf,
    text: String,
    before: Proof,
    planned: Planned,
    /// The row of the library file itself, when it moved.
    own: Option<usize>,
    /// A moved note's own text with its links rewritten (D-091): written whole by
    /// [`MoveGate::rewrite`], not line by line as a library file is.
    note: Option<(String, usize)>,
}

/// The record while it is written: the file is written again as the run goes.
struct Journal<'a> {
    lock: std::rc::Rc<runs::RunLock>,
    record: Record,
    path: PathBuf,
    library: PathBuf,
    revision: runs::RecordRevision,
    undo: bool,
    legacy_hooks: bool,
    legacy_copies: BTreeMap<PathBuf, Proof>,
    skip_oversized: bool,
    targets: &'a crate::files::MoveTargets,
    final_groups: Option<Vec<(PathBuf, Proof)>>,
}

type StagedMoveCheckpoint = io::Result<(Record, runs::RecordRevision)>;

#[derive(Clone, Default)]
struct MoveStage(std::rc::Rc<std::cell::RefCell<Option<StagedMoveCheckpoint>>>);

impl MoveStage {
    fn finish(self, journal: &mut Journal<'_>, report: &mut Report) -> bool {
        match self.0.borrow_mut().take() {
            Some(Ok((record, revision))) => {
                journal.record = record;
                journal.revision = revision;
                true
            }
            Some(Err(error)) => {
                report.close_error = Some(error.to_string());
                false
            }
            None => true,
        }
    }
}

fn remember_progress(record: &mut Record, path: &Path, step: &str, before: &str, after: &str) {
    let same_phase = |old: &runs::Original| {
        (old.text == step
            || [
                &[
                    "forward",
                    "forward-copied",
                    "forward-renamed",
                    "forward-batch",
                ][..],
                &["reverse", "reverse-copied", "reverse-renamed"][..],
            ]
            .iter()
            .any(|steps| steps.contains(&step) && steps.contains(&old.text.as_str())))
            && same_path(&old.path, path)
    };
    record.originals.retain(|old| !same_phase(old));
    record
        .originals
        .push(progress_entry(path, step, before, after));
}

fn progress_entry(path: &Path, step: &str, before: &str, after: &str) -> runs::Original {
    runs::Original {
        path: path.to_path_buf(),
        text: step.to_string(),
        sha256: before.to_string(),
        written: after.to_string(),
        len: 0,
        bom: false,
    }
}

#[cfg(test)]
type MoveCheckpointHook = Box<dyn FnMut(&Record) -> bool>;

#[cfg(test)]
type MoveProofReadHook = Box<dyn Fn(&Path)>;

#[cfg(test)]
thread_local! {
    static MOVE_PROOF_READ: std::cell::RefCell<Option<MoveProofReadHook>> =
        const { std::cell::RefCell::new(None) };
    static STOP_AFTER_MOVE_EDIT_CHECKPOINT: std::cell::RefCell<Option<PathBuf>> =
        const { std::cell::RefCell::new(None) };
    static MOVE_CHECKPOINT: std::cell::RefCell<Option<MoveCheckpointHook>> =
        const { std::cell::RefCell::new(None) };
    static BEFORE_FINAL_MOVE_MEMBERSHIP: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
    static BEFORE_REVERSE_COPY_CLEANUP: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

impl Journal<'_> {
    fn live_transfer_proof(&self, row: &ExecRow) -> Option<Proof> {
        self.legacy_copies
            .get(&row.to)
            .filter(|proof| proof.is_at(&row.to))
            .cloned()
            .or_else(|| {
                transferred_proof(&self.record, &row.from, &row.to, self.undo)
                    .map(|(_, proof)| proof)
            })
    }

    fn stage_observer(
        &self,
        at: &Path,
        step: &str,
        digest: &str,
        before: Option<&Proof>,
    ) -> (MoveStage, impl FnOnce(&str) -> io::Result<()> + 'static) {
        let saved = MoveStage::default();
        let result = saved.clone();
        let lock = self.lock.clone();
        let path = self.path.clone();
        let library = self.library.clone();
        let revision = self.revision.clone();
        let record = self.record.clone();
        let before = before.cloned();
        let (at, step, digest) = (at.to_path_buf(), step.to_string(), digest.to_string());
        (saved, move |owner| {
            let mut record = record;
            if matches!(step.as_str(), "forward-copy-owner" | "reverse-copy-owner") {
                let digest_step = if step == "forward-copy-owner" {
                    "forward-copy-digest"
                } else {
                    "reverse-copy-digest"
                };
                record
                    .originals
                    .retain(|entry| entry.text != digest_step || !same_path(&entry.path, &at));
            }
            remember_progress(&mut record, &at, &step, owner, &digest);
            let checkpoint = record.close_revision_locked(&path, &library, &revision, &lock);
            let status = checkpoint
                .as_ref()
                .map(|_| ())
                .map_err(|error| io::Error::new(error.kind(), error.to_string()));
            *result.0.borrow_mut() = Some(checkpoint.map(|revision| (record, revision)));
            status?;
            if let Some(before) = before {
                crate::files::before_checked_publish(&at);
                if !before.is_at(&at) {
                    return Err(io::Error::other(
                        "The group or note changed during its checkpoint.",
                    ));
                }
            }
            Ok(())
        })
    }

    fn flush(&mut self, report: &mut Report) -> bool {
        #[cfg(test)]
        if MOVE_CHECKPOINT.with(|hook| hook.borrow_mut().as_mut().is_some_and(|f| !f(&self.record)))
        {
            report.close_error = Some("The move checkpoint was refused.".into());
            return false;
        }
        if matches!(self.record.state, State::Done | State::Undone)
            && let Some(groups) = &self.final_groups
            && let Err(failure) = self.check_final_groups(groups, report)
        {
            self.record.state = if self.undo {
                State::UndoPending
            } else {
                State::LinksPending
            };
            self.conflict(&failure.path);
            report.not_put_back.push(failure);
        }
        match self.record.close_revision_locked(
            &self.path,
            &self.library,
            &self.revision,
            &self.lock,
        ) {
            Ok(revision) => {
                self.revision = revision;
                true
            }
            Err(e) => {
                report.close_error = Some(e.to_string());
                false
            }
        }
    }

    fn check_final_groups(
        &self,
        groups: &[(PathBuf, Proof)],
        report: &Report,
    ) -> Result<(), Failure> {
        let moved = self.record.moved.as_ref();
        let other = moved.and_then(|moved| moved.library_from.as_deref());
        check_final_groups(&self.library, other, groups, self.skip_oversized)?;
        if self.undo
            && let Some(moved) = moved
        {
            check_returned_listings(
                &self.library,
                &self.record,
                moved,
                &report.moved,
                groups,
                self.skip_oversized,
            )?;
        }
        Ok(())
    }

    fn remember(&mut self, path: &Path, step: &str, before: &str, after: &str) {
        remember_progress(&mut self.record, path, step, before, after);
    }

    fn conflict(&mut self, path: &Path) {
        if !self
            .record
            .originals
            .iter()
            .any(|entry| entry.text == "conflict")
        {
            let none = "0".repeat(64);
            self.remember(path, "conflict", &none, &none);
        }
    }

    fn refuse_undo_preflight(failure: Failure, report: &mut Report, record: &Record) {
        report.start_error = Some(format!(
            "{} could not be checked for undo. {}",
            shown(&failure.path),
            failure.why
        ));
        report.record = Some(record.clone());
        report.kept.push((failure.path, failure.why));
    }

    fn clear_transfer(&mut self, path: &Path) {
        let prefix = if self.undo { "reverse" } else { "forward" };
        self.record.originals.retain(|entry| {
            !same_path(&entry.path, path)
                || !entry.text.starts_with(prefix)
                || entry.text.contains("-edit")
                || entry.text == "forward-reviewed-source"
        });
    }

    fn forward_failed(&mut self, i: usize) {
        if !self.undo
            && let Some(file) = self.moved().files.get_mut(i)
        {
            file.done = false;
        }
    }

    fn moved(&mut self) -> &mut Moved {
        self.record.moved.get_or_insert_with(|| Moved {
            start: Start::Library,
            library_from: None,
            files: Vec::new(),
            changes: Vec::new(),
            emptied: Vec::new(),
        })
    }

    fn note(&self, line: &str) {
        self.record.note_done_locked(&self.path, line, &self.lock);
    }
}

/// Moves the rows, rewrites the library files and tidies up. A write runs the rows as planned
/// (and `journal` is its record, row `i` of the rows being file `i` of the record); undo runs
/// them the other way, keeping the forward claims until a complete reverse checkpoint.
fn run(
    rows: &[ExecRow],
    setup: &Setup,
    gate: &mut dyn MoveGate,
    files: &mut dyn Files,
    journal: &mut Journal,
    report: &mut Report,
    locks: &mut MoveLocks<'_>,
) {
    let undo = journal.undo;
    let edited: BTreeSet<_> = journal
        .record
        .originals
        .iter()
        .filter(|entry| undo && entry.text == "forward-edit")
        .map(|entry| entry.path.clone())
        .collect();
    let plain = |row: &ExecRow| {
        !row.group
            && !row.history
            && row.with.is_none()
            && (!row.links
                || (undo
                    && !edited.contains(&row.from)
                    && !edited.iter().any(|path| same_path(path, &row.from))))
    };
    let batch = journal.skip_oversized && rows.iter().filter(|row| plain(row)).count() >= 16;
    let in_batch = |row: &ExecRow| batch && plain(row);
    if journal.undo {
        journal.record.state = State::UndoPending;
    }
    if !batch && !journal.flush(report) {
        return;
    }
    // The folders the files go to; the ones that were not there are noted as made by this run.
    let mut made: Vec<PathBuf> = Vec::new();
    let mut no_folder: Vec<(PathBuf, String)> = Vec::new();
    let mut source_folders = std::collections::BTreeMap::new();
    let source_parents: BTreeSet<_> = rows.iter().filter_map(|row| row.from.parent()).collect();
    for parent in source_parents {
        let mut dir = Some(parent);
        while let Some(path) = dir.filter(|p| (setup.removable)(p)) {
            if let Ok(owner) = crate::files::directory_identity(path) {
                source_folders.entry(path.to_path_buf()).or_insert(owner);
            }
            dir = path.parent();
        }
    }
    let mut dests: Vec<_> = rows
        .iter()
        .filter_map(|r| r.to.parent().map(Path::to_path_buf))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    dests.sort_by_key(|d| d.components().count());
    for dir in &dests {
        if let Err(error) = crate::files::finish_move_parents(dir) {
            no_folder.push((dir.clone(), error.to_string()));
            continue;
        }
        let mut missing: Vec<PathBuf> = Vec::new();
        let mut at = Some(dir.as_path());
        while let Some(d) = at {
            if d.symlink_metadata().is_ok() {
                break;
            }
            missing.push(d.to_path_buf());
            at = d.parent();
        }
        if !journal.undo {
            for path in &missing {
                if !journal.record.folders.contains(path) {
                    journal.record.folders.push(path.clone());
                }
            }
        }
        if (!batch || !missing.is_empty()) && !journal.flush(report) {
            return;
        }
        let step = if journal.undo {
            "reverse-folder-made"
        } else {
            "forward-folder-made"
        };
        let mut result = Ok(());
        for d in missing.into_iter().rev() {
            let parent = rows.iter().find(|row| row.to.parent() == Some(dir));
            let checked = parent
                .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))
                .and_then(|row| journal.targets.check_parents(&row.from, &row.to));
            let created = checked.and_then(|()| {
                if journal.legacy_hooks {
                    files.create_dir_all(&d).map(|()| None)
                } else {
                    files.create_move_dir_with_receipt(&d).map(Some)
                }
            });
            let created = created.and_then(|receipt| {
                if receipt.is_none() {
                    crate::files::sync_move_directory(
                        d.parent().ok_or(io::ErrorKind::InvalidInput)?,
                    )?;
                }
                Ok(receipt)
            });
            match created {
                Ok(Some(MoveDirectoryReceipt(owner))) => {
                    if crate::files::directory_identity(&d).is_ok_and(|current| current == owner)
                        && parent.is_some_and(|row| {
                            journal.targets.check_parents(&row.from, &row.to).is_ok()
                        })
                    {
                        journal.remember(&d, step, &owner, &owner);
                        made.push(d);
                        if !journal.flush(report) {
                            return;
                        }
                    } else {
                        journal.conflict(&d);
                        report.failed.push(Failure {
                            path: d,
                            why: "The new directory could not be verified.".into(),
                        });
                        journal.flush(report);
                        return;
                    }
                }
                Ok(None) => {
                    if !journal.undo {
                        let marker = "0".repeat(64);
                        journal.remember(&d, "forward-folder-legacy", &marker, &marker);
                        if !journal.flush(report) {
                            return;
                        }
                    }
                }
                Err(error)
                    if error.kind() == io::ErrorKind::AlreadyExists
                        && d.symlink_metadata().is_ok_and(|m| m.is_dir()) => {}
                Err(error) => {
                    result = Err(error);
                    break;
                }
            }
        }
        if let Err(e) = result {
            no_folder.push((dir.clone(), e.to_string()));
        }
    }
    if journal.undo && !no_folder.is_empty() {
        report
            .failed
            .extend(no_folder.into_iter().map(|(path, why)| Failure {
                why: format!("{} could not be made: {why}", path.display()),
                path,
            }));
        return;
    }
    if !batch && !journal.undo && !journal.flush(report) {
        return;
    }

    // The record says what the run is about to do before it does it: a run that dies half-way
    // leaves files moved that no record names otherwise. Undo takes each file by what is on disk
    // (a file that is not at its new place is gone, one at its old place too is kept), so a
    // file the run never reached costs a line in its sentence and nothing else. Whatever could
    // not be moved is marked again below.
    // A plain-note move can checkpoint all original identities together. A rename that
    // survives a crash keeps that identity at the destination. Unattempted rows still
    // have the same identity and bytes at home. Copies continue to journal their own stage.
    let batch_sources: Vec<_> = if batch {
        rows.iter()
            .map(|row| {
                if in_batch(row) {
                    row.reviewed_source.clone()
                } else {
                    None
                }
            })
            .collect()
    } else {
        Vec::new()
    };
    if !journal.undo {
        for f in &mut journal.moved().files {
            f.done = true;
        }
        // Undo can return a record before its log moved only if that original log
        // is still proved at home. Keep the log receipt before transferring the record.
        for row in rows.iter().filter(|row| row.is_history_log()) {
            if let Some(proof) = &row.reviewed_source {
                journal.remember(&row.to, "forward-source", &proof.owner, &proof.digest);
            }
        }
    }
    let (intent_step, source_step, renamed_step) = if journal.undo {
        ("reverse", "reverse-source", "reverse-renamed")
    } else {
        ("forward-batch", "forward-source", "forward-renamed")
    };
    for (row, source) in rows.iter().zip(&batch_sources) {
        if let Some(source) = source
            && row.resumed.is_none()
        {
            if journal.undo {
                // A retry may already have intent for this name. Replace it as one phase.
                journal.remember(&row.to, intent_step, &row.sha256, &row.sha256);
                journal.remember(&row.to, source_step, &source.owner, &source.digest);
            } else {
                journal.record.originals.extend([
                    progress_entry(&row.to, intent_step, &row.sha256, &row.sha256),
                    progress_entry(&row.to, source_step, &source.owner, &source.digest),
                ]);
            }
        }
    }
    if (batch || !journal.undo) && !journal.flush(report) {
        return;
    }

    // The files, one at a time; one that cannot move stays where it is and is reported.
    let mut via: Vec<Option<Via>> = vec![None; rows.len()];
    let mut batch_log = Vec::new();
    let indexed = rows.iter().enumerate();
    let ordered = indexed
        .clone()
        .filter(|(_, row)| !row.is_history_log())
        .chain(indexed.filter(|(_, row)| row.is_history_log()));
    for (i, row) in ordered {
        if journal.undo && !report.failed.is_empty() {
            break;
        }
        if let Some((dir, why)) = row
            .to
            .parent()
            .and_then(|p| no_folder.iter().find(|(d, _)| same_path(d, p)))
        {
            journal.forward_failed(i);
            report.failed.push(Failure {
                path: row.from.clone(),
                why: format!("{} could not be made: {why}", dir.display()),
            });
            continue;
        }
        // A carried file goes only with its note: left behind, the note's link to it is
        // rewritten to where it stays.
        if row
            .with
            .is_some_and(|k| via.get(k).is_none_or(Option::is_none))
        {
            journal.forward_failed(i);
            continue;
        }
        if row.is_history_log()
            && !rows.iter().zip(&via).any(|(record, via)| {
                record.history
                    && same_path(&record.from, &row.from.with_extension("json"))
                    && same_path(&record.to, &row.to.with_extension("json"))
                    && via.is_some()
                    && (record
                        .resumed
                        .as_ref()
                        .is_some_and(|state| state.back.is_at(&record.to))
                        || journal.live_transfer_proof(record).is_some())
            })
        {
            journal.forward_failed(i);
            report.failed.push(Failure {
                path: row.from.clone(),
                why: "The log's run record could not be transferred and verified.".into(),
            });
            continue;
        }
        if let Some(already) = &row.resumed {
            if already.back.is_at(&row.to)
                && already
                    .source
                    .as_ref()
                    .map_or_else(|| missing(&row.from), |proof| proof.is_at(&row.from))
            {
                if already.original_copy
                    && let Some(source) = &already.source
                {
                    journal.remember(&row.to, "reverse-source", &source.owner, &source.digest);
                    journal.remember(
                        &row.to,
                        "reverse-copy-owner",
                        &already.back.owner,
                        &already.back.digest,
                    );
                    journal.remember(
                        &row.to,
                        "reverse-original",
                        &already.back.owner,
                        &already.back.digest,
                    );
                    if !journal.flush(report) {
                        return;
                    }
                }
                if already.via == Via::Renamed && sync_renamed_row(row, journal, report).is_err() {
                    return;
                }
                via[i] = Some(already.via);
            } else {
                journal.conflict(&row.to);
                report.failed.push(Failure {
                    path: row.to.clone(),
                    why: "The returned file changed.".into(),
                });
            }
            continue;
        }
        let batched = in_batch(row);
        let source = if batched {
            batch_sources[i].clone()
        } else {
            review_transfer_source(row)
        };
        let Some(source) = source else {
            journal.forward_failed(i);
            journal.conflict(&row.from);
            report.failed.push(Failure {
                path: row.from.clone(),
                why: "The file changed before transfer.".into(),
            });
            continue;
        };
        let step = if journal.undo { "reverse" } else { "forward" };
        if !batched {
            journal.remember(&row.to, step, &row.sha256, &row.sha256);
            journal.remember(&row.to, source_step, &source.owner, &source.digest);
            if !journal.flush(report) {
                return;
            }
        }
        match move_one(row, &source, files, journal, report, batched) {
            Ok(v) => {
                via[i] = Some(v);
                let step = match (journal.undo, v) {
                    (true, Via::Copied | Via::DigestCopy) => "reverse-copied",
                    (true, Via::Renamed) => "reverse-renamed",
                    (false, Via::Copied | Via::DigestCopy) => "forward-copied",
                    (false, Via::Renamed) => "forward-renamed",
                };
                let line = format!("moved {}", shown(&row.to));
                if batched && v == Via::Renamed {
                    batch_log.push(line);
                } else {
                    journal.note(&line);
                }
                if !batched || v != Via::Renamed {
                    journal.remember(&row.to, step, &row.sha256, &row.sha256);
                    if !journal.flush(report) {
                        return;
                    }
                }
            }
            Err(why) => {
                if report.close_error.is_some() {
                    return;
                }
                if missing(&row.to) {
                    journal.clear_transfer(&row.to);
                    journal.forward_failed(i);
                } else if transferred_proof(&journal.record, &row.from, &row.to, journal.undo)
                    .is_none()
                {
                    journal.conflict(&row.to);
                }
                report.failed.push(Failure {
                    path: row.from.clone(),
                    why,
                });
            }
        }
    }
    if batch {
        journal
            .record
            .note_done_lines_locked(&journal.path, &batch_log, &journal.lock);
        let parents: BTreeMap<_, _> = rows
            .iter()
            .zip(&via)
            // Resumed rows were synced separately, which also handles removed directories.
            .filter(|(row, via)| {
                in_batch(row) && row.resumed.is_none() && **via == Some(Via::Renamed)
            })
            .flat_map(|(row, _)| [&row.to, &row.from])
            .filter_map(|path| Some((path.parent()?, path)))
            .collect();
        let synced = parents
            .into_values()
            .map(|path| journal.targets.checked_parent(path))
            .collect::<io::Result<BTreeSet<_>>>()
            .and_then(|dirs| {
                dirs.into_iter()
                    .try_for_each(crate::files::sync_move_directory)
            });
        if let Err(error) = synced {
            report.close_error = Some(error.to_string());
            return;
        }
        let renamed: BTreeSet<_> = rows
            .iter()
            .zip(&via)
            .filter(|(row, via)| in_batch(row) && **via == Some(Via::Renamed))
            .map(|(row, _)| &row.to)
            .collect();
        for entry in &mut journal.record.originals {
            if entry.text == intent_step && renamed.contains(&entry.path) {
                entry.text = renamed_step.into();
            }
        }
    }
    if !journal.flush(report) {
        return;
    }
    let moved_rows: Vec<usize> = (0..rows.len()).filter(|&i| via[i].is_some()).collect();
    let map = Mapping {
        pairs: moved_rows
            .iter()
            .map(|&i| (i, rows[i].from.clone(), rows[i].to.clone()))
            .collect(),
        dirs: setup.dirs.clone(),
        exact: unsigned::pins_paths(&journal.record),
    };

    // What each library file must say, worked out against where the files really are, and
    // recorded before any is written, so a run that stops half-way can be undone from the lines.
    let mut jobs: Vec<Job> = Vec::new();
    let mut failure = rows
        .iter()
        .zip(&via)
        .find(|(row, via)| !journal.undo && row.history && via.is_none())
        .map(|(row, _)| Failure {
            path: row.from.clone(),
            why: "The run record and its step log must move together.".into(),
        })
        .or_else(|| move_membership(setup, rows, &via).err());
    let mut group_revisions = match move_group_revisions(setup, rows, &via, journal) {
        Ok(groups) => groups,
        Err(conflict) => {
            journal.conflict(&conflict.path);
            failure = Some(conflict);
            Vec::new()
        }
    };
    let undo_transfer_failed = journal.undo && failure.is_none() && !report.failed.is_empty();
    if undo_transfer_failed {
        failure = report.failed.first().cloned();
    }
    let mut scheduled = Vec::<PathBuf>::new();
    for file in &setup.library_files {
        if failure.is_some() {
            break;
        }
        let own = moved_rows.iter().copied().find(|&i| {
            same_path(&rows[i].from, file)
                || (rows[i].resumed.is_some() && same_path(&rows[i].to, file))
        });
        if journal.undo && map.exact && own.is_some_and(|i| !rows[i].group) {
            continue;
        }
        let at = own.map_or_else(|| file.clone(), |i| rows[i].to.clone());
        if scheduled.iter().any(|path| same_path(path, &at)) {
            continue;
        }
        scheduled.push(at.clone());
        // A listing that cannot be checked stops the run, which puts back what it moved.
        let text = match read_library(&at) {
            Ok(text) => text,
            Err(why) => {
                failure = Some(Failure {
                    path: file.clone(),
                    why,
                });
                break;
            }
        };
        let Some(before) = Proof::for_text(&at, &text) else {
            journal.conflict(&at);
            failure = Some(Failure {
                path: at,
                why: "The group changed while its text was read.".into(),
            });
            break;
        };
        if !group_revisions
            .iter()
            .any(|(path, proof)| same_path(path, &at) && proof == &before)
        {
            journal.conflict(&at);
            failure = Some(Failure {
                path: at,
                why: "The group's ownership changed after the move was checked.".into(),
            });
            break;
        }
        if !journal.undo {
            let expected = match own {
                Some(i) => journal.live_transfer_proof(&rows[i]),
                None => setup
                    .reviewed_groups
                    .iter()
                    .find(|(path, _)| same_path(path, file))
                    .map(|(_, proof)| proof.clone()),
            };
            if expected.as_ref() != Some(&before) {
                journal.conflict(&at);
                failure = Some(Failure {
                    path: at,
                    why: "The group's recorded ownership no longer matches.".into(),
                });
                break;
            }
        }
        let forward = own.map_or(file.as_path(), |i| rows[i].from.as_path());
        let base_after = at.parent().unwrap_or(Path::new(""));
        let prefer = setup.edits_for(forward);
        let base_before = if journal.undo {
            match undo_group_base(
                &journal.record,
                forward,
                &at,
                &before,
                own.map(|i| &rows[i]),
                false,
            ) {
                Ok(None) => continue,
                Ok(Some(base)) => base,
                Err(_)
                    if setup.skip_oversized
                        && own.is_none()
                        && !map.exact
                        && stationary_group_edits_match(&text, base_after, &prefer) =>
                {
                    base_after
                }
                Err(why) => {
                    journal.conflict(&at);
                    failure = Some(Failure { path: at, why });
                    break;
                }
            }
        } else {
            forward.parent().unwrap_or(Path::new(""))
        };
        match plan_edits(&text, base_before, base_after, &map, &prefer, own) {
            Ok(Some(mut planned)) => {
                if let Some(i) = own {
                    planned.rows.insert(i);
                }
                jobs.push(Job {
                    at,
                    text,
                    before,
                    planned,
                    own,
                    note: None,
                });
            }
            Ok(None) => {
                if journal.undo
                    && let Err(why) = unsigned::check_rewrite(&journal.record, forward, &text)
                {
                    failure = Some(Failure { path: at, why });
                    break;
                }
            }
            Err(why) => {
                failure = Some(Failure {
                    path: file.clone(),
                    why,
                });
                break;
            }
        }
    }
    // Each moved note whose links are kept: its links lead where their files are now (D-091).
    if failure.is_none() {
        let place = |p: &Path| map.path(p).0;
        for &i in &moved_rows {
            let row = &rows[i];
            if !row.links {
                continue;
            }
            let (Some(before), Some(after)) = (row.from.parent(), row.to.parent()) else {
                continue;
            };
            // Not UTF-8, or past the size read: its links are left as they are, as planned.
            let checkpoint = journal
                .undo
                .then(|| move_progress(&journal.record, &row.from, "forward-edit"))
                .flatten();
            if journal.undo && checkpoint.is_none() {
                continue;
            }
            let Some(text) = links::recovery_note_text(&row.to, checkpoint) else {
                if checkpoint.is_some() {
                    failure = Some(Failure {
                        path: row.to.clone(),
                        why: "The note's recorded links could not be read.".into(),
                    });
                    break;
                }
                continue;
            };
            if !journal.undo && crate::update::sha256_hex(text.as_bytes()) != row.sha256 {
                journal.conflict(&row.to);
                failure = Some(Failure {
                    path: row.to.clone(),
                    why: "The note changed after its journal space was reserved.".into(),
                });
                break;
            }
            let Some(owner) = Proof::for_text(&row.to, &text) else {
                journal.conflict(&row.to);
                failure = Some(Failure {
                    path: row.to.clone(),
                    why: "The note changed while its text was read.".into(),
                });
                break;
            };
            if !journal.undo && journal.live_transfer_proof(row).as_ref() != Some(&owner) {
                journal.conflict(&row.to);
                failure = Some(Failure {
                    path: row.to.clone(),
                    why: "The note's recorded ownership no longer matches.".into(),
                });
                break;
            }
            if journal.undo {
                match undo_needs_edit(
                    &journal.record,
                    &row.from,
                    &row.to,
                    &owner,
                    Some(row),
                    false,
                ) {
                    Ok(false) => continue,
                    Ok(true) => {}
                    Err(why) => {
                        journal.conflict(&row.to);
                        failure = Some(Failure {
                            path: row.to.clone(),
                            why,
                        });
                        break;
                    }
                }
            }
            let (new, n) = if journal.undo {
                match reverse_note(&journal.record, setup.changes, &row.from, &text) {
                    Ok(exact) => exact,
                    Err(why) => {
                        failure = Some(Failure {
                            path: row.to.clone(),
                            why,
                        });
                        break;
                    }
                }
            } else {
                links::rewrite(&text, before, after, &place)
            };
            if new == text {
                continue;
            }
            let edits = links::edits(&text, &new);
            jobs.push(Job {
                at: row.to.clone(),
                planned: Planned {
                    edit_rows: vec![Some(i); edits.len()],
                    edits,
                    expect: Expected {
                        entries: Vec::new(),
                        home: None,
                        exact: Some(new.clone()),
                    },
                    rows: BTreeSet::from([i]),
                    base: after.to_path_buf(),
                },
                text,
                before: owner,
                own: Some(i),
                note: Some((new, n)),
            });
        }
    }
    if !journal.undo {
        journal.moved().changes = jobs
            .iter()
            .flat_map(|job| {
                job.planned
                    .edits
                    .iter()
                    .zip(&job.planned.edit_rows)
                    .map(|(e, row)| Change {
                        file: job.at.clone(),
                        edit: e.clone(),
                        row: *row,
                    })
            })
            .collect();
    }
    let mut intended = Vec::new();
    if failure.is_none() {
        for job in &jobs {
            let next = match &job.note {
                Some((next, _)) => Ok(next.clone()),
                None => apply_edits(
                    &job.text,
                    &job.planned.edits,
                    &job.planned.expect,
                    &job.planned.base,
                ),
            };
            let next = match next {
                Ok(next) => next,
                Err(why) => {
                    failure = Some(Failure {
                        path: job.at.clone(),
                        why,
                    });
                    break;
                }
            };
            let forward = job.own.map_or(job.at.as_path(), |i| rows[i].from.as_path());
            if journal.undo
                && let Err(why) = unsigned::check_rewrite(&journal.record, forward, &next)
            {
                failure = Some(Failure {
                    path: job.at.clone(),
                    why,
                });
                break;
            }
            let owner = &job.before;
            let after = crate::update::sha256_hex(next.as_bytes());
            if !owner.is_at(&job.at) {
                journal.conflict(&job.at);
                failure = Some(Failure {
                    path: job.at.clone(),
                    why: "The file changed before staging its edit.".into(),
                });
                break;
            }
            let step = if journal.undo {
                "reverse-edit"
            } else {
                "forward-edit"
            };
            journal.remember(&job.at, step, &owner.digest, &after);
            if !journal.undo && job.note.is_some() {
                journal.record.originals.last_mut().unwrap().len = next.len() as u64;
            }
            let before_step = if journal.undo {
                "reverse-edit-before-owner"
            } else {
                "forward-edit-before-owner"
            };
            journal.remember(&job.at, before_step, &owner.owner, &owner.digest);
            intended.push((owner, next, after));
        }
    }
    if !journal.flush(report) {
        return;
    }
    let mut applied = Vec::new();
    if failure.is_none() {
        for (k, job) in jobs.iter().enumerate() {
            let (before, next, after) = &intended[k];
            let owner_step = if journal.undo {
                "reverse-edit-owner"
            } else {
                "forward-edit-owner"
            };
            if !before.is_at(&job.at) {
                journal.conflict(&job.at);
                failure = Some(Failure {
                    path: job.at.clone(),
                    why: "The reviewed file changed before its edit.".into(),
                });
                break;
            }
            let (stage, staged) = journal.stage_observer(&job.at, owner_step, after, Some(before));
            let mut publish =
                || publish_move_edit(journal, report, &job.at, before, next, after, owner_step);
            let wrote = locks.call(|| {
                crate::files::with_replace_receipt(&job.at, after, staged, || match &job.note {
                    Some((new, _)) => {
                        gate.rewrite_with_publication(&job.at, &job.text, new, &mut publish)
                    }
                    None => gate.edit_with_publication(
                        &job.at,
                        &job.planned.base,
                        &job.planned.edits,
                        &job.planned.expect,
                        &mut publish,
                    ),
                })
            });
            if !stage.finish(journal, report) {
                return;
            }
            let (wrote, receipt) = match wrote {
                Ok(result) => result,
                Err(error) => {
                    report.close_error = Some(error.to_string());
                    return;
                }
            };
            if report.close_error.is_some() {
                return;
            }
            match wrote {
                Ok(()) => {
                    let proved = receipt
                        .map(|owner| Proof {
                            owner,
                            digest: after.clone(),
                        })
                        .or_else(|| {
                            recorded_proof(&journal.record, &job.at, owner_step)
                                .filter(|proof| proof.digest == *after)
                        })
                        .unwrap_or_else(|| Proof {
                            owner: before.owner.clone(),
                            digest: after.clone(),
                        });
                    if !proved.is_at(&job.at) {
                        journal.conflict(&job.at);
                        failure = Some(Failure {
                            path: job.at.clone(),
                            why: "the rewrite's published identity or digest could not be verified"
                                .into(),
                        });
                        break;
                    }
                    journal.remember(&job.at, owner_step, &proved.owner, &proved.digest);
                    if let Some(copy) = journal.legacy_copies.get_mut(&job.at) {
                        *copy = proved.clone();
                    }
                    if let Some((_, proof)) = group_revisions
                        .iter_mut()
                        .find(|(path, _)| same_path(path, &job.at))
                    {
                        *proof = proved;
                    }
                    applied.push(job);
                    if !journal.undo
                        && let Some(i) = job.own
                    {
                        journal.moved().files[i].sha256.clone_from(after);
                    }
                    if !journal.flush(report) {
                        return;
                    }
                    if locks.mode == GateLocking::Gate
                        && let Err(conflict) = check_group_revisions(&group_revisions)
                    {
                        journal.conflict(&conflict.path);
                        failure = Some(conflict);
                        break;
                    }
                    match &job.note {
                        Some((_, n)) => {
                            report.rewritten.push(job.at.clone());
                            report.links += n;
                        }
                        None => {
                            report.edited.push(job.at.clone());
                            report.lines += job.planned.edits.len();
                        }
                    }
                }
                Err(why) => {
                    if !before.is_at(&job.at) {
                        journal.conflict(&job.at);
                    }
                    failure = Some(Failure {
                        path: job.at.clone(),
                        why,
                    });
                    break;
                }
            }
        }
    }
    if failure.is_none() {
        #[cfg(test)]
        if let Some(inject) = BEFORE_FINAL_MOVE_MEMBERSHIP.with(|hook| hook.borrow_mut().take()) {
            inject();
        }
        failure = move_membership(setup, rows, &via).err();
        if failure.is_none()
            && let Err(conflict) = check_group_revisions(&group_revisions)
        {
            journal.conflict(&conflict.path);
            failure = Some(conflict);
        }
    }
    if let Some(failure) = failure {
        if failure.why == MEMBERSHIP_CHANGED && new_group_references_move(setup, rows, &via) {
            journal.conflict(&failure.path);
        }
        if !journal.flush(report) {
            return;
        }
        // After a failed Undo transfer, the group revisions are still checked and
        // there are no new edits. Roll back the verified transfers from this attempt.
        if !undo_transfer_failed
            && journal
                .record
                .originals
                .iter()
                .any(|entry| entry.text == "conflict")
        {
            report.not_put_back.push(failure.clone());
            report.rolled_back = Some(failure);
            return;
        }
        rollback(
            rows.iter().zip(&via),
            &applied,
            gate,
            files,
            journal,
            report,
            locks,
        );
        if report.close_error.is_some() {
            return;
        }
        report.rolled_back = Some(failure);
        report.edited.clear();
        report.lines = 0;
        report.rewritten.clear();
        report.links = 0;
        // The folders this run made for files that are back are left empty: they go again.
        if report.not_put_back.is_empty() {
            let mut gone = made.clone();
            gone.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
            for dir in gone {
                let step = if journal.undo {
                    "reverse-folder-made"
                } else {
                    "forward-folder-made"
                };
                if recorded_proof(&journal.record, &dir, step).is_some_and(|proof| {
                    crate::files::directory_identity(&dir)
                        .as_ref()
                        .is_ok_and(|owner| owner == &proof.owner)
                }) {
                    let _ = files.remove_dir(&dir);
                }
            }
            // A folder that would not go stays in the record, so undo still knows it is the run's.
            if !journal.undo {
                journal.record.folders.retain(|d| d.is_dir());
            }
        }
        if !journal.undo {
            for (i, row) in rows.iter().enumerate() {
                let stuck = report
                    .moved
                    .iter()
                    .any(|(from, _)| same_path(from, &row.from));
                if let Some(f) = journal.moved().files.get_mut(i) {
                    f.done = stuck;
                }
            }
            if report.not_put_back.is_empty() {
                journal.moved().changes.clear();
            }
        }
        journal.flush(report);
        return;
    }

    // The old copy of what crossed a volume, now that the lines name the new one.
    // Membership treats a retired source as gone. Verification still needs to know
    // whether the surviving file has its original identity or a new copy receipt.
    let mut membership = via.clone();
    for (i, row) in rows.iter().enumerate() {
        let digest_only = via[i] == Some(Via::DigestCopy);
        if via[i] != Some(Via::Copied) && !digest_only {
            continue;
        }
        if row
            .resumed
            .as_ref()
            .is_some_and(|resume| resume.source.is_none())
        {
            membership[i] = Some(Via::Renamed);
            continue;
        }
        if digest_only && journal.undo {
            journal.conflict(&row.to);
            report.leftovers.push(Failure {
                path: row.to.clone(),
                why: "The legacy copy has no creator identity. Both copies are kept.".into(),
            });
            continue;
        }
        let proof = if digest_only {
            // The original source has a reviewed identity. The legacy adapter's copy
            // can be verified only in this live operation.
            recorded_proof(&journal.record, &row.to, "forward-source").and_then(|source| {
                let copy = journal.live_transfer_proof(row)?;
                Some((source, copy))
            })
        } else {
            proofs_for_cleanup(&journal.record, row, journal.undo)
        };
        if let Some((remove, _)) = &proof {
            let step = if journal.undo {
                "reverse-cleanup"
            } else {
                "forward-cleanup"
            };
            journal.remember(&row.to, step, &remove.owner, &remove.digest);
        }
        if !journal.flush(report) {
            return;
        }
        #[cfg(test)]
        if journal.undo
            && let Some(inject) = BEFORE_REVERSE_COPY_CLEANUP.with(|hook| hook.borrow_mut().take())
        {
            inject();
        }
        if journal.undo && locks.mode == GateLocking::Gate {
            let safe = check_final_groups(
                setup.library,
                setup.other_library,
                &group_revisions,
                setup.skip_oversized,
            )
            .is_ok()
                && std::iter::once(setup.library)
                    .chain(setup.other_library)
                    .all(|root| {
                        let listed =
                            runs::list_library_with_size_policy(root, setup.skip_oversized);
                        listed.complete && runs::named_in(&listed, &row.from).is_empty()
                    });
            if !safe {
                journal.conflict(&row.from);
                report.leftovers.push(Failure {
                    path: row.from.clone(),
                    why: "A current listing may still name the old copy. Both copies are kept."
                        .into(),
                });
                journal.flush(report);
                return;
            }
        }
        let removed = proof
            .ok_or_else(|| io::Error::other("Neither copy can be released without proof."))
            .and_then(|(remove, keep)| {
                remove_copy(files, &row.from, &remove, &row.to, &keep, journal)
            });
        if let Err(error) = removed {
            journal.conflict(&row.from);
            report.leftovers.push(Failure {
                path: row.from.clone(),
                why: format!("the file changed while it was being moved or the old copy could not be removed: {error}"),
            });
            if !journal.flush(report) {
                return;
            }
        } else {
            membership[i] = Some(Via::Renamed);
            group_revisions.retain(|(path, _)| !same_path(path, &row.from));
            if !journal.flush(report) {
                return;
            }
        }
    }
    let mut visited = BTreeSet::new();
    for &i in &moved_rows {
        let pair = (rows[i].from.clone(), rows[i].to.clone());
        if rows[i].with.is_some() {
            report.carried.push(pair);
        } else {
            report.moved.push(pair);
        }
    }

    // Folders the move left empty: those, and what they were inside while that is allowed. A
    // folder that holds anything is left, because `remove_dir` refuses it.
    let mut candidates: Vec<PathBuf> = Vec::new();
    for &i in &moved_rows {
        if report
            .leftovers
            .iter()
            .any(|f| same_path(&f.path, &rows[i].from))
        {
            continue;
        }
        let mut at = rows[i].from.parent();
        while let Some(dir) = at {
            if !visited.insert(dir) || !(setup.removable)(dir) {
                break;
            }
            if !candidates.iter().any(|c| same_path(c, dir)) {
                candidates.push(dir.to_path_buf());
            }
            at = dir.parent();
        }
    }
    candidates.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    if !journal.undo {
        journal.moved().emptied.clone_from(&candidates);
    }
    if !journal.flush(report) {
        return;
    }
    for dir in candidates {
        if source_folders.get(&dir).is_some_and(|owner| {
            crate::files::directory_identity(&dir)
                .as_ref()
                .is_ok_and(|current| current == owner)
                && (!journal.undo
                    || recorded_proof(&journal.record, &dir, "forward-folder-made")
                        .is_some_and(|proof| &proof.owner == owner))
        }) && files.remove_dir(&dir).is_ok()
        {
            report.emptied.push(dir);
        }
    }
    if !journal.undo {
        journal.moved().emptied.clone_from(&report.emptied);
    }
    if let Err(failure) = move_membership(setup, rows, &membership) {
        journal.conflict(&failure.path);
        report.not_put_back.push(failure);
    }
    for &i in &moved_rows {
        let row = &rows[i];
        let verified = match &row.resumed {
            Some(resume) if resume.original_copy => resume.back.is_at(&row.to),
            None if in_batch(row) && via[i] == Some(Via::Renamed) => batch_sources[i]
                .as_ref()
                .is_some_and(|proof| proof.is_at(&row.to)),
            _ => journal.live_transfer_proof(row).is_some(),
        };
        let exact_note = !journal.undo
            || !row.links
            || move_progress(&journal.record, &row.from, "forward-edit").is_none_or(|edit| {
                runs::digest_of(&row.to).as_deref() == Some(edit.sha256.as_str())
            });
        if !verified || !exact_note {
            journal.conflict(&row.to);
            report.not_put_back.push(Failure {
                path: row.to.clone(),
                why: "The final copy or its original link text cannot be verified.".into(),
            });
        }
    }
    if let Err(conflict) = check_group_revisions(&group_revisions) {
        journal.conflict(&conflict.path);
        report.not_put_back.push(conflict);
    }
    if journal.undo {
        retire_made_folders(journal, files, report);
    }
    journal.final_groups = Some(group_revisions);
    journal.flush(report);
}

fn retire_made_folders(journal: &mut Journal<'_>, files: &mut dyn Files, report: &mut Report) {
    let mut made: Vec<_> = receipted_move_folders(&journal.record)
        .map(|entry| (entry.path.clone(), entry.sha256.clone()))
        .collect();
    made.sort_by_key(|(path, _)| std::cmp::Reverse(path.components().count()));
    for (path, owner) in made {
        if missing(&path) {
            continue;
        }
        if !journal.flush(report) {
            return;
        }
        if crate::files::directory_identity(&path)
            .as_ref()
            .is_ok_and(|id| id == &owner)
        {
            match files.remove_dir(&path) {
                Ok(()) => report.emptied.push(path),
                Err(error) if error.kind() == io::ErrorKind::DirectoryNotEmpty => {}
                Err(error) => {
                    journal.conflict(&path);
                    report
                        .kept
                        .push((path, format!("the folder could not be removed. {error}")));
                }
            }
        } else {
            journal.conflict(&path);
            report.kept.push((
                path,
                "the folder no longer has the recorded identity".into(),
            ));
        }
    }
}

fn check_group_revisions(groups: &[(PathBuf, Proof)]) -> Result<(), Failure> {
    for (path, proof) in groups {
        if !proof.is_at(path) {
            return Err(Failure {
                path: path.clone(),
                why: "A group changed during the move. Its files are kept.".into(),
            });
        }
    }
    Ok(())
}

fn check_final_groups(
    library: &Path,
    other: Option<&Path>,
    groups: &[(PathBuf, Proof)],
    skip_oversized: bool,
) -> Result<(), Failure> {
    let fail = |why| Failure {
        path: library.to_path_buf(),
        why,
    };
    let current = move_library_files_with_policy(library, other, skip_oversized).map_err(fail)?;
    if current.len() != groups.len()
        || current
            .iter()
            .any(|path| !groups.iter().any(|(saved, _)| same_path(saved, path)))
    {
        return Err(fail(MEMBERSHIP_CHANGED.into()));
    }
    check_group_revisions(groups)
}

fn check_returned_listings(
    library: &Path,
    record: &Record,
    moved: &Moved,
    returned: &[(PathBuf, PathBuf)],
    groups: &[(PathBuf, Proof)],
    skip_oversized: bool,
) -> Result<(), Failure> {
    let returned_notes = moved.files.iter().enumerate().filter(|(_, file)| {
        file.kind == FileKind::Note
            && returned
                .iter()
                .any(|(forward, _)| same_path(forward, &file.to))
    });
    let mut returned_notes = returned_notes.peekable();
    if returned_notes.peek().is_none() {
        return Ok(());
    }
    let listings: Vec<_> = std::iter::once(library)
        .chain(moved.library_from.as_deref())
        .map(|root| runs::list_library_with_size_policy(root, skip_oversized))
        .collect();
    if listings.iter().any(|listing| !listing.complete) {
        return Err(Failure {
            path: library.to_path_buf(),
            why: "The returned notes' listings could not be checked in full.".into(),
        });
    }
    for (i, file) in returned_notes {
        let named_at_home: Vec<_> = listings
            .iter()
            .flat_map(|list| runs::named_in(list, &file.from))
            .collect();
        let stale = listings
            .iter()
            .any(|list| !runs::named_in(list, &file.to).is_empty());
        let missing = moved
            .changes
            .iter()
            .filter(|change| change.row == Some(i) && change.edit.kind == ChangeKind::Note)
            .any(|change| {
                let returned_group = returned
                    .iter()
                    .find(|(at, _)| same_path(at, &change.file))
                    .map(|(_, back)| back);
                let rolled_back_group = moved
                    .files
                    .iter()
                    .find(|group| {
                        group.kind == FileKind::Library
                            && same_path(&group.to, &change.file)
                            && recorded_proof(record, &group.to, "forward-rollback-return")
                                .is_some_and(|proof| {
                                    groups.iter().any(|(path, current)| {
                                        same_path(path, &group.from) && current == &proof
                                    })
                                })
                    })
                    .map(|group| &group.from);
                let group = returned_group.or(rolled_back_group).unwrap_or(&change.file);
                !named_at_home.iter().any(|line| {
                    same_path(&line.file, group)
                        && sections_eq(&line.sections, &change.edit.sections)
                })
            });
        if stale || missing {
            return Err(Failure {
                path: file.from.clone(),
                why: "A group does not list this returned note at its original path.".into(),
            });
        }
    }
    Ok(())
}

fn move_group_revisions(
    setup: &Setup<'_>,
    rows: &[ExecRow],
    via: &[Option<Via>],
    journal: &Journal<'_>,
) -> Result<Vec<(PathBuf, Proof)>, Failure> {
    let mut groups = setup.reviewed_groups.clone();
    let mut is_library_group = library_group_test(setup);
    for (row, how) in rows.iter().zip(via) {
        let Some(how) = how else { continue };
        if *how == Via::Renamed {
            groups.retain(|(path, _)| !same_path(path, &row.from));
        }
        if is_library_group(&row.to) {
            let proof = row
                .resumed
                .as_ref()
                .map(|resume| resume.back.clone())
                .or_else(|| journal.live_transfer_proof(row))
                .ok_or_else(|| Failure {
                    path: row.to.clone(),
                    why: "The transferred group's identity cannot be proved.".into(),
                })?;
            groups.retain(|(path, _)| !same_path(path, &row.to));
            groups.push((row.to.clone(), proof));
        }
    }
    check_group_revisions(&groups)?;
    Ok(groups)
}

fn proofs_for_cleanup(record: &Record, row: &ExecRow, undo: bool) -> Option<(Proof, Proof)> {
    let source = if let Some(resume) = &row.resumed {
        resume.source.clone()?
    } else {
        recorded_proof(
            record,
            &row.to,
            if undo {
                "reverse-source"
            } else {
                "forward-source"
            },
        )?
    };
    let survivor = match &row.resumed {
        Some(resume) if resume.original_copy => resume.back.clone(),
        _ => transferred_proof(record, &row.from, &row.to, undo)?.1,
    };
    Some((source, survivor))
}

fn remove_copy(
    files: &mut dyn Files,
    remove: &Path,
    removed: &Proof,
    keep: &Path,
    kept: &Proof,
    journal: &Journal<'_>,
) -> io::Result<()> {
    journal.targets.check_parents(remove, keep)?;
    let survivor = crate::files::pin_surviving_copy(keep)?;
    if crate::files::identity(&survivor)? != kept.owner || !kept.is_at(keep) {
        return Err(io::Error::other(
            "The surviving copy changed or is missing.",
        ));
    }
    if journal.legacy_hooks {
        // The old create-dir hook cannot leave a pending-sync receipt. An ancestor
        // that now exists may be from an earlier attempt whose parent sync failed.
        let parent = journal.targets.checked_parent(keep)?;
        let name = keep.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        crate::files::sync_move_copy(&survivor, &parent.join(name))?;
        for ancestor in parent.ancestors().skip(1) {
            crate::files::sync_move_directory(ancestor)?;
        }
        if !removed.is_at(remove) || !kept.is_at(keep) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        journal.targets.check_parents(remove, keep)?;
        let parent = journal.targets.checked_parent(remove)?;
        files.remove_file(remove)?;
        return crate::files::sync_move_directory(parent);
    }
    crate::files::sync_move_copy(&survivor, keep)?;
    files.remove_move_copy(remove, &|file, bytes| {
        crate::files::identity(file)
            .as_ref()
            .is_ok_and(|id| id == &removed.owner)
            && crate::update::sha256_hex(bytes) == removed.digest
            && crate::files::identity(&survivor)
                .as_ref()
                .is_ok_and(|id| id == &kept.owner)
            && kept.is_at(keep)
            && journal.targets.check_parents(remove, keep).is_ok()
    })
}

fn publish_move_edit(
    journal: &mut Journal,
    report: &mut Report,
    path: &Path,
    before: &Proof,
    text: &str,
    digest: &str,
    step: &str,
) -> Result<(), String> {
    let targets = journal.targets;
    targets
        .replace(
            path,
            text.as_bytes(),
            |target| {
                if before.is_at(target) {
                    Ok(())
                } else {
                    Err(io::ErrorKind::InvalidData.into())
                }
            },
            |staged| {
                journal.remember(path, step, &crate::files::identity(staged)?, digest);
                if journal.flush(report) {
                    #[cfg(test)]
                    if STOP_AFTER_MOVE_EDIT_CHECKPOINT
                        .with(|slot| slot.borrow().as_deref() == Some(path))
                    {
                        report.close_error =
                            Some("Interrupted after publishing the edit checkpoint.".into());
                        return Err(io::Error::other("Interrupted edit publication."));
                    }
                    Ok(())
                } else {
                    Err(io::Error::other(
                        "The edit's ownership checkpoint was refused.",
                    ))
                }
            },
        )
        .map_err(|error| error.to_string())
}

/// Persist both directory entries before the journal can report a completed rename.
fn sync_renamed_row(
    row: &ExecRow,
    journal: &Journal<'_>,
    report: &mut Report,
) -> Result<(), String> {
    let sync = || -> io::Result<()> {
        let mut before = journal.targets.checked_parent(&row.from)?;
        let after = journal.targets.checked_parent(&row.to)?;
        if journal.undo && row.resumed.is_some() {
            // A previous Undo may have removed several nested, receipted folders before closing.
            let mut spelled = row.from.parent().ok_or(io::ErrorKind::InvalidInput)?;
            while missing(before)
                && recorded_proof(&journal.record, spelled, "forward-folder-made").is_some()
            {
                before = before.parent().ok_or(io::ErrorKind::InvalidInput)?;
                spelled = spelled.parent().ok_or(io::ErrorKind::InvalidInput)?;
            }
        }
        crate::files::sync_move_directory(after)?;
        if before != after {
            crate::files::sync_move_directory(before)?;
        }
        Ok(())
    };
    sync().map_err(|error| {
        let why = error.to_string();
        report.close_error = Some(why.clone());
        why
    })
}

fn review_transfer_source(row: &ExecRow) -> Option<Proof> {
    Proof::read(&row.from).filter(|source| {
        source.digest.eq_ignore_ascii_case(&row.sha256)
            && row
                .reviewed_source
                .as_ref()
                .is_none_or(|reviewed| source == reviewed)
    })
}

/// Moves one file: a rename, or across a volume a copy that is read back and compared. The
/// source of a copy is removed by the caller once the library says where the file is.
fn move_one(
    row: &ExecRow,
    source: &Proof,
    files: &mut dyn Files,
    journal: &mut Journal,
    report: &mut Report,
    batch: bool,
) -> Result<Via, String> {
    if std::fs::symlink_metadata(&row.to).is_ok() {
        return Err("there is already a file called this".to_string());
    }
    if !source.is_at(&row.from) {
        return Err("the file changed after its transfer intent".into());
    }
    journal
        .targets
        .check_parents(&row.from, &row.to)
        .map_err(|e| e.to_string())?;
    match files.rename_new(&row.from, &row.to) {
        Ok(()) if source.is_at(&row.to) && missing(&row.from) => {
            if !batch {
                sync_renamed_row(row, journal, report)?;
            }
            Ok(Via::Renamed)
        }
        Ok(()) => Err("the renamed file could not be verified".into()),
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
            let bytes = files.read(&row.from).map_err(|e| e.to_string())?;
            if crate::update::sha256_hex(&bytes) != source.digest || !source.is_at(&row.from) {
                return Err("it has changed since the plan was made".to_string());
            }
            let step = if journal.undo {
                "reverse-copy-owner"
            } else {
                "forward-copy-owner"
            };
            journal
                .targets
                .check_parents(&row.from, &row.to)
                .map_err(|e| e.to_string())?;
            if journal.legacy_hooks {
                let marker = if journal.undo {
                    "reverse-copy-digest"
                } else {
                    "forward-copy-digest"
                };
                journal.remember(&row.to, marker, &source.digest, &source.digest);
                if !journal.flush(report) {
                    return Err("The legacy copy checkpoint was refused.".into());
                }
                journal
                    .targets
                    .check_parents(&row.from, &row.to)
                    .map_err(|e| e.to_string())?;
                let (stage, checkpoint) =
                    journal.stage_observer(&row.to, step, &source.digest, None);
                let (created, _) =
                    crate::files::with_replace_receipt(&row.to, &source.digest, checkpoint, || {
                        files.create_new(&row.to, &bytes)
                    });
                if !stage.finish(journal, report) {
                    return Err("The legacy copy checkpoint was refused.".into());
                }
                created.map_err(|e| e.to_string())?;
                journal
                    .targets
                    .check_parents(&row.from, &row.to)
                    .map_err(|e| e.to_string())?;
                if let Some(copy) = recorded_proof(&journal.record, &row.to, step) {
                    return if copy.is_at(&row.to) {
                        Ok(Via::Copied)
                    } else {
                        Err("The staged copy no longer has its recorded identity.".into())
                    };
                }
                if let Some(copy) = Proof::read(&row.to).filter(|copy| copy.digest == source.digest)
                {
                    journal.legacy_copies.insert(row.to.clone(), copy);
                    return Ok(Via::DigestCopy);
                }
                return Err("The legacy copy could not be verified and was kept.".into());
            } else {
                files
                    .create_move_copy(&row.to, &bytes, &mut |file| {
                        journal.remember(
                            &row.to,
                            step,
                            &crate::files::identity(file)?,
                            &source.digest,
                        );
                        if journal.flush(report) {
                            journal.targets.check_parents(&row.from, &row.to)
                        } else {
                            Err(io::Error::other(
                                "The copy's ownership checkpoint was refused.",
                            ))
                        }
                    })
                    .map_err(|e| e.to_string())?;
            }
            if recorded_proof(&journal.record, &row.to, step)
                .is_some_and(|proof| proof.is_at(&row.to))
            {
                Ok(Via::Copied)
            } else {
                Err("the copy could not be verified and was kept".into())
            }
        }
        Err(e) => Err(e.to_string()),
    }
}

/// A library file was refused: the ones written are written back, exactly as they were, and then
/// every file is put back, except those a library file that could not be written back still
/// names. What stays is in `report.moved` and `report.not_put_back`.
fn rollback<'a>(
    transfers: impl Iterator<Item = (&'a ExecRow, &'a Option<Via>)> + Clone,
    applied: &[&Job],
    gate: &mut dyn MoveGate,
    files: &mut dyn Files,
    journal: &mut Journal,
    report: &mut Report,
    locks: &mut MoveLocks<'_>,
) {
    let mut stuck: BTreeSet<usize> = BTreeSet::new();
    for job in applied.iter().rev() {
        let (before_step, after_step) = if journal.undo {
            ("reverse-edit-before-owner", "reverse-edit-owner")
        } else {
            ("forward-edit-before-owner", "forward-edit-owner")
        };
        let Some(after) = recorded_proof(&journal.record, &job.at, after_step) else {
            journal.conflict(&job.at);
            stuck.extend(job.planned.rows.iter().copied());
            continue;
        };
        if !journal.flush(report) {
            return;
        }
        if !after.is_at(&job.at) {
            journal.conflict(&job.at);
            report.not_put_back.push(Failure {
                path: job.at.clone(),
                why: "Its rewritten bytes or identity changed.".into(),
            });
            stuck.extend(job.planned.rows.iter().copied());
            continue;
        }
        let reverse: Vec<Edit> = job
            .planned
            .edits
            .iter()
            .map(|e| Edit {
                kind: e.kind,
                sections: e.sections.clone(),
                before: e.after.clone(),
                after: e.before.clone(),
            })
            .collect();
        let expect = Expected {
            entries: Vec::new(),
            home: None,
            exact: Some(job.text.clone()),
        };
        let old_digest = crate::update::sha256_hex(job.text.as_bytes());
        let prior = recorded_proof(&journal.record, &job.at, before_step);
        let (stage, staged) =
            journal.stage_observer(&job.at, before_step, &old_digest, Some(&after));
        let mut publish = || {
            publish_move_edit(
                journal,
                report,
                &job.at,
                &after,
                &job.text,
                &old_digest,
                before_step,
            )
        };
        let back = locks.call(|| {
            crate::files::with_replace_receipt(&job.at, &old_digest, staged, || match &job.note {
                Some((new, _)) => {
                    gate.rewrite_with_publication(&job.at, new, &job.text, &mut publish)
                }
                None => gate.edit_with_publication(
                    &job.at,
                    &job.planned.base,
                    &reverse,
                    &expect,
                    &mut publish,
                ),
            })
        });
        if !stage.finish(journal, report) {
            return;
        }
        let (back, receipt) = match back {
            Ok(result) => result,
            Err(error) => {
                report.close_error = Some(error.to_string());
                return;
            }
        };
        if report.close_error.is_some() {
            return;
        }
        let original = recorded_proof(&journal.record, &job.at, before_step)
            .filter(|proof| Some(proof) != prior.as_ref())
            .unwrap_or_else(|| Proof {
                owner: receipt.unwrap_or_else(|| after.owner.clone()),
                digest: old_digest,
            });
        if let Err(why) = back.and_then(|()| {
            original
                .is_at(&job.at)
                .then_some(())
                .ok_or("The original file could not be verified.".into())
        }) {
            journal.conflict(&job.at);
            report.not_put_back.push(Failure {
                path: job.at.clone(),
                why: format!("its lines could not be written back: {why}"),
            });
            stuck.extend(job.planned.rows.iter().copied());
        } else {
            journal.remember(&job.at, before_step, &original.owner, &original.digest);
        }
        if !journal.flush(report) {
            return;
        }
    }
    // A note that stays where it went keeps the files it carried beside it.
    let with_stuck: Vec<usize> = transfers
        .clone()
        .enumerate()
        .filter_map(|(i, (row, _))| row.with.is_some_and(|k| stuck.contains(&k)).then_some(i))
        .collect();
    stuck.extend(with_stuck);
    for (i, (row, &how)) in transfers.enumerate() {
        let Some(how) = how else { continue };
        if stuck.contains(&i) {
            report.not_put_back.push(Failure {
                path: row.to.clone(),
                why: "a library file still names it there".to_string(),
            });
            report.moved.push((row.from.clone(), row.to.clone()));
            continue;
        }
        if row.resumed.is_some() {
            report.moved.push((row.from.clone(), row.to.clone()));
            continue;
        }
        if !journal.flush(report) {
            return;
        }
        let back = match how {
            Via::Renamed => {
                if let Some((_, proof)) =
                    transferred_proof(&journal.record, &row.from, &row.to, journal.undo)
                {
                    let step = if journal.undo {
                        "reverse-rollback-return"
                    } else {
                        "forward-rollback-return"
                    };
                    journal.remember(&row.to, step, &proof.owner, &proof.digest);
                    if !journal.flush(report) {
                        return;
                    }
                    if !proof.is_at(&row.to) {
                        journal.conflict(&row.to);
                        report.not_put_back.push(Failure {
                            path: row.to.clone(),
                            why: "The file changed before its rollback rename.".into(),
                        });
                        report.moved.push((row.from.clone(), row.to.clone()));
                        continue;
                    }
                    journal
                        .targets
                        .check_parents(&row.to, &row.from)
                        .and_then(|()| files.rename_new(&row.to, &row.from))
                        .map_err(|e| e.to_string())
                        .and_then(|()| {
                            if proof.is_at(&row.from) {
                                sync_renamed_row(row, journal, report)
                            } else {
                                Err("The returned file could not be verified.".into())
                            }
                        })
                } else {
                    Err("The moved file's identity or bytes changed.".into())
                }
            }
            Via::Copied => proofs_for_cleanup(&journal.record, row, journal.undo)
                .ok_or_else(|| "The original and copy could not both be verified.".to_string())
                .and_then(|(source, copy)| {
                    remove_copy(files, &row.to, &copy, &row.from, &source, journal)
                        .map_err(|e| e.to_string())
                }),
            Via::DigestCopy => {
                Err("the legacy copy has no creator identity, so both copies are kept".into())
            }
        };
        if report.close_error.is_some() {
            return;
        }
        match back {
            Ok(()) => {
                if how == Via::Copied {
                    journal.clear_transfer(&row.to);
                }
                report.put_back.push(row.from.clone());
            }
            Err(why) => {
                journal.conflict(&row.to);
                report.not_put_back.push(Failure {
                    path: row.to.clone(),
                    why: format!("it could not be put back: {why}"),
                });
                report.moved.push((row.from.clone(), row.to.clone()));
            }
        }
        if !journal.flush(report) {
            return;
        }
    }
}

// ---- refusing before the first file moves -------------------------------------------------------

/// Reads the complete listing, within the library's usual byte limit. A listing that
/// cannot be read in full may still hold links to the notes being moved, so it is refused.
fn read_library(path: &Path) -> Result<String, String> {
    let bytes = crate::files::read_bounded(path, library::MAX_FILE_BYTES)
        .map_err(|e| format!("{} could not be read: {e}.", shown(path)))?;
    String::from_utf8(bytes).map_err(|_| {
        format!(
            "{} is not saved as UTF-8, so its lines could not be rewritten. Save it as UTF-8, \
             then move the notes.",
            shown(path)
        )
    })
}

/// Enumerates every candidate in both folders a move can touch, refusing a partial list.
/// A folder that is still to be made is empty. A non-directory Markdown entry is read
/// by preflight, which can report a special, unreadable or oversized file by name.
fn move_library_files(library: &Path, other: Option<&Path>) -> Result<Vec<PathBuf>, String> {
    move_library_files_with_policy(library, other, false)
}

fn move_library_files_with_policy(
    library: &Path,
    other: Option<&Path>,
    skip_oversized: bool,
) -> Result<Vec<PathBuf>, String> {
    let mut all = Vec::new();
    for dir in std::iter::once(library).chain(other) {
        let failed = |e| format!("{} could not be listed: {e}.", shown(dir));
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(failed(e)),
        };
        let start = all.len();
        for entry in entries {
            let entry = entry.map_err(failed)?;
            let path = entry.path();
            if has_extension(&path, &["md"])
                && !entry.file_type().map_err(failed)?.is_dir()
                && !(skip_oversized && oversized_library_file(&path))
            {
                if all.len() - start == LIBRARY_FILES_MAX {
                    return Err(format!(
                        "{} has too many Markdown files to check every listing.",
                        shown(dir)
                    ));
                }
                all.push(path);
            }
        }
        all[start..].sort();
    }
    Ok(all)
}

fn lock_move_libraries(
    library: &Path,
    other: Option<&Path>,
) -> io::Result<Vec<library::LibraryLock>> {
    if let Some(other) = other {
        check_move_case(library, other, "library folders").map_err(io::Error::other)?;
    }
    let mut dirs: Vec<_> = std::iter::once(library).chain(other).map(canon).collect();
    dirs.sort();
    dirs.dedup();
    dirs.iter()
        .map(|dir| library::LibraryLock::for_move(dir))
        .collect()
}

/// A .done log and its record travel together. Reserve both names of each
/// history. Exclusive account admission already excludes all run writers.
fn lock_histories<'a>(
    files: impl Iterator<Item = (&'a Path, &'a Path)>,
    proved_log_at_home: impl Fn(&Path) -> bool,
    history: &runs::RunHistoryLock,
) -> Result<Vec<runs::RunLock>, String> {
    let files: Vec<_> = files.collect();
    for (from, to) in files
        .iter()
        .filter(|(from, _)| has_extension(from, &["done"]))
    {
        if !files.iter().any(|(other, dest)| {
            same_path(other, &from.with_extension("json"))
                && same_path(dest, &to.with_extension("json"))
        }) {
            return Err(format!("{} must move with its run record.", shown(from)));
        }
    }
    let mut names: Vec<_> = files
        .iter()
        .flat_map(|(from, to)| [from.with_extension("json"), to.with_extension("json")])
        .collect();
    names.sort();
    names.dedup_by(|a, b| same_path(a, b));
    let mut locks = Vec::new();
    for path in &names {
        let refused = |error| format!("Could not lock {}: {error}", shown(path));
        if history.is_exclusive() {
            runs::RunLock::check_for_write(path).map_err(refused)?;
        } else {
            locks.push(runs::RunLock::for_write_admitted(path, history).map_err(refused)?);
        }
    }
    for record in &names {
        let log = record.with_extension("done");
        if !missing(&log)
            && !files
                .iter()
                .any(|(from, to)| same_path(from, &log) || same_path(&log, to))
            && !proved_log_at_home(&log)
        {
            return Err(format!("{} must move with its run record.", shown(&log)));
        }
        if missing(record) {
            continue;
        }
        let library = record
            .parent()
            .and_then(Path::parent)
            .unwrap_or(Path::new(""));
        if !runs::load(record, library).is_some_and(|record| {
            matches!(record.state, State::Done | State::Stopped | State::Undone)
        }) {
            return Err(format!("{} is active or unresolved.", shown(record)));
        }
    }
    Ok(locks)
}

const MEMBERSHIP_CHANGED: &str =
    "The library's group files changed during the move. Review it again.";
const POLICY_OUTSIDE: &str = "it came from outside the library, and undo writes nothing there";
const POLICY_LEGACY_FOLDER: &str = "the original disk hook supplied no directory ownership receipt";
const POLICY_UNOWNED_FOLDER: &str = "the planned directory has no ownership receipt";

fn check_move_case(from: &Path, to: &Path, what: &str) -> Result<(), String> {
    check_resolved_move_case(from, to, what, || (canon(from), canon(to)))
}

fn check_resolved_move_case(
    from: &Path,
    to: &Path,
    what: &str,
    resolved: impl FnOnce() -> (PathBuf, PathBuf),
) -> Result<(), String> {
    fn differs_only_in_case(from: &Path, to: &Path) -> bool {
        from != to
            && from.components().zip(to.components()).all(|(a, b)| {
                let (a, b) = (a.as_os_str(), b.as_os_str());
                if a == b {
                    return true;
                }
                if a.is_ascii() && b.is_ascii() {
                    return a.eq_ignore_ascii_case(b);
                }
                a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
            })
            && from.components().count() == to.components().count()
    }
    if differs_only_in_case(from, to) || {
        let (f, t) = resolved();
        differs_only_in_case(&f, &t)
    } {
        return Err(format!(
            "Cannot move between {what} that differ only in letter case: {} and {}.",
            shown(from),
            shown(to),
        ));
    }
    Ok(())
}

fn legacy_case_review(record: &Record, library: &Path) -> Option<LegacyMoveReview> {
    let moved = record.moved.as_ref()?;
    let mut review = LegacyMoveReview::default();
    let why = |from: &Path, to: &Path| {
        format!(
            "This version 1 move needs manual recovery. {} and {} differ only in letter case, and Undo cannot safely distinguish them. Both paths are kept.",
            from.display(),
            to.display(),
        )
    };
    if let Some(from) = &moved.library_from
        && check_move_case(from, library, "library folders").is_err()
    {
        review
            .conflicts
            .push((library.to_path_buf(), why(from, library)));
    }
    for file in &moved.files {
        if check_move_case(&file.from, &file.to, "file paths").is_err() {
            review.files.push(LegacyMoveFile {
                from: file.from.clone(),
                to: file.to.clone(),
                expected_sha256: file.sha256.clone(),
                current_sha256: None,
            });
            review
                .conflicts
                .push((file.to.clone(), why(&file.from, &file.to)));
        }
    }
    (!review.conflicts.is_empty()).then_some(review)
}

fn oversized_library_file(path: &Path) -> bool {
    std::fs::metadata(path)
        .is_ok_and(|meta| meta.is_file() && meta.len() > library::MAX_FILE_BYTES as u64)
}

fn library_group_test<'a>(setup: &Setup<'_>) -> impl FnMut(&'a Path) -> bool + use<'a> {
    let roots: Vec<_> = std::iter::once(setup.library)
        .chain(setup.other_library)
        .map(canon)
        .collect();
    let skip_oversized = setup.skip_oversized;
    let mut parents = BTreeMap::new();
    move |path| {
        has_extension(path, &["md"])
            && path.parent().is_some_and(|parent| {
                *parents.entry(parent).or_insert_with(|| {
                    let parent = canon(parent);
                    roots.iter().any(|root| same_path(&parent, root))
                })
            })
            && !(skip_oversized && oversized_library_file(path))
    }
}

/// Under the library locks, account for the files the move itself relocated. An independent
/// writer may still create a group, in which case the move must roll back rather than leave
/// its links at the old location.
fn move_membership(
    setup: &Setup<'_>,
    rows: &[ExecRow],
    via: &[Option<Via>],
) -> Result<(), Failure> {
    let mut expected = setup.library_files.clone();
    let mut is_library_group = library_group_test(setup);
    for (row, via) in rows.iter().zip(via) {
        if *via == Some(Via::Renamed) {
            expected.retain(|path| !same_path(path, &row.from));
        }
        if via.is_some() && is_library_group(&row.to) {
            expected.push(row.to.clone());
        }
    }
    let names = |files: Vec<PathBuf>| {
        let mut files: Vec<_> = files
            .iter()
            .map(|p| {
                p.parent()
                    .zip(p.file_name())
                    .map_or_else(|| p.clone(), |(dir, name)| canon(dir).join(name))
            })
            .collect();
        files.sort();
        files.dedup_by(|a, b| same_path(a, b));
        files
    };
    let fail = |why| Failure {
        path: setup.library.to_path_buf(),
        why,
    };
    let found =
        move_library_files_with_policy(setup.library, setup.other_library, setup.skip_oversized)
            .map_err(fail)?;
    if names(found) != names(expected) {
        return Err(fail(MEMBERSHIP_CHANGED.to_string()));
    }
    Ok(())
}

fn new_group_references_move(setup: &Setup<'_>, rows: &[ExecRow], via: &[Option<Via>]) -> bool {
    let active: Vec<_> = rows
        .iter()
        .zip(via)
        .filter_map(|(row, via)| via.is_some().then_some(row))
        .collect();
    std::iter::once(setup.library)
        .chain(setup.other_library)
        .any(|root| {
            let listed = runs::list_library_with_size_policy(root, setup.skip_oversized);
            !listed.complete
                || active.iter().any(|row| {
                    runs::named_in(&listed, &row.to).iter().any(|entry| {
                        !setup
                            .library_files
                            .iter()
                            .any(|path| same_path(path, &entry.file))
                            && !active.iter().any(|row| same_path(&row.to, &entry.file))
                    })
                })
        })
}

/// Everything that can be refused, refused before the first file moves (the audit's lesson, as
/// `plan_preflight` has it for a split): the folders are what the plan says, every file is still
/// the one it was made from, every destination is free and inside the library or the group's
/// folder, no library file involved is open with unsaved changes, and every library file would
/// read back, in the lines it needs, as the notes it lists. `Err` is the reason, as a card says
/// it.
pub fn preflight(req: &Request, gate: &mut dyn MoveGate) -> Result<(), String> {
    preflight_files(req, gate, None, true).map(|_| ())
}

/// The exact bytes of one group captured by an application's bounded library scan.
/// Retains the byte order mark, while the parser reads the group body.
pub struct CheckedGroup<'a> {
    file: &'a Path,
    text: &'a str,
}

impl<'a> CheckedGroup<'a> {
    /// Checks the byte cap, UTF-8 and the complete listing before keeping a scan result.
    pub fn from_bytes(file: &'a Path, bytes: &'a [u8]) -> Result<Self, String> {
        if bytes.len() > library::MAX_FILE_BYTES {
            return Err(format!("{} exceeds the library file limit.", shown(file)));
        }
        let text = std::str::from_utf8(bytes).map_err(|e| format!("{}: {e}", shown(file)))?;
        library::parse_checked(library_body(text), file.parent().unwrap_or(Path::new("")))?;
        Ok(Self { file, text })
    }
}

/// [`preflight`] using group revisions already captured by the caller. The complete
/// group membership must still match. The listing checks use the captured bytes.
pub fn preflight_with_groups(
    req: &Request,
    gate: &mut dyn MoveGate,
    groups: &[CheckedGroup<'_>],
) -> Result<(), String> {
    preflight_files(req, gate, Some(groups), false).map(|_| ())
}

fn preflight_files(
    req: &Request,
    gate: &mut dyn MoveGate,
    groups: Option<&[CheckedGroup<'_>]>,
    skip_oversized: bool,
) -> Result<MovePreflight, String> {
    let library = &req.library;
    if library.as_os_str().is_empty() || !library.is_absolute() {
        return Err("there is no library folder to move the notes within.".to_string());
    }
    if req.rows.is_empty() {
        return Err("nothing is ticked.".to_string());
    }
    let mut home = PathBuf::new();
    match req.start {
        Start::Group | Start::Headings => {
            let Some(group) = &req.group else {
                return Err("the plan names no group.".to_string());
            };
            home = group.home.clone();
            let (h, l) = (canon(&home), canon(library));
            if home.as_os_str().is_empty() || has_parent_dir(&home) || l.starts_with(&h) {
                return Err(format!(
                    "{} is the library folder or holds it, so the notes would be library files.",
                    shown(&home)
                ));
            }
            if req.from_library.is_some() {
                return Err("a group's notes do not move from another library.".to_string());
            }
        }
        Start::Library => {
            let Some(from) = &req.from_library else {
                return Err("the plan does not say which folder the library leaves.".to_string());
            };
            check_move_case(from, library, "library folders")?;
            let (f, l) = (canon(from), canon(library));
            if !from.is_absolute() || !from.is_dir() {
                return Err(format!("{} is not a folder.", from.display()));
            }
            if f.starts_with(&l) || l.starts_with(&f) {
                return Err(
                    "the two library folders are one, or one is inside the other.".to_string(),
                );
            }
        }
    }
    let library_root = crate::paths::canonical_parent_join(library).map_err(|e| e.to_string())?;
    let home_root = (!home.as_os_str().is_empty())
        .then(|| crate::paths::canonical_parent_join(&home))
        .transpose()
        .map_err(|e| e.to_string())?;
    let old_root = req
        .from_library
        .as_deref()
        .map(crate::paths::canonical_parent_join)
        .transpose()
        .map_err(|e| e.to_string())?;
    let source_parent = |path: &Path, parent: PathBuf, outside: bool| -> Result<PathBuf, String> {
        let allowed = old_root.as_ref().map_or_else(
            || outside || move_parent_inside(&parent, &library_root, home_root.as_deref()),
            |old| parent.starts_with(old),
        );
        if !path.is_absolute() || has_parent_dir(path) || !allowed {
            return Err(format!(
                "{} is outside the move's source folders. Review the move again.",
                shown(path)
            ));
        }
        Ok(parent)
    };
    let mut parents = MoveParents::new();
    let mut parent_cache = BTreeMap::new();
    let mut resolve_parent = |path: &Path| -> Result<PathBuf, String> {
        if let Some(parent) = path.parent()
            && let Some(resolved) = parent_cache.get(parent)
        {
            return Ok(PathBuf::clone(resolved));
        }
        let resolved = move_parent(path)?;
        if let Some(parent) = path.parent() {
            parent_cache.insert(parent.to_path_buf(), resolved.clone());
        }
        Ok(resolved)
    };
    let mut blockers = BTreeMap::new();
    let mut blocker = |path: &Path| {
        let parent = path.parent()?;
        blockers
            .entry(parent.to_path_buf())
            .or_insert_with(|| in_the_way(parent))
            .clone()
    };
    let mut tos: Vec<&Path> = Vec::new();
    for row in &req.rows {
        let name = shown(&row.from);
        // First, because a path past the system's limit has no spelling the disk can be asked about,
        // so it would otherwise read as outside the library.
        if chars(&row.to) > PATH_MAX_CHARS {
            return Err(format!(
                "{name}: the new path would be {} characters long.",
                chars(&row.to)
            ));
        }
        let parent = destination_parent(
            &row.to,
            resolve_parent(&row.to)?,
            &library_root,
            home_root.as_deref(),
        )?;
        let source = source_parent(&row.from, resolve_parent(&row.from)?, row.outside)?;
        check_transfer_case(&row.from, &source, &row.to, &parent)?;
        let in_library = parent == library_root;
        let source_in_library = source == library_root;
        parents.insert(row.to.clone(), parent);
        parents.insert(row.from.clone(), source);
        match row.kind {
            FileKind::Note if in_library => {
                return Err(format!("{name} would be a library file, not a note."));
            }
            FileKind::Note if source_in_library && has_group_content(library, &row.from) => {
                return Err(format!(
                    "{name} is a library file of its own, so it is not moved as a note."
                ));
            }
            FileKind::Library if !in_library => {
                return Err(format!(
                    "{name} is a library file and belongs in the library folder."
                ));
            }
            FileKind::Record if parents[&row.to] != library_root.join(runs::RUNS_DIR) => {
                return Err(format!(
                    "{name} is a record and belongs in the records' folder."
                ));
            }
            _ => {}
        }
        let same_name = row
            .from
            .file_name()
            .zip(row.to.file_name())
            .is_some_and(|(a, b)| same_path(Path::new(a), Path::new(b)));
        if !row.kind.fits(&row.to) || !row.kind.fits(&row.from) || !same_name {
            return Err(format!(
                "{name} would change its name, which a move never does."
            ));
        }
        match is_plain_file(&row.from) {
            Some(Err(v)) => return Err(format!("{name}: {}.", v.text())),
            Some(Ok(_)) => {}
            None => return Err(format!("{name} is not there.")),
        }
        if !runs::digest_of(&row.from).is_some_and(|d| d.eq_ignore_ascii_case(&row.sha256)) {
            return Err(format!(
                "{name} has changed since this plan was made. Open the plan again."
            ));
        }
        if std::fs::symlink_metadata(&row.to).is_ok() || tos.iter().any(|t| same_path(t, &row.to)) {
            return Err(format!(
                "{name}: there is already a file called this in {}.",
                row.to.parent().map(shown).unwrap_or_default()
            ));
        }
        if let Some(blocker) = blocker(&row.to) {
            return Err(format!(
                "{blocker} is a file where a folder of {name} would go."
            ));
        }
        tos.push(&row.to);
        gate.free(&row.from)?;
        // The files the note carries, under the same rules (D-091).
        for c in row.carry.iter().flat_map(|c| &c.files) {
            let what = shown(&c.from);
            if chars(&c.to) > PATH_MAX_CHARS {
                return Err(format!(
                    "{what}, which {name} carries: the new path would be {} characters long.",
                    chars(&c.to)
                ));
            }
            let parent = destination_parent(
                &c.to,
                resolve_parent(&c.to)?,
                &library_root,
                home_root.as_deref(),
            )?;
            let source = source_parent(&c.from, resolve_parent(&c.from)?, row.outside)?;
            check_transfer_case(&c.from, &source, &c.to, &parent)?;
            parents.insert(c.to.clone(), parent);
            parents.insert(c.from.clone(), source);
            let same_name = c
                .from
                .file_name()
                .zip(c.to.file_name())
                .is_some_and(|(a, b)| same_path(Path::new(a), Path::new(b)));
            if !FileKind::Carried.fits(&c.from) || !FileKind::Carried.fits(&c.to) || !same_name {
                return Err(format!(
                    "{what} would change its name, which a move never does."
                ));
            }
            match is_plain_file(&c.from) {
                Some(Err(v)) => return Err(format!("{what}: {}.", v.text())),
                Some(Ok(_)) => {}
                None => return Err(format!("{what} is not there.")),
            }
            if !runs::digest_of(&c.from).is_some_and(|d| d.eq_ignore_ascii_case(&c.sha256)) {
                return Err(format!(
                    "{what} has changed since this plan was made. Open the plan again."
                ));
            }
            if std::fs::symlink_metadata(&c.to).is_ok() || tos.iter().any(|t| same_path(t, &c.to)) {
                return Err(format!(
                    "{what}: there is already a file called this in {}.",
                    c.to.parent().map(shown).unwrap_or_default()
                ));
            }
            if let Some(blocker) = blocker(&c.to) {
                return Err(format!(
                    "{blocker} is a file where a folder of {what} would go."
                ));
            }
            tos.push(&c.to);
            gate.free(&c.from)?;
        }
    }
    // The dry run of every library file: the lines as the write will make them.
    let map = Mapping {
        pairs: req
            .rows
            .iter()
            .enumerate()
            .map(|(i, r)| (i, r.from.clone(), r.to.clone()))
            .collect(),
        dirs: req
            .from_library
            .as_ref()
            .map(|from| (from.clone(), library.clone())),
        exact: false,
    };
    let files =
        move_library_files_with_policy(library, req.from_library.as_deref(), skip_oversized)?;
    if groups.is_some_and(|groups| groups.len() != files.len()) {
        return Err(MEMBERSHIP_CHANGED.into());
    }
    for file in &files {
        let own = req.rows.iter().position(|r| same_path(&r.from, file));
        let at = own.map_or_else(|| file.clone(), |i| req.rows[i].to.clone());
        let read;
        let text = match groups {
            Some(groups) => {
                groups
                    .iter()
                    .find(|group| same_path(group.file, file))
                    .ok_or(MEMBERSHIP_CHANGED)?
                    .text
            }
            None => {
                read = read_library(file)?;
                &read
            }
        };
        let base_before = file.parent().unwrap_or(Path::new(""));
        let base_after = at.parent().unwrap_or(Path::new(""));
        let planned = plan_edits(text, base_before, base_after, &map, &[], own)
            .map_err(|why| format!("{}: {why}.", shown(file)))?;
        if planned.is_some() || own.is_some() {
            gate.free(file)?;
        }
    }
    Ok(MovePreflight { files, parents })
}

type MoveParents = std::collections::BTreeMap<PathBuf, PathBuf>;

struct MovePreflight {
    files: Vec<PathBuf>,
    parents: MoveParents,
}

fn move_parent(path: &Path) -> Result<PathBuf, String> {
    path.parent()
        .ok_or_else(|| format!("{} has no parent folder.", shown(path)))
        .and_then(|parent| crate::paths::canonical_parent_join(parent).map_err(|e| e.to_string()))
}

fn destination_parent(
    to: &Path,
    parent: PathBuf,
    library: &Path,
    home: Option<&Path>,
) -> Result<PathBuf, String> {
    if to.is_absolute() && !has_parent_dir(to) && move_parent_inside(&parent, library, home) {
        Ok(parent)
    } else {
        Err(format!(
            "{} is outside the library and the group's folder.",
            shown(to)
        ))
    }
}

fn check_transfer_case(
    from: &Path,
    source: &Path,
    to: &Path,
    destination: &Path,
) -> Result<(), String> {
    check_resolved_move_case(from, to, "file paths", || {
        (
            source.join(from.file_name().unwrap_or_default()),
            destination.join(to.file_name().unwrap_or_default()),
        )
    })
}

fn move_parent_inside(parent: &Path, library: &Path, home: Option<&Path>) -> bool {
    parent.starts_with(library) || home.is_some_and(|root| parent.starts_with(root))
}

// ---- a write -----------------------------------------------------------------------------------

/// Reserve the space for both directions before a move can publish anything. Progress
/// holds only fixed-width digests and a bounded number of rows per path. The variable
/// part is the forward line list. Count every line that could change even if only a
/// subset of the files transfers successfully. The execution checks the same inputs.
fn reserve_move_record(
    record: &Record,
    rows: &[ExecRow],
    groups: &[PathBuf],
    library: &Path,
) -> Result<Vec<(PathBuf, Proof)>, String> {
    let refused =
        || "The move has no room for all of its forward and Undo checkpoints.".to_string();
    let mut left = (runs::MOVE_RECORD_MAX as usize)
        .checked_sub(record.to_json(library).len().saturating_add(512))
        .ok_or_else(refused)?;
    let mut charge = |cost| {
        left = left.checked_sub(cost).ok_or_else(refused)?;
        Ok::<(), String>(())
    };
    let path_bytes = |path: &Path| esc(&stored(path, library)).len();
    let progress =
        |path: &Path, entries: usize| entries.saturating_mul(path_bytes(path).saturating_add(250));
    if let Some(moved) = &record.moved {
        for file in moved.files.iter().filter(|file| file.outside) {
            charge(progress(&file.to, 1))?;
        }
    }
    let mut parents = BTreeSet::new();
    let mut longest = 0;
    for row in rows {
        for path in [&row.from, &row.to] {
            charge(progress(path, 12))?;
            longest = longest.max(path.as_os_str().len());
            if let Some(parent) = path.parent() {
                parents.extend(parent.ancestors());
            }
        }
        if row.links
            && let Some(text) = links::note_text(&row.from)
        {
            let base = row.from.parent().unwrap_or(Path::new(""));
            let mut links = links::links(&text, base).into_iter().peekable();
            let mut end = 0;
            for line in text.split_inclusive('\n') {
                end += line.len();
                let mut replacements = 0usize;
                while let Some(link) = links.next_if(|link| link.start < end) {
                    replacements = replacements.saturating_add(
                        longest
                            .max(link.target.as_os_str().len())
                            .saturating_mul(24),
                    );
                }
                if replacements > 0 {
                    charge(
                        path_bytes(&row.to)
                            .saturating_add(240)
                            .saturating_add(esc(line).len().saturating_mul(2))
                            .saturating_add(replacements),
                    )?;
                }
            }
        }
    }
    for path in parents {
        charge(progress(path, 4))?;
    }
    charge(longest.saturating_mul(6).saturating_add(512))?;
    let row_identities: std::collections::HashSet<_> = rows
        .iter()
        .filter_map(|row| library::tree::file_identity(&row.from))
        .collect();
    let mut reviewed = Vec::new();
    for path in groups {
        charge(progress(path, 8))?;
        let text = read_library(path)?;
        let base = path.parent().unwrap_or(Path::new(""));
        let body = library_body(&text);
        let parsed = library::parse_checked(body, base)?;
        let lines: Vec<_> = body.lines().collect();
        let own = rows.iter().find(|row| same_path(&row.from, path));
        let output = own.map_or(path.as_path(), |row| row.to.as_path());
        let line_cost = |line: &str, target: &Path| {
            let bytes = longest
                .max(target.as_os_str().len())
                .saturating_add(output.as_os_str().len().saturating_mul(3));
            path_bytes(output)
                .saturating_add(240)
                .saturating_add(esc(line).len().saturating_mul(2))
                // A group writes the path literally. Allow the maximum JSON escape length
                // per byte. Note links above also reserve room for percent escapes.
                .saturating_add(bytes.saturating_mul(6))
        };
        for entry in parsed.entries {
            if own.is_none()
                && !library::tree::file_identity(&entry.path)
                    .is_some_and(|id| row_identities.contains(&id))
                && !rows.iter().any(|row| same_path(&entry.path, &row.from))
            {
                continue;
            }
            let sections = entry.sections.iter().fold(0usize, |cost, section| {
                cost.saturating_add(esc(section).len().saturating_add(4))
            });
            charge(
                line_cost(
                    lines
                        .get(entry.line.saturating_sub(1))
                        .copied()
                        .unwrap_or_default(),
                    &entry.path,
                )
                .saturating_add(sections),
            )?;
        }
        if let Some(home) = parsed.home
            && (own.is_some()
                || record
                    .moved
                    .as_ref()
                    .is_some_and(|moved| moved.library_from.is_some()))
        {
            let line = library::home_row(body)
                .and_then(|row| lines.get(row))
                .copied()
                .unwrap_or_default();
            charge(line_cost(line, &home))?;
        }
        let proof = Proof::for_text(path, &text).ok_or_else(|| {
            format!(
                "{} has no stable file identity for move recovery.",
                shown(path)
            )
        })?;
        reviewed.push((path.clone(), proof));
    }
    Ok(reviewed)
}

fn reserve_targets<'a>(
    rows: &'a [ExecRow],
    other_files: impl IntoIterator<Item = &'a Path>,
    parents: &MoveParents,
    history_handles: usize,
) -> Result<crate::files::MoveTargets, String> {
    crate::files::MoveTargets::acquire(
        rows.iter()
            .flat_map(|row| [row.from.as_path(), row.to.as_path()])
            .chain(other_files),
        parents,
        history_handles,
    )
    .map_err(|error| format!("Could not reserve the move's file targets. {error}"))
}

fn file_volume(path: &Path) -> Option<u64> {
    #[cfg(test)]
    if let Some(volume) = MOVE_VOLUME.with(|probe| probe.borrow().as_ref().map(|f| f(path))) {
        return volume;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(std::fs::metadata(path).ok()?.dev())
    }
    #[cfg(windows)]
    {
        use runs::file_id_windows::{FileId, read_following};
        Some(match read_following(path)? {
            FileId::Extended(volume, _) => volume,
            FileId::Legacy(volume, _) => u64::from(volume),
        })
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        None
    }
}

#[cfg(test)]
type MoveVolumeProbe = Box<dyn Fn(&Path) -> Option<u64>>;

#[cfg(test)]
thread_local! {
    static MOVE_VOLUME: std::cell::RefCell<Option<MoveVolumeProbe>> =
        const { std::cell::RefCell::new(None) };
}

fn same_move_volume(row: &ExecRow) -> bool {
    let old = file_volume(&row.from);
    let new = row
        .to
        .parent()
        .and_then(|directory| directory.ancestors().find(|parent| !missing(parent)))
        .and_then(file_volume);
    old.is_some() && old == new
}

fn copy_receipt_required(row: &ExecRow) -> String {
    format!(
        "{} needs a receipt-capable disk adapter for a cross-volume move with edits or paired history.",
        shown(&row.from)
    )
}

fn check_legacy_edit_copies(
    rows: &mut [ExecRow],
    files: &dyn Files,
    checked_backend: bool,
) -> Result<(), String> {
    if files.provides_move_proofs() {
        return Ok(());
    }
    for i in 0..rows.len() {
        if rows[i].is_history_log() {
            let record = rows[i].from.with_extension("json");
            if let Some(j) = rows
                .iter()
                .position(|row| row.history && same_path(&row.from, &record))
            {
                rows[i].paired_history = true;
                rows[j].paired_history = true;
            }
        }
    }
    if checked_backend
        && let Some(row) = rows
            .iter()
            .find(|row| row.needs_copy_receipt() && row.resumed.is_none() && !same_move_volume(row))
    {
        return Err(copy_receipt_required(row));
    }
    Ok(())
}

fn check_transfer_backend(rows: &[ExecRow], files: &dyn Files) -> Result<(), String> {
    if files.provides_move_proofs() {
        return Ok(());
    }
    for row in rows {
        if row.to.parent().is_some_and(missing) {
            return Err("This move needs a disk adapter with a directory receipt hook.".into());
        }
        if row
            .resumed
            .as_ref()
            .is_some_and(|back| back.via == Via::Copied && back.source.is_some())
        {
            return Err("This disk adapter cannot verify removal of the extra copy.".into());
        }
        if row.resumed.is_none() && !same_move_volume(row) {
            return Err(
                "This move needs a disk adapter with verified cross-volume copy hooks.".into(),
            );
        }
    }
    Ok(())
}

/// Moves the ticked rows, with the clock read now.
pub fn write(req: &Request, gate: &mut dyn MoveGate, files: &mut dyn Files) -> Report {
    let (secs, started) = runs::now_utc();
    write_at(req, gate, files, secs, &started)
}

/// [`write`] with the clock given, so a test can know the record's name.
pub fn write_at(
    req: &Request,
    gate: &mut dyn MoveGate,
    files: &mut dyn Files,
    secs: u64,
    started: &str,
) -> Report {
    write_at_groups(
        req,
        gate,
        files,
        (secs, started),
        None,
        GateLocking::Gate,
        false,
    )
}

/// Writes a move using the caller's checked scan for preflight. Under the library locks,
/// requires the reviewed bytes and membership before any notes move. Each reread is bounded
/// by the corresponding snapshot's size.
pub fn write_with_groups(
    req: &Request,
    gate: &mut dyn MoveGate,
    files: &mut dyn Files,
    groups: &[CheckedGroup<'_>],
) -> Report {
    let (secs, started) = runs::now_utc();
    write_at_groups(
        req,
        gate,
        files,
        (secs, &started),
        Some(groups),
        GateLocking::Toolkit,
        true,
    )
}

/// Moves the files with an explicit gate lock contract. The request, optional group
/// snapshots, and disk adapter have no window-thread dependency. A worker can own these
/// inputs and its gate if the caller's gate also supports worker use.
pub fn write_with_locking(
    req: &Request,
    gate: &mut dyn MoveGate,
    files: &mut dyn Files,
    groups: Option<&[CheckedGroup<'_>]>,
    locking: GateLocking,
) -> Report {
    let (secs, started) = runs::now_utc();
    write_at_groups(req, gate, files, (secs, &started), groups, locking, true)
}

fn write_at_groups(
    req: &Request,
    gate: &mut dyn MoveGate,
    files: &mut dyn Files,
    (secs, started): (u64, &str),
    groups: Option<&[CheckedGroup<'_>]>,
    locking: GateLocking,
    checked_backend: bool,
) -> Report {
    let mut report = Report::default();
    let MovePreflight {
        files: library_files,
        parents,
    } = match preflight_files(req, gate, groups, !checked_backend) {
        Ok(reviewed) => reviewed,
        Err(why) => {
            report.start_error = Some(format!("The run could not start: {why}"));
            return report;
        }
    };
    // Each note, then the files it carries: one list, in the record's order.
    let mut rows: Vec<ExecRow> = Vec::new();
    let mut listed: Vec<MovedFile> = Vec::new();
    for r in &req.rows {
        let at = rows.len();
        rows.push(ExecRow {
            from: r.from.clone(),
            to: r.to.clone(),
            sha256: r.sha256.clone(),
            links: r.carry.is_some(),
            with: None,
            resumed: None,
            reviewed_source: None,
            history: r.kind == FileKind::Record,
            paired_history: false,
            group: r.kind == FileKind::Library,
        });
        listed.push(MovedFile {
            kind: r.kind,
            from: r.from.clone(),
            to: r.to.clone(),
            done: false,
            len: r.len,
            sha256: r.sha256.clone(),
            outside: r.outside,
            sections: r.sections.clone(),
            links: r.carry.is_some(),
            with: None,
        });
        for c in r.carry.iter().flat_map(|c| &c.files) {
            rows.push(ExecRow {
                from: c.from.clone(),
                to: c.to.clone(),
                sha256: c.sha256.clone(),
                links: false,
                with: Some(at),
                resumed: None,
                reviewed_source: None,
                history: false,
                paired_history: false,
                group: false,
            });
            listed.push(MovedFile {
                kind: FileKind::Carried,
                from: c.from.clone(),
                to: c.to.clone(),
                done: false,
                len: c.len,
                sha256: c.sha256.clone(),
                outside: r.outside,
                sections: Vec::new(),
                links: false,
                with: Some(at),
            });
        }
    }
    let (name, file, home) = req
        .group
        .as_ref()
        .map(|g| (g.name.clone(), g.file.clone(), g.home.clone()))
        .unwrap_or_else(|| ("the library".to_string(), PathBuf::new(), PathBuf::new()));
    // 1. The record, first: every file the plan names, with `done` false, and nothing the run
    // did, because nothing is done yet.
    let mut record = Record {
        version: runs::RECORD_VERSION_MOVE_OWNERS,
        kind: Kind::Move,
        started: started.to_string(),
        started_secs: secs,
        state: State::Writing,
        instruction: req.label.clone(),
        sent: None,
        source: runs::Source {
            path: PathBuf::new(),
            len: 0,
            sha256: String::new(),
            recycled: false,
        },
        group: runs::Group {
            name,
            file,
            created: false,
            home,
        },
        folders: Vec::new(),
        notes: Vec::new(),
        pictures: Vec::new(),
        sections_added: Vec::new(),
        moved: Some(Moved {
            start: req.start,
            library_from: req.from_library.clone(),
            files: listed,
            changes: Vec::new(),
            emptied: Vec::new(),
        }),
        originals: Vec::new(),
        added: Vec::new(),
        copied: Vec::new(),
        removed: Vec::new(),
    };
    if let Err(error) = journal_paths(
        &req.library,
        rows.iter()
            .flat_map(|row| [row.from.as_path(), row.to.as_path()])
            .chain(library_files.iter().map(PathBuf::as_path))
            .chain([
                record.group.file.as_path(),
                record.group.home.as_path(),
                req.library.as_path(),
            ])
            .chain(req.from_library.as_deref()),
    ) {
        report.start_error = Some(error);
        return report;
    }
    if let Err(error) = check_legacy_edit_copies(&mut rows, files, checked_backend) {
        report.start_error = Some(error);
        return report;
    }
    let mut library_locks =
        match MoveLocks::take(&req.library, req.from_library.as_deref(), locking) {
            Ok(locks) => locks,
            Err(e) => {
                report.start_error = Some(e.to_string());
                return report;
            }
        };
    if let Some(groups) = groups
        && groups.iter().any(|group| {
            !crate::files::read_bounded(group.file, group.text.len())
                .is_ok_and(|bytes| bytes == group.text.as_bytes())
        })
    {
        report.start_error = Some("A reviewed group changed before the move started.".into());
        return report;
    }
    let reviewed_groups = match reserve_move_record(&record, &rows, &library_files, &req.library) {
        Ok(reviewed) => reviewed,
        Err(error) => {
            report.start_error = Some(error);
            return report;
        }
    };
    let history_count = rows
        .iter()
        .filter(|row| row.history && !row.is_history_log())
        .count();
    let history = match runs::RunHistoryLock::for_move(history_count) {
        Ok(history) => history,
        Err(error) => {
            report.start_error = Some(error.to_string());
            return report;
        }
    };
    let targets = match reserve_targets(
        &rows,
        library_files.iter().map(PathBuf::as_path),
        &parents,
        history.handles_for_move(history_count),
    ) {
        Ok(targets) => targets,
        Err(error) => {
            report.start_error = Some(error);
            return report;
        }
    };
    if checked_backend && let Err(error) = check_transfer_backend(&rows, files) {
        report.start_error = Some(error);
        return report;
    }
    for row in &mut rows {
        let proof =
            Proof::read(&row.from).filter(|proof| proof.digest.eq_ignore_ascii_case(&row.sha256));
        let Some(proof) = proof else {
            report.start_error = Some(format!(
                "{} changed or has no stable identity for move recovery.",
                shown(&row.from)
            ));
            return report;
        };
        row.reviewed_source = Some(proof);
    }
    if let Some(moved) = &record.moved {
        for (row, file) in rows.iter().zip(&moved.files) {
            if file.outside
                && let Some(proof) = &row.reviewed_source
            {
                record.originals.push(runs::Original {
                    path: file.to.clone(),
                    text: "forward-reviewed-source".into(),
                    sha256: proof.owner.clone(),
                    written: proof.digest.clone(),
                    len: 0,
                    bom: false,
                });
            }
        }
    }
    let _history = match lock_histories(
        req.rows
            .iter()
            .filter(|row| row.kind == FileKind::Record)
            .map(|row| (row.from.as_path(), row.to.as_path())),
        |_| false,
        &history,
    ) {
        Ok(locks) => locks,
        Err(error) => {
            report.start_error = Some(error);
            return report;
        }
    };
    if let Err(error) = rows
        .iter()
        .try_for_each(|row| targets.check_parents(&row.from, &row.to))
    {
        report.start_error = Some(error.to_string());
        return report;
    }
    let (record_path, lock) =
        match record.create_locked_reporting(&req.library, &mut report.record_path, &history) {
            Ok(created) => created,
            Err(e) => {
                if let Some(path) = &report.record_path {
                    report.record = runs::load(path, &req.library);
                }
                report.start_error = Some(format!("The run could not start: {e}"));
                return report;
            }
        };
    if let Err(error) = runs::require_signed_move(&record_path) {
        report.start_error = Some(error.to_string());
        return report;
    }
    let Some((_, revision)) = runs::load_with_revision(&record_path, &req.library) else {
        report.start_error = Some("The move journal could not be read back.".into());
        return report;
    };
    report.record_path = Some(record_path.clone());
    record.note_done_locked(&record_path, "started", &lock);
    let mut journal = Journal {
        lock: std::rc::Rc::new(lock),
        record,
        path: record_path,
        library: req.library.clone(),
        revision,
        undo: false,
        legacy_hooks: !checked_backend && !files.provides_move_proofs(),
        legacy_copies: BTreeMap::new(),
        skip_oversized: !checked_backend,
        targets: &targets,
        final_groups: None,
    };
    let outside_parents: Vec<PathBuf> = req
        .rows
        .iter()
        .filter(|r| r.outside)
        .filter_map(|r| r.from.parent().map(canon))
        .collect();
    let library_c = canon(&req.library);
    let from_c = req.from_library.as_ref().map(|f| canon(f));
    let strictly = |d: &Path, base: &Path| d.starts_with(base) && d != base;
    let removable = move |dir: &Path| {
        let d = canon(dir);
        strictly(&d, &library_c)
            || from_c.as_ref().is_some_and(|f| strictly(&d, f))
            || outside_parents.iter().any(|p| same_path(p, &d))
    };
    let setup = Setup {
        library: &req.library,
        other_library: req.from_library.as_deref(),
        dirs: req
            .from_library
            .as_ref()
            .map(|from| (from.clone(), req.library.clone())),
        library_files,
        skip_oversized: !checked_backend,
        reviewed_groups,
        changes: &[],
        removable: &removable,
    };
    match move_membership(&setup, &[], &[]) {
        Ok(()) => run(
            &rows,
            &setup,
            gate,
            files,
            &mut journal,
            &mut report,
            &mut library_locks,
        ),
        Err(failure) => report.rolled_back = Some(failure),
    }
    // 7. The record is closed.
    if report.close_error.is_some() {
        report.record = runs::load(&journal.path, &journal.library);
        return report;
    }
    journal.record.state = if report.rolled_back.is_some() {
        if report.not_put_back.is_empty() {
            State::Undone
        } else {
            State::LinksPending
        }
    } else if journal
        .record
        .originals
        .iter()
        .any(|entry| entry.text == "conflict")
    {
        State::LinksPending
    } else {
        State::Done
    };
    if journal.flush(&mut report) {
        report.closed = true;
        journal.note(journal.record.state.as_str());
        runs::prune(&req.library, secs);
    }
    report.record = runs::load(&journal.path, &journal.library);
    report
}

// ---- undo --------------------------------------------------------------------------------------

/// What a move's record may name, checked before anything is read or planned (D-072): the same
/// rule as a split's, with the one thing a move has that a split has not, a place the files came
/// from. Every `to` is inside the library or the group's declared home, and every `from` is too,
/// or is inside the folder a library move left, or was said to be outside by the run. A path
/// with a `..` in it, a file that would change its name, or a kind of file the run does not
/// carry refuses the whole record, and the sentence says which.
struct UndoFiles {
    moved: Moved,
    parents: MoveParents,
    stay: Vec<usize>,
}

#[derive(Default)]
struct UndoProofs(std::collections::BTreeMap<PathBuf, Option<Proof>>);

impl UndoProofs {
    fn read(&mut self, path: &Path) -> Option<Proof> {
        self.0
            .entry(path.to_path_buf())
            .or_insert_with(|| Proof::read(path))
            .clone()
    }

    fn matches(&mut self, path: &Path, expected: &Proof) -> bool {
        self.read(path).as_ref() == Some(expected)
    }
}

fn reach_of(record: &Record, library: &Path) -> Result<UndoFiles, String> {
    let home = if record.group.file.as_os_str().is_empty() {
        None
    } else {
        runs::declared_home(&record.group.file, library)
    };
    reach_of_using_home(record, library, home)
}

fn reach_of_using_home(
    record: &Record,
    library: &Path,
    home: Option<PathBuf>,
) -> Result<UndoFiles, String> {
    if !library.is_absolute() {
        return Err("The library folder is not known, so this run is not undone.".to_string());
    }
    let Some(m) = &record.moved else {
        return Err("This record names no files, so there is nothing to undo.".to_string());
    };
    let reach = Reach {
        library: library.to_path_buf(),
        home,
    };
    let outside = |path: &Path| {
        format!(
            "{} is outside the library and the group's folder, so this run is not undone.",
            path.display()
        )
    };
    let foreign = |path: &Path| {
        format!(
            "{} is not a file a move carries, so this run is not undone.",
            path.display()
        )
    };
    let library_root = crate::paths::canonical_parent_join(library).map_err(|e| e.to_string())?;
    if !record.group.file.as_os_str().is_empty()
        && (!reach.is_library_file(&record.group.file)
            || move_parent(&record.group.file)? != library_root)
    {
        return Err(outside(&record.group.file));
    }
    if let Some(from) = &m.library_from {
        check_move_case(from, library, "library folders")?;
        let (f, l) = (canon(from), canon(library));
        if !from.is_absolute() || has_parent_dir(from) || f.starts_with(&l) || l.starts_with(&f) {
            return Err(outside(from));
        }
    } else if m.start == Start::Library {
        return Err("This record does not say which folder the library left.".to_string());
    }
    let resolved_root = |root: Option<&Path>| -> Result<Option<PathBuf>, String> {
        root.map(crate::paths::canonical_parent_join)
            .transpose()
            .map_err(|e| e.to_string())
    };
    let home_root = resolved_root(reach.home.as_deref())?;
    let old_root = resolved_root(m.library_from.as_deref())?;
    let inside_library =
        |parent: &Path| move_parent_inside(parent, &library_root, home_root.as_deref());
    let from_ok = |path: &Path, parent: &Path| {
        !has_parent_dir(path)
            && path.is_absolute()
            && (inside_library(parent)
                || old_root
                    .as_ref()
                    .is_some_and(|root| parent.starts_with(root)))
    };
    // A note the owner brought in from outside stays where the move put it: undo writes nothing
    // outside the library and the group's folder, whatever a record says (D-072, D-084).
    let mut stay: Vec<usize> = Vec::new();
    let mut parents = MoveParents::new();
    for (i, file) in m.files.iter().enumerate() {
        check_move_case(&file.from, &file.to, "file paths")?;
        let to = move_parent(&file.to)?;
        if !inside_library(&to) || !reach.allows(&file.to) {
            return Err(outside(&file.to));
        }
        // A carried file names the note it went with, which comes before it; nothing else does.
        let with_ok = match (file.kind, file.with) {
            (FileKind::Carried, Some(k)) => {
                k < i && m.files.get(k).is_some_and(|n| n.kind == FileKind::Note)
            }
            (FileKind::Carried, None) => false,
            (_, with) => with.is_none(),
        };
        if !with_ok || (file.links && file.kind != FileKind::Note) {
            return Err(foreign(&file.to));
        }
        let from = move_parent(&file.from)?;
        if !from_ok(&file.from, &from) {
            if file.outside
                && file.from.is_absolute()
                && !has_parent_dir(&file.from)
                && matches!(file.kind, FileKind::Note | FileKind::Carried)
            {
                parents.insert(file.from.clone(), from);
                parents.insert(file.to.clone(), to);
                stay.push(i);
                continue;
            }
            return Err(outside(&file.from));
        }
        parents.insert(file.from.clone(), from);
        parents.insert(file.to.clone(), to);
        let same_name = file
            .from
            .file_name()
            .zip(file.to.file_name())
            .is_some_and(|(a, b)| same_path(Path::new(a), Path::new(b)));
        if !file.kind.fits(&file.to) || !file.kind.fits(&file.from) || !same_name {
            return Err(foreign(&file.to));
        }
        match file.kind {
            FileKind::Library => {
                let from_dir_ok = m
                    .library_from
                    .as_ref()
                    .is_some_and(|f| file.from.parent().is_some_and(|p| canon(p) == canon(f)));
                if !reach.is_library_file(&file.to) || !from_dir_ok {
                    return Err(outside(&file.to));
                }
            }
            FileKind::Record => {
                let dir = library.join(runs::RUNS_DIR);
                if !file.to.parent().is_some_and(|p| canon(p) == canon(&dir)) {
                    return Err(outside(&file.to));
                }
            }
            FileKind::Note | FileKind::Carried => {}
        }
    }
    // A carried file stays where its note stays.
    for (i, file) in m.files.iter().enumerate() {
        if file.with.is_some_and(|k| stay.contains(&k)) && !stay.contains(&i) {
            stay.push(i);
        }
    }
    for change in &m.changes {
        // A note's own line: the file is the note, where the run put it.
        if change.edit.kind == ChangeKind::Link {
            let ok = change.row.and_then(|r| m.files.get(r)).is_some_and(|f| {
                f.kind == FileKind::Note && f.links && same_path(&f.to, &change.file)
            });
            if !ok {
                return Err(outside(&change.file));
            }
            continue;
        }
        let dir_ok = change.file.parent().is_some_and(|p| {
            canon(p) == canon(library)
                || m.library_from
                    .as_ref()
                    .is_some_and(|f| canon(p) == canon(f))
        });
        if has_parent_dir(&change.file) || !has_extension(&change.file, &["md"]) || !dir_ok {
            return Err(outside(&change.file));
        }
    }
    for folder in &record.folders {
        if !reach.allows(folder)
            || !inside_library(
                &crate::paths::canonical_parent_join(folder).map_err(|e| e.to_string())?,
            )
        {
            return Err(outside(folder));
        }
    }
    // A folder undo may make again is one that holds the place of a file it puts back.
    for dir in &m.emptied {
        // One that held only a note that stays is never made: nothing goes back into it.
        let root = canon(dir);
        let holds = m.files.iter().any(|f| canon(&f.from).starts_with(&root));
        if has_parent_dir(dir) || !dir.is_absolute() || !holds {
            return Err(outside(dir));
        }
    }
    Ok(UndoFiles {
        moved: m.clone(),
        parents,
        stay,
    })
}

/// What undo would do to one move, worked out from the record and the disk as they are now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UndoPlan {
    /// Why undo cannot run at all.
    pub refusal: Option<String>,
    /// The files that go back, as indexes into the record's files.
    pub rows: Vec<usize>,
    /// Files that stay where they are, and why.
    pub kept: Vec<(PathBuf, String)>,
    /// Files that are not where the record says any more: nothing to do.
    pub gone: Vec<PathBuf>,
    /// Folders the run removed that go back, because a file does.
    pub folders: usize,
    /// Files that return to a place outside the library, because the run said they came from one.
    pub outside: usize,
}

impl UndoPlan {
    /// Whether anything would happen.
    pub fn acts(&self) -> bool {
        self.refusal.is_none() && !self.rows.is_empty()
    }

    /// The question's sentence: what goes back, and what stays.
    pub fn sentence(&self) -> String {
        if let Some(why) = &self.refusal {
            return why.clone();
        }
        let count = |n: usize, one: &str, many: &str| {
            if n == 1 {
                format!("1 {one}")
            } else {
                format!("{n} {many}")
            }
        };
        let mut s = if self.rows.is_empty() {
            "Nothing of this move is left to put back.".to_string()
        } else {
            let mut s = format!(
                "Puts {} back where {} was, and the lines in the library that name {} as they \
                 said",
                count(self.rows.len(), "file", "files"),
                if self.rows.len() == 1 { "it" } else { "they" },
                if self.rows.len() == 1 { "it" } else { "them" },
            );
            if self.folders > 0 {
                s.push_str(&format!(
                    ", and makes {} again",
                    count(self.folders, "folder", "folders")
                ));
            }
            s.push('.');
            s
        };
        if self.outside > 0 {
            s.push_str(&format!(
                " {} go back outside the library, to where they came from.",
                count(self.outside, "file", "files")
            ));
        }
        if !self.kept.is_empty() {
            let mut why: Vec<&str> = self.kept.iter().map(|(_, w)| w.as_str()).collect();
            why.sort_unstable();
            why.dedup();
            s.push_str(&format!(
                " {} stay where {} now: {}.",
                count(self.kept.len(), "file", "files"),
                if self.kept.len() == 1 {
                    "it is"
                } else {
                    "they are"
                },
                why.join("; ")
            ));
        }
        s
    }
}

/// Works out what undo would do, reading the disk and never writing it.
pub fn prepare(record: &Record, library: &Path) -> UndoPlan {
    plan_undo(record, library).0
}

/// Lists proved, empty folders that an interrupted move made. These can be removed
/// by Undo even when no file rows reached their destinations.
pub fn recoverable_move_folders(record: &Record, library: &Path) -> Vec<PathBuf> {
    if record.version != runs::RECORD_VERSION_MOVE_OWNERS
        || record.state == State::Undone
        || runs::move_refusal(record).is_some()
        || reach_of(record, library).is_err()
    {
        return Vec::new();
    }
    proved_empty_move_folders(record)
        .map(Path::to_path_buf)
        .collect()
}

fn receipted_move_folders(record: &Record) -> impl Iterator<Item = &runs::Original> {
    record.originals.iter().filter(|entry| {
        entry.text == "forward-folder-made"
            && record
                .folders
                .iter()
                .any(|folder| same_path(folder, &entry.path))
    })
}

fn proved_empty_move_folders(record: &Record) -> impl Iterator<Item = &Path> {
    receipted_move_folders(record)
        .filter(|entry| {
            crate::files::directory_identity(&entry.path)
                .as_ref()
                .is_ok_and(|id| id == &entry.sha256)
                && std::fs::read_dir(&entry.path).is_ok_and(|mut entries| entries.next().is_none())
        })
        .map(|entry| entry.path.as_path())
}

/// The recorded and current evidence for one file in a completed v1 journal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegacyMoveFile {
    pub from: PathBuf,
    pub to: PathBuf,
    pub expected_sha256: String,
    /// The destination digest, when it was possible to examine the file during review.
    pub current_sha256: Option<String>,
}

/// A read-only review of a completed v1 move. The app can show unresolved
/// paths for manual resolution. Undo can adopt the whole move only if all the
/// file digests and recorded edits match and the old names are still available.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LegacyMoveReview {
    pub files: Vec<LegacyMoveFile>,
    pub conflicts: Vec<(PathBuf, String)>,
}

/// Exact UTF-8 file contents before and after an unsigned legacy Undo rewrite.
/// Both names are resolved paths. A stationary listing has the same name in both fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegacyMoveEdit {
    pub current_path: PathBuf,
    pub return_path: PathBuf,
    pub before: String,
    pub after: String,
}

/// Reviews a signed v1 move without writing. Use the revision-bound review for unsigned moves.
pub fn review_legacy_move(record: &Record, library: &Path) -> Result<LegacyMoveReview, String> {
    legacy_move(record, library).map(|(review, _)| review)
}

/// The journal revision, resolved parents and file proofs observed during review of a v1 move.
/// Keep the token until the user approves the reviewed files.
pub struct LegacyMoveApproval {
    revision: runs::RecordRevision,
    library: PathBuf,
    evidence: Vec<runs::Original>,
    parents: MoveParents,
    unsigned: bool,
    return_root: Option<PathBuf>,
    confirmation: unsigned::Confirmation,
}

impl LegacyMoveApproval {
    /// The exact rewrites to display alongside the file pairs before confirming an unsigned v1
    /// Undo. An ordinary byte-preserving transfer has no rewrite. Signed reviews have no preview.
    pub fn edits(&self) -> &[LegacyMoveEdit] {
        &self.confirmation.edits
    }
}

/// Reviews a v1 move and returns an approval token when every required file and edit can be
/// verified. Supply the exact revision read with the record. For an unsigned journal, show
/// the full reviewed paths and [`LegacyMoveApproval::edits`] before asking the owner to confirm.
pub fn review_legacy_move_with_approval(
    record: &Record,
    revision: &runs::RecordRevision,
    library: &Path,
) -> Result<(LegacyMoveReview, Option<LegacyMoveApproval>), String> {
    review_legacy_at_root(record, revision, library, None)
}

/// Reviews an unsigned v1 move for the return root the user chose independently of the journal.
/// A whole-library move requires this entry point. Show the full resolved file pairs in the
/// result and [`LegacyMoveApproval::edits`] before asking the user to confirm.
pub fn review_legacy_move_with_return_root(
    record: &Record,
    revision: &runs::RecordRevision,
    library: &Path,
    return_root: &Path,
) -> Result<(LegacyMoveReview, Option<LegacyMoveApproval>), String> {
    if !return_root.is_absolute() || has_parent_dir(return_root) {
        return Err("Choose an absolute return folder.".into());
    }
    review_legacy_at_root(record, revision, library, Some(return_root))
}

fn review_legacy_at_root(
    record: &Record,
    revision: &runs::RecordRevision,
    library: &Path,
    return_root: Option<&Path>,
) -> Result<(LegacyMoveReview, Option<LegacyMoveApproval>), String> {
    let unsigned = revision
        .legacy_move_is_unsigned(record, library)
        .map_err(|e| e.to_string())?;
    if !unsigned && return_root.is_some() {
        return Err("The signed move already names its return library.".into());
    }
    let return_root = return_root.map(canon);
    let (review, ready) = if unsigned {
        unsigned::review(record, library, return_root.as_deref())
    } else {
        let (review, record) = legacy_move(record, library)?;
        (
            review,
            record.map(|record| (record, unsigned::Confirmation::default())),
        )
    };
    let approval = if let Some((upgraded, confirmation)) = ready {
        let parents = if unsigned {
            let home = &upgraded.group.home;
            reach_of_using_home(
                &upgraded,
                library,
                (!home.as_os_str().is_empty()).then(|| home.clone()),
            )?
        } else {
            reach_of(&upgraded, library)?
        }
        .parents;
        Some(LegacyMoveApproval {
            revision: revision.clone(),
            library: canon(library),
            evidence: upgraded.originals,
            parents,
            unsigned,
            return_root,
            confirmation,
        })
    } else {
        None
    };
    Ok((review, approval))
}

fn legacy_move(
    record: &Record,
    library: &Path,
) -> Result<(LegacyMoveReview, Option<Record>), String> {
    legacy_move_review(record, library, false)
}

fn legacy_move_review(
    record: &Record,
    library: &Path,
    legacy_selection: bool,
) -> Result<(LegacyMoveReview, Option<Record>), String> {
    if let Some(why) = runs::move_refusal(record) {
        return Err(why);
    }
    if record.kind != Kind::Move
        || record.version != runs::RECORD_VERSION
        || !matches!(
            record.state,
            State::Done | State::Writing | State::LinksPending
        )
        || !record.originals.is_empty()
    {
        return Err("Legacy recovery needs a version 1 move with recoverable rows.".into());
    }
    if let Some(review) = legacy_case_review(record, library) {
        return Ok((review, None));
    }
    let UndoFiles { moved, stay, .. } = reach_of(record, library)?;
    let mut review = LegacyMoveReview::default();
    let mut names = BTreeSet::new();
    for file in moved.files.iter().filter(|file| file.done) {
        for path in [&file.from, &file.to] {
            if !names.insert(folded_link_name(&canon(path))) {
                review.files = moved
                    .files
                    .iter()
                    .filter(|file| file.done)
                    .map(|file| LegacyMoveFile {
                        from: file.from.clone(),
                        to: file.to.clone(),
                        expected_sha256: file.sha256.clone(),
                        current_sha256: None,
                    })
                    .collect();
                review.conflicts.push((
                    path.clone(),
                    "The journal proposes a duplicate resolved move path. Both paths are kept."
                        .into(),
                ));
                return Ok((review, None));
            }
        }
    }
    let mut upgraded = record.clone();
    upgraded.version = runs::RECORD_VERSION_MOVE_OWNERS;
    // V1 listed directories but never held ownership receipts for them.
    upgraded.folders.clear();
    let mut evidence = Vec::new();
    let mut remember = |path: &Path, step: &str, before: &str, after: &str, len| {
        evidence.push(runs::Original {
            path: path.to_path_buf(),
            text: step.to_string(),
            sha256: before.to_string(),
            written: after.to_string(),
            len,
            bom: false,
        });
    };
    let mut identities = BTreeSet::new();
    let mut returnable = BTreeSet::new();
    let incomplete = record.state != State::Done;
    for (i, file) in moved.files.iter().enumerate().filter(|(_, file)| file.done) {
        let actual = Proof::read(&file.to);
        review.files.push(LegacyMoveFile {
            from: file.from.clone(),
            to: file.to.clone(),
            expected_sha256: file.sha256.clone(),
            current_sha256: actual.as_ref().map(|proof| proof.digest.clone()),
        });
        if stay.contains(&i) {
            continue;
        }
        // V1 marked every row done before trying the first transfer. In an interrupted run,
        // the checked original at home and an absent destination establish an untouched row.
        if incomplete
            && missing(&file.to)
            && Proof::read(&file.from)
                .is_some_and(|proof| proof.digest.eq_ignore_ascii_case(&file.sha256))
        {
            upgraded
                .moved
                .as_mut()
                .expect("reach checked the move")
                .files[i]
                .done = false;
            continue;
        }
        if let Some(proof) = actual.filter(|proof| proof.digest.eq_ignore_ascii_case(&file.sha256))
            && missing(&file.from)
            && identities.insert(proof.owner.clone())
        {
            remember(&file.to, "forward-source", &proof.owner, &proof.digest, 0);
            returnable.insert(file.to.as_path());
        } else {
            review.conflicts.push((
                file.to.clone(),
                "The recorded file or its old name could not be verified. Both paths are kept."
                    .into(),
            ));
        }
    }
    let unproved_files = review.conflicts.len();
    let mut edits = std::collections::BTreeMap::<&Path, Vec<Edit>>::new();
    for change in &moved.changes {
        edits.entry(&change.file).or_default().push(Edit {
            kind: change.edit.kind,
            sections: change.edit.sections.clone(),
            before: change.edit.after.clone(),
            after: change.edit.before.clone(),
        });
    }
    for (path, reverse) in edits {
        if legacy_selection
            && reverse
                .first()
                .is_some_and(|edit| edit.kind == ChangeKind::Link)
            && !returnable.contains(path)
        {
            continue;
        }
        let proved = (|| {
            let base = path.parent()?;
            let note = reverse.first()?.kind == ChangeKind::Link;
            if reverse
                .iter()
                .any(|edit| (edit.kind == ChangeKind::Link) != note)
            {
                return None;
            }
            let text = if note {
                links::note_text_up_to(path, links::RECOVERY_TEXT_MAX)?
            } else {
                read_library(path).ok()?
            };
            let proof = Proof::for_text(path, &text)?;
            if note
                && !moved.files.iter().any(|file| {
                    file.done
                        && file.links
                        && same_path(path, &file.to)
                        && proof.digest.eq_ignore_ascii_case(&file.sha256)
                })
            {
                return None;
            }
            let restore = |edits: &[Edit]| {
                if note {
                    links::legacy_reverse_reviewed(&text, edits)
                } else {
                    let body = library_body(&text);
                    let old_body = with_edits_body(body, edits, base, true)?;
                    if body.len() == text.len() {
                        Some(old_body)
                    } else {
                        Some(format!("\u{FEFF}{old_body}"))
                    }
                }
            };
            let old = if let Some(old) = restore(&reverse) {
                old
            } else if incomplete {
                // The earlier writer persisted the whole edit list before publishing any of
                // the group rewrites. All of a file's before-lines may still be on disk.
                let forward: Vec<_> = reverse
                    .iter()
                    .cloned()
                    .map(|mut edit| {
                        std::mem::swap(&mut edit.before, &mut edit.after);
                        edit
                    })
                    .collect();
                restore(&forward)?;
                return Some(None);
            } else {
                return None;
            };
            let note_edits = note.then(|| links::edits(&old, &text));
            let len = if note { text.len() as u64 } else { 0 };
            Some(Some((
                proof,
                crate::update::sha256_hex(old.as_bytes()),
                note_edits,
                len,
            )))
        })();
        if let Some(Some((proof, original, note_edits, len))) = proved {
            remember(path, "forward-edit", &original, &proof.digest, len);
            if let Some(note_edits) = note_edits
                && let Some(upgraded) = upgraded.moved.as_mut()
            {
                for (change, edit) in upgraded
                    .changes
                    .iter_mut()
                    .filter(|change| change.file == path && change.edit.kind == ChangeKind::Link)
                    .zip(note_edits)
                {
                    change.edit = edit;
                }
            }
            remember(path, "forward-edit-owner", &proof.owner, &proof.digest, 0);
        } else if proved.is_none() {
            review.conflicts.push((
                path.to_path_buf(),
                "The recorded link edit could not be matched exactly. The group or note is kept."
                    .into(),
            ));
        }
    }
    upgraded.originals = evidence;
    let ready = review.conflicts.is_empty()
        || (legacy_selection && review.conflicts.len() == unproved_files);
    Ok((review, ready.then_some(upgraded)))
}

fn plan_undo(record: &Record, library: &Path) -> (UndoPlan, Option<UndoFiles>) {
    if let Some(why) = runs::move_refusal(record) {
        return (
            UndoPlan {
                refusal: Some(why),
                ..UndoPlan::default()
            },
            None,
        );
    }
    if record.version == runs::RECORD_VERSION {
        let legacy_selection = legacy_note_selection(record);
        return match legacy_move_review(record, library, legacy_selection) {
            Ok((_, Some(upgraded))) => plan_owned_undo(
                &upgraded,
                library,
                &mut UndoProofs::default(),
                true,
                legacy_selection,
            ),
            Ok((review, None)) => (
                UndoPlan {
                    kept: review.conflicts,
                    ..UndoPlan::default()
                },
                None,
            ),
            Err(why) => (
                UndoPlan {
                    refusal: Some(why),
                    ..UndoPlan::default()
                },
                None,
            ),
        };
    }
    plan_owned_undo(record, library, &mut UndoProofs::default(), true, false)
}

/// The original v1 note Undo returns the unaffected notes when another was edited, moved
/// again, or blocked at its old name. Carried files return only with their referring note.
fn legacy_note_selection(record: &Record) -> bool {
    record.version == runs::RECORD_VERSION
        && record.moved.as_ref().is_some_and(|moved| {
            moved
                .files
                .iter()
                .all(|file| matches!(file.kind, FileKind::Note | FileKind::Carried))
        })
}

fn plan_owned_undo(
    record: &Record,
    library: &Path,
    proofs: &mut UndoProofs,
    skip_oversized: bool,
    legacy_selection: bool,
) -> (UndoPlan, Option<UndoFiles>) {
    let mut plan = UndoPlan::default();
    if let Some(failure) = unsigned::changed_path(record) {
        plan.refusal = Some(failure.why.clone());
        plan.kept.push((failure.path, failure.why));
        return (plan, None);
    }
    if record.state == State::Undone {
        plan.refusal = Some("This run is undone already.".to_string());
        return (plan, None);
    }
    if record.kind != Kind::Move {
        plan.refusal = Some("This is not a move.".to_string());
        return (plan, None);
    }
    if record.version != runs::RECORD_VERSION_MOVE_OWNERS {
        plan.refusal = Some(
            "This earlier move does not have file ownership evidence. Its files are kept.".into(),
        );
        return (plan, None);
    }
    if let Some(moved) = &record.moved
        && let Some(path) = missing_group_edit(record, moved, proofs)
    {
        let why = "The recorded group edit has no current group file.".to_string();
        plan.kept.push((path.clone(), why.clone()));
        plan.refusal = Some(format!("{}: {why}", shown(&path)));
        return (plan, None);
    }
    let mut reachable = match reach_of(record, library) {
        Ok(found) => found,
        Err(why) => {
            plan.refusal = Some(why);
            return (plan, None);
        }
    };
    if record.state == State::Writing {
        for file in &mut reachable.moved.files {
            if untouched_forward(file, &record.originals) {
                file.done = false;
            }
        }
    }
    let m = &reachable.moved;
    // Every library file as it is now, from the files: the lines that name a file where it is.
    let mut listings = vec![runs::list_library_with_size_policy(library, skip_oversized)];
    if let Some(from) = &m.library_from {
        listings.push(runs::list_library_with_size_policy(from, skip_oversized));
    }
    if listings.iter().any(|l| !l.complete) {
        plan.refusal = Some(
            "The library could not be read in full, so there is no telling which lines still \
             name a file. Nothing was moved."
                .to_string(),
        );
        return (plan, None);
    }
    let groups_at_home: Vec<_> = m
        .files
        .iter()
        .filter(|file| file.kind == FileKind::Library)
        .filter_map(|file| resumed_undo(record, file, proofs).map(|state| (file, state)))
        .collect();
    for (i, file) in m.files.iter().enumerate() {
        if !file.done {
            continue;
        }
        if reachable.stay.contains(&i) {
            plan.kept.push((file.to.clone(), POLICY_OUTSIDE.into()));
            continue;
        }
        if let Some(path) = [
            (&file.to, "forward-copy-digest"),
            (&file.from, "reverse-copy-digest"),
        ]
        .into_iter()
        .find_map(|(path, tag)| {
            (move_progress(record, path, tag).is_some() && !missing(path)).then_some(path)
        }) {
            plan.kept.push((
                path.clone(),
                "the legacy copy has no creator identity".into(),
            ));
            continue;
        }
        let resumed = resumed_undo(record, file, proofs);
        if resumed.is_none() {
            match std::fs::symlink_metadata(&file.to) {
                Err(error) => {
                    if error.kind() != io::ErrorKind::NotFound
                        || record.state != State::Writing
                        || !untouched_forward(file, &record.originals)
                    {
                        plan.gone.push(file.to.clone());
                    }
                    continue;
                }
                Ok(meta) if meta.file_type().is_symlink() || !meta.is_file() => {
                    plan.kept
                        .push((file.to.clone(), "it is not a plain file".to_string()));
                    continue;
                }
                Ok(_) => {}
            }
            if std::fs::symlink_metadata(&file.from).is_ok() {
                plan.kept.push((
                    file.to.clone(),
                    format!(
                        "there is a file at its old place already ({})",
                        file.from.display()
                    ),
                ));
                continue;
            }
            if undo_move_proof(record, file, proofs).is_none() {
                plan.kept.push((
                    file.to.clone(),
                    "changed since it was moved or its ownership is uncertain".to_string(),
                ));
                continue;
            }
        }
        // The folders on the way to its old place: there, or removed by this run.
        let mut folders_ok = true;
        let mut at = file.from.parent();
        while let Some(dir) = at {
            if dir.symlink_metadata().is_ok() {
                folders_ok &= dir.is_dir();
                break;
            }
            if !m.emptied.iter().any(|e| same_path(e, dir)) {
                folders_ok = false;
                break;
            }
            at = dir.parent();
        }
        if !folders_ok {
            plan.kept.push(undo_kept(
                record,
                file,
                resumed.as_ref(),
                "the folder it came from is gone",
            ));
            continue;
        }
        // The line that names it: the run's, or the owner's. Another line, or the run's line
        // edited since, keeps the file where its lines say it is (D-070, for a move).
        if file.kind == FileKind::Note {
            let named: Vec<&runs::Listing> = listings
                .iter()
                .flat_map(|l| runs::named_in(l, &file.to))
                .filter(|entry| {
                    !groups_at_home.iter().any(|(group, state)| {
                        same_path(&group.from, &entry.file) && state.source.is_some()
                    })
                })
                .collect();
            let recorded = m
                .changes
                .iter()
                .find(|c| c.row == Some(i) && c.edit.kind == ChangeKind::Note);
            if named.len() > 1 {
                plan.kept.push(undo_kept(
                    record,
                    file,
                    resumed.as_ref(),
                    "another line in the library lists it",
                ));
                continue;
            }
            if let (Some(c), Some(line)) = (recorded, named.first())
                && !undo_listing_matches(record, &line.file, &line.line, c, &groups_at_home, proofs)
            {
                plan.kept.push(undo_kept(
                    record,
                    file,
                    resumed.as_ref(),
                    "its line was edited since",
                ));
                continue;
            }
            if recorded.is_none()
                && named.first().is_some_and(|line| {
                    !groups_at_home.iter().any(|(group, state)| {
                        same_path(&group.from, &line.file)
                            || (state.source.is_some() && same_path(&group.to, &line.file))
                    }) && !m.files.iter().any(|group| {
                        group.kind == FileKind::Library
                            && same_path(&group.to, &line.file)
                            && undo_move_proof(record, group, proofs).is_some()
                    })
                })
            {
                plan.kept.push(undo_kept(
                    record,
                    file,
                    resumed.as_ref(),
                    "an unrecorded library line lists it",
                ));
                continue;
            }
        }
        plan.rows.push(i);
    }
    if legacy_selection {
        retain_independent_legacy_rows(record, m, &mut reachable.stay, &mut plan, proofs);
    }
    for folder in &record.folders {
        if !missing(folder) && recorded_proof(record, folder, "forward-folder-made").is_none() {
            let reason = if move_progress(record, folder, "forward-folder-legacy").is_some() {
                POLICY_LEGACY_FOLDER
            } else {
                POLICY_UNOWNED_FOLDER
            };
            plan.kept.push((folder.clone(), reason.into()));
        }
    }
    let reverse_dirs = (record.state == State::UndoPending)
        .then_some(m.emptied.iter())
        .into_iter()
        .flatten();
    for folder in record.folders.iter().chain(reverse_dirs) {
        if let Some(staging) = crate::files::move_directory_staging(folder)
            && !missing(&staging)
        {
            plan.kept.push((
                staging,
                "the directory staging path has no ownership receipt".into(),
            ));
        }
    }
    let can_clean_folders = plan.rows.is_empty()
        && (proved_empty_move_folders(record).next().is_some()
            || record.state == State::UndoPending
                && receipted_move_folders(record).any(|entry| missing(&entry.path)));
    if !legacy_selection
        && (!plan.gone.is_empty()
            || plan.kept.iter().any(|(_, reason)| {
                reason != POLICY_OUTSIDE
                    && reason != POLICY_LEGACY_FOLDER
                    && (reason != POLICY_UNOWNED_FOLDER
                        || (plan.rows.is_empty() && !can_clean_folders))
            }))
    {
        plan.rows.clear();
        plan.refusal =
            Some("Undo requires every selected file. Resolve the listed paths and retry.".into());
    } else if !legacy_selection
        && let Some((_, failure)) =
            kept_referrer_conflict(m, &reachable.stay, &plan.rows, false, &mut BTreeMap::new())
    {
        plan.rows.clear();
        plan.refusal = Some(failure.why.clone());
        plan.kept.push((failure.path, failure.why));
    }
    if plan.refusal.is_some() {
        for file in m.files.iter().filter(|file| file.links) {
            if let Some(state) = resumed_undo(record, file, proofs)
                && move_progress(record, &file.to, "forward-edit")
                    .is_some_and(|edit| state.back.digest != edit.sha256)
                && !plan
                    .kept
                    .iter()
                    .any(|(path, _)| same_path(path, &file.from))
            {
                plan.kept
                    .push(undo_kept(record, file, Some(&state), "Undo is blocked"));
            }
        }
    }
    for &i in &plan.rows {
        let file = &m.files[i];
        if file.outside {
            plan.outside += 1;
        }
        if file
            .from
            .parent()
            .is_some_and(|d| d.symlink_metadata().is_err())
        {
            plan.folders += 1;
        }
    }
    (plan, Some(reachable))
}

fn undo_listing_matches(
    record: &Record,
    file: &Path,
    line: &str,
    change: &Change,
    groups_at_home: &[(&MovedFile, Resumed)],
    proofs: &mut UndoProofs,
) -> bool {
    let forward = groups_at_home
        .iter()
        .find(|(group, _)| same_path(file, &group.from))
        .map_or(file, |(group, _)| &group.to);
    same_path(forward, &change.file)
        && (line.trim_end() == change.edit.after.trim_end()
            || line.trim_end() == change.edit.before.trim_end()
            || ["reverse-edit-owner", "reverse-edit-before-owner"]
                .into_iter()
                .any(|step| {
                    recorded_proof(record, file, step)
                        .is_some_and(|proof| proofs.matches(file, &proof))
                }))
}

fn undo_kept(
    record: &Record,
    file: &MovedFile,
    resumed: Option<&Resumed>,
    why: &str,
) -> (PathBuf, String) {
    let Some(resumed) = resumed else {
        return (file.to.clone(), why.to_string());
    };
    let pending = file.links
        && move_progress(record, &file.to, "forward-edit")
            .is_some_and(|edit| resumed.back.digest != edit.sha256);
    let why = if pending {
        format!(
            "{why}. The note is already at its original path and its link edit is still pending."
        )
    } else {
        why.to_string()
    };
    (file.from.clone(), why)
}

fn staying_referrer_paths(
    moved: &Moved,
    stay: &[usize],
    legacy_selection: bool,
) -> BTreeSet<PathBuf> {
    stay.iter()
        .map(|&i| &moved.files[i])
        .filter(|file| file.kind == FileKind::Note && (legacy_selection || file.links))
        .flat_map(|file| std::iter::once(&file.from).chain(file.done.then_some(&file.to)))
        // A directory reusing a note's old name cannot contain Markdown links at that name.
        .filter(|path| !path.symlink_metadata().is_ok_and(|meta| meta.is_dir()))
        .cloned()
        .collect()
}

/// Neither surviving copy of a kept note may lose its link to a file being returned.
/// Signed v1 notes may have been edited to add links since their carry flag was recorded.
fn kept_referrer_conflict(
    moved: &Moved,
    stay: &[usize],
    rows: &[usize],
    legacy_selection: bool,
    read: &mut BTreeMap<PathBuf, Option<Vec<PathBuf>>>,
) -> Option<(usize, Failure)> {
    if rows.is_empty() {
        return None;
    }
    let leaving: BTreeMap<_, _> = rows
        .iter()
        .map(|&i| (&moved.files[i].to, i))
        .filter(|(path, _)| !missing(path))
        .map(|(path, i)| (canon(path), i))
        .collect();
    if leaving.is_empty() {
        return None;
    }
    for path in staying_referrer_paths(moved, stay, legacy_selection)
        .into_iter()
        .filter(|path| !missing(path))
    {
        let links = read.entry(path.clone()).or_insert_with(|| {
            let base = path.parent()?;
            let text = links::note_text_up_to(&path, links::RECOVERY_TEXT_MAX)?;
            Some(
                links::undo_links(&text, base)
                    .into_iter()
                    .map(|link| canon(&link.target))
                    .collect(),
            )
        });
        let blocked = match links {
            Some(links) => links.iter().find_map(|target| leaving.get(target).copied()),
            None => leaving.values().next().copied(),
        };
        if let Some(i) = blocked {
            return Some((
                i,
                Failure {
                    path,
                    why: "A note staying in place may still link to a file Undo would return."
                        .into(),
                },
            ));
        }
    }
    None
}

fn retain_independent_legacy_rows(
    record: &Record,
    moved: &Moved,
    stay: &mut Vec<usize>,
    plan: &mut UndoPlan,
    proofs: &mut UndoProofs,
) {
    let mut referrers = BTreeMap::new();
    loop {
        let returning: BTreeSet<_> = plan.rows.iter().copied().collect();
        for (i, file) in moved.files.iter().enumerate() {
            if file.done && !returning.contains(&i) && !stay.contains(&i) && !missing(&file.to) {
                stay.push(i);
            }
        }
        if plan.rows.is_empty() {
            break;
        }
        let carried = plan.rows.iter().copied().find(|&i| {
            moved.files[i]
                .with
                .is_some_and(|owner| !returning.contains(&owner))
        });
        let blocked = if let Some(i) = carried {
            Some((i, "the note it went with stays where it is".into()))
        } else if let Some((i, failure)) =
            kept_referrer_conflict(moved, stay, &plan.rows, true, &mut referrers)
        {
            Some((
                i,
                format!("{} may still link to this file.", shown(&failure.path)),
            ))
        } else {
            let rows = undo_rows(record, moved, &plan.rows, proofs);
            review_undo_links(record, &rows, moved, stay)
                .err()
                .and_then(|failure| {
                    plan.rows
                        .iter()
                        .copied()
                        .find(|&i| {
                            let file = &moved.files[i];
                            failure.path == file.to || failure.path == file.from
                        })
                        .map(|i| (i, failure.why))
                })
        };
        let Some((i, why)) = blocked else {
            break;
        };
        plan.rows.retain(|&row| row != i);
        if plan.rows.is_empty() {
            plan.refusal = Some(why.clone());
        }
        plan.kept.push((moved.files[i].to.clone(), why));
    }
}
fn missing_group_edit(record: &Record, moved: &Moved, proofs: &mut UndoProofs) -> Option<PathBuf> {
    for change in moved
        .changes
        .iter()
        .filter(|change| change.edit.kind != ChangeKind::Link)
    {
        let mut expected = &change.file;
        if let Some(file) = moved
            .files
            .iter()
            .find(|file| file.kind == FileKind::Library && same_path(&file.to, &change.file))
            && (resumed_undo(record, file, proofs).is_some()
                || recorded_proof(record, &file.to, "forward-rollback-return")
                    .is_some_and(|proof| proofs.matches(&file.from, &proof)))
        {
            expected = &file.from;
        }
        if !expected
            .symlink_metadata()
            .is_ok_and(|metadata| metadata.is_file())
        {
            return Some(expected.clone());
        }
    }
    None
}

fn move_progress<'a>(record: &'a Record, path: &Path, step: &str) -> Option<&'a runs::Original> {
    record
        .originals
        .iter()
        .find(|entry| entry.text == step && same_path(&entry.path, path))
}

fn untouched_forward(file: &MovedFile, originals: &[runs::Original]) -> bool {
    if missing(&file.to)
        && originals
            .iter()
            .any(|entry| entry.text == "forward-batch" && same_path(&entry.path, &file.to))
    {
        return originals
            .iter()
            .find(|entry| entry.text == "forward-source" && same_path(&entry.path, &file.to))
            .is_some_and(|entry| {
                Proof::read(&file.from).is_some_and(|proof| {
                    proof.owner == entry.sha256 && proof.digest == entry.written
                })
            });
    }
    // A paired log's original identity is recorded even before its transfer starts.
    let preproved_log = file.kind == FileKind::Record && has_extension(&file.to, &["done"]);
    !originals.iter().any(|entry| {
        (matches!(
            entry.text.as_str(),
            "forward"
                | "forward-renamed"
                | "forward-copied"
                | "forward-copy-owner"
                | "forward-copy-digest"
                | "forward-cleanup"
                | "forward-edit"
                | "forward-edit-before-owner"
                | "forward-edit-owner"
                | "forward-rollback-return"
        ) || (!preproved_log && entry.text == "forward-source"))
            && same_path(&entry.path, &file.to)
    }) && missing(&file.to)
        && file
            .from
            .symlink_metadata()
            .is_ok_and(|meta| meta.is_file())
}

fn recorded_proof(record: &Record, at: &Path, step: &str) -> Option<Proof> {
    let entry = move_progress(record, at, step)?;
    Some(Proof {
        owner: entry.sha256.clone(),
        digest: entry.written.clone(),
    })
}

fn missing(path: &Path) -> bool {
    path.symlink_metadata()
        .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
}

fn transferred_proof(
    record: &Record,
    from: &Path,
    to: &Path,
    reverse: bool,
) -> Option<(Via, Proof)> {
    transferred_proof_allow_return(record, from, to, reverse, false, Proof::read)
}

fn transferred_proof_allow_return(
    record: &Record,
    from: &Path,
    to: &Path,
    reverse: bool,
    proved_reverse_copy: bool,
    read: impl FnOnce(&Path) -> Option<Proof>,
) -> Option<(Via, Proof)> {
    let digest = if reverse {
        "reverse-copy-digest"
    } else {
        "forward-copy-digest"
    };
    if move_progress(record, to, digest).is_some() {
        return None;
    }
    let (source, copy, edit, restored) = if reverse {
        (
            "reverse-source",
            "reverse-copy-owner",
            "reverse-edit-owner",
            "reverse-edit-before-owner",
        )
    } else {
        (
            "forward-source",
            "forward-copy-owner",
            "forward-edit-owner",
            "forward-edit-before-owner",
        )
    };
    let original = recorded_proof(record, to, source)?;
    let (via, initial) = if let Some(copy) = recorded_proof(record, to, copy) {
        if missing(from)
            && recorded_proof(
                record,
                to,
                if reverse {
                    "reverse-cleanup"
                } else {
                    "forward-cleanup"
                },
            )
            .is_none()
        {
            return None;
        }
        (Via::Copied, copy)
    } else if missing(from) || proved_reverse_copy {
        (Via::Renamed, original)
    } else {
        return None;
    };
    let actual = read(to)?;
    if actual == initial
        || [edit, restored]
            .iter()
            .any(|step| recorded_proof(record, to, step).as_ref() == Some(&actual))
    {
        Some((via, actual))
    } else {
        None
    }
}

fn undo_move_proof(record: &Record, file: &MovedFile, proofs: &mut UndoProofs) -> Option<Proof> {
    transferred_proof_allow_return(record, &file.from, &file.to, false, false, |path| {
        proofs.read(path)
    })
    .map(|(_, proof)| proof)
    .or_else(|| {
        missing(&file.from)
            .then(|| recorded_proof(record, &file.from, "reverse-rollback-return"))
            .flatten()
            .filter(|proof| proofs.matches(&file.to, proof))
    })
}

fn resumed_undo(record: &Record, file: &MovedFile, proofs: &mut UndoProofs) -> Option<Resumed> {
    if record.state == State::UndoPending
        && let Some((via, back)) =
            transferred_proof_allow_return(record, &file.to, &file.from, true, false, |path| {
                proofs.read(path)
            })
    {
        let source = if missing(&file.to) {
            None
        } else {
            Some(
                transferred_proof_allow_return(
                    record,
                    &file.from,
                    &file.to,
                    false,
                    via == Via::Copied,
                    |path| proofs.read(path),
                )?
                .1,
            )
        };
        return Some(Resumed {
            via,
            source,
            back,
            original_copy: move_progress(record, &file.from, "reverse-original").is_some(),
        });
    }
    if missing(&file.to) {
        let back = recorded_proof(record, &file.to, "forward-rollback-return")
            .or_else(|| recorded_proof(record, &file.to, "forward-source"))?;
        return proofs.matches(&file.from, &back).then_some(Resumed {
            via: Via::Renamed,
            source: None,
            back,
            original_copy: true,
        });
    }
    let back = recorded_proof(record, &file.to, "forward-source")?;
    recorded_proof(record, &file.to, "forward-copy-owner")?;
    if !proofs.matches(&file.from, &back) {
        return None;
    }
    let (_, source) =
        transferred_proof_allow_return(record, &file.from, &file.to, false, false, |path| {
            proofs.read(path)
        })?;
    Some(Resumed {
        via: Via::Copied,
        source: Some(source),
        back,
        original_copy: true,
    })
}

fn undo_needs_edit(
    record: &Record,
    forward: &Path,
    back: &Path,
    actual: &Proof,
    own: Option<&ExecRow>,
    preflight: bool,
) -> Result<bool, String> {
    if own
        .and_then(|row| row.resumed.as_ref())
        .is_some_and(|resumed| resumed.original_copy)
    {
        return Ok(false);
    }
    let Some(edit) = move_progress(record, forward, "forward-edit") else {
        return Ok(false);
    };
    let before = recorded_proof(record, forward, "forward-edit-before-owner");
    let after = recorded_proof(record, forward, "forward-edit-owner");
    // A reverse copy has a different inode from the forward file. The transfer's
    // proof is the same check in that case, and carries the digest it copied.
    if let Some(row) = own {
        if recorded_proof(record, back, "reverse-edit-owner").as_ref() == Some(actual) {
            return Ok(false);
        }
        let expected = row
            .resumed
            .as_ref()
            .map(|resume| &resume.back)
            .or(row.reviewed_source.as_ref());
        let receipt = if preflight {
            expected == Some(actual)
        } else {
            transferred_proof(record, &row.from, back, true)
                .is_some_and(|(_, proof)| &proof == actual)
                || row
                    .resumed
                    .as_ref()
                    .is_some_and(|proof| &proof.back == actual)
        };
        if !receipt {
            return Err("The returned file's ownership could not be verified.".into());
        }
        if actual.digest == edit.sha256 {
            return Ok(false);
        }
        if actual.digest == edit.written && after.is_some() {
            return Ok(true);
        }
    } else {
        if before.as_ref() == Some(actual)
            || recorded_proof(record, back, "reverse-edit-owner").as_ref() == Some(actual)
        {
            return Ok(false);
        }
        if after.as_ref() == Some(actual) {
            return Ok(true);
        }
    }
    Err("A group or note changed since its journalled rewrite.".into())
}

fn undo_group_base<'a>(
    record: &Record,
    forward: &'a Path,
    back: &'a Path,
    proof: &Proof,
    own: Option<&ExecRow>,
    preflight: bool,
) -> Result<Option<&'a Path>, String> {
    // A preceding Undo may have put back just some listings. Its receipt authenticates
    // the current group, and its relative paths are already based at the returned name.
    if recorded_proof(record, back, "reverse-edit-owner").as_ref() == Some(proof) {
        return Ok(Some(back.parent().unwrap_or(Path::new(""))));
    }
    if recorded_proof(record, back, "reverse-edit-before-owner").as_ref() == Some(proof) {
        let original_context = move_progress(record, forward, "forward-edit")
            .is_some_and(|edit| proof.digest == edit.written);
        return Ok(Some(
            if original_context { forward } else { back }
                .parent()
                .unwrap_or(Path::new("")),
        ));
    }
    Ok(
        undo_needs_edit(record, forward, back, proof, own, preflight)?
            .then(|| forward.parent().unwrap_or(Path::new(""))),
    )
}

/// An original Undo can merge unrelated edits in a stationary group. The published
/// listing lines must still match their parsed occurrences and exact text.
fn stationary_group_edits_match(text: &str, base: &Path, prefer: &[Edit]) -> bool {
    let reverse: Vec<_> = prefer
        .iter()
        .cloned()
        .map(|mut edit| {
            std::mem::swap(&mut edit.before, &mut edit.after);
            edit
        })
        .collect();
    !reverse.is_empty() && with_edits_body(library_body(text), &reverse, base, true).is_some()
}

fn reverse_note(
    record: &Record,
    changes: &[Change],
    forward: &Path,
    text: &str,
) -> Result<(String, usize), String> {
    let edits: Vec<_> = changes
        .iter()
        .filter(|change| same_path(&change.file, forward) && change.edit.kind == ChangeKind::Link)
        .map(|change| {
            let mut edit = change.edit.clone();
            std::mem::swap(&mut edit.before, &mut edit.after);
            edit
        })
        .collect();
    let checkpoint = move_progress(record, forward, "forward-edit")
        .ok_or("The note has no recorded link edit.")?;
    let restored = links::reverse_reviewed(text, &edits)
        .ok_or("The recorded note link occurrences could not all be matched.")?;
    if crate::update::sha256_hex(restored.as_bytes()) != checkpoint.sha256 {
        return Err("Reversing the recorded links did not reconstruct the original note.".into());
    }
    let count = edits.iter().map(links::changed_destinations).sum();
    Ok((restored, count))
}

/// What a write's [`preflight`] refuses, refused for undo before the first file goes back: every
/// file and every library file it would rewrite is free, and every library file would take its
/// lines. Without it a refusal came from the gate after every file had moved back.
fn undo_preflight(
    record: &Record,
    rows: &[ExecRow],
    setup: &Setup,
    gate: &mut dyn MoveGate,
) -> Result<Vec<(PathBuf, Proof)>, Failure> {
    let fail = |path: &Path, why| Failure {
        path: path.to_path_buf(),
        why,
    };
    for row in rows {
        let path = if row.resumed.is_some() {
            &row.to
        } else {
            &row.from
        };
        gate.free(path).map_err(|why| fail(path, why))?;
        if row
            .resumed
            .as_ref()
            .is_some_and(|resume| resume.source.is_some())
        {
            gate.free(&row.from).map_err(|why| fail(&row.from, why))?;
        }
        if let Some(source) = &row.reviewed_source
            && !source.is_at(&row.from)
        {
            return Err(fail(
                &row.from,
                "The file changed before undo could transfer it.".into(),
            ));
        }
        #[cfg(windows)]
        if row.reviewed_source.is_some() {
            crate::files::check_move_delete_sharing(&row.from).map_err(|error| {
                fail(
                    &row.from,
                    format!("The file cannot be renamed or removed. {error}"),
                )
            })?;
        }
        if let Some(resume) = &row.resumed
            && !resume.back.is_at(&row.to)
        {
            return Err(fail(
                &row.to,
                "The returned file no longer matches its receipt.".into(),
            ));
        }
    }
    let map = Mapping {
        pairs: rows
            .iter()
            .enumerate()
            .map(|(i, r)| (i, r.from.clone(), r.to.clone()))
            .collect(),
        dirs: setup.dirs.clone(),
        exact: unsigned::pins_paths(record),
    };
    let mut reviewed = Vec::new();
    let mut planned_groups = Vec::new();
    for file in &setup.library_files {
        let text = read_library(file).map_err(|why| fail(file, why))?;
        let proof = Proof::for_text(file, &text).ok_or_else(|| {
            fail(
                file,
                "The group's identity or contents could not be checked.".into(),
            )
        })?;
        reviewed.push((file.clone(), proof));
        let own = rows.iter().position(|r| {
            same_path(&r.from, file) || (r.resumed.is_some() && same_path(&r.to, file))
        });
        if map.exact && own.is_some_and(|i| !rows[i].group) {
            continue;
        }
        let (forward, at, current) =
            own.map_or((file.as_path(), file.as_path(), file.as_path()), |i| {
                let row = &rows[i];
                (
                    row.from.as_path(),
                    row.to.as_path(),
                    if row.resumed.is_some() {
                        row.to.as_path()
                    } else {
                        row.from.as_path()
                    },
                )
            });
        if !same_path(current, file) || planned_groups.iter().any(|p: &PathBuf| same_path(p, at)) {
            continue;
        }
        planned_groups.push(at.to_path_buf());
        let Some((_, proof)) = reviewed.last() else {
            continue;
        };
        let base_after = at.parent().unwrap_or(Path::new(""));
        let prefer = setup.edits_for(forward);
        let base_before =
            match undo_group_base(record, forward, at, proof, own.map(|i| &rows[i]), true) {
                Ok(None) => continue,
                Ok(Some(base)) => base,
                Err(_)
                    if setup.skip_oversized
                        && own.is_none()
                        && !map.exact
                        && stationary_group_edits_match(&text, base_after, &prefer) =>
                {
                    base_after
                }
                Err(why) => return Err(fail(file, why)),
            };
        let planned = plan_edits(&text, base_before, base_after, &map, &prefer, own)
            .map_err(|why| fail(file, why))?;
        if let Some(planned) = planned {
            let next = apply_edits(&text, &planned.edits, &planned.expect, &planned.base)
                .map_err(|why| fail(file, why))?;
            unsigned::check_rewrite(record, forward, &next).map_err(|why| fail(file, why))?;
            gate.free(file).map_err(|why| fail(file, why))?;
        } else {
            unsigned::check_rewrite(record, forward, &text).map_err(|why| fail(file, why))?;
        }
    }
    Ok(reviewed)
}

fn folded_link_name(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy().to_lowercase())
        .collect::<Vec<_>>()
        .join("\0")
}

fn missing_link_ignores_case(path: &Path) -> Option<bool> {
    #[cfg(any(windows, target_os = "macos"))]
    {
        crate::files::move_directory_ignores_case(path.parent()?)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = path;
        None
    }
}

/// A vanished name has no canonical spelling. Case flags alone cannot rule out Unicode
/// equivalence, so only rule it out when a pair of ASCII components differs on its own.
fn missing_unicode_alias(target: &Path, candidate: &Path) -> bool {
    let mut target = target.components();
    let mut candidate = candidate.components();
    let mut unicode = false;
    loop {
        match (target.next(), candidate.next()) {
            (Some(a), Some(b)) => {
                let a = a.as_os_str().as_encoded_bytes();
                let b = b.as_os_str().as_encoded_bytes();
                if a != b && (!a.is_ascii() || !b.is_ascii()) {
                    unicode = true;
                } else if !a.eq_ignore_ascii_case(b) {
                    return false;
                }
            }
            (None, None) => return unicode,
            _ => return false,
        }
    }
}

fn review_undo_links(
    record: &Record,
    rows: &[ExecRow],
    moved: &Moved,
    stay: &[usize],
) -> Result<BTreeSet<PathBuf>, Failure> {
    let fail = |path: &Path, why| Failure {
        path: path.to_path_buf(),
        why,
    };
    let mut kept_targets = BTreeMap::new();
    let mut folded_targets = BTreeMap::new();
    let mut kept_proofs = UndoProofs::default();
    if rows.iter().any(|row| row.links) {
        for file in stay.iter().map(|&i| &moved.files[i]) {
            let original = std::iter::once((&file.from, true));
            for (path, original) in original.chain(file.done.then_some((&file.to, false))) {
                let path = canon(path);
                let claim = Some((file, original));
                folded_targets
                    .entry(folded_link_name(&path))
                    .and_modify(|binding| *binding = None)
                    .or_insert(claim);
                kept_targets
                    .entry(path)
                    .and_modify(|match_| *match_ = None)
                    .or_insert(claim);
            }
        }
    }
    let unicode_targets: Vec<_> = kept_targets
        .keys()
        .filter(|path| !path.as_os_str().as_encoded_bytes().is_ascii())
        .collect();
    let mut needed = BTreeSet::new();
    for row in rows.iter().filter(|row| row.links) {
        let current = if row.resumed.is_some() {
            &row.to
        } else {
            &row.from
        };
        let checkpoint = move_progress(record, &row.from, "forward-edit");
        if checkpoint.is_none() && kept_targets.is_empty() {
            continue;
        }
        let text = links::recovery_note_text(current, checkpoint).ok_or_else(|| {
            fail(
                current,
                "The note's original link edit cannot be checked.".into(),
            )
        })?;
        let actual = Proof::for_text(current, &text).ok_or_else(|| {
            fail(
                current,
                "The note changed while its link edit was checked.".into(),
            )
        })?;
        let restored = if checkpoint.is_some()
            && undo_needs_edit(record, &row.from, &row.to, &actual, Some(row), true)
                .map_err(|why| fail(current, why))?
        {
            reverse_note(record, &moved.changes, &row.from, &text)
                .map_err(|why| fail(current, why))?
                .0
        } else {
            text
        };
        if !kept_targets.is_empty()
            && let Some(base) = row.to.parent()
        {
            for link in links::undo_links(&restored, base) {
                let target = canon(&link.target);
                let binding = if let Some(binding) = kept_targets.get(&target) {
                    Some(*binding)
                } else if missing(&link.target)
                    && if target.as_os_str().as_encoded_bytes().is_ascii() {
                        unicode_targets
                            .iter()
                            .any(|candidate| missing_unicode_alias(&target, candidate))
                    } else {
                        kept_targets
                            .keys()
                            .any(|candidate| missing_unicode_alias(&target, candidate))
                    }
                {
                    return Err(fail(
                        current,
                        format!(
                            "A restored link to {} has an ambiguous Unicode spelling for a file outside Undo.",
                            link.target.display()
                        ),
                    ));
                } else if missing(&link.target)
                    && let Some(folded) = folded_targets.get(&folded_link_name(&target))
                {
                    // Existing names have an exact resolution. Only a missing name has lost
                    // the filesystem's spelling, and even then the directory may care about case.
                    match missing_link_ignores_case(&target) {
                        Some(true) => match folded {
                            Some((file, original)) => {
                                let path = if *original { &file.from } else { &file.to };
                                // Folding a leaf name says nothing about distinct parent directories.
                                (canon(path).parent() == target.parent()).then_some(*folded)
                            }
                            None => Some(None),
                        },
                        Some(false) => None,
                        None => {
                            return Err(fail(
                                current,
                                format!(
                                    "A restored link to {} is ambiguous because its own directory's case behavior cannot be verified.",
                                    link.target.display(),
                                ),
                            ));
                        }
                    }
                } else {
                    None
                };
                let Some(binding) = binding else {
                    continue;
                };
                let proved = binding.and_then(|(file, original)| {
                    let (path, proof) = if original {
                        (
                            &file.from,
                            recorded_proof(record, &file.to, "forward-source").or_else(|| {
                                recorded_proof(record, &file.to, "forward-reviewed-source")
                            }),
                        )
                    } else {
                        (&file.to, undo_move_proof(record, file, &mut kept_proofs))
                    };
                    proof
                        .filter(|proof| kept_proofs.matches(&target, proof))
                        .map(|_| path)
                });
                let Some(path) = proved else {
                    return Err(fail(
                        current,
                        format!(
                            "A restored link to {} cannot be verified because that file stays outside Undo.",
                            shown(&link.target)
                        ),
                    ));
                };
                needed.insert(path.clone());
            }
        }
    }
    Ok(needed)
}

/// Undoes one move: the files that are still the ones it moved go back, the lines are put back
/// as they said, and the record is marked "undone". It is the machine of a write run the other
/// way, so it is refused, rolled back and reported the same.
pub fn undo(
    path: &Path,
    record: &Record,
    library: &Path,
    gate: &mut dyn MoveGate,
    files: &mut dyn Files,
) -> Report {
    undo_reviewed(
        path,
        record,
        library,
        gate,
        files,
        UndoApproval::Current,
        GateLocking::Gate,
    )
}

/// Undoes the exact record revision read for review, with an explicit gate lock
/// contract. Obtain the token with [`runs::load_with_revision`].
pub fn undo_with_revision(
    path: &Path,
    record: &Record,
    revision: &runs::RecordRevision,
    library: &Path,
    gate: &mut dyn MoveGate,
    files: &mut dyn Files,
    locking: GateLocking,
) -> Report {
    undo_reviewed(
        path,
        record,
        library,
        gate,
        files,
        UndoApproval::Revision(revision),
        locking,
    )
}

/// Undoes an approved v1 move only while the journal and all file proofs still
/// match the observations returned when the user reviewed it.
pub fn undo_legacy_with_approval(
    path: &Path,
    record: &Record,
    approval: &LegacyMoveApproval,
    library: &Path,
    gate: &mut dyn MoveGate,
    files: &mut dyn Files,
    locking: GateLocking,
) -> Report {
    undo_reviewed(
        path,
        record,
        library,
        gate,
        files,
        UndoApproval::Legacy(approval),
        locking,
    )
}

enum UndoApproval<'a> {
    Current,
    Revision(&'a runs::RecordRevision),
    Legacy(&'a LegacyMoveApproval),
}

fn undo_rows(
    record: &Record,
    moved: &Moved,
    selected: &[usize],
    proofs: &mut UndoProofs,
) -> Vec<ExecRow> {
    selected
        .iter()
        .filter_map(|&i| {
            let file = &moved.files[i];
            let resumed = resumed_undo(record, file, proofs);
            let source = match &resumed {
                Some(resume) => resume.source.clone(),
                None => Some(undo_move_proof(record, file, proofs)?),
            };
            Some(ExecRow {
                from: file.to.clone(),
                to: file.from.clone(),
                sha256: source
                    .as_ref()
                    .map_or_else(String::new, |proof| proof.digest.clone()),
                links: file.links,
                with: file
                    .with
                    .and_then(|k| selected.iter().position(|&j| j == k)),
                resumed,
                reviewed_source: source,
                history: file.kind == FileKind::Record,
                paired_history: false,
                group: file.kind == FileKind::Library,
            })
        })
        .collect()
}

fn undo_reviewed(
    path: &Path,
    record: &Record,
    library: &Path,
    gate: &mut dyn MoveGate,
    files: &mut dyn Files,
    approval: UndoApproval<'_>,
    locking: GateLocking,
) -> Report {
    let mut report = Report::default();
    let reviewed = match approval {
        UndoApproval::Current => None,
        UndoApproval::Revision(revision) => Some(revision),
        UndoApproval::Legacy(approval) => Some(&approval.revision),
    };
    if !matches!(approval, UndoApproval::Legacy(_))
        && let Some(why) = runs::move_refusal(record)
    {
        report.start_error = Some(why);
        return report;
    }
    let history_count = record.moved.as_ref().map_or(0, |moved| {
        moved
            .files
            .iter()
            .filter(|file| {
                file.done && file.kind == FileKind::Record && has_extension(&file.to, &["json"])
            })
            .count()
    });
    let history = match runs::RunHistoryLock::for_move(history_count) {
        Ok(history) => history,
        Err(error) => {
            report.start_error = Some(error.to_string());
            return report;
        }
    };
    let lock = match runs::RunLock::for_write_admitted(path, &history).and_then(|lock| {
        if let Some(expected) = reviewed {
            expected.check(path, &lock)?;
        } else {
            runs::check_written_record(path, library, record, &lock)?;
        }
        Ok(lock)
    }) {
        Ok(lock) => lock,
        Err(e) => {
            report.start_error = Some(e.to_string());
            return report;
        }
    };
    let Some((disk, revision)) = runs::load_with_revision(path, library) else {
        report.start_error = Some("The move journal could not be read back.".into());
        return report;
    };
    if reviewed.is_some_and(|expected| expected != &revision) {
        report.start_error = Some("The move journal no longer has the reviewed revision.".into());
        return report;
    }
    let revision = reviewed.cloned().unwrap_or(revision);
    if let Err(error) = reviewed.map_or_else(
        || runs::check_written_record(path, library, record, &lock),
        |expected| expected.check(path, &lock),
    ) {
        report.start_error = Some(error.to_string());
        return report;
    }
    if disk != *record {
        report.start_error = Some("The caller's move and the reviewed revision differ.".into());
        return report;
    }
    let record = &disk;
    if let Some(failure) = unsigned::changed_path(record) {
        Journal::refuse_undo_preflight(failure, &mut report, record);
        return report;
    }
    let mut adopt_unsigned = false;
    if let UndoApproval::Legacy(approval) = approval {
        match revision.legacy_move_is_unsigned(record, library) {
            Ok(unsigned) if unsigned == approval.unsigned && canon(library) == approval.library => {
                if unsigned
                    && approval
                        .return_root
                        .as_ref()
                        .is_some_and(|root| canon(root) != *root)
                {
                    report.start_error = Some(
                        "The chosen return folder no longer resolves to the approved location."
                            .into(),
                    );
                    return report;
                }
                adopt_unsigned = unsigned;
            }
            Ok(_) => {
                report.start_error =
                    Some("The library or move journal no longer matches its review.".into());
                return report;
            }
            Err(error) => {
                report.start_error = Some(error.to_string());
                return report;
            }
        }
    }
    if !adopt_unsigned
        && record.version == runs::RECORD_VERSION
        && let Some(review) = legacy_case_review(record, library)
    {
        report.start_error = review.conflicts.first().map(|(_, why)| why.clone());
        report.kept = review.conflicts;
        report.record = Some(disk);
        return report;
    }
    let other = record.moved.as_ref().and_then(|moved| {
        if adopt_unsigned {
            match approval {
                UndoApproval::Legacy(approved) if moved.start == Start::Library => {
                    approved.return_root.as_deref()
                }
                _ => None,
            }
        } else {
            moved.library_from.as_deref()
        }
    });
    if let Some(missing) = std::iter::once(library)
        .chain(other)
        .find(|dir| !dir.is_dir())
    {
        report.start_error = Some(format!(
            "{} must be available before Undo can start.",
            shown(missing)
        ));
        report.kept.push((
            missing.to_path_buf(),
            "the library folder is unavailable".into(),
        ));
        report.record = Some(disk);
        return report;
    }
    let mut library_locks = match MoveLocks::take(library, other, locking) {
        Ok(locks) => locks,
        Err(e) => {
            report.start_error = Some(e.to_string());
            return report;
        }
    };
    let legacy_selection =
        matches!(approval, UndoApproval::Current) && legacy_note_selection(record);
    let upgraded = if record.version == runs::RECORD_VERSION {
        let review = match approval {
            UndoApproval::Legacy(approval) if adopt_unsigned => Ok(unsigned::review(
                record,
                library,
                approval.return_root.as_deref(),
            )),
            UndoApproval::Current | UndoApproval::Legacy(_) => {
                legacy_move_review(record, library, legacy_selection).map(|(review, record)| {
                    (
                        review,
                        record.map(|record| (record, unsigned::Confirmation::default())),
                    )
                })
            }
            UndoApproval::Revision(_) => {
                report.start_error =
                    Some("This older move needs the file proofs from its review.".into());
                return report;
            }
        };
        match review {
            Ok((_, Some((upgraded, confirmation))))
                if match approval {
                    UndoApproval::Current => true,
                    UndoApproval::Legacy(approval) => {
                        upgraded.originals == approval.evidence
                            && confirmation == approval.confirmation
                    }
                    UndoApproval::Revision(_) => false,
                } =>
            {
                Some(upgraded)
            }
            Ok((_, Some(_))) => {
                report.start_error = Some(
                    "A file no longer matches the legacy move review. Review it again.".into(),
                );
                return report;
            }
            Ok((review, None)) => {
                report.kept = review.conflicts;
                report.start_error =
                    Some("Review the unresolved paths before recovering this older move.".into());
                return report;
            }
            Err(why) => {
                report.start_error = Some(why);
                return report;
            }
        }
    } else {
        if matches!(approval, UndoApproval::Legacy(_)) {
            report.start_error =
                Some("The journal no longer matches the legacy move review.".into());
            return report;
        }
        None
    };
    let record = upgraded.as_ref().unwrap_or(record);
    let mut proofs = UndoProofs::default();
    let skip_oversized = reviewed.is_none();
    let (plan, moved) = plan_owned_undo(
        record,
        library,
        &mut proofs,
        skip_oversized,
        legacy_selection,
    );
    report.kept.extend(plan.kept.iter().cloned());
    for gone in &plan.gone {
        report
            .kept
            .push((gone.clone(), "it is not there any more".to_string()));
    }
    let Some(UndoFiles {
        moved: m,
        parents,
        stay,
    }) = moved.filter(|_| plan.refusal.is_none())
    else {
        report.start_error = plan.refusal;
        report.record = Some(disk);
        return report;
    };
    if let UndoApproval::Legacy(approval) = approval
        && parents != approval.parents
    {
        report.start_error = Some("A move parent no longer matches the legacy review.".into());
        return report;
    }
    if !adopt_unsigned && let Err(error) = runs::require_signed_move(path) {
        report.start_error = Some(error.to_string());
        return report;
    }
    let mut rows = undo_rows(record, &m, &plan.rows, &mut proofs);
    if let Err(error) = check_legacy_edit_copies(&mut rows, files, reviewed.is_some()) {
        report.start_error = Some(error);
        return report;
    }
    let _history = match lock_histories(
        plan.rows
            .iter()
            .map(|&i| &m.files[i])
            .filter(|file| file.kind == FileKind::Record)
            .map(|file| (file.to.as_path(), file.from.as_path())),
        |log| {
            m.files.iter().any(|file| {
                file.kind == FileKind::Record
                    && same_path(&file.from, log)
                    && missing(&file.to)
                    && recorded_proof(record, &file.to, "forward-source")
                        .is_some_and(|proof| proof.is_at(log))
            })
        },
        &history,
    ) {
        Ok(locks) => locks,
        Err(error) => {
            report.start_error = Some(error);
            return report;
        }
    };
    if rows.len() != plan.rows.len() {
        report.start_error = Some("A file changed after the undo was planned.".into());
        return report;
    }
    let made = record.folders.clone();
    let removable = move |dir: &Path| {
        let d = canon(dir);
        made.iter().any(|f| same_path(&canon(f), &d))
    };
    let library_files =
        match move_library_files_with_policy(library, m.library_from.as_deref(), skip_oversized) {
            Ok(files) => files,
            Err(why) => {
                report.start_error = Some(why);
                return report;
            }
        };
    if let Err(error) = journal_paths(
        library,
        rows.iter()
            .flat_map(|row| [row.from.as_path(), row.to.as_path()])
            .chain(library_files.iter().map(PathBuf::as_path))
            .chain([library, path]),
    ) {
        report.start_error = Some(error);
        return report;
    }
    let referrers = if rows.is_empty() {
        BTreeSet::new()
    } else {
        staying_referrer_paths(&m, &stay, legacy_selection)
    };
    let link_targets = match review_undo_links(record, &rows, &m, &stay) {
        Ok(paths) => paths,
        Err(conflict) => {
            Journal::refuse_undo_preflight(conflict, &mut report, &disk);
            return report;
        }
    };
    let targets = match reserve_targets(
        &rows,
        library_files
            .iter()
            .chain(&referrers)
            .chain(&link_targets)
            .map(PathBuf::as_path),
        &parents,
        history.handles_for_move(history_count),
    ) {
        Ok(targets) => targets,
        Err(error) => {
            report.start_error = Some(error);
            return report;
        }
    };
    if upgraded.is_some()
        && let Err(error) = reserve_move_record(record, &rows, &library_files, library)
    {
        report.start_error = Some(error);
        return report;
    }
    if reviewed.is_some()
        && let Err(error) = check_transfer_backend(&rows, files)
    {
        report.start_error = Some(error);
        return report;
    }
    let mut setup = Setup {
        library,
        other_library: m.library_from.as_deref(),
        dirs: m
            .library_from
            .as_ref()
            .map(|from| (library.to_path_buf(), from.clone())),
        library_files,
        skip_oversized,
        reviewed_groups: Vec::new(),
        changes: &m.changes,
        removable: &removable,
    };
    let mut pending = record.clone();
    pending.moved = Some(m.clone());
    if legacy_selection && let Some(moved) = &mut pending.moved {
        // Remember the subset the original v1 caller chose to return. A restart may finish
        // that Undo, while notes reported as kept continue to be listed at their current paths.
        for (i, file) in moved.files.iter_mut().enumerate() {
            file.done = plan.rows.contains(&i);
        }
    }
    let mut journal = Journal {
        lock: std::rc::Rc::new(lock),
        record: pending,
        path: path.to_path_buf(),
        library: library.to_path_buf(),
        revision,
        undo: true,
        legacy_hooks: reviewed.is_none() && !files.provides_move_proofs(),
        legacy_copies: BTreeMap::new(),
        skip_oversized,
        targets: &targets,
        final_groups: None,
    };
    setup.reviewed_groups = match library_locks.call(|| undo_preflight(record, &rows, &setup, gate))
    {
        Ok(Ok(groups)) => groups,
        Ok(Err(conflict)) => {
            Journal::refuse_undo_preflight(conflict, &mut report, &disk);
            return report;
        }
        Err(error) => {
            report.start_error = Some(error.to_string());
            return report;
        }
    };
    if let Err(conflict) = check_group_revisions(&setup.reviewed_groups) {
        Journal::refuse_undo_preflight(conflict, &mut report, &disk);
        return report;
    }
    for path in referrers.iter().chain(&link_targets) {
        if let Err(error) = targets.check_parents(path, path) {
            Journal::refuse_undo_preflight(
                Failure {
                    path: path.to_path_buf(),
                    why: error.to_string(),
                },
                &mut report,
                &disk,
            );
            return report;
        }
    }
    if !stay.is_empty() && !rows.is_empty() {
        let checked = review_undo_links(record, &rows, &m, &stay).and_then(|paths| {
            if paths == link_targets
                && staying_referrer_paths(&m, &stay, legacy_selection) == referrers
            {
                Ok(())
            } else {
                Err(Failure {
                    path: library.to_path_buf(),
                    why: "The import paths used to verify Undo changed. Review the move again."
                        .into(),
                })
            }
        });
        if let Err(conflict) = checked {
            Journal::refuse_undo_preflight(conflict, &mut report, &disk);
            return report;
        }
    }
    if plan_owned_undo(
        record,
        library,
        &mut proofs,
        skip_oversized,
        legacy_selection,
    )
    .0 != plan
    {
        Journal::refuse_undo_preflight(
            Failure {
                path: library.to_path_buf(),
                why: "The move changed while undo was being prepared.".into(),
            },
            &mut report,
            &disk,
        );
        return report;
    }
    if let Err(failure) = move_membership(&setup, &[], &[]) {
        Journal::refuse_undo_preflight(failure, &mut report, &disk);
        return report;
    }
    journal
        .record
        .originals
        .retain(|entry| entry.text != "conflict");
    if adopt_unsigned {
        journal.record.state = State::UndoPending;
        match journal.record.adopt_legacy_move_locked(
            path,
            library,
            &disk,
            &journal.revision,
            &journal.lock,
        ) {
            Ok(revision) => journal.revision = revision,
            Err(error) => {
                report.close_error = Some(error.to_string());
                report.record = runs::load(path, library);
                return report;
            }
        }
    }
    run(
        &rows,
        &setup,
        gate,
        files,
        &mut journal,
        &mut report,
        &mut library_locks,
    );
    if report.close_error.is_some() {
        report.record = runs::load(path, library);
        return report;
    }
    journal.record.state = if report.rolled_back.is_some()
        || !report.failed.is_empty()
        || !report.leftovers.is_empty()
        || journal
            .record
            .originals
            .iter()
            .any(|entry| entry.text == "conflict")
    {
        State::UndoPending
    } else {
        State::Undone
    };
    report.closed = journal.flush(&mut report);
    report.record = runs::load(path, library);
    report
}

#[cfg(test)]
#[path = "moves_tests.rs"]
mod tests;
