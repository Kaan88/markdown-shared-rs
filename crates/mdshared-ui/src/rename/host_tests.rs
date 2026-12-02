//! The host route with synthetic events and a clock moved by hand: what `Rename::event`
//! does before it touches the window.

use super::*;
use crate::anim::{Clock, ManualClock};
use crate::host::{Button, Event, KeyPress};

const VIEW: Rect = Rect::new(10.0, 40.0, 200.0, 120.0);
const FRAME: Rect = Rect::new(10.0, 64.0, 200.0, 24.0);
const INSIDE: (f32, f32) = (100.0, 76.0);
const OUTSIDE: (f32, f32) = (250.0, 20.0);

struct Rig {
    rename: Rename,
    gfx: Gfx,
    clock: ManualClock,
    managed: bool,
    frame: Rect,
}

impl Rig {
    fn new(name: &str, managed: bool) -> Rig {
        Rig {
            rename: Rename::new(name, Select::Stem)
                .platform(Platform::Windows)
                .timing(Duration::from_millis(500), (2.0, 3.0)),
            gfx: Gfx::new(),
            clock: ManualClock::new(),
            managed,
            frame: FRAME,
        }
    }

    fn send(&mut self, event: Event) -> (Outcome, bool) {
        let place = Place::new(self.frame, VIEW, 1.0);
        self.rename.route(
            &mut self.gfx,
            place,
            self.managed,
            Mods::default(),
            self.clock.now(),
            &event,
        )
    }

    fn key(&mut self, name: KeyName, text: Option<&str>, repeat: bool) -> Outcome {
        self.send(Event::Key(KeyPress {
            name: Some(name),
            mods: Mods::default(),
            text: text.map(str::to_owned),
            repeat,
        }))
        .0
    }

    fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            let out = self.key(KeyName::Char(c), Some(&c.to_string()), false);
            assert_eq!(out, Outcome::Edited);
        }
    }

    fn press(&mut self, (x, y): (f32, f32), button: Button) -> Outcome {
        self.send(Event::Press {
            x,
            y,
            button,
            clicks: 1,
        })
        .0
    }
}

#[test]
fn enter_commits_and_escape_cancels_through_the_host_route() {
    for managed in [false, true] {
        let mut r = Rig::new("notes.md", managed);
        r.type_text("plan");
        assert_eq!(r.key(KeyName::Enter, Some("\r"), false), Outcome::Commit);
        assert_eq!(r.rename.name(), "plan.md");
        assert_eq!(
            r.key(KeyName::Escape, Some("\u{1b}"), false),
            Outcome::Cancel
        );
        let mut same = Rig::new("notes.md", managed);
        assert_eq!(same.key(KeyName::Enter, None, false), Outcome::Cancel);
    }
}

#[test]
fn a_refused_name_stays_open_with_its_reason_through_the_host_route() {
    let mut r = Rig::new("notes.md", true);
    r.type_text("con");
    assert_eq!(
        r.key(KeyName::Enter, None, false),
        Outcome::Refused(Refusal::Reserved)
    );
    assert_eq!(r.rename.reason(), Some("This name is reserved by Windows."));
    r.type_text("s");
    assert_eq!(r.rename.reason(), None);
    assert_eq!(r.key(KeyName::Enter, None, false), Outcome::Commit);
}

#[test]
fn a_repeated_enter_or_escape_held_from_before_does_nothing() {
    let mut r = Rig::new("notes.md", true);
    r.type_text("plan");
    assert_eq!(r.key(KeyName::Enter, None, true), Outcome::Taken);
    assert_eq!(r.key(KeyName::Escape, None, true), Outcome::Taken);
    assert_eq!(r.rename.name(), "plan.md");
    // Other keys repeat as they do in any field.
    assert_eq!(r.key(KeyName::Backspace, None, true), Outcome::Edited);
}

#[test]
fn presses_of_every_button_outside_the_field_cancel_and_on_it_do_not() {
    for button in [Button::Left, Button::Right, Button::Middle] {
        let mut r = Rig::new("notes.md", true);
        r.type_text("plan");
        let on = r.press(INSIDE, button);
        assert!(on.taken() && !on.ended(), "{button:?}: {on:?}");
        r.send(Event::Release {
            x: INSIDE.0,
            y: INSIDE.1,
            button,
        });
        if button == Button::Right {
            assert!(r.rename.menu_open());
            // Outside with the menu open: only the menu closes.
            assert_eq!(r.press(OUTSIDE, Button::Left), Outcome::Redraw);
            assert!(!r.rename.menu_open());
        }
        assert_eq!(r.press(OUTSIDE, button), Outcome::Cancel, "{button:?}");
    }
    let mut r = Rig::new("notes.md", true);
    r.rename = Rename::new("notes.md", Select::Stem).outside(Outside::Commit);
    r.type_text("plan");
    assert_eq!(r.press(OUTSIDE, Button::Left), Outcome::Commit);
    assert_eq!(
        r.press((f32::NAN, 0.0), Button::Left),
        Outcome::Unused,
        "a press that is nowhere"
    );
}

#[test]
fn losing_the_focus_or_the_press_or_changing_scale_does_not_end_the_rename() {
    for managed in [false, true] {
        let mut r = Rig::new("notes.md", managed);
        r.type_text("plan");
        for event in [
            Event::Focus(false),
            Event::PressLost {
                button: Button::Left,
            },
            Event::Scale(1.5),
            Event::Focus(true),
            Event::PointerLeave,
        ] {
            assert_eq!(r.send(event.clone()), (Outcome::Unused, false), "{event:?}");
        }
        // With the edit menu open, the lost focus closes the menu and asks for a redraw.
        r.press(INSIDE, Button::Right);
        assert!(r.rename.menu_open());
        assert_eq!(r.send(Event::Focus(false)), (Outcome::Unused, true));
        assert!(!r.rename.menu_open());
        // A drag under way ends without a release.
        r.press((FRAME.x + 1.0, FRAME.cy()), Button::Left);
        r.send(Event::Focus(false));
        let moved = r.send(Event::PointerMove {
            x: FRAME.right() - 1.0,
            y: FRAME.cy(),
        });
        assert_eq!(moved.0, Outcome::Unused);
        assert_eq!(r.rename.name(), "plan.md");
        assert_eq!(r.key(KeyName::Enter, None, false), Outcome::Commit);
    }
}

#[test]
fn an_input_method_composes_and_commits_into_the_field_through_the_host_route() {
    for managed in [false, true] {
        let mut r = Rig::new("notes.md", managed);
        let pre = Preedit::new("にほん".into(), Some((9, 9)));
        assert_eq!(r.send(Event::Preedit(pre)).0, Outcome::Redraw);
        assert!(r.rename.field().preedit().is_some());
        // Composing: Enter is the input method's, Escape drops the composition only.
        assert_eq!(r.key(KeyName::Enter, None, false), Outcome::Taken);
        assert_eq!(r.send(Event::Text("日本".into())).0, Outcome::Edited);
        assert_eq!(r.rename.name(), "日本.md");
        assert!(r.rename.field().preedit().is_none());
        r.send(Event::Preedit(Preedit::new("か".into(), None)));
        assert_eq!(r.key(KeyName::Escape, None, false), Outcome::Redraw);
        assert!(r.rename.field().preedit().is_none());
        assert_eq!(r.rename.name(), "日本.md");
        assert_eq!(r.key(KeyName::Enter, None, false), Outcome::Commit);
    }
}

#[test]
fn a_blurred_window_keeps_the_composition_and_a_stopped_input_method_drops_it() {
    let mut r = Rig::new("notes.md", true);
    r.send(Event::Preedit(Preedit::new("か".into(), None)));
    r.send(Event::Focus(false));
    assert!(r.rename.field().preedit().is_some());
    // A late commit still reaches the field.
    assert_eq!(r.send(Event::Text("か".into())).0, Outcome::Edited);
    assert_eq!(r.rename.name(), "か.md");
    r.send(Event::Preedit(Preedit::new("き".into(), None)));
    let (out, redraw) = r.send(Event::ImeDisabled);
    assert_eq!((out, redraw), (Outcome::Unused, true));
    assert!(r.rename.field().preedit().is_none());
}

#[test]
fn text_typed_by_a_key_without_a_name_reaches_the_field_when_the_host_manages_input() {
    let mut r = Rig::new("notes.md", true);
    let out = r.send(Event::Key(KeyPress {
        name: None,
        mods: Mods::default(),
        text: Some("🙂".into()),
        repeat: false,
    }));
    assert_eq!(out.0, Outcome::Edited);
    assert_eq!(r.rename.name(), "🙂.md");
}

#[test]
fn the_field_follows_a_moved_frame_through_the_host_route() {
    let mut r = Rig::new("notes.md", true);
    r.type_text("plan");
    assert_eq!(r.press(INSIDE, Button::Left), Outcome::Redraw);
    r.send(Event::Release {
        x: INSIDE.0,
        y: INSIDE.1,
        button: Button::Left,
    });
    // The list scrolled by two rows: the field is where its row is now.
    r.frame = Rect::new(FRAME.x, FRAME.y + 48.0, FRAME.w, FRAME.h);
    let now_inside = (INSIDE.0, INSIDE.1 + 48.0);
    assert_eq!(r.press(now_inside, Button::Left), Outcome::Redraw);
    r.send(Event::Release {
        x: now_inside.0,
        y: now_inside.1,
        button: Button::Left,
    });
    assert_eq!(r.press(INSIDE, Button::Left), Outcome::Cancel);
    // Scrolled out of the view: still open, the keyboard still its own.
    r.frame = Rect::new(FRAME.x, VIEW.y - 60.0, FRAME.w, FRAME.h);
    r.type_text("s");
    assert_eq!(r.key(KeyName::Enter, None, false), Outcome::Commit);
    let hidden = (r.frame.cx(), r.frame.cy());
    assert_eq!(r.press(hidden, Button::Left), Outcome::Cancel);
}

#[test]
fn the_wheel_and_the_keys_the_field_does_not_use_come_back_for_the_application() {
    let mut r = Rig::new("notes.md", true);
    let wheel = Event::Wheel {
        dx: 0.0,
        dy: 40.0,
        precise: false,
    };
    assert_eq!(r.send(wheel).0, Outcome::Unused);
    assert_eq!(r.key(KeyName::Tab, Some("\t"), false), Outcome::Unused);
    assert_eq!(r.key(KeyName::F(5), None, false), Outcome::Unused);
    assert_eq!(r.key(KeyName::Down, None, false), Outcome::Taken);
    assert_eq!(r.send(Event::CloseRequested).0, Outcome::Unused);
}

#[test]
fn the_menu_key_opens_the_rename_fields_edit_menu_through_the_host_route() {
    for managed in [false, true] {
        let mut r = Rig::new("notes.md", managed);
        let (out, redraw) = r.send(Event::MenuKey {
            mods: Mods::default(),
            repeat: false,
        });
        assert!(out.taken() || redraw, "{out:?}");
        assert!(r.rename.menu_open());
        assert_eq!(r.rename.name(), "notes.md");
    }
}
