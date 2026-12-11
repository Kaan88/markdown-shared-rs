//! The review of toolkit #371: what a record's name proves about its order, what a later
//! record's claims are worth, the receipts and the library listing read once and whole, and the
//! lines a run of parts says it added.

use super::parts_new::Making;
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
    let whole = listed_from(&m.library, entries(false), is_file(|| Ok(true)));
    assert!(whole.complete);
    assert_eq!(whole.entries.len(), 1, "the source's line in the inbox");
    let broken = listed_from(&m.library, entries(true), is_file(|| Ok(true)));
    assert!(!broken.complete, "an entry that could not be read");
    let mut with_hidden = entries(false);
    with_hidden.push(Ok(hidden.clone()));
    let denied = listed_from(
        &m.library,
        with_hidden,
        is_file(|| Err(io::Error::from(io::ErrorKind::PermissionDenied))),
    );
    assert!(!denied.complete, "a .md name whose kind could not be asked");
    let mut with_hidden = entries(false);
    with_hidden.push(Ok(hidden.clone()));
    let gone = listed_from(
        &m.library,
        with_hidden,
        is_file(|| Err(io::Error::from(io::ErrorKind::NotFound))),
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
