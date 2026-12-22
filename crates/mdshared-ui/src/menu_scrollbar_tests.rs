use super::*;
use crate::gfx::{Gfx, Painter};
use crate::menu::Item;
use mdshared_text::Bitmap;
use std::time::Instant;

fn menu_of(n: u8) -> Menu<u8> {
    let items = (0..n).map(|i| Item::new(i, format!("Item {i}"))).collect();
    let mut menu = Menu::new(items, 100.0, 40.0, true);
    let mut bmp = Bitmap::new(100, 100);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    menu.place_in(&mut p, Rect::new(0.0, 0.0, 800.0, 400.0));
    menu
}

fn tall() -> Menu<u8> {
    let menu = menu_of(40);
    assert!(menu.scrolls());
    menu
}

#[test]
fn a_menu_that_fits_has_no_bar_and_takes_no_press() {
    let mut menu = menu_of(3);
    assert!(menu.scrollbar().is_none());
    let r = menu.rect();
    assert!(!menu.bar_press(r.right() - 4.0, r.cy(), Instant::now()).over);
}

#[test]
fn a_press_on_the_thumb_holds_it_and_the_drag_scrolls_the_rows() {
    let mut menu = tall();
    let (_, thumb) = menu.scrollbar().unwrap();
    let (x, y) = (thumb.cx(), thumb.cy());
    assert!(menu.bar_press(x, y, Instant::now()).over);
    assert!(menu.bar_held());
    assert_eq!(menu.scroll(), 0.0, "a press moves nothing");
    // Down the track: the rows follow, also off the bar and out of the menu.
    let out = menu.bar_pointer(x - 300.0, y + 60.0);
    assert!(out.over && out.scrolled);
    let dragged = menu.scroll();
    assert!(dragged > 0.0);
    assert!(menu.bar_release(x - 300.0, y + 60.0).over);
    assert!(!menu.bar_held());
    assert_eq!(menu.scroll(), dragged);
}

#[test]
fn a_press_on_the_track_pages_towards_it_and_repeats_while_held() {
    let mut menu = tall();
    let (track, _) = menu.scrollbar().unwrap();
    let now = Instant::now();
    let out = menu.bar_press(track.cx(), track.bottom() - 3.0, now);
    assert!(out.over && out.scrolled);
    let first = menu.scroll();
    assert!(first > 0.0);
    let due = menu.bar_deadline().expect("a held track repeats");
    assert!(menu.bar_tick(due).scrolled);
    assert!(menu.scroll() > first);
    assert!(menu.bar_release(track.cx(), track.bottom() - 3.0).over);
    assert!(menu.bar_deadline().is_none());
}

#[test]
fn a_press_on_a_row_is_not_the_bars() {
    let mut menu = tall();
    let r = menu.rect();
    assert!(!menu.bar_press(r.x + 20.0, r.cy(), Instant::now()).over);
    assert!(!menu.bar_held());
}

#[test]
fn losing_the_mouse_ends_the_drag_and_a_late_release_is_ignored() {
    let mut menu = tall();
    let (_, thumb) = menu.scrollbar().unwrap();
    let (x, y) = (thumb.cx(), thumb.cy());
    assert!(menu.bar_press(x, y, Instant::now()).over);
    let _ = menu.bar_pointer(x, y + 40.0);
    let at = menu.scroll();
    assert!(at > 0.0);
    assert!(menu.bar_cancel());
    assert!(!menu.bar_held());
    // The drag is over: a move no longer scrolls, and the late release is not the bar's.
    assert!(!menu.bar_pointer(x - 300.0, y + 120.0).scrolled);
    assert_eq!(menu.scroll(), at);
    assert!(!menu.bar_release(x - 300.0, y + 120.0).over);
    assert!(!menu.bar_cancel(), "nothing left to drop");
}

#[test]
fn the_bar_is_at_the_right_edge_inside_the_menu() {
    let menu = tall();
    let (track, _) = menu.scrollbar().unwrap();
    let r = menu.rect();
    assert_eq!(track.right(), r.right());
    assert!(track.y >= r.y && track.bottom() <= r.bottom());
}
