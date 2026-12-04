//! Tests for the mouse on the scrollbars ([`BarPointer`]) and for `ScrollArea`'s use of it.
//! Nothing here depends on a font or on where a glyph falls: the arithmetic is checked against a
//! second way of working it out, time is a hand-made `Instant`, and drawing is read back as
//! pixels.

use super::*;
use crate::anim::Animator;
use crate::gfx::{Gfx, Painter};
use crate::keys::{KeyName, Mods};
use crate::scroll::{offset_for_hthumb, offset_for_thumb, scrollbars};
use crate::scrollarea::{self, LINE, ScrollArea};
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const AREA: Rect = Rect::new(10.0, 20.0, 300.0, 200.0);

#[test]
fn a_disappearing_thumb_keeps_its_release_and_suppresses_hover() {
    let mut v = vp();
    let mut p = BarPointer::new();
    let b = bars_of(&v);
    let (x, y) = mid(down(b).1);
    assert!(p.press(&mut v, b, x, y, t0()).over);
    assert!(p.pointer_move(&mut v, (None, None), x, y).over);
    assert_eq!(p.held(), None);
    assert!(!p.pointer_move(&mut v, b, x, y).over);
    assert_eq!(p.hovered(), None);
    assert!(p.release(b, x, y).over);
    assert_eq!(p.hovered(), Some(Bar::Down));
    assert!(!p.release(b, x, y).over);
}

fn vp() -> Viewport {
    Viewport::new((1000.0, 2000.0), (300.0, 200.0))
}

fn bars_of(vp: &Viewport) -> Bars {
    vp.bars(AREA)
}

fn t0() -> Instant {
    Instant::now()
}

/// A small deterministic generator: numbers in `[0, 1)`.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The middle of a rectangle.
fn mid(r: Rect) -> (f32, f32) {
    (r.cx(), r.cy())
}

fn down(b: Bars) -> (Rect, Rect) {
    b.0.expect("a vertical bar")
}

fn across(b: Bars) -> (Rect, Rect) {
    b.1.expect("a horizontal bar")
}

// ---- A1: the thumb -----------------------------------------------------------------------

#[test]
fn a_press_on_the_thumb_moves_nothing_until_the_pointer_moves() {
    for bar in [Bar::Down, Bar::Across] {
        let mut v = vp();
        v.offset = (333.3, 444.4);
        let before = v.offset;
        let b = bars_of(&v);
        let thumb = if bar == Bar::Down {
            down(b).1
        } else {
            across(b).1
        };
        let (x, y) = mid(thumb);
        let mut p = BarPointer::new();
        let out = p.press(&mut v, b, x, y, t0());
        assert!(out.over && out.changed && !out.scrolled);
        assert_eq!(p.dragging(), Some(bar));
        // A move that stays on the same coordinate along the bar moves nothing, whatever it does
        // across it.
        let across_it = if bar == Bar::Down {
            (x - 3.0, y)
        } else {
            (x, y - 2.0)
        };
        let bs = bars_of(&v);
        let out = p.pointer_move(&mut v, bs, across_it.0, across_it.1);
        assert!(out.over && !out.scrolled);
        let out = p.release(bars_of(&v), x, y);
        assert!(out.over && out.changed);
        assert_eq!(v.offset.0.to_bits(), before.0.to_bits());
        assert_eq!(v.offset.1.to_bits(), before.1.to_bits());
    }
}

#[test]
fn a_drag_moves_the_content_in_proportion_to_the_pointer() {
    let mut rng = Lcg(7);
    for bar in [Bar::Down, Bar::Across] {
        for _ in 0..40 {
            let mut v = vp();
            v.offset = (rng.next() * 700.0, rng.next() * 1800.0);
            let b = bars_of(&v);
            let (track, thumb) = if bar == Bar::Down { down(b) } else { across(b) };
            let (px, py) = (thumb.cx(), thumb.cy());
            let mut p = BarPointer::new();
            let _ = p.press(&mut v, b, px, py, t0());
            let c = (rng.next() * 400.0 - 100.0) as f32;
            let (x, y) = if bar == Bar::Down { (px, c) } else { (c, py) };
            let bs = bars_of(&v);
            let out = p.pointer_move(&mut v, bs, x, y);
            assert!(out.over);
            // The same by the toolkit's older function: the thumb's edge goes where the pointer
            // less the grab is.
            let want = if bar == Bar::Down {
                offset_for_thumb(track, thumb.h, c - (py - thumb.y), 2000.0, 200.0)
            } else {
                offset_for_hthumb(track, thumb.w, c - (px - thumb.x), 1000.0, 300.0)
            };
            let got = if bar == Bar::Down { v.at().1 } else { v.at().0 };
            assert!(
                (got - f64::from(want)).abs() < 0.5,
                "{bar:?}: got {got}, older function {want}"
            );
        }
    }
}

#[test]
fn the_drag_keeps_going_outside_the_bar_and_the_window() {
    let mut v = vp();
    let b = bars_of(&v);
    let (x, y) = mid(down(b).1);
    let mut p = BarPointer::new();
    let _ = p.press(&mut v, b, x, y, t0());
    let bs = bars_of(&v);
    let out = p.pointer_move(&mut v, bs, x - 500.0, -1e4);
    assert!(out.over && !out.scrolled);
    assert_eq!(v.at().1, 0.0);
    let bs = bars_of(&v);
    let out = p.pointer_move(&mut v, bs, x + 900.0, 1e6);
    assert!(out.over && out.scrolled);
    assert_eq!(v.at().1, 1800.0);
    // Not a number: ignored, still the bar's.
    let bs = bars_of(&v);
    let out = p.pointer_move(&mut v, bs, f32::NAN, f32::INFINITY);
    assert!(out.over && !out.scrolled);
    assert_eq!(v.at().1, 1800.0);
    let out = p.release(bars_of(&v), -50.0, -50.0);
    assert!(out.over);
}

#[test]
fn a_drag_over_a_hundred_million_pixels_is_worked_out_in_f64() {
    let mut v = Viewport::new((0.0, 1e8), (0.0, 200.0));
    let b = (v.bars(AREA).0, None);
    let (track, thumb) = down(b);
    let (x, y) = mid(thumb);
    let mut p = BarPointer::new();
    let _ = p.press(&mut v, b, x, y, t0());
    let grab = f64::from(y) - f64::from(thumb.y);
    let room = f64::from(track.h) - f64::from(thumb.h);
    let max = 1e8 - 200.0;
    let mut last: Option<f64> = None;
    for k in 0..6 {
        let c = y + 10.0 + k as f32;
        let bs = (v.bars(AREA).0, None);
        let _ = p.pointer_move(&mut v, bs, x, c);
        let want = ((f64::from(c) - grab - f64::from(track.y)) / room).clamp(0.0, 1.0) * max;
        assert_eq!(v.at().1, want, "pointer at {c}");
        if let Some(l) = last {
            // One pixel of the pointer is max / room of the content, which an f32 offset (steps of
            // 8 at this size) could not keep apart from its neighbours.
            assert!((v.at().1 - l - max / room).abs() < 1e-3);
        }
        last = Some(v.at().1);
    }
    let bs = (v.bars(AREA).0, None);
    let _ = p.pointer_move(&mut v, bs, x, 1e9);
    assert_eq!(v.at().1, max);
    let bs = (v.bars(AREA).0, None);
    let _ = p.pointer_move(&mut v, bs, x, -1e9);
    assert_eq!(v.at().1, 0.0);
}

#[test]
fn content_that_shrinks_mid_drag_keeps_the_offset_inside_and_a_bar_that_vanishes_ends_the_hold() {
    let mut v = vp();
    let b = bars_of(&v);
    let (x, y) = mid(down(b).1);
    let mut p = BarPointer::new();
    let _ = p.press(&mut v, b, x, y, t0());
    let bs = bars_of(&v);
    let _ = p.pointer_move(&mut v, bs, x, y + 60.0);
    assert!(v.at().1 > 0.0);
    // The content shrinks but still scrolls.
    v.content.1 = 500.0;
    let bs = bars_of(&v);
    let out = p.pointer_move(&mut v, bs, x, 1e6);
    assert!(out.over);
    assert_eq!(v.at().1, 300.0);
    // The content now fits: the bar is gone, the hold ends, the offset is inside.
    v.content.1 = 150.0;
    let bs = bars_of(&v);
    let out = p.pointer_move(&mut v, bs, x, y);
    assert!(out.over && out.changed);
    assert_eq!(p.held(), None);
    assert_eq!(v.at().1, 0.0);
    assert_eq!(p.dragging(), None);
}

// ---- A2: the track -----------------------------------------------------------------------

/// A point on the track before the thumb, and one after it, of `bar`.
fn beside(b: Bars, bar: Bar) -> ((f32, f32), (f32, f32)) {
    let (track, thumb) = if bar == Bar::Down { down(b) } else { across(b) };
    if bar == Bar::Down {
        (
            (track.cx(), (track.y + thumb.y) / 2.0),
            (track.cx(), (thumb.bottom() + track.bottom()) / 2.0),
        )
    } else {
        (
            ((track.x + thumb.x) / 2.0, track.cy()),
            ((thumb.right() + track.right()) / 2.0, track.cy()),
        )
    }
}

#[test]
fn a_press_on_the_track_pages_once_toward_the_press() {
    for bar in [Bar::Down, Bar::Across] {
        let mut v = vp();
        v.offset = (400.0, 900.0);
        let b = bars_of(&v);
        let (_, after) = beside(b, bar);
        let view = if bar == Bar::Down { 200.0 } else { 300.0 };
        let at = |v: &Viewport| if bar == Bar::Down { v.at().1 } else { v.at().0 };
        let start = at(&v);
        let mut p = BarPointer::new();
        let now = t0();
        let out = p.press(&mut v, b, after.0, after.1, now);
        assert!(out.over && out.changed && out.scrolled);
        assert_eq!(at(&v), start + view);
        assert_eq!(p.held(), Some(BarHit::After(bar)));
        assert_eq!(p.deadline(), Some(now + REPEAT_DELAY));
        let _ = p.release(bars_of(&v), after.0, after.1);
        let (before, _) = beside(bars_of(&v), bar);
        let bs = bars_of(&v);
        let out = p.press(&mut v, bs, before.0, before.1, now);
        assert!(out.scrolled);
        assert_eq!(at(&v), start);
        assert_eq!(p.held(), Some(BarHit::Before(bar)));
    }
}

#[test]
fn a_scroll_areas_track_page_is_what_page_down_moves() {
    let mut a = ScrollArea::new();
    a.set_view((300.0, 200.0));
    a.set_content((1000.0, 2000.0));
    let mut keyed = a;
    assert!(keyed.key(KeyName::PageDown, Mods::default()));
    let area = Rect::new(0.0, 0.0, 300.0, 200.0);
    let (_, after) = beside(a.bars(area), Bar::Down);
    let out = a.pointer_press(area, after.0, after.1, t0());
    assert!(out.scrolled);
    assert_eq!(a.offset().1, keyed.offset().1);
    assert_eq!(a.offset().1, 200.0 - LINE);
}

#[test]
fn a_default_scroll_area_is_a_new_one_and_pages_as_page_down_does() {
    assert_eq!(ScrollArea::default(), ScrollArea::new());
    for view in [200.0, 60.0, 40.0] {
        let mut a = ScrollArea::default();
        a.set_view((300.0, view));
        // Narrow, so that only the vertical bar shows and the track is all there is.
        a.set_content((100.0, 2000.0));
        let mut keyed = a;
        assert!(keyed.key(KeyName::PageDown, Mods::default()));
        let area = Rect::new(0.0, 0.0, 300.0, view as f32);
        let (_, after) = beside(a.bars(area), Bar::Down);
        let out = a.pointer_press(area, after.0, after.1, t0());
        assert!(out.scrolled, "view {view}");
        assert_eq!(a.offset().1, keyed.offset().1, "view {view}");
    }
}

#[test]
fn a_timing_too_long_to_add_never_repeats_and_does_not_panic() {
    let mut v = vp();
    let (track, _) = down(bars_of(&v));
    let bs = bars_of(&v);
    let mut p = BarPointer::new().timing(Duration::MAX, Duration::MAX);
    let now = t0();
    let out = p.press(&mut v, bs, track.cx(), track.bottom() - 1.0, now);
    assert!(out.scrolled);
    let bs = bars_of(&v);
    assert_eq!(
        p.tick(&mut v, bs, now + Duration::from_secs(3600)),
        BarOutcome::default()
    );
    // A zero delay with an interval too long repeats once and then not at all.
    let mut p = BarPointer::new().timing(Duration::ZERO, Duration::MAX);
    let bs = bars_of(&v);
    let _ = p.press(&mut v, bs, track.cx(), track.bottom() - 1.0, now);
    let bs = bars_of(&v);
    let _ = p.tick(&mut v, bs, now);
    let bs = bars_of(&v);
    let _ = p.tick(&mut v, bs, now + Duration::from_secs(3600));
}

#[test]
fn a_press_taken_elsewhere_keeps_the_bars_from_hovering_until_it_is_released() {
    let mut v = vp();
    let b = bars_of(&v);
    let (x, y) = mid(down(b).1);
    let mut p = BarPointer::new();
    // Hovered, then a press elsewhere, then the pointer crosses the bar.
    let _ = p.pointer_move(&mut v, b, x, y);
    assert_eq!(p.hovered(), Some(Bar::Down));
    let _ = p.press(&mut v, b, 1.0, 1.0, t0());
    let out = p.pointer_move(&mut v, b, x, y);
    assert!(!out.over && out.changed);
    let out = p.pointer_move(&mut v, b, x, y);
    assert_eq!(out, BarOutcome::default());
    assert_eq!(p.hovered(), None);
    assert_eq!(p.active(), (false, false));
    // Released, the bar hovers again.
    let _ = p.release(b, x, y);
    let out = p.pointer_move(&mut v, b, x, y);
    assert!(out.over && out.changed);
    // A cancel ends it too.
    let _ = p.press(&mut v, b, 1.0, 1.0, t0());
    let _ = p.cancel();
    assert!(p.pointer_move(&mut v, b, x, y).over);
}

#[test]
fn a_held_track_waits_the_delay_then_repeats_at_the_interval() {
    let mut v = vp();
    let b = bars_of(&v);
    // The bottom of the track: the thumb will not reach the pointer in a few pages.
    let (track, _) = down(b);
    let (x, y) = (track.cx(), track.bottom() - 1.0);
    let mut p = BarPointer::new();
    let now = t0();
    let _ = p.press(&mut v, b, x, y, now);
    let first = v.at().1;
    assert_eq!(first, 200.0);
    let bs = bars_of(&v);
    let out = p.tick(&mut v, bs, now + Duration::from_millis(199));
    assert!(!out.scrolled);
    assert_eq!(v.at().1, first);
    let bs = bars_of(&v);
    let out = p.tick(&mut v, bs, now + Duration::from_millis(200));
    assert!(out.over && out.scrolled && out.changed);
    assert_eq!(v.at().1, 400.0);
    assert_eq!(p.deadline(), Some(now + Duration::from_millis(250)));
    let bs = bars_of(&v);
    let out = p.tick(&mut v, bs, now + Duration::from_millis(249));
    assert!(!out.scrolled);
    let bs = bars_of(&v);
    let out = p.tick(&mut v, bs, now + Duration::from_millis(250));
    assert!(out.scrolled);
    assert_eq!(v.at().1, 600.0);
}

#[test]
fn the_repeat_stops_when_the_thumb_reaches_the_pointer() {
    let mut v = vp();
    let b = bars_of(&v);
    let (track, thumb) = down(b);
    // Just below the thumb: the first page carries the thumb past it.
    let (x, y) = (track.cx(), thumb.bottom() + 3.0);
    let mut p = BarPointer::new();
    let now = t0();
    let _ = p.press(&mut v, b, x, y, now);
    let (_, thumb) = down(bars_of(&v));
    assert!(thumb.bottom() > y);
    let before = v.at().1;
    let bs = bars_of(&v);
    let out = p.tick(&mut v, bs, now + REPEAT_DELAY);
    assert!(!out.scrolled);
    assert_eq!(v.at().1, before);
    assert_eq!(p.deadline(), None);
    // Moving the pointer back down the track does not start it again.
    let bs = bars_of(&v);
    let _ = p.pointer_move(&mut v, bs, x, track.bottom() - 1.0);
    let bs = bars_of(&v);
    let out = p.tick(&mut v, bs, now + Duration::from_secs(5));
    assert!(!out.scrolled);
    assert_eq!(p.deadline(), None);
}

#[test]
fn the_repeat_stops_at_the_end() {
    let mut v = vp();
    v.offset.1 = 1700.0;
    let b = bars_of(&v);
    let (track, _) = down(b);
    let mut p = BarPointer::new();
    let now = t0();
    let _ = p.press(&mut v, b, track.cx(), track.bottom() - 1.0, now);
    assert_eq!(v.at().1, 1800.0);
    let bs = bars_of(&v);
    let out = p.tick(&mut v, bs, now + REPEAT_DELAY);
    assert!(!out.scrolled);
    assert_eq!(p.deadline(), None);
    // The same at the start, paging back.
    let mut v = vp();
    v.offset.1 = 100.0;
    let (track, _) = down(bars_of(&v));
    let bs = bars_of(&v);
    let _ = p.press(&mut v, bs, track.cx(), track.y + 1.0, now);
    assert_eq!(v.at().1, 0.0);
    let bs = bars_of(&v);
    let _ = p.tick(&mut v, bs, now + REPEAT_DELAY);
    assert_eq!(p.deadline(), None);
}

#[test]
fn a_release_ends_the_repeat() {
    let mut v = vp();
    let b = bars_of(&v);
    let (track, _) = down(b);
    let mut p = BarPointer::new();
    let now = t0();
    let _ = p.press(&mut v, b, track.cx(), track.bottom() - 1.0, now);
    assert!(p.deadline().is_some());
    let out = p.release(bars_of(&v), track.cx(), track.bottom() - 1.0);
    assert!(out.over && out.changed);
    assert_eq!(p.deadline(), None);
    assert_eq!(p.held(), None);
    let at = v.at().1;
    let bs = bars_of(&v);
    let out = p.tick(&mut v, bs, now + Duration::from_secs(1));
    assert!(!out.scrolled);
    assert_eq!(v.at().1, at);
}

#[test]
fn timing_and_overlap_builders_take_nonsense_as_zero() {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -5.0, 0.0] {
        assert_eq!(BarPointer::new().overlap(bad).overlap_px(), 0.0);
    }
    assert_eq!(BarPointer::new().overlap(24.0).overlap_px(), 24.0);
    assert_eq!(BarPointer::default(), BarPointer::new());
    assert_eq!(BarPointer::new().timer(), BAR_TIMER);
    assert_eq!(BarPointer::new().timer_name("mine").timer(), "mine");
    // A page is at least a pixel, whatever the overlap.
    let mut v = vp();
    let (track, _) = down(bars_of(&v));
    let mut p = BarPointer::new().overlap(500.0);
    let bs = bars_of(&v);
    let out = p.press(&mut v, bs, track.cx(), track.bottom() - 1.0, t0());
    assert!(out.scrolled);
    assert_eq!(v.at().1, 1.0);
    // A timing of nothing repeats at once and still stops.
    let mut p = BarPointer::new().timing(Duration::ZERO, Duration::ZERO);
    let now = t0();
    let bs = bars_of(&v);
    let _ = p.press(&mut v, bs, track.cx(), track.bottom() - 1.0, now);
    assert_eq!(p.deadline(), Some(now));
    let bs = bars_of(&v);
    let out = p.tick(&mut v, bs, now);
    assert!(out.scrolled);
    assert_eq!(p.deadline(), Some(now));
}

// ---- A3: cancel --------------------------------------------------------------------------

#[test]
fn a_cancel_keeps_the_offset_drops_the_hold_and_a_late_release_is_not_taken() {
    let mut v = vp();
    let b = bars_of(&v);
    let (x, y) = mid(down(b).1);
    let mut p = BarPointer::new();
    let _ = p.press(&mut v, b, x, y, t0());
    let bs = bars_of(&v);
    let _ = p.pointer_move(&mut v, bs, x, y + 40.0);
    let at = v.offset;
    assert!(p.cancel());
    assert_eq!(v.offset, at);
    assert_eq!(p.held(), None);
    assert_eq!(p.hovered(), None);
    // Nothing more to drop.
    assert!(!p.cancel());
    // The next move over the bar hovers and scrolls nothing, and the release is not the bar's.
    let bs = bars_of(&v);
    let out = p.pointer_move(&mut v, bs, x, y + 100.0);
    assert!(!out.scrolled);
    assert_eq!(v.offset, at);
    let out = p.release(bars_of(&v), x, y + 100.0);
    assert_eq!(out, BarOutcome::default());
}

#[test]
fn leaving_the_window_clears_the_hover_and_keeps_a_held_thumb() {
    let mut v = vp();
    let b = bars_of(&v);
    let (x, y) = mid(down(b).1);
    let mut p = BarPointer::new();
    let _ = p.pointer_move(&mut v, b, x, y);
    assert_eq!(p.hovered(), Some(Bar::Down));
    assert!(p.leave());
    assert!(!p.leave());
    let _ = p.press(&mut v, b, x, y, t0());
    let _ = p.leave();
    assert_eq!(p.dragging(), Some(Bar::Down));
    assert_eq!(p.active(), (true, false));
}

// ---- A4: what is the bar's ---------------------------------------------------------------

#[test]
fn a_press_on_either_bar_is_over_and_one_beside_it_is_not() {
    let mut v = vp();
    let b = bars_of(&v);
    let (track, _) = down(b);
    let mut p = BarPointer::new();
    let out = p.press(&mut v, b, track.x, track.cy(), t0());
    assert!(out.over);
    let _ = p.release(b, track.x, track.cy());
    let out = p.press(&mut v, b, track.x - 1.0, track.cy(), t0());
    assert_eq!(out, BarOutcome::default());
    let (track, _) = across(b);
    let out = p.press(&mut v, b, track.cx(), track.y, t0());
    assert!(out.over);
    let _ = p.release(b, track.cx(), track.y);
    let out = p.press(&mut v, b, track.cx(), track.y - 1.0, t0());
    assert_eq!(out, BarOutcome::default());
    assert_eq!(bar_at(b, track.cx(), track.y - 1.0), None);
}

#[test]
fn the_corner_square_is_neither_bar() {
    let mut v = vp();
    let b = bars_of(&v);
    let (cx, cy) = (AREA.right() - 6.0, AREA.bottom() - 6.0);
    assert_eq!(bar_at(b, cx, cy), None);
    let mut p = BarPointer::new();
    let out = p.press(&mut v, b, cx, cy, t0());
    assert_eq!(out, BarOutcome::default());
    assert!(!p.other_press(b, cx, cy).over);
}

#[test]
fn a_right_press_on_the_bar_is_over_and_moves_nothing() {
    let mut v = vp();
    v.offset = (50.0, 60.0);
    let b = bars_of(&v);
    let p = BarPointer::new();
    for (x, y) in [mid(down(b).1), mid(across(b).0)] {
        let out = p.other_press(b, x, y);
        assert!(out.over && !out.changed && !out.scrolled);
    }
    assert!(!p.other_press(b, 20.0, 30.0).over);
    assert_eq!(p, BarPointer::new());
    assert_eq!(v.offset, (50.0, 60.0));
}

#[test]
fn the_release_of_a_taken_press_is_over() {
    let mut v = vp();
    let b = bars_of(&v);
    let (x, y) = mid(down(b).1);
    let mut p = BarPointer::new();
    let _ = p.press(&mut v, b, x, y, t0());
    let out = p.release(b, 5.0, 5.0);
    assert!(out.over && out.changed);
    assert_eq!(p.hovered(), None);
}

#[test]
fn underneath_clears_the_row_hover_over_the_bar() {
    let over = BarOutcome {
        over: true,
        ..BarOutcome::default()
    };
    assert_eq!(over.underneath(Some(3)), None);
    assert_eq!(BarOutcome::default().underneath(Some(3)), Some(3));
    assert_eq!(BarOutcome::default().underneath::<u8>(None), None);
    assert!(over.taken());
    assert!(!BarOutcome::default().taken());
    assert!(!BarOutcome::default().redraw());
    let moved = BarOutcome {
        scrolled: true,
        ..BarOutcome::default()
    };
    assert!(moved.redraw());
}

#[test]
fn hover_changes_redraw_only_when_the_bar_under_the_pointer_changes() {
    let mut v = vp();
    let b = bars_of(&v);
    let (d, a) = (mid(down(b).1), mid(across(b).1));
    let mut p = BarPointer::new();
    let out = p.pointer_move(&mut v, b, d.0, d.1);
    assert!(out.over && out.changed);
    assert_eq!(p.active(), (true, false));
    let out = p.pointer_move(&mut v, b, d.0, d.1 + 5.0);
    assert!(out.over && !out.changed);
    let out = p.pointer_move(&mut v, b, a.0, a.1);
    assert!(out.over && out.changed);
    assert_eq!(p.active(), (false, true));
    let out = p.pointer_move(&mut v, b, 15.0, 30.0);
    assert!(!out.over && out.changed);
    let out = p.pointer_move(&mut v, b, 16.0, 31.0);
    assert!(!out.over && !out.changed);
    // Nothing to hover when there are no bars, and a point that is not a number is on nothing.
    let out = p.pointer_move(&mut v, (None, None), d.0, d.1);
    assert_eq!(out, BarOutcome::default());
    let out = p.pointer_move(&mut v, b, f32::NAN, d.1);
    assert_eq!(out, BarOutcome::default());
}

// ---- A5: the inset -----------------------------------------------------------------------

#[test]
fn scrollbars_inset_with_no_ends_is_scrollbars() {
    let mut rng = Lcg(99);
    for _ in 0..400 {
        let area = Rect::new(
            (rng.next() * 100.0) as f32,
            (rng.next() * 100.0) as f32,
            (rng.next() * 500.0) as f32,
            (rng.next() * 500.0) as f32,
        );
        let content = ((rng.next() * 2000.0) as f32, (rng.next() * 2000.0) as f32);
        let view = ((rng.next() * 600.0) as f32, (rng.next() * 600.0) as f32);
        let offset = ((rng.next() * 1500.0) as f32, (rng.next() * 1500.0) as f32);
        let plain = scrollbars(area, content, view, offset);
        for ends in [0.0, -4.0, f32::NAN, f32::NEG_INFINITY] {
            assert_eq!(scrollbars_inset(area, content, view, offset, ends), plain);
        }
    }
    let nan = (f32::NAN, 5.0);
    assert_eq!(
        scrollbars_inset(AREA, nan, nan, nan, 10.0),
        scrollbars(AREA, nan, nan, nan)
    );
}

#[test]
fn an_inset_shortens_each_track_at_both_ends_and_keeps_a_track() {
    let content = (1000.0, 2000.0);
    let view = (300.0, 200.0);
    let plain = scrollbars(AREA, content, view, (0.0, 0.0));
    let inset = scrollbars_inset(AREA, content, view, (0.0, 0.0), 10.0);
    let (pt, _) = down(plain);
    let (it, ith) = down(inset);
    assert_eq!((it.y, it.h), (pt.y + 10.0, pt.h - 20.0));
    assert_eq!(it.x, pt.x);
    assert_eq!(ith.y, it.y);
    let (pt, _) = across(plain);
    let (it, _) = across(inset);
    assert_eq!((it.x, it.w), (pt.x + 10.0, pt.w - 20.0));
    // A bar alone is shortened the same way, with no corner to clear.
    let alone = scrollbars_inset(AREA, (0.0, 2000.0), (0.0, 200.0), (0.0, 0.0), 10.0);
    let (it, _) = down(alone);
    assert_eq!((it.y, it.h), (AREA.y + 2.0 + 10.0, AREA.h - 4.0 - 20.0));
    assert_eq!(alone.1, None);
    // Whatever is asked, a bar that showed still shows, with a usable track.
    for ends in [1e6, f32::INFINITY, 95.0] {
        let b = scrollbars_inset(AREA, content, view, (0.0, 0.0), ends);
        let (t, th) = down(b);
        assert!(t.h >= 19.9 && th.h <= t.h && t.h.is_finite());
        assert!(across(b).0.w >= 19.9);
    }
}

#[test]
fn corner_ends_is_the_radius_less_the_tracks_own_two_pixels() {
    assert_eq!(corner_ends(12.0), 10.0);
    assert_eq!(corner_ends(20.0), 18.0);
    assert_eq!(corner_ends(2.0), 0.0);
    assert_eq!(corner_ends(0.0), 0.0);
    assert_eq!(corner_ends(-3.0), 0.0);
    assert_eq!(corner_ends(f32::NAN), 0.0);
    assert_eq!(corner_ends(f32::INFINITY), 0.0);
}

const CARD_W: f32 = 160.0;
const CARD_H: f32 = 120.0;

/// Draws both bars active in a card `CARD_W` by `CARD_H` at the top left of an otherwise blank
/// page, scrolled to `max` or not, and counts the device pixels that lie wholly outside the card
/// with corners of `radius` and are not the page's colour.
fn ink_outside_the_corners(
    radius: f32,
    ends: f32,
    dark: bool,
    scale: f32,
    at_end: bool,
    active: bool,
) -> usize {
    let pal = if dark { DARK } else { LIGHT };
    let card = Rect::new(0.0, 0.0, CARD_W, CARD_H);
    let mut v = Viewport::new((400.0, 800.0), (CARD_W as f64, CARD_H as f64));
    if at_end {
        v.offset = v.max();
    }
    let (w, h) = ((CARD_W * scale) as u32, (CARD_H * scale) as u32);
    let mut bmp = Bitmap::new(w, h);
    bmp.clear(pal.page);
    let mut blank = Bitmap::new(w, h);
    blank.clear(pal.page);
    {
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        draw_pair(&mut p, &pal, v.bars_inset(card, ends), (active, active));
    }
    let mut count = 0;
    for j in 0..h {
        for i in 0..w {
            let (x0, y0) = (i as f32 / scale, j as f32 / scale);
            let (x1, y1) = ((i + 1) as f32 / scale, (j + 1) as f32 / scale);
            // The nearest point of the pixel to the middle of the corner's arc, in each corner
            // the pixel lies wholly in.
            let outside = [
                (x1 <= radius && y1 <= radius, radius - x1, radius - y1),
                (
                    x0 >= CARD_W - radius && y1 <= radius,
                    x0 - (CARD_W - radius),
                    radius - y1,
                ),
                (
                    x1 <= radius && y0 >= CARD_H - radius,
                    radius - x1,
                    y0 - (CARD_H - radius),
                ),
                (
                    x0 >= CARD_W - radius && y0 >= CARD_H - radius,
                    x0 - (CARD_W - radius),
                    y0 - (CARD_H - radius),
                ),
            ]
            .iter()
            .any(|&(in_corner, dx, dy)| in_corner && dx.hypot(dy) >= radius);
            let o = (j * w + i) as usize * 4;
            if outside && bmp.pixels[o..o + 4] != blank.pixels[o..o + 4] {
                count += 1;
            }
        }
    }
    count
}

#[test]
fn a_card_of_radius_12_keeps_every_bar_pixel_inside_its_corners() {
    for scale in [1.0, 1.5] {
        for dark in [false, true] {
            for at_end in [false, true] {
                for active in [false, true] {
                    let n = ink_outside_the_corners(
                        12.0,
                        corner_ends(12.0),
                        dark,
                        scale,
                        at_end,
                        active,
                    );
                    assert_eq!(
                        n, 0,
                        "scale {scale}, dark {dark}, at the end {at_end}, active {active}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_card_of_radius_20_with_no_ends_has_bar_pixels_over_its_corners() {
    // The same check, failing: it can tell. (With no ends the 8 px active pill stays inside a
    // radius-12 arc, but the 3 px thumb at rest does not quite; at 20 neither does.)
    for scale in [1.0, 1.5] {
        for dark in [false, true] {
            let bitten = [false, true]
                .iter()
                .map(|&at_end| ink_outside_the_corners(20.0, 0.0, dark, scale, at_end, true))
                .sum::<usize>();
            assert!(bitten > 0, "scale {scale}, dark {dark}");
            // And with the ends for that radius it passes again.
            let n = ink_outside_the_corners(20.0, corner_ends(20.0), dark, scale, true, true);
            assert_eq!(n, 0);
        }
    }
}

// ---- drawing -----------------------------------------------------------------------------

fn area_of(content: (f64, f64), view: (f64, f64)) -> ScrollArea {
    let mut a = ScrollArea::new();
    a.set_view(view);
    a.set_content(content);
    a
}

fn draw_to(scale: f32, f: impl FnOnce(&mut Painter)) -> Vec<u8> {
    let mut bmp = Bitmap::new((CARD_W * scale) as u32, (CARD_H * scale) as u32);
    bmp.clear(LIGHT.page);
    let mut gfx = Gfx::new();
    f(&mut Painter::new(&mut bmp, &mut gfx, scale));
    bmp.pixels
}

#[test]
fn draw_pair_at_rest_is_draw_bars_pixel_for_pixel() {
    let card = Rect::new(0.0, 0.0, CARD_W, CARD_H);
    for (content, offset) in [((400.0, 800.0), (30.0, 90.0)), ((0.0, 800.0), (0.0, 400.0))] {
        let mut a = area_of(content, (CARD_W as f64, CARD_H as f64));
        a.set_offset(offset);
        for scale in [1.0, 1.5] {
            let old = draw_to(scale, |p| scrollarea::draw_bars(p, &LIGHT, card, &a, false));
            let new = draw_to(scale, |p| {
                draw_pair(p, &LIGHT, a.bars(card), (false, false))
            });
            assert_eq!(old, new);
            let old = draw_to(scale, |p| scrollarea::draw_bars(p, &LIGHT, card, &a, true));
            let new = draw_to(scale, |p| draw_pair(p, &LIGHT, a.bars(card), (true, true)));
            assert_eq!(old, new);
            let live = draw_to(scale, |p| scrollarea::draw_bars_live(p, &LIGHT, card, &a));
            let rest = draw_to(scale, |p| scrollarea::draw_bars(p, &LIGHT, card, &a, false));
            assert_eq!(live, rest);
        }
    }
}

#[test]
fn draw_bars_live_animated_idle_is_draw_bars_animated_false() {
    let card = Rect::new(0.0, 0.0, CARD_W, CARD_H);
    let mut a = area_of((400.0, 800.0), (CARD_W as f64, CARD_H as f64));
    a.set_offset((20.0, 50.0));
    for scale in [1.0, 1.5] {
        let old = draw_to(scale, |p| {
            let mut anim = Animator::new();
            scrollarea::draw_bars_animated(p, &LIGHT, &mut anim, "bars", card, &a, false);
        });
        let new = draw_to(scale, |p| {
            let mut anim = Animator::new();
            scrollarea::draw_bars_live_animated(p, &LIGHT, &mut anim, "bars", card, &a);
        });
        assert_eq!(old, new);
        let pair = draw_to(scale, |p| {
            let mut anim = Animator::new();
            draw_pair_animated(p, &LIGHT, &mut anim, "bars", a.bars(card), (false, false));
        });
        assert_eq!(old, pair);
    }
    // Hovered, it differs from rest.
    let mut hot = a;
    let bars = hot.bars(card);
    let (x, y) = mid(down(bars).1);
    let _ = hot.pointer_move(card, x, y);
    let rest = draw_to(1.0, |p| scrollarea::draw_bars(p, &LIGHT, card, &a, false));
    let live = draw_to(1.0, |p| scrollarea::draw_bars_live(p, &LIGHT, card, &hot));
    assert_ne!(rest, live);
}

#[test]
fn scrollarea_bars_at_default_ends_are_unchanged() {
    let card = Rect::new(5.0, 6.0, CARD_W, CARD_H);
    let mut a = area_of((400.0, 800.0), (CARD_W as f64, CARD_H as f64));
    a.set_offset((12.0, 77.0));
    assert_eq!(a.bars(card), a.viewport().bars(card));
    assert_eq!(
        a.bars(card),
        scrollbars(card, (400.0, 800.0), (CARD_W, CARD_H), (12.0, 77.0))
    );
    // Nonsense is no inset.
    for bad in [0.0, -3.0, f32::NAN, f32::INFINITY] {
        assert_eq!(a.bar_ends(bad).bars(card), a.bars(card));
    }
    let inset = a.bar_ends(corner_ends(12.0));
    assert_ne!(inset.bars(card), a.bars(card));
    assert_eq!(inset.bars(card), a.viewport().bars_inset(card, 10.0));
    let mut set = a;
    set.set_bar_ends(10.0);
    assert_eq!(set.bars(card), inset.bars(card));
    set.set_bar_ends(f32::NAN);
    assert_eq!(set.bars(card), a.bars(card));
}

#[test]
fn a_viewport_with_nothing_across_gives_the_bar_the_list_models_give() {
    // `Rows::thumb`, `Sections::thumb` and `Grid::thumb` are `scrollbar(area, content, view,
    // offset)`; this is what the recipe's `Viewport` gives for the same numbers.
    let mut rng = Lcg(5);
    for _ in 0..100 {
        let content = (rng.next() * 3000.0) as f32;
        let view = (rng.next() * 400.0) as f32 + 30.0;
        let off = (rng.next() * 3000.0) as f32;
        let mut v = Viewport::new((0.0, f64::from(content)), (0.0, f64::from(view)));
        v.offset.1 = f64::from(off);
        let (x, y) = v.at();
        assert_eq!(x, 0.0);
        assert_eq!(
            v.bars(AREA).0,
            crate::scroll::scrollbar(AREA, content, view, y as f32)
        );
    }
}

// ---- nonsense and a state machine ---------------------------------------------------------

#[test]
fn nonsense_in_gives_nothing_out_and_no_panic() {
    let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1e30, -1e30];
    let now = t0();
    for start in [
        vp(),
        Viewport::default(),
        Viewport::new((f64::NAN, 5.0), (1.0, f64::NAN)),
    ] {
        let mut v = start;
        let b = bars_of(&v);
        let mut p = BarPointer::new().overlap(f64::NAN);
        for &x in &bad {
            for &y in &bad {
                let _ = p.press(&mut v, b, x, y, now);
                let _ = p.pointer_move(&mut v, b, x, y);
                let _ = p.release(b, x, y);
                let _ = p.other_press(b, x, y);
                assert_eq!(bar_at(b, x, y), None);
            }
        }
        let content = (v.content.0 as f32, v.content.1 as f32);
        let view = (v.view.0 as f32, v.view.1 as f32);
        for ends in bad {
            let _ = scrollbars_inset(AREA, content, view, (0.0, 0.0), ends);
        }
    }
    assert_eq!(bar_at((None, None), 1.0, 1.0), None);
    let mut v = vp();
    let mut p = BarPointer::new();
    assert_eq!(p.tick(&mut v, (None, None), now), BarOutcome::default());
}

#[test]
fn random_pointer_events_keep_the_offset_inside_and_a_deadline_only_while_a_track_is_held() {
    let mut rng = Lcg(2024);
    let mut v = vp();
    let mut p = BarPointer::new();
    let mut now = t0();
    for step in 0..4000 {
        if step % 500 == 0 {
            v.content = (rng.next() * 1500.0, rng.next() * 3000.0);
        }
        let b = bars_of(&v);
        let (x, y) = (
            (rng.next() * 340.0 - 10.0) as f32,
            (rng.next() * 260.0 - 10.0) as f32,
        );
        now += Duration::from_millis((rng.next() * 120.0) as u64);
        match (rng.next() * 7.0) as u32 {
            0 | 1 => {
                let _ = p.press(&mut v, b, x, y, now);
            }
            2 | 3 => {
                let _ = p.pointer_move(&mut v, b, x, y);
            }
            4 => {
                let _ = p.release(b, x, y);
            }
            5 => {
                let _ = p.tick(&mut v, b, now);
            }
            _ => {
                let _ = p.cancel();
            }
        }
        let (mx, my) = v.max();
        let (ox, oy) = v.at();
        assert!((0.0..=mx).contains(&ox) && (0.0..=my).contains(&oy));
        if p.deadline().is_some() {
            assert!(matches!(
                p.held(),
                Some(BarHit::Before(_) | BarHit::After(_))
            ));
        }
        assert_eq!(
            p.dragging().is_some(),
            matches!(p.held(), Some(BarHit::Thumb(_)))
        );
    }
}

// ---- ScrollArea --------------------------------------------------------------------------

#[test]
fn a_scroll_area_drags_pages_hovers_and_cancels_through_its_own_methods() {
    let card = Rect::new(0.0, 0.0, 300.0, 200.0);
    let mut a = area_of((1000.0, 2000.0), (300.0, 200.0));
    a.set_offset((0.0, 77.7));
    let bars = a.bars(card);
    let (x, y) = mid(down(bars).1);
    assert!(a.over_bar(card, x, y));
    assert_eq!(a.bar_at(card, x, y), Some(BarHit::Thumb(Bar::Down)));
    assert!(!a.over_bar(card, x - 40.0, y));
    assert!(a.other_press(card, x, y).over);
    let out = a.pointer_move(card, x, y);
    assert!(out.over && out.changed);
    assert_eq!(a.hovered(), Some(Bar::Down));
    assert_eq!(a.bar_active(), (true, false));
    let out = a.pointer_press(card, x, y, t0());
    assert!(out.over);
    assert_eq!(a.offset().1.to_bits(), 77.7f64.to_bits());
    let out = a.pointer_move(card, x, y + 30.0);
    assert!(out.scrolled);
    assert_eq!(a.dragging(), Some(Bar::Down));
    assert_eq!(a.held(), Some(BarHit::Thumb(Bar::Down)));
    let at = a.offset();
    assert!(a.cancel());
    assert_eq!(a.offset(), at);
    assert_eq!(a.dragging(), None);
    assert_eq!(a.pointer_release(card, x, y), BarOutcome::default());
    assert!(!a.pointer_leave());
    // A held track repeats on `tick` and is let go by a release.
    let (_, after) = beside(a.bars(card), Bar::Down);
    let now = t0();
    let _ = a.pointer_press(card, after.0, after.1, now);
    assert_eq!(a.deadline(), Some(now + REPEAT_DELAY));
    let _ = a.tick(card, now + REPEAT_DELAY);
    let _ = a.pointer_release(card, after.0, after.1);
    assert_eq!(a.deadline(), None);
    // Builders reach the pointer.
    let b = a
        .bar_timing(Duration::from_millis(5), Duration::from_millis(1))
        .timer_name("area");
    assert_eq!(b.bar_timer(), "area");
}

/// The events through a window host. Named `host` so CI's `host::` filter runs it.
#[cfg(feature = "host")]
#[path = "pointer_host_tests.rs"]
mod host;

#[path = "pointer_sheet_tests.rs"]
mod sheet;
