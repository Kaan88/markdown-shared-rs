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

fn place(menu: &mut Menu<u8>, area: Rect) {
    let mut bmp = Bitmap::new(100, 100);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    menu.place_in(&mut p, area);
}

fn on_thumb(menu: &Menu<u8>) -> (f32, f32) {
    let (_, thumb) = menu.scrollbar().unwrap();
    (thumb.cx(), thumb.cy())
}

#[test]
fn a_filter_field_above_the_rows_is_not_the_bars_and_the_drag_reaches_both_ends() {
    let items = (0..40).map(|i| Item::new(i, format!("Item {i}"))).collect();
    let mut menu = Menu::new(items, 100.0, 40.0, true).with_filter("Find");
    place(&mut menu, Rect::new(0.0, 0.0, 800.0, 400.0));
    let now = Instant::now();
    let (track, _) = menu.scrollbar().unwrap();
    let field = menu.filter_rect();
    assert!(track.y >= menu.rect().y + crate::menu::FILTER_H && track.y >= field.bottom());
    // The end of the field, over the track's column.
    assert!(!menu.bar_press(track.cx(), field.cy(), now).over);
    let _ = menu.bar_release(track.cx(), field.cy());
    let (x, y) = on_thumb(&menu);
    assert!(menu.bar_press(x, y, now).over);
    assert!(menu.bar_pointer(x, y + 5000.0).scrolled);
    let r = menu.row_rect(39);
    assert!(
        r.bottom() <= menu.rect().bottom() && r.y > field.bottom(),
        "the last row shows"
    );
    let end = menu.scroll();
    assert!(!menu.scroll_by(500.0), "nothing below it");
    assert!(menu.bar_pointer(x, y - 5000.0).scrolled);
    assert_eq!(menu.scroll(), 0.0);
    assert!(menu.bar_pointer(x, y + 5000.0).scrolled);
    assert_eq!(menu.scroll(), end);
}

#[test]
fn the_row_the_pointer_came_from_is_not_lit_on_the_bar() {
    let mut menu = tall();
    let r = menu.row_rect(2);
    assert!(menu.pointer_with_bar(r.cx(), r.cy()));
    assert_eq!(menu.hover, Some(2));
    let (x, y) = on_thumb(&menu);
    assert!(menu.pointer_with_bar(x, y));
    assert_eq!((menu.hover, menu.chosen()), (None, None));
    // A menu whose application never asks the bar behaves as it always did.
    let mut old = tall();
    let (track, _) = old.scrollbar().unwrap();
    old.pointer(track.cx(), r.cy());
    assert_eq!(old.hover, Some(2));
}

#[test]
fn a_menu_that_moves_during_the_drag_keeps_the_thumb_under_the_pointer() {
    let mut menu = tall();
    let (x, y) = on_thumb(&menu);
    assert!(menu.bar_press(x, y, Instant::now()).over);
    assert!(menu.bar_pointer(x, y + 60.0).scrolled);
    let at = menu.scroll();
    // The window became smaller; the menu keeps its scroll and the drag goes on.
    place(&mut menu, Rect::new(0.0, 0.0, 800.0, 300.0));
    assert!(menu.bar_held());
    assert_eq!(menu.scroll(), at);
    let _ = menu.bar_pointer(x, y + 61.0);
    let (_, thumb) = menu.scrollbar().unwrap();
    assert!(menu.scroll() > at && thumb.bottom() <= menu.rect().bottom());
    assert!(menu.bar_release(x, y + 61.0).over);
}

#[test]
fn a_menu_that_no_longer_scrolls_ends_the_drag_and_still_takes_the_release() {
    let mut menu = tall();
    let (x, y) = on_thumb(&menu);
    assert!(menu.bar_press(x, y, Instant::now()).over);
    menu.items.truncate(3);
    place(&mut menu, Rect::new(0.0, 0.0, 800.0, 400.0));
    assert!(menu.scrollbar().is_none());
    assert!(menu.bar_pointer(x, y + 40.0).over);
    assert!(!menu.bar_held());
    assert!(menu.bar_release(x, y + 40.0).over);
    assert!(!menu.bar_release(x, y + 40.0).over);
}

#[test]
fn a_release_lets_go_whatever_its_point_and_while_the_menu_is_hidden() {
    for hidden in [false, true] {
        let mut menu = tall();
        let (x, y) = on_thumb(&menu);
        assert!(menu.bar_press(x, y, Instant::now()).over);
        if hidden {
            menu.theme_input = crate::menu::ThemeInput::Hidden;
        }
        let at = if hidden {
            (x, y)
        } else {
            (f32::NAN, f32::INFINITY)
        };
        assert!(menu.bar_pointer(at.0, at.1).over);
        assert!(menu.bar_release(at.0, at.1).over, "hidden {hidden}");
        assert!(!menu.bar_held());
    }
}

#[test]
fn the_repeat_ends_at_the_last_whole_pixel_of_a_menu_of_uneven_height() {
    let mut menu = menu_of(40);
    place(&mut menu, Rect::new(0.0, 0.0, 800.0, 400.6));
    let (track, _) = menu.scrollbar().unwrap();
    let mut due = Instant::now();
    assert!(
        menu.bar_press(track.cx(), track.bottom() - 0.01, due)
            .scrolled
    );
    for n in 0.. {
        assert!(n < 50, "the repeat never ends");
        let Some(at) = menu.bar_deadline() else { break };
        due = at;
        let _ = menu.bar_tick(due);
    }
    assert!(!menu.scroll_by(100.0), "it is at the end");
}

#[test]
fn a_page_in_a_list_with_named_blocks_skips_no_row_under_the_pinned_heading() {
    let mut menu = menu_of(60);
    menu.set_option_groups(vec![(0, Some("One".into())), (30, Some("Two".into()))]);
    place(&mut menu, Rect::new(0.0, 0.0, 800.0, 400.0));
    let (track, _) = menu.scrollbar().unwrap();
    let mut due = Instant::now();
    // The part of the list in view below the pinned heading, measured from its first row.
    let shown = |m: &Menu<u8>| {
        let (view, first) = (m.option_viewport(), m.row_rect(0).y);
        (view.y - first, view.bottom() - first)
    };
    let mut seen = shown(&menu);
    let _ = menu.bar_press(track.cx(), track.bottom() - 0.01, due);
    let mut pages = 0;
    loop {
        let (top, bottom) = shown(&menu);
        assert!(top <= seen.1, "{} to {top} was never shown", seen.1);
        seen.1 = seen.1.max(bottom);
        pages += 1;
        let Some(at) = menu.bar_deadline() else { break };
        due = at;
        let _ = menu.bar_tick(due);
    }
    assert!(pages > 2 && !menu.scroll_by(100.0), "it reached the end");
}
