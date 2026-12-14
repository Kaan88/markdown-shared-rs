use super::*;
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

fn pixel(bmp: &Bitmap, x: usize, y: usize) -> [u8; 4] {
    let at = (y * bmp.width as usize + x) * 4;
    bmp.pixels[at..at + 4].try_into().unwrap()
}

fn solid(rgb: Rgb) -> [u8; 4] {
    let mut bmp = Bitmap::new(2, 2);
    let mut gfx = Gfx::new();
    Painter::new(&mut bmp, &mut gfx, 1.0).fill(Rect::new(0.0, 0.0, 2.0, 2.0), rgb);
    pixel(&bmp, 0, 0)
}

#[test]
fn default_metrics_match_existing_pane_functions_in_geometry_and_pixels() {
    let m = Metrics::default();
    assert_eq!(m, Metrics::DEFAULT);
    assert_eq!(m.row_pitch(), ROW);
    assert_eq!(m.row_h(), ROW_H);
    assert_eq!(m.head_h(), HEAD);
    assert_eq!(m.switch_h(), SWITCH_H);
    assert_eq!(m.switch_icon_w(), SWITCH_ICON_W);
    assert_eq!(m.head_action(), HEAD_ACTION);

    let widths = [32.0, 54.0, 36.0];
    let head_r = Rect::new(0.0, 0.0, 260.0, HEAD);
    assert_eq!(
        switch_labels_fit(&widths, 260.0),
        switch_labels_fit_with(&m, &widths, 260.0)
    );
    assert_eq!(
        switch_labels_fit(&widths, 140.0),
        switch_labels_fit_with(&m, &widths, 140.0)
    );
    for labels in [true, false] {
        assert_eq!(
            switch_rects(&widths, head_r, labels),
            switch_rects_with(&m, &widths, head_r, labels)
        );
    }

    let switches = [
        Switch {
            icon: crate::glyph::FOLDER,
            label: "Files",
            lit: true,
            fill: None,
        },
        Switch {
            icon: crate::glyph::DOC,
            label: "Notes",
            lit: false,
            fill: Some(LIGHT.hover),
        },
    ];

    for pal in [LIGHT, DARK] {
        let mut gfx = Gfx::new();
        let mut bmp_a = Bitmap::new(260, 200);
        let mut bmp_b = Bitmap::new(260, 200);
        let pane_r = Rect::new(0.0, 0.0, 260.0, 200.0);

        let (sw_a, sp_a) = {
            let mut p = Painter::new(&mut bmp_a, &mut gfx, 1.0);
            draw_head(&mut p, &pal, pane_r, "EXPLORER");
            let sw = draw_head_switches(&mut p, &pal, Rect::new(0.0, 44.0, 260.0, HEAD), &switches);
            draw_row_fill(
                &mut p,
                &pal,
                Rect::new(8.0, 90.0, 244.0, ROW_H),
                false,
                false,
                true,
            );
            draw_row_fill(
                &mut p,
                &pal,
                Rect::new(8.0, 120.0, 244.0, ROW_H),
                true,
                false,
                false,
            );
            draw_row_fill(
                &mut p,
                &pal,
                Rect::new(8.0, 150.0, 244.0, ROW_H),
                true,
                true,
                false,
            );
            let sp = draw_splitter(&mut p, &pal, pane_r, true, true);
            (sw, sp)
        };
        let (sw_b, sp_b) = {
            let mut p = Painter::new(&mut bmp_b, &mut gfx, 1.0);
            draw_head_with(&m, &mut p, &pal, pane_r, "EXPLORER");
            let sw = draw_head_switches_with(
                &m,
                &mut p,
                &pal,
                Rect::new(0.0, 44.0, 260.0, HEAD),
                &switches,
            );
            draw_row_fill_with(
                &m,
                &mut p,
                &pal,
                Rect::new(8.0, 90.0, 244.0, ROW_H),
                false,
                false,
                true,
            );
            draw_row_fill_with(
                &m,
                &mut p,
                &pal,
                Rect::new(8.0, 120.0, 244.0, ROW_H),
                true,
                false,
                false,
            );
            draw_row_fill_with(
                &m,
                &mut p,
                &pal,
                Rect::new(8.0, 150.0, 244.0, ROW_H),
                true,
                true,
                false,
            );
            let sp = draw_splitter_with(&m, &mut p, &pal, pane_r, true, true);
            (sw, sp)
        };
        assert_eq!(sw_a, sw_b);
        assert_eq!(sp_a, sp_b);
        assert_eq!(sp_b, splitter_rect_with(&m, pane_r, true, 1.0));
        assert_eq!(bmp_a.pixels, bmp_b.pixels);
    }
}

#[test]
fn non_default_pane_metrics_change_rows_head_radii_and_hit_testing() {
    let m = Metrics::new()
        .with_row_pitch(24.0)
        .with_row_h(22.0)
        .with_head_h(52.0)
        .with_switch_h(34.0)
        .with_switch_icon_w(36.0)
        .with_row_radius(0.0)
        .with_accent_w(4.0)
        .with_accent_inset(4.0)
        .with_accent_radius(0.0)
        .with_splitter_hit_w(12.0);

    let pane = Rect::new(0.0, 0.0, 240.0, 300.0);
    assert_eq!(m.head_rect(pane), Rect::new(0.0, 0.0, 240.0, 52.0));
    let body = m.body_rect(pane);
    assert_eq!(body, Rect::new(0.0, 52.0, 240.0, 248.0));

    // Row rects and hit-testing follow the denser 24/22 pitch and height.
    let r0 = row_rect_with(&m, body, 0, 0.0);
    let r1 = row_rect_with(&m, body, 1, 0.0);
    assert_eq!(r0, Rect::new(0.0, 52.0, 240.0, 22.0));
    assert_eq!(r1, Rect::new(0.0, 76.0, 240.0, 22.0));
    assert_eq!(row_at_with(&m, body, 10, 0.0, 20.0, 60.0), Some(0));
    // Point inside the 2 px gap between row 0 (52..74) and row 1 (76..98) hits nothing.
    assert_eq!(row_at_with(&m, body, 10, 0.0, 20.0, 75.0), None);
    assert_eq!(row_at_with(&m, body, 10, 0.0, 20.0, 80.0), Some(1));
    // With scroll = 24.0, y = 60.0 hits row 1.
    assert_eq!(row_at_with(&m, body, 10, 24.0, 20.0, 60.0), Some(1));
    // Past count returns None.
    assert_eq!(row_at_with(&m, body, 1, 0.0, 20.0, 80.0), None);

    // Switch rects and hit-testing follow the taller head and switches.
    let sw_w = [40.0, 50.0];
    let sw_r = switch_rects_with(&m, &sw_w, m.head_rect(pane), true);
    assert_eq!(sw_r[0].y, (52.0 - 34.0) / 2.0);
    assert_eq!(sw_r[0].h, 34.0);
    assert_eq!(
        switch_at_with(
            &m,
            &sw_w,
            m.head_rect(pane),
            true,
            sw_r[1].cx(),
            sw_r[1].cy()
        ),
        Some(1)
    );
    assert_eq!(
        switch_at_with(&m, &sw_w, m.head_rect(pane), true, 2.0, 2.0),
        None
    );

    // Splitter hit rect follows splitter_hit_w = 12.0.
    let sp = splitter_rect_with(&m, pane, true, 1.0);
    assert_eq!(sp, Rect::new(233.0, 0.0, 12.0, 300.0));

    // Square row radius (0.0) fills the top-right corner of the row, whereas radius 8 leaves it as
    // background.
    let mut gfx = Gfx::new();
    let mut bmp_sq = Bitmap::new(200, 40);
    let mut bmp_rd = Bitmap::new(200, 40);
    let row = Rect::new(10.0, 8.0, 180.0, 22.0);
    {
        let mut p = Painter::new(&mut bmp_sq, &mut gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, 200.0, 40.0), LIGHT.pane);
        draw_row_fill_with(&m, &mut p, &LIGHT, row, false, false, true);
    }
    {
        let m_rd = m.with_row_radius(8.0);
        let mut p = Painter::new(&mut bmp_rd, &mut gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, 200.0, 40.0), LIGHT.pane);
        draw_row_fill_with(&m_rd, &mut p, &LIGHT, row, false, false, true);
    }
    assert_eq!(pixel(&bmp_sq, 189, 8), solid(LIGHT.on));
    assert_eq!(pixel(&bmp_rd, 189, 8), solid(LIGHT.pane));
    // Accent bar is 4 px wide at x = 10..14, inset by 4 px (y = 12..26).
    assert_eq!(pixel(&bmp_sq, 13, 15), solid(LIGHT.accent));
}

#[test]
fn from_sizes_matches_default_and_propagates_shared_tokens() {
    use crate::tokens::Sizes;

    assert_eq!(Metrics::from_sizes(&Sizes::DEFAULT), Metrics::DEFAULT);
    assert_eq!(Metrics::from(Sizes::DEFAULT), Metrics::DEFAULT);

    let dense = Sizes {
        row: 22.0,
        row_pitch: 24.0,
        radius: 3.0,
        text_small: 11.0,
        ..Sizes::DEFAULT
    };
    let m = Metrics::from_sizes(&dense);
    assert_eq!(m.row_h(), 22.0);
    assert_eq!(m.row_pitch(), 24.0);
    assert_eq!(m.row_radius(), 3.0);
    assert_eq!(m.switch_radius(), 3.0);
    assert_eq!(m.switch_text_size(), 11.0);
    // Pane-only fields keep their defaults.
    assert_eq!(m.head_h(), HEAD);
    assert_eq!(m.head_action(), HEAD_ACTION);

    // Non-finite fields in Sizes fall back cleanly.
    let bad = Sizes {
        row: f32::NAN,
        row_pitch: -4.0,
        radius: f32::INFINITY,
        text_small: 0.0,
        ..Sizes::DEFAULT
    };
    assert_eq!(Metrics::from_sizes(&bad), Metrics::DEFAULT);
}

#[test]
fn nonsense_pane_metrics_and_inputs_never_panic() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -5.0] {
        let m = Metrics::new()
            .with_row_pitch(bad)
            .with_row_h(bad)
            .with_head_h(bad)
            .with_head_text_size(bad)
            .with_head_pad_x(bad)
            .with_head_right_reserve(bad)
            .with_switch_h(bad)
            .with_switch_icon_w(bad)
            .with_switch_pad(bad)
            .with_switch_left(bad)
            .with_switch_text_size(bad)
            .with_switch_icon_size(bad)
            .with_switch_radius(bad)
            .with_head_action(bad)
            .with_row_radius(bad)
            .with_accent_w(bad)
            .with_accent_inset(bad)
            .with_accent_radius(bad)
            .with_splitter_hit_w(bad);
        assert_eq!(m, Metrics::DEFAULT);
    }
    let m = Metrics::DEFAULT;
    let list = Rect::new(0.0, 0.0, 200.0, 100.0);
    assert_eq!(row_at_with(&m, list, 0, 0.0, 10.0, 10.0), None);
    assert_eq!(row_at_with(&m, list, 5, f32::NAN, 10.0, 10.0), None);
    assert_eq!(row_at_with(&m, list, 5, 0.0, f32::NAN, 10.0), None);
    assert!(!switch_labels_fit_with(&m, &[20.0], f32::NAN));
    assert_eq!(
        switch_at_with(&m, &[20.0], list, true, f32::NAN, 10.0),
        None
    );
    let _ = splitter_rect_with(&m, list, true, f32::NAN);
    let _ = row_rect_with(&m, list, 0, f32::NAN);
}

/// Writes `target/specimen/pane-metrics.png` and `pane-metrics-150.png` (light above dark):
/// default side pane beside a denser square-cornered pane.
#[test]
#[ignore = "writes target/specimen/pane-metrics*.png for visual review"]
fn pane_metrics_specimen() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();

    let dense = Metrics::new()
        .with_head_h(34.0)
        .with_row_pitch(24.0)
        .with_row_h(22.0)
        .with_row_radius(3.0)
        .with_accent_inset(5.0);

    let pw = 220.0;
    let ph = 180.0;
    let w = pw * 2.0 + 12.0;

    for (scale, suffix) in [(1.0_f32, ""), (1.5_f32, "-150")] {
        let mut bmp = Bitmap::new(
            (w * scale).round() as u32,
            (ph * 2.0 * scale).round() as u32,
        );
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (idx, pal) in [LIGHT, DARK].iter().enumerate() {
            let oy = idx as f32 * ph;
            p.fill(Rect::new(0.0, oy, w, ph), pal.page);
            for (col, (m, title)) in [(&Metrics::DEFAULT, "DEFAULT"), (&dense, "DENSE")]
                .into_iter()
                .enumerate()
            {
                let rx = col as f32 * (pw + 12.0);
                let pane = Rect::new(rx, oy, pw, ph);
                draw_head_with(m, &mut p, pal, pane, title);
                let body = m.body_rect(pane);
                let list = Rect::new(body.x + 8.0, body.y, body.w - 16.0, body.h);
                for i in 0..4 {
                    let row = row_rect_with(m, list, i, 0.0);
                    draw_row_fill_with(m, &mut p, pal, row, i == 1, false, i == 0);
                    p.text(
                        Face::Ui,
                        12.5,
                        row.x + 12.0,
                        row.cy(),
                        &format!("Folder {}", i + 1),
                        if i == 0 { pal.text } else { pal.muted },
                        row.w - 20.0,
                    );
                }
                draw_splitter_with(m, &mut p, pal, pane, true, col == 1);
            }
        }
        let path = out.join(format!("pane-metrics{suffix}.png"));
        bmp.write_png(&path).unwrap();
    }
}
