//! Tests of a title's drag to another place ([`Table::press_movable`] and what follows it):
//! what a press becomes, where the mark is, and a seeded run against a plain model.

use super::chooser_tests::{HEADER, Lcg, MID, shown, six};
use super::*;

/// Where the left edge of column `k` is on the screen.
fn left(t: &Table, k: usize) -> f32 {
    HEADER.x + t.spans()[k].x
}

#[test]
fn a_press_on_a_title_is_a_click_until_the_pointer_passes_the_threshold() {
    let mut t = six();
    let x = left(&t, 2) + 30.0;
    assert_eq!(t.press_movable(HEADER, x, MID), Some(HeaderHit::Title(2)));
    assert_eq!(t.moving(), None);
    // Within the threshold, across and down: still a click.
    assert!(!t.drag_to(HEADER, x + MOVE_THRESHOLD, MID - MOVE_THRESHOLD));
    assert_eq!(t.moving(), None);
    assert_eq!(t.release_at(HEADER, x + 3.0, MID), HeaderRelease::Click(2));
    assert_eq!(
        t.release_at(HEADER, x, MID),
        HeaderRelease::Nothing,
        "it is over"
    );
    // Let go on another title, or outside the header: nothing.
    t.press_movable(HEADER, x, MID);
    assert_eq!(
        t.release_at(HEADER, left(&t, 3) + 5.0, MID),
        HeaderRelease::Nothing
    );
    t.press_movable(HEADER, x, MID);
    assert_eq!(
        t.release_at(HEADER, x, HEADER.bottom() + 1.0),
        HeaderRelease::Nothing
    );
    // Past the threshold, downwards counts too: it is a move, and never a click after that.
    t.press_movable(HEADER, x, MID);
    assert!(t.drag_to(HEADER, x, MID + MOVE_THRESHOLD + 1.0));
    let m = t.moving().unwrap();
    assert_eq!(
        (m.column, m.mark_x),
        (2, None),
        "over its own place nothing would move"
    );
    assert_eq!(m.ghost_x, t.spans()[2].x);
    assert_eq!(
        t.hit(HEADER, 0.0, 0.0),
        Some(HeaderHit::Title(2)),
        "wherever the pointer is"
    );
    assert!(
        !t.drag_to(HEADER, x, MID + MOVE_THRESHOLD + 1.0),
        "the same point again"
    );
    assert!(!t.drag_to(HEADER, f32::NAN, MID) && !t.drag_to(HEADER, x, f32::INFINITY));
    assert_eq!(t.release_at(HEADER, x, MID), HeaderRelease::Unmoved(2));
    assert_eq!((t.moving(), shown(&t)), (None, vec![0, 1, 2, 3, 4, 5]));
    assert!(!t.to_setting().contains("order"), "nothing was arranged");
    // A pinned title can be clicked and cannot be moved.
    let name = left(&t, 0) + 40.0;
    assert_eq!(
        t.press_movable(HEADER, name, MID),
        Some(HeaderHit::Title(0))
    );
    assert_eq!(t.release_at(HEADER, name, MID), HeaderRelease::Click(0));
    // A pinned title taken past the threshold is neither moved nor a click, even when it is
    // let go on itself, and a cancel has nothing to redraw.
    t.press_movable(HEADER, name, MID);
    assert!(!t.drag_to(HEADER, name + 200.0, MID));
    assert_eq!(t.moving(), None);
    assert!(!t.drag_to(HEADER, name, MID));
    assert_eq!(t.release_at(HEADER, name, MID), HeaderRelease::Nothing);
    t.press_movable(HEADER, name, MID);
    assert!(!t.drag_to(HEADER, name, MID + MOVE_THRESHOLD + 1.0));
    assert!(!t.cancel());
    assert_eq!(t.release_at(HEADER, name, MID), HeaderRelease::Nothing);
    // A title press let go on its own column's edge grip is still a click.
    let edge = left(&t, 1) + t.spans()[1].w - 1.0;
    t.press_movable(HEADER, left(&t, 1) + 20.0, MID);
    assert_eq!(t.release_at(HEADER, edge, MID), HeaderRelease::Click(1));
    // A press outside the header, or with no numbers, holds nothing.
    assert_eq!(t.press_movable(HEADER, name, 10.0), None);
    assert_eq!(t.press_movable(HEADER, f32::NAN, f32::NAN), None);
    assert!(!t.drag_to(HEADER, name + 200.0, MID));
    assert_eq!(t.release_at(HEADER, name, MID), HeaderRelease::Nothing);
}

#[test]
fn a_press_on_an_edge_resizes_and_never_becomes_a_move_or_a_click() {
    let mut t = six();
    let edge = left(&t, 2) + t.spans()[2].w;
    assert_eq!(
        t.press_movable(HEADER, edge - 3.0, MID),
        Some(HeaderHit::Edge(2))
    );
    assert!(t.drag_to(HEADER, edge + 37.0, MID + 40.0));
    assert_eq!((t.moving(), t.dragging()), (None, Some(2)));
    assert_eq!(t.columns()[2].width, 130.0);
    assert_eq!(
        t.release_at(HEADER, edge + 37.0, MID),
        HeaderRelease::Resized(2)
    );
    assert_eq!(shown(&t), vec![0, 1, 2, 3, 4, 5]);
    assert_eq!(t.dragging(), None);
    // An edge that cannot be dragged is its column's title, and the title can be moved.
    let mut fixed = Table::new(vec![
        Column::new(1, "A", 100.0).fixed(),
        Column::new(2, "B", 100.0),
    ]);
    fixed.layout(300.0);
    assert_eq!(
        fixed.press_movable(HEADER, HEADER.x + 99.0, MID),
        Some(HeaderHit::Title(0))
    );
    assert!(fixed.drag_to(HEADER, HEADER.x + 190.0, MID));
    assert_eq!(fixed.release_at(HEADER, 0.0, 0.0), HeaderRelease::Moved(0));
    assert_eq!(fixed.order(), &[1, 0]);
}

#[test]
fn a_dragged_title_is_marked_at_the_nearest_line_it_may_go_to_and_lands_there() {
    let mut t = six();
    // Spans: Name 0..300, Size ..390, Allocated ..480, Files ..550, Modified ..660,
    // Attributes ..700.
    let grab = left(&t, 4) + 20.0;
    t.press_movable(HEADER, grab, MID);
    // Towards the line between Size and Allocated.
    assert!(t.drag_to(HEADER, HEADER.x + 400.0, MID));
    let m = t.moving().unwrap();
    assert_eq!((m.column, m.mark_x), (4, Some(390.0)));
    assert_eq!(
        m.ghost_x,
        400.0 - 20.0,
        "the pointer keeps the place it took hold of"
    );
    // Far to the left, over the pinned Name: the nearest line it may go to is after Name.
    assert!(t.drag_to(HEADER, HEADER.x - 500.0, MID));
    let m = t.moving().unwrap();
    assert_eq!((m.mark_x, m.ghost_x), (Some(300.0), 0.0));
    // Far to the right: the end; the picture stays inside the table.
    assert!(t.drag_to(HEADER, HEADER.x + 5000.0, MID - 300.0));
    let m = t.moving().unwrap();
    assert_eq!((m.mark_x, m.ghost_x), (Some(700.0), 700.0 - 110.0));
    // Either side of its own place: nothing would move, so no mark.
    assert!(t.drag_to(HEADER, HEADER.x + 560.0, MID));
    assert_eq!(t.moving().unwrap().mark_x, None);
    assert!(t.drag_to(HEADER, HEADER.x + 650.0, MID));
    assert_eq!(t.moving().unwrap().mark_x, None);
    // Back to after Name, and let go: it lands where the mark was, whatever the release says.
    assert!(t.drag_to(HEADER, HEADER.x + 310.0, MID));
    assert_eq!(t.moving().unwrap().mark_x, Some(300.0));
    assert_eq!(
        t.release_at(HEADER, f32::NAN, 9999.0),
        HeaderRelease::Moved(4)
    );
    assert_eq!(shown(&t), vec![0, 4, 1, 2, 3, 5]);
    assert_eq!(t.spans()[4], Span { x: 300.0, w: 110.0 });
    assert!(t.to_setting().ends_with(";order=10,50,20,30,40,60;hidden="));
    // With hidden columns the marks are between the shown ones.
    assert!(t.set_shown(1, false) && t.set_shown(2, false));
    // Shown: Name 0..480, Modified ..590, Files ..660, Attributes ..700.
    t.press_movable(HEADER, left(&t, 5) + 5.0, MID);
    assert!(t.drag_to(HEADER, HEADER.x + 585.0, MID));
    assert_eq!(t.moving().unwrap().mark_x, Some(590.0));
    assert_eq!(t.release_at(HEADER, 0.0, 0.0), HeaderRelease::Moved(5));
    assert_eq!(shown(&t), vec![0, 4, 5, 3]);
    assert!(t.set_shown(1, true) && t.set_shown(2, true));
    assert_eq!(t.order()[0], 0);
}

#[test]
fn escape_and_a_lost_press_put_the_title_back_and_arranging_lets_go_of_it() {
    let mut t = six();
    let before = t.clone();
    t.press_movable(HEADER, left(&t, 3) + 10.0, MID);
    assert!(!t.cancel(), "only pressed: nothing to redraw");
    assert_eq!(
        t.release_at(HEADER, left(&t, 3) + 10.0, MID),
        HeaderRelease::Nothing
    );
    t.press_movable(HEADER, left(&t, 3) + 10.0, MID);
    assert!(t.drag_to(HEADER, HEADER.x + 310.0, MID));
    assert!(t.moving().unwrap().mark_x.is_some());
    assert!(t.cancel());
    assert_eq!(t, before);
    assert_eq!(
        t.release_at(HEADER, HEADER.x + 310.0, MID),
        HeaderRelease::Nothing
    );
    assert_eq!(
        t.hit(HEADER, left(&t, 1) + 20.0, MID),
        Some(HeaderHit::Title(1))
    );
    // An edge is let go of too, and keeps its width.
    let edge = left(&t, 1) + 90.0;
    t.press_movable(HEADER, edge, MID);
    t.drag_to(HEADER, edge + 10.0, MID);
    assert!(t.cancel());
    assert_eq!((t.dragging(), t.columns()[1].width), (None, 100.0));
    // A column hidden mid-drag (a menu's row, say) takes the title out of the pointer's hand.
    t.press_movable(HEADER, left(&t, 3) + 10.0, MID);
    t.drag_to(HEADER, HEADER.x + 310.0, MID);
    assert!(t.moving().is_some());
    assert!(t.apply_choice(ColumnChoice::Toggle(5)));
    assert_eq!(t.moving(), None);
    assert_eq!(t.release_at(HEADER, 0.0, 0.0), HeaderRelease::Nothing);
}

/// The plain model of what the pointer holds, for the seeded run.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Held {
    Nothing,
    Edge(usize),
    Title {
        k: usize,
        from: (f32, f32),
        moving: bool,
        /// Whether the pointer has passed the threshold, pinned or not.
        passed: bool,
        at: f32,
    },
}

#[test]
fn a_seeded_run_of_presses_moves_and_releases_keeps_the_rules_and_matches_a_plain_model() {
    let mut rng = Lcg(424242);
    let mut t = six();
    let mut held = Held::Nothing;
    let (mut moved, mut clicks, mut resized, mut unmoved) = (0, 0, 0, 0);
    let mut last_x = 0.0;
    for step in 0..8000 {
        let x = HEADER.x - 40.0 + (t.width() + 80.0) * rng.unit();
        // With an edge in hand the pointer stays near, so that the columns stay of a size.
        let x = match held {
            Held::Edge(_) => last_x + 60.0 * rng.unit() - 30.0,
            _ => x,
        };
        let y = if rng.below(4) == 0 {
            200.0 * rng.unit()
        } else {
            MID
        };
        // Small moves now and then, so that some presses stay clicks.
        let (x, y) = match (held, rng.below(3)) {
            (
                Held::Title {
                    from,
                    moving: false,
                    ..
                },
                0,
            ) => (
                from.0 + 8.0 * rng.unit() - 4.0,
                from.1 + 8.0 * rng.unit() - 4.0,
            ),
            _ => (x, y),
        };
        last_x = x;
        let order_before = t.order().to_vec();
        let shown_before = shown(&t);
        let spans_before = t.spans().to_vec();
        let width_before = t.width();
        match rng.below(10) {
            0..=2 => {
                let hit = t.hit(HEADER, x, y);
                let was_moving = matches!(held, Held::Title { moving: true, .. });
                let got = t.press_movable(HEADER, x, y);
                if !was_moving {
                    assert_eq!(got, hit);
                }
                held = match got {
                    Some(HeaderHit::Edge(k)) => Held::Edge(k),
                    Some(HeaderHit::Title(k)) => Held::Title {
                        k,
                        from: (x, y),
                        moving: false,
                        passed: false,
                        at: x - HEADER.x,
                    },
                    None => Held::Nothing,
                };
            }
            3..=6 => {
                t.drag_to(HEADER, x, y);
                if let Held::Title {
                    k,
                    from,
                    moving: _,
                    passed,
                    at,
                } = held
                {
                    let far =
                        (x - from.0).abs() > MOVE_THRESHOLD || (y - from.1).abs() > MOVE_THRESHOLD;
                    let passed = passed || far;
                    let moving = !t.is_pinned(k) && passed;
                    let at = if moving { x - HEADER.x } else { at };
                    held = Held::Title {
                        k,
                        from,
                        moving,
                        passed,
                        at,
                    };
                }
            }
            7..=8 => {
                let got = t.release_at(HEADER, x, y);
                match held {
                    Held::Nothing => assert_eq!(got, HeaderRelease::Nothing),
                    Held::Edge(k) => {
                        assert_eq!(got, HeaderRelease::Resized(k));
                        resized += 1;
                    }
                    Held::Title {
                        k,
                        moving: false,
                        passed,
                        ..
                    } => {
                        let s = spans_before[k];
                        let on = !passed
                            && y >= HEADER.y
                            && y < HEADER.bottom()
                            && (x - HEADER.x) >= s.x
                            && (x - HEADER.x) < s.x + s.w;
                        let want = match on {
                            true => HeaderRelease::Click(k),
                            false => HeaderRelease::Nothing,
                        };
                        assert_eq!(got, want);
                        clicks += usize::from(on);
                        assert_eq!(t.order(), &order_before[..], "a click moves nothing");
                    }
                    Held::Title {
                        k,
                        moving: true,
                        at,
                        ..
                    } => {
                        // The plain rule: of the lines after the pinned first column (the
                        // left edge of each shown column but the first, and the table's
                        // end), the one nearest the pointer; the column goes there.
                        let mut lines: Vec<f32> =
                            shown_before.iter().map(|&j| spans_before[j].x).collect();
                        lines.push(width_before);
                        let slot = (1..lines.len())
                            .min_by(|a, b| {
                                (at - lines[*a]).abs().total_cmp(&(at - lines[*b]).abs())
                            })
                            .unwrap();
                        let from = shown_before.iter().position(|&j| j == k).unwrap();
                        let mut want = shown_before.clone();
                        want.remove(from);
                        want.insert(if slot > from { slot - 1 } else { slot }, k);
                        assert_eq!(shown(&t), want, "step {step}");
                        if want == shown_before {
                            assert_eq!(got, HeaderRelease::Unmoved(k));
                            unmoved += 1;
                        } else {
                            assert_eq!(got, HeaderRelease::Moved(k));
                            moved += 1;
                        }
                    }
                }
                held = Held::Nothing;
            }
            _ => {
                let got = t.cancel();
                let want = matches!(held, Held::Edge(_) | Held::Title { moving: true, .. });
                assert_eq!(got, want);
                assert_eq!(t.order(), &order_before[..], "a cancel moves nothing");
                held = Held::Nothing;
            }
        }
        // What the table says it holds is what the model holds.
        match held {
            Held::Title {
                k, moving: true, ..
            } => {
                let m = t.moving().unwrap();
                assert_eq!(m.column, k);
                assert!(m.ghost_x >= 0.0 && m.ghost_x + t.spans()[k].w <= t.width() + 0.01);
                if let Some(mark) = m.mark_x {
                    assert!(
                        mark >= t.spans()[0].w && mark <= t.width(),
                        "never before Name"
                    );
                }
            }
            _ => assert_eq!(t.moving(), None),
        }
        let edge = match held {
            Held::Edge(k) => Some(k),
            _ => None,
        };
        assert_eq!(t.dragging(), edge);
        // The rules, always.
        let mut seen = t.order().to_vec();
        seen.sort_unstable();
        assert_eq!(seen, vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(t.order()[0], 0);
        assert_eq!(t.shown().count(), 6);
        assert_eq!(t.width(), t.spans().iter().map(|s| s.w).sum::<f32>());
    }
    // The run did all four things, many times.
    assert!(
        moved > 50 && clicks > 20 && resized > 20 && unmoved > 20,
        "{moved} {clicks} {resized} {unmoved}"
    );
}
