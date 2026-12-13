//! The library as a pane lists it: one row per group, section and note, in the order the files
//! are written, with what is folded left out; and the questions a pane asks of a library and a
//! path (is this file listed, which note is it, how is a link to it written). Pure: no drawing,
//! no app strings. Moved from mdedit's library pane, so that a second app's Notes face draws
//! the same tree.

use super::{Entry, Group, Library};
use crate::paths::{canonical_or_absolute, same_path};
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

/// What a row stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A library file. Its key is the file.
    Group,
    /// A heading inside one.
    Section,
    /// A note: the file it opens, whether that file is gone, and its line in the library file.
    Note {
        path: PathBuf,
        missing: bool,
        line: usize,
    },
    /// The row a name is being typed in for something that is not there yet.
    Editing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub kind: Kind,
    pub label: String,
    pub depth: u16,
    /// What folding remembers this row by; empty for a note.
    pub key: String,
    /// The headings a section is under, itself last; empty for the others.
    pub section: Vec<String>,
    /// Where a group's new notes go, as its `home:` line writes it; `None` when the line is
    /// not there, and for every row that is not a group.
    pub home: Option<String>,
}

/// The key a group or a section is remembered by: the library file, then the headings.
pub fn key_of(file: &Path, section: &[String]) -> String {
    let mut key = file.to_string_lossy().into_owned();
    for s in section {
        key.push('\u{1}');
        key.push_str(s);
    }
    key
}

/// The rows of `library`, in the order the files are written, leaving out what is under a key
/// in `folded` (the row with the key stays; what is inside it goes).
pub fn rows(library: &Library, folded: &HashSet<String>) -> Vec<Row> {
    let mut rows = Vec::new();
    for group in &library.groups {
        let key = key_of(&group.file, &[]);
        let shut = folded.contains(&key);
        rows.push(Row {
            kind: Kind::Group,
            label: group.name.clone(),
            depth: 0,
            key,
            section: Vec::new(),
            home: group.home.as_deref().map(|h| home_of(h, &library.dir)),
        });
        if shut {
            continue;
        }
        let note = |e: &Entry, depth: u16| Row {
            kind: Kind::Note {
                path: e.path.clone(),
                missing: e.missing,
                line: e.line,
            },
            label: e.title.clone(),
            depth,
            key: String::new(),
            section: Vec::new(),
            home: None,
        };
        // The notes written before the first heading belong to the group itself.
        rows.extend(
            group
                .entries
                .iter()
                .filter(|e| e.sections.is_empty())
                .map(|e| note(e, 1)),
        );
        for section in &group.sections {
            // A section inside a folded one is not listed at all.
            if (1..section.len()).any(|n| folded.contains(&key_of(&group.file, &section[..n]))) {
                continue;
            }
            let key = key_of(&group.file, section);
            let depth = u16::try_from(section.len()).unwrap_or(u16::MAX);
            rows.push(Row {
                kind: Kind::Section,
                label: section.last().cloned().unwrap_or_default(),
                depth,
                key: key.clone(),
                section: section.clone(),
                home: None,
            });
            if folded.contains(&key) {
                continue;
            }
            rows.extend(
                group
                    .entries
                    .iter()
                    .filter(|e| e.sections == *section)
                    .map(|e| note(e, depth.saturating_add(1))),
            );
        }
    }
    rows
}

/// Where a note dropped between two rows of the tree goes in the manual sort ([`note_drop`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteDrop {
    /// The row of the group whose file it goes into: its file is the group whose
    /// `key_of(&group.file, &[])` is that row's key.
    pub group: usize,
    /// The heading path it goes under; empty for the group's own notes.
    pub section: Vec<String>,
    /// The line of the note it goes just above ([`super::move_note_before`],
    /// [`super::add_note_before`]); `None` for the end of `section`'s own notes
    /// ([`super::move_note`], [`super::move_note_in_group`], [`super::add_note_in_group`]).
    pub before: Option<usize>,
}

/// Where a note dropped between row `at - 1` and row `at` of `rows` goes, `at` being the place a
/// drag gives (`dnd::place::Place::Before(at)` in `mdshared-ui`; `rows.len()` is after the last
/// row): just above the note on row `at`, in that note's section; or, when row `at` is a heading
/// (or there is none), at the end of the place row `at - 1` belongs to: the section of the note
/// on it, the section or group it is the heading of. `None` above the first group, and next to a
/// row a name is being typed in. Pure: the rows hold all it needs.
pub fn note_drop(rows: &[Row], at: usize) -> Option<NoteDrop> {
    let prev = at.checked_sub(1)?;
    if rows.get(prev)?.kind == Kind::Editing
        || rows.get(at).is_some_and(|r| r.kind == Kind::Editing)
    {
        return None;
    }
    let (row, before) = match rows.get(at) {
        Some(Row {
            kind: Kind::Note { line, .. },
            ..
        }) => (at, Some(*line)),
        _ => (prev, None),
    };
    let (place, section) = match rows[row].kind {
        Kind::Note { .. } => {
            let depth = rows[row].depth;
            let head = (0..row).rev().find(|&i| rows[i].depth < depth)?;
            (head, rows[head].section.clone())
        }
        _ => (row, rows[row].section.clone()),
    };
    let group = (0..=place).rev().find(|&i| rows[i].kind == Kind::Group)?;
    Some(NoteDrop {
        group,
        section,
        before,
    })
}

/// The group a group dropped between row `at - 1` and row `at` of `rows` goes just above, as the
/// index of its row; `None` for after the last group. A drop among a group's sections and notes
/// goes after that group, above the next. For [`super::order::Order::move_group`], with the
/// file of the group on that row.
pub fn group_drop(rows: &[Row], at: usize) -> Option<usize> {
    (at..rows.len()).find(|&i| rows[i].kind == Kind::Group)
}

/// A path with its `.` and `..` folded away, by its text alone: a note linked as
/// `../notes/a.md` from the library folder and the tab that opened `notes/a.md` are one file.
pub(super) fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Whether two paths are the same note: the same file once `.` and `..` are folded away, with
/// the platform's idea of case. Text only, so a row can ask it every frame.
pub fn same_note(a: &Path, b: &Path) -> bool {
    same_path(&lexical(a), &lexical(b))
}

/// The note entry of any group that names `file`, and its group. Only entries with the same
/// basename need a disk lookup, so opening an unlisted note does not probe unrelated files.
pub fn listing<'a>(library: &'a Library, file: &Path) -> Option<(&'a Group, &'a Entry)> {
    let name = file.file_name()?.to_string_lossy().to_lowercase();
    let names = std::cell::OnceCell::new();
    library.entries().find(|(_, entry)| {
        same_note(&entry.path, file)
            || entry.path.file_name().is_some_and(|name_at| {
                name_at.to_string_lossy().to_lowercase() == name
                    && names.get_or_init(|| resolved_match(file))(&entry.path)
            })
    })
}

/// Finds a listing by resolved identity even if a symlink or hard link has a different name.
/// Use this for ownership decisions. It may inspect every entry in the library.
pub fn listing_resolved<'a>(library: &'a Library, file: &Path) -> Option<(&'a Group, &'a Entry)> {
    file.file_name()?;
    library
        .entries()
        .find(|(_, e)| same_note(&e.path, file))
        .or_else(|| {
            let names = resolved_match(file);
            library.entries().find(|(_, e)| names(&e.path))
        })
}

#[cfg(unix)]
pub(crate) type FileIdentity = (u64, u64);
#[cfg(windows)]
pub(crate) type FileIdentity = crate::runs::file_id_windows::FileId;
#[cfg(not(any(unix, windows)))]
pub(crate) type FileIdentity = PathBuf;

#[cfg(test)]
thread_local! {
    pub(crate) static IDENTITY_PROBES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) fn file_identity(path: &Path) -> Option<FileIdentity> {
    #[cfg(test)]
    IDENTITY_PROBES.with(|count| count.set(count.get() + 1));
    read_identity(path)
}

/// Compares candidates against one reference, including aliases with different names.
pub(crate) fn resolved_match(file: &Path) -> impl Fn(&Path) -> bool {
    let identity = file_identity(file);
    let canonical = std::cell::OnceCell::new();
    move |path| {
        if same_note(path, file) {
            return true;
        }
        if let (Some(expected), Some(actual)) = (&identity, file_identity(path)) {
            return *expected == actual;
        }
        same_path(
            canonical.get_or_init(|| canonical_or_absolute(file)),
            &canonical_or_absolute(path),
        )
    }
}

#[cfg(unix)]
fn read_identity(path: &Path) -> Option<FileIdentity> {
    use std::os::unix::fs::MetadataExt;
    let meta = path.metadata().ok()?;
    Some((meta.dev(), meta.ino()))
}

#[cfg(windows)]
fn read_identity(path: &Path) -> Option<FileIdentity> {
    crate::runs::file_id_windows::read_following(path)
}

#[cfg(not(any(unix, windows)))]
fn read_identity(path: &Path) -> Option<FileIdentity> {
    std::fs::canonicalize(path).ok()
}

/// The library as the app shows it: a library file that only names a note is not a group. A
/// note made in the library folder (by an older version, or by hand) is a `.md` file the reader
/// takes for a library file; when another library file lists it as a note and it lists no note
/// of its own, it is that note and nothing else, and is left out here. Headings in it are not
/// sections of a group (a note is written in with headings at once). A library file that lists
/// notes of its own is kept even when another lists it: a library may link one file from
/// another on purpose.
pub fn without_notes(full: &Library) -> Library {
    let mut groups = Vec::with_capacity(full.groups.len());
    let identities = std::cell::OnceCell::new();
    for group in &full.groups {
        let hidden = group.entries.is_empty()
            && (full.entries().any(|(_, e)| same_note(&e.path, &group.file))
                || match file_identity(&group.file) {
                    Some(id) => identities
                        .get_or_init(|| {
                            full.entries()
                                .filter_map(|(_, e)| file_identity(&e.path))
                                .collect::<HashSet<_>>()
                        })
                        .contains(&id),
                    None => listing_resolved(full, &group.file).is_some(),
                });
        if !hidden {
            groups.push(group.clone());
        }
    }
    Library {
        dir: full.dir.clone(),
        omitted: full.omitted,
        groups,
    }
}

/// How a note is written into a library file: relative to the library folder `dir` when it is
/// inside it (so the library can be moved or synced as a whole), as it is otherwise.
pub fn link_path(dir: &Path, note: &Path) -> PathBuf {
    // The dots go first: `std::path::absolute` leaves `..` in place on Unix, where it may cross
    // a symlink, and a `..` stops the walk that resolves a folder which is not on disk yet — so
    // a path spelled with one would keep a different prefix from the library's own.
    let (base, real) = (
        canonical_or_absolute(&lexical(dir)),
        canonical_or_absolute(&lexical(note)),
    );
    match real.strip_prefix(&base) {
        Ok(inside) if !inside.as_os_str().is_empty() => inside.to_path_buf(),
        _ => note.to_path_buf(),
    }
}

/// Whether the library lists the file `path` as a note, in any group.
pub fn lists(library: &Library, path: &Path) -> bool {
    library.entries().any(|(_, e)| same_note(&e.path, path))
}

/// The name of the folder a note is in, as the recent files' menu shows it.
pub fn folder_of(path: &Path) -> Option<String> {
    let name = path.parent()?.file_name()?.to_string_lossy().into_owned();
    (!name.is_empty()).then_some(name)
}

/// Where a group's new notes go, as the group's `home:` line writes it: taken from the library
/// folder when it is inside it (the relative form the line is written in), whole when it is not.
pub fn home_of(home: &Path, dir: &Path) -> String {
    let shown = home
        .strip_prefix(dir)
        .ok()
        .filter(|rest| !rest.as_os_str().is_empty())
        .unwrap_or(home);
    shown.to_string_lossy().replace('\\', "/")
}

/// What a pane says when the library has no rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Empty {
    /// The folder is not there (nothing was ever made, or the setting points nowhere).
    NoFolder,
    /// The folder is there and holds no library file.
    NoNotes,
}

pub fn empty_state(dir: &Path) -> Empty {
    if dir.as_os_str().is_empty() || !dir.is_dir() {
        Empty::NoFolder
    } else {
        Empty::NoNotes
    }
}

/// The foot a pane gives a folder the reader could not read whole: how many groups it shows of
/// how many there are, as "512 of 583 groups shown". `None` when every library file was read.
/// `shown` is what the pane draws, `read` the groups the reader kept (a library file that only
/// names a note is not drawn), and `omitted` the files past the reader's limit.
pub fn omitted_label(shown: usize, read: usize, omitted: usize) -> Option<String> {
    (omitted > 0).then(|| format!("{shown} of {} groups shown", read.saturating_add(omitted)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(title: &str, sections: &[&str]) -> Entry {
        Entry {
            title: title.to_string(),
            path: PathBuf::from(format!("D:/{title}.md")),
            sections: sections.iter().map(|s| (*s).to_string()).collect(),
            line: 1,
            missing: false,
        }
    }

    fn library() -> Library {
        let group = Group {
            name: "Personal".to_string(),
            home: None,
            file: PathBuf::from("D:/lib/personal.md"),
            stamp: crate::files::FileStamp::Missing,
            sections: vec![
                vec!["Money".to_string()],
                vec!["Money".to_string(), "2026".to_string()],
                vec!["Trips".to_string()],
            ],
            entries: vec![
                entry("Inbox", &[]),
                entry("Taxes", &["Money"]),
                entry("This year", &["Money", "2026"]),
                entry("Japan", &["Trips"]),
            ],
        };
        Library {
            dir: PathBuf::from("D:/lib"),
            groups: vec![group],
            omitted: 0,
        }
    }

    fn shown(rows: &[Row]) -> Vec<(u16, &str)> {
        rows.iter().map(|r| (r.depth, r.label.as_str())).collect()
    }

    #[test]
    fn the_rows_are_a_tree_of_groups_sections_and_notes_less_what_is_folded() {
        let lib = library();
        let all = rows(&lib, &HashSet::new());
        assert_eq!(
            shown(&all),
            vec![
                (0, "Personal"),
                (1, "Inbox"),
                (1, "Money"),
                (2, "Taxes"),
                (2, "2026"),
                (3, "This year"),
                (1, "Trips"),
                (2, "Japan"),
            ]
        );
        assert_eq!(all[0].kind, Kind::Group);
        assert_eq!(all[2].kind, Kind::Section);
        assert_eq!(
            all[4].section,
            vec!["Money".to_string(), "2026".to_string()]
        );
        assert!(matches!(
            &all[3].kind,
            Kind::Note {
                line: 1,
                missing: false,
                ..
            }
        ));
        assert!(all[3].key.is_empty(), "a note is not folded");
        // A folded section keeps its row and drops what is under it, sections and notes.
        let money: HashSet<String> = [key_of(&lib.groups[0].file, &["Money".to_string()])].into();
        assert_eq!(
            shown(&rows(&lib, &money)),
            vec![
                (0, "Personal"),
                (1, "Inbox"),
                (1, "Money"),
                (1, "Trips"),
                (2, "Japan"),
            ]
        );
        // A folded group is one row.
        let group: HashSet<String> = [key_of(&lib.groups[0].file, &[])].into();
        assert_eq!(shown(&rows(&lib, &group)), vec![(0, "Personal")]);
    }

    #[test]
    fn a_group_row_names_its_home_from_the_library_folder() {
        let mut lib = library();
        lib.groups[0].home = Some(PathBuf::from("D:/lib/work/notes"));
        assert_eq!(
            rows(&lib, &HashSet::new())[0].home.as_deref(),
            Some("work/notes")
        );
        lib.groups[0].home = Some(PathBuf::from("E:/elsewhere"));
        assert_eq!(
            rows(&lib, &HashSet::new())[0].home.as_deref(),
            Some("E:/elsewhere")
        );
    }

    #[test]
    fn a_folder_is_the_last_part_of_the_path_before_the_file() {
        assert_eq!(
            folder_of(Path::new("D:/notes/taxes/taxes.md")).as_deref(),
            Some("taxes")
        );
        assert_eq!(folder_of(Path::new("taxes.md")), None);
        assert_eq!(folder_of(Path::new("/taxes.md")), None);
        // A note under a group's home and its section folders shows the folder it is in.
        assert_eq!(
            folder_of(Path::new("D:/library/Japan 2025/Tokyo/Food/ramen.md")).as_deref(),
            Some("Food")
        );
    }

    #[test]
    fn a_library_with_no_folder_or_an_empty_one_is_told_apart() {
        assert_eq!(empty_state(Path::new("")), Empty::NoFolder);
        assert_eq!(
            empty_state(&std::env::temp_dir().join("mdedit-no-such-library-folder")),
            Empty::NoFolder
        );
        assert_eq!(empty_state(&std::env::temp_dir()), Empty::NoNotes);
    }

    #[test]
    fn a_link_is_relative_inside_the_library_folder_and_as_it_is_outside_it() {
        let lib = std::env::temp_dir()
            .join("mdedit-link-path")
            .join("library");
        let inside = lib.join("Home").join("Budget.md");
        assert_eq!(
            link_path(&lib, &inside),
            PathBuf::from("Home").join("Budget.md")
        );
        assert_eq!(link_path(&lib, &lib.join("a.md")), PathBuf::from("a.md"));
        // Spelled with a `..` that comes back in.
        let climbing = lib.join("..").join("library").join("a.md");
        assert_eq!(link_path(&lib, &climbing), PathBuf::from("a.md"));
        // Outside, beside it or above it, the path stays whole.
        let beside = lib.with_file_name("library2").join("a.md");
        assert_eq!(link_path(&lib, &beside), beside);
        let above = lib.parent().unwrap().join("a.md");
        assert_eq!(link_path(&lib, &above), above);
        // The folder itself is not a note inside it.
        assert_eq!(link_path(&lib, &lib), lib);
    }

    fn group_of(file: &str, notes: &[(&str, &str)]) -> Group {
        let mut g = library().groups[0].clone();
        g.file = PathBuf::from(file);
        g.sections.clear();
        g.entries = notes
            .iter()
            .enumerate()
            .map(|(line, (title, path))| {
                let mut e = entry(title, &[]);
                e.path = PathBuf::from(path);
                e.line = line + 3;
                e
            })
            .collect();
        g
    }

    #[test]
    fn a_library_file_that_lists_no_note_and_is_listed_by_another_is_not_shown() {
        let full = Library {
            dir: PathBuf::from("/lib"),
            omitted: 0,
            groups: vec![
                group_of(
                    "/lib/a.md",
                    &[("Budget", "/lib/b.md"), ("Plan", "/lib/c.md")],
                ),
                group_of("/lib/b.md", &[]),
                group_of("/lib/c.md", &[("Own", "/other/own.md")]),
                group_of("/lib/d.md", &[]),
            ],
        };
        let shown: Vec<_> = without_notes(&full)
            .groups
            .iter()
            .map(|g| g.file.to_string_lossy().into_owned())
            .collect();
        // b is a note and nothing else; c is listed too but has notes of its own; d is listed
        // by nobody.
        assert_eq!(shown, vec!["/lib/a.md", "/lib/c.md", "/lib/d.md"]);
        assert_eq!(without_notes(&full).dir, full.dir);
        // A file that lists only itself is not hidden by that.
        let own = Library {
            dir: PathBuf::from("/lib"),
            omitted: 0,
            groups: vec![group_of("/lib/a.md", &[("Me", "/lib/a.md")])],
        };
        assert_eq!(without_notes(&own).groups.len(), 1);
        let empty_alone = Library {
            dir: PathBuf::from("/lib"),
            omitted: 0,
            groups: vec![group_of("/lib/z.md", &[])],
        };
        assert_eq!(without_notes(&empty_alone).groups.len(), 1);
    }

    #[test]
    fn a_note_is_found_in_the_library_by_any_spelling_of_its_path() {
        let full = Library {
            dir: PathBuf::from("/lib"),
            omitted: 0,
            groups: vec![group_of(
                "/lib/a.md",
                &[("One", "/lib/../notes/one.md"), ("Two", "/lib/./two.md")],
            )],
        };
        let found = |p: &str| listing(&full, Path::new(p)).map(|(_, e)| e.title.clone());
        assert_eq!(found("/notes/one.md").as_deref(), Some("One"));
        assert_eq!(found("/lib/two.md").as_deref(), Some("Two"));
        assert_eq!(found("/lib/three.md"), None);
        assert_eq!(found("/notes/two.md"), None);
        assert!(lists(&full, Path::new("/notes/one.md")));
        assert!(!lists(&full, Path::new("/lib/three.md")));
    }

    #[test]
    fn a_capped_library_keeps_the_count_of_the_groups_it_left_out() {
        let full = Library {
            dir: PathBuf::from("/lib"),
            omitted: 71,
            groups: vec![
                group_of("/lib/a.md", &[("Two", "/lib/b.md")]),
                group_of("/lib/b.md", &[]),
            ],
        };
        let shown = without_notes(&full);
        assert_eq!(shown.groups.len(), 1, "the note is still not a group");
        assert_eq!(
            shown.omitted, 71,
            "the count is copied, not silently dropped with the hidden group"
        );
    }

    #[test]
    fn the_omitted_count_says_how_many_groups_the_pane_shows() {
        assert_eq!(
            omitted_label(512, 512, 71).as_deref(),
            Some("512 of 583 groups shown")
        );
        // A library file that only names a note is read but not drawn: the total still counts it.
        assert_eq!(
            omitted_label(511, 512, 71).as_deref(),
            Some("511 of 583 groups shown")
        );
        assert_eq!(omitted_label(3, 3, 0), None, "nothing left out, no row");
    }

    /// Two groups parsed from text, so every note has its real line.
    fn written() -> Library {
        let personal = "# Personal\n\n- [Inbox](a.md)\n- [Later](b.md)\n\n## Money\n\n- [Taxes](c.md)\n\n### 2026\n\n- [This year](d.md)\n\n## Trips\n";
        let work = "# Work\n\n- [Plan](e.md)\n";
        let group = |file: &str, text: &str| {
            let parsed = super::super::parse(text, Path::new("D:/lib"));
            Group {
                name: parsed.name.unwrap_or_default(),
                home: None,
                file: PathBuf::from(file),
                stamp: crate::files::FileStamp::Missing,
                sections: parsed.sections,
                entries: parsed.entries,
            }
        };
        Library {
            dir: PathBuf::from("D:/lib"),
            groups: vec![
                group("D:/lib/personal.md", personal),
                group("D:/lib/work.md", work),
            ],
            omitted: 0,
        }
    }

    fn drop_at(group: usize, section: &[&str], before: Option<usize>) -> Option<NoteDrop> {
        Some(NoteDrop {
            group,
            section: section.iter().map(|s| (*s).to_string()).collect(),
            before,
        })
    }

    #[test]
    fn a_note_dropped_between_rows_goes_above_the_next_note_or_at_the_end_of_the_place_above() {
        let rows = rows(&written(), &HashSet::new());
        let shown: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(
            shown,
            [
                "Personal",
                "Inbox",
                "Later",
                "Money",
                "Taxes",
                "2026",
                "This year",
                "Trips",
                "Work",
                "Plan"
            ]
        );
        assert_eq!(
            note_drop(&rows, 0),
            None,
            "above the first group is no place"
        );
        assert_eq!(note_drop(&rows, 1), drop_at(0, &[], Some(3)), "above Inbox");
        assert_eq!(note_drop(&rows, 2), drop_at(0, &[], Some(4)), "above Later");
        assert_eq!(
            note_drop(&rows, 3),
            drop_at(0, &[], None),
            "above the Money heading: the end of the group's own notes"
        );
        assert_eq!(note_drop(&rows, 4), drop_at(0, &["Money"], Some(8)));
        assert_eq!(note_drop(&rows, 5), drop_at(0, &["Money"], None));
        assert_eq!(
            note_drop(&rows, 6),
            drop_at(0, &["Money", "2026"], Some(12))
        );
        assert_eq!(note_drop(&rows, 7), drop_at(0, &["Money", "2026"], None));
        assert_eq!(
            note_drop(&rows, 8),
            drop_at(0, &["Trips"], None),
            "under an empty section's heading: into it"
        );
        assert_eq!(
            note_drop(&rows, 9),
            drop_at(8, &[], Some(3)),
            "above Plan, in Work"
        );
        assert_eq!(
            note_drop(&rows, 10),
            drop_at(8, &[], None),
            "after the last row"
        );
        assert_eq!(note_drop(&rows, 11), None, "past the rows");
        assert_eq!(note_drop(&[], 0), None);
        assert_eq!(note_drop(&[], 3), None);
    }

    #[test]
    fn a_note_dropped_next_to_a_row_being_named_goes_nowhere() {
        let mut rows = rows(&written(), &HashSet::new());
        rows.insert(
            3,
            Row {
                kind: Kind::Editing,
                label: String::new(),
                depth: 1,
                key: String::new(),
                section: Vec::new(),
                home: None,
            },
        );
        assert_eq!(note_drop(&rows, 3), None);
        assert_eq!(note_drop(&rows, 4), None);
        assert_eq!(note_drop(&rows, 2), drop_at(0, &[], Some(4)));
    }

    #[test]
    fn a_group_dropped_between_rows_goes_above_the_next_group() {
        let rows = rows(&written(), &HashSet::new());
        assert_eq!(group_drop(&rows, 0), Some(0));
        for inside in 1..=8 {
            assert_eq!(group_drop(&rows, inside), Some(8), "row {inside}");
        }
        assert_eq!(
            group_drop(&rows, 9),
            None,
            "among the last group's notes: the end"
        );
        assert_eq!(group_drop(&rows, 10), None);
        assert_eq!(group_drop(&rows, 99), None);
        assert_eq!(group_drop(&[], 0), None);
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn a_listing_under_a_different_file_name_still_names_the_target() {
        let dir =
            std::env::temp_dir().join(format!("mdshared-listing-alias-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("notes")).unwrap();
        let work = dir.join("work.md");
        let alias = dir.join("notes/alias.md");
        std::fs::write(&work, "# Work\n").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&work, &alias).unwrap();
        #[cfg(windows)]
        std::fs::hard_link(&work, &alias).unwrap();
        std::fs::write(
            dir.join("group.md"),
            "# Group\n\n- [Work](notes/alias.md)\n",
        )
        .unwrap();
        let full = super::super::read(&dir);
        let (group, entry) = listing_resolved(&full, &work).unwrap();
        assert_eq!(group.name, "Group");
        assert!(same_note(&entry.path, &alias));
        assert_eq!(without_notes(&full).groups.len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn looking_up_an_unlisted_note_does_not_probe_other_basenames() {
        let full = written();
        assert!(full.entries().next().is_some());
        let note = full.dir.join("never-listed.md");
        IDENTITY_PROBES.with(|count| count.set(0));
        assert!(listing(&full, &note).is_none());
        assert_eq!(IDENTITY_PROBES.with(std::cell::Cell::get), 0);
    }
}
