use super::*;
use crate::dirlist::{BatchOptions, Listing, StreamHooks, read_checked};
use std::fs;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::{ThreadId, current};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(15);

struct Fixture(PathBuf);

impl Fixture {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("compact-{label}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) struct Probe(Sender<ThreadId>);

impl Drop for Probe {
    fn drop(&mut self) {
        let _ = self.0.send(current().id());
    }
}

fn run(
    folder: &Path,
    view: CompactView,
    options: BatchOptions,
    hooks: StreamHooks,
) -> (CompactRead, Receiver<()>) {
    let (tx, rx) = channel();
    let read = CompactRead::start(
        folder,
        view,
        options,
        move || {
            let _ = tx.send(());
        },
        hooks,
    )
    .unwrap();
    (read, rx)
}

fn finish(
    read: &mut CompactRead,
    rx: &Receiver<()>,
    mut batch: impl FnMut(CompactPart),
) -> io::Result<CompactListing> {
    loop {
        rx.recv_timeout(WAIT).unwrap();
        let mut events = read.take_events().into_iter();
        while let Some(event) = events.next() {
            assert_eq!(event.id(), read.id());
            match event {
                CompactEvent::Batch(_, rows) => batch(rows),
                CompactEvent::Error(_, error) => panic!("scan: {error}"),
                CompactEvent::Complete(_, result) => {
                    assert!(events.next().is_none());
                    assert!(read.take_events().is_empty());
                    return result;
                }
            }
        }
    }
}

pub(super) fn read(path: &Path) -> CompactListing {
    let (mut handle, rx) = run(
        path,
        CompactView::default(),
        BatchOptions::new(),
        StreamHooks::new(),
    );
    finish(&mut handle, &rx, |_| {}).unwrap()
}

fn change(rows: &CompactListing, view: CompactView) -> CompactListing {
    let (tx, rx) = channel();
    let job = rows
        .prepare_view(view, move || tx.send(()).unwrap())
        .unwrap();
    rx.recv_timeout(WAIT).unwrap();
    let result = job.finished().unwrap().unwrap();
    assert_ne!(result.prepared_by, current().id());
    assert!(Arc::ptr_eq(&rows.data, &result.data));
    result
}

#[test]
fn worker_views_agree_with_the_original_listing_for_every_sort_direction_and_filter() {
    let dir = Fixture::new("sort");
    for (n, name) in [
        "Z10",
        "z2",
        "Z02",
        "İtem",
        "file",
        "FILE10",
        ".hidden",
        "ΩΣ",
        "ß",
        "word 100000000000000000000000",
    ]
    .iter()
    .enumerate()
    {
        fs::write(dir.0.join(name), vec![0; n % 3]).unwrap();
    }
    fs::create_dir(dir.0.join("z99")).unwrap();
    let mut legacy = Listing::new();
    legacy.set_entries(read_checked(&dir.0, &|| false).unwrap());
    let initial = read(&dir.0);
    assert_eq!(initial.folder(), dir.0);
    assert_eq!(initial.total(), legacy.all().len());
    assert_ne!(initial.prepared_by, current().id());
    for column in [
        Column::Name,
        Column::Kind,
        Column::Size,
        Column::Modified,
        Column::Created,
    ] {
        for descending in [false, true] {
            let sort = Sort { column, descending };
            legacy.set_sort(sort);
            for (show_hidden, filter) in [
                (false, ""),
                (true, ""),
                (true, "Z"),
                (false, "İ"),
                (true, "none"),
            ] {
                legacy.set_show_hidden(show_hidden);
                legacy.set_filter(filter);
                let view = change(
                    &initial,
                    CompactView {
                        sort,
                        show_hidden,
                        filter: filter.into(),
                    },
                );
                assert_eq!(view.len(), legacy.len());
                for row in 0..=initial.len() {
                    assert_eq!(
                        view.mapping_from(&initial)(row),
                        initial.path_at(row).and_then(|path| legacy.row_of(&path))
                    );
                }
                assert_eq!(view.is_empty(), legacy.is_empty());
                assert!(view.entry(usize::MAX).is_none());
                assert!(view.path_at(view.len()).is_none());
                assert_eq!(view.row_of(&dir.0.join("other/z2")), None);
                for e in legacy.all() {
                    assert_eq!(view.row_of(&e.path), legacy.row_of(&e.path));
                }
                for (row, e) in legacy.visible().enumerate() {
                    let item = view.entry(row).unwrap();
                    assert_eq!(view.path_at(row).as_ref(), Some(&e.path));
                    assert_eq!(item.name, e.path.file_name().unwrap());
                    assert_eq!(
                        (
                            item.kind,
                            item.size,
                            item.modified,
                            item.created,
                            item.attributes.hidden
                        ),
                        (e.kind, e.size, e.modified, e.created, e.hidden)
                    );
                }
            }
        }
    }
}

#[test]
fn different_os_names_with_the_same_lossy_display_keep_distinct_paths_and_rows() {
    let dir = Fixture::new("raw");
    #[cfg(windows)]
    let names = {
        use std::os::windows::ffi::OsStringExt;
        [
            OsString::from_wide(&[0xd800]),
            OsString::from_wide(&[0xd801]),
        ]
    };
    #[cfg(unix)]
    let names = {
        use std::os::unix::ffi::OsStringExt;
        [
            OsString::from_vec(vec![0xfe]),
            OsString::from_vec(vec![0xff]),
        ]
    };
    // Some filesystems refuse these names. Feed the real metadata into the
    // arena directly so this also runs on those systems.
    let meta = fs::metadata(&dir.0).unwrap();
    let mut data = Store::default();
    for name in &names {
        data.push(name, Record::scan(name, &meta)).unwrap();
    }
    let rows = CompactListing::prepare(
        Arc::new(dir.0.clone()),
        data.publish().unwrap(),
        &CompactView::default(),
        true,
        || false,
    )
    .unwrap();
    assert_eq!(rows.len(), 2);
    for name in names {
        let path = dir.0.join(&name);
        let index = rows.row_of(&path).unwrap();
        assert_eq!(rows.entry(index).unwrap().name, name);
        assert_eq!(rows.path_at(index).unwrap(), path);
    }
    assert_eq!(rows.row_of(&dir.0.join("�")), None);
}

#[test]
fn a_full_queue_exposes_filtered_rows_before_completion_and_keeps_the_guard_on_the_worker() {
    let dir = Fixture::new("batch");
    for name in ["a", "b", "aa", "ab", "ba", "d"] {
        fs::write(dir.0.join(name), []).unwrap();
    }
    let (tx, guard) = channel();
    let hooks = StreamHooks::new().on_worker_start(move || std::rc::Rc::new(Probe(tx)));
    let view = CompactView {
        filter: "A".into(),
        ..Default::default()
    };
    let options = BatchOptions::new()
        .with_max_entries(1)
        .with_max_pending_batches(1);
    let (mut handle, rx) = run(&dir.0, view, options, hooks);
    rx.recv_timeout(WAIT).unwrap();
    assert!(handle.running());
    assert!(guard.try_recv().is_err());
    let mut first = handle.take_events();
    assert_eq!(first.len(), 1);
    let Some(CompactEvent::Batch(id, first)) = first.pop() else {
        panic!()
    };
    assert_eq!(id, handle.id());
    let mut batches = vec![first];
    let result = finish(&mut handle, &rx, |b| batches.push(b)).unwrap();
    assert_eq!(guard.try_recv().unwrap(), result.prepared_by);
    assert_ne!(result.prepared_by, current().id());
    assert_eq!(result.total(), 6);
    assert_eq!(result.len(), 4);
    assert_eq!(batches.len(), 6);
    let mut streamed = CompactBatches::default();
    assert!(streamed.is_empty());
    let mut paths = Vec::new();
    for b in batches {
        assert_eq!(b.prepared_by, result.prepared_by);
        assert_eq!(b.total(), 1);
        if let Some(path) = b.path_at(0) {
            assert_eq!(b.row_of(&path), Some(0));
            paths.push(path);
        }
        streamed.push(b);
    }
    assert_eq!(streamed.total(), 6);
    assert_eq!(streamed.len(), paths.len());
    assert!(streamed.entry(usize::MAX).is_none());
    assert_eq!(streamed.mapping_to(&result)(streamed.len()), None);
    for (row, path) in paths.iter().enumerate() {
        assert_eq!(streamed.entry(row).unwrap().name, path.file_name().unwrap());
        assert_eq!(streamed.path_at(row).as_ref(), Some(path));
        assert_eq!(streamed.mapping_to(&result)(row), result.row_of(path));
    }
    paths.sort();
    assert_eq!(
        paths,
        (0..result.len())
            .map(|row| result.path_at(row).unwrap())
            .collect::<Vec<_>>()
    );
}

#[test]
fn cancellation_and_drop_unblock_backpressure_and_release_the_remote_permit() {
    let dir = Fixture::new("cancel");
    for name in ["a", "b", "c"] {
        fs::write(dir.0.join(name), []).unwrap();
    }
    for cancel in [true, false] {
        let (tx, guard) = channel();
        let hooks = StreamHooks::new().on_worker_start(move || std::rc::Rc::new(Probe(tx)));
        let options = BatchOptions::new()
            .with_max_entries(usize::MAX)
            .with_max_wait(Some(Duration::ZERO))
            .with_max_pending_batches(1);
        let (mut handle, rx) = run(&dir.0, CompactView::default(), options, hooks);
        rx.recv_timeout(WAIT).unwrap();
        assert!(handle.running());
        if cancel {
            handle.cancel();
            assert_ne!(guard.recv_timeout(WAIT).unwrap(), current().id());
            assert!(handle.take_events().is_empty());
        } else {
            drop(handle);
            assert_ne!(guard.recv_timeout(WAIT).unwrap(), current().id());
        }
    }
}

#[test]
fn an_open_error_is_not_an_empty_folder_and_both_complete_once() {
    let dir = Fixture::new("empty");
    assert!(read(&dir.0).is_empty());
    let (tx, guard) = channel();
    let hooks = StreamHooks::new().on_worker_start(move || Probe(tx));
    let (mut handle, rx) = run(
        &dir.0.join("missing"),
        CompactView::default(),
        BatchOptions::new(),
        hooks,
    );
    assert_eq!(
        finish(&mut handle, &rx, |_| panic!()).err().unwrap().kind(),
        io::ErrorKind::NotFound
    );
    assert_ne!(guard.try_recv().unwrap(), current().id());
}

#[test]
fn remote_guard_enters_before_open_and_cancel_during_setup_suppresses_all_events() {
    let dir = Fixture::new("hook");
    let folder = dir.0.join("made-by-guard");
    let create = folder.clone();
    let hooks = StreamHooks::new().on_worker_start(move || fs::create_dir(create).unwrap());
    let (mut handle, rx) = run(&folder, CompactView::default(), BatchOptions::new(), hooks);
    assert!(finish(&mut handle, &rx, |_| panic!()).unwrap().is_empty());

    let (entered, ready) = channel();
    let (release, gate) = channel();
    let (tx, dropped) = channel();
    let hooks = StreamHooks::new().on_worker_start(move || {
        entered.send(current().id()).unwrap();
        gate.recv_timeout(WAIT).unwrap();
        std::rc::Rc::new(Probe(tx))
    });
    let (mut next, wake) = run(&folder, CompactView::default(), BatchOptions::new(), hooks);
    assert_ne!(handle.id(), next.id());
    let worker = ready.recv_timeout(WAIT).unwrap();
    next.cancel();
    assert!(next.running());
    release.send(()).unwrap();
    wake.recv_timeout(WAIT).unwrap();
    assert_eq!(dropped.try_recv().unwrap(), worker);
    assert!(next.take_events().is_empty());
}

#[test]
fn cancel_between_final_preparation_and_publication_leaves_no_result_in_the_live_handle() {
    struct Gate(Sender<()>, Receiver<()>);
    impl Drop for Gate {
        fn drop(&mut self) {
            self.0.send(()).unwrap();
            self.1.recv_timeout(WAIT).unwrap();
        }
    }
    let dir = Fixture::new("publish");
    fs::write(dir.0.join("row"), []).unwrap();
    let (tx, ready) = channel();
    let (release, rx) = channel();
    let hooks = StreamHooks::new().on_worker_start(move || Gate(tx, rx));
    let (mut handle, wake) = run(&dir.0, CompactView::default(), BatchOptions::new(), hooks);
    ready.recv_timeout(WAIT).unwrap();
    wake.recv_timeout(WAIT).unwrap();
    assert_eq!(handle.pending_count(false), 1);
    handle.cancel();
    release.send(()).unwrap();
    wake.recv_timeout(WAIT).unwrap();
    assert_eq!(handle.pending_count(false), 0);
    assert!(handle.take_events().is_empty());
}

#[test]
fn even_an_unlimited_request_stops_after_32_tiny_filtered_batches() {
    let dir = Fixture::new("pending");
    for i in 0..64 {
        fs::write(dir.0.join(i.to_string()), []).unwrap();
    }
    let (tx, guard) = channel();
    let hooks = StreamHooks::new().on_worker_start(move || Probe(tx));
    let options = BatchOptions::new()
        .with_max_entries(1)
        .with_max_pending_batches(usize::MAX);
    let view = CompactView {
        filter: "missing".into(),
        ..Default::default()
    };
    let (handle, _) = run(&dir.0, view, options, hooks);
    assert_eq!(handle.pending_count(true), 32);
    assert!(guard.try_recv().is_err());
    handle.cancel();
    guard.recv_timeout(WAIT).unwrap();
    assert_eq!(handle.pending_count(false), 0);
}

#[test]
fn tiny_filtered_stores_are_freed_off_the_consumer_thread() {
    let (tx, rx) = channel();
    let mut parts = CompactBatches::default();
    let name = OsStr::new("a");
    let record = Record::scan(name, &fs::metadata(env!("CARGO_MANIFEST_DIR")).unwrap());
    let view = CompactView {
        filter: "missing".into(),
        ..Default::default()
    };
    for _ in 0..2000 {
        let mut store = Store {
            disposal: Some(Probe(tx.clone())),
            ..Default::default()
        };
        store.push(name, record).unwrap();
        let listing = CompactListing::prepare(
            Arc::default(),
            store.publish().unwrap(),
            &view,
            false,
            || false,
        )
        .unwrap();
        parts.push(CompactPart {
            listing,
            slot: Permit::reserve(256).unwrap(),
        });
    }
    assert!(parts.is_empty());
    assert_eq!(parts.total(), 2000);
    for _ in 0..2000 {
        assert_ne!(rx.recv_timeout(WAIT).unwrap(), current().id());
    }
}

#[test]
fn the_last_large_snapshot_releases_its_storage_on_another_thread() {
    let (tx, rx) = channel();
    let folder = Fixture::new("large");
    let meta = fs::metadata(&folder.0).unwrap();
    let mut store = Store::default();
    for i in 0..100_000 {
        let name = OsString::from(format!("file{i:06}.txt"));
        store.push(&name, Record::scan(&name, &meta)).unwrap();
    }
    store.disposal = Some(Probe(tx));
    let a = CompactListing::prepare(
        Arc::new(folder.0.clone()),
        store.publish().unwrap(),
        &CompactView::default(),
        true,
        || false,
    )
    .unwrap();
    assert!(a.data.raw.is_empty());
    assert!(a.data.lower.is_empty());
    assert_eq!(a.row_of(&folder.0.join("file099999.txt")), Some(99_999));
    let indexes = a.rows.visible.capacity() + a.rows.by_name.capacity() + a.data.ends.capacity();
    assert!(indexes * size_of::<u32>() <= 1_400_000);
    let b = a.clone();
    drop(a);
    assert!(rx.try_recv().is_err());
    drop(b);
    assert_ne!(rx.recv_timeout(WAIT).unwrap(), current().id());
}

#[cfg(windows)]
#[test]
fn a_real_junction_is_a_directory_link_not_a_folder() {
    let dir = Fixture::new("junction");
    let target = dir.0.join("target");
    fs::create_dir(&target).unwrap();
    let link = dir.0.join("link");
    if !std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&link)
        .arg(&target)
        .output()
        .is_ok_and(|out| out.status.success())
    {
        eprintln!("skipped: mklink /J unavailable");
        return;
    }
    let list = read(&dir.0);
    let entry = list.entry(list.row_of(&link).unwrap()).unwrap();
    assert_eq!(entry.kind, Kind::Other);
    assert_eq!(entry.attributes.reparse, ReparseKind::DirectoryLink);
}

#[cfg(windows)]
#[test]
fn windows_cloud_hints_and_directory_links_are_not_plain_files() {
    let a = windows_attributes(0x400 | 0x1000 | 0x4 | 0x2 | 1 | 0x400000, false);
    assert!(a.offline && a.system && a.hidden && a.read_only && a.placeholder);
    assert_eq!(a.reparse, ReparseKind::Other);
    assert!(windows_attributes(0x40000, false).placeholder);
    assert!(windows_attributes(0x100000, false).placeholder);
    assert_eq!(
        windows_attributes(0x410, true).reparse,
        ReparseKind::DirectoryLink
    );
    assert_eq!(windows_attributes(0x400, true).reparse, ReparseKind::Link);
    assert_eq!(size_of::<Record>(), 32);
}

#[test]
#[ignore = "set DIRLIST_FIXTURE to an existing S8 folder; read only"]
fn measure_compact_scan() {
    let folder = PathBuf::from(std::env::var_os("DIRLIST_FIXTURE").unwrap());
    let start = Instant::now();
    let (mut handle, rx) = run(
        &folder,
        CompactView {
            show_hidden: true,
            ..Default::default()
        },
        BatchOptions::new(),
        StreamHooks::new(),
    );
    let mut first = None;
    let mut count = 0;
    let mut streamed = CompactBatches::default();
    let rows = finish(&mut handle, &rx, |b| {
        first.get_or_insert_with(|| start.elapsed());
        count += b.len();
        streamed.push(b);
    })
    .unwrap();
    let elapsed = start.elapsed();
    let retained = streamed
        .parts
        .iter()
        .map(|(_, part)| {
            let d = &part.data;
            d.records.capacity() * size_of::<Record>()
                + d.names.capacity()
                + d.lower.capacity()
                + (d.ends.capacity() + part.rows.visible.capacity() + part.rows.by_name.capacity())
                    * size_of::<u32>()
        })
        .sum::<usize>()
        + streamed.parts.capacity() * size_of::<(usize, CompactListing)>();
    assert_eq!(streamed.len(), count);
    eprintln!(
        "{} streamed parts retained: {retained} bytes",
        streamed.parts.len()
    );
    assert_eq!(count, rows.len());
    let data = &rows.data;
    assert!(data.raw.is_empty());
    let entries = data.records.capacity() * size_of::<Record>() + data.names.capacity();
    let keys = data.lower.capacity() + data.ends.capacity() * size_of::<u32>();
    let indexes = (rows.rows.visible.capacity() + rows.rows.by_name.capacity()) * size_of::<u32>();
    eprintln!(
        "{count} rows, first {first:?}, complete {elapsed:?}, entries {entries}, keys {keys}, indexes {indexes}, total {}",
        entries + keys + indexes
    );
    for i in 0..count {
        assert_eq!(rows.row_of(&rows.path_at(i).unwrap()), Some(i));
    }
}
