//! Tests of the mouse on a cascade's scrollbars, by the calls an application makes.

use super::*;
use crate::gfx::{Gfx, Painter, Rect};
use crate::keys::{KeyName, Mods};
use crate::menu::Item;
use crate::submenu::{ChildrenWanted, MarkedNode, Node, Outcome, aims_at};
use mdshared_text::Bitmap;

const AREA: Rect = Rect::new(0.0, 0.0, 800.0, 600.0);

fn place(c: &mut Cascade<u8>, area: Rect) {
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    c.place_in(&mut p, area);
}

fn tall_cascade() -> Cascade<u8> {
    let many: Vec<Node<u8>> = (0..40)
        .map(|i| Item::new(i, format!("Item {i}")).into())
        .collect();
    let mut c = Cascade::at(many, 100.0, 100.0);
    place(&mut c, AREA);
    c
}

#[test]
fn the_thumb_is_dragged_and_a_press_on_the_bar_is_not_a_click() {
    let mut c = tall_cascade();
    let (_, thumb) = c.menu(0).unwrap().scrollbar().expect("40 rows scroll");
    let (x, y) = (thumb.cx(), thumb.cy());
    assert!(c.bar_press(x, y, Instant::now()).over);
    // The drag goes on off the bar and out of the menu, and no row is lit meanwhile.
    let out = c.bar_pointer(x + 300.0, y + 80.0);
    assert!(out.over && out.scrolled);
    assert!(c.menu(0).unwrap().scroll() > 0.0);
    assert!(c.bar_release(x + 300.0, y + 80.0).over);
    assert!(!c.menu(0).unwrap().bar_held());
    // A press on a row is the application's.
    let r = c.menu(0).unwrap().rect();
    assert!(!c.bar_press(r.x + 20.0, r.cy(), Instant::now()).over);
}

#[test]
fn the_track_pages_and_repeats_while_held() {
    let mut c = tall_cascade();
    let (track, _) = c.menu(0).unwrap().scrollbar().unwrap();
    let now = Instant::now();
    let (x, y) = (track.cx(), track.bottom() - 3.0);
    assert!(c.bar_press(x, y, now).scrolled);
    let first = c.menu(0).unwrap().scroll();
    assert!(first > 0.0);
    let due = c.bar_deadline().expect("a held track repeats");
    assert!(c.bar_tick(due).scrolled);
    assert!(c.menu(0).unwrap().scroll() > first);
    assert!(c.bar_release(x, y).over);
    assert!(c.bar_deadline().is_none());
}

#[test]
fn losing_the_mouse_ends_a_thumb_drag_in_the_cascade() {
    let mut c = tall_cascade();
    let (_, thumb) = c.menu(0).unwrap().scrollbar().unwrap();
    let (x, y) = (thumb.cx(), thumb.cy());
    assert!(c.bar_press(x, y, Instant::now()).over);
    let _ = c.bar_pointer(x, y + 40.0);
    let at = c.menu(0).unwrap().scroll();
    assert!(c.bar_cancel());
    assert!(!c.bar_pointer(x + 200.0, y + 120.0).scrolled);
    assert_eq!(c.menu(0).unwrap().scroll(), at);
    assert!(
        !c.bar_release(x, y).over,
        "the late release is not the bar's"
    );
    assert!(!c.bar_cancel());
}

/// Forty rows, each with a submenu of as many.
fn nested() -> Cascade<u8> {
    let rows = |from: u8| (0..40).map(move |i| Node::new(Item::new(from + i, format!("Row {i}"))));
    let nodes = (0..40)
        .map(|i| Node::submenu(Item::new(i, format!("Item {i}")), rows(100).collect()))
        .collect();
    let mut c = Cascade::at(nodes, 100.0, 100.0);
    place(&mut c, AREA);
    c
}

fn on(c: &Cascade<u8>, level: usize, row: usize) -> (f32, f32) {
    let r = c.menu(level).unwrap().row_rect(row);
    (r.x + 20.0, r.cy())
}

fn thumb(c: &Cascade<u8>, level: usize) -> (f32, f32) {
    let (_, thumb) = c.menu(level).unwrap().scrollbar().expect("it scrolls");
    (thumb.cx(), thumb.cy())
}

fn hover(c: &Cascade<u8>, level: usize) -> Option<usize> {
    c.menu(level).unwrap().hover
}

#[test]
fn a_submenu_that_waited_to_open_does_not_open_while_the_pointer_is_on_the_bar() {
    let mut c = nested();
    let now = Instant::now();
    let (x, y) = on(&c, 0, 1);
    assert!(c.pointer_with_bar(x, y, now));
    let due = c.deadline().expect("the submenu waits");
    let (x, y) = thumb(&c, 0);
    assert!(c.pointer_with_bar(x, y, now), "the lit row goes out");
    assert_eq!(hover(&c, 0), None);
    assert_eq!(c.deadline(), None);
    assert!(!c.tick(due));
    assert_eq!(c.depth(), 1);
    // Nor during the drag, and Enter chooses nothing the pointer left behind.
    assert!(c.bar_press(x, y, now).over);
    assert!(c.pointer_with_bar(x - 60.0, y + 90.0, now));
    assert_eq!(c.deadline(), None);
    assert_eq!(c.key(&KeyName::Enter), Outcome::Nothing);
}

#[test]
fn an_open_submenu_stays_open_and_its_row_lit_while_its_parents_thumb_is_dragged() {
    let mut c = nested();
    let now = Instant::now();
    let (x, y) = on(&c, 0, 1);
    assert_eq!(c.click(x, y), Outcome::Changed);
    place(&mut c, AREA);
    let (x, y) = thumb(&c, 0);
    let _ = c.pointer_with_bar(x, y, now);
    assert!(c.bar_press(x, y, now).over);
    assert!(c.pointer_with_bar(x, y + 60.0, now));
    place(&mut c, AREA);
    assert!(c.menu(0).unwrap().scroll() > 0.0);
    assert_eq!((c.depth(), hover(&c, 0)), (2, Some(1)));
    assert_eq!(c.deadline(), None, "it does not wait to close either");
    assert!(c.bar_release(x, y + 60.0).over);
    // The submenu has a bar of its own.
    let (x, y) = thumb(&c, 1);
    assert!(c.bar_press(x, y, now).over);
    assert!(c.bar_pointer(x, y + 60.0).scrolled);
    assert!(c.menu(1).unwrap().scroll() > 0.0);
}

#[test]
fn the_release_of_a_bar_press_is_never_a_click_even_when_its_menu_closed() {
    let mut c = nested();
    let now = Instant::now();
    let (x, y) = on(&c, 0, 1);
    c.click(x, y);
    place(&mut c, AREA);
    let (x, y) = thumb(&c, 1);
    assert!(c.bar_press(x, y, now).over);
    assert_eq!(c.key(&KeyName::Escape), Outcome::Changed);
    assert_eq!(c.depth(), 1);
    // The button is still down: no row lights, and the release is the bar's.
    let (x, y) = on(&c, 0, 3);
    let out = c.bar_pointer(x, y);
    assert!(out.over && c.bar_held());
    assert!(c.bar_release(x, y).over);
    assert!(!c.bar_held());
    assert!(!c.bar_release(x, y).over);
    assert!(!c.bar_pointer(x, y).over);
}

#[test]
fn rows_that_arrive_during_a_drag_neither_end_it_nor_jump() {
    let many = |from: u8, n: u8| -> Vec<MarkedNode<u8>> {
        (0..n)
            .map(|i| Node::new(Item::new(from + i, format!("Row {i}"))).into())
            .collect()
    };
    let mut c = Cascade::new_marked(
        vec![MarkedNode::lazy(Item::new(1, "Models"), "Loading")],
        Rect::new(100.0, 100.0, 0.0, 0.0),
    );
    place(&mut c, AREA);
    let (x, y) = on(&c, 0, 0);
    c.click(x, y);
    let wanted: Vec<ChildrenWanted<u8>> = c.take_wanted();
    assert_eq!(wanted.len(), 1);
    c.set_children(&[0], many(10, 60));
    place(&mut c, AREA);
    let now = Instant::now();
    let (x, y) = thumb(&c, 1);
    assert!(c.bar_press(x, y, now).over);
    assert!(c.bar_pointer(x, y + 80.0).scrolled);
    let at = c.menu(1).unwrap().scroll();
    c.set_children(&[0], many(10, 70));
    // Before the next frame, as after it, the thumb is still held where it was.
    assert!(c.menu(1).unwrap().bar_held());
    assert_eq!(c.menu(1).unwrap().scroll(), at);
    place(&mut c, AREA);
    assert_eq!(c.menu(1).unwrap().scroll(), at);
    assert!(c.bar_pointer(x, y + 120.0).scrolled);
    assert!(c.menu(1).unwrap().scroll() > at);
    assert!(c.bar_release(x, y + 120.0).over);
}

#[test]
fn a_held_track_wakes_the_cascades_own_deadline_and_tick() {
    let mut c = tall_cascade();
    let (track, _) = c.menu(0).unwrap().scrollbar().unwrap();
    let now = Instant::now();
    let (x, y) = (track.cx(), track.bottom() - 3.0);
    assert!(c.bar_press(x, y, now).scrolled);
    let first = c.menu(0).unwrap().scroll();
    let due = c.deadline().expect("the repeat");
    assert!(due > now && !c.tick(now));
    assert!(c.tick(due));
    assert!(c.menu(0).unwrap().scroll() > first);
    // To the end, and then nothing wakes any more, the button still down.
    for _ in 0..100 {
        let Some(due) = c.deadline() else { break };
        c.tick(due);
    }
    assert_eq!(c.deadline(), None);
    assert!(c.bar_held());
}

#[test]
fn a_press_elsewhere_ends_a_hold_whose_release_never_came() {
    let mut c = nested();
    let now = Instant::now();
    let (x, y) = on(&c, 0, 1);
    c.click(x, y);
    place(&mut c, AREA);
    let (x, y) = thumb(&c, 1);
    assert!(c.bar_press(x, y, now).over);
    let (x, y) = on(&c, 0, 4);
    assert!(!c.bar_press(x, y, now).over);
    assert!(!c.menu(1).unwrap().bar_held() && !c.bar_held());
    assert!(!c.bar_release(x, y).over);
}

#[test]
fn letting_go_ends_the_drag_and_a_point_that_is_not_a_number_does_no_harm() {
    let mut c = tall_cascade();
    assert!(!c.let_go());
    let now = Instant::now();
    let (x, y) = thumb(&c, 0);
    assert!(!c.bar_press(f32::NAN, y, now).over);
    assert!(c.bar_press(x, y, now).over);
    let _ = c.bar_pointer(f32::NAN, f32::INFINITY);
    assert!(c.bar_held());
    assert!(c.let_go());
    assert!(!c.let_go());
    assert!(c.bar_press(x, y, now).over);
    assert!(c.bar_release(f32::NAN, f32::NAN).over);
    assert!(!c.menu(0).unwrap().bar_held());
}

#[test]
fn enter_after_the_bar_of_a_filtered_cascade_chooses_only_a_row_lit_again() {
    let many: Vec<Node<u8>> = (0..40)
        .map(|i| Item::new(i, format!("Item {i}")).into())
        .collect();
    let mut c = Cascade::at(many, 100.0, 100.0).root_filter("Find");
    place(&mut c, AREA);
    let (x, y) = thumb(&c, 0);
    assert!(c.bar_press(x, y, Instant::now()).over);
    assert!(c.bar_pointer(x, y + 90.0).scrolled);
    assert!(c.bar_release(x, y + 90.0).over);
    c.pointer_with_bar(2.0, 2.0, Instant::now());
    assert_eq!(c.key(&KeyName::Enter), Outcome::Nothing);
    // One the application keeps lit out of view neither, and its menu stays.
    c.menu_mut(0).unwrap().hover = Some(1);
    assert_eq!(c.key(&KeyName::Enter), Outcome::Nothing);
    assert_eq!(c.key(&KeyName::Space), Outcome::Nothing);
    let row = (0..40)
        .find(|&i| c.menu(0).unwrap().row_rect(i).y > 300.0)
        .unwrap();
    let (x, y) = on(&c, 0, row);
    c.pointer_with_bar(x, y, Instant::now());
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(row as u8));
}

#[test]
fn a_pointer_that_only_crosses_the_bar_of_a_filtered_cascade_leaves_enter_as_it_was() {
    let many: Vec<Node<u8>> = (0..40)
        .map(|i| Item::new(i, format!("Item {i}")).into())
        .collect();
    let mut c = Cascade::at(many, 100.0, 100.0).root_filter("Find");
    place(&mut c, AREA);
    let (x, y) = thumb(&c, 0);
    c.pointer_with_bar(x, y, Instant::now());
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(0));
}

#[test]
fn enter_goes_into_an_open_submenu_whose_row_the_bar_scrolled_away() {
    let mut c = nested().root_filter("Find");
    place(&mut c, AREA);
    let (x, y) = on(&c, 0, 2);
    let now = Instant::now();
    c.pointer_with_bar(x, y, now);
    let due = c.deadline().expect("the submenu waits");
    assert!(c.tick(due));
    place(&mut c, AREA);
    let (x, y) = thumb(&c, 0);
    assert!(c.bar_press(x, y, now).over);
    assert!(c.bar_pointer(x, y + 90.0).scrolled);
    assert!(c.bar_release(x, y + 90.0).over);
    place(&mut c, AREA);
    assert_eq!((c.path(), c.focus()), (&[2][..], 0));
    assert_eq!(c.key(&KeyName::Enter), Outcome::Changed);
    assert_eq!((c.path(), c.focus()), (&[2][..], 1));
}

#[test]
fn a_query_typed_while_a_cascades_thumb_is_held_takes_the_list_to_its_top() {
    let many: Vec<Node<u8>> = (0..40)
        .map(|i| Item::new(i, format!("Item {i}")).into())
        .collect();
    let mut c = Cascade::at(many, 100.0, 100.0).root_filter("Find");
    place(&mut c, AREA);
    let (x, y) = thumb(&c, 0);
    assert!(c.bar_press(x, y, Instant::now()).over);
    assert!(c.bar_pointer(x, y + 90.0).scrolled);
    let typed = c.key_typed(&KeyName::Char('i'), Mods::default(), Some("i"), false);
    assert_eq!(typed, Outcome::Changed);
    place(&mut c, AREA);
    assert_eq!(c.menu(0).unwrap().scroll(), 0.0);
    assert!(!c.bar_pointer(x, y + 100.0).scrolled);
    assert!(c.bar_release(x, y + 100.0).over, "not a click on a row");
    assert_eq!(c.menu(0).unwrap().scroll(), 0.0);
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(0));
}

#[test]
fn using_a_parents_bar_clears_a_child_row_and_takes_the_keys() {
    let mut c = nested();
    let now = Instant::now();
    // Open the submenu of row 0 in the parent menu.
    let (x, y) = on(&c, 0, 0);
    c.click(x, y);
    place(&mut c, AREA);
    // Hover row 2 in the child submenu: child is lit and focused.
    let (cx, cy) = on(&c, 1, 2);
    assert!(c.pointer_with_bar(cx, cy, now));
    assert_eq!(c.menu(1).unwrap().hover, Some(2));
    assert_eq!(c.focus(), 1);
    // Now move onto and drag the parent menu's scrollbar.
    let (bx, by) = thumb(&c, 0);
    assert!(c.bar_press(bx, by, now).over);
    assert!(c.bar_pointer(bx, by + 60.0).scrolled);
    assert_eq!(
        c.menu(1).unwrap().hover,
        None,
        "child row light was cleared"
    );
    assert_eq!(c.focus(), 0, "focus moved back to the parent");
    // Pressing Enter must NOT execute the previously hovered child row 102!
    assert_ne!(c.key(&KeyName::Enter), Outcome::Chosen(102));
    assert!(c.bar_release(bx, by + 60.0).over);
}

#[test]
fn the_aim_at_a_submenu_starts_from_the_bar_the_pointer_was_last_on() {
    let mut c = nested();
    let now = Instant::now();
    let (x, y) = on(&c, 0, 0);
    c.click(x, y);
    place(&mut c, AREA);
    // The pointer rests at the left end of the first row, whose submenu is open.
    let menu = c.menu(0).unwrap();
    let (r0, right) = (menu.row_rect(0), menu.rect().right());
    c.pointer_with_bar(r0.x + 8.0, r0.cy(), now);
    // Onto the bar, half way down, and back to the left: away from the submenu, though seen from
    // the first row the point is on the way to it.
    let (track, _) = c.menu(0).unwrap().scrollbar().unwrap();
    let (tx, ty) = (right - 40.0, track.cy());
    assert!(aims_at(
        (r0.x + 8.0, r0.cy()),
        (tx, ty),
        c.menu(1).unwrap().rect()
    ));
    assert!(c.bar_pointer(track.cx(), ty).over);
    c.pointer_with_bar(tx, ty, now);
    let under = (0..40).find(|&i| c.menu(0).unwrap().row_rect(i).contains(tx, ty));
    assert!(under.is_some_and(|row| row > 0));
    assert_eq!(c.menu(0).unwrap().hover, under);
}

#[test]
fn the_plain_calls_of_a_cascade_light_nothing_while_a_bar_is_held() {
    let mut c = nested();
    let now = Instant::now();
    let (x, y) = thumb(&c, 0);
    assert!(c.bar_press(x, y, now).over);
    let (rx, _) = on(&c, 0, 3);
    // An application that kept `pointer` or `route_pointer` for its moves: the thumb follows.
    assert!(c.pointer(rx, y + 30.0, now));
    let first = c.menu(0).unwrap().scroll();
    assert!(first > 0.0);
    let out = c.route_pointer(rx, y + 60.0, now);
    assert!(out.over && out.changed && c.menu(0).unwrap().scroll() > first);
    assert_eq!(c.menu(0).unwrap().hover, None);
    assert_eq!(c.deadline(), None, "no submenu waits to open");
    assert!(c.route_pointer(f32::NAN, 0.0, now).over);
    assert!(c.bar_release(rx, y + 60.0).over);
    assert!(c.pointer(rx, y + 60.0, now));
    assert!(c.menu(0).unwrap().hover.is_some());
}

#[test]
fn enter_in_a_cascade_brings_a_row_the_wheel_took_out_of_view_back_before_it_chooses_it() {
    let mut c = tall_cascade();
    assert_eq!(c.key(&KeyName::Down), Outcome::Changed);
    place(&mut c, AREA);
    let r = c.menu(0).unwrap().rect();
    assert!(c.wheel(r.cx(), r.cy(), 400.0));
    assert_eq!(c.key(&KeyName::Enter), Outcome::Changed);
    place(&mut c, AREA);
    let (menu, row) = (c.menu(0).unwrap(), c.menu(0).unwrap().row_rect(0));
    assert!(row.y >= menu.rect().y, "it shows");
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(0));
}

#[test]
fn a_bar_two_menus_up_keeps_the_open_path_lit_in_the_menu_between() {
    let leaf = |i: u8| Node::new(Item::new(200 + i, format!("Leaf {i}")));
    let middle = |i: u8| {
        Node::submenu(
            Item::new(100 + i, format!("Row {i}")),
            (0..3).map(leaf).collect(),
        )
    };
    let nodes = (0..40)
        .map(|i| {
            Node::submenu(
                Item::new(i, format!("Item {i}")),
                (0..5).map(middle).collect(),
            )
        })
        .collect();
    let mut c = Cascade::at(nodes, 100.0, 100.0);
    place(&mut c, AREA);
    let now = Instant::now();
    for level in 0..2 {
        let (x, y) = on(&c, level, 1);
        c.click(x, y);
        place(&mut c, AREA);
    }
    assert!(c.menu(2).is_some());
    // On the way to the first menu's bar the pointer crosses another row of the second.
    let (x, y) = on(&c, 1, 3);
    c.pointer_with_bar(x, y, now);
    let (x, y) = thumb(&c, 0);
    c.pointer_with_bar(x, y, now);
    assert!(c.menu(2).is_some(), "what waited to close stays open");
    assert_eq!((hover(&c, 0), hover(&c, 1)), (Some(1), Some(1)));
}
