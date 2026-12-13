//! The second round of the review of mdedit #63: the race between saving a parts outcome and
//! cutting the source, the picture extensions, the group file undo removes, the way out of an
//! undo intent, approved undo with lines it cannot prove, and the small ones after them.

use super::parts_new::Making;
use super::review_63::{ChangingGate, complete_with_link_receipt};
use super::*;
use crate::moves::copy_in::{self, Wanted};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// A run of parts with its notes made and linked and its destination written: all that is
/// left is the outcome, the source and the close.
fn before_the_source(m: &Making) -> (PathBuf, Record) {
    let (path, mut record) = m.start();
    m.make(&path, &mut record, 0);
    m.make(&path, &mut record, 1);
    crate::files::replace(&m.dest.file.path, m.dest.file.after.as_bytes()).unwrap();
    (path, record)
}

// ---- finding 1 --------------------------------------------------------------------------------

#[test]
fn undo_is_refused_while_the_parts_source_is_being_written_and_changes_nothing() {
    let m = Making::new();
    let (path, mut record) = before_the_source(&m);
    let seen = Rc::new(Cell::new(false));
    let hook = {
        let (path, library, seen) = (path.clone(), m.library.clone(), seen.clone());
        let (source, dest) = (m.source.clone(), m.dest.file.clone());
        let notes: Vec<PathBuf> = m.new.iter().map(|n| n.path.clone()).collect();
        let inbox = m.inbox.clone();
        move || {
            let saved = load(&path, &library).expect("the outcome is saved");
            assert!(!saved.originals[0].written.is_empty());
            let listed = read(&inbox);
            let mut gate = TestGate::new();
            let report = undo(&path, &saved, &library, &mut gate);
            assert!(report.refusal.is_some(), "{report:?}");
            assert!(report.plan.is_none() && gate.removed.is_empty());
            assert_eq!(read(&source.path), source.before);
            assert_eq!(read(&dest.path), dest.after);
            assert_eq!(read(&inbox), listed);
            assert!(notes.iter().all(|note| note.is_file()));
            assert_eq!(load(&path, &library), Some(saved));
            assert!(!path.with_extension("undo-intent").exists());
            seen.set(true);
        }
    };
    BEFORE_PARTS_SOURCE.with(|h| *h.borrow_mut() = Some(Box::new(hook)));
    record
        .write_parts_source(&path, &m.library, &m.source.after, &[])
        .unwrap();
    assert!(seen.get(), "the hook ran inside the call");
    assert_eq!(read(&m.source.path), m.source.after);
    assert_eq!(record.state, State::Done);
    assert_eq!(load(&path, &m.library).as_ref(), Some(&record));
    // Once the call is over the run is undone as any other.
    let done = m.undo(&path);
    assert!(done.refusal.is_none(), "{done:?}");
    assert_eq!(read(&m.source.path), m.source.before);
    assert_eq!(read(&m.dest.file.path), m.dest.file.before);
    assert_eq!(load(&path, &m.library).unwrap().state, State::Undone);
}

#[test]
fn a_parts_source_cut_can_retry_after_another_library_releases_move_admission() {
    let m = Making::new();
    let (path, mut record) = before_the_source(&m);
    let other = m.dir.join("other-library");
    std::fs::create_dir(&other).unwrap();
    let endpoints: Vec<_> = (0..200).map(|i| other.join(format!("{i}.md"))).collect();
    let before = record.clone();
    crate::files::MOVE_ADMISSION_SCOPE
        .with(|slot| *slot.borrow_mut() = Some("parts-cut-busy".into()));
    let moving = crate::files::MoveTargets::acquire(
        endpoints.iter().map(PathBuf::as_path),
        &Default::default(),
        0,
    )
    .unwrap();
    let error = record
        .write_parts_source(&path, &m.library, &m.source.after, &[])
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
    assert_eq!(record, before);
    assert_eq!(load(&path, &m.library).as_ref(), Some(&before));
    assert_eq!(read(&m.source.path), m.source.before);
    assert_eq!(read(&m.dest.file.path), m.dest.file.after);
    drop(moving);
    record
        .write_parts_source(&path, &m.library, &m.source.after, &[])
        .unwrap();
    crate::files::MOVE_ADMISSION_SCOPE.with(|slot| *slot.borrow_mut() = None);
    assert_eq!(read(&m.source.path), m.source.after);
    assert_eq!(load(&path, &m.library).unwrap().state, State::Done);
}

#[test]
fn the_parts_source_is_not_cut_when_it_changed_and_the_call_can_be_made_again() {
    let m = Making::new();
    let (path, mut record) = before_the_source(&m);
    let before = record.clone();
    write_file(&m.source.path, "The owner's own text.\n");
    let refused = record
        .write_parts_source(&path, &m.library, &m.source.after, &[])
        .unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
    assert_eq!(read(&m.source.path), "The owner's own text.\n");
    assert_eq!(record, before);
    assert_eq!(load(&path, &m.library), Some(before));
    write_file(&m.source.path, &m.source.before);
    record
        .write_parts_source(&path, &m.library, &m.source.after, &[])
        .unwrap();
    assert_eq!(read(&m.source.path), m.source.after);
}

#[test]
fn a_source_cut_while_undo_puts_the_notes_back_leaves_the_run_to_be_undone_again() {
    let m = Making::new();
    let (path, mut record) = before_the_source(&m);
    record
        .save_parts_outcome(&path, &m.library, &m.source.after, &[])
        .unwrap();
    // The application, which does not hold the lock, writes the cut source just as undo is
    // about to put the destination back: after undo's plan and its own look at the source.
    let (source, after, dest) = (
        m.source.path.clone(),
        m.source.after.clone(),
        m.dest.file.path.clone(),
    );
    let mut armed = true;
    let cut = move |read: &Path| {
        if armed && same_path(read, &dest) {
            armed = false;
            std::fs::write(&source, &after).unwrap();
        }
    };
    seal::AFTER_PLAN.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            BEFORE_DIGEST.with(|h| *h.borrow_mut() = Some(Box::new(cut)));
        }));
    });
    let first = m.undo(&path);
    BEFORE_DIGEST.with(|h| *h.borrow_mut() = None);
    assert!(
        first
            .failures
            .iter()
            .any(|f| same_path(&f.path, &m.source.path)),
        "{first:?}"
    );
    assert_eq!(read(&m.source.path), m.source.after);
    assert_eq!(read(&m.dest.file.path), m.dest.file.after);
    assert!(m.new.iter().all(|note| note.path.is_file()));
    assert_eq!(
        load(&path, &m.library).unwrap().state,
        State::UndoPending,
        "{first:?}"
    );

    let second = m.undo(&path);
    assert!(second.refusal.is_none(), "{second:?}");
    assert!(second.failures.is_empty(), "{second:?}");
    assert_eq!(
        second.restored,
        vec![m.source.path.clone(), m.dest.file.path.clone()]
    );
    assert_eq!(read(&m.source.path), m.source.before);
    assert_eq!(read(&m.dest.file.path), m.dest.file.before);
    assert_eq!(second.removed_notes.len(), 2, "{second:?}");
    assert_eq!(load(&path, &m.library).unwrap().state, State::Undone);
}

#[test]
fn a_dead_run_with_its_outcome_saved_and_its_source_untouched_still_undoes() {
    let m = Making::new();
    let (path, mut record) = before_the_source(&m);
    record
        .save_parts_outcome(&path, &m.library, &m.source.after, &[])
        .unwrap();
    let done = m.undo(&path);
    assert!(
        done.refusal.is_none() && done.failures.is_empty(),
        "{done:?}"
    );
    assert_eq!(read(&m.source.path), m.source.before);
    assert_eq!(read(&m.dest.file.path), m.dest.file.before);
    assert_eq!(done.removed_notes.len(), 2, "{done:?}");
    assert_eq!(load(&path, &m.library).unwrap().state, State::Undone);
}

/// The re-review of 6d20791d, item 4: a source that changes between the outcome and the cut
/// puts the record back as it was before the outcome.
#[test]
fn a_source_changed_after_the_outcome_is_saved_leaves_a_record_the_call_can_be_made_on_again() {
    let m = Making::new();
    let (path, mut record) = before_the_source(&m);
    let before = record.clone();
    let source = m.source.path.clone();
    BEFORE_PARTS_SOURCE.with(|h| {
        *h.borrow_mut() = Some(Box::new(move || write_file(&source, "The owner's text.\n")));
    });
    let refused = record
        .write_parts_source(&path, &m.library, &m.source.after, &[])
        .unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
    assert_eq!(read(&m.source.path), "The owner's text.\n");
    assert_eq!(record, before);
    assert_eq!(load(&path, &m.library), Some(before));
    write_file(&m.source.path, &m.source.before);
    record
        .write_parts_source(&path, &m.library, &m.source.after, &[])
        .unwrap();
    assert_eq!(read(&m.source.path), m.source.after);
    assert_eq!(load(&path, &m.library).unwrap().state, State::Done);
}

// ---- finding 2 --------------------------------------------------------------------------------

#[test]
fn a_run_of_copies_that_took_an_ico_along_plans_its_undo_and_takes_it_away() {
    let dir = crate::paths::canonical_or_absolute(&scratch("copies-ico"));
    let library = dir.join("library");
    let group = library.join("trips.md");
    let home = library.join("Trips");
    write_file(&group, "# Trips\n");
    let md = dir.join("desk").join("trip.md");
    write_file(&md, "# Trip\n\n![Icon](img/app.ico)\n");
    write_file(&dir.join("desk").join("img").join("app.ico"), "ICO bytes");
    let wanted = [Wanted {
        from: md,
        dir: home.clone(),
    }];
    let plan = copy_in::plan(&wanted, std::slice::from_ref(&library));
    let written = copy_in::write(&plan, &library, &home).expect("written");
    let icon = home.join("img").join("app.ico");
    assert!(icon.is_file(), "the writer takes the .ico along");
    let links: Vec<Link> = plan
        .iter()
        .map(|p| Link {
            path: p.target().to_path_buf(),
            title: "trip".into(),
            sections: Vec::new(),
            line: library::link_line("trip", p.target()),
        })
        .collect();
    let before = read(&group);
    write_file(&group, &with_links_added(&before, &links));
    let g = Group {
        name: "Trips".to_string(),
        file: group.clone(),
        created: false,
        home: home.clone(),
    };
    let (path, record) = copies_record(&library, "", g, &links, &before, &written).expect("made");
    assert!(record.pictures.iter().any(|p| same_path(&p.path, &icon)));
    let loaded = load(&path, &library).expect("it reads back");
    let plan = prepare(&loaded, &library);
    assert!(plan.refusal.is_none(), "{:?}", plan.refusal);
    assert!(
        plan.pictures.iter().any(|p| same_path(p, &icon)),
        "{plan:?}"
    );
    let done = undo(&path, &loaded, &library, &mut TestGate::new());
    assert!(done.refusal.is_none(), "{done:?}");
    assert!(!icon.exists() && !home.join("trip.md").exists());
    assert_eq!(read(&group), before);
    let _ = std::fs::remove_dir_all(dir);
}

// ---- finding 3 --------------------------------------------------------------------------------

/// A split of one note whose run made the group's file `Trip.md`.
fn split(tag: &str) -> (PathBuf, PathBuf, PathBuf, Record) {
    let dir = scratch(tag);
    let library = dir.join("library");
    std::fs::create_dir_all(&library).unwrap();
    let req = plan(&library, &source(&dir), &[("One", "# One\n", &[])]);
    let report = write_at(&req, &mut TestGate::new(), 10, "2026-11-21T14:03:11Z");
    let path = report.record_path.expect("a record");
    let record = load(&path, &library).expect("the record");
    assert!(record.group.created);
    (dir, library, path, record)
}

fn group_kept_after(tag: &str, edit: impl Fn(&str) -> String, holds: &str) {
    let (dir, library, path, record) = split(tag);
    let group = library.join("Trip.md");
    write_file(&group, &edit(&read(&group)));
    let done = undo(&path, &record, &library, &mut TestGate::new());
    assert!(done.refusal.is_none(), "{done:?}");
    assert!(done.group_kept && !done.group_removed, "{done:?}");
    let left = read(&group);
    assert!(left.contains(holds) && !left.contains("[One]"), "{left}");
    // The run's own note still goes.
    assert_eq!(done.removed_notes.len(), 1, "{done:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn undo_keeps_a_group_file_whose_heading_the_owner_changed() {
    group_kept_after(
        "group-heading",
        |text| text.replacen("# Trip", "# Journey", 1),
        "# Journey",
    );
}

#[test]
fn undo_keeps_a_group_file_whose_home_the_owner_changed() {
    let other_home = |text: &str| {
        let lines: Vec<&str> = text
            .lines()
            .map(|line| match line.starts_with("home:") {
                true => "home: Elsewhere",
                false => line,
            })
            .collect();
        format!("{}\n", lines.join("\n"))
    };
    group_kept_after("group-home", other_home, "home: Elsewhere");
}

#[test]
fn undo_still_removes_the_group_file_it_made_and_nobody_changed() {
    let (dir, library, path, record) = split("group-as-made");
    let done = undo(&path, &record, &library, &mut TestGate::new());
    assert!(done.group_removed && !done.group_kept, "{done:?}");
    assert!(!library.join("Trip.md").exists());
    let _ = std::fs::remove_dir_all(dir);
}

/// An editor's save between undo's look at the group's file and its removal. The file is
/// read and removed through one handle: on Windows the save is refused while it is held and
/// the saving program must retry, on Unix the save lands and the file is kept.
#[test]
fn a_save_into_the_group_file_as_undo_checks_it_is_never_removed() {
    let (dir, library, path, record) = split("group-save");
    let group = library.join("Trip.md");
    let saving = library.join("Trip.saving");
    let save = {
        let (group, saving) = (group.clone(), saving.clone());
        move || {
            std::fs::write(&saving, "# Trip\nhome: Trip\n\nMine to keep.\n").unwrap();
            let renamed = std::fs::rename(&saving, &group);
            #[cfg(windows)]
            assert!(renamed.is_err(), "the file is held: {renamed:?}");
            #[cfg(not(windows))]
            renamed.expect("renamed over");
        }
    };
    // The bin takes the note by path, so the one checked removal is the group file's.
    let mut bin = TestBin::new(&dir);
    confined::BEFORE_REMOVING.with(|hook| *hook.borrow_mut() = Some(Box::new(save)));
    let done = undo_with(&path, &record, &library, &mut TestGate::new(), &mut bin);
    let taken = confined::BEFORE_REMOVING.with(|hook| hook.borrow_mut().take().is_none());
    assert!(taken, "the file was checked and removed through one handle");
    let kept = if group.exists() { &group } else { &saving };
    assert!(read(kept).contains("Mine to keep."), "{done:?}");
    #[cfg(not(windows))]
    assert!(done.group_kept && !done.group_removed, "{done:?}");
    let _ = std::fs::remove_dir_all(dir);
}

// ---- finding 4 --------------------------------------------------------------------------------

#[test]
fn clearing_the_undo_intent_lets_a_stopped_undo_go_on_with_only_what_it_claims() {
    let m = Making::new();
    let path = m.complete();
    let record = load(&path, &m.library).unwrap();
    let marker = path.with_extension("undo-intent");
    // The record cannot be written once the lines are out: the checkpoint fails.
    let refused = Rc::new(RefCell::new(None));
    let mut gate = ChangingGate {
        inner: TestGate::new(),
        before: None,
        after: Some(Box::new({
            let (refused, path) = (refused.clone(), path.clone());
            move || *refused.borrow_mut() = Some(crate::settings::refused::writes_to(&path))
        })),
    };
    let stopped = undo(&path, &record, &m.library, &mut gate);
    refused.borrow_mut().take();
    assert!(stopped.mark_error.is_some(), "{stopped:?}");
    assert_eq!(
        stopped.recovery,
        Some(UndoRecovery {
            marker: marker.clone()
        })
    );
    let again = m.undo(&path);
    assert!(again.refusal.is_some(), "{again:?}");
    assert!(again.recovery.is_some(), "{again:?}");
    assert!(m.new.iter().all(|note| note.path.is_file()));

    // Not while a writer holds the run.
    let held = RunLock::acquire(&path).unwrap();
    assert!(clear_undo_intent(&path).is_err());
    assert!(marker.is_file());
    drop(held);
    clear_undo_intent(&path).unwrap();
    assert!(!marker.exists());
    clear_undo_intent(&path).expect("nothing to clear is not an error");

    // The owner's own note and line, which no record claims, stay through the rest.
    let mine = m.source.path.with_file_name("mine.md");
    write_file(&mine, "# Mine\n");
    let listed = format!("{}- [Mine](notes/mine.md)\n", m.inbox());
    write_file(&m.inbox, &listed);
    let resumed = m.undo(&path);
    assert!(resumed.refusal.is_none(), "{resumed:?}");
    assert!(resumed.recovery.is_none(), "{resumed:?}");
    assert_eq!(resumed.removed_links, 0, "{resumed:?}");
    let made: Vec<PathBuf> = m.new.iter().map(|n| n.path.clone()).collect();
    assert_eq!(resumed.removed_notes, made, "{resumed:?}");
    assert!(mine.is_file());
    assert_eq!(m.inbox(), listed);
    assert_eq!(read(&m.source.path), m.source.before);
    assert_eq!(load(&path, &m.library).unwrap().state, State::Undone);
}

// ---- finding 5 --------------------------------------------------------------------------------

/// Approved undo of a run whose lines cannot be proven: they stay with their notes, the rest
/// is done, and the run can be undone again once the lines are gone.
fn check_unproven_lines_kept(receipt: bool) {
    let m = Making::new();
    let path = if receipt {
        complete_with_link_receipt(&m, false, false)
    } else {
        m.complete()
    };
    let record = load(&path, &m.library).unwrap();
    assert_eq!(record.added.len(), usize::from(receipt));
    if receipt {
        write_file(&m.inbox, &format!("{}\nAn owner's edit.\n", m.inbox()));
    }
    let listed = m.inbox();
    let approved = prepare(&record, &m.library);
    assert_eq!(approved.links[0].1.len(), 2, "{approved:?}");
    let mut gate = TestGate::new();
    let mut bin = TestBin::new(&m.dir);
    let report = undo_with_approved(&path, &record, &m.library, &mut gate, &mut bin, &approved);
    assert!(report.refusal.is_none(), "{report:?}");
    assert!(gate.removed.is_empty() && bin.calls.is_empty());
    let made: Vec<PathBuf> = m.new.iter().map(|n| n.path.clone()).collect();
    assert_eq!(report.links_kept, made, "{report:?}");
    assert_eq!(report.held_back, made, "{report:?}");
    assert!(made.iter().all(|note| note.is_file()));
    assert_eq!(m.inbox(), listed);
    // The rest is done.
    assert_eq!(read(&m.source.path), m.source.before);
    assert_eq!(read(&m.dest.file.path), m.dest.file.before);
    // And the way out is named, with the run left to be undone again.
    assert_eq!(report.failures.len(), 1, "{report:?}");
    assert!(same_path(&report.failures[0].path, &m.inbox));
    assert!(report.failures[0].why.contains("undo again"));
    let pending = load(&path, &m.library).unwrap();
    assert_eq!(pending.state, State::UndoPending);

    // The owner takes the two lines out; the next approved undo removes the notes.
    let without: Vec<&str> = listed
        .lines()
        .filter(|line| !m.new.iter().any(|n| n.line == *line))
        .collect();
    write_file(&m.inbox, &format!("{}\n", without.join("\n")));
    let approved = prepare(&pending, &m.library);
    let done = undo_with_approved(&path, &pending, &m.library, &mut gate, &mut bin, &approved);
    assert_eq!(done.removed_notes, made, "{done:?}");
    assert_eq!(load(&path, &m.library).unwrap().state, State::Undone);
}

#[test]
fn approved_undo_keeps_the_lines_of_a_group_changed_since_and_does_the_rest() {
    check_unproven_lines_kept(true);
}

#[test]
fn approved_undo_keeps_the_lines_it_has_no_receipt_for_and_does_the_rest() {
    check_unproven_lines_kept(false);
}

/// The re-review of 6d20791d, item 3: an approved undo refused before its first step says
/// nothing was undone, so it does not carry the "rest was undone" failure.
#[test]
fn an_approved_undo_refused_before_it_begins_reports_no_partial_failure() {
    let m = Making::new();
    let path = m.complete();
    let mut record = load(&path, &m.library).unwrap();
    let space = (RECORD_MAX - seal::SIGNATURE) as usize - record.to_json(&m.library).len();
    record.instruction.push_str(&"X".repeat(space));
    record.close(&path, &m.library).unwrap();
    let approved = prepare(&record, &m.library);
    assert_eq!(approved.links[0].1.len(), 2, "{:?}", approved.refusal);
    let report = undo_with_approved(
        &path,
        &record,
        &m.library,
        &mut TestGate::new(),
        &mut Delete,
        &approved,
    );
    assert!(report.refusal.is_some());
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    assert_eq!(read(&m.source.path), m.source.after);
    assert_eq!(load(&path, &m.library), Some(record));
}

// ---- findings 7 and 8 -------------------------------------------------------------------------

#[test]
fn a_record_that_is_made_has_room_for_every_checkpoint_of_its_undo() {
    let r = super::copies::run("copies-headroom");
    let mut record = r.record.clone();
    let growth = undo_growth(&record);
    assert!(growth > 0);
    let mut longest = record.clone();
    longest.state = State::longest();
    let room = RECORD_MAX - seal::SIGNATURE - growth - longest.to_json(&r.library).len() as u64;
    record.instruction.push_str(&"X".repeat(room as usize));
    assert!(reads_back(&mut record.clone(), &r.library));
    let mut over = record.clone();
    over.instruction.push('X');
    assert!(
        !reads_back(&mut over, &r.library),
        "one more byte is refused"
    );
    // The largest record that can be made is undone to the end.
    record.close(&r.record_path, &r.library).unwrap();
    let done = undo(&r.record_path, &record, &r.library, &mut TestGate::new());
    assert!(done.refusal.is_none() && done.mark_error.is_none());
    assert!(!r.copy.exists());
    assert_eq!(
        load(&r.record_path, &r.library).unwrap().state,
        State::Undone
    );
}

#[test]
fn a_system_with_no_file_locks_is_its_own_refusal() {
    let none = std::fs::TryLockError::Error(io::ErrorKind::Unsupported.into());
    let refused = lock_error(none);
    assert_eq!(refused.kind(), io::ErrorKind::Unsupported);
    assert_eq!(refused.to_string(), LOCK_UNSUPPORTED);
    // Another holder, and any other failure, stay what the system said.
    let busy = lock_error(std::fs::TryLockError::WouldBlock);
    assert_eq!(busy.kind(), io::ErrorKind::WouldBlock);
    let denied = lock_error(std::fs::TryLockError::Error(
        io::ErrorKind::PermissionDenied.into(),
    ));
    assert_eq!(denied.kind(), io::ErrorKind::PermissionDenied);
}

#[test]
fn pruning_a_record_removes_its_lock_file_and_no_other() {
    let m = Making::new();
    let (path, mut record) = m.start();
    let locks = m.library.join(".run-locks");
    let lock = locks.join(path.file_name().unwrap()).with_extension("lock");
    assert!(lock.is_file());
    let now = record.started_secs + (KEEP_DAYS + 1) * 86_400;
    for n in 0..KEEP_RUNS {
        record.started_secs = now - n as u64;
        record.started = utc(record.started_secs);
        record.create(&m.library).unwrap();
    }
    prune(&m.library, now);
    assert!(!path.exists() && !lock.exists());
    assert_eq!(std::fs::read_dir(&locks).unwrap().count(), KEEP_RUNS);
}

#[test]
fn close_if_current_preserves_a_newer_original_saved_before_the_lock() {
    let m = Making::new();
    let (path, expected) = start_rewrite(&m.library, "Rewrite", None, &m.source.path).unwrap();
    let mut newer = expected.clone();
    let mut closed = expected.clone();
    closed.state = State::Done;
    let (other_path, library, file) = (path.clone(), m.library.clone(), m.source.clone());
    BEFORE_RUN_LOCK.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            rewrite_into(&other_path, &mut newer, &library, &file).unwrap();
        }));
    });
    assert_eq!(
        closed
            .close_if_current(&path, &m.library, &expected)
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidData
    );
    let saved = load(&path, &m.library).unwrap();
    assert_eq!(saved.originals[0].text, m.source.before);
    assert!(expected.remove_if_current(&path, &m.library).is_err());
    let mut closed = saved.clone();
    closed.state = State::Done;
    closed.close_if_current(&path, &m.library, &saved).unwrap();
    assert_eq!(load(&path, &m.library), Some(closed.clone()));
    let (other, library, mut changed) = (path.clone(), m.library.clone(), closed.clone());
    changed
        .instruction
        .push_str(" changed before cleanup locked");
    BEFORE_RUN_LOCK.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || changed.close(&other, &library).unwrap()));
    });
    assert!(closed.remove_if_current(&path, &m.library).is_err());
    load(&path, &m.library)
        .unwrap()
        .remove_if_current(&path, &m.library)
        .unwrap();
    assert!(!path.exists());
}

#[test]
fn prune_keeps_a_same_second_record_that_changed_after_listing() {
    let m = Making::new();
    let (path, mut old) = m.start();
    let now = old.started_secs + (KEEP_DAYS + 1) * 86_400;
    old.note_done(&path, "keep the step log");
    let mut recent = old.clone();
    for n in 0..KEEP_RUNS {
        recent.started_secs = now - n as u64;
        recent.started = utc(recent.started_secs);
        recent.create(&m.library).unwrap();
    }
    old.instruction.push_str(" after listing");
    let (other_path, library, current) = (path.clone(), m.library.clone(), old.clone());
    BEFORE_RUN_LOCK.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            current.close(&other_path, &library).unwrap()
        }));
    });
    prune(&m.library, now);
    assert_eq!(load(&path, &m.library), Some(old));
    assert!(path.with_extension("done").exists());
}

#[test]
fn recovery_approval_cannot_clear_a_new_marker_or_a_changed_record() {
    let m = Making::new();
    let path = m.complete();
    let record = load(&path, &m.library).unwrap();
    let marker = path.with_extension("undo-intent");
    // Leave the first intent after undo has changed a file but cannot checkpoint it.
    let refused = crate::settings::refused::writes_to(&path);
    assert!(m.undo(&path).recovery.is_some());
    drop(refused);
    let approved = read_undo_intent(&path).unwrap();
    clear_undo_intent_if_current(&path, &approved).unwrap();
    // The second attempt restores another file and again leaves a marker.
    let refused = crate::settings::refused::writes_to(&path);
    let refusal = m.undo(&path);
    drop(refused);
    assert!(refusal.recovery.is_some(), "{refusal:?}");
    assert_eq!(load(&path, &m.library), Some(record));
    let second = read_undo_intent(&path).unwrap();
    assert_ne!(approved.marker, second.marker);
    assert!(clear_undo_intent_if_current(&path, &approved).is_err());
    assert!(marker.exists());
    let mut newer = load(&path, &m.library).unwrap();
    newer.instruction.push_str(" changed");
    let (other_path, library) = (path.clone(), m.library.clone());
    let bytes = second.marker.clone();
    BEFORE_RUN_LOCK.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            clear_undo_intent(&other_path).unwrap();
            newer.close(&other_path, &library).unwrap();
            std::fs::write(other_path.with_extension("undo-intent"), bytes).unwrap();
        }));
    });
    assert!(clear_undo_intent_if_current(&path, &second).is_err());
    assert!(marker.exists());
}

#[test]
fn rewrite_preserves_a_save_that_lands_after_staging() {
    let m = Making::new();
    let (path, mut record) = start_rewrite(&m.library, "Rewrite", None, &m.source.path).unwrap();
    let expected = record.clone();
    let on_disk = load(&path, &m.library).unwrap();
    let file = m.source.path.clone();
    crate::files::BEFORE_CHECKED_PUBLISH.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |_| {
            assert!(file.with_file_name("wiki-dump.md.part").is_file());
            write_file(&file, "A later save");
        }));
    });
    assert!(rewrite_into(&path, &mut record, &m.library, &m.source).is_err());
    assert_eq!(read(&m.source.path), "A later save");
    assert_eq!(load(&path, &m.library), Some(on_disk));
    assert_eq!(record, expected);
}

#[test]
fn releasing_a_run_lock_unlocks_an_open_description_still_held_by_a_child() {
    let m = Making::new();
    let (path, _) = m.start();
    let lock = RunLock::acquire(&path).unwrap();
    let inherited = lock._file.try_clone().unwrap();
    let other = path.clone();
    AFTER_RUN_UNLOCK.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            let _reopened = RunLock::acquire(&other).expect("unlocked before closing the handle");
        }));
    });
    drop(lock);
    let reopened = RunLock::acquire(&path).unwrap();
    assert!(inherited.metadata().unwrap().is_file());
    drop(reopened);
}

#[test]
fn undo_can_recover_the_cut_again_if_the_source_reverts_after_its_restore() {
    let m = Making::new();
    let path = m.complete();
    let source = m.source.clone();
    let dest = m.dest.file.path.clone();
    let mut armed = true;
    seal::AFTER_PLAN.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            BEFORE_DIGEST.with(|h| {
                *h.borrow_mut() = Some(Box::new(move |checked: &Path| {
                    if armed && same_path(checked, &dest) {
                        armed = false;
                        assert_eq!(read(&source.path), source.before);
                        write_file(&source.path, &source.after);
                    }
                }))
            });
        }));
    });
    let first = m.undo(&path);
    BEFORE_DIGEST.with(|h| *h.borrow_mut() = None);
    assert!(
        first
            .failures
            .iter()
            .any(|f| same_path(&f.path, &m.source.path)),
        "{first:?}"
    );
    assert_eq!(read(&m.source.path), m.source.after);
    let retry = m.undo(&path);
    assert!(retry.marked && retry.failures.is_empty(), "{retry:?}");
    assert_eq!(read(&m.source.path), m.source.before);
}

#[test]
fn the_last_parts_digest_check_is_after_the_replacement_is_staged() {
    let m = Making::new();
    let (path, mut record) = before_the_source(&m);
    let original = record.clone();
    let file = m.source.path.clone();
    BEFORE_PARTS_SOURCE.with(|h| {
        *h.borrow_mut() = Some(Box::new(move || {
            BEFORE_DIGEST.with(|h| {
                *h.borrow_mut() = Some(Box::new(move |checked| {
                    if same_file(checked, &file) {
                        assert!(
                            file.with_file_name("wiki-dump.md.part").is_file(),
                            "the digest check ran before the temporary file was written"
                        );
                        write_file(&file, "A later save");
                    }
                }))
            });
        }));
    });
    let error = record
        .write_parts_source(&path, &m.library, &m.source.after, &[])
        .unwrap_err();
    BEFORE_DIGEST.with(|h| *h.borrow_mut() = None);
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert_eq!(read(&m.source.path), "A later save");
    assert_eq!(load(&path, &m.library), Some(original));
}

#[test]
fn separate_rewrite_runs_cannot_publish_the_same_reviewed_note() {
    let m = Making::new();
    let (path, mut first) = start_rewrite(&m.library, "First", None, &m.source.path).unwrap();
    let (other, mut second) = start_rewrite(&m.library, "Second", None, &m.source.path).unwrap();
    let file = m.source.clone();
    let library = m.library.clone();
    crate::files::BEFORE_CHECKED_PUBLISH.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |_| {
            let why = rewrite_into(&other, &mut second, &library, &file).unwrap_err();
            let busy = io::Error::from(io::ErrorKind::WouldBlock);
            assert_eq!(
                why,
                format!("The record could not be written, so nothing was: {busy}")
            );
            assert!(load(&other, &library).unwrap().originals.is_empty());
        }));
    });
    rewrite_into(&path, &mut first, &m.library, &m.source).unwrap();
    assert_eq!(read(&m.source.path), m.source.after);
}

#[test]
fn an_external_target_is_shared_across_libraries_and_standalone_writers() {
    let m = Making::new();
    let different = Making::new();
    let (path, mut first) = start_rewrite(&m.library, "First", None, &m.source.path).unwrap();
    let (other, mut second) =
        start_rewrite(&different.library, "Second", None, &m.source.path).unwrap();
    let file = m.source.clone();
    let second_library = different.library.clone();
    crate::files::BEFORE_CHECKED_PUBLISH.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |_| {
            assert_eq!(
                crate::files::replace_coordinated(&file.path, b"independent")
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::WouldBlock
            );
            assert!(rewrite_into(&other, &mut second, &second_library, &file).is_err());
            assert!(load(&other, &second_library).unwrap().originals.is_empty());
        }));
    });
    rewrite_into(&path, &mut first, &m.library, &m.source).unwrap();
    assert_eq!(read(&m.source.path), m.source.after);
}

#[test]
fn parts_source_is_still_coordinated_after_the_last_disposal() {
    for outside_toolkit in [false, true] {
        let m = Making::new();
        let path = m.complete();
        let original = load(&path, &m.library).unwrap();
        let source = m.source.clone();
        AFTER_PARTS_DISPOSAL.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move || {
                if outside_toolkit {
                    write_file(&source.path, &source.after);
                } else {
                    assert_eq!(
                        crate::files::replace_coordinated(&source.path, source.after.as_bytes())
                            .unwrap_err()
                            .kind(),
                        io::ErrorKind::WouldBlock
                    );
                }
            }))
        });
        let report = m.undo(&path);
        assert_eq!(report.removed_notes.len(), m.new.len(), "{report:?}");
        let latest = load(&path, &m.library).unwrap();
        if outside_toolkit {
            assert_eq!(latest.state, State::UndoPending);
            assert_eq!(latest.originals[0].written, original.originals[0].written);
        } else {
            assert_eq!(latest.state, State::Undone);
        }
    }
}

#[test]
fn an_exact_close_that_would_exceed_the_record_limit_keeps_the_previous_checkpoint() {
    let m = Making::new();
    let (path, expected) = start_rewrite(&m.library, "Rewrite", None, &m.source.path).unwrap();
    let before = read(&path);
    let mut next = expected.clone();
    next.instruction = "x".repeat(RECORD_MAX as usize);
    let error = next
        .close_if_current(&path, &m.library, &expected)
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
    assert_eq!(read(&path), before);
}

#[test]
fn the_listing_budget_is_shared_by_all_groups_in_a_destructive_scan() {
    let dir = scratch("cumulative-listing");
    let one = dir.join("One.md");
    let two = dir.join("Two.md");
    let base_cost = std::mem::size_of::<Listing>()
        + one.as_os_str().len()
        + dir.join("note.md").as_os_str().len()
        + "- [Note](note.md)".len();
    for group in [&one, &two] {
        write_file(group, "# Group\n\n- [Note](note.md)\n");
    }
    let listed = listed_with_budget(&dir, [Ok(one), Ok(two)], |_| Ok(true), base_cost, false);
    assert!(!listed.complete);
    assert_eq!(listed.entries.len(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_save_during_staging_survives_signed_and_confined_restores() {
    for unsigned in [false, true] {
        let m = Making::new();
        let (path, mut record) =
            start_rewrite(&m.library, "Rewrite", None, &m.source.path).unwrap();
        rewrite_into(&path, &mut record, &m.library, &m.source).unwrap();
        if unsigned {
            write_file(&path, &seal::without_signature(&read(&path)));
        }
        let record = load(&path, &m.library).unwrap();
        let file = m.source.path.clone();
        crate::files::BEFORE_CHECKED_PUBLISH.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move |_| write_file(&file, "Saved during restore")));
        });
        let report = undo(&path, &record, &m.library, &mut TestGate::new());
        assert!(
            report.restored.is_empty() && !report.failures.is_empty(),
            "{report:?}"
        );
        assert_eq!(read(&m.source.path), "Saved during restore");
        let pending = load(&path, &m.library).unwrap();
        assert_eq!(pending.state, State::UndoPending);
        assert!(!pending.originals[0].written.is_empty());
    }
}

#[test]
fn a_destination_or_made_note_changed_during_staging_refuses_the_cut_and_can_retry() {
    for change_made in [false, true] {
        let m = Making::new();
        let (path, mut record) = before_the_source(&m);
        let expected = record.clone();
        let changed = if change_made {
            &m.new[0].path
        } else {
            &m.dest.file.path
        };
        let saved = read(changed);
        let other = changed.clone();
        crate::files::BEFORE_CHECKED_PUBLISH.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move |_| {
                write_file(&other, "Saved during the cut")
            }));
        });
        let error = record
            .write_parts_source(&path, &m.library, &m.source.after, &[])
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(load(&path, &m.library), Some(expected));
        assert_eq!(read(&m.source.path), m.source.before);
        write_file(changed, &saved);
        record
            .write_parts_source(&path, &m.library, &m.source.after, &[])
            .unwrap();
    }
}

#[test]
fn parts_undo_checks_the_source_during_made_note_cleanup_and_retires_the_cut_only_on_success() {
    let m = Making::new();
    let path = m.complete();
    let record = load(&path, &m.library).unwrap();
    let source = m.source.clone();
    let mut bin = HookBin(Some(Box::new(move |_| {
        write_file(&source.path, &source.after)
    })));
    let stopped = undo_with(&path, &record, &m.library, &mut TestGate::new(), &mut bin);
    assert_eq!(stopped.removed_notes.len(), 1, "{stopped:?}");
    assert_eq!(read(&m.source.path), m.source.after);
    let retry = load(&path, &m.library).unwrap();
    assert_eq!(retry.state, State::UndoPending);
    assert_eq!(retry.originals[0].written, record.originals[0].written);
    let done = m.undo(&path);
    assert_eq!(done.removed_notes.len(), 1, "{done:?}");
    assert_eq!(read(&m.source.path), m.source.before);
    assert_eq!(load(&path, &m.library).unwrap().state, State::Undone);
}

type BinHook = Box<dyn FnOnce(&Path)>;
struct HookBin(Option<BinHook>);

impl Bin for HookBin {
    fn recycle(&mut self, path: &Path) -> Result<(), String> {
        if let Some(hook) = self.0.take() {
            hook(path);
        }
        std::fs::remove_file(path).map_err(|e| e.to_string())
    }
}

#[test]
fn a_library_writer_cannot_insert_a_link_between_the_last_scan_and_disposal() {
    let m = Making::new();
    let path = m.complete();
    let record = load(&path, &m.library).unwrap();
    let lib = m.library.clone();
    let second = lib.join("Second.md");
    let mut bin = HookBin(Some(Box::new(move |note| {
        let error = library::put::put_note_coordinated(&second, &[], note, &lib).unwrap_err();
        assert!(matches!(error, library::put::CoordinatedPutError::Lock(e)
            if e.kind() == io::ErrorKind::WouldBlock));
    })));
    let report = undo_with(&path, &record, &m.library, &mut TestGate::new(), &mut bin);
    assert!(bin.0.is_none());
    assert_eq!(report.removed_notes.len(), 2, "{report:?}");
}

#[test]
fn undo_keeps_its_note_claim_when_the_library_guard_is_busy() {
    let (dir, library, path, record) = split("blocked-disposal");
    let lock = library::LibraryLock::try_acquire(&library).unwrap();
    let stopped = undo(&path, &record, &library, &mut TestGate::new());
    assert!(
        stopped.removed_notes.is_empty() && !stopped.failures.is_empty(),
        "{stopped:?}"
    );
    let saved = load(&path, &library).unwrap();
    assert!(saved.notes[0].created && saved.notes[0].path.is_file());
    assert_eq!(saved.state, State::UndoPending);
    drop(lock);
    let done = undo(&path, &saved, &library, &mut TestGate::new());
    assert_eq!(done.removed_notes, [saved.notes[0].path.clone()]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(any(unix, windows))]
#[test]
fn ordinary_and_parts_undo_keep_a_note_listed_through_a_differently_named_alias() {
    let (dir, library, path, record) = split("alias-undo");
    let m = Making::new();
    let run = m.complete();
    for (library, path, record, note) in [
        (&library, &path, record.clone(), &record.notes[0].path),
        (
            &m.library,
            &run,
            load(&run, &m.library).unwrap(),
            &m.new[0].path,
        ),
    ] {
        let alias = note.with_file_name("reference.md");
        #[cfg(unix)]
        std::os::unix::fs::symlink(note, &alias).unwrap();
        #[cfg(windows)]
        std::fs::hard_link(note, &alias).unwrap();
        let link = crate::library::tree::link_path(library, &alias);
        write_file(
            &library.join("Second.md"),
            &format!(
                "# Second\n\n{}\n",
                crate::library::link_line("Alias", &link)
            ),
        );
        let done = undo(path, &record, library, &mut TestGate::new());
        assert!(note.is_file(), "{done:?}");
        assert!(done.held_back.contains(note), "{done:?}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_approval_of_one_legacy_marker_cannot_clear_a_second_identical_legacy_marker() {
    let m = Making::new();
    let path = m.complete();
    let marker = path.with_extension("undo-intent");
    let legacy = "Undo started. Check the library and run record before clearing this intent.\n";
    write_file(&marker, legacy);
    let approval = read_undo_intent(&path).unwrap();
    assert_ne!(read(&marker), legacy);
    write_file(&marker, legacy);
    assert!(clear_undo_intent_if_current(&path, &approval).is_err());
    assert_eq!(read(&marker), legacy);
    let current = read_undo_intent(&path).unwrap();
    clear_undo_intent_if_current(&path, &current).unwrap();
}

#[test]
fn an_incomplete_row_changes_the_exact_record_revision_even_if_it_parses_the_same() {
    let m = Making::new();
    let (path, _) = m.start();
    write_file(&path, &seal::without_signature(&read(&path)));
    let (record, token) = load_with_revision(&path, &m.library).unwrap();
    let raw = read(&path);
    let changed = raw.replacen("\"notes\": [", "\"notes\": [{},", 1);
    assert_ne!(changed, raw);
    write_file(&path, &changed);
    assert_eq!(load(&path, &m.library), Some(record.clone()));
    assert!(record.close_if_current(&path, &m.library, &record).is_err());
    assert!(record.remove_if_current(&path, &m.library).is_err());
    assert!(record.close_if_revision(&path, &m.library, &token).is_err());
    assert!(remove_if_revision(&path, &token).is_err());
    assert_eq!(read(&path), changed);
}

#[test]
fn exact_cleanup_checks_the_revision_after_taking_the_run_lock() {
    let m = Making::new();
    let (path, mut record) = m.start();
    let (_, token) = load_with_revision(&path, &m.library).unwrap();
    let other = path.clone();
    let library = m.library.clone();
    record.instruction.push_str(" Saved just before the lock");
    BEFORE_RUN_LOCK.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || record.close(&other, &library).unwrap()));
    });
    assert_eq!(
        remove_if_revision(&path, &token).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    let (saved, token) = load_with_revision(&path, &m.library).unwrap();
    assert!(saved.instruction.ends_with("Saved just before the lock"));
    let next = saved.close_if_revision(&path, &m.library, &token).unwrap();
    remove_if_revision(&path, &next).unwrap();
    assert!(!path.exists());
}

#[cfg(unix)]
#[test]
fn a_run_does_not_wait_on_a_fifo_step_log_or_colliding_note() {
    let dir = scratch("run-fifo");
    let library = dir.join("library");
    std::fs::create_dir_all(library.join(RUNS_DIR)).unwrap();
    let req = plan(
        &library,
        &source(&dir),
        &[("One", "# One\n", &[]), ("Two", "# Two\n", &[])],
    );
    let secs = 1_795_000_000;
    let marker = library
        .join(RUNS_DIR)
        .join(stamp(secs, Kind::Notes))
        .with_extension("done");
    std::fs::create_dir_all(req.notes[0].path.parent().unwrap()).unwrap();
    for fifo in [&marker, &req.notes[0].path] {
        assert!(
            std::process::Command::new("mkfifo")
                .arg(fifo)
                .status()
                .unwrap()
                .success()
        );
    }
    let (send, receive) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let result = write_at(&req, &mut TestGate::new(), secs, &utc(secs));
        send.send(result).unwrap();
    });
    let report = receive
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("a FIFO held the run");
    worker.join().unwrap();
    assert_eq!(report.notes_written.len(), 1);
    assert_eq!(report.note_failures.len(), 1);
    assert!(report.record_path.unwrap().with_extension("done").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn verified_unlink_hashes_the_full_body_and_restores_its_leading_character_with_the_bom() {
    let m = Making::new();
    let before = "\u{FEFF}# Inbox\n";
    let link = Link {
        path: m.source.path.clone(),
        title: "New listing".into(),
        sections: vec![],
        line: library::link_line("New listing", &m.source.path),
    };
    let after = with_links_added(before, std::slice::from_ref(&link));
    write_file(&m.inbox, &format!("\u{FEFF}{after}"));
    let group = Group {
        name: "Inbox".into(),
        file: m.inbox.clone(),
        created: false,
        home: PathBuf::new(),
    };
    let (path, record) = links_record(&m.library, "", group, &[link], before).unwrap();
    let plan = prepare(&record, &m.library);
    let mut gate = TestGate::new();
    let report = undo_with_approved(&path, &record, &m.library, &mut gate, &mut Delete, &plan);
    assert_eq!(report.removed_links, 1, "{report:?}");
    assert_eq!(read(&m.inbox), format!("\u{FEFF}{before}"));
}
