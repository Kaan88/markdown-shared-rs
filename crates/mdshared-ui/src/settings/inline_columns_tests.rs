//! Two columns on the inline page ([`Form::with_two_columns`]), continued from
//! [`super::inline_tests`]: an open menu whose control leaves the viewport on a new layout,
//! rows before the first heading, groups whose height follows the column width, new rows,
//! invalid viewports, and a dialog that ignores the option.

use super::inline_tests::{PAGE, WIDE, drawn, laid, rows, toggle_groups};
use super::{
    Form, INLINE_TWO_COLUMNS_MIN_W, Look, Outcome, Row, RowControls, Slot, THEME_CARD_H, ThemeCard,
    ThemePreview,
};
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
            (i, f.slot_rect(i, Slot::More))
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
        // Typing into the combo shows the focus, which a new split brings back into view
        // (`the_focused_row_is_brought_into_view_when_the_split_changes`); here the layout
        // is to move the control away.
        f.focus_visible = false;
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
        // Typing into the combo shows the focus, which a new split brings back into view
        // (`the_focused_row_is_brought_into_view_when_the_split_changes`); here the layout
        // is to move the control away.
        f.focus_visible = false;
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
    // The menu does not fit under the field in so low a viewport, so it is pushed up to end
    // the viewport's 4 px margin above its bottom.
    assert!(field.bottom() + 4.0 + menu.h > SHORT.bottom() - 4.0);
    assert_eq!(menu.bottom(), SHORT.bottom() - 4.0);
    assert!(inside(menu, SHORT));
}

#[test]
fn a_menu_that_fits_under_its_partly_hidden_control_hangs_exactly_4_px_below_it() {
    let mut f = menus();
    const TALL: Rect = Rect::new(20.0, 10.0, 800.0, 130.0);
    laid(&mut f, TALL);
    let i = row_of(&f, 20);
    f.scroll = f.control_rect(i).y - TALL.y - 20.0;
    laid(&mut f, TALL);
    open(&mut f, Kind::Choice);
    let field = f.control_rect(i);
    f.scroll += field.y - TALL.y + field.h / 2.0;
    laid(&mut f, TALL);
    let field = f.control_rect(i);
    assert!(field.y < TALL.y && field.bottom() > TALL.y);
    let menu = menu_rect(&f).unwrap();
    assert!(field.bottom() + 4.0 + menu.h <= TALL.bottom() - 4.0);
    assert_eq!(menu.y, field.bottom() + 4.0);
}

/// Two groups of six toggles, ids 1 to 12, on a page `SHORT` high.
fn focus_form() -> Form {
    toggle_groups(&[6, 6])
}

#[test]
fn the_focused_row_is_brought_into_view_when_the_split_changes() {
    for id in 1..=12u32 {
        for (from, to) in [(SHORT, SHORT_WIDE), (SHORT_WIDE, SHORT)] {
            let mut f = focus_form();
            laid(&mut f, from);
            let i = row_of(&f, id);
            f.focus = Some(i);
            f.focus_visible = true;
            f.reveal_focus();
            laid(&mut f, from);
            assert!(inside(f.rect_of_row(i), from), "{id} {from:?}");
            laid(&mut f, to);
            assert!(inside(f.rect_of_row(i), to), "{id}: {from:?} to {to:?}");
        }
    }
    // A focus not shown leaves the scroll to the clamp alone.
    let mut f = focus_form();
    laid(&mut f, SHORT_WIDE);
    f.focus = Some(row_of(&f, 12));
    f.reveal_focus();
    let at = f.scroll();
    laid(&mut f, SHORT);
    assert_eq!(f.scroll(), at);
}

#[test]
fn column_rects_give_both_columns_or_the_one() {
    let mut f = toggle_groups(&[2, 2]);
    laid(&mut f, WIDE);
    let (left, right) = f.column_rects();
    assert_eq!(left, f.column_rect());
    assert_eq!(left, Rect::new(WIDE.x, WIDE.y, 510.0, WIDE.h));
    assert_eq!(
        right,
        Some(Rect::new(WIDE.x + 532.0, WIDE.y, 510.0, WIDE.h))
    );
    assert_eq!(f.group_rect(1).x, right.unwrap().x);
    // Narrow: one column, the whole page.
    let narrow = Rect { w: 800.0, ..WIDE };
    laid(&mut f, narrow);
    assert_eq!(f.column_rects(), (narrow, None));
    // A dialog has none.
    let mut d = Form::new("Settings", rows()).with_two_columns();
    drawn(&mut d, &LIGHT, LIGHT.page, 1.0, PAGE);
    assert_eq!(d.column_rects(), (Rect::default(), None));
}

/// A choice of four short options: segments 254 to 330 px wide.
fn four_options() -> Form {
    let mut rows = vec![
        Row::header("A"),
        Row::choice(
            1,
            "Startup view",
            &["Automatic", "Shown", "Hidden", "Ask"],
            0,
        ),
    ];
    rows.push(Row::header("B"));
    rows.push(Row::toggle(2, "Other", false));
    Form::new("", rows).inline(WIDE.w).with_two_columns()
}

#[test]
fn a_choice_at_the_least_two_column_width_leaves_its_label_120_px() {
    let mut f = four_options();
    let narrowest = Rect {
        w: INLINE_TWO_COLUMNS_MIN_W,
        ..WIDE
    };
    for page in [narrowest, WIDE, Rect { w: 800.0, ..WIDE }] {
        laid(&mut f, page);
        laid(&mut f, page);
        let row = f.rect_of_row(1);
        let control = f.control_rect(1);
        let label_room = control.x - (row.x + 14.0) - 12.0;
        match (&f.looks[1], page.w) {
            (Look::Segmented(ws), _) => {
                let total: f32 = ws.iter().sum();
                assert!(total > 254.0 && total <= 330.0, "{total}");
                assert_ne!(
                    page.w, INLINE_TWO_COLUMNS_MIN_W,
                    "segments in a 420 px column"
                );
            }
            (Look::Dropdown(_), w) => assert_eq!(w, INLINE_TWO_COLUMNS_MIN_W),
            _ => panic!("neither segments nor a drop-down"),
        }
        assert!(label_room >= 120.0, "{}: {label_room}", page.w);
    }
    // Forced segments stay segments.
    let mut f = four_options();
    f.show_as_segments(1);
    laid(&mut f, narrowest);
    laid(&mut f, narrowest);
    assert!(matches!(f.looks[1], Look::Segmented(_)));
}

#[test]
fn one_group_left_on_a_wide_page_keeps_one_columns_width_and_sizes() {
    let mut f = toggle_groups(&[2, 2]);
    laid(&mut f, WIDE);
    let row_h = f.rect_of_row(1).h;
    f.set_rows(groups(&[2]));
    laid(&mut f, WIDE);
    assert_eq!(f.column_rects(), (Rect { w: 510.0, ..WIDE }, None));
    assert_eq!(f.group_rect(0).w, 510.0);
    assert_eq!(f.rect_of_row(1).h, row_h);
    // A press beside the column is nothing.
    let r = f.rect_of_row(1);
    assert_eq!(
        f.press(WIDE.x + 700.0, r.cy(), Mods::default(), 1),
        Outcome::None
    );
    // Narrower than two columns: the usual column, as wide as the page.
    let narrow = Rect { w: 800.0, ..WIDE };
    laid(&mut f, narrow);
    assert_eq!(f.column_rect(), narrow);
}

/// A first group of eight toggles, then a group with a colour, swatches and a row with
/// controls: the second group stands in the right column.
fn right_controls() -> Form {
    let mut rows = vec![Row::header("Left")];
    rows.extend((1..=8).map(|id| Row::toggle(id, format!("Option {id}"), false)));
    rows.extend([
        Row::header("Right"),
        Row::text(20, "Accent", "#3366cc"),
        Row::choice(21, "Tint", &["Red", "Green", "Blue"], 0),
        Row::action(22, "Backups", "Open"),
    ]);
    let mut f = Form::new("", rows).inline(WIDE.w).with_two_columns();
    assert!(f.show_as_colour(20));
    assert!(f.show_as_swatches(21, vec![[200, 0, 0], [0, 160, 0], [0, 0, 200]]));
    f.show_with_controls(22, RowControls::new().more(&["Make primary", "Remove"]));
    f
}

fn within(r: Rect, outer: Rect) -> bool {
    r.w > 0.0
        && r.x >= outer.x
        && r.right() <= outer.right()
        && r.y >= outer.y
        && r.bottom() <= outer.bottom()
}

#[test]
fn the_colour_picker_opens_under_its_row_in_the_right_column() {
    let mut f = right_controls();
    laid(&mut f, WIDE);
    let right = f.column_rects().1.unwrap();
    let i = row_of(&f, 20);
    let s = f.swatch_rect(i);
    assert!(within(s, right));
    f.press(s.cx(), s.cy(), Mods::default(), 1);
    f.release(s.cx(), s.cy());
    assert_eq!(f.colour_open(), Some(20));
    laid(&mut f, WIDE);
    let card = f.picker_rect();
    assert!(card.w > 200.0 && card.h > 200.0);
    assert!(card.y >= f.control_rect(i).bottom(), "under its row");
    assert!(within(card, WIDE), "{card:?}");
}

#[test]
fn slots_and_swatches_of_the_right_column_are_where_a_press_finds_them() {
    let mut f = right_controls();
    laid(&mut f, WIDE);
    let right = f.column_rects().1.unwrap();
    let swatches = row_of(&f, 21);
    let control = f.control_rect(swatches);
    for k in 0..3 {
        let o = f.option_rect(swatches, k);
        assert!(within(o, right) && within(o, control), "{k}: {o:?}");
    }
    assert_eq!(f.option_rect(swatches, 3), Rect::default());
    let o = f.option_rect(swatches, 2);
    f.press(o.cx(), o.cy(), Mods::default(), 1);
    assert!(matches!(
        f.release(o.cx(), o.cy()),
        Outcome::Changed { id: 21, .. }
    ));
    let action = row_of(&f, 22);
    let more = f.slot_rect(action, Slot::More);
    assert!(within(more, right), "{more:?}");
    assert!(more.right() <= f.rect_of_row(action).right() - 14.0);
    f.press(more.cx(), more.cy(), Mods::default(), 1);
    f.release(more.cx(), more.cy());
    assert!(matches!(&f.menu, Some((k, _)) if *k == action));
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
    // One group is one column, as wide as one of two.
    f.set_rows(groups(&[2]));
    laid(&mut f, WIDE);
    assert_eq!(f.column_rect(), Rect { w: 510.0, ..WIDE });
    assert_eq!(f.group_rect(0).w, 510.0);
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
