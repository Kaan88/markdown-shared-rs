#![allow(clippy::single_range_in_vec_init)] // the API takes a slice of ranges
//! Outside high contrast the block draws what it drew before the highlight was added: the three
//! passes and `draw`, pixel for pixel against a copy of the old selection pass and the old text
//! pass, light and dark, at scale 1 and 1.5, with a selection over wrapped lines and a selected
//! inline box.

use super::support::*;
use super::*;
use crate::gfx::{Gfx, Painter, Rgb};
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

/// The old `draw_back` selection, which is the whole of it with no highlight run: 0.35 alpha over
/// each range rectangle, in device px the way `Frame::fill` rounds them.
fn old_selection(
    p: &mut Painter<'_>,
    block: &RichBlock,
    x: f32,
    y: f32,
    colour: Rgb,
    sel: &[Range<usize>],
) {
    let scale = p.scale;
    let (ox, oy) = p.origin();
    let d =
        |v: f32, o: i32, at: f32| ((at * scale).round() as i32) + o + ((v * scale).round() as i32);
    for rects in block.range_rects(sel) {
        for r in rects {
            p.fill_dev(
                d(r.rect.x, ox, x),
                d(r.rect.y, oy, y),
                d(r.rect.x + r.rect.w, ox, x),
                d(r.rect.y + r.rect.h, oy, y),
                colour,
                0.35,
            );
        }
    }
}

fn scene(g: &mut Gfx, pal: &crate::theme::Palette, scale: f32, old: bool, boxes: bool) -> Vec<u8> {
    let text = if boxes {
        "one two \u{FFFC} three four five six seven eight nine ten eleven twelve"
    } else {
        "one two x three four five six seven eight nine ten eleven twelve"
    };
    let spans = [
        Span::new(0..3, RunStyle::default().underline()),
        Span::new(18..22, RunStyle::default().strike().ink(Ink::Link)),
    ];
    let bx = [InlineBox::new(1, 8, 20.0, 12.0)];
    let t = BlockText::new(text, BlockStyle::new(15.0, pal.text, pal.accent)).spans(&spans);
    let t = if boxes { t.boxes(&bx) } else { t };
    let block = RichLayouts::new().layout(g, 1, 1, 110.0, scale, &t);
    let mut bmp = Bitmap::new((240.0 * scale) as u32, (160.0 * scale) as u32);
    bmp.clear(pal.page);
    let colors = BlockColors::from_palette(pal);
    let sel = [4..40];
    let mut p = Painter::new(&mut bmp, g, scale);
    if old {
        old_selection(&mut p, &block, 10.0, 8.0, pal.selection, &sel);
        draw_text(&mut p, &block, 10.0, 8.0);
        if boxes {
            for b in block.boxes() {
                let r = b.rect;
                let (dx, dy) = ((10.0 * scale).round() as i32, (8.0 * scale).round() as i32);
                let f = |v: f32| (v * scale).round() as i32;
                p.fill_dev(
                    dx + f(r.x),
                    dy + f(r.y),
                    dx + f(r.x + r.w),
                    dy + f(r.y + r.h),
                    pal.selection,
                    0.35,
                );
            }
        }
    } else {
        draw(&mut p, &block, 10.0, 8.0, &colors, &sel, None);
        if boxes {
            draw_box_selection(&mut p, &block, 10.0, 8.0, &colors, &sel);
        }
    }
    bmp.pixels
}

#[test]
fn outside_high_contrast_the_block_draws_what_it_drew_before() {
    let mut g = gfx();
    for pal in [LIGHT, DARK] {
        for scale in [1.0f32, 1.5] {
            for boxes in [false, true] {
                assert!(
                    scene(&mut g, &pal, scale, true, boxes)
                        == scene(&mut g, &pal, scale, false, boxes),
                    "{} x{scale} boxes {boxes}",
                    if pal.dark { "dark" } else { "light" }
                );
            }
        }
    }
}

#[test]
fn a_highlight_of_none_and_the_builder_with_a_plain_palette_change_nothing() {
    for pal in [LIGHT, DARK] {
        let c = BlockColors::from_palette(&pal);
        assert_eq!(c.highlight, None);
        assert_eq!(c.high_contrast(&pal, false), c);
    }
    let hc = BlockColors::from_palette(&LIGHT).high_contrast(&LIGHT, true);
    assert_eq!(
        hc.highlight.map(|h| (h.fill, h.text)),
        Some((LIGHT.accent, LIGHT.on_accent))
    );
}
