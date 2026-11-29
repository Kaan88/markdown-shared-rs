//! Review minor 13: a path that a hand-over line cannot carry as text goes as `?raw=`, and
//! reaches a receiver unchanged; one that predates those lines opens nothing, and the sender is
//! told so.

use super::test_fixture::{hold_lock, old_doc_serve, old_serve};
use super::*;
use crate::sister::Delivery;
use std::ffi::OsString;
use std::sync::mpsc::channel;

const APP: &str = "test-app";
const WAIT: Duration = Duration::from_secs(2);

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mdshared-raw-{name}-{}", std::process::id()));
    _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A name that is not valid Unicode: bytes that are not UTF-8, as Linux and macOS allow.
#[cfg(unix)]
fn odd_name() -> OsString {
    use std::os::unix::ffi::OsStringExt;
    OsString::from_vec(b"caf\xe9 \xff.md".to_vec())
}

/// A name that is not valid Unicode: an unpaired surrogate, as Windows allows.
#[cfg(windows)]
fn odd_name() -> OsString {
    use std::os::windows::ffi::OsStringExt;
    let wide: Vec<u16> = "caf"
        .encode_utf16()
        .chain([0xD800])
        .chain(".md".encode_utf16())
        .collect();
    OsString::from_wide(&wide)
}

#[test]
fn a_name_that_is_not_unicode_goes_as_a_raw_line_and_nothing_else_changes() {
    let odd = Path::new("/").join(odd_name());
    assert!(odd.to_str().is_none());
    let encoded = Request::new(&odd).encode(APP);
    assert!(encoded.contains("\n?raw="), "{encoded:?}");
    assert!(!encoded.contains('\u{FFFD}'), "nothing is replaced");
    let lines: Vec<_> = encoded
        .lines()
        .skip(1)
        .take_while(|l| !l.is_empty())
        .collect();
    assert_eq!(Request::parse(lines), [Request::new(&odd)]);
    // A follow request carries it the same way, in place of `?path=`.
    let mut follow = Request::new(&odd);
    follow.follow = true;
    let encoded = follow.encode(APP);
    assert!(!encoded.contains("?path="));
    let lines: Vec<_> = encoded
        .lines()
        .skip(1)
        .take_while(|l| !l.is_empty())
        .collect();
    assert_eq!(Request::parse(lines), [follow]);
    // A Unicode path is the line it always was, byte for byte.
    let mut plain = Request::new("/home/u/notes.md");
    assert_eq!(plain.encode(APP), "test-app\n/home/u/notes.md\n\n");
    plain.follow = true;
    plain.line = Some(4);
    assert_eq!(
        plain.encode(APP),
        "test-app\n?path=/home/u/notes.md\n?follow\n?line=4\n\n"
    );
}

#[test]
fn a_name_that_ends_in_a_carriage_return_keeps_it() {
    let path = PathBuf::from("/tmp/ends in cr\r");
    let encoded = Request::new(&path).encode(APP);
    assert_eq!(encoded, "test-app\n/tmp/ends in cr\r\r\n\n");
    // `str::lines` strips one CRLF, as the receiver does.
    let lines: Vec<_> = encoded
        .lines()
        .skip(1)
        .take_while(|l| !l.is_empty())
        .collect();
    assert_eq!(Request::parse(lines), [Request::new(&path)]);
}

#[test]
fn a_name_that_is_not_unicode_reaches_a_new_receiver_unchanged() {
    let dir = scratch("new");
    let settings = dir.join("settings.ini");
    let rx = listen_unresolved_requests_waking(APP, &settings, || {}).unwrap();
    let odd = dir.join(odd_name());
    let plain = dir.join("plain.md");
    assert!(forward(APP, &settings, std::slice::from_ref(&odd)));
    assert_eq!(rx.recv_timeout(WAIT).unwrap().path, odd);
    // With an ordinary path in the same selection: both, in order.
    assert!(forward(APP, &settings, &[plain.clone(), odd.clone()]));
    assert_eq!(rx.recv_timeout(WAIT).unwrap().path, plain);
    assert_eq!(rx.recv_timeout(WAIT).unwrap().path, odd);
    // A request with options, and a large selection, which goes in batches.
    let mut request = Request::new(&odd);
    request.line = Some(3);
    request.from = Some("mdedit".into());
    assert_eq!(deliver_request(APP, &settings, &request), Delivery::Taken);
    assert_eq!(rx.recv_timeout(WAIT).unwrap(), request);
    let many: Vec<_> = (0..300)
        .map(|i| {
            let mut name = odd_name();
            name.push(i.to_string());
            dir.join(name)
        })
        .collect();
    assert!(forward(APP, &settings, &many));
    for path in &many {
        assert_eq!(&rx.recv_timeout(WAIT).unwrap().path, path);
    }
    assert!(rx.try_recv().is_err());
    drop(rx);
    _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_line_feed_in_a_name_cannot_add_options_or_paths() {
    let dir = scratch("lf");
    let settings = dir.join("settings.ini");
    let rx = listen_unresolved_requests_waking(APP, &settings, || {}).unwrap();
    // Before, the receiver read a second path and a line option out of this one name.
    let tricky = dir.join("a.md\n?line=9\nother.md");
    assert_eq!(
        deliver_request(APP, &settings, &Request::new(&tricky)),
        Delivery::Taken
    );
    assert_eq!(rx.recv_timeout(WAIT).unwrap(), Request::new(&tricky));
    assert!(forward(APP, &settings, std::slice::from_ref(&tricky)));
    assert_eq!(rx.recv_timeout(WAIT).unwrap(), Request::new(&tricky));
    assert!(
        rx.recv_timeout(Duration::from_millis(200)).is_err(),
        "no second path"
    );
    drop(rx);
    _ = std::fs::remove_dir_all(&dir);
}

/// An older receiver (a copy of the old payload reader, which skips `?raw=` as an unknown
/// option) opens nothing for such a name, and the sender learns that instead of an `ok`; with an
/// ordinary path in the selection, it is not handed that half.
#[test]
fn an_old_receiver_opens_nothing_and_the_sender_is_told() {
    let dir = scratch("old");
    let settings = dir.join("settings.ini");
    let (tx, rx) = channel();
    let port = old_serve(APP, tx);
    std::fs::write(port_file(&settings), port.to_string()).unwrap();
    let _lock = hold_lock(&settings);
    let plain = dir.join("plain.md");
    std::fs::write(&plain, "# plain\n").unwrap();
    let odd = dir.join(odd_name());
    let forward = |paths: &[PathBuf]| super::test_fixture::forward(APP, &settings, paths);
    let deliver = |r: &Request| super::test_fixture::deliver_request(APP, &settings, r);
    assert_eq!(deliver(&Request::new(&odd)), Delivery::Older);
    assert!(!forward(std::slice::from_ref(&odd)));
    assert!(!forward(&[plain.clone(), odd.clone()]));
    assert!(
        rx.recv_timeout(Duration::from_millis(300)).is_err(),
        "the plain half was not sent"
    );
    // An ordinary selection is taken by it as before.
    assert!(forward(std::slice::from_ref(&plain)));
    assert_eq!(rx.recv_timeout(WAIT).unwrap().path, plain);
    _ = std::fs::remove_dir_all(&dir);
}

/// A receiver that knows documents and not `?raw=` lines would take a document's request without
/// its path: it is asked first, and sent nothing.
#[test]
fn a_document_beside_a_raw_path_is_not_sent_to_a_receiver_that_would_drop_the_path() {
    let dir = scratch("old-doc");
    let settings = dir.join("settings.ini");
    let (tx, rx) = channel();
    let port = old_doc_serve(APP, tx);
    std::fs::write(port_file(&settings), port.to_string()).unwrap();
    let _lock = hold_lock(&settings);
    let deliver = |r: &Request| super::test_fixture::deliver_request(APP, &settings, r);
    let mut request = Request::new(dir.join(odd_name()));
    request.doc = Some("mdedit-7-2".into());
    assert_eq!(deliver(&request), Delivery::Older);
    assert!(
        rx.recv_timeout(Duration::from_millis(300)).is_err(),
        "no pathless document request"
    );
    // With an ordinary path, or none, the document is taken by it as before.
    for path in [dir.join("plain.md"), PathBuf::new()] {
        request.path = path;
        assert_eq!(deliver(&request), Delivery::Taken);
        assert_eq!(rx.recv_timeout(WAIT).unwrap().doc, request.doc);
    }
    _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_document_beside_a_raw_path_reaches_a_new_receiver_whole() {
    let dir = scratch("new-doc");
    let settings = dir.join("settings.ini");
    let rx = listen_unresolved_requests_waking(APP, &settings, || {}).unwrap();
    let mut request = Request::new(dir.join(odd_name()));
    request.doc = Some("mdedit-7-2".into());
    assert_eq!(deliver_request(APP, &settings, &request), Delivery::Taken);
    assert_eq!(rx.recv_timeout(WAIT).unwrap(), request);
    assert!(rx.try_recv().is_err(), "the probe queued nothing");
    drop(rx);
    _ = std::fs::remove_dir_all(&dir);
}
