//! Pixel tests for drawing rows on a background painted by the caller.

use super::*;
use crate::gfx::Gfx;
use crate::theme::DARK;
use mdshared_text::Bitmap;

const AREA: Rect = Rect::new(18.0, 24.0, 200.0, 260.0);
const SCALES: [f32; 2] = [1.0, 1.5];
const TOP: Rgb = [80; 3];
const BOTTOM: Rgb = [64; 3];
const PAL: Palette = Palette {
    title: [10; 3],
    muted: [122; 3],
    text: [240; 3],
    hover: [92; 3],
    press: [100; 3],
    ..DARK
};
const FLOOR: f32 = 4.5;

fn wash_look() -> Look {
    Look {
        background: Background::Wash {
            top: TOP,
            bottom: BOTTOM,
        },
        ..Look::default()
    }
    .with_muted_floor(FLOOR)
}

fn rail() -> Rail {
    Rail::new(vec![
        Item::new(1, glyph::DOC, "Programs").badge(Badge::muted(27)),
        Item::new(2, glyph::FOLDER, "Home"),
        Item::new(3, glyph::SYSTEM, "Settings").at_foot(),
    ])
    .collapse_row("Collapse", "Expand")
}

fn paint_wash(p: &mut Painter) {
    p.gradient(AREA, 0.0, TOP, BOTTOM, Along::Y, 1.0);
}

// The caller's wash has the described ends and its own lighter middle.
fn paint_lighter_middle(p: &mut Painter) {
    let half = AREA.h / 2.0;
    let lighter = [104; 3];
    let top = Rect::new(AREA.x, AREA.y, AREA.w, half);
    let bottom = Rect::new(AREA.x, AREA.cy(), AREA.w, half);
    p.gradient(top, 0.0, TOP, lighter, Along::Y, 1.0);
    p.gradient(bottom, 0.0, lighter, BOTTOM, Along::Y, 1.0);
}

fn render(scale: f32, draw: impl FnOnce(&mut Painter)) -> Bitmap {
    let canvas = Rect::new(0.0, 0.0, 236.0, 308.0);
    let mut bmp = Bitmap::new((canvas.w * scale) as u32, (canvas.h * scale) as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    p.fill(canvas, PAL.pane);
    draw(&mut p);
    bmp
}

fn same_region(a: &Bitmap, b: &Bitmap, scale: f32, region: Rect) -> bool {
    let device = |v: f32| (v * scale).round() as usize;
    let x0 = device(region.x);
    let x1 = device(region.right());
    (device(region.y)..device(region.bottom())).all(|y| {
        let start = y * a.width as usize;
        let bytes = 4 * (start + x0)..4 * (start + x1);
        a.pixels[bytes.clone()] == b.pixels[bytes]
    })
}

fn count_region(row: Rect) -> Rect {
    Rect::new(row.right() - 44.0, row.y, 36.0, row.h)
}

#[test]
fn drawing_rows_leaves_the_callers_wash_in_the_padding_and_between_rows() {
    let look = wash_look();
    let rows = rail().layout(AREA, &look);
    let regions = [
        Rect::new(AREA.x, AREA.y, look.pad, AREA.h),
        Rect::new(AREA.right() - look.pad, AREA.y, look.pad, AREA.h),
        Rect::new(AREA.x, rows[0].bottom(), AREA.w, look.gap),
        Rect::new(
            AREA.x,
            rows[1].bottom(),
            AREA.w,
            rows[2].y - rows[1].bottom(),
        ),
        Rect::new(AREA.x, rows[2].bottom(), AREA.w, look.gap),
    ];
    for scale in [1.25, 1.0, 1.5] {
        let mut rail = rail();
        if scale == 1.25 {
            assert!(rail.set_selected(1));
            assert!(rail.hover(AREA, &look, rows[1].cx(), rows[1].cy()));
        }
        let before = render(scale, paint_lighter_middle);
        let after = render(scale, |p| {
            paint_lighter_middle(p);
            rail.draw_rows(p, &PAL, AREA, &look);
        });
        for region in regions {
            assert!(
                same_region(&before, &after, scale, region),
                "x{scale} {region:?}"
            );
        }
        let empty = render(scale, |p| {
            paint_lighter_middle(p);
            Rail::new(Vec::new()).draw_rows(p, &PAL, AREA, &look);
        });
        assert!(before.pixels == empty.pixels, "empty, x{scale}");
    }
}

#[test]
fn an_empty_rail_with_a_collapse_row_draws_only_that_row() {
    let rail = Rail::new(Vec::new()).collapse_row("Collapse", "Expand");
    let look = wash_look();
    let row = rail.layout(AREA, &look)[0];
    for scale in [1.0, 1.25, 1.5] {
        let before = render(scale, paint_lighter_middle);
        let after = render(scale, |p| {
            paint_lighter_middle(p);
            rail.draw_rows(p, &PAL, AREA, &look);
        });
        assert!(
            !same_region(&before, &after, scale, row),
            "collapse row x{scale}"
        );
        let mut expected = before.pixels.clone();
        let device = |v: f32| (v * scale).round() as usize;
        for y in device(row.y)..device(row.bottom()) {
            let start = 4 * (y * before.width as usize + device(row.x));
            let end = 4 * (y * before.width as usize + device(row.right()));
            expected[start..end].copy_from_slice(&after.pixels[start..end]);
        }
        assert!(expected == after.pixels, "outside collapse row x{scale}");
    }
}

#[test]
fn drawing_rows_on_the_described_wash_matches_the_whole_rail_including_muted_ink() {
    let rail = rail();
    let look = wash_look();
    let layout = rail.layout(AREA, &look);
    let fold = layout[3];
    let fold_glyph = Rect::new(fold.x, fold.y, 38.0, fold.h);
    for scale in SCALES {
        let whole = render(scale, |p| rail.draw(p, &PAL, AREA, &look));
        let rows = render(scale, |p| {
            paint_wash(p);
            rail.draw_rows(p, &PAL, AREA, &look);
        });
        let title_ground = render(scale, |p| {
            paint_wash(p);
            let look = Look {
                background: Background::None,
                ..look
            };
            rail.draw(p, &PAL, AREA, &look);
        });
        assert!(rows.pixels == whole.pixels, "x{scale}");
        assert!(
            !same_region(&title_ground, &rows, scale, count_region(layout[0])),
            "count x{scale}"
        );
        assert!(
            !same_region(&title_ground, &rows, scale, fold_glyph),
            "fold glyph x{scale}"
        );
    }
}

#[test]
fn drawing_rows_lifts_muted_counts_against_hover_and_press_fills_on_the_wash() {
    let mut rail = rail();
    for translucent_hover in [false, true] {
        let look = Look {
            translucent_hover,
            ..wash_look()
        };
        let row = rail.layout(AREA, &look)[0];
        let wash = [row.y, row.bottom()].map(|y| mix(TOP, BOTTOM, (y - AREA.y) / AREA.h));
        let rest_ink = lifted(PAL.muted, PAL.text, wash, Some(FLOOR));
        rail.hover(AREA, &look, row.cx(), row.cy());
        for (held, alpha, opaque) in [(false, 0.06, PAL.hover), (true, 0.10, PAL.press)] {
            if held {
                rail.press(AREA, &look, row.cx(), row.cy());
            }
            let grounds = if translucent_hover {
                wash.map(|ground| mix(ground, PAL.text, alpha))
            } else {
                [opaque; 2]
            };
            let muted = lifted(PAL.muted, PAL.text, grounds, Some(FLOOR));
            assert_ne!(muted, rest_ink);
            let no_floor = Look {
                muted_floor: None,
                ..look
            };
            for scale in SCALES {
                let got = render(scale, |p| {
                    paint_wash(p);
                    rail.draw_rows(p, &PAL, AREA, &look);
                });
                let expected = render(scale, |p| {
                    rail.draw(p, &Palette { muted, ..PAL }, AREA, &no_floor);
                });
                assert!(
                    same_region(&got, &expected, scale, count_region(row)),
                    "x{scale}, translucent={translucent_hover}, held={held}"
                );
            }
        }
        rail.cancel();
    }
}
