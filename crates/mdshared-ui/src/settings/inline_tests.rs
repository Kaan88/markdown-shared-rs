//! The form drawn inline ([`Form::inline`]): the page's geometry, its keys and presses, and its
//! pixels. That a form not made inline is unchanged is the frozen tests' job
//! ([`super::unchanged`], [`super::style_tests`]), which run on the same code.
//!
//! The sheet: `cargo test -p mdshared-ui settings_inline_sheet -- --ignored`, then open
//! target/specimen/settings-inline.png and settings-inline-150.png.
//! Run `cargo test -p mdshared-ui settings_two_column_sheet -- --ignored` for the Cleaning
//! arrangement at both scales, in target/specimen/settings-two-columns*.png.

use super::{
    FieldSuffix, Form, INLINE_CHILD_INDENT, INLINE_COLUMN_W, INLINE_GROUP_GAP, INLINE_HEADING_GAP,
    INLINE_TWO_COLUMNS_MIN_W, Outcome, Row, Style, Value,
};
use crate::gfx::{Face, Gfx, Painter, Rect, Rgb};
use crate::keys::{KeyName, Mods};
use crate::theme::{DARK, LIGHT, Palette};
use mdshared_text::Bitmap;

pub(super) fn rows() -> Vec<Row> {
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

pub(super) const PAGE: Rect = Rect {
    x: 20.0,
    y: 10.0,
    w: 700.0,
    h: 600.0,
};

/// The page drawn on a ground of `ground` at `scale`; the form is laid out after.
pub(super) fn drawn(f: &mut Form, pal: &Palette, ground: Rgb, scale: f32, page: Rect) -> Bitmap {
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

pub(super) fn laid(f: &mut Form, page: Rect) {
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

pub(super) const WIDE: Rect = Rect::new(20.0, 10.0, 1042.0, 600.0);

/// The one-column drawing at the start of this change, for the rows in `page()`.
/// Freeze their offsets, card bounds, headings and dividers. The controls use the same
/// row painter as the dialog and the new layout.
fn original_inline_pixels(pal: &Palette, scale: f32) -> Bitmap {
    let mut bmp = Bitmap::new(
        ((PAGE.right() + 20.0) * scale) as u32,
        ((PAGE.bottom() + 20.0) * scale) as u32,
    );
    bmp.clear(pal.page);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    let mut f = page();
    f.layout(&mut p, PAGE);
    f.offs = vec![
        (0.0, 25.0),
        (26.0, 52.0),
        (78.0, 38.0),
        (116.0, 46.0),
        (179.0, 43.0),
        (223.0, 46.0),
        (269.0, 46.0),
        (332.0, 25.0),
        (358.0, 46.0),
    ];
    f.column = Rect::new(PAGE.x, PAGE.y, 560.0, PAGE.h);
    let fill = if pal.dark { pal.bar } else { pal.field };
    let old = p.clip(PAGE);
    for (top, h) in [(25.0, 138.0), (222.0, 94.0), (357.0, 48.0)] {
        p.frame(
            Rect::new(PAGE.x, PAGE.y + top, 560.0, h),
            8.0,
            fill,
            pal.line,
        );
    }
    for top in [78.0, 116.0, 269.0] {
        p.fill(
            Rect::new(PAGE.x + 1.0, PAGE.y + top - 1.0, 558.0, 1.0),
            pal.line,
        );
    }
    for (i, &(top, h)) in f.offs.clone().iter().enumerate() {
        if let Row::Header(text) = &f.rows[i] {
            p.text(
                Face::Semibold,
                14.0,
                PAGE.x,
                PAGE.y + top + 9.5,
                text,
                pal.text,
                560.0,
            );
            if i == 4 {
                p.text(
                    Face::Ui,
                    12.0,
                    PAGE.x,
                    PAGE.y + top + 28.0,
                    "Where the accent comes from",
                    pal.muted,
                    560.0,
                );
            }
        } else {
            let row = Rect::new(PAGE.x + 1.0, PAGE.y + top, 558.0, h);
            assert_eq!(f.rect_of_row(i), row);
            f.draw_row(&mut p, pal, i, row, false, None);
        }
    }
    p.restore(old);
    bmp
}

#[test]
fn inline_without_two_columns_and_the_narrow_fallback_keep_the_original_pixels() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            let old = original_inline_pixels(pal, scale);
            for mut f in [page(), page().with_two_columns()] {
                let actual = drawn(&mut f, pal, pal.page, scale, PAGE);
                assert_eq!(actual.pixels, old.pixels);
            }
        }
    }
}

pub(super) fn toggle_groups(counts: &[usize]) -> Form {
    let mut rows = Vec::new();
    let mut id = 0;
    for (i, &count) in counts.iter().enumerate() {
        rows.push(Row::header(format!("Group {i}")));
        for _ in 0..count {
            id += 1;
            rows.push(Row::toggle(id, format!("Option {id}"), false));
        }
    }
    Form::new("", rows).inline(WIDE.w).with_two_columns()
}

#[test]
fn the_split_matches_summing_each_column_from_scratch_at_every_boundary() {
    let mut bitmap = Bitmap::new(1, 1);
    let mut gfx = Gfx::new();
    let mut painter = Painter::new(&mut bitmap, &mut gfx, 1.0);
    let mut seed = 923_007u32;
    let mut inputs = vec![vec![1, 1, 1], vec![5, 1, 1, 1], vec![1, 1, 1, 5]];
    for n in 2..=10 {
        for _ in 0..10 {
            inputs.push(
                (0..n)
                    .map(|_| {
                        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        ((seed >> 16) as usize % 10) + 1
                    })
                    .collect(),
            );
        }
    }
    for counts in inputs {
        let height = |column: &[usize]| -> usize {
            column.iter().map(|n| 25 + 2 + n * 38).sum::<usize>() + (column.len() - 1) * 14
        };
        let (expected, content) = (1..counts.len())
            .map(|at| {
                let left = height(&counts[..at]);
                let right = height(&counts[at..]);
                (left.abs_diff(right), at, left.max(right))
            })
            .min()
            .map(|(_, at, content)| (at, content))
            .unwrap();
        let mut f = toggle_groups(&counts);
        f.layout(&mut painter, WIDE);
        for g in 0..counts.len() {
            let card = f.group_rect(g);
            let x = if g < expected { WIDE.x } else { WIDE.x + 532.0 };
            assert_eq!((card.x, card.w), (x, 510.0), "{counts:?}");
        }
        assert_eq!(f.group_rect(expected).y, f.group_rect(0).y);
        assert_eq!(f.content, content as f32, "{counts:?}");
    }
}

#[test]
fn both_columns_keep_their_hits_and_tab_order_when_rows_share_a_height() {
    let mut f = toggle_groups(&[2, 2, 2, 2]);
    f.set_disabled(3, Some("Unavailable".into()));
    laid(&mut f, WIDE);
    let left = f.control_rect(1);
    let right = f.control_rect(7);
    assert_eq!(left.y, right.y);
    assert!(left.right() < right.x);
    let mods = Mods::default();
    let gutter_x = f.column_rect().right() + 11.0;
    assert_eq!(f.press(gutter_x, right.cy(), mods, 1), Outcome::None);
    assert_eq!(f.release(gutter_x, right.cy()), Outcome::None);

    for (i, r, id) in [(1, left, 1), (7, right, 5)] {
        assert!(f.rect_of_row(i).contains(r.cx(), r.cy()));
        f.press(r.cx(), r.cy(), mods, 1);
        assert_eq!(
            f.release(r.cx(), r.cy()),
            Outcome::Changed {
                id,
                value: Value::Bool(true)
            }
        );
    }
    assert_eq!(f.focus_id(), Some(5));
    let back = Mods {
        shift: true,
        ..mods
    };
    assert_eq!(f.key(&KeyName::Tab, back, None), Outcome::Redraw);
    assert_eq!(f.focus_id(), Some(5));
    for id in [4, 2, 1] {
        assert_eq!(f.key(&KeyName::Tab, back, None), Outcome::Redraw);
        assert_eq!(f.focus_id(), Some(id));
    }
    assert_eq!(f.key(&KeyName::Tab, back, None), Outcome::Unused);
    for id in [2, 4, 5, 6, 7, 8] {
        assert_eq!(f.key(&KeyName::Tab, mods, None), Outcome::Redraw);
        assert_eq!(f.focus_id(), Some(id));
    }
    assert_eq!(f.key(&KeyName::Tab, mods, None), Outcome::Unused);
    let disabled = f.control_rect(4);
    assert_eq!(
        f.press(disabled.cx(), disabled.cy(), mods, 1),
        Outcome::None
    );
    assert_eq!(f.release(disabled.cx(), disabled.cy()), Outcome::None);
}

#[test]
fn a_resize_switches_at_the_minimum_using_both_width_limits() {
    let mut f = toggle_groups(&[1, 1]);
    let mut narrow = Rect {
        w: INLINE_TWO_COLUMNS_MIN_W - 1.0,
        ..WIDE
    };
    laid(&mut f, narrow);
    assert_eq!(f.group_rect(1).x, WIDE.x);
    narrow.w += 1.0;
    laid(&mut f, narrow);
    assert_eq!(f.column_rect().w, 420.0);
    assert_eq!(f.group_rect(1).x, WIDE.x + 442.0);
    assert_eq!(f.group_rect(1).right(), narrow.right());
    let mut capped = f.inline(INLINE_TWO_COLUMNS_MIN_W - 1.0);
    laid(&mut capped, WIDE);
    assert_eq!(capped.group_rect(1).x, WIDE.x);
}

#[test]
fn wheel_and_keyboard_scroll_both_columns_through_the_taller_one() {
    let mut f = toggle_groups(&[5, 4]);
    let short = Rect { h: 100.0, ..WIDE };
    laid(&mut f, short);
    let (left, right) = (f.group_rect(0), f.group_rect(1));
    assert_eq!(f.current_category(), 0);
    f.jump_to_category(1);
    assert_eq!(f.current_category(), 1);
    assert!(f.wheel(right.cx(), short.cy(), 999.0));
    assert_eq!(f.scroll(), left.bottom() - short.bottom());
    assert_eq!(f.group_rect(0).bottom(), short.bottom());
    assert_eq!(f.group_rect(1).y, right.y - f.scroll());
    assert_eq!(f.current_category(), 0);
    f.key(&KeyName::Down, Mods::default(), None);
    assert_eq!(f.focus_id(), Some(2));
    assert!(short.contains(f.control_rect(2).cx(), f.control_rect(2).cy()));
    for _ in 0..4 {
        f.key(&KeyName::Tab, Mods::default(), None);
    }
    assert_eq!(f.focus_id(), Some(6));
    assert!(short.contains(f.control_rect(7).cx(), f.control_rect(7).cy()));
    assert_eq!(f.scroll(), 0.0);
}

#[test]
fn a_combo_filters_in_the_right_column_and_moves_with_its_field_on_resize() {
    let mut f = Form::new(
        "",
        vec![
            Row::header("Left"),
            Row::toggle(1, "Enabled", true),
            Row::header("Right"),
            Row::text(2, "Model", ""),
        ],
    )
    .inline(WIDE.w)
    .with_two_columns();
    f.show_as_combo(2, [("Alpha", ""), ("Beta", "")]);
    laid(&mut f, WIDE);
    let mods = Mods::default();
    assert_eq!(f.key(&KeyName::Tab, mods, None), Outcome::Redraw);
    assert_eq!(f.key(&KeyName::Tab, mods, None), Outcome::Redraw);
    assert_eq!(f.focus_id(), Some(2));
    f.key(&KeyName::Char('B'), mods, Some("B"));
    laid(&mut f, WIDE);
    let (_, menu) = f.menu.as_ref().unwrap();
    assert_eq!(menu.items.len(), 1);
    let old = menu.rect();
    assert!(old.x >= f.group_rect(1).x);
    laid(&mut f, Rect { w: 800.0, ..WIDE });
    let (_, menu) = f.menu.as_ref().unwrap();
    assert!(menu.rect().x < old.x);
    assert_eq!(menu.items.len(), 1);
    let item = menu.row_rect(0);
    f.press(item.cx(), item.cy(), mods, 1);
    assert_eq!(
        f.release(item.cx(), item.cy()),
        Outcome::Changed {
            id: 2,
            value: Value::Text("Beta".into())
        }
    );
}

#[test]
fn invalid_viewports_draw_nothing_and_empty_groups_do_not_make_an_empty_column() {
    let mut f = toggle_groups(&[1, 1]);
    let mut bmp = Bitmap::new(100, 100);
    bmp.clear(LIGHT.page);
    let before = bmp.pixels.clone();
    let mut gfx = Gfx::new();
    for w in [f32::NAN, f32::INFINITY, -30.0, 0.0] {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        f.draw(&mut p, &LIGHT, Rect::new(0.0, 0.0, w, 100.0), false);
        assert_eq!(f.press(10.0, 10.0, Mods::default(), 1), Outcome::None);
        assert_eq!(bmp.pixels, before);
    }
    for counts in [&[][..], &[0], &[0, 0], &[1], &[0, 1, 0]] {
        let mut f = toggle_groups(counts);
        laid(&mut f, WIDE);
        // Room for two columns: one column's width even with no split.
        assert_eq!(f.column_rect(), Rect { w: 510.0, ..WIDE });
        assert_eq!(f.group_rect(0).w, if counts == [1] { 510.0 } else { 0.0 });
    }
    let mut f = toggle_groups(&[0, 1, 0, 1, 0]);
    laid(&mut f, WIDE);
    assert_eq!(f.group_rect(1).x, WIDE.x);
    assert_eq!(f.group_rect(3).x, WIDE.x + 532.0);
}

fn cleaning() -> Form {
    Form::new(
        "",
        vec![
            Row::header("Cleanup choices"),
            Row::toggle(
                1,
                "Send my own files to the Recycle Bin instead of deleting them",
                true,
            ),
            Row::toggle(2, "Open Cleaners with my usual ticks", true),
            Row::number(3, "Old scan warning after", 60, 1, 240).unit("minutes"),
            Row::header("Keep list"),
            Row::action(4, "Keep during cleanup", "Manage…"),
            Row::header("Privacy and backups"),
            Row::toggle(5, "Show privacy cleaners", false)
                .help("Cookies, history and Explorer’s recent lists. Never ticked for you."),
            Row::action(6, "Registry backups", "Open backup folder"),
            Row::header("Advisor rules"),
            Row::text(7, "Uninstaller", "").placeholder("Path to an .exe (optional)"),
            Row::number(8, "Smallest finding listed", 100, 1, 999).unit("MiB"),
            Row::number(9, "Smallest cleaner part listed", 512, 1, 999).unit("KiB"),
            Row::number(10, "“Not now” hides a finding for", 30, 1, 365).unit("days"),
            Row::header("Idle applications and projects"),
            Row::number(11, "A project counts as idle after", 90, 1, 365).unit("days"),
            Row::number(12, "An application counts as unused after", 180, 1, 365).unit("days"),
            Row::number(13, "A leftover needs no change for", 30, 1, 365).unit("days"),
            Row::number(14, "A leftover’s smallest size", 50, 1, 999).unit("MiB"),
            Row::header("Duplicates"),
            Row::number(15, "Smallest file", 1, 1, 999).unit("MiB"),
            Row::number(16, "How much to read", 50, 1, 999).unit("GiB"),
        ],
    )
    .inline(WIDE.w)
    .with_two_columns()
}

/// The Cleaning screen's six groups and 16 settings, using toolkit controls in each card.
#[test]
#[ignore]
fn settings_two_column_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    for (tone, pal) in [("light", &LIGHT), ("dark", &DARK)] {
        for (scale, suffix) in [(1.0, ""), (1.5, "-150")] {
            let mut f = cleaning().style(Style {
                row_pad_y_help: Some(16.0),
                ..Style::CLASSIC
            });
            f.describe_action(4, "Add and Remove take effect at once, without Save.");
            f.describe_action(6, "Explorer recent lists · 2 Dec 2026 · 41 values");
            f.show_with_suffix(7, FieldSuffix::new().button("Browse…"));
            let area = Rect::new(20.0, 20.0, WIDE.w, 514.0);
            let mut bmp = drawn(&mut f, pal, pal.page, scale, area);
            let left = f.group_rect(0);
            let right = f.group_rect(3);
            assert_eq!(left.y, right.y);
            assert_eq!(right.x - left.right(), 22.0);
            for (g, x) in [
                (0, left.x),
                (1, left.x),
                (2, left.x),
                (3, right.x),
                (4, right.x),
                (5, right.x),
            ] {
                assert_eq!(f.group_rect(g).x, x);
                assert_eq!(f.group_rect(g).w, 510.0);
            }
            let difference = (f.group_rect(2).bottom() - f.group_rect(5).bottom()).abs();
            assert!(difference <= f.group_rect(5).h);
            assert_eq!(f.max_scroll(), 0.0);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            for (i, row) in f
                .rows()
                .iter()
                .enumerate()
                .filter(|(_, r)| r.id().is_some())
            {
                let label_x = f.inline_label_x(i, f.rect_of_row(i));
                let room = f.control_rect(i).x - label_x - 12.0;
                assert!(
                    p.measure(Face::Ui, 13.5, row.label()) <= room,
                    "{}",
                    row.label()
                );
                assert!(
                    p.measure(Face::Ui, 11.5, f.help_of(i)) <= room,
                    "{}",
                    f.help_of(i)
                );
            }
            let x = left.right() + 11.0;
            assert_eq!(pixel(&bmp, x, left.cy(), scale), pal.page);
            bmp.write_png(&out.join(format!("settings-two-columns-{tone}{suffix}.png")))
                .unwrap();
        }
    }
}
