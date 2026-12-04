//! Tests of [`RichView`]'s scrollers: what a piece in a scroller shows and where its links are,
//! where a press lands once the offset is added, the selection's reach in and out of a scroller,
//! the wheel, and a seeded random sequence over a flow that has one.

use super::tests::{Para, SCALES, at, ctrl, drag, now, shift};
use super::*;

#[test]
fn targets_come_in_reading_order_with_clipped_fragment_rects() {
    let intro = Para::new("an intro with a link inside", None, 1.0);
    let code = Para::new(
        "let wide = a_long_line_of_code_with_a_link_in_it();",
        None,
        1.0,
    );
    let intro_spans = [Span::new(14..18, 1)];
    let code_spans = [Span::new(10..20, 2)];
    let extent = code.w + 40.0;
    let scrollers = [Scroller::across(
        50,
        Rect::new(0.0, 40.0, 120.0, 40.0),
        extent,
    )];
    let pieces = [
        intro.piece(1, 0.0, 0.0).links(&intro_spans),
        code.piece(2, 0.0, 4.0).links(&code_spans).in_scroller(50),
        Piece::control(3, Rect::new(0.0, 90.0, 50.0, 20.0)),
    ];
    let flow = Flow::new(1.0, &pieces).scrollers(&scrollers);
    let mut v = RichView::new();
    let t = v.targets(&flow);
    let order: Vec<Target> = t.iter().map(|t| t.target).collect();
    assert_eq!(
        order,
        vec![
            Target::Link { piece: 1, id: 1 },
            Target::Link { piece: 2, id: 2 },
            Target::Control { piece: 3 },
        ]
    );
    let window = scrollers[0].view();
    assert!(!t[1].rects.is_empty());
    for r in &t[1].rects {
        assert!(
            r.x >= window.x - 0.01 && r.right() <= window.right() + 0.01,
            "{r:?} leaves the window {window:?}"
        );
    }
    // Scrolled to the far end the link is out of the window: still listed, with no rect, and
    // its bounds say where it would be.
    v.set_offset(50, 1.0e6);
    assert_eq!(
        v.geo(&flow).offset(&scrollers[0]),
        scrollers[0].max_offset()
    );
    let t = v.targets(&flow);
    assert_eq!(t.len(), 3);
    assert!(t[1].rects.is_empty());
    assert!(t[1].bounds.w > 0.0 && t[1].bounds.right() < window.x);
    v.set_offset(50, 0.0);
    // A window too narrow for the link at rest: the same, to the right of it.
    let narrow = [Scroller::across(
        50,
        Rect::new(0.0, 40.0, 30.0, 40.0),
        extent,
    )];
    let flow = Flow::new(1.0, &pieces).scrollers(&narrow);
    let t = v.targets(&flow);
    assert!(t[1].rects.is_empty());
    assert!(t[1].bounds.w > 0.0 && t[1].bounds.x > 30.0);
    // A disabled control goes out of the list.
    let off = [
        intro.piece(1, 0.0, 0.0).links(&intro_spans),
        Piece::control(3, Rect::new(0.0, 90.0, 50.0, 20.0)).enabled(false),
    ];
    let flow = Flow::new(1.0, &off);
    assert_eq!(v.targets(&flow).len(), 1);
}

/// A flow of a top-level paragraph, a scroller of two lines of code and another paragraph.
struct Scrolled {
    above: Para,
    code: [Para; 2],
    below: Para,
}

impl Scrolled {
    fn new(scale: f32) -> Scrolled {
        Scrolled {
            above: Para::new("above the fence", None, scale),
            code: [
                Para::new(
                    "fn main() { println!(\"a long line of code\"); }",
                    None,
                    scale,
                ),
                Para::new("let second = 2;", None, scale),
            ],
            below: Para::new("below the fence", None, scale),
        }
    }

    fn extent(&self) -> f32 {
        self.code[0].w
    }
}

fn scrolled_pieces(s: &Scrolled, fence_y: f32) -> Vec<Piece<'_>> {
    vec![
        s.above.piece(1, 0.0, 0.0),
        s.code[0].piece(2, 0.0, 0.0).in_scroller(9),
        s.code[1].piece(3, 0.0, s.code[0].height()).in_scroller(9),
        s.below.piece(4, 0.0, fence_y + 60.0),
    ]
}

#[test]
fn a_drag_does_not_leave_its_scroller_unless_select_across_is_on() {
    for scale in SCALES {
        let s = Scrolled::new(scale);
        let fence_y = s.above.height() + 4.0;
        let pieces = scrolled_pieces(&s, fence_y);
        let rect = Rect::new(0.0, fence_y, 150.0, s.code[0].height() * 2.0 + 14.0);
        let scrollers = [Scroller::across(9, rect, s.extent())];
        let flow = Flow::new(scale, &pieces).scrollers(&scrollers);
        let (y0, y1) = (fence_y, fence_y + s.code[0].height());
        // A drag from the first code line to the paragraph below stays among the code lines.
        for across in [false, true] {
            let mut v = RichView::new().select_across(across);
            let a = (10.0, y0 + 3.0);
            let b = at(&s.below, (0.0, fence_y + 60.0), 5);
            drag(&mut v, &flow, a, b);
            let sel = v.selection(&flow).expect("a selection");
            if across {
                assert_eq!(sel.1.0, 4, "across: it ends in the paragraph below");
            } else {
                assert_ne!(sel.1.0, 4, "the drag stays in the fence");
                assert_eq!(v.selected_text(&flow).matches('\n').count(), 1);
            }
        }
        // And a drag from the top paragraph into the fence stays at the top level.
        let mut v = RichView::new();
        drag(&mut v, &flow, at(&s.above, (0.0, 0.0), 2), (10.0, y1 + 2.0));
        let sel = v.selection(&flow).expect("a selection");
        assert_ne!(sel.1.0, 2);
        assert_ne!(sel.1.0, 3);
    }
}

#[test]
fn ctrl_a_selects_the_anchor_scroller_only() {
    let s = Scrolled::new(1.0);
    let fence_y = s.above.height() + 4.0;
    let pieces = scrolled_pieces(&s, fence_y);
    let rect = Rect::new(0.0, fence_y, 150.0, s.code[0].height() * 2.0 + 14.0);
    let scrollers = [Scroller::across(9, rect, s.extent())];
    let flow = Flow::new(1.0, &pieces).scrollers(&scrollers);
    // With the selection in the fence: both code lines, nothing else.
    let mut v = RichView::new();
    drag(&mut v, &flow, (10.0, fence_y + 3.0), (20.0, fence_y + 4.0));
    assert_eq!(v.key(&flow, &KeyName::Char('a'), ctrl()), Outcome::Redraw);
    assert_eq!(
        v.selected_text(&flow),
        format!("{}\n{}", s.code[0].text, s.code[1].text)
    );
    // With nothing selected: the top level (the two paragraphs, not the fence).
    let mut v = RichView::new();
    assert_eq!(v.key(&flow, &KeyName::Char('a'), ctrl()), Outcome::Redraw);
    assert_eq!(
        v.selected_text(&flow),
        format!("{}\n{}", s.above.text, s.below.text)
    );
    // With select_across, the whole flow.
    let mut v = RichView::new().select_across(true);
    v.select_all(&flow);
    assert_eq!(
        v.selected_text(&flow).matches('\n').count(),
        3,
        "{:?}",
        v.selected_text(&flow)
    );
    // No text: nothing to select.
    let none = [Piece::control(1, Rect::new(0.0, 0.0, 10.0, 10.0))];
    let flow = Flow::new(1.0, &none);
    assert_eq!(v.key(&flow, &KeyName::Char('a'), ctrl()), Outcome::Unused);
}

#[test]
fn hit_x_includes_the_scroll_offset() {
    for scale in SCALES {
        let s = Scrolled::new(scale);
        let fence_y = s.above.height() + 4.0;
        let pieces = scrolled_pieces(&s, fence_y);
        let rect = Rect::new(0.0, fence_y, 150.0, s.code[0].height() * 2.0 + 14.0);
        let scrollers = [Scroller::across(9, rect, s.extent())];
        let flow = Flow::new(scale, &pieces).scrollers(&scrollers);
        let y = fence_y + 3.0;
        // At rest a press at the window's left edge is at the start of the line.
        let mut v = RichView::new();
        v.press(&flow, 0.2, y, Mods::default(), 1, now());
        v.press(&flow, 40.0, y, shift(), 1, now());
        let rest = v.selection(&flow).expect("a selection");
        assert_eq!(rest.0, (2, 0));
        // Scrolled by 60 px the same pointer is 60 px further along the line.
        let mut w = RichView::new();
        w.set_offset(9, 60.0);
        w.press(&flow, 0.2, y, Mods::default(), 1, now());
        w.press(&flow, 40.0, y, shift(), 1, now());
        let moved = w.selection(&flow).expect("a selection");
        let want = {
            let lines = s.code[0].lines();
            offset_in_line(&lines[0], &s.code[0].text, 60.2)
        };
        assert_eq!(moved.0.1, want, "scale {scale}");
        assert!(moved.0.1 > 0 && moved.1.1 > moved.0.1);
    }
}

#[test]
fn wheel_over_an_across_scroller_takes_the_across_share_and_returns_dy() {
    let s = Scrolled::new(1.0);
    let pieces = scrolled_pieces(&s, 30.0);
    let rect = Rect::new(0.0, 30.0, 150.0, 60.0);
    let scrollers = [Scroller::across(9, rect, s.extent())];
    let flow = Flow::new(1.0, &pieces).scrollers(&scrollers);
    let mut v = RichView::new();
    // A wheel turned away from the user (positive) scrolls back: from the start it cannot, but
    // the across share is still the scroller's, and the vertical share goes back.
    let w = v.wheel(&flow, 20.0, 40.0, 15.0, 30.0, false);
    assert!(!w.moved);
    assert_eq!(w.rest, (0.0, 30.0));
    // Negative moves it along by as much.
    let w = v.wheel(&flow, 20.0, 40.0, -15.0, 30.0, false);
    assert!(w.moved);
    assert_eq!(w.rest, (0.0, 30.0));
    assert_eq!(v.offset(9), 15.0);
    // Outside the scroller, the whole turn is the rest.
    let out = v.wheel(&flow, 20.0, 5.0, -15.0, 30.0, false);
    assert_eq!(
        out,
        Wheeled {
            moved: false,
            rest: (-15.0, 30.0)
        }
    );
    // It stops at the end of the content.
    v.wheel(&flow, 20.0, 40.0, -1.0e6, 0.0, false);
    assert_eq!(v.offset(9), scrollers[0].max_offset());
}

#[test]
fn shift_wheel_scrolls_across() {
    let s = Scrolled::new(1.0);
    let pieces = scrolled_pieces(&s, 30.0);
    let rect = Rect::new(0.0, 30.0, 150.0, 60.0);
    let scrollers = [Scroller::across(9, rect, s.extent())];
    let flow = Flow::new(1.0, &pieces).scrollers(&scrollers);
    let mut v = RichView::new();
    let w = v.wheel(&flow, 20.0, 40.0, 0.0, -20.0, true);
    assert!(w.moved);
    assert_eq!(v.offset(9), 20.0);
    assert_eq!(w.rest, (0.0, 0.0));
    // Without Shift the same turn is vertical and leaves the scroller alone.
    let w = v.wheel(&flow, 20.0, 40.0, 0.0, -20.0, false);
    assert!(!w.moved);
    assert_eq!(w.rest, (0.0, -20.0));
    assert_eq!(v.offset(9), 20.0);
}

#[test]
fn wheel_over_a_down_scroller_at_its_end_returns_the_whole_delta() {
    let details = Para::new(
        "approval details\nthat go on\nand on\nand on\nand on\nand on",
        None,
        1.0,
    );
    let rect = Rect::new(0.0, 0.0, 200.0, 40.0);
    let scrollers = [Scroller::down(3, rect, details.height())];
    let pieces = [details.piece(1, 0.0, 0.0).in_scroller(3)];
    let flow = Flow::new(1.0, &pieces).scrollers(&scrollers);
    let mut v = RichView::new();
    // Moving: the vertical share is taken, the sideways share is the rest.
    let w = v.wheel(&flow, 10.0, 10.0, 4.0, -20.0, false);
    assert!(w.moved);
    assert_eq!(v.offset(3), 20.0);
    assert_eq!(w.rest, (4.0, 0.0));
    // At the end: the whole turn comes back.
    v.set_offset(3, 1.0e6);
    let w = v.wheel(&flow, 10.0, 10.0, 4.0, -20.0, false);
    assert!(!w.moved);
    assert_eq!(w.rest, (4.0, -20.0));
    // At the start going back: the same.
    v.set_offset(3, 0.0);
    let w = v.wheel(&flow, 10.0, 10.0, 0.0, 20.0, false);
    assert!(!w.moved);
    assert_eq!(w.rest, (0.0, 20.0));
    // A scroller that fits takes nothing.
    let small = [Scroller::down(3, rect, 10.0)];
    let flow = Flow::new(1.0, &pieces).scrollers(&small);
    assert_eq!(
        v.wheel(&flow, 10.0, 10.0, 0.0, -20.0, false),
        Wheeled {
            moved: false,
            rest: (0.0, -20.0)
        }
    );
}

/// A small generator with a fixed seed: the sequence of events is the same on every run.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    fn unit(&mut self) -> f32 {
        (self.next() % 10_000) as f32 / 10_000.0
    }
}

#[test]
fn a_seeded_random_sequence_keeps_the_selection_inside_the_text() {
    let s = Scrolled::new(1.0);
    let fence_y = s.above.height() + 4.0;
    let (spans_a, spans_b) = ([Span::new(0..5, 1)], [Span::new(3..9, 2)]);
    let mut pieces = scrolled_pieces(&s, fence_y);
    pieces[0] = s.above.piece(1, 0.0, 0.0).links(&spans_a);
    pieces[3] = s.below.piece(4, 0.0, fence_y + 60.0).links(&spans_b);
    pieces.push(Piece::control(8, Rect::new(0.0, 0.0, 30.0, 14.0)));
    let rect = Rect::new(0.0, fence_y, 150.0, s.code[0].height() * 2.0 + 14.0);
    let scrollers = [Scroller::across(9, rect, s.extent())];
    for across in [false, true] {
        let mut rng = Lcg(0x2b2b_c0de + u64::from(across));
        let mut v = RichView::new().select_across(across);
        let mut flow_pieces = pieces.clone();
        for step in 0..3000 {
            // Now and then a piece goes away or comes back, as a row does while it streams.
            if step % 97 == 0 {
                flow_pieces = pieces.clone();
                if rng.next().is_multiple_of(3) {
                    let gone = (rng.next() as usize) % flow_pieces.len();
                    flow_pieces.remove(gone);
                }
            }
            let flow = Flow::new(1.0, &flow_pieces).scrollers(&scrollers);
            let (x, y) = (rng.unit() * 220.0 - 20.0, rng.unit() * 260.0 - 20.0);
            let mods = Mods {
                shift: rng.next().is_multiple_of(5),
                ..Mods::default()
            };
            match rng.next() % 9 {
                0 | 1 => drop(v.press(&flow, x, y, mods, (rng.next() % 3 + 1) as u32, now())),
                2..=4 => drop(v.pointer_move(&flow, x, y, now())),
                5 => drop(v.release(&flow, x, y)),
                6 => {
                    let (dx, dy) = (rng.unit() * 40.0 - 20.0, rng.unit() * 40.0 - 20.0);
                    v.wheel(&flow, x, y, dx, dy, step % 2 == 0);
                }
                7 => {
                    let key = KeyName::Char(if step % 2 == 0 { 'a' } else { 'c' });
                    drop(v.key(&flow, &key, ctrl()));
                }
                _ => {
                    v.cancel();
                }
            }
            if let Some(((ka, a), (kb, b))) = v.selection(&flow) {
                let ia = flow.index_of(ka).expect("piece a");
                let ib = flow.index_of(kb).expect("piece b");
                assert!(
                    ia < ib || (ia == ib && a < b),
                    "ordered by the slice: {ia} {a} {ib} {b}"
                );
                assert!(flow.pieces[ia].str().is_char_boundary(a));
                assert!(flow.pieces[ib].str().is_char_boundary(b));
                let _ = v.selected_text(&flow);
            }
            for sc in &scrollers {
                let o = v.geo(&flow).offset(sc);
                assert!((0.0..=sc.max_offset()).contains(&o));
            }
        }
    }
}

#[test]
fn relayout_clamps_a_saved_scroller_offset_before_content_grows_again() {
    let mut v = RichView::new();
    v.set_offset(9, 150.0);
    let text = Para::new("plain text", None, 1.0);
    let pieces = [text.piece(1, 0.0, 0.0)];
    let narrow = [Scroller::across(9, Rect::new(0.0, 0.0, 100.0, 40.0), 300.0)];
    let wide = [Scroller::across(9, Rect::new(0.0, 0.0, 250.0, 40.0), 300.0)];
    let flow = Flow::new(1.0, &pieces).scrollers(&wide);
    v.relayout(&flow);
    assert_eq!(v.offset(9), 50.0);
    let flow = Flow::new(1.0, &pieces).scrollers(&narrow);
    assert_eq!(v.geo(&flow).offset(&narrow[0]), 50.0);
}

#[test]
fn wheel_remainder_scrolls_a_feed_up_over_text_and_a_code_edge() {
    let mut feed = crate::feed::Feed::new(100.0);
    feed.push(500.0);
    let mut view = RichView::new();
    let text = Para::new("plain text", None, 1.0);
    let code = Para::new("a long code block", None, 1.0);
    let pieces = [
        text.piece(1, 0.0, 0.0),
        code.piece(2, 0.0, 0.0).in_scroller(9),
    ];
    let scrollers = [Scroller::across(
        9,
        Rect::new(0.0, 40.0, 100.0, 40.0),
        300.0,
    )];
    let flow = Flow::new(1.0, &pieces).scrollers(&scrollers);
    for y in [10.0, 45.0] {
        feed.jump_to_latest();
        let before = feed.scroll();
        let rest = view.wheel(&flow, 10.0, y, 0.0, 30.0, false).rest;
        feed.scroll_by(-f64::from(rest.1));
        assert_eq!(feed.scroll(), before - 30.0);
    }
}

#[test]
fn input_reconciles_stale_offsets_before_the_content_grows() {
    let pieces = [];
    let small = [Scroller::across(9, Rect::new(0.0, 0.0, 250.0, 40.0), 300.0)];
    let flow = Flow::new(1.0, &pieces).scrollers(&small);
    for event in 0..3 {
        let mut view = RichView::new();
        view.set_offset(9, 150.0);
        match event {
            0 => {
                view.wheel(&flow, 1.0, 1.0, 0.0, 0.0, false);
            }
            1 => {
                view.pointer_move(&flow, 1.0, 1.0, now());
            }
            _ => {
                view.key(&flow, &KeyName::Enter, Mods::default());
            }
        }
        assert_eq!(view.offset(9), 50.0);
    }
}

#[test]
fn review_followup_an_unusable_flow_does_not_change_state_on_wheel() {
    let pieces = [];
    let scrollers = [Scroller::across(9, Rect::new(0.0, 0.0, 250.0, 40.0), 300.0)];
    let flow = Flow::new(0.0, &pieces).scrollers(&scrollers);
    let mut view = RichView::new();
    view.set_offset(9, 150.0);
    let before = view.clone();
    let result = view.wheel(&flow, 1.0, 1.0, 0.0, 30.0, false);
    assert_eq!(result.rest, (0.0, 30.0));
    assert_eq!(view, before);
}
