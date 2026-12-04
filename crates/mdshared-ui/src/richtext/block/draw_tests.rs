#![allow(clippy::single_range_in_vec_init, clippy::reversed_empty_ranges)] // the API takes a slice of ranges, and empty and reversed ones are what is tested

use super::support::*;
use super::*;
use crate::gfx::{Gfx, Painter, Rect, Rgb};
use crate::theme::{DARK, LIGHT};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;
use std::rc::Rc;

const WHITE: Rgb = [255, 255, 255];
const INK: Rgb = [10, 10, 10];
const SCALES: [f32; 2] = [1.0, 1.5];
const SEL: Rgb = [220, 30, 30];
const MARK: Rgb = [250, 220, 0];
const RED: Rgb = [200, 0, 0];
const COLOURS: BlockColors = BlockColors {
    selection: SEL,
    caret: [0, 0, 255],
    highlight: None,
    preedit: [0, 0, 255],
};

fn at(bmp: &Bitmap, x: i32, y: i32) -> Rgb {
    let o = (y as usize * bmp.width as usize + x as usize) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

/// A white page of 320 by 200 logical px at `scale`.
fn page(scale: f32) -> Bitmap {
    let mut bmp = Bitmap::new((320.0 * scale) as u32, (200.0 * scale) as u32);
    bmp.pixels.fill(255);
    bmp
}

/// Every pixel that is not `bg`.
fn marks(bmp: &Bitmap, bg: Rgb) -> Vec<(i32, i32, Rgb)> {
    let mut out = Vec::new();
    for y in 0..bmp.height as i32 {
        for x in 0..bmp.width as i32 {
            let c = at(bmp, x, y);
            if c != bg {
                out.push((x, y, c));
            }
        }
    }
    out
}

/// The pixels where two pages differ.
fn differ(a: &Bitmap, b: &Bitmap) -> Vec<(i32, i32, Rgb)> {
    let mut out = Vec::new();
    for y in 0..a.height as i32 {
        for x in 0..a.width as i32 {
            if at(a, x, y) != at(b, x, y) {
                out.push((x, y, at(a, x, y)));
            }
        }
    }
    out
}

fn shaped_at(
    g: &mut Gfx,
    text: &str,
    spans: &[Span],
    boxes: &[InlineBox],
    width: f32,
    scale: f32,
    style: BlockStyle,
) -> Rc<RichBlock> {
    let t = BlockText::new(text, style).spans(spans).boxes(boxes);
    RichLayouts::new().layout(g, 1, 1, width, scale, &t)
}

/// A page with `draw` on it, at `scale`.
fn drawn(g: &mut Gfx, scale: f32, draw: impl FnOnce(&mut Painter<'_>)) -> Bitmap {
    let mut bmp = page(scale);
    {
        let mut p = Painter::new(&mut bmp, g, scale);
        draw(&mut p);
    }
    bmp
}

/// `r` (logical, from the origin `(ox, oy)`) in device px, as `(x0, y0, x1, y1)`.
fn dev(r: Rect, ox: f32, oy: f32, scale: f32) -> (i32, i32, i32, i32) {
    let f = |v: f32| (v * scale).round() as i32;
    (
        f(ox) + f(r.x),
        f(oy) + f(r.y),
        f(ox) + f(r.x + r.w),
        f(oy) + f(r.y + r.h),
    )
}

fn inside(d: (i32, i32, i32, i32), x: i32, y: i32, slack: i32) -> bool {
    x >= d.0 - slack && x < d.2 + slack && y >= d.1 - slack && y < d.3 + slack
}

/// What `c` is after `over` is laid on `bg` at 0.35, as the painter blends it.
fn blended(c: Rgb, bg: Rgb) -> Rgb {
    let a = (0.35f32 * 256.0) as u32;
    [0, 1, 2].map(|i| ((c[i] as u32 * a + bg[i] as u32 * (256 - a)) >> 8) as u8)
}

const TEXT: &str = "one two three four five six seven eight nine ten eleven twelve";

#[test]
fn selection_pixels_lie_inside_the_range_rects_and_have_the_blended_colour() {
    let mut g = gfx();
    for pal in [LIGHT, DARK, HIGH_CONTRAST_LIGHT, HIGH_CONTRAST_DARK] {
        for scale in SCALES {
            let block = shaped_at(&mut g, TEXT, &[], &[], 110.0, scale, style());
            assert!(block.lines().len() >= 3);
            let colors = BlockColors::from_palette(&pal);
            let (ox, oy) = (7.0, 5.0);
            let sel = 6..24;
            let bmp = drawn(&mut g, scale, |p| {
                p.fill(Rect::new(0.0, 0.0, 320.0, 200.0), pal.page);
                draw_back(p, &block, ox, oy, &colors, std::slice::from_ref(&sel));
            });
            let rects = &block.range_rects(&[sel])[0];
            assert!(rects.len() >= 2, "the selection wraps");
            let want = blended(pal.selection, pal.page);
            for (x, y, c) in marks(&bmp, pal.page) {
                assert!(
                    rects
                        .iter()
                        .any(|r| inside(dev(r.rect, ox, oy, scale), x, y, 0)),
                    "{x},{y} is outside every range rect"
                );
                assert_eq!(c, want, "{x},{y}");
            }
            for r in rects {
                let d = dev(r.rect, ox, oy, scale);
                assert_eq!(at(&bmp, (d.0 + d.2) / 2, (d.1 + d.3) / 2), want);
            }
        }
    }
}

#[test]
fn the_palette_gives_its_selection_and_text_colours() {
    for pal in [LIGHT, DARK, HIGH_CONTRAST_LIGHT, HIGH_CONTRAST_DARK] {
        let c = BlockColors::from_palette(&pal);
        assert_eq!((c.selection, c.caret), (pal.selection, pal.text));
    }
    assert_eq!(BlockColors::new(SEL, INK), BlockColors::new(SEL, INK));
}

#[test]
fn a_selection_over_wrapped_lines_tiles_with_no_gap_and_no_double_blend() {
    // Part A tiles the lines exactly (parley's own heights overlap by a pixel): where two lines
    // meet there is neither a blank row nor a darker one.
    let mut g = gfx();
    for scale in SCALES {
        let block = shaped_at(&mut g, TEXT, &[], &[], 90.0, scale, style());
        let n = block.lines().len();
        assert!(n >= 3);
        let bmp = drawn(&mut g, scale, |p| {
            draw_back(p, &block, 0.0, 0.0, &COLOURS, &[0..TEXT.len()]);
        });
        let want = blended(SEL, WHITE);
        // The column in the middle of the first word, which every line has.
        let x = (block.lines()[0].left * scale) as i32 + 2;
        let last = &block.lines()[n - 2];
        for y in 0..((last.top + last.height) * scale).round() as i32 {
            assert_eq!(at(&bmp, x, y), want, "scale {scale}, row {y}");
        }
    }
}

#[test]
fn a_highlight_is_under_the_text_and_only_behind_its_run() {
    let mut g = gfx();
    let spans = [Span::new(4..11, RunStyle::default().highlight(MARK))];
    for scale in SCALES {
        let block = shaped_at(
            &mut g,
            "one two three",
            &spans,
            &[],
            f32::INFINITY,
            scale,
            style(),
        );
        let rect = block.range_rects(&[4..11])[0][0].rect;
        let d = dev(rect, 3.0, 2.0, scale);
        let back = drawn(&mut g, scale, |p| {
            draw_back(p, &block, 3.0, 2.0, &COLOURS, &[])
        });
        let marked = marks(&back, WHITE);
        assert!(!marked.is_empty());
        for (x, y, c) in &marked {
            assert_eq!(*c, MARK);
            assert!(inside(d, *x, *y, 0), "{x},{y} is outside the run's box");
        }
        // The run's box is the content box: no taller than its line.
        let line = &block.lines()[0];
        let (top, bottom) = (
            marked.iter().map(|m| m.1).min().unwrap(),
            marked.iter().map(|m| m.1).max().unwrap() + 1,
        );
        assert!(top >= (2.0 + line.top) as i32 * scale as i32 - 1);
        assert!(bottom <= ((2.0 + line.top + line.height) * scale).round() as i32 + 1);
        // Then the text over it: its ink is on top, and the highlight shows between the glyphs.
        let both = drawn(&mut g, scale, |p| {
            draw_back(p, &block, 3.0, 2.0, &COLOURS, &[]);
            draw_text(p, &block, 3.0, 2.0);
        });
        let ink_in_box = marks(&both, WHITE)
            .into_iter()
            .filter(|&(x, y, c)| inside(d, x, y, 0) && c != MARK)
            .count();
        assert!(ink_in_box > 0, "the glyphs are over the highlight");
        let text_only = drawn(&mut g, scale, |p| draw_text(p, &block, 3.0, 2.0));
        for (x, y, c) in marks(&text_only, WHITE) {
            if inside(d, x, y, 0) {
                // A glyph pixel is drawn over the highlight, not over white.
                assert_ne!(at(&both, x, y), WHITE);
            } else {
                assert_eq!(at(&both, x, y), c, "outside the run, {x},{y}");
            }
        }
    }
}

#[test]
fn underline_and_strike_rows_are_inside_the_runs_line_box_and_its_x_range() {
    let mut g = gfx();
    let plain = [Span::new(4..11, RunStyle::default())];
    for scale in SCALES {
        for (name, run) in [
            ("underline", RunStyle::default().underline()),
            ("strike", RunStyle::default().strike()),
        ] {
            let spans = [Span::new(4..11, run)];
            let a = shaped_at(
                &mut g,
                "one two three",
                &spans,
                &[],
                f32::INFINITY,
                scale,
                style(),
            );
            let b = shaped_at(
                &mut g,
                "one two three",
                &plain,
                &[],
                f32::INFINITY,
                scale,
                style(),
            );
            let (ox, oy) = (3.0, 4.0);
            let with = drawn(&mut g, scale, |p| draw_text(p, &a, ox, oy));
            let without = drawn(&mut g, scale, |p| draw_text(p, &b, ox, oy));
            let extra = differ(&with, &without);
            assert!(!extra.is_empty(), "{name} draws something");
            let line = &a.lines()[0];
            let d = dev(a.range_rects(&[4..11])[0][0].rect, ox, oy, scale);
            let base = (oy * scale).round() as i32 + (line.baseline * scale).round() as i32;
            let (top, bottom) = (
                (oy * scale).round() as i32 + (line.top * scale).round() as i32,
                (oy * scale).round() as i32 + ((line.top + line.height) * scale).round() as i32,
            );
            for (x, y, c) in extra {
                assert_eq!(c, INK, "{name} is in the run's ink");
                assert!(x >= d.0 && x < d.2, "{name} {x},{y} is under the run only");
                assert!(y >= top && y < bottom, "{name} {y} is in the line box");
                if name == "underline" {
                    assert!(y > base, "an underline is below the baseline: {y} {base}");
                } else {
                    assert!(y < base, "a strike is above the baseline: {y} {base}");
                }
            }
        }
    }
}

#[test]
fn a_link_is_underlined_in_its_ink_and_decorations_skip_boxes() {
    let mut g = gfx();
    let text = "ab\u{FFFC}cd";
    let boxes = [InlineBox::new(1, 2, 20.0, 12.0)];
    let linked = [Span::new(
        0..text.len(),
        RunStyle::default().link(4).ink(Ink::Link),
    )];
    let none: [Span; 0] = [];
    let a = shaped_at(&mut g, text, &linked, &boxes, f32::INFINITY, 1.0, style());
    let b = shaped_at(&mut g, text, &none, &boxes, f32::INFINITY, 1.0, style());
    let with = drawn(&mut g, 1.0, |p| draw_text(p, &a, 0.0, 0.0));
    let without = drawn(&mut g, 1.0, |p| draw_text(p, &b, 0.0, 0.0));
    let bx = dev(a.boxes()[0].rect, 0.0, 0.0, 1.0);
    let line = marks(&with, WHITE)
        .into_iter()
        .filter(|m| m.2 == [0, 0, 200])
        .collect::<Vec<_>>();
    assert!(
        !line.is_empty(),
        "the link's ink is the block's link colour"
    );
    // Under the text before and after the box there is a line, and not under the box.
    let rows: Vec<i32> = differ(&with, &without).iter().map(|m| m.1).collect();
    assert!(!rows.is_empty());
    let under = |x: i32| {
        differ(&with, &without)
            .iter()
            .any(|m| m.0 == x && m.2 == [0, 0, 200])
    };
    assert!(under(bx.0 - 2) && under(bx.2 + 2));
    for x in bx.0 + 1..bx.2 - 1 {
        assert!(!under(x), "no underline over the box at {x}");
    }
}

#[test]
fn an_explicit_colour_does_not_change_with_the_theme_and_a_text_ink_does() {
    let mut g = gfx();
    let spans = [Span::new(0..3, RunStyle::default().ink(Ink::Rgb(RED)))];
    let light = BlockStyle::new(16.0, [10, 10, 10], [0, 0, 200]);
    let dark = BlockStyle::new(16.0, [240, 240, 240], [120, 160, 255]);
    let a = shaped_at(
        &mut g,
        "red and plain",
        &spans,
        &[],
        f32::INFINITY,
        1.0,
        light,
    );
    let b = shaped_at(
        &mut g,
        "red and plain",
        &spans,
        &[],
        f32::INFINITY,
        1.0,
        dark,
    );
    let strongest = |bmp: &Bitmap, r: Rect, bg: Rgb| {
        let d = dev(r, 0.0, 0.0, 1.0);
        let mut best = (bg, -1i32);
        for y in d.1..d.3 {
            for x in d.0..d.2 {
                let c = at(bmp, x, y);
                let k = (0..3)
                    .map(|i| (c[i] as i32 - bg[i] as i32).abs())
                    .sum::<i32>();
                if k > best.1 {
                    best = (c, k);
                }
            }
        }
        best.0
    };
    let on_white = drawn(&mut g, 1.0, |p| draw_text(p, &a, 0.0, 0.0));
    let on_black = {
        let mut bmp = page(1.0);
        bmp.pixels.fill(0);
        let mut p = Painter::new(&mut bmp, &mut g, 1.0);
        draw_text(&mut p, &b, 0.0, 0.0);
        bmp
    };
    let (red, rest) = (
        a.range_rects(&[0..3])[0][0].rect,
        a.range_rects(&[4..13])[0][0].rect,
    );
    assert_eq!(strongest(&on_white, red, WHITE), RED);
    assert_eq!(
        strongest(&on_black, red, [0; 3]),
        RED,
        "kept across the theme"
    );
    assert_eq!(strongest(&on_white, rest, WHITE), [10, 10, 10]);
    assert_eq!(
        strongest(&on_black, rest, [0; 3]),
        [240, 240, 240],
        "followed it"
    );
}

#[test]
fn a_box_draws_no_ink_and_the_text_around_it_still_does() {
    let mut g = gfx();
    for scale in SCALES {
        let text = "ab\u{FFFC}cd";
        let boxes = [InlineBox::new(1, 2, 24.0, 14.0)];
        let block = shaped_at(&mut g, text, &[], &boxes, f32::INFINITY, scale, style());
        let bmp = drawn(&mut g, scale, |p| draw_text(p, &block, 2.0, 2.0));
        let d = dev(block.boxes()[0].rect, 2.0, 2.0, scale);
        let all = marks(&bmp, WHITE);
        assert!(all.iter().any(|m| m.0 < d.0) && all.iter().any(|m| m.0 >= d.2));
        for (x, y, _) in all {
            assert!(x < d.0 || x >= d.2, "ink at {x},{y} inside the box {d:?}");
        }
    }
}

#[test]
fn the_caret_is_drawn_inside_its_rectangle_and_the_rectangle_is_answered_either_way() {
    let mut g = gfx();
    for scale in SCALES {
        let block = shaped_at(
            &mut g,
            "one two three",
            &[],
            &[],
            f32::INFINITY,
            scale,
            style(),
        );
        for offset in [0, 4, 13] {
            let caret = Caret::at(offset);
            let (ox, oy) = (6.0, 9.0);
            let mut shown = Rect::new(0.0, 0.0, 0.0, 0.0);
            let bmp = drawn(&mut g, scale, |p| {
                shown = draw_caret(p, &block, ox, oy, caret, &COLOURS, true)
            });
            let want = block.caret_rect(caret);
            assert_eq!(shown, Rect::new(ox + want.x, oy + want.y, want.w, want.h));
            let d = dev(want, ox, oy, scale);
            let got = marks(&bmp, WHITE);
            assert!(!got.is_empty());
            for (x, y, c) in &got {
                assert_eq!(*c, COLOURS.caret);
                assert!(inside(d, *x, *y, 0), "{x},{y} outside {d:?}");
            }
            assert_eq!(got.len() as i32, d.3 - d.1, "one device pixel wide");
            let mut off = Rect::new(0.0, 0.0, 0.0, 0.0);
            let blank = drawn(&mut g, scale, |p| {
                off = draw_caret(p, &block, ox, oy, caret, &COLOURS, false)
            });
            assert!(marks(&blank, WHITE).is_empty(), "the blink's off phase");
            assert_eq!(off, shown);
        }
    }
}

#[test]
fn a_caret_beside_a_box_is_as_tall_as_the_box_and_in_small_text_it_is_shorter() {
    let mut g = gfx();
    let text = "ab\u{FFFC}cd small";
    let boxes = [InlineBox::new(1, 2, 20.0, 40.0)];
    let spans = [Span::new(8..13, RunStyle::default().size(8.0))];
    let block = shaped_at(&mut g, text, &spans, &boxes, f32::INFINITY, 1.0, style());
    let mut height = |c: Caret| {
        let bmp = drawn(&mut g, 1.0, |p| {
            draw_caret(p, &block, 0.0, 0.0, c, &COLOURS, true);
        });
        marks(&bmp, WHITE).len() as f32
    };
    let beside = height(Caret::at(2));
    assert!((beside - 40.0).abs() <= 1.0, "{beside}");
    assert!(height(Caret::at(10)) < height(Caret::at(0)));
}

#[test]
fn three_passes_are_the_same_pixels_as_one_call() {
    let mut g = gfx();
    let spans = [
        Span::new(0..3, RunStyle::default().bold().underline()),
        Span::new(4..7, RunStyle::default().highlight(MARK).strike()),
        Span::new(8..13, RunStyle::default().ink(Ink::Rgb(RED)).italic()),
        Span::new(14..18, RunStyle::default().link(1).ink(Ink::Link)),
    ];
    for scale in SCALES {
        let block = shaped_at(&mut g, TEXT, &spans, &[], 100.0, scale, style());
        let sel = [5..20];
        let caret = Caret::at(9);
        let one = drawn(&mut g, scale, |p| {
            let r = draw(p, &block, 4.0, 3.0, &COLOURS, &sel, Some((caret, true)));
            assert_eq!(r, Some(draw_rect(&block, caret, 4.0, 3.0)));
        });
        let three = drawn(&mut g, scale, |p| {
            draw_back(p, &block, 4.0, 3.0, &COLOURS, &sel);
            draw_text(p, &block, 4.0, 3.0);
            draw_caret(p, &block, 4.0, 3.0, caret, &COLOURS, true);
        });
        assert_eq!(one.pixels, three.pixels);
        assert!(!marks(&one, WHITE).is_empty());
        let none = drawn(&mut g, scale, |p| {
            assert_eq!(draw(p, &block, 4.0, 3.0, &COLOURS, &[], None), None);
        });
        assert!(
            marks(&none, WHITE).len() > 100,
            "the text, with no caret or selection"
        );
    }
}

fn draw_rect(block: &RichBlock, c: Caret, x: f32, y: f32) -> Rect {
    let r = block.caret_rect(c);
    Rect::new(x + r.x, y + r.y, r.w, r.h)
}

#[test]
fn an_origin_that_is_not_a_number_draws_nothing_and_does_not_panic() {
    let mut g = gfx();
    let spans = [Span::new(
        0..3,
        RunStyle::default().underline().highlight(MARK),
    )];
    let block = shaped_at(&mut g, TEXT, &spans, &[], 100.0, 1.0, style());
    for (x, y) in [
        (f32::NAN, 0.0),
        (0.0, f32::NAN),
        (f32::INFINITY, 1.0),
        (1.0, f32::NEG_INFINITY),
    ] {
        let bmp = drawn(&mut g, 1.0, |p| {
            draw_back(p, &block, x, y, &COLOURS, &[0..10]);
            draw_text(p, &block, x, y);
            draw_box_selection(p, &block, x, y, &COLOURS, &[0..10]);
            let r = draw_caret(p, &block, x, y, Caret::at(1), &COLOURS, true);
            assert_eq!((r.w, r.h), (0.0, 0.0));
            assert_eq!(draw(p, &block, x, y, &COLOURS, &[0..4], None), None);
        });
        assert!(marks(&bmp, WHITE).is_empty(), "{x}, {y}");
    }
    // Far off the page: nothing to see, and no overflow.
    let far = drawn(&mut g, 1.0, |p| {
        draw(
            p,
            &block,
            3.0e9,
            -3.0e9,
            &COLOURS,
            &[0..10],
            Some((Caret::at(1), true)),
        );
        draw(
            p,
            &block,
            f32::MAX,
            f32::MAX,
            &COLOURS,
            &[0..10],
            Some((Caret::at(1), true)),
        );
    });
    assert!(marks(&far, WHITE).is_empty());
}

#[test]
fn a_block_shaped_at_another_scale_or_that_is_empty_draws_nothing_and_does_not_panic() {
    let mut g = gfx();
    let block = shaped_at(&mut g, TEXT, &[], &[], 100.0, 2.0, style());
    let bmp = drawn(&mut g, 1.0, |p| {
        draw(
            p,
            &block,
            0.0,
            0.0,
            &COLOURS,
            &[0..5],
            Some((Caret::at(1), true)),
        );
    });
    assert!(
        marks(&bmp, WHITE).is_empty(),
        "the glyphs would be the wrong size"
    );
    let nothing =
        RichLayouts::new().layout(&mut g, 2, 1, f32::NAN, 1.0, &BlockText::new("abc", style()));
    let bmp = drawn(&mut g, 1.0, |p| {
        draw(
            p,
            &nothing,
            0.0,
            0.0,
            &COLOURS,
            &[0..2],
            Some((Caret::at(1), true)),
        );
    });
    assert!(marks(&bmp, WHITE).is_empty());
    let empty = shaped_at(&mut g, "", &[], &[], 50.0, 1.0, style());
    let bmp = drawn(&mut g, 1.0, |p| {
        draw(
            p,
            &empty,
            0.0,
            0.0,
            &COLOURS,
            &[0..2],
            Some((Caret::at(0), true)),
        );
    });
    assert_eq!(
        marks(&bmp, WHITE).len(),
        empty.caret_rect(Caret::at(0)).h.round() as usize
    );
}

#[test]
fn the_painters_offset_and_clip_are_honoured() {
    let mut g = gfx();
    let spans = [Span::new(
        0..3,
        RunStyle::default().underline().highlight(MARK),
    )];
    for scale in SCALES {
        let block = shaped_at(&mut g, TEXT, &spans, &[], 100.0, scale, style());
        let sel = [2..15];
        let go = |p: &mut Painter<'_>, x: f32, y: f32| {
            draw(p, &block, x, y, &COLOURS, &sel, Some((Caret::at(4), true)));
        };
        let moved = drawn(&mut g, scale, |p| {
            let old = p.offset(16.0, 8.0);
            go(p, 5.0, 3.0);
            p.restore_offset(old);
        });
        let direct = drawn(&mut g, scale, |p| go(p, 21.0, 11.0));
        assert_eq!(moved.pixels, direct.pixels);
        let cut = Rect::new(20.0, 10.0, 40.0, 14.0);
        let clipped = drawn(&mut g, scale, |p| {
            let old = p.clip(cut);
            go(p, 5.0, 3.0);
            p.restore(old);
        });
        let all = drawn(&mut g, scale, |p| go(p, 5.0, 3.0));
        let d = dev(cut, 0.0, 0.0, scale);
        for y in 0..all.height as i32 {
            for x in 0..all.width as i32 {
                let want = if inside(d, x, y, 0) {
                    at(&all, x, y)
                } else {
                    WHITE
                };
                assert_eq!(at(&clipped, x, y), want, "{x},{y}");
            }
        }
    }
}

#[test]
fn selected_boxes_are_tinted_only_when_the_selection_covers_them_whole() {
    let mut g = gfx();
    let text = "ab\u{FFFC}cd";
    let boxes = [InlineBox::new(1, 2, 20.0, 12.0)];
    let block = shaped_at(&mut g, text, &[], &boxes, f32::INFINITY, 1.0, style());
    let d = dev(block.boxes()[0].rect, 0.0, 0.0, 1.0);
    let mut tint = |sel: &[std::ops::Range<usize>]| {
        marks(
            &drawn(&mut g, 1.0, |p| {
                draw_box_selection(p, &block, 0.0, 0.0, &COLOURS, sel)
            }),
            WHITE,
        )
    };
    let all = tint(&[0..text.len()]);
    assert_eq!(all.len() as i32, (d.2 - d.0) * (d.3 - d.1));
    assert!(
        all.iter()
            .all(|m| m.2 == blended(SEL, WHITE) && inside(d, m.0, m.1, 0))
    );
    assert!(tint(&[0..3]).is_empty(), "half the box's bytes");
    assert!(tint(&[0..2]).is_empty());
    assert!(tint(&[]).is_empty());
}

#[test]
fn a_justified_paragraph_with_boxes_draws_its_boxes_whole_inside_their_lines() {
    let mut g = gfx();
    let text = "aa bb \u{FFFC} cc dd ee \u{FFFC} ff gg hh ii jj kk ll mm nn";
    let at0 = text.find('\u{FFFC}').unwrap();
    let at1 = text.rfind('\u{FFFC}').unwrap();
    let boxes = [
        InlineBox::new(1, at0, 18.0, 12.0),
        InlineBox::new(2, at1, 18.0, 12.0),
    ];
    let spans = [Span::new(
        0..text.len(),
        RunStyle::default().highlight(MARK),
    )];
    for scale in SCALES {
        let st = style().align(Align::Justify);
        let block = shaped_at(&mut g, text, &spans, &boxes, 120.0, scale, st);
        let n = block.lines().len();
        assert!(n >= 3);
        // Every line but the last is spread to the full width, boxes in it or not (a trailing
        // space may hang past the edge, so the last mark of the text is what is measured).
        for (k, l) in block.lines().iter().enumerate().take(n - 1) {
            let end = l.range.start + text[l.range.clone()].trim_end().len();
            let rects = &block.range_rects(&[l.range.start..end])[0];
            let right = rects.iter().map(|r| r.rect.right()).fold(0.0, f32::max);
            assert!(
                (right - 120.0).abs() < 1.0,
                "line {k}: {l:?} ends at {right}"
            );
        }
        let bmp = drawn(&mut g, scale, |p| {
            draw_back(p, &block, 0.0, 0.0, &COLOURS, &[]);
            draw_text(p, &block, 0.0, 0.0);
        });
        for b in block.boxes() {
            let line = block
                .lines()
                .iter()
                .find(|l| l.top <= b.rect.y + 0.5 && b.rect.y < l.top + l.height)
                .expect("a box is on a line");
            assert!(
                b.rect.y >= line.top - 0.01 && b.rect.y + b.rect.h <= line.top + line.height + 0.01
            );
            let d = dev(b.rect, 0.0, 0.0, scale);
            for y in d.1..d.3 {
                for x in d.0..d.2 {
                    let c = at(&bmp, x, y);
                    assert!(c == MARK || c == WHITE, "ink in the box at {x},{y}: {c:?}");
                }
            }
        }
        // The highlight is continuous across each line, boxes included: the row through a line's
        // middle has the highlight's colour everywhere between its first and last pixel, but
        // for the glyphs.
        for l in block.lines() {
            let y = ((l.baseline - 3.0) * scale).round() as i32;
            let row: Vec<Rgb> = (0..bmp.width as i32).map(|x| at(&bmp, x, y)).collect();
            let first = row
                .iter()
                .position(|c| *c != WHITE)
                .expect("the line has marks");
            let last = row.iter().rposition(|c| *c != WHITE).unwrap();
            assert!(first as f32 <= l.left * scale + 2.0);
            let gaps = row[first..=last].iter().filter(|c| **c == WHITE).count();
            assert!(
                gaps <= (scale * 6.0) as usize,
                "line at {y} has {gaps} white pixels"
            );
        }
    }
}
