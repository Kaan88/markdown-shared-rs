//! The form drawn inline ([`Form::inline`]): the page's geometry, its keys and presses, and its
//! pixels. That a form not made inline is unchanged is the frozen tests' job
//! ([`super::unchanged`], [`super::style_tests`]), which run on the same code.
//!
//! The sheet: `cargo test -p mdshared-ui settings_inline_sheet -- --ignored`, then open
//! target/specimen/settings-inline.png and settings-inline-150.png.

use super::{
    Form, INLINE_CHILD_INDENT, INLINE_COLUMN_W, INLINE_GROUP_GAP, INLINE_HEADING_GAP, Outcome, Row,
    Value,
};
use crate::gfx::{Gfx, Painter, Rect, Rgb};
use crate::keys::{KeyName, Mods};
use crate::theme::{DARK, LIGHT, Palette};
use mdshared_text::Bitmap;

fn rows() -> Vec<Row> {
    vec![
        Row::header("Layout"),
        Row::choice(1, "Density", &["Compact", "Regular", "Roomy"], 1)
            .help("Spacing across the window"),
        Row::toggle(2, "Labels", true),
        Row::choice(
            3,
            "Toolbar",
            &["Top", "Bottom", "Left side", "Right side", "Hidden"],
            0,
        ),
        Row::header("Colour"),
        Row::choice(4, "Accent from", &["Theme", "System", "Custom"], 0),
        Row::text(5, "Accent", "005fb8"),
        Row::header("Other"),
        Row::action(6, "Reset", "Reset"),
    ]
}

fn page() -> Form {
    let mut f = Form::new("", rows()).inline(560.0);
    f.describe_group("Colour", "Where the accent comes from");
    f.show_as_child(5);
    f
}

const PAGE: Rect = Rect {
    x: 20.0,
    y: 10.0,
    w: 700.0,
    h: 600.0,
};

/// The page drawn on a ground of `ground` at `scale`; the form is laid out after.
fn drawn(f: &mut Form, pal: &Palette, ground: Rgb, scale: f32, page: Rect) -> Bitmap {
    let (w, h) = (
        ((page.right() + 20.0) * scale) as u32,
        ((page.bottom() + 20.0) * scale) as u32,
    );
    let mut bmp = Bitmap::new(w, h);
    bmp.clear(ground);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        f.draw(&mut p, pal, page, false);
    }
    bmp
}

fn pixel(b: &Bitmap, x: f32, y: f32, scale: f32) -> Rgb {
    let (x, y) = ((x * scale) as usize, (y * scale) as usize);
    let i = (y * b.width as usize + x) * 4;
    [b.pixels[i + 2], b.pixels[i + 1], b.pixels[i]]
}

fn laid(f: &mut Form, page: Rect) {
    drawn(f, &LIGHT, [128; 3], 1.0, page);
}

#[test]
fn the_column_is_the_callers_width_at_the_left_of_the_page_and_held_to_it() {
    let mut f = page();
    laid(&mut f, PAGE);
    assert!(f.is_inline());
    assert_eq!(f.column_rect(), Rect::new(20.0, 10.0, 560.0, 600.0));
    assert_eq!(f.rect(), PAGE);
    assert_eq!(f.body_rect(), PAGE);
    assert_eq!(f.close_rect(), Rect::default());
    assert!(!f.has_nav());
    let narrow = Rect::new(0.0, 0.0, 300.0, 400.0);
    laid(&mut f, narrow);
    assert_eq!(f.column_rect().w, 300.0);
    for w in [f32::NAN, f32::INFINITY, -5.0, 0.0] {
        let mut f = Form::new("", rows()).inline(w);
        laid(&mut f, Rect::new(0.0, 0.0, 1000.0, 300.0));
        assert_eq!(f.column_rect().w, INLINE_COLUMN_W, "{w}");
    }
    assert!(!Form::new("", rows()).is_inline());
}

#[test]
fn rows_have_the_pages_padding_and_never_less_than_the_dialogs_heights() {
    let mut f = page();
    laid(&mut f, PAGE);
    let h = |i: usize| f.rect_of_row(i).h;
    assert_eq!(h(0), 19.0 + INLINE_HEADING_GAP);
    assert_eq!(h(1), 52.0, "a label with help, 9 above and below");
    assert_eq!(h(2), 38.0, "a switch and its room");
    assert_eq!(h(3), 46.0, "a dropdown's row is its control's");
    assert_eq!(h(4), 19.0 + 18.0 + INLINE_HEADING_GAP, "with a description");
    // Inside its card's edge, as wide as the column but for the edge.
    let r = f.rect_of_row(1);
    assert_eq!((r.x, r.w), (21.0, 558.0));
    // The control keeps 14 px of room at the right inside the edge.
    assert_eq!(f.control_rect(1).right(), r.right() - 14.0);
}

#[test]
fn a_groups_card_holds_its_rows_and_the_next_heading_is_the_gap_below_it() {
    let mut f = page();
    laid(&mut f, PAGE);
    let card = f.group_rect(0);
    assert_eq!(card.x, 20.0);
    assert_eq!(card.w, 560.0);
    assert_eq!(card.y, f.rect_of_row(1).y - 1.0);
    assert_eq!(card.bottom(), f.rect_of_row(3).bottom() + 1.0);
    // The heading sits on the card: its block ends where the card starts.
    assert_eq!(f.rect_of_row(0).bottom(), card.y);
    assert_eq!(f.rect_of_row(4).y - card.bottom(), INLINE_GROUP_GAP);
    assert_eq!(f.group_rect(3), Rect::default());
    // A second way: every row's height, each card's two edges and the gaps add up to the page.
    let heights: f32 = (0..f.rows().len()).map(|i| f.rect_of_row(i).h).sum();
    let content = heights + 3.0 * 2.0 + 2.0 * INLINE_GROUP_GAP;
    let last = f.group_rect(2);
    assert_eq!(last.bottom() - f.rect_of_row(0).y, content);
}

#[test]
fn rows_before_the_first_heading_are_a_card_of_their_own() {
    let mut f = Form::new(
        "",
        vec![
            Row::toggle(1, "A", true),
            Row::header("G"),
            Row::toggle(2, "B", false),
        ],
    )
    .inline(400.0);
    laid(&mut f, PAGE);
    assert_eq!(f.rect_of_row(0).y, PAGE.y + 1.0);
    assert_eq!(
        f.rect_of_row(1).y - (f.rect_of_row(0).bottom() + 1.0),
        INLINE_GROUP_GAP
    );
    assert_eq!(f.group_rect(0).y, f.rect_of_row(2).y - 1.0);
}

#[test]
fn a_long_page_scrolls_in_the_rectangle_with_no_cap() {
    let mut v = vec![Row::header("Many")];
    for i in 0..60 {
        v.push(Row::toggle(i, format!("Option {i}"), false));
    }
    let mut f = Form::new("", v).inline(500.0);
    let short = Rect::new(0.0, 0.0, 600.0, 300.0);
    laid(&mut f, short);
    assert!(f.wheel(100.0, 100.0, 1.0e6));
    let end = f.scroll();
    // 60 rows of 38 with 59 lines inside them, two edges and the heading, less the page.
    assert_eq!(end, 25.0 + 2.0 + 60.0 * 38.0 - 300.0);
    assert!(!f.wheel(100.0, 100.0, f32::NAN));
    // A tall page shows everything: nothing to scroll.
    laid(&mut f, Rect::new(0.0, 0.0, 600.0, 5000.0));
    assert_eq!(f.scroll(), 0.0);
    assert!(!f.wheel(100.0, 100.0, 50.0));
}

#[test]
fn escape_and_a_press_outside_close_nothing_and_tab_never_stops_on_a_close_button() {
    let mut f = page();
    laid(&mut f, PAGE);
    assert_eq!(
        f.key(&KeyName::Escape, Mods::default(), None),
        Outcome::Unused
    );
    assert_eq!(f.press(5.0, 5.0, Mods::default(), 1), Outcome::None);
    assert_eq!(f.release(5.0, 5.0), Outcome::None);
    // Tab walks the controls and, past the last, leaves the page; Shift+Tab before the first.
    let mut seen = Vec::new();
    loop {
        let o = f.key(&KeyName::Tab, Mods::default(), None);
        assert!(!f.focus_on_close());
        if o == Outcome::Unused {
            break;
        }
        seen.push(f.focus_id());
        assert!(seen.len() < 20);
    }
    assert_eq!(f.focus_id(), Some(6));
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    while f.key(&KeyName::Tab, shift, None) != Outcome::Unused {}
    assert_eq!(f.focus_id(), Some(1));
    // An open dropdown still closes on Escape first.
    let c = f.control_rect(3);
    f.press(c.cx(), c.cy(), Mods::default(), 1);
    f.release(c.cx(), c.cy());
    assert!(f.popup_open());
    assert_eq!(
        f.key(&KeyName::Escape, Mods::default(), None),
        Outcome::Redraw
    );
    assert!(!f.popup_open());
}

#[test]
fn the_page_beside_the_column_has_no_hover() {
    let mut f = page();
    laid(&mut f, PAGE);
    let r = f.rect_of_row(2);
    assert!(f.pointer_move(r.x + 10.0, r.cy()));
    assert!(f.pointer_move(f.column_rect().right() + 50.0, r.cy()));
    assert!(!f.pointer_move(f.column_rect().right() + 60.0, r.cy()));
}

#[test]
fn controls_answer_inline_as_in_the_dialog() {
    let mut f = page();
    laid(&mut f, PAGE);
    let t = f.control_rect(2);
    f.press(t.cx(), t.cy(), Mods::default(), 1);
    assert_eq!(
        f.release(t.cx(), t.cy()),
        Outcome::Changed {
            id: 2,
            value: Value::Bool(false)
        }
    );
    let b = f.control_rect(8);
    f.press(b.cx(), b.cy(), Mods::default(), 1);
    assert_eq!(f.release(b.cx(), b.cy()), Outcome::Action(6));
}

#[test]
fn descriptions_and_children_are_kept_through_new_rows_and_say_whether_they_exist() {
    let mut f = Form::new("", rows()).inline(560.0);
    assert!(f.describe_group("Colour", "Accent"));
    assert!(!f.describe_group("Nope", "x"));
    assert!(f.show_as_child(5));
    assert!(!f.show_as_child(99));
    f.set_rows(rows());
    laid(&mut f, PAGE);
    assert_eq!(f.rect_of_row(4).h, 19.0 + 18.0 + INLINE_HEADING_GAP);
    assert!(f.describe_group("Colour", ""));
    laid(&mut f, PAGE);
    assert_eq!(f.rect_of_row(4).h, 19.0 + INLINE_HEADING_GAP);
}

#[test]
fn the_cards_are_the_card_fill_with_a_line_edge_and_the_page_is_left_alone() {
    for (pal, fill) in [(&LIGHT, LIGHT.field), (&DARK, DARK.bar)] {
        for scale in [1.0, 1.5] {
            let ground = [7, 99, 7];
            let mut f = page();
            let bmp = drawn(&mut f, pal, ground, scale, PAGE);
            let card = f.group_rect(0);
            let row = f.rect_of_row(2);
            // Between the label and the switch, where nothing else is drawn.
            assert_eq!(pixel(&bmp, card.x + 300.0, row.cy(), scale), fill);
            // The left edge, half way down the card.
            assert_eq!(pixel(&bmp, card.x + 0.2, card.cy(), scale), pal.line);
            // The line between two rows.
            assert_eq!(pixel(&bmp, card.x + 300.0, row.y - 0.5, scale), pal.line);
            // The page right of the column and above the first heading: the caller's.
            assert_eq!(pixel(&bmp, card.right() + 40.0, card.cy(), scale), ground);
            assert_eq!(pixel(&bmp, 200.0, PAGE.y - 5.0, scale), ground);
            // The gap between two cards is the page's too.
            let gap = (card.bottom() + f.rect_of_row(4).y) / 2.0;
            assert_eq!(pixel(&bmp, card.x + 300.0, gap, scale), ground);
        }
    }
}

/// The left-most column that is not the card's fill inside a row's label band.
fn first_ink(bmp: &Bitmap, row: Rect, fill: Rgb, scale: f32) -> f32 {
    let mut x = row.x + 2.0;
    while x < row.x + 200.0 {
        let mut y = row.y + 4.0;
        while y < row.bottom() - 4.0 {
            if pixel(bmp, x, y, scale) != fill {
                return x;
            }
            y += 1.0 / scale;
        }
        x += 1.0 / scale;
    }
    f32::NAN
}

#[test]
fn a_childs_label_starts_further_in_than_its_parents() {
    let mut f = page();
    let bmp = drawn(&mut f, &LIGHT, [128; 3], 1.0, PAGE);
    let parent = first_ink(&bmp, f.rect_of_row(5), LIGHT.field, 1.0);
    let child = first_ink(&bmp, f.rect_of_row(6), LIGHT.field, 1.0);
    let column = f.column_rect().x;
    assert!((parent - column - 15.0).abs() <= 2.0, "{parent}");
    assert!(
        (child - column - INLINE_CHILD_INDENT - 1.0).abs() <= 2.0,
        "{child}"
    );
}

#[test]
fn nonsense_sizes_draw_nothing_and_do_not_panic() {
    for r in [
        Rect::new(0.0, 0.0, 0.0, 0.0),
        Rect::new(0.0, 0.0, -10.0, 50.0),
        Rect::new(f32::NAN, 0.0, 100.0, 100.0),
    ] {
        let mut f = page();
        let mut gfx = Gfx::new();
        let mut bmp = Bitmap::new(50, 50);
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        f.draw(&mut p, &LIGHT, r, true);
        f.press(1.0, 1.0, Mods::default(), 1);
        f.release(1.0, 1.0);
        f.wheel(1.0, 1.0, f32::INFINITY);
    }
    let mut empty = Form::new("", vec![]).inline(500.0);
    laid(&mut empty, PAGE);
    let mut heads = Form::new("", vec![Row::header("A"), Row::header("B")]).inline(500.0);
    laid(&mut heads, PAGE);
    for f in [&mut empty, &mut heads] {
        for (k, shift) in [
            (KeyName::Tab, false),
            (KeyName::Tab, true),
            (KeyName::Up, false),
            (KeyName::Down, false),
        ] {
            let mods = Mods {
                shift,
                ..Mods::default()
            };
            f.key(&k, mods, None);
            f.key(&k, mods, None);
        }
        assert_eq!(f.focus_id(), None);
    }
    assert_eq!(empty.group_rect(0), Rect::default());
}

/// The sheet a person looks at: the page with three groups, a description, a child row, a
/// focused control and an open dropdown that leaves the column, light and dark, at two scales.
#[test]
#[ignore]
fn settings_inline_sheet() {
    for (scale, file) in [
        (1.0, "settings-inline.png"),
        (1.5, "settings-inline-150.png"),
    ] {
        let (w, h) = (1300.0, 560.0);
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (half, pal) in [&LIGHT, &DARK].into_iter().enumerate() {
            let area = Rect::new(half as f32 * w / 2.0, 0.0, w / 2.0, h);
            p.fill(area, pal.popup);
            let page = Rect::new(area.x + 24.0, 24.0, area.w - 36.0, h - 48.0);
            let mut f = page_form();
            f.layout(&mut p, page);
            f.key(&KeyName::Tab, Mods::default(), None);
            let c = f.control_rect(3);
            f.press(c.cx(), c.cy(), Mods::default(), 1);
            f.release(c.cx(), c.cy());
            f.draw(&mut p, pal, page, true);
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
        std::fs::create_dir_all(&out).unwrap();
        bmp.write_png(&out.join(file)).unwrap();
    }
}

fn page_form() -> Form {
    let mut f = Form::new("", rows()).inline(480.0);
    f.describe_group("Colour", "Where the accent comes from");
    f.show_as_child(5);
    f
}
