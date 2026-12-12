//! The record of "Copy them in" ([`Kind::Copies`]) and its undo: it takes away only the copies
//! it made, while they are the bytes it wrote and nothing else lists them, and a picture copy
//! only while its original is still there as it was.

use super::*;
use crate::moves::copy_in::{self, Wanted};

pub(super) struct Run1 {
    pub(super) dir: PathBuf,
    pub(super) library: PathBuf,
    pub(super) group: PathBuf,
    pub(super) record_path: PathBuf,
    pub(super) record: Record,
    pub(super) before: String,
    pub(super) copy: PathBuf,
    pub(super) linked: PathBuf,
    pub(super) picture: PathBuf,
    pub(super) original_picture: PathBuf,
}

impl Drop for Run1 {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A run that copies `trip.md` (with the picture it shows) into the group's folder, and links
/// `kept.md`, a file already in the library, where it is.
pub(super) fn run(tag: &str) -> Run1 {
    run_homed(tag, false)
}

/// [`run`], with the group's folder outside the library when `outside`: the group's file then
/// names it with a `home:` line.
pub(super) fn run_homed(tag: &str, outside: bool) -> Run1 {
    let dir = scratch(tag);
    let dir = crate::paths::canonical_or_absolute(&dir);
    let library = dir.join("library");
    let group = library.join("trips.md");
    let home = if outside {
        dir.join("Trips")
    } else {
        library.join("Trips")
    };
    if outside {
        let named = home.to_string_lossy().replace('\\', "/");
        write_file(&group, &format!("# Trips\n\nhome: {named}\n"));
    } else {
        write_file(&group, "# Trips\n");
    }
    let linked = library.join("Old").join("kept.md");
    write_file(&linked, "# Kept\n");
    let md = dir.join("desk").join("trip.md");
    write_file(&md, "# Trip\n\n![Beach](img/beach.png)\n");
    let original_picture = dir.join("desk").join("img").join("beach.png");
    write_file(&original_picture, "PNG beach");
    let wanted = [
        Wanted {
            from: md.clone(),
            dir: home.clone(),
        },
        Wanted {
            from: linked.clone(),
            dir: home.clone(),
        },
    ];
    let plan = copy_in::plan(&wanted, std::slice::from_ref(&library));
    let written = copy_in::write(&plan, &library, &home).expect("written");
    let copy = home.join("trip.md");
    let picture = home.join("img").join("beach.png");
    let links: Vec<Link> = plan
        .iter()
        .map(|p| {
            let title = p.from.file_stem().unwrap().to_string_lossy().into_owned();
            Link {
                path: p.target().to_path_buf(),
                title: title.clone(),
                sections: Vec::new(),
                line: library::link_line(&title, p.target()),
            }
        })
        .collect();
    let before = read(&group);
    std::fs::write(&group, with_links_added(&before, &links)).expect("the add");
    let g = Group {
        name: "Trips".to_string(),
        file: group.clone(),
        created: false,
        home: home.clone(),
    };
    let (record_path, record) =
        copies_record(&library, "", g, &links, &before, &written).expect("made");
    Run1 {
        dir,
        library,
        group,
        record_path,
        record,
        before,
        copy,
        linked,
        picture,
        original_picture,
    }
}

#[test]
fn a_run_of_copies_reads_back_with_its_copies_and_their_originals() {
    let r = run("copies-record");
    assert_eq!(r.record.kind, Kind::Copies);
    let loaded = load(&r.record_path, &r.library).expect("it reads back");
    assert_eq!(loaded.kind, Kind::Copies);
    let copy = loaded
        .notes
        .iter()
        .find(|n| same_path(&n.path, &r.copy))
        .expect("the copy");
    assert!(copy.created && !copy.sha256.is_empty());
    let linked = loaded
        .notes
        .iter()
        .find(|n| same_path(&n.path, &r.linked))
        .expect("the file linked where it is");
    assert!(!linked.created);
    assert_eq!(loaded.pictures.len(), 1);
    let p = &loaded.pictures[0];
    assert!(same_path(&p.path, &r.picture));
    assert!(same_path(
        p.original.as_deref().expect("its original"),
        &r.original_picture
    ));
    assert_eq!(p.original_sha256, r.record.pictures[0].original_sha256);
}

#[test]
fn undo_takes_away_the_copies_and_leaves_the_owner_s_files() {
    let r = run("copies-undo");
    let loaded = load(&r.record_path, &r.library).expect("it reads back");
    let plan = prepare(&loaded, &r.library);
    assert!(plan.refusal.is_none(), "{:?}", plan.refusal);
    let mut gate = TestGate::new();
    let report = undo(&r.record_path, &loaded, &r.library, &mut gate);
    assert!(!r.copy.exists(), "{report:?}");
    assert!(!r.picture.exists(), "{report:?}");
    assert!(
        !r.library.join("Trips").exists(),
        "the folders it made go too"
    );
    assert_eq!(read(&r.group), r.before);
    assert_eq!(
        read(&r.linked),
        "# Kept\n",
        "a file linked where it is is never touched"
    );
    assert_eq!(read(&r.original_picture), "PNG beach");
}

#[test]
fn a_copy_of_any_extension_is_taken_away_by_undo() {
    // A run of copies is the one kind whose notes may be other than `.md`.
    let dir = crate::paths::canonical_or_absolute(&scratch("copies-pdf"));
    let library = dir.join("library");
    let group = library.join("docs.md");
    write_file(&group, "# Docs\n");
    let from = dir.join("desk").join("menu.pdf");
    write_file(&from, "%PDF-1.4\n");
    let home = library.join("Docs");
    let plan = copy_in::plan(
        &[Wanted {
            from: from.clone(),
            dir: home.clone(),
        }],
        std::slice::from_ref(&library),
    );
    let written = copy_in::write(&plan, &library, &home).expect("written");
    let to = home.join("menu.pdf");
    let links = vec![Link {
        path: to.clone(),
        title: "Menu".to_string(),
        sections: Vec::new(),
        line: library::link_line("Menu", &to),
    }];
    let before = read(&group);
    std::fs::write(&group, with_links_added(&before, &links)).expect("the add");
    let g = Group {
        name: "Docs".to_string(),
        file: group.clone(),
        created: false,
        home,
    };
    let (path, record) = copies_record(&library, "", g, &links, &before, &written).expect("made");
    let mut gate = TestGate::new();
    let report = undo(&path, &record, &library, &mut gate);
    assert!(!to.exists(), "{report:?}");
    assert_eq!(read(&from), "%PDF-1.4\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn undo_keeps_a_copy_that_was_changed_since() {
    let r = run("copies-changed");
    write_file(&r.copy, "# Trip\n\nI wrote more.\n");
    let mut gate = TestGate::new();
    let report = undo(&r.record_path, &r.record, &r.library, &mut gate);
    assert_eq!(read(&r.copy), "# Trip\n\nI wrote more.\n", "{report:?}");
}

#[test]
fn undo_keeps_a_picture_copy_whose_original_is_gone() {
    let r = run("copies-orphan");
    std::fs::remove_file(&r.original_picture).expect("the owner removed it");
    let plan = prepare(&r.record, &r.library);
    assert!(
        plan.copies_kept.iter().any(|p| same_path(p, &r.picture)),
        "{plan:?}"
    );
    assert!(
        plan.sentence("Trips")
            .contains("its original is gone or changed"),
        "{}",
        plan.sentence("Trips")
    );
    let mut gate = TestGate::new();
    let report = undo(&r.record_path, &r.record, &r.library, &mut gate);
    assert!(
        r.picture.exists(),
        "the copy may be the only one now: {report:?}"
    );
}

#[test]
fn undo_keeps_a_picture_copy_whose_original_changed() {
    let r = run("copies-orig-changed");
    write_file(&r.original_picture, "PNG beach, edited");
    let mut gate = TestGate::new();
    let report = undo(&r.record_path, &r.record, &r.library, &mut gate);
    assert!(r.picture.exists(), "{report:?}");
}

#[test]
fn undo_keeps_a_copy_another_library_file_lists() {
    let r = run("copies-listed");
    write_file(
        &r.library.join("other.md"),
        &format!("# Other\n\n{}\n", library::link_line("Trip", &r.copy)),
    );
    let mut gate = TestGate::new();
    let report = undo(&r.record_path, &r.record, &r.library, &mut gate);
    assert!(r.copy.exists(), "{report:?}");
}

#[test]
fn a_run_of_copies_whose_copy_is_outside_the_library_is_not_acted_on() {
    let mut r = run("copies-outside");
    let elsewhere = r.dir.join("desk").join("trip.md");
    let note = r
        .record
        .notes
        .iter_mut()
        .find(|n| n.created)
        .expect("the copy");
    note.path = elsewhere.clone();
    note.sha256 = digest_of(&elsewhere).unwrap_or_default();
    let plan = prepare(&r.record, &r.library);
    assert!(plan.refusal.is_some(), "{plan:?}");
    let mut gate = TestGate::new();
    let _ = undo(&r.record_path, &r.record, &r.library, &mut gate);
    assert!(elsewhere.exists(), "the owner's file is never removed");
}

#[test]
fn a_picture_copy_that_names_no_original_is_not_acted_on() {
    let mut r = run("copies-no-original");
    r.record.pictures[0].original = None;
    let plan = prepare(&r.record, &r.library);
    assert!(plan.refusal.is_some(), "{plan:?}");
}

/// Fable's review of C1, 5: a copy of a text file whose original is gone may be the only copy
/// left, so undo keeps it, and its line; the record read back names the original.
#[test]
fn undo_keeps_a_copy_whose_original_is_gone() {
    let r = run("copies-note-orphan");
    let loaded = load(&r.record_path, &r.library).expect("it reads back");
    let original = r.dir.join("desk").join("trip.md");
    let named = loaded
        .copied
        .iter()
        .find(|c| same_path(&c.path, &r.copy))
        .expect("the copy names its original");
    assert!(same_path(
        named.original.as_deref().expect("its path"),
        &original
    ));
    std::fs::remove_file(&original).expect("the owner removed it");
    let plan = prepare(&loaded, &r.library);
    assert!(
        plan.copies_kept.iter().any(|p| same_path(p, &r.copy)),
        "{plan:?}"
    );
    let mut gate = TestGate::new();
    let report = undo(&r.record_path, &loaded, &r.library, &mut gate);
    assert!(
        r.copy.exists(),
        "the copy may be the only one now: {report:?}"
    );
    assert!(
        read(&r.group).contains("trip"),
        "its line stays with it: {report:?}"
    );
}

/// Fable's review of C1, 5: a copy the record does not name an original for is never removed.
#[test]
fn undo_keeps_a_copy_the_record_names_no_original_for() {
    let mut r = run("copies-note-unnamed");
    r.record.copied.clear();
    let mut gate = TestGate::new();
    let report = undo(&r.record_path, &r.record, &r.library, &mut gate);
    assert!(r.copy.exists(), "{report:?}");
}

// ---- Move them in (C2, D-210) --------------------------------------------------------------

pub(super) struct Moved1 {
    pub(super) dir: PathBuf,
    pub(super) library: PathBuf,
    pub(super) record_path: PathBuf,
    pub(super) record: Record,
    pub(super) md: PathBuf,
    pub(super) md_bytes: Vec<u8>,
    pub(super) picture: PathBuf,
    pub(super) copy: PathBuf,
    pub(super) note: PathBuf,
    pub(super) note_text: String,
}

impl Drop for Moved1 {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A run that moves `trip.md` in with the picture it shows; its link to a logo outside its
/// folder is rewritten in the copy, and a note of the library that links to it is rewritten to
/// lead to the copy.
pub(super) fn move_run(tag: &str) -> Moved1 {
    let dir = crate::paths::canonical_or_absolute(&scratch(tag));
    let library = dir.join("library");
    let group = library.join("trips.md");
    let desk = dir.join("desk");
    let md = desk.join("trips").join("trip.md");
    let md_text = "# Trip\n\n![Beach](img/beach.png)\n\n![Logo](../logo.png)\n";
    write_file(&md, md_text);
    let picture = desk.join("trips").join("img").join("beach.png");
    write_file(&picture, "PNG beach");
    write_file(&desk.join("logo.png"), "PNG logo");
    let note = library.join("Refs").join("ref.md");
    let note_text = "# Ref\n\n[Trip](../../desk/trips/trip.md)\n".to_string();
    write_file(&note, &note_text);
    write_file(
        &library.join("refs.md"),
        &format!(
            "# Refs\n\n{}\n",
            library::link_line("Ref", Path::new("Refs/ref.md"))
        ),
    );
    write_file(&group, "# Trips\n");
    let home = library.join("Trips");
    let wanted = [Wanted {
        from: md.clone(),
        dir: home.clone(),
    }];
    let plan = copy_in::plan(&wanted, std::slice::from_ref(&library));
    let written = copy_in::write(&plan, &library, &home).expect("written");
    let copy = home.join("trip.md");
    let links = vec![Link {
        path: copy.clone(),
        title: "Trip".to_string(),
        sections: Vec::new(),
        line: library::link_line("Trip", &copy),
    }];
    let before = read(&group);
    std::fs::write(&group, with_links_added(&before, &links)).expect("the add");
    let mp = copy_in::move_plan(&plan, &written, &library, &home, &[]);
    assert_eq!(mp.removes.len(), 2, "{mp:?}");
    assert_eq!(mp.relinks.len(), 1, "{mp:?}");
    let g = Group {
        name: "Trips".to_string(),
        file: group.clone(),
        created: false,
        home,
    };
    let (record_path, record) =
        move_in_record(&library, "", g, &links, &before, &written, &mp).expect("made");
    let out = copy_in::move_out(&mp, &mut Delete);
    assert!(out.failures.is_empty(), "{out:?}");
    assert!(!md.exists() && !picture.exists(), "moved");
    assert_ne!(
        read(&copy),
        md_text,
        "the copy's link to the logo was rewritten"
    );
    Moved1 {
        dir,
        library,
        record_path,
        record,
        md,
        md_bytes: md_text.as_bytes().to_vec(),
        picture,
        copy,
        note,
        note_text,
    }
}

/// Undo of a move puts each original back where it was with its own bytes (the text it had
/// before its copy's links were rewritten), gives the library's note its link back, and then
/// takes the copies away, since their originals are there again.
#[test]
fn undo_puts_the_moved_originals_back_and_takes_the_copies_away() {
    let r = move_run("move-undo");
    let loaded = load(&r.record_path, &r.library).expect("it reads back");
    assert_eq!(loaded.removed.len(), 2);
    let plan = prepare(&loaded, &r.library);
    assert!(plan.refusal.is_none(), "{:?}", plan.refusal);
    assert_eq!(
        plan.put_back.len(),
        3,
        "two originals and the note: {plan:?}"
    );
    assert_eq!(plan.notes.len(), 1, "the copy goes: {plan:?}");
    assert!(
        plan.sentence("Trips").starts_with("Puts back 3 files"),
        "{}",
        plan.sentence("Trips")
    );
    let mut gate = TestGate::new();
    let report = undo(&r.record_path, &loaded, &r.library, &mut gate);
    assert_eq!(
        std::fs::read(&r.md).unwrap_or_default(),
        r.md_bytes,
        "{report:?}"
    );
    assert_eq!(read(&r.picture), "PNG beach");
    assert_eq!(
        read(&r.note),
        r.note_text,
        "the note leads to the original again"
    );
    assert!(!r.copy.exists(), "the copy goes: {report:?}");
}

#[test]
fn undo_restores_extensionless_files_moved_under_dotted_titles() {
    let dir = crate::paths::canonical_or_absolute(&scratch("move-undo-no-extension"));
    let library = dir.join("library");
    let group = library.join("docs.md");
    let home = library.join("Docs");
    let before = "# Docs\n";
    write_file(&group, before);
    let files = [
        ("README", "Release 1.2", "instructions\n"),
        (".env", "Environment 2.0", "MODE=test\n"),
        ("Makefile", "Build 3.4", "all:\n"),
    ];
    let mut wanted = Vec::new();
    let mut names = Vec::new();
    for (file, title, original) in files {
        let from = dir.join("desk").join(file);
        write_file(&from, original);
        names.push(copy_in::name_from_title(title, &from));
        wanted.push(Wanted {
            from,
            dir: home.clone(),
        });
    }
    let plan = copy_in::plan_named(&wanted, &names, std::slice::from_ref(&library))
        .expect("the names are free");
    let written = copy_in::write(&plan, &library, &home).expect("written");
    let links: Vec<Link> = plan
        .iter()
        .zip(files)
        .map(|(p, (_, title, _))| Link {
            path: p.target().to_path_buf(),
            title: title.to_string(),
            sections: Vec::new(),
            line: library::link_line(title, p.target()),
        })
        .collect();
    std::fs::write(&group, with_links_added(before, &links)).expect("the add");
    let mp = copy_in::move_plan(&plan, &written, &library, &home, &[]);
    assert_eq!(mp.removes.len(), files.len(), "{mp:?}");
    let g = Group {
        name: "Docs".to_string(),
        file: group.clone(),
        created: false,
        home,
    };
    let (path, _) = move_in_record(&library, "", g, &links, before, &written, &mp).expect("made");
    let out = copy_in::move_out(&mp, &mut Delete);
    assert!(out.failures.is_empty(), "{out:?}");
    assert!(wanted.iter().all(|w| !w.from.exists()), "moved");

    let record = load(&path, &library).expect("it reads back");
    let report = undo(&path, &record, &library, &mut TestGate::new());
    for ((w, p), (_, _, original)) in wanted.iter().zip(&plan).zip(files) {
        assert_ne!(w.from.file_name(), p.target().file_name(), "renamed");
        assert_eq!(read(&w.from), original, "{report:?}");
        assert!(!p.target().exists(), "{report:?}");
    }
    assert_eq!(read(&group), before);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file put where a moved original was is never replaced: the original stays in the library,
/// as its copy, and is listed as kept.
#[test]
fn undo_never_writes_over_a_file_where_an_original_was() {
    let r = move_run("move-undo-taken");
    write_file(&r.md, "someone else's\n");
    let mut gate = TestGate::new();
    let report = undo(&r.record_path, &r.record, &r.library, &mut gate);
    assert_eq!(read(&r.md), "someone else's\n");
    assert!(r.copy.exists(), "the copy is the only one: {report:?}");
    assert!(
        report.restore_kept.iter().any(|p| same_path(p, &r.md)),
        "{report:?}"
    );
}

/// A note the owner changed since the move keeps their text, and the copy it leads to stays.
#[test]
fn undo_keeps_a_rewritten_note_the_owner_changed_since() {
    let r = move_run("move-undo-note");
    write_file(&r.note, "# Ref\n\nmine now\n");
    let mut gate = TestGate::new();
    let report = undo(&r.record_path, &r.record, &r.library, &mut gate);
    assert_eq!(read(&r.note), "# Ref\n\nmine now\n");
    assert!(
        report.restore_kept.iter().any(|p| same_path(p, &r.note)),
        "{report:?}"
    );
}

/// A record whose taken original has a `..` in its path is one this program did not write:
/// nothing of it is acted on.
#[test]
fn a_move_record_with_a_strange_original_is_not_acted_on() {
    let mut r = move_run("move-strange");
    r.record.removed[0].path = r.dir.join("desk").join("..").join("x.md");
    let plan = prepare(&r.record, &r.library);
    assert!(
        plan.refusal.as_deref().is_some_and(|w| w.contains("x.md")),
        "{:?}",
        plan.refusal
    );
}

/// Fable's review of C2, 4: the question names each file undo puts back where it was.
#[test]
fn undo_s_question_names_each_file_it_puts_back() {
    let r = move_run("move-named");
    let plan = prepare(&r.record, &r.library);
    let s = plan.sentence("Trips");
    for p in [&r.md, &r.picture, &r.note] {
        assert!(s.contains(&p.display().to_string()), "{s}");
    }
}

/// Fable's review of C2, 4: a record that would put back a file of another kind than its copy,
/// or one whose copy is not a file the run says it made, is not acted on.
#[test]
fn a_move_record_that_puts_back_another_kind_of_file_is_not_acted_on() {
    let mut r = move_run("move-kind");
    r.record.removed[0].path = r.dir.join("desk").join("trips").join("trip.bat");
    let plan = prepare(&r.record, &r.library);
    assert!(
        plan.refusal
            .as_deref()
            .is_some_and(|w| w.contains("trip.bat")),
        "{:?}",
        plan.refusal
    );
    let mut r = move_run("move-not-own");
    let stray = r.library.join("Trips").join("stray.md");
    write_file(&stray, "# Trip\n");
    r.record.removed[0].original = Some(stray);
    let plan = prepare(&r.record, &r.library);
    assert!(plan.refusal.is_some(), "{plan:?}");
}

/// Fable's review of C2, nit: a note the move made lead to a copy keeps leading to it while the
/// original is not back.
#[test]
fn undo_keeps_a_relinked_note_while_its_original_is_not_back() {
    let r = move_run("move-note-held");
    write_file(&r.md, "someone else's\n");
    let mut gate = TestGate::new();
    let report = undo(&r.record_path, &r.record, &r.library, &mut gate);
    assert_ne!(read(&r.note), r.note_text, "{report:?}");
    assert!(r.copy.exists(), "{report:?}");
    assert!(
        report.restore_kept.iter().any(|p| same_path(p, &r.note)),
        "{report:?}"
    );
}

/// A bin whose window holds one file open with changes not saved.
struct Unsaved(PathBuf);

impl Bin for Unsaved {
    fn recycle(&mut self, path: &Path) -> Result<(), String> {
        std::fs::remove_file(path).map_err(|e| e.to_string())
    }
    fn may_write(&mut self, path: &Path) -> Result<(), String> {
        if same_path(path, &self.0) {
            Err("open with changes not saved".to_string())
        } else {
            Ok(())
        }
    }
}

/// Fable's review of C2, 3: undo does not write a note a tab holds with changes not saved.
#[test]
fn undo_keeps_a_relinked_note_a_tab_holds_unsaved() {
    let r = move_run("move-note-unsaved");
    let relinked = read(&r.note);
    let mut gate = TestGate::new();
    let report = undo_with(
        &r.record_path,
        &r.record,
        &r.library,
        &mut gate,
        &mut Unsaved(r.note.clone()),
    );
    assert_eq!(read(&r.note), relinked, "{report:?}");
    assert_eq!(
        std::fs::read(&r.md).unwrap_or_default(),
        r.md_bytes,
        "{report:?}"
    );
}

/// Fable's review of C2, 2: a move whose record could not be read back is not written, so the
/// caller moves nothing.
#[test]
fn a_move_whose_record_would_be_too_large_writes_none() {
    let dir = crate::paths::canonical_or_absolute(&scratch("move-full"));
    let library = dir.join("library");
    let group = library.join("trips.md");
    write_file(&group, "# Trips\n");
    let mp = copy_in::MovePlan {
        relinks: vec![copy_in::Relink {
            path: library.join("Refs").join("n.md"),
            before: "\"\n".repeat(1_200_000),
            after: String::new(),
            targets: Vec::new(),
        }],
        ..copy_in::MovePlan::default()
    };
    let g = Group {
        name: "Trips".to_string(),
        file: group,
        created: false,
        home: library.join("Trips"),
    };
    let err = move_in_record(
        &library,
        "",
        g,
        &[],
        "# Trips\n",
        &copy_in::Written::default(),
        &mp,
    )
    .expect_err("too large");
    assert_eq!(err.kind(), io::ErrorKind::FileTooLarge);
    assert!(!library.join(RUNS_DIR).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A note undo keeps because a tab holds it unsaved still leads to the copy: the copy stays,
/// though its original is back.
#[test]
fn a_copy_a_kept_note_leads_to_stays() {
    let r = move_run("move-note-copy-kept");
    let mut gate = TestGate::new();
    let report = undo_with(
        &r.record_path,
        &r.record,
        &r.library,
        &mut gate,
        &mut Unsaved(r.note.clone()),
    );
    assert!(r.md.exists(), "{report:?}");
    assert!(r.copy.exists(), "the kept note leads to it: {report:?}");
    assert!(
        report.led_to.iter().any(|p| same_path(p, &r.copy)),
        "{report:?}"
    );
}

// ---- a copy named from a title (mdedit phase 5) ----------------------------------------------

/// A copy named from its title is recorded by the name written, and undo takes it away and
/// leaves the original; a move's undo puts the original back under its own name.
#[test]
fn undo_takes_away_a_copy_named_from_its_title_and_puts_a_moved_original_back_as_it_was() {
    for moving in [false, true] {
        let dir = crate::paths::canonical_or_absolute(&scratch(if moving {
            "named-move"
        } else {
            "named-copy"
        }));
        let library = dir.join("library");
        let group = library.join("docs.md");
        write_file(&group, "# Docs\n");
        let from = dir.join("desk").join("IMG_0042.txt");
        write_file(&from, "the list\n");
        let home = library.join("Docs");
        let wanted = [Wanted {
            from: from.clone(),
            dir: home.clone(),
        }];
        let plan = copy_in::plan_named(
            &wanted,
            &[Some("shopping-list.txt".to_string())],
            std::slice::from_ref(&library),
        )
        .expect("planned");
        let written = copy_in::write(&plan, &library, &home).expect("written");
        let to = home.join("shopping-list.txt");
        assert!(same_path(&written.files[0].path, &to));
        let links = vec![Link {
            path: to.clone(),
            title: "Shopping list".to_string(),
            sections: Vec::new(),
            line: library::link_line("Shopping list", &to),
        }];
        let before = read(&group);
        std::fs::write(&group, with_links_added(&before, &links)).expect("the add");
        let g = Group {
            name: "Docs".to_string(),
            file: group.clone(),
            created: false,
            home: home.clone(),
        };
        let (path, _) = if moving {
            let mp = copy_in::move_plan(&plan, &written, &library, &home, &[]);
            assert_eq!(mp.removes.len(), 1, "{mp:?}");
            let made =
                move_in_record(&library, "", g, &links, &before, &written, &mp).expect("made");
            let out = copy_in::move_out(&mp, &mut Delete);
            assert!(out.failures.is_empty() && !from.exists(), "{out:?}");
            made
        } else {
            copies_record(&library, "", g, &links, &before, &written).expect("made")
        };
        let loaded = load(&path, &library).expect("it reads back");
        assert!(
            loaded.copied.iter().any(|c| same_path(&c.path, &to)
                && c.original.as_deref().is_some_and(|o| same_path(o, &from))),
            "the record names the copy by its name and its original by its own"
        );
        let undo_plan = prepare(&loaded, &library);
        assert!(undo_plan.refusal.is_none(), "{:?}", undo_plan.refusal);
        let mut gate = TestGate::new();
        let report = undo(&path, &loaded, &library, &mut gate);
        assert!(!to.exists(), "the named copy goes: {report:?}");
        assert_eq!(
            read(&from),
            "the list\n",
            "the original as it was: {report:?}"
        );
        assert_eq!(read(&group), before);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_relinked_note_still_needs_its_original_after_that_restore_was_checkpointed() {
    let r = move_run("move-retry-dependency");
    struct Refusing<'a>(&'a Path);
    impl Bin for Refusing<'_> {
        fn may_write(&mut self, path: &Path) -> Result<(), String> {
            if same_path(path, self.0) {
                Err("Unsaved".into())
            } else {
                Ok(())
            }
        }

        fn recycle(&mut self, _: &Path) -> Result<(), String> {
            Err("In use".into())
        }
    }
    let relinked = read(&r.note);
    let mut gate = TestGate::new();
    // Keep the run pending even when its kept copy protects its own picture.
    gate.refusals.push(r.record.group.file.clone());
    let first = undo_with(
        &r.record_path,
        &r.record,
        &r.library,
        &mut gate,
        &mut Refusing(&r.note),
    );
    assert!(r.md.is_file(), "{first:?}");
    assert_eq!(read(&r.note), relinked);
    let pending = load(&r.record_path, &r.library).unwrap();
    assert_eq!(pending.state, State::UndoPending, "{first:?}");
    std::fs::remove_file(&r.md).unwrap();
    gate.refusals.clear();

    let retry = undo(&r.record_path, &pending, &r.library, &mut gate);
    assert_eq!(read(&r.note), relinked, "{retry:?}");
    assert!(r.copy.is_file() && !r.md.exists());
    assert!(retry.restore_kept.contains(&r.note), "{retry:?}");
}

#[test]
fn a_restored_move_original_edited_to_link_to_a_copy_keeps_that_copy_on_retry() {
    let r = move_run("move-restored-dependency");
    let relinked = read(&r.note);
    let mut gate = TestGate::new();
    let mut bin = TestBin::new(&r.dir);
    bin.refuse = Some("In use".into());
    let first = undo_with(&r.record_path, &r.record, &r.library, &mut gate, &mut bin);
    assert!(first.restored.contains(&r.note), "{first:?}");
    let pending = load(&r.record_path, &r.library).unwrap();
    assert_eq!(pending.state, State::UndoPending);
    let owner_edit = format!("{relinked}\nThe owner kept the link to the copy.\n");
    assert!(crate::moves::links_to(
        &owner_edit,
        r.note.parent().unwrap(),
        &r.copy,
    ));
    write_file(&r.note, &owner_edit);

    let retry = undo(&r.record_path, &pending, &r.library, &mut gate);
    assert_eq!(read(&r.note), owner_edit);
    assert!(r.copy.exists(), "{retry:?}");
    assert!(retry.led_to.contains(&r.copy), "{retry:?}");
}

#[test]
fn a_kept_markdown_copy_protects_the_picture_it_uses() {
    let r = run("kept-copy-picture");
    let text = format!("{}\nOwner edited this copy.\n", read(&r.copy));
    write_file(&r.copy, &text);
    let record = load(&r.record_path, &r.library).unwrap();
    let plan = prepare(&record, &r.library);
    assert!(plan.shown.contains(&r.picture), "{plan:?}");
    let report = undo(&r.record_path, &record, &r.library, &mut TestGate::new());
    assert!(r.picture.is_file() && r.copy.is_file(), "{report:?}");
}

#[test]
fn an_unreadable_restored_markdown_keeps_move_copies_on_retry() {
    let r = move_run("move-unreadable-retry");
    let mut gate = TestGate::new();
    let mut bin = TestBin::new(&r.dir);
    bin.refuse = Some("In use".into());
    let first = undo_with(&r.record_path, &r.record, &r.library, &mut gate, &mut bin);
    assert!(first.restored.contains(&r.note), "{first:?}");
    std::fs::write(&r.note, [0xff]).unwrap();
    let pending = load(&r.record_path, &r.library).unwrap();
    let retry = undo(&r.record_path, &pending, &r.library, &mut gate);
    assert!(r.copy.is_file(), "{retry:?}");
}

#[test]
fn a_primary_picture_stays_when_an_edited_copy_shows_it() {
    let (r, record) = run_with_primary_picture();
    write_file(
        &r.copy,
        "# Trip

The edited note still shows ![Beach](img/beach.png).
",
    );
    let plan = prepare(&record, &r.library);
    assert!(plan.shown.contains(&r.picture), "{plan:?}");
    let report = undo(&r.record_path, &record, &r.library, &mut TestGate::new());
    assert!(r.picture.is_file(), "{report:?}");
}

#[test]
fn a_primary_picture_stays_when_the_bin_refuses_the_copy_that_shows_it() {
    let (r, record) = run_with_primary_picture();
    struct KeepNote(PathBuf);
    impl Bin for KeepNote {
        fn recycle(&mut self, path: &Path) -> Result<(), String> {
            if same_path(&self.0, path) {
                return Err("The note is in use.".into());
            }
            std::fs::remove_file(path).map_err(|e| e.to_string())
        }
        fn recoverable(&self) -> bool {
            true
        }
    }
    let plan = prepare(&record, &r.library);
    assert!(plan.notes.contains(&r.picture));
    let report = undo_with(
        &r.record_path,
        &record,
        &r.library,
        &mut TestGate::new(),
        &mut KeepNote(r.copy.clone()),
    );
    assert!(report.shown.contains(&r.picture), "{report:?}");
    assert!(r.copy.is_file() && r.picture.is_file());
}

fn run_with_primary_picture() -> (Run1, Record) {
    let r = run("copies-primary-picture");
    // Use the same record layout as copy_in when an image is itself one of the selected files.
    let mut record = r.record.clone();
    let picture = record.pictures.pop().unwrap();
    record.copied.push(picture.clone());
    record.notes.insert(
        0,
        NoteRec {
            path: picture.path,
            created: picture.created,
            sha256: picture.sha256,
            ranges: vec![],
            heading_shift: 0,
            title_added: false,
            sections: vec![],
            line: String::new(),
        },
    );
    record.close(&r.record_path, &r.library).unwrap();
    (r, record)
}
