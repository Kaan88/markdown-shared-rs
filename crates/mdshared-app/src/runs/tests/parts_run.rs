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
    for (original, file) in record.originals.iter().zip(f.files()) {
        assert_eq!(original, &original_of(file));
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
