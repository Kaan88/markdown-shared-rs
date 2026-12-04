//! Outside high contrast the text area draws what it drew before the highlight was added: pixel
//! for pixel against a copy of the old drawing (no find marks, no preedit, text present), light
//! and dark, at scale 1 and 1.5, with a selection over several lines, a selected line break, no
//! selection and no focus.

use super::test_util::gfx;
use super::*;
use crate::gfx::{Face, Gfx, Painter, Rect};
use crate::theme::{DARK, LIGHT, Palette};
use mdshared_text::Bitmap;

/// The old `draw`, as it was before `draw_highlighted`.
fn old_draw(
    a: &mut TextArea,
    p: &mut Painter,
    area: Area,
    colors: &AreaColors,
    focused: bool,
    caret_on: bool,
) {
    let area = Area {
        scale: p.scale,
        ..area
    };
    let geo = a.geo(area).expect("a usable area");
    a.settle(p.gfx, &geo);
    let old = p.clip(area.rect);
    let ox = geo.view.x - a.scroll.x;
    let sel = a.selection();
    let shown = a.visible(p.gfx, &geo);
    for (para, s, top) in shown {
        let range = a.buf.para(para);
        if focused && !sel.is_empty() {
            let (lo, hi) = (sel.start.max(range.start), sel.end.min(range.end));
            if lo < hi {
                let (da, db) = (s.display_from(lo), s.display(hi));
                for l in &s.lines {
                    l.cells.spans(da..db, |sp| {
                        p.fill_a(
                            Rect::new(ox + sp.start, top + l.y, sp.end - sp.start, l.h),
                            colors.selection,
                            0.35,
                        );
                    });
                }
            }
            if sel.start <= range.end && sel.end > range.end {
                let l = &s.lines[s.lines.len() - 1];
                let x = ox + l.cells.width.max(0.0);
                p.fill_a(
                    Rect::new(x, top + l.y, geo.size * 0.35, l.h),
                    colors.selection,
                    0.35,
                );
            }
        }
        if let Some(layout) = &s.layout {
            p.draw_layout_tinted(layout, ox, top, colors.text);
        }
    }
    let caret = a.caret_rect_in(p.gfx, &geo);
    if focused && caret_on && !a.has_selection() {
        let shown = caret.bottom() > geo.view.y && caret.y < geo.view.bottom();
        if shown {
            p.fill(caret, colors.caret);
        }
    }
    p.restore(old);
}

fn shot(
    g: &mut Gfx,
    pal: &Palette,
    scale: f32,
    which: usize,
    select: (usize, usize),
    focused: bool,
) -> Vec<u8> {
    let mut bmp = Bitmap::new((240.0 * scale) as u32, (100.0 * scale) as u32);
    bmp.clear(pal.page);
    let mut a =
        TextArea::with_text("alpha beta gamma delta\nepsilon zeta eta theta iota\nkappa lambda mu");
    a.select_range(select.0..select.1);
    let area = Area::new(Rect::new(8.0, 6.0, 224.0, 88.0), Face::Mono, 14.0, scale);
    let c = AreaColors::from_palette(pal);
    let mut p = Painter::new(&mut bmp, g, scale);
    match which {
        0 => old_draw(&mut a, &mut p, area, &c, focused, true),
        1 => {
            a.draw(&mut p, area, &c, focused, true);
        }
        _ => {
            a.draw_highlighted(&mut p, area, &c, None, focused, true);
        }
    }
    bmp.pixels
}

#[test]
fn outside_high_contrast_the_area_draws_what_it_drew_before() {
    let mut g = gfx();
    for pal in [LIGHT, DARK] {
        for scale in [1.0f32, 1.5] {
            // Over three lines, ending at a line break, empty, and backwards.
            for (sel, focused) in [
                ((6, 52), true),
                ((10, 23), true),
                ((9, 9), true),
                ((52, 6), true),
                ((6, 52), false),
            ] {
                let (a, b) = (sel.0.min(sel.1), sel.0.max(sel.1));
                let old = shot(&mut g, &pal, scale, 0, (a, b), focused);
                for which in [1, 2] {
                    assert!(
                        old == shot(&mut g, &pal, scale, which, (a, b), focused),
                        "{} x{scale} {sel:?} focused {focused} via {which}",
                        if pal.dark { "dark" } else { "light" }
                    );
                }
            }
        }
    }
}
