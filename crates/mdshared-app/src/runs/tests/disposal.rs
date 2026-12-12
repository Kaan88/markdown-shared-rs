//! How undo disposes of what a run made, and how it writes the run's record again: the second
//! security review of the undo code (findings C7, C8 and C10; C9 is in `runs/confined.rs`).

use super::copies::{run, run_homed};
use super::signed::{read_later, unsign, unsigned_outside};
use super::*;

/// The run of [`run`], its record read back as a later process reads it, signed or with its
/// signature taken off.
fn read_run(tag: &str, signed: bool) -> (super::copies::Run1, Record) {
    let r = run(tag);
    if !signed {
        unsign(&r.record_path);
    }
    let loaded = read_later(&r.record_path, &r.library, &r.record);
    let standing_wanted = if signed {
        Standing::Signed
    } else {
        Standing::Unsigned
    };
    assert_eq!(standing(&loaded), standing_wanted);
    (r, loaded)
}

/// Writes `text` to `path` as an editor saves: a new file beside it, renamed over it.
fn save_over(path: &Path, text: &str) {
    let saving = path.with_extension("saving");
    std::fs::write(&saving, text).expect("written beside");
    std::fs::rename(&saving, path).expect("renamed over");
}

const SAVED: &str = "# Trip\n\nWritten since.\n";

/// C8: undo checks a note's bytes, then removes it. An editor's save in between (a new file
/// renamed over the note) must not have the new, unchecked file removed for good: the note is
/// kept with what was saved, and the report says why. Signed and unsigned alike.
#[test]
fn a_note_saved_over_between_the_check_and_the_removal_is_kept_with_what_was_saved() {
    for signed in [true, false] {
        let (r, loaded) = read_run(if signed { "c8-signed" } else { "c8-unsigned" }, signed);
        let note = r.copy.clone();
        let saved = std::rc::Rc::new(std::cell::Cell::new(false));
        let save = {
            let (note, saved) = (note.clone(), saved.clone());
            move |path: &Path| {
                if same_path(path, &note) {
                    save_over(&note, SAVED);
                    saved.set(true);
                }
            }
        };
        seal::BEFORE_DISPOSAL.with(|hook| *hook.borrow_mut() = Some(Box::new(save)));
        let report = undo(&r.record_path, &loaded, &r.library, &mut TestGate::new());
        assert!(
            saved.get(),
            "the note was the first file disposed of: {report:?}"
        );
        assert_eq!(read(&note), SAVED, "signed: {signed}, {report:?}");
        assert!(report.removed_notes.is_empty(), "{report:?}");
        assert!(
            report
                .bin_failures
                .iter()
                .any(|f| same_path(&f.path, &note)
                    && f.why.contains("changed after undo checked it")),
            "{report:?}"
        );
        // Not undone: pressed again, undo finds the note changed and keeps it as an edit.
        assert_eq!(
            load(&r.record_path, &r.library).map(|after| after.state),
            Some(State::UndoPending)
        );
    }
}

/// C8, with nothing in the way: undo still removes what the run made, by handle.
#[test]
fn a_note_nobody_touched_is_removed_as_before_signed_and_unsigned() {
    for signed in [true, false] {
        let (r, loaded) = read_run(if signed { "c8-plain-s" } else { "c8-plain-u" }, signed);
        let report = undo(&r.record_path, &loaded, &r.library, &mut TestGate::new());
        assert_eq!(report.removed_notes, vec![r.copy.clone()], "{report:?}");
        assert!(!r.copy.exists() && !r.picture.exists(), "{report:?}");
        assert!(report.bin_failures.is_empty(), "{report:?}");
        assert!(report.marked, "{report:?}");
    }
}

/// C7: an unsigned record is written again at the end of undo. Its runs folder, swapped for a
/// link to another folder while undo runs, does not lead that write there: the file of the
/// same name in the other folder is not written over, and the report says why.
#[test]
fn an_unsigned_undo_does_not_write_its_record_through_a_runs_folder_swapped_for_a_link() {
    let (r, loaded) = read_run("c7", false);
    let runs = r.library.join(RUNS_DIR);
    let moved = r.library.join(".runs.moved");
    let elsewhere = r.dir.join("elsewhere");
    let name = r.record_path.file_name().expect("a name").to_owned();
    // The file there is a run's record too, so nothing but the link stops the write.
    let before = read(&r.record_path);
    write_file(&elsewhere.join(&name), &before);
    let swap = {
        let (runs, moved, elsewhere) = (runs.clone(), moved.clone(), elsewhere.clone());
        move || {
            std::fs::rename(&runs, &moved).expect("moved away");
            crate::runs::confined::tests::must_link_folder(&elsewhere, &runs);
        }
    };
    seal::AFTER_PLAN.with(|hook| *hook.borrow_mut() = Some(Box::new(swap)));
    let report = undo(&r.record_path, &loaded, &r.library, &mut TestGate::new());
    assert_eq!(read(&elsewhere.join(&name)), before, "{report:?}");
    assert!(!report.marked, "{report:?}");
    assert!(
        report
            .mark_error
            .as_deref()
            .is_some_and(|why| why.contains("not inside the library")),
        "{report:?}"
    );
    crate::runs::confined::tests::unlink_folder(&runs);
    std::fs::rename(&moved, &runs).expect("moved back");
    // The record in the library is as it was, and with the folder its own again the record
    // is written there.
    assert_eq!(read(&r.record_path), before);
    let again = load(&r.record_path, &r.library).expect("a record");
    let report = undo(&r.record_path, &again, &r.library, &mut TestGate::new());
    assert!(report.marked, "{report:?}");
    assert_eq!(read(&elsewhere.join(&name)), before);
}

/// C7: only a run's record in the runs folder is written over, never another file.
#[test]
fn an_unsigned_undo_writes_its_record_only_over_a_record_in_the_runs_folder() {
    let (r, loaded) = read_run("c7-place", false);
    let writes = seal::Writes::of(&loaded, &r.library, seal::pin(&loaded, &r.library));
    let text = read(&r.record_path);
    let mut marked = loaded.clone();
    marked.state = State::Undone;
    // A file that is not a record, in the runs folder: kept.
    let other = r.library.join(RUNS_DIR).join("other.json");
    write_file(&other, "{\"not\": \"a record\"}\n");
    let refused = writes
        .checkpoint(&marked, &other, &r.library, &text)
        .expect_err("not a record");
    assert!(refused.to_string().contains("record changed"), "{refused}");
    assert_eq!(read(&other), "{\"not\": \"a record\"}\n");
    // A record's text, but elsewhere in the library: kept.
    let astray = r.library.join("Old").join("astray.json");
    write_file(&astray, &text);
    assert!(
        writes
            .checkpoint(&marked, &astray, &r.library, &text)
            .is_err()
    );
    assert_eq!(read(&astray), text);
    // Its own file: written, without a signature.
    writes
        .checkpoint(&marked, &r.record_path, &r.library, &text)
        .expect("written");
    let after = load(&r.record_path, &r.library).expect("a record");
    assert_eq!(after.state, State::Undone);
    assert!(!read(&r.record_path).contains("\"signature\""));
}

/// An application's bin that removes for good and has not said so: `recycle` removes by path.
#[derive(Default)]
struct Deleting {
    calls: Vec<PathBuf>,
}

impl Bin for Deleting {
    fn recycle(&mut self, path: &Path) -> Result<(), String> {
        self.calls.push(path.to_path_buf());
        std::fs::remove_file(path).map_err(|e| e.to_string())
    }
}

/// C10: for a record with no signature, a file outside the library folder goes only to a bin
/// that says what it takes can be taken back. An application's bin that deletes, and says
/// nothing, is handed none of them; inside the library, and for a signed record, it is handed
/// its files as before.
#[test]
fn an_unsigned_undo_hands_a_bin_that_does_not_say_it_gives_back_nothing_outside_the_library() {
    let (r, loaded) = unsigned_outside("c10-outside");
    let mut bin = Deleting::default();
    let report = undo_with(
        &r.record_path,
        &loaded,
        &r.library,
        &mut TestGate::new(),
        &mut bin,
    );
    assert!(r.copy.is_file() && r.picture.is_file(), "{report:?}");
    assert!(bin.calls.is_empty(), "{:?}", bin.calls);
    assert!(
        report
            .bin_failures
            .iter()
            .any(|f| same_path(&f.path, &r.copy) && f.why.contains("can be taken back")),
        "{report:?}"
    );
    // Inside the library the bin is handed the note, as it always was.
    let (inside, loaded) = read_run("c10-inside", false);
    let mut bin = Deleting::default();
    let report = undo_with(
        &inside.record_path,
        &loaded,
        &inside.library,
        &mut TestGate::new(),
        &mut bin,
    );
    assert!(
        bin.calls.iter().any(|p| same_path(p, &inside.copy)),
        "{report:?}"
    );
    assert!(!inside.copy.exists(), "{report:?}");
    // A signed record's files outside the library go to it as before too.
    let signed = run_homed("c10-signed", true);
    let loaded = read_later(&signed.record_path, &signed.library, &signed.record);
    let mut bin = Deleting::default();
    let report = undo_with(
        &signed.record_path,
        &loaded,
        &signed.library,
        &mut TestGate::new(),
        &mut bin,
    );
    assert!(
        bin.calls.iter().any(|p| same_path(p, &signed.copy)),
        "{report:?}"
    );
    assert!(!signed.copy.exists(), "{report:?}");
}

/// An application's bin that removes for good, says so, and refuses one file: through
/// `may_write` (a tab holds it with changes not saved), or through `may_remove` when `own`.
struct Refusing {
    refuse: PathBuf,
    own: bool,
    recycled: usize,
}

impl Bin for Refusing {
    fn recycle(&mut self, path: &Path) -> Result<(), String> {
        self.recycled += 1;
        std::fs::remove_file(path).map_err(|e| e.to_string())
    }

    fn may_write(&mut self, path: &Path) -> Result<(), String> {
        match !self.own && same_path(path, &self.refuse) {
            true => Err("open in a tab with changes not saved".to_string()),
            false => Ok(()),
        }
    }

    fn may_remove(&mut self, path: &Path) -> Result<(), String> {
        match self.own && same_path(path, &self.refuse) {
            true => Err("the application keeps this one".to_string()),
            false => self.may_write(path),
        }
    }

    fn removes_for_good(&self) -> bool {
        true
    }
}

/// C10: a bin that removes for good is not handed the files (undo removes each by the handle
/// it checked it through), but it still has its say first: a file it refuses is kept, with its
/// reason, signed record or not.
#[test]
fn a_bin_that_removes_for_good_still_refuses_a_file_before_undo_removes_it() {
    for (signed, own) in [(false, false), (true, false), (false, true), (true, true)] {
        let tag = format!("c10-veto-{signed}-{own}");
        let (r, mut loaded) = read_run(&tag, signed);
        let spare = r.picture.with_file_name("spare.png");
        write_file(&spare, &read(&r.picture));
        loaded.pictures.push(PictureRec {
            path: spare.clone(),
            ..loaded.pictures[0].clone()
        });
        loaded.close(&r.record_path, &r.library).unwrap();
        let loaded = load(&r.record_path, &r.library).unwrap();
        let mut bin = Refusing {
            refuse: r.copy.clone(),
            own,
            recycled: 0,
        };
        let report = undo_with(
            &r.record_path,
            &loaded,
            &r.library,
            &mut TestGate::new(),
            &mut bin,
        );
        let why = if own {
            "the application keeps this one"
        } else {
            "changes not saved"
        };
        assert!(r.copy.is_file(), "{tag}: {report:?}");
        assert!(
            report
                .bin_failures
                .iter()
                .any(|f| same_path(&f.path, &r.copy) && f.why.contains(why)),
            "{tag}: {report:?}"
        );
        assert_eq!(bin.recycled, 0, "{tag}: undo removes by handle");
        // The kept note protects its picture, while undo removes an unrelated picture.
        assert!(r.picture.exists() && !spare.exists(), "{tag}: {report:?}");
        assert!(
            report.removed_pictures.contains(&spare),
            "{tag}: {report:?}"
        );
    }
}
