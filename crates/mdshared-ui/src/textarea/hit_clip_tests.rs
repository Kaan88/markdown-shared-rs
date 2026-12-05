//! Headless coverage of input clipped by a scrolling pane.

use super::test_util::{Rig, none, sized};
use super::{Area, AreaColors, InputArea, Outcome, TextArea};
use crate::cursor::Cursor;
use crate::gfx::{Face, Painter, Rect};
use crate::theme::{DARK, LIGHT, Palette};
use mdshared_text::Bitmap;

#[cfg(feature = "host")]
#[path = "hit_clip_host_tests.rs"]
mod host;

const OVERFLOW: &str = "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu";

fn long_text() -> String {
    (OVERFLOW.to_owned() + "\n").repeat(60)
}

fn press(r: &mut Rig, input: InputArea, at: (f32, f32)) -> Outcome {
    let now = r.clock.later(10);
    r.a.press_in(&mut r.gfx, input, at, none(), now)
}

fn pointer(r: &mut Rig, input: InputArea, at: (f32, f32), ms: u64) -> Outcome {
    let now = r.clock.later(ms);
    r.a.pointer_move_in(&mut r.gfx, input, at, now)
}

fn release(r: &mut Rig, input: InputArea, at: (f32, f32)) -> Outcome {
    let now = r.clock.later(1);
    r.a.release_in(&mut r.gfx, input, at, now)
}

fn tick(r: &mut Rig, input: InputArea, ms: u64) -> Outcome {
    let now = r.clock.later(ms);
    r.a.tick_in(&mut r.gfx, input, now)
}

fn wheel(r: &mut Rig, input: InputArea, at: (f32, f32), delta: (f32, f32)) -> Outcome {
    r.a.wheel_in(&mut r.gfx, input, at, delta)
}

fn hit(r: &mut Rig, at: (f32, f32)) -> usize {
    r.a.hit_test(&mut r.gfx, r.area, at).unwrap()
}

#[test]
fn the_hit_clip_is_a_finite_half_open_intersection() {
    for scale in [1.0, 1.5] {
        let area = Area {
            rect: Rect::new(10.25, -5.5, 40.0, 39.0),
            face: Face::Ui,
            size: 13.0,
            scale,
        };
        let pane = Rect::new(20.5, 6.25, 56.0, 15.75);
        let expected = Rect::new(20.5, 6.25, 29.75, 15.75);
        let input = area.with_hit_clip(pane);
        assert!(
            !input.contains((12.0, 8.0)),
            "a covered strip is not hittable"
        );
        assert_eq!(input.layout(), area);
        assert_eq!(input.visible(), Some(expected));
        for x in [10.25, 12.0, 20.5, 50.25_f32.next_down(), 50.25, f32::NAN] {
            for y in [-5.5, 6.25, 12.0, 22.0_f32.next_down(), 22.0, f32::INFINITY] {
                let inside = area.rect.contains(x, y) && pane.contains(x, y);
                assert_eq!(input.contains((x, y)), inside, "at {x}, {y}");
            }
        }
        let sliver = Rect::new(50.125, 6.25, 2.0, 0.125);
        let input = area.with_hit_clip(sliver);
        assert_eq!(input.visible(), Some(Rect::new(50.125, 6.25, 0.125, 0.125)));
        assert!(input.contains((50.125, 6.25)));
        assert_eq!(
            area.with_hit_clip(Rect::new(-100.0, -100.0, 200.0, 200.0))
                .visible(),
            Some(area.rect)
        );
        for bad in [
            Rect::new(50.25, 6.0, 3.0, 4.0),
            Rect::new(0.0, 33.5, 50.0, 4.0),
            Rect::new(20.0, 10.0, 0.0, 4.0),
            Rect::new(20.0, 10.0, 4.0, -1.0),
            Rect::new(55.0, 6.0, 3.0, 4.0),
            Rect::new(f32::NAN, 0.0, 10.0, 10.0),
            Rect::new(0.0, 0.0, f32::INFINITY, 5.0),
            Rect::new(20.5, f32::MAX / 2.0, 5.0, f32::MAX),
        ] {
            let input = area.with_hit_clip(bad);
            assert_eq!(input.visible(), None, "{bad:?}");
            assert!(!input.contains((22.0, 11.0)));
        }
        assert_eq!(
            Area { scale: 0.0, ..area }.with_hit_clip(pane).visible(),
            None
        );
        assert_eq!(
            Area {
                rect: sliver,
                ..area
            }
            .with_hit_clip(pane)
            .visible(),
            None
        );
    }
}

#[test]
fn a_visible_press_uses_the_full_wrapped_layout_and_a_hidden_press_breaks_the_click_run() {
    let text = "éclair Türkiye 日本 😀 some words that wrap with more words\n".repeat(12);
    let mut r = Rig::with(TextArea::with_text(&text).undo_reports(true));
    let mut control = Rig::new(&text);
    r.area = sized(148.0, 100.0);
    control.area = r.area;
    let pane = Rect::new(24.0, 18.0, 110.0, 75.0);
    let input = r.area.with_hit_clip(pane);
    let visible = (25.0, 37.0);
    let hidden = (23.0, 37.0); // Within double-click slop of the visible point.
    for rig in [&mut r, &mut control] {
        rig.a.set_caret(text.len());
        assert!(rig.a.insert(" fin"));
    }
    let before = (
        r.a.caret(),
        r.a.affinity,
        r.a.scroll,
        r.a.reveal,
        r.a.undo_head(),
        r.a.redo_head(),
    );
    assert!(before.3, "fixture has a pending reveal");
    let expected = hit(&mut control, visible);
    assert_eq!(r.a.hit_test_in(&mut r.gfx, input, visible), Some(expected));
    assert_eq!(
        (
            r.a.caret(),
            r.a.affinity,
            r.a.scroll,
            r.a.reveal,
            r.a.undo_head(),
            r.a.redo_head()
        ),
        before
    );
    assert_eq!(r.a.hit_test_in(&mut r.gfx, input, hidden), None);
    assert_eq!(control.press(visible, none()), Outcome::Focus);
    assert_eq!(press(&mut r, input, visible), Outcome::Focus);
    assert_eq!((r.caret(), r.a.affinity), (expected, control.a.affinity));
    assert!(r.a.is_dragging());
    let selected = r.a.caret();
    assert_eq!(press(&mut r, input, hidden), Outcome::Unused);
    assert_eq!(r.a.caret(), selected);
    assert!(!r.a.is_dragging());
    assert_eq!(press(&mut r, input, visible), Outcome::Focus);
    assert!(!r.a.has_selection());
    assert_eq!(r.caret(), expected);
}

#[test]
fn only_visible_pixels_offer_hover_bar_hits_and_wheel_scrolling() {
    let text = long_text();
    let mut r = Rig::new(&text);
    r.area = sized(160.0, 100.0);
    let (track, thumb) = r.a.bars(&mut r.gfx, r.area).0.unwrap();
    let input = r
        .area
        .with_hit_clip(Rect::new(25.0, track.y, r.area.rect.w - 25.0, 30.0));
    let visible = (track.cx(), thumb.cy());
    let hidden = (track.cx(), track.bottom() - 1.0);
    assert_eq!(r.a.cursor_at_in(&mut r.gfx, input, (5.0, 10.0)), None);
    assert_eq!(r.a.cursor_at_in(&mut r.gfx, input, hidden), None);
    assert_eq!(
        r.a.cursor_at_in(&mut r.gfx, input, (40.0, 10.0)),
        Some(Cursor::Text)
    );
    assert_eq!(
        r.a.cursor_at_in(&mut r.gfx, input, visible),
        Some(Cursor::Default)
    );
    let expected = hit(&mut r, visible);
    assert_eq!(r.a.hit_test_in(&mut r.gfx, input, visible), Some(expected));
    assert_eq!(press(&mut r, input, hidden), Outcome::Unused);
    assert!(!r.a.is_dragging());
    let mut control = Rig::new(&text);
    control.area = r.area;
    assert_eq!(press(&mut r, input, visible), Outcome::Redraw);
    assert_eq!(control.press(visible, none()), Outcome::Redraw);
    assert_eq!(
        r.a.cursor_at_in(&mut r.gfx, input, hidden),
        Some(Cursor::Text)
    );
    assert_eq!(pointer(&mut r, input, hidden, 5), control.drag(hidden));
    assert_eq!(r.a.scroll, control.a.scroll);
    assert!(release(&mut r, input, hidden).taken());
    assert!(control.release(hidden).taken());
    for rig in [&mut r, &mut control] {
        rig.a.set_caret(0);
        rig.caret_rect();
    }
    let page = (track.cx(), thumb.bottom() + 1.0);
    assert!(input.contains(page) && !thumb.contains(page.0, page.1));
    let before = r.a.scroll;
    assert_eq!(press(&mut r, input, page), Outcome::Redraw);
    assert_eq!(control.press(page, none()), Outcome::Redraw);
    assert_ne!(r.a.scroll, before);
    assert_eq!(r.a.scroll, control.a.scroll);
    r.a.cancel();
    let before = r.a.scroll;
    assert_eq!(wheel(&mut r, input, hidden, (0.0, -30.0)), Outcome::Unused);
    assert_eq!(r.a.scroll, before);
    assert_eq!(wheel(&mut r, input, visible, (0.0, -30.0)), Outcome::Redraw);
    assert_ne!(r.a.scroll, before);
    wheel(&mut r, input, visible, (0.0, -100_000.0));
    assert_eq!(wheel(&mut r, input, visible, (0.0, -30.0)), Outcome::Unused);
}

#[test]
fn a_text_drag_scrolls_at_each_cut_edge_and_selects_the_visible_endpoint() {
    let text = long_text();
    let pane = Rect::new(30.0, 20.0, 100.0, 70.0);
    for (wrap, outside, projected, horizontal, positive) in [
        (true, (70.0, 4.0), (70.0, 20.0), false, false),
        (
            true,
            (70.0, 108.0),
            (70.0, 90.0_f32.next_down()),
            false,
            true,
        ),
        (false, (4.0, 45.0), (30.0, 45.0), true, false),
        (
            false,
            (158.0, 45.0),
            (130.0_f32.next_down(), 45.0),
            true,
            true,
        ),
    ] {
        for clicks in 1..=3 {
            let mut r = Rig::with(TextArea::with_text(&text).wrap(wrap));
            r.area = sized(180.0, 130.0);
            let input = r.area.with_hit_clip(pane);
            let start = (83.0, 49.0);
            assert_eq!(
                wheel(&mut r, input, start, (-65.0, -154.0)),
                Outcome::Redraw
            );
            for _ in 0..clicks {
                assert_eq!(press(&mut r, input, start), Outcome::Focus);
            }
            let base = r.a.selection();
            let anchor = r.a.caret().1;
            if horizontal {
                // A paragraph click reveals its end. Start both horizontal drags away from
                // the scroll limits while keeping the original selection and grab.
                wheel(&mut r, input, start, (100_000.0, 0.0));
                assert_eq!(wheel(&mut r, input, start, (-65.0, 0.0)), Outcome::Redraw);
            }
            let scroll = |r: &Rig| {
                if horizontal {
                    (0, r.a.scroll.x)
                } else {
                    (r.a.scroll.top, r.a.scroll.into)
                }
            };
            let before = scroll(&r);
            assert_eq!(pointer(&mut r, input, outside, 1), Outcome::Redraw);
            let first = scroll(&r);
            assert_eq!(
                first > before,
                positive,
                "edge {outside:?}, clicks {clicks}"
            );
            assert_ne!(first, before);
            let projected_hit = hit(&mut r, projected);
            let (caret, anchor) = if clicks == 1 {
                (projected_hit, anchor)
            } else if projected_hit < base.start {
                (projected_hit, base.end)
            } else {
                (projected_hit.max(base.end), base.start)
            };
            assert_eq!(r.a.caret(), (caret, anchor));
            let due = r.a.deadline().expect("edge drag must arm a timer");
            assert_eq!(tick(&mut r, input, 15), Outcome::Unused);
            assert_eq!(pointer(&mut r, input, outside, 0), Outcome::Taken);
            assert_eq!(scroll(&r), first);
            assert_eq!(r.clock.0 + std::time::Duration::from_millis(1), due);
            assert_eq!(tick(&mut r, input, 1), Outcome::Redraw);
            assert_ne!(scroll(&r), first);
            let delta = if positive { -100_000.0 } else { 100_000.0 };
            let delta = if horizontal {
                (delta, 0.0)
            } else {
                (0.0, delta)
            };
            wheel(&mut r, input, start, delta);
            let limit = scroll(&r);
            let back = if positive { 1.0 } else { -1.0 };
            let back = if horizontal { (back, 0.0) } else { (0.0, back) };
            assert_eq!(wheel(&mut r, input, start, back), Outcome::Redraw);
            assert_ne!(scroll(&r), limit);
            tick(&mut r, input, 16);
            assert_eq!(scroll(&r), limit);
            assert_eq!(r.a.deadline(), None);
        }
    }
    let mut r = Rig::new(&text);
    r.area = sized(180.0, 130.0);
    let input = r.area.with_hit_clip(pane);
    press(&mut r, input, (80.0, 50.0));
    let before = r.a.scroll;
    pointer(&mut r, input, (158.0, 50.0), 1);
    assert_eq!(r.a.scroll, before);
    assert_eq!(r.a.deadline(), None);
    let endpoint = hit(&mut r, (130.0_f32.next_down(), 50.0));
    assert_eq!(r.caret(), endpoint);
}

#[test]
fn a_multiclick_ignores_jitter_past_the_pane_edge_but_follows_a_stationary_replay() {
    for clicks in [2, 3] {
        let mut r = Rig::new(&long_text());
        r.area = sized(160.0, 130.0);
        let input = |bottom| r.area.with_hit_clip(Rect::new(0.0, 0.0, 160.0, bottom));
        let (initial, narrower, narrowest, wider) =
            (input(90.0), input(88.0), input(82.0), input(110.0));
        for _ in 0..clicks {
            assert_eq!(press(&mut r, initial, (70.0, 89.0)), Outcome::Focus);
        }
        assert!(r.a.has_selection());
        let before = (r.a.caret(), r.a.scroll);
        let jitter = (70.0, 90.5);
        assert_eq!(pointer(&mut r, initial, jitter, 1), Outcome::Taken);
        assert_eq!((r.a.caret(), r.a.scroll), before);
        assert_eq!(r.a.deadline(), None);
        assert_eq!(pointer(&mut r, initial, jitter, 1), Outcome::Taken);

        // Even when the pane moves, a changed pointer position inside click slop is jitter.
        let at = (70.5, jitter.1);
        assert_eq!(pointer(&mut r, narrower, at, 1), Outcome::Taken);
        assert_eq!(pointer(&mut r, narrower, at, 1), Outcome::Taken);
        assert_eq!(tick(&mut r, narrower, 32), Outcome::Unused);
        assert_eq!((r.a.caret(), r.a.scroll), before);
        assert_eq!(r.a.deadline(), None);

        // The pointer stays put as the pane moves again. This starts the held edge scroll.
        assert_eq!(pointer(&mut r, narrowest, at, 1), Outcome::Redraw);
        assert_ne!(r.a.scroll, before.1);
        assert!(r.a.deadline().is_some());
        assert_eq!(tick(&mut r, narrowest, 16), Outcome::Redraw);
        pointer(&mut r, wider, at, 1);
        assert_eq!(r.a.deadline(), None);
        assert!(release(&mut r, wider, at).taken());
    }
}

#[test]
fn moving_the_pane_pauses_and_resumes_the_same_grab() {
    let mut r = Rig::new(&long_text());
    r.area = sized(160.0, 130.0);
    let at = (70.0, 75.0);
    let full = r.area.with_hit_clip(r.area.rect);
    let above = r.area.with_hit_clip(Rect::new(0.0, 0.0, 160.0, 62.0));
    let below = r.area.with_hit_clip(Rect::new(0.0, 95.0, 160.0, 35.0));
    let hidden = r.area.with_hit_clip(Rect::new(0.0, 180.0, 160.0, 30.0));
    let gutter = r
        .area
        .with_hit_clip(Rect::new(160.0 - super::GUTTER, 0.0, super::GUTTER, 130.0));
    wheel(&mut r, full, at, (0.0, -160.0));
    assert_eq!(press(&mut r, full, at), Outcome::Focus);
    let anchor = r.a.caret().1;
    let before = r.a.scroll;
    assert_eq!(pointer(&mut r, above, at, 1), Outcome::Redraw);
    assert_ne!(r.a.scroll, before);
    assert!(r.a.deadline().is_some());
    let before = (r.a.scroll, r.a.caret());
    assert_eq!(tick(&mut r, hidden, 16), Outcome::Unused);
    assert_eq!((r.a.scroll, r.a.caret()), before);
    assert_eq!(r.a.deadline(), None);
    assert!(r.a.is_dragging());
    assert_eq!(pointer(&mut r, above, at, 1), Outcome::Redraw);
    pointer(&mut r, full, at, 1);
    assert_eq!(r.a.deadline(), None);
    assert_eq!(tick(&mut r, full, 16), Outcome::Unused);
    for paused in [hidden, gutter] {
        let before = r.a.scroll;
        assert_eq!(pointer(&mut r, below, at, 1), Outcome::Redraw);
        let after = r.a.scroll;
        assert!((after.top, after.into) < (before.top, before.into));
        assert!(r.a.deadline().is_some());
        let selection = r.a.caret();
        assert_eq!(pointer(&mut r, paused, at, 1), Outcome::Taken);
        assert!(r.a.is_dragging());
        assert_eq!(r.a.deadline(), None);
        assert_eq!(tick(&mut r, paused, 30), Outcome::Unused);
        assert_eq!((r.a.scroll, r.a.caret()), (after, selection));
        assert_eq!(pointer(&mut r, above, at, 1), Outcome::Redraw);
        assert!(r.a.deadline().is_some());
        assert_eq!(r.a.caret().1, anchor);
        pointer(&mut r, full, at, 1);
    }
    let before = (r.a.scroll, r.a.caret());
    assert_eq!(release(&mut r, hidden, (95.0, 90.0)), Outcome::Taken);
    assert_eq!((r.a.scroll, r.a.caret()), before);
    assert!(!r.a.is_dragging());
    assert_eq!(pointer(&mut r, full, at, 1), Outcome::Unused);
}

fn render(r: &mut Rig, pal: &Palette, pane: Option<Rect>) -> (Bitmap, Rect) {
    let mut bmp = Bitmap::new(280, 220);
    bmp.clear([37, 89, 161]);
    let mut p = Painter::new(&mut bmp, &mut r.gfx, r.area.scale);
    if let Some(pane) = pane {
        p.clip(pane);
    }
    let caret =
        r.a.draw(&mut p, r.area, &AreaColors::from_palette(pal), true, true)
            .unwrap();
    r.a.draw_bars(&mut p, pal, r.area, true);
    (bmp, caret)
}

#[test]
fn a_hidden_press_leaves_the_original_drawing_pixel_for_pixel_intact() {
    let text = long_text();
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            for wrap in [true, false] {
                let area = Area::new(Rect::new(8.25, 10.5, 154.0, 118.0), Face::Mono, 14.0, scale);
                let pane = Rect::new(23.25, 24.75, 137.25, 99.75);
                let input = area.with_hit_clip(pane);
                let mut r = Rig::with(TextArea::with_text(&text).wrap(wrap));
                let mut control = Rig::with(TextArea::with_text(&text).wrap(wrap));
                for rig in [&mut r, &mut control] {
                    rig.area = area;
                    rig.a.select_range(6..23);
                }
                // Take the picture even if the press was wrongly reported as used.
                let outcome = press(&mut r, input, (14.0, 21.0));
                let (actual, caret) = render(&mut r, pal, None);
                let (old, old_caret) = render(&mut control, pal, None);
                assert!(
                    actual.pixels == old.pixels,
                    "hidden press changed drawing at scale {scale}, wrap {wrap}"
                );
                assert_eq!(outcome, Outcome::Unused);
                assert_eq!(caret, old_caret);
                let bars = r.a.bars(&mut r.gfx, area);
                assert_eq!(bars, control.a.bars(&mut control.gfx, area));
                assert!(bars.0.is_some());
                assert_eq!(bars.1.is_some(), !wrap);

                let (clipped, clipped_caret) = render(&mut r, pal, Some(pane));
                assert_eq!(clipped_caret, old_caret);
                let [left, top, right, bottom] = [pane.x, pane.y, pane.right(), pane.bottom()]
                    .map(|edge| (edge * scale).round() as i32);
                let sentinel = [161, 89, 37, 255];
                for y in 0..old.height as i32 {
                    for x in 0..old.width as i32 {
                        let at = (y as usize * old.width as usize + x as usize) * 4;
                        let expected = if x >= left && x < right && y >= top && y < bottom {
                            &old.pixels[at..at + 4]
                        } else {
                            &sentinel
                        };
                        assert_eq!(&clipped.pixels[at..at + 4], expected, "at {x}, {y}");
                    }
                }
            }
        }
    }
}
