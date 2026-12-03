//! Tests of batch K-mail's menu knobs ([`super`]): the geometry of the row gap, the columns, the
//! filter's narrowing and keys, the pixels of the current row, the pill, the chip, the leads and
//! the filter's header, in both palettes. That a menu that sets none of them draws as it did is
//! `kmail_pin_tests`.
//!
//! The sheets: `cargo test -p mdshared-ui kmail_sheets -- --ignored`, then open
//! target/specimen/kmail-*.png.

use super::super::*;
use super::{LOWER_REBUILDS, tone_colours};
use crate::gfx::{Gfx, mix};
use crate::keys::{KeyName, Mods};
use crate::sections::Sections;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const AREA: Rect = Rect::new(0.0, 0.0, 420.0, 420.0);
const RED: Rgb = [0xd1, 0x34, 0x38];
const BLUE: Rgb = [0x0f, 0x6c, 0xbd];

fn place<T: Clone>(menu: &mut Menu<T>) {
    let mut bmp = Bitmap::new(420, 420);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    menu.place_in(&mut p, AREA);
}

fn draw(menu: &mut Menu<u8>, pal: &Palette) -> Bitmap {
    let mut bmp = Bitmap::new(420, 420);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.fill(AREA, pal.page);
        menu.draw_in(&mut p, pal, AREA);
    }
    bmp
}

fn at(b: &Bitmap, x: f32, y: f32) -> Rgb {
    let o = (y as usize * b.width as usize + x as usize) * 4;
    [b.pixels[o + 2], b.pixels[o + 1], b.pixels[o]]
}

/// The leftmost and rightmost column in `xs` where any pixel of rows `ys` is not `bg`.
fn inked(
    b: &Bitmap,
    xs: std::ops::Range<i32>,
    ys: std::ops::Range<i32>,
    bg: Rgb,
) -> Option<(i32, i32)> {
    let cols: Vec<i32> = xs
        .filter(|&x| ys.clone().any(|y| at(b, x as f32, y as f32) != bg))
        .collect();
    Some((*cols.first()?, *cols.last()?))
}

fn measure(face: Face, size: f32, text: &str) -> f32 {
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    Painter::new(&mut bmp, &mut gfx, 1.0).measure(face, size, text)
}

fn press(m: &mut Menu<u8>, key: KeyName, typed: Option<&str>) -> FilterKey {
    m.filter_key(&key, Mods::default(), typed, false)
}

fn type_in(m: &mut Menu<u8>, text: &str) {
    for c in text.chars() {
        let s = c.to_string();
        assert_eq!(press(m, KeyName::Char(c), Some(&s)), FilterKey::Edited);
    }
}

fn tags() -> Menu<u8> {
    let items = ["Work", "Family", "Travel", "Workshop", "Receipts"]
        .iter()
        .enumerate()
        .map(|(i, n)| Item::new(i as u8, *n))
        .collect();
    Menu::new(items, 20.0, 10.0, false).with_filter("Filter")
}

fn two_lines() -> Vec<MarkedItem<u8>> {
    ["A", "B", "C"]
        .iter()
        .enumerate()
        .map(|(i, n)| Item::new(i as u8, *n).two_line("detail"))
        .collect()
}

// ---- the row gap ------------------------------------------------------------------------------

#[test]
fn a_row_gap_adds_to_the_pitch_and_the_height_and_no_pointer_is_on_it() {
    let mut plain = Menu::new_marked(two_lines(), 20.0, 10.0, false);
    let mut gap = Menu::new_marked(two_lines(), 20.0, 10.0, false).row_gap(2.0);
    place(&mut plain);
    place(&mut gap);
    assert_eq!(plain.row_rect(1).y - plain.row_rect(0).y, 52.0);
    assert_eq!(gap.row_rect(1).y - gap.row_rect(0).y, 54.0);
    assert_eq!(gap.row_rect(2).y - gap.row_rect(1).y, 54.0);
    assert_eq!(
        gap.row_rect(0).y,
        plain.row_rect(0).y,
        "none above the first"
    );
    assert_eq!(gap.rect().h - plain.rect().h, 4.0, "two gaps");
    assert_eq!(gap.span(2, &gap.look()), (5.0 + 2.0 * 54.0, 52.0));
    // The gap is nobody's.
    let between = gap.row_rect(0).bottom() + 1.0;
    assert!(!gap.pointer(60.0, between));
    assert_eq!(gap.hover, None);
    assert!(gap.pointer(60.0, gap.row_rect(1).cy()));
    assert_eq!(gap.hover, Some(1));
    // Nonsense is no gap, and a huge one is held.
    for (given, kept) in [
        (f32::NAN, 0.0),
        (-3.0, 0.0),
        (f32::INFINITY, 0.0),
        (99.0, 32.0),
    ] {
        assert_eq!(
            Menu::new(Vec::<Item<u8>>::new(), 0.0, 0.0, false)
                .row_gap(given)
                .row_gap,
            kept
        );
    }
}

#[test]
fn a_separator_takes_the_place_of_the_gap_before_its_row() {
    let items = vec![
        Item::new(0, "A").into(),
        Item::new(1, "B").sep().into(),
        Item::new(2, "C").into(),
    ];
    let mut m = Menu::new_marked(items, 20.0, 10.0, false).row_gap(3.0);
    place(&mut m);
    assert_eq!(m.row_rect(1).y - m.row_rect(0).bottom(), SEP);
    assert_eq!(m.row_rect(2).y - m.row_rect(1).bottom(), 3.0);
}

// ---- the columns ------------------------------------------------------------------------------

fn marked_icons() -> Vec<Item<u8>> {
    vec![
        Item::new(0, "I").icon(crate::glyph::FOLDER).checked(true),
        Item::new(1, "I").icon(crate::glyph::CLOSE).checked(false),
    ]
}

#[test]
fn the_toolkits_own_columns_given_by_hand_are_the_menu_it_always_drew() {
    for pal in [&LIGHT, &DARK] {
        let mut own = Menu::new(marked_icons(), 20.0, 10.0, false);
        let mut given = Menu::new(marked_icons(), 20.0, 10.0, false).columns(18.0, 38.0, 56.0);
        own.hover = Some(1);
        given.hover = Some(1);
        assert_eq!(draw(&mut own, pal).pixels, draw(&mut given, pal).pixels);
        assert_eq!(own.rect(), given.rect());
    }
}

#[test]
fn the_columns_put_the_check_the_lead_and_the_label_where_they_are_asked() {
    let build = |label_x: f32| {
        let items = vec![
            Item::new(0, "I")
                .checked(true)
                .inline_lead(Lead::Dot(RED), 12.0),
        ];
        Menu::new_marked(items, 20.0, 10.0, false).columns(21.0, 40.0, label_x)
    };
    let pal = &LIGHT;
    let mut m = build(52.0);
    let b = draw(&mut m, pal);
    let r = m.row_rect(0);
    assert_eq!(at(&b, r.x + 40.0, r.cy()), RED, "the dot is centred on 40");
    let y = (r.y as i32 + 6)..(r.bottom() as i32 - 6);
    let (lo, hi) = inked(
        &b,
        (r.x as i32 + 12)..(r.x as i32 + 33),
        y.clone(),
        pal.popup,
    )
    .unwrap();
    assert!((lo + hi) / 2 - r.x as i32 - 21 <= 1 && (lo + hi) / 2 - r.x as i32 - 21 >= -1);
    let (text0, _) = inked(
        &b,
        (r.x as i32 + 46)..(r.x as i32 + 100),
        y.clone(),
        pal.popup,
    )
    .unwrap();
    assert!(
        (text0 - r.x as i32 - 52).abs() <= 3,
        "the label starts near 52: {text0}"
    );
    // The label follows the third column pixel for pixel.
    let mut later = build(60.0);
    let b = draw(&mut later, pal);
    let (text1, _) = inked(&b, (r.x as i32 + 46)..(r.x as i32 + 110), y, pal.popup).unwrap();
    assert_eq!(text1 - text0, 8);
    // A column that is nonsense leaves the menu's own.
    for bad in [f32::NAN, -1.0, 500.0] {
        assert!(
            Menu::new(marked_icons(), 0.0, 0.0, false)
                .columns(bad, 1.0, 2.0)
                .cols
                .is_none()
        );
    }
}

// ---- leads ------------------------------------------------------------------------------------

#[test]
fn a_small_lead_keeps_a_one_line_row_32_high_and_a_lead_without_a_size_is_not_drawn() {
    let tile = Lead::Tile {
        text: String::new(),
        fill: BLUE,
    };
    let pal = &LIGHT;
    let mut with = Menu::new_marked(
        vec![Item::new(0, "Robin").inline_lead(tile.clone(), 20.0)],
        20.0,
        10.0,
        false,
    );
    let b = draw(&mut with, pal);
    let r = with.row_rect(0);
    assert_eq!(r.h, 32.0);
    let (cx, cy) = (r.x + 18.0, r.cy());
    assert_eq!(at(&b, cx, cy), BLUE);
    assert_eq!(at(&b, cx - 8.0, cy - 8.0), BLUE, "inside the tile's corner");
    assert_eq!(at(&b, cx - 11.0, cy), pal.popup, "20 px wide, not 32");
    assert_eq!(at(&b, cx, cy - 11.0), pal.popup);
    // `lead` alone is for a two-line row: a one-line row keeps drawing as it did.
    let mut bare = Menu::new_marked(
        vec![MarkedItem::from(Item::new(0, "Robin")).lead(tile)],
        20.0,
        10.0,
        false,
    );
    let mut none = Menu::new_marked(vec![Item::new(0, "Robin").into()], 20.0, 10.0, false);
    assert_eq!(draw(&mut bare, pal).pixels, draw(&mut none, pal).pixels);
    assert_eq!(bare.rect(), none.rect());
}

#[test]
fn a_dot_lead_is_a_circle_of_its_colour_as_wide_as_its_square_up_to_twelve() {
    let pal = &LIGHT;
    for (size, drawn) in [(8.0, 8.0), (12.0, 12.0), (20.0, 12.0)] {
        let mut m = Menu::new_marked(
            vec![Item::new(0, "").inline_lead(Lead::Dot(RED), size)],
            20.0,
            10.0,
            false,
        );
        let b = draw(&mut m, pal);
        let r = m.row_rect(0);
        let (cx, cy) = (r.x + 18.0, r.cy());
        assert_eq!(at(&b, cx, cy), RED);
        assert_eq!(
            at(&b, cx - drawn / 2.0 + 1.0, cy),
            RED,
            "{size}: its left edge"
        );
        assert_eq!(
            at(&b, cx - drawn / 2.0 - 1.0, cy),
            pal.popup,
            "{size}: past it"
        );
        assert_ne!(
            at(&b, cx - drawn / 2.0 + 1.0, cy - drawn / 2.0 + 1.0),
            RED,
            "a circle, not a box"
        );
    }
    // A disabled row's dot is faded to half.
    let mut off = Menu::new_marked(
        vec![
            Item::new(0, "")
                .enabled(false)
                .inline_lead(Lead::Dot(RED), 12.0),
        ],
        20.0,
        10.0,
        false,
    );
    let b = draw(&mut off, pal);
    let r = off.row_rect(0);
    let faded = mix(pal.popup, RED, 0.5);
    let got = at(&b, r.x + 18.0, r.cy());
    assert!(
        got.iter().zip(faded).all(|(a, b)| a.abs_diff(b) <= 1),
        "{got:?} {faded:?}"
    );
    // In a two-line row the dot is centred in the lead's square.
    let mut two = Menu::new_marked(
        vec![Item::new(0, "").two_line("").lead(Lead::Dot(RED))],
        20.0,
        10.0,
        false,
    );
    let b = draw(&mut two, pal);
    let r = two.row_rect(0);
    assert_eq!(at(&b, r.x + 10.0 + 16.0, r.cy()), RED);
    assert_eq!(
        at(&b, r.x + 10.0 + 16.0 - 8.0, r.cy()),
        pal.popup,
        "12 px, not 32"
    );
}

#[test]
fn a_lead_of_the_old_size_draws_the_pixels_it_drew_before_it_was_scaled() {
    // The tile's text and glyph scale with its square; at the toolkit's 32 the scale is 1.
    let pal = &LIGHT;
    for lead in [
        Lead::Tile {
            text: "RA".into(),
            fill: BLUE,
        },
        Lead::Icon {
            glyph: crate::glyph::FOLDER,
            fill: BLUE,
        },
    ] {
        let mut a = Menu::new_marked(
            vec![Item::new(0, "x").two_line("y").lead(lead.clone())],
            20.0,
            10.0,
            false,
        );
        let mut b = Menu::new_marked(
            vec![Item::new(0, "x").two_line("y").lead(lead)],
            20.0,
            10.0,
            false,
        );
        assert_eq!(draw(&mut a, pal).pixels, draw(&mut b, pal).pixels);
    }
}

// ---- the current row, the pill, the chip, the check --------------------------------------------

#[test]
fn the_current_row_is_lit_with_an_accent_bar_and_shows_no_check() {
    for pal in [&LIGHT, &DARK] {
        let items = vec![
            Item::new(0, "A").two_line("a").checked(true).current(),
            Item::new(1, "B").two_line("b").checked(true),
        ];
        let mut m = Menu::new_marked(items, 20.0, 10.0, false);
        let b = draw(&mut m, pal);
        let (cur, other) = (m.row_rect(0), m.row_rect(1));
        assert!(m.is_current(0) && !m.is_current(1) && !m.is_current(9));
        assert_eq!(m.hover, None);
        assert_eq!(at(&b, cur.x + 150.0, cur.y + 3.0), pal.hover, "lit at rest");
        assert_eq!(at(&b, other.x + 150.0, other.y + 3.0), pal.popup);
        assert_eq!(at(&b, cur.x + 3.0, cur.cy()), pal.accent, "the bar");
        assert_ne!(at(&b, cur.x + 10.0, cur.y + 4.0), pal.accent);
        // The other row's check is at its right edge; the current row has none there.
        let mark = |r: Rect| {
            inked(
                &b,
                (r.right() as i32 - 22)..(r.right() as i32 - 2),
                (r.y as i32 + 8)..(r.bottom() as i32 - 8),
                pal.popup,
            )
        };
        let on_hover = |r: Rect| {
            inked(
                &b,
                (r.right() as i32 - 22)..(r.right() as i32 - 2),
                (r.y as i32 + 8)..(r.bottom() as i32 - 8),
                pal.hover,
            )
        };
        assert!(mark(other).is_some());
        assert_eq!(on_hover(cur), None, "no check on the current row");
    }
}

#[test]
fn a_current_row_that_is_also_lit_by_the_pointer_has_one_fill() {
    let pal = &LIGHT;
    let mut m = Menu::new_marked(
        vec![Item::new(0, "A").two_line("a").current()],
        20.0,
        10.0,
        false,
    );
    place(&mut m);
    let r = m.row_rect(0);
    assert!(m.pointer(r.cx(), r.cy()));
    let b = draw(&mut m, pal);
    assert_eq!(at(&b, r.x + 150.0, r.y + 3.0), pal.hover);
    assert_eq!(at(&b, r.x + 3.0, r.cy()), pal.accent);
}

#[test]
fn a_hint_pill_is_a_quiet_rounded_box_round_the_hint() {
    for pal in [&LIGHT, &DARK] {
        let mut plain = Menu::new_marked(
            vec![Item::new(0, "A").hint("12").two_line("a")],
            20.0,
            10.0,
            false,
        );
        let mut pill = Menu::new_marked(
            vec![Item::new(0, "A").hint("12").two_line("a").hint_pill()],
            20.0,
            10.0,
            false,
        );
        let (a, b) = (draw(&mut plain, pal), draw(&mut pill, pal));
        assert!(!plain.has_hint_pill(0) && pill.has_hint_pill(0) && !pill.has_hint_pill(7));
        let r = pill.row_rect(0);
        let w = measure(Face::Ui, 11.5, "12") + 14.0;
        let left = r.right() - 10.0 - w;
        let fill = mix(pal.popup, pal.text, if pal.dark { 0.14 } else { 0.08 });
        assert_eq!(
            at(&b, left + w / 2.0, r.cy() - 8.5),
            fill,
            "the pill's top edge"
        );
        assert_eq!(at(&a, left + w / 2.0, r.cy() - 8.5), pal.popup);
        assert_eq!(
            at(&b, left - 2.0, r.cy()),
            pal.popup,
            "nothing past its left"
        );
        assert_eq!(
            at(&b, left + 0.5, r.cy() - 8.5),
            pal.popup,
            "its corner is round"
        );
        // A hint that is not a pill keeps the width it had: the pill takes the same room.
        assert_eq!(plain.rect().w, pill.rect().w);
    }
}

#[test]
fn a_chip_follows_the_detail_line_in_its_tone_and_makes_the_row_two_lines_high() {
    let pal = &LIGHT;
    let mut m = Menu::new_marked(
        vec![
            Item::new(0, "Robin").chip("Sign in again", ChipTone::Warning),
            Item::new(1, "Robin")
                .two_line("robin@example.com")
                .chip("Off", ChipTone::Error),
            Item::new(2, "Robin").two_line("x"),
        ],
        20.0,
        10.0,
        false,
    );
    let b = draw(&mut m, pal);
    assert_eq!(m.row_chip(0), Some(("Sign in again", ChipTone::Warning)));
    assert_eq!(m.row_chip(2), None);
    assert_eq!(m.row_rect(0).h, TWO_LINE_H);
    // No detail: the chip is at the text's left; with one, after it and a gap.
    let r = m.row_rect(0);
    let w = measure(Face::Semibold, 11.0, "Sign in again") + 14.0;
    let ink = crate::infobar::severity_colors_in(crate::infobar::Severity::Warning, pal, false).ink;
    let fill = mix(pal.popup, ink, 0.12);
    let x = r.x + 52.0;
    assert_eq!(at(&b, x + w / 2.0, r.cy() + 9.0 - 7.5), fill);
    assert_eq!(at(&b, x + w + 2.0, r.cy() + 9.0), pal.popup);
    assert_eq!(at(&b, x - 3.0, r.cy() + 9.0), pal.popup);
    let r = m.row_rect(1);
    let before = measure(Face::Ui, DETAIL_TEXT, "robin@example.com") + 8.0;
    let w = measure(Face::Semibold, 11.0, "Off") + 14.0;
    let error = crate::infobar::severity_colors_in(crate::infobar::Severity::Error, pal, false).ink;
    assert_eq!(
        at(&b, r.x + 52.0 + before + w / 2.0, r.cy() + 9.0 - 7.5),
        mix(pal.popup, error, 0.12)
    );
    // A chip widens the menu to hold it.
    let long = |chip: &str| {
        let mut m = Menu::new_marked(
            vec![Item::new(0, "A").chip(chip, ChipTone::Neutral)],
            20.0,
            10.0,
            false,
        );
        place(&mut m);
        m.rect().w
    };
    assert!(
        long("A rather long chip indeed, yes it is, quite so, wide, wider, widest") > long("x")
    );
}

#[test]
fn every_chip_tone_has_its_own_ink() {
    let tones = [
        ChipTone::Neutral,
        ChipTone::Info,
        ChipTone::Success,
        ChipTone::Warning,
        ChipTone::Error,
    ];
    for pal in [&LIGHT, &DARK] {
        let inks: Vec<_> = tones.iter().map(|t| tone_colours(pal, *t, false)).collect();
        for (i, a) in inks.iter().enumerate() {
            for b in &inks[i + 1..] {
                assert_ne!(a.1, b.1);
            }
        }
    }
}

#[test]
fn a_check_shows_on_a_row_of_any_kind_and_never_on_a_heading() {
    let pal = &LIGHT;
    let mut m = Menu::new_marked(
        vec![
            Item::new(0, "A").two_line("a").checked(true),
            Item::new(1, "B").heading().checked(true),
            Item::new(2, "C").danger().checked(true),
            Item::new(3, "D").radio(false).checked(true),
        ],
        20.0,
        10.0,
        false,
    );
    let b = draw(&mut m, pal);
    assert!(m.items[0].checked && !m.items[1].checked && m.items[2].checked);
    assert!(m.items[0].checkable && !m.items[1].checkable);
    let r = m.row_rect(0);
    let right = |r: Rect| {
        inked(
            &b,
            (r.right() as i32 - 22)..(r.right() as i32 - 2),
            (r.y as i32 + 8)..(r.bottom() as i32 - 8),
            pal.popup,
        )
    };
    assert!(right(r).is_some(), "a two-line row's mark");
    let left = |r: Rect| {
        inked(
            &b,
            (r.x as i32 + 10)..(r.x as i32 + 26),
            (r.y as i32 + 8)..(r.bottom() as i32 - 8),
            pal.popup,
        )
    };
    assert!(
        left(m.row_rect(2)).is_some(),
        "a danger row's mark in the check column"
    );
    assert!(left(m.row_rect(3)).is_some());
}

// ---- the filter -------------------------------------------------------------------------------

#[test]
fn typing_narrows_the_rows_to_those_with_every_word_and_the_rest_take_no_room() {
    let mut m = tags();
    place(&mut m);
    let (full_w, full_h) = (m.rect().w, m.rect().h);
    assert_eq!(full_h, FILTER_H + 2.0 * 5.0 + 5.0 * 32.0);
    assert_eq!(m.row_rect(0).y, m.rect().y + FILTER_H + 5.0);
    type_in(&mut m, "wor");
    place(&mut m);
    assert_eq!(m.query(), "wor");
    let shown: Vec<bool> = (0..6).map(|i| m.is_shown(i)).collect();
    assert_eq!(shown, [true, false, false, true, false, false]);
    assert_eq!(m.rect().h, FILTER_H + 10.0 + 64.0);
    assert_eq!(
        m.rect().w,
        full_w,
        "the menu keeps its width while it is typed in"
    );
    assert_eq!(m.row_rect(1).h, 0.0);
    assert_eq!(
        m.row_rect(3).y,
        m.row_rect(0).bottom(),
        "the matches sit together"
    );
    // Every word, in any order and case; a word that is nowhere shows nothing.
    m.set_query("  SHOP  work ");
    place(&mut m);
    assert_eq!((0..5).filter(|&i| m.is_shown(i)).collect::<Vec<_>>(), [3]);
    m.set_query("zzz");
    place(&mut m);
    assert_eq!((0..5).filter(|&i| m.is_shown(i)).count(), 0);
    assert_eq!(m.rect().h, FILTER_H + 10.0);
    m.set_query("   ");
    place(&mut m);
    assert_eq!(m.rect().h, full_h, "a query of spaces narrows nothing");
}

#[test]
fn a_filter_reads_labels_as_they_are_drawn_and_hides_headings_and_separators() {
    let items = vec![
        Item::new(0, "Tags").heading(),
        Item::new(1, "&Work").into(),
        Item::new(2, "Fam&ily").sep().into(),
    ];
    let mut m = Menu::new_marked(items, 20.0, 10.0, false)
        .access_keys(true)
        .with_filter("Filter");
    place(&mut m);
    let plain_h = m.rect().h;
    m.set_query("work");
    place(&mut m);
    assert!(m.is_shown(1) && !m.is_shown(0) && !m.is_shown(2));
    assert_eq!(
        m.rect().h,
        FILTER_H + 10.0 + 32.0,
        "no heading, no separator"
    );
    assert!(plain_h > m.rect().h);
    assert_eq!(m.access_key('i'), None, "a hidden row has no access key");
    m.set_query("");
    place(&mut m);
    assert_eq!(m.access_key('i'), Some(2));
}

#[test]
fn down_moves_into_the_list_over_the_rows_on_show_and_up_from_the_first_goes_back() {
    let mut m = tags();
    m.items[3].enabled = false;
    place(&mut m);
    assert!(m.filter_focused());
    type_in(&mut m, "wor");
    assert_eq!(press(&mut m, KeyName::Down, None), FilterKey::Moved);
    assert_eq!(m.hover, Some(0));
    assert!(!m.filter_focused());
    // Row 3 matches but is disabled: the list is one row, and it wraps onto itself.
    assert_eq!(press(&mut m, KeyName::Down, None), FilterKey::Moved);
    assert_eq!(m.hover, Some(0));
    assert_eq!(press(&mut m, KeyName::Up, None), FilterKey::Moved);
    assert_eq!(m.hover, None);
    assert!(m.filter_focused());
    assert_eq!(press(&mut m, KeyName::Up, None), FilterKey::Unused);
    // With the rows all back, Down walks them and Up walks back.
    m.set_query("");
    place(&mut m);
    for want in [0, 1, 2, 4] {
        press(&mut m, KeyName::Down, None);
        assert_eq!(m.hover, Some(want), "row 3 is disabled");
    }
    press(&mut m, KeyName::Up, None);
    assert_eq!(m.hover, Some(2));
    // Nothing to light: Down is the application's.
    m.set_query("zzz");
    assert_eq!(press(&mut m, KeyName::Down, None), FilterKey::Unused);
}

#[test]
fn escape_empties_the_query_before_it_closes_the_menu() {
    let mut m = tags();
    type_in(&mut m, "wor");
    press(&mut m, KeyName::Down, None);
    assert_eq!(press(&mut m, KeyName::Escape, None), FilterKey::Cleared);
    assert_eq!((m.query(), m.hover), ("", None));
    place(&mut m);
    assert!(m.is_shown(1), "the rows are back");
    assert_eq!(
        press(&mut m, KeyName::Escape, None),
        FilterKey::Unused,
        "now it closes"
    );
    // A held Escape that has emptied the query does not close the menu on its repeats.
    assert_eq!(
        m.filter_key(&KeyName::Escape, Mods::default(), None, true),
        FilterKey::Moved
    );
}

#[test]
fn enter_lights_the_top_match_for_the_application_to_choose() {
    let mut m = tags();
    type_in(&mut m, "shop");
    assert_eq!(press(&mut m, KeyName::Enter, None), FilterKey::Unused);
    assert_eq!(m.chosen(), Some(3));
    assert_eq!(m.activate(), Some((3, false)));
    // Nothing matches: nothing to choose.
    let mut none = tags();
    type_in(&mut none, "zzz");
    assert_eq!(press(&mut none, KeyName::Enter, None), FilterKey::Unused);
    assert_eq!(none.chosen(), None);
    // Enter on a lit row is the application's as it stands.
    let mut lit = tags();
    press(&mut lit, KeyName::Down, None);
    assert_eq!(press(&mut lit, KeyName::Enter, None), FilterKey::Unused);
    assert_eq!(lit.hover, Some(0));
    assert_eq!(press(&mut lit, KeyName::Tab, None), FilterKey::Unused);
}

#[test]
fn text_typed_in_the_list_goes_to_the_field_and_a_space_chooses() {
    let mut m = tags();
    press(&mut m, KeyName::Down, None);
    assert_eq!(press(&mut m, KeyName::Space, Some(" ")), FilterKey::Unused);
    assert_eq!(m.hover, Some(0), "Space is the row's");
    assert_eq!(
        press(&mut m, KeyName::Char('r'), Some("r")),
        FilterKey::Edited
    );
    assert_eq!((m.query(), m.hover), ("r", None));
    // A key that is not text, with a row lit, is the application's.
    press(&mut m, KeyName::Down, None);
    assert_eq!(press(&mut m, KeyName::Home, None), FilterKey::Unused);
    assert_eq!(press(&mut m, KeyName::Left, None), FilterKey::Unused);
    assert_eq!(
        m.filter_key(
            &KeyName::Char('a'),
            Mods {
                ctrl: true,
                ..Mods::default()
            },
            Some("a"),
            false
        ),
        FilterKey::Unused
    );
    // In the field, editing keys edit and moving keys move.
    press(&mut m, KeyName::Up, None);
    assert_eq!(press(&mut m, KeyName::Left, None), FilterKey::Moved);
    assert_eq!(
        press(&mut m, KeyName::Backspace, None),
        FilterKey::Moved,
        "nothing to delete"
    );
    assert_eq!(press(&mut m, KeyName::End, None), FilterKey::Moved);
    assert_eq!(press(&mut m, KeyName::Backspace, None), FilterKey::Edited);
    assert_eq!(m.query(), "");
    assert_eq!(press(&mut m, KeyName::F(5), None), FilterKey::Unused);
}

#[test]
fn a_menu_with_no_filter_leaves_every_key_to_the_application() {
    let mut m = Menu::new(vec![Item::new(0u8, "A")], 0.0, 0.0, false);
    for key in [
        KeyName::Down,
        KeyName::Escape,
        KeyName::Enter,
        KeyName::Char('a'),
    ] {
        assert_eq!(press(&mut m, key, Some("a")), FilterKey::Unused);
    }
    assert!(!m.has_filter() && !m.filter_focused() && m.query().is_empty());
    assert_eq!(m.filter_rect(), Rect::default());
    assert!(m.filter_field_mut().is_none());
    m.set_query("x");
    assert!(m.is_shown(0) && !m.is_shown(1));
    assert_eq!(m.rect().h, 0.0);
}

#[test]
fn a_hidden_row_is_not_found_by_the_pointer_the_keys_or_a_choice() {
    let mut m = tags();
    m.set_query("wor");
    place(&mut m);
    let r3 = m.row_rect(3);
    assert!(m.pointer(r3.cx(), r3.cy()));
    assert_eq!(
        m.hover,
        Some(3),
        "the row that moved up is under the pointer"
    );
    m.step(true);
    assert_eq!(m.hover, Some(0), "the keys pass over what is hidden");
    assert!(!m.highlight(1));
    assert_eq!(m.hover, Some(0));
    // A row lit and then hidden by the query is let go at the next placement.
    m.hover = Some(1);
    assert_eq!(m.chosen(), None);
    place(&mut m);
    assert_eq!(m.hover, None);
}

#[test]
fn the_header_stays_while_the_rows_scroll_under_it_and_a_lit_row_is_brought_into_view() {
    let items = (0..30)
        .map(|i| Item::new(i as u8, format!("Row {i}")))
        .collect();
    let mut m = Menu::new(items, 20.0, 10.0, false).with_filter("Filter");
    let area = Rect::new(0.0, 0.0, 420.0, 200.0);
    let draw_at = |m: &mut Menu<u8>| {
        let mut bmp = Bitmap::new(420, 200);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.fill(area, LIGHT.page);
        m.draw_in(&mut p, &LIGHT, area);
        bmp
    };
    draw_at(&mut m);
    let field = m.filter_rect();
    assert_eq!(
        field,
        Rect::new(m.rect().x + 8.0, m.rect().y + 8.0, m.rect().w - 16.0, 32.0)
    );
    assert!(m.scrolls());
    assert_eq!(m.row_rect(0).y, m.rect().y + FILTER_H + 5.0);
    assert!(m.scroll_by(1000.0));
    let b = draw_at(&mut m);
    assert_eq!(m.filter_rect(), field, "the field does not scroll");
    let last = m.row_rect(29);
    assert_eq!(
        last.bottom(),
        m.rect().bottom() - 5.0,
        "the last row ends at the pad"
    );
    assert_eq!(at(&b, field.right() - 12.0, field.cy()), LIGHT.field);
    // The rows are cut off under the header: row 0 is above it, and nothing of it shows there.
    assert!(m.row_rect(0).y < m.rect().y + FILTER_H);
    assert_eq!(
        at(&b, m.rect().x + 40.0, m.rect().y + FILTER_H - 3.0),
        LIGHT.popup
    );
    // The keyboard reaching row 0 scrolls back to it, whole, below the header.
    m.highlight(0);
    draw_at(&mut m);
    assert_eq!(m.row_rect(0).y, m.rect().y + FILTER_H + 5.0);
    m.highlight(15);
    draw_at(&mut m);
    let r = m.row_rect(15);
    assert!(r.y >= m.rect().y + FILTER_H + 5.0 && r.bottom() <= m.rect().bottom() - 5.0);
}

#[test]
fn the_pointer_over_the_header_lights_no_row_hidden_under_it() {
    let items = (0..30)
        .map(|i| Item::new(i as u8, format!("Row {i}")))
        .collect();
    let mut m = Menu::new(items, 20.0, 10.0, false).with_filter("Filter");
    let area = Rect::new(0.0, 0.0, 420.0, 200.0);
    let mut bmp = Bitmap::new(420, 200);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    m.draw_in(&mut p, &LIGHT, area);
    m.scroll_by(60.0);
    m.draw_in(&mut p, &LIGHT, area);
    let f = m.filter_rect();
    assert!(m.row_rect(0).contains(f.cx(), f.cy()) || m.row_rect(1).contains(f.cx(), f.cy()));
    assert!(!m.pointer(f.cx(), f.cy()));
    assert_eq!(m.hover, None);
    assert!(m.filter_focused());
}

#[test]
fn a_pointer_does_not_light_a_row_the_query_just_hid_and_an_access_key_skips_hidden_twins() {
    let mut m = tags();
    place(&mut m);
    let r1 = m.row_rect(1);
    m.set_query("wor");
    assert!(
        !m.pointer(r1.cx(), r1.cy()),
        "the old rectangles are not trusted"
    );
    assert_eq!(m.hover, None);
    let items = vec![Item::new(0, "&Apple"), Item::new(1, "&Axe")];
    let mut a = Menu::new(items, 0.0, 0.0, false)
        .access_keys(true)
        .with_filter("f");
    a.set_query("axe");
    assert_eq!(a.access_key('a'), Some(1));
}

#[test]
fn the_filter_field_is_drawn_focused_until_a_row_is_lit_and_shows_its_placeholder() {
    for pal in [&LIGHT, &DARK] {
        let mut m = tags();
        let b = draw(&mut m, pal);
        let f = m.filter_rect();
        assert_eq!(
            at(&b, f.x + 40.0, f.bottom() - 1.0),
            pal.accent,
            "the focused line"
        );
        let (lo, _) = inked(
            &b,
            (f.x as i32 + 26)..(f.right() as i32 - 4),
            (f.y as i32 + 8)..(f.bottom() as i32 - 8),
            pal.field,
        )
        .unwrap();
        assert!(lo < f.x as i32 + 40, "the placeholder is drawn");
        m.highlight(0);
        let b = draw(&mut m, pal);
        assert_ne!(at(&b, f.x + 40.0, f.bottom() - 1.0), pal.accent);
        assert_eq!(
            at(&b, f.x + 40.0, m.rect().y + FILTER_H - 1.0),
            pal.popup_line,
            "the line under the header"
        );
    }
}

#[test]
fn the_filter_field_is_the_applications_for_its_pointer_and_text() {
    let mut m = tags();
    draw(&mut m, &LIGHT);
    let f = m.filter_rect();
    let field = m.filter_field_mut().unwrap();
    assert_eq!(
        field.press(f, f.x + 40.0, f.cy()),
        crate::controls::field::Hit::Text
    );
    field.field_mut().insert("fam");
    assert_eq!(m.query(), "fam");
    place(&mut m);
    assert_eq!((0..5).filter(|&i| m.is_shown(i)).collect::<Vec<_>>(), [1]);
    assert!(m.has_filter());
}

// ---- the sheet --------------------------------------------------------------------------------

/// Writes `draw`'s page, `w` x `h` logical px, as target/specimen/kmail-{name}-{light,dark}-{100,150}.png.
fn sheet(name: &str, (w, h): (f32, f32), draw: impl Fn(&mut Painter, &Palette, Rect)) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&dir).unwrap();
    for (pal, theme) in [(&LIGHT, "light"), (&DARK, "dark")] {
        for (scale, tag) in [(1.0, "100"), (1.5, "150")] {
            let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            let mut gfx = Gfx::new();
            {
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                let area = Rect::new(0.0, 0.0, w, h);
                p.fill(area, pal.page);
                draw(&mut p, pal, area);
            }
            bmp.write_png(&dir.join(format!("kmail-{name}-{theme}-{tag}.png")))
                .unwrap();
        }
    }
}

/// The four things batch K-mail is for, drawn for a person to look at: the account switcher, the
/// tag flyout, a mail list of rows of two heights, and a Send dialog with a split Send button.
/// `cargo test -p mdshared-ui kmail_sheets -- --ignored`.
#[test]
#[ignore = "writes target/specimen/kmail-*.png for a person to look at"]
fn kmail_sheets() {
    sheet("accounts", (380.0, 330.0), |p, pal, area| {
        let mut m = account_switcher();
        m.hover = Some(2);
        m.draw_in(p, pal, area);
    });
    sheet("tags", (520.0, 290.0), |p, pal, area| {
        tag_flyout(10.0).draw_in(p, pal, area);
        let mut typed = tag_flyout(270.0);
        typed.set_query("r");
        typed.draw_in(p, pal, area);
    });
    sheet("list", (460.0, 420.0), mail_list);
    sheet("send", (520.0, 260.0), send_dialog);
}

/// A mail list of rows 76 px high, and 78 with a tag line, drawn over [`Sections`].
fn mail_list(p: &mut Painter, pal: &Palette, area: Rect) {
    let rows = [
        (
            "Robin Ashgrove",
            "Quarterly numbers",
            "Attached are the figures we discussed on Tuesday, with the notes.",
            None,
        ),
        (
            "Support desk",
            "Re: your ticket 4412",
            "We have looked at the report and the fix will ship with the next release.",
            Some("Work"),
        ),
        (
            "Marta Lindqvist",
            "Lunch on Friday?",
            "There is a new place by the station that does a very good soup.",
            None,
        ),
        (
            "Receipts",
            "Your order has shipped",
            "It should arrive in three to five working days at the address on file.",
            Some("Receipts"),
        ),
        (
            "Newsletter",
            "This week in Rust",
            "The compiler team writes about the new borrow checker and what it means.",
            None,
        ),
    ];
    let heights = rows.iter().map(|r| if r.3.is_some() { 78.0 } else { 76.0 });
    let list = Sections::from_heights(area.h, heights);
    for i in list.visible() {
        let r = list.rect(area, i);
        let (from, subject, preview, tag) = rows[i];
        if i == 1 {
            p.fill(r, pal.on);
            p.fill(Rect::new(r.x, r.y + 8.0, 3.0, r.h - 16.0), pal.accent);
        }
        p.text(
            Face::Semibold,
            13.5,
            r.x + 16.0,
            r.y + 15.0,
            from,
            pal.text,
            r.w - 90.0,
        );
        p.text_right(
            Face::Ui,
            11.5,
            r.right() - 16.0,
            r.y + 15.0,
            "10:42",
            pal.faint,
        );
        p.text(
            Face::Ui,
            13.0,
            r.x + 16.0,
            r.y + 33.0,
            subject,
            pal.text,
            r.w - 32.0,
        );
        p.text(
            Face::Ui,
            12.0,
            r.x + 16.0,
            r.y + 51.0,
            preview,
            pal.muted,
            r.w - 32.0,
        );
        if let Some(tag) = tag {
            let w = p.measure(Face::Semibold, 10.5, tag) + 14.0;
            let chip = Rect::new(r.x + 16.0, r.bottom() - 17.0, w, 13.0);
            p.rbox(chip, 7.0, mix(pal.page, pal.accent, 0.2));
            p.text_center(Face::Semibold, 10.5, chip, tag, pal.accent);
        }
        p.fill(Rect::new(r.x, r.bottom() - 1.0, r.w, 1.0), pal.line);
    }
}

/// A Send dialog: a card with the 72 px footer, a Cancel button, and a split Send button made of
/// Send (rounded on the left) and its caret (rounded on the right).
fn send_dialog(p: &mut Painter, pal: &Palette, area: Rect) {
    use crate::controls::button::{
        self, Corners, Kind, Look, draw_corners, draw_with_icon_corners,
    };
    let card = Rect::new(20.0, 20.0, area.w - 40.0, area.h - 40.0);
    let footer = crate::overlay::draw_dialog_card_footer(
        p,
        pal,
        card,
        10.0,
        None,
        crate::overlay::DIALOG_FOOTER_TALL,
    );
    p.text(
        Face::Semibold,
        16.0,
        card.x + 24.0,
        card.y + 34.0,
        "Send this message?",
        pal.text,
        400.0,
    );
    p.text(
        Face::Ui,
        13.0,
        card.x + 24.0,
        card.y + 64.0,
        "It has no subject and one attachment.",
        pal.muted,
        400.0,
    );
    let y = footer.y + (footer.h - button::HEIGHT) / 2.0;
    let caret = Rect::new(footer.right() - 24.0 - 32.0, y, 32.0, button::HEIGHT);
    let send = Rect::new(caret.x - 104.0, y, 104.0, button::HEIGHT);
    let cancel = Rect::new(send.x - 12.0 - 90.0, y, 90.0, button::HEIGHT);
    let hover = Look {
        hovered: true,
        ..Look::default()
    };
    draw_corners(
        p,
        pal,
        cancel,
        "Cancel",
        Kind::Secondary,
        Look::default(),
        Corners::ALL,
    );
    draw_with_icon_corners(
        p,
        pal,
        send,
        Some(crate::glyph::SEND),
        "Send",
        Kind::Primary,
        hover,
        Corners::LEFT,
    );
    draw_with_icon_corners(
        p,
        pal,
        caret,
        Some(crate::glyph::DOWN),
        "",
        Kind::Primary,
        Look::default(),
        Corners::RIGHT,
    );
    // The seam between the two halves.
    let seam = mix(pal.accent, pal.on_accent, 0.4);
    p.fill(
        Rect::new(caret.x, y + 6.0, 1.0, button::HEIGHT - 12.0),
        seam,
    );
}

/// The account switcher: two-line rows 2 px apart, the current one lit, an unread pill, a
/// chip, and a one-line row with a tile.
fn account_switcher() -> Menu<u8> {
    let tile = |t: &str, fill| Lead::Tile {
        text: t.into(),
        fill,
    };
    let mut m = Menu::new_marked(
        vec![
            Item::new(0, "Accounts").heading(),
            Item::new(1, "Robin Ashgrove")
                .hint("12")
                .two_line("robin@example.com")
                .lead(tile("RA", [0x0f, 0x6c, 0xbd]))
                .hint_pill()
                .current(),
            Item::new(2, "Support desk")
                .hint("3")
                .two_line("support@example.org")
                .lead(tile("SD", [0xc2, 0x39, 0xb3]))
                .hint_pill(),
            Item::new(3, "Old mailbox")
                .chip("Sign in again", ChipTone::Warning)
                .lead(tile("OM", [0x5c, 0x5c, 0x5c])),
            Item::new(4, "Add account…")
                .sep()
                .inline_lead(tile("+", [0x80, 0x80, 0x80]), 20.0),
        ],
        20.0,
        10.0,
        false,
    )
    .row_gap(2.0);
    m.min_w = 300.0;
    m
}

/// The tag flyout: a filter, and one-line rows with a check, a colour dot and a label in the
/// asked columns.
fn tag_flyout(x: f32) -> Menu<u8> {
    let dot = |c| Lead::Dot(c);
    let tags = [
        ("Work", [0x0f, 0x6c, 0xbd], true),
        ("Family", [0x13, 0x8a, 0x36], false),
        ("Travel", [0xc2, 0x39, 0xb3], true),
        ("Receipts", [0xd1, 0x34, 0x38], false),
        ("Newsletters", [0xca, 0x8a, 0x04], false),
    ];
    let items = tags
        .iter()
        .enumerate()
        .map(|(i, (n, c, on))| {
            Item::new(i as u8 + 10, *n)
                .multi_check(*on)
                .inline_lead(dot(*c), 12.0)
        })
        .collect::<Vec<_>>();
    let mut m = Menu::new_marked(items, x, 10.0, false)
        .columns(21.0, 40.0, 52.0)
        .with_filter("Find a tag");
    m.min_w = 220.0;
    m.hover = Some(0);
    m
}

#[test]
fn enter_after_the_pointer_leaves_a_key_lit_row_chooses_that_row_not_the_first() {
    let mut m = tags();
    place(&mut m);
    // Down, Down: row 1 is lit from the keyboard.
    press(&mut m, KeyName::Down, None);
    press(&mut m, KeyName::Down, None);
    assert_eq!(m.hover, Some(1));
    // The pointer moves to no row (the filter's own header).
    assert!(m.pointer(m.rect().x + 4.0, m.rect().y + 4.0));
    assert_eq!(m.hover, None);
    assert_eq!(press(&mut m, KeyName::Enter, None), FilterKey::Unused);
    assert_eq!(m.chosen(), Some(1), "the row the keyboard lit, not row 0");
    // A row the pointer lit, then left, is not remembered: Enter takes the first.
    let mut p = tags();
    place(&mut p);
    let r = p.row_rect(2);
    p.pointer(r.cx(), r.cy());
    assert_eq!(p.hover, Some(2));
    p.pointer(p.rect().x + 4.0, p.rect().y + 4.0);
    press(&mut p, KeyName::Enter, None);
    assert_eq!(p.chosen(), Some(0));
    // Typing lets the parked row go.
    let mut q = tags();
    place(&mut q);
    press(&mut q, KeyName::Down, None);
    press(&mut q, KeyName::Down, None);
    q.pointer(q.rect().x + 4.0, q.rect().y + 4.0);
    type_in(&mut q, "t");
    press(&mut q, KeyName::Enter, None);
    assert_eq!(q.chosen(), Some(2), "the first row with a t: Travel");
}

#[test]
fn a_pill_hint_row_keeps_its_label_whole_at_the_widest() {
    // A pill row that sets the menu's width reserves the pill's own width, not a plain
    // hint's: the menu grows by exactly the difference, whatever the platform's font.
    // Short enough that the menu stays well inside the 420 px test area with any font,
    // and long enough that the row, not the 180 px floor, sets the width.
    let label = "Project updates and notes";
    let hint = "12 345 678";
    let width = |pill: bool, pal: &Palette| {
        let items = if pill {
            vec![Item::new(0, label).hint(hint).hint_pill()]
        } else {
            vec![MarkedItem::from(Item::new(0, label).hint(hint))]
        };
        let mut m = Menu::new_marked(items, 20.0, 10.0, false);
        m.min_w = 0.0;
        draw(&mut m, pal);
        assert!(m.rect().w < 400.0, "the menu stays inside the test area");
        m.rect().w
    };
    for pal in [&LIGHT, &DARK] {
        let grown = width(true, pal) - width(false, pal);
        let want = (measure(Face::Ui, 11.5, hint) + 14.0) - measure(Face::Ui, 12.0, hint);
        assert!(
            (grown - want).abs() <= 1.0,
            "the pill row grew the menu by {grown}, the pill needs {want} more than a plain hint"
        );
    }
}

#[test]
fn columns_with_a_wide_inset_keep_the_widest_label_whole() {
    let label = "A long label that sets the menu's width, whole";
    let mut look = Menu::<u8>::new(vec![], 0.0, 0.0, false).look();
    look.inset = 14.0;
    let mut m = Menu::new(vec![Item::new(0, label)], 20.0, 10.0, false)
        .columns(18.0, 38.0, 56.0)
        .with_look(look);
    m.min_w = 0.0;
    place(&mut m);
    let r = m.row_rect(0);
    let room = r.right() - (r.x + 56.0) - 8.0;
    assert!(
        room >= measure(Face::Ui, m.look().text, label),
        "room {room}"
    );
}

#[test]
fn the_filter_lowercases_its_query_once_and_follows_a_change_of_it() {
    let mut m = tags();
    place(&mut m);
    type_in(&mut m, "WOR");
    assert!(!m.hidden(0) && m.hidden(1) && !m.hidden(3));
    assert!(!m.hidden(0), "again, from the cache");
    m.set_query("Fam");
    assert!(m.hidden(0) && !m.hidden(1)); // Counted: any number of rows and calls on one query lowercase it once.
    let rebuilds = || LOWER_REBUILDS.with(|n| n.get());
    m.set_query("TRA");
    let before = rebuilds();
    for _ in 0..3 {
        for i in 0..5 {
            m.hidden(i);
        }
    }
    assert_eq!(rebuilds() - before, 1, "one rebuild for fifteen asks");
    m.set_query("Fam");
    m.hidden(0);
    assert_eq!(
        rebuilds() - before,
        2,
        "a changed query is lowercased afresh"
    );
}

#[test]
fn escape_clears_a_query_of_only_spaces_as_any_other() {
    let mut m = tags();
    place(&mut m);
    m.set_query("   ");
    assert!(!m.filtering(), "all rows show");
    assert_eq!(press(&mut m, KeyName::Escape, None), FilterKey::Cleared);
    assert_eq!(m.query(), "");
    assert_eq!(press(&mut m, KeyName::Escape, None), FilterKey::Unused);
}

// ---- undo in the filter field (`with_filter_undo`) ---------------------------------------------

const CTRL: Mods = Mods {
    ctrl: true,
    shift: false,
    alt: false,
    control: false,
};

#[test]
fn the_filter_field_has_no_undo_unless_asked_and_the_keys_stay_unused() {
    let mut m = tags();
    place(&mut m);
    assert!(!m.filter_field_mut().unwrap().field().has_undo());
    type_in(&mut m, "fam");
    assert_eq!(
        m.filter_key(&KeyName::Char('z'), CTRL, None, false),
        FilterKey::Unused
    );
    assert_eq!(m.query(), "fam");
}

#[test]
fn ctrl_z_and_ctrl_y_undo_and_redo_the_filter_query_and_report_it_as_an_edit() {
    let mut m = tags().with_filter_undo();
    place(&mut m);
    type_in(&mut m, "fam");
    assert_eq!(
        m.filter_key(&KeyName::Char('z'), CTRL, None, false),
        FilterKey::Edited
    );
    assert_eq!(m.query(), "");
    assert_eq!(
        m.filter_key(&KeyName::Char('y'), CTRL, None, false),
        FilterKey::Edited
    );
    assert_eq!(m.query(), "fam");
    let shift = Mods {
        shift: true,
        ..CTRL
    };
    m.filter_key(&KeyName::Char('z'), CTRL, None, false);
    assert_eq!(
        m.filter_key(&KeyName::Char('z'), shift, None, false),
        FilterKey::Edited
    );
    assert_eq!(m.query(), "fam");
    // Nothing left to redo: the key is the field's and changes nothing.
    assert_eq!(
        m.filter_key(&KeyName::Char('y'), CTRL, None, false),
        FilterKey::Moved
    );
    // The rows follow the restored query.
    assert!(m.filtering());
}

#[test]
fn filter_undo_does_nothing_in_a_menu_without_a_filter_and_off_forgets_the_history() {
    let items = vec![Item::new(0u8, "One")];
    let m = Menu::new(items, 20.0, 10.0, false).with_filter_undo();
    assert!(!m.has_filter());
    let mut m = tags().with_filter_undo();
    type_in(&mut m, "fa");
    m.set_filter_undo(false);
    assert!(!m.filter_field_mut().unwrap().field().can_undo());
    assert_eq!(
        m.filter_key(&KeyName::Char('z'), CTRL, None, false),
        FilterKey::Unused
    );
    assert_eq!(m.query(), "fa");
}
