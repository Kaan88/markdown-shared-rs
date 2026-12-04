#![allow(clippy::single_range_in_vec_init)] // the API takes a slice of ranges
//! Selection drawn the Windows way under high contrast: an opaque fill in the system Highlight
//! and the selected text in HighlightText, for the text field, the text area and the rich block
//! (and the framed controls that draw a text field). The checks draw a scene with the selection
//! and the same scene with none, and look at what differs, so no font's widths are assumed. The
//! old look under every other palette, pixel for pixel against a copy of the old code, is in
//! each widget's own `hc_tests`.
//!
//! The sheet a person looks at: `cargo test --release -p mdshared-ui hc_selection_sheet --
//! --ignored`, then open `target/specimen/hc-sel/*.png` (or the directory in `HC_SEL_OUT`).

use crate::cover::contrast;
use crate::gfx::{Face, Gfx, Painter, Rect, Rgb};
use crate::hc_check_tests::{READABLE, check_selection, contrast_palettes, pair, px};
use crate::richtext::block::{
    BlockColors, BlockStyle, BlockText, Ink, InlineBox, RichLayouts, RunStyle, Span, draw,
    draw_back, draw_box_selection, draw_text_selected,
};
use crate::textarea::{Area, AreaColors, TextArea};
use crate::textfield::{FieldColors, TextField};
use crate::theme::{DARK, LIGHT, Palette};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT, HighlightPair, highlight_pair};
use mdshared_text::Bitmap;

const SCALES: [f32; 2] = [1.0, 1.5];
const FIELD_TEXT: &str = "Select these words, please";
const AREA_TEXT: &str = "alpha beta gamma delta\nepsilon zeta eta theta iota\nkappa lambda mu";
const BLOCK_TEXT: &str = "one two three four five six seven eight nine ten eleven twelve";

fn page(pal: &Palette, w: f32, h: f32, scale: f32) -> Bitmap {
    let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
    bmp.clear(pal.page);
    bmp
}

fn field_colors(pal: &Palette) -> FieldColors {
    FieldColors {
        text: pal.text,
        placeholder: pal.muted,
        selection: pal.selection,
        caret: pal.text,
    }
}

/// The field with `select` chars 3..16 selected, or none, drawn focused with the caret off.
fn field_scene(
    g: &mut Gfx,
    pal: &Palette,
    hl: Option<HighlightPair>,
    select: bool,
    scale: f32,
) -> Bitmap {
    let mut bmp = page(pal, 240.0, 40.0, scale);
    let mut f = TextField::new();
    f.set_text(FIELD_TEXT);
    let at = if select { 16 } else { 3 };
    f.select_range(3..at);
    let mut p = Painter::new(&mut bmp, g, scale);
    p.fill(Rect::new(8.0, 6.0, 224.0, 28.0), pal.field);
    f.draw_highlighted(
        &mut p,
        Rect::new(14.0, 6.0, 212.0, 28.0),
        Face::Ui,
        14.0,
        &field_colors(pal),
        hl,
        "",
        true,
        false,
    );
    bmp
}

fn area_scene(
    g: &mut Gfx,
    pal: &Palette,
    hl: Option<HighlightPair>,
    select: bool,
    scale: f32,
) -> Bitmap {
    let mut bmp = page(pal, 240.0, 100.0, scale);
    let mut a = TextArea::with_text(AREA_TEXT);
    // From the second word of line one to the middle of line three: three lines.
    a.select_range(6..if select { 52 } else { 6 });
    let mut p = Painter::new(&mut bmp, g, scale);
    let area = Area::new(Rect::new(8.0, 6.0, 224.0, 88.0), Face::Mono, 14.0, scale);
    a.draw_highlighted(
        &mut p,
        area,
        &AreaColors::from_palette(pal),
        hl,
        true,
        false,
    );
    bmp
}

/// A block of wrapped text in a magenta ink, with `select` bytes 6..30 selected (three lines).
fn block_scene(
    g: &mut Gfx,
    pal: &Palette,
    hl: Option<HighlightPair>,
    select: bool,
    scale: f32,
) -> Bitmap {
    let mut bmp = page(pal, 240.0, 120.0, scale);
    let style = BlockStyle::new(15.0, [200, 0, 200], pal.accent);
    let spans = [
        Span::new(14..19, RunStyle::default().underline()),
        Span::new(20..24, RunStyle::default().ink(Ink::Link).link(1)),
    ];
    let t = BlockText::new(BLOCK_TEXT, style).spans(&spans);
    let block = RichLayouts::new().layout(g, 1, 1, 110.0, scale, &t);
    let mut colors = BlockColors::from_palette(pal);
    colors.highlight = hl;
    let sel = if select { vec![6..30] } else { vec![] };
    let mut p = Painter::new(&mut bmp, g, scale);
    draw(&mut p, &block, 10.0, 8.0, &colors, &sel, None);
    bmp
}

#[test]
fn the_pair_is_the_palettes_accent_pair_under_high_contrast_and_none_otherwise() {
    for (name, pal, flag) in contrast_palettes() {
        let hl = pair(&pal, flag);
        assert_eq!((hl.fill, hl.text), (pal.accent, pal.on_accent), "{name}");
        assert!(
            contrast(hl.text, hl.fill) >= READABLE,
            "{name}: {:?} on {:?}",
            hl.text,
            hl.fill
        );
    }
    for pal in [LIGHT, DARK] {
        assert_eq!(highlight_pair(&pal, false), None);
    }
    // The flag alone makes a pair of any palette: the host says it is high contrast.
    assert!(highlight_pair(&LIGHT, true).is_some());
}

#[test]
fn a_text_field_selection_is_an_opaque_highlight_with_highlight_text() {
    let mut g = Gfx::new();
    for (name, pal, flag) in contrast_palettes() {
        let hl = pair(&pal, flag);
        for scale in SCALES {
            let with = field_scene(&mut g, &pal, Some(hl), true, scale);
            let without = field_scene(&mut g, &pal, Some(hl), false, scale);
            check_selection(&with, &without, hl, &format!("field {name} x{scale}"));
        }
    }
}

#[test]
fn a_text_area_selection_over_three_lines_is_opaque_with_highlight_text() {
    let mut g = Gfx::new();
    for (name, pal, flag) in contrast_palettes() {
        let hl = pair(&pal, flag);
        for scale in SCALES {
            let with = area_scene(&mut g, &pal, Some(hl), true, scale);
            let without = area_scene(&mut g, &pal, Some(hl), false, scale);
            let diff = check_selection(&with, &without, hl, &format!("area {name} x{scale}"));
            // Three lines of text were selected: the changed rows reach across at least three
            // line heights, with no gap of an unchanged line between the first and the last.
            let (top, bottom) = (
                diff.iter().map(|d| d.1).min().unwrap(),
                diff.iter().map(|d| d.1).max().unwrap(),
            );
            assert!(
                (bottom - top) as f32 >= 2.0 * 14.0 * scale,
                "{name}: {top}..{bottom}"
            );
            for y in top..=bottom {
                assert!(
                    diff.iter().any(|d| d.1 == y),
                    "{name}: row {y} has no change"
                );
            }
        }
    }
}

#[test]
fn a_rich_block_selection_over_wrapped_lines_is_opaque_with_highlight_text() {
    let mut g = Gfx::new();
    for (name, pal, flag) in contrast_palettes() {
        let hl = pair(&pal, flag);
        for scale in SCALES {
            let with = block_scene(&mut g, &pal, Some(hl), true, scale);
            let without = block_scene(&mut g, &pal, Some(hl), false, scale);
            let diff = check_selection(&with, &without, hl, &format!("block {name} x{scale}"));
            let rows: std::collections::BTreeSet<i32> = diff.iter().map(|d| d.1).collect();
            let (top, bottom) = (*rows.first().unwrap(), *rows.last().unwrap());
            assert!(
                (bottom - top) as f32 >= 2.0 * 15.0 * scale,
                "{name}: {top}..{bottom}"
            );
            // No glyph pixel of the block's own ink survives in the selection.
            for &(x, y) in &diff {
                assert_ne!(px(&with, x, y), [200, 0, 200], "{name}: ink at {x},{y}");
            }
        }
    }
}

#[test]
fn a_selected_inline_box_keeps_its_picture_and_gets_a_frame_in_the_fill() {
    let mut g = Gfx::new();
    let text = "ab\u{FFFC}cd";
    let boxes = [InlineBox::new(1, 2, 24.0, 16.0)];
    for (name, pal, flag) in contrast_palettes() {
        let hl = pair(&pal, flag);
        for scale in SCALES {
            let style = BlockStyle::new(15.0, [200, 0, 200], pal.accent);
            let t = BlockText::new(text, style).boxes(&boxes);
            let block = RichLayouts::new().layout(&mut g, 1, 1, f32::INFINITY, scale, &t);
            let mut colors = BlockColors::from_palette(&pal);
            colors.highlight = Some(hl);
            let mut bmp = page(&pal, 120.0, 50.0, scale);
            let sel = [0..text.len()];
            let (ox, oy) = (6.0, 6.0);
            let rect = block.boxes()[0].rect;
            let mut p = Painter::new(&mut bmp, &mut g, scale);
            draw_back(&mut p, &block, ox, oy, &colors, &sel);
            draw_text_selected(&mut p, &block, ox, oy, &colors, &sel);
            // The caller's picture, then the box's selection over it.
            let image = Rect::new(ox + rect.x, oy + rect.y, rect.w, rect.h);
            p.fill(image, [10, 200, 10]);
            draw_box_selection(&mut p, &block, ox, oy, &colors, &sel);
            let f = |v: f32| (v * scale).round() as i32;
            let (x0, y0) = (f(ox) + f(rect.x), f(oy) + f(rect.y));
            let (x1, y1) = (f(ox) + f(rect.x + rect.w), f(oy) + f(rect.y + rect.h));
            for (x, y) in [(x0, y0), (x1 - 1, y0), (x0, y1 - 1), (x1 - 1, y1 - 1)] {
                assert_eq!(px(&bmp, x, y), hl.fill, "{name} x{scale}: frame at {x},{y}");
            }
            assert_eq!(
                px(&bmp, (x0 + x1) / 2, (y0 + y1) / 2),
                [10, 200, 10],
                "{name} x{scale}: the picture shows"
            );
        }
    }
}

#[test]
fn outside_high_contrast_the_framed_controls_draw_the_old_selection() {
    use crate::controls::field::{self, FramedField, Look};
    // The same field drawn through the control, with the high-contrast flag off and on, under
    // the light palette: off draws the 0.35 blend, on the opaque fill.
    let mut g = Gfx::new();
    let mut draw_it = |flag: bool| {
        let mut bmp = page(&LIGHT, 240.0, 50.0, 1.0);
        let mut f = FramedField::new();
        f.field_mut().set_text(FIELD_TEXT);
        f.field_mut().select_range(3..16);
        let r = Rect::new(8.0, 8.0, 224.0, 32.0);
        let look = Look {
            focused: true,
            high_contrast: flag,
            ..Look::default()
        };
        let mut p = Painter::new(&mut bmp, &mut g, 1.0);
        field::draw(&mut p, &LIGHT, r, &mut f, look, false);
        (bmp, f.text_rect(r))
    };
    let ((off, area), (on, _)) = (draw_it(false), draw_it(true));
    let fill = LIGHT.accent;
    let count = |b: &Bitmap, c: Rgb| {
        (area.y as i32..area.bottom() as i32)
            .flat_map(|y| (area.x as i32..area.right() as i32).map(move |x| (x, y)))
            .filter(|&(x, y)| px(b, x, y) == c)
            .count()
    };
    // The focus glow shares the accent with the fill, so compare the two: the flag adds the
    // opaque highlight.
    assert!(
        count(&on, fill) > count(&off, fill) + 100,
        "the flag draws the opaque highlight: {} against {}",
        count(&on, fill),
        count(&off, fill)
    );
}

#[test]
#[ignore = "writes sheets for a person to look at"]
fn hc_selection_sheet() {
    let out = std::env::var_os("HC_SEL_OUT").map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen/hc-sel"),
        std::path::PathBuf::from,
    );
    std::fs::create_dir_all(&out).unwrap();
    let mut g = Gfx::new();
    for (name, pal, hc) in [
        ("light", LIGHT, false),
        ("dark", DARK, false),
        ("hc-light", HIGH_CONTRAST_LIGHT, true),
        ("hc-dark", HIGH_CONTRAST_DARK, true),
    ] {
        for (scale, tail) in [(1.0f32, "-100"), (1.5, "-150")] {
            let hl = highlight_pair(&pal, false).filter(|_| hc);
            let parts = [
                field_scene(&mut g, &pal, hl, true, scale),
                area_scene(&mut g, &pal, hl, true, scale),
                block_scene(&mut g, &pal, hl, true, scale),
            ];
            let w = parts[0].width;
            let h: u32 = parts.iter().map(|b| b.height).sum();
            let mut sheet = Bitmap::new(w, h);
            let mut y = 0usize;
            for b in &parts {
                let n = b.pixels.len();
                sheet.pixels[y..y + n].copy_from_slice(&b.pixels);
                y += n;
            }
            sheet
                .write_png(&out.join(format!("hc-sel-{name}{tail}.png")))
                .unwrap();
        }
    }
}
