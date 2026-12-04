//! The specimen sheet of the bar pointer's tests: a picture to look at. Run it with
//! `cargo test -p mdshared-ui scroll_bar_pointer_sheet -- --ignored`.

use super::*;

/// Cards of radius 12 with both bars at rest, hovered and held, with no ends (above) and with
/// `corner_ends(12)` (below): `target/specimen/scroll_bar_pointer_{light,dark}_{1,1.5}.png`.
#[test]
#[ignore = "writes a picture to look at"]
fn scroll_bar_pointer_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    const CARD: (f32, f32) = (170.0, 120.0);
    for (pal, theme) in [(LIGHT, "light"), (DARK, "dark")] {
        for (scale, tag) in [(1.0_f32, "1"), (1.5, "1.5")] {
            let (w, h) = (3.0 * (CARD.0 + 20.0) + 20.0, 2.0 * (CARD.1 + 36.0) + 12.0);
            let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            bmp.clear(pal.page);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            for (row, ends) in [0.0, corner_ends(12.0)].into_iter().enumerate() {
                for (col, (state, at)) in [("at rest", 0.0), ("hovered", 0.4), ("held", 1.0)]
                    .into_iter()
                    .enumerate()
                {
                    let card = Rect::new(
                        20.0 + col as f32 * (CARD.0 + 20.0),
                        24.0 + row as f32 * (CARD.1 + 36.0),
                        CARD.0,
                        CARD.1,
                    );
                    p.rbox(card, 12.0, pal.pane);
                    // Rows the bars sit over, kept clear of the corners.
                    for k in 0..4 {
                        let r =
                            Rect::new(card.x + 14.0, card.y + 16.0 + k as f32 * 22.0, 110.0, 14.0);
                        p.rbox(r, 4.0, pal.hover);
                    }
                    let mut v =
                        Viewport::new((420.0, 800.0), (f64::from(card.w), f64::from(card.h)));
                    v.offset = (v.max().0 * at, v.max().1 * at);
                    let active = state != "at rest";
                    draw_pair(&mut p, &pal, v.bars_inset(card, ends), (active, active));
                    let label = format!("{state}, ends {ends}");
                    p.text(
                        crate::gfx::Face::Ui,
                        11.0,
                        card.x,
                        card.y - 11.0,
                        &label,
                        pal.text,
                        CARD.0,
                    );
                }
            }
            bmp.write_png(&out.join(format!("scroll_bar_pointer_{theme}_{tag}.png")))
                .unwrap();
        }
    }
}
