//! The popover's routing of host events, without a window: `route` is `on_event` less the
//! [`Cx`](crate::host::Cx).

use super::*;
use crate::gfx::Rect;
use crate::host::child_window::Id;
use crate::host::{Button, Event, KeyPress};
use crate::keys::{KeyName, Mods};

const OUTSIDE: (f32, f32) = (700.0, 500.0);
const INSIDE: (f32, f32) = (150.0, 200.0);

fn popover() -> Popover {
    let mut p = Popover::new(Flyout::new(
        Rect::new(100.0, 100.0, 80.0, 30.0),
        (200.0, 100.0),
    ));
    p.flyout_mut().place_in(Rect::new(0.0, 0.0, 800.0, 600.0));
    p
}

fn press(at: (f32, f32)) -> Event {
    Event::Press {
        x: at.0,
        y: at.1,
        button: Button::Left,
        clicks: 1,
    }
}

fn release(at: (f32, f32)) -> Event {
    Event::Release {
        x: at.0,
        y: at.1,
        button: Button::Left,
    }
}

fn key(name: KeyName, repeat: bool) -> Event {
    Event::Key(KeyPress {
        name: Some(name),
        mods: Mods::default(),
        text: None,
        repeat,
    })
}

fn closed(why: Dismiss) -> Outcome {
    Outcome::Closed {
        why,
        pass_on: false,
    }
}

#[test]
fn host_focus_false_is_focus_lost_even_with_something_inside_open() {
    let mut p = popover();
    assert_eq!(
        p.route(&Event::Focus(false), true),
        closed(Dismiss::FocusLost)
    );
    let mut p = popover();
    assert_eq!(p.route(&Event::Focus(true), false), Outcome::Unused);
    assert!(p.is_open());
}

#[test]
fn host_child_focus_some_closes_and_none_is_unused() {
    let mut p = popover();
    assert_eq!(p.route(&Event::ChildFocus(None), false), Outcome::Unused);
    assert!(p.is_open());
    assert_eq!(
        p.route(&Event::ChildFocus(Some(Id(3))), false),
        closed(Dismiss::ChildFocus)
    );
}

#[test]
fn host_press_lost_drops_the_latch_and_is_unused() {
    let mut p = popover();
    assert!(matches!(
        p.route(&press(OUTSIDE), false),
        Outcome::Closed { .. }
    ));
    let lost = Event::PressLost {
        button: Button::Left,
    };
    assert_eq!(p.route(&lost, false), Outcome::Unused);
    assert_eq!(p.route(&release(OUTSIDE), false), Outcome::Unused);
}

#[test]
fn host_a_press_while_something_inside_is_open_is_unused() {
    let mut p = popover();
    assert_eq!(p.route(&press(OUTSIDE), true), Outcome::Unused);
    assert!(p.is_open(), "the press belongs to what is open inside");
    assert_eq!(p.route(&press(INSIDE), false), Outcome::Inside);
}

#[test]
fn host_a_release_after_a_consumed_press_is_swallowed_even_with_inner_open() {
    let mut p = popover();
    assert!(matches!(
        p.route(&press(OUTSIDE), false),
        Outcome::Closed { .. }
    ));
    assert_eq!(p.route(&release(OUTSIDE), true), Outcome::Swallowed);
    assert_eq!(p.route(&release(OUTSIDE), false), Outcome::Unused);
}

#[test]
fn host_a_key_escape_closes_and_the_first_escape_with_an_inner_list_does_not() {
    let mut p = popover();
    assert_eq!(p.route(&key(KeyName::Escape, false), true), Outcome::Unused);
    assert!(p.is_open());
    assert_eq!(
        p.route(&key(KeyName::Escape, false), false),
        closed(Dismiss::Escape)
    );
    assert_eq!(
        p.route(&key(KeyName::Escape, true), false),
        Outcome::Swallowed
    );
}

#[test]
fn host_other_events_and_keys_without_a_name_are_unused() {
    let mut p = popover();
    let nameless = Event::Key(KeyPress {
        name: None,
        mods: Mods::default(),
        text: None,
        repeat: false,
    });
    for e in [
        nameless,
        Event::PointerMove { x: 1.0, y: 1.0 },
        Event::PointerLeave,
        Event::Wheel {
            dx: 0.0,
            dy: 1.0,
            precise: false,
        },
        Event::Text("a".into()),
        key(KeyName::Tab, false),
        Event::MenuKey {
            mods: Mods::default(),
            repeat: false,
        },
    ] {
        assert_eq!(p.route(&e, false), Outcome::Unused, "{e:?}");
    }
    assert!(p.is_open());
}

#[test]
fn review_minor_a_different_press_keeps_the_dismissal_release() {
    let mut p = popover();
    p.route(&press(OUTSIDE), false);
    let right = Event::Release {
        x: OUTSIDE.0,
        y: OUTSIDE.1,
        button: Button::Right,
    };
    assert_eq!(p.route(&right, false), Outcome::Unused);
    assert_eq!(p.route(&release(OUTSIDE), false), Outcome::Swallowed);
    let mut p = popover();
    p.route(&press(OUTSIDE), false);
    p.route(
        &Event::Press {
            x: OUTSIDE.0,
            y: OUTSIDE.1,
            button: Button::Right,
            clicks: 1,
        },
        false,
    );
    assert_eq!(p.route(&release(OUTSIDE), false), Outcome::Swallowed);
    let mut p = popover();
    p.route(&press(OUTSIDE), false);
    p.route(&press(OUTSIDE), false);
    assert_eq!(p.route(&release(OUTSIDE), false), Outcome::Unused);
}

#[test]
fn review_minor_press_lost_only_cancels_the_matching_button() {
    let mut p = popover();
    p.route(&press(OUTSIDE), false);
    assert_eq!(
        p.route(
            &Event::PressLost {
                button: Button::Right
            },
            false
        ),
        Outcome::Unused
    );
    assert_eq!(p.route(&release(OUTSIDE), false), Outcome::Swallowed);
    let mut p = popover();
    p.route(&press(OUTSIDE), false);
    p.route(
        &Event::PressLost {
            button: Button::Left,
        },
        false,
    );
    assert_eq!(p.route(&release(OUTSIDE), false), Outcome::Unused);
    let mut p = popover();
    p.press(OUTSIDE.0, OUTSIDE.1);
    p.route(
        &Event::PressLost {
            button: Button::Right,
        },
        false,
    );
    assert_eq!(p.release(), Outcome::Unused);
}

#[test]
fn host_a_scale_change_keeps_the_latched_release() {
    // `on_event` handles `PressLost` and `Focus(false)`, not `Scale`: the release the dismiss
    // press latched is still swallowed after it, unless the application lets go by hand.
    let mut p = popover();
    assert!(matches!(
        p.route(&press(OUTSIDE), false),
        Outcome::Closed { .. }
    ));
    assert_eq!(p.route(&Event::Scale(1.5), false), Outcome::Unused);
    assert_eq!(p.route(&release(OUTSIDE), false), Outcome::Swallowed);
}
