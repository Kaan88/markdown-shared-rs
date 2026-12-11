//! File its parts with new notes: the toolkit's findings of the review of mdedit #51. A later
//! run's claim on a made note (4), a library read in part (8), each receipt checked again before
//! the source is cut (6), the link lines a run really added (7), and the bin handed only the file
//! undo checked (9).

use super::parts_new::{Making, text_of};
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
