//! Tests of the actual host routing order, using synthetic events and a manual clock.

use super::*;
use crate::anim::{Clock, ManualClock};
use crate::gfx::Gfx;
use crate::host::{Button, Event, KeyPress};
use crate::textfield::{FieldInput, FieldOutcome};
use crate::theme::LIGHT;
use mdshared_text::Bitmap;

const FIELD: Rect = Rect::new(16.0, 16.0, 360.0, HEIGHT);

struct Rig {
    framed: FramedField,
    input: FieldInput,
    gfx: Gfx,
    clock: ManualClock,
}

impl Rig {
    fn new() -> Self {
        let mut framed = FramedField::new().with_icon(crate::glyph::SEARCH);
        framed.field_mut().set_text("alpha beta");
        Self {
            framed,
            input: FieldInput::new().timing(Duration::from_millis(500), (3.0, 3.0)),
            gfx: Gfx::new(),
            clock: ManualClock::new(),
        }
    }

    fn send(&mut self, event: Event) -> (FieldOutcome, bool) {
        self.framed.route(
            &mut self.input,
            &mut self.gfx,
            FIELD,
            1.0,
            true,
            Mods::default(),
            self.clock.now(),
            &event,
        )
    }

    fn clear_at(&self) -> (f32, f32) {
        let r = self.framed.clear_rect(FIELD).unwrap();
        (r.cx(), r.cy())
    }

    fn press(&mut self, (x, y): (f32, f32), button: Button) -> (FieldOutcome, bool) {
        self.send(Event::Press {
            x,
            y,
            button,
            clicks: 1,
        })
    }

    fn release(&mut self, (x, y): (f32, f32)) -> FieldOutcome {
        self.send(Event::Release {
            x,
            y,
            button: Button::Left,
        })
        .0
    }

    fn escape(&mut self, repeat: bool) -> FieldOutcome {
        self.send(Event::Key(KeyPress {
            name: Some(KeyName::Escape),
            mods: Mods::default(),
            text: None,
            repeat,
        }))
        .0
    }
}

#[test]
fn clear_uses_both_ends_of_the_press_and_does_not_drag_the_text() {
    let mut r = Rig::new();
    let clear = r.clear_at();
    let text = (FIELD.x + 5.0, FIELD.cy());
    let outside = (FIELD.right() + 40.0, FIELD.cy());
    assert_eq!(r.press(outside, Button::Left).0, FieldOutcome::Unused);
    assert_eq!(r.release(clear), FieldOutcome::Unused);

    assert_eq!(r.press(text, Button::Left).0, FieldOutcome::Focus);
    assert!(r.input.is_dragging());
    assert!(!r.framed.clear_held());
    r.release(clear);
    assert_eq!(r.framed.text(), "alpha beta");

    assert_eq!(r.press(clear, Button::Left).0, FieldOutcome::Focus);
    assert!(r.framed.clear_held());
    assert!(!r.input.is_dragging());
    assert_eq!(r.release(outside), FieldOutcome::Redraw);
    assert!(!r.framed.clear_held());
    assert_eq!(r.framed.text(), "alpha beta");

    assert_eq!(r.press(clear, Button::Left).0, FieldOutcome::Focus);
    assert_eq!(r.release(clear), FieldOutcome::Edited);
    assert!(r.framed.is_empty());
    assert!(!r.framed.clear_held());
}

#[test]
fn an_open_edit_menu_gets_the_press_before_the_clear_button() {
    let mut r = Rig::new();
    let clear = r.clear_at();
    assert_eq!(
        r.press((FIELD.x + 3.0, FIELD.cy()), Button::Right).0,
        FieldOutcome::Focus
    );
    assert!(r.input.menu_open());
    let mut bmp = Bitmap::new(440, 300);
    let window = Rect::new(0.0, 0.0, 440.0, 300.0);
    r.input
        .draw_menu(&mut Painter::new(&mut bmp, &mut r.gfx, 1.0), &LIGHT, window);
    assert!(
        !r.input
            .menu()
            .unwrap()
            .menu(0)
            .unwrap()
            .rect()
            .contains(clear.0, clear.1)
    );
    let outcome = r.press(clear, Button::Left).0;
    assert!(outcome.taken());
    assert_ne!(outcome, FieldOutcome::Focus);
    assert!(!r.input.menu_open());
    assert!(!r.framed.clear_held());
    assert_eq!(r.release(clear), FieldOutcome::Unused);
    assert_eq!(r.framed.text(), "alpha beta");
}

#[test]
fn press_lost_and_focus_loss_cancel_a_clear_and_request_redraw_without_taking_the_event() {
    for event in [
        Event::PressLost {
            button: Button::Left,
        },
        Event::Focus(false),
    ] {
        let mut r = Rig::new();
        let clear = r.clear_at();
        r.press(clear, Button::Left);
        assert_eq!(r.send(event), (FieldOutcome::Unused, true));
        assert!(!r.framed.clear_held());
        assert_eq!(r.release(clear), FieldOutcome::Unused);
        assert_eq!(r.framed.text(), "alpha beta");
    }
}

#[test]
fn escape_closes_the_menu_first_and_clears_only_once_when_enabled() {
    let mut r = Rig::new();
    assert_eq!(r.escape(false), FieldOutcome::Unused);
    r.framed.set_escape_clears(true);
    r.press((FIELD.x + 3.0, FIELD.cy()), Button::Right);
    assert!(r.input.menu_open());
    assert!(r.escape(false).taken());
    assert!(!r.input.menu_open());
    assert_eq!(r.framed.text(), "alpha beta");
    assert_eq!(r.escape(true), FieldOutcome::Unused);
    assert_eq!(r.escape(false), FieldOutcome::Edited);
    assert!(r.framed.is_empty());
    assert_eq!(r.escape(false), FieldOutcome::Unused);
}

#[test]
fn a_right_press_drops_a_held_clear_whether_or_not_it_opens_a_menu() {
    let mut r = Rig::new();
    let clear = r.clear_at();
    r.press(clear, Button::Left);
    assert_eq!(
        r.press((FIELD.right() + 40.0, FIELD.cy()), Button::Right),
        (FieldOutcome::Unused, true)
    );
    assert_eq!(r.release(clear), FieldOutcome::Unused);

    r.press(clear, Button::Left);
    assert_eq!(
        r.press((FIELD.x + 3.0, FIELD.cy()), Button::Right),
        (FieldOutcome::Focus, true)
    );
    assert!(r.input.menu_open());
    assert!(!r.framed.clear_held());
    assert_eq!(r.release(clear), FieldOutcome::Taken);
    assert_eq!(r.framed.text(), "alpha beta");
}

/// The window the damage tests place the edit menu in.
const WINDOW: Rect = Rect::new(0.0, 0.0, 440.0, 300.0);

impl Rig {
    /// One event as `FramedField::on_event` routes it, and the damage it would ask for.
    fn damage(&mut self, event: Event) -> (FieldOutcome, Damage) {
        let before = self.input.edit_menu_bounds();
        let (outcome, redraw) = self.send(event);
        let damage = self
            .framed
            .damage(&self.input, FIELD, before, redraw || outcome.redraw());
        (outcome, damage)
    }

    fn place_menu(&mut self) -> Rect {
        let mut bmp = Bitmap::new(WINDOW.w as u32, WINDOW.h as u32);
        self.input.draw_menu(
            &mut Painter::new(&mut bmp, &mut self.gfx, 1.0),
            &LIGHT,
            WINDOW,
        );
        self.input.edit_menu_bounds().expect("placed")
    }

    fn key(&mut self, name: KeyName) -> (FieldOutcome, Damage) {
        self.damage(Event::Key(KeyPress {
            name: Some(name),
            mods: Mods::default(),
            text: None,
            repeat: false,
        }))
    }
}

/// The field alone: the box, with no menu before or after.
fn field_only(r: Rect) -> Damage {
    Damage::Rects([Some(r), None, None])
}

#[test]
fn a_keystroke_damages_the_field_box_and_nothing_else() {
    let mut r = Rig::new();
    assert_eq!(
        r.damage(Event::Text("x".into())),
        (FieldOutcome::Edited, field_only(FIELD))
    );
    assert_eq!(r.framed.text(), "alpha betax");
    assert_eq!(
        r.key(KeyName::Backspace),
        (FieldOutcome::Edited, field_only(FIELD))
    );
}

#[test]
fn a_caret_move_damages_the_field_box_and_its_error_band() {
    let mut r = Rig::new();
    assert_eq!(
        r.key(KeyName::Left),
        (FieldOutcome::Redraw, field_only(FIELD))
    );
    r.framed.set_error("Not found");
    let with_band = Rect::new(FIELD.x, FIELD.y, FIELD.w, FIELD.h + ERROR_H);
    assert_eq!(r.framed.damage_rect(FIELD), Some(with_band));
    assert_eq!(
        r.key(KeyName::Home),
        (FieldOutcome::Redraw, field_only(with_band))
    );
}

#[test]
fn an_event_that_changes_nothing_damages_nothing() {
    let mut r = Rig::new();
    let far = Event::PointerMove {
        x: FIELD.right() + 60.0,
        y: FIELD.bottom() + 60.0,
    };
    assert_eq!(r.damage(far), (FieldOutcome::Unused, Damage::Nothing));
    assert_eq!(
        r.key(KeyName::Enter),
        (FieldOutcome::Unused, Damage::Nothing)
    );
}

#[test]
fn opening_the_edit_menu_asks_for_the_whole_window_once_until_it_is_placed() {
    let mut r = Rig::new();
    let (outcome, damage) = r.damage(Event::Press {
        x: FIELD.x + 3.0,
        y: FIELD.cy(),
        button: Button::Right,
        clicks: 1,
    });
    assert_eq!((outcome, damage), (FieldOutcome::Focus, Damage::All));
    let menu = r.place_menu();
    // Once it is placed, a key that moves its highlight damages the field and the menu where
    // it is, not the window.
    assert_eq!(
        r.key(KeyName::Down),
        (
            FieldOutcome::Redraw,
            Damage::Rects([Some(FIELD), Some(menu), Some(menu)])
        )
    );
}

#[test]
fn closing_the_edit_menu_damages_the_field_and_where_the_menu_was() {
    for close in [
        Event::Key(KeyPress {
            name: Some(KeyName::Escape),
            mods: Mods::default(),
            text: None,
            repeat: false,
        }),
        Event::Focus(false),
        Event::Press {
            x: WINDOW.right() - 2.0,
            y: WINDOW.bottom() - 2.0,
            button: Button::Left,
            clicks: 1,
        },
    ] {
        let mut r = Rig::new();
        r.press((FIELD.x + 3.0, FIELD.cy()), Button::Right);
        let menu = r.place_menu();
        let (_, damage) = r.damage(close.clone());
        assert!(!r.input.menu_open(), "{close:?}");
        assert_eq!(
            damage,
            Damage::Rects([Some(FIELD), Some(menu), None]),
            "{close:?}"
        );
    }
}
