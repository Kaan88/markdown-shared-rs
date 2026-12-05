//! Outside high contrast the text field draws what it drew before the highlight was added:
//! pixel for pixel against a copy of the old drawing (no preedit, no secret), light and dark, at
//! scale 1 and 1.5, selected, not selected and not focused, with the text scrolled and not.

use super::draw::reveal_scroll;
use super::line::{Line, Stop};
use super::*;
use crate::gfx::{Face, Gfx, Painter, Rect};
use crate::theme::{DARK, LIGHT, Palette};
use mdshared_text::Bitmap;
use parley::Affinity;

/// The old `draw_with_caret`, as it was before `draw_highlighted`.
#[allow(clippy::too_many_arguments)]
fn old_draw(
    f: &mut TextField,
    p: &mut Painter,
    area: Rect,
    face: Face,
    size: f32,
    colors: &FieldColors,
    placeholder: &str,
    focused: bool,
    caret_on: bool,
) {
    let shown = f.text.clone();
    let (caret_b, anchor_b) = (f.caret, f.anchor);
    let (layout, scale) = p.field_layout(face, size, &shown, colors.text, false);
    let line = Line::new(&layout, scale);
    let cx = line.x(Stop {
        byte: caret_b,
        affinity: f.affinity.unwrap_or(Affinity::Downstream),
    });
    f.scroll = reveal_scroll(f.scroll, cx, line.width, area.w);
    let cy = area.cy();
    let h = size * 1.25;
    let top = cy - h / 2.0;
    let old = p.clip(area);
    let ox = ((area.x - f.scroll) * scale).round() / scale;
    if shown.is_empty() {
        p.text(
            face,
            size,
            area.x,
            cy,
            placeholder,
            colors.placeholder,
            area.w,
        );
    } else {
        if focused && caret_b != anchor_b {
            line.spans(caret_b.min(anchor_b)..caret_b.max(anchor_b), |s| {
                p.fill_a(
                    Rect::new(ox + s.start, top, s.end - s.start, h),
                    colors.selection,
                    0.35,
                );
            });
        }
        p.paint_field_layout(&layout, ox, cy);
    }
    let x = if shown.is_empty() { area.x } else { ox + cx };
    if focused && caret_on {
        p.fill(Rect::new(x, top, 1.0f32.max(p.px()), h), colors.caret);
    }
    p.restore(old);
}

fn colors(pal: &Palette) -> FieldColors {
    FieldColors {
        text: pal.text,
        placeholder: pal.muted,
        selection: pal.selection,
        caret: pal.text,
    }
}

#[test]
fn outside_high_contrast_the_field_draws_what_it_drew_before() {
    let mut g = Gfx::new();
    let long = "Select these words, please, and then some more words that run on past the edge";
    for pal in [LIGHT, DARK] {
        for scale in [1.0f32, 1.5] {
            for text in ["Select these words, please", long, ""] {
                for (a, b, focused, caret_on) in [
                    (3, 16, true, false),
                    (3, 16, true, true),
                    (16, 3, true, true),
                    (3, 16, false, true),
                    (5, 5, true, true),
                ] {
                    let make = || {
                        let mut f = TextField::new();
                        f.set_text(text);
                        let n = text.len();
                        f.select_range(a.min(n)..b.min(n));
                        if a > b {
                            f.caret = a.min(n);
                            f.anchor = b.min(n);
                        }
                        f
                    };
                    let area = Rect::new(14.0, 6.0, 180.0, 28.0);
                    let mut shots = Vec::new();
                    for which in 0..3 {
                        let mut bmp = Bitmap::new((240.0 * scale) as u32, (40.0 * scale) as u32);
                        bmp.clear(pal.field);
                        let mut f = make();
                        let mut p = Painter::new(&mut bmp, &mut g, scale);
                        let c = colors(&pal);
                        match which {
                            0 => old_draw(
                                &mut f,
                                &mut p,
                                area,
                                Face::Ui,
                                14.0,
                                &c,
                                "hint",
                                focused,
                                caret_on,
                            ),
                            1 => {
                                f.draw(&mut p, area, Face::Ui, 14.0, &c, "hint", focused, caret_on)
                            }
                            _ => {
                                f.draw_highlighted(
                                    &mut p,
                                    area,
                                    Face::Ui,
                                    14.0,
                                    &c,
                                    None,
                                    "hint",
                                    focused,
                                    caret_on,
                                );
                            }
                        }
                        shots.push(bmp.pixels);
                    }
                    assert!(
                        shots[0] == shots[1] && shots[0] == shots[2],
                        "{} x{scale} {text:?} {a}..{b} focused {focused}",
                        if pal.dark { "dark" } else { "light" }
                    );
                }
            }
        }
    }
}
