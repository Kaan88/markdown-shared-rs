//! Tests of the feed with plain numbers: no fonts, no painter.

use super::*;

const AREA: Rect = Rect {
    x: 10.0,
    y: 20.0,
    w: 200.0,
    h: 100.0,
};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// A feed of `heights`, view `view`, as mdmail lays one: gap 12, padding 12 and 12, slop 120.
fn mdmail(view: f32, heights: &[f32]) -> Feed {
    let mut f = Feed::new(view)
        .with_gap(12.0)
        .with_padding(12.0, 12.0)
        .with_stick_slop(120.0);
    for &h in heights {
        f.push(h);
    }
    f
}

/// The plain O(n) answers: (content, top of each item).
fn plain(heights: &[f32], gap: f32, pad: (f32, f32), tail: f32) -> (f64, Vec<f64>) {
    let mut y = f64::from(pad.0);
    let mut tops = Vec::new();
    for (i, &h) in heights.iter().enumerate() {
        if i > 0 {
            y += f64::from(gap);
        }
        tops.push(y);
        y += f64::from(h);
    }
    (y + f64::from(pad.1) + f64::from(tail), tops)
}

#[test]
fn push_while_at_the_end_follows_the_end() {
    let mut f = Feed::new(100.0);
    assert!(f.is_stuck());
    for n in 1..=6 {
        assert_eq!(f.push(60.0), n - 1);
        assert!(near(f.scroll(), f.max_scroll()));
        assert!(near(f.max_scroll(), (60.0 * n as f64 - 100.0).max(0.0)));
    }
}

#[test]
fn the_last_item_growing_while_stuck_stays_pinned() {
    let mut f = Feed::new(100.0);
    f.push(60.0);
    let last = f.push(10.0);
    for h in [20.0, 80.0, 200.0, 500.0] {
        assert!(f.set_height(last, h));
        assert!(near(f.scroll(), f.max_scroll()));
        assert!(f.is_stuck());
    }
}

#[test]
fn scrolling_up_past_the_slop_unsticks_and_growth_below_moves_nothing_on_screen() {
    let mut f = Feed::new(100.0).with_stick_slop(20.0);
    for _ in 0..10 {
        f.push(50.0);
    }
    assert!(f.scroll_by(-30.0));
    assert!(!f.is_stuck());
    let before = f.rect(AREA, 4);
    let last = f.len() - 1;
    f.set_height(last, 300.0);
    f.push(40.0);
    assert!(near(f64::from(f.rect(AREA, 4).y), f64::from(before.y)));
    assert!(!f.is_stuck());
}

#[test]
fn an_item_above_the_view_changing_height_keeps_the_top_item_still() {
    let mut f = Feed::new(100.0);
    for _ in 0..10 {
        f.push(50.0);
    }
    f.scroll_to(220.0);
    let at = f.rect(AREA, 4).y;
    assert!(f.set_height(1, 120.0));
    assert!(near(f64::from(f.rect(AREA, 4).y), f64::from(at)));
    assert!(f.set_height(0, 5.0));
    assert!(near(f64::from(f.rect(AREA, 4).y), f64::from(at)));
}

#[test]
fn the_top_item_partly_scrolled_keeps_its_top_and_shrinking_under_the_offset_brings_the_next_item_to_the_top()
 {
    let mut f = Feed::new(100.0);
    for _ in 0..8 {
        f.push(100.0);
    }
    f.scroll_to(130.0); // 30 px into item 1
    let top = f.rect(AREA, 1).y;
    assert!(f.set_height(1, 160.0));
    assert!(near(f64::from(f.rect(AREA, 1).y), f64::from(top)));
    // Shrink the top item to 20: the offset was 30 into it, so the next item is at the top.
    assert!(f.set_height(1, 20.0));
    assert!(near(f.scroll(), f.top(2)));
    assert!(near(f64::from(f.rect(AREA, 2).y), f64::from(AREA.y)));
}

#[test]
fn a_shrink_then_a_grow_while_unstuck_does_not_move_the_view_by_itself() {
    let mut f = Feed::new(100.0);
    for _ in 0..10 {
        f.push(50.0);
    }
    f.scroll_to(100.0);
    let at = f.rect(AREA, 2).y;
    f.set_height(0, 0.0);
    f.set_height(0, 400.0);
    f.set_height(0, 0.0);
    f.set_height(0, 50.0);
    assert!(near(f64::from(f.rect(AREA, 2).y), f64::from(at)));
    assert!(near(f.scroll(), 100.0));
}

#[test]
fn a_focused_item_changing_height_while_stuck_keeps_its_top_and_may_unstick() {
    let mut f = Feed::new(100.0);
    for _ in 0..6 {
        f.push(50.0);
    }
    assert!(f.is_stuck());
    f.set_focus_item(Some(4)); // top 200 of 300, view 200..300
    let y = f.rect(AREA, 4).y;
    assert!(f.set_height(4, 400.0));
    assert!(near(f64::from(f.rect(AREA, 4).y), f64::from(y)));
    assert!(!f.is_stuck());
    assert_eq!(f.focus_item(), Some(4));
}

#[test]
fn an_unfocused_change_while_stuck_pins() {
    let mut f = Feed::new(100.0);
    for _ in 0..6 {
        f.push(50.0);
    }
    f.set_focus_item(Some(1));
    assert!(f.set_height(4, 400.0));
    assert!(near(f.scroll(), f.max_scroll()));
    // The focus item is above the view: pinned too.
    assert!(f.set_height(1, 90.0));
    assert!(near(f.scroll(), f.max_scroll()));
}

#[test]
fn a_slop_of_120_gives_mdmails_numbers() {
    let mut f = Feed::new(300.0).with_stick_slop(120.0);
    let i = f.push(700.0);
    assert!(near(f.scroll(), 400.0));
    f.scroll_by(-120.0);
    f.set_height(i, 700.0);
    assert!(near(f.scroll(), 280.0));
    f.set_height(i, 800.0);
    assert!(near(f.scroll(), 500.0));
    f.scroll_by(-121.0);
    f.set_height(i, 1000.0);
    assert!(near(f.scroll(), 379.0));
}

#[test]
fn the_same_numbers_through_a_tail() {
    let mut f = Feed::new(300.0).with_stick_slop(120.0);
    f.set_tail(700.0);
    assert!(near(f.scroll(), 400.0));
    f.scroll_by(-120.0);
    f.set_tail(800.0);
    assert!(near(f.scroll(), 500.0));
    f.scroll_by(-121.0);
    f.set_tail(1000.0);
    assert!(near(f.scroll(), 379.0));
}

#[test]
fn a_shrink_that_brings_the_view_within_the_slop_sticks_again() {
    let mut f = Feed::new(100.0).with_stick_slop(120.0);
    f.push(1000.0);
    f.scroll_to(300.0);
    assert!(!f.is_stuck());
    f.set_height(0, 400.0); // max 300, scroll clamped to 300
    assert!(f.is_stuck());
    f.set_height(0, 600.0);
    assert!(near(f.scroll(), f.max_scroll()));
}

#[test]
fn set_view_re_pins_when_stuck_and_keeps_the_top_item_when_not() {
    let mut f = Feed::new(100.0);
    for _ in 0..10 {
        f.push(50.0);
    }
    assert!(f.set_view(150.0));
    assert!(near(f.scroll(), f.max_scroll()));
    assert!(!f.set_view(150.0));
    f.scroll_to(120.0);
    let at = f.rect(AREA, 2).y;
    assert!(f.set_view(60.0));
    assert!(near(f64::from(f.rect(AREA, 2).y), f64::from(at)));
    assert!(f.set_view(400.0));
    assert!(f.scroll() <= f.max_scroll() + 1e-9);
}

#[test]
fn set_tail_extends_the_content_and_tail_rect_is_below_the_bottom_padding() {
    let mut f = Feed::new(100.0).with_padding(5.0, 7.0);
    f.push(80.0);
    f.push(80.0);
    assert!(f.tail_rect(AREA).h < 1e-6);
    assert!(f.set_tail(20.0));
    assert!(!f.set_tail(20.0));
    assert!(near(f.content(), 5.0 + 160.0 + 7.0 + 20.0));
    let t = f.tail_rect(AREA);
    assert!(near(f64::from(t.h), 20.0));
    assert!(near(
        f64::from(t.y - AREA.y),
        5.0 + 160.0 + 7.0 - f.scroll()
    ));
    assert_eq!(f.item_at(AREA, 20.0, t.y + 5.0), None);
    assert!(near(f.scroll(), f.max_scroll()));
}

#[test]
fn pop_removes_the_last_item_and_the_next_push_reuses_its_index_and_forgets_its_focus() {
    let mut f = Feed::new(100.0);
    assert!(!f.pop());
    f.push(60.0);
    f.push(70.0);
    f.set_focus_item(Some(1));
    assert!(f.pop());
    assert_eq!(f.len(), 1);
    assert_eq!(f.focus_item(), None);
    assert_eq!(f.push(30.0), 1);
    assert_eq!(f.focus_item(), None);
    f.set_focus_item(Some(0));
    f.pop();
    assert_eq!(f.focus_item(), Some(0));
    assert!(near(f.content(), 60.0));
}

#[test]
fn popping_while_unstuck_keeps_the_top_item_and_a_popped_top_item_goes_to_the_end() {
    let mut f = Feed::new(100.0);
    for _ in 0..10 {
        f.push(50.0);
    }
    f.scroll_to(100.0);
    let at = f.rect(AREA, 2).y;
    assert!(f.pop());
    assert!(near(f64::from(f.rect(AREA, 2).y), f64::from(at)));
    let mut g = Feed::new(100.0);
    for _ in 0..4 {
        g.push(50.0);
    }
    g.scroll_to(0.0);
    g.set_view(100.0);
    g.scroll_to(100.0);
    assert!(g.pop());
    assert!(g.scroll() <= g.max_scroll() + 1e-9);
}

#[test]
fn clear_empties_scrolls_to_0_sticks_and_push_works_after() {
    let mut f = mdmail(100.0, &[50.0, 50.0, 50.0, 50.0, 50.0]);
    f.set_tail(20.0);
    f.set_focus_item(Some(2));
    f.scroll_to(50.0);
    f.clear();
    assert!(f.is_empty());
    assert_eq!(f.len(), 0);
    assert!(near(f.scroll(), 0.0));
    assert!(f.is_stuck());
    assert_eq!(f.focus_item(), None);
    assert!(near(f.content(), 12.0 + 12.0 + 20.0));
    for n in 0..8 {
        assert_eq!(f.push(60.0), n);
        assert!(near(f.scroll(), f.max_scroll()));
    }
    let (c, tops) = plain(&[60.0; 8], 12.0, (12.0, 12.0), 20.0);
    assert!(near(f.content(), c));
    assert!(near(f.top(3), tops[3]));
    assert!(f.visible().end == 8);
}

#[test]
fn scroll_by_infinity_goes_to_the_ends_and_nan_changes_nothing() {
    let mut f = Feed::new(100.0);
    for _ in 0..10 {
        f.push(50.0);
    }
    assert!(f.scroll_by(f64::NEG_INFINITY));
    assert!(near(f.scroll(), 0.0));
    assert!(!f.scroll_by(f64::NEG_INFINITY));
    assert!(f.scroll_by(f64::INFINITY));
    assert!(near(f.scroll(), f.max_scroll()));
    f.scroll_to(100.0);
    assert!(!f.scroll_by(f64::NAN));
    assert!(!f.scroll_to(f64::NAN));
    assert!(near(f.scroll(), 100.0));
    assert!(!f.is_stuck());
    assert!(f.jump_to_latest());
    assert!(f.is_stuck());
    assert!(!f.jump_to_latest());
    f.scroll_to(0.0);
    assert!(f.scroll_to(1e300));
    assert!(near(f.scroll(), f.max_scroll()));
    assert!(f.scroll_by(-3.0) && near(f.scroll(), f.max_scroll() - 3.0));
}

#[test]
fn a_wheel_remainder_goes_in_without_a_minus_sign() {
    // A positive remainder (toward the end, as a wheel's `rest.1`) scrolls toward the end.
    let mut f = Feed::new(100.0);
    for _ in 0..10 {
        f.push(50.0);
    }
    f.scroll_to(0.0);
    let rest: (f32, f32) = (0.0, 24.0);
    assert!(f.scroll_by(f64::from(rest.1)));
    assert!(near(f.scroll(), 24.0));
}

#[test]
fn reveal_moves_least_and_returns_whether_it_moved() {
    let mut f = Feed::new(100.0);
    for _ in 0..10 {
        f.push(40.0);
    }
    f.scroll_to(100.0);
    assert!(!f.reveal(3)); // 120..160 is in 100..200
    assert!(f.reveal(1)); // above: to its top, 40
    assert!(near(f.scroll(), 40.0));
    assert!(f.reveal(5)); // below: its bottom, 240, at the bottom of the view
    assert!(near(f.scroll(), 140.0));
    assert!(!f.reveal(99));
    f.push(300.0);
    f.scroll_to(0.0);
    assert!(f.reveal(10));
    assert!(near(f.scroll(), f.top(10) + 300.0 - 100.0)); // below: its bottom is the view's
}

#[test]
fn top_rect_visible_item_at_content_match_a_plain_sum() {
    let heights = [30.0, 45.5, 0.0, 80.0, 12.0, 60.0, 25.0];
    let mut f = Feed::new(120.0).with_gap(7.0).with_padding(9.0, 11.0);
    for &h in &heights {
        f.push(h);
    }
    f.set_tail(15.0);
    let (c, tops) = plain(&heights, 7.0, (9.0, 11.0), 15.0);
    assert!(near(f.content(), c));
    for (i, &t) in tops.iter().enumerate() {
        assert!(near(f.top(i), t), "top {i}");
        assert!(near(f64::from(f.height(i)), f64::from(heights[i])));
    }
    assert!(near(f.top(heights.len()), c - 11.0 - 15.0 + 7.0));
    for s in [0.0, 13.0, 90.0, 1e9, f.max_scroll() / 2.0] {
        f.scroll_to(s);
        let sc = f.scroll();
        let r = f.visible();
        for i in 0..heights.len() {
            let r_i = f.rect(AREA, i);
            assert!(near(f64::from(r_i.y), f64::from(AREA.y) + tops[i] - sc));
            assert!(near(f64::from(r_i.h), f64::from(heights[i])));
            let positive = heights[i] > 0.0;
            let overlaps = tops[i] < sc + 120.0 && tops[i] + f64::from(heights[i]) > sc;
            if positive {
                assert_eq!(r.contains(&i), overlaps, "item {i} at scroll {sc}");
            }
            // Points: a pixel inside the item, one in the gap just above it.
            if positive {
                let y = AREA.y + (tops[i] - sc) as f32 + heights[i] / 2.0;
                if (AREA.y..AREA.y + AREA.h).contains(&y) {
                    assert_eq!(f.item_at(AREA, 50.0, y), Some(i));
                }
                let gap_y = AREA.y + (tops[i] - sc) as f32 - 3.0;
                if i > 0 && (AREA.y..AREA.y + AREA.h).contains(&gap_y) {
                    assert_eq!(f.item_at(AREA, 50.0, gap_y), None, "gap above {i}");
                }
            }
        }
    }
    f.scroll_to(0.0);
    assert_eq!(f.item_at(AREA, 50.0, AREA.y + 4.0), None); // top padding
    assert_eq!(f.item_at(AREA, 5.0, AREA.y + 14.0), None); // left of the area
    assert_eq!(f.item_at(AREA, 50.0, AREA.y + 140.0), None); // below the area
}

#[test]
fn nonsense_heights_views_and_pads_give_zero_and_no_panic() {
    let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -5.0];
    for &b in &bad {
        let mut f = Feed::new(b)
            .with_gap(b)
            .with_padding(b, b)
            .with_stick_slop(b);
        assert!(near(f64::from(f.view()), 0.0));
        let i = f.push(b);
        assert!(near(f64::from(f.height(i)), 0.0));
        f.push(10.0);
        assert!(!f.set_height(0, b));
        assert!(!f.set_tail(b));
        assert!(!f.set_view(b));
        assert!(near(f.content(), 10.0));
        assert_eq!(f.visible(), 0..0);
        let _ = f.thumb(AREA);
        let _ = f.item_at(AREA, f32::NAN, f32::NAN);
        let _ = f.rect(Rect::new(f32::NAN, 0.0, 1.0, 1.0), 0);
        f.scroll_by(f64::NAN);
        f.scroll_to(f64::NEG_INFINITY);
        assert!(f.scroll().is_finite());
    }
    assert_eq!(Feed::new(100.0).visible(), 0..0);
    assert!(!Feed::new(100.0).reveal(0));
    assert!(!Feed::new(100.0).clone().set_height(3, 5.0));
}

#[test]
fn appends_at_view_0_stay_at_the_end() {
    let mut f = Feed::new(0.0);
    for _ in 0..5 {
        f.push(0.0);
        assert!(near(f.scroll(), f.max_scroll()));
    }
    for _ in 0..5 {
        f.push(30.0);
        assert!(near(f.scroll(), f.max_scroll()));
        assert!(f.is_stuck());
    }
    assert!(near(f.scroll(), 150.0));
    assert_eq!(f.visible(), 0..0);
}

#[test]
fn thumb_is_none_when_it_fits() {
    let mut f = Feed::new(100.0);
    assert!(f.thumb(AREA).is_none());
    f.push(40.0);
    assert!(f.thumb(AREA).is_none());
    f.push(400.0);
    let (track, thumb) = f.thumb(AREA).expect("long content has a thumb");
    assert!(thumb.h < track.h);
}

#[test]
fn builders_applied_to_a_feed_with_items_lay_them_again_and_keep_the_end() {
    let mut f = Feed::new(100.0);
    for _ in 0..6 {
        f.push(50.0);
    }
    let f = f.with_gap(10.0).with_padding(4.0, 6.0);
    assert!(near(f.content(), 4.0 + 300.0 + 50.0 + 6.0));
    assert!(near(f.scroll(), f.max_scroll()));
    let mut g = Feed::new(100.0);
    for _ in 0..6 {
        g.push(50.0);
    }
    g.scroll_to(60.0);
    let g = g.with_stick_slop(0.0);
    assert!(near(g.scroll(), 60.0));
}

/// A small linear congruential generator, so the run is the same every time.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

#[test]
fn a_run_of_random_changes_keeps_the_invariants() {
    let mut rng = Lcg(0x5eed);
    let (gap, pad) = (6.0_f32, (10.0_f32, 14.0_f32));
    let mut f = Feed::new(120.0)
        .with_gap(gap)
        .with_padding(pad.0, pad.1)
        .with_stick_slop(30.0);
    let mut mirror: Vec<f32> = Vec::new();
    let mut tail = 0.0_f32;
    for step in 0..6000 {
        let was_stuck = f.is_stuck();
        let had_focus = f.focus_item();
        let s0 = f.scroll();
        let top_item = (0..f.len()).find(|&i| f.top(i) + f64::from(f.height(i)) > s0);
        let top_y = top_item.map(|i| f.top(i) - s0);
        let focus_y = had_focus.map(|i| f.top(i) - s0);
        let mut changed_item: Option<usize> = None;
        let mut content_change = false;
        let mut popped_or_cleared = false;
        match rng.below(9) {
            0 | 1 => {
                let h = rng.below(150) as f32;
                let i = f.push(h);
                assert_eq!(i, mirror.len());
                mirror.push(h);
                content_change = true;
            }
            2 | 3 if !mirror.is_empty() => {
                let i = rng.below(mirror.len() as u64) as usize;
                let h = rng.below(200) as f32;
                let did = f.set_height(i, h);
                assert_eq!(did, (mirror[i] - h).abs() > 1e-9);
                mirror[i] = h;
                changed_item = Some(i);
                content_change = did;
            }
            4 => {
                let did = f.pop();
                assert_eq!(did, mirror.pop().is_some());
                popped_or_cleared = true;
                content_change = did;
            }
            5 if rng.below(25) == 0 => {
                f.clear();
                mirror.clear();
                popped_or_cleared = true;
            }
            6 => {
                f.scroll_by(rng.below(400) as f64 - 200.0);
            }
            7 => {
                let v = rng.below(200) as f32;
                let did = f.set_view(v);
                content_change = did;
                changed_item = None;
            }
            8 => {
                if rng.below(2) == 0 {
                    tail = rng.below(40) as f32;
                    content_change = f.set_tail(tail);
                } else if !mirror.is_empty() {
                    f.set_focus_item(Some(rng.below(mirror.len() as u64) as usize));
                } else {
                    f.set_focus_item(None);
                }
            }
            _ => {}
        }
        // Always: within the list, and the arithmetic equals the plain sum.
        let (c, tops) = plain(&mirror, gap, pad, tail);
        assert!(near(f.content(), c), "content at step {step}");
        assert_eq!(f.len(), mirror.len());
        for (i, &t) in tops.iter().enumerate() {
            assert!(near(f.top(i), t), "top {i} at step {step}");
        }
        let s = f.scroll();
        assert!(
            s >= 0.0 && s <= f.max_scroll() + 1e-9,
            "scroll at step {step}"
        );
        if let Some(i) = f.focus_item() {
            assert!(i < f.len());
        }
        if !content_change || popped_or_cleared && mirror.is_empty() {
            continue;
        }
        let surviving_focus = had_focus.filter(|&i| i < f.len());
        if let (Some(i), Some(y)) = (surviving_focus, focus_y) {
            // A held focus item stays on screen where it was, unless the offset was clamped
            // or the change was to some other item.
            if changed_item == Some(i) && (0.0..120.0).contains(&y) {
                let now = f.top(i) - s;
                let clamped = near(s, 0.0) || near(s, f.max_scroll());
                assert!(near(now, y) || clamped, "focus at step {step}");
                continue;
            }
        }
        if was_stuck {
            assert!(near(s, f.max_scroll()), "stuck pins at step {step}");
        } else if let (Some(i), Some(y)) = (top_item, top_y) {
            // Unstuck: the entry that was at the top of the view is where it was, unless that
            // was clamped, the entry was removed, or its own height shrank under the offset.
            if i < f.len() && changed_item != Some(i) && !popped_or_cleared {
                let now = f.top(i) - f.scroll();
                let clamped = near(s, 0.0) || near(s, f.max_scroll());
                assert!(near(now, y) || clamped, "top item at step {step}");
            }
        }
    }
}

#[test]
fn a_zero_height_first_item_at_the_top_is_visible() {
    let mut feed = Feed::new(100.0);
    feed.push(0.0);
    feed.push(20.0);
    assert_eq!(feed.visible(), 0..2);
    let mut all_zero = Feed::new(100.0);
    all_zero.push(0.0);
    all_zero.push(0.0);
    assert_eq!(all_zero.visible(), 0..2);
}

#[test]
fn any_upward_scroll_can_opt_out_of_following_but_the_default_keeps_slop() {
    for opt_in in [false, true] {
        let mut f = Feed::new(100.0).with_stick_slop(120.0);
        f.set_unstick_on_any_user_scroll(opt_in);
        f.push(500.0);
        assert!(f.scroll_by(-10.0));
        assert_eq!(f.is_stuck(), !opt_in);
        f.set_unstick_on_any_user_scroll(opt_in);
        assert_eq!(f.is_stuck(), !opt_in);
        f.set_height(0, 550.0);
        assert_eq!(f.scroll(), if opt_in { 390.0 } else { 450.0 });
        f.jump_to_latest();
        assert!(f.is_stuck());
        f.set_height(0, 600.0);
        assert_eq!(f.scroll(), 500.0);
        f.scroll_by(-10.0);
        f.scroll_by(f64::INFINITY);
        assert!(f.is_stuck());
    }
}

#[test]
fn the_default_still_follows_after_a_small_upward_scroll() {
    let mut f = Feed::new(100.0).with_stick_slop(120.0);
    f.push(500.0);
    f.scroll_by(-10.0);
    assert!(f.is_stuck());
    f.set_height(0, 550.0);
    assert_eq!(f.scroll(), 450.0);
}

fn review_followup_detached_feed() -> Feed {
    let mut feed = Feed::new(100.0).with_stick_slop(120.0);
    feed.set_unstick_on_any_user_scroll(true);
    feed.push(500.0);
    feed.scroll_by(-10.0);
    assert!(!feed.is_stuck());
    feed
}

#[test]
fn review_followup_popping_to_empty_restores_following() {
    let mut feed = review_followup_detached_feed();
    feed.pop();
    assert!(feed.is_stuck());
    feed.push(500.0);
    assert_eq!(feed.scroll(), feed.max_scroll());
}

#[test]
fn review_followup_growing_the_view_to_fit_restores_following() {
    let mut feed = review_followup_detached_feed();
    feed.set_view(500.0);
    assert!(feed.is_stuck());
    feed.push(200.0);
    assert_eq!(feed.scroll(), feed.max_scroll());
}

#[test]
fn review_followup_shrinking_content_to_the_end_restores_following() {
    let mut feed = review_followup_detached_feed();
    feed.set_height(0, 490.0);
    assert_eq!(feed.scroll(), feed.max_scroll());
    assert!(feed.is_stuck());
    feed.set_height(0, 510.0);
    assert_eq!(feed.scroll(), feed.max_scroll());
}

#[test]
fn review_followup_a_sub_tolerance_scroll_at_the_end_does_not_detach() {
    let mut feed = Feed::new(100.0).with_stick_slop(120.0);
    feed.set_unstick_on_any_user_scroll(true);
    feed.push(500.0);
    assert!(!feed.scroll_by(-0.0000000001));
    assert!(feed.is_stuck());
}

#[test]
fn review_followup_a_thumb_near_the_end_reattaches() {
    let mut feed = review_followup_detached_feed();
    feed.scroll_to(feed.max_scroll() - 0.25);
    assert!(feed.is_stuck());
    feed.set_height(0, 550.0);
    assert_eq!(feed.scroll(), feed.max_scroll());
}

#[test]
fn an_upward_thumb_sample_within_half_a_pixel_keeps_following() {
    let mut feed = Feed::new(100.0).with_stick_slop(120.0);
    feed.set_unstick_on_any_user_scroll(true);
    feed.push(500.0);
    feed.scroll_to(f64::INFINITY);
    feed.scroll_to(feed.max_scroll() - 0.3);
    assert!(feed.is_stuck());
    feed.push(100.0);
    assert_eq!(feed.scroll(), feed.max_scroll());
    feed.scroll_to(feed.max_scroll() - 0.5);
    assert!(feed.is_stuck());
    feed.scroll_to(feed.max_scroll() - 0.51);
    assert!(!feed.is_stuck());
}
