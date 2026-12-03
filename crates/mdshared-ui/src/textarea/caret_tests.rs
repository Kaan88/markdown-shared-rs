//! Tests for [`TextArea::caret_height`], [`TextArea::caret_anchor`] and
//! [`TextArea::caret_line_box`]: an area that touches none of them has the caret it had (the
//! old values, worked out here by the old rules, and the old pixels, drawn by hand), a height
//! and an anchor place the caret as asked and inside its line, a nonsense height is held or
//! ignored, and the line box follows the caret across soft wraps, an empty text and the last
//! line. The fonts are the system's, so nothing here assumes a width or an exact colour in
//! anti-aliased text: rectangles are compared with rectangles, and drawings with drawings.
//!
//! The sheet a person looks at: `cargo test -p mdshared-ui caret_sheet -- --ignored`, then open
//! `target/specimen/textarea-caret-{light,dark}{,-150}.png`.

use super::test_util::{Rig, gfx};
use super::*;
use crate::gfx::{Face, Gfx, Painter, Rect};
use crate::theme::{DARK, LIGHT, Palette};
use mdshared_text::Bitmap;

const SIZE: f32 = 14.0;
const W: u32 = 300;
const H: u32 = 160;
const TEXT: &str = "Hello,\nthank you for the draft. The second paragraph is long enough to wrap onto more than one line at this width.\nBest";

fn area_at(scale: f32) -> Area {
    Area::new(Rect::new(10.0, 10.0, 280.0, 140.0), Face::Ui, SIZE, scale)
}

fn rig(a: TextArea, scale: f32) -> Rig {
    let mut r = Rig::with(a);
    r.area = area_at(scale);
    r
}

fn line_box(r: &mut Rig) -> Rect {
    r.a.caret_line_box(&mut r.gfx, r.area)
        .expect("a valid area")
}

fn render(a: &mut TextArea, gfx: &mut Gfx, pal: &Palette, scale: f32, focused: bool) -> Bitmap {
    let mut bmp = Bitmap::new((W as f32 * scale) as u32, (H as f32 * scale) as u32);
    bmp.clear(pal.page);
    let mut p = Painter::new(&mut bmp, gfx, scale);
    a.draw(
        &mut p,
        area_at(scale),
        &AreaColors::from_palette(pal),
        focused,
        true,
    );
    bmp
}

/// The unfocused drawing of `a` with `caret` filled over it in the caret colour: what a
/// focused area must draw, worked out without the area's own caret code.
fn by_hand(a: &mut TextArea, gfx: &mut Gfx, pal: &Palette, scale: f32, caret: Rect) -> Bitmap {
    let mut bmp = render(a, gfx, pal, scale, false);
    let mut p = Painter::new(&mut bmp, gfx, scale);
    p.fill(caret, AreaColors::from_palette(pal).caret);
    bmp
}

fn near(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() <= 0.51, "{what}: {a} against {b}");
}

#[test]
fn an_area_that_sets_nothing_keeps_the_whole_line_box_as_its_caret_as_it_always_did() {
    for scale in [1.0, 1.5] {
        for at in [0, 3, 7, TEXT.len() / 2, TEXT.len()] {
            let mut r = rig(TextArea::with_text(TEXT), scale);
            r.a.set_caret(at);
            let (c, b) = (r.caret_rect(), line_box(&mut r));
            // The old rule: the caret is the line box, top and height.
            assert_eq!((c.y, c.h), (b.y, b.h), "scale {scale}, at {at}");
            near(b.h, 1.45 * SIZE, "the line");
        }
    }
}

#[test]
fn an_area_with_only_a_line_height_keeps_the_text_high_caret_centred_on_its_line() {
    for scale in [1.0, 1.5] {
        for multiple in [1.0, 1.6, 2.0] {
            let mut r = rig(TextArea::with_text(TEXT).line_height(multiple), scale);
            r.a.set_caret(9);
            let (c, b) = (r.caret_rect(), line_box(&mut r));
            // The K-caret rule, computed here: 1.25 times the size, centred, within the line.
            let h = (1.25 * SIZE).min(b.h);
            assert_eq!(c.h, h, "scale {scale}, {multiple}");
            assert_eq!(c.y, b.y + (b.h - h) / 2.0, "scale {scale}, {multiple}");
        }
    }
}

#[test]
fn the_default_area_draws_the_old_caret_pixel_for_pixel() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            for multiple in [None, Some(1.6)] {
                let make = || match multiple {
                    Some(m) => TextArea::with_text(TEXT).line_height(m),
                    None => TextArea::with_text(TEXT),
                };
                let mut g = gfx();
                let mut a = make();
                a.set_caret(9);
                // The old caret, by the old rules (the whole box, or 1.25 centred).
                let mut probe = rig(make(), scale);
                probe.a.set_caret(9);
                let b = line_box(&mut probe);
                let (y, h) = match multiple {
                    None => (b.y, b.h),
                    Some(_) => {
                        let h = (1.25 * SIZE).min(b.h);
                        (b.y + (b.h - h) / 2.0, h)
                    }
                };
                let x = probe.caret_rect().x;
                let old = Rect::new(x, y, (1.0 / scale).max(1.0), h);
                let drawn = render(&mut a, &mut g, pal, scale, true);
                let expect = by_hand(&mut a, &mut g, pal, scale, old);
                assert_eq!(drawn.pixels, expect.pixels, "scale {scale}, {multiple:?}");
                // Setting nothing and setting the defaults' own are the same drawing.
                let mut c = make().caret_anchor(CaretAnchor::default());
                c.set_caret(9);
                assert_eq!(
                    render(&mut c, &mut g, pal, scale, true).pixels,
                    drawn.pixels,
                    "scale {scale}, {multiple:?}, the default anchor named"
                );
            }
        }
    }
}

#[test]
fn a_caret_height_is_that_many_times_the_size_centred_on_the_line() {
    for scale in [1.0, 1.5] {
        for factor in [0.8, 1.0, 1.15, 1.25] {
            let mut r = rig(TextArea::with_text(TEXT).caret_height(factor), scale);
            r.a.set_caret(9);
            let (c, b) = (r.caret_rect(), line_box(&mut r));
            assert_eq!(c.h, factor * SIZE, "scale {scale}, {factor}");
            near(c.cy(), b.cy(), "centred");
            assert_eq!(c.w, (1.0 / scale).max(1.0));
        }
    }
}

#[test]
fn a_caret_standing_on_the_text_bottom_is_as_tall_as_asked_and_inside_its_line_box() {
    for scale in [1.0, 1.5] {
        for multiple in [1.45, 1.6, 2.0] {
            let base = || {
                TextArea::with_text(TEXT)
                    .line_height(multiple)
                    .caret_height(1.15)
            };
            let mut centred = rig(base(), scale);
            let mut bottom = rig(base().caret_anchor(CaretAnchor::TextBottom), scale);
            for at in [0, 9, TEXT.len()] {
                centred.a.set_caret(at);
                bottom.a.set_caret(at);
                let (c, b) = (centred.caret_rect(), bottom.caret_rect());
                let l = line_box(&mut bottom);
                assert_eq!(b.h, c.h, "same height: scale {scale}, {multiple}, {at}");
                assert_eq!(b.h, 1.15 * SIZE);
                assert_eq!(b.x, c.x);
                // Inside the line box. Whether it is lower than the centred caret depends on the
                // font's ascent and descent (on Linux's default font it is not), so that is not
                // asserted; where it stands is checked against the ink in the next test.
                assert!(
                    b.y >= l.y - 0.01 && b.bottom() <= l.bottom() + 0.01,
                    "{b:?} {l:?}"
                );
            }
        }
    }
}

#[test]
fn the_text_bottom_is_below_the_baseline_and_above_the_line_box_bottom() {
    // "H" has no descender: the lowest row of its ink is the baseline. The text's bottom is the
    // font's descent below that, whatever the font's width is.
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            let mut g = gfx();
            let mut a = TextArea::with_text("HHHH")
                .line_height(1.6)
                .caret_height(1.15)
                .caret_anchor(CaretAnchor::TextBottom);
            a.set_caret(2);
            let ink = render(&mut a, &mut g, pal, scale, false);
            let page = pal.page;
            let w = ink.width as usize;
            let row_inked = |y: usize| {
                (0..w).any(|x| {
                    let at = (y * w + x) * 4;
                    [ink.pixels[at + 2], ink.pixels[at + 1], ink.pixels[at]] != page
                })
            };
            let last = (0..ink.height as usize).rev().find(|&y| row_inked(y));
            let baseline = (last.expect("the letters are drawn") + 1) as f32 / scale;
            let mut r = rig(
                TextArea::with_text("HHHH")
                    .line_height(1.6)
                    .caret_height(1.15)
                    .caret_anchor(CaretAnchor::TextBottom),
                scale,
            );
            r.a.set_caret(2);
            let (c, l) = (r.caret_rect(), line_box(&mut r));
            let below = c.bottom() - baseline;
            assert!(
                below > 0.08 * SIZE && below < 0.45 * SIZE,
                "scale {scale}: caret bottom {} baseline {baseline}",
                c.bottom()
            );
            assert!(
                c.bottom() < l.bottom(),
                "the line box has room under the text"
            );
        }
    }
}

#[test]
fn an_anchor_alone_gives_the_text_high_caret() {
    for scale in [1.0, 1.5] {
        let mut r = rig(
            TextArea::with_text(TEXT).caret_anchor(CaretAnchor::TextBottom),
            scale,
        );
        r.a.set_caret(9);
        assert_eq!(r.caret_rect().h, 1.25 * SIZE);
        assert_eq!(r.a.caret_height_factor(), None);
        assert_eq!(r.a.caret_anchoring(), CaretAnchor::TextBottom);
    }
}

#[test]
fn a_caret_height_is_held_to_half_to_twice_the_size_and_never_taller_than_its_line() {
    let mut a = TextArea::new();
    for (given, held) in [
        (1.15, 1.15),
        (0.1, 0.5),
        (-4.0, 0.5),
        (0.0, 0.5),
        (9.0, 2.0),
    ] {
        a.set_caret_height(Some(given));
        assert_eq!(a.caret_height_factor(), Some(held), "{given}");
    }
    // The line box is 1.0 times the size here; no caret is taller.
    let mut r = rig(
        TextArea::with_text("abc")
            .line_height(1.0)
            .caret_height(2.0),
        1.0,
    );
    r.a.set_caret(1);
    let (c, b) = (r.caret_rect(), line_box(&mut r));
    assert!(c.h <= b.h + 0.01 && c.y >= b.y - 0.01, "{c:?} {b:?}");
    let mut r = rig(
        TextArea::with_text("abc")
            .line_height(1.0)
            .caret_height(2.0)
            .caret_anchor(CaretAnchor::TextBottom),
        1.5,
    );
    r.a.set_caret(1);
    let (c, b) = (r.caret_rect(), line_box(&mut r));
    assert!(c.h <= b.h + 0.01 && c.y >= b.y - 0.01 && c.bottom() <= b.bottom() + 0.01);
}

#[test]
fn a_caret_height_that_is_not_a_number_is_ignored_and_none_goes_back_to_the_old_caret() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(
            TextArea::new().caret_height(bad).caret_height_factor(),
            None
        );
        let mut a = TextArea::new().caret_height(1.15);
        a.set_caret_height(Some(bad));
        assert_eq!(a.caret_height_factor(), Some(1.15), "{bad}");
    }
    let mut r = rig(TextArea::with_text("abc").caret_height(f32::NAN), 1.0);
    let (c, b) = (r.caret_rect(), line_box(&mut r));
    assert_eq!(
        (c.y, c.h),
        (b.y, b.h),
        "a nonsense height leaves the old caret"
    );
    let mut a = TextArea::new().caret_height(1.15);
    a.set_caret_height(None);
    assert_eq!(a.caret_height_factor(), None);
    // The scale of the area as nonsense too: no panic, a rectangle or nothing.
    let mut r = rig(TextArea::with_text("abc").caret_height(1.15), 1.0);
    r.area = Area::new(Rect::new(0.0, 0.0, 100.0, 50.0), Face::Ui, f32::NAN, 1.0);
    let _ = r.a.caret_rect(&mut r.gfx, r.area);
    let _ = r.a.caret_line_box(&mut r.gfx, r.area);
    r.area = Area::new(Rect::new(0.0, 0.0, 0.0, 0.0), Face::Ui, SIZE, 1.0);
    assert!(r.a.caret_rect(&mut r.gfx, r.area).is_none());
    assert!(r.a.caret_line_box(&mut r.gfx, r.area).is_none());
}

#[test]
fn the_line_box_is_the_whole_line_at_the_caret_in_the_carets_space() {
    for scale in [1.0, 1.5] {
        let mut r = rig(TextArea::with_text("one\ntwo\nthree"), scale);
        let top = r.area.rect.y;
        let left = r.area.rect.x;
        let mut last = None;
        for (at, line) in [(0, 0.0), (5, 1.0), (9, 2.0)] {
            r.a.set_caret(at);
            let b = line_box(&mut r);
            // Each line is rounded to whole pixels, so the error grows by half a pixel a line.
            let want = top + line * 1.45 * SIZE;
            assert!((b.y - want).abs() <= 0.51 * (line + 1.0), "{b:?} {want}");
            near(b.h, 1.45 * SIZE, "the line's height");
            assert_eq!(b.x, left);
            assert!(b.w > 0.0, "a line with text has a width");
            let c = r.caret_rect();
            // The caret's x is inside the box's span, and the caret is inside the box.
            assert!(c.x >= b.x && c.x <= b.right() + 1.0, "{c:?} {b:?}");
            assert!(c.y >= b.y - 0.01 && c.bottom() <= b.bottom() + 0.01);
            last = Some(b);
        }
        // The last line: the caret at the end of the text is on the box of the last line.
        r.a.set_caret(13);
        assert_eq!(Some(line_box(&mut r)), last);
    }
}

#[test]
fn the_line_box_of_an_empty_text_is_the_one_empty_line_and_the_caret_is_inside_it() {
    for scale in [1.0, 1.5] {
        for a in [
            TextArea::new(),
            TextArea::new()
                .caret_height(1.15)
                .caret_anchor(CaretAnchor::TextBottom),
        ] {
            let mut r = rig(a, scale);
            let b = line_box(&mut r);
            assert_eq!((b.x, b.y, b.w), (r.area.rect.x, r.area.rect.y, 0.0));
            near(b.h, 1.45 * SIZE, "the empty line");
            let c = r.caret_rect();
            assert!(
                c.y >= b.y - 0.01 && c.bottom() <= b.bottom() + 0.01,
                "{c:?} {b:?}"
            );
            assert!(c.h > 0.0);
        }
        // An empty last line, after a line break, is empty too.
        let mut r = rig(TextArea::with_text("ab\n"), scale);
        r.a.set_caret(3);
        let b = line_box(&mut r);
        assert_eq!(b.w, 0.0);
        near(b.y, r.area.rect.y + 1.45 * SIZE, "the second line");
    }
}

#[test]
fn at_a_soft_wrap_the_line_box_is_the_line_the_caret_is_drawn_on() {
    let narrow = Area::new(Rect::new(0.0, 0.0, 110.0, 300.0), Face::Ui, SIZE, 1.0);
    let text = "one two three four five six seven eight nine ten eleven twelve";
    for anchor in [CaretAnchor::Centred, CaretAnchor::TextBottom] {
        let mut r = Rig::with(
            TextArea::with_text(text)
                .caret_height(1.15)
                .caret_anchor(anchor),
        );
        r.area = narrow;
        // The first soft wrap: find the byte where the caret drops to the next line.
        let mut wrap = None;
        let mut y0 = None;
        for at in 0..text.len() {
            r.a.set_caret(at);
            let y = line_box(&mut r).y;
            match y0 {
                None => y0 = Some(y),
                Some(first) if y > first + 1.0 => {
                    wrap = Some(at);
                    break;
                }
                _ => {}
            }
        }
        let at = wrap.expect("the text wraps");
        r.a.set_caret(at);
        r.a.affinity = parley::Affinity::Downstream;
        let (down_box, down) = (line_box(&mut r), r.caret_rect());
        r.a.affinity = parley::Affinity::Upstream;
        let (up_box, up) = (line_box(&mut r), r.caret_rect());
        // Downstream: the start of the lower line; upstream: the end of the upper one.
        assert!(up_box.y < down_box.y, "{up_box:?} {down_box:?}");
        near(down_box.y - up_box.y, up_box.h, "one line apart");
        assert!(up.bottom() <= up_box.bottom() + 0.01 && up.y >= up_box.y - 0.01);
        assert!(down.bottom() <= down_box.bottom() + 0.01 && down.y >= down_box.y - 0.01);
        assert!(
            up.x > down.x,
            "the end of the upper line is to the right of the start"
        );
    }
}

#[test]
fn the_drawn_caret_the_returned_rectangle_and_the_accessor_are_one_rectangle() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            for (factor, anchor) in [
                (None, CaretAnchor::Centred),
                (Some(1.15), CaretAnchor::Centred),
                (Some(1.15), CaretAnchor::TextBottom),
                (None, CaretAnchor::TextBottom),
            ] {
                let make = || {
                    let mut a = TextArea::with_text(TEXT)
                        .caret_anchor(anchor)
                        .line_height(1.6);
                    if let Some(f) = factor {
                        a.set_caret_height(Some(f));
                    }
                    a.set_caret(9);
                    a
                };
                let mut g = gfx();
                let mut a = make();
                let mut bmp = Bitmap::new((W as f32 * scale) as u32, (H as f32 * scale) as u32);
                bmp.clear(pal.page);
                let returned = {
                    let mut p = Painter::new(&mut bmp, &mut g, scale);
                    a.draw(
                        &mut p,
                        area_at(scale),
                        &AreaColors::from_palette(pal),
                        true,
                        true,
                    )
                }
                .expect("drawn");
                let mut probe = rig(make(), scale);
                assert_eq!(returned, probe.caret_rect(), "{factor:?} {anchor:?}");
                let expect = by_hand(&mut make(), &mut g, pal, scale, returned);
                assert_eq!(bmp.pixels, expect.pixels, "{factor:?} {anchor:?} {scale}");
            }
        }
    }
}

#[test]
fn the_menu_key_and_the_scroll_use_the_same_caret() {
    // Far down a long text, the caret is brought into view whole, and the rectangle stays in
    // the area at every anchor.
    let long = "line\n".repeat(60);
    for anchor in [CaretAnchor::Centred, CaretAnchor::TextBottom] {
        let mut r = rig(
            TextArea::with_text(&long)
                .caret_height(1.15)
                .caret_anchor(anchor),
            1.5,
        );
        r.a.set_caret(long.len());
        let c = r.caret_rect();
        let v = r.area.rect;
        assert!(c.y >= v.y && c.bottom() <= v.bottom(), "{c:?} {v:?}");
        let b = line_box(&mut r);
        assert!(
            b.y >= v.y - 0.01 && b.bottom() <= v.bottom() + 0.01,
            "{b:?} {v:?}"
        );
    }
}

/// Light and dark, at scales 1 and 1.5, enlarged: the default caret beside 1.15 times the size
/// standing on the text's bottom, with the line box's top and bottom marked.
#[test]
#[ignore = "writes pictures to look at"]
fn caret_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    let (pw, ph) = (150u32, 40u32);
    let zoom = 6usize;
    for (name, pal) in [("light", &LIGHT), ("dark", &DARK)] {
        for (scale, suffix) in [(1.0f32, ""), (1.5, "-150")] {
            let mut g = gfx();
            let (bw, bh) = ((pw as f32 * scale) as usize, (ph as f32 * scale) as usize);
            let mut sheet = Bitmap::new((bw * zoom * 2) as u32, (bh * zoom) as u32);
            sheet.clear(pal.page);
            for (i, tall) in [false, true].into_iter().enumerate() {
                let mut a = TextArea::with_text("Hello, thank you");
                if tall {
                    a = a.caret_height(1.15).caret_anchor(CaretAnchor::TextBottom);
                }
                a.set_caret(12);
                let area = Area::new(Rect::new(6.0, 6.0, 138.0, 28.0), Face::Ui, SIZE, scale);
                let mut one = Bitmap::new(bw as u32, bh as u32);
                one.clear(pal.page);
                let mut p = Painter::new(&mut one, &mut g, scale);
                a.draw(&mut p, area, &AreaColors::from_palette(pal), true, true);
                let b = a.caret_line_box(p.gfx, area).unwrap();
                let mark = pal.muted;
                p.fill_a(Rect::new(b.x, b.y, 130.0, 1.0 / scale), mark, 0.6);
                p.fill_a(Rect::new(b.x, b.bottom(), 130.0, 1.0 / scale), mark, 0.6);
                for y in 0..bh * zoom {
                    for x in 0..bw * zoom {
                        let s = ((y / zoom) * bw + x / zoom) * 4;
                        let d = (y * bw * zoom * 2 + i * bw * zoom + x) * 4;
                        sheet.pixels[d..d + 4].copy_from_slice(&one.pixels[s..s + 4]);
                    }
                }
            }
            sheet
                .write_png(&out.join(format!("textarea-caret-{name}{suffix}.png")))
                .unwrap();
        }
    }
}
