//! File its parts, from the first saved record to undo, without the application's window.

use super::*;

struct Filing {
    dir: PathBuf,
    library: PathBuf,
    source: RewriteFile,
    notes: [PartsNote; 3],
}

impl Filing {
    fn new() -> Self {
        let dir = scratch("parts");
        let library = dir.join("library");
        let source = RewriteFile {
            path: dir.join("source.md"),
            before: "Soup\r\nBread\r\nTea\r\nKeep me".into(),
            after: "Keep me".into(),
            bom: true,
        };
        let notes = [
            PartsNote {
                file: RewriteFile {
                    path: library.join("a.md"),
                    before: "# Café\r\n".into(),
                    after: "# Café\r\nSoup\r\n".into(),
                    bom: true,
                },
                ranges: vec![(1, 1)],
            },
            PartsNote {
                file: rewrite_file(&dir.join("b.md"), "# Food\n", "# Food\nBread\n"),
                ranges: vec![(2, 2)],
            },
            PartsNote {
                file: rewrite_file(&library.join("c.md"), "# Drinks", "# Drinks\nTea"),
                ranges: vec![(3, 3)],
            },
        ];
        std::fs::create_dir_all(&library).unwrap();
        let filing = Self {
            dir,
            library,
            source,
            notes,
        };
        for file in filing.files() {
            std::fs::write(&file.path, encoded(&file.before, file.bom)).unwrap();
        }
        filing
    }

    fn files(&self) -> impl Iterator<Item = &RewriteFile> {
        std::iter::once(&self.source).chain(self.notes.iter().map(|note| &note.file))
    }

    fn start(&self) -> (PathBuf, Record) {
        start_parts(
            &self.library,
            "File by topic.",
            Some(Sent {
                connection: "test".into(),
                model: "model".into(),
                bytes: 1024,
                requests: 1,
            }),
            &self.source,
            &self.notes,
        )
        .unwrap()
    }

    fn write_notes(&self, n: usize) {
        for note in self.notes.iter().take(n) {
            Self::write_after(&note.file);
        }
    }

    fn write_after(file: &RewriteFile) {
        crate::files::replace(&file.path, &encoded(&file.after, file.bom)).unwrap();
    }

    fn complete(&self) -> PathBuf {
        let (path, mut record) = self.start();
        self.write_notes(3);
        record
            .save_parts_outcome(&path, &self.library, &self.source.after, &[])
            .unwrap();
        Self::write_after(&self.source);
        record.state = State::Done;
        record.close(&path, &self.library).unwrap();
        path
    }

    fn undo(&self, path: &Path) -> UndoReport {
        let record = load(path, &self.library).unwrap();
        undo(path, &record, &self.library, &mut TestGate::new())
    }
}

impl Drop for Filing {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn assert_text(file: &RewriteFile, text: &str) {
    assert_eq!(
        std::fs::read(&file.path).unwrap(),
        encoded(text, file.bom),
        "{}",
        file.path.display()
    );
}

#[test]
fn the_first_parts_record_reads_back_with_every_original_and_lists_the_parts() {
    let f = Filing::new();
    let (path, record) = f.start();
    assert_eq!(record.state, State::Writing);
    assert_eq!(record.kind, Kind::Parts);
    assert!(record.to_json(&f.library).contains("\"kind\": \"parts\""));
    assert!(
        path.file_name()
            .unwrap()
            .to_string_lossy()
            .ends_with("-parts.json")
    );
    let (runs, unread) = list_all(&f.library);
    assert!(unread.is_empty());
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].path, path);
    assert_eq!(runs[0].record, record);
    assert_eq!(record.originals.len(), 4);
    for (i, (original, file)) in record.originals.iter().zip(f.files()).enumerate() {
        let mut expected = original_of(file);
        if i == 0 {
            expected.written.clear();
        }
        assert_eq!(original, &expected);
        assert_eq!(
            original.sha256,
            crate::update::sha256_hex(&std::fs::read(&file.path).unwrap())
        );
        assert_text(file, &file.before);
    }
    assert_eq!(record.source.path, f.source.path);
    assert_eq!(record.instruction, "File by topic.");
    assert_eq!(record.sent.unwrap().model, "model");
}

#[test]
fn the_parts_listing_uses_the_saved_source_and_counts_not_the_current_files() {
    let f = Filing::new();
    let (path, mut record) = f.start();
    assert_eq!(
        record.parts_sentence().as_deref(),
        Some("Parts planned · source.md → 3 notes · 3 parts")
    );
    record.state = State::Done;
    record.notes.truncate(1);
    record.notes[0].ranges.push((4, 4));
    record.close(&path, &f.library).unwrap();
    std::fs::remove_file(&f.source.path).unwrap();
    let mut loaded = load(&path, &f.library).unwrap();
    assert_eq!(
        loaded.parts_sentence().as_deref(),
        Some("Parts filed · source.md → 1 note · 2 parts")
    );
    loaded.kind = Kind::Rewrite;
    assert!(loaded.parts_sentence().is_none());
}

#[test]
fn a_parts_record_over_the_cap_is_refused_before_it_is_created() {
    let mut f = Filing::new();
    // The combined originals (escaped CRLFs included) are too large, not any one file.
    let large = "word\r\n".repeat(180_000);
    for note in &mut f.notes {
        note.file.before.clone_from(&large);
    }
    let e = start_parts(&f.library, "", None, &f.source, &f.notes).unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
    let message = e.to_string();
    let size: u64 = message.split_whitespace().nth(4).unwrap().parse().unwrap();
    assert!(size > RECORD_MAX);
    assert!(message.contains(&format!("holds {RECORD_MAX} bytes")));
    assert!(!f.library.join(RUNS_DIR).exists());
    for file in f.files() {
        assert!(file.path.is_file());
    }
}

#[test]
fn a_parts_record_reserves_room_for_its_later_source_digest() {
    let f = Filing::new();
    let (_, mut probe) = f.start();
    probe.instruction.clear();
    probe.sent = None;
    probe.state = State::longest();
    probe.originals[0].written = original_of(&f.source).written;
    let room = RECORD_MAX as usize - probe.to_json(&f.library).len();

    let error =
        start_parts(&f.library, &"x".repeat(room + 1), None, &f.source, &f.notes).unwrap_err();
    assert!(error.to_string().contains("bytes; a record holds"));
    assert_eq!(list(&f.library).len(), 1);
}

#[test]
fn a_parts_record_refuses_a_destination_that_is_the_source_or_has_an_invalid_range() {
    let mut f = Filing::new();
    let valid = f.notes[0].clone();
    f.notes[0].file.path.clone_from(&f.source.path);
    let start = |f: &Filing| start_parts(&f.library, "", None, &f.source, &f.notes);
    assert_eq!(start(&f).unwrap_err().kind(), io::ErrorKind::InvalidInput);
    f.notes[0] = valid;
    f.notes[0].ranges[0] = (0, 1);
    assert_eq!(start(&f).unwrap_err().kind(), io::ErrorKind::InvalidInput);
    assert!(!f.library.join(RUNS_DIR).exists());
}

#[test]
fn completed_parts_undo_puts_every_file_back_byte_for_byte_source_first() {
    let f = Filing::new();
    let path = f.complete();
    let record = load(&path, &f.library).unwrap();
    let plan = prepare(&record, &f.library);
    assert!(plan.acts());
    let sentence = plan.sentence("");
    for file in f.files() {
        assert!(sentence.contains(&file.path.display().to_string()));
    }
    let report = f.undo(&path);
    assert!(report.refusal.is_none() && report.failures.is_empty());
    assert_eq!(
        report.restored,
        f.files().map(|file| file.path.clone()).collect::<Vec<_>>()
    );
    for file in f.files() {
        assert_text(file, &file.before);
    }
    assert_eq!(load(&path, &f.library).unwrap().state, State::Undone);
}

#[test]
fn a_note_changed_after_the_parts_run_is_kept_while_the_rest_go_back() {
    let f = Filing::new();
    let path = f.complete();
    let kept = &f.notes[0].file;
    let changed = "# The owner's note\r\nSoup\r\n";
    std::fs::write(&kept.path, encoded(changed, kept.bom)).unwrap();
    let report = f.undo(&path);
    assert!(report.refusal.is_none() && report.failures.is_empty());
    assert_eq!(report.restore_kept, std::slice::from_ref(&kept.path));
    assert_eq!(
        report.plan.unwrap().restore_kept,
        std::slice::from_ref(&kept.path)
    );
    assert_text(kept, changed);
    assert_text(&f.source, &f.source.before);
    for note in &f.notes[1..] {
        assert_text(&note.file, &note.file.before);
    }
}

#[test]
fn a_changed_or_missing_parts_source_blocks_all_undo_and_says_why() {
    let f = Filing::new();
    let path = f.complete();
    let text = "The owner's different source";
    std::fs::write(&f.source.path, encoded(text, f.source.bom)).unwrap();
    for reason in ["was changed since this run", "is gone"] {
        let before = std::fs::read(&path).unwrap();
        let record = load(&path, &f.library).unwrap();
        let plan = prepare(&record, &f.library);
        assert!(!plan.acts());
        assert!(plan.restore.is_empty());
        let sentence = plan.sentence("");
        assert!(
            sentence.contains(&format!("source.md {reason}")),
            "{sentence}"
        );
        assert!(sentence.contains("the notes would lose the lines it gave them"));
        let report = f.undo(&path);
        assert_eq!(report.refusal.as_deref(), Some(sentence.as_str()));
        assert!(report.restored.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        for note in &f.notes {
            assert_text(&note.file, &note.file.after);
        }
        if f.source.path.exists() {
            assert_text(&f.source, text);
            std::fs::remove_file(&f.source.path).unwrap();
        }
    }
    assert!(!f.source.path.exists());
}

#[test]
fn undo_of_a_parts_run_that_died_after_two_notes_leaves_unwritten_files_alone() {
    let f = Filing::new();
    let (path, _) = f.start();
    f.write_notes(2);
    let record = load(&path, &f.library).unwrap();
    assert_eq!(record.state, State::Writing);
    let report = f.undo(&path);
    assert!(report.refusal.is_none());
    assert_eq!(
        report.restored,
        [f.notes[0].file.path.clone(), f.notes[1].file.path.clone()]
    );
    assert!(report.restore_kept.is_empty());
    let plan = report.plan.unwrap();
    assert_eq!(plan.restore_already_original, 2);
    assert_eq!(plan.restore_gone, 0);
    let sentence = plan.sentence("");
    assert!(sentence.contains("2 files already hold their originals."));
    assert!(!sentence.contains("gone already"));
    for file in f.files() {
        assert_text(file, &file.before);
    }
    assert_eq!(load(&path, &f.library).unwrap().state, State::Undone);
}

#[test]
fn undo_uses_the_source_replacement_saved_for_the_notes_that_were_written() {
    let f = Filing::new();
    let (path, mut record) = f.start();
    f.write_notes(2);
    let source = RewriteFile {
        after: "Tea\r\nKeep me".into(),
        ..f.source.clone()
    };
    record.originals[0].written = original_of(&source).written;
    record.notes.truncate(2);
    record.close(&path, &f.library).unwrap();
    Filing::write_after(&source);
    let report = f.undo(&path);
    assert_eq!(
        report.restored,
        [
            f.source.path.clone(),
            f.notes[0].file.path.clone(),
            f.notes[1].file.path.clone()
        ]
    );
    for file in f.files() {
        assert_text(file, &file.before);
    }
}

#[test]
fn a_source_undo_cannot_write_keeps_every_note_and_can_be_retried() {
    let f = Filing::new();
    let path = f.complete();
    let old = f.source.path.metadata().unwrap().permissions();
    let mut read_only = old.clone();
    read_only.set_readonly(true);
    std::fs::set_permissions(&f.source.path, read_only).unwrap();
    let report = f.undo(&path);
    std::fs::set_permissions(&f.source.path, old).unwrap();
    assert!(report.refusal.unwrap().contains("could not be put back"));
    assert_eq!(report.failures.len(), 1);
    assert!(report.restored.is_empty());
    for file in f.files() {
        assert_text(file, &file.after);
    }
    assert_eq!(load(&path, &f.library).unwrap().state, State::UndoPending);
    let retry = f.undo(&path);
    assert_eq!(retry.restored.len(), 4);
    assert!(retry.failures.is_empty());
}

#[test]
fn a_parts_record_without_the_sources_original_bytes_cannot_undo_any_note() {
    let f = Filing::new();
    let path = f.complete();
    let mut record = load(&path, &f.library).unwrap();
    record.originals[0].text.replace_range(..4, "Fake");
    record.close(&path, &f.library).unwrap();
    let report = f.undo(&path);
    assert!(report.refusal.unwrap().contains("no usable original"));
    assert!(report.restored.is_empty());
    for file in f.files() {
        assert_text(file, &file.after);
    }
}

#[test]
fn the_parts_reader_refuses_truncated_and_overdeep_records_without_panicking() {
    let f = Filing::new();
    let (path, record) = f.start();
    let text = record.to_json(&f.library);
    for (i, _) in text.char_indices() {
        if i <= text.rfind('}').unwrap() {
            std::fs::write(&path, &text[..i]).unwrap();
            assert!(load(&path, &f.library).is_none());
        }
    }
    let deep = text.replace(
        "\"added\": []",
        &format!("\"added\": {}0{}", "[".repeat(64), "]".repeat(64)),
    );
    std::fs::write(&path, deep).unwrap();
    assert!(load(&path, &f.library).is_none());
}

#[test]
fn a_parts_kind_the_reader_does_not_know_is_listed_but_cannot_be_used_or_pruned() {
    let f = Filing::new();
    let path = f.complete();
    // D-145: use a word this reader does not have, keeping every other byte of the record.
    let text = std::fs::read_to_string(&path)
        .unwrap()
        .replace("\"kind\": \"parts\"", "\"kind\": \"from-a-later-version\"");
    std::fs::write(&path, &text).unwrap();
    let (runs, unread) = list_all(&f.library);
    assert!(runs.is_empty());
    assert_eq!(
        unread,
        [Unread {
            newer: true,
            path: path.clone(),
            started: name_stamp(&path),
        }]
    );
    assert!(load(&path, &f.library).is_none());

    // Make it old enough and give it enough newer records that prune would remove it if read.
    for i in 1..=KEEP_RUNS {
        let mut newer =
            Record::from_json(&text.replace("from-a-later-version", "rewrite"), &f.library)
                .unwrap();
        newer.started_secs += i as u64;
        newer.started = utc(newer.started_secs);
        newer.create(&f.library).unwrap();
    }
    prune(&f.library, u64::MAX);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    for file in f.files() {
        assert_text(file, &file.after);
    }
}

#[test]
fn parts_refuses_symbolic_links_as_either_the_source_or_a_note() {
    #[cfg(unix)]
    use std::os::unix::fs::symlink as link;
    #[cfg(windows)]
    use std::os::windows::fs::symlink_file as link;

    let f = Filing::new();
    let source_link = f.dir.join("source-link.md");
    let note_link = f.dir.join("note-link.md");
    if link(&f.source.path, &source_link).is_err() {
        eprintln!("Skipping: this test cannot make a symbolic link.");
        return;
    }
    link(&f.notes[0].file.path, &note_link).unwrap();
    let mut source = f.source.clone();
    source.path = source_link.clone();
    let mut notes = f.notes.clone();
    notes[0].file.path = note_link.clone();
    for (source, notes, link) in [
        (&source, &f.notes, &source_link),
        (&f.source, &notes, &note_link),
    ] {
        let result = start_parts(&f.library, "", None, source, notes);
        assert!(result.is_err(), "accepted {}", link.display());
        let message = result.unwrap_err().to_string();
        assert!(message.contains("not a regular file"), "{message}");
        assert!(message.contains(&link.display().to_string()), "{message}");
    }
    assert!(!f.library.join(RUNS_DIR).exists());
}

#[test]
fn parts_refuses_a_directory_in_place_of_a_note() {
    let mut f = Filing::new();
    f.notes[0].file.path = f.library.join("directory.md");
    std::fs::create_dir(&f.notes[0].file.path).unwrap();
    let error = start_parts(&f.library, "", None, &f.source, &f.notes).unwrap_err();
    assert!(error.to_string().contains("not a regular file"));
    assert!(!f.library.join(RUNS_DIR).exists());
}

#[test]
fn a_parts_source_cannot_also_be_a_note_through_a_parent_component() {
    let mut f = Filing::new();
    f.notes[0].file.path = f.library.join("..").join("source.md");
    let error = start_parts(&f.library, "", None, &f.source, &f.notes).unwrap_err();
    assert!(error.to_string().contains("the same file twice"));
    assert!(!f.library.join(RUNS_DIR).exists());
}

#[cfg(any(unix, windows))]
#[test]
fn a_parts_source_cannot_also_be_a_note_through_a_hard_link() {
    let mut f = Filing::new();
    let alias = f.library.join("hard-link.md");
    std::fs::hard_link(&f.source.path, &alias).unwrap();
    assert_ne!(
        alias.canonicalize().unwrap(),
        f.source.path.canonicalize().unwrap()
    );
    f.notes[0].file.path = alias;
    let error = start_parts(&f.library, "", None, &f.source, &f.notes).unwrap_err();
    assert!(error.to_string().contains("the same file twice"));
    assert!(!f.library.join(RUNS_DIR).exists());
}

#[test]
fn distinct_parts_files_with_identical_bytes_are_accepted() {
    let mut f = Filing::new();
    let note = &mut f.notes[0].file;
    note.before.clone_from(&f.source.before);
    note.bom = f.source.bom;
    std::fs::copy(&f.source.path, &note.path).unwrap();

    let (path, record) = f.start();
    assert!(path.is_file());
    assert_eq!(record.originals.len(), 4);
    assert_ne!(record.originals[0].path, record.originals[1].path);
    assert_eq!(record.originals[0].sha256, record.originals[1].sha256);
}

#[cfg(windows)]
#[test]
fn a_parts_source_cannot_also_be_a_note_with_different_case_or_a_verbatim_prefix() {
    let mut f = Filing::new();
    let verbatim = f.source.path.canonicalize().unwrap();
    assert!(verbatim.to_str().unwrap().starts_with(r"\\?\"));
    for alias in [f.source.path.with_file_name("SOURCE.MD"), verbatim] {
        assert_ne!(alias.as_os_str(), f.source.path.as_os_str());
        f.notes[0].file.path = alias;
        let error = start_parts(&f.library, "", None, &f.source, &f.notes).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(error.to_string().contains("the same file twice"));
        assert!(!f.library.join(RUNS_DIR).exists());
    }
}

#[test]
fn the_parts_outcome_saves_the_actual_digest_and_forgets_the_note_that_failed() {
    let f = Filing::new();
    let (path, mut record) = f.start();
    let failed = &f.notes[2].file;
    f.write_notes(2);
    let old = failed.path.metadata().unwrap().permissions();
    let mut read_only = old.clone();
    read_only.set_readonly(true);
    std::fs::set_permissions(&failed.path, read_only).unwrap();
    let write = crate::files::replace(&failed.path, &encoded(&failed.after, failed.bom));
    std::fs::set_permissions(&failed.path, old).unwrap();
    assert!(write.is_err());

    let source_after = "Tea\r\nKeep me";
    record
        .save_parts_outcome(
            &path,
            &f.library,
            source_after,
            std::slice::from_ref(&failed.path),
        )
        .unwrap();
    let saved = load(&path, &f.library).unwrap();
    assert_eq!(saved, record);
    assert_eq!(saved.state, State::Writing);
    assert_eq!(saved.originals.len(), 3);
    assert_eq!(saved.notes.len(), 2);
    assert!(!saved.to_json(&f.library).contains("c.md"));
    assert_eq!(
        saved.originals[0].written,
        crate::update::sha256_hex(&encoded(source_after, f.source.bom))
    );
    assert_text(&f.source, &f.source.before);
    std::fs::write(&f.source.path, encoded(source_after, f.source.bom)).unwrap();

    // Even if an edit later puts the *planned* bytes there, the run didn't write them.
    Filing::write_after(failed);
    let report = f.undo(&path);
    assert!(report.refusal.is_none() && report.failures.is_empty());
    assert_eq!(
        report.restored,
        [
            f.source.path.clone(),
            f.notes[0].file.path.clone(),
            f.notes[1].file.path.clone()
        ]
    );
    assert!(report.kept.is_empty());
    let plan = report.plan.unwrap();
    assert_eq!(plan.restore_gone, 0);
    assert!(
        !plan
            .sentence("")
            .contains(&failed.path.display().to_string())
    );
    assert_text(failed, &failed.after);
}

#[test]
fn a_failed_parts_outcome_save_leaves_the_record_and_source_alone() {
    let f = Filing::new();
    let (path, mut record) = f.start();
    let before = record.clone();
    let refused = crate::settings::refused::writes_to(&path);
    assert!(
        record
            .save_parts_outcome(
                &path,
                &f.library,
                "Different source",
                std::slice::from_ref(&f.notes[2].file.path)
            )
            .is_err()
    );
    drop(refused);
    assert_eq!(record, before);
    assert_eq!(load(&path, &f.library).unwrap(), before);
    assert_text(&f.source, &f.source.before);
}

#[test]
fn a_parts_outcome_does_not_drop_the_original_of_a_note_that_was_written() {
    let f = Filing::new();
    let (path, mut record) = f.start();
    let before = record.clone();
    f.write_notes(1);
    let note = &f.notes[0].file;
    let error = record
        .save_parts_outcome(
            &path,
            &f.library,
            &f.source.after,
            std::slice::from_ref(&note.path),
        )
        .unwrap_err();
    let why = error.to_string();
    assert!(why.contains("holds the text this run wrote"), "{why}");
    assert!(why.contains(&note.path.display().to_string()), "{why}");
    assert_eq!(record, before);
    assert_eq!(load(&path, &f.library).unwrap(), before);
    assert_text(note, &note.after);
    assert_text(&f.source, &f.source.before);
}

#[test]
fn the_parts_outcome_can_only_be_saved_once_even_if_the_source_stayed_whole() {
    let f = Filing::new();
    let (path, mut record) = f.start();
    let mut stale = record.clone();
    // The destinations written: one not passed as failed must hold what the run wrote.
    f.write_notes(3);
    record
        .save_parts_outcome(&path, &f.library, &f.source.before, &[])
        .unwrap();
    let mut saved = load(&path, &f.library).unwrap();
    assert_eq!(saved.state, State::Writing);
    assert_eq!(saved.originals[0].written, saved.originals[0].sha256);
    let error = saved
        .save_parts_outcome(&path, &f.library, &f.source.after, &[])
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("before the source digest is recorded")
    );
    assert_eq!(saved, record);
    let error = stale
        .save_parts_outcome(&path, &f.library, &f.source.after, &[])
        .unwrap_err();
    assert!(error.to_string().contains("record on disk"));
    assert_eq!(load(&path, &f.library).unwrap(), record);
    assert_text(&f.source, &f.source.before);

    let (path, mut stopped) = f.start();
    stopped.state = State::Stopped;
    stopped.close(&path, &f.library).unwrap();
    let error = stopped
        .save_parts_outcome(&path, &f.library, &f.source.after, &[])
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("before the source digest is recorded")
    );
}

#[test]
fn finish_refuses_a_parts_record_and_leaves_its_record_and_files_alone() {
    let f = Filing::new();
    let (path, record) = f.start();
    f.write_notes(1);
    let mut gate = TestGate::new();
    let report = finish(&path, &record, &f.library, &mut gate);
    assert_eq!(
        report.error.as_deref(),
        Some("A run of parts cannot be finished from its record.")
    );
    assert!(gate.added.is_empty());
    assert_eq!(load(&path, &f.library).unwrap(), record);
    assert_text(&f.notes[0].file, &f.notes[0].file.after);
    assert_text(&f.source, &f.source.before);
}

#[test]
fn parts_filenames_are_excluded_before_reading_later_claims() {
    let f = Filing::new();
    let (path, record) = f.start();
    let older = record.started_secs - 1;
    assert!(!can_claim_by_name(&path, older));
    let stem = stamp(record.started_secs, Kind::Parts);
    assert!(!can_claim_by_name(
        &path.with_file_name(format!("{stem}-2.json")),
        older
    ));
    assert!(can_claim_by_name(
        &path.with_file_name(format!("{stem}-imported.json")),
        older
    ));
}

#[test]
fn a_renamed_later_parts_record_does_not_claim_its_existing_destinations() {
    let f = Filing::new();
    let (path, mut older) = f.start();
    let date = stamp(older.started_secs, Kind::Split);
    let new_name = path.with_file_name(format!("{date}.json"));
    std::fs::rename(path, &new_name).unwrap();
    older.started_secs -= 1;
    assert!(can_claim_by_name(&new_name, older.started_secs));
    assert_eq!(load(&new_name, &f.library).unwrap().kind, Kind::Parts);
    assert!(claimed_later(&older, &f.library).is_empty());
}

#[test]
fn a_source_changed_to_the_written_bytes_after_planning_blocks_parts_undo() {
    let f = Filing::new();
    let (path, mut record) = f.start();
    f.write_notes(3);
    record
        .save_parts_outcome(&path, &f.library, &f.source.after, &[])
        .unwrap();
    let plan = prepare(&record, &f.library);
    assert_eq!(plan.restore.len(), 3);
    Filing::write_after(&f.source);

    let report = undo_parts(
        &path,
        &record,
        &f.library,
        plan,
        UndoReport::default(),
        &seal::Writes::of(&record, &f.library, None),
    );
    assert!(
        report
            .refusal
            .unwrap()
            .contains("changed while undo was being prepared")
    );
    assert!(report.restored.is_empty());
    assert_eq!(load(&path, &f.library).unwrap(), record);
    for file in f.files() {
        assert_text(file, &file.after);
    }
}

#[test]
fn a_note_undo_cannot_write_waits_in_undo_pending_and_can_be_retried() {
    let f = Filing::new();
    let path = f.complete();
    let failed = &f.notes[1].file;
    let old = failed.path.metadata().unwrap().permissions();
    let mut read_only = old.clone();
    read_only.set_readonly(true);
    std::fs::set_permissions(&failed.path, read_only).unwrap();
    let report = f.undo(&path);
    std::fs::set_permissions(&failed.path, old).unwrap();
    assert!(report.refusal.is_none());
    assert_eq!(report.failures.len(), 1);
    assert_eq!(report.failures[0].path, failed.path);
    assert_eq!(load(&path, &f.library).unwrap().state, State::UndoPending);
    assert_text(&f.source, &f.source.before);
    assert_text(failed, &failed.after);
    for note in [&f.notes[0].file, &f.notes[2].file] {
        assert_text(note, &note.before);
    }
    let retry = f.undo(&path);
    assert_eq!(retry.restored, std::slice::from_ref(&failed.path));
    assert_text(failed, &failed.before);
    assert_eq!(load(&path, &f.library).unwrap().state, State::Undone);
}

#[test]
fn parts_undo_retries_after_stopping_between_the_source_and_notes() {
    let f = Filing::new();
    let path = f.complete();
    std::fs::write(&f.source.path, encoded(&f.source.before, f.source.bom)).unwrap();
    // A crash did not close the record or put notes back.
    assert_eq!(load(&path, &f.library).unwrap().state, State::Done);
    let retry = f.undo(&path);
    assert!(retry.refusal.is_none() && retry.failures.is_empty());
    assert_eq!(
        retry.restored,
        f.notes
            .iter()
            .map(|note| note.file.path.clone())
            .collect::<Vec<_>>()
    );
    for file in f.files() {
        assert_text(file, &file.before);
    }
}

#[test]
fn a_parts_retry_when_all_files_are_back_has_nothing_left_to_put_back() {
    let f = Filing::new();
    let path = f.complete();
    // Simulate a crash after every replacement, but before closing the record.
    for file in f.files() {
        std::fs::write(&file.path, encoded(&file.before, file.bom)).unwrap();
    }
    let record = load(&path, &f.library).unwrap();
    let plan = prepare(&record, &f.library);
    assert!(plan.refusal.is_none() && !plan.acts());
    assert_eq!(plan.restore_gone, 0);
    assert_eq!(plan.restore_already_original, 4);
    assert_eq!(
        plan.sentence(""),
        "Nothing of this run is left to put back. 4 files already hold their originals."
    );
    let report = f.undo(&path);
    assert!(report.restored.is_empty());
    assert_eq!(load(&path, &f.library).unwrap().state, State::Undone);
}

#[test]
fn leaving_the_source_whole_counts_it_as_original_not_gone() {
    let f = Filing::new();
    let (path, mut record) = f.start();
    f.write_notes(3);
    record
        .save_parts_outcome(&path, &f.library, &f.source.before, &[])
        .unwrap();
    record.state = State::Done;
    record.close(&path, &f.library).unwrap();
    let saved = load(&path, &f.library).unwrap();
    let plan = prepare(&saved, &f.library);
    assert_eq!(plan.restore_already_original, 1);
    assert_eq!(plan.restore_gone, 0);
    assert_eq!(plan.restore.len(), 3);
    let sentence = plan.sentence("");
    assert!(sentence.contains("1 file already holds its original."));
    assert!(!sentence.contains("gone already"));

    std::fs::remove_file(&f.notes[2].file.path).unwrap();
    let report = f.undo(&path);
    let plan = report.plan.unwrap();
    assert_eq!(plan.restore_gone, 1);
    assert_eq!(plan.restore_already_original, 1);
    let sentence = plan.sentence("");
    assert!(sentence.contains("1 file is gone already."));
    assert!(sentence.contains("1 file already holds its original."));
    assert_eq!(report.restored.len(), 2);
    assert_text(&f.source, &f.source.before);
}

#[test]
fn a_corrupt_saved_note_original_is_reported_as_unreadable_not_edited() {
    let f = Filing::new();
    let path = f.complete();
    let mut record = load(&path, &f.library).unwrap();
    let note = &f.notes[0].file;
    record.originals[1].text.replace_range(..1, "!");
    record.close(&path, &f.library).unwrap();
    let plan = prepare(&record, &f.library);
    assert!(plan.restore_kept.is_empty());
    let sentence = plan.sentence("");
    assert!(sentence.contains("could not be read; that note is kept"));
    assert!(sentence.contains(&note.path.display().to_string()));
    assert!(!sentence.contains("changed since"));
    let report = f.undo(&path);
    assert!(report.restore_kept.is_empty());
    assert_eq!(report.failures.len(), 1);
    assert_eq!(report.failures[0].path, note.path);
    assert!(
        report.failures[0]
            .why
            .contains("saved original could not be read")
    );
    assert_text(note, &note.after);
    assert_text(&f.source, &f.source.before);
}

#[test]
fn kept_part_ranges_survive_the_locked_write_and_undo_only_lists_successful_copies() {
    let f = Filing::new();
    let (path, mut run) = start_parts_with_kept(
        &f.library,
        "File by topic.",
        None,
        &f.source,
        &f.notes,
        PartsOptions {
            kept: &[(1, 1), (3, 3)],
            ..PartsOptions::default()
        },
    )
    .unwrap();
    let kept = |r: &Record| r.parts_kept().collect::<Vec<_>>();
    assert_eq!(kept(&load(&path, &f.library).unwrap()), [(1, 1), (3, 3)]);
    f.write_notes(2);
    run.write_parts_source(
        &path,
        &f.library,
        "Soup\r\nTea\r\nKeep me",
        &[f.notes[2].file.path.clone()],
    )
    .unwrap();
    assert_text(&f.source, "Soup\r\nTea\r\nKeep me");
    assert_eq!(kept(&load(&path, &f.library).unwrap()), [(1, 1)]);
    let report = f.undo(&path);
    assert!(report.refusal.is_none(), "{report:?}");
    for file in f.files() {
        assert_text(file, &file.before);
    }
    assert_eq!(kept(&load(&path, &f.library).unwrap()), [(1, 1)]);
}

#[test]
fn a_run_refuses_a_kept_range_that_does_not_name_a_planned_part() {
    let f = Filing::new();
    let result = start_parts_with_kept(
        &f.library,
        "",
        None,
        &f.source,
        &f.notes,
        PartsOptions {
            kept: &[(1, 2)],
            ..PartsOptions::default()
        },
    );
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidInput);
    assert!(list(&f.library).is_empty());
}
