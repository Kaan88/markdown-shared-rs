//! The scrollbar of an open list (a choice row's drop-down, a combo row's suggestions) in both
//! settings forms, by the events an application gives them.

use super::pages::{self, Item, Page};
use super::{Form, Outcome, Row, Value};
use crate::gfx::{Gfx, Painter, Rect};
use crate::keys::Mods;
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
