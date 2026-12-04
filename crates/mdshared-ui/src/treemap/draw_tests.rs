//! Pixel tests of `draw_tile`: `cargo test -p mdshared-ui treemap`. None of them depends on the
//! width of a glyph: the label is judged by whether pixels in its line changed.

use super::draw::grounds_for_tests as grounds;
use super::*;
use crate::gfx::{Gfx, Painter, mix, rgb};
use crate::theme::{DARK, LIGHT};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;

const W: u32 = 460;
const H: u32 = 260;
const FILL: Rgb = [0x2a, 0x6c, 0xb0];

fn tile(x: f32, y: f32, w: f32, h: f32) -> Tile {
    Tile {
        rect: Rect::new(x, y, w, h),
        key: Some(0),
        weight: 1.0,
        members: Vec::new(),
        share_w: 0.5,
        share_h: 0.5,
    }
}

fn big() -> Tile {
    tile(20.0, 20.0, 400.0, 200.0)
}

/// The tile drawn on a page of the palette's `pane`, at `scale`.
fn shot(pal: &Palette, scale: f32, t: &Tile, look: &TileLook) -> (Bitmap, bool) {
    let mut bmp = Bitmap::new((W as f32 * scale) as u32, (H as f32 * scale) as u32);
    let mut gfx = Gfx::new();
    let drawn = {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, W as f32, H as f32), pal.pane);
        draw_tile(&mut p, pal, t, look)
    };
    (bmp, drawn)
}

fn px(bmp: &Bitmap, x: u32, y: u32) -> Rgb {
    let o = (y as usize * bmp.width as usize + x as usize) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

/// How many pixels of the two bitmaps differ in the device rectangle.
fn changed(a: &Bitmap, b: &Bitmap, x0: u32, y0: u32, x1: u32, y1: u32) -> usize {
    let mut n = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            if px(a, x, y) != px(b, x, y) {
                n += 1;
            }
        }
    }
    n
}

fn dist(a: Rgb, b: Rgb) -> i32 {
    (0..3)
        .map(|i| (i32::from(a[i]) - i32::from(b[i])).abs())
        .sum()
}

#[test]
fn a_plain_tile_is_its_fill_inside_and_leaves_the_outside_untouched() {
    for pal in [&LIGHT, &DARK] {
        let t = big();
        let (bmp, drawn) = shot(pal, 1.0, &t, &TileLook::new(FILL));
        assert!(!drawn);
        assert_eq!(px(&bmp, 220, 120), FILL);
        assert_eq!(px(&bmp, 20, 120), FILL);
        assert_eq!(px(&bmp, 419, 120), FILL);
        // The edges of the page and one pixel outside the tile are the page.
        for (x, y) in [
            (19, 120),
            (420, 120),
            (220, 19),
            (220, 220),
            (0, 0),
            (459, 259),
        ] {
            assert_eq!(px(&bmp, x, y), pal.pane, "({x}, {y})");
        }
        // The corner is rounded: its pixel is nearer the page than the fill.
        assert!(dist(px(&bmp, 20, 20), pal.pane) < dist(px(&bmp, 20, 20), FILL));
    }
}

#[test]
fn nothing_is_drawn_for_a_tile_with_no_room_or_a_rectangle_that_is_not_a_number() {
    for r in [
        Rect::new(20.0, 20.0, 0.0, 100.0),
        Rect::new(20.0, 20.0, 100.0, 0.0),
        Rect::new(f32::NAN, 20.0, 100.0, 100.0),
        Rect::new(20.0, 20.0, f32::INFINITY, 100.0),
    ] {
        let mut t = big();
        t.rect = r;
        let (bmp, drawn) = shot(
            &LIGHT,
            1.0,
            &t,
            &TileLook::new(FILL).label("Name").selected(true),
        );
        assert!(!drawn, "{r:?}");
        assert_eq!(changed(&bmp, &bmp, 0, 0, W, H), 0);
        assert_eq!(px(&bmp, 100, 100), LIGHT.pane, "{r:?}");
    }
}

#[test]
fn a_hatch_of_half_leaves_the_top_half_as_the_fill_and_changes_the_bottom() {
    for pal in [&LIGHT, &DARK] {
        let t = big();
        let (plain, _) = shot(pal, 1.0, &t, &TileLook::new(FILL));
        let (half, _) = shot(pal, 1.0, &t, &TileLook::new(FILL).hatch(0.5));
        // The tile is y 20..220; the band is 120..220.
        assert_eq!(changed(&plain, &half, 20, 20, 420, 120), 0);
        let in_band = changed(&plain, &half, 20, 120, 420, 220);
        assert!(in_band > 400 * 100 * 9 / 10, "{in_band}");
        // Every row of the band at the middle differs from the fill: tint or stripe.
        for y in 120..220 {
            assert_ne!(px(&half, 220, y), FILL, "row {y}");
        }
    }
}

#[test]
fn the_band_has_a_light_line_on_top_stripes_and_a_tint() {
    let t = big();
    let (bmp, _) = shot(&LIGHT, 1.0, &t, &TileLook::new(FILL).hatch(0.5));
    let sum = |c: Rgb| i32::from(c[0]) + i32::from(c[1]) + i32::from(c[2]);
    // The top line is lighter than the fill.
    assert!(sum(px(&bmp, 220, 120)) > sum(FILL));
    // Below it there are two kinds of pixel along a row: the darker tint and the lighter stripes.
    let row: Vec<_> = (100..160).map(|x| px(&bmp, x, 170)).collect();
    let (lo, hi) = (
        row.iter().map(|c| sum(*c)).min().unwrap(),
        row.iter().map(|c| sum(*c)).max().unwrap(),
    );
    assert!(lo < sum(FILL), "tint");
    assert!(hi > sum(FILL), "stripes");
}

#[test]
fn a_hatch_share_is_clamped_to_zero_and_one_and_nan_is_zero() {
    let t = big();
    let draw = |h: f32| shot(&LIGHT, 1.0, &t, &TileLook::new(FILL).hatch(h)).0;
    let (one, over) = (draw(1.0), draw(1.5));
    assert_eq!(changed(&one, &over, 0, 0, W, H), 0);
    let (zero, nan, neg, plain) = (draw(0.0), draw(f32::NAN), draw(-2.0), draw(0.0));
    assert_eq!(changed(&zero, &nan, 0, 0, W, H), 0);
    assert_eq!(changed(&zero, &neg, 0, 0, W, H), 0);
    assert_eq!(changed(&zero, &plain, 0, 0, W, H), 0);
    assert!(changed(&zero, &one, 0, 0, W, H) > 10_000);
}

#[test]
fn a_full_hatch_still_follows_the_rounded_corners() {
    let t = big();
    let (bmp, _) = shot(&LIGHT, 1.0, &t, &TileLook::new(FILL).hatch(1.0));
    for (x, y) in [(20, 20), (419, 20), (20, 219), (419, 219)] {
        assert!(
            dist(px(&bmp, x, y), LIGHT.pane) < 40,
            "({x}, {y}) {:?}",
            px(&bmp, x, y)
        );
    }
    // Nothing leaks outside the tile.
    assert_eq!(changed(&bmp, &bmp, 0, 0, W, H), 0);
    for (x, y) in [(19, 150), (420, 150), (200, 220)] {
        assert_eq!(px(&bmp, x, y), LIGHT.pane);
    }
}

#[test]
fn the_band_is_a_whole_number_of_device_pixels_tall_at_each_scale() {
    for scale in [1.0_f32, 1.5] {
        let t = big();
        let (bmp, _) = shot(&LIGHT, scale, &t, &TileLook::new(FILL).hatch(0.4));
        let x = (220.0 * scale) as u32;
        let (top, bottom) = ((20.0 * scale) as u32, (220.0 * scale) as u32);
        let rows = (top..bottom).filter(|y| px(&bmp, x, *y) != FILL).count();
        let want = (200.0 * scale * 0.4).round() as usize;
        assert_eq!(rows, want, "scale {scale}");
        // And it ends at the tile's bottom.
        assert_ne!(px(&bmp, x, bottom - 1), FILL);
    }
}

#[test]
fn a_tile_too_small_for_a_label_draws_the_same_pixels_with_one() {
    let small = tile(20.0, 20.0, 6.0, 6.0);
    let (a, da) = shot(
        &LIGHT,
        1.0,
        &small,
        &TileLook::new(FILL).label("Docker Desktop").value("3.4 GB"),
    );
    let (b, db) = shot(&LIGHT, 1.0, &small, &TileLook::new(FILL));
    assert!(!da && !db);
    assert_eq!(changed(&a, &b, 0, 0, W, H), 0);
}

#[test]
fn a_large_tile_with_a_label_changes_pixels_in_its_label_line_and_says_so() {
    let t = big();
    let (with, drawn) = shot(
        &LIGHT,
        1.0,
        &t,
        &TileLook::new(FILL).label("Docker Desktop"),
    );
    let (without, none) = shot(&LIGHT, 1.0, &t, &TileLook::new(FILL));
    assert!(drawn && !none);
    // The name's line: 7 px down from the top, 16 px high, 9 px in.
    let label = changed(&with, &without, 29, 27, 420, 43);
    assert!(label > 20, "{label}");
    // Nothing changed below the line, where there is no value.
    assert_eq!(changed(&with, &without, 20, 44, 420, 220), 0);
}

#[test]
fn the_value_is_a_second_line_drawn_only_when_it_fits_whole() {
    let t = big();
    let named = TileLook::new(FILL).label("Docker Desktop");
    let (name_only, _) = shot(&LIGHT, 1.0, &t, &named);
    let (both, drawn) = shot(&LIGHT, 1.0, &t, &named.value("3.4 GB"));
    assert!(drawn);
    assert!(
        changed(&name_only, &both, 29, 43, 420, 59) > 5,
        "the second line"
    );
    assert_eq!(
        changed(&name_only, &both, 20, 27, 420, 43),
        0,
        "the first is as it was"
    );

    // Too short for a second line: 40 high shows the name and not the value.
    let low = tile(20.0, 20.0, 400.0, 40.0);
    let (a, da) = shot(&LIGHT, 1.0, &low, &named);
    let (b, db) = shot(&LIGHT, 1.0, &low, &named.value("3.4 GB"));
    assert!(da && db);
    assert_eq!(changed(&a, &b, 0, 0, W, H), 0);

    // A value wider than the tile is not shortened: it is left out.
    let narrow = tile(20.0, 20.0, 120.0, 200.0);
    let long = "an estimate far longer than the width of this tile allows";
    let (c, _) = shot(&LIGHT, 1.0, &narrow, &named);
    let (d, _) = shot(&LIGHT, 1.0, &narrow, &named.value(long));
    assert_eq!(changed(&c, &d, 0, 0, W, H), 0);

    // No name, no value.
    let (e, de) = shot(&LIGHT, 1.0, &t, &TileLook::new(FILL).value("3.4 GB"));
    let (f, _) = shot(&LIGHT, 1.0, &t, &TileLook::new(FILL));
    assert!(!de);
    assert_eq!(changed(&e, &f, 0, 0, W, H), 0);
}

#[test]
fn a_label_needs_a_line_of_height_and_more_than_an_ellipsis_of_width() {
    let look = TileLook::new(FILL).label("Docker Desktop");
    // 29 high: the padding and a line do not fit.
    let (_, short) = shot(&LIGHT, 1.0, &tile(20.0, 20.0, 400.0, 29.0), &look);
    assert!(!short);
    let (_, tall) = shot(&LIGHT, 1.0, &tile(20.0, 20.0, 400.0, 30.0), &look);
    assert!(tall);
    // Width of the padding alone, and of one glyph with an ellipsis.
    for w in [18.0, 19.0, 20.0] {
        let (bmp, drawn) = shot(&LIGHT, 1.0, &tile(20.0, 20.0, w, 100.0), &look);
        let (plain, _) = shot(
            &LIGHT,
            1.0,
            &tile(20.0, 20.0, w, 100.0),
            &TileLook::new(FILL),
        );
        assert_eq!(drawn, changed(&bmp, &plain, 0, 0, W, H) > 0, "width {w}");
    }
    let (_, none) = shot(&LIGHT, 1.0, &tile(20.0, 20.0, 18.0, 100.0), &look);
    assert!(!none);
    // An empty name is no label.
    let (_, empty) = shot(&LIGHT, 1.0, &big(), &TileLook::new(FILL).label(""));
    assert!(!empty);
}

#[test]
fn a_long_name_is_shortened_to_the_tile_and_stays_inside_it() {
    let t = tile(20.0, 20.0, 90.0, 100.0);
    let look = TileLook::new(FILL).label("Microsoft Visual Studio Code Insiders Edition");
    let (with, drawn) = shot(&LIGHT, 1.0, &t, &look);
    let (without, _) = shot(&LIGHT, 1.0, &t, &TileLook::new(FILL));
    assert!(drawn);
    // Inside the padding only: nothing changed in the 9 px at the right of the tile.
    assert_eq!(changed(&with, &without, 20 + 90 - 9, 20, 110, 120), 0);
    assert_eq!(changed(&with, &without, 111, 0, W, H), 0);
}

#[test]
fn the_share_rule_hides_a_label_a_tile_too_small_a_share_of_the_area_would_have() {
    let mut t = big();
    let look = TileLook::new(FILL).label("Docker Desktop");
    (t.share_w, t.share_h) = (0.08, 0.5);
    assert!(!shot(&LIGHT, 1.0, &t, &look.min_label_share(0.09)).1);
    assert!(shot(&LIGHT, 1.0, &t, &look).1);
    (t.share_w, t.share_h) = (0.5, 0.0899);
    assert!(!shot(&LIGHT, 1.0, &t, &look.min_label_share(0.09)).1);
    (t.share_w, t.share_h) = (0.09, 0.09);
    assert!(shot(&LIGHT, 1.0, &t, &look.min_label_share(0.09)).1);
    // NaN is no rule.
    (t.share_w, t.share_h) = (0.0, 0.0);
    assert!(shot(&LIGHT, 1.0, &t, &look.min_label_share(f32::NAN)).1);
}

#[test]
fn the_selected_ring_is_the_ink_two_logical_pixels_thick_and_the_hover_ring_one_device_pixel() {
    for pal in [&LIGHT, &DARK] {
        for (scale, layers) in [(1.0_f32, 2_u32), (1.5, 3)] {
            let t = big();
            let ink = ink_on(pal, &grounds(FILL, false));
            let y = (120.0 * scale) as u32;
            let x0 = (20.0 * scale) as u32;
            let (sel, _) = shot(pal, scale, &t, &TileLook::new(FILL).selected(true));
            for k in 0..layers {
                assert_eq!(px(&sel, x0 + k, y), ink, "{scale} layer {k}");
            }
            assert_eq!(px(&sel, x0 + layers, y), FILL, "{scale} past the ring");
            let (hov, _) = shot(pal, scale, &t, &TileLook::new(FILL).hover(true));
            assert_eq!(px(&hov, x0, y), ink);
            assert_eq!(px(&hov, x0 + 1, y), FILL);
            // Selected wins over hover.
            let (both, _) = shot(
                pal,
                scale,
                &t,
                &TileLook::new(FILL).hover(true).selected(true),
            );
            assert_eq!(
                changed(&both, &sel, 0, 0, sel.width, sel.height / scale as u32),
                0
            );
        }
    }
}

#[test]
fn the_ring_is_at_least_four_and_a_half_to_one_against_the_fill_for_every_tile_colour() {
    const TILES: [u32; 10] = [
        0x0F6CBD, 0x8764B8, 0xC239B3, 0xCA5010, 0x498205, 0x038387, 0x986F0B, 0x4F6BED, 0x3B3B3B,
        0xC4314B,
    ];
    for pal in [&LIGHT, &DARK] {
        for c in TILES {
            let fill = tile_fill(pal, rgb(c));
            let (bmp, _) = shot(
                pal,
                1.0,
                &big(),
                &TileLook::new(fill).hatch(0.5).selected(true),
            );
            let ring = px(&bmp, 20, 120);
            assert!(crate::cover::contrast(ring, fill) >= 4.5, "{c:06x}");
            // The ink of a pale fill is dark.
        }
    }
    let pale = [240, 240, 200];
    let (bmp, _) = shot(&LIGHT, 1.0, &big(), &TileLook::new(pale).selected(true));
    assert_eq!(px(&bmp, 20, 120), LIGHT.text);
}

#[test]
fn high_contrast_ignores_the_fill_and_draws_page_text_stripes_and_a_highlight_ring() {
    let flagged = [
        (&LIGHT, true),
        (&DARK, true),
        (&HIGH_CONTRAST_LIGHT, false),
        (&HIGH_CONTRAST_DARK, false),
    ];
    for (pal, flag) in flagged {
        let t = big();
        let look = TileLook::new(FILL).high_contrast(flag);
        let (bmp, _) = shot(pal, 1.0, &t, &look);
        assert_eq!(px(&bmp, 220, 120), pal.page, "fill replaced");
        assert_eq!(px(&bmp, 20, 120), pal.text, "outline");
        assert_eq!(px(&bmp, 21, 120), pal.page);
        // The hatch keeps its stripes, in the text colour, with no tint.
        let (band, _) = shot(pal, 1.0, &t, &look.hatch(0.5));
        let colours: std::collections::HashSet<_> = (60..140).map(|x| px(&band, x, 170)).collect();
        assert_eq!(
            colours,
            std::collections::HashSet::from([pal.page, pal.text])
        );
        // The selected ring is the system's Highlight, which is the palette's accent.
        let (sel, _) = shot(pal, 1.0, &t, &look.selected(true));
        assert_eq!(px(&sel, 20, 120), pal.accent);
        assert_eq!(px(&sel, 21, 120), pal.accent);
        assert_eq!(px(&sel, 22, 120), pal.page);
    }
}

#[test]
fn a_tile_never_draws_outside_its_rectangle_even_with_a_label_a_ring_and_a_hatch() {
    for pal in [&LIGHT, &DARK, &HIGH_CONTRAST_DARK] {
        let t = tile(60.0, 40.0, 120.0, 90.0);
        let look = TileLook::new(FILL)
            .hatch(0.7)
            .label("A name that is far too long for this tile")
            .value("12 GB")
            .selected(true);
        let (bmp, _) = shot(pal, 1.0, &t, &look);
        for y in 0..H {
            for x in 0..W {
                let inside = (60..180).contains(&x) && (40..130).contains(&y);
                if !inside {
                    assert_eq!(px(&bmp, x, y), pal.pane, "({x}, {y})");
                }
            }
        }
    }
}

#[test]
fn the_fill_is_the_colour_mixed_seventy_eight_per_cent_with_the_pane() {
    for pal in [&LIGHT, &DARK] {
        let c = rgb(0x0F6CBD);
        assert_eq!(tile_fill(pal, c), mix(pal.pane, c, 0.78));
        assert_ne!(tile_fill(pal, c), c);
    }
}

#[test]
fn a_nan_radius_is_square_and_a_big_one_is_held_to_half_the_side() {
    let t = tile(20.0, 20.0, 40.0, 40.0);
    let (square, _) = shot(&LIGHT, 1.0, &t, &TileLook::new(FILL).radius(f32::NAN));
    assert_eq!(px(&square, 20, 20), FILL);
    let (round, _) = shot(&LIGHT, 1.0, &t, &TileLook::new(FILL).radius(500.0));
    assert!(dist(px(&round, 20, 20), LIGHT.pane) < 5);
}

/// Under high contrast the name and the value stand on a plate of the page colour over the hatch:
/// inside the plates the hatched tile is the same as an unhatched one, so the text has the page
/// under it and reaches 7:1, and the stripes still show beside them.
#[test]
fn under_high_contrast_the_text_over_the_hatch_stands_on_the_page_colour_at_seven_to_one() {
    for pal in [&HIGH_CONTRAST_LIGHT, &HIGH_CONTRAST_DARK] {
        for scale in [1.0_f32, 1.5] {
            let t = big();
            let look = TileLook::new(FILL).label("Docker").value("3.4 GB");
            let (hatched, drawn) = shot(pal, scale, &t, &look.hatch(1.0));
            let (flat, _) = shot(pal, scale, &t, &look.hatch(0.0));
            assert!(drawn);
            let mut bmp = Bitmap::new((W as f32 * scale) as u32, (H as f32 * scale) as u32);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            let (x, y) = (20.0 + 9.0, 20.0 + 7.0 + 8.0);
            let name_w = p.measure(crate::gfx::Face::Semibold, 12.0, "Docker");
            let value_w = p.measure(crate::gfx::Face::Ui, 12.0, "3.4 GB");
            let plates = [
                super::draw::plate_rect_for_tests(&mut p, crate::gfx::Face::Semibold, x, y, name_w),
                super::draw::plate_rect_for_tests(
                    &mut p,
                    crate::gfx::Face::Ui,
                    x,
                    y + 16.0,
                    value_w,
                ),
            ];
            let dev = |v: f32| (v * scale).round() as u32;
            for r in plates {
                let (x0, y0, x1, y1) = (dev(r.x), dev(r.y), dev(r.right()), dev(r.bottom()));
                assert_eq!(
                    changed(&hatched, &flat, x0, y0, x1, y1),
                    0,
                    "plate {r:?} at {scale}"
                );
                // What is directly under the text there is the page.
                assert_eq!(px(&hatched, x0, y0), pal.page);
            }
            assert!(crate::cover::contrast(pal.text, pal.page) >= 7.0);
            // Stripes remain beside the plates, in the rest of the tile.
            let (x1, y1) = (dev(20.0 + 400.0), dev(20.0 + 200.0));
            assert!(changed(&hatched, &flat, 0, 0, x1, y1) > 1000);
        }
    }
}

#[test]
fn outside_high_contrast_the_text_has_no_plate() {
    let t = big();
    let look = TileLook::new(FILL)
        .label("Docker")
        .value("3.4 GB")
        .hatch(1.0);
    let (a, _) = shot(&LIGHT, 1.0, &t, &look);
    let (b, _) = shot(&LIGHT, 1.0, &t, &look.high_contrast(false));
    assert_eq!(changed(&a, &b, 0, 0, W, H), 0);
    // The stripes run under the name's line: pixels of the line's rectangle differ from the fill.
    let stripes = (29..80)
        .filter(|x| px(&a, *x, 36) != px(&a, 28, 36))
        .count();
    assert!(stripes > 5);
}
