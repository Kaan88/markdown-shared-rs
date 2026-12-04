//! Tests of a scroller's bar and of the scrolling of a drag held past a window's edge, on a
//! clock moved by hand. A bar's places come from the scroller's own geometry
//! ([`Scroller::bars`]) and the text's from the test's layout; no glyph width is read.

use super::tests::{Para, at, ctrl, shift, t};
use super::*;
use crate::scroll::{REPEAT_DELAY, REPEAT_INTERVAL};

/// A window 120 wide and 50 tall at the origin, holding a line of code, of content 600 wide.
struct Fence {
    code: Para,
    rect: Rect,
}

impl Fence {
    fn new() -> Fence {
        Fence {
            code: Para::new(
                "let a_line = of_code_that_is_longer_than_the_window(1, 2, 3);",
                None,
                1.0,
            ),
            rect: Rect::new(0.0, 0.0, 120.0, 50.0),
        }
    }

    fn scrollers(&self) -> [Scroller; 1] {
        [Scroller::across(1, self.rect, 600.0)]
    }

    /// The code's piece, as tall as the window so that it reaches into the bar's band.
    fn pieces(&self) -> [Piece<'_>; 1] {
        [Piece::text(
            7,
            Rect::new(0.0, 0.0, 600.0, 50.0),
            &self.code.layout,
            &self.code.text,
        )
        .in_scroller(1)]
    }
}

fn track_and_thumb(sc: &Scroller, offset: f32) -> (Rect, Rect) {
    sc.bars(offset).1.expect("an across bar")
}

#[test]
fn the_bar_band_takes_presses_away_from_the_text() {
    let f = Fence::new();
    let (scrollers, pieces) = (f.scrollers(), f.pieces());
    let flow = Flow::new(1.0, &pieces).scrollers(&scrollers);
    let (track, thumb) = track_and_thumb(&scrollers[0], 0.0);
    // The text's piece reaches under the band, but what shows there is the bar's.
    assert!(pieces[0].rect.bottom() > track.y);
    let (x, y) = (track.right() - 3.0, track.y + 6.0);
    let mut v = RichView::new();
    assert_eq!(v.cursor_at(&flow, x, y), Some(Cursor::Default));
    let out = v.press(&flow, x, y, Mods::default(), 1, t(0));
    assert!(out.taken());
    assert!(!v.has_selection());
    assert!(v.selection(&flow).is_none());
    // A drag out of the band selects nothing: the press started none.
    v.pointer_move(&flow, 40.0, 10.0, t(1));
    assert!(!v.has_selection());
    v.release(&flow, 40.0, 10.0);
    // The track beside the thumb paged once.
    assert_eq!(v.offset(1), 120.0);
    assert!(thumb.right() < x);
    // Just above the band the same column is the text: a press there is a caret.
    let mut w = RichView::new();
    w.press(&flow, 40.0, track.y - 3.0, Mods::default(), 1, t(0));
    w.pointer_move(&flow, 90.0, track.y - 3.0, t(1));
    assert!(w.has_selection());
    assert_eq!(w.cursor_at(&flow, 40.0, track.y - 3.0), Some(Cursor::Text));
    // Copy and Ctrl+A are untouched by a bar press.
    assert_eq!(v.key(&flow, &KeyName::Char('c'), ctrl()), Outcome::Unused);
}

#[test]
fn a_thumb_drag_moves_the_offset() {
    let f = Fence::new();
    let (scrollers, pieces) = (f.scrollers(), f.pieces());
    let flow = Flow::new(1.0, &pieces).scrollers(&scrollers);
    let (track, thumb) = track_and_thumb(&scrollers[0], 0.0);
    let grab = (thumb.x + thumb.w / 2.0, thumb.y + thumb.h / 2.0);
    let mut v = RichView::new();
    assert!(
        v.press(&flow, grab.0, grab.1, Mods::default(), 1, t(0))
            .taken()
    );
    // The content does not jump on the press.
    assert_eq!(v.offset(1), 0.0);
    let by = 20.0;
    assert_eq!(
        v.pointer_move(&flow, grab.0 + by, grab.1, t(1)),
        Outcome::Redraw
    );
    let room = track.w - thumb.w;
    let want = by / room * scrollers[0].max_offset();
    assert!(
        (v.offset(1) - want).abs() < 0.5,
        "{} against {want}",
        v.offset(1)
    );
    // It keeps following when the pointer leaves the bar, and stops at the end.
    v.pointer_move(&flow, grab.0 + by, 300.0, t(2));
    assert!((v.offset(1) - want).abs() < 0.5);
    v.pointer_move(&flow, 5000.0, 300.0, t(3));
    assert_eq!(v.offset(1), scrollers[0].max_offset());
    assert!(!v.has_selection());
    assert!(v.release(&flow, 5000.0, 300.0).taken());
    // Let go: further moves scroll nothing.
    let was = v.offset(1);
    v.pointer_move(&flow, grab.0, grab.1, t(4));
    assert_eq!(v.offset(1), was);
}

#[test]
fn cancel_ends_a_held_bar() {
    let f = Fence::new();
    let (scrollers, pieces) = (f.scrollers(), f.pieces());
    let flow = Flow::new(1.0, &pieces).scrollers(&scrollers);
    let (_, thumb) = track_and_thumb(&scrollers[0], 0.0);
    let grab = (thumb.x + 4.0, thumb.y + 4.0);
    let mut v = RichView::new();
    v.press(&flow, grab.0, grab.1, Mods::default(), 1, t(0));
    v.pointer_move(&flow, grab.0 + 10.0, grab.1, t(1));
    let was = v.offset(1);
    assert!(was > 0.0);
    assert!(v.cancel());
    v.pointer_move(&flow, grab.0 + 40.0, grab.1, t(2));
    assert_eq!(v.offset(1), was, "the lost press holds nothing");
    v.leave();
    assert!(!v.cancel());
    // A track press waiting to repeat is let go too.
    let (track, _) = track_and_thumb(&scrollers[0], v.offset(1));
    v.press(
        &flow,
        track.right() - 3.0,
        track.y + 6.0,
        Mods::default(),
        1,
        t(10),
    );
    assert!(v.deadline().is_some());
    assert!(v.cancel());
    assert_eq!(v.deadline(), None);
}

#[test]
fn a_held_track_pages_again_after_its_delay_and_then_at_its_interval() {
    let f = Fence::new();
    let (scrollers, pieces) = (f.scrollers(), f.pieces());
    let flow = Flow::new(1.0, &pieces).scrollers(&scrollers);
    let (track, _) = track_and_thumb(&scrollers[0], 0.0);
    let mut v = RichView::new();
    assert_eq!(v.deadline(), None);
    v.press(
        &flow,
        track.right() - 3.0,
        track.y + 6.0,
        Mods::default(),
        1,
        t(0),
    );
    assert_eq!(v.offset(1), 120.0);
    assert_eq!(v.deadline(), Some(t(0) + REPEAT_DELAY));
    assert_eq!(v.tick(&flow, t(0) + REPEAT_DELAY / 2), Outcome::Unused);
    assert_eq!(v.tick(&flow, t(0) + REPEAT_DELAY), Outcome::Redraw);
    assert_eq!(v.offset(1), 240.0);
    assert_eq!(v.deadline(), Some(t(0) + REPEAT_DELAY + REPEAT_INTERVAL));
    assert_eq!(
        v.tick(&flow, t(0) + REPEAT_DELAY + REPEAT_INTERVAL),
        Outcome::Redraw
    );
    assert_eq!(v.offset(1), 360.0);
    v.release(&flow, track.right() - 3.0, track.y + 6.0);
    assert_eq!(v.deadline(), None);
    assert_eq!(v.tick(&flow, t(5000)), Outcome::Unused);
}

/// A drag that starts in the code, 60 px in and above the bar.
fn start_drag(v: &mut RichView, flow: &Flow) {
    assert!(v.press(flow, 60.0, 10.0, Mods::default(), 1, t(0)).taken());
}

#[test]
fn edge_autoscroll_moves_on_tick_and_stops_when_the_pointer_returns() {
    let f = Fence::new();
    let (scrollers, pieces) = (f.scrollers(), f.pieces());
    let flow = Flow::new(1.0, &pieces).scrollers(&scrollers);
    let mut v = RichView::new();
    start_drag(&mut v, &flow);
    assert_eq!(v.deadline(), None);
    // Beyond the right edge: it scrolls at once and asks to be woken in 16 ms.
    assert_eq!(v.pointer_move(&flow, 140.0, 10.0, t(0)), Outcome::Redraw);
    let first = v.offset(1);
    assert!(first > 0.0 && first <= 24.0, "{first}");
    assert_eq!(v.deadline(), Some(t(16)));
    let caret = v.selection(&flow).expect("a selection").1.1;
    assert_eq!(v.tick(&flow, t(10)), Outcome::Unused);
    assert_eq!(v.tick(&flow, t(16)), Outcome::Redraw);
    assert!(v.offset(1) > first);
    assert_eq!(v.deadline(), Some(t(32)));
    // The selection followed the pointer along the line.
    assert!(v.selection(&flow).expect("a selection").1.1 > caret);
    // Back inside the window: nothing is due any more.
    v.pointer_move(&flow, 60.0, 10.0, t(20));
    assert_eq!(v.deadline(), None);
    let held = v.offset(1);
    assert_eq!(v.tick(&flow, t(100)), Outcome::Unused);
    assert_eq!(v.offset(1), held);
    // Out again, then the button goes up: the deadline goes with it.
    v.pointer_move(&flow, 140.0, 10.0, t(120));
    assert!(v.deadline().is_some());
    v.release(&flow, 140.0, 10.0);
    assert_eq!(v.deadline(), None);
}

#[test]
fn a_drag_past_the_left_edge_scrolls_back_and_stops_at_the_start() {
    let f = Fence::new();
    let (scrollers, pieces) = (f.scrollers(), f.pieces());
    let flow = Flow::new(1.0, &pieces).scrollers(&scrollers);
    let mut v = RichView::new();
    v.set_offset(1, 30.0);
    start_drag(&mut v, &flow);
    v.pointer_move(&flow, -40.0, 10.0, t(0));
    assert_eq!(v.offset(1), 6.0, "a step of at most 24 px");
    assert_eq!(v.deadline(), Some(t(16)));
    v.tick(&flow, t(16));
    assert_eq!(v.offset(1), 0.0);
    assert_eq!(v.deadline(), None, "nothing more to scroll");
    // And at the far end going right: no deadline either.
    let mut w = RichView::new();
    w.set_offset(1, scrollers[0].max_offset());
    start_drag(&mut w, &flow);
    w.pointer_move(&flow, 200.0, 10.0, t(0));
    assert_eq!(w.deadline(), None);
    assert_eq!(w.offset(1), scrollers[0].max_offset());
}

#[test]
fn moves_on_the_same_side_inside_the_interval_do_not_scroll_again() {
    let f = Fence::new();
    let (scrollers, pieces) = (f.scrollers(), f.pieces());
    let flow = Flow::new(1.0, &pieces).scrollers(&scrollers);
    let mut v = RichView::new();
    start_drag(&mut v, &flow);
    v.pointer_move(&flow, 130.0, 10.0, t(0));
    let once = v.offset(1);
    v.pointer_move(&flow, 135.0, 10.0, t(5));
    v.pointer_move(&flow, 137.0, 12.0, t(9));
    assert_eq!(v.offset(1), once);
    // Past the interval a move scrolls again, without waiting for the tick.
    v.pointer_move(&flow, 137.0, 12.0, t(17));
    assert!(v.offset(1) > once);
}

#[test]
fn a_down_scroller_scrolls_down_for_a_drag_below_its_window_and_has_its_own_bar() {
    let details = Para::new("one\ntwo\nthree\nfour\nfive\nsix\nseven\neight", None, 1.0);
    let rect = Rect::new(0.0, 0.0, 140.0, 44.0);
    let scrollers = [Scroller::down(3, rect, details.height())];
    let pieces = [Piece::text(
        1,
        Rect::new(0.0, 0.0, 128.0, details.height()),
        &details.layout,
        &details.text,
    )
    .in_scroller(3)];
    let flow = Flow::new(1.0, &pieces).scrollers(&scrollers);
    let mut v = RichView::new();
    v.press(&flow, 10.0, 5.0, Mods::default(), 1, t(0));
    v.pointer_move(&flow, 10.0, 80.0, t(0));
    assert!(v.offset(3) > 0.0);
    assert_eq!(v.deadline(), Some(t(16)));
    v.release(&flow, 10.0, 80.0);
    // The bar is on the right: a thumb drag moves it down.
    let (track, thumb) = scrollers[0].bars(v.offset(3)).0.expect("a down bar");
    let before = v.offset(3);
    let grab = (thumb.x + 3.0, thumb.y + thumb.h / 2.0);
    v.press(&flow, grab.0, grab.1, Mods::default(), 1, t(100));
    v.pointer_move(&flow, grab.0, grab.1 + 5.0, t(101));
    v.release(&flow, grab.0, grab.1 + 5.0);
    assert!(v.offset(3) != before || thumb.bottom() >= track.bottom() - 0.5);
    assert!(!v.has_selection() || v.selection(&flow).is_some());
    // The bar's band is not text: the click there is not a caret.
    assert_eq!(
        v.cursor_at(&flow, track.x + 3.0, track.y + 8.0),
        Some(Cursor::Default)
    );
}

#[test]
fn a_scroller_that_fits_has_no_bar_and_no_edge_scroll() {
    let f = Fence::new();
    let scrollers = [Scroller::across(1, f.rect, 100.0)];
    let pieces = f.pieces();
    let flow = Flow::new(1.0, &pieces).scrollers(&scrollers);
    let mut v = RichView::new();
    v.press(&flow, 60.0, 45.0, Mods::default(), 1, t(0));
    assert!(v.drag.is_some(), "the band is text while there is no bar");
    v.pointer_move(&flow, 400.0, 10.0, t(1));
    assert_eq!(v.deadline(), None);
    assert_eq!(v.offset(1), 0.0);
    assert_eq!(v.tick(&flow, t(100)), Outcome::Unused);
}

#[test]
fn a_bar_whose_scroller_leaves_the_flow_lets_go() {
    let f = Fence::new();
    let (scrollers, pieces) = (f.scrollers(), f.pieces());
    let flow = Flow::new(1.0, &pieces).scrollers(&scrollers);
    let (_, thumb) = track_and_thumb(&scrollers[0], 0.0);
    let mut v = RichView::new();
    v.press(
        &flow,
        thumb.x + 4.0,
        thumb.y + 4.0,
        Mods::default(),
        1,
        t(0),
    );
    let gone = Flow::new(1.0, &[]);
    assert_eq!(v.pointer_move(&gone, 50.0, 10.0, t(1)), Outcome::Redraw);
    assert!(!v.cancel());
    assert_eq!(v.tick(&gone, t(1000)), Outcome::Unused);
    // The arrows and Shift are still the caller's.
    assert_eq!(v.key(&flow, &KeyName::Left, shift()), Outcome::Unused);
    // Mixed in at random: the offsets stay inside the content.
    let a = at(&f.code, (0.0, 0.0), 3);
    v.press(&flow, a.0, a.1, Mods::default(), 1, t(2000));
    v.pointer_move(&flow, -1.0e9, 10.0, t(2001));
    v.pointer_move(&flow, 1.0e9, 10.0, t(2020));
    assert!(v.offset(1) <= scrollers[0].max_offset() + 0.01);
}
