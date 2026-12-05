//! Headless host routing through the clipped text-area API.

use super::super::test_util::shift;
use super::*;
use crate::host::{Button, Event, KeyPress};
use crate::keys::KeyName;
use crate::menu::Item;
use crate::textfield::Preedit;

fn route(r: &mut Rig, input: InputArea, event: Event) -> (Outcome, bool) {
    let now = r.clock.later(1);
    r.a.route_in(&mut r.gfx, input, true, none(), now, &event)
}

fn move_event((x, y): (f32, f32)) -> Event {
    Event::PointerMove { x, y }
}

fn press_event((x, y): (f32, f32), button: Button) -> Event {
    Event::Press {
        x,
        y,
        button,
        clicks: 1,
    }
}

fn release_event((x, y): (f32, f32)) -> Event {
    Event::Release {
        x,
        y,
        button: Button::Left,
    }
}

#[test]
fn the_host_rechecks_the_last_pointer_against_the_current_pane() {
    for reverse in [false, true] {
        let mut r = Rig::new(&long_text());
        r.area = sized(160.0, 100.0);
        let visible = r.area.with_hit_clip(Rect::new(0.0, 0.0, 100.0, 70.0));
        let hidden = r.area.with_hit_clip(Rect::new(0.0, 55.0, 100.0, 40.0));
        let at = (55.0, 25.0);
        let turn = Event::Wheel {
            dx: 0.0,
            dy: -30.0,
            precise: false,
        };
        assert_eq!(route(&mut r, visible, move_event(at)).0, Outcome::Unused);
        let clips = [(visible, Outcome::Redraw), (hidden, Outcome::Unused)];
        for (input, expected) in if reverse { [clips[1], clips[0]] } else { clips } {
            let before = r.a.scroll;
            assert_eq!(route(&mut r, input, turn.clone()).0, expected);
            assert_eq!(r.a.scroll != before, expected == Outcome::Redraw);
        }
        assert_eq!(route(&mut r, visible, turn).0, Outcome::Redraw);
    }
}

#[test]
fn a_release_outside_and_a_lost_press_end_visible_edge_scrolling() {
    for stop in [
        None,
        Some(Event::Focus(false)),
        Some(Event::PressLost {
            button: Button::Left,
        }),
        Some(Event::Scale(1.5)),
    ] {
        let mut r = Rig::new(&long_text());
        r.area = sized(180.0, 130.0);
        let input = r.area.with_hit_clip(Rect::new(30.0, 20.0, 110.0, 66.0));
        assert_eq!(
            route(&mut r, input, press_event((42.0, 30.0), Button::Left)).0,
            Outcome::Focus
        );
        let anchor = r.a.caret().1;
        assert_eq!(
            route(&mut r, input, move_event((47.0, 106.0))).0,
            Outcome::Redraw
        );
        let before = r.a.scroll;
        assert!(
            r.a.deadline().is_some(),
            "the inner edge must start scrolling"
        );
        if let Some(event) = stop {
            assert_eq!(route(&mut r, input, event).0, Outcome::Unused);
        } else {
            let expected = hit(&mut r, (94.0, 86.0_f32.next_down()));
            assert_ne!(expected, r.caret());
            assert!(route(&mut r, input, release_event((94.0, 106.0))).0.taken());
            assert_eq!(r.a.caret(), (expected, anchor));
        }
        assert_eq!(r.a.scroll, before);
        assert!(!r.a.is_dragging());
        assert_eq!(r.a.deadline(), None);
        assert_eq!(tick(&mut r, input, 30), Outcome::Unused);
        assert_eq!(
            route(&mut r, input, move_event((100.0, 108.0))).0,
            Outcome::Unused
        );
    }
}

fn place_menu(r: &mut Rig) -> Rect {
    let mut bmp = Bitmap::new(700, 500);
    let mut p = Painter::new(&mut bmp, &mut r.gfx, 1.0);
    r.a.draw_menu(&mut p, &LIGHT, Rect::new(0.0, 0.0, 700.0, 500.0));
    r.a.edit_menu_bounds().unwrap()
}

fn menu_row(r: &Rig, index: usize) -> (f32, f32) {
    use super::super::context::Popup;
    let rect = match r.a.menu.as_ref().unwrap() {
        Popup::Stock(menu) => menu.menu(0).unwrap().row_rect(index),
        Popup::Flat(menu) => menu.row_rect(index),
        Popup::Tree(menu) => menu.menu(0).unwrap().row_rect(index),
    };
    (rect.cx(), rect.cy())
}

#[test]
fn menus_open_from_visible_anchors_and_keep_window_overlay_routing() {
    use super::super::{ContextMenu, ContextSection, hosted::Damage};
    for configured in [false, true] {
        let mut r = Rig::new("alpha beta gamma delta epsilon zeta");
        r.area = Area::new(Rect::new(40.0, 40.0, 365.0, 115.0), Face::Mono, 14.0, 1.0);
        let pane = Rect::new(78.0, 43.0, 50.0, 12.0);
        let input = r.area.with_hit_clip(pane);
        let empty = r.area.with_hit_clip(Rect::new(0.0, 0.0, 2.0, 2.0));
        r.a.select_range(0..12);
        let config = configured.then(|| {
            ContextMenu::new(
                vec![ContextSection::new().item(Item::new(19, "&Inspect"))],
                vec![],
            )
        });
        r.a.set_context_menu(config.clone());
        let hidden = (60.0, 51.0);
        let visible = (90.0, 51.0);
        assert_eq!(
            r.a.secondary_press_in(&mut r.gfx, input, hidden),
            Outcome::Unused
        );
        assert_eq!(
            route(&mut r, input, press_event(visible, Button::Right)).0,
            Outcome::Focus
        );
        assert_eq!(r.a.selection(), 0..12);
        let actual = place_menu(&mut r);
        let mut control = Rig::new(r.a.text());
        control.area = r.area;
        control.a.select_range(0..12);
        control.a.set_context_menu(config);
        control
            .a
            .open_context_menu_at_with(visible, &mut control.clip);
        assert_eq!(actual, place_menu(&mut control));
        let row = menu_row(&r, if configured { 0 } else { 5 });
        assert!(!input.contains(row));
        assert_eq!(
            r.a.cursor_at_in(&mut r.gfx, input, row),
            Some(Cursor::Default)
        );
        let chosen = route(&mut r, input, press_event(row, Button::Left)).0;
        if configured {
            assert_eq!(chosen, Outcome::Taken);
            assert_eq!(
                route(&mut r, input, release_event(row)).0,
                Outcome::AppMenu(19)
            );
            assert_eq!(r.a.selection(), 0..12);
        } else {
            assert_eq!(chosen, Outcome::Redraw);
            assert_eq!(r.a.selection(), 0..r.a.text().len());
        }
        assert!(!r.a.menu_open());

        // The stock anchor is the settled caret's lower-left. The configured anchor is the
        // layout origin plus sixteen. They project toward different corners of this pane.
        let caret = r.caret_rect();
        let expected = if configured {
            (pane.x, pane.bottom().next_down())
        } else {
            assert!(caret.x >= pane.right() && caret.bottom() >= pane.bottom());
            (pane.right().next_down(), pane.bottom().next_down())
        };
        let menu_key = Event::MenuKey {
            mods: none(),
            repeat: false,
        };
        let shift_f10 = Event::Key(KeyPress {
            name: Some(KeyName::F(10)),
            mods: shift(),
            text: None,
            repeat: false,
        });
        for (i, event) in [menu_key, shift_f10].into_iter().enumerate() {
            assert_eq!(route(&mut r, empty, event.clone()).0, Outcome::Unused);
            assert!(!r.a.menu_open());
            if i == 0 {
                assert_eq!(route(&mut r, input, event).0, Outcome::Redraw);
            } else {
                assert_eq!(
                    r.a.key_in(&mut r.gfx, input, &KeyName::F(10), shift(), None),
                    Outcome::Redraw
                );
            }
            let opened = place_menu(&mut r);
            control.a.select_range(r.a.selection());
            control
                .a
                .open_context_menu_at_with(expected, &mut control.clip);
            assert_eq!(opened, place_menu(&mut control));
            if configured {
                let before = r.a.edit_menu_bounds();
                let (outcome, redraw) = route(&mut r, input, press_event(hidden, Button::Right));
                assert_eq!((outcome, redraw), (Outcome::Unused, true));
                assert_eq!(
                    r.a.damage(r.area.rect, before, redraw),
                    Damage::Rects([Some(r.area.rect), before, None])
                );
            } else {
                assert!(r.a.close_menu());
            }
        }
        if configured {
            r.a.open_context_menu_at((200.0, 120.0));
            assert_eq!(
                r.a.key_with_repeat_in(
                    &mut r.gfx,
                    empty,
                    &KeyName::Char('i'),
                    none(),
                    Some("i"),
                    false
                ),
                Outcome::AppMenu(19)
            );
            assert_eq!(
                r.a.key_with_repeat_in(
                    &mut r.gfx,
                    empty,
                    &KeyName::Char('i'),
                    none(),
                    Some("i"),
                    true
                ),
                Outcome::Taken
            );
        }
    }
}

#[test]
fn revealing_the_caret_keeps_layout_and_ime_focus_while_the_pane_moves() {
    let make = || {
        Rig::with(
            TextArea::with_text("alpha beta gamma\nlast line")
                .line_height(1.6)
                .caret_height(0.75),
        )
    };
    let mut r = make();
    let mut control = make();
    r.area = Area::new(Rect::new(25.0, 37.0, 175.0, 95.0), Face::Mono, 14.0, 1.5);
    control.area = r.area;
    let empty = r.area.with_hit_clip(Rect::new(0.0, 0.0, 2.0, 2.0));
    assert_eq!(
        r.a.key_in(&mut r.gfx, empty, &KeyName::End, none(), None),
        control.key(KeyName::End, none())
    );
    assert_eq!(
        r.a.key_in(&mut r.gfx, empty, &KeyName::Char('x'), none(), Some("x")),
        control.typed("x")
    );
    let composing = Preedit::new("にほ".into(), Some((3, 3)));
    assert_eq!(
        route(&mut r, empty, Event::Preedit(composing.clone())).0,
        Outcome::Redraw
    );
    control.a.preedit_input(composing.clone());
    let caret = r.caret_rect();
    let line = r.a.caret_line_box(&mut r.gfx, r.area).unwrap();
    assert_eq!(caret, control.caret_rect());
    assert_eq!(
        Some(line),
        control.a.caret_line_box(&mut control.gfx, control.area)
    );
    assert_eq!(caret.h, r.area.size * 0.75);
    let cut = r
        .area
        .with_hit_clip(Rect::new(caret.x + 0.5, caret.y + 2.0, 3.0, caret.h - 4.0));
    assert_eq!(
        cut.visible_caret(caret),
        Some(Rect::new(caret.x + 0.5, caret.y + 2.0, 0.5, caret.h - 4.0))
    );
    assert_eq!(empty.visible_caret(caret), None);
    let pane = Rect::new(r.area.rect.x, line.bottom() + 5.0, r.area.rect.w, 80.0);
    assert_eq!(r.area.with_hit_clip(pane).visible_caret(caret), None);
    let before = r.a.scroll;
    let lift = pane.y - line.y;
    r.area.rect.y += lift;
    let real = r.caret_rect();
    assert_eq!(real, Rect::new(caret.x, caret.y + lift, caret.w, caret.h));
    assert_eq!(r.area.with_hit_clip(pane).visible_caret(real), Some(real));
    assert_eq!(r.a.scroll, before);
    let hidden = r.area.with_hit_clip(Rect::new(0.0, 0.0, 2.0, 2.0));
    assert_eq!(
        route(
            &mut r,
            hidden,
            Event::Preedit(Preedit::new("日本".into(), None))
        )
        .0,
        Outcome::Redraw
    );
    let at = r.caret();
    let mut expected = r.a.text().to_owned();
    expected.insert_str(at, "日本");
    assert_eq!(
        route(&mut r, hidden, Event::Text("日本".into())).0,
        Outcome::Edited
    );
    assert_eq!(r.a.text(), expected);
    assert_eq!(r.a.preedit(), None);
}
