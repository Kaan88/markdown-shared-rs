//! File its parts with new notes: the toolkit's findings of the review of mdedit #51. A later
//! run's claim on a made note (4), a library read in part (8), each receipt checked again before
//! the source is cut (6), the link lines a run really added (7), and the bin handed only the file
//! undo checked (9).

use super::parts_new::{INBOX, Making, text_of};
use super::*;

/// The inbox without the lines that link `note`.
fn without_line_of(text: &str, note: &Path) -> String {
    let name = note.file_name().unwrap().to_string_lossy().into_owned();
    text.lines()
        .filter(|l| !l.contains(&format!("/{name})")))
        .map(|l| format!("{l}\n"))
        .collect()
}

/// A later run of parts, from another source in the same folder, that makes `m.new[i]` again
/// with the same text and lists it with the same line. Gives its record's path.
fn later_run_making(m: &Making, i: usize) -> PathBuf {
    let note = &m.new[i];
    let source = RewriteFile {
        path: m.source.path.with_file_name("b-dump.md"),
        before: "- cargo\n- other\n".into(),
        after: "- other\n".into(),
        bom: false,
    };
    std::fs::write(&source.path, &source.before).unwrap();
    let new = PartsNewNote {
        ranges: vec![(1, 1)],
        ..note.clone()
    };
    let (path, mut record) = start_parts_new(
        &m.library,
        "Again.",
        None,
        &source,
        &[],
        std::slice::from_ref(&new),
        Some(&m.inbox),
    )
    .unwrap();
    crate::files::create_new(&note.path, note.text.as_bytes()).unwrap();
    record
        .mark_note_made(&path, &m.library, &note.path)
        .unwrap();
    let link = Link {
        path: note.path.clone(),
        title: link_parts(&note.line).0,
        sections: note.sections.clone(),
        line: note.line.clone(),
    };
    std::fs::write(&m.inbox, with_links_added(&m.inbox(), &[link])).unwrap();
    record
        .save_parts_outcome(&path, &m.library, &source.after, &[])
        .unwrap();
    crate::files::replace(&source.path, source.after.as_bytes()).unwrap();
    record.state = State::Done;
    record.close(&path, &m.library).unwrap();
    path
}

/// The record at `path`, written again as if its run had started ten seconds earlier, so that a
/// run started since is a later one.
fn started_earlier(path: &Path, library: &Path) -> Record {
    let mut record = load(path, library).unwrap();
    record.started_secs -= 10;
    record.started = utc(record.started_secs);
    record.close(path, library).unwrap();
    let record = load(path, library).unwrap();
    assert!(secs_of(&record.started).is_some());
    record
}

/// Finding 4: the owner took a made note away, file and line, and a later run of parts made it
/// again with the same bytes and the same line. Undo of the earlier run leaves that note and its
/// line, which are the later run's; the later run's own undo takes them.
#[test]
fn undo_of_an_earlier_parts_run_leaves_a_note_a_later_parts_run_made_again() {
    let m = Making::new();
    let earlier = m.complete();
    let rust = m.new[0].path.clone();
    std::fs::remove_file(&rust).unwrap();
    std::fs::write(&m.inbox, without_line_of(&m.inbox(), &rust)).unwrap();
    let later = later_run_making(&m, 0);
    let line_count = |text: &str| text.lines().filter(|l| l.contains("/rust.md)")).count();
    assert_eq!(line_count(&m.inbox()), 1);
    let record = started_earlier(&earlier, &m.library);
    let plan = prepare(&record, &m.library);
    assert_eq!(plan.later, [rust.clone()], "{plan:?}");
    assert_eq!(plan.notes, [m.new[1].path.clone()], "{plan:?}");
    let sentence = plan.sentence("inbox");
    assert!(
        sentence.contains("1 new note this run made is a later run's now"),
        "{sentence}"
    );
    let report = undo(&earlier, &record, &m.library, &mut TestGate::new());
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(report.later, [rust.clone()], "{report:?}");
    assert_eq!(text_of(&rust), m.new[0].text);
    assert_eq!(line_count(&m.inbox()), 1, "the later run's line stays");
    assert!(!m.new[1].path.exists(), "the earlier run's own note goes");
    // The later run's undo takes its note and its line.
    let report = m.undo(&later);
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(report.removed_notes, [rust.clone()], "{report:?}");
    assert!(!rust.exists());
    assert_eq!(line_count(&m.inbox()), 0);
}

/// Fills the library folder past what its listing reads, so the listing is not complete.
fn crowd(library: &Path) {
    for i in 0..=LISTING_MAX_FILES {
        std::fs::write(library.join(format!("zz-crowd-{i:05}.md")), "").unwrap();
    }
}

fn uncrowd(library: &Path) {
    for entry in std::fs::read_dir(library).unwrap() {
        let path = entry.unwrap().path();
        if path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("zz-crowd-"))
        {
            std::fs::remove_file(path).unwrap();
        }
    }
}

/// Finding 8: a library that cannot be read in full cannot say which lines still list a made
/// note. Undo refuses, as undo of every other run does, and nothing is touched: the source keeps
/// what the run left, the notes and their lines stay, and the run is not marked.
#[test]
fn a_parts_undo_with_made_notes_refuses_while_the_library_cannot_be_read_in_full() {
    let m = Making::new();
    let path = m.complete();
    let inbox = m.inbox();
    crowd(&m.library);
    let record = load(&path, &m.library).unwrap();
    let plan = prepare(&record, &m.library);
    assert!(
        plan.refusal
            .as_deref()
            .is_some_and(|r| r.contains("could not be read in full")),
        "{plan:?}"
    );
    let report = m.undo(&path);
    assert!(report.refusal.is_some(), "{report:?}");
    assert!(report.restored.is_empty() && report.removed_notes.is_empty());
    assert_eq!(text_of(&m.source.path), m.source.after);
    assert!(m.new.iter().all(|n| text_of(&n.path) == n.text));
    assert_eq!(m.inbox(), inbox);
    assert_eq!(load(&path, &m.library).unwrap().state, State::Done);
    uncrowd(&m.library);
    let report = m.undo(&path);
    assert_eq!(report.removed_notes.len(), 2, "{report:?}");
    assert_eq!(m.inbox(), INBOX);
}

/// Finding 8, the library read in part only after the plan: the source goes back, but every
/// line and every made note stays, and the run is left to be undone again, which then finishes.
#[test]
fn a_library_read_in_part_after_the_plan_keeps_the_lines_and_notes_and_leaves_undo_pending() {
    let m = Making::new();
    let path = m.complete();
    let inbox = m.inbox();
    let library = m.library.clone();
    seal::AFTER_PLAN.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            crowd(&library);
        }))
    });
    let report = m.undo(&path);
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(text_of(&m.source.path), m.source.before);
    assert!(report.removed_notes.is_empty() && report.removed_links == 0);
    assert!(!report.failures.is_empty(), "{report:?}");
    assert!(m.new.iter().all(|n| text_of(&n.path) == n.text));
    assert_eq!(m.inbox(), inbox);
    assert_eq!(load(&path, &m.library).unwrap().state, State::UndoPending);
    uncrowd(&m.library);
    let report = m.undo(&path);
    assert_eq!(report.removed_notes.len(), 2, "{report:?}");
    assert_eq!(m.inbox(), INBOX);
    assert_eq!(load(&path, &m.library).unwrap().state, State::Undone);
}

/// The run up to its outcome: both notes made and linked, the destination written.
fn up_to_the_outcome(m: &Making) -> (PathBuf, Record) {
    let (path, mut record) = m.start();
    m.make(&path, &mut record, 0);
    m.make(&path, &mut record, 1);
    crate::files::replace(&m.dest.file.path, m.dest.file.after.as_bytes()).unwrap();
    (path, record)
}

/// Finding 6: a made note another program replaced after it was marked made, or a destination
/// replaced after it was written, would leave their lines in no live file once the source is
/// cut. The outcome is refused and names the file, the record stays as it was, so the source
/// is not written; and the check the application makes just before the source write names it.
#[test]
fn a_receipt_whose_file_changed_since_the_run_wrote_it_keeps_the_source_whole() {
    for changed in [0, 1] {
        let m = Making::new();
        let (path, mut record) = up_to_the_outcome(&m);
        assert!(record.parts_receipts_changed().is_empty());
        let file = if changed == 0 {
            m.new[0].path.clone()
        } else {
            m.dest.file.path.clone()
        };
        std::fs::write(&file, "# Synced\n\nanother program's text\n").unwrap();
        assert_eq!(record.parts_receipts_changed(), [file.clone()]);
        let before = record.clone();
        let err = record
            .save_parts_outcome(&path, &m.library, &m.source.after, &[])
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData, "{err}");
        assert!(err.to_string().contains(&file.display().to_string()), "{err}");
        assert_eq!(record, before);
        assert_eq!(load(&path, &m.library).unwrap(), before);
        // Gone counts as changed too.
        std::fs::remove_file(&file).unwrap();
        assert_eq!(record.parts_receipts_changed(), [file.clone()]);
    }
}

/// Finding 6: a destination the run could not write is passed as failed and is not checked;
/// once the outcome is saved, the check just before the source write still sees a change.
#[test]
fn a_failed_destination_is_not_a_receipt_and_the_check_runs_again_after_the_outcome() {
    let m = Making::new();
    let (path, mut record) = m.start();
    m.make(&path, &mut record, 0);
    m.make(&path, &mut record, 1);
    // The destination was not written: it holds its original, and is a failure.
    let failed = [m.dest.file.path.clone()];
    record
        .save_parts_outcome(&path, &m.library, &m.source.after, &failed)
        .unwrap();
    assert!(record.parts_receipts_changed().is_empty());
    std::fs::write(&m.new[1].path, "# Garden\n\n- weeds\n").unwrap();
    assert_eq!(record.parts_receipts_changed(), [m.new[1].path.clone()]);
}
