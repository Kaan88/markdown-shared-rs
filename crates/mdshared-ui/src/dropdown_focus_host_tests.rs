use super::*;
use crate::anim::{Clock, ManualClock};
use crate::dropdown::focus::tests::*;
use crate::gfx::{Gfx, Painter};
use crate::host::{Button, KeyPress};
use crate::textfield::{Preedit, TextField};
use mdshared_text::Bitmap;
use std::time::Instant;

fn key(name: KeyName, mods: Mods, repeat: bool) -> Event {
    Event::Key(KeyPress {
        name: Some(name),
        mods,
        text: None,
        repeat,
    })
}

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

fn place(d: &mut Dropdown<char>) {
    let mut bitmap = Bitmap::new(500, 400);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bitmap, &mut gfx, 1.0);
    if let Some(menu) = d.menu_mut() {
        menu.place_in(&mut p, Rect::new(0.0, 0.0, 500.0, 400.0));
    }
}

fn scoped_dropdown() -> (Dropdown<char>, Focus<&'static str>) {
    let mut d = choices();
    d.open_menu(FIELD).unwrap();
    place(&mut d);
    let mut focus = dialog_focus();
    list_scope(&mut focus);
    (d, focus)
}

#[test]
fn held_escape_is_consumed_after_returning_to_the_button_and_fresh_escape_is_unused() {
    let (mut d, mut focus) = scoped_dropdown();
    let mut send = |focus: &mut Focus<&str>, repeat| {
        d.route_with_focus(
            FIELD,
            focus,
            BUTTON,
            Some(LIST),
            &key(KeyName::Escape, Mods::default(), repeat),
        )
    };
    assert_eq!(send(&mut focus, false), (InputOutcome::Redraw, false));
    assert_eq!(focus.scope(), Some(DIALOG));
    assert!(focus.ring_visible(BUTTON));
    assert_eq!(send(&mut focus, true), (InputOutcome::Taken, false));
    assert_eq!(send(&mut focus, false), (InputOutcome::Unused, false));
    assert_eq!(send(&mut focus, true), (InputOutcome::Unused, false));
    assert!(!d.is_open());
    assert_eq!(d.selected(), Some(1));
}

#[test]
fn held_tab_in_either_direction_moves_focus_once_even_after_the_button_loses_focus() {
    for (mods, target) in [(Mods::default(), AFTER), (shift(), BEFORE)] {
        let (mut d, mut focus) = scoped_dropdown();
        let mut send = |focus: &mut Focus<&str>, mods, repeat| {
            d.route_with_focus(
                FIELD,
                focus,
                BUTTON,
                Some(LIST),
                &key(KeyName::Tab, mods, repeat),
            )
        };
        assert_eq!(send(&mut focus, mods, true), (InputOutcome::Taken, false));
        assert!(focus.is_focused(ROW));
        assert_eq!(send(&mut focus, mods, false), (InputOutcome::Redraw, false));
        assert!(focus.ring_visible(target));
        assert_eq!(
            send(&mut focus, Mods::default(), true),
            (InputOutcome::Taken, false)
        );
        assert!(focus.ring_visible(target));
        assert_eq!(send(&mut focus, mods, false), (InputOutcome::Unused, false));
        assert_eq!(send(&mut focus, mods, true), (InputOutcome::Unused, false));
        assert_eq!(focus.scope(), Some(DIALOG));
    }
}

#[test]
fn returning_to_the_button_after_typing_elsewhere_does_not_swallow_the_new_tabs_repeats() {
    let (mut d, mut focus) = scoped_dropdown();
    let plain = Mods::default();
    assert_eq!(
        d.route_with_focus(
            FIELD,
            &mut focus,
            BUTTON,
            Some(LIST),
            &key(KeyName::Tab, plain, false)
        ),
        (InputOutcome::Redraw, false)
    );
    assert!(focus.is_focused(AFTER));
    let mut following_field = TextField::new();
    // The field after the dropdown handles this key without offering it to the dropdown.
    assert_eq!(
        following_field.handle_key(&KeyName::Char('x'), plain, Some("x"), false),
        Some(true)
    );
    assert_eq!(following_field.text(), "x");
    assert!(focus.tab(true));
    assert!(focus.is_focused(BUTTON));

    // The fresh Shift+Tab was handled by the form while the other field had focus.
    let repeat = key(KeyName::Tab, shift(), true);
    assert_eq!(
        d.route_with_focus(FIELD, &mut focus, BUTTON, None, &repeat),
        (InputOutcome::Unused, false)
    );
    assert!(focus.tab(true));
    assert!(focus.ring_visible(BEFORE));
}

#[test]
fn observing_a_new_key_elsewhere_expires_the_dismissal_repeat_before_focus_moves_again() {
    let (mut d, mut focus) = scoped_dropdown();
    let plain = Mods::default();
    let tab = key(KeyName::Tab, plain, false);
    let repeat = key(KeyName::Tab, plain, true);
    assert_eq!(
        d.route_with_focus(FIELD, &mut focus, BUTTON, Some(LIST), &tab),
        (InputOutcome::Redraw, false)
    );
    assert!(focus.ring_visible(AFTER));

    d.observe_key_event(&key(KeyName::Char('x'), plain, true));
    assert_eq!(
        d.route_with_focus(FIELD, &mut focus, BUTTON, None, &repeat),
        (InputOutcome::Taken, false)
    );
    d.observe_key_event(&key(KeyName::Char('x'), plain, false));
    assert_eq!(
        d.route_with_focus(FIELD, &mut focus, BUTTON, None, &repeat),
        (InputOutcome::Unused, false)
    );
    assert!(focus.ring_visible(AFTER));
}

#[test]
fn returning_focus_to_the_button_expires_a_held_escape_after_focus_left() {
    let (mut d, mut focus) = scoped_dropdown();
    let plain = Mods::default();
    let escape = key(KeyName::Escape, plain, false);
    let repeat = key(KeyName::Escape, plain, true);
    assert_eq!(
        d.route_with_focus(FIELD, &mut focus, BUTTON, Some(LIST), &escape),
        (InputOutcome::Redraw, false)
    );
    assert!(focus.is_focused(BUTTON));
    assert_eq!(
        d.route_with_focus(FIELD, &mut focus, BUTTON, None, &repeat),
        (InputOutcome::Taken, false)
    );

    assert!(focus.focus(AFTER));
    assert!(focus.focus(BUTTON));
    assert_eq!(
        d.route_with_focus(FIELD, &mut focus, BUTTON, None, &repeat),
        (InputOutcome::Unused, false)
    );
}

#[test]
fn a_list_stays_open_when_its_scope_is_covered() {
    for event in [
        key(KeyName::Tab, Mods::default(), false),
        key(KeyName::Enter, Mods::default(), false),
        press(480.0, 360.0),
        Event::Focus(false),
    ] {
        let (mut d, mut focus) = scoped_dropdown();
        focus.push_scope("nested");
        assert_eq!(
            d.route_with_focus(FIELD, &mut focus, BUTTON, Some(LIST), &event),
            (InputOutcome::Unused, false)
        );
        assert!(d.is_open());
        assert_eq!(focus.scope(), Some("nested"));
        assert!(focus.pop_scope());

        assert_eq!(
            d.route_with_focus(
                FIELD,
                &mut focus,
                BUTTON,
                Some(LIST),
                &key(KeyName::Escape, Mods::default(), false)
            ),
            (InputOutcome::Redraw, false)
        );
        assert!(!d.is_open());
        assert_eq!(focus.scope(), Some(DIALOG));
        assert!(focus.is_focused(BUTTON));
        assert!(focus.tab(false));
        assert!(focus.is_focused(AFTER));
    }
}

#[test]
fn a_list_closes_without_popping_a_scope_returning_to_another_button() {
    let (mut d, mut focus) = scoped_dropdown();
    let plain = Mods::default();
    assert_eq!(
        d.route_with_focus(
            FIELD,
            &mut focus,
            BEFORE,
            Some(LIST),
            &key(KeyName::Tab, plain, false)
        ),
        (InputOutcome::Redraw, false)
    );
    assert!(!d.is_open());
    assert_eq!(d.selected(), Some(1));
    assert_eq!(focus.scope(), Some(LIST));
    assert!(focus.is_focused(ROW));
    assert_eq!(
        d.route_with_focus(
            FIELD,
            &mut focus,
            BEFORE,
            Some(LIST),
            &key(KeyName::Tab, plain, true)
        ),
        (InputOutcome::Taken, false)
    );
}

#[test]
fn a_list_closes_without_popping_a_scope_that_does_not_return() {
    let mut d = choices();
    d.open_menu(FIELD).unwrap();
    let mut focus = dialog_focus();
    focus.push_scope(LIST);
    assert_eq!(
        d.route_with_focus(
            FIELD,
            &mut focus,
            BUTTON,
            Some(LIST),
            &key(KeyName::Tab, Mods::default(), false)
        ),
        (InputOutcome::Redraw, false)
    );
    assert!(!d.is_open());
    assert_eq!(d.selected(), Some(1));
    assert_eq!(focus.scope(), Some(LIST));
    assert!(focus.is_focused(BUTTON));
}

#[test]
fn pointer_motion_before_the_list_scope_is_pushed_leaves_the_list_open() {
    let mut d = choices();
    d.open_menu(FIELD).unwrap();
    place(&mut d);
    d.pointer(480.0, 360.0);
    let mut focus = dialog_focus();
    let motion = Event::PointerMove { x: 480.0, y: 360.0 };
    assert_eq!(
        d.route_with_focus(FIELD, &mut focus, BUTTON, Some(LIST), &motion),
        (InputOutcome::Unused, false)
    );
    assert!(d.is_open());
    list_scope(&mut focus);
    assert_eq!(
        d.route_with_focus(
            FIELD,
            &mut focus,
            BUTTON,
            Some(LIST),
            &key(KeyName::Escape, Mods::default(), false),
        ),
        (InputOutcome::Redraw, false)
    );
    assert!(!d.is_open());
    assert_eq!(focus.scope(), Some(DIALOG));
}

#[test]
fn motion_outside_and_focus_or_press_loss_pass_through_when_an_invalid_scope_closes_the_list() {
    assert_invalid_close_passes_through([
        Event::PointerMove { x: 480.0, y: 360.0 },
        Event::Focus(true),
        Event::Focus(false),
        Event::PressLost {
            button: Button::Left,
        },
        Event::PressLost {
            button: Button::Right,
        },
    ]);
}

#[test]
fn window_events_pass_through_when_an_invalid_scope_closes_the_list() {
    assert_invalid_close_passes_through([
        Event::CloseRequested,
        Event::Wake(ManualClock::new().now()),
        Event::Resize { w: 620.0, h: 460.0 },
        Event::PointerLeave,
    ]);
}

#[test]
fn a_non_left_release_passes_through_when_an_invalid_scope_closes_the_list() {
    assert_invalid_close_passes_through([Event::Release {
        x: FIELD.cx(),
        y: FIELD.cy(),
        button: Button::Right,
    }]);
}

fn assert_invalid_close_passes_through(events: impl IntoIterator<Item = Event>) {
    for event in events {
        let (mut d, mut focus) = scoped_dropdown();
        d.pointer(480.0, 360.0);
        assert_eq!(
            d.route_with_focus(FIELD, &mut focus, BEFORE, Some(LIST), &event),
            (InputOutcome::Unused, true),
            "{event:?}"
        );
        assert!(!d.is_open());
        assert_eq!(d.selected(), Some(1));
        assert_eq!(focus.scope(), Some(LIST));
        assert!(focus.is_focused(ROW));
        assert!(!d.has_pending_dismissal());
    }
}

#[test]
fn presses_of_every_button_are_taken_when_an_invalid_scope_closes_the_list() {
    for button in [
        Button::Left,
        Button::Right,
        Button::Middle,
        Button::Back,
        Button::Forward,
    ] {
        let (mut d, mut focus) = scoped_dropdown();
        let event = Event::Press {
            x: FIELD.cx(),
            y: FIELD.cy(),
            button,
            clicks: 1,
        };
        assert_eq!(
            d.route_with_focus(FIELD, &mut focus, BEFORE, Some(LIST), &event),
            (InputOutcome::Redraw, false),
            "{button:?}"
        );
        assert!(!d.is_open());
        assert_eq!(d.selected(), Some(1));
        assert_eq!(focus.scope(), Some(LIST));
        assert!(focus.is_focused(ROW));
    }
}

#[test]
fn the_wheel_is_taken_when_an_invalid_scope_closes_the_list() {
    let (mut d, mut focus) = scoped_dropdown();
    let event = Event::Wheel {
        dx: 0.0,
        dy: -4.0,
        precise: true,
    };
    assert_eq!(
        d.route_with_focus(FIELD, &mut focus, BEFORE, Some(LIST), &event),
        (InputOutcome::Redraw, false)
    );
    assert!(!d.is_open());
    assert_eq!(d.selected(), Some(1));
    assert!(!d.has_pending_dismissal());
    assert!(focus.is_focused(ROW));
}

#[test]
fn pointer_motion_uses_the_open_lists_hit_and_hover_change_when_an_invalid_scope_closes_it() {
    let (d, _) = scoped_dropdown();
    let row = d.menu().unwrap().row_rect(1);
    for (x, y) in [(row.cx(), row.cy()), (480.0, 360.0)] {
        let (mut healthy, _) = scoped_dropdown();
        let (mut d, mut focus) = scoped_dropdown();
        let event = Event::PointerMove { x, y };
        assert!(
            healthy
                .route(FIELD, true, std::time::Instant::now(), &event)
                .0
                .taken()
        );
        assert_eq!(
            d.route_with_focus(FIELD, &mut focus, BEFORE, Some(LIST), &event),
            (InputOutcome::Redraw, false)
        );
        assert!(!d.is_open());
        assert!(focus.is_focused(ROW));
    }
}

#[test]
fn keys_and_presses_are_taken_when_an_invalid_scope_closes_the_list() {
    let (d, _) = scoped_dropdown();
    let row = d.menu().unwrap().row_rect(2);
    let plain = Mods::default();
    for event in [
        key(KeyName::Enter, plain, false),
        key(KeyName::Escape, plain, false),
        Event::Key(KeyPress {
            name: None,
            mods: plain,
            text: Some("é".into()),
            repeat: false,
        }),
        press(row.cx(), row.cy()),
        release(row.cx(), row.cy()),
        key(KeyName::Enter, plain, true),
        Event::MenuKey {
            mods: plain,
            repeat: false,
        },
        Event::Text("text".into()),
        Event::Preedit(Preedit::new("é".into(), Some((0, 2)))),
    ] {
        let (mut d, mut focus) = scoped_dropdown();
        assert_eq!(
            d.route_with_focus(FIELD, &mut focus, BEFORE, Some(LIST), &event),
            (InputOutcome::Redraw, false),
            "{event:?}"
        );
        assert!(!d.is_open());
        assert_eq!(d.selected(), Some(1));
        assert_eq!(focus.scope(), Some(LIST));
        assert!(focus.is_focused(ROW));
        assert_eq!(
            d.has_pending_dismissal(),
            matches!(event, Event::Key(_) | Event::MenuKey { .. }),
            "{event:?}"
        );
    }
}

#[test]
fn held_menu_key_is_taken_after_invalid_scope_closure_until_a_fresh_key() {
    assert_invalid_close_takes_key_repeats(|repeat| Event::MenuKey {
        mods: Mods::default(),
        repeat,
    });
}

#[test]
fn held_keys_without_a_name_are_taken_after_invalid_scope_closure_until_a_fresh_key() {
    for text in [Some("é"), None] {
        assert_invalid_close_takes_key_repeats(|repeat| {
            Event::Key(KeyPress {
                name: None,
                mods: Mods::default(),
                text: text.map(str::to_owned),
                repeat,
            })
        });
    }
}

fn assert_invalid_close_takes_key_repeats(key_event: impl Fn(bool) -> Event) {
    let (mut d, mut focus) = scoped_dropdown();
    let mut send = |event| d.route_with_focus(FIELD, &mut focus, BEFORE, Some(LIST), &event);
    assert_eq!(send(key_event(false)), (InputOutcome::Redraw, false));
    assert_eq!(send(key_event(true)), (InputOutcome::Taken, false));
    assert_eq!(send(key_event(false)), (InputOutcome::Unused, false));
    assert_eq!(send(key_event(true)), (InputOutcome::Unused, false));
    assert!(!d.is_open());
    assert!(!d.has_pending_dismissal());
    assert_eq!(d.selected(), Some(1));
    assert!(focus.is_focused(ROW));
}

#[test]
fn held_escape_after_invalid_scope_closure_is_taken_until_focus_returns_to_the_button() {
    let (mut d, mut focus) = scoped_dropdown();
    let plain = Mods::default();
    let mut send = |focus: &mut Focus<&str>, event| {
        d.route_with_focus(FIELD, focus, BUTTON, Some(LIST), &event)
    };
    assert_eq!(
        send(&mut focus, key(KeyName::Down, plain, false)),
        (InputOutcome::Redraw, false)
    );
    assert!(focus.pop_scope());
    assert!(focus.focus(AFTER));

    assert_eq!(
        send(&mut focus, key(KeyName::Escape, plain, false)),
        (InputOutcome::Redraw, false)
    );
    assert!(focus.is_focused(AFTER));
    assert_eq!(
        send(&mut focus, key(KeyName::Escape, plain, true)),
        (InputOutcome::Taken, false)
    );
    assert!(focus.focus(BUTTON));
    assert_eq!(
        send(&mut focus, key(KeyName::Escape, plain, true)),
        (InputOutcome::Unused, false)
    );
    assert!(!d.is_open());
    assert!(!d.has_pending_dismissal());
    assert_eq!(d.selected(), Some(1));
    assert_eq!(focus.scope(), Some(DIALOG));
}

#[test]
fn a_list_closes_when_its_previously_seen_scope_disappears() {
    let (mut d, mut focus) = scoped_dropdown();
    d.pointer(480.0, 360.0);
    let motion = Event::PointerMove { x: 480.0, y: 360.0 };
    assert_eq!(
        d.route_with_focus(FIELD, &mut focus, BUTTON, Some(LIST), &motion),
        (InputOutcome::Unused, false)
    );
    assert!(focus.pop_scope());
    assert_eq!(
        d.route_with_focus(FIELD, &mut focus, BUTTON, Some(LIST), &motion),
        (InputOutcome::Unused, true)
    );
    assert!(!d.is_open());
    assert_eq!(focus.scope(), Some(DIALOG));
    assert!(focus.is_focused(BUTTON));
    d.open_menu(FIELD).unwrap();
    place(&mut d);
    d.pointer(480.0, 360.0);
    assert_eq!(
        d.route_with_focus(FIELD, &mut focus, BUTTON, Some(LIST), &motion),
        (InputOutcome::Unused, false)
    );
    assert!(d.is_open());
}

#[test]
fn a_covered_list_still_cancels_its_held_row_on_window_or_capture_loss() {
    for event in [
        Event::Focus(false),
        Event::PressLost {
            button: Button::Left,
        },
    ] {
        let (mut d, mut focus) = scoped_dropdown();
        let row = d.menu().unwrap().row_rect(2);
        let press = press(row.cx(), row.cy());
        assert_eq!(
            d.route_with_focus(FIELD, &mut focus, BUTTON, Some(LIST), &press),
            (InputOutcome::Redraw, false)
        );
        focus.push_scope("nested");
        assert_eq!(
            d.route_with_focus(FIELD, &mut focus, BUTTON, Some(LIST), &event),
            (InputOutcome::Unused, true)
        );
        assert!(d.is_open());
        assert!(focus.pop_scope());
        let release = release(row.cx(), row.cy());
        assert_eq!(
            d.route_with_focus(FIELD, &mut focus, BUTTON, Some(LIST), &release),
            (InputOutcome::Taken, false)
        );
        assert_eq!(d.selected(), Some(1));
        assert_eq!(focus.scope(), Some(LIST));
    }
}

#[test]
fn dismissing_while_a_row_is_held_drops_the_press_before_its_release() {
    let (mut d, mut focus) = scoped_dropdown();
    let row = d.menu().unwrap().row_rect(2);
    let mut send = |event| d.route_with_focus(FIELD, &mut focus, BUTTON, Some(LIST), &event);
    assert_eq!(
        send(press(row.cx(), row.cy())),
        (InputOutcome::Redraw, false)
    );
    assert_eq!(
        send(key(KeyName::Tab, Mods::default(), false)),
        (InputOutcome::Redraw, false)
    );
    assert_eq!(
        send(release(row.cx(), row.cy())),
        (InputOutcome::Unused, false)
    );
    assert!(focus.ring_visible(AFTER));
    assert_eq!(d.selected(), Some(1));
}

#[test]
fn focus_loss_clears_repeats_and_unwinds_the_list_while_capture_loss_only_drops_the_press() {
    let (mut d, mut focus) = scoped_dropdown();
    let row = d.menu().unwrap().row_rect(2);
    let lost_press = Event::PressLost {
        button: Button::Left,
    };
    for (event, expected) in [
        (press(row.cx(), row.cy()), (InputOutcome::Redraw, false)),
        (lost_press.clone(), (InputOutcome::Unused, true)),
        (release(row.cx(), row.cy()), (InputOutcome::Taken, false)),
    ] {
        assert_eq!(
            d.route_with_focus(FIELD, &mut focus, BUTTON, Some(LIST), &event),
            expected
        );
        assert_eq!(focus.scope(), Some(LIST));
        assert!(d.is_open());
        assert_eq!(d.selected(), Some(1));
    }
    assert_eq!(
        d.route_with_focus(FIELD, &mut focus, BUTTON, Some(LIST), &Event::Focus(false)),
        (InputOutcome::Unused, true)
    );
    assert_eq!(focus.scope(), Some(DIALOG));
    assert_eq!(focus.focused(), Some(BUTTON));
    assert!(!d.is_open());

    d.open_menu(FIELD).unwrap();
    let mut send = |event| d.route_with_focus(FIELD, &mut focus, BUTTON, None, &event);
    let repeat = key(KeyName::Escape, Mods::default(), true);
    assert_eq!(
        send(key(KeyName::Escape, Mods::default(), false)),
        (InputOutcome::Redraw, false)
    );
    assert_eq!(send(lost_press), (InputOutcome::Unused, false));
    assert_eq!(send(repeat.clone()), (InputOutcome::Taken, false));
    assert_eq!(send(Event::Focus(false)), (InputOutcome::Unused, false));
    assert_eq!(send(repeat), (InputOutcome::Unused, false));
}

#[test]
fn a_fresh_key_without_a_name_or_a_fresh_menu_key_also_releases_dismissal_repeats() {
    let plain = Mods::default();
    for fresh in [
        Event::Key(KeyPress {
            name: None,
            mods: plain,
            text: None,
            repeat: false,
        }),
        Event::MenuKey {
            mods: plain,
            repeat: false,
        },
    ] {
        let (mut d, mut focus) = scoped_dropdown();
        let mut send = |event| d.route_with_focus(FIELD, &mut focus, BUTTON, Some(LIST), &event);
        assert_eq!(
            send(key(KeyName::Tab, plain, false)),
            (InputOutcome::Redraw, false)
        );
        assert_eq!(send(fresh), (InputOutcome::Unused, false));
        assert_eq!(
            send(key(KeyName::Tab, plain, true)),
            (InputOutcome::Unused, false)
        );
        assert!(focus.ring_visible(AFTER));
    }
}

#[test]
fn the_resized_list_takes_ime_events_and_a_pointer_choice_restores_its_button() {
    let (mut d, mut focus) = scoped_dropdown();
    d.menu_mut().unwrap().highlight(2);
    let old = d.menu().unwrap().rect();
    let new = Rect::new(260.0, 120.0, 190.0, FIELD.h);
    assert_eq!(
        d.route_with_focus(
            new,
            &mut focus,
            BUTTON,
            Some(LIST),
            &Event::Resize { w: 500.0, h: 400.0 }
        ),
        (InputOutcome::Unused, false)
    );
    place(&mut d);
    let menu = d.menu().unwrap();
    assert!(old.right() < menu.rect().x);
    assert_eq!(menu.rect().x, new.x);
    assert!(menu.rect().w >= new.w);
    assert_eq!(menu.hover, Some(2));
    let row = menu.row_rect(2);
    for text in [
        Event::Text("é".into()),
        Event::Preedit(Preedit::new("é".into(), Some((0, 2)))),
    ] {
        assert_eq!(
            d.route_with_focus(new, &mut focus, BUTTON, Some(LIST), &text),
            (InputOutcome::Taken, false)
        );
    }
    for (event, out) in [
        (press(row.cx(), row.cy()), InputOutcome::Redraw),
        (release(row.cx(), row.cy()), InputOutcome::Chosen(2)),
    ] {
        assert_eq!(
            d.route_with_focus(new, &mut focus, BUTTON, Some(LIST), &event),
            (out, false)
        );
    }
    assert!(!d.is_open());
    assert_eq!(d.selected(), Some(2));
    assert_eq!(focus.scope(), Some(DIALOG));
    assert_eq!(focus.focused(), Some(BUTTON));
}

#[test]
fn an_enter_choice_and_an_outside_press_close_only_the_list_scope() {
    for (event, out, selected) in [
        (
            key(KeyName::Enter, Mods::default(), false),
            InputOutcome::Chosen(2),
            2,
        ),
        (press(480.0, 360.0), InputOutcome::Redraw, 1),
    ] {
        let (mut d, mut focus) = scoped_dropdown();
        d.menu_mut().unwrap().highlight(2);
        assert_eq!(
            d.route_with_focus(FIELD, &mut focus, BUTTON, Some(LIST), &event),
            (out, false)
        );
        assert!(!d.is_open());
        assert_eq!(d.selected(), Some(selected));
        assert_eq!(focus.scope(), Some(DIALOG));
        assert_eq!(focus.focused(), Some(BUTTON));
    }
}

#[test]
fn ordinary_host_events_keep_the_same_outcomes_redraws_and_broadcasts() {
    let mut old = choices();
    let mut new = choices();
    let mut focus = dialog_focus();
    focus.focus(BEFORE);
    focus.key_used();
    let plain = Mods::default();
    for event in [
        press(FIELD.cx(), FIELD.cy()),
        Event::PressLost {
            button: Button::Left,
        },
        release(FIELD.cx(), FIELD.cy()),
        key(KeyName::Enter, plain, true),
        key(KeyName::Enter, plain, false),
        key(KeyName::Down, plain, true),
        Event::Wheel {
            dx: 0.0,
            dy: -4.0,
            precise: true,
        },
        Event::PointerMove { x: 320.0, y: 30.0 },
        Event::Text("text".into()),
        Event::Preedit(None),
        Event::Focus(false),
        Event::PressLost {
            button: Button::Left,
        },
    ] {
        let expected = old.route(
            FIELD,
            focus.is_focused(BUTTON),
            std::time::Instant::now(),
            &event,
        );
        let actual = new.route_with_focus(FIELD, &mut focus, BUTTON, None, &event);
        assert_eq!(actual, expected, "{event:?}");
        if actual.0 == InputOutcome::Focus {
            assert!(focus.is_focused(BUTTON));
            assert!(!focus.ring_visible(BUTTON));
        }
        assert_eq!(new.is_open(), old.is_open());
        assert_eq!(new.selected(), old.selected());
        assert_eq!(new.menu().map(|m| m.hover), old.menu().map(|m| m.hover));
        place(&mut new);
        place(&mut old);
    }
}

/// A list of 60 options in its scope, its scrollbar pressed on the track or the thumb.
fn held_list(track: bool, now: Instant) -> (Dropdown<char>, Focus<&'static str>, (f32, f32)) {
    let mut d = Dropdown::new((0..60).map(|i| ('a', format!("Option {i}"))), 0);
    d.open_menu(FIELD).unwrap();
    place(&mut d);
    let mut focus = dialog_focus();
    list_scope(&mut focus);
    let (bar, thumb) = d.menu().unwrap().scrollbar().expect("60 rows scroll");
    let (x, y) = if track {
        (bar.cx(), bar.bottom() - 2.0)
    } else {
        (thumb.cx(), thumb.cy())
    };
    assert_eq!(
        d.route_with_focus_at(FIELD, &mut focus, BUTTON, Some(LIST), now, &press(x, y)),
        (InputOutcome::Redraw, false)
    );
    assert!(d.menu().unwrap().bar_held());
    (d, focus, (x, y))
}

#[test]
fn a_covered_list_takes_the_moves_and_the_release_of_the_press_on_its_scrollbar() {
    for track in [false, true] {
        let (mut d, mut focus, (x, y)) = held_list(track, Instant::now());
        focus.push_scope("nested");
        let mut send = |d: &mut Dropdown<char>, e| {
            d.route_with_focus(FIELD, &mut focus, BUTTON, Some(LIST), &e)
        };
        let row = Event::PointerMove { x: x - 60.0, y };
        assert!(send(&mut d, row.clone()).0.taken(), "track {track}");
        assert_eq!(d.menu().unwrap().hover, None, "no row lights up");
        assert_eq!(
            send(&mut d, release(x - 60.0, y)),
            (InputOutcome::Redraw, false),
            "the release goes to nothing else, track {track}"
        );
        assert!(!d.menu().unwrap().bar_held() && d.bar_deadline().is_none());
        // From then on a covered list has no part in the pointer.
        assert_eq!(send(&mut d, row), (InputOutcome::Unused, false));
        assert_eq!(send(&mut d, release(x, y)), (InputOutcome::Unused, false));
    }
}

#[test]
fn a_covered_list_whose_release_never_came_lets_go_at_the_next_press() {
    let (mut d, mut focus, (x, y)) = held_list(true, Instant::now());
    focus.push_scope("nested");
    let mut send =
        |d: &mut Dropdown<char>, e| d.route_with_focus(FIELD, &mut focus, BUTTON, Some(LIST), &e);
    assert_eq!(send(&mut d, press(3.0, 3.0)), (InputOutcome::Unused, true));
    assert!(!d.menu().unwrap().bar_held());
    let to = Event::PointerMove { x, y };
    assert_eq!(send(&mut d, to), (InputOutcome::Unused, false));
}

#[test]
fn a_list_closed_with_its_lost_scope_still_uses_up_the_release_and_then_nothing() {
    for moved in [false, true] {
        let (mut d, mut focus, (x, y)) = held_list(false, Instant::now());
        focus.pop_scope();
        let mut send = |d: &mut Dropdown<char>, e| {
            d.route_with_focus(FIELD, &mut focus, BUTTON, Some(LIST), &e)
        };
        let to = Event::PointerMove { x, y: y + 9.0 };
        if moved {
            assert!(send(&mut d, to.clone()).0.taken());
            assert!(!d.is_open(), "the list goes with its scope");
        }
        assert!(send(&mut d, release(x, y)).0.taken(), "moved {moved}");
        assert!(!d.is_open());
        assert_eq!(send(&mut d, to).0, InputOutcome::Unused, "moved {moved}");
        assert_eq!(send(&mut d, release(x, y)).0, InputOutcome::Unused);
    }
}

#[test]
fn a_covered_list_never_takes_the_repeat_timer_from_the_list_over_it() {
    let bar = crate::menu::BAR_TIMER;
    let clock = ManualClock::new();
    let start = clock.now();
    let mut timers = crate::host::NamedTimers::default();
    let (mut d, mut focus, (x, y)) = held_list(true, start);
    d.sync_bar_timer(&mut timers);
    let own = timers.at(bar).expect("the held track repeats");
    assert_eq!(own, start + crate::scroll::REPEAT_DELAY);
    focus.push_scope("nested");
    // The list over it sets the timer of that name for its own track.
    let other = own + std::time::Duration::from_millis(7);
    timers.set(bar, other);
    for event in [
        Event::PointerMove { x, y },
        Event::Key(KeyPress {
            name: None,
            mods: Mods::default(),
            text: None,
            repeat: false,
        }),
        release(x, y),
        Event::PointerMove { x, y },
        Event::Focus(false),
    ] {
        d.route_with_focus_at(FIELD, &mut focus, BUTTON, Some(LIST), start, &event);
        d.sync_bar_timer(&mut timers);
        assert_eq!(timers.at(bar), Some(other), "{event:?}");
    }
    // Its own it takes back at the release.
    let (mut d, mut focus, (x, y)) = held_list(true, start);
    let mut timers = crate::host::NamedTimers::default();
    d.sync_bar_timer(&mut timers);
    focus.push_scope("nested");
    d.route_with_focus_at(FIELD, &mut focus, BUTTON, Some(LIST), start, &release(x, y));
    d.sync_bar_timer(&mut timers);
    assert_eq!(timers.at(bar), None);
}

#[test]
fn a_list_does_not_answer_the_repeat_timer_another_list_has_set() {
    let bar = crate::menu::BAR_TIMER;
    let start = ManualClock::new().now();
    let mut timers = crate::host::NamedTimers::default();
    let (mut d, _, _) = held_list(true, start);
    assert!(d.bar_hold.owns_fired(&timers), "called without a timer");
    d.sync_bar_timer(&mut timers);
    let own = timers.at(bar).unwrap();
    let mut others = timers.clone();
    assert!(timers.take_if_due(bar, own));
    assert!(d.bar_hold.owns_fired(&timers));
    let other = own + std::time::Duration::from_millis(7);
    others.set(bar, other);
    assert!(others.take_if_due(bar, other));
    assert!(!d.bar_hold.owns_fired(&others));
}
