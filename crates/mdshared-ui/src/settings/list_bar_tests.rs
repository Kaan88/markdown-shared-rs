//! The scrollbar of an open list (a choice row's drop-down, a combo row's suggestions) in both
//! settings forms, by the events an application gives them.

use super::pages::{self, Item, Page};
use super::{Form, Outcome, Row, Value};
use crate::gfx::{Gfx, Painter, Rect};
use crate::keys::{KeyName, Mods};
use crate::theme::LIGHT;
use mdshared_text::Bitmap;
use std::time::Instant;

const WINDOW: Rect = Rect::new(0.0, 0.0, 900.0, 420.0);
const LONG: u32 = 7;

fn options() -> Vec<String> {
    (0..60).map(|i| format!("Option {i}")).collect()
}

/// The same steps for both forms: they have the same calls but no trait.
macro_rules! list_bar {
    ($name:ident, $form:expr, $open:expr) => {
        #[test]
        fn $name() {
            let mut f = $form;
            let mut gfx = Gfx::new();
            let mut bmp = Bitmap::new(WINDOW.w as u32, WINDOW.h as u32);
            let mut draw = |f: &mut _| {
                let mut gfx = Gfx::new();
                let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
                #[allow(clippy::redundant_closure_call)]
                ($open.1)(f, &mut p);
            };
            draw(&mut f);
            #[allow(clippy::redundant_closure_call)]
            ($open.0)(&mut f);
            draw(&mut f);
            let now = Instant::now();
            let none = Mods::default();
            let bar = |f: &_| {
                #[allow(clippy::redundant_closure_call)]
                ($open.2)(f)
            };
            let (track, thumb, start): (Rect, Rect, f32) = bar(&f);
            let (x, y) = (thumb.cx(), thumb.cy());
            // Out of the window the bar is not hovered any more; held, it stays held.
            f.pointer_motion((x, y), none, now, &mut gfx);
            assert!(f.pointer_leave());
            assert!(!f.pointer_leave());
            assert_eq!(
                f.pointer_press((x, y), none, 1, now, &mut gfx, 1.0),
                Outcome::Redraw
            );
            f.pointer_leave();
            // Off the list too: the thumb follows, and the release chooses nothing.
            assert_eq!(
                f.pointer_motion((x - 300.0, y + 50.0), none, now, &mut gfx),
                Outcome::Redraw
            );
            let dragged = bar(&f).2;
            assert!(dragged > start);
            assert_eq!(
                f.pointer_release((x - 300.0, y + 50.0), now, &mut gfx),
                Outcome::Redraw
            );
            assert!(f.popup_open());
            f.pointer_motion((x - 300.0, y + 90.0), none, now, &mut gfx);
            assert_eq!(bar(&f).2, dragged);
            // The track pages, and again on the form's own deadline.
            let end = (track.cx(), track.bottom() - 2.0);
            f.pointer_press(end, none, 1, now, &mut gfx, 1.0);
            let paged = bar(&f).2;
            assert!(paged > dragged);
            let due = f.text_scroll_deadline().expect("the repeat");
            assert_eq!(due, now + crate::scroll::REPEAT_DELAY);
            assert!(f.tick_text_scroll(due, &mut gfx));
            assert!(bar(&f).2 > paged);
            // A lost press lets go and leaves the list open.
            assert_eq!(f.cancel(), Outcome::Redraw);
            assert_eq!(f.text_scroll_deadline(), None);
            assert_eq!(f.cancel(), Outcome::None);
            let held = bar(&f).2;
            f.pointer_motion((x, y - 40.0), none, now, &mut gfx);
            assert_eq!(bar(&f).2, held);
            assert_eq!(
                f.pointer_release((x, y - 40.0), now, &mut gfx),
                Outcome::None
            );
            assert!(f.popup_open());
            // A row beside the bar is still chosen by a click on it.
            draw(&mut f);
            #[allow(clippy::redundant_closure_call)]
            let (at, value): ((f32, f32), Value) = ($open.3)(&f);
            f.pointer_press(at, none, 1, now, &mut gfx, 1.0);
            assert_eq!(
                f.pointer_release(at, now, &mut gfx),
                Outcome::Changed { id: LONG, value }
            );
            assert!(!f.popup_open());
        }
    };
}

/// A row of the open list that is wholly in view, and its number.
fn shown_row(menu: &crate::menu::Menu<usize>) -> ((f32, f32), usize) {
    let view = menu.rect();
    let k = (0..menu.items.len())
        .find(|&k| {
            let r = menu.row_rect(k);
            r.y >= view.y + 1.0 && r.bottom() <= view.bottom() - 1.0
        })
        .expect("a row shows");
    let r = menu.row_rect(k);
    ((r.x + 20.0, r.cy()), menu.items[k].id)
}

fn choice_form() -> Form {
    let options = options();
    let options: Vec<&str> = options.iter().map(String::as_str).collect();
    Form::new("Settings", vec![Row::choice(LONG, "Long", &options, 0)])
}

fn combo_form() -> Form {
    let mut f = Form::new("Settings", vec![Row::text(LONG, "Long", "")]);
    let options = options();
    assert!(
        f.show_as_combo(
            LONG,
            options
                .iter()
                .map(|o| (o.as_str(), o.as_str()))
                .collect::<Vec<_>>()
        )
    );
    f
}

fn paged_form() -> pages::Form {
    let options = options();
    let options: Vec<&str> = options.iter().map(String::as_str).collect();
    pages::Form::new(
        "Settings",
        vec![Page::new(
            "One",
            vec![Item::new(Row::choice(LONG, "Long", &options, 0))],
        )],
    )
}

fn draw_form(f: &mut Form, p: &mut Painter) {
    f.draw(p, &LIGHT, WINDOW, false);
}

fn form_bar(f: &Form) -> (Rect, Rect, f32) {
    let (_, menu) = f.menu.as_ref().expect("the list is open");
    let (track, thumb) = menu.scrollbar().expect("it scrolls");
    (track, thumb, menu.scroll())
}

fn form_row(f: &Form) -> ((f32, f32), Value) {
    let (at, k) = shown_row(&f.menu.as_ref().unwrap().1);
    (at, Value::Choice(k))
}

list_bar!(
    the_scrollbar_of_a_forms_long_drop_down_is_dragged_and_pages,
    choice_form(),
    (|f: &mut Form| f.open_menu(0), draw_form, form_bar, form_row)
);

list_bar!(
    the_scrollbar_of_a_combo_rows_list_is_dragged_and_pages,
    combo_form(),
    (
        |f: &mut Form| f.combo_list(0, true),
        draw_form,
        form_bar,
        |f: &Form| {
            let (at, value) = form_row(f);
            let Value::Choice(k) = value else {
                unreachable!()
            };
            (at, Value::Text(format!("Option {k}")))
        }
    )
);

list_bar!(
    the_scrollbar_of_a_paged_forms_long_drop_down_is_dragged_and_pages,
    paged_form(),
    (
        |f: &mut pages::Form| f.open_list_for_test(),
        |f: &mut pages::Form, p: &mut Painter| f.draw(p, &LIGHT, WINDOW, false),
        |f: &pages::Form| {
            let menu = f.list_for_test();
            let (track, thumb) = menu.scrollbar().expect("it scrolls");
            (track, thumb, menu.scroll())
        },
        |f: &pages::Form| {
            let (at, k) = shown_row(f.list_for_test());
            (at, Value::Choice(k))
        }
    )
);

#[test]
fn the_forms_own_scrollbar_is_not_hovered_once_the_pointer_left_the_window() {
    let rows = (0..60).map(|i| Row::toggle(i, "Row", false)).collect();
    let mut f = Form::new("Settings", rows);
    let mut gfx = Gfx::new();
    let mut bmp = Bitmap::new(WINDOW.w as u32, WINDOW.h as u32);
    draw_form(&mut f, &mut Painter::new(&mut bmp, &mut gfx, 1.0));
    let (track, _) = f.bar().expect("60 rows scroll");
    assert!(f.pointer_move(track.cx(), track.cy()));
    assert!(f.bar_hover);
    assert!(f.pointer_leave());
    assert!(!f.bar_hover && !f.pointer_leave());
}

/// After the bar was used the arrow keys go on where the list is, in each form.
macro_rules! list_keys {
    ($name:ident, $form:expr, $open:expr, $draw:expr, $menu:expr) => {
        #[test]
        fn $name() {
            for (key, drag) in [
                (KeyName::Down, true),
                (KeyName::Up, true),
                (KeyName::Down, false),
            ] {
                let mut f = $form;
                let mut gfx = Gfx::new();
                let mut bmp = Bitmap::new(WINDOW.w as u32, WINDOW.h as u32);
                let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
                $draw(&mut f, &mut p);
                $open(&mut f);
                $draw(&mut f, &mut p);
                let (_, thumb) = $menu(&f).scrollbar().expect("it scrolls");
                let (x, y) = (thumb.cx(), thumb.cy());
                f.pointer_move(x, y);
                if drag {
                    f.press(x, y, Mods::default(), 1);
                    f.pointer_move(x, y + 50.0);
                    f.release(x, y + 50.0);
                }
                // Dragged, the chosen option (the first) is out of view.
                let (_, first) = shown_row($menu(&f));
                let at = $menu(&f).scroll();
                assert_eq!(first > 0, drag);
                assert_eq!($menu(&f).hover, None);
                assert_eq!(f.key(&key, Mods::default(), None), Outcome::Redraw);
                $draw(&mut f, &mut p);
                assert_eq!($menu(&f).hover, Some(first), "{key:?}, drag {drag}");
                assert_eq!($menu(&f).scroll(), at, "the list does not jump");
            }
        }
    };
}

fn form_menu(f: &Form) -> &crate::menu::Menu<usize> {
    &f.menu.as_ref().expect("the list is open").1
}

list_keys!(
    after_the_bar_the_arrow_keys_go_on_in_a_forms_drop_down,
    choice_form(),
    |f: &mut Form| f.open_menu(0),
    draw_form,
    form_menu
);

list_keys!(
    after_the_bar_the_arrow_keys_go_on_in_a_combo_rows_list,
    combo_form(),
    |f: &mut Form| f.combo_list(0, true),
    draw_form,
    form_menu
);

list_keys!(
    after_the_bar_the_arrow_keys_go_on_in_a_paged_forms_drop_down,
    paged_form(),
    pages::Form::open_list_for_test,
    |f: &mut pages::Form, p: &mut Painter| f.draw(p, &LIGHT, WINDOW, false),
    pages::Form::list_for_test
);

macro_rules! list_scrollbar {
    ($form:expr, $short:expr, $open:expr, $draw:expr, $menu:expr) => {
        for (mut f, long) in [($form, true), ($short, false)] {
            let mut gfx = Gfx::new();
            let mut bmp = Bitmap::new(WINDOW.w as u32, WINDOW.h as u32);
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            $draw(&mut f, &mut p);
            assert_eq!(f.list_scrollbar(), None, "no list is open");
            $open(&mut f);
            assert_eq!(f.list_scrollbar(), None, "not drawn yet");
            $draw(&mut f, &mut p);
            assert_eq!(f.list_scrollbar().is_some(), long);
            assert_eq!(f.list_scrollbar(), $menu(&f).scrollbar());
            if let Some((track, thumb)) = f.list_scrollbar() {
                assert!(track.y <= thumb.y && thumb.bottom() < track.bottom());
                f.press(thumb.cx(), thumb.cy(), Mods::default(), 1);
                f.pointer_move(thumb.cx(), thumb.cy() + 40.0);
                assert_eq!(
                    f.list_scrollbar().unwrap().1.y,
                    $menu(&f).scrollbar().unwrap().1.y
                );
                assert!(
                    f.list_scrollbar().unwrap().1.y > thumb.y,
                    "it follows the drag"
                );
            }
        }
    };
}

#[test]
fn both_forms_say_where_the_scrollbar_of_the_open_list_is() {
    let short = Row::choice(LONG, "Short", &["One", "Two", "Three", "Four", "Five"], 0);
    list_scrollbar!(
        choice_form(),
        Form::new("Settings", vec![short.clone()]),
        |f: &mut Form| f.open_menu(0),
        draw_form,
        form_menu
    );
    list_scrollbar!(
        paged_form(),
        pages::Form::new("Settings", vec![Page::new("One", vec![Item::new(short)])]),
        pages::Form::open_list_for_test,
        |f: &mut pages::Form, p: &mut Painter| f.draw(p, &LIGHT, WINDOW, false),
        pages::Form::list_for_test
    );
}

#[test]
fn typing_into_a_combo_row_while_its_bar_is_held_lights_no_row_and_keeps_the_release() {
    let mut f = combo_form();
    let mut gfx = Gfx::new();
    let mut bmp = Bitmap::new(WINDOW.w as u32, WINDOW.h as u32);
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    draw_form(&mut f, &mut p);
    f.combo_list(0, true);
    draw_form(&mut f, &mut p);
    let (_, thumb) = f.list_scrollbar().expect("60 suggestions scroll");
    let (x, y) = (thumb.cx(), thumb.cy());
    assert_eq!(f.press(x, y, Mods::default(), 1), Outcome::Redraw);
    assert!(f.pointer_move(x, y + 40.0));
    // Typing filters and rebuilds the combo list while the mouse button is still down.
    assert_eq!(
        f.key(&KeyName::Char('i'), Mods::default(), Some("i")),
        Outcome::Changed {
            id: LONG,
            value: Value::Text("i".into()),
        }
    );
    draw_form(&mut f, &mut p);
    let r = form_menu(&f).row_rect(2);
    assert!(!f.pointer_move(r.cx(), r.cy()));
    assert_eq!(
        form_menu(&f).hover,
        None,
        "rebuilt combo list lights no row before release"
    );
    assert_eq!(f.release(r.cx(), r.cy()), Outcome::Redraw);
    assert!(f.combo_open(LONG), "release did not choose a suggestion");
}

/// A list closed by Escape during the press, and Enter on an option out of view, in each form.
macro_rules! list_press {
    ($name:ident, $of:ty, $form:expr, $open:expr, $draw:expr, $menu:expr) => {
        #[test]
        fn $name() {
            let mut gfx = Gfx::new();
            let mut bmp = Bitmap::new(WINDOW.w as u32, WINDOW.h as u32);
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            let none = Mods::default();
            let mut f = $form;
            $draw(&mut f, &mut p);
            $open(&mut f);
            $draw(&mut f, &mut p);
            let (_, thumb) = $menu(&f).scrollbar().expect("it scrolls");
            let (x, y) = (thumb.cx(), thumb.cy());
            f.press(x, y, none, 1);
            assert_eq!(f.key(&KeyName::Escape, none, None), Outcome::Redraw);
            assert!(!f.popup_open());
            let sweep = |f: &mut $of| {
                (0..WINDOW.h as i32 / 10)
                    .filter(|&i| f.pointer_move(x, i as f32 * 10.0))
                    .count()
            };
            assert_eq!(sweep(&mut f), 0, "nothing of the form lights up");
            assert_eq!(f.release(x, y), Outcome::None);
            assert!(sweep(&mut f) > 0, "the pointer is the form's again");
            // The wheel took the lit option out of view: Enter shows it, and then chooses it.
            $open(&mut f);
            $draw(&mut f, &mut p);
            f.key(&KeyName::Down, none, None);
            f.key(&KeyName::Down, none, None);
            $draw(&mut f, &mut p);
            let lit = $menu(&f).hover.expect("a lit option");
            let r = $menu(&f).rect();
            assert!(f.wheel(r.cx(), r.cy(), 900.0));
            assert_eq!(f.key(&KeyName::Enter, none, None), Outcome::Redraw);
            assert!(f.popup_open());
            $draw(&mut f, &mut p);
            assert_eq!($menu(&f).hover, Some(lit));
            assert!($menu(&f).row_rect(lit).y >= $menu(&f).rect().y);
            assert!(matches!(
                f.key(&KeyName::Enter, none, None),
                Outcome::Changed { id: LONG, .. }
            ));
        }
    };
}

list_press!(
    a_forms_drop_down_closed_while_its_bar_is_held_keeps_the_press,
    Form,
    choice_form(),
    |f: &mut Form| f.open_menu(0),
    draw_form,
    form_menu
);

list_press!(
    a_combo_rows_list_closed_while_its_bar_is_held_keeps_the_press,
    Form,
    combo_form(),
    |f: &mut Form| f.combo_list(0, true),
    draw_form,
    form_menu
);

list_press!(
    a_paged_forms_drop_down_closed_while_its_bar_is_held_keeps_the_press,
    pages::Form,
    paged_form(),
    pages::Form::open_list_for_test,
    |f: &mut pages::Form, p: &mut Painter| f.draw(p, &LIGHT, WINDOW, false),
    pages::Form::list_for_test
);

#[test]
fn enter_closes_a_list_whose_chosen_option_is_out_of_view_or_no_option_at_all() {
    for value in [50, 99] {
        let options = options();
        let options: Vec<&str> = options.iter().map(String::as_str).collect();
        let mut row = Row::choice(LONG, "Long", &options, 0);
        if let Row::Choice { value: v, .. } = &mut row {
            *v = value;
        }
        let mut gfx = Gfx::new();
        let mut bmp = Bitmap::new(WINDOW.w as u32, WINDOW.h as u32);
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        let none = Mods::default();
        let mut f = Form::new("Settings", vec![row.clone()]);
        draw_form(&mut f, &mut p);
        f.open_menu(0);
        draw_form(&mut f, &mut p);
        assert_eq!(f.key(&KeyName::Enter, none, None), Outcome::Redraw);
        assert!(!f.popup_open(), "{value}");
        let mut f = pages::Form::new("Settings", vec![Page::new("One", vec![Item::new(row)])]);
        f.draw(&mut p, &LIGHT, WINDOW, false);
        f.open_list_for_test();
        f.draw(&mut p, &LIGHT, WINDOW, false);
        assert_eq!(f.key(&KeyName::Enter, none, None), Outcome::Redraw);
        assert!(!f.popup_open(), "{value}");
    }
}
