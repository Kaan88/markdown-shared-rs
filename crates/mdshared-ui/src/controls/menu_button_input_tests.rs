//! Tests of [`MenuButton::input_event`]'s routing: synthetic host events through
//! [`MenuButton::route`], the same path `input_event` takes without a window.

use super::*;
use crate::controls::button::{self, Kind};
use crate::controls::menu_button::draw;
use crate::gfx::{Gfx, Painter};
use crate::host::KeyPress;
use crate::keys::Mods;
use crate::menu::Item;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const R: Rect = Rect::new(40.0, 30.0, 140.0, button::HEIGHT);
const AREA: Rect = Rect::new(0.0, 0.0, 500.0, 400.0);
const OFF: (f32, f32) = (450.0, 380.0);

fn items() -> Menu<&'static str> {
    Menu::new(
        vec![
            Item::new("name", "Name"),
            Item::new("size", "Size"),
            Item::new("date", "Date"),
        ],
        0.0,
        0.0,
        false,
    )
}

fn place(menu: &mut Option<Menu<&'static str>>) {
    if let Some(m) = menu {
        let mut bmp = Bitmap::new(500, 400);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        m.draw_in(&mut p, &LIGHT, AREA);
    }
}

struct Rig {
    b: MenuButton,
    menu: Option<Menu<&'static str>>,
    built: u32,
}

impl Rig {
    fn new() -> Rig {
        Rig {
            b: MenuButton::new("Sort by", Kind::Secondary),
            menu: None,
            built: 0,
        }
    }

    fn send(&mut self, focused: bool, e: Event) -> (InputOutcome<&'static str>, bool) {
        let built = &mut self.built;
        let out = self.b.route(
            R,
            &mut self.menu,
            || {
                *built += 1;
                items()
            },
            focused,
            &e,
        );
        place(&mut self.menu);
        out
    }

    fn press(&mut self, (x, y): (f32, f32)) -> InputOutcome<&'static str> {
        self.send(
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

    fn release(&mut self, (x, y): (f32, f32)) -> InputOutcome<&'static str> {
        self.send(
            false,
            Event::Release {
                x,
                y,
                button: Button::Left,
            },
        )
        .0
    }

    fn key(&mut self, name: KeyName, mods: Mods, repeat: bool) -> InputOutcome<&'static str> {
        self.send(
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

    fn row(&self, i: usize) -> (f32, f32) {
        let r = self.menu.as_ref().unwrap().row_rect(i);
        (r.cx(), r.cy())
    }

    fn open(&mut self) {
        assert_eq!(self.press((R.cx(), R.cy())), InputOutcome::Focus);
        assert_eq!(self.release((R.cx(), R.cy())), InputOutcome::Redraw);
        assert!(self.menu.is_some());
    }
}

#[test]
fn a_click_asks_for_focus_then_opens_the_menu_under_the_button_built_once() {
    let mut rig = Rig::new();
    rig.open();
    assert_eq!(rig.built, 1);
    let r = rig.menu.as_ref().unwrap().rect();
    assert!(r.y >= R.bottom() && r.x == R.x);
    // A release off the button opens nothing.
    let mut rig = Rig::new();
    rig.press((R.cx(), R.cy()));
    assert_eq!(rig.release(OFF), InputOutcome::Redraw);
    assert!(rig.menu.is_none() && rig.built == 0);
}

#[test]
fn a_click_on_an_item_reports_it_once_and_closes_the_menu() {
    let mut rig = Rig::new();
    rig.open();
    let at = rig.row(1);
    assert_eq!(rig.press(at), InputOutcome::Redraw);
    let out = rig.release(at);
    assert_eq!(out, InputOutcome::Chosen("size"));
    assert!(out.taken() && out.redraw());
    assert!(rig.menu.is_none());
    assert_eq!(rig.release(at), InputOutcome::Unused);
}

#[test]
fn a_press_on_one_row_and_release_on_another_chooses_nothing() {
    let mut rig = Rig::new();
    rig.open();
    let (a, b) = (rig.row(0), rig.row(2));
    rig.press(a);
    // The highlight moved to the row under the release, so a frame is due: Redraw, not Taken.
    assert_eq!(rig.release(b), InputOutcome::Redraw);
    assert!(rig.menu.is_some());
    assert_eq!(rig.menu.as_ref().unwrap().hover, Some(2));
}

#[test]
fn a_press_outside_or_on_the_button_closes_and_is_taken_so_it_does_not_reopen() {
    for at in [OFF, (R.cx(), R.cy())] {
        let mut rig = Rig::new();
        rig.open();
        let out = rig.press(at);
        assert_eq!(out, InputOutcome::Redraw);
        assert!(out.taken() && rig.menu.is_none());
        assert_eq!(rig.release(at), InputOutcome::Unused);
        assert!(rig.menu.is_none());
    }
    let mut rig = Rig::new();
    assert_eq!(rig.press(OFF), InputOutcome::Unused);
}

#[test]
fn keys_open_it_and_the_arrows_and_enter_choose_and_escape_closes() {
    let none = Mods::default();
    for name in [KeyName::Enter, KeyName::Space, KeyName::Down] {
        let mut rig = Rig::new();
        assert_eq!(rig.key(name, none, false), InputOutcome::Redraw);
        assert!(rig.menu.is_some());
        rig.key(KeyName::Down, none, false);
        rig.key(KeyName::Down, none, false);
        assert_eq!(
            rig.key(KeyName::Enter, none, false),
            InputOutcome::Chosen("size")
        );
        assert!(rig.menu.is_none());
    }
    let mut rig = Rig::new();
    rig.key(KeyName::Down, none, false);
    assert_eq!(rig.key(KeyName::End, none, false), InputOutcome::Redraw);
    assert_eq!(
        rig.key(KeyName::Space, none, false),
        InputOutcome::Chosen("date")
    );
    rig.key(KeyName::Down, none, false);
    assert_eq!(rig.key(KeyName::Home, none, false), InputOutcome::Redraw);
    assert_eq!(rig.key(KeyName::Up, none, false), InputOutcome::Redraw);
    assert_eq!(rig.key(KeyName::Escape, none, false), InputOutcome::Redraw);
    assert!(rig.menu.is_none());
}

#[test]
fn a_held_key_does_not_open_or_choose_again_and_other_keys_are_not_ours() {
    let none = Mods::default();
    let mut rig = Rig::new();
    assert_eq!(rig.key(KeyName::Enter, none, true), InputOutcome::Taken);
    assert!(rig.menu.is_none());
    assert_eq!(
        rig.key(KeyName::Char('x'), none, false),
        InputOutcome::Unused
    );
    assert_eq!(
        rig.key(KeyName::Enter, Mods { ctrl: true, ..none }, false),
        InputOutcome::Unused
    );
    rig.key(KeyName::Enter, none, false);
    rig.key(KeyName::Down, none, false);
    assert_eq!(rig.key(KeyName::Enter, none, true), InputOutcome::Taken);
    assert!(rig.menu.is_some());
    assert_eq!(
        rig.key(KeyName::Char('x'), none, false),
        InputOutcome::Taken
    );
    // Not focused: closed keys are not ours, an open menu still takes them.
    let ev = Event::Key(KeyPress {
        name: Some(KeyName::Escape),
        mods: none,
        text: None,
        repeat: false,
    });
    assert_eq!(rig.send(false, ev).0, InputOutcome::Redraw);
    let down = Event::Key(KeyPress {
        name: Some(KeyName::Down),
        mods: none,
        text: None,
        repeat: false,
    });
    assert_eq!(rig.send(false, down).0, InputOutcome::Unused);
}

#[test]
fn focus_lost_closes_the_menu_and_a_lost_press_leaves_it_open() {
    let mut rig = Rig::new();
    rig.open();
    assert_eq!(
        rig.send(true, Event::Focus(false)),
        (InputOutcome::Unused, true)
    );
    assert!(rig.menu.is_none());
    rig.press((R.cx(), R.cy()));
    let lost = Event::PressLost {
        button: Button::Left,
    };
    assert_eq!(rig.send(true, lost.clone()), (InputOutcome::Unused, true));
    assert_eq!(rig.release((R.cx(), R.cy())), InputOutcome::Unused);
    assert!(rig.menu.is_none());
    rig.open();
    let at = rig.row(2);
    rig.press(at);
    assert_eq!(rig.send(true, lost.clone()), (InputOutcome::Unused, true));
    assert_eq!(rig.release(at), InputOutcome::Taken);
    assert!(rig.menu.is_some());
    assert_eq!(rig.send(true, lost), (InputOutcome::Unused, false));
}

#[test]
fn the_pointer_and_the_wheel_over_the_open_menu_are_taken() {
    let mut rig = Rig::new();
    let mv = |(x, y)| Event::PointerMove { x, y };
    let wheel = |dy| Event::Wheel {
        dx: 0.0,
        dy,
        precise: false,
    };
    assert_eq!(rig.send(true, mv(OFF)).0, InputOutcome::Unused);
    assert_eq!(rig.send(true, wheel(-48.0)).0, InputOutcome::Unused);
    rig.open();
    let at = rig.row(1);
    assert_eq!(rig.send(true, mv(at)).0, InputOutcome::Redraw);
    assert_eq!(rig.send(true, mv(at)).0, InputOutcome::Taken);
    assert_eq!(rig.send(true, mv(OFF)).0, InputOutcome::Redraw);
    assert_eq!(rig.send(true, mv(OFF)).0, InputOutcome::Unused);
    // Three rows fit: the wheel is the menu's but moves nothing.
    assert_eq!(rig.send(true, wheel(-48.0)).0, InputOutcome::Taken);
    assert_eq!(rig.send(true, wheel(f32::NAN)).0, InputOutcome::Taken);
}

#[test]
fn the_wheel_scrolls_a_menu_taller_than_its_room() {
    let mut rig = Rig::new();
    let big = Menu::new(
        (0..60)
            .map(|i| Item::new("row", format!("Item {i}")))
            .collect(),
        0.0,
        0.0,
        false,
    );
    rig.menu = Some(menu_under(big, R));
    place(&mut rig.menu);
    let wheel = |dy| Event::Wheel {
        dx: 0.0,
        dy,
        precise: false,
    };
    assert_eq!(rig.send(true, wheel(-48.0)).0, InputOutcome::Redraw);
    assert_eq!(rig.menu.as_ref().unwrap().scroll(), 48.0);
}

#[test]
fn an_item_that_keeps_the_menu_open_is_reported_and_the_menu_stays() {
    let mut rig = Rig::new();
    rig.menu = Some(menu_under(
        Menu::new_marked(
            [Item::new("bold", "Bold").multi_check(false)],
            0.0,
            0.0,
            false,
        ),
        R,
    ));
    place(&mut rig.menu);
    let at = rig.row(0);
    rig.press(at);
    assert_eq!(rig.release(at), InputOutcome::Chosen("bold"));
    assert!(rig.menu.is_some());
}

#[test]
fn other_buttons_and_nonsense_are_handled_without_panic() {
    let mut rig = Rig::new();
    let right = Event::Press {
        x: R.cx(),
        y: R.cy(),
        button: Button::Right,
        clicks: 1,
    };
    assert_eq!(rig.send(true, right.clone()).0, InputOutcome::Unused);
    rig.open();
    assert_eq!(rig.send(true, right).0, InputOutcome::Redraw);
    assert!(rig.menu.is_none());
    let nan = Event::Press {
        x: f32::NAN,
        y: f32::NAN,
        button: Button::Left,
        clicks: 1,
    };
    assert_eq!(rig.send(true, nan).0, InputOutcome::Unused);
    rig.open();
    for e in [
        Event::PointerMove {
            x: f32::INFINITY,
            y: f32::NAN,
        },
        Event::Release {
            x: f32::NAN,
            y: 0.0,
            button: Button::Left,
        },
        Event::Text("x".into()),
        Event::Scale(0.0),
    ] {
        let (out, _) = rig.send(true, e);
        assert!(matches!(
            out,
            InputOutcome::Unused | InputOutcome::Taken | InputOutcome::Redraw
        ));
    }
    // An empty menu opens and chooses nothing.
    let mut b = MenuButton::default();
    let mut menu: Option<Menu<u8>> = None;
    let enter = Event::Key(KeyPress {
        name: Some(KeyName::Enter),
        mods: Mods::default(),
        text: None,
        repeat: false,
    });
    let empty = || Menu::new(Vec::<Item<u8>>::new(), 0.0, 0.0, false);
    assert_eq!(
        b.route(R, &mut menu, empty, true, &enter).0,
        InputOutcome::Redraw
    );
    assert_eq!(
        b.route(R, &mut menu, empty, true, &enter).0,
        InputOutcome::Taken
    );
}

#[test]
fn a_press_under_way_is_not_part_of_what_a_menu_button_is() {
    let mut a = MenuButton::new("Sort by", Kind::Secondary);
    let b = a.clone();
    a.held = true;
    assert_eq!(a, b);
    assert_ne!(a, MenuButton::new("Group by", Kind::Secondary));
}

#[test]
fn the_focused_look_draws_the_ring_outside_the_button() {
    for pal in [&LIGHT, &DARK] {
        let draw_with = |focused: bool| {
            let mut bmp = Bitmap::new(240, 90);
            let mut gfx = Gfx::new();
            {
                let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
                p.fill(Rect::new(0.0, 0.0, 240.0, 90.0), pal.page);
                let look = button::Look {
                    focused,
                    ..button::Look::default()
                };
                draw(&mut p, pal, R, "Sort by", Kind::Secondary, look);
            }
            bmp
        };
        let mut want = Bitmap::new(240, 90);
        let mut gfx = Gfx::new();
        {
            let mut p = Painter::new(&mut want, &mut gfx, 1.0);
            p.fill(Rect::new(0.0, 0.0, 240.0, 90.0), pal.page);
            crate::focus::draw_ring(&mut p, pal, R, button::RADIUS);
            draw(
                &mut p,
                pal,
                R,
                "Sort by",
                Kind::Secondary,
                button::Look::default(),
            );
        }
        assert_eq!(draw_with(true).pixels, want.pixels);
        assert_ne!(draw_with(true).pixels, draw_with(false).pixels);
    }
}

#[cfg(feature = "a11y")]
#[test]
fn the_accessibility_node_expands_with_the_menu() {
    use crate::a11y::menu_button;
    use accesskit::HasPopup;
    let mut rig = Rig::new();
    let node = |rig: &Rig| menu_button("Sort by", "SortMenu", R, rig.menu.is_some(), false);
    assert_eq!(node(&rig).is_expanded(), Some(false));
    rig.open();
    let n = node(&rig);
    assert_eq!(
        (n.is_expanded(), n.has_popup()),
        (Some(true), Some(HasPopup::Menu))
    );
    rig.key(KeyName::Escape, Mods::default(), false);
    assert_eq!(node(&rig).is_expanded(), Some(false));
}

#[test]
fn an_open_menu_takes_the_menu_key_and_text_and_a_closed_one_does_not() {
    let mut rig = Rig::new();
    let events = [
        Event::MenuKey {
            mods: Mods::default(),
            repeat: false,
        },
        Event::Text("a".into()),
        Event::Preedit(None),
    ];
    for e in &events {
        assert_eq!(rig.send(true, e.clone()).0, InputOutcome::Unused);
    }
    rig.open();
    for e in &events {
        assert_eq!(rig.send(true, e.clone()).0, InputOutcome::Taken);
    }
    assert!(rig.menu.is_some());
}

#[test]
fn a_held_down_moves_the_highlight_on_and_a_held_choice_key_does_not_choose() {
    let none = Mods::default();
    let mut rig = Rig::new();
    rig.key(KeyName::Enter, none, false);
    assert!(rig.menu.is_some());
    let lit = |rig: &Rig| rig.menu.as_ref().unwrap().hover;
    assert_eq!(rig.key(KeyName::Down, none, false), InputOutcome::Redraw);
    let first = lit(&rig);
    assert_eq!(rig.key(KeyName::Down, none, true), InputOutcome::Redraw);
    assert_ne!(lit(&rig), first, "the repeat moved on");
    assert_eq!(rig.key(KeyName::Up, none, true), InputOutcome::Redraw);
    assert_eq!(lit(&rig), first);
    assert_eq!(rig.key(KeyName::Enter, none, true), InputOutcome::Taken);
    assert!(rig.menu.is_some());
}

#[test]
fn a_press_held_on_the_button_does_not_reopen_the_menu_the_keys_opened_and_closed() {
    let none = Mods::default();
    let mut rig = Rig::new();
    let c = (R.cx(), R.cy());
    assert_eq!(rig.press(c), InputOutcome::Focus);
    rig.key(KeyName::Enter, none, false);
    assert!(rig.menu.is_some());
    rig.key(KeyName::Escape, none, false);
    assert!(rig.menu.is_none());
    rig.release(c);
    assert!(
        rig.menu.is_none(),
        "the click was given up when the keys opened it"
    );
}

#[test]
fn a_scale_change_keeps_the_held_press_so_the_application_lets_it_go_by_hand() {
    // The router handles `Focus(false)` and `PressLost`, not `Scale`: the application lets the
    // button go by hand on a change of scale.
    let mut rig = Rig::new();
    rig.press((R.cx(), R.cy()));
    assert_eq!(
        rig.send(true, Event::Scale(1.5)),
        (InputOutcome::Unused, false)
    );
    let lost = Event::PressLost {
        button: Button::Left,
    };
    assert_eq!(
        rig.send(true, lost),
        (InputOutcome::Unused, true),
        "the press was still held after the scale change"
    );
}
