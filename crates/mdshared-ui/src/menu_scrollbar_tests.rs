use super::*;
use crate::gfx::{Gfx, Painter};
use crate::keys::{KeyName, Mods};
use crate::menu::{FilterKey, Item};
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

// ---- Enter after the bar --------------------------------------------------------------------

/// Forty rows below a filter field.
fn filtered() -> Menu<u8> {
    let items = (0..40).map(|i| Item::new(i, format!("Item {i}"))).collect();
    let mut menu = Menu::new(items, 100.0, 40.0, true).with_filter("Find");
    place(&mut menu, Rect::new(0.0, 0.0, 800.0, 400.0));
    menu
}

/// A key as an application gives it: the filter first, and what it leaves is the menu's. The
/// row it chose.
fn choose(menu: &mut Menu<u8>, key: KeyName) -> Option<u8> {
    match menu.filter_key(&key, Mods::default(), None, false) {
        FilterKey::Unused => menu.chosen(),
        _ => None,
    }
}

fn down(menu: &mut Menu<u8>) {
    menu.filter_key(&KeyName::Down, Mods::default(), None, false);
    place(menu, Rect::new(0.0, 0.0, 800.0, 400.0));
}

/// Drags the thumb down by `by` and takes the pointer off the menu.
fn drag_and_leave(menu: &mut Menu<u8>, by: f32) {
    let (x, y) = on_thumb(menu);
    assert!(menu.bar_press(x, y, Instant::now()).over);
    assert!(menu.bar_pointer(x, y + by).scrolled);
    assert!(menu.bar_release(x, y + by).over);
    menu.pointer_with_bar(2.0, 2.0);
}

/// A row that is wholly in view.
fn row_in_the_middle(menu: &Menu<u8>) -> usize {
    let mid = menu.rect().cy();
    (0..40)
        .find(|&i| menu.row_rect(i).contains(menu.rect().x + 20.0, mid))
        .expect("a row in the middle")
}

#[test]
fn enter_after_the_bar_chooses_no_row_until_one_is_lit_again() {
    assert_eq!(choose(&mut filtered(), KeyName::Enter), Some(0), "no bar");
    for by_keys in [false, true] {
        let mut menu = filtered();
        if by_keys {
            down(&mut menu);
            down(&mut menu);
            assert_eq!(menu.hover, Some(1));
        }
        drag_and_leave(&mut menu, 90.0);
        assert!(menu.row_rect(1).bottom() < menu.filter_rect().bottom());
        assert_eq!(choose(&mut menu, KeyName::Enter), None, "keys {by_keys}");
        // Lit by the pointer it is chosen, and left again it is not.
        let k = row_in_the_middle(&menu);
        let r = menu.row_rect(k);
        menu.pointer_with_bar(r.x + 20.0, r.cy());
        assert_eq!(choose(&mut menu, KeyName::Enter), Some(k as u8));
        menu.pointer_with_bar(2.0, 2.0);
        assert_eq!(choose(&mut menu, KeyName::Enter), None);
        // Lit by the keys, it is chosen also when the pointer has left it.
        down(&mut menu);
        let lit = menu.hover.expect("Down lights a row");
        assert_eq!(choose(&mut menu, KeyName::Enter), Some(lit as u8));
    }
    // A press on the thumb that moved nothing counts too.
    let mut menu = filtered();
    let (x, y) = on_thumb(&menu);
    assert!(menu.bar_press(x, y, Instant::now()).over);
    assert!(menu.bar_release(x, y).over);
    assert_eq!(
        (menu.scroll(), choose(&mut menu, KeyName::Enter)),
        (0.0, None)
    );
}

#[test]
fn a_pointer_that_only_crosses_the_bar_leaves_enter_as_it_was() {
    let cross = |menu: &mut Menu<u8>| {
        let (x, y) = on_thumb(menu);
        assert!(menu.pointer_with_bar(x, y));
        assert_eq!(menu.hover, None, "no row is lit on the bar");
    };
    for leave in [false, true] {
        let mut menu = filtered();
        cross(&mut menu);
        if leave {
            menu.pointer_with_bar(2.0, 2.0);
        }
        assert_eq!(choose(&mut menu, KeyName::Enter), Some(0), "left {leave}");
        // The row the keys lit is still the one meant, as when the pointer leaves the menu.
        let mut menu = filtered();
        down(&mut menu);
        down(&mut menu);
        cross(&mut menu);
        if leave {
            menu.pointer_with_bar(2.0, 2.0);
        }
        assert_eq!(choose(&mut menu, KeyName::Enter), Some(1), "left {leave}");
    }
}

#[test]
fn enter_with_the_pointer_on_the_bar_chooses_no_row_the_wheel_took_out_of_view() {
    for keys in [0, 2] {
        let mut menu = filtered();
        (0..keys).for_each(|_| down(&mut menu));
        let (x, y) = on_thumb(&menu);
        menu.pointer_with_bar(x, y);
        assert!(menu.scroll_by(300.0));
        assert_eq!(choose(&mut menu, KeyName::Enter), None, "keys {keys}");
    }
}

#[test]
fn a_typed_query_still_chooses_its_first_match_after_the_bar() {
    let mut menu = filtered();
    drag_and_leave(&mut menu, 90.0);
    let typed = menu.filter_key(&KeyName::Char('3'), Mods::default(), Some("3"), false);
    assert_eq!(typed, FilterKey::Edited);
    place(&mut menu, Rect::new(0.0, 0.0, 800.0, 400.0));
    assert_eq!(choose(&mut menu, KeyName::Enter), Some(3));
}

#[test]
fn a_row_an_application_keeps_lit_is_chosen_only_while_it_is_in_view() {
    for key in [KeyName::Enter, KeyName::Space] {
        let mut menu = filtered();
        drag_and_leave(&mut menu, 90.0);
        // As Claude Switch keeps the session last pointed at.
        menu.hover = Some(1);
        assert_eq!(choose(&mut menu, key.clone()), None, "{key:?}");
        menu.scroll_by(-5000.0);
        assert_eq!(choose(&mut menu, key), Some(1));
    }
}

#[test]
fn a_repeat_that_scrolls_the_row_the_keys_lit_away_lets_it_go() {
    let mut menu = filtered();
    let (track, _) = menu.scrollbar().unwrap();
    let _ = menu.bar_press(track.cx(), track.bottom() - 1.0, Instant::now());
    down(&mut menu);
    assert_eq!((menu.hover, menu.scroll()), (Some(0), 0.0));
    let due = menu.bar_deadline().expect("still held");
    assert!(menu.bar_tick(due).scrolled);
    assert_eq!(choose(&mut menu, KeyName::Enter), None);
}

#[test]
fn a_menu_built_again_goes_back_to_where_the_old_one_was() {
    let mut old = tall();
    old.scroll_by(300.0);
    let area = Rect::new(0.0, 0.0, 800.0, 400.0);
    let again = |to: f32| {
        let items = (0..41).map(|i| Item::new(i, format!("Item {i}"))).collect();
        let mut menu = Menu::new(items, 100.0, 40.0, true);
        menu.scroll_to(to);
        menu.hover = Some(1);
        place(&mut menu, area);
        menu
    };
    let menu = again(old.scroll());
    assert_eq!((menu.scroll(), menu.hover), (old.scroll(), Some(1)));
    assert!(!again(1.0e9).scroll_by(100.0), "no further than the end");
    assert_eq!((again(-5.0).scroll(), again(f32::NAN).scroll()), (0.0, 0.0));
}

// ---- a query that changes --------------------------------------------------------------------

const AREA: Rect = Rect::new(0.0, 0.0, 800.0, 400.0);

/// [`filtered`], scrolled down by the thumb or by the wheel.
fn scrolled(drag: bool) -> Menu<u8> {
    let mut menu = filtered();
    if drag {
        drag_and_leave(&mut menu, 90.0);
    } else {
        assert!(menu.scroll_by(300.0));
    }
    assert!(!menu.row_in_view(0));
    menu
}

/// A key that is the filter field's.
fn edit(menu: &mut Menu<u8>, key: KeyName) -> FilterKey {
    let typed = match &key {
        KeyName::Char(c) => Some(c.to_string()),
        _ => None,
    };
    menu.filter_key(&key, Mods::default(), typed.as_deref(), false)
}

#[test]
fn a_changed_query_takes_the_list_to_its_top_and_enter_chooses_the_match_seen_there() {
    // Every way the text changes: a key, the field itself (paste, cut, undo and the edit menu
    // of an application) and the application's own query. All 40 rows match.
    let ways: [fn(&mut Menu<u8>); 3] = [
        |menu| assert_eq!(edit(menu, KeyName::Char('i')), FilterKey::Edited),
        |menu| assert!(menu.filter_field_mut().unwrap().field_mut().insert("item")),
        |menu| menu.set_query("item"),
    ];
    for drag in [true, false] {
        for (n, change) in ways.iter().enumerate() {
            let mut menu = scrolled(drag);
            change(&mut menu);
            place(&mut menu, AREA);
            let what = format!("drag {drag}, way {n}");
            assert_eq!(menu.scroll(), 0.0, "{what}");
            assert!(menu.scrolls() && menu.row_in_view(0), "{what}");
            assert_eq!(choose(&mut menu, KeyName::Enter), Some(0), "{what}");
            // Emptied again it goes to its top again.
            menu.scroll_by(300.0);
            menu.filter_field_mut().unwrap().clear();
            place(&mut menu, AREA);
            assert_eq!(menu.scroll(), 0.0, "{what}, emptied");
        }
    }
}

#[test]
fn a_letter_typed_and_deleted_after_the_bar_lets_enter_choose_the_first_row_again() {
    for drag in [true, false] {
        for frame_between in [true, false] {
            let mut menu = scrolled(drag);
            edit(&mut menu, KeyName::Char('i'));
            if frame_between {
                place(&mut menu, AREA);
            }
            assert_eq!(edit(&mut menu, KeyName::Backspace), FilterKey::Edited);
            place(&mut menu, AREA);
            assert!(menu.query().is_empty() && menu.row_in_view(0));
            assert_eq!(choose(&mut menu, KeyName::Enter), Some(0), "drag {drag}");
        }
    }
}

#[test]
fn a_key_that_does_not_change_the_query_leaves_the_list_where_it_is() {
    let mut menu = filtered();
    edit(&mut menu, KeyName::Char('i'));
    edit(&mut menu, KeyName::Char('t'));
    place(&mut menu, AREA);
    drag_and_leave(&mut menu, 90.0);
    let at = menu.scroll();
    for key in [KeyName::Left, KeyName::Home, KeyName::End, KeyName::Delete] {
        assert_ne!(edit(&mut menu, key.clone()), FilterKey::Edited, "{key:?}");
        place(&mut menu, AREA);
        assert_eq!((menu.scroll(), menu.query()), (at, "it"), "{key:?}");
    }
}

#[test]
fn a_thumb_or_track_held_while_the_query_changes_is_let_go_of_and_its_release_chooses_nothing() {
    for track in [false, true] {
        let mut menu = filtered();
        let (bar, thumb) = menu.scrollbar().unwrap();
        let (x, y) = (
            thumb.cx(),
            if track {
                bar.bottom() - 2.0
            } else {
                thumb.cy()
            },
        );
        let now = Instant::now();
        assert!(menu.bar_press(x, y, now).over);
        let _ = menu.bar_pointer(x, y + 40.0);
        edit(&mut menu, KeyName::Char('i'));
        place(&mut menu, AREA);
        assert_eq!(
            (menu.scroll(), menu.bar_held()),
            (0.0, false),
            "track {track}"
        );
        assert_eq!(menu.bar_deadline(), None);
        assert!(!menu.bar_pointer(x, y + 60.0).scrolled);
        assert_eq!(menu.scroll(), 0.0, "no jump back, track {track}");
        assert!(
            menu.bar_release(x, y + 60.0).over,
            "still the bar's release"
        );
        assert!(!menu.bar_release(x, y + 60.0).over);
    }
}

#[test]
fn a_menu_not_shown_yet_keeps_the_row_or_the_place_it_opens_at_whatever_its_query() {
    let new = || {
        let items = (0..40)
            .map(|i| Item::new(i, format!("Item {i}")).checked(i == 30))
            .collect();
        Menu::new(items, 100.0, 40.0, true).with_filter("Find")
    };
    let fill: [fn(&mut Menu<u8>); 3] = [
        |_| {},
        |menu| menu.set_query("item"),
        |menu| {
            menu.filter_field_mut()
                .unwrap()
                .field_mut()
                .set_text("item")
        },
    ];
    for (n, fill) in fill.iter().enumerate() {
        let mut menu = new();
        fill(&mut menu);
        assert!(menu.highlight(30));
        place(&mut menu, AREA);
        assert!(menu.hover == Some(30) && menu.row_in_view(30), "query {n}");
        // One built again in place of an open one.
        let mut menu = new();
        fill(&mut menu);
        menu.scroll_to(300.0);
        place(&mut menu, AREA);
        assert_eq!(menu.scroll(), 300.0, "query {n}");
    }
}

#[test]
fn a_lit_row_that_a_changed_query_leaves_out_of_view_is_not_the_one_enter_chooses() {
    for lit in [KeyName::Down, KeyName::Up] {
        let mut menu = scrolled(false);
        let k = row_in_the_middle(&menu);
        let r = menu.row_rect(k);
        menu.pointer(r.x + 20.0, r.cy());
        if lit == KeyName::Down {
            // Lit by the keys, and the pointer then left it.
            down(&mut menu);
            menu.pointer(r.x + 20.0, r.cy());
            menu.pointer(2.0, 2.0);
        }
        menu.filter_field_mut().unwrap().field_mut().insert("item");
        place(&mut menu, AREA);
        assert_eq!((menu.scroll(), menu.hover), (0.0, None), "{lit:?}");
        assert_eq!(choose(&mut menu, KeyName::Enter), Some(0), "{lit:?}");
    }
}

#[test]
fn enter_with_a_query_chooses_nothing_after_the_bar_scrolled_the_first_match_away() {
    let mut menu = filtered();
    menu.set_query("item");
    place(&mut menu, AREA);
    drag_and_leave(&mut menu, 90.0);
    assert!(!menu.row_in_view(0));
    assert_eq!(choose(&mut menu, KeyName::Enter), None);
}

#[test]
fn after_end_hold_or_vanished_bar_moves_stay_the_bars_and_light_no_row() {
    // 1. After `end_hold` from a query change (list still scrolls).
    let mut menu = filtered();
    let (x, y) = on_thumb(&menu);
    assert!(menu.bar_press(x, y, Instant::now()).over);
    assert!(menu.bar_pointer(x, y + 40.0).scrolled);
    edit(&mut menu, KeyName::Char('i'));
    place(&mut menu, AREA);
    let r = menu.row_rect(2);
    assert!(
        menu.bar_pointer(r.x + 20.0, r.cy()).over,
        "after end_hold the press is still the bar's"
    );
    assert!(!menu.pointer_with_bar(r.x + 20.0, r.cy()));
    assert_eq!(menu.hover, None, "no row lights before release");
    assert!(menu.bar_release(r.x + 20.0, r.cy()).over);

    // 2. When the bar vanishes mid-drag (query narrows to 1 row).
    let mut menu = filtered();
    let (x, y) = on_thumb(&menu);
    assert!(menu.bar_press(x, y, Instant::now()).over);
    menu.filter_field_mut()
        .unwrap()
        .field_mut()
        .set_text("Item 39");
    place(&mut menu, AREA);
    assert!(menu.scrollbar().is_none());
    let r = menu.row_rect(39);
    assert!(
        menu.bar_pointer(r.x + 20.0, r.cy()).over,
        "vanished bar still owns the press"
    );
    assert!(!menu.pointer_with_bar(r.x + 20.0, r.cy()));
    assert_eq!(menu.hover, None, "no row lights after bar vanished");
    assert!(menu.bar_release(r.x + 20.0, r.cy()).over);
}

#[test]
fn pasting_through_filter_field_mut_with_a_lit_row_then_enter_before_place_chooses_no_unseen_row() {
    let mut menu = scrolled(false);
    let k = row_in_the_middle(&menu);
    let r = menu.row_rect(k);
    menu.pointer(r.x + 20.0, r.cy());
    assert_eq!(menu.hover, Some(k));
    assert!(menu.filter_field_mut().unwrap().field_mut().insert("item"));
    // No `place` before Enter: row `k` is now out of view at the top, so Enter must not choose it.
    assert_eq!(choose(&mut menu, KeyName::Enter), Some(0));
}

#[test]
fn row_after_bar_skips_a_disabled_chosen_row_and_handles_a_very_short_window() {
    // 1. Disabled chosen row in view: arrow keys pick an enabled row in view, not an end.
    let items = (0..40)
        .map(|i| {
            Item::new(i, format!("Item {i}"))
                .checked(i == 12)
                .enabled(i != 12)
        })
        .collect();
    let mut menu = Menu::new(items, 100.0, 40.0, true);
    place(&mut menu, AREA);
    let (x, y) = on_thumb(&menu);
    assert!(menu.bar_press(x, y, Instant::now()).over);
    assert!(menu.bar_pointer(x, y + 60.0).scrolled);
    assert!(menu.bar_release(x, y + 60.0).over);
    // Scroll so the disabled checked row 12 is in view.
    let delta = menu.row_rect(12).y - menu.option_viewport().y - 32.0;
    menu.scroll_by(delta);
    assert!(menu.row_in_view(12));
    assert_eq!(menu.hover, None);
    menu.step_options(true);
    let lit = menu.hover.expect("an enabled row in view is lit");
    assert_ne!(lit, 0, "did not jump to the start");
    assert_ne!(lit, 12, "did not light the disabled row");
    assert!(menu.row_in_view(lit));

    // 2. Very short window where no row starts at or below `top` with its middle in view.
    let items = (0..40).map(|i| Item::new(i, format!("Item {i}"))).collect();
    let mut menu = Menu::new(items, 100.0, 40.0, true);
    place(&mut menu, Rect::new(0.0, 0.0, 800.0, 50.0));
    let (x, y) = on_thumb(&menu);
    assert!(menu.bar_press(x, y, Instant::now()).over);
    assert!(menu.bar_release(x, y).over);
    // Scroll to the middle, offset by half a row so the visible row starts above `top`.
    menu.scroll_by(320.0 + 16.0);
    assert_eq!(menu.hover, None);
    menu.step_options(true);
    let lit = menu.hover.expect("a visible row is lit");
    assert!(lit > 0 && lit < 39, "stayed near scroll (got {lit})");
}

#[test]
fn scroll_to_infinity_then_changed_query_gives_finite_places() {
    for grouped in [false, true] {
        let items = (0..40).map(|i| Item::new(i, format!("Item {i}"))).collect();
        let mut menu = Menu::new(items, 100.0, 40.0, true).with_filter("Find");
        if grouped {
            menu.set_option_groups(vec![(0, Some("All".into()))]);
        }
        place(&mut menu, AREA);
        menu.scroll_to(f32::INFINITY);
        menu.set_query("item");
        assert_eq!(menu.scroll(), 0.0, "grouped {grouped}, before place");
        assert!(
            menu.row_rect(0).y.is_finite(),
            "row 0 finite before place (grouped {grouped})"
        );
        place(&mut menu, AREA);
        assert_eq!(menu.scroll(), 0.0, "grouped {grouped}, after place");
        assert!(
            menu.row_rect(0).y.is_finite(),
            "row 0 finite after place (grouped {grouped})"
        );
    }
}

#[test]
fn a_plain_pointer_move_while_the_bar_is_held_is_the_bars() {
    let mut menu = tall();
    let (x, y) = on_thumb(&menu);
    let row = menu.rect().x + 20.0;
    assert!(menu.bar_press(x, y, Instant::now()).over);
    assert!(menu.pointer(row, y + 50.0));
    assert!(menu.scroll() > 0.0 && menu.hover.is_none());
    assert!(menu.route_pointer(-50.0, y + 60.0).over);
    assert!(menu.route_pointer(f32::NAN, y).over);
    assert!(menu.bar_release(row, y + 50.0).over);
    assert!(menu.pointer(row, y + 50.0));
    assert!(menu.hover.is_some());
}

#[test]
fn in_a_menu_lower_than_a_row_the_row_that_fills_it_is_the_one_in_view() {
    let mut menu = tall();
    place(&mut menu, Rect::new(0.0, 0.0, 800.0, 24.0));
    assert!(menu.rect().h > 0.0 && menu.rect().h < menu.row_rect(0).h);
    for by in 0..200 {
        menu.scroll_by(if by == 0 { 0.0 } else { 7.0 });
        assert!(
            (0..40).any(|i| menu.row_in_view(i)),
            "a row can be chosen at {}",
            menu.scroll()
        );
    }
}

#[test]
fn enter_right_after_a_paste_goes_by_the_places_the_new_query_gives_the_rows() {
    // The first match was far down, and is the only row there is now.
    let mut menu = filtered();
    assert!(menu.filter_field_mut().unwrap().field_mut().insert("39"));
    assert_eq!(choose(&mut menu, KeyName::Enter), Some(39));
    // A lit row that the query brings nearer stays lit and is the one chosen.
    let mut menu = scrolled(false);
    let r = menu.row_rect(29);
    menu.scroll_by(r.y - menu.rect().cy());
    let r = menu.row_rect(29);
    menu.pointer(r.x + 20.0, r.cy());
    assert_eq!(menu.hover, Some(29));
    assert!(menu.filter_field_mut().unwrap().field_mut().insert("9"));
    assert_eq!(choose(&mut menu, KeyName::Enter), Some(29));
}
