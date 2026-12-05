//! The host's route without a window: events in, outcomes and the redraw flag out.

use super::hosted::Damage;
use super::test_util::{Rig, none};
use super::*;
use crate::gfx::Rect;
use crate::host::{Button, Event, KeyPress};
use crate::keys::KeyName;
use crate::textfield::Preedit;

#[path = "undo_host_tests.rs"]
mod undo;

fn route(r: &mut Rig, managed: bool, focused: bool, e: Event) -> (Outcome, bool) {
    let now = r.clock.later(10);
    r.a.route_for(managed, &mut r.gfx, r.area, focused, none(), now, &e)
}

fn key(name: Option<KeyName>, text: Option<&str>) -> Event {
    Event::Key(KeyPress {
        name,
        mods: none(),
        text: text.map(str::to_owned),
        repeat: false,
    })
}

#[test]
fn keys_and_text_reach_only_a_focused_area() {
    let mut r = Rig::new("");
    let a = key(Some(KeyName::Char('a')), Some("a"));
    assert_eq!(route(&mut r, false, false, a.clone()).0, Outcome::Unused);
    assert_eq!(route(&mut r, false, true, a).0, Outcome::Edited);
    // A key with text and no name (the emoji panel) types it.
    assert_eq!(
        route(&mut r, false, true, key(None, Some("😀"))).0,
        Outcome::Edited
    );
    assert_eq!(
        route(&mut r, false, true, key(None, Some("\u{1b}"))).0,
        Outcome::Unused
    );
    assert_eq!(
        route(&mut r, false, true, Event::Text("ç".into())).0,
        Outcome::Edited
    );
    assert_eq!(r.a.text(), "a😀ç");
    assert_eq!(
        route(&mut r, false, true, key(Some(KeyName::Enter), Some("\r"))).0,
        Outcome::Edited
    );
    assert_eq!(r.a.text(), "a😀ç\n");
}

#[test]
fn an_input_methods_composition_shows_commits_and_is_cleared_when_it_stops() {
    let mut r = Rig::new("ab");
    r.a.set_caret(1);
    let pre = Preedit::new("にほ".into(), Some((3, 3)));
    let (o, _) = route(&mut r, true, true, Event::Preedit(pre.clone()));
    assert_eq!(o, Outcome::Redraw);
    assert_eq!(r.a.preedit(), pre.as_ref());
    // Enter goes to the input method while it composes.
    assert_eq!(
        route(&mut r, true, true, key(Some(KeyName::Enter), None)).0,
        Outcome::Taken
    );
    assert_eq!(
        route(&mut r, true, true, Event::Text("日本".into())).0,
        Outcome::Edited
    );
    assert_eq!(r.a.text(), "a日本b");
    assert_eq!(r.a.preedit(), None);
    assert_eq!(r.caret(), 1 + "日本".len());
    // The input method stopping drops what it left.
    route(
        &mut r,
        true,
        true,
        Event::Preedit(Preedit::new("x".into(), None)),
    );
    let (o, redraw) = route(&mut r, true, true, Event::ImeDisabled);
    assert_eq!((o, redraw), (Outcome::Unused, true));
    assert_eq!(r.a.preedit(), None);
    // So does the area losing the keyboard, and the menu opening.
    route(
        &mut r,
        true,
        true,
        Event::Preedit(Preedit::new("y".into(), None)),
    );
    let (_, redraw) = route(&mut r, true, false, Event::PointerLeave);
    assert!(redraw && r.a.preedit().is_none());
    route(
        &mut r,
        true,
        true,
        Event::Preedit(Preedit::new("z".into(), None)),
    );
    let right = Event::Press {
        x: 5.0,
        y: 5.0,
        button: Button::Right,
        clicks: 1,
    };
    assert_eq!(route(&mut r, true, true, right).0, Outcome::Focus);
    assert!(r.a.menu_open() && r.a.preedit().is_none());
    // While the menu is open, text and preedits are swallowed.
    assert_eq!(
        route(&mut r, true, true, Event::Text("q".into())).0,
        Outcome::Taken
    );
    assert_eq!(r.a.text(), "a日本b");
}

#[test]
fn a_drag_through_events_selects_and_a_lost_press_ends_it() {
    let mut r = Rig::new("hello world, again");
    let press = Event::Press {
        x: 2.0,
        y: 8.0,
        button: Button::Left,
        clicks: 1,
    };
    assert_eq!(route(&mut r, false, false, press).0, Outcome::Focus);
    assert_eq!(
        route(&mut r, false, true, Event::PointerMove { x: 60.0, y: 8.0 }).0,
        Outcome::Redraw
    );
    assert!(r.a.has_selection());
    let (o, _) = route(
        &mut r,
        false,
        true,
        Event::PressLost {
            button: Button::Left,
        },
    );
    assert_eq!(o, Outcome::Unused, "the application still sees it");
    assert!(!r.a.is_dragging());
    let sel = r.a.selection();
    assert_eq!(
        route(&mut r, false, true, Event::PointerMove { x: 120.0, y: 8.0 }).0,
        Outcome::Unused
    );
    assert_eq!(r.a.selection(), sel, "no button is held any more");
    let release = Event::Release {
        x: 120.0,
        y: 8.0,
        button: Button::Left,
    };
    assert_eq!(route(&mut r, false, true, release).0, Outcome::Unused);
}

#[test]
fn the_wheel_scrolls_where_the_pointer_last_was() {
    let text = "line\n".repeat(100);
    let mut r = Rig::new(&text);
    let wheel = Event::Wheel {
        dx: 0.0,
        dy: -40.0,
        precise: false,
    };
    assert_eq!(
        route(&mut r, false, false, wheel.clone()).0,
        Outcome::Unused,
        "no pointer yet"
    );
    route(
        &mut r,
        false,
        false,
        Event::PointerMove { x: 20.0, y: 20.0 },
    );
    assert_eq!(
        route(&mut r, false, false, wheel.clone()).0,
        Outcome::Redraw
    );
    route(
        &mut r,
        false,
        false,
        Event::PointerMove { x: 900.0, y: 20.0 },
    );
    assert_eq!(route(&mut r, false, false, wheel).0, Outcome::Unused);
}

#[test]
fn a_focus_loss_closes_the_menu_and_asks_for_a_redraw() {
    let mut r = Rig::new("abc");
    let right = Event::Press {
        x: 5.0,
        y: 5.0,
        button: Button::Right,
        clicks: 1,
    };
    route(&mut r, false, true, right);
    assert!(r.a.menu_open());
    let (o, redraw) = r.a.route(
        &mut r.gfx,
        r.area,
        true,
        none(),
        r.clock.0,
        &Event::Focus(false),
    );
    assert_eq!((o, redraw), (Outcome::Unused, true));
    assert!(!r.a.menu_open());
}

#[test]
fn the_damage_is_the_area_and_the_menu_before_and_after() {
    let mut r = Rig::new("abc");
    let area = r.area.rect;
    assert_eq!(r.a.damage(area, None, false), Damage::Nothing);
    assert_eq!(
        r.a.damage(area, None, true),
        Damage::Rects([Some(area), None, None])
    );
    // An area of no size, or of nonsense, that changed asks for the whole window: a rectangle
    // like that names nothing to draw again.
    for odd in [
        Rect::default(),
        Rect::new(0.0, 0.0, f32::NAN, 10.0),
        Rect::new(f32::INFINITY, 0.0, 10.0, 10.0),
        Rect::new(0.0, 0.0, 10.0, -1.0),
    ] {
        assert_eq!(r.a.damage(odd, None, true), Damage::All);
        assert_eq!(r.a.damage(odd, None, false), Damage::Nothing);
    }
    r.a.key(
        &mut r.gfx,
        r.area,
        &KeyName::F(10),
        crate::keys::Mods {
            shift: true,
            ..none()
        },
        None,
    );
    assert_eq!(
        r.a.damage(area, None, true),
        Damage::All,
        "a menu not placed yet"
    );
    let mut bmp = mdshared_text::Bitmap::new(600, 400);
    {
        let mut p = crate::gfx::Painter::new(&mut bmp, &mut r.gfx, 1.0);
        r.a.draw_menu(
            &mut p,
            &crate::theme::LIGHT,
            Rect::new(0.0, 0.0, 600.0, 400.0),
        );
    }
    let placed = r.a.edit_menu_bounds().expect("placed when drawn");
    assert_eq!(
        r.a.damage(area, Some(placed), false),
        Damage::Nothing,
        "an unchanged menu is not drawn again"
    );
    r.a.close_menu();
    assert_eq!(
        r.a.damage(area, Some(placed), false),
        Damage::Rects([Some(area), Some(placed), None])
    );
}

#[test]
fn an_empty_commit_from_the_window_leaves_the_selection() {
    for managed in [false, true] {
        let mut r = Rig::new("hello world");
        r.a.select_range(0..5);
        let (o, _) = route(&mut r, managed, true, Event::Text(String::new()));
        assert_eq!(o, Outcome::Unused);
        assert_eq!(r.a.text(), "hello world");
        assert_eq!(r.a.selection(), 0..5);
    }
}

fn menu_key(repeat: bool) -> Event {
    Event::MenuKey {
        mods: none(),
        repeat,
    }
}

/// Chooses a configured command with C and returns a repeat of that same key.
fn held_menu_choice(r: &mut Rig, managed: bool) -> Event {
    r.a.set_caret(3);
    r.a.set_context_menu(Some(ContextMenu::new(vec![], vec![]).report_edit(
        MenuAction::Copy,
        20,
        Some(true),
    )));
    r.a.open_context_menu_at_with((50.0, 35.0), &mut r.clip);
    let name = Some(KeyName::Char('c'));
    assert_eq!(
        route(r, managed, true, key(name.clone(), Some("c"))).0,
        Outcome::AppMenu(20)
    );
    Event::Key(KeyPress {
        name,
        mods: none(),
        text: Some("c".into()),
        repeat: true,
    })
}

#[test]
fn only_a_fresh_nameless_key_releases_menu_choice_suppression() {
    for managed in [false, true] {
        let mut r = Rig::new("abc");
        let held = held_menu_choice(&mut r, managed);
        let nameless_repeat = Event::Key(KeyPress {
            name: None,
            mods: none(),
            text: None,
            repeat: true,
        });
        assert_eq!(
            route(&mut r, managed, true, nameless_repeat).0,
            Outcome::Unused
        );
        assert_eq!(route(&mut r, managed, true, held.clone()).0, Outcome::Taken);
        assert_eq!(
            route(&mut r, managed, true, key(None, None)).0,
            Outcome::Unused
        );
        assert_eq!(route(&mut r, managed, true, held).0, Outcome::Edited);
        assert_eq!(r.a.text(), "abcc");
    }
}

#[test]
fn only_a_fresh_menu_key_releases_menu_choice_suppression() {
    for managed in [false, true] {
        for repeat in [false, true] {
            let mut r = Rig::new("abc");
            let held = held_menu_choice(&mut r, managed);
            assert_eq!(
                route(&mut r, managed, true, menu_key(repeat)).0,
                Outcome::Redraw
            );
            assert!(r.a.menu_open());
            // Close by method so a fresh Escape or pointer input cannot mask the reset.
            r.a.close_menu();
            let expected = if repeat {
                Outcome::Taken
            } else {
                Outcome::Edited
            };
            assert_eq!(route(&mut r, managed, true, held).0, expected);
        }
    }
}

/// Draws the open edit menu once, so it is placed, and returns where.
fn placed_menu(r: &mut Rig) -> Rect {
    let mut bmp = mdshared_text::Bitmap::new(600, 400);
    {
        let mut p = crate::gfx::Painter::new(&mut bmp, &mut r.gfx, 1.0);
        r.a.draw_menu(
            &mut p,
            &crate::theme::LIGHT,
            Rect::new(0.0, 0.0, 600.0, 400.0),
        );
    }
    r.a.edit_menu_bounds().expect("placed when drawn")
}

#[test]
fn the_menu_key_opens_the_same_menu_in_the_same_place_as_shift_f10_and_only_when_focused() {
    for managed in [false, true] {
        let mut shifted = Rig::new(
            "abc
def",
        );
        shifted.a.set_caret(5);
        shifted.a.key(
            &mut shifted.gfx,
            shifted.area,
            &KeyName::F(10),
            crate::keys::Mods {
                shift: true,
                ..none()
            },
            None,
        );
        let want = placed_menu(&mut shifted);

        let mut r = Rig::new(
            "abc
def",
        );
        r.a.set_caret(5);
        assert_eq!(
            route(&mut r, managed, false, menu_key(false)).0,
            Outcome::Unused
        );
        assert!(!r.a.menu_open(), "an unfocused area ignores the key");
        assert_eq!(
            route(&mut r, managed, true, menu_key(false)).0,
            Outcome::Redraw
        );
        assert!(r.a.menu_open());
        assert_eq!(placed_menu(&mut r), want);
        assert_eq!(
            r.a.text(),
            "abc
def"
        );
        // With the menu open the key is one more key the menu takes, as Shift+F10 is: the
        // menu stays, and an auto-repeat does the same.
        for repeat in [false, true] {
            assert!(route(&mut r, managed, false, menu_key(repeat)).0.taken());
            assert!(r.a.menu_open());
        }
    }
}

#[test]
fn a_held_menu_key_repeats_as_a_held_shift_f10_does() {
    let mut a = Rig::new("abc");
    let mut b = Rig::new("abc");
    let shift = crate::keys::Mods {
        shift: true,
        ..none()
    };
    for _ in 0..3 {
        let x = route(&mut a, false, true, menu_key(true));
        let y = route(
            &mut b,
            false,
            true,
            Event::Key(KeyPress {
                name: Some(KeyName::F(10)),
                mods: shift,
                text: None,
                repeat: true,
            }),
        );
        assert_eq!(x, y);
        assert_eq!(a.a.menu_open(), b.a.menu_open());
    }
    assert!(a.a.menu_open());
}
