use super::*;
use crate::theme::{DARK, LIGHT};

#[test]
fn no_badge_for_zero_or_an_unusable_size() {
    assert!(count_badge(0, &LIGHT, 32).is_none());
    assert!(count_badge(1, &LIGHT, 7).is_none());
    assert!(count_badge(1, &LIGHT, 257).is_none());
}

#[test]
fn a_badge_is_round_on_a_transparent_ground() {
    for pal in [&LIGHT, &DARK] {
        let img = count_badge(3, pal, 32).expect("a badge");
        assert_eq!((img.width, img.height), (32, 32));
        // The corners are outside the circle: fully transparent.
        for (x, y) in [(0, 0), (31, 0), (0, 31), (31, 31)] {
            assert_eq!(img.pixel(x, y).unwrap()[3], 0, "corner ({x}, {y})");
        }
        // Next to the centre's left edge, inside the circle, the accent shows, opaque.
        let p = img.pixel(4, 16).unwrap();
        assert_eq!(p[3], 255);
        assert_eq!(p[..3], pal.accent);
    }
}

#[test]
fn a_big_count_is_nine_plus_and_differs_from_nine() {
    let nine = count_badge(9, &LIGHT, 32).unwrap();
    let many = count_badge(10, &LIGHT, 32).unwrap();
    assert_eq!(many, count_badge(12_345, &LIGHT, 32).unwrap());
    assert_ne!(nine, many);
}

#[cfg(not(windows))]
#[test]
fn the_overlay_is_windows_only() {
    assert_eq!(
        Overlay::new().err().map(|e| e.kind()),
        Some(io::ErrorKind::Unsupported)
    );
}

#[cfg(windows)]
#[test]
fn the_overlay_takes_any_window_without_harm() {
    // The shell answers success even for a window that is not there (it checks nothing), so
    // this only shows that the table's slot is called and the icon is made and freed. With no
    // taskbar (a service session) `new` is an error, which is fine too.
    if let Ok(mut overlay) = Overlay::new() {
        let badge = count_badge(2, &LIGHT, 16);
        let _ = overlay.set(std::ptr::null_mut(), badge.as_ref(), "2");
        let _ = overlay.set(std::ptr::null_mut(), None, "");
        let _ = overlay.set_count(std::ptr::null_mut(), 0, &LIGHT, "");
    }
}
