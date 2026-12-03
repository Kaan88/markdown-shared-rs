//! Tests of the drop-down's lead colour dots: the model's builders, the closed field showing the
//! chosen option's dot, the open list's dots and how its labels line up, high contrast, the
//! disabled look, and, above all, that a drop-down with no dots draws and lays out exactly what
//! it did before dots existed (against frozen copies of the old drawing).
//!
//! The sheet: `cargo test -p mdshared-ui dropdown_dot_sheet -- --ignored`, then open
//! target/specimen/dropdown-dot.png and dropdown-dot-150.png.

use super::*;
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;

const FIELD: Rect = Rect {
    x: 40.0,
    y: 30.0,
    w: 160.0,
    h: DROPDOWN_H,
};
const AREA: Rect = Rect {
    x: 0.0,
    y: 0.0,
    w: 300.0,
    h: 300.0,
};
const RED: Rgb = [200, 30, 30];
const BLUE: Rgb = [30, 60, 220];
const GREEN: Rgb = [20, 160, 60];

const PALETTES: [&Palette; 4] = [&LIGHT, &DARK, &HIGH_CONTRAST_LIGHT, &HIGH_CONTRAST_DARK];

/// Four labels that all begin with the same letter, so their text starts at the same place.
fn tags() -> Dropdown<u8> {
    Dropdown::new([(0, "Work"), (1, "Wide"), (2, "Wild"), (3, "Wine")], 1)
}

fn canvas(scale: f32) -> (Bitmap, Gfx) {
    (
        Bitmap::new((AREA.w * scale) as u32, (AREA.h * scale) as u32),
        Gfx::new(),
    )
}

/// The field alone, over the popup colour, at `scale`.
fn field_of<T>(pal: &Palette, d: &Dropdown<T>, look: Look, scale: f32) -> Bitmap {
    let (mut bmp, mut gfx) = canvas(scale);
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(AREA, pal.popup);
        draw_dropdown(&mut p, pal, FIELD, d, look);
    }
    bmp
}

/// The field and its open list, the list placed by the drawing; also gives the list's rows.
fn open_of(pal: &Palette, d: &mut Dropdown<u8>, scale: f32) -> (Bitmap, Vec<Rect>) {
    d.open_menu(FIELD);
    let (mut bmp, mut gfx) = canvas(scale);
    let rows;
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(AREA, pal.popup);
        draw_dropdown(&mut p, pal, FIELD, d, Look::default());
        draw_dropdown_menu(&mut p, pal, d, AREA);
        let menu = d.menu().unwrap();
        rows = (0..d.len()).map(|i| menu.row_rect(i)).collect();
    }
    (bmp, rows)
}

/// The pixel at a logical point, at scale 1.
fn at(bmp: &Bitmap, x: f32, y: f32) -> [u8; 3] {
    let o = (((y as u32) * bmp.width + x as u32) * 4) as usize;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

/// The x of the first column in `x0..x1` (scale 1) of the rows `y0..y1` whose pixel is not
/// `bg`: where something, here a label, starts.
fn first_ink(bmp: &Bitmap, x0: f32, x1: f32, y0: f32, y1: f32, bg: [u8; 3]) -> Option<f32> {
    let mut x = x0;
    while x < x1 {
        let mut y = y0;
        while y < y1 {
            if at(bmp, x, y) != bg {
                return Some(x);
            }
            y += 1.0;
        }
        x += 1.0;
    }
    None
}

// ---- the model ----------------------------------------------------------------------------

#[test]
fn a_new_dropdown_has_no_dots_and_the_builders_give_and_take_them_by_index() {
    let d = tags();
    assert!(!d.has_dots());
    assert!((0..6).all(|i| d.dot(i).is_none()));
    assert_eq!(d.selected_dot(), None);

    let mut d = tags().with_dot(0, RED).with_dot(1, BLUE).with_dot(9, GREEN);
    assert!(d.has_dots());
    assert_eq!(
        (d.dot(0), d.dot(1), d.dot(2), d.dot(9)),
        (Some(RED), Some(BLUE), None, None)
    );
    assert_eq!(d.selected_dot(), Some(BLUE));

    assert!(d.set_dot(1, Some(GREEN)), "a new colour is a change");
    assert!(!d.set_dot(1, Some(GREEN)), "the same colour is none");
    assert!(
        !d.set_dot(7, Some(RED)),
        "past the last option changes nothing"
    );
    assert!(d.set_dot(1, None) && d.set_dot(0, None));
    assert!(!d.has_dots() && d.selected_dot().is_none());

    let d = tags().with_dots([Some(RED), None, Some(GREEN), None, Some(BLUE), Some(BLUE)]);
    assert_eq!(
        (d.dot(0), d.dot(1), d.dot(2), d.dot(3)),
        (Some(RED), None, Some(GREEN), None)
    );
    let d = tags().with_dot(3, RED).with_dots([Some(BLUE)]);
    assert_eq!(
        (d.dot(0), d.dot(3)),
        (Some(BLUE), Some(RED)),
        "the rest keep what they had"
    );
}

#[test]
fn the_dot_follows_the_chosen_option_and_an_empty_dropdown_has_none() {
    let mut d = tags().with_dot(0, RED).with_dot(2, GREEN);
    d.select(2);
    assert_eq!(d.selected_dot(), Some(GREEN));
    d.select(0);
    assert_eq!(d.selected_dot(), Some(RED));
    d.select(3);
    assert_eq!(d.selected_dot(), None);
    let mut e: Dropdown<u8> = Dropdown::new(Vec::<(u8, &str)>::new(), 0).with_dot(0, RED);
    assert!(!e.has_dots() && e.selected_dot().is_none() && !e.set_dot(0, Some(RED)));
    assert!(e.open_menu(FIELD).is_none());
}

#[test]
fn the_dot_room_is_the_dot_and_eight_px() {
    assert_eq!(DOT_ROOM, DOT_SIZE + 8.0);
    assert_eq!(DOT_SIZE, 12.0, "the menu rows' dot size");
}

// ---- the default is unchanged -------------------------------------------------------------

/// FROZEN REFERENCE, not to be edited: the closed field as `dropdown.rs` drew it before dots
/// (`field_in` without the `dot` argument), word for word.
fn frozen_field(p: &mut Painter, pal: &Palette, r: Rect, shown: &str, hot: bool, off: bool) {
    let (fill, edge) = if hot {
        (
            mix(pal.field, pal.text, 0.05),
            mix(pal.line, pal.text, 0.18),
        )
    } else {
        (pal.field, pal.line)
    };
    p.frame(r, 6.0, fill, edge);
    p.text(
        Face::Ui,
        13.0,
        r.x + 11.0,
        r.cy(),
        shown,
        if off { pal.faint } else { pal.text },
        r.w - 36.0,
    );
    let arrow = if off { pal.faint } else { pal.muted };
    p.icon(glyph::DOWN, 10.0, r.right() - 15.0, r.cy(), arrow);
}

#[test]
fn a_field_without_dots_is_the_old_drawing_pixel_for_pixel() {
    for pal in PALETTES {
        for scale in [1.0, 1.5] {
            for (hot, off) in [(false, false), (true, false), (false, true)] {
                // The three ways to have no dots: never asked, given and taken away, an
                // option without one chosen (checked below for the chosen option only).
                let never = tags();
                let mut gone = tags().with_dot(1, RED);
                gone.set_dot(1, None);
                let none_chosen = tags().with_dot(0, RED);
                for d in [&never, &gone, &none_chosen] {
                    let look = Look {
                        hovered: hot,
                        disabled: off,
                        ..Look::default()
                    };
                    let got = field_of(pal, d, look, scale);
                    let (mut want, mut gfx) = canvas(scale);
                    {
                        let mut p = Painter::new(&mut want, &mut gfx, scale);
                        p.fill(AREA, pal.popup);
                        frozen_field(&mut p, pal, FIELD, d.selected_label(), hot && !off, off);
                    }
                    assert!(
                        got.pixels == want.pixels,
                        "hot {hot} off {off} scale {scale}: the field drew differently"
                    );
                }
            }
        }
    }
}

/// FROZEN REFERENCE: the list as `open_menu` built it before dots: plain `Menu::new` items,
/// the chosen one ticked and highlighted.
fn frozen_list(d: &Dropdown<u8>) -> Menu<usize> {
    let items: Vec<Item<usize>> = d
        .options()
        .iter()
        .enumerate()
        .map(|(k, (_, label))| Item::new(k, label.clone()).checked(Some(k) == d.selected()))
        .collect();
    let mut menu = Menu::new(items, FIELD.x, FIELD.bottom(), false).min_width(FIELD.w);
    menu.set_around(Around::Clear(menu_anchor(FIELD)));
    menu.highlight(d.selected().unwrap());
    menu
}

#[test]
fn a_list_without_dots_is_the_old_menu_pixel_for_pixel_and_a_dot_taken_away_is_too() {
    for pal in PALETTES {
        for scale in [1.0, 1.5] {
            let mut taken = tags().with_dot(2, RED);
            taken.set_dot(2, None);
            for mut d in [tags(), taken] {
                let (got, _) = open_of(pal, &mut d, scale);
                let mut old = frozen_list(&d);
                let (mut want, mut gfx) = canvas(scale);
                {
                    let mut p = Painter::new(&mut want, &mut gfx, scale);
                    p.fill(AREA, pal.popup);
                    draw_dropdown(&mut p, pal, FIELD, &d, Look::default());
                    old.draw_in(&mut p, pal, AREA);
                }
                assert!(
                    got.pixels == want.pixels,
                    "scale {scale}: the list drew differently"
                );
                assert_eq!(d.menu().unwrap().rect(), old.rect());
            }
        }
    }
}

#[test]
fn events_and_choices_are_the_same_with_and_without_dots() {
    let mut plain = tags();
    let mut dotted = tags().with_dot(0, RED).with_dot(2, GREEN);
    let keys = [
        KeyName::Down,
        KeyName::Enter,
        KeyName::Down,
        KeyName::Down,
        KeyName::Enter,
        KeyName::Up,
        KeyName::Home,
        KeyName::Space,
        KeyName::End,
        KeyName::Enter,
    ];
    for k in keys {
        let a = plain.key(FIELD, &k, Mods::default());
        let b = dotted.key(FIELD, &k, Mods::default());
        assert_eq!(a, b, "{k:?}");
        assert_eq!(plain.selected(), dotted.selected());
        assert_eq!(plain.is_open(), dotted.is_open());
        if let (Some(x), Some(y)) = (plain.menu(), dotted.menu()) {
            assert_eq!(x.hover, y.hover);
        }
    }
}

// ---- the closed field ---------------------------------------------------------------------

/// Where the field's dot is centred, scale 1.
fn field_dot_at() -> (f32, f32) {
    (FIELD.x + 11.0 + DOT_SIZE / 2.0, FIELD.cy())
}

#[test]
fn the_closed_field_shows_the_chosen_options_dot_in_every_palette() {
    for pal in PALETTES {
        let (cx, cy) = field_dot_at();
        let plain = field_of(pal, &tags(), Look::default(), 1.0);
        let mut d = tags().with_dot(1, RED).with_dot(2, GREEN);
        let red = field_of(pal, &d, Look::default(), 1.0);
        assert_eq!(
            at(&red, cx, cy),
            RED,
            "the dot's own colour, whatever the palette"
        );
        assert_eq!(at(&red, cx, cy - 5.0), RED);
        assert_ne!(at(&plain, cx, cy), RED);
        assert_eq!(
            at(&red, cx - 8.0, cy),
            at(&plain, cx - 8.0, cy),
            "round, not square"
        );
        d.select(2);
        assert_eq!(at(&field_of(pal, &d, Look::default(), 1.0), cx, cy), GREEN);
        // Chosen option without a dot: no dot, and the old field (the old-drawing test above
        // compares it with the frozen copy).
        d.select(3);
        let bare = field_of(pal, &d, Look::default(), 1.0);
        assert_ne!(at(&bare, cx, cy), GREEN);
        // The dot at 1.5x is on the same logical spot.
        let big = field_of(pal, &tags().with_dot(1, RED), Look::default(), 1.5);
        let o = ((cy * 1.5) as u32 * big.width + (cx * 1.5) as u32) as usize * 4;
        assert_eq!([big.pixels[o + 2], big.pixels[o + 1], big.pixels[o]], RED);
    }
}

#[test]
fn only_the_dot_changes_when_its_colour_does_and_the_text_starts_further_right() {
    for pal in [&LIGHT, &DARK] {
        let (cx, cy) = field_dot_at();
        let a = field_of(pal, &tags().with_dot(1, RED), Look::default(), 1.0);
        let b = field_of(pal, &tags().with_dot(1, BLUE), Look::default(), 1.0);
        let half = DOT_SIZE / 2.0;
        let mut differing = 0;
        for y in 0..AREA.h as u32 {
            for x in 0..AREA.w as u32 {
                if at(&a, x as f32, y as f32) != at(&b, x as f32, y as f32) {
                    differing += 1;
                    assert!(
                        (x as f32 - cx).abs() <= half && (y as f32 - cy).abs() <= half,
                        "pixel {x},{y} outside the dot changed with its colour"
                    );
                }
            }
        }
        assert!(differing > 60, "the dot is a real shape");
        // The text: with a dot nothing but the fill lies right of the dot for its 8 px gap;
        // without a dot the label's first letter is drawn there.
        let plain = field_of(pal, &tags(), Look::default(), 1.0);
        let fill = at(&plain, FIELD.x + 40.0, FIELD.y + 3.0);
        let (y0, y1) = (FIELD.y + 5.0, FIELD.bottom() - 5.0);
        let left = FIELD.x + 11.0;
        let none = first_ink(&plain, left, FIELD.right() - 20.0, y0, y1, fill).unwrap();
        let dotted = first_ink(
            &a,
            left + DOT_SIZE + 1.0,
            FIELD.right() - 20.0,
            y0,
            y1,
            fill,
        )
        .unwrap();
        assert!(
            none < left + 4.0,
            "undotted text starts at the old place: {none}"
        );
        assert!(
            (dotted - none - DOT_ROOM).abs() <= 1.0,
            "text moved by the dot's room: {none} -> {dotted}"
        );
        assert!(
            first_ink(
                &a,
                left + DOT_SIZE + 1.0,
                left + DOT_ROOM - 1.0,
                y0,
                y1,
                fill
            )
            .is_none(),
            "the gap after the dot is clear"
        );
    }
}

#[test]
fn a_long_label_with_a_dot_is_cut_in_the_room_that_is_left_and_not_past_the_arrow() {
    let long = "A very long calendar name that cannot possibly fit in this field";
    let d = Dropdown::new([(0u8, long)], 0).with_dot(0, RED);
    let plain = Dropdown::new([(0u8, long)], 0);
    for pal in [&LIGHT, &DARK] {
        let a = field_of(pal, &d, Look::default(), 1.0);
        let b = field_of(pal, &plain, Look::default(), 1.0);
        let fill = at(&b, FIELD.x + 40.0, FIELD.y + 3.0);
        // The old text runs to r.w - 36 from its start; the dotted one has DOT_ROOM less room
        // after starting DOT_ROOM later, so both rooms end at the same column, clear of the arrow.
        let end = |bmp: &Bitmap| {
            let mut x = FIELD.right() - 22.0;
            while x > FIELD.x + 14.0 {
                for y in (FIELD.y as u32 + 5)..(FIELD.bottom() as u32 - 5) {
                    if at(bmp, x, y as f32) != fill {
                        return x;
                    }
                }
                x -= 1.0;
            }
            x
        };
        // Both rooms end at r.x + r.w - 25. Where an ellipsis cut lands depends on the font's
        // glyph widths (macOS's cut falls 3 px later than the undotted one), so each text is
        // held to the room's edge rather than to the other's end; one pixel for the edge's
        // anti-aliasing.
        let room_end = FIELD.right() - 25.0 + 1.0;
        assert!(end(&a) <= room_end, "dotted {} vs {room_end}", end(&a));
        assert!(end(&b) <= room_end, "plain {} vs {room_end}", end(&b));
        assert!(end(&a) < FIELD.right() - 20.0);
    }
}

#[test]
fn a_disabled_field_dims_its_dot_as_it_dims_its_text() {
    for pal in [&LIGHT, &DARK] {
        let (cx, cy) = field_dot_at();
        let d = tags().with_dot(1, RED);
        let live = field_of(pal, &d, Look::default(), 1.0);
        let off = field_of(
            pal,
            &d,
            Look {
                disabled: true,
                ..Look::default()
            },
            1.0,
        );
        let fill = pal.field;
        let dim = at(&off, cx, cy);
        assert_eq!(at(&live, cx, cy), RED);
        assert_ne!(dim, RED, "dimmed");
        assert_ne!(dim, fill, "but still a dot");
        for c in 0..3 {
            let (lo, hi) = (RED[c].min(fill[c]), RED[c].max(fill[c]));
            assert!(
                (lo..=hi).contains(&dim[c]),
                "channel {c} lies between the dot and the ground"
            );
        }
        // The text is dimmed too: the two renders differ in the text's columns.
        let (y0, y1) = (FIELD.y + 5.0, FIELD.bottom() - 5.0);
        let tx = FIELD.x + 11.0 + DOT_ROOM;
        let differs = (tx as u32..(tx + 30.0) as u32).any(|x| {
            (y0 as u32..y1 as u32)
                .any(|y| at(&live, x as f32, y as f32) != at(&off, x as f32, y as f32))
        });
        assert!(differs);
    }
}

#[test]
fn the_animated_field_at_rest_is_the_plain_field_with_a_dot_too() {
    use crate::anim::Animator;
    let d = tags().with_dot(1, RED);
    for pal in [&LIGHT, &DARK] {
        let plain = field_of(pal, &d, Look::default(), 1.0);
        let (mut bmp, mut gfx) = canvas(1.0);
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            p.fill(AREA, pal.popup);
            let mut anim = Animator::new();
            draw_dropdown_animated(&mut p, pal, &mut anim, "tags", FIELD, &d, Look::default());
        }
        assert!(bmp.pixels == plain.pixels);
    }
}

// ---- the open list ------------------------------------------------------------------------

/// The dot's centre in list row `r`: after the tick's column.
fn row_dot_at(r: Rect) -> (f32, f32) {
    (r.x + 18.0 + 20.0, r.cy())
}

#[test]
fn the_open_list_draws_each_options_dot_and_none_on_an_option_without_one() {
    for pal in PALETTES {
        let mut d = tags().with_dot(0, RED).with_dot(2, GREEN);
        let (bmp, rows) = open_of(pal, &mut d, 1.0);
        let (x0, y0) = row_dot_at(rows[0]);
        assert_eq!(at(&bmp, x0, y0), RED);
        let (x2, y2) = row_dot_at(rows[2]);
        assert_eq!(at(&bmp, x2, y2), GREEN);
        // The option without a dot (and not lit) has the ground there.
        let (x3, y3) = row_dot_at(rows[3]);
        assert_eq!(at(&bmp, x3, y3), at(&bmp, x3, rows[3].y + 1.0));
        assert!(d.menu().unwrap().rect().w >= FIELD.w);
    }
}

#[test]
fn the_dot_in_the_list_is_the_size_and_look_of_a_menu_rows_swatch() {
    // The same dot through `Item::inline_lead` in a plain menu, pixel for pixel in its box.
    let pal = &LIGHT;
    let mut d = tags().with_dot(0, RED);
    let (bmp, rows) = open_of(pal, &mut d, 1.0);
    let items = (0..4).map(|k| {
        let item = Item::new(k, ["Work", "Wide", "Wild", "Wine"][k]).checked(k == 1);
        if k == 0 {
            item.inline_lead(Lead::Dot(RED), 12.0)
        } else {
            item.into()
        }
    });
    let mut m = Menu::new_marked(items, FIELD.x, FIELD.bottom(), false).min_width(FIELD.w);
    m.set_around(Around::Clear(menu_anchor(FIELD)));
    m.highlight(1);
    let (mut want, mut gfx) = canvas(1.0);
    {
        let mut p = Painter::new(&mut want, &mut gfx, 1.0);
        p.fill(AREA, pal.popup);
        draw_dropdown(&mut p, pal, FIELD, &d, Look::default());
        m.draw_in(&mut p, pal, AREA);
    }
    assert!(bmp.pixels == want.pixels);
    let _ = rows;
}

#[test]
fn when_any_option_has_a_dot_every_label_in_the_list_moves_so_the_texts_line_up() {
    for pal in [&LIGHT, &DARK] {
        let mut plain = tags();
        let (pbmp, prows) = open_of(pal, &mut plain, 1.0);
        let mut one = tags().with_dot(0, RED);
        let (obmp, orows) = open_of(pal, &mut one, 1.0);
        let mut two = tags().with_dot(0, RED).with_dot(3, BLUE).with_dot(2, GREEN);
        let (tbmp, trows) = open_of(pal, &mut two, 1.0);

        let start = |bmp: &Bitmap, r: Rect, from: f32| {
            let bg = at(bmp, r.x + 3.0, r.y + 2.0);
            first_ink(
                bmp,
                r.x + from,
                r.right() - 10.0,
                r.y + 6.0,
                r.bottom() - 6.0,
                bg,
            )
            .map(|x| x - r.x)
            .unwrap()
        };
        // Row 2 has no dot (in `one`) and is not the chosen row: its label is as far right as
        // the labels of rows that have a dot, and further than in a list with no dots.
        let undotted = start(&obmp, orows[2], 4.0);
        let dotted = start(&obmp, orows[0], 48.0);
        let before = start(&pbmp, prows[2], 4.0);
        assert!(
            (undotted - dotted).abs() <= 1.0,
            "{undotted} vs {dotted}: not lined up"
        );
        assert!(
            undotted >= before + 19.0,
            "the labels moved right of their old place"
        );
        // The same row in a list with other dots is the same pixels.
        assert_eq!(start(&tbmp, trows[0], 48.0), dotted);
        assert_eq!(orows[2], trows[2]);
        // The list is wider by the room the labels moved, when it is the label that sets it.
        assert!(one.menu().unwrap().rect().w >= plain.menu().unwrap().rect().w);
    }
}

#[test]
fn a_disabled_row_dims_its_dot_in_the_list_as_it_dims_its_label() {
    for pal in [&LIGHT, &DARK] {
        let mut live = tags().with_dot(0, RED);
        let (a, rows) = open_of(pal, &mut live, 1.0);
        let mut off = tags().with_dot(0, RED);
        off.open_menu(FIELD);
        off.menu_mut().unwrap().items[0].enabled = false;
        let (mut bmp, mut gfx) = canvas(1.0);
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            p.fill(AREA, pal.popup);
            draw_dropdown(&mut p, pal, FIELD, &off, Look::default());
            draw_dropdown_menu(&mut p, pal, &mut off, AREA);
        }
        let (x, y) = row_dot_at(rows[0]);
        assert_eq!(at(&a, x, y), RED);
        let dim = at(&bmp, x, y);
        assert_ne!(dim, RED);
        let ground = at(&bmp, x, rows[0].y + 1.0);
        assert_ne!(dim, ground);
        for c in 0..3 {
            let (lo, hi) = (RED[c].min(ground[c]), RED[c].max(ground[c]));
            assert!((lo..=hi).contains(&dim[c]));
        }
    }
}

#[test]
fn a_dot_set_while_the_list_is_open_shows_from_the_next_opening() {
    let mut d = tags();
    d.open_menu(FIELD);
    assert!(d.set_dot(0, Some(RED)));
    assert!(d.menu().unwrap().items.len() == 4);
    let (bmp, rows) = open_of(&LIGHT, &mut d, 1.0);
    let (x, y) = row_dot_at(rows[0]);
    assert_eq!(at(&bmp, x, y), RED);
}

#[test]
fn nonsense_fields_with_dots_draw_nothing_and_do_not_open() {
    let mut d = tags().with_dot(1, RED);
    for r in [
        Rect::new(f32::NAN, 0.0, 100.0, 28.0),
        Rect::new(0.0, 0.0, 0.0, 28.0),
        Rect::new(0.0, 0.0, f32::INFINITY, 28.0),
    ] {
        let (mut bmp, mut gfx) = canvas(1.0);
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.fill(AREA, LIGHT.popup);
        draw_dropdown(&mut p, &LIGHT, r, &d, Look::default());
        assert!(d.open_menu(r).is_none());
    }
    // A field too narrow for the dot still draws without panicking.
    for w in [1.0, 10.0, 20.0, 30.0] {
        let r = Rect::new(10.0, 10.0, w, 28.0);
        let (mut bmp, mut gfx) = canvas(1.0);
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        draw_dropdown(&mut p, &LIGHT, r, &d, Look::default());
    }
}

// ---- the sheet ----------------------------------------------------------------------------

/// The sheet a person looks at: for light, dark and high contrast light, a field with a dot, a
/// field whose chosen option has none, a disabled one, an undotted one for comparison, and an
/// open list with dots on some options, at scale 1 and 1.5.
/// `cargo test -p mdshared-ui dropdown_dot_sheet -- --ignored`, then open
/// target/specimen/dropdown-dot.png and dropdown-dot-150.png.
#[test]
#[ignore]
fn dropdown_dot_sheet() {
    let labels = [
        "Work",
        "Personal",
        "Family calendar",
        "Birthdays",
        "Holidays",
    ];
    let make = |sel: usize| {
        Dropdown::new(labels.iter().copied().enumerate(), sel)
            .with_dot(0, [0xd1, 0x34, 0x38])
            .with_dot(1, [0x00, 0x78, 0xd4])
            .with_dot(2, [0x10, 0x7c, 0x10])
            .with_dot(4, [0xff, 0xb9, 0x00])
    };
    for (scale, file) in [(1.0, "dropdown-dot.png"), (1.5, "dropdown-dot-150.png")] {
        let (pw, h) = (520.0, 330.0);
        let mut bmp = Bitmap::new((pw * 3.0 * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (k, pal) in [&LIGHT, &DARK, &HIGH_CONTRAST_LIGHT]
            .into_iter()
            .enumerate()
        {
            let area = Rect::new(k as f32 * pw, 0.0, pw, h);
            p.fill(area, pal.popup);
            let x = area.x + 24.0;
            let rows = [
                (make(1), Look::default()),
                (
                    make(2),
                    Look {
                        hovered: true,
                        ..Look::default()
                    },
                ),
                (make(3), Look::default()),
                (
                    make(0),
                    Look {
                        disabled: true,
                        ..Look::default()
                    },
                ),
                (
                    make(1),
                    Look {
                        focused: true,
                        ..Look::default()
                    },
                ),
            ];
            for (n, (d, look)) in rows.iter().enumerate() {
                let r = Rect::new(x, 20.0 + n as f32 * 40.0, 200.0, DROPDOWN_H);
                draw_dropdown(&mut p, pal, r, d, *look);
            }
            let plain = Dropdown::new(labels.iter().copied().enumerate(), 1);
            draw_dropdown(
                &mut p,
                pal,
                Rect::new(x, 20.0 + 5.0 * 40.0, 200.0, DROPDOWN_H),
                &plain,
                Look::default(),
            );
            let r = Rect::new(x + 246.0, 20.0, 200.0, DROPDOWN_H);
            let mut open = make(1);
            open.open_menu(r);
            open.key(r, &KeyName::Down, Mods::default());
            draw_dropdown(&mut p, pal, r, &open, Look::default());
            draw_dropdown_menu(&mut p, pal, &mut open, area);
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
        std::fs::create_dir_all(&out).unwrap();
        bmp.write_png(&out.join(file)).unwrap();
    }
}
