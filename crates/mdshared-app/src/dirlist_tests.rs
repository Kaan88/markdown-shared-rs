use super::*;
use std::cell::Cell;
use std::fs;
use std::time::{Duration, Instant};

/// A folder of its own under the temporary folder, removed when dropped.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let dir =
            std::env::temp_dir().join(format!("mdshared-dirlist-{name}-{}", std::process::id()));
        _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }

    fn file(&self, rel: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }

    fn dir(&self, rel: &str) -> PathBuf {
        let path = self.0.join(rel);
        fs::create_dir_all(&path).unwrap();
        path
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.0);
    }
}

fn names(listing: &Listing) -> Vec<String> {
    listing.visible().map(|e| e.name.clone()).collect()
}

/// An entry of a made-up folder, for the sorts and the filters, which are pure arithmetic.
fn entry(name: &str, kind: Kind, size: u64, modified: Option<SystemTime>) -> Entry {
    Entry {
        path: PathBuf::from("/made/up").join(name),
        name: name.to_string(),
        kind,
        size,
        modified,
        created: None,
        hidden: false,
    }
}

fn at(secs: u64) -> Option<SystemTime> {
    Some(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
}

/// Waits for a worker to end, up to five seconds, so a broken one fails a test instead of
/// hanging it.
fn wait_until(mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < end, "the worker did not finish in time");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Makes a folder link pointing at `target`; false where the machine does not allow it.
fn link_dir(target: &Path, link: &Path) -> bool {
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_dir(target, link).is_ok()
    }
    #[cfg(not(windows))]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
}

/// Marks `path` hidden with the system's own tool; the attribute is what Windows hides by.
#[cfg(windows)]
fn make_hidden(path: &Path) {
    let status = std::process::Command::new("attrib")
        .arg("+h")
        .arg(path)
        .status()
        .expect("attrib runs");
    assert!(status.success(), "attrib +h {path:?} failed");
}

/// Sets the hidden attribute on the link itself, never on what it points at.
#[cfg(windows)]
fn hide_link(path: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_HIDDEN, GetFileAttributesW, SetFileAttributesW,
    };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: `wide` is a NUL-terminated wide string that outlives both calls, and neither call
    // keeps the pointer.
    let attributes = unsafe { GetFileAttributesW(wide.as_ptr()) };
    assert_ne!(attributes, u32::MAX, "the link is there: {path:?}");
    // SAFETY: the same NUL-terminated string, still alive; the call only reads it.
    let done = unsafe { SetFileAttributesW(wide.as_ptr(), attributes | FILE_ATTRIBUTE_HIDDEN) };
    assert_ne!(done, 0, "the link's own attribute is set: {path:?}");
}

#[test]
fn reading_a_folder_gives_its_entries_and_their_kinds() {
    let d = Dir::new("read");
    d.dir("sub");
    d.file("a.txt", b"hello");
    d.file("noext", b"");
    let mut listing = Listing::new();
    let remap = listing.set_folder(Some(d.0.clone()));
    assert!(remap.is_empty(), "the first view has no old rows");
    let remap = listing.set_entries(read(&d.0, &|| false));
    assert!(remap.is_empty());

    assert_eq!(listing.folder(), Some(d.0.as_path()));
    assert_eq!(names(&listing), ["sub", "a.txt", "noext"]);
    assert_eq!(listing.len(), 3);
    assert!(!listing.is_empty());
    assert_eq!(listing.entry(3), None);
    assert_eq!(listing.path_at(3), None);

    let sub = listing.entry(0).unwrap();
    assert_eq!(sub.kind, Kind::Folder);
    assert_eq!(sub.path, d.0.join("sub"));
    assert_eq!(sub.name, "sub");
    assert!(!sub.hidden);

    let file = listing.entry(1).unwrap();
    assert_eq!(file.kind, Kind::File);
    assert_eq!(file.path, d.0.join("a.txt"));
    assert_eq!(file.size, 5);
    assert!(file.modified.is_some(), "the file was just written");
    assert!(!file.hidden);

    assert_eq!(listing.row_of(&d.0.join("a.txt")), Some(1));
    assert_eq!(listing.row_of(&d.0.join("noext")), Some(2));
    assert_eq!(listing.row_of(&d.0.join("missing")), None);
    assert_eq!(
        listing.all().len(),
        3,
        "every entry is kept, not only the shown ones"
    );
    assert_eq!(listing.sort(), Sort::DEFAULT);
    assert_eq!(listing.filter(), "");
    assert!(!listing.show_hidden());
}

#[test]
fn the_systems_way_of_hiding_a_file_is_read() {
    let d = Dir::new("hidden-read");
    d.file(".dot", b"x");
    d.file("plain", b"x");
    #[cfg(windows)]
    {
        let plain = d.0.join("plain");
        make_hidden(&plain);
    }
    let entries = read(&d.0, &|| false);
    let named = |name: &str| {
        entries
            .iter()
            .find(|e| e.name == name)
            .unwrap_or_else(|| panic!("{name} was not read: {entries:?}"))
    };
    #[cfg(windows)]
    {
        assert!(named("plain").hidden, "the attribute hides it");
        assert!(
            !named(".dot").hidden,
            "Windows hides by attribute, not by a leading dot"
        );
    }
    #[cfg(not(windows))]
    {
        assert!(named(".dot").hidden, "a leading dot hides it");
        assert!(!named("plain").hidden);
    }
}

#[test]
fn links_are_listed_as_other_and_never_followed() {
    let d = Dir::new("links");
    d.dir("real");
    if !link_dir(Path::new("real"), &d.0.join("to-folder")) {
        eprintln!("skipped: this machine does not let a test make a symbolic link");
        return;
    }
    if !link_dir(Path::new("missing"), &d.0.join("broken"))
        || !link_dir(Path::new("loop"), &d.0.join("loop"))
    {
        eprintln!("skipped: a link to a missing path or to itself could not be made");
        return;
    }
    let entries = read(&d.0, &|| false);
    let kind = |name: &str| entries.iter().find(|e| e.name == name).map(|e| e.kind);
    assert_eq!(
        kind("to-folder"),
        Some(Kind::Other),
        "a link to a folder is not followed"
    );
    assert_eq!(
        kind("broken"),
        Some(Kind::Other),
        "a dead link is still listed"
    );
    assert_eq!(kind("loop"), Some(Kind::Other), "a loop is not entered");
    assert_eq!(kind("real"), Some(Kind::Folder));
    assert_eq!(entries.len(), 4, "nothing was skipped: {entries:?}");
}

#[cfg(windows)]
#[test]
fn a_hidden_junction_is_listed_and_hidden() {
    let d = Dir::new("junction");
    let target = d.dir("target");
    let link = d.0.join("junction");
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&link)
        .arg(&target)
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false);
    if !made {
        eprintln!("skipped: mklink /J is not available here");
        return;
    }
    hide_link(&link);
    let entries = read(&d.0, &|| false);
    let junction = entries
        .iter()
        .find(|e| e.name == "junction")
        .expect("the junction is listed");
    assert!(
        junction.hidden,
        "the link's own hidden attribute is what hides it"
    );
    assert_eq!(
        junction.kind,
        Kind::Other,
        "a junction is a reparse point, which the scan reports as a link, so it is not followed"
    );
}

#[test]
fn every_column_sorts_with_the_folders_first_and_names_naturally() {
    let entries = vec![
        entry("file10", Kind::File, 300, at(30)),
        entry("file2", Kind::File, 100, at(10)),
        entry("zdir", Kind::Folder, 0, at(20)),
        entry("adir", Kind::Folder, 0, at(40)),
        entry("file1", Kind::File, 200, at(20)),
        entry("dev", Kind::Other, 0, None),
    ];
    let mut listing = Listing::new();
    listing.set_entries(entries);

    // Name, ascending: folders first, then the names in their natural order.
    assert_eq!(
        names(&listing),
        ["adir", "zdir", "dev", "file1", "file2", "file10"]
    );
    // Descending: folders stay first, and each group turns round.
    listing.set_sort(Sort {
        column: Column::Name,
        descending: true,
    });
    assert_eq!(
        names(&listing),
        ["zdir", "adir", "file10", "file2", "file1", "dev"]
    );

    // Size, the folders first and then the files by size; equal sizes fall back to the name, so
    // the order is the same however the folder listed them.
    listing.set_sort(Sort {
        column: Column::Size,
        descending: false,
    });
    assert_eq!(
        names(&listing),
        ["adir", "zdir", "dev", "file2", "file1", "file10"]
    );
    listing.set_sort(Sort {
        column: Column::Size,
        descending: true,
    });
    assert_eq!(
        names(&listing),
        ["adir", "zdir", "file10", "file1", "file2", "dev"]
    );

    // Modified, with an unknown time first and the folders by their own times.
    listing.set_sort(Sort {
        column: Column::Modified,
        descending: false,
    });
    assert_eq!(
        names(&listing),
        ["zdir", "adir", "dev", "file2", "file1", "file10"]
    );

    // Created: unknown for every entry, so the name decides every tie.
    listing.set_sort(Sort {
        column: Column::Created,
        descending: false,
    });
    assert_eq!(
        names(&listing),
        ["adir", "zdir", "dev", "file1", "file2", "file10"]
    );

    // Kind: folders first, then file, then other.
    listing.set_sort(Sort {
        column: Column::Kind,
        descending: false,
    });
    assert_eq!(
        names(&listing),
        ["adir", "zdir", "file1", "file2", "file10", "dev"]
    );
}

#[test]
fn a_click_on_a_column_turns_it_round_and_folders_stay_first() {
    let mut listing = Listing::new();
    listing.set_entries(vec![
        entry("b", Kind::File, 1, None),
        entry("a", Kind::File, 1, None),
        entry("d", Kind::Folder, 1, None),
    ]);
    // A new list is sorted by name, ascending, so the first click turns it round.
    listing.toggle_sort(Column::Name);
    assert!(listing.sort().descending);
    assert_eq!(names(&listing), ["d", "b", "a"]);
    listing.toggle_sort(Column::Name);
    assert_eq!(
        listing.sort(),
        Sort::DEFAULT,
        "the second click is ascending"
    );
    assert_eq!(names(&listing), ["d", "a", "b"]);
    listing.toggle_sort(Column::Name);
    assert!(listing.sort().descending);
    // Another column starts ascending, whatever the old direction was.
    let remap = listing.toggle_sort(Column::Size);
    assert_eq!(
        listing.sort(),
        Sort {
            column: Column::Size,
            descending: false
        }
    );
    assert!(!remap.is_empty(), "three rows were shown before");
    assert!(!listing.is_empty());
}

#[test]
fn filtering_and_the_hidden_switch_narrow_the_list() {
    let mut secret = entry(".secret", Kind::File, 3, None);
    secret.hidden = true;
    let mut hidden_dir = entry(".hidden-dir", Kind::Folder, 0, None);
    hidden_dir.hidden = true;
    let mut listing = Listing::new();
    listing.set_entries(vec![
        entry("Report.TXT", Kind::File, 1, None),
        entry("notes.txt", Kind::File, 2, None),
        entry("picture.png", Kind::File, 4, None),
        secret,
        hidden_dir,
    ]);

    assert_eq!(
        names(&listing),
        ["notes.txt", "picture.png", "Report.TXT"],
        "hidden entries are left out"
    );
    // The filter ignores case and matches anywhere in the name.
    listing.set_filter("txt");
    assert_eq!(names(&listing), ["notes.txt", "Report.TXT"]);
    assert_eq!(listing.filter(), "txt");
    listing.set_filter("zzz");
    assert!(names(&listing).is_empty(), "nothing matches");
    assert!(listing.is_empty());
    assert_eq!(listing.len(), 0);

    // The switch shows the hidden ones, and the filter still applies to them.
    listing.set_filter("");
    let remap = listing.set_show_hidden(true);
    assert!(listing.show_hidden());
    assert_eq!(
        names(&listing),
        [
            ".hidden-dir",
            ".secret",
            "notes.txt",
            "picture.png",
            "Report.TXT"
        ]
    );
    // The old row of "notes.txt" was 0, and it is row 2 now.
    assert_eq!(remap.get(0), Some(2));
    assert!(!remap.unchanged());
    assert_eq!(remap.len(), 3);

    // A filter narrows along with the switch, and the remap says what was dropped.
    let remap = listing.set_filter("secret");
    assert_eq!(names(&listing), [".secret"]);
    assert_eq!(remap.get(0), None, "the hidden folder is filtered out");
    assert_eq!(remap.get(1), Some(0), "the hidden file is the only row");
    listing.set_show_hidden(false);
    assert!(
        names(&listing).is_empty(),
        "a hidden match is not shown while the switch is off"
    );
}

#[test]
fn applying_a_change_gives_the_same_list_as_a_full_read() {
    let d = Dir::new("apply");
    // Equal sizes, so the name tiebreak is what orders the files under the size column.
    d.file("a.txt", b"11");
    d.file("b.txt", b"11");
    d.file("c.txt", b"11");
    d.file("m.txt", b"11");
    d.dir("s");
    let before = read(&d.0, &|| false);

    // The disk changes in the five ways a list must follow.
    let created = d.file("d.txt", b"11");
    fs::remove_file(d.0.join("b.txt")).unwrap();
    fs::rename(d.0.join("a.txt"), d.0.join("z.txt")).unwrap();
    fs::write(d.0.join("m.txt"), b"more").unwrap();
    fs::remove_file(d.0.join("c.txt")).unwrap();
    fs::create_dir(d.0.join("c.txt")).unwrap();

    let changes = [
        Change::Created(Entry::at(&created).unwrap()),
        Change::Removed(d.0.join("b.txt")),
        Change::Renamed {
            from: d.0.join("a.txt"),
            to: Entry::at(d.0.join("z.txt")).unwrap(),
        },
        Change::Modified(Entry::at(d.0.join("m.txt")).unwrap()),
        Change::Modified(Entry::at(d.0.join("c.txt")).unwrap()),
    ];
    let after = read(&d.0, &|| false);

    // Applied one by one, the list is the one a fresh reading gives, under every column and
    // both directions.
    for column in [
        Column::Name,
        Column::Kind,
        Column::Size,
        Column::Modified,
        Column::Created,
    ] {
        for descending in [false, true] {
            let sort = Sort { column, descending };
            let mut incremental = Listing::new();
            incremental.set_folder(Some(d.0.clone()));
            incremental.set_entries(before.clone());
            incremental.set_sort(sort);
            for change in changes.clone() {
                incremental.apply(change);
            }
            let mut fresh = Listing::new();
            fresh.set_folder(Some(d.0.clone()));
            fresh.set_entries(after.clone());
            fresh.set_sort(sort);
            assert_eq!(
                incremental.visible().cloned().collect::<Vec<_>>(),
                fresh.visible().cloned().collect::<Vec<_>>(),
                "{column:?}, descending {descending}"
            );
        }
    }
    assert_eq!(
        names(&freshly_read(&d.0)),
        ["c.txt", "s", "d.txt", "m.txt", "z.txt"]
    );
}

/// A fresh reading of the folder, by name.
fn freshly_read(dir: &Path) -> Listing {
    let mut listing = Listing::new();
    listing.set_entries(read(dir, &|| false));
    listing
}

#[test]
fn a_rename_onto_a_listed_name_replaces_it() {
    let mut listing = Listing::new();
    listing.set_entries(vec![
        entry("a", Kind::File, 1, None),
        entry("b", Kind::File, 2, None),
    ]);
    let remap = listing.apply(Change::Renamed {
        from: PathBuf::from("/made/up/a"),
        to: entry("b", Kind::Folder, 0, None),
    });
    assert_eq!(names(&listing), ["b"], "the name is listed once");
    assert_eq!(listing.entry(0).unwrap().kind, Kind::Folder);
    assert_eq!(
        remap.get(0),
        Some(0),
        "the row of \"a\" follows to the new \"b\""
    );
    assert_eq!(remap.get(1), None, "the old \"b\" was replaced");
}

#[test]
fn a_change_outside_the_folder_is_ignored() {
    let folder = PathBuf::from("/made/up");
    let elsewhere = |name: &str| Entry {
        path: PathBuf::from("/elsewhere").join(name),
        name: name.to_string(),
        kind: Kind::File,
        size: 1,
        modified: None,
        created: None,
        hidden: false,
    };
    let mut listing = Listing::new();
    listing.set_folder(Some(folder.clone()));
    listing.set_entries(vec![entry("a", Kind::File, 1, None)]);

    // A creation outside changes nothing.
    let remap = listing.apply(Change::Created(elsewhere("b")));
    assert_eq!(listing.len(), 1);
    assert!(remap.unchanged());
    // A removal of a path outside changes nothing.
    listing.apply(Change::Removed(PathBuf::from("/elsewhere/a")));
    assert_eq!(listing.len(), 1);
    // The folder itself is not one of its entries.
    listing.apply(Change::Removed(folder.clone()));
    assert_eq!(listing.len(), 1);

    // A rename out of the folder is a removal.
    let remap = listing.apply(Change::Renamed {
        from: folder.join("a"),
        to: elsewhere("a"),
    });
    assert!(listing.is_empty());
    assert_eq!(remap.get(0), None);

    // A rename into the folder is a creation.
    listing.apply(Change::Renamed {
        from: PathBuf::from("/elsewhere/b"),
        to: entry("b", Kind::File, 1, None),
    });
    assert_eq!(names(&listing), ["b"]);
}

#[test]
fn a_cancelled_read_reads_nothing() {
    let d = Dir::new("cancel-none");
    d.file("a.txt", b"x");
    assert!(read(&d.0, &|| true).is_empty());
    assert!(read_checked(&d.0, &|| true).unwrap().is_empty());
}

#[test]
fn a_cancel_part_way_stops_the_read() {
    let d = Dir::new("cancel-part");
    for i in 0..5 {
        d.file(&format!("f{i}"), b"x");
    }
    let asked = Cell::new(0);
    let entries = read(&d.0, &|| {
        let n = asked.get();
        asked.set(n + 1);
        n >= 2
    });
    assert_eq!(entries.len(), 2, "{entries:?}");
}

#[test]
fn a_cancelled_folder_read_hands_nothing_over() {
    let d = Dir::new("cancel-worker");
    d.file("a.txt", b"x");
    // Cancelled before the thread could notice, the handle still gives nothing, even though the
    // work may have read the folder to its end.
    let mut job = FolderRead::start(d.0.clone(), || {}).unwrap();
    job.cancel();
    wait_until(|| !job.running());
    assert!(job.take().is_none());
}

#[test]
fn a_folder_read_on_a_worker_hands_its_entries_over_once() {
    let d = Dir::new("worker");
    d.file("a.txt", b"x");
    let mut job = FolderRead::start(d.0.clone(), || {}).unwrap();
    assert_eq!(job.dir(), d.0.as_path());
    wait_until(|| !job.running());
    let (dir, entries) = job.take().expect("the read ends with its entries");
    assert_eq!(dir, d.0);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "a.txt");
    assert!(job.take().is_none(), "a result is handed over once");

    // A folder that cannot be opened is an error through the checked take.
    let mut job = FolderRead::start(d.0.join("missing"), || {}).unwrap();
    wait_until(|| !job.running());
    let (_, result) = job.take_checked().expect("the read ends");
    assert!(result.is_err(), "a folder that cannot be opened says so");
}

#[test]
fn a_folder_that_cannot_be_opened_says_so_and_a_vanished_entry_is_skipped() {
    let d = Dir::new("unreadable");
    let kept = d.file("kept.txt", b"x");
    let other = d.file("other.txt", b"y");
    // One entry, whose details are asked for after it has gone: the skip path itself, without
    // depending on the order the folder would list its entries in. On Windows the folder scan's
    // own record still describes a deleted entry, so the entry is asked of the disk only here.
    #[cfg(not(windows))]
    {
        let gone = d.file("gone.txt", b"z");
        let mut items = fs::read_dir(&d.0).unwrap();
        let item = items
            .find(|item| {
                item.as_ref()
                    .is_ok_and(|item| item.file_name() == "gone.txt")
            })
            .expect("the folder lists gone.txt")
            .unwrap();
        fs::remove_file(&gone).unwrap();
        assert!(
            read_entry(&item).is_none(),
            "an entry that vanished is skipped"
        );
    }
    // One entry whose details cannot be had is skipped, and the others still arrive.
    let partial = read_with(&d.0, &|| false, &|item| {
        if item.file_name() == "other.txt" {
            None
        } else {
            read_entry(item)
        }
    })
    .unwrap();
    let names: Vec<String> = partial.iter().map(|e| e.name.clone()).collect();
    assert_eq!(
        names,
        ["kept.txt"],
        "the unreadable one is skipped, the other stays"
    );
    assert!(kept.is_file() && other.is_file());

    // A folder that cannot be opened is an error, and reads as nothing.
    let missing = d.0.join("missing");
    assert!(read_checked(&missing, &|| false).is_err());
    assert!(read(&missing, &|| false).is_empty());
    assert!(Entry::at(&missing).is_none());
}

#[test]
fn two_paths_that_differ_only_in_case_are_two_entries() {
    let upper = entry("A.txt", Kind::File, 1, None);
    let lower = entry("a.txt", Kind::File, 1, None);
    let mut listing = Listing::new();
    listing.set_entries(vec![upper.clone(), lower.clone()]);
    assert_eq!(listing.len(), 2, "two paths, two rows");
    // The names owe their order to the path's bytes once the case-folding key ties.
    assert_eq!(listing.row_of(&upper.path), Some(0));
    assert_eq!(listing.row_of(&lower.path), Some(1));
    listing.apply(Change::Removed(upper.path.clone()));
    assert_eq!(listing.len(), 1, "one path removed, one left");
    assert_eq!(listing.row_of(&lower.path), Some(0));
}

#[test]
fn two_names_that_differ_only_in_case_are_two_entries() {
    let d = Dir::new("case");
    d.file("A.txt", b"a");
    let second = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(d.0.join("a.txt"));
    if second.is_err() {
        eprintln!("skipped: this file system does not tell A.txt from a.txt");
        return;
    }
    let mut listing = Listing::new();
    listing.set_entries(read(&d.0, &|| false));
    assert_eq!(names(&listing), ["A.txt", "a.txt"], "one entry each");
    assert_eq!(listing.row_of(&d.0.join("A.txt")), Some(0));
    assert_eq!(listing.row_of(&d.0.join("a.txt")), Some(1));
    // A change for one of them moves one entry only.
    let remap = listing.apply(Change::Removed(d.0.join("A.txt")));
    assert_eq!(remap.get(0), None);
    assert_eq!(names(&listing), ["a.txt"]);
}

#[test]
fn a_remap_answers_nothing_for_a_row_that_never_was() {
    let mut listing = Listing::new();
    listing.set_entries(vec![
        entry("a", Kind::File, 1, None),
        entry("b", Kind::File, 2, None),
    ]);
    // A change's remap follows edits; a row past the list's old end has no answer.
    let remap = listing.apply(Change::Created(entry("c", Kind::File, 3, None)));
    assert_eq!(remap.len(), 2);
    assert_eq!(remap.get(2), None, "there was no third row");
    assert_eq!(remap.get(usize::MAX), None, "nor a row at the end of usize");
    assert_eq!(remap.mapping()(2), None);
    // A rebuilt view's remap is the same.
    let remap = listing.set_sort(Sort {
        column: Column::Size,
        descending: true,
    });
    assert_eq!(remap.len(), 3);
    assert_eq!(remap.get(3), None);
    assert_eq!(remap.get(usize::MAX), None);
}

#[test]
fn a_filter_keeps_the_sorted_order_and_sorts_nothing_again() {
    let mut entries = Vec::with_capacity(100_000);
    for i in 0..100_000 {
        entries.push(entry(
            &format!("file{i:06}"),
            Kind::File,
            (i % 97) as u64,
            at((i % 1000) as u64),
        ));
    }
    let mut listing = Listing::new();
    listing.set_entries(entries);
    listing.set_sort(Sort {
        column: Column::Size,
        descending: true,
    });
    let before: Vec<String> = names(&listing);

    // A narrowed filter keeps the rows it shows in the order they had.
    listing.set_filter("file00000");
    let narrowed: Vec<String> = names(&listing);
    let kept: Vec<String> = before
        .iter()
        .filter(|name| name.contains("file00000"))
        .cloned()
        .collect();
    assert_eq!(narrowed, kept, "a filter keeps the order");

    // A keystroke filters; it does not sort again. A hundred widenings and narrowings of a
    // hundred thousand rows stay far inside the bound (a re-sort each time would not).
    let started = Instant::now();
    for _ in 0..50 {
        listing.set_filter("");
        listing.set_filter("file");
    }
    let elapsed = started.elapsed();
    listing.set_filter("");
    assert_eq!(
        names(&listing),
        before,
        "clearing the filter restores the order"
    );
    eprintln!("100 filter changes on 100,000 entries took {elapsed:?}");
    assert!(
        elapsed < Duration::from_secs(4),
        "100 filter changes on 100,000 entries took {elapsed:?}"
    );
}

#[test]
fn a_re_sort_and_a_change_say_where_each_row_went() {
    let mut listing = Listing::new();
    listing.set_entries(vec![
        entry("a", Kind::File, 3, at(1)),
        entry("b", Kind::File, 2, at(2)),
        entry("c", Kind::File, 1, at(3)),
    ]);
    let remap = listing.set_sort(Sort {
        column: Column::Size,
        descending: false,
    });
    assert_eq!(
        (remap.get(0), remap.get(1), remap.get(2)),
        (Some(2), Some(1), Some(0))
    );
    assert_eq!(remap.mapping()(0), Some(2));
    assert_eq!(remap.get(3), None, "there was no fourth row");
    assert!(!remap.unchanged());

    // A rename follows the entry to its new row.
    let remap = listing.apply(Change::Renamed {
        from: PathBuf::from("/made/up/c"),
        to: entry("z", Kind::File, 1, at(3)),
    });
    // The old row 0 was "c": the entry is "z" now, and the row follows it there. "b" and
    // "a" keep their rows.
    assert_eq!(remap.get(0), Some(0));
    assert_eq!(remap.get(1), Some(1));
    assert_eq!(remap.get(2), Some(2));
    assert_eq!(
        listing
            .visible()
            .map(|e| e.name.as_str())
            .collect::<Vec<_>>(),
        ["z", "b", "a"]
    );
    // The path of the old entry is gone, the new one is found.
    assert_eq!(listing.row_of(Path::new("/made/up/c")), None);
    assert_eq!(listing.row_of(Path::new("/made/up/z")), Some(0));

    // A removal was in the old view and is in none now.
    let remap = listing.apply(Change::Removed(PathBuf::from("/made/up/b")));
    assert_eq!(remap.get(0), Some(0));
    assert_eq!(remap.get(1), None);
    assert_eq!(remap.get(2), Some(1));
}

#[test]
fn a_change_to_an_entry_not_listed_inserts_it_and_one_already_there_replaces_it() {
    let mut listing = Listing::new();
    listing.set_entries(vec![entry("a", Kind::File, 1, None)]);
    let remap = listing.apply(Change::Modified(entry("a", Kind::File, 9, None)));
    assert_eq!(listing.len(), 1);
    assert_eq!(listing.entry(0).unwrap().size, 9);
    assert!(remap.unchanged());
    listing.apply(Change::Created(entry("a", Kind::Folder, 0, None)));
    assert_eq!(listing.len(), 1, "the same path is not listed twice");
    assert_eq!(listing.entry(0).unwrap().kind, Kind::Folder);
    listing.apply(Change::Removed(PathBuf::from("/made/up/none")));
    assert_eq!(
        listing.len(),
        1,
        "removing what is not there changes nothing"
    );
}

#[test]
fn a_thousand_changes_on_a_hundred_thousand_entries_are_quick() {
    let mut entries = Vec::with_capacity(100_000);
    for i in 0..100_000 {
        entries.push(entry(
            &format!("file{i:06}"),
            Kind::File,
            (i % 97) as u64,
            at((i % 1000) as u64),
        ));
    }
    let mut listing = Listing::new();
    listing.set_entries(entries);
    let started = Instant::now();
    for k in 0..1_000 {
        listing.apply(Change::Created(entry(
            &format!("a{k:04}"),
            Kind::File,
            5,
            at(1),
        )));
    }
    let elapsed = started.elapsed();
    assert_eq!(listing.len(), 101_000);
    eprintln!("1,000 changes on 100,000 entries took {elapsed:?}");
    assert!(
        elapsed < Duration::from_secs(2),
        "1,000 changes on 100,000 entries took {elapsed:?}"
    );
}

#[test]
fn streaming_batches_arrive_before_completion_and_their_union_equals_the_full_listing() {
    use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
    use std::sync::{Arc, mpsc};

    let d = Dir::new("stream-before-complete");
    d.dir("sub");
    for i in 0..8 {
        d.file(&format!("f{i}.txt"), b"hello");
    }

    let (batch_sent_tx, batch_sent_rx) = mpsc::channel::<()>();
    let (resume_tx, resume_rx) = mpsc::channel::<()>();
    let wakes = Arc::new(AtomicUsize::new(0));
    let woken = wakes.clone();
    let dir_for_work = d.0.clone();

    let options = BatchOptions::new().with_max_entries(3).with_max_wait(None);
    let mut job = FolderRead::start_streaming_work(
        d.0.clone(),
        options,
        move || {
            woken.fetch_add(1, AtomicOrdering::Relaxed);
        },
        StreamHooks::new(),
        move |cancel, opts, on_batch, on_error| {
            let listing = fs::read_dir(&dir_for_work)?;
            let mut paused = false;
            let mut wrapped_batch = |batch: Vec<Entry>| {
                on_batch(batch);
                if !paused {
                    paused = true;
                    let _ = batch_sent_tx.send(());
                    let _ = resume_rx.recv_timeout(Duration::from_secs(5));
                }
            };
            let entries = folder_read::read_iter_streaming(
                listing.map(|item| item.and_then(|de| read_entry_checked(&de))),
                cancel,
                opts,
                &mut Instant::now,
                &mut wrapped_batch,
                on_error,
            );
            Ok(entries)
        },
    )
    .unwrap();

    // Wait for the first batch to be flushed while the worker is still blocked mid-read.
    batch_sent_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("first batch arrives before completion");
    assert!(
        job.running(),
        "the worker is still running when the first batch arrives"
    );

    let early = job.take_events();
    assert_eq!(early.len(), 1, "one batch arrived before completion");
    let mut streamed = Vec::new();
    match &early[0] {
        ReadEvent::Batch { id, entries } => {
            assert_eq!(*id, job.id());
            assert_eq!(entries.len(), 3, "first batch honours max_entries");
            streamed.extend(entries.iter().cloned());
        }
        other => panic!("expected early Batch, got {other:?}"),
    }
    assert!(
        job.take().is_none(),
        "full listing is not ready before completion"
    );

    // Let the worker finish reading the remaining entries.
    resume_tx.send(()).unwrap();
    wait_until(|| !job.running());

    let rest = job.take_events();
    assert!(
        matches!(rest.last(), Some(ReadEvent::Complete { id, total: 9 }) if *id == job.id()),
        "Complete must be the last event: {rest:?}"
    );
    let mut saw_complete = None;
    for event in rest {
        assert_eq!(event.id(), job.id());
        match event {
            ReadEvent::Batch { entries, .. } => {
                assert!(!entries.is_empty());
                assert!(entries.len() <= 3);
                streamed.extend(entries);
            }
            ReadEvent::Complete { total, .. } => {
                assert!(saw_complete.is_none(), "Complete is sent once");
                saw_complete = Some(total);
            }
            ReadEvent::Error { error, .. } => panic!("unexpected error: {error}"),
        }
    }
    assert_eq!(saw_complete, Some(9), "1 subfolder + 8 files");
    assert!(
        job.take_events().is_empty(),
        "no further events after Complete"
    );
    assert!(
        wakes.load(AtomicOrdering::Relaxed) >= 2,
        "woken for batches and completion"
    );

    // Full listing is immediately available after Complete and matches the union of batches.
    let (dir, full) = job
        .take_checked()
        .expect("full listing is available after Complete");
    assert_eq!(dir, d.0);
    let full = full.expect("read succeeded");
    assert_eq!(streamed, full, "union of batches equals the full listing");
    assert!(
        job.take().is_none(),
        "full listing is still handed over once"
    );
}

#[test]
fn streaming_batch_size_limits_and_time_slice_hold() {
    let d = Dir::new("stream-limits");
    for i in 0..10 {
        d.file(&format!("item{i:02}.txt"), b"data");
    }

    // Batch size of 3 over 10 files -> batches of 3, 3, 3, 1.
    let options = BatchOptions::default()
        .with_max_entries(3)
        .with_max_wait(None);
    assert_eq!(options.max_entries(), 3);
    assert_eq!(options.max_wait(), None);

    let mut job = FolderRead::start_streaming(d.0.clone(), options, || {}).unwrap();
    let mut sizes = Vec::new();
    let mut union = Vec::new();
    let mut completed = false;
    wait_until(|| {
        for event in job.take_events() {
            assert_eq!(event.id(), job.id());
            match event {
                ReadEvent::Batch { entries, .. } => {
                    assert!(!entries.is_empty());
                    assert!(entries.len() <= 3);
                    sizes.push(entries.len());
                    union.extend(entries);
                }
                ReadEvent::Complete { total, .. } => {
                    assert_eq!(total, 10);
                    completed = true;
                }
                ReadEvent::Error { error, .. } => panic!("unexpected error: {error}"),
            }
        }
        completed
    });
    assert_eq!(sizes, [3, 3, 3, 1]);
    let (_, full) = job.take().expect("full listing ready after Complete");
    assert_eq!(union, full);

    // A batch size of 0 is clamped to 1 so streaming always progresses without empty batches.
    let zero_opts = BatchOptions::new().with_max_entries(0).with_max_wait(None);
    assert_eq!(zero_opts.max_entries(), 1);
    let mut job = FolderRead::start_streaming(d.0.clone(), zero_opts, || {}).unwrap();
    let mut batch_count = 0;
    let mut completed = false;
    wait_until(|| {
        for event in job.take_events() {
            match event {
                ReadEvent::Batch { entries, .. } => {
                    assert_eq!(entries.len(), 1);
                    batch_count += 1;
                }
                ReadEvent::Complete { total, .. } => {
                    assert_eq!(total, 10);
                    completed = true;
                }
                ReadEvent::Error { error, .. } => panic!("unexpected error: {error}"),
            }
        }
        completed
    });
    assert_eq!(batch_count, 10);

    // Time-slice flushing tested deterministically on a manual clock (no sleeps).
    let base = Instant::now();
    let ticks = [
        base,
        base + Duration::from_millis(5),
        base + Duration::from_millis(20),
        base + Duration::from_millis(25),
        base + Duration::from_millis(26),
    ];
    let mut tick_i = 0usize;
    let mut now = || {
        let t = ticks[tick_i.min(ticks.len() - 1)];
        tick_i += 1;
        t
    };
    let items = (0..5).map(|i| Ok(entry(&format!("t{i}"), Kind::File, i as u64, None)));
    let mut batches = Vec::new();
    let all = folder_read::read_iter_streaming(
        items,
        &|| false,
        BatchOptions::new()
            .with_max_entries(100)
            .with_max_wait(Some(Duration::from_millis(16))),
        &mut now,
        &mut |b| batches.push(b.len()),
        &mut |e| panic!("unexpected error: {e}"),
    );
    assert_eq!(all.len(), 5);
    // Entry 0 starts at 0ms, entry 1 at 5ms, entry 2 at 20ms (>=16ms -> flush 3);
    // entries 3 and 4 arrive at 25ms and 26ms (<16ms -> flushed together at end as 2).
    assert_eq!(batches, [3, 2]);
}

#[test]
fn a_cancelled_or_superseded_streaming_read_sends_nothing_more() {
    use std::sync::mpsc;

    let d = Dir::new("stream-cancel");
    for i in 0..8 {
        d.file(&format!("f{i}.txt"), b"x");
    }

    // 1. Mid-read cancel: first batch arrives, then caller cancels; no further batches or Complete.
    let (batch_sent_tx, batch_sent_rx) = mpsc::channel::<()>();
    let (resume_tx, resume_rx) = mpsc::channel::<()>();
    let dir_for_work = d.0.clone();
    let mut job = FolderRead::start_streaming_work(
        d.0.clone(),
        BatchOptions::new().with_max_entries(2).with_max_wait(None),
        || {},
        StreamHooks::new(),
        move |cancel, opts, on_batch, on_error| {
            let listing = fs::read_dir(&dir_for_work)?;
            let mut paused = false;
            let mut wrapped_batch = |batch: Vec<Entry>| {
                on_batch(batch);
                if !paused {
                    paused = true;
                    let _ = batch_sent_tx.send(());
                    let _ = resume_rx.recv_timeout(Duration::from_secs(5));
                }
            };
            let entries = folder_read::read_iter_streaming(
                listing.map(|item| item.and_then(|de| read_entry_checked(&de))),
                cancel,
                opts,
                &mut Instant::now,
                &mut wrapped_batch,
                on_error,
            );
            Ok(entries)
        },
    )
    .unwrap();

    batch_sent_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("first batch arrives");
    let first = job.take_events();
    assert_eq!(first.len(), 1);
    job.cancel();
    resume_tx.send(()).unwrap();
    wait_until(|| !job.running());
    assert!(
        job.take_events().is_empty(),
        "a cancelled read delivers no further batches or Complete"
    );
    assert!(
        job.take().is_none(),
        "a cancelled read delivers no full listing"
    );
    assert!(job.take_checked().is_none());

    // 2. Superseded read: each FolderRead gets a distinct ReadId so callers can drop stale events.
    let mut old_read = FolderRead::start_streaming(
        d.0.clone(),
        BatchOptions::new().with_max_entries(2).with_max_wait(None),
        || {},
    )
    .unwrap();
    let mut new_read = FolderRead::start_streaming(
        d.0.clone(),
        BatchOptions::new().with_max_entries(2).with_max_wait(None),
        || {},
    )
    .unwrap();
    assert_ne!(old_read.id(), new_read.id());
    assert!(new_read.id().get() > old_read.id().get());

    let current_id = new_read.id();
    old_read.cancel();
    wait_until(|| !old_read.running() && !new_read.running());

    // Any stale event from old_read is empty after cancel; even if events were drained beforehand,
    // comparing `event.id() == current_id` filters out superseded reads.
    assert!(old_read.take_events().is_empty());
    let accepted: Vec<ReadEvent> = new_read
        .take_events()
        .into_iter()
        .filter(|e| e.id() == current_id)
        .collect();
    assert!(
        accepted
            .iter()
            .any(|e| matches!(e, ReadEvent::Complete { total: 8, .. })),
        "the current read completes with all 8 entries"
    );
}

#[test]
fn streaming_reports_mid_read_and_open_errors() {
    let d = Dir::new("stream-errors");
    d.file("good1.txt", b"a");
    d.file("good2.txt", b"b");
    d.file("good3.txt", b"c");

    // 1. Mid-read I/O error: reported as ReadEvent::Error while remaining entries still stream.
    let dir_for_work = d.0.clone();
    let mut job = FolderRead::start_streaming_work(
        d.0.clone(),
        BatchOptions::new().with_max_entries(2).with_max_wait(None),
        || {},
        StreamHooks::new(),
        move |cancel, opts, on_batch, on_error| {
            let listing = fs::read_dir(&dir_for_work)?;
            let mut injected = false;
            let iter = listing.flat_map(move |item| {
                let mut out = Vec::new();
                if !injected {
                    injected = true;
                    out.push(Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "injected mid-read error",
                    )));
                }
                out.push(item.and_then(|de| read_entry_checked(&de)));
                out
            });
            let entries = folder_read::read_iter_streaming(
                iter,
                cancel,
                opts,
                &mut Instant::now,
                on_batch,
                on_error,
            );
            Ok(entries)
        },
    )
    .unwrap();
    wait_until(|| !job.running());

    let events = job.take_events();
    let mut error_kinds = Vec::new();
    let mut streamed = Vec::new();
    let mut complete_total = None;
    for event in events {
        assert_eq!(event.id(), job.id());
        match event {
            ReadEvent::Batch { entries, .. } => streamed.extend(entries),
            ReadEvent::Error { error, .. } => error_kinds.push(error.kind()),
            ReadEvent::Complete { total, .. } => complete_total = Some(total),
        }
    }
    assert_eq!(error_kinds, [io::ErrorKind::PermissionDenied]);
    assert_eq!(complete_total, Some(3));
    assert_eq!(streamed.len(), 3);
    let (_, full) = job.take_checked().expect("result available after Complete");
    assert_eq!(full.unwrap(), streamed);

    // 2. Folder-open error: reported as ReadEvent::Error followed by Complete, and take_checked
    //    returns the folder's Err.
    let missing = d.0.join("missing");
    let mut job =
        FolderRead::start_streaming(missing.clone(), BatchOptions::default(), || {}).unwrap();
    wait_until(|| !job.running());
    let events = job.take_events();
    assert_eq!(events.len(), 2, "Error then Complete: {events:?}");
    assert!(matches!(
        &events[0],
        ReadEvent::Error { id, error }
            if *id == job.id() && error.kind() == io::ErrorKind::NotFound
    ));
    assert!(matches!(
        &events[1],
        ReadEvent::Complete { id, total: 0 } if *id == job.id()
    ));
    let (dir, result) = job
        .take_checked()
        .expect("take_checked returns the open error");
    assert_eq!(dir, missing);
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotFound);
}

#[test]
fn streaming_an_empty_folder_and_non_streaming_reads_behave_cleanly() {
    let d = Dir::new("stream-empty");

    // Empty folder: no empty Batch, just Complete { total: 0 }, then empty full listing.
    let mut job = FolderRead::start_streaming(d.0.clone(), BatchOptions::default(), || {}).unwrap();
    wait_until(|| !job.running());
    let events = job.take_events();
    assert_eq!(events.len(), 1);
    assert!(matches!(
        &events[0],
        ReadEvent::Complete { id, total: 0 } if *id == job.id()
    ));
    let (_, entries) = job.take().expect("empty listing available");
    assert!(entries.is_empty());

    // Existing non-streaming FolderRead::start is unchanged: take_events returns empty and does
    // not interfere with take / take_checked.
    d.file("one.txt", b"1");
    let mut plain = FolderRead::start(d.0.clone(), || {}).unwrap();
    assert!(plain.id().get() > 0);
    wait_until(|| !plain.running());
    assert!(plain.take_events().is_empty());
    let (dir, entries) = plain.take().expect("plain FolderRead still delivers once");
    assert_eq!(dir, d.0);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "one.txt");
    assert!(plain.take().is_none());
}

#[test]
fn streaming_complete_is_not_lost_when_worker_finishes_mid_take_events() {
    use std::sync::mpsc;

    let d = Dir::new("stream-complete-race");
    d.file("a.txt", b"a");
    d.file("b.txt", b"b");
    d.file("c.txt", b"c");

    let (ready_tx, ready_rx) = mpsc::channel::<()>();
    let (go_tx, go_rx) = mpsc::channel::<()>();
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let (woke_tx, woke_rx) = mpsc::channel::<()>();
    let wake_flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let worker_done_flag = wake_flag.clone();
    let dir_for_work = d.0.clone();

    let mut job = FolderRead::start_streaming_work(
        d.0.clone(),
        BatchOptions::new().with_max_entries(2).with_max_wait(None),
        move || {
            if wake_flag.load(std::sync::atomic::Ordering::Acquire) {
                let _ = woke_tx.send(());
            }
        },
        StreamHooks::new(),
        move |cancel, opts, on_batch, on_error| {
            let _ = ready_tx.send(());
            let _ = go_rx.recv_timeout(Duration::from_secs(5));
            let listing = fs::read_dir(&dir_for_work)?;
            let entries = folder_read::read_iter_streaming(
                listing.map(|item| item.and_then(|de| read_entry_checked(&de))),
                cancel,
                opts,
                &mut Instant::now,
                on_batch,
                on_error,
            );
            worker_done_flag.store(true, std::sync::atomic::Ordering::Release);
            let _ = done_tx.send(());
            Ok(entries)
        },
    )
    .unwrap();

    ready_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("worker reached gate");

    // Finish the worker right between `take_events`'s initial queue drain and `Job::finished()`.
    // Waiting on `woke_rx` after `worker_done_flag` is set guarantees `Ending::drop` has already
    // stored the final result before `Job::finished()` runs.
    folder_read::test_hooks::set_after_initial_drain(move || {
        go_tx.send(()).unwrap();
        done_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("worker finished reading");
        woke_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("Ending::drop stored result and called wake");
    });

    let events = job.take_events();

    assert!(
        matches!(events.last(), Some(ReadEvent::Complete { id, total: 3 }) if *id == job.id()),
        "Complete must arrive as the last event: {events:?}"
    );
    let streamed: Vec<Entry> = events
        .into_iter()
        .filter_map(|e| match e {
            ReadEvent::Batch { entries, .. } => Some(entries),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(streamed.len(), 3);
    let (_, full) = job
        .take_checked()
        .expect("full listing is immediately available after Complete");
    assert_eq!(full.unwrap(), streamed);
}

#[test]
fn streaming_backpressure_bounds_pending_batches_and_coalesces_wakes() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};

    let d = Dir::new("stream-backpressure");
    for i in 0..20 {
        d.file(&format!("f{i:02}.txt"), b"x");
    }

    // 20 files, 2 per batch (10 batches), queue bound = 2 pending batches.
    let wakes = Arc::new(AtomicUsize::new(0));
    let woken = wakes.clone();
    let options = BatchOptions::new()
        .with_max_entries(2)
        .with_max_wait(None)
        .with_max_pending_batches(2);
    assert_eq!(options.max_pending_batches(), 2);
    assert_eq!(
        BatchOptions::new()
            .with_max_pending_batches(0)
            .max_pending_batches(),
        1
    );

    let mut job = FolderRead::start_streaming(d.0.clone(), options, move || {
        woken.fetch_add(1, AtomicOrdering::Relaxed);
    })
    .unwrap();

    // Wait until the worker fills the 2-batch bound and blocks on backpressure.
    wait_until(|| job.pending_batches() == 2);
    assert!(
        job.running(),
        "worker pauses on backpressure instead of queueing all 10 batches"
    );
    assert!(
        job.pending_batches() <= 2,
        "pending batches stay within the configured bound"
    );
    assert_eq!(
        wakes.load(AtomicOrdering::Relaxed),
        1,
        "two queued batches coalesce into one wake for a slow consumer"
    );

    // Drain progressively until Complete; check actual queue occupancy independently of
    // `take_events()`'s returned count (which drains twice when completion is observed).
    let mut streamed = Vec::new();
    let mut completed = false;
    wait_until(|| {
        assert!(job.pending_batches() <= 2);
        let events = job.take_events();
        let has_complete = events
            .iter()
            .any(|e| matches!(e, ReadEvent::Complete { .. }));
        if !has_complete {
            let batch_count = events
                .iter()
                .filter(|e| matches!(e, ReadEvent::Batch { .. }))
                .count();
            assert!(
                batch_count <= 2,
                "a non-completing drain takes at most 2 queued batches"
            );
        }
        for event in events {
            match event {
                ReadEvent::Batch { entries, .. } => streamed.extend(entries),
                ReadEvent::Complete { total, .. } => {
                    assert_eq!(total, 20);
                    completed = true;
                }
                ReadEvent::Error { error, .. } => panic!("unexpected error: {error}"),
            }
        }
        completed
    });
    assert!(
        job.peak_pending_batches() <= 2,
        "peak queue occupancy stayed within the 2-batch bound (saw {})",
        job.peak_pending_batches()
    );
    assert_eq!(job.peak_pending_batches(), 2);
    let (_, full) = job.take().expect("full listing ready after Complete");
    assert_eq!(streamed, full);

    // Slow consumer with max_entries(1) and enough queue room to finish without draining:
    // wakes coalesce to at most 2 (one on empty -> non-empty, one on Job completion), never 20.
    let slow_wakes = Arc::new(AtomicUsize::new(0));
    let slow_woken = slow_wakes.clone();
    let slow_opts = BatchOptions::new()
        .with_max_entries(1)
        .with_max_wait(None)
        .with_max_pending_batches(32);
    let mut slow_job = FolderRead::start_streaming(d.0.clone(), slow_opts, move || {
        slow_woken.fetch_add(1, AtomicOrdering::Relaxed);
    })
    .unwrap();
    wait_until(|| !slow_job.running());
    let total_wakes = slow_wakes.load(AtomicOrdering::Relaxed);
    assert!(
        total_wakes <= 2,
        "20 single-entry batches without draining woke {total_wakes} times, expected <= 2"
    );
    let events = slow_job.take_events();
    assert!(matches!(
        events.last(),
        Some(ReadEvent::Complete { total: 20, .. })
    ));
}

#[test]
fn cancelling_or_dropping_a_streaming_read_unblocks_backpressure() {
    use std::sync::mpsc;

    let d = Dir::new("stream-cancel-backpressure");
    for i in 0..12 {
        d.file(&format!("f{i:02}.txt"), b"x");
    }

    // 1. Explicit cancel while blocked on backpressure.
    let options = BatchOptions::new()
        .with_max_entries(2)
        .with_max_wait(None)
        .with_max_pending_batches(2);
    let mut job = FolderRead::start_streaming(d.0.clone(), options, || {}).unwrap();
    wait_until(|| job.pending_batches() == 2);
    assert!(job.running());
    job.cancel();
    wait_until(|| !job.running());
    assert!(job.take_events().is_empty());
    assert!(job.take().is_none());

    // 2. Dropping the handle while blocked on backpressure also unblocks and exits the worker.
    let (exited_tx, exited_rx) = mpsc::channel::<()>();
    let dir_for_work = d.0.clone();
    let job = FolderRead::start_streaming_work(
        d.0.clone(),
        options,
        || {},
        StreamHooks::new(),
        move |cancel, opts, on_batch, on_error| {
            let listing = fs::read_dir(&dir_for_work)?;
            let entries = folder_read::read_iter_streaming(
                listing.map(|item| item.and_then(|de| read_entry_checked(&de))),
                cancel,
                opts,
                &mut Instant::now,
                on_batch,
                on_error,
            );
            let _ = exited_tx.send(());
            Ok(entries)
        },
    )
    .unwrap();
    wait_until(|| job.pending_batches() == 2);
    drop(job);
    exited_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("worker thread unblocks and exits promptly when FolderRead is dropped");
}

#[test]
fn folder_read_keeps_send_sync_and_unwind_safety_traits() {
    fn assert_traits<T: Send + Sync + std::panic::UnwindSafe + std::panic::RefUnwindSafe>() {}
    fn assert_send<T: Send>() {}
    assert_traits::<FolderRead>();
    assert_traits::<ReadId>();
    assert_traits::<BatchOptions>();
    assert_send::<StreamHooks>();
    assert!(format!("{:?}", StreamHooks::default()).contains("false"));
    assert!(format!("{:?}", StreamHooks::new().on_worker_start(|| ())).contains("true"));
}

#[test]
fn worker_hook_guard_runs_and_drops_on_worker_thread_across_all_exit_paths() {
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
    use std::sync::{Arc, Mutex, mpsc};
    use std::thread::ThreadId;

    /// A deliberately `!Send` guard created on the worker thread that records creation/drop
    /// thread IDs and sequence tags.
    struct LocalGuard {
        _not_send: Rc<()>,
        log: Arc<Mutex<Vec<(&'static str, ThreadId)>>>,
        dropped_flag: Arc<AtomicBool>,
        dropped_tx: mpsc::Sender<ThreadId>,
    }

    impl Drop for LocalGuard {
        fn drop(&mut self) {
            let tid = std::thread::current().id();
            self.log
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(("drop", tid));
            self.dropped_flag.store(true, AtomicOrdering::Release);
            let _ = self.dropped_tx.send(tid);
        }
    }

    let make_hook = || {
        let log = Arc::new(Mutex::new(Vec::<(&'static str, ThreadId)>::new()));
        let dropped_flag = Arc::new(AtomicBool::new(false));
        let (dropped_tx, dropped_rx) = mpsc::channel::<ThreadId>();
        let hook_log = log.clone();
        let hook_flag = dropped_flag.clone();
        let hooks = StreamHooks::new().on_worker_start(move || {
            let tid = std::thread::current().id();
            hook_log
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(("enter", tid));
            LocalGuard {
                _not_send: Rc::new(()),
                log: hook_log,
                dropped_flag: hook_flag,
                dropped_tx,
            }
        });
        (hooks, log, dropped_flag, dropped_rx)
    };

    let caller_tid = std::thread::current().id();
    let d = Dir::new("stream-hooks-exit-paths");
    for i in 0..10 {
        d.file(&format!("f{i:02}.txt"), b"x");
    }

    // 1. Success path: guard created on worker before any batch, stays alive through the last
    //    batch, and drops on the worker thread before Complete is observed.
    {
        let (hooks, log, dropped_flag, dropped_rx) = make_hook();
        let dir_for_work = d.0.clone();
        let work_log = log.clone();
        let mut job = FolderRead::start_streaming_work(
            d.0.clone(),
            BatchOptions::new().with_max_entries(3).with_max_wait(None),
            || {},
            hooks,
            move |cancel, opts, on_batch, on_error| {
                let mut wrapped_batch = |batch: Vec<Entry>| {
                    work_log
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(("batch", std::thread::current().id()));
                    on_batch(batch);
                };
                folder_read::read_dir_streaming_with(
                    &dir_for_work,
                    cancel,
                    opts,
                    |p| fs::read_dir(p),
                    read_entry_checked,
                    &mut wrapped_batch,
                    on_error,
                )
            },
        )
        .unwrap();

        let mut completed = false;
        let mut count = 0usize;
        wait_until(|| {
            for event in job.take_events() {
                match event {
                    ReadEvent::Batch { entries, .. } => count += entries.len(),
                    ReadEvent::Complete { total, .. } => {
                        assert_eq!(total, 10);
                        assert!(
                            dropped_flag.load(AtomicOrdering::Acquire),
                            "guard must already be dropped when Complete arrives"
                        );
                        completed = true;
                    }
                    ReadEvent::Error { error, .. } => panic!("unexpected error: {error}"),
                }
            }
            completed
        });
        assert_eq!(count, 10);
        let drop_tid = dropped_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("guard dropped");
        assert_ne!(drop_tid, caller_tid, "guard runs on worker thread");
        let events = log.lock().unwrap().clone();
        assert_eq!(events.first().unwrap().0, "enter");
        assert_eq!(events.last().unwrap().0, "drop");
        assert!(
            events.iter().all(|(_, tid)| *tid == drop_tid),
            "enter, all batches, and drop ran on the same worker thread: {events:?}"
        );
        assert!(events.len() >= 3, "enter, >=1 batch, then drop: {events:?}");
        assert!(job.take().is_some());
    }

    // 2. Folder-open error path: guard created on worker, still alive when Error wakes, then
    //    dropped on worker before completion wakes and before Complete is emitted.
    {
        let (hooks, log, dropped_flag, dropped_rx) = make_hook();
        let wake_states = Arc::new(Mutex::new(Vec::<bool>::new()));
        let wake_states_worker = wake_states.clone();
        let wake_flag = dropped_flag.clone();
        let missing = d.0.join("does-not-exist");
        let mut job = FolderRead::start_streaming_with(
            missing.clone(),
            BatchOptions::default(),
            move || {
                wake_states_worker
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(wake_flag.load(AtomicOrdering::Acquire));
            },
            hooks,
        )
        .unwrap();
        wait_until(|| !job.running());
        let events = job.take_events();
        assert!(matches!(&events[0], ReadEvent::Error { .. }));
        assert!(matches!(&events[1], ReadEvent::Complete { total: 0, .. }));
        assert!(dropped_flag.load(AtomicOrdering::Acquire));
        assert_eq!(
            *wake_states.lock().unwrap(),
            vec![false, true],
            "guard is alive on the Error wake and dropped before the completion wake"
        );
        let drop_tid = dropped_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("guard dropped on open error");
        assert_ne!(drop_tid, caller_tid);
        let entries = log.lock().unwrap().clone();
        assert_eq!(entries, vec![("enter", drop_tid), ("drop", drop_tid)]);
        assert!(job.take_checked().unwrap().1.is_err());
    }

    // 3. Cancel while blocked on backpressure: guard stays alive while blocked, then drops on
    //    the worker thread once cancel unblocks the worker.
    {
        let (hooks, log, dropped_flag, dropped_rx) = make_hook();
        let options = BatchOptions::new()
            .with_max_entries(2)
            .with_max_wait(None)
            .with_max_pending_batches(2);
        let mut job = FolderRead::start_streaming_with(d.0.clone(), options, || {}, hooks).unwrap();
        wait_until(|| job.pending_batches() == 2);
        assert!(
            !dropped_flag.load(AtomicOrdering::Acquire),
            "guard stays alive while worker is blocked on backpressure"
        );
        job.cancel();
        wait_until(|| !job.running());
        let drop_tid = dropped_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("guard dropped after cancel");
        assert_ne!(drop_tid, caller_tid);
        let entries = log.lock().unwrap().clone();
        assert_eq!(entries, vec![("enter", drop_tid), ("drop", drop_tid)]);
        assert!(job.take_events().is_empty());
        assert!(job.take().is_none());
    }

    // 4. Drop of FolderRead while blocked on backpressure: guard stays alive while blocked, then
    //    drops on the worker thread once FolderRead is dropped.
    {
        let (hooks, log, dropped_flag, dropped_rx) = make_hook();
        let options = BatchOptions::new()
            .with_max_entries(2)
            .with_max_wait(None)
            .with_max_pending_batches(2);
        let job = FolderRead::start_streaming_with(d.0.clone(), options, || {}, hooks).unwrap();
        wait_until(|| job.pending_batches() == 2);
        assert!(
            !dropped_flag.load(AtomicOrdering::Acquire),
            "guard stays alive while worker is blocked on backpressure"
        );
        drop(job);
        let drop_tid = dropped_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("guard dropped after FolderRead::drop");
        assert_ne!(drop_tid, caller_tid);
        let entries = log.lock().unwrap().clone();
        assert_eq!(entries, vec![("enter", drop_tid), ("drop", drop_tid)]);
    }

    // 5a. Panic unwind after guard creation: guard still drops on the worker thread, nothing is
    //     poisoned, and take_events finishes cleanly without Complete.
    {
        let (hooks, log, _dropped_flag, dropped_rx) = make_hook();
        let mut job = FolderRead::start_streaming_work(
            d.0.clone(),
            BatchOptions::default(),
            || {},
            hooks,
            move |_cancel, _opts, _on_batch, _on_error| -> io::Result<Vec<Entry>> {
                panic!("simulated worker panic after guard creation");
            },
        )
        .unwrap();
        wait_until(|| !job.running());
        let drop_tid = dropped_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("guard dropped on panic unwind");
        assert_ne!(drop_tid, caller_tid);
        let entries = log.lock().unwrap().clone();
        assert_eq!(entries, vec![("enter", drop_tid), ("drop", drop_tid)]);
        assert!(
            job.take_events().is_empty(),
            "panicked worker emits no Complete"
        );
        assert!(job.take().is_none());
        assert!(job.take_checked().is_none());
    }

    // 5b. Panic in the hook's own closure: no lock is poisoned, worker stops cleanly without
    //     emitting Complete, and a subsequent streaming read works normally.
    {
        let hooks = StreamHooks::new().on_worker_start(|| -> () {
            panic!("simulated panic inside on_worker_start hook");
        });
        let mut job =
            FolderRead::start_streaming_with(d.0.clone(), BatchOptions::default(), || {}, hooks)
                .unwrap();
        wait_until(|| !job.running());
        assert!(job.take_events().is_empty());
        assert!(job.take().is_none());
        assert!(job.take_checked().is_none());

        // Subsequent streaming read succeeds normally.
        let mut next =
            FolderRead::start_streaming(d.0.clone(), BatchOptions::default(), || {}).unwrap();
        let mut completed = false;
        wait_until(|| {
            for e in next.take_events() {
                if matches!(e, ReadEvent::Complete { total: 10, .. }) {
                    completed = true;
                }
            }
            completed
        });
        assert_eq!(next.take().unwrap().1.len(), 10);
    }
}

#[test]
fn streaming_checks_cancellation_before_open_and_before_each_iterator_advance() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as AtomicOrdering};
    use std::sync::mpsc;

    // 1. Cancelled before opening the directory: `open` is never called.
    {
        let open_calls = Cell::new(0usize);
        let next_calls = Cell::new(0usize);
        let read_calls = Cell::new(0usize);
        let mut batches = Vec::new();
        let mut errors = Vec::new();
        let res = folder_read::read_dir_streaming_with(
            Path::new("/unused"),
            &|| true,
            BatchOptions::new().with_max_entries(2).with_max_wait(None),
            |_| {
                open_calls.set(open_calls.get() + 1);
                Ok(std::iter::from_fn(|| {
                    next_calls.set(next_calls.get() + 1);
                    Some(Ok(0usize))
                }))
            },
            |i| {
                read_calls.set(read_calls.get() + 1);
                Ok(entry(&format!("f{i}"), Kind::File, 1, None))
            },
            &mut |b| batches.push(b),
            &mut |e| errors.push(e),
        );
        assert!(res.unwrap().is_empty());
        assert_eq!(
            open_calls.get(),
            0,
            "directory is never opened when cancelled"
        );
        assert_eq!(next_calls.get(), 0);
        assert_eq!(read_calls.get(), 0);
        assert!(batches.is_empty());
        assert!(errors.is_empty());
    }

    // 2. Cancelled right after item 2 (when the first batch flushes): iterator `next()` is
    //    never called a 3rd time.
    {
        let cancelled = Cell::new(false);
        let open_calls = Cell::new(0usize);
        let next_calls = Cell::new(0usize);
        let next_ref = &next_calls;
        let read_calls = Cell::new(0usize);
        let mut emitted = 0usize;
        let res = folder_read::read_dir_streaming_with(
            Path::new("/unused"),
            &|| cancelled.get(),
            BatchOptions::new().with_max_entries(2).with_max_wait(None),
            |_| {
                open_calls.set(open_calls.get() + 1);
                let mut i = 0usize;
                Ok(std::iter::from_fn(move || {
                    next_ref.set(next_ref.get() + 1);
                    if i >= 10 {
                        return None;
                    }
                    let cur = i;
                    i += 1;
                    Some(Ok(cur))
                }))
            },
            |i| {
                read_calls.set(read_calls.get() + 1);
                Ok(entry(&format!("f{i}"), Kind::File, 1, None))
            },
            &mut |b| {
                emitted += b.len();
                cancelled.set(true);
            },
            &mut |e| panic!("unexpected error: {e}"),
        );
        assert_eq!(res.unwrap().len(), 2);
        assert_eq!(emitted, 2);
        assert_eq!(open_calls.get(), 1);
        assert_eq!(
            next_calls.get(),
            2,
            "iterator is never advanced again after cancellation"
        );
        assert_eq!(read_calls.get(), 2);
    }

    // 3. Cancelled while `next()` is running (between `next()` returning and `read_entry`):
    //    `read_entry` is not called for that item and `next()` is not called again.
    {
        let cancelled = Cell::new(false);
        let next_calls = Cell::new(0usize);
        let read_calls = Cell::new(0usize);
        let res = folder_read::read_dir_streaming_with(
            Path::new("/unused"),
            &|| cancelled.get(),
            BatchOptions::new().with_max_entries(4).with_max_wait(None),
            |_| {
                Ok(std::iter::from_fn(|| {
                    let n = next_calls.get();
                    next_calls.set(n + 1);
                    if n == 1 {
                        // Simulate cancellation arriving while the 2nd `next()` OS call was blocked.
                        cancelled.set(true);
                    }
                    Some(Ok(n))
                }))
            },
            |i| {
                read_calls.set(read_calls.get() + 1);
                Ok(entry(&format!("f{i}"), Kind::File, 1, None))
            },
            &mut |_| {},
            &mut |e| panic!("unexpected error: {e}"),
        );
        assert_eq!(res.unwrap().len(), 1);
        assert_eq!(next_calls.get(), 2);
        assert_eq!(
            read_calls.get(),
            1,
            "metadata read is skipped when cancelled during iterator advance"
        );
    }

    // 4. End-to-end with FolderRead::start_streaming_with: cancel while the worker is still in
    //    on_worker_start, targeting a missing folder; fs::read_dir is skipped (no open error),
    //    and the guard still drops on the worker thread.
    {
        let d = Dir::new("stream-cancel-before-open");
        let missing = d.0.join("missing");
        let (entered_tx, entered_rx) = mpsc::channel::<()>();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let dropped = Arc::new(AtomicBool::new(false));
        let dropped_worker = dropped.clone();
        let wakes = Arc::new(AtomicUsize::new(0));
        let woken = wakes.clone();

        struct DropFlag(Arc<AtomicBool>);
        impl Drop for DropFlag {
            fn drop(&mut self) {
                self.0.store(true, AtomicOrdering::Release);
            }
        }

        let hooks = StreamHooks::new().on_worker_start(move || {
            let _ = entered_tx.send(());
            let _ = release_rx.recv_timeout(Duration::from_secs(5));
            DropFlag(dropped_worker)
        });
        let mut job = FolderRead::start_streaming_with(
            missing,
            BatchOptions::default(),
            move || {
                woken.fetch_add(1, AtomicOrdering::Relaxed);
            },
            hooks,
        )
        .unwrap();

        entered_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("hook entered");
        job.cancel();
        release_tx.send(()).unwrap();
        wait_until(|| !job.running());
        assert!(dropped.load(AtomicOrdering::Acquire));
        assert!(job.take_events().is_empty());
        assert!(job.take_checked().is_none());
    }
}
