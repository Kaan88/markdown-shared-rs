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
    let earlier = Record {
        started_secs: secs - 1,
        started: utc(secs - 1),
        ..record
    };
    let claims = claimed_later(&earlier, &library);
    assert!(!claims.claims(&existing));
    assert!(claims.claims(&made));
    assert_eq!(
        pending.notes.len(),
        2,
        "the run still has both history rows"
    );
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
    let path = complete_with_link_receipt(&m, false, false);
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

pub(super) fn complete_with_link_receipt(m: &Making, owner_link: bool, mixed: bool) -> PathBuf {
    let (path, mut record) = m.start();
    let count = if mixed || !owner_link { 2 } else { 1 };
    for note in &m.new[..count] {
        write_file(&note.path, &note.text);
        record
            .mark_note_made(&path, &m.library, &note.path)
            .unwrap();
    }
    if owner_link {
        let note = &m.new[0];
        let link = Link {
            path: note.path.clone(),
            title: link_parts(&note.line).0,
            sections: note.sections.clone(),
            line: note.line.clone(),
        };
        write_file(&m.inbox, &with_links_added(&m.inbox(), &[link]));
    }
    record
        .link_made_notes(&path, &m.library, &mut TestGate::new())
        .unwrap();
    assert_eq!(record.added.len(), usize::from(mixed || !owner_link));
    write_file(&m.dest.file.path, &m.dest.file.after);
    record
        .save_parts_outcome(&path, &m.library, &m.source.after, &[])
        .unwrap();
    write_file(&m.source.path, &m.source.after);
    record.state = State::Done;
    record.close(&path, &m.library).unwrap();
    path
}

#[test]
fn an_owner_link_skipped_by_the_parts_writer_cannot_be_removed_on_approval() {
    check_skipped_owner_link(false);
}

#[test]
fn proof_of_one_added_link_does_not_claim_an_owner_link_in_the_same_batch() {
    check_skipped_owner_link(true);
}

fn check_skipped_owner_link(mixed: bool) {
    let m = Making::new();
    let path = complete_with_link_receipt(&m, true, mixed);
    let record = load(&path, &m.library).unwrap();
    let before = m.inbox();
    let mut gate = TestGate::new();
    let mut bin = TestBin::new(&m.dir);
    let approved = prepare(&record, &m.library);
    assert_eq!(approved.links[0].1.len(), if mixed { 2 } else { 1 });
    let report = undo_with_approved(&path, &record, &m.library, &mut gate, &mut bin, &approved);
    // The lines are kept with their notes, and the rest is undone (finding 5).
    assert!(report.refusal.is_none(), "mixed={mixed}: {report:?}");
    assert!(gate.removed.is_empty() && bin.calls.is_empty());
    assert_eq!(report.links_kept.len(), if mixed { 2 } else { 1 });
    assert_eq!(report.failures.len(), 1, "mixed={mixed}: {report:?}");
    assert_eq!(read(&m.source.path), m.source.before);
    assert_eq!(read(&m.dest.file.path), m.dest.file.before);
    assert_eq!(m.inbox(), before);
    assert!(m.new[0].path.is_file());
    assert_eq!(load(&path, &m.library).unwrap().state, State::UndoPending);
}

#[test]
fn approved_undo_keeps_the_lines_of_a_changed_post_add_digest_even_if_the_links_match() {
    let m = Making::new();
    let path = complete_with_link_receipt(&m, false, false);
    let record = load(&path, &m.library).unwrap();
    let approved = prepare(&record, &m.library);
    let changed = format!("{}\nAn owner's edit.\n", m.inbox());
    write_file(&m.inbox, &changed);
    let mut gate = TestGate::new();
    let mut bin = TestBin::new(&m.dir);
    let report = undo_with_approved(&path, &record, &m.library, &mut gate, &mut bin, &approved);
    assert!(gate.removed.is_empty() && bin.calls.is_empty());
    assert_eq!(report.links_kept.len(), 2, "{report:?}");
    assert_eq!(m.inbox(), changed);
    assert!(m.new.iter().all(|note| note.path.is_file()));
}

#[test]
fn a_legacy_retry_through_an_alias_uses_the_checkpoint_instead_of_its_old_record() {
    let m = Making::new();
    let path = m.complete();
    let record = load(&path, &m.library).unwrap();
    let before = m.inbox();
    let mut gate = TestGate::new();
    let mut bin = TestBin::new(&m.dir);
    bin.refuse = Some("In use".into());
    let first = undo_with(&path, &record, &m.library, &mut gate, &mut bin);
    assert_eq!(first.removed_links, 2, "{first:?}");
    write_file(&m.inbox, &before);

    let alias = m.library.join("..").join("library");
    let report = undo(&path, &record, &alias, &mut gate);
    assert!(report.refusal.is_none(), "{report:?}");
    assert_eq!(report.removed_links, 0, "{report:?}");
    assert_eq!(report.held_back.len(), 2, "{report:?}");
    assert_eq!(m.inbox(), before);
}

#[test]
fn a_copies_constructor_record_can_retry_without_reclaiming_the_links() {
    let r = super::copies::run("copies-retry-identity");
    assert!(r.record.source.path.as_os_str().is_empty());
    let before = read(&r.group);
    let mut gate = TestGate::new();
    let mut bin = TestBin::new(&r.dir);
    bin.refuse = Some("In use".into());
    let first = undo_with(&r.record_path, &r.record, &r.library, &mut gate, &mut bin);
    assert_eq!(first.removed_links, 2, "{first:?}");
    assert_eq!(
        load(&r.record_path, &r.library).unwrap().state,
        State::UndoPending
    );
    write_file(&r.group, &before);
    let report = undo(&r.record_path, &r.record, &r.library, &mut gate);
    assert_eq!(report.removed_links, 0, "{report:?}");
    assert!(r.copy.is_file());
    assert_eq!(read(&r.group), before);
}

#[test]
fn a_legacy_retry_refuses_an_unresolved_record_identity() {
    let m = Making::new();
    let path = m.complete();
    let record = load(&path, &m.library).unwrap();
    let before = m.inbox();
    let mut gate = TestGate::new();
    let mut bin = TestBin::new(&m.dir);
    bin.refuse = Some("In use".into());
    let first = undo_with(&path, &record, &m.library, &mut gate, &mut bin);
    assert_eq!(first.removed_links, 2, "{first:?}");
    write_file(&m.inbox, &before);
    let mut other = record;
    other.instruction.push_str(" Another run.");
    let report = undo(&path, &other, &m.library, &mut gate);
    assert!(report.refusal.is_some(), "{report:?}");
    assert_eq!(m.inbox(), before);
}

#[test]
fn an_undone_parts_run_keeps_its_history_counts() {
    let m = Making::new();
    let path = m.complete();
    let mut expected = load(&path, &m.library).unwrap();
    expected.state = State::Undone;
    let report = m.undo(&path);
    assert_eq!(report.removed_notes.len(), 2, "{report:?}");
    let done = load(&path, &m.library).unwrap();
    assert_eq!(done.state, State::Undone);
    assert_eq!(done.parts_sentence(), expected.parts_sentence());
}

#[test]
fn approved_undo_refuses_a_record_replaced_after_planning() {
    let m = Making::new();
    let path = complete_with_link_receipt(&m, false, false);
    let record = load(&path, &m.library).unwrap();
    let approved = prepare(&record, &m.library);
    let before = m.inbox();
    let (p, lib, mut replacement) = (path.clone(), m.library.clone(), record.clone());
    replacement.instruction.push_str(" changed");
    seal::AFTER_PLAN.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || write_file(&p, &replacement.to_json(&lib))));
    });
    let mut gate = TestGate::new();
    let mut bin = TestBin::new(&m.dir);
    let report = undo_with_approved(&path, &record, &m.library, &mut gate, &mut bin, &approved);
    assert!(report.refusal.is_some(), "{report:?}");
    assert!(gate.removed.is_empty() && bin.calls.is_empty());
    assert_eq!(m.inbox(), before);
    assert_eq!(read(&m.source.path), m.source.after);
}

pub(super) struct ChangingGate {
    pub(super) inner: TestGate,
    pub(super) before: Option<Box<dyn FnOnce()>>,
    pub(super) after: Option<Box<dyn FnOnce()>>,
}

impl Gate for ChangingGate {
    fn add_links(&mut self, file: &Path, links: &[Link]) -> Result<(), String> {
        if let Some(before) = self.before.take() {
            before();
        }
        self.inner.add_links(file, links)
    }

    fn remove_links(
        &mut self,
        file: &Path,
        links: &[LinkRemoval],
        headings: &[Vec<String>],
    ) -> Result<(), String> {
        if let Some(before) = self.before.take() {
            before();
        }
        self.inner.remove_links(file, links, headings)?;
        if let Some(after) = self.after.take() {
            after();
        }
        Ok(())
    }

    fn remove_links_added(
        &mut self,
        file: &Path,
        links: &[LinkRemoval],
        headings: &[Vec<String>],
        added: &Added,
    ) -> Result<(), String> {
        if let Some(before) = self.before.take() {
            before();
        }
        self.inner
            .remove_links_added(file, links, headings, added)?;
        if let Some(after) = self.after.take() {
            after();
        }
        Ok(())
    }

    fn remove_links_verified(
        &mut self,
        file: &Path,
        links: &[LinkRemoval],
        headings: &[Vec<String>],
        added: &Added,
    ) -> Result<(), String> {
        if let Some(before) = self.before.take() {
            before();
        }
        self.inner
            .remove_links_verified(file, links, headings, added)?;
        if let Some(after) = self.after.take() {
            after();
        }
        Ok(())
    }
}

#[test]
fn an_owner_edit_inside_the_removal_gate_refuses_the_approved_unlink() {
    let m = Making::new();
    let path = complete_with_link_receipt(&m, false, false);
    let record = load(&path, &m.library).unwrap();
    let approved = prepare(&record, &m.library);
    let edit = format!("{}\nOwner edited the group after planning.\n", m.inbox());
    let (file, text) = (m.inbox.clone(), edit.clone());
    let mut gate = ChangingGate {
        inner: TestGate::new(),
        before: Some(Box::new(move || write_file(&file, &text))),
        after: None,
    };
    let report = undo_with_approved(
        &path,
        &record,
        &m.library,
        &mut gate,
        &mut Delete,
        &approved,
    );
    assert_eq!(report.removed_links, 0, "{report:?}");
    assert_eq!(m.inbox(), edit);
    assert!(m.new.iter().all(|note| note.path.is_file()));
}

#[test]
fn an_older_pending_record_cannot_revive_links_already_spent() {
    let m = Making::new();
    let path = m.complete();
    let mut older = load(&path, &m.library).unwrap();
    let owner = m.inbox();
    let mut bin = TestBin::new(&m.dir);
    bin.refuse = Some("In use".into());
    let mut gate = TestGate::new();
    assert_eq!(
        undo_with(&path, &older, &m.library, &mut gate, &mut bin).removed_links,
        2
    );
    let checkpoint = load(&path, &m.library).unwrap();
    assert_eq!(checkpoint.state, State::UndoPending);
    older.state = State::UndoPending;
    write_file(&path, &older.to_json(&m.library));
    write_file(&m.inbox, &owner);

    let retry = undo(&path, &checkpoint, &m.library, &mut gate);
    assert!(retry.refusal.is_some(), "{retry:?}");
    assert_eq!(m.inbox(), owner);
    assert!(m.new.iter().all(|note| note.path.is_file()));
}

#[test]
fn an_interruption_after_unlink_blocks_a_retry_of_the_uncertain_step() {
    let m = Making::new();
    let path = m.complete();
    let record = load(&path, &m.library).unwrap();
    let owner = m.inbox();
    let mut gate = ChangingGate {
        inner: TestGate::new(),
        before: None,
        after: Some(Box::new(|| {
            panic!("the undo process stopped after unlinking")
        })),
    };
    let stopped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        undo(&path, &record, &m.library, &mut gate)
    }));
    assert!(stopped.is_err());
    assert!(!m.inbox().contains(&m.new[0].line));
    write_file(&m.inbox, &owner);

    let current = load(&path, &m.library).unwrap();
    let retry = undo(&path, &current, &m.library, &mut TestGate::new());
    assert!(retry.refusal.is_some(), "{retry:?}");
    assert_eq!(m.inbox(), owner);
    assert!(m.new.iter().all(|note| note.path.is_file()));
}

#[test]
fn a_checkpoint_refuses_to_overwrite_a_record_changed_inside_the_gate() {
    let m = Making::new();
    let path = m.complete();
    let record = load(&path, &m.library).unwrap();
    let (record_path, library) = (path.clone(), m.library.clone());
    let mut replacement = record.clone();
    replacement.instruction = "Changed by another writer".into();
    let mut gate = ChangingGate {
        inner: TestGate::new(),
        before: None,
        after: Some(Box::new(move || {
            write_file(&record_path, &replacement.to_json(&library))
        })),
    };
    let report = undo(&path, &record, &m.library, &mut gate);
    assert!(report.mark_error.is_some(), "{report:?}");
    assert_eq!(
        load(&path, &m.library).unwrap().instruction,
        "Changed by another writer"
    );
    assert!(m.new.iter().all(|note| note.path.is_file()));
}

#[test]
fn an_approved_retry_can_prove_the_receipt_after_a_partial_unlink() {
    check_receipt_after_partial_unlink(true);
}

#[test]
fn an_approved_retry_can_prove_the_receipt_after_a_legacy_partial_unlink() {
    check_receipt_after_partial_unlink(false);
}

fn check_receipt_after_partial_unlink(verified: bool) {
    let m = Making::new();
    let path = complete_with_link_receipt(&m, false, false);
    let record = load(&path, &m.library).unwrap();
    write_file(&m.new[1].path, "An edit keeps the second link for now.");
    let mut bin = TestBin::new(&m.dir);
    bin.refuse = Some("In use".into());
    let mut gate = TestGate::new();
    let approved = prepare(&record, &m.library);
    let first = if verified {
        undo_with_approved(&path, &record, &m.library, &mut gate, &mut bin, &approved)
    } else {
        undo_with(&path, &record, &m.library, &mut gate, &mut bin)
    };
    assert_eq!(first.removed_links, 1, "{first:?}");
    let pending = load(&path, &m.library).unwrap();
    assert_eq!(pending.state, State::UndoPending);
    write_file(&m.new[1].path, &m.new[1].text);

    let approved = prepare(&pending, &m.library);
    let retry = undo_with_approved(
        &path,
        &pending,
        &m.library,
        &mut gate,
        &mut Delete,
        &approved,
    );
    assert_eq!(retry.removed_links, 1, "{retry:?}");
    assert_eq!(retry.removed_notes.len(), 2, "{retry:?}");
}

#[test]
fn approval_and_execution_agree_on_a_record_loaded_through_an_alias() {
    let m = Making::new();
    let path = complete_with_link_receipt(&m, false, false);
    let alias = m.library.join("..").join("library");
    let record = load(&path, &alias).unwrap();
    let approved = prepare(&record, &alias);
    assert!(approved.refusal.is_none(), "{approved:?}");
    let report = undo_with_approved(
        &path,
        &record,
        &alias,
        &mut TestGate::new(),
        &mut Delete,
        &approved,
    );
    assert_eq!(report.removed_notes.len(), 2, "{report:?}");
}

#[test]
fn a_record_round_trips_more_than_sixty_four_added_headings() {
    let m = Making::new();
    let (_, mut record) = m.start();
    record.sections_added = (0..65).map(|n| vec![format!("Section {n}")]).collect();
    let round_trip = Record::from_json(&record.to_json(&m.library), &m.library).unwrap();
    assert_eq!(round_trip.sections_added, record.sections_added);
}

#[test]
fn an_approved_unlink_does_not_choose_between_identical_occurrences() {
    let m = Making::new();
    let note = &m.source.path;
    let link = Link {
        path: note.clone(),
        title: "Same".into(),
        sections: vec![],
        line: library::link_line("Same", note),
    };
    let before = format!("# Inbox\n\n{}\n", link.line);
    let after = with_links_added(&before, std::slice::from_ref(&link));
    write_file(&m.inbox, &after);
    let group = Group {
        name: "Inbox".into(),
        file: m.inbox.clone(),
        created: false,
        home: PathBuf::new(),
    };
    let (path, record) = links_record(&m.library, "", group, &[link], &before).unwrap();
    let approved = prepare(&record, &m.library);
    assert_eq!(approved.links[0].1.len(), 1);
    let retry = undo_with_approved(
        &path,
        &record,
        &m.library,
        &mut TestGate::new(),
        &mut Delete,
        &approved,
    );
    assert_eq!(retry.removed_links, 0, "{retry:?}");
    assert_eq!(retry.links_kept.len(), 1, "{retry:?}");
    assert_eq!(retry.failures.len(), 1, "{retry:?}");
    assert_eq!(m.inbox(), after);
}

#[test]
fn an_oversize_checkpoint_leaves_the_readable_record_in_place() {
    let m = Making::new();
    let path = m.complete();
    let mut record = load(&path, &m.library).unwrap();
    let writes = seal::Writes::of(&record, &m.library, seal::pin(&record, &m.library));
    let previous = read(&path);
    record.instruction = "X".repeat(RECORD_MAX as usize);
    let error = writes
        .checkpoint(&record, &path, &m.library, &previous)
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
    assert_eq!(read(&path), previous);
}

#[test]
fn pruning_keeps_an_old_run_and_its_log_until_the_intent_is_cleared() {
    let m = Making::new();
    let (path, mut record) = m.start();
    record.note_done(&path, "started");
    let marker = path.with_extension("undo-intent");
    let log = path.with_extension("done");
    write_file(&marker, "Needs reconciliation");
    let now = record.started_secs + (KEEP_DAYS + 1) * 86_400;
    for n in 0..KEEP_RUNS {
        record.started_secs = now - n as u64;
        record.started = utc(record.started_secs);
        record.create(&m.library).unwrap();
    }
    prune(&m.library, now);
    assert!(path.is_file() && log.is_file() && marker.is_file());
    std::fs::remove_file(marker).unwrap();
    prune(&m.library, now);
    assert!(!path.exists() && !log.exists());
}

fn awaiting_finish(m: &Making) -> (PathBuf, Record) {
    let req = plan(
        &m.library,
        &m.source.path,
        &[(
            "One",
            "# One
",
            &[],
        )],
    );
    let mut gate = TestGate::new();
    gate.refusals.push(req.group.file.clone());
    let secs = 1_795_000_000;
    let path = write_at(&req, &mut gate, secs, &utc(secs))
        .record_path
        .unwrap();
    let record = load(&path, &m.library).unwrap();
    assert_eq!(record.state, State::LinksPending);
    (path, record)
}

#[test]
fn finish_refuses_while_an_undo_intent_exists() {
    let m = Making::new();
    let (path, record) = awaiting_finish(&m);
    let marker = path.with_extension("undo-intent");
    write_file(&marker, "Needs reconciliation");
    let before = read(&record.group.file);
    let stopped = finish(&path, &record, &m.library, &mut TestGate::new());
    assert_eq!(stopped.added, 0, "{stopped:?}");
    assert_eq!(stopped.recovery, Some(UndoRecovery { marker }));
    assert_eq!(read(&record.group.file), before);
    assert_eq!(load(&path, &m.library).unwrap(), record);
}

#[test]
fn finish_refuses_a_stale_record_before_adding_links() {
    let m = Making::new();
    let (path, record) = awaiting_finish(&m);
    let mut current = record.clone();
    current.instruction = "Updated by another writer".into();
    current.close(&path, &m.library).unwrap();
    let before = read(&record.group.file);
    let stopped = finish(&path, &record, &m.library, &mut TestGate::new());
    assert_eq!(stopped.added, 0, "{stopped:?}");
    assert_eq!(read(&record.group.file), before);
    assert_eq!(load(&path, &m.library).unwrap(), current);
}

#[test]
fn finish_holds_the_run_lock_through_the_gate() {
    let m = Making::new();
    let (path, record) = awaiting_finish(&m);
    let (p, library, mut replacement) = (path.clone(), m.library.clone(), record.clone());
    replacement.instruction.push_str(" changed");
    let mut gate = ChangingGate {
        inner: TestGate::new(),
        before: Some(Box::new(move || {
            assert!(replacement.close(&p, &library).is_err())
        })),
        after: None,
    };
    let done = finish(&path, &record, &m.library, &mut gate);
    assert_eq!(done.added, 1, "{done:?}");
    assert_eq!(done.state, Some(State::Done));
}

#[test]
fn undo_reports_the_marker_that_needs_reconciliation() {
    let m = Making::new();
    let path = m.complete();
    let marker = path.with_extension("undo-intent");
    write_file(&marker, "Needs reconciliation");
    assert_eq!(m.undo(&path).recovery, Some(UndoRecovery { marker }));
}

#[test]
fn a_definite_no_effect_failure_does_not_leave_an_intent() {
    let m = Making::new();
    let file = &m.inbox;
    let link = Link {
        path: m.source.path.clone(),
        title: "New listing".into(),
        sections: vec![],
        line: library::link_line("New listing", &m.source.path),
    };
    let before = "# Inbox
";
    let after = with_links_added(before, std::slice::from_ref(&link));
    write_file(file, &after);
    let group = Group {
        name: "Inbox".into(),
        file: file.clone(),
        created: false,
        home: PathBuf::new(),
    };
    let (path, record) = links_record(&m.library, "", group, &[link], before).unwrap();
    let mut gate = TestGate::new();
    gate.refusals.push(file.clone());
    let refused = crate::settings::refused::writes_to(&path);
    let failed = undo(&path, &record, &m.library, &mut gate);
    assert_eq!(failed.removed_links, 0, "{failed:?}");
    assert!(failed.mark_error.is_some(), "{failed:?}");
    assert_eq!(read(file), after);
    assert!(!path.with_extension("undo-intent").exists());
    assert!(failed.recovery.is_none(), "{failed:?}");
    drop(refused);
    assert_eq!(m.undo(&path).removed_links, 1);
}

#[test]
fn forward_parts_uses_the_same_library_root_to_create_save_and_list() {
    let m = Making::new();
    let alias = m.library.join("..").join("library");
    let (path, mut record) = start_parts(
        &alias,
        "By topic.",
        None,
        &m.source,
        std::slice::from_ref(&m.dest),
    )
    .unwrap();
    assert_eq!(load(&path, &alias), Some(record.clone()));
    write_file(&m.dest.file.path, &m.dest.file.after);
    record
        .save_parts_outcome(&path, &alias, &m.source.after, &[])
        .unwrap();
    let (listed, unread) = list_all(&alias);
    assert!(unread.is_empty());
    // The scratch root can come from a short name or a symlink in the temp path.
    assert_eq!(
        std::fs::canonicalize(&listed[0].library).unwrap(),
        std::fs::canonicalize(&m.library).unwrap(),
    );
    assert_eq!(listed[0].path, path);
    assert_eq!(listed[0].record, record);

    let new_note = &m.new[0];
    let (path, mut record) = start_parts_new(
        &alias,
        "By topic.",
        None,
        &m.source,
        &[],
        std::slice::from_ref(new_note),
        Some(&m.inbox),
    )
    .unwrap();
    write_file(&new_note.path, &new_note.text);
    record
        .mark_note_made(&path, &alias, &new_note.path)
        .unwrap();
    assert_eq!(
        record
            .link_made_notes(&path, &alias, &mut TestGate::new())
            .unwrap()
            .as_slice(),
        std::slice::from_ref(&new_note.path)
    );
    assert_eq!(load(&path, &alias), Some(record));
}

#[test]
fn undo_refuses_a_record_that_cannot_fit_its_checkpoints_before_restoring() {
    let m = Making::new();
    let path = m.complete();
    let mut record = load(&path, &m.library).unwrap();
    let space = (RECORD_MAX - seal::SIGNATURE) as usize - record.to_json(&m.library).len();
    record.instruction.push_str(&"X".repeat(space));
    record.close(&path, &m.library).unwrap();
    let report = m.undo(&path);
    assert!(report.refusal.is_some(), "{report:?}");
    assert!(report.recovery.is_none(), "{report:?}");
    assert_eq!(read(&m.source.path), m.source.after);
    assert!(m.new.iter().all(|note| note.path.is_file()));
}

#[cfg(any(windows, unix))]
#[test]
fn finish_and_close_use_the_same_lock_through_an_alias_of_the_runs_folder() {
    let m = Making::new();
    let (path, record) = awaiting_finish(&m);
    let alias_parent = m.dir.join("alias");
    std::fs::create_dir(&alias_parent).unwrap();
    let alias = alias_parent.join(RUNS_DIR);
    confined::tests::must_link_folder(path.parent().unwrap(), &alias);
    let aliased_path = alias.join(path.file_name().unwrap());
    let (library, mut replacement) = (m.library.clone(), record.clone());
    replacement.instruction.push_str(" changed");
    let mut gate = ChangingGate {
        inner: TestGate::new(),
        before: Some(Box::new(move || {
            let _ = replacement.close(&aliased_path, &library);
        })),
        after: None,
    };
    let done = finish(&path, &record, &m.library, &mut gate);
    confined::tests::unlink_folder(&alias);
    assert_eq!(done.added, 1, "{done:?}");
    assert_eq!(done.state, Some(State::Done), "{done:?}");
    assert_eq!(
        load(&path, &m.library).unwrap().instruction,
        record.instruction
    );
}
