//! The window host's pure parts: the damage and its device rectangle, the folding of the
//! animator's deadline with the application's timer, the covered and minimized window, the
//! click count, the reduction of winit's positions, buttons and wheel to logical px, the copy of
//! the bitmap into the window's buffer, and the config's defaults. The window itself is run by
//! `examples/host.rs`.

use super::frame::*;
use super::input::*;
use super::run::{file_event, fire_due_timers};
use super::timers::NamedTimers;
use super::*;
use crate::anim::Animator;
use crate::anim::{Clock, ManualClock, Motion};
use std::time::Duration;
use winit::dpi::PhysicalPosition;
use winit::event::{MouseButton, MouseScrollDelta};

/// A small LCG with a fixed seed: the same "random" input every run.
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

// ---- damage ----

#[test]
fn no_damage_is_empty_and_gives_no_device_rectangle() {
    let d = Damage::default();
    assert!(d.is_empty());
    assert_eq!(d.device(1.0, 100, 100), None);
}

#[test]
fn rectangles_are_joined_into_the_one_that_holds_them_all() {
    let mut d = Damage::default();
    d.add(Rect::new(10.0, 10.0, 5.0, 5.0));
    d.add(Rect::new(40.0, 2.0, 10.0, 3.0));
    assert!(!d.is_empty());
    assert_eq!(d.rect, Some(Rect::new(10.0, 2.0, 40.0, 13.0)));
}

#[test]
fn the_join_matches_the_least_and_greatest_edges_of_random_rectangles() {
    let mut rng = Lcg(7);
    for _ in 0..200 {
        let n = 1 + rng.below(6) as usize;
        let rects: Vec<Rect> = (0..n)
            .map(|_| {
                Rect::new(
                    rng.below(500) as f32,
                    rng.below(500) as f32,
                    1.0 + rng.below(200) as f32,
                    1.0 + rng.below(200) as f32,
                )
            })
            .collect();
        let mut d = Damage::default();
        for r in &rects {
            d.add(*r);
        }
        let x0 = rects.iter().map(|r| r.x).fold(f32::INFINITY, f32::min);
        let y0 = rects.iter().map(|r| r.y).fold(f32::INFINITY, f32::min);
        let x1 = rects.iter().map(|r| r.right()).fold(0.0, f32::max);
        let y1 = rects.iter().map(|r| r.bottom()).fold(0.0, f32::max);
        assert_eq!(d.rect, Some(Rect::new(x0, y0, x1 - x0, y1 - y0)));
        // And every rectangle's every corner is inside it.
        let u = d.rect.unwrap();
        for r in &rects {
            assert!(r.x >= u.x && r.y >= u.y && r.right() <= u.right() && r.bottom() <= u.bottom());
        }
    }
}

#[test]
fn empty_negative_and_non_numeric_rectangles_add_nothing() {
    let mut d = Damage::default();
    for r in [
        Rect::new(0.0, 0.0, 0.0, 10.0),
        Rect::new(0.0, 0.0, 10.0, -1.0),
        Rect::new(f32::NAN, 0.0, 10.0, 10.0),
        Rect::new(0.0, f32::INFINITY, 10.0, 10.0),
        Rect::new(0.0, 0.0, f32::NAN, 10.0),
        Rect::new(0.0, 0.0, 10.0, f32::INFINITY),
    ] {
        d.add(r);
    }
    assert!(d.is_empty());
}

#[test]
fn the_whole_window_is_the_whole_bitmap() {
    let mut d = Damage::default();
    d.add(Rect::new(3.0, 3.0, 1.0, 1.0));
    d.all();
    assert_eq!(d.device(1.5, 300, 200), Some((0, 0, 300, 200)));
}

#[test]
fn the_device_rectangle_is_rounded_outwards() {
    let mut d = Damage::default();
    d.add(Rect::new(10.3, 20.6, 5.0, 5.0));
    // 15.45..22.95 across, 30.9..38.4 down.
    assert_eq!(d.device(1.5, 1000, 1000), Some((15, 30, 23, 39)));
    // Every device pixel the rectangle touches is in it, by a second way: sample the
    // rectangle finely and see that each sample's pixel is inside.
    let (x0, y0, x1, y1) = d.device(1.5, 1000, 1000).unwrap();
    let r = d.rect.unwrap();
    for i in 0..=100 {
        for j in 0..=100 {
            let x = (r.x + r.w * i as f32 / 100.0) * 1.5;
            let y = (r.y + r.h * j as f32 / 100.0) * 1.5;
            let (px, py) = (x.floor() as u32, y.floor() as u32);
            assert!(px >= x0 && px <= x1 && py >= y0 && py <= y1, "{x} {y}");
        }
    }
}

#[test]
fn the_device_rectangle_is_cut_to_the_bitmap() {
    let mut d = Damage::default();
    d.add(Rect::new(-50.0, 90.0, 100.0, 100.0));
    assert_eq!(d.device(1.0, 100, 100), Some((0, 90, 50, 100)));
    let mut far = Damage::default();
    far.add(Rect::new(5000.0, 5000.0, 10.0, 10.0));
    assert_eq!(far.device(1.0, 100, 100), None);
    let mut huge = Damage::default();
    huge.add(Rect::new(-1e30, -1e30, 1e31, 1e31));
    assert_eq!(huge.device(2.0, 100, 100), Some((0, 0, 100, 100)));
}

#[test]
fn a_bitmap_of_no_size_has_no_damage_and_a_nonsense_scale_counts_as_one() {
    let mut d = Damage::default();
    d.add(Rect::new(1.0, 1.0, 2.0, 2.0));
    assert_eq!(d.device(1.0, 0, 100), None);
    assert_eq!(d.device(1.0, 100, 0), None);
    for s in [f32::NAN, 0.0, -2.0, f32::INFINITY] {
        assert_eq!(d.device(s, 100, 100), Some((1, 1, 3, 3)), "scale {s}");
    }
}

#[test]
fn merging_joins_the_rectangles_and_keeps_a_whole_window() {
    let mut a = Damage::default();
    a.add(Rect::new(0.0, 0.0, 10.0, 10.0));
    let mut b = Damage::default();
    b.add(Rect::new(20.0, 20.0, 10.0, 10.0));
    a.merge(b);
    assert_eq!(a.rect, Some(Rect::new(0.0, 0.0, 30.0, 30.0)));
    assert!(!a.full);
    let mut whole = Damage::default();
    whole.all();
    a.merge(whole);
    assert!(a.full);
    a.merge(Damage::default());
    assert!(a.full);
}

// ---- regions of damage ----

#[test]
fn two_far_apart_rectangles_stay_two_pieces_with_the_gap_between_them() {
    let a = Rect::new(10.0, 10.0, 20.0, 10.0);
    let b = Rect::new(200.0, 100.0, 20.0, 10.0);
    let mut d = Damage::with_pieces(true);
    d.add(a);
    d.add(b);
    assert_eq!(d.regions(), &[a, b][..]);
    assert_eq!(
        d.pieces(1.0, 400, 300),
        vec![(10, 10, 30, 20), (200, 100, 220, 110)]
    );
    // The union is one rectangle from one corner to the other, holding the gap; neither piece
    // does, so a frame that drew the union would paint {the gap} that nothing changed.
    assert_eq!(d.device(1.0, 400, 300), Some((10, 10, 220, 110)));
    for &(x0, y0, x1, y1) in &d.pieces(1.0, 400, 300) {
        assert!(
            !(x0 <= 120 && 120 < x1 && y0 <= 50 && 50 < y1),
            "piece holds the gap"
        );
    }
}

#[test]
fn overlapping_rectangles_join_into_one_piece_and_touching_ones_do_not() {
    let mut d = Damage::with_pieces(true);
    d.add(Rect::new(0.0, 0.0, 20.0, 20.0));
    d.add(Rect::new(10.0, 10.0, 20.0, 20.0));
    assert_eq!(d.regions(), &[Rect::new(0.0, 0.0, 30.0, 30.0)][..]);
    assert_eq!(d.pieces(1.0, 100, 100), vec![(0, 0, 30, 30)]);

    let mut touching = Damage::with_pieces(true);
    touching.add(Rect::new(0.0, 0.0, 10.0, 10.0));
    touching.add(Rect::new(10.0, 0.0, 10.0, 10.0));
    assert_eq!(
        touching.pieces(1.0, 100, 100),
        vec![(0, 0, 10, 10), (10, 0, 20, 10)]
    );
}

#[test]
fn a_join_that_grows_the_rectangle_restarts_the_scan_so_no_pieces_overlap() {
    // D, then A, then C: joining C with A grows it to reach D, which the scan had passed.
    let mut d = Damage::with_pieces(true);
    d.add(Rect::new(0.0, 0.0, 10.0, 5.0));
    d.add(Rect::new(20.0, 0.0, 10.0, 10.0));
    d.add(Rect::new(0.0, 8.0, 22.0, 22.0));
    assert_eq!(d.regions(), &[Rect::new(0.0, 0.0, 30.0, 30.0)][..]);
}

#[test]
fn random_rectangles_leave_pieces_that_never_overlap() {
    let mut rng = Lcg(19);
    for _ in 0..100 {
        let mut d = Damage::with_pieces(true);
        for _ in 0..10 {
            d.add(Rect::new(
                rng.below(200) as f32,
                rng.below(200) as f32,
                1.0 + rng.below(80) as f32,
                1.0 + rng.below(80) as f32,
            ));
        }
        let rs = d.regions();
        for i in 0..rs.len() {
            for j in i + 1..rs.len() {
                let (a, b) = (rs[i], rs[j]);
                let overlap =
                    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom();
                assert!(!overlap, "{a:?} overlaps {b:?}");
            }
        }
    }
}

#[test]
fn ten_thousand_disjoint_rectangles_stay_at_most_sixteen_pieces_and_the_union_holds_them() {
    let mut d = Damage::with_pieces(true);
    for i in 0..10_000 {
        d.add(Rect::new(
            (i % 100) as f32 * 20.0,
            (i / 100) as f32 * 20.0,
            5.0,
            5.0,
        ));
    }
    assert!(d.regions().len() <= KEEP_PIECES);
    let pieces = d.pieces(1.0, 5000, 5000);
    assert_eq!(
        pieces.len(),
        1,
        "ten thousand pieces fall back to the union"
    );
    assert_eq!(pieces[0], (0, 0, 1985, 1985));
    assert_eq!(d.device(1.0, 5000, 5000), Some((0, 0, 1985, 1985)));

    // An application that did not ask keeps no pieces at all, as before.
    let mut plain = Damage::default();
    for i in 0..10_000 {
        plain.add(Rect::new(i as f32 % 700.0, i as f32 / 700.0, 5.0, 5.0));
    }
    assert!(plain.regions().is_empty());
    assert!(plain.pieces(1.0, 1000, 1000).is_empty());
}

#[test]
fn an_application_that_did_not_ask_for_regions_keeps_no_pieces() {
    let mut d = Damage::default();
    d.add(Rect::new(0.0, 0.0, 10.0, 10.0));
    d.add(Rect::new(20.0, 20.0, 10.0, 10.0));
    assert!(d.regions().is_empty());
    assert!(d.pieces(1.0, 100, 100).is_empty());
    // The frame still gets the union, exactly as before.
    assert_eq!(d.device(1.0, 100, 100), Some((0, 0, 30, 30)));
}

#[test]
fn a_whole_window_is_one_piece_and_pieces_outside_the_bitmap_are_left_out() {
    let mut d = Damage::with_pieces(true);
    d.add(Rect::new(1.0, 1.0, 2.0, 2.0));
    d.all();
    assert!(d.regions().is_empty());
    assert_eq!(d.pieces(1.0, 100, 80), vec![(0, 0, 100, 80)]);

    let mut far = Damage::with_pieces(true);
    far.add(Rect::new(5000.0, 5000.0, 10.0, 10.0));
    far.add(Rect::new(2.0, 3.0, 4.0, 5.0));
    assert_eq!(far.pieces(1.0, 100, 80), vec![(2, 3, 6, 8)]);
    assert!(Damage::default().pieces(1.0, 0, 0).is_empty());
}

#[test]
fn the_hosts_region_loop_paints_each_piece_and_leaves_the_gap() {
    use super::run::paint_regions;
    use crate::gfx::{Gfx, Painter};
    use mdshared_text::Bitmap;

    let px = |bmp: &Bitmap, x: u32, y: u32| {
        let i = ((y * bmp.width + x) * 4) as usize;
        [bmp.pixels[i + 2], bmp.pixels[i + 1], bmp.pixels[i]]
    };
    let base = [10u8, 20, 30];
    let hot = [200u8, 10, 10];
    let mut bmp = Bitmap::new(240, 120);
    let mut gfx = Gfx::new();
    let mut anim = Animator::new();
    anim.begin_frame(Instant::now());
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, 240.0, 120.0), base);
    }
    let mut d = Damage::with_pieces(true);
    d.add(Rect::new(10.0, 10.0, 20.0, 10.0));
    d.add(Rect::new(200.0, 80.0, 20.0, 10.0));
    let pieces = d.pieces(1.0, 240, 120);
    assert_eq!(pieces.len(), 2);
    // The loop `Host::frame` runs for a regions application, with a closure standing in for
    // `App::draw`: one painter and clip per piece, the animator's group reset each time.
    let mut drawn = Vec::new();
    let mut timers = NamedTimers::default();
    paint_regions(
        &mut bmp,
        &mut gfx,
        &mut anim,
        &mut timers,
        None,
        1.0,
        &pieces,
        |p, anim, _timers, region, _clip| {
            if drawn.is_empty() {
                // A group set in the first region must not leak into the second.
                anim.group("first");
            }
            drawn.push(region);
            let _: f32 = anim.value_from(
                format!("v{}", drawn.len()),
                0.0,
                1.0,
                Motion::tween_ms(100, crate::anim::Easing::Linear),
            );
            p.fill(Rect::new(0.0, 0.0, 240.0, 120.0), hot);
        },
    );
    let _ = anim.end_frame();
    assert!(
        anim.ungrouped_deadline().is_some(),
        "the second region's value is not in the first region's group"
    );
    assert_eq!(
        drawn,
        vec![
            Rect::new(10.0, 10.0, 20.0, 10.0),
            Rect::new(200.0, 80.0, 20.0, 10.0)
        ]
    );
    for (x, y) in [(15, 15), (205, 85)] {
        assert_eq!(px(&bmp, x, y), hot, "a changed region at ({x}, {y})");
    }
    // The gap inside the union but in neither piece still holds the old frame.
    for (x, y) in [(120, 50), (15, 85), (205, 15)] {
        assert_eq!(px(&bmp, x, y), base, "the gap at ({x}, {y})");
    }
}

// ---- deadlines ----

#[test]
fn with_no_deadline_the_loop_waits_for_an_event() {
    let d = Deadlines::default();
    assert_eq!(d.next(false), None);
    assert_eq!(d.next(true), None);
}

#[test]
fn the_earliest_of_the_animator_and_the_timer_wakes_the_loop() {
    let t0 = Instant::now();
    let (a, b) = (
        t0 + Duration::from_millis(16),
        t0 + Duration::from_millis(500),
    );
    let d = Deadlines {
        anim: Some(a),
        timer: Some(b),
    };
    assert_eq!(d.next(false), Some(a));
    let d = Deadlines {
        anim: Some(b),
        timer: Some(a),
    };
    assert_eq!(d.next(false), Some(a));
    let d = Deadlines {
        anim: None,
        timer: Some(b),
    };
    assert_eq!(d.next(false), Some(b));
}

#[test]
fn the_earliest_timer_asked_for_wins() {
    let t0 = Instant::now();
    let mut rng = Lcg(11);
    for _ in 0..100 {
        let mut d = Deadlines::default();
        let asks: Vec<Instant> = (0..1 + rng.below(5))
            .map(|_| t0 + Duration::from_millis(rng.below(10_000)))
            .collect();
        for &at in &asks {
            d.wake_at(at);
        }
        assert_eq!(d.timer, asks.iter().copied().min());
    }
}

#[test]
fn a_covered_window_wakes_only_for_the_timer_and_drops_the_animators_deadline() {
    let t0 = Instant::now();
    let mut d = Deadlines {
        anim: Some(t0 + Duration::from_millis(16)),
        timer: Some(t0 + Duration::from_millis(500)),
    };
    assert_eq!(d.next(true), Some(t0 + Duration::from_millis(500)));
    let due = d.take_due(t0, true);
    assert_eq!(due, Due::default());
    assert_eq!(d.anim, None);
    assert!(d.timer.is_some());
}

#[test]
fn only_the_deadlines_that_came_are_taken() {
    let t0 = Instant::now();
    let mut d = Deadlines {
        anim: Some(t0 + Duration::from_millis(16)),
        timer: Some(t0 + Duration::from_millis(500)),
    };
    assert_eq!(d.take_due(t0, false), Due::default());
    let due = d.take_due(t0 + Duration::from_millis(16), false);
    assert_eq!(
        due,
        Due {
            anim: true,
            timer: false
        }
    );
    assert_eq!(d.anim, None);
    let due = d.take_due(t0 + Duration::from_millis(600), false);
    assert_eq!(
        due,
        Due {
            anim: false,
            timer: true
        }
    );
    assert_eq!(d, Deadlines::default());
}

#[test]
fn an_animation_and_a_tooltip_delay_fold_into_the_earliest_of_the_two() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    let t0 = clock.now();
    // A value set off on its way: the animator asks for the next frame one interval on.
    anim.begin_frame(t0);
    let _: f32 = anim.value("x", 0.0, Motion::tween_ms(200, crate::anim::Easing::Linear));
    let _ = anim.end_frame();
    clock.advance_ms(1);
    anim.begin_frame(clock.now());
    let _: f32 = anim.value("x", 1.0, Motion::tween_ms(200, crate::anim::Easing::Linear));
    let moving = anim
        .end_frame()
        .expect("a value in motion asks for a frame");
    let mut d = Deadlines {
        anim: Some(moving),
        timer: None,
    };
    // A tooltip 600 ms away: the animation's frame comes first.
    d.wake_at(clock.now() + Duration::from_millis(600));
    assert_eq!(d.next(false), Some(moving));
    // A timer sooner than the frame wins.
    d.wake_at(clock.now() + Duration::from_millis(2));
    assert_eq!(d.next(false), Some(clock.now() + Duration::from_millis(2)));
}

#[test]
fn a_blinking_caret_and_a_timer_fold_into_the_earliest_of_the_two() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    let mut field = crate::textfield::TextField::new();
    let half = Duration::from_millis(530);
    anim.begin_frame(clock.now());
    assert!(field.blink_caret(&mut anim, "field", Some(half), true));
    let blink = anim.end_frame().expect("a focused caret blinks");
    assert_eq!(blink, clock.now() + half);
    let mut d = Deadlines {
        anim: Some(blink),
        timer: None,
    };
    d.wake_at(clock.now() + Duration::from_secs(3));
    assert_eq!(d.next(false), Some(blink));
    d.wake_at(clock.now() + Duration::from_millis(100));
    assert_eq!(
        d.next(false),
        Some(clock.now() + Duration::from_millis(100))
    );
    // Unfocused, the caret asks for nothing and only the timer is left.
    anim.begin_frame(clock.now());
    assert!(!field.blink_caret(&mut anim, "field", Some(half), false));
    d.anim = anim.end_frame();
    assert_eq!(d.next(false), d.timer);
}

#[test]
fn a_timer_asked_of_the_animator_comes_back_as_its_deadline() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.begin_frame(clock.now());
    anim.wake_at(clock.now() + Duration::from_millis(4000));
    let d = Deadlines {
        anim: anim.end_frame(),
        timer: Some(clock.now() + Duration::from_millis(5000)),
    };
    assert_eq!(
        d.next(false),
        Some(clock.now() + Duration::from_millis(4000))
    );
}

#[test]
fn the_loop_wakes_at_the_earliest_of_the_animator_and_a_named_timer() {
    let t0 = Instant::now();
    let ms = Duration::from_millis;
    let mut timers = NamedTimers::default();
    timers.set("autosave", t0 + ms(500));
    let anim = t0 + ms(16);
    let d = Deadlines {
        anim: Some(anim),
        timer: None,
    };
    // The animator's deadline comes first.
    assert_eq!(next_wake(&d, &timers, false, None), Some(anim));
    // A named timer sooner than it wins.
    timers.set("caret", t0 + ms(2));
    assert_eq!(next_wake(&d, &timers, false, None), Some(t0 + ms(2)));
    // Hidden, the animator's deadline is left out but the named timers stay.
    assert_eq!(next_wake(&d, &timers, true, None), Some(t0 + ms(2)));
    timers.cancel("caret");
    assert_eq!(next_wake(&d, &timers, true, None), Some(t0 + ms(500)));
    assert_eq!(
        next_wake(&Deadlines::default(), &NamedTimers::default(), true, None),
        None
    );
}

#[test]
fn a_callback_that_rearms_itself_at_now_fires_once_per_turn_and_the_turn_ends() {
    let now = Instant::now();
    let mut timers = NamedTimers::default();
    timers.set("poll", now);
    let mut fired = Vec::new();
    let mut calls = 0;
    for _ in 0..3 {
        let any = fire_due_timers(&mut timers, now, |timers, name| {
            calls += 1;
            assert!(calls <= 5, "the firing loop spun");
            fired.push(name.to_string());
            // Re-armed at the same instant: it belongs to the next turn, not this one.
            timers.set(name, now);
            true
        });
        assert!(any);
    }
    assert_eq!(
        fired,
        vec!["poll".to_string(), "poll".to_string(), "poll".to_string()]
    );
    assert_eq!(calls, 3);
    assert_eq!(timers.at("poll"), Some(now));
}

#[test]
fn a_callback_can_cancel_or_move_a_sibling_from_the_same_turn() {
    let now = Instant::now();
    let later = now + Duration::from_millis(100);

    // Cancelled: the sibling due at the same instant does not fire.
    let mut timers = NamedTimers::default();
    timers.set("first", now);
    timers.set("second", now);
    let mut fired = Vec::new();
    fire_due_timers(&mut timers, now, |timers, name| {
        fired.push(name.to_string());
        if name == "first" {
            timers.cancel("second");
        }
        true
    });
    assert_eq!(fired, vec!["first".to_string()]);
    assert_eq!(timers.next(), None);

    // Moved later: it fires once, in a later turn.
    let mut timers = NamedTimers::default();
    timers.set("first", now);
    timers.set("second", now);
    let mut fired = Vec::new();
    fire_due_timers(&mut timers, now, |timers, name| {
        fired.push(name.to_string());
        if name == "first" {
            timers.set("second", later);
        }
        true
    });
    assert_eq!(fired, vec!["first".to_string()]);
    assert_eq!(timers.next(), Some(later));
    assert!(fire_due_timers(&mut timers, later, |_timers, name| {
        fired.push(name.to_string());
        true
    }));
    assert_eq!(fired, vec!["first".to_string(), "second".to_string()]);
}

// ---- clicks ----

/// Windows' default double-click rectangle, 4 x 4 device px, at scale 1: 2 px each way.
const SLOP: (f32, f32) = (2.0, 2.0);

#[test]
fn presses_close_in_time_and_place_count_up() {
    let t0 = Instant::now();
    let ms = Duration::from_millis;
    let mut c = Clicks::default();
    let iv = ms(500);
    assert_eq!(c.press(t0, (10.0, 10.0), Button::Left, iv, SLOP), 1);
    assert_eq!(
        c.press(t0 + ms(200), (12.0, 9.0), Button::Left, iv, SLOP),
        2
    );
    assert_eq!(
        c.press(t0 + ms(400), (13.0, 10.0), Button::Left, iv, SLOP),
        3
    );
}

#[test]
fn a_press_after_forget_click_is_a_single_click_and_only_that_one_is() {
    let t0 = Instant::now();
    let ms = Duration::from_millis;
    let iv = ms(500);
    let at = (10.0, 10.0);
    let mut c = Clicks::default();
    let mut forget = false;
    // The click that dismissed something, then a quick second one: a double click, as ever.
    assert_eq!(
        count_press(&mut c, &mut forget, t0, at, Button::Left, iv, SLOP),
        1
    );
    assert_eq!(
        count_press(
            &mut c,
            &mut forget,
            t0 + ms(100),
            at,
            Button::Left,
            iv,
            SLOP
        ),
        2
    );
    // Told to forget while the dismissing press was handled: the next one is single.
    forget = true;
    assert_eq!(
        count_press(
            &mut c,
            &mut forget,
            t0 + ms(200),
            at,
            Button::Left,
            iv,
            SLOP
        ),
        1
    );
    assert!(!forget, "it ends with that press");
    assert_eq!(
        count_press(
            &mut c,
            &mut forget,
            t0 + ms(300),
            at,
            Button::Left,
            iv,
            SLOP
        ),
        2,
        "counting goes on from the press after"
    );
    // Without the flag nothing differs from the counter itself.
    let (mut with, mut plain, mut none) = (Clicks::default(), Clicks::default(), false);
    for i in 0..5u64 {
        let now = t0 + ms(i * 150);
        assert_eq!(
            count_press(&mut with, &mut none, now, at, Button::Left, iv, SLOP),
            plain.press(now, at, Button::Left, iv, SLOP)
        );
    }
}

#[test]
fn a_late_far_or_other_press_starts_counting_again() {
    let t0 = Instant::now();
    let ms = Duration::from_millis;
    let iv = ms(500);
    let mut c = Clicks::default();
    c.press(t0, (10.0, 10.0), Button::Left, iv, SLOP);
    assert_eq!(
        c.press(t0 + ms(501), (10.0, 10.0), Button::Left, iv, SLOP),
        1
    );
    assert_eq!(
        c.press(t0 + ms(600), (20.0, 10.0), Button::Left, iv, SLOP),
        1
    );
    assert_eq!(
        c.press(t0 + ms(700), (20.0, 10.0), Button::Right, iv, SLOP),
        1
    );
    assert_eq!(
        c.press(t0 + ms(800), (20.0, 10.0), Button::Right, iv, SLOP),
        2
    );
    // A clock that went back is no time at all; a position that is not a number is no match.
    assert_eq!(c.press(t0, (20.0, 10.0), Button::Right, iv, SLOP), 3);
    assert_eq!(c.press(t0, (f32::NAN, 10.0), Button::Right, iv, SLOP), 1);
}

#[test]
fn any_and_has_say_which_buttons_are_held() {
    let mut h = Held::default();
    assert!(!h.any());
    assert!(!h.has(Button::Left));
    h.press(Button::Back);
    assert!(h.any());
    assert!(h.has(Button::Back));
    assert!(!h.has(Button::Left));
    h.release(Button::Back);
    assert!(!h.any() && !h.has(Button::Back));
}

#[test]
fn the_buttons_held_are_taken_in_order_and_once() {
    let mut h = Held::default();
    assert_eq!(h.take(), Vec::<Button>::new(), "none held");
    h.press(Button::Forward);
    h.press(Button::Left);
    h.press(Button::Middle);
    h.press(Button::Left);
    h.release(Button::Middle);
    h.release(Button::Back); // never pressed: nothing
    assert_eq!(h.take(), vec![Button::Left, Button::Forward]);
    assert_eq!(h.take(), Vec::<Button>::new(), "taken once");
    // A release after the loss (winit's late one) changes nothing.
    h.release(Button::Left);
    assert_eq!(h, Held::default());
    // Against a plain set, on pseudo-random presses and releases of every button.
    let all = [
        Button::Left,
        Button::Right,
        Button::Middle,
        Button::Back,
        Button::Forward,
    ];
    let mut rng = Lcg(7);
    let mut set = std::collections::HashSet::new();
    for step in 0..2000 {
        let b = all[rng.below(5) as usize];
        match rng.below(7) {
            0 => {
                let want: Vec<Button> = all.into_iter().filter(|b| set.contains(b)).collect();
                assert_eq!(h.take(), want, "step {step}");
                set.clear();
            }
            1..=3 => {
                h.press(b);
                set.insert(b);
            }
            _ => {
                h.release(b);
                set.remove(&b);
            }
        }
    }
}

#[test]
fn the_click_count_stops_at_three() {
    let t0 = Instant::now();
    let iv = Duration::from_millis(500);
    let mut c = Clicks::default();
    let counts: Vec<u32> = (0..6)
        .map(|i| {
            c.press(
                t0 + Duration::from_millis(100 * i),
                (5.0, 5.0),
                Button::Left,
                iv,
                SLOP,
            )
        })
        .collect();
    assert_eq!(counts, [1, 2, 3, 3, 3, 3]);
    assert_eq!(MAX_CLICKS, 3);
}

#[test]
fn the_slop_is_half_the_systems_rectangle_in_logical_px() {
    assert_eq!(click_slop((4, 4), 1.0), (2.0, 2.0));
    assert_eq!(click_slop((4, 4), 2.0), (1.0, 1.0));
    assert_eq!(click_slop((6, 10), 1.0), (3.0, 5.0));
    for s in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(click_slop((4, 4), s), (2.0, 2.0), "scale {s}");
    }
}

#[test]
fn a_press_on_the_edge_of_the_rectangle_counts_and_one_past_it_does_not() {
    let t0 = Instant::now();
    let iv = Duration::from_millis(500);
    let ms = Duration::from_millis;
    let mut c = Clicks::default();
    c.press(t0, (10.0, 10.0), Button::Left, iv, (2.0, 3.0));
    assert_eq!(
        c.press(t0 + ms(10), (12.0, 13.0), Button::Left, iv, (2.0, 3.0)),
        2
    );
    let mut c = Clicks::default();
    c.press(t0, (10.0, 10.0), Button::Left, iv, (2.0, 3.0));
    assert_eq!(
        c.press(t0 + ms(10), (12.5, 10.0), Button::Left, iv, (2.0, 3.0)),
        1
    );
    let mut c = Clicks::default();
    c.press(t0, (10.0, 10.0), Button::Left, iv, (2.0, 3.0));
    assert_eq!(
        c.press(t0 + ms(10), (10.0, 6.5), Button::Left, iv, (2.0, 3.0)),
        1
    );
}

// ---- a window that cannot be seen ----

#[test]
fn a_zero_size_or_the_systems_word_is_a_minimized_window() {
    assert!(minimized((0, 0), None));
    assert!(minimized((0, 600), Some(false)));
    assert!(minimized((800, 0), None));
    assert!(minimized((800, 600), Some(true)));
    assert!(!minimized((800, 600), Some(false)));
    assert!(!minimized((800, 600), None));
    assert!(!minimized((1, 1), None));
}

#[test]
fn a_covered_or_minimized_window_is_hidden_until_both_are_over() {
    let mut v = Visibility::default();
    assert!(!v.hidden());
    // Minimized (Windows: no `Occluded` ever comes).
    assert!(!v.set_minimized(true));
    assert!(v.hidden());
    // Restored: seen again, once.
    assert!(v.set_minimized(false));
    assert!(!v.hidden());
    assert!(!v.set_minimized(false));
    // Covered and minimized: undoing one leaves it hidden.
    assert!(!v.set_occluded(true));
    assert!(!v.set_minimized(true));
    assert!(!v.set_occluded(false));
    assert!(v.hidden());
    assert!(v.set_minimized(false));
    assert!(!v.hidden());
    // A repeat of the same word changes nothing.
    assert!(!v.set_occluded(false));
}

#[test]
fn a_window_the_application_hides_is_hidden_until_it_is_shown_again() {
    let mut v = Visibility::default();
    assert!(!v.app_hidden());
    assert!(!v.set_app_hidden(true));
    assert!(v.hidden());
    assert!(v.app_hidden());
    assert!(!v.os_hidden());
    // A repeat changes nothing.
    assert!(!v.set_app_hidden(true));
    // Shown: seen again once, which redraws everything.
    assert!(v.set_app_hidden(false));
    assert!(!v.hidden());
    assert!(!v.set_app_hidden(false));
    // Hidden by the application while covered stays hidden when the cover goes.
    v.set_app_hidden(true);
    v.set_occluded(true);
    v.set_app_hidden(false);
    assert!(v.hidden());
    v.set_occluded(false);
    assert!(!v.hidden());
}

#[test]
fn nothing_is_drawn_while_the_application_hides_the_window_but_timers_still_come() {
    let t0 = Instant::now();
    let mut v = Visibility::default();
    let mut damage = Damage::default();
    damage.add(Rect::new(10.0, 10.0, 20.0, 20.0));
    assert!(wants_frame(v.hidden(), &damage));
    v.set_app_hidden(true);
    assert!(!wants_frame(v.hidden(), &damage));
    // The animator's deadline is dropped while hidden; the named and one-shot timers are not.
    let d = Deadlines {
        anim: Some(t0 + Duration::from_millis(16)),
        timer: Some(t0 + Duration::from_secs(1)),
    };
    assert_eq!(d.next(v.hidden()), Some(t0 + Duration::from_secs(1)));
    let mut timers = NamedTimers::default();
    timers.set("autosave", t0 + Duration::from_secs(30));
    assert_eq!(timers.next(), Some(t0 + Duration::from_secs(30)));
}

#[test]
fn a_minimized_window_wakes_for_timers_only_and_comes_back_drawn_whole() {
    let t0 = Instant::now();
    let mut v = Visibility::default();
    let mut d = Deadlines {
        anim: Some(t0 + Duration::from_millis(16)),
        timer: Some(t0 + Duration::from_secs(3)),
    };
    let mut damage = Damage::default();
    // What the loop does on a `Resized(0, 0)`: the window is minimized.
    if v.set_minimized(minimized((0, 0), Some(true))) {
        damage.all();
    }
    assert!(v.hidden());
    // The caret's next blink does not wake it; the timer does.
    assert_eq!(d.next(v.hidden()), Some(t0 + Duration::from_secs(3)));
    assert_eq!(
        d.take_due(t0 + Duration::from_millis(20), v.hidden()),
        Due::default()
    );
    assert_eq!(d.anim, None);
    // Restored to its size: seen again, and drawn whole.
    if v.set_minimized(minimized((800, 600), Some(false))) {
        damage.all();
    }
    assert!(!v.hidden());
    assert!(damage.full);
}

// ---- letting go while out of sight ----

/// A visibility with the three reasons set as given.
fn seen(occluded: bool, minimized: bool, hidden: bool) -> Visibility {
    let mut v = Visibility::default();
    v.set_occluded(occluded);
    v.set_minimized(minimized);
    v.set_app_hidden(hidden);
    v
}

#[test]
fn a_minimized_or_hidden_window_is_released_once_until_it_is_seen_again() {
    for vis in [
        seen(false, true, false),
        seen(false, false, true),
        seen(true, true, true),
    ] {
        let mut r = Release::new(true);
        assert!(r.due(vis, None), "{vis:?}");
        // Timers and messages keep coming: not again.
        assert!(!r.due(vis, None), "{vis:?}");
        // Seen, then out of sight again.
        assert!(!r.due(seen(false, false, false), Some(false)));
        assert!(r.due(vis, None), "{vis:?}");
    }
}

#[test]
fn a_covered_window_is_not_released_unless_the_system_says_it_is_minimized() {
    let covered = seen(true, false, false);
    let mut r = Release::new(true);
    assert!(!r.due(covered, None));
    assert!(!r.due(covered, Some(false)));
    // Minimizing told of by `Occluded` alone.
    assert!(r.due(covered, Some(true)));
    // A window that can be seen is never released, whatever the system says.
    let mut r = Release::new(true);
    assert!(!r.due(Visibility::default(), Some(true)));
}

#[test]
fn nothing_is_released_unless_the_application_asked() {
    let mut r = Release::new(false);
    assert!(!r.enabled());
    for vis in [seen(false, true, false), seen(false, false, true)] {
        assert!(!r.due(vis, Some(true)));
    }
    assert_eq!(Release::default(), Release::new(false));
    assert!(!Config::new("x").release_when_hidden);
    assert!(
        Config::new("x")
            .release_when_hidden(true)
            .release_when_hidden
    );
}

#[test]
fn a_released_window_is_drawn_whole_in_a_new_bitmap() {
    let mut bmp = mdshared_text::Bitmap::new(300, 200);
    let mut gfx = crate::gfx::Gfx::new();
    // Only a caret was due when the window was minimized.
    let mut damage = Damage::with_pieces(true);
    damage.add(Rect::new(10.0, 10.0, 2.0, 18.0));
    let_go(&mut bmp, &mut gfx, &mut damage);
    assert_eq!((bmp.width, bmp.height, bmp.pixels.len()), (1, 1, 4));
    assert_eq!(damage.device(1.5, 300, 200), Some((0, 0, 300, 200)));
    assert_eq!(damage.pieces(1.5, 300, 200), vec![(0, 0, 300, 200)]);
}

// ---- reduction ----

#[test]
fn a_lost_press_a_lost_keyboard_and_a_change_of_scale_ask_for_the_let_go() {
    // `press::is_lost`, checked here as well: CI's `host::` filter does not select `press::`.
    assert!(crate::press::is_lost(&Event::PressLost {
        button: Button::Left
    }));
    assert!(crate::press::is_lost(&Event::Focus(false)));
    assert!(crate::press::is_lost(&Event::Scale(2.0)));
    assert!(!crate::press::is_lost(&Event::Focus(true)));
    assert!(!crate::press::is_lost(&Event::Moved { x: 0.0, y: 0.0 }));
}

#[test]
fn device_positions_become_logical_px() {
    assert_eq!(logical(300.0, 150.0, 1.5), (200.0, 100.0));
    assert_eq!(logical(-30.0, 0.0, 2.0), (-15.0, 0.0));
    assert_eq!(logical(f64::NAN, f64::INFINITY, 1.0), (0.0, 0.0));
    for s in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(logical(10.0, 20.0, s), (10.0, 20.0), "scale {s}");
    }
}

#[test]
fn the_five_buttons_are_reported_and_others_are_not() {
    assert_eq!(button(MouseButton::Left), Some(Button::Left));
    assert_eq!(button(MouseButton::Right), Some(Button::Right));
    assert_eq!(button(MouseButton::Middle), Some(Button::Middle));
    assert_eq!(button(MouseButton::Back), Some(Button::Back));
    assert_eq!(button(MouseButton::Forward), Some(Button::Forward));
    assert_eq!(button(MouseButton::Other(7)), None);
}

#[test]
fn a_wheels_notches_are_wheel_lines_and_a_touchpads_pixels_are_logical() {
    assert_eq!(
        wheel(MouseScrollDelta::LineDelta(0.0, -1.0), 1.5, false),
        Event::Wheel {
            dx: 0.0,
            dy: -WHEEL_LINE,
            precise: false
        }
    );
    assert_eq!(
        wheel(
            MouseScrollDelta::PixelDelta(PhysicalPosition::new(3.0, 30.0)),
            1.5,
            false
        ),
        Event::Wheel {
            dx: 2.0,
            dy: 20.0,
            precise: true
        }
    );
}

#[test]
fn shift_turns_a_vertical_wheel_sideways_but_not_a_sideways_one() {
    assert_eq!(
        wheel(MouseScrollDelta::LineDelta(0.0, 2.0), 1.0, true),
        Event::Wheel {
            dx: 2.0 * WHEEL_LINE,
            dy: 0.0,
            precise: false
        }
    );
    assert_eq!(
        wheel(MouseScrollDelta::LineDelta(1.0, 2.0), 1.0, true),
        Event::Wheel {
            dx: WHEEL_LINE,
            dy: 2.0 * WHEEL_LINE,
            precise: false
        }
    );
}

#[test]
fn a_fraction_of_a_line_is_a_touchpad() {
    // A precision touchpad on Windows: line deltas that are not whole notches.
    assert_eq!(
        wheel(MouseScrollDelta::LineDelta(0.0, 0.25), 1.0, false),
        Event::Wheel {
            dx: 0.0,
            dy: 0.25 * WHEEL_LINE,
            precise: true
        }
    );
}

#[test]
fn a_wheel_that_is_not_a_number_does_not_move() {
    assert_eq!(
        wheel(
            MouseScrollDelta::LineDelta(f32::NAN, f32::INFINITY),
            1.0,
            false
        ),
        Event::Wheel {
            dx: 0.0,
            dy: 0.0,
            precise: false
        }
    );
    assert_eq!(
        wheel(
            MouseScrollDelta::PixelDelta(PhysicalPosition::new(f64::NAN, 4.0)),
            f32::NAN,
            false
        ),
        Event::Wheel {
            dx: 0.0,
            dy: 4.0,
            precise: true
        }
    );
}

// ---- the present ----

#[test]
fn the_copy_takes_only_the_rectangle_and_turns_bgra_bytes_into_pixels() {
    let (w, h) = (4usize, 3usize);
    let src: Vec<u8> = (0..w * h)
        .flat_map(|i| [i as u8, 0x10, 0x20, 0xff])
        .collect();
    let mut dst = vec![0u32; w * h];
    copy_rect(&src, &mut dst, w, (1, 1, 3, 3));
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let want = if (1..3).contains(&x) && (1..3).contains(&y) {
                0xff20_1000 | i as u32
            } else {
                0
            };
            assert_eq!(dst[i], want, "({x}, {y})");
        }
    }
}

#[test]
fn a_copy_outside_the_buffers_or_of_nothing_writes_nothing_and_does_not_panic() {
    let src = vec![0xffu8; 4 * 4 * 4];
    let mut dst = vec![0u32; 16];
    copy_rect(&src, &mut dst, 4, (3, 0, 1, 4));
    copy_rect(&src, &mut dst, 4, (9, 9, 20, 20));
    assert!(dst.iter().all(|&p| p == 0));
    copy_rect(&src, &mut dst, 4, (0, 2, 99, 99));
    assert_eq!(dst.iter().filter(|&&p| p == u32::MAX).count(), 8);
    copy_rect(&src, &mut [], 0, (0, 0, 4, 4));
    copy_rect(&[], &mut dst, 4, (0, 0, 4, 4));
}

#[test]
fn a_revealed_rectangle_holds_the_pixels_the_present_writes_there_keyed_alike() {
    use crate::frost::{Key, MARK, key_out};
    use mdshared_text::Bitmap;
    let (w, h) = (7u32, 5u32);
    let mut bmp = Bitmap::new(w, h);
    for (i, px) in bmp.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        // Every third pixel is marked chrome, the rest plain.
        let a = if i % 3 == 0 { MARK } else { 0xff };
        *px = [i as u8, 0x40, 0x80, a];
    }
    let key = Key::new([0x80, 0x40, 0x00], 90);
    for keyed in [None, Some(&key)] {
        // The present's own path: copy_rect into the window's buffer, then key it out there.
        let mut buffer = vec![0u32; (w * h) as usize];
        let r = (2usize, 1usize, 6usize, 4usize);
        copy_rect(&bmp.pixels, &mut buffer, w as usize, r);
        if let Some(k) = keyed {
            key_out(k, &mut buffer, w as usize, r);
        }
        let (cut, pixels) = rect_pixels(&bmp, (2, 1, 6, 4), keyed).expect("inside");
        assert_eq!(cut, (2, 1, 6, 4));
        let want: Vec<u32> = (1..4)
            .flat_map(|y| buffer[y * w as usize + 2..y * w as usize + 6].to_vec())
            .collect();
        assert_eq!(pixels, want);
    }
    // Cut to the bitmap; nothing for a rectangle outside it or empty, or a short bitmap.
    let (cut, pixels) = rect_pixels(&bmp, (5, 3, 99, 99), None).expect("partly inside");
    assert_eq!((cut, pixels.len()), ((5, 3, 7, 5), 4));
    assert!(rect_pixels(&bmp, (7, 0, 9, 2), None).is_none());
    assert!(rect_pixels(&bmp, (3, 3, 3, 4), None).is_none());
    assert!(rect_pixels(&bmp, (4, 3, 2, 4), None).is_none());
    let short = Bitmap {
        pixels: Vec::new(),
        ..Bitmap::new(2, 2)
    };
    assert!(rect_pixels(&short, (0, 0, 2, 2), None).is_none());
}

// ---- config ----

#[test]
fn a_config_takes_nonsense_sizes_as_its_defaults() {
    let c = Config::new("T")
        .size(f32::NAN, -1.0)
        .min_size(0.0, f32::INFINITY);
    assert_eq!(c.size, (900.0, 640.0));
    assert_eq!(c.min_size, (520.0, 360.0));
    let c = Config::new("T").size(800.0, 600.0).min_size(400.0, 300.0);
    assert_eq!((c.size, c.min_size), ((800.0, 600.0), (400.0, 300.0)));
    assert_eq!(c.app_id, "T");
    assert_eq!(Config::new("T").app_id("purge").app_id, "purge");
}

#[test]
fn a_config_is_in_the_foreground_unless_told_and_the_last_call_wins() {
    assert!(!Config::new("T").background);
    assert!(Config::new("T").background(true).background);
    assert!(
        !Config::new("T")
            .background(true)
            .background(false)
            .background
    );
    // The other builders leave it alone, and it leaves them alone.
    let c = Config::new("T")
        .background(true)
        .size(800.0, 600.0)
        .dark(true);
    assert!(c.background && c.dark);
    assert_eq!(c.size, (800.0, 600.0));
    assert!(format!("{c:?}").contains("background: true"));
}

#[test]
fn the_environment_turns_the_background_on_only_with_a_yes_and_never_off() {
    use std::ffi::OsStr;
    for on in [
        "1", "true", "TRUE", "Yes", "on", " 1 ", "	on
",
    ] {
        assert!(env_says_background(Some(OsStr::new(on))), "{on:?}");
    }
    for off in [
        "",
        " ",
        "0",
        "false",
        "no",
        "off",
        "2",
        "yes please",
        "1.0",
        "ja",
    ] {
        assert!(!env_says_background(Some(OsStr::new(off))), "{off:?}");
    }
    assert!(!env_says_background(None));
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        // Not Unicode: a lone surrogate.
        let bad = std::ffi::OsString::from_wide(&[0xD800]);
        assert!(!env_says_background(Some(&bad)));
    }
    // Whatever the variable says, an application's own `background(true)` stays.
    assert!(
        Config::new("T")
            .background(true)
            .background_from_env()
            .background
    );
    assert_eq!(BACKGROUND_ENV, "MDSHARED_BACKGROUND");
}

#[test]
fn the_host_makes_its_gfx_from_the_fixed_list_when_given_one() {
    assert!(Config::new("T").fonts.is_none());
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../mdshared-text/testdata/fonts/fixed-regular.ttf");
    let fonts = mdshared_text::fixed_fonts(&[&file]).unwrap();
    let c = Config::new("T").fonts(fonts).dark(true);
    let kept = c.fonts.as_ref().expect("the list is kept");
    assert_eq!(kept.family_names(), ["MDS Fixed Test"]);
    assert!(format!("{c:?}").contains("MDS Fixed Test"));
    assert!(
        !format!("{c:?}").contains(".ttf"),
        "no font path is printed"
    );
    // The window's Gfx: only the file's family with the list, the system's without it.
    assert_eq!(gfx_for(&c).family_names(), ["MDS Fixed Test"]);
    assert_ne!(
        gfx_for(&Config::new("T")).family_names(),
        ["MDS Fixed Test"]
    );
}

#[cfg(feature = "a11y")]
#[test]
fn accessibility_bounds_are_device_px() {
    let r = access_rect(Rect::new(10.0, 20.0, 30.0, 40.0), 1.5);
    assert_eq!((r.x0, r.y0, r.x1, r.y1), (15.0, 30.0, 60.0, 90.0));
    let r = access_rect(Rect::new(10.0, 20.0, 30.0, 40.0), f32::NAN);
    assert_eq!((r.x0, r.y0, r.x1, r.y1), (10.0, 20.0, 40.0, 60.0));
}
#[test]
fn all_damage_pieces_submit_before_native_placement_and_present() {
    use crate::anim::{Animator, Clock, ManualClock};
    use crate::child_window::{DeviceBounds, Frame, Placement, Visibility};
    use crate::gfx::{Gfx, Rect};
    use mdshared_text::Bitmap;
    use std::cell::RefCell;

    let trace = RefCell::new(Vec::new());
    let mut frame = Frame::default();
    let mut bmp = Bitmap::new(100, 100);
    let pieces = [(0, 0, 10, 10), (20, 10, 30, 20)];
    super::run::draw_place_present(
        &mut frame,
        &mut bmp,
        |frame, bmp| {
            let mut anim = Animator::new();
            anim.begin_frame(ManualClock::new().now());
            super::run::paint_regions(
                bmp,
                &mut Gfx::new(),
                &mut anim,
                &mut super::timers::NamedTimers::default(),
                None,
                1.0,
                &pieces,
                |_, _, _, region: Rect, _| {
                    assert!(frame.applied.is_none());
                    trace.borrow_mut().push(region.x as i32);
                    frame.queue(region, Visibility::Shown, false);
                },
            );
        },
        |frame| {
            assert_eq!(*trace.borrow(), [0, 20]);
            let (to, _) = frame.take_submission(1.0, (100, 100)).expect("a change");
            super::children::Plan::new(vec![(0, frame.applied, to)], (100, 100))
        },
        |_, plan, _| {
            // The child was nowhere and enters its slot: the slot is revealed first.
            assert_eq!(plan.reveal.rects, [(20, 10, 30, 20)]);
            trace.borrow_mut().push(-3);
        },
        |frame, _| {
            assert_eq!(*trace.borrow(), [0, 20, -3]);
            frame.applied = Some(Placement::Shown(DeviceBounds {
                x: 20,
                y: 10,
                width: 10,
                height: 10,
            }));
            trace.borrow_mut().push(-1);
        },
        |_, _| {
            assert_eq!(*trace.borrow(), [0, 20, -3, -1]);
            trace.borrow_mut().push(-2);
        },
    );
    assert_eq!(trace.into_inner(), [0, 20, -3, -1, -2]);
}

#[test]
fn a_frame_whose_children_do_not_move_draws_places_and_presents_with_no_reveal() {
    use super::children::Plan;
    use crate::child_window::{DeviceBounds, Placement};
    use mdshared_text::Bitmap;
    use std::cell::RefCell;

    let shown = Placement::Shown(DeviceBounds {
        x: 4,
        y: 4,
        width: 8,
        height: 8,
    });
    // No change at all, and changes that show nothing in the client area.
    for plan in [
        Plan::default(),
        Plan::new(Vec::new(), (100, 100)),
        Plan::new(
            vec![(
                0,
                Some(Placement::Parked(DeviceBounds {
                    x: -8,
                    y: -8,
                    width: 8,
                    height: 8,
                })),
                Placement::Hidden,
            )],
            (100, 100),
        ),
        Plan::new(vec![(0, None, shown)], (0, 0)),
    ] {
        let trace = RefCell::new(Vec::new());
        let mut bmp = Bitmap::new(4, 4);
        super::run::draw_place_present(
            &mut (),
            &mut bmp,
            |_, _| trace.borrow_mut().push("draw"),
            |_| {
                trace.borrow_mut().push("plan");
                plan
            },
            |_, _, _| trace.borrow_mut().push("reveal"),
            |_, _| trace.borrow_mut().push("place"),
            |_, _| trace.borrow_mut().push("present"),
        );
        assert_eq!(trace.into_inner(), ["draw", "plan", "place", "present"]);
    }
}

// ---- the strip a moving or shrinking child uncovers ----

/// One frame through the host's order with fake children: each of `slots` is submitted for the
/// child of its place, the plan is the real `Children::plan` at `scale`, and the trace says
/// what ran and what the reveal was told to write. The placements are then taken as applied.
fn strip_frame(
    children: &mut super::children::Children,
    scale: f32,
    client: (u32, u32),
    slots: &[(Rect, crate::child_window::Visibility)],
) -> Vec<String> {
    use super::children::Children;
    use mdshared_text::Bitmap;
    use std::cell::RefCell;

    let trace = RefCell::new(Vec::new());
    let says = |what: String| trace.borrow_mut().push(what);
    let ids = children.ids();
    let mut bmp = Bitmap::new(4, 4);
    super::run::draw_place_present(
        children,
        &mut bmp,
        |c: &mut Children, _| {
            says("draw".into());
            for (id, &(slot, vis)) in ids.iter().zip(slots) {
                c.place(*id, slot, vis).expect("a known child");
            }
        },
        |c| {
            says("plan".into());
            c.plan(scale, client)
        },
        |_, plan, _| {
            says(format!(
                "reveal {:?} strips {:?}",
                plan.reveal.rects, plan.reveal.strips
            ));
        },
        |c, plan| {
            let moved: Vec<_> = plan.placements_for_test().iter().map(|&(i, _)| i).collect();
            says(format!("move {moved:?}"));
            c.settle(&plan);
        },
        |_, _| says("present".into()),
    );
    trace.into_inner()
}

fn at_slot(x: f32, y: f32, w: f32, h: f32) -> (Rect, crate::child_window::Visibility) {
    (
        Rect::new(x, y, w, h),
        crate::child_window::Visibility::Shown,
    )
}

/// A host with fake children opted in to strip refresh and placed in their first slots.
fn settled(
    first: &[(Rect, crate::child_window::Visibility)],
    scale: f32,
    client: (u32, u32),
) -> super::children::Children {
    let mut c = super::children::Children::with_fake_adapters(first.len());
    for id in c.ids() {
        c.set_order(id, crate::child_window::PresentOrder::RevealWithStrips)
            .unwrap();
    }
    strip_frame(&mut c, scale, client, first);
    c
}

const CLIENT: (u32, u32) = (200, 100);

#[test]
fn a_child_that_moves_has_the_strip_it_uncovers_written_in_the_reveal_before_the_move() {
    let mut c = settled(&[at_slot(10.0, 10.0, 40.0, 30.0)], 1.0, CLIENT);
    assert_eq!(
        strip_frame(&mut c, 1.0, CLIENT, &[at_slot(30.0, 10.0, 40.0, 30.0)]),
        [
            "draw",
            "plan",
            "reveal [(30, 10, 70, 40)] strips [(0, (10, 10, 30, 40))]",
            "move [0]",
            "present"
        ]
    );
}

#[test]
fn a_child_that_keeps_the_order_gets_no_strip_standing_or_for_one_frame() {
    use crate::child_window::PresentOrder;
    let mut c = settled(&[at_slot(10.0, 10.0, 40.0, 30.0)], 1.0, CLIENT);
    let id = c.ids()[0];
    c.set_order(id, PresentOrder::MoveThenPresent).unwrap();
    assert_eq!(
        strip_frame(&mut c, 1.0, CLIENT, &[at_slot(30.0, 10.0, 40.0, 30.0)]),
        ["draw", "plan", "move [0]", "present"]
    );
    // The one-frame request is made while the frame is drawn, as `keep_child_order_this_frame` does.
    let mut once = settled(&[at_slot(10.0, 10.0, 40.0, 30.0)], 1.0, CLIENT);
    once.keep_order_once(once.ids()[0]).unwrap();
    assert_eq!(
        strip_frame(&mut once, 1.0, CLIENT, &[at_slot(30.0, 10.0, 40.0, 30.0)]),
        ["draw", "plan", "move [0]", "present"]
    );
}

#[test]
fn a_child_that_shrinks_has_the_strip_beside_and_below_it_written() {
    let mut c = settled(&[at_slot(10.0, 10.0, 40.0, 30.0)], 1.0, CLIENT);
    assert_eq!(
        strip_frame(&mut c, 1.0, CLIENT, &[at_slot(10.0, 10.0, 25.0, 30.0)])[2],
        "reveal [(10, 10, 35, 40)] strips [(0, (35, 10, 50, 40))]"
    );
    assert_eq!(
        strip_frame(&mut c, 1.0, CLIENT, &[at_slot(10.0, 10.0, 25.0, 12.0)])[2],
        "reveal [(10, 10, 35, 22)] strips [(0, (10, 22, 35, 40))]",
        "a second shrink, from the state the first left"
    );
}

#[test]
fn a_child_that_grows_has_no_strip() {
    let mut c = settled(&[at_slot(10.0, 10.0, 40.0, 30.0)], 1.0, CLIENT);
    assert_eq!(
        strip_frame(&mut c, 1.0, CLIENT, &[at_slot(10.0, 10.0, 60.0, 30.0)]),
        [
            "draw",
            "plan",
            "reveal [(10, 10, 70, 40)] strips []",
            "move [0]",
            "present"
        ]
    );
}

#[test]
fn a_child_that_moves_and_shrinks_gets_the_pieces_of_the_old_rectangle_outside_the_new_one() {
    let mut c = settled(&[at_slot(10.0, 10.0, 40.0, 30.0)], 1.0, CLIENT);
    assert_eq!(
        strip_frame(&mut c, 1.0, CLIENT, &[at_slot(20.0, 10.0, 20.0, 20.0)])[2],
        "reveal [(20, 10, 40, 30)] strips [(0, (10, 30, 50, 40)), (0, (10, 10, 20, 30)), (0, (40, 10, 50, 30))]"
    );
}

#[test]
fn another_visible_child_keeps_its_area_out_of_the_strip() {
    let (a, b) = (
        at_slot(10.0, 10.0, 40.0, 30.0),
        at_slot(40.0, 10.0, 40.0, 30.0),
    );
    let mut c = settled(&[a, b], 1.0, CLIENT);
    assert_eq!(
        strip_frame(&mut c, 1.0, CLIENT, &[at_slot(10.0, 10.0, 20.0, 30.0), b]),
        [
            "draw",
            "plan",
            "reveal [(10, 10, 30, 40)] strips [(0, (30, 10, 40, 40))]",
            "move [0]",
            "present"
        ],
        "the part of A's old slot under B is not written"
    );
    // Both shrink in one frame: each strip leaves out the other's rectangle as it is now.
    let mut c = settled(&[a, b], 1.0, CLIENT);
    assert_eq!(
        strip_frame(
            &mut c,
            1.0,
            CLIENT,
            &[
                at_slot(10.0, 10.0, 20.0, 30.0),
                at_slot(40.0, 10.0, 20.0, 30.0)
            ]
        )[2],
        "reveal [(10, 10, 30, 40), (40, 10, 60, 40)] strips [(0, (30, 10, 40, 40)), (1, (60, 10, 80, 40))]"
    );
}

#[test]
fn a_hidden_child_does_not_cut_the_strip() {
    use crate::child_window::Visibility;
    let a = at_slot(10.0, 10.0, 40.0, 30.0);
    let hidden = (Rect::new(30.0, 10.0, 40.0, 30.0), Visibility::Hidden);
    let mut c = settled(&[a, hidden], 1.0, CLIENT);
    assert_eq!(
        strip_frame(
            &mut c,
            1.0,
            CLIENT,
            &[at_slot(10.0, 10.0, 20.0, 30.0), hidden]
        )[2],
        "reveal [(10, 10, 30, 40)] strips [(0, (30, 10, 50, 40))]"
    );
    // A child that is hidden in the same frame is revealed whole by its own change.
    let b = at_slot(30.0, 50.0, 40.0, 30.0);
    let mut c = settled(&[a, b], 1.0, CLIENT);
    assert_eq!(
        strip_frame(
            &mut c,
            1.0,
            CLIENT,
            &[at_slot(10.0, 10.0, 20.0, 30.0), hidden]
        )[2],
        "reveal [(10, 10, 30, 40), (30, 50, 70, 80)] strips [(0, (30, 10, 50, 40))]"
    );
}

#[test]
fn a_child_partly_off_the_window_uncovers_only_what_is_inside_it() {
    let mut c = settled(&[at_slot(170.0, 80.0, 40.0, 30.0)], 1.0, CLIENT);
    assert_eq!(
        strip_frame(&mut c, 1.0, CLIENT, &[at_slot(150.0, 80.0, 40.0, 30.0)])[2],
        "reveal [(150, 80, 190, 100)] strips [(0, (190, 80, 200, 100))]"
    );
    // Moving wholly off the window: the placement becomes parked, a leaving child, whose old
    // rectangle is revealed whole as before, not as a strip.
    assert_eq!(
        strip_frame(&mut c, 1.0, CLIENT, &[at_slot(500.0, 500.0, 40.0, 30.0)])[2],
        "reveal [(150, 80, 190, 100)] strips []"
    );
    // Entering from off the window: nothing of the old rectangle is inside.
    assert_eq!(
        strip_frame(&mut c, 1.0, CLIENT, &[at_slot(100.0, 20.0, 40.0, 30.0)])[2],
        "reveal [(100, 20, 140, 50)] strips []"
    );
}

#[test]
fn at_scale_one_and_a_half_the_strip_is_in_device_pixels() {
    let client = (300, 150);
    let mut c = settled(&[at_slot(10.0, 10.0, 40.0, 30.0)], 1.5, client);
    assert_eq!(
        strip_frame(&mut c, 1.5, client, &[at_slot(30.0, 10.0, 40.0, 30.0)])[2],
        "reveal [(45, 15, 105, 60)] strips [(0, (15, 15, 45, 60))]",
        "logical 10..50 x 10..40 is device 15..75 x 15..60, and the move is 30 device px"
    );
    assert_eq!(
        strip_frame(&mut c, 1.5, client, &[at_slot(30.0, 10.0, 25.0, 30.0)])[2],
        "reveal [(45, 15, 83, 60)] strips [(0, (83, 15, 105, 60))]",
        "a width of 25 is 37.5 device px, snapped as the placement snaps it"
    );
}

#[test]
fn a_frame_with_no_change_or_no_visible_move_writes_no_strip() {
    use crate::child_window::Visibility;
    let a = at_slot(10.0, 10.0, 40.0, 30.0);
    let mut c = settled(&[a], 1.0, CLIENT);
    assert_eq!(
        strip_frame(&mut c, 1.0, CLIENT, &[a]),
        ["draw", "plan", "move []", "present"]
    );
    // Leaving reveals the old rectangle whole, as before; it is not also a strip.
    assert_eq!(
        strip_frame(
            &mut c,
            1.0,
            CLIENT,
            &[(Rect::new(10.0, 10.0, 40.0, 30.0), Visibility::Hidden)]
        )[2],
        "reveal [(10, 10, 50, 40)] strips []"
    );
    // Entering from hidden reveals the new rectangle only.
    assert_eq!(
        strip_frame(&mut c, 1.0, CLIENT, &[a])[2],
        "reveal [(10, 10, 50, 40)] strips []"
    );
}

/// Runs one frame through `draw_place_present` with the given plan and records the calls in
/// order, and what the reveal was asked to write.
fn traced_frame(plan: super::children::Plan) -> (Vec<String>, Option<bool>) {
    use mdshared_text::Bitmap;
    use std::cell::{Cell, RefCell};

    let trace = RefCell::new(Vec::new());
    let revealed = Cell::new(None);
    let mut bmp = Bitmap::new(4, 4);
    let says = |what: String| trace.borrow_mut().push(what);
    super::run::draw_place_present(
        &mut (),
        &mut bmp,
        |_, _| says("draw".into()),
        |_| {
            says("plan".into());
            plan
        },
        |_, plan, _| {
            says(format!("reveal {:?}", plan.reveal.rects));
            revealed.set(Some(true));
        },
        |_, plan| {
            let moved: Vec<_> = plan.changes_for_test();
            says(format!("move {moved:?}"));
        },
        |_, _| says("present".into()),
    );
    (trace.into_inner(), revealed.get())
}

fn shown_at(x: i32) -> crate::child_window::Placement {
    crate::child_window::Placement::Shown(crate::child_window::DeviceBounds {
        x,
        y: 0,
        width: 10,
        height: 10,
    })
}

#[test]
fn the_default_order_is_draw_plan_reveal_move_present() {
    use super::children::Plan;
    let plan = Plan::new(vec![(0, None, shown_at(20))], (100, 100));
    let (trace, revealed) = traced_frame(plan);
    assert_eq!(
        trace,
        [
            "draw",
            "plan",
            "reveal [(20, 0, 30, 10)]",
            "move [0]",
            "present"
        ]
    );
    assert_eq!(revealed, Some(true));
}

#[test]
fn an_opted_out_child_gets_the_order_from_before_the_reveal_draw_move_present() {
    use super::children::Plan;
    use crate::child_window::Placement;
    // Entering, leaving and moving, each with the child opted out: no reveal call at all.
    for (from, to) in [
        (None, shown_at(20)),
        (Some(shown_at(20)), Placement::Hidden),
        (Some(shown_at(20)), shown_at(40)),
    ] {
        let plan = Plan::with_orders(vec![(0, from, to)], (100, 100), &[0]);
        let (trace, revealed) = traced_frame(plan);
        assert_eq!(trace, ["draw", "plan", "move [0]", "present"], "{from:?}");
        assert_eq!(revealed, None, "the reveal is not called, so no result");
    }
}

#[test]
fn one_frame_of_an_override_leaves_the_next_frame_in_the_default_order() {
    use super::children::Plan;
    let first = Plan::with_orders(vec![(0, None, shown_at(20))], (100, 100), &[0]);
    let second = Plan::with_orders(vec![(0, Some(shown_at(20)), shown_at(40))], (100, 100), &[]);
    assert_eq!(
        traced_frame(first).0,
        ["draw", "plan", "move [0]", "present"]
    );
    assert_eq!(
        traced_frame(second).0,
        [
            "draw",
            "plan",
            "reveal [(40, 0, 50, 10)]",
            "move [0]",
            "present"
        ]
    );
}

#[test]
fn with_one_child_opted_out_and_one_not_the_frame_reveals_only_for_the_other() {
    use super::children::Plan;
    let changes = vec![(0, None, shown_at(20)), (1, None, shown_at(60))];
    let plan = Plan::with_orders(changes, (100, 100), &[0]);
    let (trace, revealed) = traced_frame(plan);
    assert_eq!(
        trace,
        [
            "draw",
            "plan",
            "reveal [(60, 0, 70, 10)]",
            "move [0, 1]",
            "present"
        ],
        "both still move, in registration order, after the one reveal"
    );
    assert_eq!(revealed, Some(true));
}

#[test]
fn the_present_report_says_no_reveal_when_every_changing_child_opted_out() {
    use super::children::Plan;
    use super::presents::{Presents, Sent};
    use std::time::Instant;
    let mut presents = Presents::default();
    for (keep, want) in [
        (&[0usize, 1][..], None),
        (&[0][..], Some(true)),
        (&[][..], Some(true)),
    ] {
        let plan = Plan::with_orders(
            vec![(0, None, shown_at(20)), (1, None, shown_at(60))],
            (100, 100),
            keep,
        );
        let (_, revealed) = traced_frame(plan);
        let id = presents.begin();
        let report = presents.finish(id, Sent::Done, revealed, true, false, Instant::now());
        assert_eq!(report.reveal_ok, want, "{keep:?}");
        assert!(report.ok && report.attempted && report.error.is_none());
    }
    // A failed present still reports as failed beside an opted-out frame.
    let id = presents.begin();
    let report = presents.finish(
        id,
        Sent::Failed("present: lost".into()),
        None,
        true,
        false,
        Instant::now(),
    );
    assert!(!report.ok && report.attempted && report.reveal_ok.is_none());
}

// ---- files from the system ----

#[test]
fn files_hovered_cancelled_and_dropped_become_the_toolkits_events_with_their_paths() {
    use std::path::PathBuf;
    use winit::event::WindowEvent;
    let path = PathBuf::from("letters").join("a.txt");
    assert_eq!(
        file_event(WindowEvent::HoveredFile(path.clone())),
        Some(Event::FileHovered(path.clone()))
    );
    assert_eq!(
        file_event(WindowEvent::HoveredFileCancelled),
        Some(Event::FileHoverCancelled)
    );
    assert_eq!(
        file_event(WindowEvent::DroppedFile(path.clone())),
        Some(Event::FileDropped(path))
    );
}

#[test]
fn winits_drop_target_is_on_by_default_and_can_be_turned_back_on() {
    let config = Config::new("t");
    assert!(config.winit_drop_target);
    let off = config.winit_drop_target(false).file_drop_points(true);
    assert!(!off.winit_drop_target);
    assert!(off.winit_drop_target(true).winit_drop_target);
}

#[cfg(windows)]
#[test]
fn the_windows_attributes_keep_winits_default_drop_target_unless_disabled() {
    use winit::platform::windows::WindowAttributesExtWindows;
    use winit::window::Window;

    // Winit exposes the Windows attributes only through Debug. Compare with the
    // same version's builders so the test does not depend on the spelling of a field.
    let attrs = |config| run::windows_attributes(Window::default_attributes(), &config);
    let config = Config::new("t");
    let default = Window::default_attributes().with_undecorated_shadow(true);
    let off = default.clone().with_drag_and_drop(false);
    assert_ne!(format!("{default:?}"), format!("{off:?}"));
    assert_eq!(
        format!("{:?}", attrs(config.clone())),
        format!("{default:?}")
    );
    assert_eq!(
        format!("{:?}", attrs(config.winit_drop_target(false))),
        format!("{off:?}")
    );
}

#[test]
fn by_default_a_drop_of_several_files_is_one_file_dropped_event_for_each_in_order() {
    use std::path::PathBuf;
    use winit::event::WindowEvent;
    assert!(!Config::new("t").file_drop_points);
    assert!(Config::new("t").file_drop_points(true).file_drop_points);
    let names = ["c.png", "a.png", "b.png"];
    let events: Vec<_> = names
        .iter()
        .map(|n| file_event(WindowEvent::DroppedFile(PathBuf::from(n))))
        .collect();
    let want: Vec<_> = names
        .iter()
        .map(|n| Some(Event::FileDropped(PathBuf::from(n))))
        .collect();
    assert_eq!(events, want);
}

#[test]
fn events_that_are_not_about_files_are_not_files() {
    use winit::event::WindowEvent;
    assert_eq!(file_event(WindowEvent::Destroyed), None);
    assert_eq!(file_event(WindowEvent::CloseRequested), None);
    assert_eq!(file_event(WindowEvent::Occluded(true)), None);
}

#[test]
fn a_restore_does_nothing_where_the_system_does_not_say_whether_the_window_is_minimized() {
    assert_eq!(restore_step(None, true, false), Restore::Nothing);
    assert_eq!(restore_step(None, false, false), Restore::Nothing);
    assert_eq!(restore_step(Some(true), true, false), Restore::Unminimize);
    assert_eq!(restore_step(Some(true), false, false), Restore::Unminimize);
    assert_eq!(restore_step(Some(false), true, false), Restore::Unmaximize);
    assert_eq!(restore_step(Some(false), false, false), Restore::Nothing);
}

#[test]
fn a_minimized_window_stays_so_where_bringing_it_back_would_activate_it() {
    assert_eq!(restore_step(Some(true), true, true), Restore::Nothing);
    assert_eq!(restore_step(Some(true), false, true), Restore::Nothing);
    // A maximized window on screen is still brought to its normal size.
    assert_eq!(restore_step(Some(false), true, true), Restore::Unmaximize);
}

#[test]
fn the_context_menu_key_is_the_menu_key_event_and_other_unnamed_keys_stay_unnamed_keys() {
    use crate::keys::Mods;
    use winit::keyboard::{Key, NamedKey};
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    for mods in [Mods::default(), ctrl] {
        for repeat in [false, true] {
            assert_eq!(
                key(&Key::Named(NamedKey::ContextMenu), mods, None, repeat),
                Event::MenuKey { mods, repeat }
            );
        }
    }
    assert_eq!(
        key(&Key::Named(NamedKey::Process), Mods::default(), None, false),
        Event::Key(KeyPress {
            name: None,
            mods: Mods::default(),
            text: None,
            repeat: false,
        })
    );
    assert!(matches!(
        key(&Key::Named(NamedKey::F10), Mods::default(), None, false),
        Event::Key(KeyPress {
            name: Some(crate::keys::KeyName::F(10)),
            ..
        })
    ));
}

#[test]
fn a_move_is_the_windows_corner_in_logical_px_and_nothing_while_minimized() {
    assert_eq!(
        moved((300, -150), 1.5, false),
        Some(Event::Moved {
            x: 200.0,
            y: -100.0
        })
    );
    // The second way: each coordinate divided by the scale.
    let mut rng = Lcg(7);
    for _ in 0..200 {
        let x = rng.below(8000) as i32 - 4000;
        let y = rng.below(8000) as i32 - 4000;
        let scale = [1.0, 1.25, 1.5, 2.0, 3.0][rng.below(5) as usize];
        assert_eq!(
            moved((x, y), scale, false),
            Some(Event::Moved {
                x: (f64::from(x) / f64::from(scale)) as f32,
                y: (f64::from(y) / f64::from(scale)) as f32,
            })
        );
    }
    // Windows parks a minimized window at (-32000, -32000): not a move to tell.
    assert_eq!(moved((-32000, -32000), 1.0, true), None);
    assert_eq!(moved((10, 10), 2.0, true), None);
}

#[test]
fn a_move_at_a_nonsense_scale_counts_the_scale_as_one() {
    for s in [0.0, -2.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(
            moved((40, -7), s, false),
            Some(Event::Moved { x: 40.0, y: -7.0 }),
            "scale {s}"
        );
    }
    assert_eq!(
        moved((i32::MIN, i32::MAX), 1.0, false),
        Some(Event::Moved {
            x: i32::MIN as f32,
            y: i32::MAX as f32
        })
    );
}

#[test]
fn a_title_bar_mode_is_kept_only_once_the_application_chose_one() {
    // Never said: light, and not kept (the window takes the system's mode at a settings
    // change, as before).
    let c = Config::new("T");
    assert!(!c.dark && !c.dark_pinned);
    // Said, dark or light: kept.
    let c = Config::new("T").dark(true);
    assert!(c.dark && c.dark_pinned);
    let c = Config::new("T").dark(false);
    assert!(!c.dark && c.dark_pinned, "light is a choice too");
    // The last call is the mode, and the other builders leave it alone.
    let c = Config::new("T").dark(true).dark(false).size(800.0, 600.0);
    assert!(!c.dark && c.dark_pinned);
}

/// The Windows keeper behind [`Config::dark`] and [`Cx::set_dark`], run here too because the
/// `host::` filter of CI does not select `platform::title_theme`'s own tests.
#[cfg(windows)]
#[test]
fn a_pinned_title_bar_mode_is_set_again_after_a_settings_change() {
    crate::platform::title_theme::tests::kept_mode_is_set_again();
}

#[test]
fn set_dark_sets_the_mode_when_it_changes_and_also_at_the_first_pin() {
    use super::run::must_style;
    for current in [false, true] {
        for wanted in [false, true] {
            // Not pinned yet: winit may have put the system's mode on the window, so the host's
            // `current` is not what the window shows and the mode is set even when equal.
            assert!(must_style(current, wanted, false), "{current} {wanted}");
            assert_eq!(must_style(current, wanted, true), current != wanted);
        }
    }
}

/// The Windows keeper's order and teardown cases (see `platform::title_theme`), run here for
/// the same reason as the test above.
#[cfg(windows)]
#[test]
fn the_title_bar_keeper_survives_another_subclass_and_a_destroy_inside_the_message() {
    crate::platform::title_theme::tests::order_and_teardown();
}

#[test]
fn tiled_x11_window_keeps_in_client_resize_band_while_restored_client_margin_uses_outside_only() {
    use super::run::resize_band;
    use crate::window::ResizeBand;

    // Restored Linux client-margin (Wayland or X11): outer shadow band is active on all 4 sides.
    assert_eq!(resize_band(36, false, false), ResizeBand::OUTSIDE_ONLY);
    // Tiled X11 client-margin keeps margin > 0 for child windows, but shadow.rs zeroes the outer
    // input band; must fall back to the in-client band instead of losing resize altogether.
    assert_eq!(resize_band(36, true, false), ResizeBand::ALL);
    // Wayland tiled / maximized has margin == 0.
    assert_eq!(resize_band(0, true, false), ResizeBand::ALL);
    // Windows with outer sizing frame: top stays in-client, left/right/bottom outside.
    assert_eq!(resize_band(0, false, true), ResizeBand::TOP_ONLY);
    // Linux without client-margin (KWin or no shadow).
    assert_eq!(resize_band(0, false, false), ResizeBand::ALL);
}

#[test]
fn moved_position_offsets_left_by_outer_frame_inset_leaving_top_flush() {
    use super::run::moved_position;

    assert_eq!(moved_position((192, 100), (8, 8)), (200, 100));
    assert_eq!(moved_position((-8, 0), (8, 8)), (0, 0));
    assert_eq!(moved_position((200, 100), (0, 0)), (200, 100));
    assert_eq!(moved_position((200, 100), (-4, -4)), (200, 100));
}
