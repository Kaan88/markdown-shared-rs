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
