//! Tests of the host route of [`Search`]: the real order of the edit menu, the card and the field,
//! with synthetic events. No window is opened. Run with `cargo test -p mdshared-ui --features host
//! host::`.

use super::tests::{FIELD, NONE, WIN, found, lay, point, results, search, three_actions};
use super::*;
use crate::gfx::Gfx;
use crate::host::{Button, Event, KeyPress};
use crate::textfield::{FieldInput, Preedit};
use std::time::Instant;

struct Rig {
    s: Search,
    input: FieldInput,
    gfx: Gfx,
    now: Instant,
    focused: bool,
}

impl Rig {
    fn new(s: Search) -> Rig {
        Rig {
            s,
            input: FieldInput::new(),
            gfx: Gfx::new(),
            now: Instant::now(),
            focused: true,
        }
    }

    fn send(&mut self, event: Event) -> Outcome {
        self.send_flag(event).0
    }

    fn send_flag(&mut self, event: Event) -> (Outcome, bool) {
        self.s.route(
            &mut self.input,
            &mut self.gfx,
            FIELD,
            1.0,
            self.focused,
            NONE,
            self.now,
            &event,
        )
    }

    fn key(&mut self, name: KeyName) -> Outcome {
        self.key_with(name, None, false)
    }

    fn key_with(&mut self, name: KeyName, text: Option<&str>, repeat: bool) -> Outcome {
        self.send(Event::Key(KeyPress {
            name: Some(name),
            mods: NONE,
            text: text.map(String::from),
            repeat,
        }))
    }

    fn press(&mut self, (x, y): (f32, f32), button: Button) -> Outcome {
        self.send(Event::Press {
            x,
            y,
            button,
            clicks: 1,
        })
    }

    fn release(&mut self, (x, y): (f32, f32)) -> Outcome {
        self.send(Event::Release {
            x,
            y,
            button: Button::Left,
        })
    }

    fn click(&mut self, at: (f32, f32)) -> Outcome {
        let p = self.press(at, Button::Left);
        if p != Outcome::Redraw {
            return p;
        }
        self.release(at)
    }

    fn mv(&mut self, (x, y): (f32, f32)) -> Outcome {
        self.send(Event::PointerMove { x, y })
    }
}

#[test]
fn typed_text_reaches_the_field_and_each_edit_is_edited_with_the_text_as_typed() {
    let mut rig = Rig::new(search(5));
    rig.s.close();
    let typed = "firefox";
    for (n, ch) in typed.char_indices() {
        assert_eq!(rig.send(Event::Text(ch.to_string())), Outcome::Edited);
        assert!(rig.s.is_open(), "an edit opens the list");
        // The application ranks and sets again after each edit, with whatever it likes.
        rig.s.set_results(results((n as u32 * 7) % 11));
        assert_eq!(rig.s.text(), &typed[..=n]);
        assert_eq!(rig.s.field().field().caret(), (n + 1, n + 1));
    }
}

#[test]
fn a_typed_key_edits_through_the_field_and_other_keys_move_the_list() {
    let mut rig = Rig::new(search(5));
    assert_eq!(
        rig.key_with(KeyName::Char('a'), Some("a"), false),
        Outcome::Edited
    );
    assert_eq!(rig.s.text(), "a");
    assert_eq!(rig.key(KeyName::Backspace), Outcome::Edited);
    assert_eq!(rig.s.text(), "");
    assert_eq!(rig.key(KeyName::Down), Outcome::Redraw);
    assert_eq!(rig.s.current_index(), Some(1));
    // Home and End are the text's: they redraw (the caret) or are unused with no text.
    assert_ne!(
        rig.key(KeyName::Home),
        Outcome::Run {
            found: 0,
            action: 0
        }
    );
    assert_eq!(rig.s.current_index(), Some(1));
}

#[test]
fn enter_runs_and_a_held_enter_runs_once() {
    let mut rig = Rig::new(search(3));
    assert_eq!(
        rig.key(KeyName::Enter),
        Outcome::Run {
            found: 0,
            action: 100
        }
    );
    assert_eq!(rig.key_with(KeyName::Enter, None, true), Outcome::Taken);
    assert!(rig.s.is_open());
}

#[test]
fn keys_are_ignored_while_the_field_does_not_have_the_keyboard() {
    let mut rig = Rig::new(search(3));
    rig.focused = false;
    assert_eq!(rig.key(KeyName::Down), Outcome::Unused);
    assert_eq!(rig.key(KeyName::Enter), Outcome::Unused);
    assert_eq!(rig.s.current_index(), Some(0));
}

#[test]
fn escape_twice_closes_and_empties_and_then_leaves() {
    let mut rig = Rig::new(search(3));
    rig.send(Event::Text("ab".into()));
    assert_eq!(rig.key(KeyName::Escape), Outcome::Closed);
    assert_eq!(rig.s.text(), "");
    assert!(!rig.s.is_open());
    assert_eq!(rig.key(KeyName::Escape), Outcome::Leave);
}

#[test]
fn a_press_beside_the_field_closes_the_list_and_comes_back_outside_for_any_button() {
    for button in [Button::Left, Button::Right, Button::Middle] {
        let mut rig = Rig::new(search(3));
        let beside = (FIELD.x - 40.0, FIELD.cy());
        assert_eq!(rig.press(beside, button), Outcome::Outside, "{button:?}");
        assert!(!rig.s.is_open());
        // Closed, the same press is nobody's.
        assert_eq!(rig.press(beside, Button::Left), Outcome::Unused);
    }
}

#[test]
fn a_press_on_the_field_is_never_outside_and_reaches_the_input_so_the_caret_moves() {
    let mut rig = Rig::new(search(3));
    rig.send(Event::Text("alpha beta".into()));
    let end = rig.s.field().field().caret();
    let at = (FIELD.x + 14.0, FIELD.cy());
    assert_eq!(rig.press(at, Button::Left), Outcome::Focus);
    assert!(rig.s.is_open());
    assert!(rig.s.field().field().caret().0 < end.0, "the caret moved");
    rig.release(at);
    // A right press on the field opens the field's edit menu with the list still open.
    let o = rig.press(at, Button::Right);
    assert!(o.taken(), "{o:?}");
    assert!(rig.input.menu_open());
    assert!(rig.s.is_open());
}

#[test]
fn a_press_away_from_the_edit_menu_closes_the_menu_and_not_the_list() {
    let mut rig = Rig::new(search(3));
    rig.send(Event::Text("alpha".into()));
    rig.press((FIELD.x + 14.0, FIELD.cy()), Button::Right);
    assert!(rig.input.menu_open());
    let far = (FIELD.x - 40.0, FIELD.cy());
    let o = rig.press(far, Button::Left);
    assert!(o.taken(), "the menu took it: {o:?}");
    assert_ne!(o, Outcome::Outside);
    assert!(!rig.input.menu_open());
    assert!(rig.s.is_open());
    // Now the same press is outside.
    assert_eq!(rig.press(far, Button::Left), Outcome::Outside);
}

#[test]
fn a_preedit_keeps_the_arrows_enter_and_escape_for_the_input_method() {
    let mut rig = Rig::new(search(3));
    rig.send(Event::Preedit(Preedit::new("か".into(), None)));
    for k in [KeyName::Down, KeyName::Up, KeyName::Enter, KeyName::Escape] {
        assert_eq!(rig.key(k), Outcome::Unused);
    }
    assert!(rig.s.is_open());
    assert_eq!(rig.s.current_index(), Some(0));
    rig.send(Event::Preedit(None));
    assert_eq!(rig.key(KeyName::Down), Outcome::Redraw);
}

#[test]
fn a_press_and_release_on_a_row_runs_it_and_a_lost_press_runs_nothing() {
    let mut rig = Rig::new(search(6));
    lay(&mut rig.s);
    let at = point(rig.s.row_rect(2).unwrap());
    assert_eq!(
        rig.click(at),
        Outcome::Run {
            found: 2,
            action: 102
        }
    );
    assert_eq!(rig.press(at, Button::Left), Outcome::Redraw);
    let (o, redraw) = rig.send_flag(Event::PressLost {
        button: Button::Left,
    });
    assert_eq!(o, Outcome::Unused);
    assert!(redraw, "a dropped press asks for a frame");
    assert_eq!(rig.release(at), Outcome::Unused);
    assert!(rig.s.is_open());
}

#[test]
fn a_hover_over_the_card_is_taken_and_off_it_is_not() {
    let mut rig = Rig::new(search(6));
    lay(&mut rig.s);
    let on = point(rig.s.row_rect(3).unwrap());
    assert_eq!(rig.mv(on), Outcome::Redraw);
    assert_eq!(rig.mv((on.0 + 1.0, on.1)), Outcome::Taken);
    assert_ne!(rig.mv((5.0, 590.0)), Outcome::Taken);
}

#[test]
fn the_wheel_scrolls_the_list_when_the_pointer_is_over_it_and_is_the_pages_otherwise() {
    let mut rig = Rig::new(search(100));
    lay(&mut rig.s);
    let c = rig.s.card();
    let wheel = Event::Wheel {
        dx: 0.0,
        dy: -3.0 * 40.0,
        precise: false,
    };
    // No pointer position yet: not the list's.
    assert_eq!(rig.send(wheel.clone()), Outcome::Unused);
    rig.mv((c.cx(), c.cy()));
    assert_eq!(rig.send(wheel.clone()), Outcome::Redraw);
    assert!(rig.s.scroll() > 0.0);
    // Up again, and the turn past the top is still taken.
    let up = Event::Wheel {
        dx: 0.0,
        dy: 1.0e6,
        precise: false,
    };
    rig.send(up.clone());
    assert_eq!(rig.s.scroll(), 0.0);
    assert_eq!(rig.send(up), Outcome::Taken);
    rig.mv((5.0, 590.0));
    assert_eq!(rig.send(wheel), Outcome::Unused);
}

#[test]
fn losing_the_window_focus_closes_the_list_and_drops_a_press_but_is_not_taken() {
    let mut rig = Rig::new(search(4));
    lay(&mut rig.s);
    rig.press(point(rig.s.row_rect(1).unwrap()), Button::Left);
    let (o, redraw) = rig.send_flag(Event::Focus(false));
    assert_eq!(o, Outcome::Unused);
    assert!(redraw);
    assert!(!rig.s.is_open());
    assert_eq!(
        rig.release(point(Rect::new(300.0, 100.0, 10.0, 10.0))),
        Outcome::Unused
    );
}

#[test]
fn a_scale_change_is_passed_on_and_never_taken() {
    let mut rig = Rig::new(search(4));
    assert_eq!(rig.send(Event::Scale(1.5)), Outcome::Unused);
    assert!(rig.s.is_open());
}

#[test]
fn the_actions_are_reached_by_tab_and_run_by_enter_through_events() {
    let mut rig = Rig::new(three_actions());
    assert_eq!(rig.key(KeyName::Tab), Outcome::Redraw);
    assert_eq!(
        rig.key(KeyName::Enter),
        Outcome::Run {
            found: 1,
            action: 11
        }
    );
    assert_eq!(rig.key(KeyName::Tab), Outcome::Redraw);
    assert_eq!(
        rig.key(KeyName::Tab),
        Outcome::Unused,
        "the caller's focus order"
    );
    assert_eq!(rig.s.current(), Some((1, 0)));
}

#[test]
fn a_press_on_the_card_that_is_not_a_row_is_taken_and_leaves_the_list_open() {
    let mut rig = Rig::new(search(3));
    lay(&mut rig.s);
    let c = rig.s.card();
    // The card's bottom padding, below the last row.
    let at = (c.cx(), c.bottom() - 2.0);
    assert!(c.contains(at.0, at.1));
    assert_eq!(rig.press(at, Button::Left), Outcome::Taken);
    assert_eq!(rig.press(at, Button::Right), Outcome::Taken);
    assert!(rig.s.is_open());
}

#[test]
fn nonsense_events_do_not_panic_the_route() {
    let mut rig = Rig::new(search(5));
    let nan = f32::NAN;
    for e in [
        Event::PointerMove { x: nan, y: nan },
        Event::Press {
            x: nan,
            y: 1.0,
            button: Button::Left,
            clicks: 0,
        },
        Event::Release {
            x: nan,
            y: nan,
            button: Button::Left,
        },
        Event::Wheel {
            dx: nan,
            dy: nan,
            precise: true,
        },
        Event::Text(String::new()),
        Event::Text("\0\u{202e}".into()),
        Event::Scale(f32::INFINITY),
        Event::PointerLeave,
    ] {
        let _ = rig.send(e);
    }
    let _ = found(0, 0);
}

/// A seeded random sequence of events through the whole route: the list is open exactly after the
/// events that open it and before one that closes it, and nothing panics.
#[test]
fn a_random_event_sequence_keeps_the_list_state_consistent() {
    let mut seed = 5u64;
    let mut rig = Rig::new(search(8));
    rig.s.set_footer(Some(Footer::new().key("Enter", "run")));
    let names = [
        KeyName::Down,
        KeyName::Up,
        KeyName::Tab,
        KeyName::Enter,
        KeyName::Right,
        KeyName::Left,
        KeyName::Escape,
        KeyName::PageDown,
        KeyName::Home,
    ];
    for step in 0..600 {
        let r = super::tests::lcg(&mut seed);
        let was_open = rig.s.is_open();
        let o = match r % 9 {
            0..=3 => rig.key(names[(r / 9 % names.len() as u64) as usize].clone()),
            4 => rig.send(Event::Text("x".into())),
            5 => {
                let x = (super::tests::lcg(&mut seed) % 900) as f32;
                let y = (super::tests::lcg(&mut seed) % 600) as f32;
                rig.click((x, y))
            }
            6 => {
                let x = (super::tests::lcg(&mut seed) % 900) as f32;
                let y = (super::tests::lcg(&mut seed) % 600) as f32;
                rig.mv((x, y))
            }
            7 => rig.send(Event::Wheel {
                dx: 0.0,
                dy: (super::tests::lcg(&mut seed) % 200) as f32 - 100.0,
                precise: true,
            }),
            _ => {
                rig.s.set_results(results((r % 13) as u32));
                Outcome::Unused
            }
        };
        match o {
            Outcome::Closed | Outcome::Outside => {
                assert!(!rig.s.is_open(), "step {step}: {o:?} closes")
            }
            Outcome::Opened | Outcome::Edited => assert!(rig.s.is_open(), "step {step}: {o:?}"),
            Outcome::Leave => assert!(!was_open, "step {step}: Leave only while closed"),
            _ => {}
        }
        // The card, when drawn, is inside the window.
        let c = rig.s.card();
        if c.w > 0.0 {
            assert!(c.x >= WIN.x && c.right() <= WIN.right() && c.bottom() <= WIN.bottom());
        }
    }
}

#[test]
fn invisible_list_does_not_take_a_secondary_press() {
    let mut rig = Rig::new(search(0));
    assert_eq!(rig.press((5.0, 500.0), Button::Right), Outcome::Unused);
    assert!(!rig.s.is_open());
}

#[test]
fn a_field_drag_continues_over_the_card() {
    let mut rig = Rig::new(search(3));
    rig.send(Event::Text("long field text".into()));
    rig.s.set_results(results(3));
    lay(&mut rig.s);
    rig.press((FIELD.x + 15.0, FIELD.cy()), Button::Left);
    assert!(rig.input.is_dragging());
    let before = rig.s.field().field().caret();
    let card = rig.s.card();
    rig.mv((FIELD.right() - 20.0, card.cy()));
    assert_ne!(rig.s.field().field().caret(), before);
}

#[test]
fn a_scale_change_keeps_the_held_row_press_and_its_release_still_runs_the_row() {
    // `Scale` is passed to the field's input only: the search's own press on a row survives it,
    // so the application lets the search go by hand on a change of scale.
    let mut rig = Rig::new(search(6));
    lay(&mut rig.s);
    let at = point(rig.s.row_rect(2).unwrap());
    assert_eq!(rig.press(at, Button::Left), Outcome::Redraw);
    assert_eq!(rig.send_flag(Event::Scale(1.5)).0, Outcome::Unused);
    assert_eq!(
        rig.release(at),
        Outcome::Run {
            found: 2,
            action: 102
        }
    );
}
