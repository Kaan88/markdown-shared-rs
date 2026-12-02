//! Tests for [`TextArea::line_height`]: the default is the old 1.45 and draws pixel for pixel
//! as before, another height moves each line by exactly that much, the number is held to its
//! range, and a wrapped paragraph and the placeholder follow it.
//!
//! The sheet a person looks at: `cargo test -p mdshared-ui line_height_sheet -- --ignored`,
//! then open `target/specimen/textarea-line-height-{light,dark}{,-150}.png`.

use super::test_util::{Rig, gfx};
use super::*;
use crate::gfx::{Face, Gfx, Painter, Rect};
use crate::theme::{DARK, LIGHT, Palette};
use mdshared_text::Bitmap;

const W: u32 = 300;
const H: u32 = 160;
const SIZE: f32 = 14.0;
// The shaper rounds a line to whole pixels, so heights are checked to half a pixel a line.

fn area() -> Area {
    Area::new(Rect::new(10.0, 10.0, 280.0, 140.0), Face::Ui, SIZE, 1.0)
}

fn render(a: &mut TextArea, gfx: &mut Gfx, pal: &Palette, scale: f32) -> Bitmap {
    let mut bmp = Bitmap::new((W as f32 * scale) as u32, (H as f32 * scale) as u32);
    bmp.clear(pal.page);
    {
        let mut p = Painter::new(&mut bmp, gfx, scale);
        a.draw(&mut p, area(), &AreaColors::from_palette(pal), true, true);
    }
    bmp
}

const TEXT: &str = "Hello,\nthank you for the draft. The second paragraph is long enough to wrap onto more than one line at this width.\nBest";

#[test]
fn a_text_area_that_never_sets_a_line_height_has_the_old_one() {
    assert_eq!(TextArea::new().line_height_multiple(), 1.45);
    assert_eq!(TextArea::new().line_height_multiple(), layout::LINE);
}

#[test]
fn the_default_area_draws_pixel_for_pixel_what_an_explicit_old_height_draws() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            let mut g = gfx();
            let mut plain = TextArea::with_text(TEXT);
            let mut set = TextArea::with_text(TEXT).line_height(1.45);
            let a = render(&mut plain, &mut g, pal, scale);
            let b = render(&mut set, &mut g, pal, scale);
            assert_eq!(a.pixels, b.pixels, "scale {scale}");
            // And a fresh painter's cache gives the same, so nothing leans on a warm cache.
            let c = render(&mut TextArea::with_text(TEXT), &mut gfx(), pal, scale);
            assert_eq!(a.pixels, c.pixels, "scale {scale}, cold cache");
        }
    }
}

#[test]
fn another_line_height_changes_the_drawing() {
    let mut g = gfx();
    let a = render(&mut TextArea::with_text(TEXT), &mut g, &LIGHT, 1.0);
    let b = render(
        &mut TextArea::with_text(TEXT).line_height(1.6),
        &mut g,
        &LIGHT,
        1.0,
    );
    assert_ne!(a.pixels, b.pixels);
}

#[test]
fn lines_are_the_set_multiple_of_the_size_apart_to_a_whole_pixel() {
    for multiple in [1.0, 1.3, 1.45, 1.6, 2.0] {
        let mut rig = Rig::with(TextArea::with_text("a\nb\nc").line_height(multiple));
        rig.area = area();
        rig.a.set_caret(0);
        let first = rig.caret_rect();
        rig.a.set_caret(2);
        let second = rig.caret_rect();
        rig.a.set_caret(4);
        let third = rig.caret_rect();
        let step = multiple * SIZE;
        assert!(
            (second.y - first.y - step).abs() <= 0.5,
            "{multiple}: {first:?} {second:?} {step}"
        );
        assert!((third.y - second.y - step).abs() <= 0.5, "{multiple}");
        // The caret is the line box at the default height, and the text's height (1.25 times
        // the size, never more than the line) at a height of the caller's.
        let caret = if multiple == 1.45 {
            step
        } else {
            (1.25 * SIZE).min(step)
        };
        assert!((first.h - caret).abs() <= 0.5, "{multiple}: {first:?}");
    }
}

#[test]
fn a_wrapped_paragraph_is_as_tall_as_its_lines_at_the_set_multiple() {
    let narrow = Area::new(Rect::new(0.0, 0.0, 120.0, 300.0), Face::Ui, SIZE, 1.0);
    let text = "one two three four five six seven eight nine ten eleven twelve";
    let mut tall = Rig::with(TextArea::with_text(&format!("{text}\nend")).line_height(1.6));
    tall.area = narrow;
    let mut plain = Rig::with(TextArea::with_text(&format!("{text}\nend")));
    plain.area = narrow;
    let end = text.len() + 1;
    tall.a.set_caret(end);
    plain.a.set_caret(end);
    let (t, p) = (tall.caret_rect(), plain.caret_rect());
    // The tall area's caret is centred on its line: the line starts this far above it.
    let t = Rect::new(t.x, t.y - (1.6 * SIZE - t.h) / 2.0, t.w, 1.6 * SIZE);
    let lines = (p.y / (1.45 * SIZE)).round();
    assert!(lines >= 3.0, "the paragraph wraps: {lines} lines");
    assert!(
        (t.y - lines * 1.6 * SIZE).abs() <= 0.5 * lines,
        "{t:?} {p:?} {lines}"
    );
    assert!((p.y - lines * 1.45 * SIZE).abs() <= 0.5 * lines);
}

#[test]
fn the_line_height_is_held_to_one_to_three_and_a_non_number_gives_the_default() {
    let mut a = TextArea::new();
    for (given, held) in [
        (1.6, 1.6),
        (0.2, 1.0),
        (-5.0, 1.0),
        (9.0, 3.0),
        (f32::INFINITY, 1.45),
        (f32::NAN, 1.45),
        (f32::NEG_INFINITY, 1.45),
    ] {
        a.set_line_height(given);
        assert_eq!(a.line_height_multiple(), held, "{given}");
    }
}

#[test]
fn changing_the_line_height_between_draws_is_taken_at_the_next_one() {
    let mut g = gfx();
    let mut a = TextArea::with_text(TEXT);
    let before = render(&mut a, &mut g, &LIGHT, 1.0);
    a.set_line_height(1.6);
    let after = render(&mut a, &mut g, &LIGHT, 1.0);
    let fresh = render(
        &mut TextArea::with_text(TEXT).line_height(1.6),
        &mut g,
        &LIGHT,
        1.0,
    );
    assert_ne!(before.pixels, after.pixels);
    assert_eq!(after.pixels, fresh.pixels);
    a.set_line_height(1.45);
    let back = render(&mut a, &mut g, &LIGHT, 1.0);
    assert_eq!(before.pixels, back.pixels);
}

#[test]
fn the_placeholder_follows_the_line_height_too() {
    let mut g = gfx();
    let a = render(
        &mut TextArea::new().placeholder("Write to them\nand then more of it, wrapping on"),
        &mut g,
        &LIGHT,
        1.0,
    );
    let b = render(
        &mut TextArea::new()
            .placeholder("Write to them\nand then more of it, wrapping on")
            .line_height(1.6),
        &mut g,
        &LIGHT,
        1.0,
    );
    assert_ne!(a.pixels, b.pixels);
}

/// Light and dark, at scales 1 and 1.5, with the old height beside 1.6.
#[test]
#[ignore = "writes pictures to look at"]
fn line_height_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    for (name, pal) in [("light", &LIGHT), ("dark", &DARK)] {
        for (scale, suffix) in [(1.0, ""), (1.5, "-150")] {
            let mut g = gfx();
            let mut sheet = Bitmap::new((W as f32 * 2.0 * scale) as u32, (H as f32 * scale) as u32);
            sheet.clear(pal.page);
            for (i, multiple) in [1.45, 1.6].into_iter().enumerate() {
                let mut a = TextArea::with_text(TEXT).line_height(multiple);
                let one = render(&mut a, &mut g, pal, scale);
                let ox = (W as f32 * scale) as usize * i;
                let w = one.width as usize;
                for y in 0..one.height as usize {
                    let s = y * w * 4;
                    let d = (y * sheet.width as usize + ox) * 4;
                    sheet.pixels[d..d + w * 4].copy_from_slice(&one.pixels[s..s + w * 4]);
                }
            }
            sheet
                .write_png(&out.join(format!("textarea-line-height-{name}{suffix}.png")))
                .unwrap();
        }
    }
}

#[test]
fn a_caller_line_height_gives_a_caret_as_tall_as_the_text_centred_on_its_line() {
    for multiple in [1.6, 2.0, 3.0] {
        let mut tall = Rig::with(
            TextArea::with_text(
                "abc
def",
            )
            .line_height(multiple),
        );
        tall.area = area();
        tall.a.set_caret(5);
        let c = tall.caret_rect();
        assert!((c.h - 1.25 * SIZE).abs() < 0.01, "{multiple}: {c:?}");
        // Centred on the second line's box.
        let line_top = area().rect.y + multiple * SIZE;
        let mid = line_top + multiple * SIZE / 2.0;
        // The shaper rounds a line to whole pixels.
        assert!((c.cy() - mid).abs() <= 1.0, "{multiple}: {c:?} {mid}");
    }
    // A line shorter than the text's height: the caret is the line.
    let mut short = Rig::with(TextArea::with_text("abc").line_height(1.0));
    short.area = area();
    let c = short.caret_rect();
    assert!((c.h - SIZE).abs() <= 0.5, "{c:?}");
    // The default area keeps the whole line box.
    let mut plain = Rig::with(TextArea::with_text("abc"));
    plain.area = area();
    assert!((plain.caret_rect().h - 1.45 * SIZE).abs() <= 0.5);
}
