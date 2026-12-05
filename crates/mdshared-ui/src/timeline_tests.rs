//! Tests of the timeline strip: the arithmetic of its layout, the hit tests, the click, the pan
//! and the paging, the keys, the points changing, the motion, the drawing by pixels and the
//! accessibility nodes. Nothing here asserts a text's width: pixels are sampled only where no
//! text or tile can reach (the line's row between the halos, a column's side at the height of
//! the gap between the marker and the title, the ring and halo bands).
//!
//! The sheet: `cargo test -p mdshared-ui timeline_sheet -- --ignored` writes PNGs.

use super::*;
use crate::anim::{Animator, Clock, ManualClock};
use crate::dnd;
use crate::gfx::{Face, Gfx, Painter, Rgb};
use crate::theme::{DARK, LIGHT, Palette};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;

fn pts(n: u32) -> Vec<Point<u32>> {
    (0..n)
        .map(|i| Point::new(i, format!("{} Dec", i + 1), format!("Session {i}")))
        .collect()
}

/// The area whose strip is `strip_w` wide, at the origin.
fn area_of(strip_w: f32) -> Rect {
    Rect::new(
        0.0,
        0.0,
        strip_w + 2.0 * (icon_button::SIZE + BUTTON_GAP),
        HEIGHT,
    )
}

/// A timeline of `n` points whose strip is `strip_w` wide, laid out at the origin once.
fn setup(n: u32, strip_w: f32) -> (Timeline<u32>, Layout, Rect) {
    let mut tl = Timeline::new();
    tl.set_points(pts(n));
    let area = area_of(strip_w);
    let layout = tl.layout(area);
    (tl, layout, area)
}

/// A key as the application passes it, with a fresh layout.
fn press_key(tl: &mut Timeline<u32>, a: Rect, k: KeyName) -> Outcome {
    let l = tl.layout(a);
    tl.key(&l, k, NONE)
}

/// Where the pointer is to be put to be over column `i`, at the height between the marker and
/// the title, where no text is.
fn over(l: &Layout, i: usize) -> (f32, f32) {
    let c = l.parts(i).column;
    (c.cx(), c.y + 47.0)
}

fn whole(l: &Layout, i: usize) -> bool {
    let c = l.parts(i).column;
    c.x >= l.strip.x - 0.01 && c.right() <= l.strip.right() + 0.01
}

fn offset(tl: &Timeline<u32>) -> f32 {
    tl.scroll_area().offset().0 as f32
}

const NONE: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: false,
    control: false,
};

// ---- the layout --------------------------------------------------------------------------------

#[test]
fn six_columns_of_the_least_width_need_a_strip_of_780() {
    assert_eq!(
        Timeline::<u32>::width_for(6),
        6.0 * 118.0 + 2.0 * (32.0 + 4.0)
    );
    assert_eq!(Timeline::<u32>::width_for(6), 780.0);
    assert_eq!(Timeline::<u32>::width_for(0), 72.0);
}

#[test]
fn a_column_is_the_strip_divided_among_the_points_but_not_narrower_than_118() {
    let (_, l, _) = setup(3, 708.0);
    assert_eq!(l.column_w, 236.0);
    let (_, l, _) = setup(6, 708.0);
    assert_eq!(l.column_w, 118.0);
    let (_, l, _) = setup(20, 708.0);
    assert_eq!(l.column_w, 118.0);
    let (_, l, _) = setup(1, 400.0);
    assert_eq!(l.column_w, 400.0);
    assert_eq!(l.strip.w, 400.0);
}

#[test]
fn the_buttons_sit_outside_the_strip_at_its_two_ends_centred_on_the_columns() {
    let (_, l, a) = setup(6, 708.0);
    assert_eq!(l.earlier.x, a.x);
    assert_eq!(l.later.right(), a.right());
    assert_eq!(l.strip.x, a.x + 36.0);
    assert_eq!(l.strip.right(), a.right() - 36.0);
    assert_eq!(l.strip.h, HEIGHT);
    assert_eq!(l.earlier.cy(), l.strip.cy());
    assert_eq!(l.later.cy(), l.strip.cy());
    assert_eq!(l.earlier.w, icon_button::SIZE);
}

#[test]
fn the_parts_of_a_column_follow_the_mockups_measures_and_stay_inside_it() {
    let (_, l, _) = setup(6, 708.0);
    let p = l.parts(2);
    assert_eq!(p.column, Rect::new(36.0 + 2.0 * 118.0, 0.0, 118.0, 94.0));
    assert_eq!(p.marker.w, MARKER);
    assert_eq!(p.marker.h, MARKER);
    assert_eq!(p.marker.cx(), p.column.cx());
    // The line's centre is 35 below the column's top: 4 + 18 + 2 + 11.
    assert_eq!(p.marker.cy() - p.column.y, 35.0);
    assert_eq!(
        p.title.w, 110.0,
        "the column less 4 px each side, under TITLE_MAX"
    );
    assert!(p.title.w <= TITLE_MAX);
    assert_eq!(p.chip.h, CHIP_H);
    assert_eq!(p.chip.bottom() + 6.0, p.column.bottom());
    for r in [p.date, p.marker, p.title, p.chip] {
        assert!(r.x >= p.column.x && r.right() <= p.column.right() && r.y >= p.column.y);
        assert!(r.bottom() <= p.column.bottom());
    }
    assert!(p.date.bottom() <= p.marker.y && p.marker.bottom() <= p.title.y);
    assert!(p.title.bottom() <= p.chip.y);
}

#[test]
fn six_points_fit_at_780_and_at_816_so_neither_button_can_move() {
    for w in [780.0, 816.0] {
        let mut tl = Timeline::new();
        tl.set_points(pts(6));
        let l = tl.layout(Rect::new(0.0, 0.0, w, HEIGHT));
        assert_eq!(l.max_offset, 0.0, "{w}");
        assert!(!l.can_earlier && !l.can_later, "{w}");
        assert_eq!(l.visible(), 0..6);
        assert!((0..6).all(|i| whole(&l, i)));
    }
    let mut tl = Timeline::new();
    tl.set_points(pts(7));
    let l = tl.layout(Rect::new(0.0, 0.0, 780.0, HEIGHT));
    assert!(l.max_offset > 0.0);
}

#[test]
fn twenty_points_open_at_the_newest_end() {
    let (tl, l, _) = setup(20, 600.0);
    assert_eq!(l.max_offset, 20.0 * 118.0 - 600.0);
    assert_eq!(l.offset, l.max_offset);
    assert!(l.can_earlier);
    assert!(!l.can_later);
    assert!(whole(&l, 19));
    assert_eq!(tl.selected(), None);
}

#[test]
fn the_newest_end_is_shown_once_and_a_pan_survives_a_relayout_at_the_same_width() {
    let (mut tl, l, a) = setup(20, 600.0);
    let (x, y) = over(&l, 17);
    tl.press(&l, x, y);
    assert_eq!(tl.move_to(&l, x + 100.0, y), Outcome::Scrolled);
    let l2 = tl.layout(a);
    tl.release(&l2, x + 100.0, y);
    let panned = offset(&tl);
    assert!((panned - (l.max_offset - 100.0)).abs() < 0.01);
    assert_eq!(
        tl.layout(a).offset,
        panned,
        "a relayout does not scroll back to the end"
    );
    // Empty, then filled again: the newest end once more.
    tl.set_points(Vec::new());
    tl.layout(a);
    tl.set_points(pts(20));
    let l3 = tl.layout(a);
    assert_eq!(l3.offset, l3.max_offset);
}

#[test]
fn a_narrower_strip_keeps_the_selected_point_in_view() {
    let (mut tl, _, _) = setup(20, 600.0);
    assert!(tl.select_key(&10));
    let l = tl.layout(area_of(300.0));
    assert_eq!(tl.selected_key(), Some(&10));
    assert!(whole(&l, 10));
    let l = tl.layout(area_of(900.0));
    assert!(whole(&l, 10));
}

#[test]
fn a_selection_made_before_the_first_layout_is_revealed_by_it() {
    let mut tl = Timeline::new();
    tl.set_points(pts(20));
    assert!(tl.select_key(&2));
    let l = tl.layout(area_of(600.0));
    assert!(
        whole(&l, 2),
        "the first layout scrolls to the newest, then to the selection"
    );
}

// ---- hit testing -------------------------------------------------------------------------------

#[test]
fn a_point_of_the_strip_is_the_column_under_it_the_buttons_or_nothing() {
    let (tl, l, _) = setup(3, 708.0);
    assert_eq!(tl.hit(&l, 36.0 + 10.0, 40.0), Hit::Point(0));
    assert_eq!(tl.hit(&l, 36.0 + 236.0 + 10.0, 40.0), Hit::Point(1));
    assert_eq!(tl.hit(&l, 36.0 + 708.0 - 1.0, 40.0), Hit::Point(2));
    assert_eq!(tl.hit(&l, 10.0, 47.0), Hit::Earlier);
    assert_eq!(tl.hit(&l, l.later.x + 5.0, 47.0), Hit::Later);
    assert_eq!(tl.hit(&l, 100.0, HEIGHT + 1.0), Hit::Nothing);
    assert_eq!(tl.hit(&l, 100.0, -1.0), Hit::Nothing);
    assert_eq!(tl.hit(&l, f32::NAN, 40.0), Hit::Nothing);
    assert_eq!(tl.hit(&l, 100.0, f32::INFINITY), Hit::Nothing);
}

#[test]
fn a_hit_takes_the_scroll_into_account() {
    let (tl, l, _) = setup(20, 600.0);
    let (x, y) = over(&l, 19);
    assert_eq!(tl.hit(&l, x, y), Hit::Point(19));
    let first = ((l.offset + 1.0) / 118.0) as usize;
    assert_eq!(tl.hit(&l, l.strip.x + 1.0, 40.0), Hit::Point(first));
}

#[test]
fn with_no_points_the_strip_is_bare() {
    let (tl, l, _) = setup(0, 708.0);
    assert_eq!(tl.hit(&l, 300.0, 40.0), Hit::Strip);
    assert_eq!(l.visible(), 0..0);
}

#[test]
fn hovering_a_disabled_button_or_the_bare_strip_is_not_hovering() {
    let (mut tl, l, _) = setup(20, 600.0);
    assert!(!l.can_later);
    assert!(!tl.hover(&l, l.later.cx(), l.later.cy()));
    assert_eq!(tl.hovered(), Hit::Nothing);
    assert!(tl.hover(&l, l.earlier.cx(), l.earlier.cy()));
    assert_eq!(tl.hovered(), Hit::Earlier);
    assert!(
        !tl.hover(&l, l.earlier.cx(), l.earlier.cy()),
        "no change, no redraw"
    );
    let (x, y) = over(&l, 18);
    assert!(tl.hover(&l, x, y));
    assert_eq!(tl.hovered(), Hit::Point(18));
    assert!(tl.leave());
    assert!(!tl.leave());
}

// ---- click and drag ----------------------------------------------------------------------------

/// A strip of 20 points scrolled to 800.
fn panned() -> (Timeline<u32>, Layout, Rect) {
    let (mut tl, _, a) = setup(20, 600.0);
    tl.scroll.scroll_to((800.0, 0.0));
    let l = tl.layout(a);
    assert_eq!(l.offset, 800.0);
    (tl, l, a)
}

#[test]
fn a_press_and_a_release_on_the_same_point_select_it() {
    let (mut tl, l, _) = panned();
    let (x, y) = over(&l, 9);
    assert_eq!(tl.press(&l, x, y), Hit::Point(9));
    assert_eq!(tl.pressed(), Hit::Point(9));
    assert_eq!(tl.release(&l, x, y), Outcome::Selected);
    assert_eq!(tl.selected(), Some(9));
    assert_eq!(tl.selected_key(), Some(&9));
    assert_eq!(tl.pressed(), Hit::Nothing);
    // Again: nothing new.
    tl.press(&l, x, y);
    assert_eq!(tl.release(&l, x, y), Outcome::Handled);
}

#[test]
fn a_move_within_the_threshold_is_still_a_click() {
    let (mut tl, l, _) = panned();
    let (x, y) = over(&l, 9);
    tl.press(&l, x, y);
    let out = tl.move_to(&l, x + 4.0, y + 4.0);
    assert_ne!(out, Outcome::Scrolled);
    assert!(!tl.panning());
    assert_eq!(offset(&tl), 800.0);
    assert_eq!(tl.release(&l, x + 4.0, y + 4.0), Outcome::Selected);
    assert_eq!(tl.selected(), Some(9));
}

#[test]
fn a_move_past_the_threshold_pans_by_as_much_as_the_pointer_moved() {
    let (mut tl, l, _) = panned();
    let (x, y) = over(&l, 9);
    tl.press(&l, x, y);
    assert_eq!(tl.move_to(&l, x + 30.0, y), Outcome::Scrolled);
    assert!(tl.panning());
    assert_eq!(offset(&tl), 770.0);
    assert_eq!(tl.move_to(&l, x - 20.0, y), Outcome::Scrolled);
    assert_eq!(offset(&tl), 820.0);
    assert_eq!(tl.selected(), None, "a pan selects nothing");
}

#[test]
fn a_pan_ending_on_another_point_selects_nothing() {
    // At the newest end a pan to the left cannot move the strip, so the pointer ends over
    // another column than it began on.
    let (mut tl, l, a) = setup(20, 600.0);
    let (x, y) = over(&l, 19);
    tl.press(&l, x, y);
    assert_eq!(tl.move_to(&l, x - 300.0, y), Outcome::Handled);
    let l2 = tl.layout(a);
    assert!(matches!(l2.hit(x - 300.0, y), Hit::Point(i) if i != 19));
    let out = tl.release(&l2, x - 300.0, y);
    assert_ne!(out, Outcome::Selected);
    assert_eq!(tl.selected(), None);
}

#[test]
fn a_pan_that_returns_to_where_it_began_still_selects_nothing() {
    let (mut tl, l, a) = panned();
    let (x, y) = over(&l, 9);
    tl.press(&l, x, y);
    tl.move_to(&l, x + 50.0, y);
    tl.move_to(&l, x, y);
    let l2 = tl.layout(a);
    assert_eq!(l2.hit(x, y), Hit::Point(9));
    assert_ne!(tl.release(&l2, x, y), Outcome::Selected);
    assert_eq!(tl.selected(), None);
}

#[test]
fn a_press_on_one_point_released_on_another_selects_neither() {
    let (mut tl, l, _) = panned();
    let (x, y) = over(&l, 9);
    let (x2, y2) = over(&l, 10);
    tl.press(&l, x, y);
    // A release alone elsewhere, as a touch screen sends it.
    assert_ne!(tl.release(&l, x2, y2), Outcome::Selected);
    assert_eq!(tl.selected(), None);
    // And a release off the strip.
    tl.press(&l, x, y);
    assert_ne!(tl.release(&l, x, HEIGHT + 20.0), Outcome::Selected);
    assert_eq!(tl.selected(), None);
}

#[test]
fn a_press_that_is_cancelled_selects_nothing_and_leaves_later_events_unused() {
    let (mut tl, l, _) = panned();
    let (x, y) = over(&l, 9);
    tl.press(&l, x, y);
    tl.move_to(&l, x + 30.0, y);
    assert!(tl.cancel());
    assert!(!tl.panning());
    assert_eq!(tl.move_to(&l, x + 30.0, y), Outcome::Unused);
    assert_eq!(tl.release(&l, x + 30.0, y), Outcome::Unused);
    assert_eq!(tl.selected(), None);
    // Cancelled before the move.
    tl.press(&l, x, y);
    assert!(tl.cancel());
    assert!(!tl.cancel());
    assert_eq!(tl.release(&l, x, y), Outcome::Unused);
    assert_eq!(tl.selected(), None);
}

#[test]
fn a_press_on_the_bare_strip_never_selects() {
    let (mut tl, l, _) = setup(0, 708.0);
    assert_eq!(tl.press(&l, 300.0, 40.0), Hit::Strip);
    assert_eq!(tl.move_to(&l, 340.0, 40.0), Outcome::Handled);
    assert_ne!(tl.release(&l, 340.0, 40.0), Outcome::Selected);
    assert_eq!(tl.selected(), None);
    assert_eq!(tl.press(&l, 5000.0, 40.0), Hit::Nothing);
    assert_eq!(tl.release(&l, 5000.0, 40.0), Outcome::Unused);
}

#[test]
fn a_pan_follows_the_pointer_beyond_the_strip() {
    let (mut tl, l, _) = panned();
    let (x, y) = over(&l, 9);
    tl.press(&l, x, y);
    assert_eq!(tl.move_to(&l, x + 40.0, y + 300.0), Outcome::Scrolled);
    assert_eq!(offset(&tl), 760.0);
}

// ---- Earlier and Later -------------------------------------------------------------------------

#[test]
fn earlier_and_later_move_by_whole_columns_less_one_and_keep_the_selection() {
    let (mut tl, _, a) = setup(20, 600.0);
    tl.select(3);
    tl.scroll.scroll_to((0.0, 0.0));
    let l = tl.layout(a);
    // Offset 0: the selected point is the fourth in view.
    assert_eq!(l.offset, 0.0);
    assert!(!l.can_earlier && l.can_later);
    assert!(tl.later(&l));
    assert_eq!(
        offset(&tl),
        4.0 * 118.0,
        "a viewful is 5 columns; a page is 4"
    );
    assert_eq!(tl.selected(), Some(3), "paging leaves the selection");
    assert!(tl.later(&l));
    assert_eq!(offset(&tl), 8.0 * 118.0);
    assert!(tl.earlier(&l));
    assert_eq!(offset(&tl), 4.0 * 118.0);
    assert!(tl.earlier(&l));
    assert_eq!(offset(&tl), 0.0);
    assert!(!tl.earlier(&l));
    assert_eq!(tl.selected(), Some(3));
}

#[test]
fn a_page_in_a_strip_of_one_column_moves_one_column() {
    let (mut tl, l, a) = setup(5, 150.0);
    assert_eq!(l.column_w, 118.0);
    assert_eq!(l.max_offset, 5.0 * 118.0 - 150.0);
    assert!(tl.earlier(&l));
    assert_eq!(offset(&tl), 3.0 * 118.0, "from the end, one column back");
    let l = tl.layout(a);
    assert!(tl.later(&l));
    assert_eq!(
        offset(&tl),
        5.0 * 118.0 - 150.0,
        "the last page stops at the end"
    );
}

#[test]
fn paging_to_the_end_stops_at_the_last_column_and_snaps_back_to_an_edge() {
    let (mut tl, l, a) = setup(20, 600.0);
    assert_eq!(l.offset, 1760.0);
    assert!(tl.earlier(&l));
    // 1760 is 14.9 columns; the edge at or after it is 15; a page back is 4: column 11.
    assert_eq!(offset(&tl), 11.0 * 118.0);
    let l = tl.layout(a);
    assert!(l.can_later);
    assert!(tl.later(&l));
    assert_eq!(offset(&tl), 1760.0, "the last page stops at the end");
    let l = tl.layout(a);
    assert!(!l.can_later);
    assert!(!tl.later(&l));
}

#[test]
fn a_button_is_disabled_when_its_end_column_is_wholly_in_view() {
    let (mut tl, mut l, a) = setup(20, 600.0);
    assert!(l.can_earlier && !l.can_later);
    assert!(whole(&l, 19));
    while tl.earlier(&l) {
        l = tl.layout(a);
        assert_eq!(l.can_earlier, !whole(&l, 0));
        assert_eq!(l.can_later, !whole(&l, 19));
    }
    assert!(!l.can_earlier && l.can_later);
    assert!(whole(&l, 0));
    assert_eq!(l.offset, 0.0);
}

#[test]
fn a_click_on_a_button_pages_and_a_click_on_a_disabled_one_does_nothing() {
    let (mut tl, l, a) = setup(20, 600.0);
    let (x, y) = (l.earlier.cx(), l.earlier.cy());
    assert_eq!(tl.press(&l, x, y), Hit::Earlier);
    assert_eq!(tl.pressed(), Hit::Earlier);
    assert_eq!(tl.release(&l, x, y), Outcome::Scrolled);
    assert_eq!(tl.selected(), None);
    // Later was disabled at the newest end; now it can move.
    let l = tl.layout(a);
    assert!(l.can_later);
    // A press on a button released elsewhere does nothing.
    tl.press(&l, l.later.cx(), l.later.cy());
    let before = offset(&tl);
    assert_eq!(tl.release(&l, 100.0, 40.0), Outcome::Redraw);
    assert_eq!(offset(&tl), before);
    // The disabled button is still hit, and a press on it is taken and does nothing.
    let (mut tl, l, _) = setup(20, 600.0);
    let (x, y) = (l.later.cx(), l.later.cy());
    assert!(!l.can_later);
    assert_eq!(tl.press(&l, x, y), Hit::Later);
    assert_eq!(tl.release(&l, x, y), Outcome::Handled);
    assert_eq!(offset(&tl), l.max_offset);
}

#[test]
fn the_buttons_have_names_and_the_names_can_be_changed() {
    let tl: Timeline<u32> = Timeline::new();
    let (e, l) = tl.buttons();
    assert_eq!((e.name(), l.name()), ("Earlier", "Later"));
    assert_eq!((e.icon(), l.icon()), (glyph::BACK, glyph::FORWARD));
    let tl: Timeline<u32> = Timeline::new().button_names("Daha once", "Daha sonra");
    assert_eq!(tl.buttons().0.name(), "Daha once");
    assert_eq!(tl.buttons().1.name(), "Daha sonra");
}

// ---- keys --------------------------------------------------------------------------------------

#[test]
fn the_arrow_keys_move_the_selection_and_bring_it_into_view() {
    let (mut tl, _, a) = setup(20, 600.0);
    assert!(tl.select_key(&10));
    assert_eq!(press_key(&mut tl, a, KeyName::Right), Outcome::Selected);
    assert_eq!(tl.selected(), Some(11));
    // Walk to the right edge: each step keeps the selected column wholly in view.
    for want in 12..20 {
        assert_eq!(press_key(&mut tl, a, KeyName::Right), Outcome::Selected);
        let l = tl.layout(a);
        assert_eq!(tl.selected(), Some(want));
        assert!(whole(&l, want), "{want}");
    }
    assert_eq!(press_key(&mut tl, a, KeyName::Right), Outcome::Handled);
    assert_eq!(tl.selected(), Some(19));
    assert_eq!(press_key(&mut tl, a, KeyName::Left), Outcome::Selected);
    assert_eq!(tl.selected(), Some(18));
}

#[test]
fn left_at_the_first_point_changes_nothing() {
    let (mut tl, _, a) = setup(20, 600.0);
    tl.select(0);
    assert_eq!(press_key(&mut tl, a, KeyName::Left), Outcome::Handled);
    assert_eq!(tl.selected(), Some(0));
    assert_eq!(offset(&tl), 0.0);
}

#[test]
fn home_end_and_the_page_keys_move_by_a_viewful_and_reveal() {
    let (mut tl, _, a) = setup(20, 600.0);
    tl.select(8);
    let page = 5; // 600 / 118 whole columns
    assert_eq!(press_key(&mut tl, a, KeyName::PageDown), Outcome::Selected);
    assert_eq!(tl.selected(), Some(8 + page));
    assert!(whole(&tl.layout(a), 8 + page));
    assert_eq!(press_key(&mut tl, a, KeyName::PageUp), Outcome::Selected);
    assert_eq!(tl.selected(), Some(8));
    assert_eq!(press_key(&mut tl, a, KeyName::Home), Outcome::Selected);
    assert_eq!(tl.selected(), Some(0));
    assert!(whole(&tl.layout(a), 0));
    assert_eq!(press_key(&mut tl, a, KeyName::End), Outcome::Selected);
    assert_eq!(tl.selected(), Some(19));
    assert!(whole(&tl.layout(a), 19));
    assert_eq!(press_key(&mut tl, a, KeyName::End), Outcome::Handled);
    assert_eq!(press_key(&mut tl, a, KeyName::PageDown), Outcome::Handled);
}

#[test]
fn a_key_brings_a_selection_that_was_paged_out_of_sight_back() {
    let (mut tl, _, a) = setup(20, 600.0);
    tl.select(0);
    let l = tl.layout(a);
    assert!(tl.later(&l));
    let l = tl.layout(a);
    assert!(tl.later(&l));
    let l = tl.layout(a);
    assert!(!whole(&l, 0));
    // At the first point Left changes nothing in the selection but shows it.
    assert_eq!(tl.key(&l, KeyName::Left, NONE), Outcome::Scrolled);
    assert!(whole(&tl.layout(a), 0));
}

#[test]
fn up_down_other_keys_and_modified_keys_are_not_the_strips() {
    let (mut tl, l, _) = setup(20, 600.0);
    tl.select(5);
    for k in [
        KeyName::Up,
        KeyName::Down,
        KeyName::Enter,
        KeyName::Tab,
        KeyName::Char('a'),
    ] {
        assert_eq!(tl.key(&l, k.clone(), NONE), Outcome::Unused, "{k:?}");
    }
    for m in [
        Mods { alt: true, ..NONE },
        Mods { ctrl: true, ..NONE },
        Mods {
            control: true,
            ..NONE
        },
    ] {
        assert_eq!(tl.key(&l, KeyName::Right, m), Outcome::Unused);
    }
    assert_eq!(tl.selected(), Some(5));
    // Shift alone is no reason to refuse.
    assert_eq!(
        tl.key(
            &l,
            KeyName::Right,
            Mods {
                shift: true,
                ..NONE
            }
        ),
        Outcome::Selected
    );
}

#[test]
fn with_no_selection_the_first_key_picks_an_end() {
    let (mut tl, l, _) = setup(5, 708.0);
    assert_eq!(tl.key(&l, KeyName::Right, NONE), Outcome::Selected);
    assert_eq!(tl.selected(), Some(0));
    let (mut tl, l, _) = setup(5, 708.0);
    assert_eq!(tl.key(&l, KeyName::Left, NONE), Outcome::Selected);
    assert_eq!(tl.selected(), Some(4));
}

#[test]
fn with_no_points_keys_buttons_and_events_do_nothing() {
    let (mut tl, l, _) = setup(0, 600.0);
    assert!(!l.can_earlier && !l.can_later);
    assert_eq!(l.visible(), 0..0);
    for k in [
        KeyName::Left,
        KeyName::Right,
        KeyName::Home,
        KeyName::End,
        KeyName::PageUp,
    ] {
        assert_eq!(tl.key(&l, k, NONE), Outcome::Unused);
    }
    assert!(!tl.earlier(&l) && !tl.later(&l));
    assert!(!tl.wheel(0.0, 3.0));
    assert!(!tl.select(0));
    assert!(!tl.select_key(&1));
    assert_eq!(tl.release(&l, 100.0, 40.0), Outcome::Unused);
}

// ---- the points changing -----------------------------------------------------------------------

#[test]
fn the_selection_follows_its_key_when_the_points_are_reordered_and_one_is_added() {
    let (mut tl, _, _) = setup(8, 708.0);
    tl.select_key(&5);
    let mut next: Vec<_> = pts(8).into_iter().rev().collect();
    next.insert(2, Point::new(100, "x", "New"));
    assert!(!tl.set_points(next));
    assert_eq!(tl.selected_key(), Some(&5));
    assert_eq!(tl.selected(), tl.points().iter().position(|p| p.key == 5));
}

#[test]
fn a_removed_selected_point_leaves_no_selection_and_says_so() {
    let (mut tl, _, _) = setup(8, 708.0);
    tl.select_key(&5);
    let rest: Vec<_> = pts(8).into_iter().filter(|p| p.key != 5).collect();
    assert!(tl.set_points(rest), "the selection went away");
    assert_eq!(tl.selected(), None);
    assert_eq!(tl.selected_key(), None);
    // Nothing selected: nothing lost, whatever the new list is.
    assert!(!tl.set_points(pts(3)));
}

#[test]
fn a_new_list_of_the_same_keys_keeps_the_selection_and_select_key_reveals() {
    let (mut tl, _, a) = setup(20, 600.0);
    tl.select_key(&2);
    tl.layout(a);
    assert!(!tl.set_points(pts(20)));
    assert_eq!(tl.selected_key(), Some(&2));
    assert!(tl.select_key(&15));
    assert!(whole(&tl.layout(a), 15));
    assert!(!tl.select_key(&99));
    assert_eq!(tl.selected_key(), Some(&15));
}

#[test]
fn a_press_on_a_point_that_moved_is_dropped_by_new_points() {
    let (mut tl, l, _) = panned();
    let (x, y) = over(&l, 9);
    tl.press(&l, x, y);
    let mut next = pts(20);
    next.swap(9, 10);
    tl.set_points(next);
    assert_eq!(tl.pressed(), Hit::Nothing);
    assert_eq!(tl.release(&l, x, y), Outcome::Unused);
    // The same points: the press stays.
    tl.set_points(pts(20));
    tl.press(&l, x, y);
    tl.set_points(pts(20));
    assert_eq!(tl.pressed(), Hit::Point(9));
}

#[test]
fn fewer_points_pull_the_scroll_back_inside() {
    let (mut tl, l, a) = setup(20, 600.0);
    assert_eq!(l.offset, 1760.0);
    tl.set_points(pts(7));
    let l = tl.layout(a);
    assert_eq!(l.max_offset, 7.0 * 118.0 - 600.0);
    assert_eq!(l.offset, l.max_offset);
    tl.set_points(pts(2));
    let l = tl.layout(a);
    assert_eq!(l.offset, 0.0);
    assert!(!l.can_earlier && !l.can_later);
}

#[test]
fn one_point_fills_the_strip_and_selecting_it_works() {
    let (mut tl, l, _) = setup(1, 600.0);
    assert_eq!(l.column_w, 600.0);
    let (x, y) = over(&l, 0);
    tl.press(&l, x, y);
    assert_eq!(tl.release(&l, x, y), Outcome::Selected);
    assert_eq!(tl.key(&l, KeyName::Right, NONE), Outcome::Handled);
}

// ---- the wheel and the scroll's limits ---------------------------------------------------------

#[test]
fn the_wheel_scrolls_along_the_strip_and_stops_at_both_ends() {
    let (mut tl, l, a) = setup(20, 600.0);
    for _ in 0..500 {
        tl.wheel(0.0, 3000.0);
        let o = offset(&tl);
        assert!(o >= 0.0 && o <= l.max_offset);
    }
    let one_end = offset(&tl);
    for _ in 0..500 {
        tl.wheel(0.0, -3000.0);
        let o = offset(&tl);
        assert!(o >= 0.0 && o <= l.max_offset);
    }
    let other_end = offset(&tl);
    let mut ends = [one_end, other_end];
    ends.sort_by(f32::total_cmp);
    assert_eq!(ends, [0.0, l.max_offset]);
    assert!(
        !tl.wheel(0.0, if other_end == 0.0 { 3000.0 } else { -3000.0 }),
        "held at the end"
    );
    assert!(!tl.wheel(f64::NAN, f64::NAN));
    assert!(tl.layout(a).offset >= 0.0);
}

#[test]
fn a_pan_far_past_either_end_is_held_at_the_end() {
    let (mut tl, l, _) = panned();
    let (x, y) = over(&l, 9);
    tl.press(&l, x, y);
    tl.move_to(&l, x + 200.0, y);
    for dx in [1e6_f32, -1e6, 5e8] {
        tl.move_to(&l, x + dx, y);
        let o = offset(&tl);
        assert!(o == 0.0 || o == 1760.0, "{o}");
    }
}

#[test]
fn a_snapping_pan_tracks_the_pointer_until_release_then_takes_the_nearest_edge() {
    // Start at the second column edge to test panning both ways. Ties go to the right.
    for (dx, during, after) in [
        (50.0, 186.0, 236.0),
        (59.0, 177.0, 236.0),
        (60.0, 176.0, 118.0),
        (-50.0, 286.0, 236.0),
        (-59.0, 295.0, 354.0),
        (-60.0, 296.0, 354.0),
    ] {
        let (mut tl, _, area) = setup(20, 4.0 * MIN_COLUMN);
        tl = tl.snap_to_columns(true);
        tl.scroll.scroll_to((236.0, 0.0));
        let l = tl.layout(area);
        let (x, y) = (l.strip.cx(), l.strip.cy());
        tl.press(&l, x, y);
        assert_eq!(tl.move_to(&l, x + dx, y), Outcome::Scrolled);
        let l = tl.layout(l.area);
        assert!(tl.panning());
        assert_eq!((l.offset, l.shown), (during, during));
        assert_eq!(tl.release(&l, x + dx, y), Outcome::Scrolled);
        assert_eq!(tl.layout(l.area).offset, after);
        assert!(!tl.panning());
        assert_eq!(tl.selected(), None);
    }
}

#[test]
fn a_snapping_pan_stays_in_range_and_can_reach_the_partial_column_end() {
    // The last whole column edge is 472. The final stop is 488, just 16 px later.
    for (dx, during, after, earlier, later) in [
        (1000.0, 0.0, 0.0, false, true),
        (460.0, 12.0, 0.0, false, true),
        (-7.0, 479.0, 472.0, true, true),
        (-8.0, 480.0, 488.0, true, false),
        (-1000.0, 488.0, 488.0, true, false),
    ] {
        let (mut tl, _, area) = setup(6, 220.0);
        tl = tl.snap_to_columns(true);
        tl.scroll.scroll_to((472.0, 0.0));
        let l = tl.layout(area);
        assert_eq!(l.max_offset, 488.0);
        let (x, y) = (l.strip.cx(), l.strip.cy());
        tl.press(&l, x, y);
        tl.move_to(&l, x + dx, y);
        let l = tl.layout(area);
        assert_eq!(l.offset, during);
        tl.release(&l, x + dx, y);
        let l = tl.layout(area);
        assert_eq!(l.offset, after);
        assert_eq!((l.can_earlier, l.can_later), (earlier, later));
        if !later {
            assert!(whole(&l, 5));
        }
    }
}

#[test]
fn small_wheel_deltas_accumulate_until_the_gesture_ends_and_snaps() {
    let (mut tl, _, area) = setup(20, 4.0 * MIN_COLUMN);
    tl = tl.snap_to_columns(true);
    let start = tl.layout(area).offset;
    assert!(!tl.finish_wheel());
    assert!(tl.wheel(30.0, 0.0));
    assert_eq!(tl.layout(area).offset, start - 30.0);
    assert!(tl.wheel(0.0, 40.0));
    assert_eq!(tl.layout(area).offset, start - 70.0);
    assert!(tl.finish_wheel());
    assert_eq!(tl.layout(area).offset, start - MIN_COLUMN);
    assert!(!tl.finish_wheel());
}

#[test]
fn each_small_wheel_notch_advances_a_column_even_when_finished_separately() {
    let (mut tl, _, area) = setup(20, 4.0 * MIN_COLUMN);
    tl = tl.snap_to_columns(true);
    tl.scroll.scroll_to((236.0, 0.0));

    for (delta, during, after) in [
        (-48.0, 284.0, 354.0),
        (-48.0, 402.0, 472.0),
        (48.0, 424.0, 354.0),
        (48.0, 306.0, 236.0),
    ] {
        assert!(tl.wheel(0.0, delta));
        assert_eq!(tl.layout(area).offset, during);
        assert!(tl.finish_wheel());
        assert_eq!(tl.layout(area).offset, after);
    }

    // A reversal within one gesture can bring it back to where it began.
    assert!(tl.wheel(0.0, -48.0));
    assert!(tl.wheel(0.0, 48.0));
    assert!(!tl.finish_wheel());
    assert_eq!(tl.layout(area).offset, 236.0);
}

#[test]
fn wheel_jitter_snaps_back_to_the_starting_edge() {
    let (mut tl, _, area) = setup(20, 4.0 * MIN_COLUMN);
    tl = tl.snap_to_columns(true);
    tl.scroll.scroll_to((236.0, 0.0));
    for delta in [1.0, -1.0, 11.0, -11.0] {
        assert!(tl.wheel(0.0, delta));
        assert_eq!(tl.layout(area).offset, 236.0 - delta as f32);
        assert!(tl.finish_wheel());
        assert_eq!(tl.layout(area).offset, 236.0);
    }
}

#[test]
fn a_wheel_reversal_with_small_net_movement_snaps_back_to_the_starting_edge() {
    let (mut tl, _, area) = setup(20, 4.0 * MIN_COLUMN);
    tl = tl.snap_to_columns(true);
    tl.scroll.scroll_to((236.0, 0.0));
    for direction in [-1.0, 1.0] {
        assert!(tl.wheel(0.0, -100.0 * direction));
        assert!(tl.wheel(0.0, 95.0 * direction));
        assert_eq!(tl.layout(area).offset, 236.0 + 5.0 * direction as f32);
        assert!(tl.finish_wheel());
        assert_eq!(tl.layout(area).offset, 236.0);
    }
}

#[test]
fn cancelling_a_pan_snaps_only_when_enabled_and_keeps_the_selection() {
    for (enabled, after) in [(true, 708.0), (false, 750.0)] {
        let (mut tl, l, area) = panned();
        tl = tl.snap_to_columns(enabled);
        assert!(tl.select(9));
        let (x, y) = over(&l, 9);
        tl.press(&l, x, y);
        assert_eq!(tl.move_to(&l, x + 50.0, y), Outcome::Scrolled);
        assert_eq!(tl.layout(area).offset, 750.0);
        assert!(tl.cancel());
        assert!(!tl.panning());
        assert_eq!(tl.pressed(), Hit::Nothing);
        assert_eq!(tl.selected(), Some(9));
        assert_eq!(tl.layout(area).offset, after);
        assert!(!tl.cancel());
    }
}

#[test]
fn prepending_points_during_a_pan_snaps_when_the_pan_source_moves() {
    for (enabled, after) in [(true, 708.0), (false, 750.0)] {
        let (mut tl, l, area) = panned();
        tl = tl.snap_to_columns(enabled);
        let (x, y) = over(&l, 9);
        tl.press(&l, x, y);
        assert_eq!(tl.move_to(&l, x + 50.0, y), Outcome::Scrolled);
        assert_eq!(tl.layout(area).offset, 750.0);
        let points = std::iter::once(Point::new(20, "0 Dec", "Older")).chain(pts(20));
        assert!(!tl.set_points(points.collect()));
        assert!(!tl.panning());
        assert_eq!(tl.pressed(), Hit::Nothing);
        assert_eq!(tl.layout(area).offset, after);
        assert_eq!(tl.take_scrolled(), enabled);
        assert!(!tl.take_scrolled());
    }
}

#[test]
fn a_second_press_after_panning_to_an_end_refreshes_the_paging_hover() {
    for (dx, button) in [(780.0, Hit::Earlier), (-940.0, Hit::Later)] {
        let (mut tl, l, area) = panned();
        tl = tl.snap_to_columns(true);
        let (x, y) = over(&l, 9);
        tl.press(&l, x, y);
        assert_eq!(tl.move_to(&l, x + dx, y), Outcome::Scrolled);
        let l = tl.layout(area);
        assert!(l.can_earlier && l.can_later);
        let r = if button == Hit::Earlier {
            l.earlier
        } else {
            l.later
        };

        assert_eq!(tl.press(&l, r.cx(), r.cy()), Hit::Nothing);
        assert!(!tl.panning());
        assert_eq!(tl.pressed(), Hit::Nothing);
        assert_eq!(tl.hovered(), Hit::Nothing);
        let l = tl.layout(area);
        assert_eq!(l.can_earlier, button != Hit::Earlier);
        assert_eq!(l.can_later, button != Hit::Later);
        assert!(tl.take_scrolled());
        assert_eq!(tl.release(&l, r.cx(), r.cy()), Outcome::Unused);
    }
}

#[test]
fn a_second_press_during_a_pan_does_not_arm_a_column_when_snapping_is_on() {
    for (enabled, after, hit) in [(true, 708.0, Hit::Nothing), (false, 750.0, Hit::Point(9))] {
        let (mut tl, l, area) = panned();
        tl = tl.snap_to_columns(enabled);
        let (x, y) = over(&l, 9);
        tl.press(&l, x, y);
        assert_eq!(tl.move_to(&l, x + 50.0, y), Outcome::Scrolled);
        let l = tl.layout(area);
        assert_eq!(l.offset, 750.0);
        let x = l.parts(9).column.x + 8.0;
        assert_eq!(l.hit(x, y), Hit::Point(9));

        assert_eq!(tl.press(&l, x, y), hit);
        assert_eq!(tl.pressed(), hit);
        let l = tl.layout(area);
        assert_eq!(l.offset, after);
        assert_eq!(tl.take_scrolled(), enabled);
        if enabled {
            assert_eq!(l.hit(x, y), Hit::Point(8));
            assert_eq!(tl.move_to(&l, x + 20.0, y), Outcome::Unused);
            assert_eq!(tl.release(&l, x, y), Outcome::Unused);
            assert_eq!(tl.selected(), None);
        } else {
            assert_eq!(tl.release(&l, x, y), Outcome::Selected);
            assert_eq!(tl.selected(), Some(9));
        }
    }
}

#[test]
fn a_press_after_releasing_or_cancelling_a_pan_arms_the_column() {
    for cancel in [false, true] {
        let (mut tl, l, area) = panned();
        tl = tl.snap_to_columns(true);
        let (x, y) = over(&l, 9);
        tl.press(&l, x, y);
        assert_eq!(tl.move_to(&l, x + 50.0, y), Outcome::Scrolled);
        let during = tl.layout(area);
        if cancel {
            assert!(tl.cancel());
        } else {
            assert_eq!(tl.release(&during, x + 50.0, y), Outcome::Scrolled);
        }
        let snapped = tl.layout(area);
        assert_eq!(snapped.offset, 708.0);
        let (x, y) = over(&snapped, 9);
        assert_eq!(tl.press(&snapped, x, y), Hit::Point(9));
        assert_eq!(tl.pressed(), Hit::Point(9));
        assert_eq!(tl.release(&snapped, x, y), Outcome::Selected);
        assert_eq!(tl.selected(), Some(9));
    }
}

#[test]
fn moving_the_selected_index_finishes_the_pending_wheel_from_its_starting_edge() {
    let (mut tl, _, area) = setup(20, 4.0 * MIN_COLUMN);
    tl = tl.snap_to_columns(true);
    assert!(tl.select(0));
    assert!(
        tl.take_scrolled(),
        "read the earlier selection's scroll report"
    );
    assert!(tl.wheel(0.0, -48.0));
    let points = std::iter::once(Point::new(20, "0 Dec", "Older")).chain(pts(20));
    assert!(!tl.set_points(points.collect()));
    assert!(tl.take_scrolled(), "the points update settled the wheel");
    assert!(!tl.take_scrolled(), "the report is consumed once");
    assert_eq!(tl.selected(), Some(1));
    assert_eq!(tl.selected_key(), Some(&0));
    assert_eq!(tl.layout(area).offset, MIN_COLUMN);
    assert!(!tl.finish_wheel());
}

#[test]
fn an_unknown_selection_finishes_the_pending_wheel_from_its_starting_edge() {
    for select in [
        (|tl: &mut Timeline<u32>| tl.select(21)) as fn(&mut Timeline<u32>) -> bool,
        |tl| tl.select_key(&21),
    ] {
        let (mut tl, _, area) = setup(20, 4.0 * MIN_COLUMN);
        tl = tl.snap_to_columns(true);
        assert!(tl.select(0));
        assert!(tl.take_scrolled());
        assert!(tl.wheel(0.0, -48.0));
        assert!(!select(&mut tl));
        assert!(tl.take_scrolled());
        assert!(!tl.take_scrolled());
        assert_eq!(tl.selected(), Some(0));
        assert_eq!(tl.layout(area).offset, MIN_COLUMN);
        assert!(!tl.finish_wheel());
    }
}

#[test]
fn selecting_points_reports_no_scroll_when_snapping_is_off() {
    let (mut tl, l, area) = setup(20, 472.0);
    assert!(l.offset > 0.0);
    assert!(tl.select(0));
    assert_eq!(tl.layout(area).offset, 0.0);
    assert!(!tl.take_scrolled());
    assert!(tl.select_key(&10));
    assert!(tl.layout(area).offset > 0.0);
    assert!(!tl.take_scrolled());
}

#[test]
fn a_pending_wheel_snaps_when_the_selected_column_is_wider_than_the_view() {
    let (mut tl, _, area) = setup(20, 80.0);
    tl = tl.snap_to_columns(true);
    assert!(tl.select(0));
    assert!(tl.wheel(0.0, -30.0));
    assert!(tl.select(1));
    let l = tl.layout(area);
    assert_eq!(l.offset, MIN_COLUMN);
    assert_eq!(l.hit(l.strip.cx(), l.strip.cy()), Hit::Point(1));
    assert!(!tl.finish_wheel());
}

#[test]
fn revealing_the_last_column_can_snap_to_a_limit_before_the_first_whole_edge() {
    let (mut tl, l, area) = setup(3, 310.0);
    tl = tl.snap_to_columns(true);
    assert_eq!(l.max_offset, 44.0);
    assert!(tl.select(0));
    assert!(tl.wheel(0.0, -5.0));
    assert!(tl.select(2));
    let l = tl.layout(area);
    assert_eq!(l.offset, l.max_offset);
    assert!(whole(&l, 2));
    assert!(!tl.finish_wheel());
}

#[test]
fn clicking_another_column_finishes_pending_wheel_movement_when_snapping_is_on() {
    for (enabled, after) in [(true, 0.0), (false, 30.0)] {
        let (mut tl, _, area) = setup(20, 472.0);
        tl = tl.snap_to_columns(enabled);
        assert!(tl.select(0));
        assert!(tl.wheel(0.0, -30.0));
        let l = tl.layout(area);
        assert_eq!(l.offset, 30.0);
        let (x, y) = over(&l, 2);
        assert_eq!(tl.press(&l, x, y), Hit::Point(2));
        assert_eq!(tl.release(&l, x, y), Outcome::Selected);
        assert_eq!(tl.selected(), Some(2));
        assert!(!tl.finish_wheel());
        let l = tl.layout(area);
        assert_eq!(l.offset, after);
        assert!(whole(&l, 2));
    }
}

#[test]
fn clicking_the_already_selected_column_keeps_it_whole_when_finishing_the_notch() {
    let (mut tl, _, area) = setup(20, 472.0);
    tl = tl.snap_to_columns(true);
    assert!(tl.select(0));
    assert!(tl.wheel(0.0, -48.0));
    let l = tl.layout(area);
    let (x, y) = over(&l, 0);
    assert_eq!(tl.press(&l, x, y), Hit::Point(0));
    assert_eq!(tl.release(&l, x, y), Outcome::Scrolled);
    assert_eq!(tl.selected(), Some(0));
    let l = tl.layout(area);
    assert_eq!(l.offset, 0.0);
    assert!(whole(&l, 0));
    assert!(!tl.finish_wheel());
}

#[test]
fn changing_the_selection_finishes_a_pending_wheel_on_an_edge_that_keeps_the_point_visible() {
    for select in [
        (|tl: &mut Timeline<u32>, l: &Layout| {
            assert_eq!(tl.key(l, KeyName::Right, NONE), Outcome::Selected)
        }) as fn(&mut Timeline<u32>, &Layout),
        |tl, _| assert!(tl.select(1)),
        |tl, _| assert!(tl.select_key(&1)),
    ] {
        let (mut tl, _, area) = setup(20, 220.0);
        tl = tl.snap_to_columns(true);
        assert!(tl.select(0));
        assert!(tl.wheel(0.0, -17.0));
        let l = tl.layout(area);
        assert_eq!(l.offset, 17.0);
        assert!(whole(&l, 1));
        select(&mut tl, &l);
        assert_eq!(tl.selected(), Some(1));
        assert!(!tl.finish_wheel());
        let l = tl.layout(area);
        assert_eq!(l.offset, MIN_COLUMN);
        assert!(whole(&l, 1));
    }
}

#[test]
fn an_unused_key_keeps_a_pending_wheel_snap_but_right_at_the_end_clears_it() {
    let (mut tl, l, area) = setup(6, 220.0);
    tl = tl.snap_to_columns(true);
    assert!(tl.select(5));
    tl.scroll.scroll_to((f64::from(l.max_offset) - 12.0, 0.0));
    assert!(tl.wheel(0.0, -12.0));
    let l = tl.layout(area);
    assert_eq!(tl.key(&l, KeyName::Up, NONE), Outcome::Unused);
    assert!(
        tl.wheel_start.is_some(),
        "the unsupported key leaves the gesture active"
    );
    assert_eq!(tl.key(&l, KeyName::Right, NONE), Outcome::Handled);
    assert_eq!(tl.layout(area).offset, l.max_offset);
    assert!(tl.wheel_start.is_none(), "the handled key ends the gesture");
}

#[test]
fn selecting_the_same_point_uses_the_notch_target_when_that_keeps_it_whole() {
    let (mut tl, _, area) = setup(20, 472.0);
    tl = tl.snap_to_columns(true);
    assert!(tl.select(0));
    assert!(tl.select(1));
    assert!(tl.wheel(0.0, -48.0));
    assert!(tl.select_key(&1));
    let l = tl.layout(area);
    assert_eq!(l.offset, MIN_COLUMN);
    assert!(whole(&l, 1));
    assert!(!tl.finish_wheel());
}

#[test]
fn selecting_the_same_point_reveals_it_when_the_notch_target_hides_it() {
    for select in [
        (|tl: &mut Timeline<u32>| assert!(!tl.select(1))) as fn(&mut Timeline<u32>),
        |tl| assert!(tl.select_key(&1)),
    ] {
        let (mut tl, _, area) = setup(20, 220.0);
        tl = tl.snap_to_columns(true);
        assert!(tl.select(0));
        assert!(tl.select(1));
        assert_eq!(tl.layout(area).offset, MIN_COLUMN);
        assert!(tl.wheel(0.0, -48.0));
        select(&mut tl);
        assert_eq!(tl.selected(), Some(1));
        let l = tl.layout(area);
        assert_eq!(l.offset, MIN_COLUMN);
        assert!(whole(&l, 1));
        assert!(!tl.finish_wheel());
    }
}

#[test]
fn a_key_on_the_same_selection_reveals_the_point_if_the_notch_would_hide_it() {
    for (key, selected, delta, after) in [
        (KeyName::Home, 0, -48.0, 0.0),
        (KeyName::Right, 19, 48.0, 16.0 * MIN_COLUMN),
    ] {
        let (mut tl, _, area) = setup(20, 472.0);
        tl = tl.snap_to_columns(true);
        assert!(tl.select(selected));
        assert!(tl.wheel(0.0, delta));
        let l = tl.layout(area);
        assert_eq!(tl.key(&l, key, NONE), Outcome::Scrolled);
        assert_eq!(tl.selected(), Some(selected));
        let l = tl.layout(area);
        assert_eq!(l.offset, after);
        assert!(whole(&l, selected));
        assert!(!tl.finish_wheel());
    }
}

#[test]
fn wheel_snapping_uses_the_new_column_width_before_the_next_layout() {
    let (mut tl, l, area) = setup(2, 472.0);
    tl = tl.snap_to_columns(true);
    assert_eq!(l.column_w, 236.0);
    tl.set_points(pts(8));
    assert!(tl.wheel(0.0, -160.0));
    assert!(tl.finish_wheel());
    assert_eq!(tl.scroll_area().offset().0, 118.0);
    assert_eq!(tl.layout(area).offset, 118.0);
}

#[test]
fn a_reveal_supersedes_pending_wheel_movement_and_lands_on_an_edge() {
    for (enabled, after) in [(true, MIN_COLUMN), (false, 16.0)] {
        let (mut tl, _, area) = setup(20, 220.0);
        tl = tl.snap_to_columns(enabled);
        tl.scroll.scroll_to((0.0, 0.0));
        assert!(tl.wheel(0.0, -7.0));
        assert!(tl.select(1));
        assert!(!tl.finish_wheel());
        let l = tl.layout(area);
        assert_eq!(l.offset, after);
        assert!(whole(&l, 1));
    }
}

// ---- motion ------------------------------------------------------------------------------------

fn frame(
    tl: &Timeline<u32>,
    l: Layout,
    anim: &mut Animator,
    clock: &ManualClock,
    ms: u64,
) -> (f32, bool) {
    clock.advance_ms(ms);
    anim.begin_frame(clock.now());
    let shown = tl.glided(l, anim, "history").shown;
    (shown, anim.end_frame().is_some())
}

#[test]
fn a_page_glides_between_the_two_offsets_and_then_asks_for_no_frame() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.set_max_step(std::time::Duration::from_secs(1));
    let (mut tl, l, a) = setup(20, 600.0);
    let (shown, more) = frame(&tl, l, &mut anim, &clock, 0);
    assert_eq!(shown, 1760.0);
    assert!(!more, "a strip at rest asks for no frame");
    assert!(tl.earlier(&l));
    let l = tl.layout(a);
    assert_eq!(l.offset, 11.0 * 118.0);
    let (shown, more) = frame(&tl, l, &mut anim, &clock, 0);
    assert_eq!(
        shown, 1760.0,
        "the frame that brings the target still shows the old place"
    );
    assert!(more);
    let (shown, more) = frame(&tl, l, &mut anim, &clock, 100);
    assert!(shown < 1760.0 && shown > l.offset, "half way: {shown}");
    assert!(more);
    let (shown, more) = frame(&tl, l, &mut anim, &clock, 400);
    assert_eq!(shown, l.offset);
    assert!(!more);
}

#[test]
fn a_wheel_notch_continues_a_later_page_glide_when_snapping_is_on() {
    for enabled in [true, false] {
        let clock = ManualClock::new();
        let mut anim = Animator::new();
        anim.set_max_step(std::time::Duration::from_secs(1));
        let (mut tl, _, area) = setup(20, 472.0);
        tl = tl.snap_to_columns(enabled);
        assert!(tl.select(0));
        let l = tl.layout(area);
        assert_eq!(frame(&tl, l, &mut anim, &clock, 0), (0.0, false));
        assert!(tl.later(&l));
        let l = tl.layout(area);
        assert_eq!(l.offset, 3.0 * MIN_COLUMN);
        assert_eq!(frame(&tl, l, &mut anim, &clock, 0), (0.0, true));
        let (shown, more) = frame(&tl, l, &mut anim, &clock, 100);
        assert!(shown > 0.0 && shown < l.offset && more);

        assert!(tl.wheel(0.0, -48.0));
        let moved = tl.layout(area);
        assert_eq!(moved.offset, l.offset + 48.0);
        let (shown_after_wheel, more) = frame(&tl, moved, &mut anim, &clock, 0);
        let expected = if enabled {
            (shown + 48.0, true)
        } else {
            (moved.offset, false)
        };
        assert_eq!((shown_after_wheel, more), expected);
        assert_eq!(tl.finish_wheel(), enabled);
        let l = tl.layout(area);
        assert_eq!(
            l.offset,
            if enabled {
                4.0 * MIN_COLUMN
            } else {
                moved.offset
            }
        );
        assert_eq!(frame(&tl, l, &mut anim, &clock, 16), expected);
        let (next, more) = frame(&tl, l, &mut anim, &clock, 100);
        if enabled {
            assert!(shown_after_wheel < next && next < l.offset && more);
        } else {
            assert_eq!((next, more), (l.offset, false));
        }
        assert_eq!(frame(&tl, l, &mut anim, &clock, 400), (l.offset, false));
    }
}

#[test]
fn under_reduced_motion_a_page_is_there_at_once() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.set_system_reduced(true);
    let (mut tl, l, a) = setup(20, 600.0);
    frame(&tl, l, &mut anim, &clock, 0);
    assert!(tl.earlier(&l));
    let l = tl.layout(a);
    let (shown, more) = frame(&tl, l, &mut anim, &clock, 0);
    assert_eq!(shown, l.offset);
    assert!(!more, "no frames to ask for");
}

#[test]
fn a_drag_and_the_wheel_are_never_glided() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    let (mut tl, l, a) = panned();
    frame(&tl, l, &mut anim, &clock, 0);
    let (x, y) = over(&l, 9);
    tl.press(&l, x, y);
    tl.move_to(&l, x + 100.0, y);
    let l = tl.layout(a);
    let (shown, more) = frame(&tl, l, &mut anim, &clock, 16);
    assert_eq!(shown, 700.0);
    assert!(!more);
    tl.release(&l, x + 100.0, y);
    assert!(tl.wheel(0.0, 1.0) || tl.wheel(0.0, -1.0));
    let l = tl.layout(a);
    let (shown, more) = frame(&tl, l, &mut anim, &clock, 16);
    assert_eq!(shown, l.offset);
    assert!(!more);
}

#[test]
fn a_wheel_snap_glides_from_the_last_drawn_offset_and_settles_like_a_page() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.set_max_step(std::time::Duration::from_secs(1));
    let (mut tl, _, area) = setup(20, 4.0 * MIN_COLUMN);
    tl = tl.snap_to_columns(true);
    assert!(tl.wheel(0.0, 80.0));
    let l = tl.layout(area);
    let before = l.offset;
    assert_eq!(frame(&tl, l, &mut anim, &clock, 0), (before, false));
    assert!(tl.finish_wheel());
    let l = tl.layout(area);
    assert_eq!(l.offset, before - 38.0);
    assert_eq!(frame(&tl, l, &mut anim, &clock, 0), (before, true));
    let (shown, more) = frame(&tl, l, &mut anim, &clock, 100);
    assert!(shown < before && shown > l.offset && more);
    assert_eq!(frame(&tl, l, &mut anim, &clock, 400), (l.offset, false));
}

#[test]
fn successive_wheel_notches_each_advance_a_column_at_different_glide_phases() {
    for ms in [0, 32, 100, 200] {
        let clock = ManualClock::new();
        let mut anim = Animator::new();
        anim.set_max_step(std::time::Duration::from_secs(1));
        let (mut tl, _, area) = setup(20, 4.0 * MIN_COLUMN);
        tl = tl.snap_to_columns(true);
        assert!(tl.select(0));
        let l = tl.layout(area);
        assert_eq!(frame(&tl, l, &mut anim, &clock, 0), (0.0, false));
        let mut shown = 0.0;
        for step in 0..4 {
            assert!(tl.wheel(0.0, -48.0));
            let before = step as f32 * MIN_COLUMN;
            assert_eq!(tl.layout(area).offset, before + 48.0, "phase {ms}");
            assert!(tl.finish_wheel(), "phase {ms}, notch {step}");
            let l = tl.layout(area);
            assert_eq!(l.offset, before + MIN_COLUMN, "phase {ms}");
            assert_eq!(frame(&tl, l, &mut anim, &clock, 16), (shown, true));
            (shown, _) = frame(&tl, l, &mut anim, &clock, ms);
            assert!(shown < l.offset, "phase {ms}");
        }
    }
}

fn continuous_wheel_during_a_glide(
    wheel: f64,
    start_glide: impl FnOnce(&mut Timeline<u32>, &Layout) -> bool,
) {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.set_max_step(std::time::Duration::from_secs(1));
    let (mut tl, _, area) = setup(20, 472.0);
    tl = tl.snap_to_columns(true);
    assert!(tl.select(5));
    let l = tl.layout(area);
    frame(&tl, l, &mut anim, &clock, 0);
    assert!(start_glide(&mut tl, &l));
    let start_offset = l.offset;
    let target = tl.layout(area);
    frame(&tl, target, &mut anim, &clock, 0);
    let (mut shown, more) = frame(&tl, target, &mut anim, &clock, 80);
    assert!(shown != target.offset && more);
    let mut previous_residual = shown - target.offset;
    let dt = 16;
    let delta = -wheel as f32;

    for step in 0..8 {
        assert!(tl.wheel(0.0, wheel));
        let l = tl.layout(area);
        assert_eq!(l.offset, target.offset + delta * (step + 1) as f32);
        let progress = (80 + (step + 1) * dt) as f32 / fluent::NORMAL.as_millis() as f32;
        let next_residual =
            (start_offset - target.offset) * (1.0 - fluent::POINT_TO_POINT.at(progress));
        let (next, more) = frame(&tl, l, &mut anim, &clock, dt);
        let max_step = delta.abs() + (next_residual - previous_residual).abs();
        assert!((next - shown).abs() <= max_step + 0.002, "delta {step}");
        assert!(
            (next - l.offset - next_residual).abs() < 0.002,
            "delta {step}: drawn {next}, target {}, uninterrupted residual {next_residual}",
            l.offset
        );
        assert!(more);
        shown = next;
        previous_residual = next_residual;
    }
    let l = tl.layout(area);
    assert_eq!(frame(&tl, l, &mut anim, &clock, 42), (l.offset, false));
}

#[test]
fn continuous_wheel_deltas_during_a_snap_glide_move_the_strip_and_ease_the_residual() {
    continuous_wheel_during_a_glide(-5.0, |tl, _| tl.wheel(0.0, -48.0) && tl.finish_wheel());
}

#[test]
fn continuous_wheel_deltas_during_a_page_glide_move_the_strip_and_ease_the_residual() {
    continuous_wheel_during_a_glide(-5.0, Timeline::later);
}

#[test]
fn reversing_the_wheel_during_a_page_glide_moves_back_at_once_and_eases_the_residual() {
    continuous_wheel_during_a_glide(5.0, Timeline::later);
}

#[test]
fn continuous_wheel_deltas_during_an_earlier_glide_preserve_its_progress() {
    continuous_wheel_during_a_glide(5.0, Timeline::earlier);
}

#[test]
fn turning_snapping_off_during_continuous_wheel_input_glides_from_the_drawing() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.set_max_step(std::time::Duration::from_secs(1));
    let (mut tl, _, area) = setup(20, 472.0);
    tl = tl.snap_to_columns(true);
    assert!(tl.select(5));
    let l = tl.layout(area);
    frame(&tl, l, &mut anim, &clock, 0);
    assert!(tl.later(&l));
    let l = tl.layout(area);
    frame(&tl, l, &mut anim, &clock, 0);
    frame(&tl, l, &mut anim, &clock, 80);

    let mut shown = 0.0;
    for _ in 0..2 {
        assert!(tl.wheel(0.0, -5.0));
        let l = tl.layout(area);
        (shown, _) = frame(&tl, l, &mut anim, &clock, 16);
    }
    tl = tl.snap_to_columns(false);
    let l = tl.layout(area);
    assert!(shown < l.offset);
    assert_eq!(frame(&tl, l, &mut anim, &clock, 0), (shown, true));
    assert!(!tl.finish_wheel());
    assert_eq!(frame(&tl, l, &mut anim, &clock, 250), (l.offset, false));
}

#[test]
fn a_new_wheel_gesture_moves_the_target_and_glides_from_the_drawn_offset() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.set_max_step(std::time::Duration::from_secs(1));
    let (mut tl, _, area) = setup(20, 4.0 * MIN_COLUMN);
    tl = tl.snap_to_columns(true);
    assert!(tl.wheel(0.0, 80.0));
    let l = tl.layout(area);
    frame(&tl, l, &mut anim, &clock, 0);
    assert!(tl.finish_wheel());
    let l = tl.layout(area);
    frame(&tl, l, &mut anim, &clock, 0);
    let (shown, more) = frame(&tl, l, &mut anim, &clock, 100);
    assert!(shown > l.offset && more);
    assert!(!tl.wheel(0.0, 0.0));
    assert!(tl.wheel(0.0, 12.0));
    let moved = tl.layout(area);
    assert_eq!(moved.offset, l.offset - 12.0);
    assert_eq!(
        frame(&tl, moved, &mut anim, &clock, 0),
        (shown - 12.0, true)
    );
}

#[test]
fn shrinking_the_points_during_a_wheel_glide_preserves_the_selection_and_retargets() {
    for draw_wheel in [true, false] {
        let clock = ManualClock::new();
        let mut anim = Animator::new();
        anim.set_max_step(std::time::Duration::from_secs(1));
        let (mut tl, _, area) = setup(20, 472.0);
        tl = tl.snap_to_columns(true);
        assert!(tl.select(5));
        assert!(tl.take_scrolled());
        let l = tl.layout(area);
        frame(&tl, l, &mut anim, &clock, 0);
        assert!(tl.later(&l));
        let l = tl.layout(area);
        frame(&tl, l, &mut anim, &clock, 0);
        let (shown, _) = frame(&tl, l, &mut anim, &clock, 60);

        let shown = if draw_wheel {
            assert!(tl.wheel(0.0, -5.0));
            let l = tl.layout(area);
            frame(&tl, l, &mut anim, &clock, 0).0
        } else {
            assert!(tl.wheel(0.0, -5000.0));
            assert!(!tl.finish_wheel(), "the wheel already reached the end");
            shown
        };
        let before = tl.layout(area);
        assert!(!tl.set_points(pts(11)));
        assert_eq!(tl.selected(), Some(5));
        assert_eq!(tl.selected_key(), Some(&5));
        let smaller = tl.layout(area);
        assert!(shown < smaller.max_offset && smaller.max_offset < before.offset);
        assert_eq!(smaller.offset, smaller.max_offset);
        assert!(tl.take_scrolled(), "the points update clamped the offset");
        assert!(!tl.finish_wheel());
        assert_eq!(frame(&tl, smaller, &mut anim, &clock, 16), (shown, true));
        assert_eq!(
            frame(&tl, smaller, &mut anim, &clock, 250),
            (smaller.offset, false)
        );
    }
}

#[test]
fn wheel_deltas_at_the_end_shift_the_glide_only_by_the_available_distance() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.set_max_step(std::time::Duration::from_secs(1));
    let (mut tl, _, area) = setup(20, 472.0);
    tl = tl.snap_to_columns(true);
    assert!(tl.select(12));
    let l = tl.layout(area);
    frame(&tl, l, &mut anim, &clock, 0);
    assert!(tl.later(&l));
    let l = tl.layout(area);
    frame(&tl, l, &mut anim, &clock, 0);
    let (shown, _) = frame(&tl, l, &mut anim, &clock, 80);

    assert!(tl.wheel(0.0, -500.0));
    let moved = tl.layout(area);
    assert_eq!(moved.offset, moved.max_offset);
    let effective_delta = moved.offset - l.offset;
    assert_eq!(
        frame(&tl, moved, &mut anim, &clock, 0),
        (shown + effective_delta, true)
    );
    assert!(!tl.finish_wheel(), "the wheel already reached the end");
    assert!(!tl.wheel(0.0, -5.0));
    assert_eq!(
        frame(&tl, moved, &mut anim, &clock, 170),
        (moved.offset, false)
    );
    assert!(!tl.finish_wheel());
}

#[test]
fn a_wheel_finished_at_an_edge_before_the_next_frame_keeps_the_glide_moving() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.set_max_step(std::time::Duration::from_secs(1));
    let (mut tl, _, area) = setup(20, 472.0);
    tl = tl.snap_to_columns(true);
    assert!(tl.select(12));
    let l = tl.layout(area);
    let start = l.offset;
    frame(&tl, l, &mut anim, &clock, 0);
    assert!(tl.later(&l));
    let l = tl.layout(area);
    frame(&tl, l, &mut anim, &clock, 0);
    let (shown, _) = frame(&tl, l, &mut anim, &clock, 80);

    assert!(tl.wheel(0.0, -500.0));
    assert!(!tl.finish_wheel(), "the wheel already reached the end");
    let moved = tl.layout(area);
    assert_eq!(moved.offset, moved.max_offset);
    let shifted = shown + (moved.offset - l.offset);
    assert_eq!(frame(&tl, moved, &mut anim, &clock, 0), (shifted, true));

    let progress = fluent::POINT_TO_POINT.at(96.0 / fluent::NORMAL.as_millis() as f32);
    let expected = moved.offset + (start - l.offset) * (1.0 - progress);
    let (next, more) = frame(&tl, moved, &mut anim, &clock, 16);
    assert!(next > shifted && more);
    assert!((next - expected).abs() < 0.002);
    assert_eq!(
        frame(&tl, moved, &mut anim, &clock, 154),
        (moved.offset, false)
    );
}

#[test]
fn a_wheel_that_ends_before_the_next_frame_restarts_its_glide_from_the_drawn_offset() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.set_max_step(std::time::Duration::from_secs(1));
    let (mut tl, _, area) = setup(20, 4.0 * MIN_COLUMN);
    tl = tl.snap_to_columns(true);
    assert!(tl.wheel(0.0, 80.0));
    let l = tl.layout(area);
    frame(&tl, l, &mut anim, &clock, 0);
    assert!(tl.finish_wheel());
    let l = tl.layout(area);
    frame(&tl, l, &mut anim, &clock, 0);
    let (shown, more) = frame(&tl, l, &mut anim, &clock, 100);
    assert!(shown > l.offset && more);

    assert!(tl.wheel(0.0, -80.0));
    assert!(tl.finish_wheel());
    let l = tl.layout(area);
    assert_eq!(l.offset, l.max_offset);
    assert_eq!(frame(&tl, l, &mut anim, &clock, 32), (shown, true));
    assert_eq!(frame(&tl, l, &mut anim, &clock, 400), (l.offset, false));
}

#[test]
fn a_pan_that_starts_during_a_snap_glide_uses_the_drawn_offset_at_the_drag_threshold() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.set_max_step(std::time::Duration::from_secs(1));
    let (mut tl, _, area) = setup(20, 4.0 * MIN_COLUMN);
    tl = tl.snap_to_columns(true);
    assert!(tl.wheel(0.0, 80.0));
    let l = tl.layout(area);
    frame(&tl, l, &mut anim, &clock, 0);
    assert!(tl.finish_wheel());
    let l = tl.layout(area);
    frame(&tl, l, &mut anim, &clock, 0);

    clock.advance_ms(60);
    anim.begin_frame(clock.now());
    let shown_at_press = tl.glided(l, &mut anim, "history");
    anim.end_frame();
    let (x, y) = (l.strip.cx(), l.strip.cy());
    tl.press(&shown_at_press, x, y);
    let (shown, more) = frame(&tl, l, &mut anim, &clock, 40);
    assert!(shown < shown_at_press.shown && shown > l.offset && more);

    assert_eq!(tl.move_to(&l, x + 12.0, y), Outcome::Scrolled);
    let l = tl.layout(area);
    assert_eq!(l.offset, shown - 12.0);
    assert_eq!(frame(&tl, l, &mut anim, &clock, 16), (l.offset, false));
}

#[test]
fn a_glided_layout_stays_inside_the_scroll_and_hits_where_it_draws() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.set_max_step(std::time::Duration::from_secs(1));
    let (mut tl, l, a) = setup(20, 600.0);
    frame(&tl, l, &mut anim, &clock, 0);
    tl.earlier(&l);
    let l = tl.layout(a);
    frame(&tl, l, &mut anim, &clock, 0);
    clock.advance_ms(100);
    anim.begin_frame(clock.now());
    let g = tl.glided(l, &mut anim, "history");
    anim.end_frame();
    assert!(g.shown > g.offset);
    let (x, y) = (g.parts(15).column.cx(), 40.0);
    assert_eq!(g.hit(x, y), Hit::Point(15));
    assert!(g.shown >= 0.0 && g.shown <= g.max_offset);
}

// ---- drawing by pixels -------------------------------------------------------------------------

fn dev(bmp: &Bitmap, x: i32, y: i32) -> Rgb {
    let o = (y as usize * bmp.width as usize + x as usize) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

/// The device pixel under the logical point `(x, y)`.
fn at(bmp: &Bitmap, s: f32, x: f32, y: f32) -> Rgb {
    dev(bmp, (x * s).floor() as i32, (y * s).floor() as i32)
}

const MARGIN: f32 = 10.0;

/// A bitmap with the timeline of `tl` drawn into it, the area as `l` has it.
fn shot(
    tl: &Timeline<u32>,
    l: &Layout,
    pal: &Palette,
    scale: f32,
    look: Look,
    calls: &mut Vec<(usize, Parts)>,
) -> Bitmap {
    let w = l.area.right() + MARGIN;
    let h = l.area.y + HEIGHT + MARGIN;
    let mut bmp = Bitmap::new((w * scale).ceil() as u32, (h * scale).ceil() as u32);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, w, h), pal.page);
        draw_timeline(&mut p, pal, tl, l, pal.page, look, |_, i, parts| {
            calls.push((i, *parts))
        });
    }
    bmp
}

fn drawn_area(strip_w: f32) -> Rect {
    let a = area_of(strip_w);
    Rect::new(MARGIN, MARGIN, a.w, a.h)
}

#[test]
fn a_wheel_snap_draws_like_a_strip_already_at_the_same_offset() {
    let area = drawn_area(4.0 * MIN_COLUMN);
    let (mut tl, _, _) = setup(20, 4.0 * MIN_COLUMN);
    tl = tl.snap_to_columns(true);
    tl.wheel(0.0, 80.0);
    assert!(tl.finish_wheel());
    let l = tl.layout(area);
    let mut reference = Timeline::new();
    reference.set_points(pts(20));
    reference.layout(area);
    reference
        .scroll
        .scroll_to((15.0 * f64::from(MIN_COLUMN), 0.0));
    let expected = reference.layout(area);
    assert_eq!((MIN_COLUMN * 1.25).fract(), 0.5);
    for scale in [1.0, 1.25, 1.5] {
        let drawn = shot(&tl, &l, &LIGHT, scale, Look::default(), &mut Vec::new());
        let aligned = shot(
            &reference,
            &expected,
            &LIGHT,
            scale,
            Look::default(),
            &mut Vec::new(),
        );
        assert!(drawn.pixels == aligned.pixels, "scale {scale}");
    }
}

#[test]
fn revealing_a_point_with_snapping_off_matches_the_original_reveal() {
    // Copy of reveal_with from before it called page_to.
    fn original(tl: &mut Timeline<u32>, rows: Rows, i: usize) -> bool {
        if rows.row_h.is_nan() || rows.row_h <= 0.0 || rows.view.is_nan() || rows.view <= 0.0 {
            return false;
        }
        let to = rows.reveal(i);
        let moved = tl.scroll.scroll_to((f64::from(to), 0.0));
        if moved {
            tl.glide = true;
        }
        moved
    }

    for strip_w in [220.0, 4.0 * MIN_COLUMN] {
        for i in [0, 6, 19] {
            let (mut tl, _) = laid(20, strip_w);
            let area = drawn_area(strip_w);
            tl.scroll.scroll_to((710.0, 0.0));
            let before = tl.layout(area);
            let rows = before.rows();
            let mut reference = tl.clone();
            assert_eq!(tl.reveal_with(rows, i), original(&mut reference, rows, i));
            assert_eq!(tl.scroll_area().offset(), reference.scroll_area().offset());
            assert_eq!(tl.glide, reference.glide);
            let l = tl.layout(area);
            let expected = reference.layout(area);
            for scale in [1.0, 1.5] {
                let drawn = shot(&tl, &l, &LIGHT, scale, Look::default(), &mut Vec::new());
                let original = shot(
                    &reference,
                    &expected,
                    &LIGHT,
                    scale,
                    Look::default(),
                    &mut Vec::new(),
                );
                assert!(drawn.pixels == original.pixels, "scale {scale}");
            }
        }
    }
}

#[test]
fn default_and_disabled_snapping_keep_free_scroll_offsets_and_pixels() {
    let (mut default, _) = laid(20, 4.0 * MIN_COLUMN);
    let mut disabled = default.clone().snap_to_columns(true).snap_to_columns(false);
    let mut reference = default.clone();
    let area = drawn_area(4.0 * MIN_COLUMN);
    let start = default.layout(area).offset;
    for tl in [&mut default, &mut disabled] {
        let l = tl.layout(area);
        let (x, y) = (l.strip.cx(), l.strip.cy());
        tl.press(&l, x, y);
        assert_eq!(tl.move_to(&l, x + 40.0, y), Outcome::Scrolled);
        let l = tl.layout(area);
        assert_eq!(tl.release(&l, x + 40.0, y), Outcome::Redraw);
        assert_eq!(tl.layout(area).offset, start - 40.0);
        assert!(tl.wheel(0.0, 17.0));
        assert!(!tl.finish_wheel());
        assert_eq!(tl.layout(area).offset, start - 57.0);
        tl.leave();
    }
    reference.scroll.scroll_to((f64::from(start) - 57.0, 0.0));
    let expected = reference.layout(area);
    for scale in [1.0, 1.5] {
        let free = shot(
            &reference,
            &expected,
            &LIGHT,
            scale,
            Look::default(),
            &mut Vec::new(),
        );
        for tl in [&mut default, &mut disabled] {
            let l = tl.layout(area);
            let drawn = shot(tl, &l, &LIGHT, scale, Look::default(), &mut Vec::new());
            assert!(drawn.pixels == free.pixels, "scale {scale}");
        }
    }
}

fn laid(n: u32, strip_w: f32) -> (Timeline<u32>, Layout) {
    let mut tl = Timeline::new();
    tl.set_points(pts(n));
    let l = tl.layout(drawn_area(strip_w));
    (tl, l)
}

fn palettes() -> [(&'static str, Palette); 4] {
    [
        ("light", LIGHT),
        ("dark", DARK),
        ("hc-light", HIGH_CONTRAST_LIGHT),
        ("hc-dark", HIGH_CONTRAST_DARK),
    ]
}

#[test]
fn the_line_is_one_unbroken_run_between_the_first_and_last_marker_at_every_scale_and_offset() {
    for scale in [1.0_f32, 1.25, 1.5, 2.0] {
        for (name, pal) in palettes() {
            for off in [0.0_f64, 37.3, 1e9] {
                let mut tl = Timeline::new();
                tl.set_points(pts(20));
                tl.layout(drawn_area(600.0));
                tl.select(7);
                tl.scroll.scroll_to((off, 0.0));
                let l = tl.layout(drawn_area(600.0));
                let bmp = shot(&tl, &l, &pal, scale, Look::default(), &mut Vec::new());
                let row = ((l.strip.y + 35.0) * scale).floor() as i32;
                let first = l.parts(0).marker.cx();
                let last = l.parts(19).marker.cx();
                let lo = (l.strip.x * scale).ceil() as i32 + 2;
                let hi = (l.strip.right() * scale).floor() as i32 - 2;
                for x in lo..hi {
                    let lx = x as f32 / scale;
                    if lx < first - 1.0 || lx > last + 1.0 {
                        // Beyond the end markers the line is not drawn.
                        if lx < first - 2.0 || lx > last + 2.0 {
                            assert_ne!(dev(&bmp, x, row), pal.line, "{name} {scale} {off} x={x}");
                        }
                        continue;
                    }
                    let near_marker = l.visible().any(|i| {
                        let m = l.parts(i).marker;
                        lx > m.x - 6.0 && lx < m.right() + 6.0
                    });
                    if near_marker {
                        continue;
                    }
                    assert_eq!(dev(&bmp, x, row), pal.line, "{name} {scale} {off} x={x}");
                }
            }
        }
    }
}

#[test]
fn the_line_stops_at_the_markers_of_the_ends_and_never_reaches_a_column_beyond_them() {
    let (tl, l) = laid(6, 708.0);
    let bmp = shot(&tl, &l, &LIGHT, 1.0, Look::default(), &mut Vec::new());
    let row = l.strip.y + 35.0;
    let first = l.parts(0).marker.cx();
    let last = l.parts(5).marker.cx();
    assert_ne!(at(&bmp, 1.0, first - 20.0, row), LIGHT.line);
    assert_ne!(at(&bmp, 1.0, last + 20.0, row), LIGHT.line);
    assert_eq!(at(&bmp, 1.0, first + 20.0, row), LIGHT.line);
    assert_eq!(at(&bmp, 1.0, last - 20.0, row), LIGHT.line);
}

#[test]
fn one_point_has_no_line() {
    let (tl, l) = laid(1, 400.0);
    let bmp = shot(&tl, &l, &LIGHT, 1.0, Look::default(), &mut Vec::new());
    let row = l.strip.y + 35.0;
    for dx in [-100.0, -30.0, 30.0, 100.0] {
        assert_ne!(at(&bmp, 1.0, l.parts(0).marker.cx() + dx, row), LIGHT.line);
    }
}

#[test]
fn a_halo_in_the_cards_colour_cuts_the_line_round_a_marker() {
    let (tl, l) = laid(6, 708.0);
    let bmp = shot(&tl, &l, &LIGHT, 1.0, Look::default(), &mut Vec::new());
    let m = l.parts(2).marker;
    let row = m.cy();
    assert_eq!(at(&bmp, 1.0, m.x - 2.0, row), LIGHT.page, "inside the halo");
    assert_eq!(at(&bmp, 1.0, m.right() + 2.0, row), LIGHT.page);
    assert_eq!(
        at(&bmp, 1.0, m.x - 5.0, row),
        LIGHT.line,
        "outside it the line"
    );
}

#[test]
fn the_selected_column_has_the_on_fill_and_a_ring_in_the_accent_round_its_marker() {
    for scale in [1.0_f32, 1.5] {
        for pal in [LIGHT, DARK] {
            let (mut tl, _) = laid(6, 708.0);
            tl.select(2);
            let l = tl.layout(drawn_area(708.0));
            let bmp = shot(&tl, &l, &pal, scale, Look::default(), &mut Vec::new());
            let c = l.parts(2).column;
            let m = l.parts(2).marker;
            // At the height between the marker and the title, no text can be.
            assert_eq!(at(&bmp, scale, c.x + 2.0, c.y + 47.0), pal.on);
            assert_eq!(at(&bmp, scale, c.right() - 2.0, c.y + 47.0), pal.on);
            assert_eq!(
                at(&bmp, scale, l.parts(1).column.x + 2.0, c.y + 47.0),
                pal.page
            );
            assert_eq!(at(&bmp, scale, m.x - 3.0, m.cy()), pal.accent, "the ring");
            assert_eq!(
                at(&bmp, scale, m.x - 1.0, m.cy()),
                pal.on,
                "the gap inside it"
            );
            assert_eq!(at(&bmp, scale, m.cx(), m.y - 3.0), pal.accent);
        }
    }
}

#[test]
fn under_high_contrast_the_selected_column_is_an_accent_outline_with_no_fill() {
    for pal in [HIGH_CONTRAST_LIGHT, HIGH_CONTRAST_DARK] {
        for scale in [1.0_f32, 1.5] {
            let (mut tl, _) = laid(6, 708.0);
            tl.select(2);
            let l = tl.layout(drawn_area(708.0));
            let bmp = shot(&tl, &l, &pal, scale, Look::default(), &mut Vec::new());
            let c = l.parts(2).column;
            let m = l.parts(2).marker;
            assert_eq!(
                at(&bmp, scale, c.x + 1.0, c.y + 47.0),
                pal.accent,
                "the outline"
            );
            assert_eq!(at(&bmp, scale, c.right() - 1.0, c.y + 47.0), pal.accent);
            assert_eq!(
                at(&bmp, scale, c.cx() - 50.0, c.y + 47.0),
                pal.page,
                "no fill inside"
            );
            assert_ne!(pal.page, pal.on);
            assert_eq!(
                at(&bmp, scale, m.x - 3.0, m.cy()),
                pal.accent,
                "the marker's ring"
            );
            assert_eq!(at(&bmp, scale, m.x - 1.0, m.cy()), pal.page);
        }
    }
    // The look's flag does the same for a palette the toolkit does not know.
    let (mut tl, _) = laid(6, 708.0);
    tl.select(2);
    let l = tl.layout(drawn_area(708.0));
    let look = Look {
        high_contrast: true,
        ..Look::default()
    };
    let bmp = shot(&tl, &l, &LIGHT, 1.0, look, &mut Vec::new());
    let c = l.parts(2).column;
    assert_eq!(at(&bmp, 1.0, c.cx() - 50.0, c.y + 47.0), LIGHT.page);
}

#[test]
fn a_hovered_or_pressed_column_that_is_not_selected_has_the_hover_or_press_fill() {
    let (mut tl, l) = laid(6, 708.0);
    let (x, y) = over(&l, 3);
    tl.hover(&l, x, y);
    let c = l.parts(3).column;
    let bmp = shot(&tl, &l, &LIGHT, 1.0, Look::default(), &mut Vec::new());
    assert_eq!(at(&bmp, 1.0, c.x + 2.0, c.y + 47.0), LIGHT.hover);
    tl.press(&l, x, y);
    let bmp = shot(&tl, &l, &LIGHT, 1.0, Look::default(), &mut Vec::new());
    assert_eq!(at(&bmp, 1.0, c.x + 2.0, c.y + 47.0), LIGHT.press);
    // A pan shows neither.
    tl.move_to(&l, x + 20.0, y);
    assert!(tl.panning());
    let l2 = tl.layout(l.area);
    let bmp = shot(&tl, &l2, &LIGHT, 1.0, Look::default(), &mut Vec::new());
    let c = l2.parts(3).column;
    assert_eq!(at(&bmp, 1.0, c.x + 2.0, c.y + 47.0), LIGHT.page);
}

#[test]
fn the_focus_ring_is_drawn_only_when_asked_and_lies_outside_the_selected_column() {
    let focused = Look {
        focused: true,
        ..Look::default()
    };
    let (mut tl, _) = laid(6, 708.0);
    tl.select(2);
    let l = tl.layout(drawn_area(708.0));
    let plain = shot(&tl, &l, &LIGHT, 1.0, Look::default(), &mut Vec::new());
    let ring = shot(&tl, &l, &LIGHT, 1.0, focused, &mut Vec::new());
    assert_ne!(plain.pixels, ring.pixels);
    let c = l.parts(2).column;
    // The column's own side is the same.
    assert_eq!(at(&ring, 1.0, c.x + 4.0, c.y + 47.0), LIGHT.on);
    assert_ne!(
        at(&ring, 1.0, c.x - 2.0, c.y + 47.0),
        at(&plain, 1.0, c.x - 2.0, c.y + 47.0)
    );
    // With nothing selected the first column in view carries it.
    let (tl, l) = laid(6, 708.0);
    let ring = shot(&tl, &l, &LIGHT, 1.0, focused, &mut Vec::new());
    let plain = shot(&tl, &l, &LIGHT, 1.0, Look::default(), &mut Vec::new());
    assert_ne!(ring.pixels, plain.pixels);
}

#[test]
fn the_buttons_are_drawn_disabled_when_they_cannot_move() {
    let (mut tl, l) = laid(20, 600.0);
    let disabled = shot(&tl, &l, &LIGHT, 1.0, Look::default(), &mut Vec::new());
    // Later is disabled at the newest end; hovering it changes nothing, since a disabled button
    // is not hovered.
    tl.hover(&l, l.later.cx(), l.later.cy());
    let hovered = shot(&tl, &l, &LIGHT, 1.0, Look::default(), &mut Vec::new());
    assert_eq!(disabled.pixels, hovered.pixels);
    // Earlier is enabled: hovering it changes the picture.
    tl.hover(&l, l.earlier.cx(), l.earlier.cy());
    let hovered = shot(&tl, &l, &LIGHT, 1.0, Look::default(), &mut Vec::new());
    assert_ne!(disabled.pixels, hovered.pixels);
}

#[test]
fn the_callback_gets_every_visible_column_once_with_parts_inside_its_column() {
    for off in [0.0_f64, 37.3, 600.0, 1760.0] {
        let mut tl = Timeline::new();
        tl.set_points(pts(20));
        tl.layout(drawn_area(600.0));
        tl.scroll.scroll_to((off, 0.0));
        let l = tl.layout(drawn_area(600.0));
        let mut calls = Vec::new();
        shot(&tl, &l, &LIGHT, 1.0, Look::default(), &mut calls);
        let seen: Vec<usize> = calls.iter().map(|c| c.0).collect();
        assert_eq!(seen, l.visible().collect::<Vec<_>>(), "{off}");
        for (i, parts) in &calls {
            assert_eq!(*parts, l.parts(*i));
            assert!(
                parts.marker.x >= parts.column.x && parts.marker.right() <= parts.column.right()
            );
            assert!(parts.chip.x >= parts.column.x && parts.chip.right() <= parts.column.right());
            assert!(parts.chip.bottom() <= parts.column.bottom());
        }
        // A strip of 600 shows five whole columns and two parts at most.
        assert!((5..=7).contains(&seen.len()), "{}", seen.len());
    }
}

#[test]
fn with_no_points_only_the_two_buttons_are_drawn_and_nothing_is_called() {
    let (tl, l) = laid(0, 600.0);
    let mut calls = Vec::new();
    let bmp = shot(&tl, &l, &LIGHT, 1.0, Look::default(), &mut calls);
    assert!(calls.is_empty());
    let differs = |r: Rect| {
        (r.x as i32..r.right() as i32)
            .flat_map(|x| (r.y as i32..r.bottom() as i32).map(move |y| (x, y)))
            .any(|(x, y)| dev(&bmp, x, y) != LIGHT.page)
    };
    assert!(differs(l.earlier) && differs(l.later));
    assert!(!differs(l.strip), "the strip between them is bare");
}

#[test]
fn drawing_changes_nothing_in_the_model() {
    let (mut tl, l) = laid(20, 600.0);
    tl.select(4);
    let before = (tl.selected(), offset(&tl), tl.hovered(), tl.pressed());
    let look = Look {
        focused: true,
        high_contrast: false,
    };
    shot(&tl, &l, &DARK, 1.5, look, &mut Vec::new());
    assert_eq!(
        before,
        (tl.selected(), offset(&tl), tl.hovered(), tl.pressed())
    );
}

// ---- nonsense ----------------------------------------------------------------------------------

fn small_shot(tl: &Timeline<u32>, l: &Layout) {
    let mut bmp = Bitmap::new(64, 64);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    draw_timeline(
        &mut p,
        &LIGHT,
        tl,
        l,
        LIGHT.page,
        Look::default(),
        |_, _, _| {},
    );
}

#[test]
fn nonsense_areas_and_points_never_panic() {
    let nan = f32::NAN;
    let inf = f32::INFINITY;
    for area in [
        Rect::new(nan, nan, nan, nan),
        Rect::new(inf, -inf, inf, inf),
        Rect::new(0.0, 0.0, 0.0, 0.0),
        Rect::new(0.0, 0.0, -50.0, -50.0),
        Rect::new(0.0, 0.0, 10.0, 10.0),
        Rect::new(0.0, 0.0, 1e30, 94.0),
    ] {
        for n in [0, 1, 6, 300] {
            let mut tl = Timeline::new();
            tl.set_points(pts(n));
            tl.select(0);
            let l = tl.layout(area);
            assert!(l.strip.w.is_finite() && l.column_w.is_finite() && l.offset.is_finite());
            let _ = l.visible();
            for (x, y) in [(nan, nan), (0.0, 0.0), (inf, 1.0), (5.0, 5.0)] {
                tl.hit(&l, x, y);
                tl.hover(&l, x, y);
                tl.press(&l, x, y);
                tl.move_to(&l, x, y);
                tl.release(&l, x, y);
            }
            for k in [
                KeyName::Left,
                KeyName::Right,
                KeyName::Home,
                KeyName::End,
                KeyName::PageUp,
                KeyName::PageDown,
            ] {
                tl.key(&l, k, NONE);
            }
            tl.earlier(&l);
            tl.later(&l);
            tl.wheel(f64::NAN, f64::INFINITY);
            if area.w < 1e20 {
                small_shot(&tl, &l);
            }
        }
    }
}

#[test]
fn many_points_lay_out_and_draw_only_what_shows() {
    let mut tl = Timeline::new();
    tl.set_points(pts(100_000));
    let a = Rect::new(0.0, 0.0, 780.0, HEIGHT);
    let l = tl.layout(a);
    assert!(l.visible().len() <= 8);
    assert!(tl.select_key(&50_000));
    let l = tl.layout(a);
    assert!(whole(&l, 50_000));
    let mut calls = 0;
    let mut bmp = Bitmap::new(800, 100);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    draw_timeline(
        &mut p,
        &LIGHT,
        &tl,
        &l,
        LIGHT.page,
        Look::default(),
        |_, _, _| calls += 1,
    );
    assert!(calls <= 8);
}

#[test]
fn a_spoken_name_defaults_to_the_date_and_the_title() {
    let p = Point::new(1, "1 Dec", "Zoom");
    assert_eq!(p.spoken_name(), "1 Dec, Zoom");
    let said = "1 December, Zoom Workplace, available";
    assert_eq!(p.clone().spoken(said).spoken_name(), said);
    assert_eq!(Point::new(1, "", "Zoom").spoken_name(), "Zoom");
    assert_eq!(Point::new(1, "1 Dec", "").spoken_name(), "1 Dec");
}

// ---- a seeded random sequence against a plain model --------------------------------------------

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as u32
    }

    fn below(&mut self, n: u32) -> u32 {
        self.next() % n.max(1)
    }
}

#[test]
fn a_random_run_of_presses_drags_pages_and_keys_agrees_with_a_plain_model() {
    for seed in 1..=40u64 {
        let mut rng = Lcg(seed * 7919);
        let n = [1u32, 3, 6, 7, 20, 60][rng.below(6) as usize];
        let strip_w = [300.0_f32, 600.0, 708.0][rng.below(3) as usize];
        let area = Rect::new(5.0, 7.0, strip_w + 72.0, HEIGHT);
        let mut tl = Timeline::new();
        tl.set_points(pts(n));
        // The model: the keys, which one is selected, and a held press on a column (its index,
        // where it began, and whether it has moved past the threshold).
        let mut selected: Option<u32> = None;
        let mut press: Option<(usize, f32, f32, bool)> = None;
        for step in 0..400 {
            let l = tl.layout(area);
            let w = l.column_w;
            let page = ((l.strip.w / w).floor() as usize).max(1);
            let off = tl.scroll_area().offset().0 as f32;
            let max = tl.scroll_area().max().0 as f32;
            assert!(
                off >= 0.0 && off <= max + 0.001,
                "seed {seed} step {step}: {off} of {max}"
            );
            assert_eq!(l.can_earlier, off > EPS);
            assert_eq!(l.can_later, off < max - EPS);
            // The plain way to find the column under a point.
            let col_at = |x: f32, y: f32| -> Option<usize> {
                if x < l.strip.x || x >= l.strip.right() || y < l.strip.y || y >= l.strip.bottom() {
                    return None;
                }
                let c = ((x - l.strip.x + off) / w).floor() as usize;
                (c < n as usize).then_some(c)
            };
            let x = l.area.x + rng.below((area.w + 20.0) as u32) as f32 - 10.0;
            let y = l.area.y + rng.below(110) as f32 - 8.0;
            match rng.below(10) {
                0..=2 => {
                    tl.press(&l, x, y);
                    press = col_at(x, y).map(|c| (c, x, y, false));
                    if let Some((c, ..)) = press {
                        assert_eq!(tl.pressed(), Hit::Point(c));
                    }
                }
                3..=5 => {
                    tl.move_to(&l, x, y);
                    if let Some((_, px, py, moved)) = &mut press {
                        if (x - *px).abs() > dnd::THRESHOLD || (y - *py).abs() > dnd::THRESHOLD {
                            *moved = true;
                        }
                    } else {
                        assert_eq!(
                            offset(&tl),
                            off,
                            "a move with no press on a column scrolls nothing"
                        );
                    }
                }
                6 | 7 => {
                    let out = tl.release(&l, x, y);
                    match press.take() {
                        Some((c, _, _, false)) if col_at(x, y) == Some(c) => {
                            selected = Some(c as u32);
                        }
                        _ => assert_ne!(out, Outcome::Selected, "seed {seed} step {step}"),
                    }
                }
                8 => {
                    let k = [
                        KeyName::Left,
                        KeyName::Right,
                        KeyName::Home,
                        KeyName::End,
                        KeyName::PageUp,
                        KeyName::PageDown,
                    ][rng.below(6) as usize]
                        .clone();
                    let sel = selected.map(|k| k as usize);
                    let last = n as usize - 1;
                    let want = match k {
                        KeyName::Left => sel.map_or(last, |s| s.saturating_sub(1)),
                        KeyName::Right => sel.map_or(0, |s| (s + 1).min(last)),
                        KeyName::Home => 0,
                        KeyName::End => last,
                        KeyName::PageUp => sel.map_or(last, |s| s.saturating_sub(page)),
                        _ => sel.map_or(0, |s| (s + page).min(last)),
                    };
                    tl.key(&l, k.clone(), NONE);
                    selected = Some(want as u32);
                    let l = tl.layout(area);
                    assert!(
                        whole(&l, want),
                        "seed {seed} step {step}: {k:?} left {want} out of view"
                    );
                }
                _ => {
                    // A page by a button, through the press and release a person makes.
                    tl.cancel();
                    press = None;
                    let back = rng.below(2) == 0;
                    let r = if back { l.earlier } else { l.later };
                    tl.press(&l, r.cx(), r.cy());
                    tl.release(&l, r.cx(), r.cy());
                    let after = offset(&tl);
                    if back {
                        assert!(after <= off, "seed {seed} step {step}");
                    } else {
                        assert!(after >= off, "seed {seed} step {step}");
                    }
                    if (back && l.can_earlier) || (!back && l.can_later) {
                        assert_ne!(after, off, "an enabled button moves the strip");
                    }
                }
            }
            assert_eq!(
                tl.selected_key().copied(),
                selected,
                "seed {seed} step {step}"
            );
        }
    }
}

// ---- accessibility nodes -----------------------------------------------------------------------

#[cfg(feature = "a11y")]
mod access {
    use super::*;
    use crate::a11y::{
        self, Tree,
        accesskit::{Node, NodeId, Orientation, Role, TreeUpdate},
    };
    use std::hash::{DefaultHasher, Hash, Hasher};

    fn build(tl: &Timeline<u32>, l: &Layout) -> (TreeUpdate, NodeId) {
        let mut tree = Tree::new(a11y::id("W"));
        tree.begin();
        let g = tl.a11y(&mut tree, l, "Cleanup points", "History");
        tree.add(tree.root(), a11y::window("W", 1.0, vec![g]));
        (tree.end(tree.root()), g)
    }

    fn node(u: &TreeUpdate, n: NodeId) -> &Node {
        &u.nodes.iter().find(|(i, _)| *i == n).expect("the node").1
    }

    fn option_id(key: u32) -> NodeId {
        let mut h = DefaultHasher::new();
        key.hash(&mut h);
        a11y::item_id(a11y::id("HistoryList"), h.finish() as usize)
    }

    #[test]
    fn the_points_are_options_of_a_horizontal_list_named_by_their_spoken_text() {
        let mut tl = Timeline::new();
        tl.set_points(vec![
            Point::new(1, "1 Dec", "Zoom").spoken("1 December, Zoom Workplace, available"),
            Point::new(2, "2 Dec", "Slack"),
            Point::new(3, "3 Dec", "Teams"),
        ]);
        tl.select_key(&2);
        let l = tl.layout(Rect::new(0.0, 0.0, 780.0, HEIGHT));
        let (u, g) = build(&tl, &l);
        let group = node(&u, g);
        assert_eq!(group.role(), Role::Group);
        assert_eq!(group.children().len(), 3);
        let list = node(&u, a11y::id("HistoryList"));
        assert_eq!(list.role(), Role::ListBox);
        assert_eq!(list.label(), Some("Cleanup points"));
        assert_eq!(list.orientation(), Some(Orientation::Horizontal));
        assert_eq!(list.size_of_set(), Some(3));
        assert_eq!(list.children().len(), 3);
        for (i, key) in [1u32, 2, 3].iter().enumerate() {
            let id = list.children()[i];
            assert_eq!(id, option_id(*key));
            let o = node(&u, id);
            assert_eq!(o.role(), Role::ListBoxOption);
            assert_eq!(o.position_in_set(), Some(i));
            assert_eq!(o.is_selected(), Some(*key == 2));
            assert!(o.bounds().is_some());
            assert_eq!(tl.a11y_target("History", id), Some(Hit::Point(i)));
        }
        assert_eq!(
            node(&u, list.children()[0]).label(),
            Some("1 December, Zoom Workplace, available")
        );
        assert_eq!(node(&u, list.children()[1]).label(), Some("2 Dec, Slack"));
    }

    #[test]
    fn only_the_columns_in_view_have_bounds_and_they_are_cut_to_the_strip() {
        let (tl, l, _) = setup(20, 600.0);
        let (u, _) = build(&tl, &l);
        let list = node(&u, a11y::id("HistoryList"));
        assert_eq!(list.children().len(), 20);
        let with: Vec<usize> = (0..20)
            .filter(|i| node(&u, list.children()[*i]).bounds().is_some())
            .collect();
        assert_eq!(with, l.visible().collect::<Vec<_>>());
        for i in with {
            let b = node(&u, list.children()[i]).bounds().unwrap();
            assert!(b.x0 >= f64::from(l.strip.x) - 0.01);
            assert!(b.x1 <= f64::from(l.strip.right()) + 0.01);
        }
    }

    #[test]
    fn the_buttons_are_named_and_a_disabled_one_stays_in_the_tree() {
        let (tl, l, _) = setup(20, 600.0);
        let (u, g) = build(&tl, &l);
        let kids = node(&u, g).children().to_vec();
        let earlier = node(&u, kids[0]);
        let later = node(&u, kids[2]);
        assert_eq!(
            (earlier.role(), earlier.label()),
            (Role::Button, Some("Earlier"))
        );
        assert_eq!((later.role(), later.label()), (Role::Button, Some("Later")));
        assert!(!earlier.is_disabled());
        assert!(later.is_disabled(), "the newest end is in view");
        assert_eq!(tl.a11y_target("History", kids[0]), Some(Hit::Earlier));
        assert_eq!(tl.a11y_target("History", kids[2]), Some(Hit::Later));
        assert_eq!(tl.a11y_target("History", a11y::id("Other")), None);
    }

    #[test]
    fn an_option_keeps_its_id_when_the_points_are_reordered() {
        let mut tl = Timeline::new();
        tl.set_points(pts(5));
        assert_eq!(tl.a11y_target("History", option_id(3)), Some(Hit::Point(3)));
        tl.set_points(pts(5).into_iter().rev().collect());
        assert_eq!(tl.a11y_target("History", option_id(3)), Some(Hit::Point(1)));
    }

    #[test]
    fn an_empty_timeline_has_an_empty_list_and_two_disabled_buttons() {
        let (tl, l, _) = setup(0, 600.0);
        let (u, g) = build(&tl, &l);
        let kids = node(&u, g).children().to_vec();
        assert_eq!(node(&u, kids[1]).children().len(), 0);
        assert_eq!(node(&u, kids[1]).size_of_set(), Some(0));
        assert!(node(&u, kids[0]).is_disabled() && node(&u, kids[2]).is_disabled());
    }
}

// ---- the sheet ---------------------------------------------------------------------------------

/// The marker's tile and the chip, as a caller draws them: a coloured square with an initial,
/// and a quiet chip.
fn stand_ins(p: &mut Painter, pal: &Palette, i: usize, parts: &Parts) {
    let hues: [Rgb; 6] = [
        [0x4F, 0x6B, 0xED],
        [0xC2, 0x4D, 0x3A],
        [0x2E, 0x8B, 0x57],
        [0x8A, 0x4F, 0xB8],
        [0xB0, 0x7A, 0x1E],
        [0x2A, 0x7F, 0x9E],
    ];
    p.rbox(parts.marker, MARKER_RADIUS, hues[i % hues.len()]);
    let initial = char::from(b'A' + (i % 26) as u8).to_string();
    p.text_center(
        Face::Semibold,
        11.0,
        parts.marker,
        &initial,
        [255, 255, 255],
    );
    let label = if i % 3 == 2 { "Leftovers" } else { "Available" };
    let w = p.measure(Face::Ui, 11.5, label) + 16.0;
    let chip = Rect::new(parts.chip.cx() - w / 2.0, parts.chip.y, w, CHIP_H);
    p.rbox(chip, 10.0, pal.line);
    p.rbox(chip.inset(1.0), 9.0, pal.hover);
    p.text_center(Face::Ui, 11.5, chip, label, pal.muted);
}

fn sheet(name: &str, tl: &Timeline<u32>, l: &Layout, pal: &Palette, scale: f32, look: Look) {
    let w = l.area.right() + 20.0;
    let h = l.area.y + HEIGHT + 18.0;
    let mut bmp = Bitmap::new((w * scale).ceil() as u32, (h * scale).ceil() as u32);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, w, h), pal.page);
        // The card: the area plus its padding.
        let card = pal.pane;
        p.rbox(l.area.inset(-8.0), 8.0, card);
        draw_timeline(&mut p, pal, tl, l, card, look, |p, i, parts| {
            stand_ins(p, pal, i, parts)
        });
    }
    let dir = std::path::Path::new(r"C:\Users\kaank\Desktop\toolkit-specimens-2026-12-03\tk22");
    std::fs::create_dir_all(dir).unwrap();
    bmp.write_png(&dir.join(name)).unwrap();
}

fn history(n: u32) -> Vec<Point<u32>> {
    const NAMES: [&str; 6] = [
        "Zoom Workplace",
        "Slack",
        "Microsoft Teams",
        "A very long program name",
        "Notepad++",
        "Steam",
    ];
    (0..n)
        .map(|i| Point::new(i, format!("{} Dec", i + 1), NAMES[i as usize % 6]))
        .collect()
}

#[test]
#[ignore = "writes PNGs for a person to look at"]
fn timeline_sheet() {
    for (name, pal) in palettes() {
        for (sfx, scale) in [("100", 1.0_f32), ("150", 1.5)] {
            let area = Rect::new(20.0, 18.0, 780.0, HEIGHT);
            let focused = Look {
                focused: true,
                ..Look::default()
            };
            // Six points that fit, the third selected and the fifth hovered.
            let mut tl = Timeline::new();
            tl.set_points(history(6));
            tl.select(2);
            let l = tl.layout(area);
            let (x, y) = over(&l, 4);
            tl.hover(&l, x, y);
            sheet(
                &format!("fit-{name}-{sfx}.png"),
                &tl,
                &l,
                &pal,
                scale,
                Look::default(),
            );
            tl.leave();
            sheet(
                &format!("fit-focus-{name}-{sfx}.png"),
                &tl,
                &l,
                &pal,
                scale,
                focused,
            );
            // Twenty at the newest end, then in the middle with both buttons live.
            let mut tl = Timeline::new();
            tl.set_points(history(20));
            tl.select(18);
            let l = tl.layout(area);
            sheet(
                &format!("newest-{name}-{sfx}.png"),
                &tl,
                &l,
                &pal,
                scale,
                focused,
            );
            tl.scroll.scroll_to((700.0, 0.0));
            let l = tl.layout(area);
            let (x, y) = over(&l, 8);
            tl.hover(&l, x, y);
            sheet(
                &format!("middle-{name}-{sfx}.png"),
                &tl,
                &l,
                &pal,
                scale,
                Look::default(),
            );
        }
    }
}

#[path = "timeline_p2_tests.rs"]
mod p2;
