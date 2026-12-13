use super::*;
use crate::library;
use std::cell::RefCell;
use std::sync::mpsc;

type Meanwhile = Option<Box<dyn FnOnce()>>;

thread_local! {
    /// What happens while [`record_open`] holds the log it read and has not written it yet: run
    /// once, on the thread that set it.
    static MEANWHILE: RefCell<Meanwhile> = const { RefCell::new(None) };
}

pub(super) fn meanwhile() {
    if let Some(f) = MEANWHILE.with(|m| m.borrow_mut().take()) {
        f();
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mdshared-times-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn at(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs)
}

#[test]
fn the_coordinated_open_shares_the_legacy_process_lock() {
    let dir = scratch("legacy-coordinated");
    let first = dir.join("First.md");
    let second = dir.join("Second.md");
    let other_dir = dir.clone();
    let other_note = second.clone();
    MEANWHILE.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            let error = record_open_coordinated(&other_dir, &other_note, at(2)).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        }))
    });
    record_open(&dir, &first, at(1)).unwrap();
    record_open_coordinated(&dir, &second, at(2)).unwrap();
    let log = std::fs::read_to_string(dir.join(OPENED_FILE)).unwrap();
    assert!(log.contains("First.md") && log.contains("Second.md"));
}

/// Writes `path` and sets its last change to `secs` after 1970.
fn note(path: &Path, secs: u64) {
    std::fs::write(path, "# A note\n").unwrap();
    changed_at(path, secs);
}

fn changed_at(path: &Path, secs: u64) {
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(at(secs))
        .unwrap();
}

/// A library folder `lib` inside `root`, with one group listing `a.md` and `gone.md` from the
/// folder and `outside.md` from beside it, and the notes that are there.
fn folder(name: &str) -> (PathBuf, PathBuf) {
    let root = scratch(name);
    let lib = root.join("library");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::write(
        lib.join("notes.md"),
        format!(
            "# Notes\n\n- [A](a.md)\n- [Gone](gone.md)\n- [Outside]({})\n",
            root.join("outside.md").to_string_lossy().replace('\\', "/")
        ),
    )
    .unwrap();
    note(&lib.join("a.md"), 1_700_000_000);
    note(&root.join("outside.md"), 1_600_000_000);
    (root, lib)
}

fn path_of(library: &Library, title: &str) -> PathBuf {
    library
        .entries()
        .find(|(_, e)| e.title == title)
        .map(|(_, e)| e.path.clone())
        .unwrap()
}

#[test]
fn every_note_gets_its_times_and_a_note_not_on_disk_gets_none() {
    let (root, lib) = folder("read");
    let library = library::read(&lib);
    let times = Times::read(&library);
    let a = times.get(&path_of(&library, "A")).unwrap();
    assert_eq!(a.changed, Some(at(1_700_000_000)));
    assert!(
        a.created.is_some(),
        "every system the tests run on keeps one"
    );
    assert_eq!(a.opened, None, "no app has opened it");
    assert_eq!(
        times.get(&path_of(&library, "Outside")).unwrap().changed,
        Some(at(1_600_000_000))
    );
    assert_eq!(
        times.get(&path_of(&library, "Gone")),
        Some(FileTimes::default()),
        "listed, but nothing on disk to take a time from"
    );
    assert_eq!(times.get(&lib.join("unlisted.md")), None);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_age_beside_a_note_is_how_long_ago_its_file_changed() {
    let (root, lib) = folder("age");
    let library = library::read(&lib);
    let times = Times::read(&library);
    let a = path_of(&library, "A");
    assert_eq!(
        times.age(&a, at(1_700_000_000 + 2 * 3600 + 59)),
        Some("2 h".to_string())
    );
    assert_eq!(
        times.age(&a, at(1_700_000_000 + 3 * 86_400)),
        Some("3 d".to_string())
    );
    assert_eq!(
        times.age(&a, at(1_600_000_000)),
        Some("now".to_string()),
        "a file stamped ahead of the clock"
    );
    assert_eq!(
        times.age(&path_of(&library, "Gone"), at(1_700_000_000)),
        None
    );
    assert_eq!(times.age(&lib.join("unlisted.md"), at(1_700_000_000)), None);
    // No disk is read to answer: with the file gone the times read before still answer.
    std::fs::remove_file(&a).unwrap();
    assert_eq!(
        times.age(&a, at(1_700_000_000 + 60)),
        Some("1 min".to_string())
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn an_open_is_written_in_the_library_folder_and_read_back_as_the_notes_opened_time() {
    let (root, lib) = folder("open");
    let library = library::read(&lib);
    let (a, outside) = (path_of(&library, "A"), path_of(&library, "Outside"));
    record_open(&lib, &a, at(1_800_000_000)).unwrap();
    record_open(&lib, &outside, at(1_800_000_100)).unwrap();
    let text = std::fs::read_to_string(lib.join(OPENED_FILE)).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "[opened]");
    assert!(
        lines[1].starts_with("opened=1800000100 ") && lines[1].ends_with("/outside.md"),
        "newest first, a note outside the folder by its whole path: {text}"
    );
    assert_eq!(
        lines[2], "opened=1800000000 a.md",
        "a note inside the folder relative to it, as its link is"
    );
    let times = Times::read(&library);
    assert_eq!(times.get(&a).unwrap().opened, Some(at(1_800_000_000)));
    assert_eq!(times.get(&outside).unwrap().opened, Some(at(1_800_000_100)));
    // Opened again: one line for it, at the top, with the new time.
    record_open(&lib, &a, at(1_800_000_200)).unwrap();
    let text = std::fs::read_to_string(lib.join(OPENED_FILE)).unwrap();
    assert_eq!(text.matches(" a.md").count(), 1, "{text}");
    assert_eq!(text.lines().nth(1), Some("opened=1800000200 a.md"));
    assert_eq!(
        Times::read(&library).get(&a).unwrap().opened,
        Some(at(1_800_000_200))
    );
    // It is no group, so the library reads as it did, and has not "changed".
    assert_eq!(library::read(&lib), library);
    assert!(!library.changed());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn an_open_written_with_another_spelling_of_the_path_is_the_same_note() {
    let (root, lib) = folder("spelling");
    let library = library::read(&lib);
    let a = path_of(&library, "A");
    let dotted = lib.join("..").join("library").join(".").join("a.md");
    record_open(&lib, &dotted, at(1_800_000_000)).unwrap();
    assert_eq!(
        Times::read(&library).get(&a).unwrap().opened,
        Some(at(1_800_000_000))
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_log_keeps_only_the_newest_opens() {
    let (root, lib) = folder("cap");
    let library = library::read(&lib);
    let a = path_of(&library, "A");
    let old: Vec<(SystemTime, String)> = (0..OPENED_MAX)
        .map(|i| (at(1_000_000 - i as u64), format!("old/{i}.md")))
        .collect();
    std::fs::write(lib.join(OPENED_FILE), log_text(&old)).unwrap();
    record_open(&lib, &a, at(1_800_000_000)).unwrap();
    let text = std::fs::read_to_string(lib.join(OPENED_FILE)).unwrap();
    assert_eq!(
        text.lines().count(),
        OPENED_MAX + 1,
        "the file itself holds no more than the cap, with its header"
    );
    let log = read_log(&lib);
    assert_eq!(log.len(), OPENED_MAX);
    assert_eq!(log[0], (at(1_800_000_000), "a.md".to_string()));
    assert_eq!(
        log.last().map(|(_, p)| p.as_str()),
        Some(format!("old/{}.md", OPENED_MAX - 2).as_str()),
        "the oldest went"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_log_with_lines_that_are_not_opens_reads_without_them() {
    let text = "[opened]\n\
        opened=12 a.md\n\
        opened=\n\
        opened=12\n\
        opened=12 \n\
        opened=-5 b.md\n\
        opened=x c.md\n\
        opened=18446744073709551615 d.md\n\
        opened=99999999999999999999999 e.md\n\
        other=13 f.md\n\
        no equals sign\n\
        opened=  14 g%25h=i.md\n";
    assert_eq!(
        parse_log(text),
        [
            (at(12), "a.md".to_string()),
            (at(14), "g%h=i.md".to_string())
        ]
    );
    for nonsense in ["", "\0\0", "opened", "=", "opened= ", "[opened]"] {
        assert!(parse_log(nonsense).is_empty(), "{nonsense:?}");
    }
    // A path with a line break or a percent sign goes out and comes back the same.
    let log = vec![(at(20), "odd\nname %41.md".to_string())];
    assert_eq!(parse_log(&log_text(&log)), log);
    // Before 1970 is written as 1970.
    let before = UNIX_EPOCH - Duration::from_secs(5);
    assert_eq!(
        log_text(&[(before, "x.md".to_string())]),
        "[opened]\nopened=0 x.md\n"
    );
}

#[test]
fn a_log_too_large_or_not_text_reads_as_empty_and_the_next_open_writes_it_again() {
    let (root, lib) = folder("large");
    let library = library::read(&lib);
    let a = path_of(&library, "A");
    std::fs::write(
        lib.join(OPENED_FILE),
        "opened=1 a.md\n".repeat(OPENED_BYTES / 10),
    )
    .unwrap();
    assert!(read_log(&lib).is_empty());
    assert_eq!(Times::read(&library).get(&a).unwrap().opened, None);
    record_open(&lib, &a, at(1_800_000_000)).unwrap();
    assert_eq!(read_log(&lib), [(at(1_800_000_000), "a.md".to_string())]);
    std::fs::write(lib.join(OPENED_FILE), [0xFF, 0xFE, 0x00, 0xD8, 0x3D]).unwrap();
    assert!(read_log(&lib).is_empty());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_refresh_takes_a_saved_notes_new_time_and_keeps_when_it_was_opened() {
    let (root, lib) = folder("refresh");
    let library = library::read(&lib);
    let a = path_of(&library, "A");
    let mut times = Times::read(&library);
    times.opened(&a, at(1_800_000_000));
    changed_at(&a, 1_750_000_000);
    assert_eq!(
        times.get(&a).unwrap().changed,
        Some(at(1_700_000_000)),
        "nothing is read until asked"
    );
    // Asked by another spelling of the same file.
    times.refresh(&lib.join(".").join("a.md"));
    let now = times.get(&a).unwrap();
    assert_eq!(now.changed, Some(at(1_750_000_000)));
    assert_eq!(now.opened, Some(at(1_800_000_000)));
    let before = times.clone();
    times.refresh(&lib.join("unlisted.md"));
    times.opened(&lib.join("unlisted.md"), at(1));
    assert_eq!(
        times, before,
        "a path the library does not list changes nothing"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_note_listed_twice_has_the_same_times_in_both_places() {
    let root = scratch("twice");
    let lib = root.join("library");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::write(lib.join("one.md"), "# One\n\n- [A](a.md)\n").unwrap();
    std::fs::write(
        lib.join("two.md"),
        "# Two\n\n- [A again](../library/a.md)\n",
    )
    .unwrap();
    note(&lib.join("a.md"), 1_700_000_000);
    let library = library::read(&lib);
    let mut times = Times::read(&library);
    let (first, second) = (path_of(&library, "A"), path_of(&library, "A again"));
    assert_ne!(first, second, "two spellings");
    times.opened(&first, at(1_800_000_000));
    assert_eq!(times.get(&second).unwrap().opened, Some(at(1_800_000_000)));
    assert_eq!(times.get(&second).unwrap().changed, Some(at(1_700_000_000)));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_log_near_the_readers_limit_is_kept_under_it_and_still_read() {
    let (root, lib) = folder("bytes");
    let library = library::read(&lib);
    let a = path_of(&library, "A");
    // Opens of notes with long paths, ten bytes short of what the reader takes: the next open
    // would take it over, and a log over it reads as no log at all.
    let mut old: Vec<(SystemTime, String)> = Vec::new();
    let room = OPENED_BYTES - 10;
    while log_text(&old).len() + 2 * 600 < room {
        let i = old.len();
        old.push((
            at(5_000_000 - i as u64),
            format!("{}/{i}.md", "n".repeat(500)),
        ));
    }
    let i = old.len();
    let last = format!("opened={} \n", 5_000_000 - i).len() + format!("/{i}.md").len();
    let fill = room - log_text(&old).len() - last;
    old.push((
        at(5_000_000 - i as u64),
        format!("{}/{i}.md", "n".repeat(fill)),
    ));
    assert_eq!(log_text(&old).len(), room);
    assert!(old.len() < OPENED_MAX, "the count is not what is over");
    std::fs::write(lib.join(OPENED_FILE), log_text(&old)).unwrap();
    assert_eq!(read_log(&lib), old, "read whole before the open");

    record_open(&lib, &a, at(1_800_000_000)).unwrap();
    let written = std::fs::read(lib.join(OPENED_FILE)).unwrap();
    assert!(
        written.len() <= OPENED_BYTES,
        "{} bytes written, the reader takes {OPENED_BYTES}",
        written.len()
    );
    assert_eq!(
        Times::read(&library).get(&a).unwrap().opened,
        Some(at(1_800_000_000)),
        "the open just written is read back"
    );
    let log = read_log(&lib);
    let newest = (at(1_800_000_000), "a.md".to_string());
    assert_eq!(log[0], newest);
    assert_eq!(log[1..], old[..log.len() - 1], "the newest kept, in order");
    assert_eq!(log.len(), old.len(), "the oldest went to make room");
    // As many as fit: one more would not.
    let mut more = log.clone();
    more.push(old[log.len() - 1].clone());
    assert!(log_text(&more).len() > OPENED_BYTES);
    let _ = std::fs::remove_dir_all(root);
}

/// Makes `link` a link to the folder `target`: a junction on Windows, which needs no privilege,
/// a symbolic link elsewhere. The test cannot check anything without one, so it fails then.
fn link_folder(target: &Path, link: &Path) {
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(target, link).is_ok();
    #[cfg(windows)]
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .is_ok_and(|o| o.status.success());
    #[cfg(not(any(unix, windows)))]
    let made = false;
    assert!(made, "no link could be made at {}", link.display());
}

#[test]
fn an_open_of_a_note_listed_through_a_link_is_found_again_under_the_path_listed() {
    let root = scratch("linked");
    let lib = root.join("library");
    std::fs::create_dir_all(lib.join("real")).unwrap();
    note(&lib.join("real").join("a.md"), 1_700_000_000);
    note(&lib.join("real").join("b.md"), 1_700_000_000);
    // `alias` in the library folder and `outlink` beside it both lead to `real`.
    link_folder(&lib.join("real"), &lib.join("alias"));
    link_folder(&lib.join("real"), &root.join("outlink"));
    std::fs::write(
        lib.join("notes.md"),
        format!(
            "# Notes\n\n- [A](alias/a.md)\n- [B]({}/b.md)\n",
            root.join("outlink").to_string_lossy().replace('\\', "/")
        ),
    )
    .unwrap();
    let library = library::read(&lib);
    let (a, b) = (path_of(&library, "A"), path_of(&library, "B"));
    assert!(!a.starts_with(lib.join("real")) && !b.starts_with(lib.join("real")));
    record_open(&lib, &a, at(1_800_000_000)).unwrap();
    record_open(&lib, &b, at(1_800_000_100)).unwrap();
    let times = Times::read(&library);
    assert_eq!(times.get(&a).unwrap().opened, Some(at(1_800_000_000)));
    assert_eq!(times.get(&b).unwrap().opened, Some(at(1_800_000_100)));
    // Written as listed, so a second open of the same note replaces its line.
    record_open(&lib, &a, at(1_800_000_200)).unwrap();
    let log = read_log(&lib);
    assert_eq!(log.len(), 2, "{log:?}");
    assert_eq!(log[0], (at(1_800_000_200), "alias/a.md".to_string()));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn two_opens_at_once_in_one_process_are_both_kept() {
    let (root, lib) = folder("together");
    let library = library::read(&lib);
    let (a, outside) = (path_of(&library, "A"), path_of(&library, "Outside"));
    // A log that is there, so both writes replace it (a log made new is made exclusively, and a
    // writer that finds it made meanwhile reads it again).
    record_open(&lib, &a, at(1)).unwrap();
    let (handle_out, handle_in) = mpsc::channel();
    let (lib2, outside2) = (lib.clone(), outside.clone());
    MEANWHILE.with(|m| {
        *m.borrow_mut() = Some(Box::new(move || {
            // Another thread records its open while this one holds the log it read. Without a
            // lock it writes now, and this one's write, made from the older log, drops it.
            let (done, finished) = mpsc::channel();
            let other = std::thread::spawn(move || {
                let wrote = record_open(&lib2, &outside2, at(1_800_000_100));
                let _ = done.send(());
                wrote
            });
            let _ = finished.recv_timeout(Duration::from_millis(500));
            handle_out.send(other).unwrap();
        }))
    });
    record_open(&lib, &a, at(1_800_000_000)).unwrap();
    let other = handle_in.recv_timeout(Duration::from_secs(5)).unwrap();
    other.join().unwrap().unwrap();
    let times = Times::read(&library);
    assert_eq!(times.get(&a).unwrap().opened, Some(at(1_800_000_000)));
    assert_eq!(
        times.get(&outside).unwrap().opened,
        Some(at(1_800_000_100)),
        "the other thread's open was lost"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn an_older_open_written_after_a_newer_one_keeps_the_newer_and_the_log_newest_first() {
    let (root, lib) = folder("newest");
    let library = library::read(&lib);
    let (a, outside) = (path_of(&library, "A"), path_of(&library, "Outside"));
    record_open(&lib, &a, at(300)).unwrap();
    record_open(&lib, &a, at(100)).unwrap();
    record_open(&lib, &outside, at(200)).unwrap();
    let log = read_log(&lib);
    assert_eq!(
        log[0],
        (at(300), "a.md".to_string()),
        "the newer open of a.md stays"
    );
    assert_eq!(log[1].0, at(200));
    assert_eq!(log.len(), 2);
    assert_eq!(Times::read(&library).get(&a).unwrap().opened, Some(at(300)));
    let _ = std::fs::remove_dir_all(root);
}
