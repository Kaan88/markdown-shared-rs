//! Tests for the TK-23b looks: the pill field (`FramedField::with_round_ends`,
//! `with_trailing_room`), the shaded footer band (`Footer::shaded`) and the caps headings
//! (`Search::with_caps_headings`), and that without them nothing is drawn differently.
//!
//! The "nothing changes" proof has two halves. `old_*_is_what_the_base_commit_drew` compares
//! digests captured on the base commit (464b57a) before any edit; they include text, so they run
//! on Windows only (fonts differ elsewhere). `the_field_without_options_is_a_frozen_copy_of_the_old_draw`
//! compares against a copy of the old drawing code with no text in it, on every system.
//! The sheets: `cargo test --release -p mdshared-ui looks_sheet -- --ignored`, files `search-pill-*.png`.

use super::tests::{FIELD, WIN};
use super::*;
use crate::controls::field::{self, FramedField};
use crate::cover::contrast;
use crate::gfx::Face;
use crate::gfx::{Gfx, Painter, mix};
use crate::theme::{DARK, LIGHT, Palette};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;
use std::cell::RefCell;

const PALETTES: [(&str, Palette); 4] = [
    ("light", LIGHT),
    ("dark", DARK),
    ("hc-light", HIGH_CONTRAST_LIGHT),
    ("hc-dark", HIGH_CONTRAST_DARK),
];
const SCALES: [f32; 2] = [1.0, 1.5];

thread_local! {
    static GFX: RefCell<Gfx> = RefCell::new(Gfx::new());
}

/// FNV-1a over the bitmap's bytes.
#[cfg(windows)]
fn digest(b: &Bitmap) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for &x in &b.pixels {
        h ^= x as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn blank(pal: &Palette, w: f32, h: f32, scale: f32) -> Bitmap {
    let mut b = Bitmap::new((w * scale) as u32, (h * scale) as u32);
    b.clear(pal.page);
    b
}

/// The old field cases: with icon, text, placeholder, clear button, focus, error, disabled.
#[cfg(windows)]
fn old_field_digest(pal: &Palette, scale: f32) -> u64 {
    let mut all = 0u64;
    for (k, (text, focused, error, disabled)) in [
        ("", false, false, false),
        ("firefox", false, false, false),
        ("firefox", true, false, false),
        ("", true, true, false),
        ("x", false, false, true),
    ]
    .into_iter()
    .enumerate()
    {
        let mut f = FramedField::new()
            .with_icon(crate::glyph::SEARCH)
            .with_placeholder("Search programs");
        f.field_mut().set_text(text);
        if error {
            f.set_error("Bad");
        }
        let mut b = blank(pal, 300.0, 80.0, scale);
        GFX.with(|g| {
            let mut g = g.borrow_mut();
            let mut p = Painter::new(&mut b, &mut g, scale);
            field::draw(
                &mut p,
                pal,
                Rect::new(10.0, 10.0, 260.0, field::HEIGHT),
                &mut f,
                field::Look {
                    focused,
                    disabled,
                    ..field::Look::default()
                },
                true,
            );
        });
        all = all.rotate_left(7) ^ digest(&b) ^ k as u64;
    }
    all
}

#[cfg(windows)]
fn old_search_digest(pal: &Palette, scale: f32) -> u64 {
    let mut all = 0u64;
    for (k, footer) in [false, true].into_iter().enumerate() {
        let mut s = Search::new(
            FramedField::new()
                .with_icon(crate::glyph::SEARCH)
                .with_placeholder("Search"),
        );
        s.set_groups(super::tests::groups());
        s.set_results(super::tests::results(7));
        if footer {
            s.set_footer(Some(
                Footer::new()
                    .key("Enter", "run")
                    .key("Esc", "close")
                    .note("Confirmed first")
                    .note_glyph(crate::glyph::SHIELD),
            ));
        }
        s.open(FIELD, WIN);
        let mut b = blank(pal, WIN.w, WIN.h, scale);
        GFX.with(|g| {
            let mut g = g.borrow_mut();
            let mut p = Painter::new(&mut b, &mut g, scale);
            let mut pics = |_: &mut Painter<'_>, _: Rect, _: u64| false;
            draw_search(&mut p, pal, &mut s, FIELD, WIN, true, true, &mut pics);
        });
        all = all.rotate_left(7) ^ digest(&b) ^ k as u64;
    }
    all
}

/// The digests of `old_field_digest` and `old_search_digest` on the base commit 464b57a, before
/// the options existed: (palette, scale, field, search).
#[cfg(windows)]
const BASE: [(&str, f32, u64, u64); 8] = [
    ("light", 1.0, 0x4087006ed7cddf44, 0x9bbf21ececad2991),
    ("light", 1.5, 0xbdd6625aa06c4a6b, 0x6d67748f489ed220),
    ("dark", 1.0, 0x14d16a44ad71f770, 0x50ab65666477c765),
    ("dark", 1.5, 0xd51d0e666fe0fbce, 0x975ec7e295bc9fe3),
    ("hc-light", 1.0, 0x2eceef457544f8dc, 0x053b91c809cbd4a2),
    ("hc-light", 1.5, 0x9d7fe46dd7b25c48, 0x5461b61a07764dd8),
    ("hc-dark", 1.0, 0x06cdce568ed5efd5, 0x8b77acd1fcd271db),
    ("hc-dark", 1.5, 0xe5b6cfcbc8d5ab7e, 0xc6a9964b385a6e0d),
];

#[cfg(windows)]
#[test]
fn old_fields_and_searches_draw_what_the_base_commit_drew_in_four_palettes_at_two_scales() {
    for (name, scale, field_digest, search_digest) in BASE {
        let pal = &PALETTES.iter().find(|(n, _)| *n == name).unwrap().1;
        assert_eq!(
            old_field_digest(pal, scale),
            field_digest,
            "field {name} {scale}"
        );
        assert_eq!(
            old_search_digest(pal, scale),
            search_digest,
            "search {name} {scale}"
        );
    }
}

/// The old `field::draw` with no text in it: the frame, the glow, the icon and the clear button.
fn frozen_draw(p: &mut Painter, pal: &Palette, r: Rect, f: &FramedField, look: field::Look) {
    use crate::controls::button::high_contrast;
    let hc = high_contrast(pal, look.high_contrast);
    let error = f.error().is_some();
    let ink = field::error_ink(pal, hc);
    let quiet = if f.quiet_edge() {
        pal.line
    } else {
        crate::tokens::legible(mix(pal.line, pal.text, 0.3), pal.field, 3.0)
    };
    if f.underline_edge() && !look.disabled && !error && !hc {
        p.frame(r, field::RADIUS, pal.field, pal.line);
        let corner = field::RADIUS.min(r.w / 2.0);
        let deep = if look.focused { 2.0 + p.px() } else { p.px() };
        let deep = deep.min((r.h / 2.0).max(0.0));
        p.fill(
            Rect::new(
                r.x + corner,
                (r.bottom() - deep).max(r.y),
                (r.w - 2.0 * corner).max(0.0),
                deep,
            ),
            if look.focused { pal.accent } else { quiet },
        );
    } else {
        let edge = if look.disabled {
            pal.line
        } else if error {
            ink
        } else if look.focused {
            pal.accent
        } else if hc {
            pal.line
        } else {
            quiet
        };
        p.frame(r, field::RADIUS, pal.field, edge);
        if look.focused && !look.disabled {
            field::focus_glow(p, r, edge, hc);
        }
    }
    if let (Some(icon), Some(ir)) = (f.icon(), f.icon_rect(r)) {
        let ink = if look.disabled { pal.faint } else { pal.muted };
        p.icon(icon, 16.0, ir.cx(), ir.cy(), ink);
    }
    if let Some(c) = f.clear_rect(r)
        && !look.disabled
    {
        if look.pressed_clear {
            p.rbox(c, 4.0, pal.press);
        } else if look.hovered_clear {
            p.rbox(c, 4.0, pal.hover);
        }
        let ink = if look.hovered_clear || look.pressed_clear {
            pal.text
        } else {
            pal.muted
        };
        p.icon(crate::glyph::CLOSE, 10.0, c.cx(), c.cy(), ink);
    }
}

fn shot_field(
    pal: &Palette,
    scale: f32,
    r: Rect,
    f: &mut FramedField,
    look: field::Look,
    frozen: bool,
) -> Bitmap {
    let mut b = blank(pal, r.right() + 20.0, r.bottom() + 30.0, scale);
    GFX.with(|g| {
        let mut g = g.borrow_mut();
        let mut p = Painter::new(&mut b, &mut g, scale);
        if frozen {
            frozen_draw(&mut p, pal, r, f, look);
        } else {
            // No caret: it is the text field's, not part of the frame this copy freezes.
            field::draw(&mut p, pal, r, f, look, false);
        }
    });
    b
}

#[test]
fn the_field_without_options_is_a_frozen_copy_of_the_old_draw() {
    let r = Rect::new(10.0, 10.0, 240.0, field::HEIGHT);
    for (name, pal) in &PALETTES {
        for scale in SCALES {
            for (underline, quiet, text, focused, disabled, hovered) in [
                (false, false, "", false, false, false),
                (false, false, "", true, false, false),
                (false, false, " ", false, false, true),
                (false, false, " ", true, false, false),
                (false, false, "", false, true, false),
                (true, false, "", false, false, false),
                (true, false, "", true, false, false),
                (false, true, "", false, false, false),
                (true, true, " ", false, false, true),
            ] {
                let mut f = FramedField::new().with_icon(crate::glyph::SEARCH);
                if underline {
                    f = f.with_underline_edge();
                }
                if quiet {
                    f = f.with_quiet_edge();
                }
                f.field_mut().set_text(text);
                let look = field::Look {
                    focused,
                    disabled,
                    hovered_clear: hovered,
                    ..field::Look::default()
                };
                let old = shot_field(pal, scale, r, &mut f.clone(), look, true);
                let new = shot_field(pal, scale, r, &mut f, look, false);
                let n = old
                    .pixels
                    .iter()
                    .zip(&new.pixels)
                    .filter(|(a, b)| a != b)
                    .count();
                let first = old.pixels.iter().zip(&new.pixels).position(|(a, b)| a != b);
                assert!(
                    n == 0,
                    "{name} {scale} {underline} {quiet} {text:?}: {n} bytes differ, first {first:?} of width {}",
                    old.width
                );
                // The pill's setters left off leave the geometry alone too.
                f.set_round_ends(false);
                f.set_trailing_room(0.0);
                assert_eq!(f.height(), field::HEIGHT);
                assert_eq!(f.text_rect(r).right(), r.right() - 36.0);
            }
        }
    }
}

fn pill() -> FramedField {
    FramedField::new()
        .with_icon(crate::glyph::SEARCH)
        .with_placeholder("Search")
        .with_round_ends()
}

#[test]
fn a_pill_is_forty_logical_px_tall_and_keeps_its_parts_inside_the_curve() {
    let mut f = pill();
    assert_eq!(f.height(), field::PILL_HEIGHT);
    assert_eq!(field::PILL_HEIGHT, 40.0);
    f.set_error("Bad");
    assert_eq!(f.height(), field::PILL_HEIGHT + field::ERROR_H);
    f.clear_error();
    f.field_mut().set_text("abc");
    let r = Rect::new(20.0, 10.0, 300.0, 40.0);
    let icon = f.icon_rect(r).unwrap();
    assert_eq!(icon.x, r.x + field::PILL_INSET);
    let text = f.text_rect(r);
    assert_eq!(text.x, icon.right());
    let clear = f.clear_rect(r).unwrap();
    // The clear button is centred in the curve: as far from the top, bottom and right.
    assert_eq!(clear.cy(), r.cy());
    assert_eq!(r.right() - clear.right(), (r.h - field::CLEAR) / 2.0);
    assert!(
        text.right() <= clear.x,
        "the text stops short of the button"
    );
    // Without round ends all of it is as before.
    let plain = FramedField::new().with_icon(crate::glyph::SEARCH);
    assert_eq!(plain.icon_rect(r).unwrap().x, r.x);
    assert_eq!(plain.height(), field::HEIGHT);
}

#[test]
fn trailing_room_shortens_the_text_and_moves_the_clear_button_by_exactly_the_room() {
    let r = Rect::new(0.0, 0.0, 300.0, 40.0);
    for round in [false, true] {
        let mut a = FramedField::new().with_icon(crate::glyph::SEARCH);
        if round {
            a = a.with_round_ends();
        }
        a.field_mut().set_text("x");
        let mut b = a.clone().with_trailing_room(56.0);
        b.field_mut().set_text("x");
        assert_eq!(a.trailing_rect(r), None);
        assert_eq!(b.text_rect(r).right(), a.text_rect(r).right() - 56.0);
        assert_eq!(b.text_rect(r).x, a.text_rect(r).x);
        assert_eq!(
            b.clear_rect(r).unwrap().x,
            a.clear_rect(r).unwrap().x - 56.0
        );
        let t = b.trailing_rect(r).unwrap();
        assert_eq!((t.w, t.y, t.h), (56.0, r.y, r.h));
        assert!(
            t.x >= b.clear_rect(r).unwrap().right(),
            "the room is right of the button"
        );
        assert!(t.right() <= r.right());
        // A press in the room is the text's, not the clear button's.
        assert_eq!(b.press(r, t.cx(), t.cy()), field::Hit::Text);
        let c = b.clear_rect(r).unwrap();
        assert_eq!(b.press(r, c.cx(), c.cy()), field::Hit::Clear);
    }
}

#[test]
fn nonsense_in_round_ends_and_trailing_room_draws_and_measures_without_a_panic() {
    for room in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -4.0, 0.0, 1e9] {
        let mut f = pill().with_trailing_room(room);
        f.field_mut().set_text("abc");
        for r in [
            Rect::new(0.0, 0.0, 0.0, 0.0),
            Rect::new(0.0, 0.0, 30.0, 40.0),
            Rect::new(f32::NAN, 0.0, 300.0, 40.0),
            Rect::new(0.0, 0.0, 300.0, 3.0),
            Rect::new(0.0, 0.0, 300.0, 40.0),
        ] {
            let _ = f.text_rect(r);
            let _ = f.clear_rect(r);
            let _ = f.trailing_rect(r);
            let _ = f.icon_rect(r);
            let _ = shot_field(
                &LIGHT,
                1.0,
                Rect::new(0.0, 0.0, 100.0, 40.0),
                &mut f,
                field::Look::default(),
                false,
            );
            let mut b = blank(&LIGHT, 320.0, 60.0, 1.0);
            GFX.with(|g| {
                let mut g = g.borrow_mut();
                let mut p = Painter::new(&mut b, &mut g, 1.0);
                field::draw(
                    &mut p,
                    &LIGHT,
                    r,
                    &mut f,
                    field::Look {
                        focused: true,
                        ..Default::default()
                    },
                    true,
                );
            });
        }
        assert!(f.trailing_room() >= 0.0 && f.trailing_room().is_finite());
    }
}

/// The colour at a device pixel of `b`.
fn at(b: &Bitmap, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * b.width + x) * 4) as usize;
    [b.pixels[i + 2], b.pixels[i + 1], b.pixels[i]]
}

#[test]
fn a_pill_has_round_ends_the_corner_shows_the_page_and_the_middle_of_each_end_the_frame() {
    let r = Rect::new(10.0, 10.0, 240.0, 40.0);
    for (name, pal) in &PALETTES {
        for scale in SCALES {
            let mut f = pill();
            let sq = shot_field(
                pal,
                scale,
                r,
                &mut FramedField::new(),
                field::Look::default(),
                false,
            );
            let b = shot_field(pal, scale, r, &mut f, field::Look::default(), false);
            let dev = |v: f32| (v * scale) as u32;
            // A square-cornered 5 px radius field paints its own corner pixel's neighbour; the
            // pill leaves the page colour at the same spot a few pixels in from the corner.
            let (cx, cy) = (dev(r.x), dev(r.y) + dev(8.0));
            assert_eq!(
                at(&b, cx, cy),
                pal.page,
                "{name} {scale}: corner is the page"
            );
            assert_ne!(
                at(&sq, cx, cy),
                pal.page,
                "{name} {scale}: the square one has its edge there"
            );
            // The middle of the left end is the frame's edge, and just inside it the field.
            let mid = dev(r.cy());
            assert_ne!(at(&b, dev(r.x), mid), pal.page, "{name} {scale}: left tip");
            assert_ne!(
                at(&b, dev(r.right()) - 1, mid),
                pal.page,
                "{name} {scale}: right tip"
            );
            assert_eq!(
                at(&b, dev(r.x) + dev(20.0), dev(r.y) + 3),
                pal.field,
                "{name}: field fill on top"
            );
        }
    }
}

/// The contrast WCAG asks of text: 7 under high contrast, 4.5 otherwise.
fn want(pal: &Palette) -> f32 {
    if crate::controls::button::high_contrast(pal, false) {
        7.0
    } else {
        4.5
    }
}

#[test]
fn the_pill_the_band_and_the_headings_are_legible_in_all_four_palettes() {
    for (name, pal) in &PALETTES {
        let need = want(pal);
        // The pill's text, placeholder, icon and clear button are on the palette's field fill.
        for (what, ink) in [
            ("text", pal.text),
            ("placeholder", pal.muted),
            ("icon", pal.muted),
        ] {
            let c = contrast(ink, pal.field);
            assert!(c >= need, "{name}: pill {what} {c:.2} (needs {need})");
        }
        // The footer's keys and note are drawn muted, on the band (or the card where unshaded).
        let band = if need >= 7.0 {
            pal.popup
        } else {
            super::draw::band_fill(pal)
        };
        let c = contrast(pal.muted, band);
        assert!(c >= need, "{name}: footer on band {c:.2} (needs {need})");
        // The headings are muted on the card.
        let c = contrast(pal.muted, pal.popup);
        assert!(c >= need, "{name}: heading {c:.2} (needs {need})");
        // The keycaps' text on the band: the text colour, the strongest the palette has.
        assert!(contrast(pal.text, band) >= need, "{name}: text on band");
    }
}

fn looks_search(shaded: bool, caps: bool) -> Search {
    let mut s = Search::new(FramedField::new().with_icon(crate::glyph::SEARCH));
    if caps {
        s = s.with_caps_headings();
    }
    s.set_groups(super::tests::groups());
    s.set_results(super::tests::results(7));
    let mut footer = Footer::new().key("Enter", "run").note("Confirmed first");
    if shaded {
        footer = footer.shaded();
    }
    s.set_footer(Some(footer));
    s.open(FIELD, WIN);
    s
}

fn shot_search(pal: &Palette, scale: f32, s: &mut Search) -> Bitmap {
    let mut b = blank(pal, WIN.w, WIN.h, scale);
    GFX.with(|g| {
        let mut g = g.borrow_mut();
        let mut p = Painter::new(&mut b, &mut g, scale);
        let mut pics = |_: &mut Painter<'_>, _: Rect, _: u64| false;
        draw_search(&mut p, pal, s, FIELD, WIN, false, false, &mut pics);
    });
    b
}

/// Whether device pixel (`x`, `y`) of a bitmap at `scale` is inside `r` (logical).
fn inside(r: Rect, scale: f32, x: u32, y: u32) -> bool {
    let (fx, fy) = (x as f32 / scale, y as f32 / scale);
    fx >= r.x - 1.0 && fx < r.right() + 1.0 && fy >= r.y - 1.0 && fy < r.bottom() + 1.0
}

#[test]
fn a_shaded_footer_changes_only_the_footer_and_fills_it_with_the_band_colour() {
    for (name, pal) in &PALETTES {
        for scale in SCALES {
            let mut plain = looks_search(false, false);
            let mut shaded = looks_search(true, false);
            let a = shot_search(pal, scale, &mut plain);
            let b = shot_search(pal, scale, &mut shaded);
            let f = shaded.footer_rect();
            assert!(f.w > 0.0);
            let mut changed = 0;
            for y in 0..a.height {
                for x in 0..a.width {
                    if at(&a, x, y) != at(&b, x, y) {
                        changed += 1;
                        assert!(
                            inside(f, scale, x, y),
                            "{name} {scale}: ({x},{y}) is outside the footer"
                        );
                    }
                }
            }
            if crate::controls::button::high_contrast(pal, false) {
                assert_eq!(changed, 0, "{name}: no fill under high contrast");
            } else {
                assert!(
                    changed > 1000,
                    "{name} {scale}: the band was painted ({changed})"
                );
                // A point of the band that has no key, no note and no line on it, in the middle.
                let (px, py) = ((f.cx() * scale) as u32, ((f.y + f.h - 3.0) * scale) as u32);
                assert_eq!(
                    at(&b, px, py),
                    super::draw::band_fill(pal),
                    "{name} {scale}"
                );
                // The card's bottom corner stays round: the pixel at the very corner is not band.
                let corner = (
                    (f.x * scale) as u32 + 1,
                    ((f.bottom() * scale) as u32).saturating_sub(2),
                );
                assert_ne!(
                    at(&b, corner.0, corner.1),
                    super::draw::band_fill(pal),
                    "{name}: corner"
                );
                // And the line at the top of the footer is still the popup line.
                assert_eq!(
                    at(&b, px, (f.y * scale) as u32),
                    pal.popup_line,
                    "{name} {scale}: line"
                );
            }
        }
    }
}

#[test]
fn caps_headings_change_only_the_heading_rows_and_not_the_layout() {
    for (name, pal) in &PALETTES {
        for scale in SCALES {
            let mut plain = looks_search(false, false);
            let mut caps = looks_search(false, true);
            assert!(caps.caps_headings() && !plain.caps_headings());
            let a = shot_search(pal, scale, &mut plain);
            let b = shot_search(pal, scale, &mut caps);
            let heads: Vec<Rect> = (0..plain.results().len())
                .filter_map(|i| plain.heading_rect(i))
                .collect();
            assert!(!heads.is_empty());
            for i in 0..plain.results().len() {
                assert_eq!(plain.row_rect(i), caps.row_rect(i), "rows do not move");
            }
            for y in 0..a.height {
                for x in 0..a.width {
                    if at(&a, x, y) != at(&b, x, y) {
                        assert!(
                            heads.iter().any(|h| inside(*h, scale, x, y)),
                            "{name} {scale}: ({x},{y}) outside every heading"
                        );
                    }
                }
            }
        }
    }
}

/// The sheets of the new looks: Purge's three states with the pill, the keycaps in its trailing
/// room, the shaded footer and the caps headings, in four palettes at 100 % and 150 %. Written
/// to `target/specimen/` (or `TK23_SPECIMEN_DIR`) as `search-pill-<state>-<palette>@<scale>.png`.
#[test]
#[ignore]
fn looks_sheet() {
    let dir = std::env::var_os("TK23_SPECIMEN_DIR").map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen"),
        std::path::PathBuf::from,
    );
    std::fs::create_dir_all(&dir).unwrap();
    let area = Rect::new(0.0, 0.0, 1000.0, 640.0);
    let field = Rect::new(310.0, 8.0, 380.0, field::PILL_HEIGHT);
    for (theme, pal) in &PALETTES {
        for (scale, sfx) in [(1.0f32, "100"), (1.5, "150")] {
            for (name, mut s, _) in super::tests::sheet_states() {
                let text = s.text().to_string();
                *s.field_mut() = pill().with_trailing_room(64.0);
                s.field_mut().field_mut().set_text(&text);
                s.caps_headings = true;
                if let Some(f) = s.footer.as_mut() {
                    f.shaded = true;
                }
                s.open(field, area);
                let mut b = blank(pal, area.w, area.h, scale);
                GFX.with(|g| {
                    let mut g = g.borrow_mut();
                    let mut p = Painter::new(&mut b, &mut g, scale);
                    p.fill(Rect::new(0.0, 0.0, area.w, 56.0), pal.title);
                    p.icon(crate::glyph::DELETE, 14.0, 22.0, 28.0, pal.text);
                    p.text(Face::Semibold, 12.5, 38.0, 28.0, "Purge", pal.text, 120.0);
                    let mut pics = |_: &mut Painter<'_>, _: Rect, _: u64| false;
                    draw_search(&mut p, pal, &mut s, field, area, true, true, &mut pics);
                    if let Some(t) = s.field().trailing_rect(field) {
                        let w = crate::overlay::keycaps_width(&mut p, "Ctrl K");
                        crate::overlay::draw_keycaps(
                            &mut p,
                            pal,
                            Rect::new(t.right() - w - 12.0, t.y, w + 12.0, t.h),
                            "Ctrl K",
                        );
                    }
                });
                b.write_png(&dir.join(format!("search-pill-{name}-{theme}@{sfx}.png")))
                    .unwrap();
            }
        }
    }
}

#[test]
fn a_shaded_footer_respects_the_search_high_contrast_flag() {
    let mut s = looks_search(true, false).with_high_contrast(true);
    let b = shot_search(&LIGHT, 1.0, &mut s);
    let f = s.footer_rect();
    assert_eq!(at(&b, f.cx() as u32, (f.y + f.h - 3.0) as u32), LIGHT.popup);
}
