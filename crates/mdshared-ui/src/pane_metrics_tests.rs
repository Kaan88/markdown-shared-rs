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

/// Exact copy of the `0588e518:crates/mdshared-ui/src/pane.rs` functions, used strictly as a
/// test oracle so default-equivalence is proved independently of the new delegation paths.
mod old_0588e518 {
    use super::{
        Face, HEAD, HEAD_ACTION, Painter, Palette, Rect, SWITCH_H, SWITCH_ICON_W, SWITCH_LEFT,
        SWITCH_PAD, SWITCH_TEXT, Switch,
    };

    pub fn draw_head(p: &mut Painter, pal: &Palette, r: Rect, title: &str) {
        p.fill(r, pal.pane);
        p.text(
            Face::Semibold,
            11.0,
            r.x + 16.0,
            r.y + HEAD / 2.0,
            title,
            pal.muted,
            r.w - 60.0,
        );
    }

    pub fn switch_rects(label_w: &[f32], r: Rect, labels: bool) -> Vec<Rect> {
        let mut x = r.x + SWITCH_LEFT;
        label_w
            .iter()
            .map(|w| {
                let w = if labels {
                    w + 2.0 * SWITCH_PAD
                } else {
                    SWITCH_ICON_W
                };
                let b = Rect::new(x, r.y + (HEAD - SWITCH_H) / 2.0, w, SWITCH_H);
                x += w;
                b
            })
            .collect()
    }

    pub fn switch_labels_fit(label_w: &[f32], width: f32) -> bool {
        let need: f32 = label_w.iter().map(|w| w + 2.0 * SWITCH_PAD).sum();
        SWITCH_LEFT + need + HEAD_ACTION <= width
    }

    pub fn draw_head_switches(
        p: &mut Painter,
        pal: &Palette,
        r: Rect,
        switches: &[Switch],
    ) -> Vec<Rect> {
        p.fill(r, pal.pane);
        let widths: Vec<f32> = switches
            .iter()
            .map(|s| p.measure(Face::Semibold, SWITCH_TEXT, s.label))
            .collect();
        let labels = switch_labels_fit(&widths, r.w);
        let rects = switch_rects(&widths, r, labels);
        for (s, b) in switches.iter().zip(&rects) {
            if let Some(fill) = s.fill {
                p.rbox(*b, 5.0, fill);
            }
            let color = if s.lit { pal.text } else { pal.muted };
            if labels {
                p.text(
                    Face::Semibold,
                    SWITCH_TEXT,
                    b.x + SWITCH_PAD,
                    b.cy(),
                    s.label,
                    color,
                    b.w - 2.0 * SWITCH_PAD,
                );
            } else {
                p.icon(s.icon, 15.0, b.cx(), b.cy(), color);
            }
            if s.lit {
                let (x, w) = if labels {
                    (b.x + SWITCH_PAD, b.w - 2.0 * SWITCH_PAD)
                } else {
                    (b.x + 6.0, b.w - 12.0)
                };
                p.fill(Rect::new(x, r.y + HEAD - 4.0, w, 2.0), pal.accent);
            }
        }
        rects
    }

    pub fn draw_row_fill(
        p: &mut Painter,
        pal: &Palette,
        row: Rect,
        hovered: bool,
        pressed: bool,
        selected: bool,
    ) {
        if selected {
            p.rbox(row, 5.0, pal.on);
            p.rbox(
                Rect::new(row.x, row.y + 7.0, 3.0, row.h - 14.0),
                1.5,
                pal.accent,
            );
        } else if hovered {
            p.rbox(row, 5.0, if pressed { pal.press } else { pal.hover });
        }
    }

    pub fn draw_splitter(
        p: &mut Painter,
        pal: &Palette,
        r: Rect,
        right_edge: bool,
        hot: bool,
    ) -> Rect {
        let px = p.px();
        let x = if right_edge { r.right() - px } else { r.x };
        if hot {
            p.fill(Rect::new(x - px, r.y, 3.0 * px, r.h), pal.accent);
        } else {
            p.fill(Rect::new(x, r.y, px, r.h), pal.line);
        }
        Rect::new(x - 3.0, r.y, 6.0, r.h)
    }
}

fn rect_bits_eq(a: Rect, b: Rect) -> bool {
    let f = |x: f32, y: f32| (x.is_nan() && y.is_nan()) || x.to_bits() == y.to_bits();
    f(a.x, b.x) && f(a.y, b.y) && f(a.w, b.w) && f(a.h, b.h)
}

#[test]
fn default_pane_functions_match_0588e518_in_geometry_pixels_and_edge_inputs() {
    let m = Metrics::default();
    assert_eq!(m, Metrics::DEFAULT);
    assert_eq!(m.row_pitch(), ROW);
    assert_eq!(m.row_h(), ROW_H);
    assert_eq!(m.head_h(), HEAD);
    assert_eq!(m.switch_h(), SWITCH_H);
    assert_eq!(m.switch_icon_w(), SWITCH_ICON_W);
    assert_eq!(m.head_action(), HEAD_ACTION);

    // Existing switch_rects and switch_labels_fit must match 0588e518 on normal AND edge inputs.
    let head_r = Rect::new(0.0, 0.0, 260.0, HEAD);
    for &(ws, width) in &[
        (&[][..], 0.0),
        (&[32.0, 54.0, 36.0][..], 260.0),
        (&[32.0, 54.0, 36.0][..], 140.0),
        (&[-5.0][..], 56.0),
        (&[-5.0][..], 57.0),
        (&[20.0][..], f32::INFINITY),
        (&[20.0][..], f32::NEG_INFINITY),
        (&[20.0][..], f32::NAN),
        (&[f32::NAN][..], 300.0),
        (&[f32::INFINITY][..], f32::INFINITY),
    ] {
        assert_eq!(
            old_0588e518::switch_labels_fit(ws, width),
            switch_labels_fit(ws, width),
            "switch_labels_fit({ws:?}, {width})"
        );
        for labels in [true, false] {
            let old = old_0588e518::switch_rects(ws, head_r, labels);
            let cur = switch_rects(ws, head_r, labels);
            assert_eq!(old.len(), cur.len());
            for (a, b) in old.iter().zip(&cur) {
                assert!(
                    rect_bits_eq(*a, *b),
                    "{ws:?} labels={labels}: {a:?} vs {b:?}"
                );
            }
        }
    }
    assert_eq!(switch_rects(&[-5.0], head_r, true)[0].w, 11.0);
    assert!(switch_labels_fit(&[20.0], f32::INFINITY));

    // For finite non-negative label widths, *_with(&Metrics::DEFAULT, ..) also matches 0588e518.
    let normal_w = [32.0, 54.0, 36.0];
    for width in [
        0.0,
        140.0,
        260.0,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NAN,
    ] {
        assert_eq!(
            old_0588e518::switch_labels_fit(&normal_w, width),
            switch_labels_fit_with(&m, &normal_w, width),
            "width={width}"
        );
    }
    for labels in [true, false] {
        assert_eq!(
            old_0588e518::switch_rects(&normal_w, head_r, labels),
            switch_rects_with(&m, &normal_w, head_r, labels)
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
        let pane_r = Rect::new(0.0, 0.0, 260.0, 200.0);

        let mut render = |mode: usize| {
            let mut bmp = Bitmap::new(260, 200);
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            let (sw_wide, sw_narrow, sp_r, sp_l) = match mode {
                0 => {
                    old_0588e518::draw_head(&mut p, &pal, pane_r, "EXPLORER");
                    let sw_w = old_0588e518::draw_head_switches(
                        &mut p,
                        &pal,
                        Rect::new(0.0, 44.0, 260.0, HEAD),
                        &switches,
                    );
                    let sw_n = old_0588e518::draw_head_switches(
                        &mut p,
                        &pal,
                        Rect::new(0.0, 88.0, 100.0, HEAD),
                        &switches,
                    );
                    old_0588e518::draw_row_fill(
                        &mut p,
                        &pal,
                        Rect::new(8.0, 132.0, 244.0, ROW_H),
                        false,
                        false,
                        true,
                    );
                    old_0588e518::draw_row_fill(
                        &mut p,
                        &pal,
                        Rect::new(8.0, 162.0, 110.0, ROW_H),
                        true,
                        false,
                        false,
                    );
                    old_0588e518::draw_row_fill(
                        &mut p,
                        &pal,
                        Rect::new(124.0, 162.0, 110.0, ROW_H),
                        true,
                        true,
                        false,
                    );
                    let sp_r = old_0588e518::draw_splitter(&mut p, &pal, pane_r, true, true);
                    let sp_l = old_0588e518::draw_splitter(&mut p, &pal, pane_r, false, false);
                    (sw_w, sw_n, sp_r, sp_l)
                }
                1 => {
                    draw_head(&mut p, &pal, pane_r, "EXPLORER");
                    let sw_w = draw_head_switches(
                        &mut p,
                        &pal,
                        Rect::new(0.0, 44.0, 260.0, HEAD),
                        &switches,
                    );
                    let sw_n = draw_head_switches(
                        &mut p,
                        &pal,
                        Rect::new(0.0, 88.0, 100.0, HEAD),
                        &switches,
                    );
                    draw_row_fill(
                        &mut p,
                        &pal,
                        Rect::new(8.0, 132.0, 244.0, ROW_H),
                        false,
                        false,
                        true,
                    );
                    draw_row_fill(
                        &mut p,
                        &pal,
                        Rect::new(8.0, 162.0, 110.0, ROW_H),
                        true,
                        false,
                        false,
                    );
                    draw_row_fill(
                        &mut p,
                        &pal,
                        Rect::new(124.0, 162.0, 110.0, ROW_H),
                        true,
                        true,
                        false,
                    );
                    let sp_r = draw_splitter(&mut p, &pal, pane_r, true, true);
                    let sp_l = draw_splitter(&mut p, &pal, pane_r, false, false);
                    (sw_w, sw_n, sp_r, sp_l)
                }
                _ => {
                    draw_head_with(&m, &mut p, &pal, pane_r, "EXPLORER");
                    let sw_w = draw_head_switches_with(
                        &m,
                        &mut p,
                        &pal,
                        Rect::new(0.0, 44.0, 260.0, HEAD),
                        &switches,
                    );
                    let sw_n = draw_head_switches_with(
                        &m,
                        &mut p,
                        &pal,
                        Rect::new(0.0, 88.0, 100.0, HEAD),
                        &switches,
                    );
                    draw_row_fill_with(
                        &m,
                        &mut p,
                        &pal,
                        Rect::new(8.0, 132.0, 244.0, ROW_H),
                        false,
                        false,
                        true,
                    );
                    draw_row_fill_with(
                        &m,
                        &mut p,
                        &pal,
                        Rect::new(8.0, 162.0, 110.0, ROW_H),
                        true,
                        false,
                        false,
                    );
                    draw_row_fill_with(
                        &m,
                        &mut p,
                        &pal,
                        Rect::new(124.0, 162.0, 110.0, ROW_H),
                        true,
                        true,
                        false,
                    );
                    let sp_r = draw_splitter_with(&m, &mut p, &pal, pane_r, true, true);
                    let sp_l = draw_splitter_with(&m, &mut p, &pal, pane_r, false, false);
                    assert_eq!(sp_r, splitter_rect_with(&m, pane_r, true, 1.0));
                    assert_eq!(sp_l, splitter_rect_with(&m, pane_r, false, 1.0));
                    (sw_w, sw_n, sp_r, sp_l)
                }
            };
            (bmp.pixels, sw_wide, sw_narrow, sp_r, sp_l)
        };

        let (p0, sw0, sn0, sr0, sl0) = render(0);
        let (p1, sw1, sn1, sr1, sl1) = render(1);
        let (p2, sw2, sn2, sr2, sl2) = render(2);
        assert_eq!(p0, p1);
        assert_eq!(p0, p2);
        assert_eq!(sw0, sw1);
        assert_eq!(sw0, sw2);
        assert_eq!(sn0, sn1);
        assert_eq!(sn0, sn2);
        assert_eq!(sr0, sr1);
        assert_eq!(sr0, sr2);
        assert_eq!(sl0, sl1);
        assert_eq!(sl0, sl2);

        // Edge rects: zero, negative, tiny, and non-finite dimensions match 0588e518 pixel-for-pixel.
        for r in [
            Rect::new(0.0, 0.0, 0.0, 0.0),
            Rect::new(0.0, 0.0, 12.0, 10.0),
            Rect::new(0.0, 0.0, -5.0, -4.0),
            Rect::new(f32::NAN, 0.0, 20.0, 20.0),
        ] {
            let mut run_edge = |mode: usize| {
                let mut bmp = Bitmap::new(40, 40);
                let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
                p.fill(Rect::new(0.0, 0.0, 40.0, 40.0), pal.page);
                match mode {
                    0 => {
                        old_0588e518::draw_head(&mut p, &pal, r, "T");
                        old_0588e518::draw_head_switches(&mut p, &pal, r, &switches);
                        old_0588e518::draw_row_fill(&mut p, &pal, r, true, false, true);
                        old_0588e518::draw_splitter(&mut p, &pal, r, true, false);
                    }
                    1 => {
                        draw_head(&mut p, &pal, r, "T");
                        draw_head_switches(&mut p, &pal, r, &switches);
                        draw_row_fill(&mut p, &pal, r, true, false, true);
                        draw_splitter(&mut p, &pal, r, true, false);
                    }
                    _ => {
                        draw_head_with(&m, &mut p, &pal, r, "T");
                        draw_head_switches_with(&m, &mut p, &pal, r, &switches);
                        draw_row_fill_with(&m, &mut p, &pal, r, true, false, true);
                        draw_splitter_with(&m, &mut p, &pal, r, true, false);
                    }
                }
                bmp.pixels
            };
            let b0 = run_edge(0);
            assert_eq!(b0, run_edge(1), "edge rect {r:?}");
            assert_eq!(b0, run_edge(2), "edge rect {r:?}");
        }
    }
}

#[test]
fn row_h_is_clamped_to_row_pitch_and_row_at_matches_drawn_rects() {
    use crate::tokens::Sizes;

    // Shrinking pitch clamps row_h down so drawn rows never overlap.
    let shrunk = Metrics::new().with_row_pitch(24.0);
    assert_eq!(shrunk.row_pitch(), 24.0);
    assert_eq!(shrunk.row_h(), 24.0);

    // Asking for row_h larger than current pitch clamps to pitch.
    let clamped_h = Metrics::new().with_row_h(40.0);
    assert_eq!(clamped_h.row_pitch(), ROW);
    assert_eq!(clamped_h.row_h(), ROW);

    // Growing pitch first, then row_h, keeps both.
    let roomy = Metrics::new().with_row_pitch(38.0).with_row_h(34.0);
    assert_eq!(roomy.row_pitch(), 38.0);
    assert_eq!(roomy.row_h(), 34.0);

    // Growing both via scaled Sizes works cleanly, and inconsistent Sizes enforces row_h <= row_pitch.
    let scaled = Metrics::from_sizes(&Sizes::DEFAULT.scaled(1.25));
    assert_eq!(scaled.row_pitch(), 37.5);
    assert_eq!(scaled.row_h(), 35.0);
    let inconsistent = Metrics::from_sizes(&Sizes {
        row: 32.0,
        row_pitch: 24.0,
        ..Sizes::DEFAULT
    });
    assert_eq!(inconsistent.row_pitch(), 24.0);
    assert_eq!(inconsistent.row_h(), 24.0);

    // Exhaustive grid check: for every (x, y), row_at_with agrees with checking every drawn
    // row_rect_with inside the clipped list area.
    let list = Rect::new(10.0, 50.0, 180.0, 120.0);
    let count = 8;
    for m in [
        shrunk,
        Metrics::new().with_row_pitch(24.0).with_row_h(20.0),
        roomy,
    ] {
        assert!(m.row_h() <= m.row_pitch());
        for scroll in [0.0_f32, 7.5, 24.0, 60.0] {
            let rects: Vec<Rect> = (0..count)
                .map(|i| row_rect_with(&m, list, i, scroll))
                .collect();
            for pair in rects.windows(2) {
                assert!(pair[0].bottom() <= pair[1].y, "rows must not overlap");
            }
            for yi in 45..180 {
                let y = yi as f32 + 0.5;
                for x in [5.0, 10.5, 100.0, 189.5, 195.0] {
                    let expected = if list.contains(x, y) {
                        rects.iter().position(|r| r.contains(x, y))
                    } else {
                        None
                    };
                    assert_eq!(
                        row_at_with(&m, list, count, scroll, x, y),
                        expected,
                        "pitch={}, h={}, scroll={scroll}, pt=({x}, {y})",
                        m.row_pitch(),
                        m.row_h()
                    );
                }
            }
        }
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
