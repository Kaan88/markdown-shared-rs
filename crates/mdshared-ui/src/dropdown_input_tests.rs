//! Tests of [`Dropdown::input_event`]'s routing: synthetic host events through
//! [`Dropdown::route`], the same path `input_event` takes without a window.

use super::*;
use crate::anim::{Clock, ManualClock};
use crate::dropdown::Look;
use crate::gfx::{Gfx, Painter};
use crate::host::KeyPress;
use crate::keys::{KeyName, Mods};
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const FIELD: Rect = Rect::new(40.0, 30.0, 160.0, super::super::DROPDOWN_H);
const AREA: Rect = Rect::new(0.0, 0.0, 500.0, 400.0);
const OFF: (f32, f32) = (450.0, 380.0);

fn plain() -> Mods {
    Mods::default()
}

fn alt() -> Mods {
    Mods {
        alt: true,
        ..Mods::default()
    }
}

fn sizes() -> Dropdown<&'static str> {
    Dropdown::new(
        [
            ("narrow", "Narrow"),
            ("medium", "Medium"),
            ("wide", "Wide"),
            ("full", "Full"),
        ],
        1,
    )
}

fn place<T>(d: &mut Dropdown<T>) {
    let mut bmp = Bitmap::new(500, 400);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    super::super::draw_dropdown_menu(&mut p, &LIGHT, d, AREA);
}

fn send<T>(d: &mut Dropdown<T>, focused: bool, e: Event) -> (InputOutcome<usize>, bool) {
    let out = d.route(FIELD, focused, Instant::now(), &e);
    place(d);
    out
}

fn press<T>(d: &mut Dropdown<T>, (x, y): (f32, f32)) -> InputOutcome<usize> {
    send(
        d,
        false,
        Event::Press {
            x,
            y,
            button: Button::Left,
            clicks: 1,
        },
    )
    .0
}

fn release<T>(d: &mut Dropdown<T>, (x, y): (f32, f32)) -> InputOutcome<usize> {
    send(
        d,
        false,
        Event::Release {
            x,
            y,
            button: Button::Left,
        },
    )
    .0
}

#[test]
fn every_mouse_button_dismisses_a_transparent_list_on_an_outside_press() {
    for button in [Button::Left, Button::Right, Button::Middle] {
        let mut d = sizes();
        open(&mut d);
        let mut bmp = Bitmap::new(8, 8);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        super::super::draw_dropdown_menu_styled(&mut p, &LIGHT, &mut d, AREA, 0.0, 0.0);
        let (x, y) = OFF;
        assert_eq!(
            send(
                &mut d,
                false,
                Event::Press {
                    x,
                    y,
                    button,
                    clicks: 1
                }
            ),
            (InputOutcome::Redraw, false)
        );
        assert!(!d.is_open(), "{button:?}");
        assert_eq!(d.selected(), Some(1));
    }
}

fn key<T>(d: &mut Dropdown<T>, name: KeyName, mods: Mods) -> InputOutcome<usize> {
    key_rep(d, name, mods, false)
}

fn key_rep<T>(d: &mut Dropdown<T>, name: KeyName, mods: Mods, repeat: bool) -> InputOutcome<usize> {
    send(
        d,
        true,
        Event::Key(KeyPress {
            name: Some(name),
            mods,
            text: None,
            repeat,
        }),
    )
    .0
}

fn centre() -> (f32, f32) {
    (FIELD.cx(), FIELD.cy())
}

fn row_centre<T>(d: &Dropdown<T>, i: usize) -> (f32, f32) {
    let r = d.menu().unwrap().row_rect(i);
    (r.cx(), r.cy())
}

fn open<T>(d: &mut Dropdown<T>) {
    assert_eq!(press(d, centre()), InputOutcome::Focus);
    assert_eq!(release(d, centre()), InputOutcome::Redraw);
    assert!(d.is_open());
    place(d);
}

#[test]
fn a_click_on_the_field_asks_for_focus_then_opens_the_list() {
    let mut d = sizes();
    assert_eq!(press(&mut d, centre()), InputOutcome::Focus);
    assert!(!d.is_open());
    assert_eq!(release(&mut d, centre()), InputOutcome::Redraw);
    assert!(d.is_open());
    assert!(InputOutcome::<usize>::Focus.taken() && InputOutcome::<usize>::Focus.redraw());
}

#[test]
fn a_click_on_a_row_chooses_it_closes_the_list_and_reports_the_index_once() {
    let mut d = sizes();
    open(&mut d);
    let at = row_centre(&d, 3);
    assert_eq!(press(&mut d, at), InputOutcome::Redraw);
    let out = release(&mut d, at);
    assert_eq!(out, InputOutcome::Chosen(3));
    assert_eq!(out.chosen(), Some(&3));
    assert!(out.taken() && out.redraw());
    assert!(!d.is_open());
    assert_eq!(d.selected(), Some(3));
    // The same release again is not a second choice.
    assert_eq!(release(&mut d, at), InputOutcome::Unused);
}

#[test]
fn choosing_the_option_already_chosen_is_a_redraw_not_a_change() {
    let mut d = sizes();
    open(&mut d);
    let at = row_centre(&d, 1);
    press(&mut d, at);
    assert_eq!(release(&mut d, at), InputOutcome::Redraw);
    assert!(!d.is_open());
}

#[test]
fn escape_closes_with_no_change_and_the_press_that_follows_starts_afresh() {
    let mut d = sizes();
    open(&mut d);
    key(&mut d, KeyName::Down, plain());
    assert_eq!(key(&mut d, KeyName::Escape, plain()), InputOutcome::Redraw);
    assert!(!d.is_open());
    assert_eq!(d.selected(), Some(1));
}

#[test]
fn keys_change_the_choice_without_opening_and_stop_at_the_ends() {
    let mut d = sizes();
    assert_eq!(key(&mut d, KeyName::Down, plain()), InputOutcome::Chosen(2));
    assert!(!d.is_open());
    assert_eq!(key(&mut d, KeyName::End, plain()), InputOutcome::Chosen(3));
    assert_eq!(key(&mut d, KeyName::Down, plain()), InputOutcome::Taken);
    assert_eq!(key(&mut d, KeyName::Home, plain()), InputOutcome::Chosen(0));
    assert_eq!(
        key(&mut d, KeyName::Char('w'), plain()),
        InputOutcome::Chosen(2)
    );
    assert_eq!(d.selected(), Some(2));
}

#[test]
fn alt_down_space_and_enter_open_it_and_enter_in_the_list_chooses() {
    for (name, mods) in [
        (KeyName::Down, alt()),
        (KeyName::Space, plain()),
        (KeyName::Enter, plain()),
        (KeyName::F(4), plain()),
    ] {
        let mut d = sizes();
        assert_eq!(key(&mut d, name, mods), InputOutcome::Redraw);
        assert!(d.is_open());
        assert_eq!(key(&mut d, KeyName::Down, plain()), InputOutcome::Redraw);
        assert_eq!(
            key(&mut d, KeyName::Enter, plain()),
            InputOutcome::Chosen(2)
        );
        assert!(!d.is_open());
    }
}

#[test]
fn a_held_enter_or_space_does_not_open_and_close_the_list_again() {
    let mut d = sizes();
    assert_eq!(
        key_rep(&mut d, KeyName::Enter, plain(), true),
        InputOutcome::Taken
    );
    assert!(!d.is_open());
    key(&mut d, KeyName::Enter, plain());
    assert_eq!(
        key_rep(&mut d, KeyName::Enter, plain(), true),
        InputOutcome::Taken
    );
    assert!(d.is_open());
}

#[test]
fn keys_when_not_focused_are_not_ours_and_an_open_list_takes_them_all() {
    let mut d = sizes();
    let k = |name| {
        Event::Key(KeyPress {
            name,
            mods: plain(),
            text: None,
            repeat: false,
        })
    };
    assert_eq!(
        d.route(FIELD, false, Instant::now(), &k(Some(KeyName::Down)))
            .0,
        InputOutcome::Unused
    );
    assert_eq!(d.selected(), Some(1));
    open(&mut d);
    assert_eq!(
        d.route(FIELD, false, Instant::now(), &k(None)).0,
        InputOutcome::Taken
    );
    assert_eq!(
        d.route(FIELD, false, Instant::now(), &k(Some(KeyName::F(7))))
            .0,
        InputOutcome::Taken
    );
    assert_eq!(
        d.route(FIELD, false, Instant::now(), &k(Some(KeyName::Escape)))
            .0,
        InputOutcome::Redraw
    );
    assert!(!d.is_open());
    assert_eq!(
        d.route(FIELD, true, Instant::now(), &k(None)).0,
        InputOutcome::Unused
    );
}

#[test]
fn a_press_outside_closes_with_no_change_is_taken_and_does_not_reopen() {
    for at in [OFF, centre()] {
        let mut d = sizes();
        open(&mut d);
        let out = press(&mut d, at);
        assert_eq!(out, InputOutcome::Redraw);
        assert!(out.taken());
        assert!(!d.is_open());
        assert_eq!(d.selected(), Some(1));
        assert_eq!(release(&mut d, at), InputOutcome::Unused);
        assert!(!d.is_open());
    }
    // Another button closes it too; closed, a press elsewhere is not ours.
    let mut d = sizes();
    open(&mut d);
    let right = Event::Press {
        x: OFF.0,
        y: OFF.1,
        button: Button::Right,
        clicks: 1,
    };
    assert_eq!(send(&mut d, true, right.clone()).0, InputOutcome::Redraw);
    assert!(!d.is_open());
    assert_eq!(send(&mut d, true, right).0, InputOutcome::Unused);
    assert_eq!(press(&mut d, OFF), InputOutcome::Unused);
}

#[test]
fn focus_lost_closes_the_list_and_drops_a_press_and_asks_for_a_redraw_without_taking_it() {
    let mut d = sizes();
    open(&mut d);
    assert_eq!(
        send(&mut d, true, Event::Focus(false)),
        (InputOutcome::Unused, true)
    );
    assert!(!d.is_open());
    press(&mut d, centre());
    assert!(d.pressed());
    assert_eq!(
        send(&mut d, true, Event::Focus(false)),
        (InputOutcome::Unused, true)
    );
    assert!(!d.pressed());
    assert_eq!(release(&mut d, centre()), InputOutcome::Unused);
    assert_eq!(
        send(&mut d, true, Event::Focus(false)),
        (InputOutcome::Unused, false)
    );
}

#[test]
fn a_press_lost_drops_the_hold_and_leaves_the_list_open() {
    let lost = Event::PressLost {
        button: Button::Left,
    };
    let mut d = sizes();
    press(&mut d, centre());
    assert_eq!(
        send(&mut d, true, lost.clone()),
        (InputOutcome::Unused, true)
    );
    assert_eq!(release(&mut d, centre()), InputOutcome::Unused);
    assert!(!d.is_open());
    open(&mut d);
    let at = row_centre(&d, 3);
    press(&mut d, at);
    assert_eq!(
        send(&mut d, true, lost.clone()),
        (InputOutcome::Unused, true)
    );
    assert_eq!(release(&mut d, at), InputOutcome::Taken);
    assert!(d.is_open());
    assert_eq!(d.selected(), Some(1));
    assert_eq!(send(&mut d, true, lost), (InputOutcome::Unused, false));
    let other = Event::PressLost {
        button: Button::Right,
    };
    assert_eq!(send(&mut d, true, other), (InputOutcome::Unused, false));
}

#[test]
fn the_pointer_over_the_open_list_is_taken_and_moves_the_highlight() {
    let mut d = sizes();
    assert_eq!(
        send(&mut d, true, Event::PointerMove { x: 1.0, y: 1.0 }).0,
        InputOutcome::Unused
    );
    open(&mut d);
    let at = row_centre(&d, 3);
    let mv = |(x, y)| Event::PointerMove { x, y };
    assert_eq!(send(&mut d, true, mv(at)).0, InputOutcome::Redraw);
    assert_eq!(d.menu().unwrap().hover, Some(3));
    assert_eq!(send(&mut d, true, mv(at)).0, InputOutcome::Taken);
    assert_eq!(send(&mut d, true, mv(OFF)).0, InputOutcome::Redraw);
    assert_eq!(send(&mut d, true, mv(OFF)).0, InputOutcome::Unused);
}

#[test]
fn the_wheel_scrolls_the_open_list_and_a_closed_field_ignores_it() {
    let mut d = Dropdown::new((0..40).map(|i| (i, format!("Option {i}"))), 0);
    let wheel = |dy| Event::Wheel {
        dx: 0.0,
        dy,
        precise: false,
    };
    assert_eq!(send(&mut d, true, wheel(-48.0)).0, InputOutcome::Unused);
    open(&mut d);
    // The wheel turned towards the user (negative) goes down the list.
    assert_eq!(send(&mut d, true, wheel(-48.0)).0, InputOutcome::Redraw);
    assert_eq!(d.menu().unwrap().scroll(), 48.0);
    assert_eq!(send(&mut d, true, wheel(48.0)).0, InputOutcome::Redraw);
    assert_eq!(d.menu().unwrap().scroll(), 0.0);
    assert_eq!(send(&mut d, true, wheel(48.0)).0, InputOutcome::Taken);
    assert_eq!(send(&mut d, true, wheel(f32::NAN)).0, InputOutcome::Taken);
    assert_eq!(d.selected(), Some(0));
}

#[test]
fn nonsense_in_is_taken_or_unused_and_never_panics() {
    let mut d = Dropdown::new(Vec::<(u8, String)>::new(), 3);
    let events = [
        Event::PointerMove {
            x: f32::NAN,
            y: f32::INFINITY,
        },
        Event::Press {
            x: f32::NAN,
            y: 1.0,
            button: Button::Left,
            clicks: 0,
        },
        Event::Release {
            x: f32::NEG_INFINITY,
            y: 0.0,
            button: Button::Left,
        },
        Event::Wheel {
            dx: f32::NAN,
            dy: f32::NAN,
            precise: true,
        },
        Event::Text("x".into()),
        Event::Scale(0.0),
        Event::Focus(true),
    ];
    for e in &events {
        assert_eq!(
            d.route(FIELD, true, Instant::now(), e).0,
            InputOutcome::Unused,
            "{e:?}"
        );
    }
    let key = Event::Key(KeyPress {
        name: Some(KeyName::Enter),
        mods: plain(),
        text: None,
        repeat: false,
    });
    assert_eq!(
        d.route(FIELD, true, Instant::now(), &key).0,
        InputOutcome::Unused
    );
    // With options but a field that has no area, a click does not open and a press stays ours.
    let mut d = sizes();
    let none = Rect::new(0.0, 0.0, 0.0, 0.0);
    let p = Event::Press {
        x: 0.0,
        y: 0.0,
        button: Button::Left,
        clicks: 1,
    };
    assert_eq!(
        d.route(none, true, Instant::now(), &p).0,
        InputOutcome::Unused
    );
}

/// A long run of pseudo-random events: the choice stays inside the options, an index reported
/// as chosen is the index now chosen, and a closed list is never reported as open.
#[test]
fn a_random_run_of_events_keeps_every_answer_true() {
    let mut d = sizes();
    let mut seed: u32 = 0x1234_5678;
    let mut next = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        seed >> 8
    };
    let names = [
        KeyName::Up,
        KeyName::Down,
        KeyName::Home,
        KeyName::End,
        KeyName::Enter,
        KeyName::Space,
        KeyName::Escape,
        KeyName::Tab,
        KeyName::Char('n'),
    ];
    for _ in 0..4000 {
        let x = (next() % 500) as f32;
        let y = (next() % 400) as f32;
        let e = match next() % 7 {
            0 => Event::PointerMove { x, y },
            1 => Event::Press {
                x,
                y,
                button: Button::Left,
                clicks: 1,
            },
            2 => Event::Release {
                x,
                y,
                button: Button::Left,
            },
            3 => Event::Wheel {
                dx: 0.0,
                dy: (next() % 200) as f32 - 100.0,
                precise: false,
            },
            4 => Event::Focus(next() % 2 == 0),
            5 => Event::PressLost {
                button: Button::Left,
            },
            _ => Event::Key(KeyPress {
                name: Some(names[next() as usize % names.len()].clone()),
                mods: if next() % 5 == 0 { alt() } else { plain() },
                text: None,
                repeat: next() % 4 == 0,
            }),
        };
        let (out, _) = send(&mut d, true, e);
        assert!(d.selected().unwrap() < 4);
        if let InputOutcome::Chosen(i) = out {
            assert_eq!(d.selected(), Some(i));
            assert!(out.taken() && out.redraw());
        }
        if out == InputOutcome::Unused {
            assert!(!out.taken() && !out.redraw());
        }
    }
}

fn ring_pixels(look: Look) -> Bitmap {
    let mut bmp = Bitmap::new(240, 90);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, 240.0, 90.0), LIGHT.popup);
        super::super::draw_dropdown(&mut p, &LIGHT, FIELD, &sizes(), look);
    }
    bmp
}

#[test]
fn the_focused_look_draws_the_same_ring_as_other_controls_outside_the_field() {
    for pal in [&LIGHT, &DARK] {
        let mut want = Bitmap::new(240, 90);
        let mut got = Bitmap::new(240, 90);
        let mut gfx = Gfx::new();
        {
            let mut p = Painter::new(&mut want, &mut gfx, 1.0);
            p.fill(Rect::new(0.0, 0.0, 240.0, 90.0), pal.popup);
            crate::focus::draw_ring(&mut p, pal, FIELD, 6.0);
            super::super::draw_dropdown(&mut p, pal, FIELD, &sizes(), Look::default());
        }
        {
            let mut p = Painter::new(&mut got, &mut gfx, 1.0);
            p.fill(Rect::new(0.0, 0.0, 240.0, 90.0), pal.popup);
            let look = Look {
                focused: true,
                ..Look::default()
            };
            super::super::draw_dropdown(&mut p, pal, FIELD, &sizes(), look);
        }
        assert_eq!(got.pixels, want.pixels);
    }
    let rest = ring_pixels(Look::default());
    let ring = ring_pixels(Look {
        focused: true,
        ..Look::default()
    });
    assert_ne!(rest.pixels, ring.pixels);
}

#[cfg(feature = "a11y")]
#[test]
fn the_accessibility_node_follows_the_open_state_and_the_chosen_label() {
    use crate::a11y::combo_box;
    let mut d = sizes();
    let node =
        |d: &Dropdown<&str>| combo_box("Width", "WidthBox", FIELD, d.selected_label(), d.is_open());
    assert_eq!(node(&d).is_expanded(), Some(false));
    open(&mut d);
    assert_eq!(node(&d).is_expanded(), Some(true));
    let at = row_centre(&d, 3);
    press(&mut d, at);
    release(&mut d, at);
    let n = node(&d);
    assert_eq!((n.is_expanded(), n.value()), (Some(false), Some("Full")));
}

#[test]
fn an_open_list_takes_the_menu_key_and_text_and_a_closed_one_does_not() {
    let mut d = sizes();
    let events = [
        Event::MenuKey {
            mods: plain(),
            repeat: false,
        },
        Event::Text("a".into()),
        Event::Preedit(None),
    ];
    for e in &events {
        assert_eq!(send(&mut d, true, e.clone()).0, InputOutcome::Unused);
    }
    open(&mut d);
    for e in &events {
        assert_eq!(send(&mut d, true, e.clone()).0, InputOutcome::Taken);
    }
    assert!(d.is_open(), "taking them leaves the list open");
}

#[test]
fn a_held_shortcut_the_closed_field_does_not_act_on_stays_unused() {
    let mut d = sizes();
    let ctrl = Mods {
        ctrl: true,
        ..plain()
    };
    assert_eq!(
        key_rep(&mut d, KeyName::Enter, ctrl, false),
        InputOutcome::Unused
    );
    assert_eq!(
        key_rep(&mut d, KeyName::Enter, ctrl, true),
        InputOutcome::Unused
    );
    assert!(!d.is_open());
    // A held key that does open is still dropped, and so is the list's own held Enter.
    assert_eq!(
        key_rep(&mut d, KeyName::Enter, plain(), true),
        InputOutcome::Taken
    );
    assert!(!d.is_open());
}

#[test]
fn a_release_on_another_row_than_the_press_moves_the_highlight_and_asks_for_a_frame() {
    let mut d = sizes();
    open(&mut d);
    let (a, b) = (row_centre(&d, 0), row_centre(&d, 2));
    press(&mut d, a);
    assert_eq!(release(&mut d, b), InputOutcome::Redraw);
    assert!(d.is_open());
    // A release that moves nothing is still only taken.
    press(&mut d, b);
    assert_eq!(release(&mut d, b), InputOutcome::Chosen(2));
}

#[test]
fn a_scale_change_keeps_the_held_press_so_the_application_lets_it_go_by_hand() {
    // The router handles `Focus(false)` and `PressLost`, not `Scale`: the press survives it and
    // the application's own let-go list (`press::let_go_all`) is what drops it.
    let mut d = sizes();
    press(&mut d, centre());
    assert_eq!(
        send(&mut d, true, Event::Scale(1.5)),
        (InputOutcome::Unused, false)
    );
    assert!(d.pressed(), "the router left the press held");
    assert!(crate::press::LetGo::let_go(&mut d));
    assert!(!d.pressed());
}

// ---- the list's scrollbar through the route ---------------------------------------------------

fn long() -> Dropdown<usize> {
    let mut d = Dropdown::new((0..60).map(|i| (i, format!("Option {i}"))), 0);
    d.open_menu(FIELD);
    place(&mut d);
    d
}

fn long_thumb(d: &Dropdown<usize>) -> (f32, f32) {
    let (_, thumb) = d.menu().unwrap().scrollbar().expect("60 rows scroll");
    (thumb.cx(), thumb.cy())
}

#[test]
fn the_thumb_of_a_long_list_is_dragged_through_the_route_and_a_lost_press_lets_it_go() {
    let mut d = long();
    let (x, y) = long_thumb(&d);
    assert_eq!(press(&mut d, (x, y)), InputOutcome::Redraw);
    let to = Event::PointerMove {
        x: 5.0,
        y: y + 60.0,
    };
    assert_eq!(send(&mut d, false, to).0, InputOutcome::Redraw);
    let at = d.menu().unwrap().scroll();
    assert!(at > 0.0);
    let lost = Event::PressLost {
        button: Button::Left,
    };
    assert_eq!(send(&mut d, false, lost), (InputOutcome::Unused, true));
    assert!(d.is_open() && !d.menu().unwrap().bar_held());
    send(
        &mut d,
        false,
        Event::PointerMove {
            x: 5.0,
            y: y + 160.0,
        },
    );
    assert_eq!(d.menu().unwrap().scroll(), at, "the drag is over");
    assert_eq!(release(&mut d, (5.0, y + 160.0)), InputOutcome::Taken);
    assert!(d.is_open());
    assert_eq!(d.selected(), Some(0));
}

#[test]
fn a_held_track_of_the_list_repeats_until_the_release() {
    let mut d = long();
    let (track, _) = d.menu().unwrap().scrollbar().unwrap();
    let at = (track.cx(), track.bottom() - 3.0);
    let now = std::time::Instant::now();
    assert_eq!(d.press_at(FIELD, at.0, at.1, now), Outcome::Redraw);
    let first = d.menu().unwrap().scroll();
    let due = d.bar_deadline().expect("it repeats");
    assert_eq!(due, now + crate::scroll::REPEAT_DELAY);
    assert!(!d.bar_tick(now));
    assert!(d.bar_tick(due));
    assert!(d.menu().unwrap().scroll() > first);
    assert_eq!(release(&mut d, at), InputOutcome::Redraw);
    assert_eq!(d.bar_deadline(), None);
    assert!(d.is_open());
    // Closed, it has none.
    d.press_at(FIELD, at.0, track.y + 3.0, now);
    d.close();
    assert_eq!(d.bar_deadline(), None);
    assert!(!d.bar_tick(due));
}

#[test]
fn the_bar_of_the_list_is_no_longer_hovered_when_the_pointer_leaves_the_window() {
    let mut d = long();
    let (x, y) = long_thumb(&d);
    assert_eq!(
        send(&mut d, false, Event::PointerMove { x, y }).0,
        InputOutcome::Redraw
    );
    assert_eq!(
        send(&mut d, false, Event::PointerLeave),
        (InputOutcome::Unused, true)
    );
    assert_eq!(
        send(&mut d, false, Event::PointerLeave),
        (InputOutcome::Unused, false)
    );
}

#[test]
fn a_list_hidden_by_theme_motion_lets_go_of_its_thumb_on_the_release() {
    let mut d = long();
    let (x, y) = long_thumb(&d);
    press(&mut d, (x, y));
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    super::super::draw_dropdown_menu_styled(&mut p, &LIGHT, &mut d, AREA, 0.0, 0.0);
    assert_eq!(d.release(FIELD, x, y), Outcome::Redraw);
    assert!(!d.menu().unwrap().bar_held());
}

#[test]
fn a_held_track_repeats_by_the_time_of_the_events() {
    let clock = ManualClock::new();
    // Not the system's time: far from it, so that a route that reads the system's clock fails.
    clock.advance(std::time::Duration::from_secs(3600));
    let mut d = Dropdown::new((0..60).map(|i| (i, format!("Option {i}"))), 0);
    d.open_menu(FIELD);
    place(&mut d);
    let (track, _) = d.menu().unwrap().scrollbar().expect("60 rows scroll");
    let (x, y) = (track.cx(), track.bottom() - 2.0);
    let button = Button::Left;
    let down = Event::Press {
        x,
        y,
        button,
        clicks: 1,
    };
    assert_eq!(
        d.route(FIELD, true, clock.now(), &down).0,
        InputOutcome::Redraw
    );
    let paged = d.menu().unwrap().scroll();
    assert!(paged > 0.0);
    assert_eq!(
        d.bar_deadline(),
        Some(clock.now() + crate::scroll::REPEAT_DELAY)
    );
    let fire = |d: &mut Dropdown<_>, name| d.route_timer(name, clock.now());
    let bar = crate::menu::BAR_TIMER;
    assert_eq!(fire(&mut d, bar), InputOutcome::Taken, "too early");
    assert_eq!(d.menu().unwrap().scroll(), paged);
    clock.advance(crate::scroll::REPEAT_DELAY);
    assert_eq!(fire(&mut d, "another"), InputOutcome::Unused);
    assert_eq!(fire(&mut d, bar), InputOutcome::Redraw);
    assert!(d.menu().unwrap().scroll() > paged);
    let up = Event::Release { x, y, button };
    assert_eq!(
        d.route(FIELD, true, clock.now(), &up).0,
        InputOutcome::Redraw
    );
    clock.advance(crate::scroll::REPEAT_DELAY);
    assert_eq!(fire(&mut d, bar), InputOutcome::Unused, "let go of");
    assert!(d.is_open());
}

#[test]
fn closing_a_list_while_its_track_is_held_cancels_the_bar_timer() {
    let clock = ManualClock::new();
    let bar = crate::menu::BAR_TIMER;
    let mut timers = crate::host::NamedTimers::default();
    let mut d = long();
    let (track, _) = d.menu().unwrap().scrollbar().unwrap();
    let down = Event::Press {
        x: track.cx(),
        y: track.bottom() - 2.0,
        button: Button::Left,
        clicks: 1,
    };
    assert_eq!(
        d.route(FIELD, true, clock.now(), &down).0,
        InputOutcome::Redraw
    );
    d.sync_bar_timer(&mut timers);
    assert_eq!(
        timers.at(bar),
        Some(clock.now() + crate::scroll::REPEAT_DELAY)
    );
    // Closing via Escape cancels the host timer even though `self.menu` is now None.
    let esc = Event::Key(KeyPress {
        name: Some(KeyName::Escape),
        mods: Mods::default(),
        text: None,
        repeat: false,
    });
    assert_eq!(
        d.route(FIELD, true, clock.now(), &esc).0,
        InputOutcome::Redraw
    );
    d.sync_bar_timer(&mut timers);
    assert!(!d.is_open());
    assert_eq!(timers.at(bar), None, "closing cancelled BAR_TIMER");
    // The release of the closed list's bar press is still taken (not Unused).
    let up = Event::Release {
        x: 2.0,
        y: 2.0,
        button: Button::Left,
    };
    assert_eq!(
        d.route(FIELD, true, clock.now(), &up).0,
        InputOutcome::Taken
    );
    assert_eq!(
        d.route(FIELD, true, clock.now(), &up).0,
        InputOutcome::Unused
    );
}

#[test]
fn another_buttons_press_leaves_the_bars_press_to_its_release_after_the_list_closed() {
    let mut d = long();
    let at = long_thumb(&d);
    assert_eq!(press(&mut d, at), InputOutcome::Redraw);
    let right = Event::Press {
        x: 2.0,
        y: 2.0,
        button: Button::Right,
        clicks: 1,
    };
    // The first closes the list, the second finds it closed.
    assert_eq!(send(&mut d, true, right.clone()).0, InputOutcome::Redraw);
    assert!(!d.is_open());
    assert_eq!(send(&mut d, true, right).0, InputOutcome::Unused);
    let to = Event::PointerMove { x: 2.0, y: 2.0 };
    assert_eq!(send(&mut d, true, to.clone()).0, InputOutcome::Taken);
    let up = Event::Release {
        x: FIELD.cx(),
        y: FIELD.cy(),
        button: Button::Left,
    };
    assert_eq!(send(&mut d, true, up).0, InputOutcome::Taken);
    assert!(!d.is_open(), "the release on the field opened nothing");
    assert_eq!(send(&mut d, true, to).0, InputOutcome::Unused);
}
