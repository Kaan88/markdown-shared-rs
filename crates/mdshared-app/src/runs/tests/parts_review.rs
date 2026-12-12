//! File its parts with new notes: the toolkit's findings of the review of mdedit #51. A later
//! run's claim on a made note (4), a library read in part (8), each receipt checked again before
//! the source is cut (6), the link lines a run really added (7), and the bin handed only the file
//! undo checked (9).

use super::parts_new::{INBOX, Making, text_of};
use super::*;

/// The inbox without the lines that link `note`.
pub(super) fn without_line_of(text: &str, note: &Path) -> String {
    let name = note.file_name().unwrap().to_string_lossy().into_owned();
    text.lines()
        .filter(|l| !l.contains(&format!("/{name})")))
        .map(|l| format!("{l}\n"))
        .collect()
}

/// A later run of parts, from another source in the same folder, that makes `m.new[i]` again
/// with the same text and lists it with the same line. Gives its record's path.
pub(super) fn later_run_making(m: &Making, i: usize) -> PathBuf {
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
pub(super) fn started_earlier(path: &Path, library: &Path) -> Record {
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
    assert_eq!(plan.later, std::slice::from_ref(&rust), "{plan:?}");
    assert_eq!(plan.notes, [m.new[1].path.clone()], "{plan:?}");
    let sentence = plan.sentence("inbox");
    assert!(
        sentence.contains("1 new note this run made is a later run's now"),
        "{sentence}"
    );
    let report = undo(&earlier, &record, &m.library, &mut TestGate::new());
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(report.later, std::slice::from_ref(&rust), "{report:?}");
    assert_eq!(text_of(&rust), m.new[0].text);
    assert_eq!(line_count(&m.inbox()), 1, "the later run's line stays");
    assert!(!m.new[1].path.exists(), "the earlier run's own note goes");
    // The later run's undo takes its note and its line.
    let report = m.undo(&later);
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(
        report.removed_notes,
        std::slice::from_ref(&rust),
        "{report:?}"
    );
    assert!(!rust.exists());
    assert_eq!(line_count(&m.inbox()), 0);
}

/// The record at `path` moved to the name `name` in the runs folder and written again as
/// started in the second `secs`. Gives its new path.
pub(super) fn renamed_to(path: &Path, library: &Path, name: &str, secs: u64) -> PathBuf {
    let to = path.with_file_name(name);
    std::fs::rename(path, &to).unwrap();
    let mut record = load(&to, library).unwrap();
    record.started_secs = secs;
    record.started = utc(secs);
    record.close(&to, library).unwrap();
    assert_eq!(load(&to, library).unwrap().started_secs, secs);
    to
}

/// Finding 4's setting, with the later run in the earlier run's second: the owner took
/// `rust.md` away, file and line, and another run made it again. Gives the earlier record's
/// path and the later run's record path, named `later_name(stem)` in the same second.
pub(super) fn later_in_the_same_second(
    m: &Making,
    later_name: impl Fn(&str) -> String,
) -> (PathBuf, PathBuf) {
    let earlier = m.complete();
    let rust = m.new[0].path.clone();
    std::fs::remove_file(&rust).unwrap();
    std::fs::write(&m.inbox, without_line_of(&m.inbox(), &rust)).unwrap();
    let later = later_run_making(m, 0);
    let secs = load(&earlier, &m.library).unwrap().started_secs;
    let stem = stamp(secs, Kind::Parts);
    let later = renamed_to(&later, &m.library, &later_name(&stem), secs);
    (earlier, later)
}

/// Review of toolkit #369, finding 3: two runs of parts started in one second are ordered by
/// the number in the record's name, the higher one made later. Undo of the earlier run leaves
/// the note the later one made again; undo of the later run takes it.
#[test]
fn a_later_run_of_the_same_second_is_ordered_by_the_number_in_its_name() {
    let m = Making::new();
    let (earlier, later) = later_in_the_same_second(&m, |stem| format!("{stem}-2.json"));
    let rust = m.new[0].path.clone();
    let record = load(&earlier, &m.library).unwrap();
    let plan = prepare(&record, &m.library);
    assert_eq!(plan.later, std::slice::from_ref(&rust), "{plan:?}");
    assert!(plan.later_unread.is_empty());
    // The earlier run is not a later run's claim on the later run's own note.
    let later_record = load(&later, &m.library).unwrap();
    let plan = prepare(&later_record, &m.library);
    assert!(plan.later.is_empty(), "{plan:?}");
    assert_eq!(plan.notes, std::slice::from_ref(&rust), "{plan:?}");
    let report = undo(&earlier, &record, &m.library, &mut TestGate::new());
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(text_of(&rust), m.new[0].text, "the later run's note stays");
    assert!(!m.new[1].path.exists(), "the earlier run's own note goes");
}

/// Finding 3: a run of the same second whose record's name does not order it against this one
/// (here a name of no number) counts as a later run: what it made stays.
#[test]
fn a_run_of_the_same_second_that_cannot_be_ordered_counts_as_later() {
    let m = Making::new();
    let (earlier, _) = later_in_the_same_second(&m, |stem| format!("{stem}-imported.json"));
    let rust = m.new[0].path.clone();
    let record = load(&earlier, &m.library).unwrap();
    let plan = prepare(&record, &m.library);
    assert_eq!(plan.later, std::slice::from_ref(&rust), "{plan:?}");
    let report = undo(&earlier, &record, &m.library, &mut TestGate::new());
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(text_of(&rust), m.new[0].text);
}

/// Finding 3: a record named as started in this run's second or later that cannot be read
/// may be of a run that made the same names: everything this run made stays, the plan names
/// that record, and the question says so.
#[test]
fn an_unreadable_later_record_keeps_everything_the_run_made() {
    let m = Making::new();
    let earlier = m.complete();
    let record = load(&earlier, &m.library).unwrap();
    let stem = stamp(record.started_secs + 5, Kind::Parts);
    let unread = earlier.with_file_name(format!("{stem}.json"));
    std::fs::write(&unread, "{ \"version\": 2, \"kind\": \"parts\", damaged").unwrap();
    let plan = prepare(&record, &m.library);
    assert_eq!(plan.later_unread, std::slice::from_ref(&unread), "{plan:?}");
    assert_eq!(plan.later.len(), 2, "{plan:?}");
    assert!(plan.notes.is_empty(), "{plan:?}");
    let sentence = plan.sentence("inbox");
    assert!(sentence.contains("its record cannot be read"), "{sentence}");
    let inbox = m.inbox();
    let report = m.undo(&earlier);
    assert!(report.refusal.is_none(), "{report:?}");
    assert!(m.new.iter().all(|n| text_of(&n.path) == n.text));
    assert_eq!(m.inbox(), inbox, "the lines stay with their notes");
    assert_eq!(text_of(&m.source.path), m.source.before);
}

/// Review of toolkit #369, finding 5: the owner took the run's destination `food.md` away, and
/// a later run of parts made it again as a new note, with the very bytes this run wrote there.
/// Undo of the earlier run puts its source back but not its original over that note, which is
/// the later run's now; the question says so.
#[test]
fn undo_does_not_put_an_original_back_over_a_destination_a_later_run_made_again() {
    let m = Making::new();
    let earlier = m.complete();
    let food = m.dest.file.path.clone();
    std::fs::remove_file(&food).unwrap();
    let source = RewriteFile {
        path: m.source.path.with_file_name("b-dump.md"),
        before: "- soup\n- other\n".into(),
        after: "- other\n".into(),
        bom: false,
    };
    std::fs::write(&source.path, &source.before).unwrap();
    let again = PartsNewNote {
        path: food.clone(),
        text: m.dest.file.after.clone(),
        ranges: vec![(1, 1)],
        title_added: true,
        sections: vec!["Wiki".into()],
        line: library::link_line("Food", &food),
    };
    let (path, mut record) = start_parts_new(
        &m.library,
        "Again.",
        None,
        &source,
        &[],
        std::slice::from_ref(&again),
        Some(&m.inbox),
    )
    .unwrap();
    crate::files::create_new(&food, again.text.as_bytes()).unwrap();
    record.mark_note_made(&path, &m.library, &food).unwrap();
    record
        .save_parts_outcome(&path, &m.library, &source.after, &[])
        .unwrap();
    crate::files::replace(&source.path, source.after.as_bytes()).unwrap();
    record.state = State::Done;
    record.close(&path, &m.library).unwrap();
    let record = started_earlier(&earlier, &m.library);
    let plan = prepare(&record, &m.library);
    assert_eq!(
        plan.restore,
        std::slice::from_ref(&m.source.path),
        "{plan:?}"
    );
    assert_eq!(plan.restore_later, std::slice::from_ref(&food), "{plan:?}");
    let sentence = plan.sentence("inbox");
    assert!(
        sentence.contains("1 file this run rewrote was made again by a later run and stays"),
        "{sentence}"
    );
    let report = undo(&earlier, &record, &m.library, &mut TestGate::new());
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(text_of(&m.source.path), m.source.before);
    assert_eq!(
        text_of(&food),
        m.dest.file.after,
        "the later run's note stays"
    );
    assert!(report.later.contains(&food), "{report:?}");
}

/// Review of toolkit #369, finding 10: the owner took the made note `rust.md` away but kept its
/// line, and a later run made the note again and listed it once more: two lines, one of them
/// this run's. Undo of the earlier run leaves the note, the later run's, and takes its own
/// line out, one occurrence, as many as the later runs do not record as theirs.
#[test]
fn undo_takes_its_own_line_out_beside_a_later_run_s_note() {
    let m = Making::new();
    let earlier = m.complete();
    let rust = m.new[0].path.clone();
    std::fs::remove_file(&rust).unwrap();
    later_run_making(&m, 0);
    let count = |text: &str| text.lines().filter(|l| l.contains("/rust.md)")).count();
    assert_eq!(count(&m.inbox()), 2, "{}", m.inbox());
    let record = started_earlier(&earlier, &m.library);
    let plan = prepare(&record, &m.library);
    assert_eq!(plan.later, std::slice::from_ref(&rust), "{plan:?}");
    assert_eq!(
        plan.links.iter().map(|(_, r)| r.len()).sum::<usize>(),
        2,
        "rust.md's line and garden.md's: {plan:?}"
    );
    let report = undo(&earlier, &record, &m.library, &mut TestGate::new());
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(count(&m.inbox()), 1, "{}", m.inbox());
    assert_eq!(text_of(&rust), m.new[0].text, "the later run's note stays");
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

/// A gate that, once it has taken the lines out, fills the library folder past what its
/// listing reads: the library can be read in full for the lines and not for the notes after.
struct CrowdedAfterRemoval {
    inner: TestGate,
    library: PathBuf,
}

impl Gate for CrowdedAfterRemoval {
    fn add_links(&mut self, file: &Path, links: &[Link]) -> Result<(), String> {
        self.inner.add_links(file, links)
    }

    fn remove_links(
        &mut self,
        file: &Path,
        links: &[LinkRemoval],
        headings: &[Vec<String>],
    ) -> Result<(), String> {
        let done = self.inner.remove_links(file, links, headings);
        crowd(&self.library);
        done
    }

    fn remove_links_added(
        &mut self,
        file: &Path,
        links: &[LinkRemoval],
        headings: &[Vec<String>],
        added: &Added,
    ) -> Result<(), String> {
        let done = self.inner.remove_links_added(file, links, headings, added);
        crowd(&self.library);
        done
    }
}

/// Review of toolkit #369, finding 11: the library could be read in full for the lines, and
/// then not for the notes. Every made note stays, the report says why, and the run is left
/// "undo pending", to be undone again, which then finishes.
#[test]
fn a_library_read_in_part_after_the_lines_keeps_the_notes_and_leaves_undo_pending() {
    let m = Making::new();
    let path = m.complete();
    let record = load(&path, &m.library).unwrap();
    let mut gate = CrowdedAfterRemoval {
        inner: TestGate::new(),
        library: m.library.clone(),
    };
    let report = undo(&path, &record, &m.library, &mut gate);
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(report.removed_links, 2, "{report:?}");
    assert!(report.removed_notes.is_empty(), "{report:?}");
    assert_eq!(report.held_back.len(), 2, "{report:?}");
    assert!(!report.failures.is_empty(), "{report:?}");
    assert!(m.new.iter().all(|n| text_of(&n.path) == n.text));
    assert_eq!(load(&path, &m.library).unwrap().state, State::UndoPending);
    uncrowd(&m.library);
    let report = m.undo(&path);
    assert_eq!(report.removed_notes.len(), 2, "{report:?}");
    assert_eq!(load(&path, &m.library).unwrap().state, State::Undone);
}

/// Review of toolkit #369, finding 12: a run of parts whose record, with what a link's add
/// keeps ([`Added`]), fits only without the source digest it has still to save does not read
/// back: it would lose its signature when the outcome is saved. One that fits with it does.
#[test]
fn a_parts_record_is_measured_with_the_source_digest_it_has_still_to_save() {
    let m = Making::new();
    let (_, record) = m.start();
    assert!(record.originals[0].written.is_empty());
    let with = |n: usize| {
        let mut probe = record.clone();
        probe.added.push(Added {
            file: m.inbox.clone(),
            before: "x".repeat(n),
            written: "0".repeat(64),
        });
        probe
    };
    let mut probe = with(0);
    probe.state = State::longest();
    let room = RECORD_MAX - seal::SIGNATURE - probe.to_json(&m.library).len() as u64;
    // Ten bytes under the cap without the digest, fifty-four over it with.
    let mut near = with(room as usize - 10);
    assert!(!reads_back(&mut near, &m.library));
    let mut fits = with(room as usize - 64);
    assert!(reads_back(&mut fits, &m.library));
    // Once the digest is saved there is nothing pending, and the same bytes are measured.
    let mut saved = with(room as usize - 64);
    saved.originals[0].written = "0".repeat(64);
    assert!(reads_back(&mut saved, &m.library));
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
        assert_eq!(record.parts_receipts_changed(), std::slice::from_ref(&file));
        let before = record.clone();
        let err = record
            .save_parts_outcome(&path, &m.library, &m.source.after, &[])
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData, "{err}");
        assert!(
            err.to_string().contains(&file.display().to_string()),
            "{err}"
        );
        assert_eq!(record, before);
        assert_eq!(load(&path, &m.library).unwrap(), before);
        // Gone counts as changed too.
        std::fs::remove_file(&file).unwrap();
        assert_eq!(record.parts_receipts_changed(), std::slice::from_ref(&file));
    }
}

/// Review of toolkit #369, finding 6: a destination the run wrote and another program then
/// put back to its original bytes is not a success. The outcome that does not pass it as
/// failed is refused and names it; and once an outcome is saved, the check just before the
/// source write names a destination put back to its original.
#[test]
fn a_destination_put_back_to_its_original_is_not_a_receipt() {
    let m = Making::new();
    let (path, mut record) = up_to_the_outcome(&m);
    let dest = m.dest.file.path.clone();
    std::fs::write(&dest, &m.dest.file.before).unwrap();
    let before = record.clone();
    let err = record
        .save_parts_outcome(&path, &m.library, &m.source.after, &[])
        .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData, "{err}");
    assert!(
        err.to_string().contains(&dest.display().to_string()),
        "{err}"
    );
    assert_eq!(record, before);
    // Written again, the outcome is saved; put back after that, the last check names it.
    std::fs::write(&dest, &m.dest.file.after).unwrap();
    record
        .save_parts_outcome(&path, &m.library, &m.source.after, &[])
        .unwrap();
    assert!(record.parts_receipts_changed().is_empty());
    std::fs::write(&dest, &m.dest.file.before).unwrap();
    assert_eq!(record.parts_receipts_changed(), std::slice::from_ref(&dest));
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

/// The whole run with the notes' lines added through [`Record::link_made_notes`] and `gate`;
/// gives the record's path and what the linking said.
fn complete_linked(m: &Making, gate: &mut dyn Gate) -> (PathBuf, io::Result<Vec<PathBuf>>) {
    let (path, mut record) = m.start();
    for note in &m.new {
        crate::files::create_new(&note.path, note.text.as_bytes()).unwrap();
        record
            .mark_note_made(&path, &m.library, &note.path)
            .unwrap();
    }
    let linked = record.link_made_notes(&path, &m.library, gate);
    crate::files::replace(&m.dest.file.path, m.dest.file.after.as_bytes()).unwrap();
    record
        .save_parts_outcome(&path, &m.library, &m.source.after, &[])
        .unwrap();
    crate::files::replace(&m.source.path, m.source.after.as_bytes()).unwrap();
    record.state = State::Done;
    record.close(&path, &m.library).unwrap();
    (path, linked)
}

/// Finding 7: the record keeps what the add really did, so undo gives the library file back
/// byte for byte: its Windows line ends and its last line without a break, as they were.
#[test]
fn undo_gives_the_library_file_back_byte_for_byte_after_the_run_s_own_add() {
    let m = Making::new();
    let shape = "# Inbox\r\n\r\n## Wiki\r\n\r\n- [Wiki dump](notes/wiki-dump.md)";
    std::fs::write(&m.inbox, shape).unwrap();
    let (path, linked) = complete_linked(&m, &mut TestGate::new());
    assert_eq!(
        linked.unwrap(),
        [m.new[0].path.clone(), m.new[1].path.clone()]
    );
    assert!(m.inbox().contains("[Rust]") && m.inbox().contains("[Garden]"));
    let record = load(&path, &m.library).unwrap();
    assert_eq!(record.added.len(), 1, "{:?}", record.added);
    assert_eq!(record.added[0].before, shape);
    let report = m.undo(&path);
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(report.removed_notes.len(), 2, "{report:?}");
    assert_eq!(std::fs::read(&m.inbox).unwrap(), shape.as_bytes());
}

/// Finding 7: the library already had a line for `rust.md` (the owner's, the same as the
/// run's), and the run's own add was refused. The record forgets the run's lines, so undo
/// leaves the owner's line, and the note it lists; the other note, listed by nothing, goes.
#[test]
fn undo_leaves_a_line_that_was_there_before_when_the_run_s_own_add_was_refused() {
    let m = Making::new();
    let note = &m.new[0];
    let owners = with_links_added(
        INBOX,
        &[Link {
            path: note.path.clone(),
            title: link_parts(&note.line).0,
            sections: note.sections.clone(),
            line: note.line.clone(),
        }],
    );
    std::fs::write(&m.inbox, &owners).unwrap();
    let mut refusing = TestGate::new();
    refusing.refusals.push(m.inbox.clone());
    let (path, linked) = complete_linked(&m, &mut refusing);
    let why = linked.unwrap_err();
    assert!(why.to_string().contains("unsaved changes"), "{why}");
    let record = load(&path, &m.library).unwrap();
    assert!(
        record
            .notes
            .iter()
            .filter(|n| n.created)
            .all(|n| n.line.is_empty()),
        "{record:?}"
    );
    assert!(record.added.is_empty());
    let report = m.undo(&path);
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(report.removed_links, 0, "{report:?}");
    assert_eq!(
        report.held_back,
        std::slice::from_ref(&note.path),
        "{report:?}"
    );
    assert_eq!(report.removed_notes, [m.new[1].path.clone()], "{report:?}");
    assert_eq!(text_of(&note.path), note.text);
    assert_eq!(m.inbox(), owners);
    assert_eq!(text_of(&m.source.path), m.source.before);
}

/// A gate that answers as `inner` does and, from its add on, makes every write of the record
/// at `record` fail: a record that cannot be written again after the gate answered.
struct RecordLostAfterAdd {
    inner: TestGate,
    record: PathBuf,
    refused: Option<crate::settings::refused::Guard>,
}

impl Gate for RecordLostAfterAdd {
    fn add_links(&mut self, file: &Path, links: &[Link]) -> Result<(), String> {
        self.refused = Some(crate::settings::refused::writes_to(&self.record));
        self.inner.add_links(file, links)
    }

    fn remove_links(
        &mut self,
        file: &Path,
        links: &[LinkRemoval],
        headings: &[Vec<String>],
    ) -> Result<(), String> {
        self.inner.remove_links(file, links, headings)
    }
}

/// The run's notes made and marked, then [`Record::link_made_notes`] through a gate after
/// whose answer the record cannot be written. Gives the record's path, the gate and what the
/// linking said.
fn linked_then_record_lost(m: &Making, inner: TestGate) -> (PathBuf, io::Result<Vec<PathBuf>>) {
    let (path, mut record) = m.start();
    for note in &m.new {
        crate::files::create_new(&note.path, note.text.as_bytes()).unwrap();
        record
            .mark_note_made(&path, &m.library, &note.path)
            .unwrap();
    }
    let mut gate = RecordLostAfterAdd {
        inner,
        record: path.clone(),
        refused: None,
    };
    let linked = record.link_made_notes(&path, &m.library, &mut gate);
    drop(gate);
    let on_disk = load(&path, &m.library).unwrap();
    assert_eq!(on_disk, record, "the record in memory is the one on disk");
    (path, linked)
}

/// Review of toolkit #369, finding 4: the gate refused the run's lines, and the record could
/// not be written after that answer. The record on disk claims none of the lines, so undo
/// leaves the owner's line that reads the same, and the note it lists.
#[test]
fn a_refused_add_whose_record_cannot_be_written_after_leaves_no_claimed_line() {
    let m = Making::new();
    let note = &m.new[0];
    let owners = with_links_added(
        INBOX,
        &[Link {
            path: note.path.clone(),
            title: link_parts(&note.line).0,
            sections: note.sections.clone(),
            line: note.line.clone(),
        }],
    );
    std::fs::write(&m.inbox, &owners).unwrap();
    let mut refusing = TestGate::new();
    refusing.refusals.push(m.inbox.clone());
    let (path, linked) = linked_then_record_lost(&m, refusing);
    assert!(linked.is_err());
    let record = load(&path, &m.library).unwrap();
    assert!(
        record
            .notes
            .iter()
            .filter(|n| n.created)
            .all(|n| n.line.is_empty()),
        "{record:?}"
    );
    let mut record = record;
    record.state = State::Stopped;
    record.close(&path, &m.library).unwrap();
    let report = m.undo(&path);
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(report.removed_links, 0, "{report:?}");
    assert_eq!(m.inbox(), owners);
    assert_eq!(text_of(&note.path), note.text);
}

/// Finding 4: the gate added the lines and the record could not be written after. That is the
/// answer (an error, not the notes linked), and the record on disk claims no line, so undo
/// leaves the lines in the library file, and the notes they list.
#[test]
fn an_add_whose_record_cannot_be_written_after_is_an_error_and_claims_no_line() {
    let m = Making::new();
    let (path, linked) = linked_then_record_lost(&m, TestGate::new());
    let err = linked.unwrap_err();
    assert!(err.to_string().contains("refuses"), "{err}");
    assert!(m.inbox().contains("[Rust]") && m.inbox().contains("[Garden]"));
    let record = load(&path, &m.library).unwrap();
    assert!(
        record
            .notes
            .iter()
            .filter(|n| n.created)
            .all(|n| n.line.is_empty()),
        "{record:?}"
    );
    assert!(record.added.is_empty());
}

/// The inbox with the owner's line for `rust.md`, the same as the run's, written; gives it.
fn owners_line_for(m: &Making) -> String {
    let note = &m.new[0];
    let owners = with_links_added(
        INBOX,
        &[Link {
            path: note.path.clone(),
            title: link_parts(&note.line).0,
            sections: note.sections.clone(),
            line: note.line.clone(),
        }],
    );
    std::fs::write(&m.inbox, &owners).unwrap();
    owners
}

/// Review of toolkit #369, finding 7: the library already had the line the run plans for
/// `rust.md` (the owner's, the same as the run's), and the application's own add of the
/// run's lines then failed. The record does not count that line as the run's, so undo leaves
/// the owner's only line, and the note it lists; and `link_made_notes` would not add it again.
#[test]
fn a_planned_line_the_library_holds_already_is_not_the_run_s() {
    let m = Making::new();
    let note = &m.new[0];
    let owners = owners_line_for(&m);
    let (path, mut record) = m.start();
    assert!(record.notes[1].line.is_empty(), "{record:?}");
    assert_eq!(record.notes[2].line, m.new[1].line);
    for n in &m.new {
        crate::files::create_new(&n.path, n.text.as_bytes()).unwrap();
        record.mark_note_made(&path, &m.library, &n.path).unwrap();
    }
    // The application's own add failed: no line of the run's is in the library.
    crate::files::replace(&m.dest.file.path, m.dest.file.after.as_bytes()).unwrap();
    record
        .save_parts_outcome(&path, &m.library, &m.source.after, &[])
        .unwrap();
    crate::files::replace(&m.source.path, m.source.after.as_bytes()).unwrap();
    record.state = State::Done;
    record.close(&path, &m.library).unwrap();
    let report = m.undo(&path);
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(report.removed_links, 0, "{report:?}");
    assert_eq!(m.inbox(), owners, "the owner's line stays");
    assert_eq!(
        text_of(&note.path),
        note.text,
        "and so does the note it lists"
    );
    assert_eq!(report.removed_notes, [m.new[1].path.clone()], "{report:?}");
    // Through `link_made_notes`, only the line the library does not hold is added.
    let m = Making::new();
    owners_line_for(&m);
    let mut gate = TestGate::new();
    let (_, linked) = complete_linked(&m, &mut gate);
    assert_eq!(linked.unwrap(), [m.new[1].path.clone()]);
    assert_eq!(
        m.inbox().matches("/rust.md)").count(),
        1,
        "no second line for rust.md: {}",
        m.inbox()
    );
}

/// A gate before whose add another editor puts `text` in the library file: the change made
/// between the run's own read of the file and the gate's. With `says`, it hands back what its
/// add read and wrote ([`Gate::add_links_read`]); without, it is a gate that does not.
struct EditedBeforeTheAdd {
    inner: TestGate,
    text: String,
    says: bool,
}

impl Gate for EditedBeforeTheAdd {
    fn add_links(&mut self, file: &Path, links: &[Link]) -> Result<(), String> {
        std::fs::write(file, &self.text).unwrap();
        self.inner.add_links(file, links)
    }

    fn add_links_read(
        &mut self,
        file: &Path,
        links: &[Link],
    ) -> Result<Option<LinksAdded>, String> {
        if !self.says {
            return self.add_links(file, links).map(|()| None);
        }
        std::fs::write(file, &self.text).unwrap();
        self.inner.add_links_read(file, links)
    }

    fn remove_links(
        &mut self,
        file: &Path,
        links: &[LinkRemoval],
        headings: &[Vec<String>],
    ) -> Result<(), String> {
        self.inner.remove_links(file, links, headings)
    }
}

/// Review of toolkit #369, finding 8: the library file ended without a line break when the run
/// read it, and another editor added one just before the gate's add, which gives the same text
/// either way. A gate that says what its add read has the record keep that text, so undo gives
/// back the line break; a gate that does not leaves the record no text to give back, and undo
/// takes the lines out of the file as it is, line break and all.
#[test]
fn undo_keeps_a_change_made_between_the_run_s_read_and_the_gate_s_add() {
    for says in [true, false] {
        let m = Making::new();
        let read = INBOX.trim_end().to_string();
        std::fs::write(&m.inbox, &read).unwrap();
        let mut gate = EditedBeforeTheAdd {
            inner: TestGate::new(),
            text: INBOX.to_string(),
            says,
        };
        let (path, linked) = complete_linked(&m, &mut gate);
        assert_eq!(linked.unwrap().len(), 2);
        let record = load(&path, &m.library).unwrap();
        if says {
            assert_eq!(record.added.len(), 1, "{:?}", record.added);
            assert_eq!(record.added[0].before, INBOX);
        } else {
            assert!(record.added.is_empty(), "{:?}", record.added);
        }
        let report = m.undo(&path);
        assert!(report.refusal.is_none(), "{report:?}");
        assert_eq!(report.removed_notes.len(), 2, "{report:?}");
        assert_eq!(m.inbox(), INBOX, "says: {says}");
    }
}

/// Review of toolkit #369, finding 9: the planned lines link the notes by a path relative to
/// the library file, as an application writes them. The gate writes each line as it was
/// recorded, so undo finds its own lines, takes them out, and the notes go with them.
#[test]
fn a_recorded_relative_link_is_written_and_undone_as_it_was_recorded() {
    let mut m = Making::new();
    for (note, title) in m.new.iter_mut().zip(["Rust", "Garden"]) {
        let name = note
            .path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        note.line = library::link_line(title, Path::new(&format!("notes/{name}")));
    }
    let (path, linked) = complete_linked(&m, &mut TestGate::new());
    assert_eq!(
        linked.unwrap(),
        [m.new[0].path.clone(), m.new[1].path.clone()]
    );
    assert!(
        m.inbox().contains("- [Rust](notes/rust.md)"),
        "{}",
        m.inbox()
    );
    assert!(
        !m.inbox()
            .contains(&m.library.display().to_string().replace('\\', "/"))
    );
    let report = m.undo(&path);
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(report.removed_links, 2, "{report:?}");
    assert_eq!(report.removed_notes.len(), 2, "{report:?}");
    assert_eq!(m.inbox(), INBOX);
}

/// Finding 7: `link_made_notes` is the writing record's alone, and links nothing for a run
/// whose notes have no line.
#[test]
fn link_made_notes_refuses_a_record_that_is_not_writing_new_notes() {
    let m = Making::new();
    let path = m.complete();
    let mut done = load(&path, &m.library).unwrap();
    let mut gate = TestGate::new();
    assert!(done.link_made_notes(&path, &m.library, &mut gate).is_err());
    assert!(gate.added.is_empty());
    let (path, mut fresh) = m.start();
    // Nothing made yet: nothing to link.
    assert_eq!(
        fresh.link_made_notes(&path, &m.library, &mut gate).unwrap(),
        Vec::<PathBuf>::new()
    );
    assert!(gate.added.is_empty());
}

/// A bin that moves what it takes into a folder, says it can be taken back, records each call,
/// and says it would remove the files in `for_good` for good (a drive with no Recycle Bin).
struct FolderBin {
    into: PathBuf,
    calls: Vec<PathBuf>,
    for_good: Vec<PathBuf>,
}

impl FolderBin {
    fn new(m: &Making) -> FolderBin {
        let into = m.dir.join("bin");
        std::fs::create_dir_all(&into).unwrap();
        FolderBin {
            into,
            calls: Vec::new(),
            for_good: Vec::new(),
        }
    }

    fn holds(&self, path: &Path) -> bool {
        self.into.join(path.file_name().unwrap()).exists()
    }
}

impl Bin for FolderBin {
    fn recycle(&mut self, path: &Path) -> Result<(), String> {
        self.calls.push(path.to_path_buf());
        std::fs::rename(path, self.into.join(path.file_name().unwrap())).map_err(|e| e.to_string())
    }

    fn recoverable(&self) -> bool {
        true
    }

    fn removes_for_good_at(&self, path: &Path) -> bool {
        self.for_good.iter().any(|p| same_path(p, path))
    }
}

/// The record at `path`, signed as written or with its signature taken off.
fn read_as(path: &Path, library: &Path, signed: bool) -> Record {
    if !signed {
        super::signed::unsign(path);
    }
    let record = super::signed::read_later(path, library, &load(path, library).unwrap());
    assert_eq!(standing(&record) == Standing::Signed, signed);
    record
}

const SAVED: &str = "# Rust\n\nSaved by an editor just then.\n";

/// Finding 9: undo checked a made note's bytes, then an editor saved over it before the bin
/// was handed it. The bin is not handed the saved file: it is kept with what was saved, the
/// report says why, and the run stays to be undone again. The other note goes to the bin.
#[test]
fn a_made_note_saved_over_just_before_the_bin_is_not_handed_to_the_bin() {
    for signed in [true, false] {
        let m = Making::new();
        let path = m.complete();
        let record = read_as(&path, &m.library, signed);
        let rust = m.new[0].path.clone();
        let save = {
            let rust = rust.clone();
            move |at: &Path| {
                assert!(same_path(at, &rust), "the first note disposed of");
                std::fs::write(&rust, SAVED).unwrap();
            }
        };
        seal::BEFORE_DISPOSAL.with(|hook| *hook.borrow_mut() = Some(Box::new(save)));
        let mut bin = FolderBin::new(&m);
        let report = undo_with(&path, &record, &m.library, &mut TestGate::new(), &mut bin);
        assert!(report.refusal.is_none(), "{report:?}");
        assert!(!bin.calls.iter().any(|p| same_path(p, &rust)), "{report:?}");
        assert_eq!(text_of(&rust), SAVED);
        assert!(
            report
                .bin_failures
                .iter()
                .any(|f| same_path(&f.path, &rust) && f.why.contains("changed after undo")),
            "{report:?}"
        );
        assert!(bin.holds(&m.new[1].path), "signed: {signed}, {report:?}");
        assert_eq!(load(&path, &m.library).unwrap().state, State::UndoPending);
    }
}

/// Finding 9, and the bin mdedit's item 2 needs: a note on a drive the bin says has no bin is
/// not handed to it, and is removed by undo itself, through the handle it checks the bytes by,
/// so a save just then is kept; the others go to the bin as before.
#[test]
fn a_note_the_bin_would_remove_for_good_is_removed_by_undo_itself_checked() {
    for signed in [true, false] {
        let m = Making::new();
        let path = m.complete();
        let record = read_as(&path, &m.library, signed);
        let rust = m.new[0].path.clone();
        let mut bin = FolderBin::new(&m);
        bin.for_good.push(rust.clone());
        let report = undo_with(&path, &record, &m.library, &mut TestGate::new(), &mut bin);
        assert!(report.refusal.is_none(), "{report:?}");
        assert_eq!(report.removed_notes.len(), 2, "{report:?}");
        assert!(!rust.exists() && !bin.holds(&rust), "removed, not binned");
        assert!(!bin.calls.iter().any(|p| same_path(p, &rust)));
        assert!(bin.holds(&m.new[1].path));
        assert_eq!(load(&path, &m.library).unwrap().state, State::Undone);
    }
    // A save in the moment before that removal keeps the note.
    let m = Making::new();
    let path = m.complete();
    let record = load(&path, &m.library).unwrap();
    let rust = m.new[0].path.clone();
    let save = {
        let rust = rust.clone();
        move |_: &Path| std::fs::write(&rust, SAVED).unwrap()
    };
    seal::BEFORE_DISPOSAL.with(|hook| *hook.borrow_mut() = Some(Box::new(save)));
    let mut bin = FolderBin::new(&m);
    bin.for_good.push(rust.clone());
    let report = undo_with(&path, &record, &m.library, &mut TestGate::new(), &mut bin);
    assert_eq!(text_of(&rust), SAVED, "{report:?}");
    assert!(
        report
            .bin_failures
            .iter()
            .any(|f| same_path(&f.path, &rust)),
        "{report:?}"
    );
}
