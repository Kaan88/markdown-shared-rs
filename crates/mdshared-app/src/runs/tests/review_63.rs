//! Regression cases from the review of mdedit #63.

use super::parts_new::Making;
use super::*;

#[test]
fn a_partial_undo_cannot_remove_a_link_the_owner_put_back() {
    let m = Making::new();
    let path = m.complete();
    let record = load(&path, &m.library).unwrap();
    let before = m.inbox();
    let mut bin = TestBin::new(&m.dir);
    bin.refuse = Some("The files are in use.".into());
    let mut gate = TestGate::new();
    let partial = undo_with(&path, &record, &m.library, &mut gate, &mut bin);
    assert_eq!(partial.removed_links, 2, "{partial:?}");
    assert_eq!(partial.bin_failures.len(), 2, "{partial:?}");
    std::fs::write(&m.inbox, &before).unwrap();

    let pending = load(&path, &m.library).unwrap();
    assert_eq!(pending.state, State::UndoPending);
    assert!(prepare(&pending, &m.library).links.is_empty());
    // A caller with the original record still uses the outstanding claims on disk.
    let retry = undo(&path, &record, &m.library, &mut gate);
    assert_eq!(retry.removed_links, 0, "{retry:?}");
    assert_eq!(retry.held_back.len(), 2, "{retry:?}");
    assert_eq!(m.inbox(), before);
    assert!(m.new.iter().all(|note| note.path.is_file()));
}

#[test]
fn a_partial_split_undo_retires_its_claim_on_a_preexisting_note_it_unlinked() {
    let dir = scratch("review-63-link-only");
    let library = dir.join("library");
    let existing = library.join("Trip").join("One.md");
    let made = library.join("Trip").join("Two.md");
    write_file(&existing, "# One\n");
    let req = plan(
        &library,
        &source(&dir),
        &[("One", "# One\n", &[]), ("Two", "# Two\n", &[])],
    );
    let secs = 1_795_000_000;
    let mut gate = TestGate::new();
    let path = write_at(&req, &mut gate, secs, &utc(secs))
        .record_path
        .unwrap();
    let record = load(&path, &library).unwrap();
    let mut bin = TestBin::new(&dir);
    bin.refuse = Some("The file is in use.".into());
    let partial = undo_with(&path, &record, &library, &mut gate, &mut bin);
    assert_eq!(partial.removed_links, 2, "{partial:?}");
    assert_eq!(partial.bin_failures.len(), 1, "{partial:?}");
    let pending = load(&path, &library).unwrap();
    assert_eq!(pending.state, State::UndoPending);
    let remaining: Vec<_> = pending.notes.iter().map(|note| &note.path).collect();
    assert_eq!(remaining, [&made]);
    assert!(existing.is_file());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_parts_plan_reads_its_own_record_and_links_through_an_aliased_library_root() {
    let m = Making::new();
    let path = m.complete();
    let record = load(&path, &m.library).unwrap();
    let alias = m.library.join("..").join("library");
    assert!(claimed_later(&record, &alias).paths.is_empty());
    let plan = prepare(&record, &alias);
    assert!(plan.later.is_empty(), "{plan:?}");
    assert_eq!(plan.notes.len(), 2, "{plan:?}");
    assert_eq!(plan.links[0].1.len(), 2, "{plan:?}");
}

#[cfg(windows)]
#[test]
fn a_parts_plan_recognizes_its_own_record_when_only_the_group_uses_a_verbatim_path() {
    let mut m = Making::new();
    m.inbox = std::fs::canonicalize(&m.inbox).unwrap();
    let path = m.complete();
    let record = load(&path, &m.library).unwrap();
    assert!(claimed_later(&record, &m.library).paths.is_empty());
    let plan = prepare(&record, &m.library);
    assert_eq!(plan.notes.len(), 2, "{plan:?}");
    assert_eq!(plan.links[0].1.len(), 2, "{plan:?}");
}

#[test]
fn approved_undo_refuses_a_note_that_only_became_removable_after_confirmation() {
    let m = Making::new();
    let path = m.complete();
    let record = load(&path, &m.library).unwrap();
    let other = m.library.join("Other.md");
    write_file(&other, &format!("# Other\n\n{}\n", m.new[0].line));
    let approved = prepare(&record, &m.library);
    assert_eq!(approved.held, [m.new[0].path.clone()]);
    assert_eq!(approved.notes, [m.new[1].path.clone()]);
    let before = m.inbox();
    std::fs::remove_file(other).unwrap();

    let mut gate = TestGate::new();
    let mut bin = TestBin::new(&m.dir);
    let refused = undo_with_approved(&path, &record, &m.library, &mut gate, &mut bin, &approved);
    assert!(refused.refusal.is_some(), "{refused:?}");
    assert!(bin.calls.is_empty() && gate.removed.is_empty());
    assert_eq!(m.inbox(), before);
    assert_eq!(read(&m.source.path), m.source.after);
    assert_eq!(load(&path, &m.library).unwrap(), record);

    let approved = prepare(&record, &m.library);
    let done = undo_with_approved(&path, &record, &m.library, &mut gate, &mut bin, &approved);
    assert_eq!(done.removed_notes.len(), 2, "{done:?}");
}

#[test]
fn later_line_counts_use_the_library_file_even_through_another_root_spelling() {
    let m = Making::new();
    let note = &m.new[0];
    let other = m.library.join("Other.md");
    let alias = m.library.join("..").join("library");
    m.complete();
    write_file(&other, &format!("# Other\n\n## Wiki\n\n{}\n", note.line));
    let listed = list_library(&alias);
    let row = NoteRec {
        path: note.path.clone(),
        created: true,
        sha256: String::new(),
        ranges: Vec::new(),
        heading_shift: 0,
        title_added: true,
        sections: note.sections.clone(),
        line: note.line.clone(),
    };
    let claim = |file| {
        (
            file,
            note.path.clone(),
            note.sections.clone(),
            note.line.clone(),
        )
    };
    let mut later = Later {
        lines: vec![claim(other)],
        ..Later::default()
    };
    assert!(later.leaves_own_line(&listed, &m.inbox, &row));
    later.lines.push(claim(alias.join("inbox.md")));
    assert!(!later.leaves_own_line(&listed, &m.inbox, &row));
}

#[test]
fn removing_a_relative_link_accepts_a_note_path_through_an_alias_of_the_root() {
    let m = Making::new();
    let path = &m.new[0].path;
    write_file(path, &m.new[0].text);
    let alias = m.library.join("..").join("library");
    let line = "- [Rust](notes/rust.md)";
    let text = format!("# Inbox\n\n{line}\n");
    let removal = LinkRemoval {
        path: path.clone(),
        sections: Vec::new(),
        line: line.into(),
    };
    let removals = [removal];
    let result = with_links_removed(&text, &removals, &alias).unwrap();
    assert!(check_links_removed(
        &library::parse(&text, &alias),
        &library::parse(&result, &alias),
        &removals,
        &alias,
    ));
}

#[test]
fn the_parts_link_writer_keeps_a_relative_path_that_reaches_the_note_through_an_alias() {
    let mut m = Making::new();
    let line = "- [Rust](notes/../notes/rust.md)";
    m.new[0].line = line.into();
    let (path, mut record) = m.start();
    let note = &m.new[0];
    write_file(&note.path, &note.text);
    record
        .mark_note_made(&path, &m.library, &note.path)
        .unwrap();
    record
        .link_made_notes(&path, &m.library, &mut TestGate::new())
        .unwrap();
    assert!(m.inbox().contains(line), "{}", m.inbox());
    let done = m.undo(&path);
    assert_eq!(
        done.removed_notes,
        std::slice::from_ref(&note.path),
        "{done:?}"
    );
    assert_eq!(done.removed_links, 1, "{done:?}");
}
