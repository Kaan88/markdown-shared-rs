//! A record's signature (ROADMAP I14, `runs/seal.rs`): a record made or changed by hand is not
//! acted on, a genuine one is undone as before by a process started later, and one from before
//! signing is undone only inside the library folder.

use super::copies::{move_run, run, run_homed};
use super::*;

struct Rewrite {
    dir: PathBuf,
    library: PathBuf,
    /// The file the run rewrote from `one` to `ONE`.
    file: PathBuf,
    /// A file beside it that holds `ONE` too, and that the run never touched.
    victim: PathBuf,
    path: PathBuf,
    record: Record,
}

impl Drop for Rewrite {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A rewrite of one file, inside the library folder or beside it.
fn rewrite(tag: &str, inside_library: bool) -> Rewrite {
    let dir = crate::paths::canonical_or_absolute(&scratch(tag));
    let library = dir.join("library");
    std::fs::create_dir_all(&library).expect("the library");
    let folder = if inside_library {
        library.join("Notes")
    } else {
        dir.join("elsewhere")
    };
    rewrite_at(dir, library, &folder)
}

fn rewrite_at(dir: PathBuf, library: PathBuf, folder: &Path) -> Rewrite {
    let file = folder.join("notes.txt");
    let victim = folder.join("victim.txt");
    write_file(&file, "one\n");
    write_file(&victim, "ONE\n");
    let (path, mut record) = start_rewrite(&library, "x", None, &file).expect("a record");
    rewrite_into(
        &path,
        &mut record,
        &library,
        &rewrite_file(&file, "one\n", "ONE\n"),
    )
    .expect("the write");
    assert_eq!(read(&file), "ONE\n");
    Rewrite {
        dir,
        library,
        file,
        victim,
        path,
        record,
    }
}

/// The record as a process started later reads it: nothing is known of it but its file.
pub(super) fn read_later(path: &Path, library: &Path, record: &Record) -> Record {
    seal::forget(record);
    // What it reads back as need not be the record to the letter (an empty path comes back as
    // the library folder), and that is forgotten too.
    seal::forget(&load(path, library).expect("it reads back"));
    load(path, library).expect("it reads back")
}

/// The record's file as it was before records were signed.
pub(super) fn unsign(path: &Path) {
    let text = read(path);
    assert!(text.contains("\"signature\""), "{text}");
    std::fs::write(path, seal::without_signature(&text)).expect("written");
    assert!(!read(path).contains("\"signature\""));
}

fn is_signed(path: &Path) -> bool {
    let text = read(path);
    text.contains(",\n  \"signature\": \"hmac-sha256-v1:") && text.ends_with("\"\n}\n")
}

#[test]
fn a_new_record_is_signed_on_disk_and_reads_back_as_the_record_it_was() {
    let r = rewrite("signed-new", false);
    assert!(is_signed(&r.path), "{}", read(&r.path));
    // The JSON the record gives is as it was: the signature is the file's.
    let json = r.record.to_json(&r.library);
    assert!(!json.contains("signature"));
    assert_eq!(seal::without_signature(&read(&r.path)), json);
    assert_eq!(standing(&r.record), Standing::Signed);
    // A reader from before signing skips the member.
    assert_eq!(
        Record::from_json(&read(&r.path), &r.library).map(|read| read.to_json(&r.library)),
        Some(json.clone())
    );
    let loaded = read_later(&r.path, &r.library, &r.record);
    assert_eq!(loaded.to_json(&r.library), json);
    assert_eq!(loaded.originals, r.record.originals);
    assert_eq!(standing(&loaded), Standing::Signed);
    // A record changed in memory is another record, and nothing is known of it.
    let mut edited = loaded.clone();
    edited.originals[0].path = r.victim.clone();
    assert_eq!(standing(&edited), Standing::Unsigned);
    assert_eq!(standing(&loaded), Standing::Signed);
}

#[test]
fn a_genuine_rewrite_outside_the_library_is_undone_as_before_by_a_later_process() {
    let r = rewrite("signed-later", false);
    let loaded = read_later(&r.path, &r.library, &r.record);
    let plan = prepare(&loaded, &r.library);
    assert_eq!(plan.refusal, None);
    assert_eq!(plan.restore, vec![r.file.clone()]);
    let report = undo(&r.path, &loaded, &r.library, &mut TestGate::new());
    assert_eq!(report.refusal, None);
    assert_eq!(read(&r.file), "one\n");
    assert_eq!(report.restored, vec![r.file.clone()]);
    assert!(report.marked);
    // The record undo wrote again is signed still, and says so to the next process.
    assert!(is_signed(&r.path));
    let after = read_later(&r.path, &r.library, &loaded);
    assert_eq!(after.state, State::Undone);
    assert_eq!(standing(&after), Standing::Signed);
    assert_eq!(read(&r.victim), "ONE\n");
}

#[test]
fn a_genuine_move_in_is_undone_as_before_by_a_later_process() {
    let r = move_run("signed-move-later");
    assert!(is_signed(&r.record_path));
    let loaded = read_later(&r.record_path, &r.library, &r.record);
    assert_eq!(standing(&loaded), Standing::Signed);
    let plan = prepare(&loaded, &r.library);
    assert_eq!(plan.refusal, None);
    assert_eq!(plan.put_back.len(), 3, "{plan:?}");
    let report = undo(&r.record_path, &loaded, &r.library, &mut TestGate::new());
    assert_eq!(
        std::fs::read(&r.md).unwrap_or_default(),
        r.md_bytes,
        "{report:?}"
    );
    assert_eq!(read(&r.picture), "PNG beach");
    assert_eq!(read(&r.note), r.note_text);
    assert!(!r.copy.exists(), "{report:?}");
    assert!(is_signed(&r.record_path));
}

/// Whatever is changed in a signed record, undo does nothing: not to the file the record was
/// made to name, not to the one it named, not to the record.
#[test]
fn a_signed_record_changed_by_hand_is_refused_whatever_was_changed() {
    let two = crate::update::sha256_hex(b"TWO\n");
    let one_upper = crate::update::sha256_hex(b"ONE\n");
    type Change = Box<dyn Fn(&str) -> String>;
    let changes: [(&str, Change); 7] = [
        ("a path", Box::new(|t| t.replace("notes.txt", "victim.txt"))),
        ("a digest", Box::new(move |t| t.replace(&one_upper, &two))),
        (
            "the text put back",
            Box::new(|t| t.replace("\"text\": \"one\\n\"", "\"text\": \"mine\\n\"")),
        ),
        (
            "the state",
            Box::new(|t| t.replace("\"state\": \"writing\"", "\"state\": \"done\"")),
        ),
        (
            "the version",
            Box::new(|t| t.replace("\"version\": 1", "\"version\": 0")),
        ),
        (
            "one digit of the signature",
            Box::new(|t| {
                let at = t.len() - 5;
                let digit = if &t[at..=at] == "0" { "1" } else { "0" };
                format!("{}{digit}{}", &t[..at], &t[at + 1..])
            }),
        ),
        (
            "a member added",
            Box::new(|t| t.replacen("{\n", "{\n  \"extra\": 1,\n", 1)),
        ),
    ];
    for (what, change) in &changes {
        let r = rewrite("signed-changed", false);
        // What the change would have undo take for the file the run wrote.
        write_file(&r.dir.join("elsewhere/other.txt"), "TWO\n");
        let genuine = read(&r.path);
        let forged = change(&genuine);
        assert_ne!(forged, genuine, "{what}");
        std::fs::write(&r.path, &forged).expect("written");
        let loaded = load(&r.path, &r.library).unwrap_or_else(|| panic!("{what}: a record"));
        assert_eq!(standing(&loaded), Standing::Refused, "{what}");
        let plan = prepare(&loaded, &r.library);
        assert_eq!(plan.refusal.as_deref(), Some(RECORD_NOT_CHECKED), "{what}");
        assert!(!plan.acts(), "{what}");
        let report = undo(&r.path, &loaded, &r.library, &mut TestGate::new());
        assert_eq!(
            report.refusal.as_deref(),
            Some(RECORD_NOT_CHECKED),
            "{what}"
        );
        assert!(!report.marked && report.restored.is_empty(), "{what}");
        assert_eq!(read(&r.file), "ONE\n", "{what}");
        assert_eq!(read(&r.victim), "ONE\n", "{what}");
        assert_eq!(read(&r.path), forged, "{what}: the record is as it was");
    }
}

#[test]
fn a_signature_taken_from_another_record_is_refused() {
    let a = rewrite("signed-swap-a", false);
    let b = rewrite("signed-swap-b", false);
    let (text_a, text_b) = (read(&a.path), read(&b.path));
    let tail = |t: &str| t[t.rfind(",\n  \"signature\"").expect("signed")..].to_string();
    let body = |t: &str| t[..t.rfind(",\n  \"signature\"").expect("signed")].to_string();
    assert_ne!(tail(&text_a), tail(&text_b));
    // B's signature under A's record, as it is and repointed.
    for forged in [
        format!("{}{}", body(&text_a), tail(&text_b)),
        format!(
            "{}{}",
            body(&text_a).replace("notes.txt", "victim.txt"),
            tail(&text_b)
        ),
    ] {
        std::fs::write(&a.path, &forged).expect("written");
        let loaded = load(&a.path, &a.library).expect("a record");
        assert_eq!(standing(&loaded), Standing::Refused);
        let report = undo(&a.path, &loaded, &a.library, &mut TestGate::new());
        assert_eq!(report.refusal.as_deref(), Some(RECORD_NOT_CHECKED));
        assert_eq!(read(&a.file), "ONE\n");
        assert_eq!(read(&a.victim), "ONE\n");
    }
}

/// A lost key, or a record signed under another account: the runs signed with the other key are
/// not undone, and a run made now is signed with the key there is.
#[test]
fn a_signature_made_with_another_key_is_refused_and_new_runs_use_the_new_key() {
    key::FORCED.with(|f| f.set(Some(Some([1; 32]))));
    let old = rewrite("signed-key", false);
    seal::forget(&old.record);
    key::FORCED.with(|f| f.set(Some(Some([2; 32]))));
    let loaded = load(&old.path, &old.library).expect("a record");
    assert_eq!(standing(&loaded), Standing::Refused);
    let report = undo(&old.path, &loaded, &old.library, &mut TestGate::new());
    assert_eq!(report.refusal.as_deref(), Some(RECORD_NOT_CHECKED));
    assert_eq!(read(&old.file), "ONE\n");
    // A record someone signed with a key of their own is no better.
    let forged = seal::signed_with(
        &seal::without_signature(&read(&old.path)).replace("notes.txt", "victim.txt"),
        &[7; 32],
    );
    std::fs::write(&old.path, forged).expect("written");
    let loaded = load(&old.path, &old.library).expect("a record");
    assert_eq!(standing(&loaded), Standing::Refused);
    assert!(prepare(&loaded, &old.library).refusal.is_some());
    assert_eq!(read(&old.victim), "ONE\n");
    // A run made under the new key is undone as any.
    let new = rewrite("signed-key-new", false);
    let loaded = read_later(&new.path, &new.library, &new.record);
    assert_eq!(standing(&loaded), Standing::Signed);
    let report = undo(&new.path, &loaded, &new.library, &mut TestGate::new());
    assert_eq!(report.refusal, None);
    assert_eq!(read(&new.file), "one\n");
}

/// I14 as it was reported: a record with no signature that has undo make a file where the
/// record says one was. Nothing is made, and the copies stay.
#[test]
fn an_unsigned_record_cannot_have_undo_make_a_file_outside_the_library() {
    let r = move_run("unsigned-move");
    let startup = r.dir.join("Startup").join("run-me.md");
    std::fs::create_dir_all(startup.parent().expect("a folder")).expect("the folder");
    let was = super::stored(&r.md, &r.library);
    let aimed = super::stored(&startup, &r.library);
    for repoint in [false, true] {
        let mut text = seal::without_signature(&read(&r.record_path));
        if repoint {
            assert!(text.contains(&esc(&was)), "{text}");
            text = text.replace(&esc(&was), &esc(&aimed));
        }
        std::fs::write(&r.record_path, &text).expect("written");
        seal::forget(&r.record);
        let loaded = load(&r.record_path, &r.library).expect("a record");
        assert_eq!(standing(&loaded), Standing::Unsigned);
        let plan = prepare(&loaded, &r.library);
        let why = plan.refusal.clone().expect("refused");
        assert!(why.contains("not signed"), "{why}");
        assert!(why.contains("outside the library folder"), "{why}");
        assert!(!plan.acts());
        let report = undo(&r.record_path, &loaded, &r.library, &mut TestGate::new());
        assert_eq!(report.refusal, Some(why));
        assert!(!startup.exists() && !r.md.exists() && !r.picture.exists());
        assert!(r.copy.exists(), "the copy stays");
        assert_ne!(read(&r.note), r.note_text, "the note is as the run left it");
        assert_eq!(read(&r.record_path), text, "the record is as it was");
    }
}

#[test]
fn an_unsigned_rewrite_is_undone_inside_the_library_and_refused_outside_it() {
    let inside = rewrite("unsigned-inside", true);
    unsign(&inside.path);
    let loaded = read_later(&inside.path, &inside.library, &inside.record);
    assert_eq!(standing(&loaded), Standing::Unsigned);
    assert_eq!(prepare(&loaded, &inside.library).refusal, None);
    let report = undo(&inside.path, &loaded, &inside.library, &mut TestGate::new());
    assert_eq!(report.refusal, None);
    assert_eq!(read(&inside.file), "one\n");
    // Undo marks it and does not sign it: it is still a record from before signing.
    assert!(report.marked);
    assert!(!is_signed(&inside.path));
    let after = load(&inside.path, &inside.library).expect("a record");
    assert_eq!(after.state, State::Undone);
    assert_eq!(standing(&after), Standing::Unsigned);

    let outside = rewrite("unsigned-outside", false);
    unsign(&outside.path);
    let loaded = read_later(&outside.path, &outside.library, &outside.record);
    let why = prepare(&loaded, &outside.library).refusal.expect("refused");
    assert!(
        why.contains(&outside.file.display().to_string()) && why.contains("not signed"),
        "{why}"
    );
    let report = undo(
        &outside.path,
        &loaded,
        &outside.library,
        &mut TestGate::new(),
    );
    assert_eq!(report.refusal, Some(why));
    assert_eq!(read(&outside.file), "ONE\n");
    assert!(!report.marked);
}

/// A run that only made files in the library and listed them writes nowhere else when it is
/// undone, so its record from before signing is undone as it always was.
#[test]
fn an_unsigned_run_of_copies_is_undone_as_before() {
    let r = run("unsigned-copies");
    unsign(&r.record_path);
    let loaded = read_later(&r.record_path, &r.library, &r.record);
    assert_eq!(standing(&loaded), Standing::Unsigned);
    let plan = prepare(&loaded, &r.library);
    assert_eq!(plan.refusal, None);
    let report = undo(&r.record_path, &loaded, &r.library, &mut TestGate::new());
    assert!(!r.copy.exists() && !r.picture.exists(), "{report:?}");
    assert!(r.linked.exists() && r.original_picture.exists());
    assert_eq!(read(&r.group), r.before);
    assert!(!is_signed(&r.record_path));
}

/// A folder in the library that is a link to one outside it is outside it.
#[test]
fn an_unsigned_record_does_not_reach_outside_the_library_through_a_link() {
    let dir = crate::paths::canonical_or_absolute(&scratch("unsigned-link"));
    let library = dir.join("library");
    let target = dir.join("elsewhere");
    std::fs::create_dir_all(&library).expect("the library");
    std::fs::create_dir_all(&target).expect("the target");
    let link = library.join("Out");
    crate::runs::confined::tests::must_link_folder(&target, &link);
    let r = rewrite_at(dir, library, &link);
    assert_eq!(read(&target.join("notes.txt")), "ONE\n", "through the link");
    unsign(&r.path);
    let loaded = read_later(&r.path, &r.library, &r.record);
    let why = prepare(&loaded, &r.library).refusal.expect("refused");
    assert!(why.contains("outside the library folder"), "{why}");
    let report = undo(&r.path, &loaded, &r.library, &mut TestGate::new());
    assert!(report.refusal.is_some());
    assert_eq!(read(&target.join("notes.txt")), "ONE\n");
    // The link goes before the scratch folder does, so nothing is removed through it.
    #[cfg(windows)]
    let _ = std::fs::remove_dir(&link);
    #[cfg(not(windows))]
    let _ = std::fs::remove_file(&link);
}

/// Writing a record again never makes a signed record of one that was not: not after it was
/// read without a signature, not after it was read with a bad one, and not when a genuine file
/// is put under its name in between.
#[test]
fn writing_a_record_again_does_not_sign_one_that_was_not_genuine() {
    // Read without a signature, then closed as finish and undo close it.
    let r = rewrite("launder-unsigned", false);
    let genuine = read(&r.path);
    unsign(&r.path);
    let loaded = read_later(&r.path, &r.library, &r.record);
    let mut forged = loaded.clone();
    forged.originals[0].path = r.victim.clone();
    forged.state = State::Done;
    forged.close(&r.path, &r.library).expect("written");
    assert!(!is_signed(&r.path));
    assert_eq!(standing(&forged), Standing::Unsigned);
    // A genuine file put there meanwhile does not lend its standing to the next write.
    std::fs::write(&r.path, &genuine).expect("swapped in");
    forged.close(&r.path, &r.library).expect("written");
    assert!(!is_signed(&r.path), "{}", read(&r.path));
    assert_eq!(standing(&forged), Standing::Unsigned);
    let again = load(&r.path, &r.library).expect("a record");
    assert_eq!(standing(&again), Standing::Unsigned);
    assert!(prepare(&again, &r.library).refusal.is_some());
    assert_eq!(read(&r.victim), "ONE\n");

    // Read with a signature that is not ours: written again, it has none.
    let r = rewrite("launder-refused", false);
    std::fs::write(&r.path, read(&r.path).replace("notes.txt", "victim.txt")).expect("forged");
    let loaded = load(&r.path, &r.library).expect("a record");
    assert_eq!(standing(&loaded), Standing::Refused);
    loaded.close(&r.path, &r.library).expect("written");
    assert!(!is_signed(&r.path));
    let again = load(&r.path, &r.library).expect("a record");
    assert_ne!(standing(&again), Standing::Signed);
    assert!(prepare(&again, &r.library).refusal.is_some());

    // A record closed where no file is has nothing to continue.
    let r = rewrite("launder-nowhere", false);
    let nowhere = r.path.with_file_name("2026-01-01T00-00-00Z-rewrite.json");
    let mut other = r.record.clone();
    other.instruction = "another".to_string();
    other.close(&nowhere, &r.library).expect("written");
    assert!(!is_signed(&nowhere));
    assert_eq!(standing(&other), Standing::Unsigned);
}

/// With no key to be had a run is still undone in the session that made it; its record has no
/// signature, and is a record from before signing to the next session.
#[test]
fn with_no_key_a_run_is_undone_in_its_session_and_is_unsigned_to_the_next() {
    // A record signed while there was a key cannot be checked without one. Nothing is held
    // against it: it is unsigned for now, so undo writes nothing outside the library.
    let signed = rewrite("nokey-signed", false);
    seal::forget(&signed.record);
    key::FORCED.with(|f| f.set(Some(None)));
    let loaded = load(&signed.path, &signed.library).expect("a record");
    assert_eq!(standing(&loaded), Standing::Unsigned);
    let report = undo(&signed.path, &loaded, &signed.library, &mut TestGate::new());
    assert!(report.refusal.is_some_and(|why| why.contains("not signed")));
    assert_eq!(read(&signed.file), "ONE\n");
    assert!(is_signed(&signed.path), "the file is as it was");
    // The key is back: the same file is a signed record again, is undone as any, and the
    // record undo writes is signed, so nothing was lost by the key being away.
    key::FORCED.with(|f| f.set(None));
    key::FORCED.with(|f| f.set(Some(Some([0x4B; 32]))));
    let loaded = load(&signed.path, &signed.library).expect("a record");
    assert_eq!(standing(&loaded), Standing::Signed);
    let report = undo(&signed.path, &loaded, &signed.library, &mut TestGate::new());
    assert_eq!(report.refusal, None);
    assert_eq!(read(&signed.file), "one\n");
    assert!(is_signed(&signed.path));
    key::FORCED.with(|f| f.set(Some(None)));

    let r = rewrite("nokey", false);
    assert!(!read(&r.path).contains("signature"));
    assert_eq!(standing(&r.record), Standing::Signed);
    let loaded = load(&r.path, &r.library).expect("a record");
    assert_eq!(standing(&loaded), Standing::Signed);
    let report = undo(&r.path, &loaded, &r.library, &mut TestGate::new());
    assert_eq!(report.refusal, None);
    assert_eq!(read(&r.file), "one\n");
    assert_eq!(
        standing(&load(&r.path, &r.library).expect("a record")),
        Standing::Signed
    );

    let next = rewrite("nokey-next", false);
    let loaded = read_later(&next.path, &next.library, &next.record);
    assert_eq!(standing(&loaded), Standing::Unsigned);
    let report = undo(&next.path, &loaded, &next.library, &mut TestGate::new());
    assert!(report.refusal.is_some_and(|why| why.contains("not signed")));
    assert_eq!(read(&next.file), "ONE\n");
}

#[test]
fn nonsense_under_a_signature_is_never_acted_on_and_never_panics() {
    let r = rewrite("signed-nonsense", false);
    let genuine = read(&r.path);
    let zeros = format!(
        ",\n  \"signature\": \"hmac-sha256-v1:{}\"\n}}\n",
        "0".repeat(64)
    );
    let body = seal::without_signature(&genuine);
    let open = body.trim_end().trim_end_matches('}').trim_end().to_string();
    // Not records at all, signed or not.
    for text in [
        String::new(),
        zeros.clone(),
        format!("{{{zeros}"),
        format!("[1, 2{zeros}"),
        format!("{}{zeros}", "{".repeat(100)),
        "\u{FEFF}{}".to_string(),
    ] {
        std::fs::write(&r.path, &text).expect("written");
        assert!(load(&r.path, &r.library).is_none(), "{text:?}");
    }
    // The record under a signature of zeros, and under two signatures.
    for text in [
        format!("{open}{zeros}"),
        format!(
            "{}{zeros}",
            genuine.trim_end().trim_end_matches('}').trim_end()
        ),
    ] {
        std::fs::write(&r.path, &text).expect("written");
        let loaded = load(&r.path, &r.library).expect("a record");
        assert_eq!(standing(&loaded), Standing::Refused, "{text}");
        assert!(prepare(&loaded, &r.library).refusal.is_some());
    }
    // A signature that is not the last member is no signature: the record is unsigned.
    let first = body.replacen(
        "{\n",
        &format!(
            "{{\n  \"signature\": \"hmac-sha256-v1:{}\",\n",
            "0".repeat(64)
        ),
        1,
    );
    std::fs::write(&r.path, first).expect("written");
    seal::forget(&r.record);
    let loaded = load(&r.path, &r.library).expect("a record");
    assert_eq!(standing(&loaded), Standing::Unsigned);
    assert!(prepare(&loaded, &r.library).refusal.is_some());
    assert_eq!(read(&r.file), "ONE\n");
    // A record nothing is known of, with no library folder to be inside of.
    let mut unknown = r.record.clone();
    unknown.instruction = "never saved".to_string();
    unknown.originals[0].path = PathBuf::from("relative.txt");
    assert_eq!(standing(&unknown), Standing::Unsigned);
    for library in [Path::new(""), Path::new("relative"), r.library.as_path()] {
        assert!(prepare(&unknown, library).refusal.is_some());
        let report = undo(&r.path, &unknown, library, &mut TestGate::new());
        assert!(report.refusal.is_some() && !report.marked);
    }
}

/// A record that just fits is signed and its file is no more than a version from before signing
/// reads; one the application sized to the last byte by itself is written without a signature
/// sooner than too long.
#[test]
fn a_signed_record_is_never_longer_than_a_version_from_before_signing_reads() {
    let dir = crate::paths::canonical_or_absolute(&scratch("signed-size"));
    let library = dir.join("library");
    std::fs::create_dir_all(&library).expect("the library");
    let file = dir.join("notes.txt");
    write_file(&file, "one\n");
    let (path, mut record) = start_rewrite(&library, "x", None, &file).expect("a record");
    let fits = |n: usize| {
        rewrite_fits(
            &record,
            &library,
            &rewrite_file(&file, &"a".repeat(n), "b\n"),
        )
    };
    let (mut low, mut high) = (0usize, RECORD_MAX as usize);
    while low + 1 < high {
        let mid = (low + high) / 2;
        if fits(mid) { low = mid } else { high = mid }
    }
    assert!(fits(low) && !fits(low + 1), "{low}");
    let before = "a".repeat(low);
    write_file(&file, &before);
    rewrite_into(
        &path,
        &mut record,
        &library,
        &rewrite_file(&file, &before, "b\n"),
    )
    .expect("the write");
    // Closed in its longest state, the file is signed and still within the limit.
    let mut closed = record.clone();
    closed.state = State::UndoPending;
    closed.close(&path, &library).expect("written");
    let len = std::fs::metadata(&path).expect("the record").len();
    assert!(is_signed(&path));
    assert!(len <= RECORD_MAX, "{len}");
    assert!(
        len + seal::SIGNATURE > RECORD_MAX,
        "it is the longest that fits: {len}"
    );
    assert_eq!(
        standing(&read_later(&path, &library, &closed)),
        Standing::Signed
    );

    // A record whose own JSON is the limit to the byte, as an application's own measure
    // allows: no signature fits, so it has none, and reads back.
    let mut full = start_rewrite(&library, "y", None, &file)
        .expect("a record")
        .1;
    let room = RECORD_MAX as usize - full.to_json(&library).len();
    full.instruction.push_str(&"i".repeat(room));
    assert_eq!(full.to_json(&library).len() as u64, RECORD_MAX);
    let full_path = full.create(&library).expect("written");
    assert!(!is_signed(&full_path));
    assert_eq!(
        std::fs::metadata(&full_path).expect("there").len(),
        RECORD_MAX
    );
    assert_eq!(
        standing(&full),
        Standing::Signed,
        "in the session that made it"
    );
    assert_eq!(
        standing(&read_later(&full_path, &library, &full)),
        Standing::Unsigned
    );
    // One byte shorter than what a signature needs is unsigned too; with room, signed.
    for (spare, signed) in [(seal::SIGNATURE - 4, false), (seal::SIGNATURE - 3, true)] {
        let mut near = full.clone();
        near.instruction
            .truncate(near.instruction.len() - spare as usize);
        let near_path = near.create(&library).expect("written");
        assert_eq!(is_signed(&near_path), signed, "{spare}");
        assert!(std::fs::metadata(&near_path).expect("there").len() <= RECORD_MAX);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The reviewer's race, through undo itself: the record has no signature, its file is inside
/// the library when undo plans, and its folder is a link out of the library by the time undo
/// writes. The file outside holds what the run wrote, so every check of its bytes passes; it
/// is not written all the same.
#[test]
fn an_unsigned_undo_is_not_led_out_of_the_library_by_a_link_put_there_after_the_plan() {
    let r = rewrite("unsigned-swap", true);
    let notes = r.library.join("Notes");
    let moved = r.library.join("Notes.moved");
    let outside = r.dir.join("elsewhere");
    write_file(&outside.join("notes.txt"), "ONE\n");
    unsign(&r.path);
    let loaded = read_later(&r.path, &r.library, &r.record);
    let plan = prepare(&loaded, &r.library);
    assert_eq!(plan.refusal, None);
    assert_eq!(plan.restore, vec![r.file.clone()]);
    let swap = {
        let (notes, moved, outside) = (notes.clone(), moved.clone(), outside.clone());
        move || {
            std::fs::rename(&notes, &moved).expect("moved away");
            crate::runs::confined::tests::must_link_folder(&outside, &notes);
        }
    };
    seal::AFTER_PLAN.with(|hook| *hook.borrow_mut() = Some(Box::new(swap)));
    let report = undo(&r.path, &loaded, &r.library, &mut TestGate::new());
    assert_eq!(read(&outside.join("notes.txt")), "ONE\n", "{report:?}");
    assert!(report.restored.is_empty(), "{report:?}");
    assert_eq!(report.failures.len(), 1, "{report:?}");
    assert!(
        report.failures[0].why.contains("not inside the library"),
        "{report:?}"
    );
    // The run's own file, moved away by the swap, is as the run left it, and the record says
    // the undo is still to be done.
    assert_eq!(read(&moved.join("notes.txt")), "ONE\n");
    assert_eq!(
        load(&r.path, &r.library).map(|after| after.state),
        Some(State::UndoPending)
    );
    crate::runs::confined::tests::unlink_folder(&notes);
    std::fs::rename(&moved, &notes).expect("moved back");
    // With the folder its own again the same undo goes through.
    let again = load(&r.path, &r.library).expect("a record");
    let report = undo(&r.path, &again, &r.library, &mut TestGate::new());
    assert_eq!(read(&r.file), "one\n", "{report:?}");

    // A signed record is written as it always was: the hook changes nothing for it.
    let signed = rewrite("signed-swap", true);
    seal::AFTER_PLAN.with(|hook| *hook.borrow_mut() = Some(Box::new(|| {})));
    let report = undo(
        &signed.path,
        &signed.record,
        &signed.library,
        &mut TestGate::new(),
    );
    assert_eq!(read(&signed.file), "one\n", "{report:?}");
}

/// A library file is in the library folder, but its name can be a link to a file anywhere,
/// and undo rewrites library files through the application's gate, by path. For a record with
/// no signature the group's file and the files whose text the record holds must lead inside.
#[test]
fn an_unsigned_record_does_not_have_undo_rewrite_a_library_file_that_leads_outside() {
    let r = run("unsigned-libfile");
    let outside = r.dir.join("elsewhere").join("victim.md");
    write_file(&outside, "# Victim\n");
    // The rule itself, whatever the reach says of such a record: the group's file, then a
    // file of `added`, then both inside.
    let mut record = r.record.clone();
    assert_eq!(seal::library_files_refusal(&record, &r.library), None);
    seal::forget(&record);
    record.instruction = "never saved".to_string();
    assert_eq!(standing(&record), Standing::Unsigned);
    assert_eq!(
        seal::library_files_refusal(&record, &r.library),
        None,
        "all inside"
    );
    assert!(
        !record.added.is_empty(),
        "the run kept the text before its add"
    );
    record.added[0].file = outside.clone();
    let why = seal::library_files_refusal(&record, &r.library).expect("refused");
    assert!(why.contains(&outside.display().to_string()), "{why}");
    record.added.clear();
    record.group.file = outside.clone();
    let why = seal::library_files_refusal(&record, &r.library).expect("refused");
    assert!(
        why.contains(&outside.display().to_string()) && why.contains("not signed"),
        "{why}"
    );
    // Undo refuses such a record whatever kind it says it is.
    for kind in [Kind::Split, Kind::Markdown, Kind::Links, Kind::Notes] {
        record.kind = kind;
        assert!(prepare(&record, &r.library).refusal.is_some(), "{kind:?}");
    }
    // A record with no group has no library file, and an empty path is no file to check.
    record.group.file = PathBuf::new();
    assert_eq!(seal::library_files_refusal(&record, &r.library), None);

    // And on the disk: the group's own file replaced by a link to a file outside that holds
    // the same text. Undo refuses, and the file outside keeps the run's lines.
    let with_lines = read(&r.group);
    std::fs::write(&outside, &with_lines).expect("the same text");
    std::fs::remove_file(&r.group).expect("removed");
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&outside, &r.group).is_ok();
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_file(&outside, &r.group).is_ok();
    #[cfg(not(any(unix, windows)))]
    let linked = false;
    if !linked {
        // Windows gives leave to link a file only to an administrator or in developer mode.
        eprintln!("SKIPPED: no file link could be made here, so the link itself was not tried");
        return;
    }
    unsign(&r.record_path);
    let loaded = read_later(&r.record_path, &r.library, &r.record);
    let why = prepare(&loaded, &r.library).refusal.expect("refused");
    assert!(why.contains("not signed"), "{why}");
    let report = undo(&r.record_path, &loaded, &r.library, &mut TestGate::new());
    assert!(report.refusal.is_some() && report.removed_links == 0);
    assert_eq!(read(&outside), with_lines);
    assert!(r.copy.exists());
    let _ = std::fs::remove_file(&r.group);
}

/// The same asked again when undo is about to call the gate: a library file that led inside
/// when undo planned and leads outside now is not handed to the gate.
#[test]
fn an_unsigned_undo_does_not_hand_the_gate_a_library_file_that_leads_outside_by_then() {
    let r = run("unsigned-libfile-late");
    let outside = r.dir.join("elsewhere").join("victim.md");
    let with_lines = read(&r.group);
    write_file(&outside, &with_lines);
    // Whether a file link can be made here at all.
    let probe = r.dir.join("probe.md");
    #[cfg(unix)]
    let can = std::os::unix::fs::symlink(&outside, &probe).is_ok();
    #[cfg(windows)]
    let can = std::os::windows::fs::symlink_file(&outside, &probe).is_ok();
    #[cfg(not(any(unix, windows)))]
    let can = false;
    if !can {
        eprintln!("SKIPPED: no file link could be made here, so nothing was tried");
        return;
    }
    let _ = std::fs::remove_file(&probe);
    unsign(&r.record_path);
    let loaded = read_later(&r.record_path, &r.library, &r.record);
    assert_eq!(prepare(&loaded, &r.library).refusal, None);
    let swap = {
        let (group, outside) = (r.group.clone(), outside.clone());
        move || {
            std::fs::remove_file(&group).expect("removed");
            #[cfg(unix)]
            std::os::unix::fs::symlink(&outside, &group).expect("a link");
            #[cfg(windows)]
            std::os::windows::fs::symlink_file(&outside, &group).expect("a link");
        }
    };
    seal::AFTER_PLAN.with(|hook| *hook.borrow_mut() = Some(Box::new(swap)));
    let mut gate = TestGate::new();
    let report = undo(&r.record_path, &loaded, &r.library, &mut gate);
    assert_eq!(read(&outside), with_lines, "{report:?}");
    assert!(gate.removed.is_empty(), "the gate was not called");
    assert_eq!(report.removed_links, 0);
    assert!(
        report
            .failures
            .iter()
            .any(|f| f.why.contains("not inside the library")),
        "{report:?}"
    );
    let _ = std::fs::remove_file(&r.group);
}

/// What undo removes for a record with no signature goes by the same way as what it writes:
/// a folder of the library swapped for a link out of it after the plan does not lead a removal
/// outside, though the files outside hold exactly the bytes the record names.
#[test]
fn an_unsigned_undo_removes_nothing_through_a_link_put_there_after_the_plan() {
    let r = run("unsigned-remove-swap");
    let home = r.library.join("Trips");
    let moved = r.library.join("Trips.moved");
    let outside = r.dir.join("elsewhere");
    // The same files, byte for byte, where the link will lead.
    write_file(&outside.join("trip.md"), &read(&r.copy));
    write_file(&outside.join("img").join("beach.png"), &read(&r.picture));
    unsign(&r.record_path);
    let loaded = read_later(&r.record_path, &r.library, &r.record);
    let plan = prepare(&loaded, &r.library);
    assert_eq!(plan.refusal, None);
    assert_eq!(plan.notes, vec![r.copy.clone()], "{plan:?}");
    let swap = {
        let (home, moved, outside) = (home.clone(), moved.clone(), outside.clone());
        move || {
            std::fs::rename(&home, &moved).expect("moved away");
            crate::runs::confined::tests::must_link_folder(&outside, &home);
        }
    };
    seal::AFTER_PLAN.with(|hook| *hook.borrow_mut() = Some(Box::new(swap)));
    let report = undo(&r.record_path, &loaded, &r.library, &mut TestGate::new());
    assert!(outside.join("trip.md").is_file(), "{report:?}");
    assert!(
        outside.join("img").join("beach.png").is_file(),
        "{report:?}"
    );
    assert!(outside.join("img").is_dir(), "{report:?}");
    assert!(report.removed_notes.is_empty(), "{report:?}");
    assert!(report.removed_pictures.is_empty(), "{report:?}");
    assert!(report.folders_removed.is_empty(), "{report:?}");
    // Undo's own look at each file, just before, already finds it outside and keeps it.
    assert!(
        report.kept.iter().any(|p| same_path(p, &r.copy)),
        "{report:?}"
    );
    crate::runs::confined::tests::unlink_folder(&home);
    std::fs::rename(&moved, &home).expect("moved back");
    assert!(r.copy.is_file(), "the run's own copy is where it was");

    // And the removal itself, should the link appear after that look: the way undo removes
    // for an unsigned record does not follow it.
    let sha = digest_of(&r.copy).expect("the copy reads");
    let outside_sha = digest_of(&outside.join("trip.md")).expect("the same bytes");
    assert_eq!(sha, outside_sha);
    let mut bin = seal::Disposal::RemoveInside {
        library: &r.library,
        root: crate::runs::confined::Root::pin(&r.library),
        home: None,
    };
    let swap = {
        let (home, moved, outside) = (home.clone(), moved.clone(), outside.clone());
        move || {
            std::fs::rename(&home, &moved).expect("moved away");
            crate::runs::confined::tests::must_link_folder(&outside, &home);
        }
    };
    crate::runs::confined::BEFORE_REACHING.with(|hook| *hook.borrow_mut() = Some(Box::new(swap)));
    let refused = bin.dispose(&mut Delete, &r.copy, &sha).expect_err("a link");
    assert!(refused.contains("not inside the library"), "{refused}");
    assert!(outside.join("trip.md").is_file());
    crate::runs::confined::tests::unlink_folder(&home);
    std::fs::rename(&moved, &home).expect("moved back");
    // A file outside the library is not removed, and neither is one in a group's folder
    // outside the library: that folder is named by a library file, which whoever planted the
    // record can write, and this removal is for good (OH2).
    assert!(
        bin.dispose(&mut Delete, &outside.join("trip.md"), &sha)
            .is_err()
    );
    assert!(outside.join("trip.md").is_file());
    let mut with_home = seal::Disposal::RemoveInside {
        library: &r.library,
        root: crate::runs::confined::Root::pin(&r.library),
        home: Some(outside.clone()),
    };
    let kept = with_home
        .dispose(&mut Delete, &outside.join("trip.md"), &sha)
        .expect_err("kept");
    assert!(kept.contains("not signed"), "{kept}");
    assert!(outside.join("trip.md").is_file());
    bin.dispose(&mut Delete, &r.copy, &sha).expect("removed");
    assert!(!r.copy.exists());
}

/// Without a link in the way, an unsigned run's files, its folders and the group file it made
/// go as they always did, in the library and in a group's folder outside it.
#[test]
fn an_unsigned_undo_removes_what_the_run_made_as_before() {
    let r = run("unsigned-remove");
    unsign(&r.record_path);
    let loaded = read_later(&r.record_path, &r.library, &r.record);
    let report = undo(&r.record_path, &loaded, &r.library, &mut TestGate::new());
    assert_eq!(report.removed_notes, vec![r.copy.clone()], "{report:?}");
    assert_eq!(
        report.removed_pictures,
        vec![r.picture.clone()],
        "{report:?}"
    );
    assert!(report.bin_failures.is_empty(), "{report:?}");
    assert!(!r.copy.exists() && !r.picture.exists());
    assert!(r.linked.exists() && r.original_picture.exists());
    for folder in &report.folders_removed {
        assert!(!folder.exists(), "{}", folder.display());
    }
    assert!(report.folders_kept.is_empty(), "{report:?}");
}

/// A bin that stands for the system's: it moves each file into a folder of its own, where it
/// can be taken back from, or refuses every file with `refuse` (no bin on that drive). It says
/// so ([`Bin::recoverable`]), as an application's bin over the system's does.
pub(super) struct Recycling {
    pub(super) into: PathBuf,
    pub(super) refuse: Option<String>,
    pub(super) calls: Vec<PathBuf>,
}

impl Recycling {
    pub(super) fn new(dir: &Path) -> Recycling {
        let into = dir.join("bin");
        std::fs::create_dir_all(&into).expect("the bin");
        Recycling {
            into,
            refuse: None,
            calls: Vec::new(),
        }
    }
}

impl Bin for Recycling {
    fn recycle(&mut self, path: &Path) -> Result<(), String> {
        self.calls.push(path.to_path_buf());
        if let Some(why) = &self.refuse {
            return Err(why.clone());
        }
        let to = self.into.join(path.file_name().unwrap_or_default());
        std::fs::rename(path, to).map_err(|e| e.to_string())
    }

    fn recoverable(&self) -> bool {
        true
    }
}

/// An unsigned run whose group's folder lies outside the library, as an older run's may and a
/// planted one's would (OH2).
pub(super) fn unsigned_outside(tag: &str) -> (super::copies::Run1, Record) {
    let r = run_homed(tag, true);
    assert!(!r.copy.starts_with(&r.library), "{}", r.copy.display());
    unsign(&r.record_path);
    let loaded = read_later(&r.record_path, &r.library, &r.record);
    assert_eq!(standing(&loaded), Standing::Unsigned);
    assert_eq!(prepare(&loaded, &r.library).refusal, None);
    (r, loaded)
}

/// OH2: undo of an unsigned record removes nothing for good outside the library, though the
/// group's file names the folder and the files there are the bytes the record names. With no
/// Recycle Bin to put them in, they are kept, and the report says why.
#[test]
fn an_unsigned_undo_with_no_bin_keeps_what_lies_outside_the_library() {
    let (r, loaded) = unsigned_outside("oh2-no-bin");
    let report = undo(&r.record_path, &loaded, &r.library, &mut TestGate::new());
    assert!(r.copy.is_file() && r.picture.is_file(), "{report:?}");
    assert!(report.removed_notes.is_empty(), "{report:?}");
    assert!(report.removed_pictures.is_empty(), "{report:?}");
    assert!(
        report
            .bin_failures
            .iter()
            .any(|f| f.why.contains("not signed")),
        "{report:?}"
    );
    assert!(r.picture.parent().is_some_and(Path::is_dir));
    // A bin that removes for good, handed to `undo_with`, is not handed them either.
    let report = undo_with(
        &r.record_path,
        &loaded,
        &r.library,
        &mut TestGate::new(),
        &mut Delete,
    );
    assert!(r.copy.is_file() && r.picture.is_file(), "{report:?}");
    assert!(report.removed_notes.is_empty(), "{report:?}");
    // Nor is a system bin that has no bin to offer there: the files stay.
    let mut none = Recycling::new(&r.dir);
    none.refuse = Some("this drive has no Recycle Bin".to_string());
    let report = undo_with(
        &r.record_path,
        &loaded,
        &r.library,
        &mut TestGate::new(),
        &mut none,
    );
    assert!(r.copy.is_file() && r.picture.is_file(), "{report:?}");
    assert!(!report.bin_failures.is_empty(), "{report:?}");
}

/// OH2: the same run undone with the system's bin: the files outside the library go to the bin,
/// where they can be taken back from, as an older genuine run's always could. The bin says so
/// ([`Bin::recoverable`]); one that does not is handed none of them (C10, in `disposal.rs`).
#[test]
fn an_unsigned_undo_puts_what_lies_outside_the_library_in_the_bin() {
    let (r, loaded) = unsigned_outside("oh2-bin");
    let mut bin = Recycling::new(&r.dir);
    let report = undo_with(
        &r.record_path,
        &loaded,
        &r.library,
        &mut TestGate::new(),
        &mut bin,
    );
    assert_eq!(report.removed_notes, vec![r.copy.clone()], "{report:?}");
    assert_eq!(
        report.removed_pictures,
        vec![r.picture.clone()],
        "{report:?}"
    );
    assert!(bin.into.join("trip.md").is_file());
    assert!(bin.into.join("beach.png").is_file());
    assert!(r.linked.exists() && r.original_picture.exists());
}

/// A signed run whose group's folder lies outside the library is undone as before: its files
/// are removed for good.
#[test]
fn a_signed_undo_removes_what_lies_outside_the_library_as_before() {
    let r = run_homed("oh2-signed", true);
    let loaded = read_later(&r.record_path, &r.library, &r.record);
    assert_eq!(standing(&loaded), Standing::Signed);
    let report = undo(&r.record_path, &loaded, &r.library, &mut TestGate::new());
    assert_eq!(report.removed_notes, vec![r.copy.clone()], "{report:?}");
    assert!(!r.copy.exists() && !r.picture.exists(), "{report:?}");
    assert!(report.bin_failures.is_empty(), "{report:?}");
}
