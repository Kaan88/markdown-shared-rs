//! Tests of a [`RichView`] in the window host: the events as the host routes them, the timer
//! the view asks for, and the redraw it names, all without a window and on a clock moved by
//! hand. Mounted as `host` so that CI's host-only job runs them.

use super::tests::{Para, at, t};
use super::*;
use crate::controls::field::Damage;
use crate::host::{Button, Event, KeyPress};
use crate::scroll::REPEAT_DELAY;

fn press(x: f32, y: f32) -> Event {
    Event::Press {
        x,
        y,
        button: Button::Left,
        clicks: 1,
    }
}

fn release(x: f32, y: f32) -> Event {
    Event::Release {
        x,
        y,
        button: Button::Left,
    }
}

fn key(name: KeyName, mods: Mods, repeat: bool) -> Event {
    Event::Key(KeyPress {
        name: Some(name),
        mods,
        text: None,
        repeat,
    })
}

fn ctrl() -> Mods {
    Mods {
        ctrl: true,
        ..Mods::default()
    }
}

/// A paragraph with a link, and a code block with a bar.
struct Row {
    text: Para,
    code: Para,
}

impl Row {
    fn new() -> Row {
        Row {
            text: Para::new("see the docs page now", None, 1.0),
            code: Para::new(
                "let a = a_line_that_is_longer_than_its_window(1, 2, 3);",
                None,
                1.0,
            ),
        }
    }
}

const WINDOW: Rect = Rect::new(0.0, 40.0, 120.0, 50.0);

fn pieces<'a>(row: &'a Row, spans: &'a [Span]) -> Vec<Piece<'a>> {
    vec![
        row.text.piece(1, 0.0, 0.0).links(spans),
        Piece::text(
            2,
            Rect::new(0.0, 0.0, 600.0, 50.0),
            &row.code.layout,
            &row.code.text,
        )
        .in_scroller(9),
        Piece::control(3, Rect::new(0.0, 100.0, 60.0, 24.0)),
    ]
}

#[test]
fn host_press_lost_focus_false_and_scale_cancel() {
    let row = Row::new();
    let spans = [Span::new(8..17, 5)];
    let pieces = pieces(&row, &spans);
    let scrollers = [Scroller::across(9, WINDOW, 600.0)];
    let flow = Flow::new(1.0, &pieces).scrollers(&scrollers);
    for lost in [
        Event::PressLost {
            button: Button::Left,
        },
        Event::Focus(false),
        Event::Scale(1.5),
    ] {
        let mut v = RichView::new();
        // A selection made before, then a drag held past the window's edge.
        let a = at(&row.text, (0.0, 0.0), 0);
        let b = at(&row.text, (0.0, 0.0), 4);
        v.route(&flow, Mods::default(), t(0), &press(a.0, a.1));
        v.route(
            &flow,
            Mods::default(),
            t(1),
            &Event::PointerMove { x: b.0, y: b.1 },
        );
        v.route(&flow, Mods::default(), t(2), &release(b.0, b.1));
        let selected = v.selection(&flow);
        assert!(selected.is_some());
        v.route(&flow, Mods::default(), t(10), &press(60.0, 50.0));
        let (out, _) = v.route(
            &flow,
            Mods::default(),
            t(11),
            &Event::PointerMove { x: 150.0, y: 50.0 },
        );
        assert!(out.redraw());
        assert!(v.deadline().is_some());
        let (out, changed) = v.route(&flow, Mods::default(), t(12), &lost);
        assert_eq!(out, Outcome::Unused, "{lost:?} stays the application's");
        assert!(changed || v.deadline().is_none());
        assert_eq!(v.deadline(), None, "{lost:?} stops the edge scroll");
        // The move that would have extended the drag, and the release, do nothing.
        let offset = v.offset(9);
        v.route(
            &flow,
            Mods::default(),
            t(13),
            &Event::PointerMove { x: 160.0, y: 50.0 },
        );
        assert_eq!(v.offset(9), offset);
        assert_eq!(v.tick(&flow, t(100)), Outcome::Unused);
        assert!(!matches!(
            v.route(&flow, Mods::default(), t(14), &release(160.0, 50.0))
                .0,
            Outcome::Activated(_)
        ));
    }
}

#[test]
fn press_lost_while_armed_on_a_link_drops_the_arm_and_keeps_the_selection() {
    let row = Row::new();
    let spans = [Span::new(8..17, 5)];
    let pieces = pieces(&row, &spans);
    let flow = Flow::new(1.0, &pieces);
    let mut v = RichView::new();
    let (x, y) = row.text.mid(10);
    v.route(&flow, Mods::default(), t(0), &press(x, y));
    let (out, _) = v.route(
        &flow,
        Mods::default(),
        t(1),
        &Event::PressLost {
            button: Button::Left,
        },
    );
    assert_eq!(out, Outcome::Unused);
    let (out, _) = v.route(&flow, Mods::default(), t(2), &release(x, y));
    assert!(!matches!(out, Outcome::Activated(_)));
}

#[test]
fn the_routed_events_do_what_the_direct_calls_do() {
    let row = Row::new();
    let spans = [Span::new(8..17, 5)];
    let pieces = pieces(&row, &spans);
    let flow = Flow::new(1.0, &pieces);
    let (mut routed, mut direct) = (RichView::new(), RichView::new());
    let (x, y) = row.text.mid(10);
    let (o1, changed) = routed.route(&flow, Mods::default(), t(0), &press(x, y));
    let o2 = direct.press(&flow, x, y, Mods::default(), 1, t(0));
    assert_eq!(o1, o2);
    assert!(changed);
    assert_eq!(routed, direct);
    let (o1, _) = routed.route(&flow, Mods::default(), t(1), &release(x, y));
    let o2 = direct.release(&flow, x, y);
    assert_eq!(o1, o2);
    assert_eq!(o1, Outcome::Activated(Target::Link { piece: 1, id: 5 }));
    // The pointer leaving clears the hover and is still the application's.
    routed.route(&flow, Mods::default(), t(2), &Event::PointerMove { x, y });
    assert!(routed.hovered().is_some());
    let (out, changed) = routed.route(&flow, Mods::default(), t(3), &Event::PointerLeave);
    assert_eq!(out, Outcome::Unused);
    assert!(changed);
    assert_eq!(routed.hovered(), None);
}

#[test]
fn wheel_other_buttons_and_text_are_the_applications() {
    let row = Row::new();
    let pieces = pieces(&row, &[]);
    let scrollers = [Scroller::across(9, WINDOW, 600.0)];
    let flow = Flow::new(1.0, &pieces).scrollers(&scrollers);
    let mut v = RichView::new();
    let before = v.clone();
    for event in [
        Event::Wheel {
            dx: 0.0,
            dy: -30.0,
            precise: false,
        },
        Event::Press {
            x: 10.0,
            y: 5.0,
            button: Button::Right,
            clicks: 1,
        },
        Event::Release {
            x: 10.0,
            y: 5.0,
            button: Button::Right,
        },
        Event::Text("x".to_string()),
        Event::Focus(true),
        Event::Modifiers(Mods::default()),
    ] {
        let (out, changed) = v.route(&flow, Mods::default(), t(0), &event);
        assert_eq!(out, Outcome::Unused, "{event:?}");
        assert!(!changed);
        assert_eq!(v, before);
    }
}

#[test]
fn keys_reach_the_view_and_a_held_enter_does_not_activate_twice() {
    let row = Row::new();
    let spans = [Span::new(8..17, 5)];
    let pieces = pieces(&row, &spans);
    let flow = Flow::new(1.0, &pieces);
    let mut v = RichView::new();
    let (x, y) = row.text.mid(1);
    let b = at(&row.text, (0.0, 0.0), 6);
    v.route(&flow, Mods::default(), t(0), &press(x, y));
    v.route(
        &flow,
        Mods::default(),
        t(1),
        &Event::PointerMove { x: b.0, y: b.1 },
    );
    v.route(&flow, Mods::default(), t(2), &release(b.0, b.1));
    let (out, _) = v.route(
        &flow,
        Mods::default(),
        t(3),
        &key(KeyName::Char('c'), ctrl(), false),
    );
    assert!(matches!(out, Outcome::Copy(ref s) if !s.is_empty()));
    // Enter on a focused link activates once; its auto-repeat is taken and does not.
    v.set_focused(Some(Target::Link { piece: 1, id: 5 }));
    let (out, _) = v.route(
        &flow,
        Mods::default(),
        t(4),
        &key(KeyName::Enter, Mods::default(), false),
    );
    assert_eq!(out, Outcome::Activated(Target::Link { piece: 1, id: 5 }));
    let (out, _) = v.route(
        &flow,
        Mods::default(),
        t(5),
        &key(KeyName::Enter, Mods::default(), true),
    );
    assert_eq!(out, Outcome::Taken);
    // With nothing focused a held Enter is the application's.
    v.set_focused(None);
    let (out, _) = v.route(
        &flow,
        Mods::default(),
        t(6),
        &key(KeyName::Enter, Mods::default(), true),
    );
    assert_eq!(out, Outcome::Unused);
    // A key with no name is not the view's.
    let nameless = Event::Key(KeyPress {
        name: None,
        mods: Mods::default(),
        text: Some("é".to_string()),
        repeat: false,
    });
    assert_eq!(
        v.route(&flow, Mods::default(), t(7), &nameless).0,
        Outcome::Unused
    );
}

#[test]
fn the_timer_is_set_from_the_deadline_and_cancelled_once() {
    let row = Row::new();
    let pieces = pieces(&row, &[]);
    let scrollers = [Scroller::across(9, WINDOW, 600.0)];
    let flow = Flow::new(1.0, &pieces).scrollers(&scrollers);
    let mut v = RichView::new();
    // A view that has set nothing has nothing to cancel.
    assert_eq!(v.timer_plan(), Timer::Keep);
    assert!(!v.answers(RICH_TIMER));
    // A drag past the edge: the timer is set for the deadline, and the view answers to it.
    v.route(&flow, Mods::default(), t(0), &press(60.0, 50.0));
    v.route(
        &flow,
        Mods::default(),
        t(1),
        &Event::PointerMove { x: 140.0, y: 50.0 },
    );
    let due = v.deadline().expect("a deadline");
    assert_eq!(v.timer_plan(), Timer::Set(due));
    assert!(v.answers(RICH_TIMER));
    assert!(!v.answers("someone.else"));
    // The release ends it: the timer is cancelled, once.
    v.route(&flow, Mods::default(), t(2), &release(140.0, 50.0));
    assert_eq!(v.timer_plan(), Timer::Cancel);
    assert_eq!(v.timer_plan(), Timer::Keep);
    assert!(!v.answers(RICH_TIMER));
    // A held bar's track repeat is a deadline too.
    let (track, _) = scrollers[0].bars(0.0).1.expect("a bar");
    v.route(
        &flow,
        Mods::default(),
        t(10),
        &press(track.right() - 3.0, track.y + 6.0),
    );
    assert_eq!(v.timer_plan(), Timer::Set(t(10) + REPEAT_DELAY));
}

#[test]
fn the_on_timer_of_a_view_that_did_not_arm_answers_unused() {
    // One view per row, all with the default name: only the one that set the timer answers.
    let row = Row::new();
    let pieces = pieces(&row, &[]);
    let scrollers = [Scroller::across(9, WINDOW, 600.0)];
    let flow = Flow::new(1.0, &pieces).scrollers(&scrollers);
    let (mut armed, mut idle) = (RichView::new(), RichView::new());
    armed.route(&flow, Mods::default(), t(0), &press(60.0, 50.0));
    armed.route(
        &flow,
        Mods::default(),
        t(1),
        &Event::PointerMove { x: 140.0, y: 50.0 },
    );
    assert!(matches!(armed.timer_plan(), Timer::Set(_)));
    assert_eq!(idle.timer_plan(), Timer::Keep);
    assert!(armed.answers(RICH_TIMER));
    assert!(!idle.answers(RICH_TIMER));
    // Its own name, set by the caller, is a different timer.
    let named = RichView::new().timer_name("transcript.row.7");
    assert!(!named.answers(RICH_TIMER));
    assert_eq!(named.timer(), "transcript.row.7");
    // The idle view neither changed nor armed anything by being asked.
    assert_eq!(idle, RichView::new());
}

#[test]
fn the_redraw_names_the_rows_pieces_and_scrollers_and_a_row_with_none_the_window() {
    let row = Row::new();
    let pieces = pieces(&row, &[]);
    let scrollers = [Scroller::across(9, WINDOW, 600.0)];
    let flow = Flow::new(1.0, &pieces).scrollers(&scrollers);
    let v = RichView::new();
    let Damage::Rects([Some(r), None, None]) = v.damage(&flow) else {
        panic!("one rectangle");
    };
    // Every top-level piece and the window of the scroller are inside it, and a ring's reach.
    for inside in [pieces[0].rect, pieces[2].rect, WINDOW] {
        assert!(r.x <= inside.x && r.y <= inside.y);
        assert!(r.right() >= inside.right() && r.bottom() >= inside.bottom());
    }
    assert!(r.x <= -3.0 && r.y <= -3.0);
    // The scrolled piece's own rectangle (content coordinates, 600 wide) is not in it.
    assert!(r.right() < 300.0);
    assert_eq!(v.damage(&Flow::new(1.0, &[])), Damage::All);
    let nan = [Piece::control(1, Rect::new(f32::NAN, 0.0, 5.0, 5.0))];
    assert_eq!(v.damage(&Flow::new(1.0, &nan)), Damage::All);
}

#[test]
fn an_event_that_changes_nothing_asks_for_no_redraw() {
    let row = Row::new();
    let pieces = pieces(&row, &[]);
    let flow = Flow::new(1.0, &pieces);
    let mut v = RichView::new();
    let (_, changed) = v.route(
        &flow,
        Mods::default(),
        t(0),
        &Event::PointerMove { x: 500.0, y: 500.0 },
    );
    assert!(!changed);
    // The same move over text changes nothing either (no link there, no drag).
    let (x, y) = row.text.mid(1);
    let (_, changed) = v.route(&flow, Mods::default(), t(1), &Event::PointerMove { x, y });
    assert!(!changed);
    // A press does.
    let (_, changed) = v.route(&flow, Mods::default(), t(2), &press(x, y));
    assert!(changed);
}
