//! The review of toolkit #371: what a record's name proves about its order, what a later
//! record's claims are worth, the receipts and the library listing read once and whole, and the
//! lines a run of parts says it added.

use super::parts_new::{Making, text_of};
use super::parts_review::{later_run_making, renamed_to, without_line_of};
use super::*;

/// Finding 1: a record's number comes after the highest one of its second and kind, so a
/// number freed when an older record was taken away is not given to a newer run while a higher
/// one is there.
#[test]
fn a_new_record_is_numbered_after_the_highest_and_never_takes_a_freed_number() {
    let m = Making::new();
    let (first, record) = m.start();
    let second = record.create(&m.library).unwrap();
    let stem = stamp(record.started_secs, Kind::Parts);
    assert_eq!(first.file_name().unwrap(), format!("{stem}.json").as_str());
    assert_eq!(
        second.file_name().unwrap(),
        format!("{stem}-2.json").as_str()
    );
    std::fs::remove_file(&first).unwrap();
    let third = record.create(&m.library).unwrap();
    assert_eq!(
        third.file_name().unwrap(),
        format!("{stem}-3.json").as_str(),
        "not the freed {stem}.json"
    );
    // Letters of either case are the same name on Windows and macOS: they count too.
    std::fs::rename(
        &third,
        third.with_file_name(format!("{}-7.JSON", stem.to_uppercase())),
    )
    .unwrap();
    let eighth = record.create(&m.library).unwrap();
    assert_eq!(
        eighth.file_name().unwrap(),
        format!("{stem}-8.json").as_str()
    );
}

/// Finding 1: the number a name holds, read back as `create` writes it, and nothing for a name
/// of another second, kind or shape.
#[test]
fn the_number_of_a_record_s_name_is_read_only_from_its_own_stem() {
    let stem = "2026-12-12T10-00-00Z-parts";
    assert_eq!(number_of(&format!("{stem}.json"), stem), Some(1));
    assert_eq!(number_of(&format!("{stem}-12.json"), stem), Some(12));
    assert_eq!(number_of(&format!("{stem}-3.JSON"), stem), Some(3));
    for other in [
        format!("{stem}-.json"),
        format!("{stem}-x.json"),
        format!("{stem}-2.done"),
        format!("{stem}s.json"),
        "2026-12-12T10-00-01Z-parts.json".to_string(),
        "2026-12-12T10-00-00Z-split.json".to_string(),
        ".json".to_string(),
        String::new(),
    ] {
        assert_eq!(number_of(&other, stem), None, "{other}");
    }
    for n in [1, 2, 10, 99] {
        assert_eq!(number_of(&record_name(stem, n), stem), Some(n));
    }
}

/// Finding 1: the record undone is `-3` of its second and `-2` is there, but `-1` is not: a
/// run of an older version, which took the lowest free number, may have made `-2` after this
/// run, in a number freed since. `-2` orders nothing, so the note it made again stays.
#[test]
fn a_gap_below_the_undone_record_s_number_leaves_a_lower_number_unordered() {
    let m = Making::new();
    let earlier = m.complete();
    let rust = m.new[0].path.clone();
    std::fs::remove_file(&rust).unwrap();
    std::fs::write(&m.inbox, without_line_of(&m.inbox(), &rust)).unwrap();
    let later = later_run_making(&m, 0);
    let secs = load(&earlier, &m.library).unwrap().started_secs;
    let stem = stamp(secs, Kind::Parts);
    let earlier = renamed_to(&earlier, &m.library, &format!("{stem}-3.json"), secs);
    let later = renamed_to(&later, &m.library, &format!("{stem}-2.json"), secs);
    let record = load(&earlier, &m.library).unwrap();
    let plan = prepare(&record, &m.library);
    assert_eq!(plan.later, std::slice::from_ref(&rust), "{plan:?}");
    assert!(!plan.notes.contains(&rust), "{plan:?}");
    // With `-1` there (an undone run's), nothing is missing below `-3`: `-2` was made
    // before it.
    let filler = later.with_file_name(format!("{stem}.json"));
    std::fs::copy(&later, &filler).unwrap();
    let mut undone = load(&filler, &m.library).unwrap();
    undone.state = State::Undone;
    undone.close(&filler, &m.library).unwrap();
    let plan = prepare(&record, &m.library);
    assert!(plan.later.is_empty(), "{plan:?}");
    assert!(plan.notes.contains(&rust), "{plan:?}");
    let report = undo(&earlier, &record, &m.library, &mut TestGate::new());
    assert!(report.refusal.is_none(), "{report:?}");
    assert!(!rust.exists());
}

/// Finding 3: an entry of the library folder that cannot be read, or a `.md` name whose kind
/// cannot be asked, may hide a file that lists a note: the listing is not complete, so undo
/// refuses rather than take that note for unlisted. A name gone since the folder was read lists
/// nothing, and the listing stays complete.
#[test]
fn a_library_entry_that_cannot_be_read_makes_the_listing_incomplete() {
    let m = Making::new();
    let inbox = m.inbox.clone();
    let hidden = m.library.join("hidden.md");
    let entries = |broken: bool| {
        let mut entries: Vec<io::Result<PathBuf>> = vec![Ok(inbox.clone())];
        if broken {
            entries.push(Err(io::Error::other(
                "the folder's next entry could not be read",
            )));
        }
        entries
    };
    let is_file = |answer: fn() -> io::Result<bool>| {
        let hidden = hidden.clone();
        move |path: &Path| {
            if same_path(path, &hidden) {
                answer()
            } else {
                std::fs::metadata(path).map(|m| m.is_file())
            }
        }
    };
    let whole = listed_from(&m.library, entries(false), is_file(|| Ok(true)), false);
    assert!(whole.complete);
    assert_eq!(whole.entries.len(), 1, "the source's line in the inbox");
    let broken = listed_from(&m.library, entries(true), is_file(|| Ok(true)), false);
    assert!(!broken.complete, "an entry that could not be read");
    let mut with_hidden = entries(false);
    with_hidden.push(Ok(hidden.clone()));
    let denied = listed_from(
        &m.library,
        with_hidden,
        is_file(|| Err(io::Error::from(io::ErrorKind::PermissionDenied))),
        false,
    );
    assert!(!denied.complete, "a .md name whose kind could not be asked");
    let mut with_hidden = entries(false);
    with_hidden.push(Ok(hidden.clone()));
    let gone = listed_from(
        &m.library,
        with_hidden,
        is_file(|| Err(io::Error::from(io::ErrorKind::NotFound))),
        false,
    );
    assert!(gone.complete, "a name gone since lists nothing");
    assert_eq!(gone.entries.len(), 1);
}

/// Finding 2: a destination not passed as failed held its original when it was read and was
/// gone a moment later (a sync client took it away). Each destination is read once and that
/// read is compared with what the run wrote, so the outcome is refused, naming it: two reads
/// with a test each passed it, the original at the first and nothing at the second.
#[test]
fn a_destination_is_judged_on_one_read_against_what_the_run_wrote() {
    let m = Making::new();
    let (path, mut record) = m.start();
    m.make(&path, &mut record, 0);
    m.make(&path, &mut record, 1);
    // The destination still holds its original: the application says it wrote it.
    let food = m.dest.file.path.clone();
    let reads = std::rc::Rc::new(std::cell::Cell::new(0));
    let seen = reads.clone();
    let watched = food.clone();
    BEFORE_DIGEST.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |read: &Path| {
            if same_path(read, &watched) {
                seen.set(seen.get() + 1);
                if seen.get() == 2 {
                    let _ = std::fs::remove_file(&watched);
                }
            }
        }));
    });
    let saved = record.save_parts_outcome(&path, &m.library, &m.source.after, &[]);
    BEFORE_DIGEST.with(|hook| hook.borrow_mut().take());
    let err = saved.unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData, "{err}");
    assert!(err.to_string().contains("food.md"), "{err}");
    assert_eq!(reads.get(), 1, "one read of the destination");
    assert!(
        load(&path, &m.library).unwrap().originals[0]
            .written
            .is_empty()
    );
}

/// Finding 4: the run made and marked `rust.md` and died before its own add of the line (or
/// the record could not be written before the gate was asked), so no line of the run's is in
/// the library; the owner then listed the note with a line that reads as the run's would.
/// The record names that line, but cannot show the gate added it: undo leaves it, and the note
/// it lists.
#[test]
fn a_planned_line_the_gate_never_added_is_not_taken_out() {
    let m = Making::new();
    let (path, mut record) = m.start();
    let note = &m.new[0];
    crate::files::create_new(&note.path, note.text.as_bytes()).unwrap();
    record
        .mark_note_made(&path, &m.library, &note.path)
        .unwrap();
    // The run dies here. The owner lists the note by hand, as the run would have.
    let owners = with_links_added(
        &m.inbox(),
        &[Link {
            path: note.path.clone(),
            title: link_parts(&note.line).0,
            sections: note.sections.clone(),
            line: note.line.clone(),
        }],
    );
    std::fs::write(&m.inbox, &owners).unwrap();
    let record = load(&path, &m.library).unwrap();
    assert_eq!(record.notes[1].line, note.line, "the record names the line");
    let plan = prepare(&record, &m.library);
    assert!(plan.links.is_empty(), "{plan:?}");
    assert_eq!(plan.held, std::slice::from_ref(&note.path), "{plan:?}");
    let report = m.undo(&path);
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(report.removed_links, 0, "{report:?}");
    assert_eq!(m.inbox(), owners, "the owner's line stays");
    assert_eq!(std::fs::read_to_string(&note.path).unwrap(), note.text);
}

/// Finding 4: the run added its lines through `link_made_notes`, which kept what the add did,
/// and died before its outcome. Those lines are the run's: undo takes them out, and the notes.
#[test]
fn a_run_that_died_after_its_own_add_takes_the_line_it_added() {
    let m = Making::new();
    let (path, mut record) = m.start();
    for note in &m.new {
        crate::files::create_new(&note.path, note.text.as_bytes()).unwrap();
        record
            .mark_note_made(&path, &m.library, &note.path)
            .unwrap();
    }
    record
        .link_made_notes(&path, &m.library, &mut TestGate::new())
        .unwrap();
    assert_eq!(record.added.len(), 1, "{record:?}");
    // The run dies here, before its outcome.
    let report = m.undo(&path);
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(report.removed_links, 2, "{report:?}");
    assert_eq!(report.removed_notes.len(), 2, "{report:?}");
    assert_eq!(m.inbox(), super::parts_new::INBOX);
}

/// Finding 5: the owner took the made note `rust.md` away, and a later run of parts made it
/// again; then that later run's record was damaged in a way the reader forgives. Each such
/// record claims everything: undo of the earlier run names it and leaves every note it made,
/// where the record read at its word would have claimed nothing and let undo take `rust.md`.
#[test]
fn a_later_record_damaged_but_readable_claims_everything() {
    fn rust_row(text: &str) -> (usize, usize) {
        let at = text.find("rust.md").unwrap();
        let start = text[..at].rfind('{').unwrap();
        let end = at + text[at..].find('}').unwrap() + 1;
        (start, end)
    }
    type Damage = (&'static str, fn(&str) -> String);
    let damages: [Damage; 5] = [
        ("a note row that does not parse", |text| {
            let (start, end) = rust_row(text);
            format!(
                "{}{{\"path\": 7, \"created\": true}}{}",
                &text[..start],
                &text[end..]
            )
        }),
        ("a note row with no word of being made", |text| {
            let (start, end) = rust_row(text);
            let row = text[start..end].replace("\"created\": true, ", "");
            format!("{}{row}{}", &text[..start], &text[end..])
        }),
        ("a start time that does not read", |text| {
            let at = text.find("\"started\": \"").unwrap() + "\"started\": \"".len();
            format!("{}garbled{}", &text[..at], &text[at + 20..])
        }),
        ("an original row that does not parse", |text| {
            text.replacen("\"originals\": [{", "\"originals\": [{\"path\": 1}, {", 1)
        }),
        (
            "a signature that is not this account's over the text",
            |text| {
                text.replacen(
                    "\"instruction\": \"Again.\"",
                    "\"instruction\": \"Again!\"",
                    1,
                )
            },
        ),
    ];
    for (i, (what, damage)) in damages.into_iter().enumerate() {
        let m = Making::new();
        let earlier = m.complete();
        let rust = m.new[0].path.clone();
        std::fs::remove_file(&rust).unwrap();
        std::fs::write(&m.inbox, without_line_of(&m.inbox(), &rust)).unwrap();
        let later = later_run_making(&m, 0);
        let record = super::parts_review::started_earlier(&earlier, &m.library);
        let text = std::fs::read_to_string(&later).unwrap();
        // The last one keeps its signature; the others are as a record without one.
        let text = if i == 4 {
            text
        } else {
            seal::without_signature(&text)
        };
        let damaged = damage(&text);
        assert_ne!(damaged, text, "{what}");
        std::fs::write(&later, &damaged).unwrap();
        assert!(
            load(&later, &m.library).is_some(),
            "{what}: the reader forgives it"
        );
        let plan = prepare(&record, &m.library);
        assert_eq!(
            plan.later_unread,
            std::slice::from_ref(&later),
            "{what}: {plan:?}"
        );
        assert!(plan.notes.is_empty(), "{what}: {plan:?}");
        let report = undo(&earlier, &record, &m.library, &mut TestGate::new());
        assert!(report.refusal.is_none(), "{what}: {report:?}");
        assert!(rust.exists() && m.new[1].path.exists(), "{what}");
    }
}

/// Finding 6: a run of links listed `pasta.md`, a note that was there before; the owner took
/// the line out, and a later run listed it again with the same line. That line is the later
/// run's: undo of the earlier run leaves it.
#[test]
fn undo_leaves_a_line_a_later_run_wrote_again_for_a_note_that_was_there_before() {
    let dir = scratch("review371-before-line");
    let library = dir.join("library");
    let group = library.join("food.md");
    write_file(&group, "# Food\n");
    let pasta = dir.join("pasta.md");
    write_file(&pasta, "# Pasta\n");
    let links = links_of(&library, &[(&pasta, "Pasta", &[])]);
    let before = read(&group);
    let with_line = with_links_added(&before, &links);
    let g = Group {
        name: "Food".to_string(),
        file: group.clone(),
        created: false,
        home: library.clone(),
    };
    std::fs::write(&group, &with_line).unwrap();
    let (earlier, record) = links_record(&library, "First", g.clone(), &links, &before).unwrap();
    // The owner takes the line out; a later run of links puts the same line in again.
    std::fs::write(&group, &before).unwrap();
    std::fs::write(&group, &with_line).unwrap();
    links_record(&library, "Again", g, &links, &before).unwrap();
    let plan = prepare(&record, &library);
    assert!(plan.links.is_empty(), "{plan:?}");
    assert_eq!(plan.later, std::slice::from_ref(&pasta), "{plan:?}");
    let report = undo(&earlier, &record, &library, &mut TestGate::new());
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(read(&group), with_line, "the later run's line stays");
    assert_eq!(read(&pasta), "# Pasta\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Finding 6: a split made `Trip.md` and the folder `Trip`; the owner took all of it away, and
/// a later split made them again, and its note; then the owner took that note and its line
/// away. The group file, down to its heading, and the empty folder are the later run's: undo
/// of the earlier run leaves them.
#[test]
fn undo_leaves_a_group_file_and_a_folder_a_later_run_made_again() {
    let none: &[&str] = &[];
    let dir = scratch("review371-places");
    let library = dir.join("library");
    std::fs::create_dir_all(&library).unwrap();
    let source = source(&dir);
    let req = plan(&library, &source, &[("One", "# One\n", none)]);
    let started = "2026-11-21T14:03:11Z";
    let secs = secs_of(started).unwrap();
    let report = write_at(&req, &mut TestGate::new(), secs, started);
    let earlier = report.record_path.expect("a record");
    let trip = library.join("Trip");
    let group = library.join("Trip.md");
    std::fs::remove_dir_all(&trip).unwrap();
    std::fs::remove_file(&group).unwrap();
    let report = write_at(
        &req,
        &mut TestGate::new(),
        secs + 10,
        "2026-11-21T14:03:21Z",
    );
    assert_eq!(report.state(), Some(State::Done));
    std::fs::remove_file(trip.join("One.md")).unwrap();
    let kept: String = read(&group)
        .lines()
        .filter(|l| !l.contains("One.md"))
        .map(|l| format!("{l}\n"))
        .collect();
    std::fs::write(&group, &kept).unwrap();
    let record = load(&earlier, &library).unwrap();
    let plan = prepare(&record, &library);
    assert!(plan.group_file.is_none(), "{plan:?}");
    assert!(plan.folders.is_empty(), "{plan:?}");
    let done = undo(&earlier, &record, &library, &mut TestGate::new());
    assert!(done.refusal.is_none(), "{done:?}");
    assert_eq!(read(&group), kept, "the later run's group file stays");
    assert!(trip.is_dir(), "the later run's folder stays");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Finding 7: the planned line links the note by a path spelled with `%20`, and the library's
/// writer spells it `<notes/my rust.md>`. The record keeps the line as the file holds it, so
/// undo finds it, takes it out, and the note goes with it.
#[test]
fn a_planned_line_spelled_otherwise_is_recorded_as_the_add_wrote_it() {
    let mut m = Making::new();
    let notes = m.source.path.parent().unwrap().to_path_buf();
    m.new[0].path = notes.join("my rust.md");
    m.new[0].line = "- [Rust](notes/my%20rust.md)".to_string();
    let (path, mut record) = m.start();
    for note in &m.new {
        crate::files::create_new(&note.path, note.text.as_bytes()).unwrap();
        record
            .mark_note_made(&path, &m.library, &note.path)
            .unwrap();
    }
    record
        .link_made_notes(&path, &m.library, &mut TestGate::new())
        .unwrap();
    assert!(
        m.inbox().contains("- [Rust](<notes/my rust.md>)"),
        "{}",
        m.inbox()
    );
    assert_eq!(record.notes[1].line, "- [Rust](<notes/my rust.md>)");
    crate::files::replace(&m.dest.file.path, m.dest.file.after.as_bytes()).unwrap();
    record
        .save_parts_outcome(&path, &m.library, &m.source.after, &[])
        .unwrap();
    crate::files::replace(&m.source.path, m.source.after.as_bytes()).unwrap();
    record.state = State::Done;
    record.close(&path, &m.library).unwrap();
    let report = m.undo(&path);
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(report.removed_links, 2, "{report:?}");
    assert_eq!(report.removed_notes.len(), 2, "{report:?}");
    assert_eq!(m.inbox(), super::parts_new::INBOX);
}

/// Finding 7: `link_made_notes` called a second time after it succeeded adds nothing: the
/// lines the file holds already are the run's from the first call.
#[test]
fn a_second_link_made_notes_adds_no_line_twice() {
    let m = Making::new();
    let (path, mut record) = m.start();
    for note in &m.new {
        crate::files::create_new(&note.path, note.text.as_bytes()).unwrap();
        record
            .mark_note_made(&path, &m.library, &note.path)
            .unwrap();
    }
    let mut gate = TestGate::new();
    let first = record
        .link_made_notes(&path, &m.library, &mut gate)
        .unwrap();
    let once = m.inbox();
    let again = record
        .link_made_notes(&path, &m.library, &mut gate)
        .unwrap();
    assert_eq!(first, again);
    assert_eq!(m.inbox(), once, "no line twice");
    assert_eq!(
        gate.added.len(),
        1,
        "the gate was asked once: {:?}",
        gate.added
    );
    assert_eq!(load(&path, &m.library).unwrap(), record);
}

/// A later run of parts, from another source, that makes `m.new[i]` again with the same text
/// and lists it in the library file `listed_in` with the same line, through
/// `link_made_notes`. Gives its record's path.
pub(super) fn later_run_listing(m: &Making, i: usize, listed_in: &Path) -> PathBuf {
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
        Some(listed_in),
    )
    .unwrap();
    crate::files::create_new(&note.path, note.text.as_bytes()).unwrap();
    record
        .mark_note_made(&path, &m.library, &note.path)
        .unwrap();
    record
        .link_made_notes(&path, &m.library, &mut TestGate::new())
        .unwrap();
    record
        .save_parts_outcome(&path, &m.library, &source.after, &[])
        .unwrap();
    crate::files::replace(&source.path, source.after.as_bytes()).unwrap();
    record.state = State::Done;
    record.close(&path, &m.library).unwrap();
    path
}

/// Finding 7: the owner took the made note `rust.md` away but kept its line in the inbox; a
/// later run made the note again and listed it in another library file, with a line that
/// reads the same. The later run's line is in that file, not in the inbox: undo of the
/// earlier run takes its own line out of the inbox, and leaves the note, the later run's.
#[test]
fn a_later_run_s_line_in_another_library_file_is_not_counted_in_this_one() {
    let m = Making::new();
    let earlier = m.complete();
    let rust = m.new[0].path.clone();
    std::fs::remove_file(&rust).unwrap();
    let other = m.library.join("other.md");
    std::fs::write(&other, "# Other\n\n## Wiki\n").unwrap();
    later_run_listing(&m, 0, &other);
    let count = |text: &str| text.lines().filter(|l| l.contains("/rust.md)")).count();
    assert_eq!(count(&m.inbox()), 1, "{}", m.inbox());
    assert_eq!(count(&text_of(&other)), 1, "{}", text_of(&other));
    let record = super::parts_review::started_earlier(&earlier, &m.library);
    let plan = prepare(&record, &m.library);
    assert_eq!(plan.later, std::slice::from_ref(&rust), "{plan:?}");
    let report = undo(&earlier, &record, &m.library, &mut TestGate::new());
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(count(&m.inbox()), 0, "{}", m.inbox());
    assert_eq!(count(&text_of(&other)), 1, "the later run's line stays");
    assert_eq!(text_of(&rust), m.new[0].text, "the later run's note stays");
}

/// A gate before whose add another editor writes `edit` over the library file's text. With
/// `says`, it hands back what its add read ([`Gate::add_links_read`]).
struct EditBeforeTheAdd {
    inner: TestGate,
    edit: fn(&str) -> String,
    says: bool,
}

impl EditBeforeTheAdd {
    fn edit(&self, file: &Path) {
        let text = std::fs::read_to_string(file).unwrap();
        std::fs::write(file, (self.edit)(&text)).unwrap();
    }
}

impl Gate for EditBeforeTheAdd {
    fn add_links(&mut self, file: &Path, links: &[Link]) -> Result<(), String> {
        self.edit(file);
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
        self.edit(file);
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

    fn remove_links_added(
        &mut self,
        file: &Path,
        links: &[LinkRemoval],
        headings: &[Vec<String>],
        added: &Added,
    ) -> Result<(), String> {
        self.inner.remove_links_added(file, links, headings, added)
    }
}

/// Finding 8: another editor wrote the heading `## Tokyo` into the group's file just before
/// the gate's add, which then put the split's note under it. The gate says what its add read,
/// so the heading is not counted as the run's: undo takes the run's line out and leaves the
/// heading, the other editor's.
#[test]
fn a_heading_written_just_before_the_add_is_not_the_run_s() {
    let dir = scratch("review371-heading");
    let library = dir.join("library");
    std::fs::create_dir_all(&library).unwrap();
    let source = source(&dir);
    let req = plan(&library, &source, &[("One", "# One\n", &["Tokyo"])]);
    let mut gate = EditBeforeTheAdd {
        inner: TestGate::new(),
        edit: |text| format!("{text}\n## Tokyo\n"),
        says: true,
    };
    let started = "2026-11-21T14:03:11Z";
    let report = write_at(&req, &mut gate, secs_of(started).unwrap(), started);
    assert_eq!(report.state(), Some(State::Done));
    let path = report.record_path.expect("a record");
    let record = load(&path, &library).unwrap();
    assert!(record.sections_added.is_empty(), "{record:?}");
    let group = library.join("Trip.md");
    assert_eq!(
        read(&group).matches("## Tokyo").count(),
        1,
        "{}",
        read(&group)
    );
    let done = undo(&path, &record, &library, &mut TestGate::new());
    assert!(done.refusal.is_none(), "{done:?}");
    assert_eq!(done.removed_links, 1, "{done:?}");
    assert!(read(&group).contains("## Tokyo"), "{}", read(&group));
    assert!(!read(&group).contains("One.md"), "{}", read(&group));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Finding 8, for Finish: the split's add was refused, and Finish adds its line; another
/// editor wrote `## Tokyo` just before Finish's add. The heading is not the run's.
#[test]
fn a_heading_written_just_before_finish_s_add_is_not_the_run_s() {
    let dir = scratch("review371-heading-finish");
    let library = dir.join("library");
    std::fs::create_dir_all(&library).unwrap();
    let source = source(&dir);
    let req = plan(&library, &source, &[("One", "# One\n", &["Tokyo"])]);
    let mut refusing = TestGate::new();
    refusing.refusals.push(library.join("Trip.md"));
    let started = "2026-11-21T14:03:11Z";
    let report = write_at(&req, &mut refusing, secs_of(started).unwrap(), started);
    assert_eq!(report.state(), Some(State::LinksPending));
    let path = report.record_path.expect("a record");
    let record = load(&path, &library).unwrap();
    let mut gate = EditBeforeTheAdd {
        inner: TestGate::new(),
        edit: |text| format!("{text}\n## Tokyo\n"),
        says: true,
    };
    let done = finish(&path, &record, &library, &mut gate);
    assert_eq!(done.added, 1, "{done:?}");
    let record = load(&path, &library).unwrap();
    assert!(record.sections_added.is_empty(), "{record:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Finding 8: the inbox had no blank line between its heading and `## Wiki` when the run read
/// it, and another editor put one there just before the gate's add, which puts a note of no
/// section between them. The library's writer gives the same text either way. A gate that
/// does not say what its add read leaves the record no text it could mistake: undo takes the
/// lines out of the file as it is, and the other editor's blank line stays.
#[test]
fn a_blank_line_put_in_beside_the_add_leaves_no_text_to_give_back() {
    let mut m = Making::new();
    m.new[0].sections = Vec::new();
    // Only `rust.md` is listed: an add at the file's end would be ambiguous by its last line
    // end already.
    m.new[1].line = String::new();
    let read = super::parts_new::INBOX.replacen("# Inbox\n\n", "# Inbox\n", 1);
    std::fs::write(&m.inbox, &read).unwrap();
    let (path, mut record) = m.start();
    for note in &m.new {
        crate::files::create_new(&note.path, note.text.as_bytes()).unwrap();
        record
            .mark_note_made(&path, &m.library, &note.path)
            .unwrap();
    }
    let mut gate = EditBeforeTheAdd {
        inner: TestGate::new(),
        edit: |text| text.replacen("# Inbox\n", "# Inbox\n\n", 1),
        says: false,
    };
    // Without the blank line, the add gives what it gives with it.
    let links: Vec<Link> = m.new[..1]
        .iter()
        .map(|n| Link {
            path: n.path.clone(),
            title: link_parts(&n.line).0,
            sections: n.sections.clone(),
            line: n.line.clone(),
        })
        .collect();
    assert_eq!(
        with_links_added(&read, &links),
        with_links_added(super::parts_new::INBOX, &links)
    );
    record
        .link_made_notes(&path, &m.library, &mut gate)
        .unwrap();
    assert!(record.added.is_empty(), "{:?}", record.added);
    crate::files::replace(&m.dest.file.path, m.dest.file.after.as_bytes()).unwrap();
    record
        .save_parts_outcome(&path, &m.library, &m.source.after, &[])
        .unwrap();
    record.state = State::Done;
    record.close(&path, &m.library).unwrap();
    let report = m.undo(&path);
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(report.removed_links, 1, "{report:?}");
    // Not the text the run read: the lines come out of the file as it is, and the other
    // editor's blank line under the heading stays.
    let after = m.inbox();
    assert_ne!(after, read);
    assert!(after.starts_with("# Inbox\n\n"), "{after:?}");
    assert!(
        !after.contains("rust.md") && !after.contains("garden.md"),
        "{after:?}"
    );
}

/// Finding 8: the blank-line texts are made from any text without a fault: empty, without a
/// last line end, with Windows line ends, and an "add" that is not one.
#[test]
fn the_blank_line_variants_take_any_text() {
    for (before, added) in [
        ("", ""),
        ("", "- [A](a.md)\n"),
        ("# H", "# H\n\n- [A](a.md)"),
        (
            "# H\r\n\r\n## S\r\n",
            "# H\r\n\r\n- [A](a.md)\r\n\r\n## S\r\n",
        ),
        ("\n\n\n", "x"),
        ("a\nb\n", ""),
    ] {
        for variant in blank_line_variants(before, added) {
            assert_ne!(variant, before, "{before:?} {added:?}");
        }
    }
    let variants = blank_line_variants("# H\n## S\n", "# H\n\n- [A](a.md)\n\n## S\n");
    assert!(
        variants.contains(&"# H\n\n## S\n".to_string()),
        "{variants:?}"
    );
    let variants = blank_line_variants("# H\r\n\r\n## S\r\n", "# H\r\n\r\n- x\r\n\r\n## S\r\n");
    assert!(
        variants.contains(&"# H\r\n## S\r\n".to_string()),
        "{variants:?}"
    );
}

/// Finding 13: two runs of links in one second wrote records alike to the byte, the second
/// after the owner took the first one's line out, putting it back. Neither record
/// can be told to be the one undone, so the other counts as a later run: undo of the first
/// leaves the line. Once the first is undone (its record no longer alike), undo of the second
/// takes it.
#[test]
fn of_records_alike_to_the_byte_none_is_ordered_by_its_number() {
    let dir = scratch("review371-alike");
    let library = dir.join("library");
    let group = library.join("food.md");
    write_file(&group, "# Food\n");
    let pasta = dir.join("pasta.md");
    write_file(&pasta, "# Pasta\n");
    let links = links_of(&library, &[(&pasta, "Pasta", &[])]);
    let before = read(&group);
    let with_line = with_links_added(&before, &links);
    let g = Group {
        name: "Food".to_string(),
        file: group.clone(),
        created: false,
        home: library.clone(),
    };
    std::fs::write(&group, &with_line).unwrap();
    let (first, record) = links_record(&library, "", g, &links, &before).unwrap();
    std::fs::write(&group, &before).unwrap();
    std::fs::write(&group, &with_line).unwrap();
    // The second run's record, alike to the byte, in the same second: the next name.
    let second = record.create(&library).unwrap();
    let again = load(&second, &library).unwrap();
    assert_eq!(text_of(&first), text_of(&second), "alike to the byte");
    let plan = prepare(&record, &library);
    assert!(plan.links.is_empty(), "{plan:?}");
    let report = undo(&first, &record, &library, &mut TestGate::new());
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(read(&group), with_line, "the line stays");
    let report = undo(&second, &again, &library, &mut TestGate::new());
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(report.removed_links, 1, "{report:?}");
    assert_eq!(read(&group), before);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Finding 13: an entry of the runs folder that cannot be read may be a later record: the
/// folder counts as a record that cannot be read, and everything the run made stays.
#[test]
fn a_runs_folder_entry_that_cannot_be_read_claims_everything() {
    let m = Making::new();
    let earlier = m.complete();
    let record = load(&earlier, &m.library).unwrap();
    let runs = m.library.join(RUNS_DIR);
    let entries: Vec<io::Result<PathBuf>> = vec![
        Ok(earlier.clone()),
        Err(io::Error::other(
            "the folder's next entry could not be read",
        )),
    ];
    let later = claimed_later_from(&record, &m.library, entries);
    assert_eq!(later.unread, std::slice::from_ref(&runs));
    assert!(later.claims(&m.new[0].path));
    let whole = claimed_later_from(&record, &m.library, vec![Ok(earlier.clone())]);
    assert!(whole.is_empty(), "{whole:?}");
}

/// Finding 13 (and 4): the record cannot be written for `link_made_notes`'s first write, the
/// one that stops it claiming the lines before the gate is asked. That is the error, the gate
/// is not asked, no line is added, and the record on disk is the one in memory. Its undo takes
/// out no line (none was added, and the record cannot show one was) and removes the notes,
/// which nothing lists.
#[test]
fn link_made_notes_whose_first_record_write_fails_asks_no_gate() {
    let m = Making::new();
    let (path, mut record) = m.start();
    for note in &m.new {
        crate::files::create_new(&note.path, note.text.as_bytes()).unwrap();
        record
            .mark_note_made(&path, &m.library, &note.path)
            .unwrap();
    }
    let mut gate = TestGate::new();
    let refused = crate::settings::refused::writes_to(&path);
    let linked = record.link_made_notes(&path, &m.library, &mut gate);
    drop(refused);
    assert!(linked.is_err());
    assert!(gate.added.is_empty(), "{:?}", gate.added);
    assert_eq!(m.inbox(), super::parts_new::INBOX);
    assert_eq!(load(&path, &m.library).unwrap(), record);
    let report = m.undo(&path);
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(report.removed_links, 0, "{report:?}");
    assert_eq!(report.removed_notes.len(), 2, "{report:?}");
    assert_eq!(m.inbox(), super::parts_new::INBOX);
}
