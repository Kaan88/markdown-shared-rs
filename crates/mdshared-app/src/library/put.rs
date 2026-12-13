//! Where the library is, and putting a note into it: what every app of the family that reads or
//! adds to the notes library needs and must do the same way. The editor owns the setting
//! (`library_dir` in its `settings.ini`); a viewer reads the editor's file to find the same
//! folder. Nothing here is called by an existing caller.
//!
//! - [`dir_for`]: the folder a settings file and its `library_dir` preference name.
//! - [`pref_in`], [`dir_from_settings`]: the preference read out of a settings file's text or
//!   of the file.
//! - [`put_note`]: one note written into a library file, checked to read back, written whole.

use super::{
    Library, MAX_FILE_BYTES, ReadTextError, TEMPLATE, add_note_in_group, parse, read_text_bounded,
    title_of, tree,
};
use crate::{files, paths, settings};
use std::path::{Path, PathBuf};

/// The most a `library_dir` value may hold, as the editor reads it; a longer one, or one with a
/// line break, is no folder.
const PREF_MAX: usize = 2048;

/// The section of a settings file the preference is in.
const SECTION: &str = "preferences";

/// The library folder for the settings file `settings_file` and the preference `pref`: empty is
/// `library` beside the settings file, a path with no root is taken from the settings file's
/// folder, a rooted one is used as it is. `None` when the settings file has no folder to be
/// beside, so no build reads or writes a library by accident.
pub fn dir_for(settings_file: &Path, pref: &str) -> Option<PathBuf> {
    let beside = settings_file
        .parent()
        .filter(|d| !d.as_os_str().is_empty())?;
    let set = pref.trim();
    if set.is_empty() {
        return Some(beside.join(super::DIR));
    }
    let set = Path::new(set);
    Some(if set.is_absolute() {
        set.to_path_buf()
    } else {
        beside.join(set)
    })
}

/// The `library_dir` preference in the text of a settings file: the `[preferences]` section's
/// key (text with no section header counts as that section), unescaped. Empty when it is not
/// there, is too long or has a line break in it.
pub fn pref_in(text: &str) -> String {
    let mut in_section = true;
    let mut found = String::new();
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            in_section = &t[1..t.len() - 1] == SECTION;
            continue;
        }
        if !in_section {
            continue;
        }
        for (key, value) in settings::pairs(line) {
            if key == "library_dir" {
                let v = settings::unescape(value);
                found = if v.len() <= PREF_MAX && !v.contains(['\n', '\r']) {
                    v
                } else {
                    String::new()
                };
            }
        }
    }
    found
}

/// The library folder another app's settings file names: its preference ([`pref_in`]) put through
/// [`dir_for`]. A file that is not there names the default folder beside it; one that cannot be
/// read is `None` rather than a guess.
pub fn dir_from_settings(settings_file: &Path) -> Option<PathBuf> {
    let text = settings::read(settings_file).ok()?.unwrap_or_default();
    dir_for(settings_file, &pref_in(&text))
}

/// Why [`put_note`] wrote nothing.
#[derive(Debug, PartialEq, Eq)]
pub enum PutError {
    /// The library file's folder could not be made, or the file read or written.
    Io(String),
    /// The new text would not read back as the old notes plus this one.
    WouldNotReadBack,
    /// The library file is not UTF-8 text (another code page, or UTF-16): writing it back as
    /// UTF-8 would change every letter outside ASCII, so it is not written (audit 4, D3).
    NotUtf8,
    /// The library file changed on disk between its read and the write: another program wrote
    /// it, and its text is kept (audit 4, E6).
    Changed,
}

impl std::fmt::Display for PutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PutError::Io(why) => f.write_str(why),
            PutError::WouldNotReadBack => f.write_str("the file would not read back as its notes"),
            PutError::NotUtf8 => f.write_str(
                "the file is not UTF-8 text, so it is left as it is; save it as UTF-8 first",
            ),
            PutError::Changed => {
                f.write_str("the file changed while the note was being added; try again")
            }
        }
    }
}

/// The title the library lists the file `note` under, in any group.
pub fn listed_as(library: &Library, note: &Path) -> Option<String> {
    let same = paths::canonical_or_absolute(note);
    library
        .entries()
        .find(|(_, e)| paths::canonical_or_absolute(&e.path) == same)
        .map(|(_, e)| e.title.clone())
}

/// Writes `note` into the library file `file` under the heading path `section` (the group's own
/// notes when it is empty), making the file from [`TEMPLATE`] when it is not there. A note
/// inside the library folder `dir` is linked relative to it. The new text is written only when
/// it reads back as the notes there were plus this one at its place, and in one atomic write
/// ([`files::replace`]; a file that was not there is made with [`files::create_new`], which
/// never writes over one another program made meanwhile: that is [`PutError::Changed`] too).
/// A file that is not UTF-8 text is refused rather than written back
/// changed ([`PutError::NotUtf8`]); one that begins with a UTF-8 byte order mark keeps it; one
/// that changed on disk since it was read is not written over ([`PutError::Changed`]). The
/// file is read at most [`MAX_FILE_BYTES`] far ([`read_text_bounded`]): a larger one is not
/// read or written, and a note that would make the file larger than that is not written
/// either, both [`PutError::Io`] with words that say so. Whether
/// the file is open with changes not saved is the caller's to ask first. Gives the title the
/// note was listed under. For a library shared by multiple writers, use
/// [`put_note_coordinated`].
pub fn put_note(
    file: &Path,
    section: &[String],
    note: &Path,
    dir: &Path,
) -> Result<String, PutError> {
    let io = |e: std::io::Error| PutError::Io(e.to_string());
    let title = title_of(note);
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(io)?;
    }
    let stamp = files::stamp(file);
    let (text, bom, new_file) = match read_text_bounded(file) {
        Ok((text, bom)) => (text, bom, false),
        Err(ReadTextError::NotFound) => (TEMPLATE.to_string(), false, true),
        Err(ReadTextError::NotUtf8) => return Err(PutError::NotUtf8),
        Err(e) => return Err(PutError::Io(e.to_string())),
    };
    let base = file.parent().map(Path::to_path_buf).unwrap_or_default();
    let new = add_note_in_group(&text, section, &title, &tree::link_path(&base, note));
    let before = parse(&text, dir).entries;
    let after = parse(&new, dir).entries;
    let same = paths::canonical_or_absolute(note);
    let added = after.len() == before.len() + 1
        && after
            .iter()
            .any(|e| paths::canonical_or_absolute(&e.path) == same);
    if !added {
        return Err(PutError::WouldNotReadBack);
    }
    let mut bytes = Vec::with_capacity(new.len() + 3);
    if bom {
        bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    }
    bytes.extend_from_slice(new.as_bytes());
    // A file larger than the library reads would be listed empty from then on, and no writer
    // here would take it again: the note that would make it so is not written.
    if bytes.len() > MAX_FILE_BYTES {
        return Err(PutError::Io(format!(
            "the file would be larger than a library file can be ({} KB) with this note in it",
            MAX_FILE_BYTES / 1024
        )));
    }
    #[cfg(test)]
    tests::meanwhile();
    if files::stamp(file) != stamp {
        return Err(PutError::Changed);
    }
    #[cfg(test)]
    tests::meanwhile();
    if new_file || stamp == files::FileStamp::Missing {
        // There was no file when it was looked at: it is made new and never written over one
        // that another program made since, even after the look just above.
        return match files::create_new(file, &bytes) {
            Ok(()) => Ok(title),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(PutError::Changed),
            Err(e) => Err(io(e)),
        };
    }
    files::replace(file, &bytes).map_err(io)?;
    Ok(title)
}

/// A refusal from [`put_note_coordinated`], including the kind of a lock failure.
#[derive(Debug)]
pub enum CoordinatedPutError {
    /// Could not take the library lock. [`std::io::ErrorKind::WouldBlock`] means busy.
    Lock(std::io::Error),
    /// The note could not be listed.
    Put(PutError),
}

impl std::fmt::Display for CoordinatedPutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Lock(error) => error.fmt(f),
            Self::Put(error) => error.fmt(f),
        }
    }
}

/// [`put_note`] with the library's shared lock held across the read, check and write.
/// Returns immediately when the library is busy, so the caller can retry the whole edit.
pub fn put_note_coordinated(
    file: &Path,
    section: &[String],
    note: &Path,
    dir: &Path,
) -> Result<String, CoordinatedPutError> {
    let _lock = super::LibraryLock::for_update(dir).map_err(CoordinatedPutError::Lock)?;
    put_note(file, section, note, dir).map_err(CoordinatedPutError::Put)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mdshared-put-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    type Meanwhile = Option<Box<dyn FnOnce()>>;

    thread_local! {
        /// What another program does while [`put_note`] works: run once, after the file was
        /// read and before it is looked at again to be written.
        static MEANWHILE: RefCell<Meanwhile> = const { RefCell::new(None) };
    }

    /// Called twice by [`put_note`]: before the file is looked at again, and after that look,
    /// just before the write. A test sets what the call it means does.
    pub(super) fn meanwhile() {
        if let Some(f) = MEANWHILE.with(|m| m.borrow_mut().take()) {
            f();
        }
    }

    /// Audit 4, E6: a library file another program wrote while the note was being added is
    /// not written over; its text is kept.
    #[test]
    fn a_library_file_changed_while_the_note_is_added_is_not_written_over() {
        let s = scratch("changed");
        let lib = s.join("library");
        std::fs::create_dir_all(&lib).unwrap();
        let note = s.join("N.md");
        std::fs::write(&note, "# N\n").unwrap();
        let file = lib.join("Personal.md");
        std::fs::write(&file, "# Personal\n").unwrap();
        let theirs = "# Personal\n\n- [Theirs](theirs.md)\n";
        let other = file.clone();
        MEANWHILE.with(|m| {
            *m.borrow_mut() = Some(Box::new(move || std::fs::write(&other, theirs).unwrap()));
        });
        assert_eq!(put_note(&file, &[], &note, &lib), Err(PutError::Changed));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
        // One that is made while the note is added counts as changed too.
        let new = lib.join("New.md");
        let made = new.clone();
        MEANWHILE.with(|m| {
            *m.borrow_mut() = Some(Box::new(move || std::fs::write(&made, theirs).unwrap()));
        });
        assert_eq!(put_note(&new, &[], &note, &lib), Err(PutError::Changed));
        assert_eq!(std::fs::read_to_string(&new).unwrap(), theirs);
        // Left alone, the same call writes.
        assert!(put_note(&file, &[], &note, &lib).is_ok());
        assert!(std::fs::read_to_string(&file).unwrap().contains("[N]"));
    }

    /// Release review, finding 2: a file another program makes after the last look, where
    /// there was none, is not written over: the new file is made, never replaced.
    #[test]
    fn a_file_made_after_the_last_look_where_there_was_none_is_not_written_over() {
        let s = scratch("made-late");
        let lib = s.join("library");
        std::fs::create_dir_all(&lib).unwrap();
        let note = s.join("N.md");
        std::fs::write(&note, "# N\n").unwrap();
        let file = lib.join("New.md");
        let theirs = "# New\n\n- [Theirs](theirs.md)\n";
        let made = file.clone();
        // The first call (before the look) does nothing; the second makes the file.
        MEANWHILE.with(|m| {
            *m.borrow_mut() = Some(Box::new(move || {
                MEANWHILE.with(|m| {
                    *m.borrow_mut() =
                        Some(Box::new(move || std::fs::write(&made, theirs).unwrap()));
                });
            }));
        });
        assert_eq!(put_note(&file, &[], &note, &lib), Err(PutError::Changed));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
    }

    /// Release review, finding 1: a library file larger than the library reads is not read
    /// and not written; one a note would push past the limit is left as it is.
    #[test]
    fn a_file_over_the_limit_or_one_the_note_would_push_over_it_is_left_as_it_is() {
        let s = scratch("large");
        let lib = s.join("library");
        std::fs::create_dir_all(&lib).unwrap();
        let note = s.join("N.md");
        std::fs::write(&note, "# N\n").unwrap();
        let file = lib.join("Personal.md");
        let line = "- [A](a.md)\n";
        let over = line.repeat(MAX_FILE_BYTES / line.len() + 1);
        assert!(over.len() > MAX_FILE_BYTES);
        std::fs::write(&file, &over).unwrap();
        let e = put_note(&file, &[], &note, &lib).unwrap_err();
        assert!(
            matches!(&e, PutError::Io(why) if *why == ReadTextError::TooLarge.to_string()),
            "{e:?}"
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap().len(), over.len());

        // Just under the limit: it is read, and the note would push it over.
        let head = "# Personal\n\n";
        let full = format!("{head}{}\n", "x".repeat(MAX_FILE_BYTES - head.len() - 1));
        assert_eq!(full.len(), MAX_FILE_BYTES);
        std::fs::write(&file, &full).unwrap();
        let e = put_note(&file, &[], &note, &lib).unwrap_err();
        assert!(
            matches!(&e, PutError::Io(why) if why.contains("would be larger")),
            "{e:?}"
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), full);
    }

    #[test]
    fn the_folder_is_beside_the_settings_file_unless_the_preference_says() {
        let s = scratch("dir_for");
        let file = s.join("settings.ini");
        assert_eq!(dir_for(&file, ""), Some(s.join("library")));
        assert_eq!(dir_for(&file, "  "), Some(s.join("library")));
        assert_eq!(dir_for(&file, "notes/lib"), Some(s.join("notes/lib")));
        let abs = s.join("elsewhere");
        assert_eq!(dir_for(&file, &abs.to_string_lossy()), Some(abs));
        assert_eq!(
            dir_for(Path::new("settings.ini"), ""),
            None,
            "no folder, no library"
        );
    }

    #[test]
    fn the_preference_is_read_from_its_section_only_and_unescaped() {
        let t = "[window]\nlibrary_dir=wrong\n[preferences]\nfont_size=12\nlibrary_dir=D:\\One%20Drive\\library\n[other]\nlibrary_dir=nope\n";
        assert_eq!(pref_in(t), "D:\\One Drive\\library");
        assert_eq!(
            pref_in("library_dir=bare\n"),
            "bare",
            "no header counts as the section"
        );
        assert_eq!(pref_in("[preferences]\nfont_size=1\n"), "");
        let long = format!("[preferences]\nlibrary_dir={}\n", "a".repeat(PREF_MAX + 1));
        assert_eq!(pref_in(&long), "");
    }

    #[test]
    fn a_settings_file_names_its_library_and_a_missing_one_the_default() {
        let s = scratch("from");
        let file = s.join("settings.ini");
        assert_eq!(dir_from_settings(&file), Some(s.join("library")));
        std::fs::write(&file, "[preferences]\nlibrary_dir=mine\n").unwrap();
        assert_eq!(dir_from_settings(&file), Some(s.join("mine")));
    }

    #[test]
    fn a_note_is_written_into_a_new_library_file_relative_and_reads_back() {
        let s = scratch("put");
        let lib = s.join("library");
        let note = lib.join("Money").join("Budget.md");
        std::fs::create_dir_all(note.parent().unwrap()).unwrap();
        std::fs::write(&note, "# Budget\n").unwrap();
        let file = lib.join("notes.md");
        let title = put_note(&file, &[], &note, &lib).unwrap();
        assert_eq!(title, "Budget");
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("Money/Budget.md"), "{text}");
        assert!(
            !text.contains("mdshared-put-put"),
            "linked relative, not absolute: {text}"
        );
        let read = super::super::read(&lib);
        assert_eq!(read.len(), 1);
        assert_eq!(listed_as(&read, &note).as_deref(), Some("Budget"));
        let two = s.join("Two.md");
        std::fs::write(&two, "# Two\n").unwrap();
        put_note(&file, &[], &two, &lib).unwrap();
        assert_eq!(super::super::read(&lib).len(), 2);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_an_error_and_is_left_alone() {
        let s = scratch("err");
        let lib = s.join("library");
        let note = s.join("N.md");
        std::fs::write(&note, "# N\n").unwrap();
        let file = lib.join("notes.md");
        std::fs::create_dir_all(&file).unwrap();
        assert!(matches!(
            put_note(&file, &[], &note, &lib),
            Err(PutError::Io(_))
        ));
        assert!(file.is_dir());
    }

    #[test]
    fn a_note_that_would_not_read_back_is_refused_and_nothing_is_written() {
        let s = scratch("fence");
        let lib = s.join("library");
        std::fs::create_dir_all(&lib).unwrap();
        let note = s.join("N.md");
        std::fs::write(
            &note, "# N
",
        )
        .unwrap();
        // An unclosed code fence: a line added at the end is inside it, so it is not a note.
        let file = lib.join("notes.md");
        let before = "# G

```
code
";
        std::fs::write(&file, before).unwrap();
        assert_eq!(
            put_note(&file, &["Z".to_string()], &note, &lib),
            Err(PutError::WouldNotReadBack)
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    }

    /// Audit 4, D3: a library file in another code page is refused, not written back with every
    /// letter outside ASCII replaced.
    #[test]
    fn a_library_file_that_is_not_utf8_is_refused_and_left_byte_for_byte() {
        let s = scratch("cp1254");
        let lib = s.join("library");
        std::fs::create_dir_all(&lib).unwrap();
        let note = s.join("N.md");
        std::fs::write(&note, "# N\n").unwrap();
        let file = lib.join("Personal.md");
        // `- [Çağrı](<cagri.md>)` in Windows-1254: Ç is C7, ğ is F0, ı is FD.
        let before: &[u8] = b"# Personal\n\n- [\xC7a\xF0r\xFD](<cagri.md>)\n";
        std::fs::write(&file, before).unwrap();
        assert_eq!(put_note(&file, &[], &note, &lib), Err(PutError::NotUtf8));
        assert_eq!(std::fs::read(&file).unwrap(), before);
    }

    /// A UTF-16 file reads without a replaced character, but would be written back as UTF-8: it
    /// is refused too.
    #[test]
    fn a_utf16_library_file_is_refused() {
        let s = scratch("utf16");
        let lib = s.join("library");
        std::fs::create_dir_all(&lib).unwrap();
        let note = s.join("N.md");
        std::fs::write(&note, "# N\n").unwrap();
        let file = lib.join("Personal.md");
        let mut before = vec![0xFF, 0xFE];
        for u in "# Personal\n".encode_utf16() {
            before.extend_from_slice(&u.to_le_bytes());
        }
        std::fs::write(&file, &before).unwrap();
        assert_eq!(put_note(&file, &[], &note, &lib), Err(PutError::NotUtf8));
        assert_eq!(std::fs::read(&file).unwrap(), before);
    }

    /// RB5: UTF-16 behind a UTF-8 byte order mark is UTF-16 to `decode`, and is refused the same.
    #[test]
    fn a_utf16_library_file_behind_a_utf8_mark_is_refused() {
        let s = scratch("bom-utf16");
        let lib = s.join("library");
        std::fs::create_dir_all(&lib).unwrap();
        let note = s.join("N.md");
        std::fs::write(&note, "# N\n").unwrap();
        let file = lib.join("Personal.md");
        let mut before = vec![0xEF, 0xBB, 0xBF, 0xFF, 0xFE];
        for u in "# Personal \u{e9}\n".encode_utf16() {
            before.extend_from_slice(&u.to_le_bytes());
        }
        std::fs::write(&file, &before).unwrap();
        assert_eq!(put_note(&file, &[], &note, &lib), Err(PutError::NotUtf8));
        assert_eq!(std::fs::read(&file).unwrap(), before);
    }

    /// A UTF-8 file with a byte order mark keeps it, and the owner's `<name>.tmp` beside it is
    /// not touched (audit 4, D1).
    #[test]
    fn a_bom_is_kept_and_the_owners_tmp_file_is_left_alone() {
        let s = scratch("bom");
        let lib = s.join("library");
        std::fs::create_dir_all(&lib).unwrap();
        let note = s.join("N.md");
        std::fs::write(&note, "# N\n").unwrap();
        let file = lib.join("Personal.md");
        std::fs::write(&file, "\u{FEFF}# Personal\n").unwrap();
        let tmp = lib.join("Personal.md.tmp");
        std::fs::write(&tmp, "the owner's\n").unwrap();
        put_note(&file, &[], &note, &lib).unwrap();
        let bytes = std::fs::read(&file).unwrap();
        assert!(bytes.starts_with(&[0xEF, 0xBB, 0xBF]), "{bytes:?}");
        assert!(String::from_utf8_lossy(&bytes).contains("[N]"));
        assert_eq!(std::fs::read_to_string(&tmp).unwrap(), "the owner's\n");
    }
}
