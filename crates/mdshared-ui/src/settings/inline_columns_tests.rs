//! Two columns on the inline page ([`Form::with_two_columns`]), continued from
//! [`super::inline_tests`]: an open menu whose control leaves the viewport on a new layout,
//! rows before the first heading, groups whose height follows the column width, new rows,
//! invalid viewports, and a dialog that ignores the option.

use super::inline_tests::{PAGE, WIDE, drawn, laid, rows, toggle_groups};
use super::{Form, Outcome, Row, RowControls, THEME_CARD_H, ThemeCard, ThemePreview};
use crate::gfx::{Gfx, Painter, Rect};
use crate::keys::Mods;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

/// Twelve toggles in a tall first group, then a drop-down, a combo and an overflow button in
/// two short groups: on a wide page the short groups stand at the top of the right column
/// while the left one sets the scroll.
fn menus() -> Form {
    let mut rows = vec![Row::header("Tall")];
    for id in 1..=12 {
        rows.push(Row::toggle(id, format!("Option {id}"), false));
    }
    rows.extend([
        Row::header("Choice"),
        Row::choice(20, "Mode", &["One", "Two", "Three"], 0),
        Row::header("More"),
        Row::text(21, "Model", ""),
        Row::action(22, "Backups", "Open"),
    ]);
    let mut f = Form::new("", rows).inline(WIDE.w).with_two_columns();
    f.show_as_dropdown(20);
    f.show_as_combo(21, [("Alpha", ""), ("Beta", "")]);
    f.show_with_controls(22, RowControls::new().more(&["Make primary", "Remove"]));
    f
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Choice,
    Combo,
    More,
}

/// Opens `kind`'s menu on the laid-out form and returns the control it hangs from.
fn open(f: &mut Form, kind: Kind) -> Rect {
    let mods = Mods::default();
    let (i, control) = match kind {
        Kind::Choice => {
            let i = row_of(f, 20);
            let r = f.control_rect(i);
            f.press(r.cx(), r.cy(), mods, 1);
            f.release(r.cx(), r.cy());
            (i, r)
        }
        Kind::Combo => {
            let i = row_of(f, 21);
            let r = f.control_rect(i);
            f.press(r.cx(), r.cy(), mods, 1);
            f.release(r.cx(), r.cy());
            f.key(&crate::keys::KeyName::Char('A'), mods, Some("A"));
            assert!(f.combo_open(21));
            (i, r)
        }
        Kind::More => {
            assert!(f.open_more(22));
            let i = row_of(f, 22);
            (i, f.slot_rect(i, super::Slot::More))
        }
    };
    assert!(
        matches!(&f.menu, Some((k, _)) if *k == i),
        "{kind:?} opened no menu"
    );
    control
}

fn row_of(f: &Form, id: u32) -> usize {
    f.rows().iter().position(|r| r.id() == Some(id)).unwrap()
}

fn inside(r: Rect, view: Rect) -> bool {
    r.y >= view.y && r.bottom() <= view.bottom()
}

const SHORT: Rect = Rect::new(20.0, 10.0, 800.0, 200.0);
const SHORT_WIDE: Rect = Rect::new(20.0, 10.0, 1042.0, 200.0);

#[test]
fn a_menu_closes_when_widening_moves_its_control_above_the_viewport() {
    for kind in [Kind::Choice, Kind::Combo, Kind::More] {
        let mut f = menus();
        laid(&mut f, SHORT);
        assert!(f.wheel(SHORT.cx(), SHORT.cy(), 9999.0));
        assert!(f.scroll() > 0.0);
        laid(&mut f, SHORT);
        let control = open(&mut f, kind);
        assert!(inside(control, SHORT), "{kind:?}");
        laid(&mut f, SHORT);
        assert!(
            f.menu.is_some(),
            "{kind:?}: a visible control keeps its menu"
        );
        let menu = menu_rect(&f).unwrap();
        assert!(inside(menu, SHORT), "{kind:?}");

        laid(&mut f, SHORT_WIDE);
        let i = row_of(&f, [20, 21, 22][kind as usize]);
        assert!(
            f.rect_of_row(i).bottom() <= SHORT_WIDE.y,
            "{kind:?}: the control is above the viewport"
        );
        assert!(f.menu.is_none(), "{kind:?}: the menu closed");
        assert_eq!(menu_rect(&f), None);
        // The wheel is the page's again.
        let before = f.scroll();
        assert!(f.wheel(menu.cx(), menu.cy(), -40.0));
        assert!(f.scroll() < before);
    }
}

#[test]
fn a_menu_closes_when_narrowing_moves_its_control_below_the_viewport() {
    for kind in [Kind::Choice, Kind::Combo, Kind::More] {
        let mut f = menus();
        laid(&mut f, SHORT_WIDE);
        assert_eq!(f.scroll(), 0.0);
        let control = open(&mut f, kind);
        assert!(inside(control, SHORT_WIDE), "{kind:?}");
        laid(&mut f, SHORT_WIDE);
        assert!(f.menu.is_some(), "{kind:?}");
        laid(&mut f, SHORT);
        let i = row_of(&f, [20, 21, 22][kind as usize]);
        assert!(f.rect_of_row(i).y >= SHORT.bottom(), "{kind:?}");
        assert!(f.menu.is_none(), "{kind:?}: the menu closed");
    }
}

#[test]
fn a_menu_whose_control_is_partly_in_view_stays_open_and_follows_it() {
    let mut f = menus();
    // Low enough that the rows after the drop-down can scroll it past the top.
    const SHORT: Rect = Rect::new(20.0, 10.0, 800.0, 100.0);
    laid(&mut f, SHORT);
    let i = row_of(&f, 20);
    // The field 20 px below the viewport's top.
    f.scroll = f.control_rect(i).y - SHORT.y - 20.0;
    laid(&mut f, SHORT);
    assert_eq!(f.control_rect(i).y, SHORT.y + 20.0);
    open(&mut f, Kind::Choice);
    // A layout that leaves the field cut by the viewport's top edge.
    let field = f.control_rect(i);
    f.scroll += field.y - SHORT.y + field.h / 2.0;
    laid(&mut f, SHORT);
    let field = f.control_rect(i);
    assert!(field.y < SHORT.y && field.bottom() > SHORT.y);
    assert!(f.menu.is_some());
    let menu = menu_rect(&f).unwrap();
    // Hung from the field where it is now, pushed up only to fit.
    assert!(menu.y <= field.bottom() + 4.0);
    assert!(inside(menu, SHORT));
}

#[test]
fn rows_before_the_first_heading_are_a_group_of_the_left_column() {
    let mut rows: Vec<Row> = (1..=5)
        .map(|id| Row::toggle(id, format!("Loose {id}"), false))
        .collect();
    rows.push(Row::header("A"));
    rows.extend((6..=7).map(|id| Row::toggle(id, format!("A {id}"), false)));
    rows.push(Row::header("B"));
    rows.extend((8..=9).map(|id| Row::toggle(id, format!("B {id}"), false)));
    let mut f = Form::new("", rows).inline(WIDE.w).with_two_columns();
    laid(&mut f, WIDE);
    // Left: the loose card, 5 rows (192 px). Right: A and B (2 * 103 + 14 = 220 px). Splitting
    // before B instead would leave 309 against 103.
    let loose = f.rect_of_row(0);
    assert_eq!(loose.x, WIDE.x + 1.0);
    assert_eq!(loose.y, WIDE.y + 1.0);
    assert_eq!(f.rect_of_row(4).x, WIDE.x + 1.0);
    assert_eq!(f.group_rect(0).x, WIDE.x + 532.0);
    assert_eq!(f.group_rect(1).x, WIDE.x + 532.0);
    assert_eq!(f.content, 220.0);
    // A heading after them still starts the right column at the top.
    assert_eq!(f.rect_of_row(5).y, WIDE.y);
}

fn themes(n: usize) -> Form {
    let names: Vec<String> = (0..n).map(|k| format!("Theme {k}")).collect();
    let options: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut rows = vec![Row::header("Theme"), Row::choice(1, "Theme", &options, 0)];
    rows.push(Row::header("Other"));
    for id in 2..=9 {
        rows.push(Row::toggle(id, format!("Option {id}"), false));
    }
    let mut f = Form::new("", rows).inline(WIDE.w).with_two_columns();
    let cards = names
        .iter()
        .map(|name| ThemeCard::new(name.clone(), ThemePreview::of(&LIGHT)))
        .collect();
    assert!(f.show_as_theme_cards(1, cards));
    f
}

#[test]
fn a_group_measured_at_the_column_width_is_measured_again_when_the_width_changes() {
    let mut f = themes(6);
    // 510 px columns hold three cards a line, 420 px columns two.
    for (w, lines) in [(1042.0, 2.0), (862.0, 3.0), (1042.0, 2.0)] {
        let page = Rect { w, ..WIDE };
        laid(&mut f, page);
        let column = f.column_rect();
        assert_eq!(column.w, (w - 22.0) / 2.0);
        let theme = f.rect_of_row(1);
        assert_eq!(theme.h, lines * THEME_CARD_H + (lines - 1.0) * 12.0, "{w}");
        // The theme group fills the left column; the other group starts the right one.
        assert_eq!(theme.x, column.x);
        let other = f.group_rect(1);
        assert_eq!(other.x, column.right() + 22.0);
        assert_eq!(f.rect_of_row(2).y, WIDE.y);
        let left = theme.bottom() - WIDE.y;
        let right = other.bottom() - WIDE.y;
        assert_eq!(f.content, left.max(right), "{w}");
    }
}

fn groups(counts: &[usize]) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut id = 0;
    for (g, &count) in counts.iter().enumerate() {
        rows.push(Row::header(format!("Group {g}")));
        for _ in 0..count {
            id += 1;
            rows.push(Row::toggle(id, format!("Option {id}"), false));
        }
    }
    rows
}

#[test]
fn new_rows_that_add_or_remove_a_group_split_again() {
    let mut f = toggle_groups(&[2, 2]);
    laid(&mut f, WIDE);
    assert_eq!(f.group_rect(1).x, WIDE.x + 532.0);
    // [2, 2, 6]: 220 against 255 beats 103 against 372.
    f.set_rows(groups(&[2, 2, 6]));
    laid(&mut f, WIDE);
    assert_eq!(f.group_rect(0).x, WIDE.x);
    assert_eq!(f.group_rect(1).x, WIDE.x);
    assert_eq!(f.group_rect(2).x, WIDE.x + 532.0);
    assert_eq!(f.group_rect(2).y, f.group_rect(0).y);
    assert_eq!(f.content, 255.0);
    // One group is one column, as wide as the page.
    f.set_rows(groups(&[2]));
    laid(&mut f, WIDE);
    assert_eq!(f.column_rect(), WIDE);
    assert_eq!(f.group_rect(0).w, WIDE.w);
    assert_eq!(f.group_rect(1), Rect::default());
    f.set_rows(groups(&[2, 2]));
    laid(&mut f, WIDE);
    assert_eq!(f.column_rect().w, 510.0);
    assert_eq!(f.group_rect(1).x, WIDE.x + 532.0);
}

#[test]
fn invalid_heights_and_origins_draw_nothing_and_take_no_press() {
    let mut f = toggle_groups(&[1, 1]);
    let mut bmp = Bitmap::new(100, 100);
    bmp.clear(LIGHT.page);
    let before = bmp.pixels.clone();
    let mut gfx = Gfx::new();
    let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY];
    let mut views: Vec<Rect> = [f32::NAN, f32::INFINITY, -30.0, 0.0]
        .into_iter()
        .map(|h| Rect::new(0.0, 0.0, 900.0, h))
        .collect();
    for v in bad {
        views.push(Rect::new(v, 0.0, 900.0, 100.0));
        views.push(Rect::new(0.0, v, 900.0, 100.0));
    }
    for view in views {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        f.draw(&mut p, &LIGHT, view, false);
        assert_eq!(
            f.press(10.0, 10.0, Mods::default(), 1),
            Outcome::None,
            "{view:?}"
        );
        assert_eq!(bmp.pixels, before, "{view:?}");
    }
}

#[test]
fn two_columns_on_a_dialog_change_nothing() {
    for pal in [&LIGHT, &DARK] {
        let mut plain = Form::new("Settings", rows());
        let mut asked = Form::new("Settings", rows()).with_two_columns();
        let a = drawn(&mut plain, pal, pal.page, 1.0, PAGE);
        let b = drawn(&mut asked, pal, pal.page, 1.0, PAGE);
        assert_eq!(a.pixels, b.pixels);
        assert!(!asked.is_inline());
        assert_eq!(asked.column_rect(), Rect::default());
        assert_eq!(asked.rect_of_row(1), plain.rect_of_row(1));
    }
}

fn menu_rect(f: &Form) -> Option<Rect> {
    f.menu.as_ref().map(|(_, m)| m.rect())
}
