//! A chip group drawn from `chip_shape`'s public parts alone, from outside the crate, as the
//! module doc's recipe gives it, held equal pixel for pixel to `segments::draw_selector_shaped`.
//! Being an integration test, it compiles only against what an application can name: a part
//! made crate-private breaks its build.

use mdshared_text::Bitmap;
use mdshared_ui::chip_shape::{
    ChipShape, ChipState, paint_chip_box, paint_chip_ring, paint_chip_thumb, paint_chip_track,
    thumb_rect,
};
use mdshared_ui::gfx::{Face, Gfx, Painter, Rect};
use mdshared_ui::segments::{SelectorLook, bar_width, draw_selector_shaped, selector_rects};
use mdshared_ui::theme::{DARK, LIGHT, Palette};

const LABELS: [&str; 3] = ["Recommended", "Size", "Risk"];

/// Picked, hovered, pressed, focused, disabled.
type St = (Option<usize>, Option<usize>, bool, Option<usize>, bool);

fn page(pal: &Palette, scale: f32, draw: impl FnOnce(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new((300.0 * scale) as u32, (60.0 * scale) as u32);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, 300.0, 60.0), pal.pane);
        draw(&mut p);
    }
    bmp
}

/// The group from the public parts: the track, every option's box, the thumb, every label in
/// its style's text area, and last the focused option's ring.
fn own_group(p: &mut Painter, pal: &Palette, r: Rect, s: ChipShape, st: St) {
    let (sel, hov, prs, foc, dis) = st;
    let tiles = selector_rects(p, r, &LABELS);
    if let Some(t) = s.track(pal) {
        paint_chip_track(p, r, &t);
    }
    let mut boxes = Vec::new();
    for (k, tile) in tiles.iter().enumerate() {
        let state = ChipState {
            hovered: hov == Some(k),
            pressed: prs && hov == Some(k),
            focused: foc == Some(k),
            disabled: dis,
        };
        let style = s.style(pal, sel == Some(k), state, pal.pane).unwrap();
        let b = s.option_box(r, *tile);
        paint_chip_box(p, b, &style);
        boxes.push((b, style));
    }
    if let (Some(th), Some(k)) = (s.thumb(pal), sel) {
        paint_chip_thumb(p, thumb_rect(r, tiles[k]), &th, 1.0, r);
    }
    for (label, (b, style)) in LABELS.iter().zip(&boxes) {
        let face = if style.semibold {
            Face::Semibold
        } else {
            Face::Ui
        };
        let area = style.text_area(*b);
        let c = p.clip(area);
        p.text_center(face, 13.0, area, label, style.ink);
        p.restore(c);
    }
    for (b, style) in &boxes {
        paint_chip_ring(p, *b, style);
    }
}

#[test]
fn a_group_drawn_from_the_public_parts_is_the_shaped_selector() {
    let states: [St; 8] = [
        (Some(0), None, false, None, false),
        (Some(0), Some(1), false, None, false),
        (Some(0), Some(1), true, None, false),
        (Some(0), None, false, Some(1), false),
        (Some(0), None, false, None, true),
        (Some(0), None, false, Some(0), false),
        (None, Some(2), true, Some(2), false),
        (Some(2), Some(0), false, Some(1), false),
    ];
    for pal in [&DARK, &LIGHT] {
        for s in [
            ChipShape::Pills,
            ChipShape::SoftPills,
            ChipShape::Segmented,
            ChipShape::Rectangles,
        ] {
            for st in states {
                for scale in [1.0, 1.5] {
                    // At the labels' own width, and squeezed so that the labels are elided.
                    for squeeze in [0.0, 60.0] {
                        let (sel, hov, pressed, focused, disabled) = st;
                        let bar = |p: &mut Painter| {
                            Rect::new(10.3, 10.6, bar_width(p, &LABELS) - squeeze, 34.0)
                        };
                        let look = SelectorLook {
                            pressed,
                            focused,
                            disabled,
                            high_contrast: false,
                        };
                        let want = page(pal, scale, |p| {
                            let r = bar(p);
                            draw_selector_shaped(p, pal, r, &LABELS, sel, hov, look, s);
                        });
                        let got = page(pal, scale, |p| {
                            let r = bar(p);
                            own_group(p, pal, r, s, st);
                        });
                        assert!(
                            want.pixels == got.pixels,
                            "{s:?} {st:?} x{scale} squeezed {squeeze}: the pictures differ"
                        );
                    }
                }
            }
        }
    }
}
