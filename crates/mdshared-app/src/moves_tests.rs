//! The tests of `moves`: each rule of `docs/ai-library-plan.md` 5.12 has one that fails when the
//! code that keeps it is taken out, and each failure point of the order of a move has one that
//! forces it and says exactly what is left on disk.

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

#[test]
#[ignore = "manual timing of a 200-note same-volume move and Undo"]
fn timed_original_move_and_undo_of_two_hundred_notes() {
    let mut elapsed = Vec::new();
    let mut returned = Vec::new();
    for _ in 0..5 {
        let w = world("same-volume-bench");
        let mut group = format!("# Work\n\nhome: {}\n\n", slashes(&w.work));
        for i in 0..200 {
            let name = format!("note-{i:03}.md");
            put(
                &w.library.join("Work").join(&name),
                "# Note\n\nSame short text in every note.\n",
            );
            group.push_str(&format!("- [Note {i}](Work/{name})\n"));
        }
        put(&w.file, &group);
        let request = group_plan(&w).request();
        assert_eq!(request.rows.len(), 200);
        let mut disk = flaky();
        let mut gate = gate();
        let start = std::time::Instant::now();
        let result = write_at(
            &request,
            &mut gate,
            &mut disk,
            1_800_000_000,
            "2027-01-15T08:00:00Z",
        );
        elapsed.push(start.elapsed().as_millis());
        assert_eq!(result.moved.len(), 200, "{result:?}");
        assert!(result.closed);
        let path = result.record_path.unwrap();
        let record = runs::load(&path, &w.library).unwrap();
        assert_eq!(prepare(&record, &w.library).rows.len(), 200);
        let start = std::time::Instant::now();
        let undone = undo(&path, &record, &w.library, &mut gate, &mut disk);
        returned.push(start.elapsed().as_millis());
        assert_eq!(undone.moved.len(), 200, "{undone:?}");
        assert!(undone.closed);
    }
    elapsed.sort_unstable();
    returned.sort_unstable();
    println!("MOVE200 samples_ms={elapsed:?} median_ms={}", elapsed[2]);
    println!("UNDO200 samples_ms={returned:?} median_ms={}", returned[2]);
}

#[test]
#[ignore = "manual timing of Undo with one link-carry note among 200"]
fn timed_original_mixed_undo_of_two_hundred_notes() {
    let mut returned = Vec::new();
    for _ in 0..5 {
        let w = world("mixed-undo-bench");
        put(&w.library.join("shared.png"), "a shared picture");
        let mut group = format!("# Work\n\nhome: {}\n\n", slashes(&w.work));
        for i in 0..200 {
            let name = format!("note-{i:03}.md");
            let text = if i == 0 {
                "![](../shared.png)\n"
            } else {
                "# Note\n"
            };
            put(&w.library.join("Work").join(&name), text);
            group.push_str(&format!("- [Note {i}](Work/{name})\n"));
        }
        put(&w.file, &group);
        let request = carried_plan(&w).request();
        assert_eq!(request.rows.len(), 200);
        let mut disk = flaky();
        let mut gate = gate();
        let moved = write_at(
            &request,
            &mut gate,
            &mut disk,
            1_800_000_000,
            "2027-01-15T08:00:00Z",
        );
        assert!(moved.closed && moved.moved.len() == 200, "{moved:?}");
        assert_eq!(moved.rewritten.len(), 1);
        let path = moved.record_path.unwrap();
        let record = runs::load(&path, &w.library).unwrap();
        assert_eq!(prepare(&record, &w.library).rows.len(), 200);
        let start = std::time::Instant::now();
        let undone = undo(&path, &record, &w.library, &mut gate, &mut disk);
        returned.push(start.elapsed().as_millis());
        assert!(undone.closed && undone.moved.len() == 200, "{undone:?}");
        assert_eq!(
            text(&w.library.join("Work/note-000.md")),
            "![](../shared.png)\n"
        );
    }
    returned.sort_unstable();
    println!(
        "MIXED_UNDO200 samples_ms={returned:?} median_ms={}",
        returned[2]
    );
}

#[test]
#[ignore = "manual timing of the forward Move path with carry enabled"]
fn timed_forward_move_with_carry_of_two_hundred_notes() {
    for linked in [false, true] {
        let mut write_times = Vec::new();
        let mut total_times = Vec::new();
        for _ in 0..5 {
            let w = world("forward-carry-bench");
            put(&w.library.join("shared.png"), "a shared picture");
            let mut group = format!("# Work\n\nhome: {}\n\n", slashes(&w.work));
            for i in 0..200 {
                let name = format!("note-{i:03}.md");
                let body = if linked && i == 0 {
                    "![](../shared.png)\n"
                } else {
                    "# Note\n"
                };
                put(&w.library.join("Work").join(&name), body);
                group.push_str(&format!("- [Note {i}](Work/{name})\n"));
            }
            put(&w.file, &group);
            let mut disk = flaky();
            let mut gate = gate();
            let start = std::time::Instant::now();
            let mut plan = group_plan(&w);
            carry(&mut plan);
            let request = plan.request();
            let write_start = std::time::Instant::now();
            let moved = write(&request, &mut gate, &mut disk);
            write_times.push(write_start.elapsed().as_millis());
            total_times.push(start.elapsed().as_millis());
            assert!(moved.closed && moved.moved.len() == 200, "{moved:?}");
            assert_eq!(moved.rewritten.len(), usize::from(linked));
        }
        write_times.sort_unstable();
        total_times.sort_unstable();
        println!(
            "FORWARD200 linked={linked} write_ms={write_times:?} median_ms={} total_ms={total_times:?} total_median_ms={}",
            write_times[2], total_times[2]
        );
    }
}

fn scratch(tag: &str) -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mdshared-moves-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch folder");
    // The temporary folder may be a link (macOS): the plan compares what the disk says.
    crate::paths::canonical_or_absolute(&dir)
}

fn put(path: &Path, text: &str) {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).expect("its folder");
    }
    std::fs::write(path, text).expect("a file");
}

fn text(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// A path as a library file writes it.
fn slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// A library with one group, `Work`, whose notes are in the library's own `Work` folder, and a
/// folder the group is pointed at that is outside the library.
struct World {
    dir: PathBuf,
    library: PathBuf,
    work: PathBuf,
    file: PathBuf,
    original: String,
}

fn world(tag: &str) -> World {
    let dir = scratch(tag);
    let library = dir.join("library");
    let work = dir.join("work");
    put(&library.join("Work/Tokyo/a.md"), "# A\n");
    put(&library.join("Work/b.md"), "# B\n");
    let file = library.join("Work.md");
    let original = format!(
        "# Work\n\nhome: {}\n\n## Tokyo\n\n- [A](Work/Tokyo/a.md)\n\n## Food\n\n- [B](Work/b.md)\n",
        slashes(&work)
    );
    put(&file, &original);
    World {
        dir,
        library,
        work,
        file,
        original,
    }
}

fn group_of(w: &World) -> library::Group {
    library::read(&w.library)
        .groups
        .into_iter()
        .find(|g| g.name == "Work")
        .expect("the group")
}

/// The window's gate without a window: the same writers, one atomic write, and a way to refuse.
#[derive(Default)]
struct TestGate {
    open: Vec<PathBuf>,
    fail_edit: Option<usize>,
    fail_restore: bool,
    edits: usize,
    probe: Option<PathBuf>,
    probe_seen: Vec<bool>,
    /// A moved note's links cannot be written (D-091).
    fail_rewrite: bool,
}

impl TestGate {
    fn check_edit(&mut self, file: &Path, restore: bool) -> Result<(), String> {
        self.edits += 1;
        if let Some(p) = &self.probe {
            self.probe_seen.push(p.exists());
        }
        if (self.fail_restore && restore) || self.fail_edit == Some(self.edits) {
            return Err("the library file could not be written".into());
        }
        self.free(file)
    }
}

impl MoveGate for TestGate {
    fn rewrite(&mut self, file: &Path, before: &str, after: &str) -> Result<(), String> {
        if self.fail_rewrite {
            return Err("the note could not be written".to_string());
        }
        self.free(file)?;
        rewrite_note(file, before, after)
    }

    fn free(&mut self, file: &Path) -> Result<(), String> {
        if self.open.iter().any(|p| same_path(p, file)) {
            return Err(format!(
                "Save {} first: it has changes that are not saved.",
                shown(file)
            ));
        }
        Ok(())
    }

    fn edit(
        &mut self,
        file: &Path,
        base: &Path,
        edits: &[Edit],
        expect: &Expected,
    ) -> Result<(), String> {
        self.check_edit(file, expect.exact.is_some())?;
        let old = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
        let new = apply_edits(&old, edits, expect, base)?;
        crate::files::replace(file, new.as_bytes()).map_err(|e| e.to_string())
    }

    fn edit_with_publication(
        &mut self,
        file: &Path,
        _base: &Path,
        _edits: &[Edit],
        expect: &Expected,
        publish: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<(), String> {
        self.check_edit(file, expect.exact.is_some())?;
        publish()
    }

    fn rewrite_with_publication(
        &mut self,
        file: &Path,
        _before: &str,
        _after: &str,
        publish: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<(), String> {
        if self.fail_rewrite {
            return Err("the note could not be written".into());
        }
        self.free(file)?;
        publish()
    }
}

/// The real disk, with a way to make one step fail or cross a volume.
struct Flaky {
    disk: Disk,
    cross: bool,
    renames: usize,
    /// Every rename from this one on fails.
    fail_renames_from: Option<usize>,
    /// A file with this name appears at the destination just before a rename.
    race: Option<(String, String)>,
    /// What `create_new` writes instead of the bytes it is given.
    corrupt: Option<Vec<u8>>,
    /// A file made new is, at once, changed by someone else: this one, to these bytes.
    change_after_copy: Option<(PathBuf, String)>,
    new_group_on_rename: Option<(PathBuf, String)>,
    fail_remove: Vec<PathBuf>,
    replace_new_directory: Option<PathBuf>,
    unowned_directory: Option<PathBuf>,
    fail_directory: Option<PathBuf>,
    /// This must exist when the first file moves (the record).
    record_dir: Option<PathBuf>,
    record_seen: Vec<bool>,
    /// How many files the record said were done, each time a file was about to move.
    record_done: Vec<usize>,
}

fn flaky() -> Flaky {
    Flaky {
        disk: Disk::portable(),
        cross: false,
        renames: 0,
        fail_renames_from: None,
        race: None,
        corrupt: None,
        change_after_copy: None,
        new_group_on_rename: None,
        fail_remove: Vec::new(),
        replace_new_directory: None,
        unowned_directory: None,
        fail_directory: None,
        record_dir: None,
        record_seen: Vec::new(),
        record_done: Vec::new(),
    }
}

impl Files for Flaky {
    fn provides_move_proofs(&self) -> bool {
        true
    }

    fn create_move_dir_with_receipt(&mut self, path: &Path) -> io::Result<MoveDirectoryReceipt> {
        if self.fail_directory.as_deref() == Some(path) {
            return Err(io::Error::other("the directory could not be made"));
        }
        if self.unowned_directory.as_deref() == Some(path) {
            std::fs::create_dir(path)?;
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let receipt = self.disk.create_move_dir_with_receipt(path)?;
        if self.replace_new_directory.as_deref() == Some(path) {
            std::fs::rename(path, path.with_extension("created"))?;
            std::fs::create_dir(path)?;
        }
        Ok(receipt)
    }
    fn rename_new(&mut self, from: &Path, to: &Path) -> io::Result<()> {
        self.renames += 1;
        if let Some((group, text)) = self.new_group_on_rename.take() {
            put(&group, &text);
        }
        if let Some(dir) = &self.record_dir {
            let any = std::fs::read_dir(dir).is_ok_and(|d| {
                d.flatten()
                    .any(|e| e.path().extension().is_some_and(|x| x == "json"))
            });
            self.record_seen.push(any);
            let done = std::fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
                .map(|e| text(&e.path()).matches("\"done\": true").count())
                .max()
                .unwrap_or(0);
            self.record_done.push(done);
        }
        if self.fail_renames_from.is_some_and(|n| self.renames >= n) {
            return Err(io::Error::other("the disk refused"));
        }
        if self.cross {
            return Err(io::ErrorKind::CrossesDevices.into());
        }
        if let Some((name, bytes)) = &self.race
            && to.file_name().is_some_and(|n| n.to_string_lossy() == *name)
        {
            put(to, bytes);
        }
        self.disk.rename_new(from, to)
    }

    fn create_new(&mut self, to: &Path, bytes: &[u8]) -> io::Result<()> {
        let bytes = self.corrupt.as_deref().unwrap_or(bytes);
        self.disk.create_new(to, bytes)?;
        if let Some((path, new)) = &self.change_after_copy {
            put(path, new);
        }
        Ok(())
    }

    fn read(&mut self, path: &Path) -> io::Result<Vec<u8>> {
        self.disk.read(path)
    }

    fn create_move_copy(
        &mut self,
        to: &Path,
        bytes: &[u8],
        checkpoint: &mut dyn FnMut(&std::fs::File) -> io::Result<()>,
    ) -> io::Result<()> {
        self.disk
            .create_move_copy(to, self.corrupt.as_deref().unwrap_or(bytes), checkpoint)?;
        if let Some((path, new)) = &self.change_after_copy {
            put(path, new);
        }
        Ok(())
    }

    fn remove_file(&mut self, path: &Path) -> io::Result<()> {
        if self.fail_remove.iter().any(|p| same_path(p, path)) {
            return Err(io::Error::other("the disk refused"));
        }
        self.disk.remove_file(path)
    }

    fn remove_move_copy(
        &mut self,
        path: &Path,
        accept: &dyn Fn(&std::fs::File, &[u8]) -> bool,
    ) -> io::Result<()> {
        if self.fail_remove.iter().any(|p| same_path(p, path)) {
            return Err(io::Error::other("the disk refused"));
        }
        self.disk.remove_move_copy(path, accept)
    }

    fn create_dir_all(&mut self, path: &Path) -> io::Result<()> {
        self.disk.create_dir_all(path)
    }

    fn remove_dir(&mut self, path: &Path) -> io::Result<()> {
        if self.fail_remove.iter().any(|p| same_path(p, path)) {
            return Err(io::Error::other("the disk refused"));
        }
        self.disk.remove_dir(path)
    }
}

fn gate() -> TestGate {
    TestGate::default()
}

/// The plan of a group, as the window opens it.
fn group_plan(w: &World) -> Plan {
    plan_group(&w.library, &group_of(w))
}

fn records(library: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(library.join(runs::RUNS_DIR))
        .map(|d| {
            d.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "json"))
                .collect()
        })
        .unwrap_or_default()
}

fn do_write(req: &Request, gate: &mut dyn MoveGate, files: &mut Flaky) -> Report {
    write_at(req, gate, files, 1_800_000_000, "2027-01-15T08:00:00Z")
}

#[test]
fn original_undo_returns_completed_and_interrupted_signed_v1_rows() {
    for state in [State::Done, State::Writing, State::LinksPending] {
        let w = world("old-entry-v1");
        let request = group_plan(&w).request();
        let mut moved = do_write(&request, &mut gate(), &mut flaky());
        let path = moved.record_path.take().unwrap();
        let mut record = moved.record.take().unwrap();
        record.version = runs::RECORD_VERSION;
        record.state = state;
        record.originals.clear();
        if state != State::Done {
            // The old writer marked both rows done before the first rename, then saved
            // all intended line edits before rewriting the group.
            let unattempted = &record.moved.as_ref().unwrap().files[1];
            std::fs::create_dir_all(unattempted.from.parent().unwrap()).unwrap();
            std::fs::rename(&unattempted.to, &unattempted.from).unwrap();
            put(&w.file, &w.original);
        }
        record.close(&path, &w.library).unwrap();
        let record = runs::load(&path, &w.library).unwrap();
        assert_eq!(runs::standing(&record), runs::Standing::Signed);
        let plan = prepare(&record, &w.library);
        assert_eq!(
            plan.rows,
            if state == State::Done {
                vec![0, 1]
            } else {
                vec![0]
            },
            "{plan:?}"
        );
        assert!(plan.gone.is_empty() && plan.kept.is_empty(), "{plan:?}");
        let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
        assert_eq!(back.state(), Some(State::Undone), "{back:?}");
        assert_eq!(text(&w.file), w.original);
        for file in &record.moved.unwrap().files {
            assert!(file.from.is_file() && !file.to.exists());
        }
    }
}

#[test]
fn original_signed_v1_undo_returns_unaffected_notes_and_keeps_an_edited_note() {
    let w = world("old-entry-v1-edited-note");
    let moved = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    let (path, record, _) = old_move_revision(moved, &w.library);
    let edited = w.work.join("Food/b.md");
    put(&edited, "# Changed after moving\n");

    let plan = prepare(&record, &w.library);
    assert_eq!(plan.rows, [0], "{plan:?}");
    assert!(plan.kept.iter().any(|(path, _)| path == &edited));
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.state(), Some(State::Undone), "{back:?}");
    assert_eq!(text(&w.library.join("Work/Tokyo/a.md")), "# A\n");
    assert_eq!(text(&edited), "# Changed after moving\n");
    assert!(text(&w.file).contains(&slashes(&edited)));
}

#[test]
fn group_card_indexes_the_listed_files_once_per_scan() {
    let w = world("group-card-identity-index");
    let mut group = format!("# Work\n\nhome: {}\n\n", slashes(&w.work));
    for i in 0..200 {
        put(&w.library.join(format!("Work/n{i}.md")), "# Note\n");
        group.push_str(&format!("- [Note {i}](Work/n{i}.md)\n"));
    }
    for i in 0..100 {
        group.push_str(&format!("- [Missing {i}](Work/missing-{i}.md)\n"));
    }
    put(&w.file, &group);
    library::tree::IDENTITY_PROBES.with(|count| count.set(0));
    let plan = group_plan(&w);
    assert_eq!(plan.rows.len(), 200);
    assert_eq!(plan.ticked(), 200);
    let probes = library::tree::IDENTITY_PROBES.with(std::cell::Cell::get);
    assert!(probes <= 400, "{probes} file identity probes");
}

#[test]
fn an_interrupted_rename_batch_records_intent_once_and_recovers_untouched_rows() {
    use std::{cell::Cell, rc::Rc};
    let w = world("batch-rename-interruption");
    std::fs::create_dir_all(&w.work).unwrap();
    let mut group = format!("# Work\n\nhome: {}\n\n", slashes(&w.work));
    for i in 0..32 {
        put(&w.library.join(format!("Work/n{i:02}.md")), "# Note\n");
        group.push_str(&format!("- [Note {i}](Work/n{i:02}.md)\n"));
    }
    put(&w.file, &group);
    let count = Rc::new(Cell::new(0));
    let checkpoint_count = count.clone();
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |record| {
            checkpoint_count.set(checkpoint_count.get() + 1);
            !record
                .originals
                .iter()
                .any(|entry| entry.text == "forward-renamed")
        }))
    });
    let mut disk = flaky();
    disk.fail_renames_from = Some(17);
    let stopped = do_write(&group_plan(&w).request(), &mut gate(), &mut disk);
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(stopped.close_error.is_some(), "{stopped:?}");
    assert_eq!(disk.renames, 32);
    assert!(
        count.get() < 10,
        "{} checkpoints before batch completion",
        count.get()
    );
    let path = stopped.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    let plan = prepare(&record, &w.library);
    assert_eq!(plan.rows.len(), 16, "{plan:?}");
    assert!(plan.gone.is_empty() && plan.kept.is_empty(), "{plan:?}");
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.state(), Some(State::Undone), "{back:?}");
    assert_eq!(text(&w.file), group);
}

#[test]
fn interrupted_reverse_batch_resumes_returned_and_unattempted_notes() {
    use std::{cell::Cell, rc::Rc};
    let w = world("reverse-batch-interruption");
    let mut group = format!("# Work\n\nhome: {}\n\n", slashes(&w.work));
    for i in 0..32 {
        put(&w.library.join(format!("Work/n{i:02}.md")), "# Note\n");
        group.push_str(&format!("- [Note {i}](Work/n{i:02}.md)\n"));
    }
    put(&w.file, &group);
    let moved = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
    let path = moved.record_path.unwrap();
    let count = Rc::new(Cell::new(0));
    let checkpoint_count = count.clone();
    MOVE_CHECKPOINT.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(move |record| {
            checkpoint_count.set(checkpoint_count.get() + 1);
            !record
                .originals
                .iter()
                .any(|entry| entry.text == "reverse-renamed")
        }));
    });
    let mut disk = flaky();
    disk.fail_renames_from = Some(17);
    let stopped = undo(
        &path,
        &moved.record.unwrap(),
        &w.library,
        &mut gate(),
        &mut disk,
    );
    MOVE_CHECKPOINT.with(|slot| *slot.borrow_mut() = None);
    assert!(stopped.close_error.is_some(), "{:?}", stopped.close_error);
    assert_eq!(disk.renames, 17);
    assert!(count.get() < 10, "{} checkpoints", count.get());
    let pending = runs::load(&path, &w.library).unwrap();
    assert_eq!(pending.state, State::UndoPending);
    let files = &pending.moved.as_ref().unwrap().files;
    assert_eq!(files.iter().filter(|f| f.from.is_file()).count(), 16);
    assert!(
        files
            .iter()
            .all(|f| recorded_proof(&pending, &f.from, "reverse-source").is_some())
    );
    let mut disk = flaky();
    let done = undo(&path, &pending, &w.library, &mut gate(), &mut disk);
    assert_eq!(done.state(), Some(State::Undone), "{:?}", done.start_error);
    assert_eq!(disk.renames, 16);
    assert!(files.iter().all(|f| f.from.is_file() && !f.to.exists()));
    assert_eq!(text(&w.file), group);
}

fn note_batch(tag: &str, linked: bool) -> (World, Request) {
    let w = world(tag);
    let mut group = format!("# Work\n\nhome: {}\n\n", slashes(&w.work));
    if linked {
        put(&w.library.join("shared.png"), "a shared picture");
    }
    for i in 0..20 {
        let name = format!("note-{i:02}.md");
        let body = if linked && i == 0 {
            "![](../shared.png)\n"
        } else {
            "# Note\n"
        };
        put(&w.library.join("Work").join(&name), body);
        group.push_str(&format!("- [Note {i}](Work/{name})\n"));
    }
    put(&w.file, &group);
    let request = if linked {
        carried_plan(&w)
    } else {
        group_plan(&w)
    }
    .request();
    (w, request)
}

#[test]
fn a_cross_volume_note_batch_finishes_using_the_copy_receipts() {
    let (w, request) = note_batch("cross-volume-batch", false);
    let mut disk = flaky();
    disk.cross = true;
    let moved = do_write(&request, &mut gate(), &mut disk);
    assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
    assert_eq!(moved.moved.len(), 20);
    for row in &request.rows {
        assert!(!row.from.exists());
        assert_eq!(text(&row.to), "# Note\n");
        let copy = recorded_proof(
            moved.record.as_ref().unwrap(),
            &row.to,
            "forward-copy-owner",
        );
        assert_eq!(copy, Proof::read(&row.to));
    }
    assert_eq!(group_of(&w).entries.len(), 20);
}

#[test]
fn a_cross_volume_undo_batch_finishes_using_the_return_copy_receipts() {
    let (w, request) = note_batch("cross-volume-undo-batch", false);
    let mut disk = flaky();
    disk.cross = true;
    let moved = write_with_locking(&request, &mut gate(), &mut disk, None, GateLocking::Toolkit);
    assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
    let undone = undo(
        &moved.record_path.unwrap(),
        &moved.record.unwrap(),
        &w.library,
        &mut gate(),
        &mut disk,
    );
    assert_eq!(undone.state(), Some(State::Undone), "{undone:?}");
    assert_eq!(undone.moved.len(), 20);
    for row in &request.rows {
        assert!(!row.to.exists());
        assert_eq!(text(&row.from), "# Note\n");
        let copy = recorded_proof(
            undone.record.as_ref().unwrap(),
            &row.from,
            "reverse-copy-owner",
        );
        assert_eq!(copy, Proof::read(&row.from));
    }
    assert_eq!(group_of(&w).entries.len(), 20);
}

#[test]
fn mixed_undo_batches_the_notes_without_a_recorded_link_edit() {
    use std::{cell::Cell, rc::Rc};
    let (w, request) = note_batch("mixed-undo-checkpoints", true);
    assert!(request.rows.iter().all(|row| row.carry.is_some()));
    let moved = do_write(&request, &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
    assert_eq!(moved.rewritten.len(), 1);
    let count = Rc::new(Cell::new(0));
    let checkpoints = count.clone();
    MOVE_CHECKPOINT.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(move |_| {
            checkpoints.set(checkpoints.get() + 1);
            true
        }));
    });
    let undone = undo(
        &moved.record_path.unwrap(),
        &moved.record.unwrap(),
        &w.library,
        &mut gate(),
        &mut flaky(),
    );
    MOVE_CHECKPOINT.with(|slot| *slot.borrow_mut() = None);
    assert_eq!(undone.state(), Some(State::Undone), "{undone:?}");
    assert_eq!(undone.moved.len(), 20);
    assert_eq!(undone.rewritten.len(), 1);
    assert_eq!(
        text(&w.library.join("Work/note-00.md")),
        "![](../shared.png)\n"
    );
    assert!(
        count.get() < 24,
        "{} checkpoints for one link edit",
        count.get()
    );
}

#[test]
fn forward_move_batches_with_carry_enabled_for_plain_and_mixed_groups() {
    use std::{cell::Cell, rc::Rc};
    for linked in [false, true] {
        let (w, _) = note_batch("forward-carry-checkpoints", linked);
        let mut plan = group_plan(&w);
        carry(&mut plan);
        let request = plan.request();
        assert!(request.rows.iter().all(|row| row.carry.is_some()));
        let count = Rc::new(Cell::new(0));
        let checkpoints = count.clone();
        MOVE_CHECKPOINT.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(move |_| {
                checkpoints.set(checkpoints.get() + 1);
                true
            }));
        });
        let moved = write(&request, &mut gate(), &mut flaky());
        MOVE_CHECKPOINT.with(|slot| *slot.borrow_mut() = None);
        assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
        assert_eq!(moved.moved.len(), 20);
        assert_eq!(moved.rewritten.len(), usize::from(linked));
        assert!(
            count.get() < 24,
            "{} checkpoints with carry enabled",
            count.get()
        );
    }
}

#[test]
fn a_batched_rename_can_rewrite_its_link_after_another_transfer_fails() {
    let (w, _) = note_batch("forward-batched-link-replanned", false);
    put(&w.library.join("Work/note-00.md"), "[B](note-01.md)\n");
    let request = carried_plan(&w).request();
    assert_eq!(request.rows[0].carry.as_ref().unwrap().rewrites, 0);
    let mut disk = flaky();
    disk.fail_renames_from = Some(2);
    let moved = write(&request, &mut gate(), &mut disk);
    let note = w.work.join("note-00.md");
    assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
    assert_eq!(moved.rewritten.as_slice(), std::slice::from_ref(&note));
    assert!(text(&note).contains("Work/note-01.md"), "{moved:?}");
}

#[test]
fn original_group_move_ignores_an_oversized_loose_note_at_the_root() {
    let w = world("legacy-oversized-loose-note");
    let loose = w.library.join("Loose.md");
    let body = format!("# A loose note\n\n{}", "x".repeat(library::MAX_FILE_BYTES));
    put(&loose, &body);
    let plan = group_plan(&w);
    assert_eq!(plan.ticked(), 2, "{:?}", plan.blocked);
    let report = do_write(&plan.request(), &mut gate(), &mut flaky());
    assert_eq!(report.state(), Some(State::Done), "{report:?}");
    let record = report.record.unwrap();
    let path = report.record_path.unwrap();
    assert!(prepare(&record, &w.library).acts());
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.state(), Some(State::Undone), "{back:?}");
    assert_eq!(text(&loose), body);
}

// ---- the plan -------------------------------------------------------------------------------------

#[test]
fn a_group_plan_has_a_row_per_note_that_is_not_where_its_folder_and_headings_put_it() {
    let w = world("plan");
    let plan = group_plan(&w);
    assert_eq!(plan.blocked, None);
    assert_eq!(plan.rows.len(), 2);
    assert_eq!(
        plan.start,
        Start::Group,
        "the notes are not in the group's folder"
    );
    assert_eq!(plan.rows[0].from, w.library.join("Work/Tokyo/a.md"));
    assert_eq!(plan.rows[0].to, w.work.join("Tokyo/a.md"));
    assert_eq!(plan.rows[1].to, w.work.join("Food/b.md"));
    assert!(
        plan.rows
            .iter()
            .all(|r| r.ticked && r.verdict == Verdict::Ready)
    );
    assert!(plan.rows[0].why.contains("not in the group's folder"));
    assert_eq!(plan.rows[0].sha256, crate::update::sha256_hex(b"# A\n"));
}

#[test]
fn a_note_already_where_its_headings_put_it_has_no_row_and_a_disagreeing_one_is_a_headings_move() {
    let w = world("headings");
    // The group's folder is the library's own `Work` folder, and `b.md` sits in the wrong one.
    let text = "# Work\n\nhome: Work\n\n## Tokyo\n\n- [A](Work/Tokyo/a.md)\n\n## Food\n\n- [B](Work/b.md)\n";
    put(&w.file, text);
    let plan = group_plan(&w);
    assert_eq!(plan.start, Start::Headings);
    assert_eq!(plan.rows.len(), 1, "a.md is in Work/Tokyo already");
    assert_eq!(plan.rows[0].from, w.library.join("Work/b.md"));
    assert_eq!(plan.rows[0].to, w.library.join("Work/Food/b.md"));
    assert!(plan.rows[0].why.contains("Food"), "{}", plan.rows[0].why);
}

#[test]
fn a_group_with_no_folder_has_no_plan() {
    let w = world("nohome");
    put(&w.file, "# Work\n\n## Tokyo\n\n- [A](Work/Tokyo/a.md)\n");
    let plan = group_plan(&w);
    assert!(
        plan.blocked
            .as_deref()
            .is_some_and(|b| b.contains("Set the group's folder"))
    );
    assert!(plan.rows.is_empty());
}

#[test]
fn a_folder_that_is_the_library_or_holds_it_has_no_plan() {
    let w = world("homelib");
    put(
        &w.file,
        &format!(
            "# Work\n\nhome: {}\n\n- [A](Work/Tokyo/a.md)\n",
            slashes(&w.library)
        ),
    );
    assert!(group_plan(&w).blocked.is_some());
    put(
        &w.file,
        &format!(
            "# Work\n\nhome: {}\n\n- [A](Work/Tokyo/a.md)\n",
            slashes(&w.dir)
        ),
    );
    assert!(
        group_plan(&w).blocked.is_some(),
        "a folder that holds the library"
    );
}

#[test]
fn a_taken_name_reads_there_is_already_a_file_and_comes_unticked_and_cannot_be_ticked() {
    let w = world("taken");
    put(&w.work.join("Tokyo/a.md"), "# Another A\n");
    let mut plan = group_plan(&w);
    assert_eq!(plan.rows[0].verdict, Verdict::Taken);
    assert_eq!(
        plan.rows[0].verdict.text(),
        "there is already a file called this"
    );
    assert!(!plan.rows[0].ticked);
    plan.set_ticked(0, true);
    assert!(!plan.rows[0].ticked, "a taken name is never ticked");
    plan.tick_all();
    assert!(!plan.rows[0].ticked && plan.rows[1].ticked);
    assert_eq!(
        plan.request().rows.len(),
        1,
        "only the free one is asked for"
    );
    // Never resolved with a number.
    assert!(!w.work.join("Tokyo/a 2.md").exists());
}

#[test]
fn two_notes_with_one_file_name_going_to_one_place_are_not_both_ticked() {
    let w = world("twice");
    put(&w.library.join("Work/Tokyo/x.md"), "# X1\n");
    put(&w.library.join("Work/Other/x.md"), "# X2\n");
    put(
        &w.file,
        &format!(
            "# Work\n\nhome: {}\n\n## Tokyo\n\n- [X1](Work/Tokyo/x.md)\n- [X2](Work/Other/x.md)\n",
            slashes(&w.work)
        ),
    );
    let plan = group_plan(&w);
    assert_eq!(plan.rows[0].verdict, Verdict::Ready);
    assert_eq!(
        plan.rows[1].verdict,
        Verdict::Taken,
        "an earlier row takes the name"
    );
}

#[test]
fn names_that_differ_only_in_case_collide_where_the_disk_folds_case() {
    let w = world("case");
    put(&w.library.join("Work/Tokyo/X.md"), "# X1\n");
    put(&w.library.join("Work/Other/x.md"), "# X2\n");
    put(
        &w.file,
        &format!(
            "# Work\n\nhome: {}\n\n## Tokyo\n\n- [X1](Work/Tokyo/X.md)\n- [X2](Work/Other/x.md)\n",
            slashes(&w.work)
        ),
    );
    let plan = group_plan(&w);
    let second = &plan.rows[1].verdict;
    if crate::paths::NAMES_IGNORE_CASE {
        assert_eq!(*second, Verdict::Taken);
    } else {
        // `x.md` is in `Other`, so its target section is Tokyo's: another name.
        assert_eq!(*second, Verdict::Ready);
    }
}

#[test]
fn a_note_outside_the_librarys_own_area_comes_unticked_and_says_where_it_lives() {
    let w = world("outside");
    let elsewhere = w.dir.join("Documents");
    put(&elsewhere.join("plan.md"), "# Plan\n");
    put(
        &w.file,
        &format!(
            "# Work\n\nhome: {}\n\n- [Plan]({})\n- [B](Work/b.md)\n",
            slashes(&w.work),
            slashes(&elsewhere.join("plan.md"))
        ),
    );
    let mut plan = group_plan(&w);
    let row = &plan.rows[0];
    assert!(row.outside && !row.ticked && !row.verdict.blocked());
    let said = row.verdict.text();
    assert!(
        said.contains("Documents") && said.contains("outside the library"),
        "{said}"
    );
    plan.tick_all();
    assert!(
        !plan.rows[0].ticked,
        "tick all does not take a file kept elsewhere"
    );
    plan.set_ticked(0, true);
    assert!(plan.rows[0].ticked, "the owner can tick it");
}

#[test]
fn a_symlink_a_missing_file_and_a_list_over_the_limit_are_blocked_not_moved() {
    let w = world("blocked");
    std::fs::remove_file(w.library.join("Work/b.md")).expect("removed");
    let plan = group_plan(&w);
    assert_eq!(plan.rows.len(), 1);
    assert_eq!(
        plan.missing, 1,
        "a note that is not on disk is counted, not a row"
    );
    let long = "n".repeat(PATH_MAX_CHARS);
    let mut g = group_of(&w);
    g.entries[0].path = w.library.join("Work/Tokyo/a.md");
    g.home = Some(w.work.join(&long));
    let plan = plan_group(&w.library, &g);
    assert!(matches!(plan.rows[0].verdict, Verdict::TooLong(n) if n > PATH_MAX_CHARS));
    assert!(!plan.rows[0].ticked);
}

// ---- a write -----------------------------------------------------------------------------------

#[test]
fn a_move_renames_the_files_rewrites_the_lines_and_writes_the_record_first() {
    let w = world("write");
    let plan = group_plan(&w);
    let mut files = flaky();
    files.record_dir = Some(w.library.join(runs::RUNS_DIR));
    let mut g = gate();
    let report = do_write(&plan.request(), &mut g, &mut files);
    assert_eq!(report.start_error, None);
    assert!(
        report.failed.is_empty() && report.rolled_back.is_none(),
        "{report:?}"
    );
    // The files are where the headings put them, byte for byte, and gone from where they were.
    assert_eq!(text(&w.work.join("Tokyo/a.md")), "# A\n");
    assert_eq!(text(&w.work.join("Food/b.md")), "# B\n");
    assert!(!w.library.join("Work/Tokyo/a.md").exists());
    // The lines lead there: the folder is outside the library, so the path is whole.
    let after = text(&w.file);
    assert!(
        after.contains(&format!("- [A]({})", slashes(&w.work.join("Tokyo/a.md")))),
        "{after}"
    );
    assert!(
        after.contains("## Tokyo") && after.contains("home: "),
        "{after}"
    );
    let read = library::read(&w.library);
    assert!(
        read.groups[0].entries.iter().all(|e| !e.missing),
        "no link is left dangling"
    );
    // The folders the move emptied are gone; the library folder itself is not.
    assert!(!w.library.join("Work").exists(), "the empty folders went");
    assert!(w.library.is_dir());
    // The record came first (it existed when the first file moved) and says what happened.
    assert_eq!(files.record_seen.first(), Some(&true));
    assert_eq!(
        files.record_done.first(),
        Some(&2),
        "the record named both files before the first one moved, so a run that dies half-way leaves nothing unnamed"
    );
    let path = report.record_path.clone().expect("a record");
    assert!(
        path.to_string_lossy()
            .ends_with("2027-01-15T08-00-00Z-move.json")
    );
    let record = runs::load(&path, &w.library).expect("it reads");
    assert_eq!(record.kind, Kind::Move);
    assert_eq!(record.state, State::Done);
    let m = record.moved.expect("the move");
    assert!(m.files.iter().all(|f| f.done && !f.sha256.is_empty()));
    assert_eq!(m.changes.len(), 2);
    assert_eq!(
        m.emptied.len(),
        2,
        "Work/Tokyo and Work, and nothing above the library"
    );
    assert!(path.with_extension("done").is_file());
}

#[test]
fn a_folder_that_holds_anything_else_is_left() {
    let w = world("holds");
    put(&w.library.join("Work/Tokyo/photo.png"), "not a note");
    let plan = group_plan(&w);
    let report = do_write(&plan.request(), &mut gate(), &mut flaky());
    assert!(report.failed.is_empty());
    assert!(
        w.library.join("Work/Tokyo/photo.png").is_file(),
        "the picture stays"
    );
    assert!(w.library.join("Work/Tokyo").is_dir(), "so does its folder");
    assert!(!w.library.join("Work/b.md").exists());
}

#[test]
fn a_file_that_appears_at_the_destination_before_the_rename_is_never_replaced() {
    let w = world("race");
    let plan = group_plan(&w);
    let mut files = flaky();
    files.race = Some(("a.md".to_string(), "# The owner's own\n".to_string()));
    let report = do_write(&plan.request(), &mut gate(), &mut files);
    assert_eq!(report.failed.len(), 1, "{report:?}");
    assert_eq!(
        text(&w.work.join("Tokyo/a.md")),
        "# The owner's own\n",
        "never replaced"
    );
    assert_eq!(
        text(&w.library.join("Work/Tokyo/a.md")),
        "# A\n",
        "the note is where it was"
    );
    // The note that did not move keeps its line; the one that did moved with its line.
    let after = text(&w.file);
    assert!(after.contains("(Work/Tokyo/a.md)"), "{after}");
    assert!(
        after.contains(&slashes(&w.work.join("Food/b.md"))),
        "{after}"
    );
}

#[test]
fn nothing_is_overwritten_by_a_request_that_names_a_taken_name() {
    let w = world("forced");
    put(&w.work.join("Tokyo/a.md"), "# Another A\n");
    let mut plan = group_plan(&w);
    plan.rows[0].verdict = Verdict::Ready;
    plan.rows[0].ticked = true;
    plan.rows[0].sha256 = crate::update::sha256_hex(b"# A\n");
    let report = do_write(&plan.request(), &mut gate(), &mut flaky());
    let why = report
        .start_error
        .expect("refused before the first file moves");
    assert!(why.contains("there is already a file called this"), "{why}");
    assert_eq!(text(&w.work.join("Tokyo/a.md")), "# Another A\n");
    assert_eq!(text(&w.library.join("Work/Tokyo/a.md")), "# A\n");
    assert_eq!(text(&w.file), w.original);
    assert!(records(&w.library).is_empty(), "no record: nothing started");
}

#[test]
fn a_library_file_open_with_unsaved_changes_refuses_the_whole_move_before_it_starts() {
    let w = world("open");
    let plan = group_plan(&w);
    let mut g = gate();
    g.open = vec![w.file.clone()];
    let report = do_write(&plan.request(), &mut g, &mut flaky());
    let why = report.start_error.expect("refused");
    assert!(
        why.contains("Work.md") && why.contains("not saved"),
        "{why}"
    );
    assert!(w.library.join("Work/Tokyo/a.md").is_file() && w.library.join("Work/b.md").is_file());
    assert!(!w.work.exists(), "not even the folder");
    assert_eq!(text(&w.file), w.original);
    assert!(records(&w.library).is_empty());
}

#[test]
fn the_first_listing_after_a_bom_is_moved_and_keeps_its_encoding() {
    let w = world("bom-first-listing");
    let req = group_plan(&w).request();
    let extra = w.library.join("First.md");
    put(&extra, "\u{feff}- [First](Work/Tokyo/a.md)\r\n");
    let report = do_write(&req, &mut gate(), &mut flaky());
    assert!(report.closed && report.rolled_back.is_none(), "{report:?}");
    let after = text(&extra);
    assert!(
        after.starts_with("\u{feff}- [First](") && after.ends_with("\r\n"),
        "{after:?}"
    );
    assert!(!after.contains("](Work/Tokyo/a.md)"), "{after}");
}

#[test]
fn a_listing_beyond_the_parser_limit_refuses_the_whole_move() {
    let w = world("listing-overflow");
    let req = group_plan(&w).request();
    let extra = w.library.join("Overflow.md");
    put(
        &extra,
        &format!(
            "{}- [Hidden](Work/Tokyo/a.md)\n",
            "- [Other](x.md)\n".repeat(library::MAX_ENTRIES)
        ),
    );
    let report = do_write(&req, &mut gate(), &mut flaky());
    assert!(
        report
            .start_error
            .is_some_and(|e| e.contains("Overflow.md"))
    );
    assert!(w.library.join("Work/Tokyo/a.md").is_file());
    assert!(records(&w.library).is_empty());
}

#[test]
fn a_group_created_during_execution_makes_the_move_put_its_files_back() {
    let w = world("membership");
    let req = group_plan(&w).request();
    let mut disk = flaky();
    disk.new_group_on_rename = Some((
        w.library.join("Meanwhile.md"),
        "- [A](Work/Tokyo/a.md)\n".into(),
    ));
    let report = do_write(&req, &mut gate(), &mut disk);
    assert!(
        report
            .rolled_back
            .is_some_and(|failure| failure.why.contains("group files changed"))
    );
    assert!(w.library.join("Work/Tokyo/a.md").is_file());
    assert_eq!(text(&w.file), w.original);
}

#[test]
fn preflight_can_use_scanned_group_revisions_but_apply_checks_their_bytes() {
    let w = world("checked-scan");
    let req = group_plan(&w).request();
    let group = CheckedGroup::from_bytes(&w.file, w.original.as_bytes()).unwrap();
    let groups = [group];
    put(&w.file, "\u{feff}the group changed after the scan\r\n");
    preflight_with_groups(&req, &mut gate(), &groups).unwrap();
    let refused = write_with_groups(&req, &mut gate(), &mut flaky(), &groups);
    assert!(
        refused
            .start_error
            .is_some_and(|why| why.contains("reviewed group changed"))
    );
    assert!(w.library.join("Work/Tokyo/a.md").is_file());
    assert!(records(&w.library).is_empty());
}

#[test]
fn a_refused_move_intent_checkpoint_leaves_the_planned_file_where_it_was() {
    let w = world("refused-intent");
    let req = group_plan(&w).request();
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(|record| {
            !record.originals.iter().any(|entry| entry.text == "forward")
        }))
    });
    let mut disk = flaky();
    let report = do_write(&req, &mut gate(), &mut disk);
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(report.close_error.is_some(), "{report:?}");
    assert_eq!(disk.renames, 0);
    assert!(w.library.join("Work/Tokyo/a.md").is_file());
}

#[test]
fn undo_recovers_a_moved_group_rewritten_after_its_intent_but_before_its_checkpoint() {
    let (_dir, old, new) = old_library("rewrite-interruption");
    let req = plan_library(&old, &new).request();
    let group = new.join("Work.md");
    let old_text = text(&old.join("Work.md"));
    let watched = group.clone();
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |record| {
            !record.originals.iter().any(|step| {
                same_path(&step.path, &watched)
                    && step.text == "forward-edit"
                    && step.sha256 != step.written
                    && runs::digest_of(&watched).as_ref() == Some(&step.written)
            })
        }))
    });
    let stopped = do_write(&req, &mut gate(), &mut flaky());
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(stopped.close_error.is_some(), "{stopped:?}");
    let path = stopped.record_path.unwrap();
    let recorded = runs::load(&path, &new).unwrap();
    let step = move_progress(&recorded, &group, "forward-edit").unwrap();
    assert_ne!(step.sha256, step.written);
    assert_eq!(
        runs::digest_of(&group).as_deref(),
        Some(step.written.as_str())
    );
    let back = undo(&path, &recorded, &new, &mut gate(), &mut flaky());
    assert!(
        back.closed && back.start_error.is_none() && back.rolled_back.is_none(),
        "{back:?}"
    );
    assert_eq!(text(&old.join("Work.md")), old_text);
    assert!(!group.exists());
}

#[test]
fn a_second_undo_finishes_after_the_first_returns_one_file_before_a_checkpoint_failure() {
    let w = world("undo-interrupted");
    let req = group_plan(&w).request();
    let (path, record) = {
        let report = do_write(&req, &mut gate(), &mut flaky());
        (report.record_path.unwrap(), report.record.unwrap())
    };
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(|record| {
            !record
                .originals
                .iter()
                .any(|step| step.text == "reverse-renamed")
        }))
    });
    let stopped = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(stopped.close_error.is_some(), "{stopped:?}");
    let pending = runs::load(&path, &w.library).unwrap();
    assert_eq!(pending.state, State::UndoPending);
    assert_eq!(
        pending
            .originals
            .iter()
            .filter(|step| step.text == "reverse")
            .count(),
        1
    );
    let finished = undo(&path, &pending, &w.library, &mut gate(), &mut flaky());
    assert!(
        finished.closed && finished.rolled_back.is_none(),
        "{finished:?}"
    );
    assert_eq!(text(&w.file), w.original);
    assert_eq!(text(&w.library.join("Work/Tokyo/a.md")), "# A\n");
    assert_eq!(text(&w.library.join("Work/b.md")), "# B\n");
    assert_eq!(runs::load(&path, &w.library).unwrap().state, State::Undone);
}

#[test]
fn the_first_undo_checkpoint_remembers_a_forward_row_that_never_started() {
    let w = world("untouched-forward-row");
    let later = w.work.join("Food/b.md");
    let waiting = later.clone();
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |record| {
            move_progress(record, &waiting, "forward").is_none()
        }));
    });
    let stopped = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(stopped.close_error.is_some(), "{stopped:?}");
    let path = stopped.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    assert_eq!(record.state, State::Writing);
    assert!(w.work.join("Tokyo/a.md").is_file() && !later.exists());
    assert_eq!(prepare(&record, &w.library).rows, vec![0]);

    let mut checkpoints = 0;
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |_| {
            checkpoints += 1;
            checkpoints == 1
        }));
    });
    let interrupted = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(interrupted.close_error.is_some(), "{interrupted:?}");
    let pending = runs::load(&path, &w.library).unwrap();
    assert_eq!(pending.state, State::UndoPending);
    assert!(w.work.join("Tokyo/a.md").is_file() && !later.exists());
    let finished = undo(&path, &pending, &w.library, &mut gate(), &mut flaky());
    assert_eq!(finished.state(), Some(State::Undone), "{finished:?}");
    assert_eq!(text(&w.library.join("Work/Tokyo/a.md")), "# A\n");
    assert_eq!(text(&w.library.join("Work/b.md")), "# B\n");
}

#[test]
fn a_persisted_forward_rename_with_a_foreign_home_file_is_not_ignored() {
    let w = world("started-forward-row-with-foreign-home");
    let forward = w.work.join("Tokyo/a.md");
    let waiting = w.work.join("Food/b.md");
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |record| {
            move_progress(record, &waiting, "forward").is_none()
        }));
    });
    let stopped = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(stopped.close_error.is_some());
    let path = stopped.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    assert!(move_progress(&record, &forward, "forward-renamed").is_some());
    assert!(move_progress(&record, &forward, "forward").is_none());
    let home = w.library.join("Work/Tokyo/a.md");
    std::fs::rename(&forward, w.dir.join("moved-away.md")).unwrap();
    put(&home, "A different file at home\n");
    let snapshot = text(&path);
    assert_eq!(prepare(&record, &w.library).gone, vec![forward]);
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert!(back.start_error.is_some(), "{back:?}");
    assert_eq!(back.state(), Some(State::Writing));
    assert_eq!(text(&path), snapshot);
    assert_eq!(text(&home), "A different file at home\n");
}

#[test]
fn undo_returns_proved_files_and_reports_an_unowned_destination_directory() {
    let w = world("unowned-directory");
    let dir = w.work.join("Tokyo");
    let mut disk = flaky();
    disk.unowned_directory = Some(dir.clone());
    let moved = do_write(&group_plan(&w).request(), &mut gate(), &mut disk);
    assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
    let path = moved.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    assert!(record.folders.contains(&dir));
    assert!(recorded_proof(&record, &dir, "forward-folder-made").is_none());
    let owner = crate::files::directory_identity(&dir).unwrap();

    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.state(), Some(State::Undone), "{back:?}");
    assert!(
        back.kept
            .iter()
            .any(|(p, why)| p == &dir && why.contains("no ownership receipt"))
    );
    assert_eq!(crate::files::directory_identity(&dir).unwrap(), owner);
    assert!(!dir.join("a.md").exists());
    assert_eq!(text(&w.library.join("Work/Tokyo/a.md")), "# A\n");
    assert_eq!(text(&w.file), w.original);
}

#[test]
fn a_directory_setup_failure_blocks_every_reverse_transfer() {
    let w = world("reverse-directory-failure");
    let old_b = w.library.join("OriginalB/b.md");
    put(&old_b, "# B\n");
    put(&w.file, &w.original.replace("Work/b.md", "OriginalB/b.md"));
    let moved = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
    let path = moved.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    assert!(!old_b.parent().unwrap().exists());
    let folder = old_b.parent().unwrap().to_path_buf();
    let mut disk = flaky();
    disk.fail_directory = Some(folder.clone());
    let back = undo(&path, &record, &w.library, &mut gate(), &mut disk);
    assert!(
        back.failed.iter().any(|failure| failure.path == folder),
        "{back:?}"
    );
    assert_eq!(disk.renames, 0);
    assert!(w.work.join("Tokyo/a.md").exists() && w.work.join("Food/b.md").exists());
    assert_eq!(back.state(), Some(State::UndoPending), "{back:?}");
}

#[test]
fn an_intent_and_an_identical_empty_copy_do_not_authorize_undo() {
    let w = world("identical-alien-copy");
    let original = w.library.join("Work/Tokyo/a.md");
    let alien = w.work.join("Tokyo/a.md");
    put(&original, "");
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(|record| {
            !record
                .originals
                .iter()
                .any(|step| step.text == "forward-copy-owner")
        }))
    });
    let mut disk = flaky();
    disk.cross = true;
    let stopped = do_write(&group_plan(&w).request(), &mut gate(), &mut disk);
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(stopped.close_error.is_some());
    let path = stopped.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    assert!(move_progress(&record, &alien, "forward").is_some());
    assert!(move_progress(&record, &alien, "forward-copy-owner").is_none());
    put(&alien, "");
    let journal = text(&path);
    let report = undo(&path, &record, &w.library, &mut gate(), &mut disk);
    assert_eq!(report.state(), Some(State::Writing), "{report:?}");
    assert!(report.start_error.is_some());
    assert!(report.kept.iter().any(|(file, _)| same_path(file, &alien)));
    assert!(original.exists() && alien.exists());
    assert_eq!(text(&path), journal);
}

#[test]
fn cleanup_rechecks_both_copies_after_the_checkpoint() {
    for remove_survivor in [false, true] {
        let w = world(if remove_survivor {
            "survivor-vanished"
        } else {
            "source-replaced"
        });
        let original = w.library.join("Work/Tokyo/a.md");
        let copy = w.work.join("Tokyo/a.md");
        let cleanup = copy.clone();
        let source = original.clone();
        let replaced = original.with_extension("saved");
        let displaced = replaced.clone();
        MOVE_CHECKPOINT.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move |record| {
                if move_progress(record, &cleanup, "forward-cleanup").is_some()
                    && cleanup.exists()
                    && !displaced.exists()
                {
                    if remove_survivor {
                        std::fs::remove_file(&cleanup).unwrap();
                    } else {
                        std::fs::rename(&source, &displaced).unwrap();
                        put(&source, "# A\n");
                    }
                }
                true
            }))
        });
        let mut disk = flaky();
        disk.cross = true;
        let report = do_write(&group_plan(&w).request(), &mut gate(), &mut disk);
        MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
        assert!(
            report
                .leftovers
                .iter()
                .any(|f| same_path(&f.path, &original))
        );
        assert_eq!(text(&original), "# A\n");
        assert_eq!(copy.exists(), !remove_survivor);
        assert_eq!(replaced.exists(), !remove_survivor);
        assert_eq!(report.state(), Some(State::LinksPending));
    }
}

#[test]
fn cleanup_requires_a_sync_of_the_surviving_copys_directory() {
    let w = world("copy-directory-sync");
    let original = w.library.join("Work/Tokyo/a.md");
    let copy = w.work.join("Tokyo/a.md");
    let watched = copy.clone();
    let enclosing = copy.parent().unwrap().to_path_buf();
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |record| {
            if move_progress(record, &watched, "forward-cleanup").is_some() {
                crate::files::FAIL_MOVE_DIR_SYNC
                    .with(|slot| *slot.borrow_mut() = Some(enclosing.clone()));
            }
            true
        }));
    });
    let mut disk = flaky();
    disk.cross = true;
    let report = do_write(&group_plan(&w).request(), &mut gate(), &mut disk);
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = None);
    assert!(original.exists() && copy.exists());
    assert!(report.leftovers.iter().any(
        |failure| failure.path == original && failure.why.contains("Could not sync directory")
    ));
    assert_eq!(report.state(), Some(State::LinksPending));
}

#[test]
fn a_new_library_parent_sync_failure_stops_move_setup_before_transfer() {
    let (dir, old, _) = old_library("new-library-sync");
    let new = dir.join("New Parent/New Library");
    let original = old.join("Work/a.md");
    let copy = new.join("Work/a.md");
    crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = Some(dir));
    let mut disk = flaky();
    disk.cross = true;
    let report = do_write(&plan_library(&old, &new).request(), &mut gate(), &mut disk);
    crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = None);
    assert_eq!(text(&original), "# A\n");
    assert!(!copy.exists());
    assert!(report.record_path.is_none());
    assert!(
        report
            .start_error
            .is_some_and(|why| why.contains("Could not sync directory"))
    );
    assert_eq!(disk.renames, 0);
}

#[test]
fn copy_retirement_does_not_open_an_established_destination_ancestor() {
    let (dir, old, _) = old_library("copy-search-only-ancestor");
    let new = dir.join("New Parent/New Library");
    let copy = new.join("Work/a.md");
    let watched = copy.clone();
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |record| {
            if move_progress(record, &watched, "forward-cleanup").is_some() {
                crate::files::FAIL_MOVE_DIR_SYNC
                    .with(|slot| *slot.borrow_mut() = Some(dir.clone()));
            }
            true
        }));
    });
    let mut disk = flaky();
    disk.cross = true;
    let report = do_write(&plan_library(&old, &new).request(), &mut gate(), &mut disk);
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = None);
    assert_eq!(report.state(), Some(State::Done), "{report:?}");
    assert!(!old.join("Work/a.md").exists());
    assert_eq!(text(&copy), "# A\n");
}

#[test]
fn a_checkpoint_directory_sync_failure_stops_before_the_next_transfer() {
    let w = world("checkpoint-directory-sync");
    let run_dir = w.library.join(runs::RUNS_DIR);
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |record| {
            if record.originals.iter().any(|step| step.text == "forward") {
                crate::files::FAIL_MOVE_DIR_SYNC
                    .with(|slot| *slot.borrow_mut() = Some(run_dir.clone()));
            }
            true
        }));
    });
    let mut disk = flaky();
    let report = do_write(&group_plan(&w).request(), &mut gate(), &mut disk);
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = None);
    assert_eq!(disk.renames, 0);
    assert!(
        report
            .close_error
            .is_some_and(|why| why.contains("Could not sync directory"))
    );
    assert!(w.library.join("Work/Tokyo/a.md").exists() && !w.work.join("Tokyo/a.md").exists());
}

#[test]
fn publishing_the_first_journal_skips_preexisting_ancestors() {
    let w = world("journal-existing-ancestors");
    std::fs::create_dir_all(w.work.join("Tokyo")).unwrap();
    std::fs::create_dir_all(w.work.join("Food")).unwrap();
    crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = Some(w.dir.clone()));
    let moved = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = None);
    assert_eq!(moved.state(), Some(State::Done), "{:?}", moved.start_error);
}

#[test]
fn a_post_publication_sync_error_reports_its_journal_and_retry_creates_no_extra_record() {
    let w = world("journal-published-sync-error");
    let request = group_plan(&w).request();
    runs::MOVE_RECORD_PUBLISHED.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(|path| {
            let parent = path.parent().unwrap().to_path_buf();
            crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = Some(parent));
        }));
    });
    let mut disk = flaky();
    let first = do_write(&request, &mut gate(), &mut disk);
    let retry = do_write(&request, &mut gate(), &mut disk);
    crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = None);
    assert_eq!(first.state(), Some(State::Writing));
    let path = first.record_path.unwrap();
    assert!(path.exists());
    assert!(
        first
            .start_error
            .is_some_and(|why| why.contains("Could not sync directory"))
    );
    assert!(retry.record_path.is_none());
    assert_eq!(records(&w.library), vec![path]);
    assert_eq!(disk.renames, 0);
}

#[test]
fn retry_requires_the_new_runs_directory_entry_to_be_synced() {
    let w = world("runs-entry-sync-retry");
    drop(library::LibraryLock::try_acquire(&w.library).unwrap());
    let request = group_plan(&w).request();
    crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = Some(w.library.clone()));
    let mut disk = flaky();
    let first = do_write(&request, &mut gate(), &mut disk);
    assert!(w.library.join(runs::RUNS_DIR).is_dir());
    let retry = do_write(&request, &mut gate(), &mut disk);
    crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = None);
    for result in [first, retry] {
        assert!(
            result
                .start_error
                .is_some_and(|why| why.contains("Could not sync directory"))
        );
        assert!(result.record_path.is_none());
    }
    assert_eq!(disk.renames, 0);
    assert!(records(&w.library).is_empty());
    let ready = do_write(&request, &mut gate(), &mut disk);
    assert_eq!(ready.state(), Some(State::Done), "{ready:?}");
}

#[test]
fn preflight_refuses_a_source_that_is_now_outside_the_reviewed_roots() {
    let w = world("source-containment");
    let mut request = group_plan(&w).request();
    let foreign = w.dir.join("work-archive/a.md");
    put(&foreign, "# A\n");
    request.rows[0].from = foreign.clone();
    assert!(!request.rows[0].outside);
    let mut disk = flaky();
    let refused = do_write(&request, &mut gate(), &mut disk);
    assert!(
        refused
            .start_error
            .is_some_and(|why| why.contains("outside the move's source folders"))
    );
    assert!(refused.record_path.is_none() && foreign.exists());
    assert_eq!(disk.renames, 0);
}

#[cfg(target_os = "linux")]
#[test]
fn group_planning_classifies_a_case_distinct_source_as_an_explicit_import() {
    let w = world("case-distinct-source");
    let home = w.dir.join("Work");
    let sibling = w.dir.join("work/archive/a.md");
    std::fs::create_dir(&home).unwrap();
    put(&sibling, "# A\n");
    put(
        &w.file,
        &format!(
            "# Work\n\nhome: {}\n\n- [A](<{}>)\n",
            slashes(&home),
            slashes(&sibling)
        ),
    );
    let plan = group_plan(&w);
    let row = plan.rows.first().unwrap();
    assert!(row.outside && !row.ticked);
}

#[cfg(windows)]
#[test]
fn a_resolved_move_parent_cannot_enter_a_case_distinct_sibling_root() {
    let dir = scratch("case-distinct-move-root");
    let sibling = dir.join("library");
    std::fs::create_dir(&sibling).unwrap();
    let resolved = crate::paths::canonical_parent_join(&sibling).unwrap();
    let root = resolved.with_file_name("Library");
    let destination = sibling.join("notes/a.md");
    let parent = move_parent(&destination).unwrap();
    assert!(destination_parent(&destination, parent.clone(), &root, None).is_err());
    assert!(!move_parent_inside(
        &resolved.join("notes"),
        &root,
        Some(&root.join("work"))
    ));
    assert!(destination_parent(&destination, parent, &root, Some(&resolved)).is_ok());
}

#[test]
fn a_case_only_directory_move_is_refused_before_creating_the_journal() {
    let w = world("case-only-directory-move");
    let mut req = group_plan(&w).request();
    req.rows.truncate(1);
    let from = w.work.join("food/a.md");
    put(&from, "# A\n");
    req.rows[0].from = from.clone();
    req.rows[0].to = w.work.join("Food/a.md");
    let mut disk = flaky();
    let report = do_write(&req, &mut gate(), &mut disk);
    assert!(
        report
            .start_error
            .as_deref()
            .is_some_and(|why| why.contains("file paths that differ only in letter case")),
        "{report:?}"
    );
    assert_eq!(disk.renames, 0);
    assert!(records(&w.library).is_empty());
    assert_eq!(text(&from), "# A\n");
}

#[test]
fn case_only_library_roots_are_refused_before_locking_either_root() {
    let dir = scratch("case-only-library-roots");
    let from = dir.join("Notes");
    let to = dir.join("notes");
    put(&from.join("Group.md"), "# Group\n");
    let err = lock_move_libraries(&to, Some(&from)).unwrap_err();
    assert!(
        err.to_string()
            .contains("library folders that differ only in letter case")
    );
    assert!(!from.join(".library.lock").exists() && !to.join(".library.lock").exists());

    let w = world("request-case-only-library-roots");
    let mut req = group_plan(&w).request();
    req.start = Start::Library;
    req.group = None;
    req.library = to;
    req.from_library = Some(from);
    let report = do_write(&req, &mut gate(), &mut flaky());
    assert!(
        report
            .start_error
            .as_deref()
            .is_some_and(|why| why.contains("library folders that differ only in letter case")),
        "{report:?}"
    );
    assert!(report.record_path.is_none());
}

#[test]
fn undo_preserves_the_relative_links_of_a_group_that_was_never_rewritten() {
    let (_dir, old, new) = old_library("before-forward-edit");
    let group = old.join("Work.md");
    let original = format!("{}\n- [Kept](Work/kept.md)\n", text(&group));
    put(&group, &original);
    put(&old.join("Work/kept.md"), "# Kept\n");
    let mut req = plan_library(&old, &new).request();
    req.rows.retain(|row| !row.from.ends_with("kept.md"));
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(|record| {
            !record
                .originals
                .iter()
                .any(|step| step.text == "forward-edit")
        }))
    });
    let stopped = do_write(&req, &mut gate(), &mut flaky());
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(stopped.close_error.is_some());
    assert_eq!(text(&new.join("Work.md")), original);
    let path = stopped.record_path.unwrap();
    let record = runs::load(&path, &new).unwrap();
    let back = undo(&path, &record, &new, &mut gate(), &mut flaky());
    assert_eq!(back.state(), Some(State::Undone), "{back:?}");
    assert_eq!(text(&old.join("Work.md")), original);
    assert_eq!(text(&old.join("Work/kept.md")), "# Kept\n");
}

#[test]
fn interrupted_reverse_copy_rewrites_a_returning_group_once() {
    let (_dir, old, new) = old_library("reverse-group-copy");
    let original = text(&old.join("Work.md"));
    let report = do_write(
        &plan_library(&old, &new).request(),
        &mut gate(),
        &mut flaky(),
    );
    let path = report.record_path.unwrap();
    let record = report.record.unwrap();
    let watched = old.join("Work.md");
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |record| {
            move_progress(record, &watched, "reverse-copied").is_none()
        }))
    });
    let mut disk = flaky();
    disk.cross = true;
    let stopped = undo(&path, &record, &new, &mut gate(), &mut disk);
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(stopped.close_error.is_some());
    assert!(old.join("Work.md").exists() && new.join("Work.md").exists());
    let record = runs::load(&path, &new).unwrap();
    let mut gate = gate();
    let completed = undo(&path, &record, &new, &mut gate, &mut disk);
    assert_eq!(completed.state(), Some(State::Undone), "{completed:?}");
    assert_eq!(gate.edits, 1);
    assert_eq!(text(&old.join("Work.md")), original);
    assert!(!new.join("Work.md").exists());
}

#[test]
fn a_move_that_cannot_reserve_reverse_progress_refuses_before_any_transfer() {
    let w = world("move-record-cap");
    let mut req = group_plan(&w).request();
    req.label = "a".repeat(runs::MOVE_RECORD_MAX as usize - 4096);
    let mut disk = flaky();
    let report = do_write(&req, &mut gate(), &mut disk);
    assert!(
        report
            .start_error
            .is_some_and(|error| error.contains("Undo checkpoints"))
    );
    assert_eq!(disk.renames, 0);
    assert!(records(&w.library).is_empty());
    assert!(w.library.join("Work/Tokyo/a.md").exists());
}

#[test]
fn a_full_group_can_reserve_checkpoints_and_reload_one_larger_than_four_mib() {
    let w = world("full-group-journal-budget");
    let mut group = format!("# Work\n\nhome: {}\n\n", slashes(&w.work));
    for i in 0..2_000 {
        let name = format!("note-{i:04}.md");
        put(&w.library.join("Work").join(&name), "# Note\n");
        group.push_str(&format!("- [Note {i}](Work/{name})\n"));
    }
    put(&w.file, &group);
    std::fs::create_dir_all(&w.work).unwrap();
    let req = group_plan(&w).request();
    assert_eq!(req.rows.len(), 2_000);
    crate::files::MOVE_ADMISSION_SCOPE
        .with(|slot| *slot.borrow_mut() = Some("full-group-journal-budget".into()));
    // Exercise the write's real reservation, then stop before transferring 2,000 rows.
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = Some(Box::new(|_| false)));
    let mut disk = flaky();
    let stopped = do_write(&req, &mut gate(), &mut disk);
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    crate::files::MOVE_ADMISSION_SCOPE.with(|slot| *slot.borrow_mut() = None);
    assert!(
        stopped.close_error.is_some() && stopped.record_path.is_some(),
        "{stopped:?}"
    );
    assert_eq!(disk.renames, 0);
    let path = stopped.record_path.unwrap();
    let (mut record, revision) = runs::load_with_revision(&path, &w.library).unwrap();
    assert_eq!(record.moved.as_ref().unwrap().files.len(), 2_000);
    // Exercise both the shared close limit and the reader without doing thousands of syncs.
    record.instruction = "a".repeat(runs::RECORD_MAX as usize);
    let next = record
        .close_if_revision(&path, &w.library, &revision)
        .unwrap();
    assert!(std::fs::metadata(&path).unwrap().len() > runs::RECORD_MAX);
    let (saved, read_back) = runs::load_with_revision(&path, &w.library).unwrap();
    assert_eq!(next, read_back);
    assert_eq!(saved, record);
    assert_eq!(runs::standing(&saved), runs::Standing::Signed);
}

#[test]
fn final_membership_refusal_can_roll_back_only_the_proved_transfers() {
    let w = world("final-membership");
    let late = w.library.join("Late.md");
    let old = w.library.join("Work/Tokyo/a.md");
    let at = w.work.join("Tokyo/a.md");
    let changed = at.clone();
    BEFORE_FINAL_MOVE_MEMBERSHIP.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            put(&late, "# Late\n");
            put(&changed, "# Edited meanwhile\n");
        }))
    });
    let report = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    assert!(report.rolled_back.is_some());
    assert!(
        report
            .not_put_back
            .iter()
            .any(|failure| same_path(&failure.path, &at))
    );
    assert!(!old.exists());
    let record = report.record.unwrap();
    assert!(record.originals.iter().any(|step| step.text == "conflict"));
    let row = record
        .moved
        .unwrap()
        .files
        .into_iter()
        .find(|row| same_path(&row.to, &at))
        .unwrap();
    assert_ne!(row.sha256, runs::digest_of(&at).unwrap());
}

#[test]
fn legacy_expected_exact_compares_the_raw_bom() {
    let base = Path::new(".");
    let text = "\u{feff}# Group\n";
    let mut expect = Expected {
        entries: Vec::new(),
        home: None,
        exact: Some(text.into()),
    };
    assert_eq!(apply_edits(text, &[], &expect, base).unwrap(), text);
    expect.exact = Some("# Group\n".into());
    assert!(apply_edits(text, &[], &expect, base).is_err());
    assert_eq!(
        apply_edits_body("# Group\n", &[], &expect, base).unwrap(),
        "# Group\n"
    );
}

#[test]
fn ownership_journals_use_a_version_the_previous_reader_skips() {
    let w = world("new-move-version");
    let report = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    let path = report.record_path.unwrap();
    let raw = text(&path);
    let json = runs::parse_json(&raw).unwrap();
    let version = json.get("version").unwrap().uint().unwrap();
    // The reader at 669c29a9 refused all versions above one except parts at two.
    let old_reader_accepts = version <= 1
        || (version == 2 && json.get("kind").and_then(|kind| kind.str()) == Some("parts"));
    assert!(!old_reader_accepts);
    assert_eq!(version, u64::from(runs::RECORD_VERSION_MOVE_OWNERS));
    assert!(runs::load(&path, &w.library).is_some());
}

#[test]
fn a_missing_signing_key_refuses_the_move_before_any_transfer() {
    let w = world("missing-move-key");
    let mut disk = flaky();
    let report =
        runs::with_no_run_key(|| do_write(&group_plan(&w).request(), &mut gate(), &mut disk));
    assert!(
        report
            .start_error
            .is_some_and(|error| error.contains("signed move"))
    );
    assert!(records(&w.library).is_empty());
    assert_eq!(disk.renames, 0);
}

#[test]
fn move_undo_uses_the_exact_reviewed_bytes_instead_of_a_fresh_token() {
    let w = world("move-reviewed-token");
    let report = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    let path = report.record_path.unwrap();
    let (record, revision) = runs::load_with_revision(&path, &w.library).unwrap();
    let canonical = record.to_json(&w.library);
    let new = runs::sign_test_run(&canonical.replacen("{\n", "{\n\n", 1));
    put(&path, &new);
    let (same, latest) = runs::load_with_revision(&path, &w.library).unwrap();
    assert_eq!(same, record);
    assert_ne!(latest, revision);
    let refused = undo_with_revision(
        &path,
        &record,
        &revision,
        &w.library,
        &mut gate(),
        &mut flaky(),
        GateLocking::Toolkit,
    );
    assert!(refused.start_error.is_some());
    assert_eq!(text(&path), new);
    assert!(w.work.join("Tokyo/a.md").is_file());
}

#[test]
fn a_history_with_an_active_lock_or_undo_intent_does_not_move() {
    let (_dir, old, new) = old_library("history-lock");
    let previous = old
        .join(runs::RUNS_DIR)
        .join("2026-01-01T00-00-00Z-split.json");
    let req = plan_library(&old, &new).request();
    let mut disk = flaky();
    let lock = runs::RunLock::for_write(&previous).unwrap();
    let active = do_write(&req, &mut gate(), &mut disk);
    assert!(
        active
            .start_error
            .is_some_and(|error| error.contains("Could not lock"))
    );
    drop(lock);
    let intent = previous.with_extension("undo-intent");
    put(&intent, "unfinished undo");
    let pending = do_write(&req, &mut gate(), &mut disk);
    assert!(
        pending
            .start_error
            .is_some_and(|error| error.contains("undo intent"))
    );
    assert_eq!(disk.renames, 0);
    assert!(previous.is_file() && previous.with_extension("done").is_file() && intent.is_file());
}

#[test]
fn the_legacy_move_gate_can_take_its_own_library_lock() {
    struct OwnGate<'a>(&'a Path, TestGate);
    impl MoveGate for OwnGate<'_> {
        fn free(&mut self, file: &Path) -> Result<(), String> {
            self.1.free(file)
        }
        fn edit(
            &mut self,
            file: &Path,
            base: &Path,
            edits: &[Edit],
            expect: &Expected,
        ) -> Result<(), String> {
            let _lock =
                library::LibraryLock::try_acquire(self.0).map_err(|error| error.to_string())?;
            self.1.edit(file, base, edits, expect)
        }
    }
    let w = world("legacy-gate-lock");
    let req = group_plan(&w).request();
    let report = do_write(&req, &mut OwnGate(&w.library, gate()), &mut flaky());
    assert_eq!(report.state(), Some(State::Done), "{report:?}");
    assert_eq!(text(&w.work.join("Tokyo/a.md")), "# A\n");
}

#[test]
fn a_same_volume_transfer_rechecks_the_source_after_its_intent() {
    let w = world("same-volume-source");
    let source = w.library.join("Work/Tokyo/a.md");
    let saved = source.with_extension("saved");
    let target = w.work.join("Tokyo/a.md");
    let source_for_hook = source.clone();
    let saved_for_hook = saved.clone();
    let target_for_hook = target.clone();
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |record| {
            if move_progress(record, &target_for_hook, "forward").is_some()
                && !saved_for_hook.exists()
            {
                std::fs::rename(&source_for_hook, &saved_for_hook).unwrap();
                put(&source_for_hook, "# A\n");
            }
            true
        }))
    });
    let report = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(
        report
            .failed
            .iter()
            .any(|failure| same_path(&failure.path, &source))
    );
    assert!(!target.exists());
    assert_eq!(text(&source), "# A\n");
    assert_eq!(text(&saved), "# A\n");
}

#[test]
fn the_locked_undo_plan_sees_a_listing_added_while_the_run_lock_is_taken() {
    let w = world("undo-listing-before-lock");
    let report = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    let path = report.record_path.unwrap();
    let record = report.record.unwrap();
    let file = w.work.join("Tokyo/a.md");
    let old = w.library.join("Work/Tokyo/a.md");
    assert!(prepare(&record, &w.library).acts());
    let second = w.library.join("Second.md");
    let line = library::link_line("Reference", &library::tree::link_path(&w.library, &file));
    runs::before_test_run_lock(move || put(&second, &format!("# Another group\n\n{line}\n")));
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert!(
        back.kept.iter().any(|(path, _)| same_path(path, &file)),
        "{back:?}"
    );
    assert!(file.exists() && !old.exists());
}

#[test]
fn a_legacy_gate_cannot_assert_ownership_of_an_unobserved_replacement() {
    struct ForeignGate;
    impl MoveGate for ForeignGate {
        fn free(&mut self, _file: &Path) -> Result<(), String> {
            Ok(())
        }
        fn edit(
            &mut self,
            file: &Path,
            base: &Path,
            edits: &[Edit],
            expect: &Expected,
        ) -> Result<(), String> {
            let replacement = apply_edits(&text(file), edits, expect, base)?;
            let foreign = file.with_extension("external");
            put(&foreign, &replacement);
            std::fs::rename(&foreign, file).map_err(|error| error.to_string())
        }
    }
    let w = world("unobserved-move-edit");
    let report = do_write(&group_plan(&w).request(), &mut ForeignGate, &mut flaky());
    assert_eq!(report.state(), Some(State::LinksPending));
    assert!(
        report
            .not_put_back
            .iter()
            .any(|failure| same_path(&failure.path, &w.file))
    );
    assert!(w.work.join("Tokyo/a.md").is_file());
    let record = report.record.unwrap();
    assert!(move_progress(&record, &w.file, "forward-edit-owner").is_none());
    assert!(move_progress(&record, &w.file, "conflict").is_some());
}

#[test]
fn original_gate_checkpoints_group_publication_before_reacquiring_the_library() {
    struct GateWithWriter {
        gate: TestGate,
        library: PathBuf,
        other_writer: Option<library::LibraryLock>,
    }
    impl MoveGate for GateWithWriter {
        fn free(&mut self, file: &Path) -> Result<(), String> {
            self.gate.free(file)
        }
        fn edit(
            &mut self,
            file: &Path,
            base: &Path,
            edits: &[Edit],
            expect: &Expected,
        ) -> Result<(), String> {
            self.gate.edit(file, base, edits, expect)?;
            self.other_writer = Some(library::LibraryLock::try_acquire(&self.library).unwrap());
            Ok(())
        }
    }
    for returning in [false, true] {
        let w = world("legacy-gate-before-reacquire");
        let req = group_plan(&w).request();
        let mut gate = GateWithWriter {
            gate: TestGate::default(),
            library: w.library.clone(),
            other_writer: None,
        };
        let stopped = if returning {
            let moved = do_write(&req, &mut gate.gate, &mut flaky());
            assert_eq!(moved.state(), Some(State::Done));
            undo(
                &moved.record_path.unwrap(),
                &moved.record.unwrap(),
                &w.library,
                &mut gate,
                &mut flaky(),
            )
        } else {
            do_write(&req, &mut gate, &mut flaky())
        };
        assert!(
            stopped.close_error.is_some() && gate.other_writer.take().is_some(),
            "{stopped:?}"
        );
        let paths = records(&w.library);
        assert_eq!(paths.len(), 1);
        let record = runs::load(&paths[0], &w.library).unwrap();
        let step = if returning {
            "reverse-edit-owner"
        } else {
            "forward-edit-owner"
        };
        assert_eq!(recorded_proof(&record, &w.file, step), Proof::read(&w.file));
        let finished = undo(&paths[0], &record, &w.library, &mut gate.gate, &mut flaky());
        assert_eq!(finished.state(), Some(State::Undone), "{finished:?}");
        assert_eq!(text(&w.file), w.original);
    }
}

#[test]
fn original_gate_keeps_a_group_saved_during_its_publication_checkpoint() {
    struct OriginalGate(TestGate);
    impl MoveGate for OriginalGate {
        fn free(&mut self, file: &Path) -> Result<(), String> {
            self.0.free(file)
        }
        fn edit(
            &mut self,
            file: &Path,
            base: &Path,
            edits: &[Edit],
            expect: &Expected,
        ) -> Result<(), String> {
            self.0.edit(file, base, edits, expect)
        }
    }
    let w = world("legacy-gate-sync-save");
    let saved = w.original.clone() + "\nA paragraph from the sync client.\n";
    let wanted = saved.clone();
    crate::files::BEFORE_CHECKED_PUBLISH.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(move |path| put(path, &saved)));
    });
    let report = do_write(
        &group_plan(&w).request(),
        &mut OriginalGate(gate()),
        &mut flaky(),
    );
    crate::files::BEFORE_CHECKED_PUBLISH.with(|slot| *slot.borrow_mut() = None);
    assert_eq!(text(&w.file), wanted);
    assert!(
        report.rolled_back.is_some() && report.edited.is_empty(),
        "{report:?}"
    );
}

#[test]
fn resumed_undo_can_sync_the_parent_of_an_already_removed_move_folder() {
    let w = world("resumed-undo-cleaned-folder");
    let moved = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    let path = moved.record_path.unwrap();
    let record = moved.record.unwrap();
    MOVE_CHECKPOINT
        .with(|hook| *hook.borrow_mut() = Some(Box::new(|record| record.state != State::Undone)));
    let stopped = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(stopped.close_error.is_some(), "{stopped:?}");
    let removed = w.work.join("Tokyo");
    assert!(!removed.exists());
    // On Windows the test forces the same failure as opening the missing directory on Unix.
    crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = Some(removed));
    let pending = runs::load(&path, &w.library).unwrap();
    let back = undo(&path, &pending, &w.library, &mut gate(), &mut flaky());
    crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = None);
    assert_eq!(back.state(), Some(State::Undone), "{back:?}");
    assert_eq!(text(&w.file), w.original);
}

#[test]
fn a_same_volume_rename_syncs_both_directories_before_its_completion_checkpoint() {
    for sync_source in [true, false] {
        let w = world("rename-sync-before-completion");
        let mut req = group_plan(&w).request();
        req.rows.truncate(1);
        let row = &req.rows[0];
        let to = row.to.clone();
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        let dir = if sync_source {
            row.from.parent()
        } else {
            to.parent()
        }
        .unwrap()
        .to_path_buf();
        crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = Some(dir));
        let stopped = do_write(&req, &mut gate(), &mut flaky());
        crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = None);
        assert!(
            stopped
                .close_error
                .as_deref()
                .is_some_and(|why| why.contains("sync directory")),
            "{stopped:?}"
        );
        let path = stopped.record_path.unwrap();
        let record = runs::load(&path, &w.library).unwrap();
        assert!(move_progress(&record, &to, "forward").is_some());
        assert!(move_progress(&record, &to, "forward-renamed").is_none());
        assert!(to.exists() && !row.from.exists());
        let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
        assert_eq!(back.state(), Some(State::Undone), "{back:?}");
        assert!(row.from.exists() && !to.exists());
    }
}

#[test]
fn move_review_inputs_and_the_disk_adapter_can_be_sent_to_a_worker() {
    fn assert_send<T: Send>() {}
    assert_send::<Request>();
    assert_send::<Record>();
    assert_send::<runs::RecordRevision>();
    assert_send::<CheckedGroup<'static>>();
    assert_send::<Disk>();
}

#[test]
fn a_foreign_group_with_identical_bytes_is_not_rewritten_after_transfer() {
    let (_dir, old, new) = old_library("foreign-transferred-group");
    let at = new.join("Work.md");
    let old_bytes = text(&old.join("Work.md"));
    let saved = at.with_extension("actual");
    let watched = at.clone();
    let retained = saved.clone();
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |record| {
            if move_progress(record, &watched, "forward-renamed").is_some() && !retained.exists() {
                std::fs::rename(&watched, &retained).unwrap();
                put(&watched, &text(&retained));
            }
            true
        }))
    });
    let report = do_write(
        &plan_library(&old, &new).request(),
        &mut gate(),
        &mut flaky(),
    );
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert_eq!(report.state(), Some(State::LinksPending));
    assert_eq!(text(&at), old_bytes);
    assert_eq!(text(&saved), old_bytes);
    assert!(move_progress(&report.record.unwrap(), &at, "conflict").is_some());
}

#[test]
fn a_foreign_note_with_identical_bytes_is_not_rewritten_after_transfer() {
    let w = world("foreign-transferred-note");
    put(
        &w.library.join("Work/Tokyo/a.md"),
        "![Shared](../common.png)\n",
    );
    put(&w.library.join("Work/common.png"), "image");
    put(&w.library.join("Other.md"), "![Shared](Work/common.png)\n");
    let at = w.work.join("Tokyo/a.md");
    let displaced = at.with_extension("actual");
    let watched = at.clone();
    let saved = displaced.clone();
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |record| {
            if move_progress(record, &watched, "forward-renamed").is_some() && !saved.exists() {
                std::fs::rename(&watched, &saved).unwrap();
                put(&watched, &text(&saved));
            }
            true
        }))
    });
    let report = do_write(&carried_plan(&w).request(), &mut gate(), &mut flaky());
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert_eq!(report.state(), Some(State::LinksPending));
    assert!(report.rewritten.is_empty());
    assert_eq!(text(&at), "![Shared](../common.png)\n");
    assert_eq!(text(&displaced), text(&at));
    assert!(move_progress(&report.record.unwrap(), &at, "conflict").is_some());
}

#[test]
fn a_group_whose_edit_proof_changed_refuses_undo_before_any_note_returns() {
    let w = world("changed-group-before-undo");
    let moved = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    let path = moved.record_path.unwrap();
    let record = moved.record.unwrap();
    let journal = text(&path);
    let edited = text(&w.file) + "\n## Unrelated heading\n";
    put(&w.file, &edited);
    let mut files = flaky();
    let revision = runs::load_with_revision(&path, &w.library).unwrap().1;
    let result = undo_with_revision(
        &path,
        &record,
        &revision,
        &w.library,
        &mut gate(),
        &mut files,
        GateLocking::Toolkit,
    );
    assert!(result.start_error.is_some(), "{result:?}");
    assert_eq!(files.renames, 0);
    assert_eq!(text(&w.file), edited);
    assert!(w.work.join("Tokyo/a.md").is_file());
    assert!(!w.library.join("Work/Tokyo/a.md").exists());
    assert_eq!(text(&path), journal);
    assert_eq!(result.state(), Some(State::Done));
}

#[test]
fn original_undo_restores_recorded_lines_and_keeps_an_unrelated_listing_and_paragraph() {
    let w = world("legacy-undo-stationary-addition");
    let moved = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    let path = moved.record_path.unwrap();
    let record = moved.record.unwrap();
    put(&w.library.join("Work/extra.md"), "# Extra\n");
    let added = "\nA paragraph since the move.\n\n- [Extra](Work/extra.md)\n";
    put(&w.file, &(text(&w.file) + added));
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.state(), Some(State::Undone), "{back:?}");
    assert_eq!(text(&w.file), w.original + added);
    assert!(w.library.join("Work/Tokyo/a.md").exists());
    assert!(w.library.join("Work/extra.md").exists());
}

#[test]
fn the_record_reserves_the_padded_first_home_line_after_a_bom() {
    let (_dir, old, new) = old_library("padded-home-budget");
    let file = old.join("Work.md");
    let original = format!(
        "\u{feff}HoME{}: {}\n{}",
        " ".repeat(720_000),
        slashes(&old.join("Work")),
        text(&file).replace("home: Work\n", ""),
    );
    put(&file, &original);
    let mut req = plan_library(&old, &new).request();
    req.label = "a".repeat(runs::MOVE_RECORD_MAX as usize - 670_000);
    let mut disk = flaky();
    let refused = do_write(&req, &mut gate(), &mut disk);
    assert!(
        refused
            .start_error
            .is_some_and(|why| why.contains("Undo checkpoints"))
    );
    assert_eq!(disk.renames, 0);
    assert_eq!(text(&file), original);
    req.label
        .truncate(runs::MOVE_RECORD_MAX as usize - 1_890_000);
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = Some(Box::new(|_| false)));
    let admitted = do_write(&req, &mut gate(), &mut disk);
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(admitted.record_path.is_some() && admitted.close_error.is_some());
    assert_eq!(disk.renames, 0);
    req.label = "the library".into();
    let accepted = do_write(&req, &mut gate(), &mut disk);
    assert_eq!(accepted.state(), Some(State::Done));
    assert!(text(&new.join("Work.md")).contains("home: Work"));
}

#[test]
fn a_gate_writer_that_lists_the_forward_copy_keeps_both_copies() {
    let w = world("gate-late-listing");
    let other = w.library.join("Other.md");
    put(&other, "# Other\n");
    let moved = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    let path = moved.record_path.unwrap();
    let record = moved.record.unwrap();
    let forward = w.work.join("Tokyo/a.md");
    let line = format!(
        "# Other\n\n{}\n",
        library::link_line("A", &library::tree::link_path(&w.library, &forward))
    );
    BEFORE_REVERSE_COPY_CLEANUP.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || put(&other, &line)));
    });
    let mut files = flaky();
    files.cross = true;
    let result = undo(&path, &record, &w.library, &mut gate(), &mut files);
    assert_eq!(result.state(), Some(State::UndoPending));
    assert!(forward.exists() && w.library.join("Work/Tokyo/a.md").exists());
    assert!(
        result
            .leftovers
            .iter()
            .any(|failure| failure.path == forward)
    );
}

#[test]
fn resumed_undo_leaves_a_forward_copy_open_in_a_dirty_tab() {
    let w = world("dirty-resumed-copy");
    let moved = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    let path = moved.record_path.unwrap();
    let record = moved.record.unwrap();
    let forward = w.work.join("Tokyo/a.md");
    let back = w.library.join("Work/Tokyo/a.md");
    let watching = back.clone();
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |record| {
            move_progress(record, &watching, "reverse-copied").is_none()
        }));
    });
    let mut disk = flaky();
    disk.cross = true;
    let interrupted = undo(&path, &record, &w.library, &mut gate(), &mut disk);
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(interrupted.close_error.is_some() && forward.exists() && back.exists());
    let pending = runs::load(&path, &w.library).unwrap();
    let mut gate = gate();
    gate.open.push(forward.clone());
    let mut disk = flaky();
    let refused = undo(&path, &pending, &w.library, &mut gate, &mut disk);
    assert!(
        refused
            .start_error
            .is_some_and(|why| why.contains("not saved"))
    );
    assert_eq!(disk.renames, 0);
    assert!(forward.exists() && back.exists());
}

#[cfg(any(unix, windows))]
fn redirect_test_directory(from: &Path, saved: &Path, destination: &Path) {
    std::fs::rename(from, saved).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(destination, from).unwrap();
    #[cfg(windows)]
    {
        let output = std::process::Command::new("cmd")
            .args(["/D", "/C", "mklink", "/J"])
            .arg(from.to_string_lossy().replace('/', "\\"))
            .arg(destination.to_string_lossy().replace('/', "\\"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }
}

#[cfg(any(unix, windows))]
#[test]
fn a_destination_parent_redirected_after_transfer_intent_is_refused() {
    let w = world("redirected-transfer-parent");
    let target = w.work.join("Tokyo/a.md");
    let outside = w.dir.join("elsewhere");
    std::fs::create_dir(&outside).unwrap();
    let redirect = outside.clone();
    let saved = w.dir.join("saved-dir");
    let mut replaced = false;
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |record| {
            if !replaced && move_progress(record, &target, "forward").is_some() {
                redirect_test_directory(target.parent().unwrap(), &saved, &redirect);
                replaced = true;
            }
            true
        }));
    });
    let report = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(
        report
            .failed
            .iter()
            .any(|failure| failure.why.contains("reserved move parent"))
    );
    assert!(w.library.join("Work/Tokyo/a.md").exists());
    assert!(!outside.join("a.md").exists());
}

#[cfg(any(unix, windows))]
#[test]
fn reservation_refuses_a_parent_redirected_after_the_containment_check() {
    struct RedirectGate {
        gate: TestGate,
        redirect: Option<(PathBuf, PathBuf, PathBuf)>,
    }
    impl MoveGate for RedirectGate {
        fn free(&mut self, path: &Path) -> Result<(), String> {
            if let Some((from, saved, outside)) = self.redirect.take() {
                redirect_test_directory(&from, &saved, &outside);
            }
            self.gate.free(path)
        }

        fn edit(
            &mut self,
            path: &Path,
            base: &Path,
            edits: &[Edit],
            expect: &Expected,
        ) -> Result<(), String> {
            self.gate.edit(path, base, edits, expect)
        }
    }
    let w = world("redirected-preflight-parent");
    let planned = group_plan(&w).request();
    let directory = w.work.join("Tokyo");
    std::fs::create_dir_all(&directory).unwrap();
    let outside = w.dir.join("elsewhere");
    std::fs::create_dir(&outside).unwrap();
    let mut gate = RedirectGate {
        gate: gate(),
        redirect: Some((directory, w.dir.join("prior-dir"), outside.clone())),
    };
    let mut disk = flaky();
    let report = do_write(&planned, &mut gate, &mut disk);
    assert!(
        report
            .start_error
            .is_some_and(|why| why.contains("containment was checked"))
    );
    assert!(report.record_path.is_none() && records(&w.library).is_empty());
    assert_eq!(disk.renames, 0);
    assert!(w.library.join("Work/Tokyo/a.md").exists());
    assert!(!outside.join("a.md").exists());
}

#[cfg(any(unix, windows))]
#[test]
fn a_parent_redirected_at_the_rollback_checkpoint_keeps_the_transferred_file() {
    let w = world("redirected-rollback-parent");
    let to = w.work.join("Tokyo/a.md");
    let target = to.clone();
    let original = w.library.join("Work/Tokyo");
    let outside = w.dir.join("elsewhere");
    std::fs::create_dir(&outside).unwrap();
    let redirect = outside.clone();
    let saved = w.dir.join("saved-dir");
    let mut replaced = false;
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |record| {
            if !replaced && move_progress(record, &target, "forward-rollback-return").is_some() {
                redirect_test_directory(&original, &saved, &redirect);
                replaced = true;
            }
            true
        }));
    });
    let mut gate = gate();
    gate.fail_edit = Some(1);
    let report = do_write(&group_plan(&w).request(), &mut gate, &mut flaky());
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(
        report
            .not_put_back
            .iter()
            .any(|failure| failure.why.contains("reserved move parent"))
    );
    assert!(to.exists());
    assert!(!outside.join("a.md").exists());
}

#[test]
fn a_held_target_from_another_library_refuses_all_transfers_before_mutation() {
    let w = world("held-by-another-run");
    let busy = w.library.join("Work/b.md");
    let _target = crate::files::TargetLock::try_acquire(&busy).unwrap();
    let mut files = flaky();
    let report = do_write(&group_plan(&w).request(), &mut gate(), &mut files);
    assert!(
        report
            .start_error
            .is_some_and(|why| why.contains("targets"))
    );
    assert_eq!(files.renames, 0);
    assert!(records(&w.library).is_empty());
    assert!(w.library.join("Work/Tokyo/a.md").is_file() && busy.is_file());
}

#[test]
fn undo_recognizes_a_group_recreated_then_returned_during_rollback() {
    let (_dir, old, new) = old_library("rollback-return");
    let original = text(&old.join("Work.md"));
    let returning = old.join("Work.md");
    let destination = new.join("Work.md");
    let late = new.join("Late.md");
    BEFORE_FINAL_MOVE_MEMBERSHIP
        .with(|hook| *hook.borrow_mut() = Some(Box::new(move || put(&late, "# Late\n"))));
    let checkpoint = destination.clone();
    let arrived = returning.clone();
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |record| {
            move_progress(record, &checkpoint, "forward-rollback-return").is_none()
                || !arrived.exists()
        }))
    });
    let stopped = do_write(
        &plan_library(&old, &new).request(),
        &mut gate(),
        &mut flaky(),
    );
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(stopped.close_error.is_some());
    assert_eq!(text(&returning), original);
    assert!(!destination.exists());
    let path = stopped.record_path.unwrap();
    let record = runs::load(&path, &new).unwrap();
    assert!(move_progress(&record, &destination, "forward-rollback-return").is_some());
    let recovered = undo(&path, &record, &new, &mut gate(), &mut flaky());
    assert_eq!(recovered.state(), Some(State::Undone), "{recovered:?}");
    assert_eq!(text(&returning), original);
}

#[test]
fn a_path_that_cannot_round_trip_is_refused() {
    #[cfg(unix)]
    let name = {
        use std::os::unix::ffi::OsStringExt;
        std::ffi::OsString::from_vec(b"note-\xff.md".to_vec())
    };
    #[cfg(windows)]
    let name = {
        use std::os::windows::ffi::OsStringExt;
        std::ffi::OsString::from_wide(&[b'a' as u16, 0xd800])
    };
    #[cfg(any(unix, windows))]
    {
        let w = world("lossy-path");
        let name = w.library.join(name);
        assert!(
            journal_paths(&w.library, [&*name])
                .unwrap_err()
                .contains("stored exactly")
        );
        assert!(!name.exists());
    }
}

#[test]
fn generationless_files_are_kept_before_any_transfer() {
    let w = world("no-generation");
    let mut files = flaky();
    crate::files::NO_TEST_FILE_GENERATION.with(|flag| flag.set(true));
    let report = do_write(&group_plan(&w).request(), &mut gate(), &mut files);
    crate::files::NO_TEST_FILE_GENERATION.with(|flag| flag.set(false));
    assert!(report.start_error.is_some_and(|why| why.contains("stable")));
    assert_eq!(files.renames, 0);
    assert!(w.library.join("Work/Tokyo/a.md").exists());
}

#[test]
fn a_legacy_adapter_keeps_its_directory_check() {
    struct Legacy(Disk);
    impl Files for Legacy {
        fn rename_new(&mut self, from: &Path, to: &Path) -> io::Result<()> {
            self.0.rename_new(from, to)
        }
        fn create_new(&mut self, to: &Path, body: &[u8]) -> io::Result<()> {
            self.0.create_new(to, body)
        }
        fn read(&mut self, path: &Path) -> io::Result<Vec<u8>> {
            self.0.read(path)
        }
        fn remove_file(&mut self, path: &Path) -> io::Result<()> {
            self.0.remove_file(path)
        }
        fn create_dir_all(&mut self, _: &Path) -> io::Result<()> {
            Err(io::Error::other("The adapter refused the directory."))
        }
        fn remove_dir(&mut self, path: &Path) -> io::Result<()> {
            self.0.remove_dir(path)
        }
    }
    let w = world("legacy-directory-adapter");
    let report = write(
        &group_plan(&w).request(),
        &mut gate(),
        &mut Legacy(Disk::portable()),
    );
    assert!(
        report
            .failed
            .iter()
            .all(|f| f.why.contains("adapter refused"))
    );
    assert_eq!(report.failed.len(), 2);
    assert!(!w.work.exists());
}

#[test]
fn a_signed_completed_v1_move_can_be_reviewed_then_undone() {
    let w = world("v1-completed-undo");
    let report = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    let path = report.record_path.unwrap();
    let mut record = report.record.unwrap();
    record.version = runs::RECORD_VERSION;
    record.originals.clear();
    record.close(&path, &w.library).unwrap();
    let (record, revision) = runs::load_with_revision(&path, &w.library).unwrap();
    let snapshot = text(&path);
    let (review, approval) =
        review_legacy_move_with_approval(&record, &revision, &w.library).unwrap();
    let approval = approval.unwrap();
    assert_eq!(review.files.len(), 2);
    assert!(review.conflicts.is_empty());
    assert!(
        review
            .files
            .iter()
            .all(|file| file.current_sha256.as_deref() == Some(&file.expected_sha256))
    );
    assert!(prepare(&record, &w.library).acts());
    assert_eq!(text(&path), snapshot);
    let moved = w.work.join("Food/b.md");
    let original = moved.with_extension("old");
    std::fs::rename(&moved, &original).unwrap();
    std::fs::copy(&original, &moved).unwrap();
    assert!(
        review_legacy_move(&record, &w.library)
            .unwrap()
            .conflicts
            .is_empty()
    );
    let refused = undo_legacy_with_approval(
        &path,
        &record,
        &approval,
        &w.library,
        &mut gate(),
        &mut flaky(),
        GateLocking::Toolkit,
    );
    assert!(refused.start_error.is_some() && w.work.join("Tokyo/a.md").exists());
    assert_eq!(text(&path), snapshot);
    std::fs::remove_file(&moved).unwrap();
    std::fs::rename(original, moved).unwrap();
    let restored = undo_legacy_with_approval(
        &path,
        &record,
        &approval,
        &w.library,
        &mut gate(),
        &mut flaky(),
        GateLocking::Toolkit,
    );
    assert_eq!(restored.state(), Some(State::Undone), "{restored:?}");
    assert_eq!(text(&w.library.join("Work/Tokyo/a.md")), "# A\n");
    assert_eq!(text(&w.file), w.original);
    assert_eq!(
        restored.record.unwrap().version,
        runs::RECORD_VERSION_MOVE_OWNERS
    );
}

#[test]
fn an_unsigned_released_v1_move_can_be_reviewed_and_resumed_after_signing() {
    use std::cell::RefCell;
    use std::rc::Rc;

    let (w, path) = released_v1_group("unsigned-v1-move-upgrade");
    let unsigned = text(&path);
    let (record, revision) = runs::load_with_revision(&path, &w.library).unwrap();
    assert_eq!(runs::standing(&record), runs::Standing::Unsigned);
    assert_eq!(record.instruction, "the notes of Work into their folder");
    let moved = record.moved.as_ref().unwrap();
    assert_eq!(moved.files[0].sections, ["Tokyo"]);
    assert_eq!(moved.files[1].sections, ["Food"]);
    assert_eq!(moved.changes[0].edit.sections, ["Tokyo"]);
    assert_eq!(moved.changes[1].edit.sections, ["Food"]);
    let mut disk = flaky();
    let direct = undo(&path, &record, &w.library, &mut gate(), &mut disk);
    assert!(direct.start_error.is_some());
    assert_eq!(disk.renames, 0);
    let reads = Rc::new(RefCell::new(Vec::new()));
    let observed = Rc::clone(&reads);
    crate::files::CONTENT_READ.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(move |path| {
            if has_extension(path, &["md"]) {
                observed.borrow_mut().push(path.to_path_buf());
            }
        }))
    });
    let plan = prepare(&record, &w.library);
    let after_prepare = reads.borrow().len();
    let (review, approval) =
        review_legacy_move_with_approval(&record, &revision, &w.library).unwrap();
    crate::files::CONTENT_READ.with(|slot| *slot.borrow_mut() = None);
    assert!(!plan.acts());
    assert_eq!(after_prepare, 0);
    let expected = BTreeSet::from([
        w.file.clone(),
        w.work.join("Tokyo/a.md"),
        w.work.join("Food/b.md"),
    ]);
    assert_eq!(reads.borrow().len(), expected.len());
    assert_eq!(
        reads.borrow().iter().cloned().collect::<BTreeSet<_>>(),
        expected
    );
    let approval = approval.unwrap();
    assert_eq!(
        approval.edits(),
        &[LegacyMoveEdit {
            current_path: w.file.clone(),
            return_path: w.file.clone(),
            before: text(&w.file),
            after: w.original.clone(),
        }],
    );
    assert_eq!(review.files.len(), 2);
    assert!(review.conflicts.is_empty());
    assert!(!prepare(&record, &w.library).acts());
    assert_eq!(text(&path), unsigned);

    let no_key = runs::with_no_run_key(|| {
        undo_legacy_with_approval(
            &path,
            &record,
            &approval,
            &w.library,
            &mut gate(),
            &mut disk,
            GateLocking::Toolkit,
        )
    });
    assert!(
        no_key
            .close_error
            .as_deref()
            .is_some_and(|why| why.contains("signed move checkpoint")),
        "{no_key:?}"
    );
    assert_eq!(disk.renames, 0);
    assert_eq!(text(&path), unsigned);

    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = Some(Box::new(|_| false)));
    let stopped = undo_legacy_with_approval(
        &path,
        &record,
        &approval,
        &w.library,
        &mut gate(),
        &mut disk,
        GateLocking::Toolkit,
    );
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(
        stopped.close_error.is_some() && disk.renames == 0,
        "{stopped:?}"
    );
    runs::require_signed_move(&path).unwrap();
    let (pending, revision) = runs::load_with_revision(&path, &w.library).unwrap();
    assert_eq!(pending.version, runs::RECORD_VERSION_MOVE_OWNERS);
    assert_eq!(pending.state, State::UndoPending);
    let back = undo_with_revision(
        &path,
        &pending,
        &revision,
        &w.library,
        &mut gate(),
        &mut disk,
        GateLocking::Toolkit,
    );
    assert_eq!(back.state(), Some(State::Undone), "{back:?}");
    assert_eq!(text(&w.library.join("Work/Tokyo/a.md")), "# A\n");
    assert_eq!(text(&w.file), w.original);
}

fn released_v1_group(tag: &str) -> (World, PathBuf) {
    let dir = scratch(tag);
    let library = dir.join("library");
    let work = library.join("NewHome");
    let file = library.join("Work.md");
    let original = "# Work\n\nhome: NewHome\n\n## Tokyo\n\n- [A](Work/Tokyo/a.md)\n\n## Food\n\n- [B](Work/b.md)\n".to_string();
    put(
        &file,
        &original
            .replace("Work/Tokyo/a.md", "NewHome/Tokyo/a.md")
            .replace("Work/b.md", "NewHome/Food/b.md"),
    );
    put(&work.join("Tokyo/a.md"), "# A\n");
    put(&work.join("Food/b.md"), "# B\n");
    put(
        &library.join("Work/Tokyo/keep.txt"),
        "The original folder is still there.\n",
    );
    let path = library
        .join(runs::RUNS_DIR)
        .join("2027-01-15T08-00-00Z-move.json");
    // Captured from plan_group and write_at in the released toolkit at 7613c966.
    put(
        &path,
        r#"{
  "version": 1,
  "kind": "move",
  "started": "2027-01-15T08:00:00Z",
  "state": "done",
  "instruction": "the notes of Work into their folder",
  "group": {"name": "Work", "file": "Work.md", "home": "NewHome"},
  "folders": ["NewHome", "NewHome/Tokyo", "NewHome/Food"],
  "move": {
    "start": "group",
    "library_from": null,
    "files": [
      {"kind": "note", "from": "Work/Tokyo/a.md", "to": "NewHome/Tokyo/a.md", "done": true, "len": 4, "sha256": "aa1237b773c38dbddef583c4868aaea7a44c5237ea7923aecca5513764b42d80", "outside": false, "sections": ["Tokyo"]},
      {"kind": "note", "from": "Work/b.md", "to": "NewHome/Food/b.md", "done": true, "len": 4, "sha256": "a81d3fbddd441e2d690b9c03c18251323a295c8eb8ebbfb81ca45b63bf8d5a06", "outside": false, "sections": ["Food"]}
    ],
    "changes": [
      {"file": "Work.md", "kind": "note", "sections": ["Tokyo"], "before": "- [A](Work/Tokyo/a.md)", "after": "- [A](NewHome/Tokyo/a.md)", "row": 0},
      {"file": "Work.md", "kind": "note", "sections": ["Food"], "before": "- [B](Work/b.md)", "after": "- [B](NewHome/Food/b.md)", "row": 1}
    ],
    "emptied": []
  }
}
"#,
    );
    (
        World {
            dir,
            library,
            work,
            file,
            original,
        },
        path,
    )
}

#[test]
fn unsigned_legacy_undo_returns_a_loose_root_note_and_counts_its_entry() {
    let (w, path) = released_v1_group("unsigned-loose-note");
    let mut record = runs::load(&path, &w.library).unwrap();
    let moved = record.moved.as_mut().unwrap();
    moved.files[0].from = w.library.join("a.md");
    moved.changes[0].edit.before = "- [A](a.md)".into();
    put(&path, &record.to_json(&w.library));
    let (record, revision) = runs::load_with_revision(&path, &w.library).unwrap();
    let (_, approval) = review_legacy_move_with_approval(&record, &revision, &w.library).unwrap();
    let back = undo_legacy_with_approval(
        &path,
        &record,
        &approval.unwrap(),
        &w.library,
        &mut gate(),
        &mut flaky(),
        GateLocking::Toolkit,
    );
    assert_eq!(back.state(), Some(State::Undone), "{back:?}");
    assert_eq!(text(&w.library.join("a.md")), "# A\n");
    assert_eq!(text(&w.file), w.original.replace("Work/Tokyo/a.md", "a.md"));
}

#[test]
fn unsigned_legacy_undo_preserves_the_bytes_of_a_note_moved_without_link_carry() {
    let (w, path) = released_v1_group("unsigned-no-link-carry");
    let note = w.work.join("Tokyo/a.md");
    let body = "A [reference](../reference.md) the released writer left as is.\n";
    put(&note, body);
    put(&w.work.join("reference.md"), "Reference\n");
    let mut record = runs::load(&path, &w.library).unwrap();
    record.moved.as_mut().unwrap().files[0].sha256 = runs::digest_of(&note).unwrap();
    put(&path, &record.to_json(&w.library));
    let (record, revision) = runs::load_with_revision(&path, &w.library).unwrap();
    let (_, approval) = review_legacy_move_with_approval(&record, &revision, &w.library).unwrap();
    let approval = approval.unwrap();
    assert_eq!(approval.edits().len(), 1);
    assert_eq!(approval.edits()[0].current_path, w.file);
    let back = undo_legacy_with_approval(
        &path,
        &record,
        &approval,
        &w.library,
        &mut gate(),
        &mut flaky(),
        GateLocking::Toolkit,
    );
    assert_eq!(back.state(), Some(State::Undone), "{back:?}");
    assert_eq!(text(&w.library.join("Work/Tokyo/a.md")), body);
}

#[test]
fn signed_resume_checks_the_exact_group_bytes_shown_in_unsigned_review() {
    let (w, path) = released_v1_group("unsigned-group-exact-resume");
    let (record, revision) = runs::load_with_revision(&path, &w.library).unwrap();
    let (_, approval) = review_legacy_move_with_approval(&record, &revision, &w.library).unwrap();
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = Some(Box::new(|_| false)));
    let stopped = undo_legacy_with_approval(
        &path,
        &record,
        &approval.unwrap(),
        &w.library,
        &mut gate(),
        &mut flaky(),
        GateLocking::Toolkit,
    );
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(stopped.close_error.is_some());
    // This line leads to the same file. Only the exact preview digest catches the different bytes.
    let (mut pending, current) = runs::load_with_revision(&path, &w.library).unwrap();
    pending.moved.as_mut().unwrap().changes[0].edit.before = "- [A](<Work/Tokyo/a.md>)".into();
    pending
        .close_if_revision(&path, &w.library, &current)
        .unwrap();
    let (pending, revision) = runs::load_with_revision(&path, &w.library).unwrap();
    let snapshot = text(&path);
    let mut disk = flaky();
    let back = undo_with_revision(
        &path,
        &pending,
        &revision,
        &w.library,
        &mut gate(),
        &mut disk,
        GateLocking::Toolkit,
    );
    assert!(
        back.kept
            .iter()
            .any(|(file, why)| { file == &w.file && why.contains("bytes approved") }),
        "{back:?}"
    );
    assert_eq!(disk.renames, 0);
    assert_eq!(text(&path), snapshot);
    assert!(w.work.join("Tokyo/a.md").is_file());
}

#[test]
fn unsigned_link_review_stops_before_resolving_links_or_growing_past_the_budget() {
    use std::cell::Cell;
    let dir = scratch("unsigned-link-budget");
    let before = dir.join("before");
    let after = dir.join("after");
    let visits = Cell::new(0);
    let place = |_: &Path| {
        visits.set(visits.get() + 1);
        (after.join("a-much-longer-name.md"), true)
    };
    let original = "[A](x.md) [B](y.md)\n";
    assert!(links::derive_legacy_return(original, &before, &after, &mut 1, 4096, &place).is_none());
    assert_eq!(visits.get(), 0);
    let expected = "[A](a-much-longer-name.md) [B](a-much-longer-name.md)\n";
    assert!(
        links::derive_legacy_return(
            original,
            &before,
            &after,
            &mut 1_000_000,
            expected.len() - 1,
            &place,
        )
        .is_none()
    );
    assert_eq!(
        links::derive_legacy_return(
            original,
            &before,
            &after,
            &mut 1_000_000,
            expected.len(),
            &place,
        )
        .as_deref(),
        Some(expected)
    );
}

fn add_unsigned_note(moved: &mut Moved, from: PathBuf, to: PathBuf) {
    let body = "# Extra note\n";
    put(&to, body);
    moved.files.push(MovedFile {
        kind: FileKind::Note,
        from,
        to,
        done: true,
        len: body.len() as u64,
        sha256: crate::update::sha256_hex(body.as_bytes()),
        outside: false,
        sections: Vec::new(),
        links: false,
        with: None,
    });
}

#[test]
fn unsigned_review_refuses_a_return_filename_needed_as_a_directory() {
    let (w, path) = released_v1_group("unsigned-file-directory-collision");
    let mut record = runs::load(&path, &w.library).unwrap();
    let moved = record.moved.as_mut().unwrap();
    let name = w.library.join("Work/Clash.md");
    add_unsigned_note(moved, name.clone(), w.work.join("Clash.md"));
    add_unsigned_note(moved, name.join("rescue.md"), w.work.join("rescue.md"));
    put(&path, &record.to_json(&w.library));
    let (record, revision) = runs::load_with_revision(&path, &w.library).unwrap();
    let (review, approval) =
        review_legacy_move_with_approval(&record, &revision, &w.library).unwrap();
    assert!(approval.is_none());
    assert_eq!(review.conflicts[0].0, name);
    assert!(review.conflicts[0].1.contains("required as a directory"));
    assert_eq!(review.files.len(), 4);
    assert!(w.work.join("Clash.md").exists());
}

#[cfg(any(unix, windows))]
#[test]
fn unsigned_approval_cannot_swap_two_resolved_return_names() {
    let (w, path) = released_v1_group("unsigned-pair-order");
    let x = w.library.join("X");
    let y = w.library.join("Y");
    let a = w.library.join("AliasA");
    let b = w.library.join("AliasB");
    for dir in [&x, &y, &a, &b] {
        std::fs::create_dir(dir).unwrap();
    }
    redirect_test_directory(&a, &w.dir.join("saved-a"), &x);
    redirect_test_directory(&b, &w.dir.join("saved-b"), &y);
    let mut record = runs::load(&path, &w.library).unwrap();
    let moved = record.moved.as_mut().unwrap();
    let one = w.work.join("first/same.md");
    let two = w.work.join("second/same.md");
    add_unsigned_note(moved, a.join("same.md"), one.clone());
    add_unsigned_note(moved, b.join("same.md"), two.clone());
    let unsigned = record.to_json(&w.library);
    put(&path, &unsigned);
    let (record, revision) = runs::load_with_revision(&path, &w.library).unwrap();
    let (review, approval) =
        review_legacy_move_with_approval(&record, &revision, &w.library).unwrap();
    assert_eq!(review.files[2].from, x.join("same.md"));
    assert_eq!(review.files[3].from, y.join("same.md"));
    redirect_test_directory(&a, &w.dir.join("previous-a"), &y);
    redirect_test_directory(&b, &w.dir.join("previous-b"), &x);
    let mut disk = flaky();
    let refused = undo_legacy_with_approval(
        &path,
        &record,
        &approval.unwrap(),
        &w.library,
        &mut gate(),
        &mut disk,
        GateLocking::Toolkit,
    );
    assert!(refused.start_error.is_some(), "{refused:?}");
    assert_eq!(disk.renames, 0);
    assert_eq!(text(&path), unsigned);
    assert!(one.exists() && two.exists());
}

#[test]
fn unsigned_note_links_are_derived_and_claimed_prose_cannot_be_adopted() {
    for forged in [false, true] {
        let (w, path) = released_v1_group("unsigned-note-edit");
        let note = w.work.join("Tokyo/a.md");
        let current = "Read [B](../Food/b.md) before editing.";
        let restored = "Read [B](../b.md) before editing.";
        put(&note, &format!("{current}\n"));
        let mut record = runs::load(&path, &w.library).unwrap();
        let moved = record.moved.as_mut().unwrap();
        moved.files[0].sha256 = runs::digest_of(&note).unwrap();
        moved.files[0].links = true;
        moved.changes.push(Change {
            file: note.clone(),
            row: Some(0),
            edit: Edit {
                kind: ChangeKind::Link,
                sections: Vec::new(),
                after: current.into(),
                before: if forged {
                    "Replace this prose [B](../b.md)."
                } else {
                    restored
                }
                .into(),
            },
        });
        put(&path, &record.to_json(&w.library));
        let (record, revision) = runs::load_with_revision(&path, &w.library).unwrap();
        let saved = text(&path);
        let (review, approval) =
            review_legacy_move_with_approval(&record, &revision, &w.library).unwrap();
        if forged {
            assert!(approval.is_none());
            assert!(review.conflicts[0].1.contains("do not match"));
            assert_eq!(text(&note), format!("{current}\n"));
            assert_eq!(text(&path), saved);
        } else {
            let back = undo_legacy_with_approval(
                &path,
                &record,
                &approval.unwrap(),
                &w.library,
                &mut gate(),
                &mut flaky(),
                GateLocking::Toolkit,
            );
            assert_eq!(back.state(), Some(State::Undone), "{back:?}");
            assert_eq!(
                text(&w.library.join("Work/Tokyo/a.md")),
                format!("{restored}\n")
            );
        }
    }
}

#[test]
fn unsigned_review_rejects_duplicate_paths_and_ordinary_prepare_reads_no_file_proofs() {
    use std::cell::Cell;
    use std::rc::Rc;
    for duplicate_return in [false, true] {
        let (w, path) = released_v1_group("unsigned-duplicate-path");
        let mut record = runs::load(&path, &w.library).unwrap();
        let moved = record.moved.as_mut().unwrap();
        let mut duplicate = moved.files[0].clone();
        if duplicate_return {
            duplicate.to = w.work.join("duplicate/a.md");
            put(&duplicate.to, "# A\n");
        } else {
            duplicate.from = w.library.join("duplicate/a.md");
        }
        moved.files.push(duplicate);
        put(&path, &record.to_json(&w.library));
        let (record, revision) = runs::load_with_revision(&path, &w.library).unwrap();
        let reads = Rc::new(Cell::new(0));
        let observed = Rc::clone(&reads);
        MOVE_PROOF_READ.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(move |_| observed.set(observed.get() + 1)))
        });
        let plan = prepare(&record, &w.library);
        let after_prepare = reads.get();
        let (review, approval) =
            review_legacy_move_with_approval(&record, &revision, &w.library).unwrap();
        MOVE_PROOF_READ.with(|slot| *slot.borrow_mut() = None);
        assert!(!plan.acts());
        assert_eq!(after_prepare, 0);
        assert_eq!(reads.get(), 0);
        assert!(approval.is_none() && review.conflicts[0].1.contains("duplicate resolved"));
    }
}

#[test]
fn unsigned_review_checks_the_journal_location_before_reading_mapped_files() {
    let (w, path) = released_v1_group("unsigned-review-location");
    let elsewhere = w.dir.join("elsewhere.json");
    put(&elsewhere, &text(&path));
    let (record, revision) = runs::load_with_revision(&elsewhere, &w.library).unwrap();
    MOVE_PROOF_READ.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(|_| {
            panic!("untrusted location caused a file digest read")
        }))
    });
    let review = review_legacy_move_with_approval(&record, &revision, &w.library);
    MOVE_PROOF_READ.with(|slot| *slot.borrow_mut() = None);
    assert!(matches!(review, Err(why) if why.contains("run folder")));
}

#[test]
fn unsigned_group_review_checks_the_declared_reach_before_reading_note_contents() {
    let (w, path) = released_v1_group("unsigned-review-note-reach");
    let outside = w.dir.join("unrelated/a.md");
    put(&outside, "# A\n");
    let mut record = runs::load(&path, &w.library).unwrap();
    record.moved.as_mut().unwrap().files[0].to = outside.clone();
    put(&path, &record.to_json(&w.library));
    let (record, revision) = runs::load_with_revision(&path, &w.library).unwrap();
    let watched = outside.clone();
    crate::files::CONTENT_READ.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(move |file| {
            assert_ne!(
                file, watched,
                "untrusted mapped note was read outside the group's reach"
            );
        }))
    });
    let (review, approval) =
        review_legacy_move_with_approval(&record, &revision, &w.library).unwrap();
    crate::files::CONTENT_READ.with(|slot| *slot.borrow_mut() = None);
    assert!(approval.is_none());
    assert_eq!(review.conflicts[0].0, outside);
    assert!(review.conflicts[0].1.contains("outside the library"));
}

#[cfg(any(unix, windows))]
#[test]
fn a_restarted_unsigned_adoption_refuses_a_redirected_approved_directory() {
    let (w, path) = released_v1_group("unsigned-pinned-resume");
    let (record, revision) = runs::load_with_revision(&path, &w.library).unwrap();
    let (_, approval) = review_legacy_move_with_approval(&record, &revision, &w.library).unwrap();
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = Some(Box::new(|_| false)));
    let stopped = undo_legacy_with_approval(
        &path,
        &record,
        &approval.unwrap(),
        &w.library,
        &mut gate(),
        &mut flaky(),
        GateLocking::Toolkit,
    );
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(stopped.close_error.is_some(), "{stopped:?}");
    runs::require_signed_move(&path).unwrap();
    let foreign = w.library.join("foreign");
    std::fs::create_dir(&foreign).unwrap();
    redirect_test_directory(
        &w.library.join("Work/Tokyo"),
        &w.dir.join("saved"),
        &foreign,
    );
    let snapshot = text(&path);
    let (pending, revision) = runs::load_with_revision(&path, &w.library).unwrap();
    let mut disk = flaky();
    let back = undo_with_revision(
        &path,
        &pending,
        &revision,
        &w.library,
        &mut gate(),
        &mut disk,
        GateLocking::Toolkit,
    );
    assert!(
        back.start_error
            .as_deref()
            .is_some_and(|why| why.contains("location approved")),
        "{back:?}"
    );
    assert_eq!(disk.renames, 0);
    assert_eq!(text(&path), snapshot);
    assert!(!foreign.join("a.md").exists() && w.work.join("Tokyo/a.md").exists());
}

#[test]
fn a_v1_record_with_an_unverifiable_signature_cannot_be_adopted_as_unsigned() {
    let w = world("uncertain-v1-signature");
    let report = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    let path = report.record_path.unwrap();
    let mut record = report.record.unwrap();
    record.version = runs::RECORD_VERSION;
    record.originals.clear();
    let json = record.to_json(&w.library);
    let malformed = format!(
        "{},\n\"signature\": \"unverifiable\"\n}}\n",
        json.trim_end().strip_suffix('}').unwrap().trim_end()
    );
    put(&path, &malformed);
    let (record, revision) = runs::load_with_revision(&path, &w.library).unwrap();
    assert!(review_legacy_move_with_approval(&record, &revision, &w.library).is_err());
    assert_eq!(text(&path), malformed);
    assert!(w.work.join("Tokyo/a.md").is_file());
}

#[test]
fn an_unchanged_unsigned_v1_library_move_returns_to_its_reviewed_root() {
    let (dir, old, new) = old_library("unsigned-v1-library-move");
    let group = old.join("Work.md");
    put(
        &group,
        &text(&group).replace(
            &format!("<{}>", slashes(&old.join("Work/Tokyo/t.md"))),
            "Work/Tokyo/t.md",
        ),
    );
    let group_before = text(&old.join("Work.md"));
    let mut request = plan_library(&old, &new).request();
    request.rows.retain(|row| row.kind != FileKind::Record);
    let moved = do_write(&request, &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
    let path = moved.record_path.unwrap();
    let mut record = moved.record.unwrap();
    record.version = runs::RECORD_VERSION;
    record.originals.clear();
    let foreign = dir.join("foreign");
    std::fs::create_dir(&foreign).unwrap();
    let mut forged = record.clone();
    let forged_move = forged.moved.as_mut().unwrap();
    forged_move.library_from = Some(foreign.clone());
    for file in &mut forged_move.files {
        file.from = foreign.join(file.from.strip_prefix(&old).unwrap());
    }
    put(&path, &forged.to_json(&new));
    let (forged, forged_revision) = runs::load_with_revision(&path, &new).unwrap();
    let (rejected, token) =
        review_legacy_move_with_return_root(&forged, &forged_revision, &new, &old).unwrap();
    assert!(
        token.is_none()
            && rejected.conflicts[0]
                .1
                .contains("confirm the actual return library")
    );
    assert!(!foreign.join("Work/a.md").exists());
    put(&path, &record.to_json(&new));
    let (record, revision) = runs::load_with_revision(&path, &new).unwrap();
    let (manual, none) = review_legacy_move_with_approval(&record, &revision, &new).unwrap();
    assert!(
        none.is_none()
            && manual.conflicts[0]
                .1
                .contains("confirm the actual return library")
    );
    let (manual, none) =
        review_legacy_move_with_return_root(&record, &revision, &new, &new).unwrap();
    assert!(
        none.is_none()
            && manual.conflicts[0]
                .1
                .contains("confirm the actual return library")
    );
    let (review, approval) =
        review_legacy_move_with_return_root(&record, &revision, &new, &old).unwrap();
    assert!(
        review
            .files
            .iter()
            .all(|file| file.from.starts_with(&old) && file.to.starts_with(&new))
    );
    let back = undo_legacy_with_approval(
        &path,
        &record,
        &approval.unwrap(),
        &new,
        &mut gate(),
        &mut flaky(),
        GateLocking::Toolkit,
    );
    assert_eq!(back.state(), Some(State::Undone), "{back:?}");
    assert_eq!(text(&old.join("Work/a.md")), "# A\n");
    assert_eq!(text(&old.join("Work.md")), group_before);
}

#[test]
fn unsigned_library_review_keeps_a_stationary_group_even_when_its_edit_matches() {
    let (_, old, new) = old_library("unsigned-stationary-group");
    let group = old.join("Work.md");
    put(
        &group,
        &text(&group).replace(
            &format!("<{}>", slashes(&old.join("Work/Tokyo/t.md"))),
            "Work/Tokyo/t.md",
        ),
    );
    let mut request = plan_library(&old, &new).request();
    request.rows.retain(|row| row.kind != FileKind::Record);
    let moved = do_write(&request, &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
    let path = moved.record_path.unwrap();
    let mut record = moved.record.unwrap();
    record.version = runs::RECORD_VERSION;
    record.originals.clear();
    let stationary = new.join("Stationary.md");
    put(&stationary, "# Stationary\n\nhome: Stationary\n");
    record.moved.as_mut().unwrap().changes.push(Change {
        file: stationary.clone(),
        edit: Edit {
            kind: ChangeKind::Home,
            sections: Vec::new(),
            before: format!("home: {}", slashes(&old.join("Stationary"))),
            after: "home: Stationary".into(),
        },
        row: None,
    });
    let unsigned = record.to_json(&new);
    put(&path, &unsigned);
    let (record, revision) = runs::load_with_revision(&path, &new).unwrap();
    let (review, approval) =
        review_legacy_move_with_return_root(&record, &revision, &new, &old).unwrap();
    assert!(approval.is_none());
    assert_eq!(review.conflicts[0].0, stationary);
    assert!(review.conflicts[0].1.contains("a group that did not move"));
    assert_eq!(text(&path), unsigned);
    assert_eq!(text(&stationary), "# Stationary\n\nhome: Stationary\n");
    assert!(!group.exists());
}

#[test]
fn signed_v1_case_only_recovery_reports_both_names_without_an_approval() {
    let w = world("v1-case-only-undo");
    let report = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    let (path, mut record, _) = old_move_revision(report, &w.library);
    let old = w.work.join("food/a.md");
    let current = w.work.join("Food/a.md");
    let second_old = w.work.join("TOKYO/b.md");
    let second_current = w.work.join("Tokyo/b.md");
    std::fs::rename(w.work.join("Tokyo/a.md"), &current).unwrap();
    std::fs::rename(w.work.join("Food/b.md"), &second_current).unwrap();
    let moved = record.moved.as_mut().unwrap();
    moved.files[0].from = old.clone();
    moved.files[0].to = current.clone();
    moved.files[1].from = second_old.clone();
    moved.files[1].to = second_current.clone();
    moved.changes.clear();
    record.close(&path, &w.library).unwrap();
    let (record, revision) = runs::load_with_revision(&path, &w.library).unwrap();
    let snapshot = text(&path);
    let (review, approval) =
        review_legacy_move_with_approval(&record, &revision, &w.library).unwrap();
    assert!(approval.is_none());
    assert_eq!(
        review
            .files
            .iter()
            .map(|file| (&file.from, &file.to))
            .collect::<Vec<_>>(),
        vec![(&old, &current), (&second_old, &second_current)]
    );
    assert_eq!(review.conflicts.len(), 2);
    for (source, destination) in [(&old, &current), (&second_old, &second_current)] {
        assert!(
            review.conflicts.iter().any(|(p, why)| p == destination
                && why.contains("manual recovery")
                && why.replace('\\', "/").contains(&slashes(source))
                && why.replace('\\', "/").contains(&slashes(destination))),
            "{:?}",
            review.conflicts
        );
    }
    let mut disk = flaky();
    let refused = undo(&path, &record, &w.library, &mut gate(), &mut disk);
    assert!(
        refused
            .start_error
            .as_deref()
            .is_some_and(|why| why.contains("manual recovery")),
        "{refused:?}"
    );
    assert_eq!(disk.renames, 0);
    assert_eq!(text(&path), snapshot);
    assert_eq!(text(&current), "# A\n");
    assert_eq!(text(&second_current), "# B\n");
}

fn old_move_revision(report: Report, library: &Path) -> (PathBuf, Record, runs::RecordRevision) {
    let path = report.record_path.unwrap();
    let mut record = report.record.unwrap();
    record.version = runs::RECORD_VERSION;
    record.originals.clear();
    for change in &mut record.moved.as_mut().unwrap().changes {
        if change.edit.kind == ChangeKind::Link {
            change.edit.sections.clear();
        }
    }
    record.close(&path, library).unwrap();
    let (record, revision) = runs::load_with_revision(&path, library).unwrap();
    (path, record, revision)
}

#[test]
fn signed_v1_reverses_the_real_home_row_and_keeps_the_fenced_copy() {
    let (_dir, old, new) = old_library("v1-fenced-home");
    let group = old.join("Work.md");
    let original = text(&group).replace(
        "home: Work",
        &format!("home: {}", slashes(&old.join("Work"))),
    );
    put(&group, &original);
    let mut moved = do_write(
        &plan_library(&old, &new).request(),
        &mut gate(),
        &mut flaky(),
    );
    assert_eq!(moved.state(), Some(State::Done));
    let current = new.join("Work.md");
    let details = moved.record.as_mut().unwrap().moved.as_mut().unwrap();
    let home = details
        .changes
        .iter()
        .find(|edit| edit.file == current && edit.edit.kind == ChangeKind::Home)
        .unwrap();
    let example = format!("~~~markdown\n{}\n~~~\n\n", home.edit.after);
    put(&current, &(example.clone() + &text(&current)));
    details
        .files
        .iter_mut()
        .find(|file| file.to == current)
        .unwrap()
        .sha256 = runs::digest_of(&current).unwrap();
    let (path, record, revision) = old_move_revision(moved, &new);
    let (review, approval) = review_legacy_move_with_approval(&record, &revision, &new).unwrap();
    assert!(review.conflicts.is_empty(), "{review:?}");
    let back = undo_legacy_with_approval(
        &path,
        &record,
        &approval.unwrap(),
        &new,
        &mut gate(),
        &mut flaky(),
        GateLocking::Toolkit,
    );
    assert_eq!(back.state(), Some(State::Undone), "{:?}", back.start_error);
    assert_eq!(text(&group), example + &original);
}

fn world_with_a_shared_picture(tag: &str, note: &str) -> World {
    let w = world_with(tag, note, &["shared.png"]);
    put(&w.library.join("Work/Tokyo/c.md"), "![](shared.png)\n");
    w
}

#[test]
fn undo_reverses_only_the_changed_occurrence_of_an_identical_active_link_line() {
    let library = scratch("partly-repeated-note-links");
    let inbox = library.join("Work/Inbox");
    let destination = library.join("Work/Reports/a.md");
    let original = "![](shared.png)\n![](../Inbox/shared.png)\n";
    put(&inbox.join("a.md"), original);
    put(&inbox.join("c.md"), "![](shared.png)\n");
    put(&inbox.join("shared.png"), "picture");
    put(
        &library.join("Work.md"),
        "# Work\n\nhome: Work\n\n## Reports\n\n- [A](Work/Inbox/a.md)\n",
    );
    let group = library::read(&library).groups.remove(0);
    let mut plan = plan_group(&library, &group);
    carry(&mut plan);
    let report = do_write(&plan.request(), &mut gate(), &mut flaky());
    assert_eq!(report.state(), Some(State::Done), "{report:?}");
    assert_eq!(text(&destination), "![](../Inbox/shared.png)\n".repeat(2));
    let path = report.record_path.unwrap();
    let record = runs::load(&path, &library).unwrap();
    let back = undo(&path, &record, &library, &mut gate(), &mut flaky());
    assert_eq!(back.state(), Some(State::Undone), "{back:?}");
    assert_eq!(text(&inbox.join("a.md")), original);
}

#[test]
fn undo_reads_a_note_expanded_past_the_forward_limit_using_its_checkpoint() {
    let prefix = "![](shared.png)\n";
    let original = format!(
        "{prefix}{}",
        "x".repeat(links::TEXT_MAX as usize - prefix.len())
    );
    let w = world_with_a_shared_picture("expanded-note", &original);
    let moved = do_write(&carried_plan(&w).request(), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done), "{:?}", moved.start_error);
    let forward = w.work.join("Tokyo/a.md");
    assert!(forward.metadata().unwrap().len() > links::TEXT_MAX);
    let path = moved.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.state(), Some(State::Undone), "{back:?}");
    assert!(text(&w.library.join("Work/Tokyo/a.md")) == original);
}

#[test]
fn signed_v1_adopts_a_verified_note_expanded_past_the_forward_limit() {
    let prefix = "![](shared.png)\n";
    let original = format!(
        "{prefix}{}",
        "x".repeat(links::TEXT_MAX as usize - prefix.len() - 1)
    );
    let w = world_with_a_shared_picture("v1-expanded-note", &original);
    let moved = do_write(&carried_plan(&w).request(), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done));
    let forward = w.work.join("Tokyo/a.md");
    let len = forward.metadata().unwrap().len();
    assert!(len > links::TEXT_MAX);
    let (path, record, revision) = old_move_revision(moved, &w.library);
    let (review, approval) =
        review_legacy_move_with_approval(&record, &revision, &w.library).unwrap();
    assert!(review.conflicts.is_empty(), "{review:?}");
    let approval = approval.unwrap();
    assert!(
        approval
            .evidence
            .iter()
            .any(|entry| entry.path == forward && entry.text == "forward-edit" && entry.len == len)
    );
    let back = undo_legacy_with_approval(
        &path,
        &record,
        &approval,
        &w.library,
        &mut gate(),
        &mut flaky(),
        GateLocking::Toolkit,
    );
    assert_eq!(back.state(), Some(State::Undone), "{back:?}");
    assert!(text(&w.library.join("Work/Tokyo/a.md")) == original);
}

#[test]
fn undo_refuses_every_row_when_a_referring_note_was_edited() {
    let w = world_with(
        "link-in-kept-note",
        "[B](../b.md)\n\nOriginal paragraph.\n",
        &[],
    );
    let moved = do_write(&carried_plan(&w).request(), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done));
    let a = w.work.join("Tokyo/a.md");
    let b = w.work.join("Food/b.md");
    assert_eq!(text(&a), "[B](../Food/b.md)\n\nOriginal paragraph.\n");
    put(
        &a,
        &text(&a).replace("Original paragraph", "Edited paragraph"),
    );
    let path = moved.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    let journal = text(&path);
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.state(), Some(State::Done), "{back:?}");
    assert!(
        back.kept
            .iter()
            .any(|(path, why)| path == &a && why.contains("changed since"))
    );
    assert_eq!(text(&path), journal);
    assert!(a.exists() && b.exists() && !w.library.join("Work/b.md").exists());
}

#[test]
fn undo_reports_the_actual_home_path_of_a_kept_note_with_pending_link_edits() {
    let w = world_with("kept-note-already-home", "[B](../b.md)\n", &[]);
    let moved = do_write(&carried_plan(&w).request(), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done));
    let path = moved.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    let home = w.library.join("Work/Tokyo/a.md");
    let forward = w.work.join("Tokyo/a.md");
    let watched = home.clone();
    MOVE_CHECKPOINT.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(move |record| {
            move_progress(record, &watched, "reverse-renamed").is_none()
        }));
    });
    let interrupted = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    MOVE_CHECKPOINT.with(|slot| *slot.borrow_mut() = None);
    assert!(interrupted.close_error.is_some());
    assert_eq!(text(&home), "[B](../Food/b.md)\n");
    put(&w.library.join("Work/b.md"), "An occupied name\n");
    let record = runs::load(&path, &w.library).unwrap();
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.state(), Some(State::UndoPending), "{back:?}");
    assert!(
        back.kept
            .iter()
            .any(|(path, why)| path == &home && why.contains("link edit is still pending")),
        "{back:?}"
    );
    assert!(!back.kept.iter().any(|(path, _)| path == &forward));
    assert_eq!(text(&home), "[B](../Food/b.md)\n");
}

#[test]
fn undo_without_link_carry_does_not_consult_an_imported_notes_links() {
    let (w, original) = world_with_imported_referrer("legacy-no-link-policy");
    let mut plan = group_plan(&w);
    for row in &mut plan.rows {
        if row.outside {
            row.ticked = true;
        }
    }
    let moved = do_write(&plan.request(), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
    let path = moved.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.state(), Some(State::Undone), "{back:?}");
    assert_eq!(text(&w.library.join("Work/b.md")), "# B\n");
    assert!(!original.exists() && w.work.join("Tokyo/a.md").exists());
}

fn world_with_imported_referrer(tag: &str) -> (World, PathBuf) {
    let w = world(tag);
    let original = w.dir.join("Imported/a.md");
    put(
        &original,
        &format!("[B](<{}>)\n", slashes(&w.work.join("Food/b.md"))),
    );
    put(
        &w.file,
        &w.original
            .replace("Work/Tokyo/a.md", &format!("<{}>", slashes(&original))),
    );
    (w, original)
}

#[test]
fn undo_checks_both_copies_of_an_imported_note_before_returning_its_target() {
    for links_in_home in [true, false] {
        let (w, original) = world_with_imported_referrer("two-imported-copies");
        let mut plan = carried_plan(&w);
        for row in &mut plan.rows {
            if row.outside {
                row.ticked = true;
            }
        }
        let mut disk = flaky();
        disk.cross = true;
        disk.fail_remove.push(original.clone());
        let moved = do_write(&plan.request(), &mut gate(), &mut disk);
        assert_eq!(moved.state(), Some(State::LinksPending), "{moved:?}");
        let forward = w.work.join("Tokyo/a.md");
        let linked_copy = if links_in_home {
            put(&forward, "Something else\n");
            original.clone()
        } else {
            put(&original, "Something else\n");
            forward.clone()
        };
        let path = moved.record_path.unwrap();
        let record = runs::load(&path, &w.library).unwrap();
        let journal = text(&path);
        let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
        assert!(
            back.kept
                .iter()
                .any(|(path, why)| path == &linked_copy && why.contains("may still link"))
        );
        assert!(w.work.join("Food/b.md").exists() && !w.library.join("Work/b.md").exists());
        assert!(original.exists() && forward.exists());
        assert_eq!(text(&path), journal);
    }
}

#[test]
fn a_restored_link_to_an_import_requires_the_proved_original_copy() {
    for (original_survives, impostor) in [(false, false), (false, true), (true, false)] {
        let w = world("undo-link-to-kept-import");
        let original = w.dir.join("Imported/b.md");
        put(&original, "# Imported\n");
        put(
            &w.library.join("Work/Tokyo/a.md"),
            "[B](../../../Imported/b.md)\n",
        );
        put(
            &w.file,
            &w.original
                .replace("Work/b.md", &format!("<{}>", slashes(&original))),
        );
        let mut plan = carried_plan(&w);
        for row in &mut plan.rows {
            if row.outside {
                row.ticked = true;
            }
        }
        let mut disk = flaky();
        if original_survives {
            disk.cross = true;
            disk.fail_remove.push(original.clone());
        }
        let moved = do_write(&plan.request(), &mut gate(), &mut disk);
        assert_eq!(
            moved.state(),
            Some(if original_survives {
                State::LinksPending
            } else {
                State::Done
            }),
            "{moved:?}"
        );
        let moved_a = w.work.join("Tokyo/a.md");
        assert_eq!(text(&moved_a), "[B](../Food/b.md)\n");
        if impostor {
            put(&original, "# Imported\n");
        }
        let path = moved.record_path.unwrap();
        let record = runs::load(&path, &w.library).unwrap();
        let journal = text(&path);
        let mut disk = flaky();
        let back = undo(&path, &record, &w.library, &mut gate(), &mut disk);
        assert!(w.work.join("Food/b.md").exists());
        if original_survives {
            assert_eq!(back.state(), Some(State::Undone), "{back:?}");
            assert_eq!(
                text(&w.library.join("Work/Tokyo/a.md")),
                "[B](../../../Imported/b.md)\n"
            );
        } else {
            assert!(
                back.kept
                    .iter()
                    .any(|(p, why)| p == &moved_a && why.contains("restored link")),
                "{back:?}"
            );
            assert_eq!(disk.renames, 0);
            assert_eq!(text(&path), journal);
            assert!(moved_a.exists());
        }
    }
}

fn world_with_imported_target(tag: &str, name: &str) -> (World, PathBuf) {
    let w = world(tag);
    let original = w.dir.join("Imported").join(name);
    put(&original, "# Imported\n");
    put(
        &w.library.join("Work/Tokyo/a.md"),
        "[B](../../../Imported/b.md)\n",
    );
    put(
        &w.file,
        &w.original
            .replace("Work/b.md", &format!("<{}>", slashes(&original))),
    );
    (w, original)
}

fn move_with_imports(w: &World) -> Request {
    let mut plan = carried_plan(w);
    for row in &mut plan.rows {
        if row.outside {
            row.ticked = true;
        }
    }
    plan.request()
}

#[test]
fn an_import_never_reached_by_forward_still_proves_its_original_link_during_undo() {
    let (w, original) = world_with_imported_target("untouched-import-link", "b.md");
    let forward_import = w.work.join("Food/b.md");
    let watched = forward_import.clone();
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |record| {
            move_progress(record, &watched, "forward").is_none()
        }));
    });
    let stopped = do_write(&move_with_imports(&w), &mut gate(), &mut flaky());
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(stopped.close_error.is_some() && w.work.join("Tokyo/a.md").exists());
    assert!(!forward_import.exists() && original.exists());
    let path = stopped.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    assert!(record.moved.as_ref().unwrap().files[1].done);
    assert!(
        prepare(&record, &w.library)
            .kept
            .iter()
            .all(|(p, _)| p != &forward_import)
    );

    let mut seen = 0;
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |_| {
            seen += 1;
            seen == 1
        }));
    });
    let stopped = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(stopped.close_error.is_some(), "{stopped:?}");
    let pending = runs::load(&path, &w.library).unwrap();
    assert_eq!(pending.state, State::UndoPending);
    assert!(!pending.moved.as_ref().unwrap().files[1].done);
    let home = w.library.join("Work/Tokyo/a.md");
    let back = undo(&path, &pending, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.state(), Some(State::Undone), "{back:?}");
    assert_eq!(text(&home), "[B](../../../Imported/b.md)\n");
    assert_eq!(text(&original), "# Imported\n");
    assert!(!forward_import.exists());
}

#[cfg(windows)]
#[test]
fn a_restored_link_with_another_case_still_checks_the_missing_import() {
    let (w, original) = world_with_imported_target("mixed-case-import-link", "B.md");
    let moved = do_write(&move_with_imports(&w), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
    let path = moved.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    assert_eq!(record.moved.as_ref().unwrap().files[1].from, original);
    let journal = text(&path);
    let mut disk = flaky();
    let back = undo(&path, &record, &w.library, &mut gate(), &mut disk);
    let moved_a = w.work.join("Tokyo/a.md");
    assert!(
        back.kept
            .iter()
            .any(|(p, why)| p == &moved_a && why.contains("restored link")),
        "{back:?}"
    );
    assert_eq!(disk.renames, 0);
    assert_eq!(text(&path), journal);
    assert!(moved_a.exists() && w.work.join("Food/B.md").exists() && !original.exists());
}

#[test]
fn a_missing_case_variant_with_no_governing_directory_is_ambiguous() {
    let (w, original) = world_with_imported_target("missing-case-directory", "B.md");
    let moved = do_write(&move_with_imports(&w), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
    if original.parent().unwrap().is_dir() {
        std::fs::remove_dir(original.parent().unwrap()).unwrap();
    }
    let path = moved.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    let snapshot = text(&path);
    let mut disk = flaky();
    let back = undo(&path, &record, &w.library, &mut gate(), &mut disk);
    assert!(
        back.kept
            .iter()
            .any(|(path, why)| path == &w.work.join("Tokyo/a.md")
                && why.contains("own directory's case behavior")),
        "{back:?}"
    );
    assert_eq!(disk.renames, 0);
    assert_eq!(text(&path), snapshot);
}

#[test]
fn a_missing_unicode_variant_of_an_import_blocks_a_returning_referrer() {
    let (w, original) = world_with_imported_target("missing-unicode-import", "caf\u{e9}.md");
    let note = w.library.join("Work/Tokyo/a.md");
    put(&note, "[B](../../../Imported/cafe%CC%81.md)\n");
    let moved = do_write(&move_with_imports(&w), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
    assert!(!original.exists());
    let path = moved.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    let snapshot = text(&path);
    let mut disk = flaky();
    let back = undo(&path, &record, &w.library, &mut gate(), &mut disk);
    assert!(
        back.kept.iter().any(|(file, why)| {
            file == &w.work.join("Tokyo/a.md") && why.contains("ambiguous Unicode spelling")
        }),
        "{back:?}"
    );
    assert_eq!(disk.renames, 0);
    assert_eq!(text(&path), snapshot);
}

#[cfg(any(windows, unix))]
#[test]
fn a_restored_link_to_a_distinct_case_variant_does_not_claim_the_import() {
    let w = world("distinct-case-import-link");
    let outside = w.dir.join("Imported");
    std::fs::create_dir(&outside).unwrap();
    #[cfg(windows)]
    {
        let output = std::process::Command::new("fsutil.exe")
            .args(["file", "setCaseSensitiveInfo"])
            .arg(&outside)
            .arg("enable")
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }
    let imported = outside.join("B.md");
    let distinct = outside.join("b.md");
    put(&imported, "# Imported\n");
    #[cfg(unix)]
    if distinct.exists() {
        // This case requires a case-sensitive directory.
        return;
    }
    put(&distinct, "# Distinct link target\n");
    assert_ne!(
        Proof::read(&distinct).unwrap().owner,
        Proof::read(&imported).unwrap().owner
    );
    let original = "[B](../../../Imported/b.md)\n";
    let home = w.library.join("Work/Tokyo/a.md");
    put(&home, original);
    put(
        &w.file,
        &w.original
            .replace("Work/b.md", &format!("<{}>", slashes(&imported))),
    );
    let moved = do_write(&move_with_imports(&w), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
    let path = moved.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    assert!(!imported.exists() && distinct.exists());
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.state(), Some(State::Undone), "{back:?}");
    assert_eq!(text(&home), original);
    assert_eq!(text(&distinct), "# Distinct link target\n");
    assert_eq!(text(&w.work.join("Food/B.md")), "# Imported\n");
}

#[test]
fn an_unrelated_import_reused_as_a_directory_does_not_block_undo() {
    let (w, original) = world_with_imported_referrer("unrelated-import-directory");
    put(&original, "# Imported\n");
    let mut request = move_with_imports(&w);
    request
        .rows
        .iter_mut()
        .find(|row| row.outside)
        .unwrap()
        .carry = None;
    let moved = do_write(&request, &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
    let path = moved.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    std::fs::create_dir_all(&original).unwrap();
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.state(), Some(State::Undone), "{back:?}");
    assert_eq!(text(&w.library.join("Work/b.md")), "# B\n");
    assert_eq!(text(&w.work.join("Tokyo/a.md")), "# Imported\n");
    assert!(original.is_dir());
}

#[test]
fn an_import_used_only_as_a_target_is_reserved_and_rechecked() {
    struct ChangeImport {
        original: Option<PathBuf>,
    }
    impl MoveGate for ChangeImport {
        fn free(&mut self, _file: &Path) -> Result<(), String> {
            if let Some(path) = self.original.take() {
                let blocked = crate::files::replace_coordinated(&path, b"# Changed\n").unwrap_err();
                assert_eq!(blocked.kind(), io::ErrorKind::WouldBlock);
                let saved = path.with_extension("saved");
                std::fs::rename(&path, &saved).unwrap();
                std::fs::copy(saved, path).unwrap();
            }
            Ok(())
        }

        fn edit(
            &mut self,
            file: &Path,
            base: &Path,
            edits: &[Edit],
            expect: &Expected,
        ) -> Result<(), String> {
            gate().edit(file, base, edits, expect)
        }
    }

    let (w, original) = world_with_imported_target("review-linked-import-again", "b.md");
    let mut request = move_with_imports(&w);
    request
        .rows
        .iter_mut()
        .find(|row| row.outside)
        .unwrap()
        .carry = None;
    let mut disk = flaky();
    disk.cross = true;
    disk.fail_remove.push(original.clone());
    let moved = do_write(&request, &mut gate(), &mut disk);
    assert_eq!(moved.state(), Some(State::LinksPending), "{moved:?}");
    let path = moved.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    let snapshot = text(&path);
    let mut changing = ChangeImport {
        original: Some(original.clone()),
    };
    let mut disk = flaky();
    let back = undo(&path, &record, &w.library, &mut changing, &mut disk);
    assert!(changing.original.is_none(), "{back:?}");
    assert!(
        back.start_error
            .as_deref()
            .is_some_and(|why| why.contains("restored link")),
        "{back:?}"
    );
    assert_eq!(disk.renames, 0);
    assert_eq!(text(&path), snapshot);
    assert_eq!(text(&original), "# Imported\n");
    assert!(w.work.join("Tokyo/a.md").is_file());
}

#[test]
fn an_undo_reserves_both_imported_note_names_through_transfer() {
    use std::cell::RefCell;
    use std::rc::Rc;

    let (w, original) = world_with_imported_referrer("reserve-imported-note");
    put(&original, "# Imported\n");
    let mut plan = carried_plan(&w);
    for row in &mut plan.rows {
        if row.outside {
            row.ticked = true;
        }
    }
    let mut disk = flaky();
    disk.cross = true;
    disk.fail_remove.push(original.clone());
    let moved = do_write(&plan.request(), &mut gate(), &mut disk);
    assert_eq!(moved.state(), Some(State::LinksPending), "{moved:?}");
    let path = moved.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    let forward = w.work.join("Tokyo/a.md");
    let imported = [original.clone(), forward.clone()];
    let writes = Rc::new(RefCell::new(Vec::new()));
    let observed = Rc::clone(&writes);
    MOVE_CHECKPOINT.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(move |record| {
            if observed.borrow().is_empty()
                && record.originals.iter().any(|step| step.text == "reverse")
            {
                for name in &imported {
                    observed
                        .borrow_mut()
                        .push(crate::files::replace_coordinated(
                            name,
                            b"[B](../Food/b.md)\n",
                        ));
                }
            }
            true
        }));
    });
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    MOVE_CHECKPOINT.with(|slot| *slot.borrow_mut() = None);
    assert_eq!(writes.borrow().len(), 2, "{back:?}");
    assert!(
        writes.borrow().iter().all(|r| r
            .as_ref()
            .is_err_and(|err| err.kind() == io::ErrorKind::WouldBlock)),
        "{writes:?}"
    );
    assert_eq!(back.state(), Some(State::Undone), "{back:?}");
    assert_eq!(text(&original), "# Imported\n");
    assert_eq!(text(&forward), "# Imported\n");
}

#[test]
fn undo_reuses_the_same_target_proof_across_referrers_and_the_locked_replan() {
    use std::cell::Cell;
    use std::rc::Rc;

    let w = world_with("shared-undo-proof", "[B](../b.md)\n", &[]);
    let group = text(&w.file);
    let extra: String = (0..12)
        .map(|i| {
            put(
                &w.library.join(format!("Work/Tokyo/{i}.md")),
                "[B](../b.md)\n",
            );
            format!("- [Referrer {i}](Work/Tokyo/{i}.md)\n")
        })
        .collect();
    put(
        &w.file,
        &group.replace("## Food", &format!("{extra}\n## Food")),
    );
    let home = w.library.join("Work/b.md");
    let forward = w.work.join("Food/b.md");
    put(&home, &"text\n".repeat(14_000));
    let mut disk = flaky();
    disk.cross = true;
    disk.fail_remove.push(home.clone());
    let moved = do_write(&carried_plan(&w).request(), &mut gate(), &mut disk);
    assert_eq!(
        moved.state(),
        Some(State::LinksPending),
        "{:?}",
        moved.start_error
    );
    assert!(home.exists() && forward.exists());
    let path = moved.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();

    let reads = Rc::new(Cell::new(0));
    let count = reads.clone();
    MOVE_PROOF_READ.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(move |path| {
            if path == home || path == forward {
                count.set(count.get() + 1);
            }
        }));
    });
    MOVE_CHECKPOINT.with(|slot| *slot.borrow_mut() = Some(Box::new(|_| false)));
    let stopped = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    MOVE_CHECKPOINT.with(|slot| *slot.borrow_mut() = None);
    MOVE_PROOF_READ.with(|slot| *slot.borrow_mut() = None);
    assert!(stopped.close_error.is_some(), "{:?}", stopped.start_error);
    assert_eq!(
        reads.get(),
        4,
        "two proofs for planning and two boundary reads"
    );
}

#[test]
fn undo_rechecks_a_cached_target_at_home_before_moving_its_referrer() {
    struct ChangeTarget {
        referrer: PathBuf,
        target: PathBuf,
    }
    impl MoveGate for ChangeTarget {
        fn free(&mut self, file: &Path) -> Result<(), String> {
            if file == self.referrer {
                put(&self.target, "Edited after planning\n");
            }
            Ok(())
        }

        fn edit(
            &mut self,
            file: &Path,
            base: &Path,
            edits: &[Edit],
            expect: &Expected,
        ) -> Result<(), String> {
            gate().edit(file, base, edits, expect)
        }
    }

    let w = world_with("rechecked-home-target", "[B](../b.md)\n", &[]);
    let target = w.library.join("Work/b.md");
    let referrer = w.work.join("Tokyo/a.md");
    let mut disk = flaky();
    disk.cross = true;
    disk.fail_remove.push(target.clone());
    let moved = do_write(&carried_plan(&w).request(), &mut gate(), &mut disk);
    assert_eq!(moved.state(), Some(State::LinksPending));
    let path = moved.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    let mut gate = ChangeTarget {
        referrer: referrer.clone(),
        target,
    };
    let back = undo(&path, &record, &w.library, &mut gate, &mut flaky());
    assert!(
        back.start_error
            .is_some_and(|why| why.contains("returned file no longer matches its receipt"))
    );
    assert!(referrer.exists() && !w.library.join("Work/Tokyo/a.md").exists());
}

#[test]
fn undo_keeps_a_referring_note_when_its_restored_link_target_cannot_return() {
    let w = world_with("kept-link-target", "[B](../b.md)\n", &[]);
    let moved = do_write(&carried_plan(&w).request(), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
    let a = w.work.join("Tokyo/a.md");
    let b = w.work.join("Food/b.md");
    assert_eq!(text(&a), "[B](../Food/b.md)\n");
    put(&b, "Edited after the move\n");
    let path = moved.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.state(), Some(State::Done), "{back:?}");
    assert!(back.start_error.is_some());
    assert!(
        back.kept
            .iter()
            .any(|(path, why)| path == &b && why.contains("changed since"))
    );
    assert!(a.exists() && b.exists() && !w.library.join("Work/Tokyo/a.md").exists());
}

#[test]
fn undo_rolls_back_a_referring_note_when_a_link_target_fails_to_transfer() {
    let w = world_with("failed-link-target-return", "[B](../b.md)\n", &[]);
    let moved = do_write(&carried_plan(&w).request(), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
    let a = w.work.join("Tokyo/a.md");
    let b = w.work.join("Food/b.md");
    let path = moved.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    let mut disk = flaky();
    disk.race = Some(("b.md".into(), "An unrelated file\n".into()));
    let back = undo(&path, &record, &w.library, &mut gate(), &mut disk);
    assert!(back.rolled_back.is_some_and(|failure| failure.path == b));
    assert_eq!(text(&a), "[B](../Food/b.md)\n");
    assert!(b.exists() && !w.library.join("Work/Tokyo/a.md").exists());
    assert_eq!(text(&w.library.join("Work/b.md")), "An unrelated file\n");
}

#[test]
fn a_transfer_time_refusal_rolls_back_the_target_before_changing_its_listing() {
    let w = world_with("refused-referrer-return", "[B](../b.md)\n", &[]);
    // Return B first, so a failure returning A leaves a working link only if B is rolled back.
    let mut plan = carried_plan(&w);
    plan.rows.swap(0, 1);
    let moved = do_write(&plan.request(), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done));
    let path = moved.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    let a = w.work.join("Tokyo/a.md");
    let b = w.work.join("Food/b.md");
    let group = text(&w.file);
    let mut disk = flaky();
    disk.race = Some(("a.md".into(), "An unrelated file\n".into()));
    let back = undo(&path, &record, &w.library, &mut gate(), &mut disk);
    assert!(back.rolled_back.is_some(), "{back:?}");
    assert_eq!(text(&b), "# B\n");
    assert_eq!(text(&a), "[B](../Food/b.md)\n");
    assert!(!w.library.join("Work/b.md").exists());
    assert_eq!(text(&w.file), group);
}

#[cfg(windows)]
#[test]
fn a_windows_file_open_without_delete_sharing_blocks_every_undo_row() {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};

    let w = world("open-without-delete-sharing");
    let moved = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    let path = moved.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    let blocked = w.work.join("Food/b.md");
    let _open = std::fs::File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(&blocked)
        .unwrap();
    let mut disk = flaky();
    let journal = text(&path);
    let back = undo(&path, &record, &w.library, &mut gate(), &mut disk);
    assert!(
        back.start_error
            .is_some_and(|why| why.contains("cannot be renamed or removed"))
    );
    assert!(back.kept.iter().any(|(path, _)| *path == blocked));
    assert_eq!(disk.renames, 0);
    assert_eq!(text(&path), journal);
}

#[test]
fn undo_reserves_a_proved_target_already_at_home() {
    let w = world_with("reserved-target-already-home", "[B](../b.md)\n", &[]);
    let moved = do_write(&carried_plan(&w).request(), &mut gate(), &mut flaky());
    let path = moved.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    let home = w.library.join("Work/b.md");
    let forward = w.work.join("Food/b.md");
    std::fs::create_dir_all(home.parent().unwrap()).unwrap();
    std::fs::rename(&forward, &home).unwrap();
    let target = crate::files::TargetLock::try_acquire(&home).unwrap();
    let mut disk = flaky();
    let back = undo(&path, &record, &w.library, &mut gate(), &mut disk);
    assert!(
        back.start_error
            .is_some_and(|why| why.contains("reserve the move"))
    );
    assert_eq!(disk.renames, 0);
    drop(target);
    let ready = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(ready.state(), Some(State::Undone), "{ready:?}");
    assert_eq!(text(&w.library.join("Work/Tokyo/a.md")), "[B](../b.md)\n");
}

#[test]
fn original_signed_v1_undo_returns_the_unaffected_note_when_link_carry_was_enabled() {
    let w = world_with_a_shared_picture("v1-partial-carry", "![](shared.png)\n");
    let plan = carried_plan(&w);
    let moved = do_write(&plan.request(), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done));
    let a = w.work.join("Tokyo/a.md");
    assert!(moved.rewritten.contains(&a), "{moved:?}");
    let (path, record, _) = old_move_revision(moved, &w.library);
    put(&a, "![](shared.png)\n\nMy saved paragraph.\n");
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert!(back.start_error.is_none(), "{back:?}");
    assert!(w.library.join("Work/b.md").is_file(), "{back:?}");
    assert!(!w.library.join("Work/Tokyo/a.md").exists());
    assert_eq!(text(&a), "![](shared.png)\n\nMy saved paragraph.\n");
}

#[test]
fn signed_v1_partial_undo_keeps_a_note_whose_link_to_an_edited_note_would_break() {
    let original = "[B](b.md)\n";
    let w = world_with("legacy-undo-kept-link-target", original, &[]);
    let home_a = w.library.join("Work/Tokyo/a.md");
    let home_b = w.library.join("Work/Tokyo/b.md");
    put(&home_b, "# B\n");
    put(
        &w.file,
        &w.original
            .replace("\n## Food\n", "")
            .replace("Work/b.md", "Work/Tokyo/b.md"),
    );
    let moved = do_write(&carried_plan(&w).request(), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
    assert!(moved.rewritten.is_empty(), "{moved:?}");
    let current_a = w.work.join("Tokyo/a.md");
    let current_b = w.work.join("Tokyo/b.md");
    let (path, record, _) = old_move_revision(moved, &w.library);
    put(&current_b, "# B\n\nAn edit after the move.\n");
    let listing = text(&w.file);
    let report = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert!(
        report.kept.iter().any(|(path, why)| {
            path == &current_a && why.contains("restored link") && why.contains("b.md")
        }),
        "{report:?}"
    );
    assert!(!home_a.exists() && !home_b.exists());
    assert_eq!(text(&current_a), original);
    assert_eq!(text(&current_b), "# B\n\nAn edit after the move.\n");
    assert_eq!(text(&w.file), listing);

    // A deleted target has no working link left to preserve. The original Undo
    // can still return the unaffected note, as it could before link checks.
    std::fs::remove_file(&current_b).unwrap();
    let report = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(report.state(), Some(State::Undone), "{report:?}");
    assert_eq!(text(&home_a), original);
    assert!(!current_a.exists() && !home_b.exists());
}

fn signed_v1_linked_neighbours(
    tag: &str,
    notes: &[(&str, &str)],
    carry_links: bool,
) -> (World, PathBuf, Record) {
    let w = world(tag);
    let mut group = format!("# Work\n\nhome: {}\n\n", slashes(&w.work));
    for (name, text) in notes {
        put(&w.library.join(format!("Work/{name}.md")), text);
        group.push_str(&format!("- [{name}](Work/{name}.md)\n"));
    }
    put(&w.file, &group);
    let plan = if carry_links {
        carried_plan(&w)
    } else {
        group_plan(&w)
    };
    let moved = do_write(&plan.request(), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
    assert!(moved.rewritten.is_empty());
    let (path, record, _) = old_move_revision(moved, &w.library);
    (w, path, record)
}

fn signed_v1_index_linking_to_two_hundred_notes() -> (World, Record) {
    let names: Vec<_> = (0..200).map(|i| format!("note-{i:03}")).collect();
    let notes: Vec<_> = std::iter::once(("index", "# Index\n"))
        .chain(names.iter().map(|name| (name.as_str(), "# Note\n")))
        .collect();
    crate::files::MOVE_ADMISSION_SCOPE
        .with(|slot| *slot.borrow_mut() = Some("legacy-index-preview".into()));
    let (w, _, record) = signed_v1_linked_neighbours("v1-edited-index", &notes, true);
    crate::files::MOVE_ADMISSION_SCOPE.with(|slot| *slot.borrow_mut() = None);
    let links: String = names
        .iter()
        .map(|name| format!("- [{name}]({name}.md)\n"))
        .collect();
    put(&w.work.join("index.md"), &links);
    (w, record)
}

#[test]
fn signed_v1_preview_checks_two_hundred_index_dependencies_in_one_pass() {
    let (w, record) = signed_v1_index_linking_to_two_hundred_notes();
    UNDO_PATH_PROBES.with(|count| count.set((0, 0)));
    let plan = prepare(&record, &w.library);
    let (checks, resolutions) = UNDO_PATH_PROBES.with(std::cell::Cell::get);
    assert!(plan.rows.is_empty() && plan.kept.len() == 201, "{plan:?}");
    assert!(checks <= 18 * 201, "{checks} filesystem checks");
    assert!(resolutions <= 16 * 201, "{resolutions} canonicalizations");
    println!("LEGACY_PREVIEW200 checks={checks} canonicalizations={resolutions}");
}

#[test]
#[ignore = "manual timing of signed-v1 Undo preview with a 200-link edited index"]
fn timed_signed_v1_preview_of_two_hundred_index_dependencies() {
    let (w, record) = signed_v1_index_linking_to_two_hundred_notes();
    let mut elapsed = Vec::new();
    for _ in 0..5 {
        let start = std::time::Instant::now();
        let plan = prepare(&record, &w.library);
        elapsed.push(start.elapsed().as_millis());
        assert!(plan.rows.is_empty() && plan.kept.len() == 201, "{plan:?}");
    }
    elapsed.sort_unstable();
    println!(
        "LEGACY_PREVIEW200 samples_ms={elapsed:?} median_ms={}",
        elapsed[2]
    );
}

#[test]
fn an_edited_v1_note_can_add_a_link_without_having_opted_into_carry() {
    let (w, path, record) = signed_v1_linked_neighbours(
        "v1-edited-live-referrer",
        &[("a", "# A\n"), ("b", "# B\n")],
        false,
    );
    assert!(
        record
            .moved
            .as_ref()
            .unwrap()
            .files
            .iter()
            .all(|file| !file.links)
    );
    put(&w.work.join("b.md"), "[A](a.md)\n");
    let plan = prepare(&record, &w.library);
    assert!(plan.rows.is_empty(), "{plan:?}");
    assert!(plan.kept.iter().any(|(path, reason)| path == &w.work.join("a.md") && reason.contains("may still link")));
    let report = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert!(report.moved.is_empty(), "{report:?}");
    assert!(w.work.join("a.md").is_file());
    assert_eq!(text(&w.work.join("b.md")), "[A](a.md)\n");
}

#[test]
fn signed_v1_preview_and_undo_keep_chained_dependencies_and_return_the_independent_note() {
    let (w, path, record) = signed_v1_linked_neighbours(
        "v1-independent-undo",
        &[
            ("a", "[B](b.md)\n"),
            ("b", "# B\n"),
            ("c", "# C\n"),
            ("d", "[A](a.md)\n"),
        ],
        true,
    );
    put(&w.work.join("b.md"), "# B\n\nAn edit after moving.\n");
    let plan = prepare(&record, &w.library);
    let files = &record.moved.as_ref().unwrap().files;
    assert_eq!(
        plan.rows
            .iter()
            .map(|&i| &files[i].from)
            .collect::<Vec<_>>(),
        [&w.library.join("Work/c.md")],
        "{plan:?}"
    );
    for kept in ["a.md", "b.md", "d.md"] {
        assert!(
            plan.kept.iter().any(|(path, _)| path == &w.work.join(kept)),
            "{plan:?}"
        );
    }
    let report = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(report.state(), Some(State::Undone), "{report:?}");
    assert_eq!(
        report.moved,
        [(w.work.join("c.md"), w.library.join("Work/c.md"))]
    );
    assert_eq!(text(&w.work.join("a.md")), "[B](b.md)\n");
    assert_eq!(text(&w.work.join("d.md")), "[A](a.md)\n");
}

#[test]
fn signed_v1_uses_the_note_limit_for_its_reviewed_link_edit() {
    let original = format!(
        "![](shared.png)\n\n{}\n",
        "x".repeat(library::MAX_FILE_BYTES + 1)
    );
    let w = world_with_a_shared_picture("v1-large-note", &original);
    let moved = do_write(&carried_plan(&w).request(), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done));
    assert!(moved.rewritten.contains(&w.work.join("Tokyo/a.md")));
    let (path, record, revision) = old_move_revision(moved, &w.library);
    let (review, approval) =
        review_legacy_move_with_approval(&record, &revision, &w.library).unwrap();
    assert!(review.conflicts.is_empty(), "{review:?}");
    let back = undo_legacy_with_approval(
        &path,
        &record,
        &approval.unwrap(),
        &w.library,
        &mut gate(),
        &mut flaky(),
        GateLocking::Toolkit,
    );
    assert_eq!(back.state(), Some(State::Undone), "{:?}", back.start_error);
    assert!(text(&w.library.join("Work/Tokyo/a.md")) == original);
}

#[test]
fn signed_v1_consumes_repeated_identical_link_edits_in_record_order() {
    let original = "![](shared.png)\n![](./shared.png)\n";
    let w = world_with_a_shared_picture("v1-repeated-note-links", original);
    let moved = do_write(&carried_plan(&w).request(), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done));
    let (path, record, revision) = old_move_revision(moved, &w.library);
    let links: Vec<_> = record
        .moved
        .as_ref()
        .unwrap()
        .changes
        .iter()
        .filter(|change| change.edit.kind == ChangeKind::Link)
        .collect();
    assert_eq!(links.len(), 2);
    assert_eq!(links[0].edit.after, links[1].edit.after);
    let (review, approval) =
        review_legacy_move_with_approval(&record, &revision, &w.library).unwrap();
    assert!(review.conflicts.is_empty(), "{review:?}");
    let back = undo_legacy_with_approval(
        &path,
        &record,
        &approval.unwrap(),
        &w.library,
        &mut gate(),
        &mut flaky(),
        GateLocking::Toolkit,
    );
    assert_eq!(back.state(), Some(State::Undone), "{:?}", back.start_error);
    assert_eq!(text(&w.library.join("Work/Tokyo/a.md")), original);
}

#[test]
fn v3_undo_reverses_a_recorded_drive_qualified_target_to_its_exact_bytes() {
    let original = "![](shared.png) ![](./shared.png)\r\n![](./shared.png) ![](shared.png)\r\n";
    let w = world_with_a_shared_picture("v3-drive-link", original);
    let moved = do_write(&carried_plan(&w).request(), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done));
    let path = moved.record_path.unwrap();
    let mut record = moved.record.unwrap();
    let forward = w.work.join("Tokyo/a.md");
    let absolute = "![](<R:/Pictures/shared.png>) ![](<R:/Pictures/shared.png>)";
    put(&forward, &format!("{absolute}\r\n{absolute}\r\n"));
    let digest = runs::digest_of(&forward).unwrap();
    let changes = record.moved.as_mut().unwrap();
    changes
        .files
        .iter_mut()
        .find(|file| file.to == forward)
        .unwrap()
        .sha256 = digest.clone();
    for change in changes
        .changes
        .iter_mut()
        .filter(|change| change.edit.kind == ChangeKind::Link)
    {
        change.edit.after = absolute.into();
    }
    for proof in record.originals.iter_mut().filter(|proof| {
        proof.path == forward
            && matches!(proof.text.as_str(), "forward-edit" | "forward-edit-owner")
    }) {
        proof.written.clone_from(&digest);
    }
    record.close(&path, &w.library).unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.state(), Some(State::Undone), "{:?}", back.start_error);
    assert_eq!(text(&w.library.join("Work/Tokyo/a.md")), original);
    assert_eq!(back.links, 4);
}

#[test]
fn undo_refuses_to_transfer_a_note_when_its_link_edits_cannot_reconstruct_the_digest() {
    let w = world_with_a_shared_picture("wrong-note-preimage", "![](shared.png)\n");
    let moved = do_write(&carried_plan(&w).request(), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done));
    let path = moved.record_path.unwrap();
    let mut record = moved.record.unwrap();
    let forward = w.work.join("Tokyo/a.md");
    let before = record
        .originals
        .iter_mut()
        .find(|receipt| receipt.path == forward && receipt.text == "forward-edit")
        .unwrap();
    before.sha256 = crate::update::sha256_hex(b"different original");
    record.close(&path, &w.library).unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    let mut disk = flaky();
    let back = undo(&path, &record, &w.library, &mut gate(), &mut disk);
    assert!(
        back.start_error
            .is_some_and(|why| why.contains("did not reconstruct"))
    );
    assert_eq!(disk.renames, 0);
    assert!(forward.exists() && !w.library.join("Work/Tokyo/a.md").exists());
}

struct InheritedRewriteGate(TestGate);

impl MoveGate for InheritedRewriteGate {
    fn free(&mut self, path: &Path) -> Result<(), String> {
        self.0.free(path)
    }
    fn edit(
        &mut self,
        path: &Path,
        base: &Path,
        edits: &[Edit],
        expect: &Expected,
    ) -> Result<(), String> {
        self.0.edit(path, base, edits, expect)
    }
}

#[test]
fn inherited_note_writes_use_the_reservation_in_both_gate_locking_modes() {
    for locking in [GateLocking::Gate, GateLocking::Toolkit] {
        let original = "![](shared.png)\n";
        let w = world_with_a_shared_picture("inherited-note-write", original);
        let mut gate = InheritedRewriteGate(gate());
        let mut files = flaky();
        let moved = write_with_locking(
            &carried_plan(&w).request(),
            &mut gate,
            &mut files,
            None,
            locking,
        );
        assert_eq!(moved.state(), Some(State::Done), "{:?}", moved.rolled_back);
        assert!(moved.rewritten.contains(&w.work.join("Tokyo/a.md")));
        let path = moved.record_path.unwrap();
        let (record, revision) = runs::load_with_revision(&path, &w.library).unwrap();
        let back = undo_with_revision(
            &path, &record, &revision, &w.library, &mut gate, &mut files, locking,
        );
        assert_eq!(back.state(), Some(State::Undone), "{:?}", back.rolled_back);
        assert_eq!(text(&w.library.join("Work/Tokyo/a.md")), original);
    }
}

#[test]
fn an_override_can_veto_the_deferred_default_note_write() {
    struct Veto(InheritedRewriteGate);
    impl MoveGate for Veto {
        fn free(&mut self, path: &Path) -> Result<(), String> {
            self.0.free(path)
        }
        fn edit(
            &mut self,
            path: &Path,
            base: &Path,
            edits: &[Edit],
            expect: &Expected,
        ) -> Result<(), String> {
            self.0.edit(path, base, edits, expect)
        }
        fn rewrite(&mut self, path: &Path, before: &str, after: &str) -> Result<(), String> {
            rewrite_note(path, before, after)?;
            Err("the note's editor vetoed publication".into())
        }
    }
    let original = "![](shared.png)\n";
    let w = world_with_a_shared_picture("inherited-note-veto", original);
    let moved = do_write(
        &carried_plan(&w).request(),
        &mut Veto(InheritedRewriteGate(gate())),
        &mut flaky(),
    );
    assert!(
        moved
            .rolled_back
            .is_some_and(|f| f.why.contains("editor vetoed"))
    );
    assert_eq!(text(&w.library.join("Work/Tokyo/a.md")), original);
    assert!(!w.work.join("Tokyo/a.md").exists());
}

#[test]
fn an_unrelated_destination_json_cannot_authorize_transferring_a_log_alone() {
    let (_dir, old, new) = old_library("log-alone");
    let name = "2026-01-01T00-00-00Z-split.json";
    let from = old.join(runs::RUNS_DIR).join(name);
    let to = new.join(runs::RUNS_DIR).join(name);
    put(&to, &sample_record(&new).to_json(&new));
    let mut req = plan_library(&old, &new).request();
    req.rows.retain(|row| !same_path(&row.from, &from));
    let mut disk = flaky();
    let report = do_write(&req, &mut gate(), &mut disk);
    assert!(
        report
            .start_error
            .is_some_and(|why| why.contains("with its run record"))
    );
    assert_eq!(disk.renames, 0);
    assert!(from.with_extension("done").exists() && !to.with_extension("done").exists());
}

#[test]
fn an_interrupted_history_move_returns_the_record_only_to_its_proved_log() {
    let (_dir, old, new) = old_library("interrupted-history-pair");
    let name = "2026-01-01T00-00-00Z-split.json";
    let from = old.join(runs::RUNS_DIR).join(name);
    let to = new.join(runs::RUNS_DIR).join(name);
    let check = to.clone();
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |record| {
            move_progress(record, &check, "forward-renamed").is_none()
        }));
    });
    let stopped = do_write(
        &plan_library(&old, &new).request(),
        &mut gate(),
        &mut flaky(),
    );
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(stopped.close_error.is_some());
    assert!(to.exists() && from.with_extension("done").exists());
    assert!(!from.exists() && !to.with_extension("done").exists());
    let path = stopped.record_path.unwrap();
    let record = runs::load(&path, &new).unwrap();
    let log = from.with_extension("done");
    let aside = from.with_extension("original-log");
    std::fs::rename(&log, &aside).unwrap();
    std::fs::copy(&aside, &log).unwrap();
    let refused = undo(&path, &record, &new, &mut gate(), &mut flaky());
    assert!(refused.start_error.is_some(), "{:?}", refused.kept);
    assert!(to.exists() && log.exists());
    std::fs::remove_file(&log).unwrap();
    std::fs::rename(&aside, &log).unwrap();
    assert!(
        recorded_proof(&record, &to.with_extension("done"), "forward-source")
            .is_some_and(|proof| proof.is_at(&log))
    );
    assert!(prepare(&record, &new).gone.is_empty());
    let back = undo(&path, &record, &new, &mut gate(), &mut flaky());
    assert_eq!(back.state(), Some(State::Undone), "{:?}", back.kept);
    assert!(from.exists() && log.exists());
    assert!(!to.exists() && !to.with_extension("done").exists());
}

#[test]
fn undo_recovers_owned_folders_even_without_a_reverse_file_row() {
    let w = world("orphan-directory-receipt");
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(|record| {
            !record.originals.iter().any(|entry| entry.text == "forward")
        }))
    });
    let stopped = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(stopped.close_error.is_some() && w.work.is_dir());
    let path = stopped.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    assert!(!prepare(&record, &w.library).acts());
    assert!(!recoverable_move_folders(&record, &w.library).is_empty());
    let restored = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(restored.state(), Some(State::Undone), "{restored:?}");
    assert!(!w.work.exists());
    assert!(w.library.join("Work/Tokyo/a.md").is_file());
}

#[test]
fn folder_only_undo_removes_a_proved_folder_and_keeps_an_unowned_one() {
    let w = world("mixed-folder-only-undo");
    let owned = w.work.join("Food");
    let unowned = w.work.join("Tokyo");
    let mut disk = flaky();
    disk.unowned_directory = Some(unowned.clone());
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(|record| {
            !record.originals.iter().any(|step| step.text == "forward")
        }));
    });
    let stopped = do_write(&group_plan(&w).request(), &mut gate(), &mut disk);
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(stopped.close_error.is_some() && unowned.is_dir() && owned.is_dir());
    let path = stopped.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    assert_eq!(
        recoverable_move_folders(&record, &w.library),
        vec![owned.clone()]
    );
    assert!(prepare(&record, &w.library).rows.is_empty());
    let identity = crate::files::directory_identity(&unowned).unwrap();
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.state(), Some(State::Undone), "{back:?}");
    assert!(!owned.exists());
    assert_eq!(
        crate::files::directory_identity(&unowned).unwrap(),
        identity
    );
    assert!(
        back.kept
            .iter()
            .any(|(p, why)| p == &unowned && why.contains("no ownership receipt"))
    );
    assert_eq!(text(&w.file), w.original);
}

#[test]
fn folder_only_undo_can_finish_after_removal_and_before_undone() {
    let w = world("restart-folder-only-undo");
    let owned = w.work.join("Food");
    let unowned = w.work.join("Tokyo");
    let mut disk = flaky();
    disk.unowned_directory = Some(unowned.clone());
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(|record| {
            !record.originals.iter().any(|step| step.text == "forward")
        }));
    });
    let stopped = do_write(&group_plan(&w).request(), &mut gate(), &mut disk);
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(stopped.close_error.is_some());
    let path = stopped.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    let owner = crate::files::directory_identity(&unowned).unwrap();
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(|record| record.state != State::Undone));
    });
    let stopped = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    assert!(
        stopped.close_error.is_some() && !owned.exists(),
        "{stopped:?}"
    );
    let record = runs::load(&path, &w.library).unwrap();
    assert_eq!(record.state, State::UndoPending);
    assert!(recoverable_move_folders(&record, &w.library).is_empty());
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.state(), Some(State::Undone), "{back:?}");
    assert!(back.kept.iter().any(|(p, _)| p == &unowned));
    assert_eq!(crate::files::directory_identity(&unowned).unwrap(), owner);
}

#[test]
fn an_archived_group_with_a_recorded_edit_stops_undo_before_returning_files() {
    let w = world("archived-recorded-group");
    let moved = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    let path = moved.record_path.unwrap();
    let record = moved.record.unwrap();
    let archived = w.file.with_extension("archived");
    std::fs::rename(&w.file, &archived).unwrap();
    let mut disk = flaky();
    let refused = undo(&path, &record, &w.library, &mut gate(), &mut disk);
    assert!(
        refused
            .start_error
            .is_some_and(|why| why.contains("recorded group edit"))
    );
    assert!(refused.kept.iter().any(|(path, _)| path == &w.file));
    assert_eq!(disk.renames, 0);
    assert!(archived.exists() && w.work.join("Tokyo/a.md").exists());
    assert!(!w.library.join("Work/Tokyo/a.md").exists());
}

#[test]
fn undo_reports_a_directory_created_before_its_receipt_checkpoint() {
    let w = world("directory-before-receipt");
    MOVE_CHECKPOINT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(|record| {
            !record
                .originals
                .iter()
                .any(|entry| entry.text == "forward-folder-made")
        }));
    });
    let interrupted = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    MOVE_CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
    let path = interrupted.record_path.unwrap();
    assert!(interrupted.close_error.is_some() && w.work.is_dir());
    let record = runs::load(&path, &w.library).unwrap();
    assert!(record.folders.contains(&w.work));
    assert!(recoverable_move_folders(&record, &w.library).is_empty());
    let plan = prepare(&record, &w.library);
    assert!(!plan.acts());
    assert!(plan.kept.iter().any(|(path, _)| path == &w.work));
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert!(
        back.kept
            .iter()
            .any(|(path, why)| path == &w.work && why.contains("no ownership receipt"))
    );
    assert_eq!(back.state(), Some(record.state));
    assert!(back.start_error.is_some());
    assert!(w.work.is_dir());
}

#[test]
fn undo_reports_an_interrupted_directory_staging_path_and_keeps_it() {
    let w = world("crashed-directory-stage");
    let staging = crate::files::move_directory_staging(&w.work).unwrap();
    let known = staging.clone();
    crate::files::MOVE_DIRECTORY_STAGED.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(move |path| {
            assert_eq!(path, known);
            Err(io::Error::other("simulated loss of the staging identity"))
        }));
    });
    let watched = staging.clone();
    MOVE_CHECKPOINT.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(move |_| !watched.exists()));
    });
    let stopped = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    MOVE_CHECKPOINT.with(|slot| *slot.borrow_mut() = None);
    assert!(stopped.close_error.is_some() && staging.is_dir());
    assert!(!w.work.exists());
    let path = stopped.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    assert!(
        prepare(&record, &w.library)
            .kept
            .iter()
            .any(|(path, why)| path == &staging && why.contains("staging"))
    );
    let result = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert!(result.kept.iter().any(|(path, _)| path == &staging));
    assert!(staging.is_dir());
}

#[test]
fn an_unproved_staging_directory_is_named_and_a_proved_failed_stage_is_removed() {
    let kept = world("unproved-directory-stage");
    let staging = crate::files::move_directory_staging(&kept.work).unwrap();
    crate::files::MOVE_DIRECTORY_STAGED.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(|_| {
            Err(io::Error::other("the staging identity is unavailable"))
        }));
    });
    let error = crate::files::create_move_directory(&kept.work).unwrap_err();
    assert!(error.to_string().contains(&*staging.to_string_lossy()));
    assert!(staging.is_dir());
    assert!(!kept.work.exists());

    let collision = world("proved-directory-stage-collision");
    std::fs::create_dir(&collision.work).unwrap();
    let attempted = crate::files::move_directory_staging(&collision.work).unwrap();
    assert!(crate::files::create_move_directory(&collision.work).is_err());
    assert!(collision.work.is_dir());
    assert!(!attempted.exists());
}

#[test]
fn directory_publication_requires_its_parent_to_sync_before_returning_a_receipt() {
    let w = world("directory-publication-sync");
    crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = Some(w.dir.clone()));
    let result = crate::files::create_move_directory(&w.work);
    crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = None);
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("Could not sync directory")
    );
    assert!(w.work.is_dir());
    assert!(
        !crate::files::move_directory_staging(&w.work)
            .unwrap()
            .exists()
    );
}

#[test]
fn a_replaced_new_directory_cannot_inherit_the_creators_receipt() {
    let w = world("foreign-directory");
    let mut disk = flaky();
    disk.replace_new_directory = Some(w.work.clone());
    let report = do_write(&group_plan(&w).request(), &mut gate(), &mut disk);
    assert_eq!(disk.renames, 0);
    assert!(
        report
            .failed
            .iter()
            .any(|f| f.why.contains("could not be verified"))
    );
    assert!(w.work.with_extension("created").is_dir() && w.work.is_dir());
    assert!(recoverable_move_folders(&report.record.unwrap(), &w.library).is_empty());
}

struct OriginalMoveAdapter {
    disk: Disk,
    cross: bool,
    direct_create: bool,
    claims_proofs: bool,
    dirs: usize,
    copies: usize,
    removals: usize,
    substitute: Option<PathBuf>,
}

impl OriginalMoveAdapter {
    fn new(cross: bool, claims_proofs: bool) -> Self {
        Self {
            disk: Disk::portable(),
            cross,
            direct_create: false,
            claims_proofs,
            dirs: 0,
            copies: 0,
            removals: 0,
            substitute: None,
        }
    }
}

impl Files for OriginalMoveAdapter {
    fn provides_move_proofs(&self) -> bool {
        self.claims_proofs
    }
    fn rename_new(&mut self, from: &Path, to: &Path) -> io::Result<()> {
        if self.cross {
            Err(io::ErrorKind::CrossesDevices.into())
        } else {
            self.disk.rename_new(from, to)
        }
    }
    fn create_new(&mut self, to: &Path, bytes: &[u8]) -> io::Result<()> {
        self.copies += 1;
        if self.direct_create {
            use std::io::Write;
            let mut copy = std::fs::File::options()
                .write(true)
                .create_new(true)
                .open(to)?;
            copy.write_all(bytes)?;
            copy.sync_all()?;
        } else {
            self.disk.create_new(to, bytes)?;
        }
        if self.substitute.as_deref() == Some(to) {
            let saved = to.with_extension("owned");
            std::fs::rename(to, &saved)?;
            std::fs::copy(saved, to)?;
        }
        Ok(())
    }
    fn read(&mut self, path: &Path) -> io::Result<Vec<u8>> {
        self.disk.read(path)
    }
    fn remove_file(&mut self, path: &Path) -> io::Result<()> {
        self.removals += 1;
        self.disk.remove_file(path)
    }
    fn create_dir_all(&mut self, path: &Path) -> io::Result<()> {
        self.dirs += 1;
        self.disk.create_dir_all(path)
    }
    fn remove_dir(&mut self, path: &Path) -> io::Result<()> {
        self.disk.remove_dir(path)
    }
}

#[test]
fn an_adapter_claiming_proofs_cannot_create_a_directory_with_the_legacy_hook() {
    let w = world("claimed-proof-default");
    let mut disk = OriginalMoveAdapter::new(false, true);
    assert_eq!(
        disk.create_move_dir_with_receipt(&w.work)
            .err()
            .unwrap()
            .kind(),
        io::ErrorKind::Unsupported,
    );
    let report = write(&group_plan(&w).request(), &mut gate(), &mut disk);
    assert!(!report.failed.is_empty());
    assert_eq!(disk.dirs, 0);
    assert!(!w.work.exists());
}

#[test]
fn the_original_move_entry_points_use_legacy_cross_volume_hooks() {
    let w = world("legacy-cross-volume");
    let mut disk = OriginalMoveAdapter::new(true, false);
    disk.direct_create = true;
    let copy = w.work.join("Tokyo/a.md");
    disk.substitute = Some(copy.clone());
    let req = group_plan(&w).request();
    let checked = write_with_locking(&req, &mut gate(), &mut disk, None, GateLocking::Toolkit);
    assert!(checked.start_error.is_some() && checked.record_path.is_none());
    let moved = write(&req, &mut gate(), &mut disk);
    assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
    assert_eq!((disk.copies, disk.removals), (2, 2));
    let record = moved.record.unwrap();
    assert!(move_progress(&record, &copy, "forward-copy-digest").is_some());
    assert!(move_progress(&record, &copy, "forward-copy-owner").is_none());
    let back = undo(
        &moved.record_path.unwrap(),
        &record,
        &w.library,
        &mut gate(),
        &mut disk,
    );
    assert_eq!(back.state(), Some(State::Done), "{back:?}");
    assert!(back.start_error.is_some());
    assert_eq!((disk.copies, disk.removals), (2, 2));
    assert!(
        back.kept
            .iter()
            .any(|(path, reason)| path == &copy && reason.contains("no creator identity"))
    );
    assert!(copy.exists() && copy.with_extension("owned").exists());
    assert!(!w.library.join("Work/Tokyo/a.md").exists());
}

#[test]
fn original_adapter_that_delegates_creation_can_round_trip_cross_volume_notes() {
    let w = world("legacy-delegated-cross-volume");
    let mut disk = OriginalMoveAdapter::new(true, false);
    let report = write(&group_plan(&w).request(), &mut gate(), &mut disk);
    assert_eq!(report.state(), Some(State::Done), "{report:?}");
    let record = report.record.unwrap();
    assert!(move_progress(&record, &w.work.join("Tokyo/a.md"), "forward-copy-owner").is_some());
    let back = undo(
        &report.record_path.unwrap(),
        &record,
        &w.library,
        &mut gate(),
        &mut disk,
    );
    assert_eq!(back.state(), Some(State::Undone), "{back:?}");
    assert_eq!((disk.copies, disk.removals), (4, 4));
    assert_eq!(text(&w.file), w.original);
}

#[test]
fn a_legacy_copy_checks_the_directory_that_lost_its_source_before_completing() {
    let w = world("legacy-copy-source-sync");
    let mut req = group_plan(&w).request();
    req.rows.truncate(1);
    let source = req.rows[0].from.clone();
    let copy = req.rows[0].to.clone();
    let parent = std::fs::canonicalize(source.parent().unwrap()).unwrap();
    let mut disk = OriginalMoveAdapter::new(true, false);
    crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = Some(parent));
    let result = write(&req, &mut gate(), &mut disk);
    crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = None);
    assert_eq!((disk.copies, disk.removals), (1, 1), "{result:?}");
    assert!(!source.exists() && copy.is_file());
    assert!(
        result
            .leftovers
            .iter()
            .any(|failure| { failure.path == source && failure.why.contains("sync directory") }),
        "{result:?}"
    );
}

#[test]
fn legacy_copy_retirement_retries_a_failed_parent_sync_from_setup() {
    let w = world("legacy-sync-retry");
    let mut req = group_plan(&w).request();
    req.rows.truncate(1);
    let source = req.rows[0].from.clone();
    let copy = req.rows[0].to.clone();
    let mut disk = OriginalMoveAdapter::new(true, false);
    crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = Some(w.dir.clone()));
    let first = write(&req, &mut gate(), &mut disk);
    assert!(
        w.work.is_dir() && source.exists() && !copy.exists(),
        "{first:?}"
    );
    let retry = write(&req, &mut gate(), &mut disk);
    crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = None);
    assert_eq!((disk.copies, disk.removals), (1, 0), "{retry:?}");
    assert!(source.exists() && copy.exists());
    assert!(
        retry
            .leftovers
            .iter()
            .any(|failure| failure.path == source && failure.why.contains("sync directory")),
        "{retry:?}"
    );
}

#[cfg(any(unix, windows))]
#[test]
fn a_legacy_retry_through_an_alias_syncs_the_reserved_physical_ancestor() {
    let w = world("legacy-sync-physical-retry");
    let mut req = group_plan(&w).request();
    req.rows.truncate(1);
    let source = req.rows[0].from.clone();
    let physical = req.rows[0].to.clone();
    let mut disk = OriginalMoveAdapter::new(true, false);
    crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = Some(w.dir.clone()));
    let first = write(&req, &mut gate(), &mut disk);
    assert!(
        w.work.is_dir() && source.exists() && !physical.exists(),
        "{first:?}"
    );

    let other = scratch("spelled-parent-retry");
    let alias = other.join("alias");
    std::fs::create_dir(physical.parent().unwrap()).unwrap();
    std::fs::create_dir(&alias).unwrap();
    redirect_test_directory(&alias, &other.join("saved"), &w.work);
    req.rows[0].to = alias.join("Tokyo/a.md");
    let back = write(&req, &mut gate(), &mut disk);
    crate::files::FAIL_MOVE_DIR_SYNC.with(|slot| *slot.borrow_mut() = None);
    assert_eq!((disk.copies, disk.removals), (1, 0), "{back:?}");
    assert!(source.exists() && physical.exists());
    assert!(
        back.leftovers
            .iter()
            .any(|failure| failure.path == source && failure.why.contains("sync directory")),
        "{back:?}"
    );
}

#[test]
fn legacy_cross_volume_group_and_link_edits_are_refused_before_the_first_mutation() {
    let (dir, old, _) = old_library("legacy-cross-group");
    let new = dir.join("missing/new");
    let w = world_with_a_shared_picture("legacy-cross-note", "![](shared.png)\n");
    for (request, source, target) in [
        (plan_library(&old, &new).request(), old, new),
        (
            carried_plan(&w).request(),
            w.library.clone(),
            w.work.clone(),
        ),
    ] {
        MOVE_VOLUME.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(move |folder| {
                Some(if folder.starts_with(&source) { 1 } else { 2 })
            }));
        });
        let mut disk = OriginalMoveAdapter::new(true, false);
        let report =
            write_with_locking(&request, &mut gate(), &mut disk, None, GateLocking::Toolkit);
        MOVE_VOLUME.with(|slot| *slot.borrow_mut() = None);
        assert!(
            report
                .start_error
                .is_some_and(|why| why.contains("receipt-capable"))
        );
        assert!(report.record_path.is_none() && !target.exists());
        assert_eq!((disk.copies, disk.dirs, disk.removals), (0, 0, 0));
        let legacy = write(&request, &mut gate(), &mut disk);
        assert_eq!(legacy.state(), Some(State::Done), "{legacy:?}");
        assert_eq!(disk.copies, disk.removals);
        assert!(disk.copies > 0);
        for row in &request.rows {
            assert!(row.to.is_file() && !row.from.exists());
        }
    }
}

#[test]
fn legacy_cross_volume_group_edits_can_use_an_adapter_that_creates_its_own_copies() {
    let (_dir, old, new) = old_library("legacy-cross-direct-create");
    let mut request = plan_library(&old, &new).request();
    request.rows.retain(|row| row.kind != FileKind::Record);
    let mut disk = OriginalMoveAdapter::new(true, false);
    disk.direct_create = true;
    let moved = write(&request, &mut gate(), &mut disk);
    assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
    assert!(!old.join("Work.md").exists());
    let group = new.join("Work.md");
    assert!(moved.edited.contains(&group));
    let record = moved.record.unwrap();
    assert!(move_progress(&record, &group, "forward-copy-digest").is_some());
    assert!(move_progress(&record, &group, "forward-copy-owner").is_none());
    let back = undo(
        &moved.record_path.unwrap(),
        &record,
        &new,
        &mut gate(),
        &mut disk,
    );
    assert!(back.start_error.is_some());
    assert!(group.is_file() && !old.join("Work.md").exists());
}

#[test]
fn an_independent_legacy_copy_adapter_keeps_run_history_paired_during_transfer() {
    let (dir, old, _) = old_library("legacy-direct-history");
    let new = dir.join("new");
    let mut plan = plan_library(&old, &new);
    for row in &mut plan.rows {
        row.ticked = row.kind == FileKind::Record;
    }
    let req = plan.request();
    assert_eq!(req.rows.len(), 2);
    let mut disk = OriginalMoveAdapter::new(true, false);
    disk.direct_create = true;
    let result = write(&req, &mut gate(), &mut disk);
    assert_eq!(result.state(), Some(State::Done), "{result:?}");
    assert_eq!((disk.copies, disk.removals), (2, 2));
    for row in &req.rows {
        assert!(row.to.is_file() && !row.from.exists());
    }
}

#[test]
fn a_legacy_cross_volume_adapter_refuses_selected_history_pairs_before_copying() {
    let (dir, old, _) = old_library("legacy-cross-history");
    let new = dir.join("missing/new");
    let mut plan = plan_library(&old, &new);
    for row in &mut plan.rows {
        row.ticked = row.kind == FileKind::Record;
    }
    let request = plan.request();
    assert_eq!(request.rows.len(), 2);
    let source = old.clone();
    MOVE_VOLUME.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(move |folder| {
            Some(if folder.starts_with(&source) { 1 } else { 2 })
        }));
    });
    let mut disk = OriginalMoveAdapter::new(true, false);
    let report = write_with_locking(&request, &mut gate(), &mut disk, None, GateLocking::Toolkit);
    MOVE_VOLUME.with(|slot| *slot.borrow_mut() = None);
    assert!(
        report
            .start_error
            .is_some_and(|why| why.contains("receipt-capable"))
    );
    assert!(report.record_path.is_none() && !new.exists());
    assert_eq!((disk.copies, disk.dirs, disk.removals), (0, 0, 0));
    let legacy = write(&request, &mut gate(), &mut disk);
    assert_eq!(legacy.state(), Some(State::Done), "{legacy:?}");
    assert_eq!((disk.copies, disk.removals), (2, 2));
    for row in &request.rows {
        assert!(row.to.is_file() && !row.from.exists());
    }
}

#[test]
fn undo_reports_empty_folders_created_by_the_legacy_directory_hook() {
    let w = world("legacy-folders");
    let mut disk = OriginalMoveAdapter::new(false, false);
    let moved = write(&group_plan(&w).request(), &mut gate(), &mut disk);
    assert_eq!(moved.state(), Some(State::Done));
    let record = moved.record.unwrap();
    assert!(record.folders.contains(&w.work));
    let back = undo(
        &moved.record_path.unwrap(),
        &record,
        &w.library,
        &mut gate(),
        &mut disk,
    );
    assert_eq!(back.state(), Some(State::Undone));
    assert!(
        back.kept
            .iter()
            .any(|(path, reason)| path == &w.work
                && reason.contains("no directory ownership receipt"))
    );
    assert!(
        std::fs::read_dir(w.work.join("Tokyo"))
            .unwrap()
            .next()
            .is_none()
    );
}

#[test]
fn exact_body_expectations_preserve_a_literal_leading_bom_character() {
    let base = Path::new(".");
    let body = "\u{feff}# Group\n";
    let raw = Expected {
        exact: Some(format!("\u{feff}{body}")),
        ..Expected::default()
    };
    let expect = raw.for_body(true);
    assert_eq!(apply_edits_body(body, &[], &expect, base).unwrap(), body);
    assert!(apply_edits_body("# Group\n", &[], &expect, base).is_err());
}

#[test]
fn a_worker_calls_the_adapters_three_proof_aware_mutations() {
    #[derive(Default)]
    struct Counts {
        dirs: usize,
        copies: usize,
        removals: usize,
    }
    struct WorkerDisk {
        inner: Flaky,
        counts: Counts,
    }
    impl Files for WorkerDisk {
        fn provides_move_proofs(&self) -> bool {
            true
        }
        fn rename_new(&mut self, from: &Path, to: &Path) -> io::Result<()> {
            self.inner.rename_new(from, to)
        }
        fn create_new(&mut self, _: &Path, _: &[u8]) -> io::Result<()> {
            unreachable!("the worker must use the proof-aware copy hook")
        }
        fn create_move_copy(
            &mut self,
            to: &Path,
            bytes: &[u8],
            checkpoint: &mut dyn FnMut(&std::fs::File) -> io::Result<()>,
        ) -> io::Result<()> {
            self.counts.copies += 1;
            self.inner.create_move_copy(to, bytes, checkpoint)
        }
        fn read(&mut self, path: &Path) -> io::Result<Vec<u8>> {
            self.inner.read(path)
        }
        fn remove_file(&mut self, _: &Path) -> io::Result<()> {
            unreachable!("the worker must use the proof-aware removal hook")
        }
        fn remove_move_copy(
            &mut self,
            path: &Path,
            accept: &dyn Fn(&std::fs::File, &[u8]) -> bool,
        ) -> io::Result<()> {
            self.counts.removals += 1;
            self.inner.remove_move_copy(path, accept)
        }
        fn create_dir_all(&mut self, _: &Path) -> io::Result<()> {
            unreachable!("the worker must use the proof-aware directory hook")
        }
        fn create_move_dir_with_receipt(
            &mut self,
            path: &Path,
        ) -> io::Result<MoveDirectoryReceipt> {
            self.counts.dirs += 1;
            self.inner.create_move_dir_with_receipt(path)
        }
        fn remove_dir(&mut self, path: &Path) -> io::Result<()> {
            self.inner.remove_dir(path)
        }
    }
    let w = world("worker-adapter");
    let req = group_plan(&w).request();
    let caller = std::thread::current().id();
    let (report, counts) = std::thread::spawn(move || {
        assert_ne!(std::thread::current().id(), caller);
        let mut disk = WorkerDisk {
            inner: flaky(),
            counts: Counts::default(),
        };
        disk.inner.cross = true;
        let report = write_with_locking(&req, &mut gate(), &mut disk, None, GateLocking::Toolkit);
        (report, disk.counts)
    })
    .join()
    .unwrap();
    assert_eq!(report.state(), Some(State::Done), "{report:?}");
    assert!(counts.dirs > 0);
    assert_eq!(counts.copies, 2);
    assert_eq!(counts.removals, 2);
}

#[test]
fn an_oversized_group_added_after_review_refuses_the_whole_move() {
    let w = world("oversized-listing");
    let req = group_plan(&w).request();
    let large = w.library.join("oversized.md");
    put(&large, "- [A](Work/Tokyo/a.md)\n");
    std::fs::File::options()
        .write(true)
        .open(&large)
        .unwrap()
        .set_len(library::MAX_FILE_BYTES as u64 + 1)
        .unwrap();
    let report = write_with_locking(&req, &mut gate(), &mut flaky(), None, GateLocking::Toolkit);
    let why = report.start_error.expect("the group must be read in full");
    assert!(why.contains("oversized.md"), "{why}");
    assert!(w.library.join("Work/Tokyo/a.md").is_file());
    assert!(!w.work.exists());
    assert_eq!(text(&w.file), w.original);
    assert!(records(&w.library).is_empty());
}

#[cfg(unix)]
#[test]
fn a_fifo_listing_refuses_the_whole_move_without_waiting_for_a_writer() {
    let w = world("fifo-listing");
    let req = group_plan(&w).request();
    let path = w.library.join("fifo.md");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(path)
            .status()
            .unwrap()
            .success()
    );
    let (send, receive) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        send.send(preflight(&req, &mut gate())).unwrap();
    });
    let error = receive
        .recv_timeout(std::time::Duration::from_secs(2))
        .unwrap()
        .unwrap_err();
    reader.join().unwrap();
    assert!(error.contains("fifo.md"), "{error}");
    assert!(w.library.join("Work/Tokyo/a.md").is_file());
}

#[test]
fn a_note_open_with_unsaved_changes_refuses_the_move_too() {
    let w = world("opennote");
    let plan = group_plan(&w);
    let mut g = gate();
    g.open = vec![w.library.join("Work/b.md")];
    let report = do_write(&plan.request(), &mut g, &mut flaky());
    assert!(report.start_error.is_some_and(|e| e.contains("b.md")));
    assert!(
        w.library.join("Work/Tokyo/a.md").is_file(),
        "the other note did not go either"
    );
}

#[test]
fn a_source_that_changed_since_the_plan_refuses_before_the_first_file_moves() {
    let w = world("changed");
    let plan = group_plan(&w);
    put(
        &w.library.join("Work/b.md"),
        "# B, edited in another window\n",
    );
    let report = do_write(&plan.request(), &mut gate(), &mut flaky());
    let why = report.start_error.expect("refused");
    assert!(
        why.contains("has changed since this plan was made"),
        "{why}"
    );
    assert!(
        w.library.join("Work/Tokyo/a.md").is_file(),
        "the first note stayed too"
    );
    assert!(records(&w.library).is_empty());
}

#[test]
fn every_refusal_a_request_can_hit_leaves_nothing_moved_and_no_record() {
    // Each case edits a good request into a bad one.
    type Break = fn(&World, &mut Request);
    let cases: Vec<(&str, Break, &str)> = vec![
        (
            "a destination outside the library and the group's folder",
            |w, r| r.rows[0].to = w.dir.join("elsewhere/a.md"),
            "outside the library",
        ),
        (
            "a destination with a ..",
            |w, r| r.rows[0].to = w.work.join("../x/a.md"),
            "outside the library",
        ),
        (
            "a note that would become a library file",
            |w, r| r.rows[0].to = w.library.join("a.md"),
            "library file",
        ),
        (
            "a name that would change",
            |w, r| r.rows[0].to = w.work.join("Tokyo/renamed.md"),
            "change its name",
        ),
        (
            "an extension that is not a note's",
            |w, r| r.rows[0].to = w.work.join("Tokyo/a.txt"),
            "change its name",
        ),
        (
            "a folder that is a file",
            |w, r| {
                put(&w.work.join("Tokyo"), "a file where the folder goes");
                let _ = r;
            },
            "is a file where a folder",
        ),
        (
            "a path that is too long",
            |w, r| {
                r.rows[0].to = w.work.join("n".repeat(PATH_MAX_CHARS)).join("a.md");
            },
            "characters long",
        ),
        (
            "no library folder",
            |_, r| r.library = PathBuf::from("relative"),
            "no library folder",
        ),
        ("nothing ticked", |_, r| r.rows.clear(), "nothing is ticked"),
        (
            "the group's folder is the library folder",
            |w, r| {
                if let Some(g) = r.group.as_mut() {
                    g.home = w.library.clone();
                }
            },
            "library folder",
        ),
    ];
    for (name, break_it, expect) in cases {
        let w = world("refuse");
        let mut req = group_plan(&w).request();
        break_it(&w, &mut req);
        let report = do_write(&req, &mut gate(), &mut flaky());
        let why = report
            .start_error
            .unwrap_or_else(|| panic!("{name}: it was not refused"));
        assert!(why.contains(expect), "{name}: {why}");
        assert!(
            w.library.join("Work/Tokyo/a.md").is_file() && w.library.join("Work/b.md").is_file(),
            "{name}: a file moved"
        );
        assert_eq!(text(&w.file), w.original, "{name}: the library changed");
        assert!(
            records(&w.library).is_empty(),
            "{name}: a record was written"
        );
        let _ = std::fs::remove_dir_all(&w.dir);
    }
}

#[test]
fn a_library_file_refused_at_the_write_puts_every_file_back_and_the_library_as_it_was() {
    let w = world("rollback");
    let plan = group_plan(&w);
    let mut g = gate();
    g.fail_edit = Some(1);
    let report = do_write(&plan.request(), &mut g, &mut flaky());
    assert!(report.rolled_back.is_some(), "{report:?}");
    assert_eq!(report.put_back.len(), 2);
    assert!(report.not_put_back.is_empty());
    assert_eq!(text(&w.library.join("Work/Tokyo/a.md")), "# A\n");
    assert_eq!(text(&w.library.join("Work/b.md")), "# B\n");
    assert_eq!(
        text(&w.file),
        w.original,
        "not a byte of the library file differs"
    );
    assert!(
        !w.work.join("Tokyo").exists(),
        "the folders the run made are gone"
    );
    let record = runs::load(&report.record_path.expect("a record"), &w.library).expect("it reads");
    assert_eq!(record.state, State::Undone, "nothing is left to undo");
    assert!(record.moved.expect("move").files.iter().all(|f| !f.done));
}

#[test]
fn a_rollback_that_cannot_write_a_file_back_leaves_its_notes_where_it_says_they_are() {
    // Two library files need lines rewritten. The second is refused after the first was written,
    // and the first cannot be written back: its notes stay where its lines now name them.
    let (dir, old, new) = old_library("stuck");
    put(
        &old.join("Home.md"),
        &format!(
            "# Home\n\nhome: Home\n\n- [H](<{}>)\n",
            slashes(&old.join("Home/h.md"))
        ),
    );
    let plan = plan_library(&old, &new);
    let mut g = gate();
    g.fail_edit = Some(2);
    g.fail_restore = true;
    let report = do_write(&plan.request(), &mut g, &mut flaky());
    assert!(report.rolled_back.is_some(), "{report:?}");
    assert!(!report.not_put_back.is_empty(), "{report:?}");
    // Home.md was written first (it sorts first), so its note is where its line says.
    let home = text(&new.join("Home.md"));
    assert!(home.contains("(Home/h.md)"), "{home}");
    assert!(
        new.join("Home/h.md").is_file(),
        "the note stays where the written line leads"
    );
    assert!(
        library::read(&new)
            .groups
            .iter()
            .flat_map(|g| &g.entries)
            .filter(|e| e.title == "H")
            .all(|e| !e.missing),
        "no link of the written file is left dangling"
    );
    let record = runs::load(&report.record_path.expect("a record"), &new).expect("it reads");
    assert_eq!(record.state, State::LinksPending);
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn a_file_that_cannot_be_put_back_is_reported_and_the_record_still_undoes_it() {
    let w = world("putback");
    let plan = group_plan(&w);
    let mut g = gate();
    g.fail_edit = Some(1);
    let mut files = flaky();
    // The first two renames go forward; every one after that (the put-back) fails.
    files.fail_renames_from = Some(3);
    let report = do_write(&plan.request(), &mut g, &mut files);
    assert!(report.rolled_back.is_some());
    assert_eq!(report.not_put_back.len(), 2, "{report:?}");
    assert!(w.work.join("Tokyo/a.md").is_file(), "it is where it says");
    let path = report.record_path.expect("a record");
    let record = runs::load(&path, &w.library).expect("it reads");
    assert_eq!(record.state, State::LinksPending);
    assert!(
        record
            .moved
            .as_ref()
            .expect("move")
            .files
            .iter()
            .all(|f| f.done)
    );
    // Undo, with a healthy disk, finishes what the put-back could not.
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.start_error, None, "{back:?}");
    assert_eq!(text(&w.library.join("Work/Tokyo/a.md")), "# A\n");
    assert_eq!(text(&w.file), w.original);
}

// ---- across a volume -----------------------------------------------------------------------------

#[test]
fn across_a_volume_the_copy_is_read_back_and_the_source_goes_only_after_the_lines_are_written() {
    let w = world("cross");
    let plan = group_plan(&w);
    let mut g = gate();
    g.probe = Some(w.library.join("Work/Tokyo/a.md"));
    let mut files = flaky();
    files.cross = true;
    let report = do_write(&plan.request(), &mut g, &mut files);
    assert!(
        report.failed.is_empty() && report.rolled_back.is_none(),
        "{report:?}"
    );
    assert_eq!(
        g.probe_seen,
        vec![true],
        "the source was still there while the lines were written"
    );
    assert_eq!(text(&w.work.join("Tokyo/a.md")), "# A\n");
    assert!(
        !w.library.join("Work/Tokyo/a.md").exists(),
        "and gone after"
    );
    assert!(report.leftovers.is_empty());
}

#[test]
fn a_copy_that_does_not_read_back_the_same_is_kept_with_the_untouched_source() {
    let w = world("corrupt");
    let plan = group_plan(&w);
    let mut files = flaky();
    files.cross = true;
    files.corrupt = Some(b"# damaged\n".to_vec());
    let report = do_write(&plan.request(), &mut gate(), &mut files);
    assert_eq!(report.failed.len(), 2, "{report:?}");
    assert!(report.failed[0].why.contains("could not be verified"));
    assert_eq!(text(&w.work.join("Tokyo/a.md")), "# damaged\n");
    assert!(
        report
            .record
            .unwrap()
            .originals
            .iter()
            .any(|step| step.text == "conflict")
    );
    assert_eq!(text(&w.library.join("Work/Tokyo/a.md")), "# A\n");
    assert_eq!(
        text(&w.file),
        w.original,
        "no line changed for a note that did not move"
    );
}

#[test]
fn a_refused_library_file_removes_the_copies_and_keeps_every_source() {
    let w = world("crossrefused");
    let plan = group_plan(&w);
    let mut g = gate();
    g.fail_edit = Some(1);
    let mut files = flaky();
    files.cross = true;
    let report = do_write(&plan.request(), &mut g, &mut files);
    assert!(report.rolled_back.is_some());
    assert!(!w.work.join("Tokyo/a.md").exists() && !w.work.join("Food/b.md").exists());
    assert_eq!(text(&w.library.join("Work/Tokyo/a.md")), "# A\n");
    assert_eq!(text(&w.library.join("Work/b.md")), "# B\n");
    assert_eq!(text(&w.file), w.original);
}

#[test]
fn an_old_copy_that_cannot_be_removed_is_reported_and_the_note_is_listed_at_its_new_place() {
    let w = world("leftover");
    let plan = group_plan(&w);
    let mut files = flaky();
    files.cross = true;
    files.fail_remove = vec![w.library.join("Work/Tokyo/a.md")];
    let report = do_write(&plan.request(), &mut gate(), &mut files);
    assert_eq!(report.leftovers.len(), 1);
    assert!(report.leftovers[0].why.contains("could not be removed"));
    assert!(w.library.join("Work/Tokyo/a.md").is_file() && w.work.join("Tokyo/a.md").is_file());
    assert!(text(&w.file).contains(&slashes(&w.work.join("Tokyo/a.md"))));
    assert!(
        w.library.join("Work/Tokyo").is_dir(),
        "its folder holds the old copy, so it stays"
    );
}

#[test]
fn a_source_changed_while_it_was_being_copied_is_kept_and_reported() {
    let w = world("changedcopy");
    let plan = group_plan(&w);
    let mut files = flaky();
    files.cross = true;
    files.change_after_copy = Some((
        w.library.join("Work/Tokyo/a.md"),
        "# A, edited meanwhile\n".to_string(),
    ));
    let report = do_write(&plan.request(), &mut gate(), &mut files);
    assert!(
        report
            .leftovers
            .iter()
            .any(|f| f.why.contains("changed while it was being moved")),
        "{report:?}"
    );
    assert_eq!(
        text(&w.library.join("Work/Tokyo/a.md")),
        "# A, edited meanwhile\n"
    );
}

// ---- outside notes ---------------------------------------------------------------------------------

#[test]
fn a_ticked_note_from_outside_moves_and_only_its_own_empty_folder_goes() {
    let w = world("outmove");
    let elsewhere = w.dir.join("Documents/old");
    put(&elsewhere.join("plan.md"), "# Plan\n");
    put(
        &w.file,
        &format!(
            "# Work\n\nhome: {}\n\n- [Plan]({})\n",
            slashes(&w.work),
            slashes(&elsewhere.join("plan.md"))
        ),
    );
    let mut plan = group_plan(&w);
    plan.set_ticked(0, true);
    let report = do_write(&plan.request(), &mut gate(), &mut flaky());
    assert!(report.failed.is_empty(), "{report:?}");
    assert_eq!(text(&w.work.join("plan.md")), "# Plan\n");
    assert!(!elsewhere.exists(), "the folder it left empty went");
    assert!(w.dir.join("Documents").is_dir(), "but not the one above it");
    let record = runs::load(&report.record_path.expect("a record"), &w.library).expect("record");
    assert!(
        record.moved.expect("move").files[0].outside,
        "the record says it came from outside"
    );
}

// ---- the library moves -------------------------------------------------------------------------------

/// An old library with two groups, notes in folders, a record of an earlier run, and a file that
/// is nobody's note; and a new, empty library folder.
fn old_library(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
    let dir = scratch(tag);
    let old = dir.join("old");
    let new = dir.join("new");
    put(&old.join("Work/a.md"), "# A\n");
    put(&old.join("Work/Tokyo/t.md"), "# T\n");
    put(&old.join("Home/h.md"), "# H\n");
    put(&old.join("Work/picture.png"), "png");
    put(
        &old.join("Work.md"),
        &format!(
            "# Work\n\nhome: Work\n\n- [A](Work/a.md)\n\n## Tokyo\n\n- [T](<{}>)\n",
            slashes(&old.join("Work/Tokyo/t.md"))
        ),
    );
    put(
        &old.join("Home.md"),
        "# Home\n\nhome: Home\n\n- [H](Home/h.md)\n",
    );
    put(
        &old.join(runs::RUNS_DIR)
            .join("2026-01-01T00-00-00Z-split.json"),
        &sample_record(&old).to_json(&old),
    );
    put(
        &old.join(runs::RUNS_DIR)
            .join("2026-01-01T00-00-00Z-split.done"),
        "x\n",
    );
    std::fs::create_dir_all(&new).expect("new");
    (dir, old, new)
}

#[test]
fn moving_128_histories_excludes_run_writers_with_a_small_descriptor_budget() {
    #[cfg(unix)]
    if crate::files::test_at_low_descriptor_limit(
        "moves::tests::moving_128_histories_excludes_run_writers_with_a_small_descriptor_budget",
    ) {
        return;
    }
    let (dir, old, new) = old_library("many-histories");
    let unrelated = dir.join("unrelated");
    let unrelated_record = sample_record(&unrelated).create(&unrelated).unwrap();
    let text = sample_record(&old).to_json(&old);
    for i in 1..128 {
        let name = format!("2026-01-01T00-00-00Z-split-{i}.json");
        put(&old.join(runs::RUNS_DIR).join(name), &text);
    }
    let request = plan_library(&old, &new).request();
    assert_eq!(
        request
            .rows
            .iter()
            .filter(|row| row.kind == FileKind::Record && has_extension(&row.from, &["json"]))
            .count(),
        128
    );
    runs::HISTORY_ADMISSION_SCOPE.with(|slot| *slot.borrow_mut() = Some("many-histories".into()));
    crate::files::MOVE_ADMISSION_SCOPE
        .with(|slot| *slot.borrow_mut() = Some("many-histories".into()));

    let busy = runs::RunLock::for_write(&unrelated_record).unwrap();
    let refused = do_write(&request, &mut gate(), &mut flaky());
    assert!(
        refused.start_error.is_some() && refused.record_path.is_none(),
        "{refused:?}"
    );
    assert!(
        request
            .rows
            .iter()
            .all(|row| row.from.is_file() && !row.to.exists())
    );
    drop(busy);

    let competing = unrelated_record.clone();
    MOVE_CHECKPOINT.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(move |_| {
            assert_eq!(
                runs::RunLock::for_write(&competing).err().map(|e| e.kind()),
                Some(io::ErrorKind::WouldBlock),
            );
            true
        }));
    });
    let moved = do_write(&request, &mut gate(), &mut flaky());
    MOVE_CHECKPOINT.with(|slot| *slot.borrow_mut() = None);
    assert_eq!(moved.state(), Some(State::Done), "{moved:?}");
    assert!(
        request
            .rows
            .iter()
            .all(|row| row.to.is_file() && !row.from.exists())
    );
    let undone = undo(
        &moved.record_path.unwrap(),
        &moved.record.unwrap(),
        &new,
        &mut gate(),
        &mut flaky(),
    );
    assert_eq!(undone.state(), Some(State::Undone), "{undone:?}");
    assert!(
        request
            .rows
            .iter()
            .all(|row| row.from.is_file() && !row.to.exists())
    );
    assert!(runs::RunLock::for_write(&unrelated_record).is_ok());
    runs::HISTORY_ADMISSION_SCOPE.with(|slot| *slot.borrow_mut() = None);
    crate::files::MOVE_ADMISSION_SCOPE.with(|slot| *slot.borrow_mut() = None);
}

#[test]
fn the_library_plan_has_the_library_files_the_notes_inside_and_the_records_and_nothing_outside() {
    let (dir, old, new) = old_library("libplan");
    let outside = dir.join("Elsewhere/o.md");
    put(&outside, "# O\n");
    let mut text = text(&old.join("Home.md"));
    text.push_str(&format!("- [O]({})\n", slashes(&outside)));
    put(&old.join("Home.md"), &text);
    let plan = plan_library(&old, &new);
    assert_eq!(plan.blocked, None);
    assert_eq!(plan.start, Start::Library);
    let kinds = |k: FileKind| plan.rows.iter().filter(|r| r.kind == k).count();
    assert_eq!(kinds(FileKind::Library), 2);
    assert_eq!(kinds(FileKind::Note), 3);
    assert_eq!(kinds(FileKind::Record), 2);
    assert!(
        plan.rows.iter().all(|r| r.from != outside),
        "nothing outside it"
    );
    assert_eq!(plan.others, 1, "the picture stays behind and is counted");
    let t = plan
        .rows
        .iter()
        .find(|r| r.from.ends_with("t.md"))
        .expect("t");
    assert_eq!(t.to, new.join("Work/Tokyo/t.md"));
    assert!(plan.rows.iter().all(|r| r.ticked));
}

#[test]
fn a_library_plan_between_folders_that_hold_one_another_or_are_one_is_blocked() {
    let (dir, old, _) = old_library("libnest");
    assert!(plan_library(&old, &old).blocked.is_some());
    assert!(plan_library(&old, &old.join("inside")).blocked.is_some());
    assert!(plan_library(&old, &dir).blocked.is_some());
    assert!(
        plan_library(&dir.join("missing"), &dir.join("new"))
            .blocked
            .is_some()
    );
}

#[test]
fn a_library_move_takes_the_library_files_the_notes_and_the_records_and_keeps_every_link() {
    let (dir, old, new) = old_library("libwrite");
    let before_work = text(&old.join("Work.md"));
    let plan = plan_library(&old, &new);
    let report = do_write(&plan.request(), &mut gate(), &mut flaky());
    assert_eq!(report.start_error, None);
    assert!(
        report.failed.is_empty() && report.rolled_back.is_none(),
        "{report:?}"
    );
    assert_eq!(text(&new.join("Work/a.md")), "# A\n");
    assert_eq!(text(&new.join("Home/h.md")), "# H\n");
    assert!(new.join("Work.md").is_file() && !old.join("Work.md").exists());
    // A relative link stays as it was written; the absolute one is made relative to the new
    // folder; the group's folder line, relative, is untouched.
    let after = text(&new.join("Work.md"));
    assert!(after.contains("- [A](Work/a.md)"), "{after}");
    assert!(after.contains("(Work/Tokyo/t.md)"), "{after}");
    assert!(
        !after.contains(&slashes(&old)),
        "no path of the old folder is left: {after}"
    );
    assert!(after.contains("home: Work"), "{after}");
    assert_ne!(after, before_work);
    let lib = library::read(&new);
    assert!(
        lib.groups
            .iter()
            .flat_map(|g| &g.entries)
            .all(|e| !e.missing),
        "every link leads to a file"
    );
    // The records of earlier runs went with it, and this run's own is among them.
    assert_eq!(records(&new).len(), 2);
    assert!(
        new.join(runs::RUNS_DIR)
            .join("2026-01-01T00-00-00Z-split.done")
            .is_file()
    );
    // The old folder keeps what was nobody's note, and so does the folder that holds it.
    assert!(old.join("Work/picture.png").is_file());
    assert!(old.join("Work").is_dir());
    assert!(!old.join("Home").exists(), "an empty folder goes");
    assert!(!old.join("Work/Tokyo").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_library_file_whose_name_is_taken_stays_and_its_notes_are_linked_from_where_it_is() {
    let (dir, old, new) = old_library("libtaken");
    put(&new.join("Home.md"), "# Another Home\n");
    let plan = plan_library(&old, &new);
    let row = plan
        .rows
        .iter()
        .find(|r| r.from.ends_with("Home.md"))
        .expect("row");
    assert_eq!(row.verdict, Verdict::Taken);
    assert!(!row.ticked);
    let report = do_write(&plan.request(), &mut gate(), &mut flaky());
    assert!(report.failed.is_empty(), "{report:?}");
    assert_eq!(
        text(&new.join("Home.md")),
        "# Another Home\n",
        "never replaced"
    );
    let stays = text(&old.join("Home.md"));
    assert!(stays.contains(&slashes(&new.join("Home/h.md"))), "{stays}");
    assert!(new.join("Home/h.md").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- undo --------------------------------------------------------------------------------------------

#[test]
fn undo_puts_every_file_back_and_every_line_as_it_said_and_the_folders_it_removed() {
    let w = world("undo");
    let plan = group_plan(&w);
    let report = do_write(&plan.request(), &mut gate(), &mut flaky());
    let path = report.record_path.expect("record");
    let record = runs::load(&path, &w.library).expect("record");
    let question = prepare(&record, &w.library);
    assert!(question.acts() && question.rows.len() == 2);
    assert!(
        question.sentence().contains("2 files back"),
        "{}",
        question.sentence()
    );
    assert!(
        question.sentence().contains("folders again")
            || question.sentence().contains("folder again")
    );
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.start_error, None, "{back:?}");
    assert_eq!(text(&w.library.join("Work/Tokyo/a.md")), "# A\n");
    assert_eq!(text(&w.library.join("Work/b.md")), "# B\n");
    assert_eq!(
        text(&w.file),
        w.original,
        "every line is what it said, to the byte"
    );
    assert!(
        !w.work.join("Tokyo").exists() && !w.work.join("Food").exists(),
        "the run's folders went"
    );
    assert_eq!(
        runs::load(&path, &w.library).expect("record").state,
        State::Undone
    );
    // Twice is refused.
    let again = undo(
        &path,
        &runs::load(&path, &w.library).expect("record"),
        &w.library,
        &mut gate(),
        &mut flaky(),
    );
    assert!(
        again
            .start_error
            .is_some_and(|e| e.contains("undone already"))
    );
}

#[test]
fn undo_of_a_library_move_puts_the_library_back_exactly() {
    let (dir, old, new) = old_library("libundo");
    let before: Vec<(PathBuf, String)> = [
        "Work.md",
        "Home.md",
        "Work/a.md",
        "Home/h.md",
        "Work/Tokyo/t.md",
    ]
    .iter()
    .map(|n| (old.join(n), text(&old.join(n))))
    .collect();
    let plan = plan_library(&old, &new);
    let report = do_write(&plan.request(), &mut gate(), &mut flaky());
    let path = report.record_path.expect("record");
    let record = runs::load(&path, &new).expect("record");
    let back = undo(&path, &record, &new, &mut gate(), &mut flaky());
    assert_eq!(back.start_error, None, "{back:?}");
    assert!(
        back.failed.is_empty() && back.rolled_back.is_none(),
        "{back:?}"
    );
    for (file, was) in &before {
        assert_eq!(&text(file), was, "{}", file.display());
    }
    assert!(
        old.join(runs::RUNS_DIR)
            .join("2026-01-01T00-00-00Z-split.json")
            .is_file()
    );
    assert!(!new.join("Work.md").exists() && !new.join("Work").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- a record's signature (ROADMAP I14, `runs/seal.rs`) -------------------------------------------

/// The record of a move as a process started later reads it, with its signature taken off when
/// `unsign` says so: a record from before signing.
fn read_later(path: &Path, library: &Path, unsign: bool) -> Record {
    runs::forget(&runs::load(path, library).expect("record"));
    if unsign {
        let unsigned = runs::without_signature(&text(path));
        assert_ne!(unsigned, text(path), "it was signed");
        std::fs::write(path, unsigned).expect("written");
    }
    runs::load(path, library).expect("record")
}

#[test]
fn a_move_is_signed_and_one_from_before_signing_is_not_undone() {
    let w = world("unsigned");
    let report = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    let path = report.record_path.expect("record");
    assert!(text(&path).contains("\"signature\": \"hmac-sha256-v1:"));
    let signed = read_later(&path, &w.library, false);
    assert_eq!(runs::standing(&signed), runs::Standing::Signed);
    assert!(prepare(&signed, &w.library).acts());
    // Without its signature nothing goes back: the files would be moved by their paths, which
    // nothing holds inside the library folder while it is done.
    let record = read_later(&path, &w.library, true);
    assert_eq!(runs::standing(&record), runs::Standing::Unsigned);
    let plan = prepare(&record, &w.library);
    assert_eq!(plan.refusal.as_deref(), Some(runs::UNSIGNED_MOVE));
    assert!(!plan.acts());
    let unsigned = text(&path);
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.start_error.as_deref(), Some(runs::UNSIGNED_MOVE));
    assert!(back.moved.is_empty() && !back.closed, "{back:?}");
    assert!(!w.library.join("Work/Tokyo/a.md").exists() && !w.library.join("Work/b.md").exists());
    assert_eq!(text(&path), unsigned, "the record is as it was");
    let _ = std::fs::remove_dir_all(&w.dir);
}

#[test]
fn a_library_move_from_before_signing_is_not_undone_into_the_folder_its_record_names() {
    let (dir, old, new) = old_library("unsignedlib");
    let report = do_write(
        &plan_library(&old, &new).request(),
        &mut gate(),
        &mut flaky(),
    );
    let path = report.record_path.expect("record");
    let record = read_later(&path, &new, true);
    let plan = prepare(&record, &new);
    assert_eq!(plan.refusal.as_deref(), Some(runs::UNSIGNED_MOVE));
    assert!(!plan.acts());
    let back = undo(&path, &record, &new, &mut gate(), &mut flaky());
    assert_eq!(back.start_error.as_deref(), Some(runs::UNSIGNED_MOVE));
    assert!(back.moved.is_empty() && !back.closed, "{back:?}");
    assert!(new.join("Work.md").is_file() && new.join("Work/a.md").is_file());
    assert!(!old.join("Work.md").exists() && !old.join("Work/a.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_signed_move_changed_by_hand_is_refused_and_nothing_moves() {
    let w = world("forged");
    let report = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    let path = report.record_path.expect("record");
    let genuine = text(&path);
    // The place one file goes back to, changed to another name in the library.
    let forged = genuine.replace("Work/b.md", "Work/c.md");
    assert_ne!(forged, genuine);
    std::fs::write(&path, &forged).expect("written");
    let record = runs::load(&path, &w.library).expect("record");
    assert_eq!(runs::standing(&record), runs::Standing::Refused);
    let plan = prepare(&record, &w.library);
    assert_eq!(plan.refusal.as_deref(), Some(runs::RECORD_NOT_CHECKED));
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.start_error.as_deref(), Some(runs::RECORD_NOT_CHECKED));
    assert!(back.moved.is_empty() && !back.closed, "{back:?}");
    assert!(!w.library.join("Work/b.md").exists() && !w.library.join("Work/c.md").exists());
    assert_eq!(text(&path), forged, "the record is as it was");
    let _ = std::fs::remove_dir_all(&w.dir);
}

#[test]
fn an_edited_note_blocks_the_whole_undo_and_leaves_the_group_unchanged() {
    let w = world("undochanged");
    let report = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    let path = report.record_path.expect("record");
    put(
        &w.work.join("Tokyo/a.md"),
        "# A, which I have written more in\n",
    );
    let record = runs::load(&path, &w.library).expect("record");
    let question = prepare(&record, &w.library);
    assert!(question.rows.is_empty() && question.refusal.is_some());
    assert!(question.kept[0].1.contains("changed since"));
    let group = text(&w.file);
    let journal = text(&path);
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(
        text(&w.work.join("Tokyo/a.md")),
        "# A, which I have written more in\n"
    );
    assert!(back.start_error.is_some() && back.moved.is_empty());
    assert_eq!(text(&w.work.join("Food/b.md")), "# B\n");
    assert!(!w.library.join("Work/b.md").exists());
    assert_eq!(text(&w.file), group);
    assert_eq!(text(&path), journal);
    assert!(back.kept.iter().any(|(p, _)| p.ends_with("a.md")));
}

#[test]
fn retry_after_freeing_an_occupied_name_returns_the_whole_move() {
    let w = world("partial-group-retry");
    let moved = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    let path = moved.record_path.unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    let occupied = w.library.join("Work/b.md");
    put(&occupied, "An occupied name\n");
    let group = text(&w.file);
    let journal = text(&path);
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.state(), Some(State::Done), "{back:?}");
    assert!(back.start_error.is_some());
    assert!(
        back.kept
            .iter()
            .any(|(_, why)| why.replace('\\', "/").contains(&slashes(&occupied))),
        "{:?}",
        back.kept
    );
    assert_eq!(text(&w.work.join("Tokyo/a.md")), "# A\n");
    assert_eq!(text(&w.file), group);
    assert_eq!(text(&path), journal);
    std::fs::remove_file(&occupied).unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    let retry = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(retry.state(), Some(State::Undone), "{retry:?}");
    assert_eq!(text(&w.library.join("Work/Tokyo/a.md")), "# A\n");
    assert_eq!(text(&occupied), "# B\n");
    assert_eq!(text(&w.file), w.original);
}

fn mark_reverse_receipt(record: &mut Record, path: &Path, step: &str, proof: &Proof) {
    record.originals.push(runs::Original {
        path: path.to_path_buf(),
        sha256: proof.owner.clone(),
        written: proof.digest.clone(),
        text: step.into(),
        len: 0,
        bom: false,
    });
}

fn return_before_restart(record: &mut Record, from: &Path, to: &Path) {
    let proof = Proof::read(from).unwrap();
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::rename(from, to).unwrap();
    record.state = State::UndoPending;
    mark_reverse_receipt(record, to, "reverse-source", &proof);
}

fn interrupted_partial_group(tag: &str) -> (World, PathBuf, Record, Proof) {
    let w = world(tag);
    let moved = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done));
    let path = moved.record_path.unwrap();
    let mut record = moved.record.unwrap();
    let home = w.library.join("Work/Tokyo/a.md");
    let forward = w.work.join("Tokyo/a.md");
    return_before_restart(&mut record, &forward, &home);
    let change = record
        .moved
        .as_ref()
        .unwrap()
        .changes
        .iter()
        .find(|change| change.edit.before.contains("Work/Tokyo/a.md"))
        .unwrap();
    let before = Proof::read(&w.file).unwrap();
    let partial = text(&w.file).replace(&change.edit.after, &change.edit.before);
    put(&w.file, &partial);
    let after = Proof::read(&w.file).unwrap();
    assert_ne!(before.digest, after.digest);
    mark_reverse_receipt(&mut record, &w.file, "reverse-edit-before-owner", &before);
    mark_reverse_receipt(&mut record, &w.file, "reverse-edit-owner", &after);
    record.close(&path, &w.library).unwrap();
    let record = runs::load(&path, &w.library).unwrap();
    (w, path, record, after)
}

#[test]
fn a_default_gate_rewrite_uses_the_new_group_receipt_after_restart() {
    let (w, path, record, _) = interrupted_partial_group("default-group-receipt");
    let result = undo(
        &path,
        &record,
        &w.library,
        &mut InheritedRewriteGate(gate()),
        &mut flaky(),
    );
    assert_eq!(result.state(), Some(State::Undone), "{result:?}");
    assert_eq!(text(&w.file), w.original);
}

#[test]
fn retry_authenticates_the_group_visible_before_a_staged_reverse_rewrite() {
    let (w, path, record, prior) = interrupted_partial_group("before-reverse-rewrite");
    STOP_AFTER_MOVE_EDIT_CHECKPOINT.with(|slot| *slot.borrow_mut() = Some(w.file.clone()));
    let interrupted = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    STOP_AFTER_MOVE_EDIT_CHECKPOINT.with(|slot| *slot.borrow_mut() = None);
    assert!(interrupted.close_error.is_some());
    assert!(prior.is_at(&w.file));
    let record = runs::load(&path, &w.library).unwrap();
    assert_ne!(
        recorded_proof(&record, &w.file, "reverse-edit-owner"),
        Some(prior.clone())
    );
    assert_eq!(
        recorded_proof(&record, &w.file, "reverse-edit-before-owner"),
        Some(prior)
    );
    let result = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(result.state(), Some(State::Undone), "{result:?}");
    assert_eq!(text(&w.file), w.original);
}

#[test]
fn an_already_returned_group_can_still_list_its_notes_at_the_forward_paths() {
    let (_dir, old, new) = old_library("group-listings-at-returned-path");
    let moved = do_write(
        &plan_library(&old, &new).request(),
        &mut gate(),
        &mut flaky(),
    );
    assert_eq!(moved.state(), Some(State::Done));
    let path = moved.record_path.unwrap();
    let mut record = moved.record.unwrap();
    let group = old.join("Work.md");
    return_before_restart(&mut record, &new.join("Work.md"), &group);
    let partial = text(&group)
        .replace(
            "(Work/a.md)",
            &format!("(<{}>)", slashes(&new.join("Work/a.md"))),
        )
        .replace(
            "(Work/Tokyo/t.md)",
            &format!("(<{}>)", slashes(&new.join("Work/Tokyo/t.md"))),
        );
    put(&group, &partial);
    mark_reverse_receipt(
        &mut record,
        &group,
        "reverse-edit-owner",
        &Proof::read(&group).unwrap(),
    );
    record.close(&path, &new).unwrap();
    let record = runs::load(&path, &new).unwrap();
    let result = undo(&path, &record, &new, &mut gate(), &mut flaky());
    assert_eq!(result.state(), Some(State::Undone), "{result:?}");
    let listing = library::parse_checked(&text(&group), &old).unwrap();
    assert_eq!(
        listing
            .entries
            .iter()
            .map(|entry| &entry.path)
            .collect::<Vec<_>>(),
        [&old.join("Work/a.md"), &old.join("Work/Tokyo/t.md")]
    );
    assert_eq!(text(&old.join("Work/a.md")), "# A\n");
}

#[test]
fn undo_leaves_an_unchanged_relative_group_in_place_if_a_note_cannot_return() {
    let (_dir, old, new) = old_library("relative-group-refusal");
    let moved = do_write(
        &plan_library(&old, &new).request(),
        &mut gate(),
        &mut flaky(),
    );
    assert_eq!(moved.state(), Some(State::Done));
    let path = moved.record_path.unwrap();
    let record = moved.record.unwrap();
    let group = new.join("Home.md");
    let edited_note = new.join("Home/h.md");
    assert!(move_progress(&record, &group, "forward-edit").is_none());
    put(&edited_note, "# H with new changes\n");
    let group_text = text(&group);
    let journal = text(&path);
    let mut disk = flaky();
    let refused = undo(&path, &record, &new, &mut gate(), &mut disk);
    assert!(refused.start_error.is_some());
    assert_eq!(disk.renames, 0);
    assert!(!old.join("Home.md").exists() && edited_note.is_file());
    assert_eq!(text(&group), group_text);
    assert_eq!(text(&path), journal);
}

#[test]
fn final_undo_check_refuses_a_proved_group_whose_listing_still_names_the_forward_path() {
    let w = world("final-undo-listing");
    let moved = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    assert_eq!(moved.state(), Some(State::Done));
    let path = moved.record_path.unwrap();
    let (mut record, revision) = runs::load_with_revision(&path, &w.library).unwrap();
    let forward = w.work.join("Food/b.md");
    let home = w.library.join("Work/b.md");
    std::fs::create_dir_all(home.parent().unwrap()).unwrap();
    std::fs::rename(&forward, &home).unwrap();
    let targets = crate::files::MoveTargets::acquire([], &Default::default(), 0).unwrap();
    record.state = State::Undone;
    let mut journal = Journal {
        lock: runs::RunLock::for_write(&path).unwrap().into(),
        record,
        path,
        library: w.library,
        revision,
        undo: true,
        legacy_hooks: false,
        legacy_copies: BTreeMap::new(),
        skip_oversized: false,
        targets: &targets,
        final_groups: Some(vec![(w.file.clone(), Proof::read(&w.file).unwrap())]),
    };
    let mut report = Report {
        moved: vec![(forward, home.clone())],
        ..Report::default()
    };
    assert!(journal.flush(&mut report));
    assert_eq!(
        runs::load(&journal.path, &journal.library).unwrap().state,
        State::UndoPending
    );
    assert!(
        report
            .not_put_back
            .iter()
            .any(|failure| failure.path == home)
    );
}

#[test]
fn undo_keeps_a_note_whose_line_was_edited_or_that_another_line_lists() {
    let w = world("undolines");
    let report = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    let path = report.record_path.expect("record");
    let record = runs::load(&path, &w.library).expect("record");
    // The owner retitled one line, and another library file lists the other note.
    let edited = text(&w.file).replace("- [A](", "- [Asakusa](");
    put(&w.file, &edited);
    put(
        &w.library.join("Money.md"),
        &format!(
            "# Money\n\n- [B again]({})\n",
            slashes(&w.work.join("Food/b.md"))
        ),
    );
    let question = prepare(&record, &w.library);
    assert!(question.rows.is_empty(), "{question:?}");
    let why: Vec<&str> = question.kept.iter().map(|(_, w)| w.as_str()).collect();
    assert!(why.contains(&"its line was edited since"), "{why:?}");
    assert!(
        why.contains(&"another line in the library lists it"),
        "{why:?}"
    );
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert!(w.work.join("Tokyo/a.md").is_file() && w.work.join("Food/b.md").is_file());
    assert!(back.moved.is_empty());
}

#[test]
fn undo_keeps_a_note_when_something_is_at_its_old_place_or_its_folder_is_gone() {
    let w = world("undoplace");
    let report = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    let path = report.record_path.expect("record");
    let mut record = runs::load(&path, &w.library).expect("record");
    if let Some(m) = record.moved.as_mut() {
        m.emptied.clear();
    }
    // Saved as the run's own record: one only record in memory has no signature, and a move
    // with none is not undone at all (ROADMAP I14).
    record.close(&path, &w.library).expect("saved");

    put(&w.library.join("Work/Tokyo/a.md"), "# somebody else's\n");
    let question = prepare(&record, &w.library);
    assert!(
        question
            .kept
            .iter()
            .any(|(_, w)| w == "there is already a file at its old place"
                || w.contains("old place already"))
    );
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(
        text(&w.library.join("Work/Tokyo/a.md")),
        "# somebody else's\n",
        "never replaced"
    );
    assert!(w.work.join("Tokyo/a.md").is_file());
    assert!(back.kept.len() == 1);
    // A folder the run did not remove, that is gone, is not made again.
    std::fs::remove_dir_all(w.library.join("Work")).expect("removed");
    let question = prepare(&record, &w.library);
    assert!(
        question
            .kept
            .iter()
            .any(|(_, w)| w.contains("folder it came from is gone")),
        "{question:?}"
    );
}

#[test]
fn a_record_with_a_path_it_may_not_name_refuses_the_whole_undo() {
    let w = world("hostile");
    let report = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    let path = report.record_path.expect("record");
    let good = runs::load(&path, &w.library).expect("record");
    type Break = fn(&World, &mut Record);
    let cases: Vec<(&str, Break)> = vec![
        ("a destination outside the library", |w, r| {
            r.moved.as_mut().expect("m").files[0].to = w.dir.join("other/a.md");
        }),
        ("a destination with a ..", |w, r| {
            r.moved.as_mut().expect("m").files[0].to = w.work.join("../x/a.md");
        }),
        ("a source outside, not said to be", |w, r| {
            r.moved.as_mut().expect("m").files[0].from = w.dir.join("Documents/a.md");
        }),
        ("a source with a ..", |w, r| {
            r.moved.as_mut().expect("m").files[0].from = w.library.join("Work/../../a.md");
        }),
        ("a file that would change its name", |w, r| {
            r.moved.as_mut().expect("m").files[0].from = w.library.join("Work/Tokyo/z.md");
        }),
        ("a note that is not Markdown", |w, r| {
            let f = &mut r.moved.as_mut().expect("m").files[0];
            f.to = w.work.join("Tokyo/a.exe");
            f.from = w.library.join("Work/Tokyo/a.exe");
        }),
        ("a line in a file that is not a library file", |w, r| {
            r.moved.as_mut().expect("m").changes[0].file = w.dir.join("notes.md");
        }),
        ("a folder that holds no file it puts back", |w, r| {
            r.moved
                .as_mut()
                .expect("m")
                .emptied
                .push(w.dir.join("Documents"));
        }),
        ("a group file that is not a library file", |w, r| {
            r.group.file = w.dir.join("Work.md");
        }),
        ("a library folder that is not absolute", |_, _| {}),
    ];
    for (name, break_it) in cases {
        let mut record = good.clone();
        break_it(&w, &mut record);
        let library = if name.contains("not absolute") {
            PathBuf::from("library")
        } else {
            w.library.clone()
        };
        let plan = prepare(&record, &library);
        assert!(plan.refusal.is_some(), "{name}: it was not refused");
        assert!(plan.rows.is_empty(), "{name}");
        let back = undo(&path, &record, &library, &mut gate(), &mut flaky());
        assert!(back.start_error.is_some(), "{name}");
        assert!(
            w.work.join("Tokyo/a.md").is_file(),
            "{name}: a file was moved"
        );
        assert!(!w.library.join("Work/Tokyo/a.md").exists(), "{name}");
    }
}

#[test]
fn a_library_move_record_that_says_the_library_left_a_folder_that_holds_the_library_is_refused() {
    let (dir, old, new) = old_library("libhostile");
    let report = do_write(
        &plan_library(&old, &new).request(),
        &mut gate(),
        &mut flaky(),
    );
    let path = report.record_path.expect("record");
    let good = runs::load(&path, &new).expect("record");
    for from in [dir.clone(), new.clone(), new.join("inside")] {
        let mut record = good.clone();
        record.moved.as_mut().expect("m").library_from = Some(from);
        assert!(prepare(&record, &new).refusal.is_some());
    }
    let mut record = good.clone();
    record.moved.as_mut().expect("m").library_from = None;
    assert!(
        prepare(&record, &new).refusal.is_some(),
        "a library move names its old folder"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_split_undo_never_acts_on_a_move_and_a_move_is_listed_like_any_run() {
    let w = world("kinds");
    let report = do_write(&group_plan(&w).request(), &mut gate(), &mut flaky());
    let path = report.record_path.expect("record");
    let record = runs::load(&path, &w.library).expect("record");
    let plan = runs::prepare(&record, &w.library);
    assert!(plan.refusal.is_some_and(|r| r.contains("own command")));
    assert!(
        runs::finish(&path, &record, &w.library, &mut NoGate)
            .error
            .is_some()
    );
    let (list, unread) = runs::list_all(&w.library);
    assert_eq!(list.len(), 1);
    assert!(unread.is_empty());
    assert_eq!(list[0].record.kind, Kind::Move);
    assert!(headline(&list[0].record).starts_with("Move \u{00B7} the notes of Work"));
}

struct NoGate;

impl runs::Gate for NoGate {
    fn add_links(&mut self, _: &Path, _: &[runs::Link]) -> Result<(), String> {
        Err("a move has no links to add".to_string())
    }

    fn remove_links(
        &mut self,
        _: &Path,
        _: &[runs::LinkRemoval],
        _: &[Vec<String>],
    ) -> Result<(), String> {
        Err("a move has no links to remove".to_string())
    }
}

#[test]
fn a_kind_this_version_does_not_know_is_listed_and_never_touched_or_deleted() {
    let w = world("newer");
    let dir = w.library.join(runs::RUNS_DIR);
    let newer = dir.join("2020-01-01T00-00-00Z-shuffle.json");
    put(
        &newer,
        "{\"version\": 1, \"kind\": \"shuffle\", \"started\": \"2020-01-01T00:00:00Z\", \"state\": \"done\"}",
    );
    let (list, unread) = runs::list_all(&w.library);
    assert!(list.is_empty());
    assert_eq!(unread.len(), 1);
    assert!(unread[0].newer, "written by a newer version");
    runs::prune(&w.library, 4_000_000_000);
    assert!(newer.is_file(), "never deleted");
}

// ---- the record's file format ---------------------------------------------------------------------

fn sample_record(library: &Path) -> Record {
    let q = library.join("Work/\"q\".md");
    Record {
        version: 1,
        kind: Kind::Move,
        started: "2027-01-15T08:00:00Z".to_string(),
        started_secs: 1_800_000_000,
        state: State::Done,
        instruction: "the notes of \"Work\" into their folder".to_string(),
        sent: None,
        source: runs::Source {
            path: PathBuf::new(),
            len: 0,
            sha256: String::new(),
            recycled: false,
        },
        group: runs::Group {
            name: "Work".to_string(),
            file: library.join("Work.md"),
            created: false,
            home: library.join("Work"),
        },
        folders: vec![library.join("Work/New")],
        notes: Vec::new(),
        pictures: Vec::new(),
        sections_added: Vec::new(),
        moved: Some(Moved {
            start: Start::Group,
            library_from: None,
            files: vec![MovedFile {
                kind: FileKind::Note,
                from: q,
                to: library.join("Work/New/\"q\".md"),
                done: true,
                len: 12,
                sha256: "abc".to_string(),
                outside: true,
                sections: vec!["Tokyo".to_string(), "Food".to_string()],
                links: false,
                with: None,
            }],
            changes: vec![Change {
                file: library.join("Work.md"),
                edit: Edit {
                    kind: ChangeKind::Note,
                    sections: vec!["Tokyo".to_string()],
                    before: "- [Q](Work/\"q\".md)".to_string(),
                    after: "- [Q](<Work/New/\"q\".md>)".to_string(),
                },
                row: Some(0),
            }],
            emptied: vec![library.join("Work/Old")],
        }),
        originals: Vec::new(),
        added: Vec::new(),
        copied: Vec::new(),
        removed: Vec::new(),
    }
}

#[test]
fn a_moves_record_reads_back_what_was_written_with_quotes_and_without_a_backslash_assumption() {
    let library = scratch("json").join("library");
    let record = sample_record(&library);
    let json = record.to_json(&library);
    assert!(json.contains("\"kind\": \"move\""), "{json}");
    let back = Record::from_json(&json, &library).expect("it reads");
    assert_eq!(back.moved, record.moved);
    assert_eq!(back.group, record.group);
    assert_eq!(back.folders, record.folders);
    assert_eq!(back.instruction, record.instruction);
    // Paths inside the library are stored relative, with `/`, wherever the disk is.
    assert!(json.contains("\"to\": \"Work/New/"), "{json}");
    // A backslash in a name is one character off Windows, and the record must keep it so.
    if !cfg!(windows) {
        let mut odd = record.clone();
        odd.moved.as_mut().expect("m").files[0].to = library.join("Work/a\\b.md");
        let again = Record::from_json(&odd.to_json(&library), &library).expect("reads");
        assert_eq!(
            again.moved.expect("m").files[0].to,
            library.join("Work/a\\b.md")
        );
    }
}

#[test]
fn a_moves_record_with_an_entry_it_cannot_read_is_not_read_at_all() {
    let library = scratch("jsonbad").join("library");
    let json = sample_record(&library).to_json(&library);
    for broken in [
        json.replace("\"kind\": \"note\"", "\"kind\": \"picture\""),
        json.replace("\"from\":", "\"origin\":"),
        json.replace("\"start\": \"group\"", "\"start\": \"sideways\""),
        json.replace("\"before\":", "\"previous\":"),
    ] {
        assert!(Record::from_json(&broken, &library).is_none());
    }
    // An index past the files ties nothing, rather than the wrong file.
    let tied = json.replace("\"row\": 0", "\"row\": 9");
    let back = Record::from_json(&tied, &library).expect("reads");
    assert_eq!(back.moved.expect("m").changes[0].row, None);
}

// ---- the lines ---------------------------------------------------------------------------------------

#[test]
fn edits_replace_exactly_the_lines_named_keep_the_line_ending_and_refuse_a_changed_file() {
    let base = scratch("edits");
    let text =
        "# G\r\n\r\n## S\r\n\r\n- [A](a.md)\r\n- [A](a.md)\r\n\r\n## T\r\n\r\n- [A](a.md)\r\n";
    let edit = |sections: &[&str], after: &str| Edit {
        kind: ChangeKind::Note,
        sections: sections.iter().map(|s| s.to_string()).collect(),
        before: "- [A](a.md)".to_string(),
        after: after.to_string(),
    };
    let new = with_edits(text, &[edit(&["T"], "- [A](b/a.md)")], &base).expect("made");
    assert_eq!(
        new,
        "# G\r\n\r\n## S\r\n\r\n- [A](a.md)\r\n- [A](a.md)\r\n\r\n## T\r\n\r\n- [A](b/a.md)\r\n"
    );
    let twice = with_edits(
        text,
        &[edit(&["S"], "- [A](x.md)"), edit(&["S"], "- [A](y.md)")],
        &base,
    )
    .expect("made");
    assert!(
        twice.contains("(x.md)\r\n- [A](y.md)"),
        "two identical lines are two edits"
    );
    assert!(
        with_edits(
            text,
            &[edit(&["S"], "1"), edit(&["S"], "2"), edit(&["S"], "3")],
            &base
        )
        .is_none()
    );
    assert!(
        with_edits(text, &[edit(&["Nowhere"], "x")], &base).is_none(),
        "wrong section"
    );
    assert!(
        with_edits("# G\n", &[edit(&[], "x")], &base).is_none(),
        "the line is not there"
    );
}

#[test]
fn a_gate_refuses_a_file_that_would_not_read_back_as_the_notes_it_lists() {
    let base = scratch("readback");
    let text = "# G\n\n- [A](a.md)\n- [B](b.md)\n";
    let edits = [Edit {
        kind: ChangeKind::Note,
        sections: Vec::new(),
        before: "- [A](a.md)".to_string(),
        after: "- [A](x/a.md)".to_string(),
    }];
    let want = |a: &str| Expected {
        entries: vec![
            Want {
                title: "A".to_string(),
                sections: Vec::new(),
                path: base.join(a),
            },
            Want {
                title: "B".to_string(),
                sections: Vec::new(),
                path: base.join("b.md"),
            },
        ],
        home: None,
        exact: None,
    };
    assert!(apply_edits(text, &edits, &want("x/a.md"), &base).is_ok());
    let why = apply_edits(text, &edits, &want("y/a.md"), &base).unwrap_err();
    assert!(why.contains("would not read back"), "{why}");
    let exact = Expected {
        exact: Some(text.to_string()),
        ..Expected::default()
    };
    assert!(
        apply_edits(text, &edits, &exact, &base).is_err(),
        "the text must be exactly what was there"
    );
}

#[test]
fn a_note_listed_twice_is_not_moved_because_a_move_could_not_keep_both_links() {
    let w = world("listed");
    let mut text = text(&w.file);
    text.push_str("\n## Again\n\n- [A again](Work/Tokyo/a.md)\n");
    put(&w.file, &text);
    let plan = group_plan(&w);
    let a = plan
        .rows
        .iter()
        .find(|r| r.from.ends_with("a.md"))
        .expect("a");
    assert_eq!(a.verdict, Verdict::Listed(2));
    assert!(!a.ticked);
    assert!(a.verdict.text().contains("2 times"));
}

#[test]
fn the_machine_never_overwrites_with_a_portable_rename_either() {
    let dir = scratch("portable");
    put(&dir.join("a.md"), "one");
    put(&dir.join("b.md"), "two");
    let mut disk = Disk::portable();
    let err = disk
        .rename_new(&dir.join("a.md"), &dir.join("b.md"))
        .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(text(&dir.join("b.md")), "two");
    assert_eq!(text(&dir.join("a.md")), "one");
}

// ---- found by the review of 2026-11-22 ------------------------------------------------------------

#[test]
fn a_library_file_not_saved_as_utf8_refuses_the_move_before_the_first_file() {
    let w = world("cp1252");
    // The reader takes a byte that is not UTF-8 as cp1252 and lists both notes; a move could
    // not rewrite this file's lines, so it must not move the notes they name.
    let mut bytes = w.original.clone().into_bytes();
    let at = w.original.find("[A]").expect("the line") + 2;
    bytes.splice(at..at, [b' ', 0xE9]);
    std::fs::write(&w.file, &bytes).expect("the file");
    let plan = group_plan(&w);
    assert_eq!(plan.rows.len(), 2, "the plan sees both notes");
    let report = do_write(&plan.request(), &mut gate(), &mut flaky());
    let why = report.start_error.expect("refused");
    assert!(why.contains("Work.md") && why.contains("UTF-8"), "{why}");
    assert!(w.library.join("Work/Tokyo/a.md").is_file() && w.library.join("Work/b.md").is_file());
    assert!(!w.work.exists(), "nothing moved, not even a folder made");
    assert_eq!(std::fs::read(&w.file).expect("the file"), bytes);
    assert!(records(&w.library).is_empty());
}

#[test]
fn undo_is_refused_before_any_file_goes_back_when_the_group_file_has_unsaved_changes() {
    let w = world("undo-open");
    let plan = group_plan(&w);
    let report = do_write(&plan.request(), &mut gate(), &mut flaky());
    let path = report.record_path.expect("record");
    let record = runs::load(&path, &w.library).expect("record");
    let moved_text = text(&w.file);
    let mut g = gate();
    g.open = vec![w.file.clone()];
    let back = undo(&path, &record, &w.library, &mut g, &mut flaky());
    let why = back.start_error.expect("refused");
    assert!(
        why.contains("Work.md") && why.contains("not saved"),
        "{why}"
    );
    assert_eq!(g.edits, 0, "the gate was never asked to write");
    assert!(
        back.rolled_back.is_none(),
        "nothing to roll back: nothing moved"
    );
    assert!(w.work.join("Tokyo/a.md").is_file() && w.work.join("Food/b.md").is_file());
    assert!(!w.library.join("Work/Tokyo/a.md").exists());
    assert_eq!(text(&w.file), moved_text);
    assert_ne!(
        runs::load(&path, &w.library).expect("record").state,
        State::Undone
    );
}

#[test]
fn undo_leaves_a_note_from_outside_the_library_where_the_move_put_it() {
    let w = world("undo-outside");
    let elsewhere = w.dir.join("Documents/old");
    put(
        &elsewhere.join("plan.md"),
        "# Plan
",
    );
    put(
        &w.file,
        &format!(
            "# Work

home: {}

- [Plan]({})
",
            slashes(&w.work),
            slashes(&elsewhere.join("plan.md"))
        ),
    );
    let mut plan = group_plan(&w);
    plan.set_ticked(0, true);
    let report = do_write(&plan.request(), &mut gate(), &mut flaky());
    let path = report.record_path.expect("record");
    let record = runs::load(&path, &w.library).expect("record");
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.start_error, None, "{back:?}");
    assert_eq!(runs::load(&path, &w.library).unwrap().state, State::Undone);
    assert_eq!(
        text(&w.work.join("plan.md")),
        "# Plan
",
        "it stays"
    );
    assert!(
        !elsewhere.exists(),
        "undo makes nothing outside the library"
    );
    assert!(
        back.kept
            .iter()
            .any(|(p, why)| p.ends_with("plan.md") && why.contains("outside")),
        "{:?}",
        back.kept
    );
    assert!(
        !text(&w.file).contains("Documents"),
        "its line still names where it is: {}",
        text(&w.file)
    );
}

#[test]
fn a_library_move_past_the_records_it_carries_takes_the_newest() {
    let (_dir, old, new) = old_library("libnewest");
    let runs_dir = old.join(runs::RUNS_DIR);
    for i in 0..RECORDS_MAX {
        put(
            &runs_dir.join(format!("2026-06-{:02}T00-00-00Z-{i:03}.json", i % 28 + 1)),
            "{}",
        );
    }
    let plan = plan_library(&old, &new);
    let records: Vec<&Row> = plan
        .rows
        .iter()
        .filter(|r| r.kind == FileKind::Record)
        .collect();
    assert_eq!(records.len(), RECORDS_MAX);
    assert!(
        records
            .iter()
            .all(|r| !r.from.to_string_lossy().contains("2026-01-01")),
        "the two January files are the oldest and are the ones left"
    );
}

#[test]
fn a_folder_a_rolled_back_run_could_not_remove_stays_in_its_record() {
    let w = world("rollback-folder");
    let plan = group_plan(&w);
    let mut g = gate();
    g.fail_edit = Some(1);
    let mut files = flaky();
    files.fail_remove = vec![w.work.join("Tokyo")];
    let report = do_write(&plan.request(), &mut g, &mut files);
    assert!(report.rolled_back.is_some(), "{report:?}");
    assert!(w.work.join("Tokyo").is_dir(), "the folder would not go");
    let record = runs::load(&report.record_path.expect("a record"), &w.library).expect("it reads");
    assert!(
        record
            .folders
            .iter()
            .any(|d| same_path(d, &w.work.join("Tokyo"))),
        "the record still names it as the run's: {:?}",
        record.folders
    );
    assert!(
        !record
            .folders
            .iter()
            .any(|d| same_path(d, &w.work.join("Food"))),
        "and not the one that went"
    );
}

// ---- a moved note's pictures and links (D-091) -----------------------------------------------------

/// The world, with `a.md`'s text and files beside it under `Work/Tokyo`.
fn world_with(tag: &str, a: &str, files: &[&str]) -> World {
    let w = world(tag);
    put(&w.library.join("Work/Tokyo/a.md"), a);
    for f in files {
        put(&w.library.join("Work/Tokyo").join(f), "picture");
    }
    w
}

/// The group's plan with the notes' links looked at, as the window opens it.
fn carried_plan(w: &World) -> Plan {
    let mut plan = group_plan(w);
    carry(&mut plan);
    plan
}

/// How a link from the group's `Tokyo` folder reaches back to the library's.
fn back_to(w: &World, rel: &str) -> String {
    let from = w.work.join("Tokyo");
    let up = from.components().count() - w.dir.components().count();
    format!("{}library/Work/Tokyo/{rel}", "../".repeat(up))
}

#[test]
fn a_picture_only_its_note_links_to_goes_with_it_to_the_same_place_beside_it() {
    let a = "# A\n\n![a picture](pics/p.png)\n";
    let w = world_with("carry", a, &["pics/p.png"]);
    let plan = carried_plan(&w);
    let carry = plan.rows[0].carry.clone().expect("looked at");
    assert_eq!(carry.files.len(), 1);
    assert_eq!(carry.files[0].to, w.work.join("Tokyo/pics/p.png"));
    assert_eq!(carry.carried_text(), "and 1 picture");
    assert_eq!(carry.rewrites, 0, "the link still leads there");
    assert!(plan.rows[0].ticked);
    let report = do_write(&plan.request(), &mut gate(), &mut flaky());
    assert!(
        report.rolled_back.is_none() && report.failed.is_empty(),
        "{report:?}"
    );
    assert_eq!(text(&w.work.join("Tokyo/pics/p.png")), "picture");
    assert!(!w.library.join("Work/Tokyo/pics/p.png").exists());
    assert_eq!(
        text(&w.work.join("Tokyo/a.md")),
        a,
        "the note is not rewritten"
    );
    assert_eq!(report.carried.len(), 1);
    assert!(
        !w.library.join("Work/Tokyo/pics").exists(),
        "the folder the move left empty went"
    );
}

#[test]
fn a_picture_used_twice_by_the_same_note_is_one_user_and_goes_with_it() {
    let a = "![](pics/p.png) and again ![](pics/p.png)\n\n[p]: pics/p.png\n";
    let w = world_with("twice", a, &["pics/p.png"]);
    let plan = carried_plan(&w);
    let carry = plan.rows[0].carry.clone().expect("looked at");
    assert_eq!(carry.files.len(), 1, "{carry:?}");
    let report = do_write(&plan.request(), &mut gate(), &mut flaky());
    assert_eq!(report.start_error, None);
    assert!(w.work.join("Tokyo/pics/p.png").exists());
    assert_eq!(text(&w.work.join("Tokyo/a.md")), a);
}

#[test]
fn a_picture_another_file_links_to_stays_and_the_notes_link_is_rewritten() {
    // `p.png` is used by a file in the note's folder the library does not list; `my q.png` by
    // `b.md`, a note the library lists (in another folder).
    let a = "# A\n\n![](pics/p.png) ![q](pics/my%20q.png \"title\")\n";
    let w = world_with("shared", a, &["pics/p.png", "pics/my q.png"]);
    put(&w.library.join("Work/Tokyo/c.md"), "![](pics/p.png)\n");
    put(
        &w.library.join("Work/b.md"),
        "# B\n\n![](Tokyo/pics/my%20q.png)\n",
    );
    let mut plan = carried_plan(&w);
    let carry = plan.rows[0].carry.clone().expect("looked at");
    assert!(carry.files.is_empty(), "{carry:?}");
    assert_eq!(carry.rewrites, 2);
    assert_eq!(carry.rewrites_text(), "2 links rewritten");
    // Only `a.md` moves.
    plan.set_ticked(1, false);
    let report = do_write(&plan.request(), &mut gate(), &mut flaky());
    assert!(report.rolled_back.is_none(), "{report:?}");
    assert!(w.library.join("Work/Tokyo/pics/p.png").exists());
    assert!(w.library.join("Work/Tokyo/pics/my q.png").exists());
    assert_eq!(
        text(&w.work.join("Tokyo/a.md")),
        format!(
            "# A\n\n![]({}) ![q]({} \"title\")\n",
            back_to(&w, "pics/p.png"),
            back_to(&w, "pics/my%20q.png")
        ),
        "forward slashes, and the space escaped as the source escaped it"
    );
    assert_eq!(report.links, 2);
    assert_eq!(report.rewritten, vec![w.work.join("Tokyo/a.md")]);
}

#[test]
fn a_taken_name_where_a_picture_would_go_unticks_the_row_and_says_so() {
    let w = world_with("ctaken", "![](pics/p.png)\n", &["pics/p.png"]);
    put(&w.work.join("Tokyo/pics/p.png"), "someone else's");
    let plan = carried_plan(&w);
    assert_eq!(
        plan.rows[0].verdict,
        Verdict::CarriedTaken("p.png".to_string())
    );
    assert!(!plan.rows[0].ticked && plan.rows[0].verdict.blocked());
    assert!(
        plan.rows[0]
            .verdict
            .text()
            .contains("already a file called p.png where its picture would go")
    );
    // A request that names it anyway is refused before anything moves.
    let mut forced = plan.request();
    let mut row = plan.rows[0].clone();
    row.verdict = Verdict::Ready;
    forced.rows.insert(0, row);
    let report = do_write(&forced, &mut gate(), &mut flaky());
    assert!(
        report
            .start_error
            .as_deref()
            .is_some_and(|e| e.contains("already a file called this")),
        "{report:?}"
    );
    assert!(w.library.join("Work/Tokyo/a.md").exists());
    assert_eq!(text(&w.work.join("Tokyo/pics/p.png")), "someone else's");
}

#[test]
fn a_link_in_a_code_fence_is_not_read_and_not_rewritten() {
    let a = "# A\n\n```md\n![](pics/f.png)\n```\n";
    let w = world_with("fence", a, &["pics/f.png"]);
    let plan = carried_plan(&w);
    let carry = plan.rows[0].carry.clone().expect("looked at");
    assert!(carry.files.is_empty() && carry.rewrites == 0, "{carry:?}");
    do_write(&plan.request(), &mut gate(), &mut flaky());
    assert_eq!(text(&w.work.join("Tokyo/a.md")), a);
    assert!(w.library.join("Work/Tokyo/pics/f.png").exists());
}

/// A picture named by an absolute path, outside every folder of the tests' worlds.
fn abs_picture() -> PathBuf {
    let p = scratch("abs").join("abs.png");
    put(&p, "picture");
    p
}

#[test]
fn a_web_address_an_absolute_path_and_an_anchor_are_left_as_they_are() {
    let abs = abs_picture();
    let a = format!(
        "![](https://example.com/p.png) [x](#top) ![](<{}>) [m](mailto:a@b.c)\n\n[r]: https://e.com/r.png\n",
        slashes(&abs)
    );
    let w = world_with("web", &a, &[]);
    let plan = carried_plan(&w);
    let carry = plan.rows[0].carry.clone().expect("looked at");
    assert!(carry.files.is_empty() && carry.rewrites == 0, "{carry:?}");
    do_write(&plan.request(), &mut gate(), &mut flaky());
    assert_eq!(text(&w.work.join("Tokyo/a.md")), a);
    assert!(abs.exists(), "an absolute path's file is not carried");
}

#[test]
fn a_link_to_nothing_is_left_as_it_is() {
    let a = "![](pics/gone.png) [n](notes/none.md)\n";
    let w = world_with("gone", a, &[]);
    let plan = carried_plan(&w);
    let carry = plan.rows[0].carry.clone().expect("looked at");
    assert!(carry.files.is_empty() && carry.rewrites == 0, "{carry:?}");
    let report = do_write(&plan.request(), &mut gate(), &mut flaky());
    assert!(report.rewritten.is_empty());
    assert_eq!(text(&w.work.join("Tokyo/a.md")), a);
}

#[test]
fn undo_puts_the_carried_files_and_every_link_back_to_its_exact_text() {
    // A sole picture, and a shared one written in a way a rewrite would not write it.
    let a = "# A\r\n\r\n![](pics/p.png)\r\n![s](<./pics/../pics/s x.png>)\r\n";
    let w = world_with("cundo", a, &["pics/p.png", "pics/s x.png"]);
    put(&w.library.join("Work/Tokyo/c.md"), "![](pics/s%20x.png)\n");
    let plan = carried_plan(&w);
    let report = do_write(&plan.request(), &mut gate(), &mut flaky());
    assert!(report.rolled_back.is_none(), "{report:?}");
    let moved = text(&w.work.join("Tokyo/a.md"));
    assert!(
        moved.contains(&format!("<{}>", back_to(&w, "pics/s x.png"))),
        "{moved}"
    );
    assert!(w.work.join("Tokyo/pics/p.png").exists());
    let path = report.record_path.expect("record");
    let record = runs::load(&path, &w.library).expect("record");
    let question = prepare(&record, &w.library);
    assert!(question.acts(), "{}", question.sentence());
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.start_error, None, "{back:?}");
    assert_eq!(
        text(&w.library.join("Work/Tokyo/a.md")),
        a,
        "every line as it was, to the byte"
    );
    assert_eq!(text(&w.library.join("Work/Tokyo/pics/p.png")), "picture");
    assert!(!w.work.join("Tokyo/pics/p.png").exists());
    assert!(w.library.join("Work/Tokyo/pics/s x.png").exists());
    assert_eq!(text(&w.file), w.original);
    assert_eq!(
        runs::load(&path, &w.library).expect("record").state,
        State::Undone
    );
}

#[test]
fn a_note_whose_links_cannot_be_written_goes_back_with_its_pictures() {
    let a = "![](pics/p.png) ![](pics/s.png)\n";
    let w = world_with("cfail", a, &["pics/p.png", "pics/s.png"]);
    put(&w.library.join("Work/Tokyo/c.md"), "![](pics/s.png)\n");
    let plan = carried_plan(&w);
    let mut g = gate();
    g.fail_rewrite = true;
    let report = do_write(&plan.request(), &mut g, &mut flaky());
    assert!(report.rolled_back.is_some(), "{report:?}");
    assert!(report.not_put_back.is_empty(), "{report:?}");
    assert_eq!(text(&w.library.join("Work/Tokyo/a.md")), a);
    assert!(w.library.join("Work/Tokyo/pics/p.png").exists());
    assert!(!w.work.join("Tokyo").exists());
    assert_eq!(text(&w.file), w.original);
}

#[test]
fn a_plan_whose_links_were_not_looked_at_moves_as_before() {
    let a = "![](pics/p.png)\n";
    let w = world_with("nocarry", a, &["pics/p.png"]);
    let plan = group_plan(&w);
    assert!(plan.rows.iter().all(|r| r.carry.is_none()));
    do_write(&plan.request(), &mut gate(), &mut flaky());
    assert!(w.library.join("Work/Tokyo/pics/p.png").exists());
    assert_eq!(text(&w.work.join("Tokyo/a.md")), a);
}

#[test]
fn undo_puts_back_a_link_that_would_still_lead_there_from_a_sibling_folder() {
    // The group's folder is the library's `Work`; `b.md` sits in `Work/Inbox` and belongs in
    // `Work/Food`, a sibling: its rewritten link `../Inbox/img/s.png` reads the same from both.
    let w = world("sibling");
    let b = w.library.join("Work/Inbox/b.md");
    let note = "# B\n\n![](img/s.png)\n";
    put(&b, note);
    put(&w.library.join("Work/Inbox/img/s.png"), "shared");
    put(&w.library.join("Work/Inbox/c.md"), "![](img/s.png)\n");
    put(
        &w.file,
        "# Work\n\nhome: Work\n\n## Tokyo\n\n- [A](Work/Tokyo/a.md)\n\n## Food\n\n- [B](Work/Inbox/b.md)\n",
    );
    let plan = carried_plan(&w);
    assert_eq!(plan.rows.len(), 1, "{:?}", plan.rows);
    let report = do_write(&plan.request(), &mut gate(), &mut flaky());
    assert!(report.rolled_back.is_none(), "{report:?}");
    assert_eq!(
        text(&w.library.join("Work/Food/b.md")),
        "# B\n\n![](../Inbox/img/s.png)\n"
    );
    let path = report.record_path.expect("record");
    let record = runs::load(&path, &w.library).expect("record");
    let back = undo(&path, &record, &w.library, &mut gate(), &mut flaky());
    assert_eq!(back.start_error, None, "{back:?}");
    assert_eq!(
        text(&b),
        note,
        "the words it had, not just a link that works"
    );
}

/// Audit 4, A F6: a group that lists another group's library file as a note does not offer to
/// move that file out of the library; a flat note directly in the library folder still moves.
#[test]
fn another_groups_library_file_is_not_offered_as_a_note_to_move() {
    let (dir, lib, plan) = index_listing_a_group_file("libfile-row");
    assert_eq!(plan.blocked, None);
    let row = plan
        .rows
        .iter()
        .find(|r| same_path(&r.from, &lib.join("Recipes.md")))
        .expect("a row for the library file");
    assert_eq!(row.verdict, Verdict::LibraryFile);
    assert!(!row.ticked);
    assert_eq!(
        row.verdict.text(),
        "it is a library file of its own, so moving it would take its group out of the library"
    );
    let loose = plan
        .rows
        .iter()
        .find(|r| same_path(&r.from, &lib.join("Loose.md")))
        .expect("a row for the flat note");
    assert_ne!(loose.verdict, Verdict::LibraryFile);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Audit 4, D1: a moved note's links are written with `files::replace`, so a file of the owner's
/// called `<note>.tmp` beside the note is never touched.
#[test]
fn rewriting_a_moved_notes_links_leaves_the_owners_tmp_file_alone() {
    let dir = scratch("rewrite-tmp");
    let note = dir.join("a.md");
    put(&note, "# A\n\nSee [b](b.md).\n");
    put(&dir.join("a.md.tmp"), "the owner's\n");
    rewrite_note(
        &note,
        "# A\n\nSee [b](b.md).\n",
        "# A\n\nSee [b](../b.md).\n",
    )
    .expect("written");
    assert_eq!(text(&note), "# A\n\nSee [b](../b.md).\n");
    assert_eq!(text(&dir.join("a.md.tmp")), "the owner's\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A group `Index` that lists `Recipes.md`, the library file of the group `Recipes`, and a flat
/// note `Loose.md`, both directly in the library folder; and the plan of `Index`.
fn index_listing_a_group_file(tag: &str) -> (PathBuf, PathBuf, Plan) {
    let dir = scratch(tag);
    let lib = dir.join("library");
    put(
        &lib.join("Index.md"),
        "# Index\nhome: Index\n\n- [Recipes](Recipes.md)\n- [Loose](Loose.md)\n",
    );
    put(
        &lib.join("Recipes.md"),
        "# Recipes\nhome: Recipes\n\n- [Bread](Recipes/bread.md)\n",
    );
    put(&lib.join("Recipes/bread.md"), "# Bread\n");
    put(&lib.join("Loose.md"), "# Loose\n\nJust a note.\n");
    let read = library::read(&lib);
    let group = read
        .groups
        .iter()
        .find(|g| g.name == "Index")
        .expect("the group")
        .clone();
    let plan = plan_group(&lib, &group);
    (dir, lib, plan)
}

/// Audit 4, A F6: a request that names another group's library file as a note to move (a plan
/// edited by hand, or made before the file was a group's) is refused before anything moves.
#[test]
fn a_request_to_move_another_groups_library_file_is_refused() {
    let (dir, lib, mut plan) = index_listing_a_group_file("libfile-request");
    let recipes = lib.join("Recipes.md");
    let before = text(&recipes);
    for row in &mut plan.rows {
        row.ticked = same_path(&row.from, &recipes);
        if row.ticked {
            row.verdict = Verdict::Ready;
            row.sha256 = crate::update::sha256_hex(before.as_bytes());
        }
    }
    let req = plan.request();
    assert_eq!(req.rows.len(), 1);
    let report = do_write(&req, &mut gate(), &mut flaky());
    let why = report.start_error.expect("refused");
    assert!(why.contains("is a library file of its own"), "{why}");
    assert_eq!(text(&recipes), before);
    assert!(!lib.join("Index/Recipes.md").exists());
    assert!(records(&lib).is_empty(), "nothing started");
    let _ = std::fs::remove_dir_all(&dir);
}
