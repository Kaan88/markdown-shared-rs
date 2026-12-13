//! File its parts with new notes ([`start_parts_new`]): the record lists the notes it made, at
//! its own version, and undo takes a made note away only with its own bytes and never before the
//! source is back. And the reader of mdedit 1.7.1 lists such a record and leaves it alone.

use super::*;

/// A source in the library's notes folder, listed by `inbox.md`; one destination; two new notes.
pub(super) struct Making {
    pub(super) dir: PathBuf,
    pub(super) library: PathBuf,
    pub(super) inbox: PathBuf,
    pub(super) source: RewriteFile,
    pub(super) dest: PartsNote,
    pub(super) new: [PartsNewNote; 2],
}

pub(super) const INBOX: &str = "# Inbox\n\n## Wiki\n\n- [Wiki dump](notes/wiki-dump.md)\n";

impl Making {
    pub(super) fn new() -> Self {
        let dir = scratch("parts-new");
        let library = dir.join("library");
        let notes = library.join("notes");
        std::fs::create_dir_all(&notes).unwrap();
        let inbox = library.join("inbox.md");
        std::fs::write(&inbox, INBOX).unwrap();
        let source = RewriteFile {
            path: notes.join("wiki-dump.md"),
            before: "- soup\n- cargo\n- roses\n- keep\n".into(),
            after: "- keep\n".into(),
            bom: false,
        };
        std::fs::write(&source.path, &source.before).unwrap();
        let dest = PartsNote {
            file: rewrite_file(&notes.join("food.md"), "# Food\n", "# Food\n\n- soup\n"),
            ranges: vec![(1, 1)],
        };
        std::fs::write(&dest.file.path, &dest.file.before).unwrap();
        let new_note = |name: &str, title: &str, line: usize, item: &str| {
            let path = notes.join(name);
            PartsNewNote {
                text: format!("# {title}\n\n{item}\n"),
                ranges: vec![(line, line)],
                title_added: true,
                sections: vec!["Wiki".into()],
                line: library::link_line(title, &path),
                path,
            }
        };
        let new = [
            new_note("rust.md", "Rust", 2, "- cargo"),
            new_note("garden.md", "Garden", 3, "- roses"),
        ];
        Self {
            dir,
            library,
            inbox,
            source,
            dest,
            new,
        }
    }

    pub(super) fn start(&self) -> (PathBuf, Record) {
        start_parts_new(
            &self.library,
            "By topic.",
            None,
            &self.source,
            std::slice::from_ref(&self.dest),
            &self.new,
            Some(&self.inbox),
        )
        .unwrap()
    }

    /// Steps 2 and 3: the note is made, marked, and linked.
    pub(super) fn make(&self, path: &Path, record: &mut Record, i: usize) {
        let note = &self.new[i];
        crate::files::create_new(&note.path, note.text.as_bytes()).unwrap();
        record
            .mark_note_made(path, &self.library, &note.path)
            .unwrap();
        let text = std::fs::read_to_string(&self.inbox).unwrap();
        let link = Link {
            path: note.path.clone(),
            title: link_parts(&note.line).0,
            sections: note.sections.clone(),
            line: note.line.clone(),
        };
        std::fs::write(&self.inbox, with_links_added(&text, &[link])).unwrap();
    }

    /// The whole order of the plan's 3.6, both notes made.
    pub(super) fn complete(&self) -> PathBuf {
        let (path, mut record) = self.start();
        self.make(&path, &mut record, 0);
        self.make(&path, &mut record, 1);
        crate::files::replace(&self.dest.file.path, self.dest.file.after.as_bytes()).unwrap();
        record
            .save_parts_outcome(&path, &self.library, &self.source.after, &[])
            .unwrap();
        crate::files::replace(&self.source.path, self.source.after.as_bytes()).unwrap();
        record.state = State::Done;
        record.close(&path, &self.library).unwrap();
        path
    }

    pub(super) fn undo(&self, path: &Path) -> UndoReport {
        let record = load(path, &self.library).unwrap();
        undo(path, &record, &self.library, &mut TestGate::new())
    }

    pub(super) fn inbox(&self) -> String {
        std::fs::read_to_string(&self.inbox).unwrap()
    }
}

impl Drop for Making {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub(super) fn text_of(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn the_record_of_new_notes_is_version_two_and_lists_them_not_made() {
    let m = Making::new();
    let (path, record) = m.start();
    assert_eq!(record.version, RECORD_VERSION_NEW_NOTES);
    assert!(text_of(&path).contains("\"version\": 2,"));
    assert_eq!(record.group.file, m.inbox);
    assert_eq!(record.notes.len(), 3);
    let made = &record.notes[1];
    assert_eq!(made.path, m.new[0].path);
    assert!(!made.created);
    assert_eq!(
        made.sha256,
        crate::update::sha256_hex(m.new[0].text.as_bytes())
    );
    assert_eq!(made.ranges, [(2, 2)]);
    assert_eq!(made.sections, ["Wiki"]);
    assert!(made.title_added);
    assert_eq!(load(&path, &m.library).as_ref(), Some(&record));
    assert_eq!(
        record.parts_sentence().as_deref(),
        Some("Parts planned · wiki-dump.md → 3 notes (2 new) · 3 parts")
    );
    // Without new notes it is the record start_parts makes, at the first version.
    let (_, plain) = start_parts_new(
        &m.library,
        "",
        None,
        &m.source,
        std::slice::from_ref(&m.dest),
        &[],
        None,
    )
    .unwrap();
    assert_eq!(plain.version, RECORD_VERSION);
    assert_eq!(plain.group.file, m.library);
}

#[test]
fn a_new_note_must_be_a_md_file_beside_the_source_named_once() {
    let m = Making::new();
    let start = |new: &[PartsNewNote], listed: Option<&Path>| {
        start_parts_new(
            &m.library,
            "",
            None,
            &m.source,
            std::slice::from_ref(&m.dest),
            new,
            listed,
        )
    };
    let elsewhere = |path: PathBuf| PartsNewNote {
        path,
        ..m.new[0].clone()
    };
    for bad in [
        elsewhere(m.library.join("rust.md")),
        elsewhere(m.dir.join("rust.md")),
        elsewhere(m.source.path.with_file_name("rust.txt")),
        elsewhere(m.source.path.with_file_name("x").join("..").join("rust.md")),
        elsewhere(PathBuf::from("notes/rust.md")),
        elsewhere(m.source.path.clone()),
        elsewhere(m.dest.file.path.clone()),
        PartsNewNote {
            ranges: vec![(0, 1)],
            ..m.new[0].clone()
        },
    ] {
        let e = start(std::slice::from_ref(&bad), Some(&m.inbox)).unwrap_err();
        assert_eq!(
            e.kind(),
            io::ErrorKind::InvalidInput,
            "{}",
            bad.path.display()
        );
    }
    let twice = [m.new[0].clone(), m.new[0].clone()];
    assert!(start(&twice, Some(&m.inbox)).is_err());
    // A link line needs a library file to be written in.
    assert!(start(&m.new, None).is_err());
    assert!(start(&m.new, Some(&m.source.path)).is_err());
    let unlisted = m.new.clone().map(|n| PartsNewNote {
        line: String::new(),
        ..n
    });
    assert!(start(&unlisted, None).is_ok());
    assert!(!m.library.join(RUNS_DIR).read_dir().unwrap().any(|e| {
        let e = e.unwrap();
        load(&e.path(), &m.library).is_some_and(|r| r.notes.len() == 2)
    }));
}

#[test]
fn a_note_is_marked_made_only_once_it_exists_with_the_planned_bytes() {
    let m = Making::new();
    let (path, mut record) = m.start();
    let note = &m.new[0];
    let before = record.clone();
    // Not there yet; not planned; another text.
    assert!(
        record
            .mark_note_made(&path, &m.library, &note.path)
            .is_err()
    );
    assert!(
        record
            .mark_note_made(&path, &m.library, &m.dest.file.path)
            .is_err()
    );
    std::fs::write(&note.path, "# Rust\n\n- cargo\nmore\n").unwrap();
    assert!(
        record
            .mark_note_made(&path, &m.library, &note.path)
            .is_err()
    );
    assert_eq!(record, before);
    assert_eq!(load(&path, &m.library).unwrap(), before);
    std::fs::write(&note.path, &note.text).unwrap();
    record
        .mark_note_made(&path, &m.library, &note.path)
        .unwrap();
    assert!(record.notes[1].created);
    assert_eq!(load(&path, &m.library).as_ref(), Some(&record));
    assert!(
        record
            .mark_note_made(&path, &m.library, &note.path)
            .is_err(),
        "marked already"
    );
    // A stale copy of the record, and a record whose outcome is saved, mark nothing.
    let mut stale = before;
    assert!(stale.mark_note_made(&path, &m.library, &note.path).is_err());
    crate::files::replace(&m.dest.file.path, m.dest.file.after.as_bytes()).unwrap();
    record
        .save_parts_outcome(&path, &m.library, &m.source.after, &[])
        .unwrap();
    std::fs::write(&m.new[1].path, &m.new[1].text).unwrap();
    assert!(
        record
            .mark_note_made(&path, &m.library, &m.new[1].path)
            .is_err()
    );
}

#[test]
fn the_outcome_drops_the_new_notes_that_were_not_made() {
    let m = Making::new();
    let (path, mut record) = m.start();
    m.make(&path, &mut record, 0);
    crate::files::replace(&m.dest.file.path, m.dest.file.after.as_bytes()).unwrap();
    record
        .save_parts_outcome(&path, &m.library, &m.source.after, &[])
        .unwrap();
    let paths: Vec<_> = record.notes.iter().map(|n| n.path.clone()).collect();
    assert_eq!(paths, [m.dest.file.path.clone(), m.new[0].path.clone()]);
    assert_eq!(load(&path, &m.library).as_ref(), Some(&record));
}

#[test]
fn undo_puts_the_source_back_first_then_takes_the_made_notes_and_their_lines_away() {
    let m = Making::new();
    let path = m.complete();
    assert!(m.inbox().contains("[Rust]"));
    let record = load(&path, &m.library).unwrap();
    let plan = prepare(&record, &m.library);
    assert!(plan.acts());
    assert_eq!(plan.notes, [m.new[0].path.clone(), m.new[1].path.clone()]);
    let sentence = plan.sentence("inbox");
    assert!(
        sentence.contains("Removes 2 new notes this run made"),
        "{sentence}"
    );
    assert!(
        sentence.contains("Takes 2 link lines out of inbox."),
        "{sentence}"
    );
    let report = m.undo(&path);
    assert!(report.refusal.is_none(), "{:?}", report.refusal);
    assert!(report.failures.is_empty() && report.bin_failures.is_empty());
    assert_eq!(report.restored.first(), Some(&m.source.path));
    assert_eq!(report.removed_notes.len(), 2);
    assert_eq!(report.removed_links, 2);
    for note in &m.new {
        assert!(!note.path.exists());
    }
    assert_eq!(text_of(&m.source.path), m.source.before);
    assert_eq!(text_of(&m.dest.file.path), m.dest.file.before);
    assert_eq!(m.inbox(), INBOX);
    assert_eq!(load(&path, &m.library).unwrap().state, State::Undone);
}

#[test]
fn an_oversized_loose_root_note_does_not_block_parts_undo() {
    let m = Making::new();
    let path = m.complete();
    let loose = m.library.join("Loose.md");
    let bytes = "x".repeat(library::MAX_FILE_BYTES + 1);
    write_file(&loose, &bytes);
    let record = load(&path, &m.library).unwrap();
    assert_eq!(prepare(&record, &m.library).notes.len(), 2);
    let report = m.undo(&path);
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(report.removed_notes.len(), 2);
    assert_eq!(report.removed_links, 2);
    assert_eq!(read(&m.source.path), m.source.before);
    assert_eq!(load(&path, &m.library).unwrap().state, State::Undone);
    assert!(read(&loose) == bytes);
}

#[test]
fn a_made_note_changed_since_is_kept_with_its_line_and_one_listed_elsewhere_stays() {
    let m = Making::new();
    let path = m.complete();
    std::fs::write(&m.new[0].path, "# Rust\n\n- cargo\n- my own line\n").unwrap();
    let other = m.library.join("other.md");
    std::fs::write(
        &other,
        format!(
            "# Other\n\n{}\n",
            library::link_line("Garden", &m.new[1].path)
        ),
    )
    .unwrap();
    let record = load(&path, &m.library).unwrap();
    let sentence = prepare(&record, &m.library).sentence("inbox");
    assert!(
        sentence.contains("1 new note this run made was changed since and is kept."),
        "{sentence}"
    );
    assert!(
        sentence.contains("1 new note this run made stays"),
        "{sentence}"
    );
    let report = m.undo(&path);
    assert!(report.refusal.is_none());
    assert!(report.removed_notes.is_empty());
    assert_eq!(report.kept, [m.new[0].path.clone()]);
    assert_eq!(report.held_back, [m.new[1].path.clone()]);
    assert!(m.new.iter().all(|n| n.path.exists()));
    assert!(
        m.inbox().contains("[Rust]"),
        "the changed note's line stays"
    );
    assert!(!m.inbox().contains("[Garden]"), "the run's own line goes");
    assert_eq!(text_of(&m.source.path), m.source.before);
}

#[test]
fn no_made_note_goes_while_the_source_cannot_go_back() {
    let m = Making::new();
    let path = m.complete();
    // Changed since: undo refuses, and nothing is touched.
    std::fs::write(&m.source.path, "- the owner's\n").unwrap();
    let report = m.undo(&path);
    assert!(
        report
            .refusal
            .unwrap()
            .contains("was changed since this run")
    );
    assert!(m.new.iter().all(|n| text_of(&n.path) == n.text));
    assert!(m.inbox().contains("[Rust]") && m.inbox().contains("[Garden]"));
    // Back as the run left it, but the write fails: the notes stay, and undo can be retried.
    std::fs::write(&m.source.path, &m.source.after).unwrap();
    let old = m.source.path.metadata().unwrap().permissions();
    let mut read_only = old.clone();
    read_only.set_readonly(true);
    std::fs::set_permissions(&m.source.path, read_only).unwrap();
    let report = m.undo(&path);
    std::fs::set_permissions(&m.source.path, old).unwrap();
    assert!(report.refusal.unwrap().contains("could not be put back"));
    assert!(report.removed_notes.is_empty() && report.removed_links == 0);
    assert!(m.new.iter().all(|n| n.path.exists()));
    assert!(m.inbox().contains("[Rust]"));
    assert_eq!(load(&path, &m.library).unwrap().state, State::UndoPending);
    let retry = m.undo(&path);
    assert_eq!(retry.removed_notes.len(), 2);
    assert_eq!(text_of(&m.source.path), m.source.before);
}

/// The first note made, marked and listed, the second written and the run dead before it was
/// marked: undo leaves the second alone. The first note's line was added by the application
/// itself and the run died before its outcome, so the record cannot show that line is the
/// run's (review of toolkit #371, finding 4): the line stays, and the note it lists with it.
/// Before that review undo took that line and note; with the lines added through
/// `link_made_notes`, it still does
/// (`a_run_that_died_after_its_own_add_takes_the_line_it_added`).
#[test]
fn a_run_that_died_before_marking_its_note_leaves_that_note_alone() {
    let m = Making::new();
    let (path, mut record) = m.start();
    m.make(&path, &mut record, 0);
    // The second note was written and the run died before it was marked.
    std::fs::write(&m.new[1].path, &m.new[1].text).unwrap();
    let report = m.undo(&path);
    assert!(report.refusal.is_none());
    assert!(report.removed_notes.is_empty(), "{report:?}");
    assert_eq!(report.held_back, [m.new[0].path.clone()], "{report:?}");
    assert_eq!(text_of(&m.new[0].path), m.new[0].text);
    assert_eq!(text_of(&m.new[1].path), m.new[1].text);
    assert_eq!(text_of(&m.source.path), m.source.before);
}

#[test]
fn a_record_that_says_it_made_a_note_it_could_not_have_made_is_not_acted_on() {
    let m = Making::new();
    let path = m.complete();
    let record = load(&path, &m.library).unwrap();
    let mut elsewhere = record.clone();
    let victim = m.library.join("victim.md");
    std::fs::write(&victim, &m.new[0].text).unwrap();
    elsewhere.notes[1].path = victim.clone();
    let mut old_version = record.clone();
    old_version.version = RECORD_VERSION;
    let mut destination = record.clone();
    destination.notes[0].created = true;
    for (why, bad) in [
        ("not beside the source", elsewhere),
        ("at the first version", old_version),
        ("a destination", destination),
    ] {
        bad.close(&path, &m.library).unwrap();
        let loaded = load(&path, &m.library).unwrap();
        let report = undo(&path, &loaded, &m.library, &mut TestGate::new());
        assert!(
            report
                .refusal
                .as_deref()
                .is_some_and(|r| r.contains("is not a file a run of parts makes")),
            "{why}: {:?}",
            report.refusal
        );
        assert!(report.restored.is_empty() && report.removed_notes.is_empty());
    }
    assert!(victim.exists());
    assert!(m.new.iter().all(|n| n.path.exists()));
    assert_eq!(text_of(&m.source.path), m.source.after);
}

#[test]
fn a_version_two_record_of_another_kind_is_a_newer_version_s() {
    let m = Making::new();
    let path = m.complete();
    let text = text_of(&path).replace("\"kind\": \"parts\"", "\"kind\": \"rewrite\"");
    std::fs::write(&path, &text).unwrap();
    assert!(load(&path, &m.library).is_none());
    let (runs, unread) = list_all(&m.library);
    assert!(runs.is_empty());
    assert!(unread[0].newer);
    let three = text_of(&path)
        .replace("\"kind\": \"rewrite\"", "\"kind\": \"parts\"")
        .replace("\"version\": 2,", "\"version\": 3,");
    std::fs::write(&path, three).unwrap();
    assert!(load(&path, &m.library).is_none());
    assert!(list_all(&m.library).1[0].newer);
}

/// The reader of mdedit 1.7.1: the toolkit at `7613c96`, `crates/mdshared-app/src/runs.rs`,
/// copied here to the letter where it decides whether a record is read. `Record::from_json`
/// begins with this gate and returns `None` before reading anything else, and `inspect` lists a
/// record it returns `None` for as unread, newer when `written_by_newer` says so. Undo, finish
/// and prune in that version act only on a `Record` it read, so a record that fails the gate
/// is listed and never acted on.
mod reader_171 {
    use super::super::{Json, parse_json};

    const RECORD_VERSION: u32 = 1;

    /// `from_json`, lines 926 to 930 at `7613c96`.
    pub(super) fn reads(text: &str) -> Option<()> {
        let json = parse_json(text)?;
        let version = u32::try_from(json.get("version")?.uint()?).ok()?;
        if version > RECORD_VERSION {
            return None;
        }
        Some(())
    }

    /// `written_by_newer`, lines 1883 to 1900 at `7613c96`, with its `Kind::parse` and
    /// `State::parse` (lines 196 and 243) as the words they knew.
    pub(super) fn written_by_newer(text: &str) -> bool {
        let kinds = [
            "split", "move", "rewrite", "parts", "markdown", "links", "copies", "notes",
        ];
        let states = [
            "writing",
            "links pending",
            "done",
            "stopped",
            "undone",
            "undo pending",
        ];
        let Some(json) = parse_json(text) else {
            return false;
        };
        let version = json.get("version").and_then(Json::uint);
        version.is_some_and(|v| v > u64::from(RECORD_VERSION))
            || (version.is_some()
                && (json
                    .get("kind")
                    .and_then(Json::str)
                    .is_some_and(|k| !kinds.contains(&k))
                    || json
                        .get("state")
                        .and_then(Json::str)
                        .is_some_and(|s| !states.contains(&s))))
    }
}

#[test]
fn the_1_7_1_reader_lists_a_record_with_made_notes_as_a_newer_version_s_and_leaves_it_alone() {
    let m = Making::new();
    let path = m.complete();
    let text = text_of(&path);
    // The 1.7.1 reader reads no record from it, so its undo has nothing to act on, and it lists
    // the file as a newer version's.
    assert_eq!(reader_171::reads(&text), None);
    assert!(reader_171::written_by_newer(&text));
    // The same record at the first version would be read by 1.7.1, whose undo would put the
    // source back and leave the new notes: what the version is there to stop.
    let at_one = text.replace("\"version\": 2,", "\"version\": 1,");
    assert_eq!(reader_171::reads(&at_one), Some(()));
    // And a record without new notes is still the first version, which 1.7.1 reads.
    let (_, plain) = start_parts(
        &m.library,
        "",
        None,
        &m.source,
        std::slice::from_ref(&m.dest),
    )
    .unwrap();
    assert_eq!(reader_171::reads(&plain.to_json(&m.library)), Some(()));
    // Nothing was touched by reading.
    assert_eq!(text_of(&path), text);
    assert!(m.new.iter().all(|n| text_of(&n.path) == n.text));
    // This version reads it and undoes it whole.
    assert!(load(&path, &m.library).is_some());
}
