//! The reader of library files that mdedit 1.7.1 and mdview 1.3.0 were built with (toolkit
//! `7613c96`), copied here as it was and never to be edited (only `library_files` is made
//! visible), so that `compat_tests` can show that what this toolkit writes now is still read by
//! them without losing anything: every note, with its title, its path and its sections, and no
//! file of the library folder taken for a group that is not one. Only what those tests call is
//! kept; the copied doc comments are as they were.

#![allow(dead_code)]

use std::path::{Path, PathBuf};

/// Notes kept per group, as it was.
const MAX_ENTRIES: usize = 2_000;

/// One note in the library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// What the list shows: the link's text, the note's first heading, or its file name.
    pub title: String,
    /// The note. Absolute, unless the library file gave a path with no root and the library
    /// folder is not known.
    pub path: PathBuf,
    /// The headings it is under, outermost first: `["Money", "2026"]` for a note under
    /// `### 2026` inside `## Money`. Empty for the notes written before any heading. Headings
    /// nest by their level, so a library file is a tree as deep as it is written.
    pub sections: Vec<String>,
    /// Its line in the library file, counted from 1, so a command can lead to it.
    pub line: usize,
    /// There is no file at `path`. Set by [`read`]; [`parse`] leaves it false.
    pub missing: bool,
}

/// The `.md` files of a library folder, in name order: every candidate, before [`read`] caps the
/// groups it keeps. Only a `.md` file is a library file, so anything else in the folder is not
/// listed and costs no budget. A folder that is not there is empty, not an error.
pub(super) fn library_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("md"))
                && p.is_file()
        })
        .collect();
    files.sort();
    files
}

/// The fence a line opens or closes, if it is one.
fn fence_marker(line: &str) -> Option<String> {
    let t = line.trim_start();
    let first = t.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let marker: String = t.chars().take_while(|&c| c == first).collect();
    (marker.len() >= 3).then_some(marker)
}

/// Whether `marker` closes the fence `open` opened: the same character, and no shorter.
fn closes(marker: &str, open: &str) -> bool {
    marker.starts_with(open) && marker.len() >= open.len()
}

/// What one library file holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    /// The file's first level-1 heading, if it has one.
    pub name: Option<String>,
    /// Its `home:` folder, resolved against the library folder, if it has one.
    pub home: Option<PathBuf>,
    /// Its other headings as paths, in the order they are written: `["Money"]`,
    /// `["Money", "2026"]`, `["Trips"]`.
    pub sections: Vec<Vec<String>>,
    pub entries: Vec<Entry>,
}

/// Reads one library file: its group name (its first level-1 heading), the folder its first
/// `home:` line names, its headings and its notes, in the order they are written. `base` is the
/// folder a path with no root is taken from. Nothing is read from disk here, so [`Entry::missing`]
/// is false and a note with no title written keeps an empty one; [`read`] fills both in.
pub fn parse(text: &str, base: &Path) -> Parsed {
    let mut name: Option<String> = None;
    let mut home: Option<PathBuf> = None;
    let mut sections: Vec<Vec<String>> = Vec::new();
    // The headings open at this line, with the level each was written at.
    let mut open: Vec<(usize, String)> = Vec::new();
    let mut entries: Vec<Entry> = Vec::new();
    let mut fence: Option<String> = None;
    for (n, line) in text.lines().enumerate() {
        if let Some(marker) = fence_marker(line) {
            fence = match &fence {
                Some(open) if closes(&marker, open) => None,
                None => Some(marker),
                _ => fence,
            };
            continue;
        }
        if fence.is_some() {
            continue;
        }
        if let Some(heading) = heading(line) {
            match heading {
                (1, text) if name.is_none() && !text.is_empty() => name = Some(text.to_string()),
                // A second level-1 heading closes the sections of the first.
                (1, _) => open.clear(),
                (_, "") => {}
                (level, text) => {
                    while open.last().is_some_and(|(l, _)| *l >= level) {
                        open.pop();
                    }
                    open.push((level, text.to_string()));
                    let path: Vec<String> = open.iter().map(|(_, t)| t.clone()).collect();
                    if !sections.contains(&path) {
                        sections.push(path);
                    }
                }
            }
            continue;
        }
        // The group's own folder, and only the first line that names one.
        if home.is_none()
            && let Some(folder) = home_line(line)
        {
            home = Some(resolve(&folder, base));
            continue;
        }
        if entries.len() >= MAX_ENTRIES {
            continue;
        }
        if let Some((title, path)) = note_line(line) {
            let path = resolve(&path, base);
            entries.push(Entry {
                title,
                path,
                sections: open.iter().map(|(_, t)| t.clone()).collect(),
                line: n + 1,
                missing: false,
            });
        }
    }
    Parsed {
        name,
        home,
        sections,
        entries,
    }
}

/// A heading line as its level and its text.
fn heading(line: &str) -> Option<(usize, &str)> {
    let rest = line.strip_prefix('#')?;
    let more = rest.len() - rest.trim_start_matches('#').len();
    let level = 1 + more;
    let text = rest[more..].trim().trim_end_matches('#').trim();
    (level == 1 || rest[more..].starts_with(' ') || text.is_empty()).then_some((level, text))
}

/// The folder a `home:` line names, as the line gives it. The key reads in any case, and the
/// value may be written in `<>` with `%20` in it, as a note's path may.
fn home_line(line: &str) -> Option<String> {
    let (key, value) = line.trim_start().split_once(':')?;
    if !key.trim().eq_ignore_ascii_case("home") {
        return None;
    }
    let (value, _) = unwrap_path(value);
    (!value.is_empty()).then_some(value)
}

/// A note line as its title (empty when it is only a path) and the path written on it: a list
/// item or a line of its own, holding `[Title](path)` or a path. Anything else is not a note.
fn note_line(line: &str) -> Option<(String, String)> {
    let t = line.trim();
    let t = t
        .strip_prefix("- ")
        .or_else(|| t.strip_prefix("* "))
        .or_else(|| t.strip_prefix("+ "))
        .unwrap_or(t)
        .trim();
    if t.is_empty() {
        return None;
    }
    if let Some(rest) = t.strip_prefix('[')
        && let Some((title, after)) = rest.split_once("](")
        && let Some(path) = after.strip_suffix(')')
    {
        let (path, _) = unwrap_path(path);
        return (!path.is_empty()).then(|| (title.trim().to_string(), path));
    }
    let (path, bracketed) = unwrap_path(t);
    looks_like_path(&path, bracketed).then_some((String::new(), path))
}

/// A path as the file holds it, and whether it was written in `<>`: the brackets are taken off,
/// and `%20` reads as a space, as a Markdown link's target does.
fn unwrap_path(text: &str) -> (String, bool) {
    let t = text.trim();
    match t.strip_prefix('<').and_then(|r| r.strip_suffix('>')) {
        Some(inner) => (inner.trim().replace("%20", " "), true),
        None => (t.replace("%20", " "), false),
    }
}

/// Whether a line with no link on it names a file, so that a sentence in a list is not taken
/// for one: it holds no character a path cannot, it has a folder separator or an extension of a
/// few letters, and it has no space unless it was written in `<>`.
fn looks_like_path(text: &str, bracketed: bool) -> bool {
    let extension = Path::new(text)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| {
            (1..=8).contains(&e.len()) && e.chars().all(|c| c.is_ascii_alphanumeric())
        });
    !text.is_empty()
        && !text.contains(['*', '?', '"', '|', '\t'])
        && (bracketed || !text.contains(' '))
        && (text.contains('/') || text.contains('\\') || extension)
}

/// A path with no root, taken from the library folder. A Markdown link is written with forward
/// slashes; on Windows they become the separator the rest of the application spells paths with.
fn resolve(path: &str, base: &Path) -> PathBuf {
    let p = if cfg!(windows) {
        PathBuf::from(path.replace('/', "\\"))
    } else {
        PathBuf::from(path)
    };
    if p.is_absolute() || base.as_os_str().is_empty() {
        p
    } else {
        base.join(p)
    }
}
