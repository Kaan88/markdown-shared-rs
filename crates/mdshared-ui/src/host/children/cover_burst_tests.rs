//! Exercises the cover planner and frame preparation without native windows.

use super::*;
use crate::anim::{Clock, ManualClock};
use std::cell::Cell;

const CLIENT: (u32, u32) = (100, 80);

fn slot(x: f32) -> Rect {
    Rect::new(x, 3.0, 30.0, 30.0)
}

fn submit(children: &mut Children<()>, x: f32, final_placement: bool) -> Plan {
    let id = children.ids()[0];
    children
        .place_for_frame(id, slot(x), Visibility::Shown, final_placement)
        .unwrap();
    children.plan(1.0, CLIENT)
}

fn setup(cover_on: bool) -> Children<()> {
    let mut children = Children::fake_children(1);
    if cover_on {
        children
            .set_cover(children.ids()[0], Some(CoverUntilReady::default()))
            .unwrap();
    }
    let initial = submit(&mut children, 2.0, false);
    children.settle(&initial);
    children.parent_presented(&Sent::Done, true);
    children
}

fn capture(children: &mut Children<()>, plan: &Plan, clock: &ManualClock) {
    let captures = Cell::new(0);
    children.prepare_covers_with(
        plan,
        || clock.now(),
        |_, _| {
            captures.set(captures.get() + 1);
            Some(())
        },
        |_, _| Some(()),
        || true,
    );
    assert_eq!(captures.get(), 1);
}

fn no_capture(children: &mut Children<()>, plan: &Plan, clock: &ManualClock) {
    children.prepare_covers_with::<()>(
        plan,
        || clock.now(),
        |_, _| panic!("a throttled move must not capture"),
        |_, _| unreachable!(),
        || unreachable!(),
    );
    assert_eq!(children.cover_target(children.ids()[0]), None);
}

#[test]
fn capture_show_and_flush_failures_each_throttle_moves_until_the_quiet_interval() {
    #[derive(Clone, Copy, Debug)]
    enum Failure {
        Capture,
        Show,
        Flush,
    }

    for failure in [Failure::Capture, Failure::Show, Failure::Flush] {
        let clock = ManualClock::new();
        let mut children = setup(true);
        let first = submit(&mut children, 5.0, false);
        let attempts = Cell::new(0);
        children.prepare_covers_with(
            &first,
            || clock.now(),
            |_, _| {
                attempts.set(attempts.get() + 1);
                (!matches!(failure, Failure::Capture)).then_some(())
            },
            |_, _| (!matches!(failure, Failure::Show)).then_some(()),
            || !matches!(failure, Failure::Flush),
        );
        assert_eq!(attempts.get(), 1, "{failure:?}");
        assert_eq!(
            children.cover_target(children.ids()[0]),
            None,
            "{failure:?}"
        );
        children.settle(&first);

        for x in [6.0, 7.0, 8.0, 9.0] {
            clock.advance_ms(16);
            let during_drag = submit(&mut children, x, false);
            assert_eq!(during_drag.placements_for_test().len(), 1, "{failure:?}");
            no_capture(&mut children, &during_drag, &clock);
            children.settle(&during_drag);
        }
        clock.advance_ms(50);
        let next_drag = submit(&mut children, 10.0, false);
        capture(&mut children, &next_drag, &clock);
        assert!(
            children.cover_target(children.ids()[0]).is_some(),
            "{failure:?}"
        );
    }
}

#[test]
fn marking_the_last_move_or_resubmitting_the_same_slot_gets_one_fresh_cover() {
    for last_x in [6.0, 7.0] {
        let clock = ManualClock::new();
        let mut children = setup(true);
        let id = children.ids()[0];
        let first = submit(&mut children, 5.0, false);
        capture(&mut children, &first, &clock);
        children.settle(&first);
        let old_ticket = children.cover_target(id).unwrap().0;
        assert!(children.ready(id, old_ticket));

        clock.advance_ms(16);
        let unmarked = submit(&mut children, 6.0, false);
        no_capture(&mut children, &unmarked, &clock);
        children.settle(&unmarked);

        clock.advance_ms(16);
        let marked = submit(&mut children, last_x, true);
        assert_eq!(
            marked.placements_for_test().len(),
            usize::from(last_x != 6.0)
        );
        capture(&mut children, &marked, &clock);
        children.settle(&marked);
        let (ticket, bounds) = children.cover_target(id).unwrap();
        assert_eq!(bounds.x, last_x as i32);
        assert_ne!(ticket, old_ticket);
        assert!(!children.ready(id, old_ticket));
        assert!(!children.plan(1.0, CLIENT).has_covers());
        let before_expiry = clock.now();
        clock.advance_ms(49);
        children.maintain_covers_with(clock.now(), |_| true);
        assert_eq!(
            children.cover_deadline(),
            Some(before_expiry + std::time::Duration::from_millis(50))
        );
        clock.advance_ms(1);
        children.maintain_covers_with(clock.now(), |_| true);
        assert_eq!(children.cover_target(id), None);
        let next = submit(&mut children, 8.0, false);
        capture(&mut children, &next, &clock);
    }
}

#[test]
fn a_final_submission_takes_a_fresh_picture_even_when_the_current_cover_fits() {
    let clock = ManualClock::new();
    let mut children = setup(true);
    let id = children.ids()[0];
    let first = submit(&mut children, 5.0, false);
    capture(&mut children, &first, &clock);
    children.settle(&first);
    let marked = submit(&mut children, 4.0, true);
    capture(&mut children, &marked, &clock);
    children.settle(&marked);
    assert!(children.ready(id, children.cover_target(id).unwrap().0));
    let next = submit(&mut children, 7.0, false);
    capture(&mut children, &next, &clock);
}

#[test]
fn a_final_submission_can_start_a_full_timeout_on_the_burst_expiry_turn() {
    let clock = ManualClock::new();
    let mut children = setup(true);
    let first = submit(&mut children, 5.0, false);
    capture(&mut children, &first, &clock);
    children.settle(&first);
    for x in [3.0, 4.0, 5.0] {
        clock.advance_ms(40);
        let movement = submit(&mut children, x, false);
        children.prepare_covers_with::<()>(
            &movement,
            || clock.now(),
            |_, _| panic!("a contained move should keep the existing cover"),
            |_, _| unreachable!(),
            || unreachable!(),
        );
        children.settle(&movement);
    }
    clock.advance_ms(30);
    assert_eq!(children.cover_deadline(), Some(clock.now()));
    let last = submit(&mut children, 6.0, true);
    capture(&mut children, &last, &clock);
    assert_eq!(
        children.cover_deadline(),
        Some(clock.now() + std::time::Duration::from_millis(50))
    );
}

#[test]
fn a_final_submission_has_the_ordinary_plan_when_the_cover_is_off() {
    let mut ordinary = setup(false);
    let mut marked = setup(false);
    for x in [4.0, 4.0, 8.0] {
        let a = submit(&mut ordinary, x, false);
        let b = submit(&mut marked, x, true);
        assert_eq!(a, b);
        ordinary.settle(&a);
        marked.settle(&b);
    }
}

#[test]
fn a_later_ordinary_submission_replaces_a_final_mark() {
    let mut children = setup(true);
    let id = children.ids()[0];
    children
        .place_for_frame(id, slot(2.0), Visibility::Shown, true)
        .unwrap();
    children.place(id, slot(2.0), Visibility::Shown).unwrap();
    assert!(!children.plan(1.0, CLIENT).has_covers());
}
