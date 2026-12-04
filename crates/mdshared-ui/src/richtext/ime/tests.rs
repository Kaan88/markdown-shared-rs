#![allow(clippy::reversed_empty_ranges, clippy::type_complexity)] // reversed and huge ranges are what is tested
//! The composer's state machine on scripted events, in both orders of the end of a composition,
//! and the candidate area. The scripts that start from winit's own `Ime` events are in
//! `host::ime`'s tests, which the `host::` filter runs.

use super::*;

fn pre(text: &str, cursor: Option<(usize, usize)>) -> Option<Preedit> {
    Preedit::new(text.into(), cursor)
}

const AT: fn() -> (u64, Range<usize>) = || (7, 4..4);

#[test]
fn the_windows_order_is_composing_then_ended_then_committed_over_the_same_range() {
    let mut c = Composer::new();
    assert_eq!(
        c.preedit(pre("か", Some((3, 3))), AT()),
        ImeOutcome::Composing
    );
    assert_eq!(c.composition().unwrap().replace, 4..4);
    assert_eq!(
        c.preedit(pre("かな", Some((6, 6))), AT()),
        ImeOutcome::Composing
    );
    // the same preedit again changes nothing
    assert_eq!(
        c.preedit(pre("かな", Some((6, 6))), AT()),
        ImeOutcome::Unused
    );
    assert_eq!(
        c.preedit(None, AT()),
        ImeOutcome::Ended {
            block: 7,
            replace: 4..4
        }
    );
    assert!(c.composition().is_none());
    // nothing was applied, so the selection is still there for the commit
    assert_eq!(
        c.commit("家", AT()),
        ImeOutcome::Committed {
            block: 7,
            replace: 4..4,
            text: "家".into()
        }
    );
    assert!(c.composition().is_none());
}

#[test]
fn the_other_order_commits_first_and_the_empty_preedit_after_it_is_nothing() {
    let mut c = Composer::new();
    c.preedit(pre("か", None), AT());
    // the caret moved on in the meantime (it must not matter): the composition's range counts
    assert_eq!(
        c.commit("家", (7, 9..9)),
        ImeOutcome::Committed {
            block: 7,
            replace: 4..4,
            text: "家".into()
        }
    );
    assert!(c.composition().is_none());
    assert_eq!(c.preedit(None, (7, 9..9)), ImeOutcome::Unused);
}

#[test]
fn escape_is_an_end_with_no_commit_and_ending_twice_is_once() {
    let mut c = Composer::new();
    c.preedit(pre("か", None), (2, 1..3));
    assert_eq!(
        c.preedit(None, (2, 1..3)),
        ImeOutcome::Ended {
            block: 2,
            replace: 1..3
        }
    );
    assert_eq!(c.preedit(None, (2, 1..3)), ImeOutcome::Unused);
    assert_eq!(c.disabled(), ImeOutcome::Unused);
    assert_eq!(c.cancel(), ImeOutcome::Unused);
}

#[test]
fn disabled_and_cancel_end_a_composition_and_never_commit() {
    for end in [
        Composer::disabled as fn(&mut Composer) -> ImeOutcome,
        Composer::cancel,
    ] {
        let mut c = Composer::new();
        c.preedit(pre("か", None), AT());
        assert_eq!(
            end(&mut c),
            ImeOutcome::Ended {
                block: 7,
                replace: 4..4
            }
        );
        assert!(c.composition().is_none());
    }
}

#[test]
fn text_with_no_preedit_commits_over_the_selection_and_the_range_is_fixed_while_composing() {
    let mut c = Composer::new();
    // a dead key's accent, the emoji panel
    assert_eq!(
        c.commit("é", (3, 2..6)),
        ImeOutcome::Committed {
            block: 3,
            replace: 2..6,
            text: "é".into()
        }
    );
    // the selection reversed by the caller is put in order
    assert_eq!(
        c.commit("x", (3, 6..2)),
        ImeOutcome::Committed {
            block: 3,
            replace: 2..6,
            text: "x".into()
        }
    );
    // a composition keeps the range it began with, whatever `at` says later, and the block
    c.preedit(pre("a", None), (3, 2..6));
    c.preedit(pre("ab", None), (9, 0..0));
    let comp = c.composition().unwrap();
    assert_eq!((comp.block, comp.replace.clone()), (3, 2..6));
}

#[test]
fn nonsense_is_nothing_or_a_commit_and_never_a_panic() {
    let mut c = Composer::new();
    assert_eq!(c.commit("", AT()), ImeOutcome::Unused);
    assert_eq!(c.preedit(None, AT()), ImeOutcome::Unused);
    assert_eq!(c.disabled(), ImeOutcome::Unused);
    // an empty commit ends a composition with no text
    c.preedit(pre("a", None), AT());
    assert!(matches!(c.commit("", AT()), ImeOutcome::Ended { .. }));
    // huge ranges, control characters and a lone cursor are passed on
    c.preedit(
        pre("\u{0}\n", Some((9, 1))),
        (u64::MAX, usize::MAX - 1..usize::MAX),
    );
    assert!(c.composition().is_some());
    assert!(matches!(
        c.commit("\u{0}", (0, usize::MAX..0)),
        ImeOutcome::Committed { .. }
    ));
    // a struct made by hand with an impossible cursor
    let bad = Preedit {
        text: "ab".into(),
        cursor: Some((5, 1)),
    };
    assert_eq!(c.preedit(Some(bad), AT()), ImeOutcome::Composing);
}

#[cfg(feature = "host")]
mod events {
    use super::*;
    use crate::host::Event;

    #[test]
    fn host_events_route_to_the_same_answers_and_unfocused_ones_cancel() {
        let mut c = Composer::new();
        let p = pre("か", None);
        assert_eq!(c.route(true, &Event::ImeEnabled, AT()), ImeOutcome::Unused);
        assert_eq!(
            c.route(true, &Event::Preedit(p.clone()), AT()),
            ImeOutcome::Composing
        );
        assert_eq!(
            c.route(true, &Event::Text("家".into()), AT()),
            ImeOutcome::Committed {
                block: 7,
                replace: 4..4,
                text: "家".into()
            }
        );
        c.route(true, &Event::Preedit(p.clone()), AT());
        assert!(matches!(
            c.route(true, &Event::ImeDisabled, AT()),
            ImeOutcome::Ended { .. }
        ));
        // after the application cleared the focus: nothing starts, and an open composition goes
        assert_eq!(
            c.route(false, &Event::Preedit(p.clone()), AT()),
            ImeOutcome::Unused
        );
        assert_eq!(
            c.route(false, &Event::Text("x".into()), AT()),
            ImeOutcome::Unused
        );
        c.route(true, &Event::Preedit(p), AT());
        assert!(matches!(
            c.route(false, &Event::Focus(false), AT()),
            ImeOutcome::Ended { .. }
        ));
        assert!(c.composition().is_none());
        assert_eq!(c.route(true, &Event::Focus(true), AT()), ImeOutcome::Unused);
    }
}

#[test]
fn the_candidate_area_is_held_inside_the_visible_part_of_the_composer() {
    let view = Rect::new(10.0, 20.0, 300.0, 200.0);
    // inside: as it is
    let a = Rect::new(50.0, 60.0, 40.0, 18.0);
    assert_eq!(candidate_area(a, view), Some(a));
    // scrolled above and below: by the nearest visible edge, the same width
    let above = candidate_area(Rect::new(50.0, -400.0, 40.0, 18.0), view).unwrap();
    assert_eq!(
        (above.x, above.y, above.w, above.h),
        (50.0, 20.0, 40.0, 18.0)
    );
    let below = candidate_area(Rect::new(50.0, 900.0, 40.0, 18.0), view).unwrap();
    assert_eq!(below.bottom(), 220.0);
    // too far left and right
    assert_eq!(
        candidate_area(Rect::new(-90.0, 60.0, 40.0, 18.0), view)
            .unwrap()
            .x,
        10.0
    );
    assert_eq!(
        candidate_area(Rect::new(900.0, 60.0, 40.0, 18.0), view)
            .unwrap()
            .right(),
        310.0
    );
    // larger than the view: cut to it
    let big = candidate_area(Rect::new(0.0, 0.0, 999.0, 999.0), view).unwrap();
    assert_eq!(big, view);
    // nonsense
    let nan = f32::NAN;
    for bad in [
        Rect::new(nan, 0.0, 1.0, 1.0),
        Rect::new(0.0, f32::INFINITY, 1.0, 1.0),
        Rect::new(0.0, 0.0, -1.0, 1.0),
        Rect::new(0.0, 0.0, 1.0, nan),
    ] {
        assert_eq!(candidate_area(bad, view), None, "{bad:?}");
    }
    for bad in [
        Rect::new(0.0, 0.0, 0.0, 10.0),
        Rect::new(0.0, 0.0, 10.0, -1.0),
        Rect::new(nan, 0.0, 10.0, 10.0),
    ] {
        assert_eq!(candidate_area(a, bad), None, "{bad:?}");
    }
    // an area with no size is a point, and is kept
    assert!(candidate_area(Rect::new(50.0, 60.0, 0.0, 0.0), view).is_some());
}
