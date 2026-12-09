use super::*;

#[test]
fn separators_fall_between_items_only() {
    let items = [
        Item {
            separator_before: true,
            ..Item::new(1, "First")
        },
        Item::new(2, "Second"),
        Item {
            separator_before: true,
            ..Item::new(3, "Third")
        },
        Item {
            separator_before: true,
            ..Item::new(4, "Fourth")
        },
    ];
    let e = entries(&items);
    let kinds: Vec<&str> = e
        .iter()
        .map(|e| match e {
            Entry::Separator => "-",
            Entry::Item { text, .. } => text.as_str(),
        })
        .collect();
    assert_eq!(kinds, ["First", "Second", "-", "Third", "-", "Fourth"]);
}

#[test]
fn an_item_keeps_its_id_access_key_hint_and_state() {
    let items = [
        Item::new(10, "&Play").hint("Space"),
        Item::new(11, "Shuffle").checked(false),
        Item {
            enabled: false,
            ..Item::new(12, "Tom && Jerry")
        },
    ];
    let e = entries(&items);
    let Entry::Item {
        id,
        text,
        access,
        hint,
        enabled,
        checked,
    } = &e[0]
    else {
        panic!("an item");
    };
    assert_eq!((*id, text.as_str(), *access), (10, "Play", Some(0)));
    assert_eq!(hint, "Space");
    assert!(*enabled && checked.is_none());
    assert!(matches!(
        &e[1],
        Entry::Item {
            checked: Some(false),
            ..
        }
    ));
    assert!(
        matches!(&e[2], Entry::Item { enabled: false, access: None, text, .. } if text == "Tom & Jerry")
    );
}

#[test]
fn the_access_mark_is_written_each_systems_way() {
    assert_eq!(marked("Play", Some(0), '&'), "&Play");
    assert_eq!(marked("Tom & Jerry", Some(6), '&'), "Tom && &Jerry");
    assert_eq!(marked("Q_uit", Some(0), '_'), "_Q__uit");
    assert_eq!(marked("Näh", Some(1), '_'), "N_äh");
    assert_eq!(marked("Plain", None, '_'), "Plain");
}

#[test]
fn the_tooltip_is_cut_at_a_chars_edge() {
    assert_eq!(
        tooltip_units("abc", 127),
        "abc".encode_utf16().collect::<Vec<_>>()
    );
    let long = "x".repeat(200);
    assert_eq!(tooltip_units(&long, 127).len(), 127);
    // A character outside the basic plane takes two units and is not split.
    let s = format!("{}🎵", "a".repeat(126));
    assert_eq!(tooltip_units(&s, 127).len(), 126);
}

#[test]
fn a_wake_that_panics_is_caught_and_the_event_stays_queued() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let inbox = Inbox::new(Box::new(move || {
        seen.fetch_add(1, Ordering::SeqCst);
        panic!("a test's panicking wake");
    }));
    inbox.push(Event::Clicked);
    inbox.push(Event::Chosen(3));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(inbox.take(), [Event::Clicked, Event::Chosen(3)]);
    assert!(inbox.take().is_empty());
}

#[test]
fn a_lost_icon_is_reported_once_per_turn_and_wakes_the_application() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let inbox = Inbox::new(Box::new(move || {
        seen.fetch_add(1, Ordering::SeqCst);
    }));
    assert!(inbox.shown());
    inbox.set_shown(true);
    assert_eq!(calls.load(Ordering::SeqCst), 0, "no turn, no wake");
    inbox.set_shown(false);
    inbox.set_shown(false);
    assert!(!inbox.shown());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    inbox.set_shown(true);
    assert!(inbox.shown());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(inbox.take().is_empty(), "a turn is not an event");
}

#[test]
fn a_muted_inbox_never_wakes_the_application() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let inbox = Inbox::new(Box::new(move || {
        seen.fetch_add(1, Ordering::SeqCst);
    }));
    inbox.mute();
    inbox.set_shown(false);
    inbox.push(Event::Clicked);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(!inbox.shown());
}

#[cfg(windows)]
#[test]
fn a_null_icon_handle_makes_no_tray() {
    let identity = Identity { name: "t", id: "t" };
    assert_eq!(
        Tray::from_hicon(&identity, std::ptr::null_mut(), || {}, None)
            .err()
            .map(|e| e.kind()),
        Some(io::ErrorKind::InvalidInput)
    );
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
#[test]
fn without_a_backend_there_is_no_tray_even_within_a_time() {
    let image = Image::new(1, 1, vec![0; 4]).unwrap();
    let identity = Identity { name: "t", id: "t" };
    assert_eq!(
        Tray::new_within(&identity, &image, || {}, Duration::ZERO)
            .err()
            .map(|e| e.kind()),
        Some(io::ErrorKind::Unsupported)
    );
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
#[test]
fn without_a_backend_there_is_no_tray() {
    let image = Image::new(1, 1, vec![0; 4]).unwrap();
    let identity = Identity { name: "t", id: "t" };
    assert_eq!(
        Tray::new(&identity, &image, || {}).err().map(|e| e.kind()),
        Some(io::ErrorKind::Unsupported)
    );
}

// A test cannot make a status item: AppKit takes one from the main thread alone, and tests run
// on others. The example `tray` is what makes one (CI's macOS job runs it).
#[cfg(target_os = "macos")]
#[test]
fn off_the_main_thread_there_is_no_status_item() {
    // A thread of the test's own: with one test thread the harness runs tests on the main one.
    std::thread::spawn(|| {
        let image = Image::new(1, 1, vec![0; 4]).unwrap();
        let identity = Identity { name: "t", id: "t" };
        let made = Tray::new(&identity, &image, || {});
        assert_eq!(made.err().map(|e| e.kind()), Some(io::ErrorKind::Other));
        let made = Tray::new_within(&identity, &image, || {}, Duration::ZERO);
        assert_eq!(made.err().map(|e| e.kind()), Some(io::ErrorKind::Other));
    })
    .join()
    .unwrap();
}

#[test]
fn a_tray_may_still_be_moved_and_shared_between_threads() {
    // An application that holds one across threads, on any system, still compiles.
    fn both<T: Send + Sync>() {}
    both::<Tray>();
}

// There is no tray to call it on in a headless test: what it does elsewhere than on macOS is
// nothing by construction, and on macOS the example `tray` calls it. This holds the signature
// that applications call on every system.
#[test]
fn a_template_icon_is_asked_for_the_same_way_on_every_system() {
    let _: fn(&mut Tray, &[Image]) -> io::Result<()> = Tray::set_template_icon;
}

#[test]
fn the_presence_starts_unknown_only_in_the_background_and_each_change_wakes_once() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let inbox = Inbox::with_presence(
        Box::new(move || {
            seen.fetch_add(1, Ordering::SeqCst);
        }),
        Presence::Unknown,
    );
    assert_eq!(inbox.presence(), Presence::Unknown);
    assert!(!inbox.shown(), "not known is not shown");
    inbox.set_presence(Presence::Hidden);
    inbox.set_presence(Presence::Hidden);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    inbox.set_presence(Presence::Shown);
    assert!(inbox.shown());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    inbox.set_shown(false);
    assert_eq!(inbox.presence(), Presence::Hidden);
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    let made = Inbox::new(Box::new(|| {}));
    assert_eq!(
        made.presence(),
        Presence::Shown,
        "a tray made by waiting is shown"
    );
    for p in [Presence::Unknown, Presence::Shown, Presence::Hidden] {
        assert_eq!(Presence::from_u8(p.to_u8()), p);
    }
    assert_eq!(Presence::from_u8(200), Presence::Unknown);
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
#[test]
fn without_a_backend_there_is_no_tray_in_the_background_either() {
    let icon = Image::new(1, 1, vec![0, 0, 0, 255]).unwrap();
    let identity = Identity { name: "t", id: "t" };
    let e = Tray::new_background(&identity, &icon, || {}).err().unwrap();
    assert_eq!(e.kind(), io::ErrorKind::Unsupported);
}
