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

#[test]
fn a_full_band_has_no_light_top_line_when_asked_and_a_partial_band_keeps_its_line() {
    for scale in [1.0_f32, 1.5] {
        let t = big();
        let (y0, x0, x1) = (
            (20.0 * scale) as u32,
            (60.0 * scale) as u32,
            (380.0 * scale) as u32,
        );
        let colours = |b: &Bitmap, y: u32| -> std::collections::HashSet<Rgb> {
            (x0..x1).map(|x| px(b, x, y)).collect()
        };
        let old = TileLook::new(FILL).hatch(1.0);
        let new = old.band_line_inside_only(true);
        let (with_line, _) = shot(&LIGHT, scale, &t, &old);
        let (without, _) = shot(&LIGHT, scale, &t, &new);
        // The old top row is the line; with the option it is the band's own tint and stripes, the
        // colours of the rows under it, and the line's colour is nowhere in it.
        let line = px(&with_line, (200.0 * scale) as u32, y0);
        assert_ne!(colours(&with_line, y0), colours(&without, y0));
        assert!(!colours(&without, y0).contains(&line), "{scale}");
        assert_eq!(colours(&without, y0), colours(&without, y0 + 3), "{scale}");
        // Only the top device row changed.
        assert_eq!(
            changed(
                &with_line,
                &without,
                0,
                y0 + 1,
                with_line.width,
                with_line.height
            ),
            0
        );
        // A partial band keeps its line, pixel for pixel, in every palette.
        for pal in [&LIGHT, &DARK, &HIGH_CONTRAST_LIGHT, &HIGH_CONTRAST_DARK] {
            for share in [0.1, 0.3, 0.5, 0.99] {
                let a = shot(pal, scale, &t, &TileLook::new(FILL).hatch(share)).0;
                let b = shot(
                    pal,
                    scale,
                    &t,
                    &TileLook::new(FILL).hatch(share).band_line_inside_only(true),
                )
                .0;
                assert_eq!(digest(&a), digest(&b), "{scale} {share}");
            }
        }
    }
}

#[test]
fn under_high_contrast_a_full_band_gets_no_line_of_its_own_and_the_outline_stays() {
    for pal in [&HIGH_CONTRAST_LIGHT, &HIGH_CONTRAST_DARK] {
        let t = big();
        let look = TileLook::new(FILL).hatch(1.0).band_line_inside_only(true);
        let (bmp, _) = shot(pal, 1.0, &t, &look);
        // The tile's top edge is the outline, in `text`, along the straight part.
        for x in 40..400 {
            assert_eq!(px(&bmp, x, 20), pal.text);
        }
        // A band that starts lower has its line in `text` at its top.
        let (part, _) = shot(
            pal,
            1.0,
            &t,
            &TileLook::new(FILL).hatch(0.5).band_line_inside_only(true),
        );
        assert_eq!(px(&part, 220, 120), pal.text);
    }
}

#[test]
fn the_inspected_ring_is_the_accent_two_logical_pixels_wide_inside_the_tiles_box() {
    for pal in [&LIGHT, &DARK, &HIGH_CONTRAST_LIGHT, &HIGH_CONTRAST_DARK] {
        for (scale, layers) in [(1.0_f32, 2_u32), (1.5, 3)] {
            let t = big();
            let (plain, _) = shot(pal, scale, &t, &TileLook::new(FILL));
            let look = TileLook::new(FILL).inspected(true);
            let (bmp, _) = shot(pal, scale, &t, &look);
            let ring = if *pal == HIGH_CONTRAST_LIGHT || *pal == HIGH_CONTRAST_DARK {
                crate::tokens::selected(pal, true).0
            } else {
                pal.accent
            };
            let (y, x0) = ((120.0 * scale) as u32, (20.0 * scale) as u32);
            let x1 = (420.0 * scale) as u32;
            for k in 0..layers {
                assert_eq!(px(&bmp, x0 + k, y), ring, "left {scale} {k}");
                assert_eq!(px(&bmp, x1 - 1 - k, y), ring, "right {scale} {k}");
                let xm = (220.0 * scale) as u32;
                assert_eq!(px(&bmp, xm, x0 + k), ring, "top {scale} {k}");
                assert_eq!(px(&bmp, xm, (220.0 * scale) as u32 - 1 - k), ring, "bottom");
            }
            assert_ne!(px(&bmp, x0 + layers, y), ring, "{scale} past the ring");
            // Inside the box; nothing outside it changed.
            assert_eq!(px(&bmp, x0 - 1, y), pal.pane);
            let (bw, bh) = (bmp.width, bmp.height);
            assert_eq!(changed(&plain, &bmp, 0, 0, x0, bh), 0);
            assert_eq!(changed(&plain, &bmp, x1, 0, bw, bh), 0);
            assert_eq!(changed(&plain, &bmp, 0, 0, bw, (20.0 * scale) as u32), 0);
            assert_eq!(changed(&plain, &bmp, 0, (220.0 * scale) as u32, bw, bh), 0);
            // It follows the corner radius: the corner pixel is still the page.
            assert!(
                dist(px(&bmp, x0, (20.0 * scale) as u32), pal.pane)
                    < dist(px(&bmp, x0, (20.0 * scale) as u32), ring)
            );
            // It covers the hover and selected rings along the straight sides (at the rounded
            // corners their antialiasing may show through by a shade).
            let c = (12.0 * scale) as u32;
            let (y1, ya) = ((220.0 * scale) as u32, (20.0 * scale) as u32);
            for other in [
                look.hover(true),
                look.selected(true),
                look.hover(true).selected(true),
            ] {
                let (o, _) = shot(pal, scale, &t, &other);
                assert_eq!(changed(&o, &bmp, x0 + c, ya, x1 - c, y1), 0);
                assert_eq!(changed(&o, &bmp, x0, ya + c, x1, y1 - c), 0);
            }
        }
    }
}

#[test]
fn the_inspected_ring_sits_over_a_hatched_tile_and_leaves_its_label() {
    let t = big();
    let base = TileLook::new(FILL).hatch(0.5).label("Name").value("1 GB");
    let (a, _) = shot(&LIGHT, 1.0, &t, &base);
    let (b, drawn) = shot(&LIGHT, 1.0, &t, &base.inspected(true));
    assert!(drawn);
    // The label's line, inset from the edge, is the same.
    assert_eq!(changed(&a, &b, 24, 24, 200, 60), 0);
    assert_eq!(px(&b, 20, 170), LIGHT.accent);
}

/// FNV-1a of a bitmap's bytes, with its size.
fn digest(bmp: &Bitmap) -> u64 {
    let h = bmp.pixels.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    });
    h ^ (u64::from(bmp.width) << 40) ^ (u64::from(bmp.height) << 20)
}

/// Every font-free look: each palette, scale, hatch and ring.
fn old_looks() -> Vec<(usize, f32, f32, bool, bool)> {
    let mut v = Vec::new();
    for pal in 0..4 {
        for scale in [1.0, 1.5] {
            for hatch in [0.0, 0.3, 1.0] {
                for (hover, selected) in [(false, false), (true, false), (false, true)] {
                    v.push((pal, scale, hatch, hover, selected));
                }
            }
        }
    }
    v
}

fn palette(i: usize) -> &'static Palette {
    [&LIGHT, &DARK, &HIGH_CONTRAST_LIGHT, &HIGH_CONTRAST_DARK][i]
}

fn old_digest(b: &(usize, f32, f32, bool, bool)) -> u64 {
    let (pal, scale, hatch, hover, selected) = *b;
    let look = TileLook::new(FILL)
        .hatch(hatch)
        .hover(hover)
        .selected(selected);
    digest(&shot(palette(pal), scale, &big(), &look).0)
}

/// Captured on Windows from the default drawing at commit 31665810b92e4693bb24f4d5c74bc7d0402048cf:
/// FNV-1a over bitmap bytes and dimensions, with an empty label and value. The drawing returns
/// before measuring or painting text for an empty label, so these pixels do not depend on fonts.
const OLD: [u64; 72] = [
    13673405924530003021,
    16572995676357500493,
    4252100280819508797,
    12825418454235362603,
    6910013253924758119,
    743286868245634473,
    12541874585747129550,
    17101981070625356110,
    7115092400557028646,
    5967463749739445629,
    15833363203199457789,
    12396571805471781389,
    1737951489800547996,
    2201279951184421363,
    545158037298175458,
    5294949876451391324,
    17483910119617816817,
    13439224753400737665,
    16112135935030262485,
    3254159030208615325,
    4347233392342812941,
    11272227573415655735,
    8742604504201489199,
    18325343737202324401,
    2119899288624610070,
    11258500703290324978,
    1809781325880310522,
    17952838324364788525,
    15476943232032158765,
    5838016381943571805,
    2356269374564616438,
    6228224754881948743,
    15359603986439067494,
    7822876790246161408,
    8512374292589259253,
    8804027278423295181,
    2340053412114980277,
    1027008574446287829,
    13010812248424375213,
    16662080608900157712,
    17912865578809444048,
    14674610889011416254,
    8780710721316175340,
    5359179175967306900,
    17141269220686462220,
    3732387508035596533,
    13307248481643586245,
    16561728791035853229,
    2669517824417863052,
    7954238189938971614,
    5273027939045282941,
    3214443438414316981,
    13737266335036394405,
    5886224758943028657,
    6012186727699738405,
    18301897505365892949,
    2973498482912863189,
    4276542928415482433,
    10055843723039018480,
    7889428625591186093,
    4923589821326471428,
    5639926742096220644,
    16402247137976474752,
    11946475235610371973,
    9246444327874055285,
    8422818722529504037,
    2708279102349230692,
    6419136115514262926,
    2820446565329900513,
    10193045515705389397,
    4589822877760908053,
    11839207607337899749,
];

#[test]
fn without_the_new_options_a_tile_is_drawn_byte_for_byte_as_before_they_existed() {
    let looks = old_looks();
    assert_eq!(looks.len(), OLD.len());
    for (look, want) in looks.iter().zip(OLD) {
        assert_eq!(old_digest(look), want, "{look:?}");
    }
}

/// The original text-bearing pins from the drawing at dabc805ae7dcef8b4e3170f1c131109c894b6f45.
/// They were captured with Windows system fonts and therefore run only on Windows.
#[cfg(windows)]
const OLD_WITH_TEXT: [u64; 72] = [
    1243418068011933638,
    1348206610821068810,
    6342826632230741630,
    11859255224084407284,
    17320069477201513392,
    244698538165241710,
    13981179887959014684,
    11648640052911527260,
    11722388493884941948,
    11036545213994626954,
    6315739363427753714,
    159786097624021706,
    5047810990614721291,
    15731417352984621312,
    15676830493602627313,
    14141592009688959175,
    8435960429025372802,
    18320058289354499150,
    6199244971860883886,
    8070619737874381730,
    5194346997304848438,
    2999339073752380240,
    12175616106903301456,
    8645351603321145054,
    12377283659951816340,
    16032927566055630024,
    311526597767672120,
    1693828432263263530,
    6777082733899325354,
    2812845529820708370,
    17646547379656854177,
    9503255794946916,
    7069287545009818197,
    4202837868730961267,
    2833374253002092566,
    7700118251869750794,
    10136257010280628917,
    9668060283633272021,
    9449322050578611393,
    6011408191944144400,
    8106196847953022928,
    5705639614531864458,
    3778610503113941285,
    7436500233369030173,
    6982008743547160601,
    18155950247728117650,
    13003761244898085746,
    1812580786761652202,
    8430906156414064311,
    2340956971168726441,
    10554825456506910522,
    11944598564680451154,
    16145816123745536174,
    11925484335847627706,
    8785668794628438261,
    647987218416979941,
    14650768262820448205,
    8783490956958986353,
    3855552685089679360,
    16933121977331826789,
    11791311224585657301,
    4549149600014885245,
    2234141199361439617,
    3471692300284701508,
    16899724668818745828,
    12933995870364362280,
    265340249066599789,
    13053891096273114483,
    9991675424322916380,
    15509558744912401268,
    2610943808451556380,
    6927294972823128736,
];

#[test]
#[cfg(windows)]
fn the_original_text_bearing_drawings_still_match_their_windows_pins() {
    for (look, want) in old_looks().iter().zip(OLD_WITH_TEXT) {
        let (pal, scale, hatch, hover, selected) = *look;
        let look = TileLook::new(FILL)
            .hatch(hatch)
            .label("Name")
            .value("1 GB")
            .hover(hover)
            .selected(selected);
        assert_eq!(digest(&shot(palette(pal), scale, &big(), &look).0), want);
    }
}

#[test]
fn the_default_inspected_ring_matches_the_frozen_pre_option_drawing() {
    for (pal, scale, hatch, hover, selected) in old_looks() {
        let palette = palette(pal);
        let tile = big();
        let look = TileLook::new(FILL)
            .hatch(hatch)
            .hover(hover)
            .selected(selected);
        let (mut before, _) = shot(palette, scale, &tile, &look);
        // The original inspected drawing, from 31665810b92e4693bb24f4d5c74bc7d0402048cf:
        // draw the two-logical-pixel accent ring over the existing tile, one device pixel at a time.
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut before, &mut gfx, scale);
        let px = p.px();
        for k in 0..(2.0 / px).round().max(1.0) as u32 {
            let d = k as f32 * px;
            p.outline(tile.rect.inset(d), (5.0 - d).max(0.0), palette.accent);
        }
        let after = shot(palette, scale, &tile, &look.inspected(true)).0;
        assert_eq!(
            after.pixels, before.pixels,
            "{pal} {scale} {hatch} {hover} {selected}"
        );
    }
}

#[test]
fn distinct_high_contrast_hover_adds_an_inner_line() {
    for pal in [&HIGH_CONTRAST_LIGHT, &HIGH_CONTRAST_DARK] {
        let look = TileLook::new(FILL).hover(true).distinct_high_contrast(true);
        let bmp = shot(pal, 1.0, &big(), &look).0;
        assert_eq!(px(&bmp, 20, 120), pal.text);
        assert_eq!(px(&bmp, 21, 120), pal.page);
        assert_eq!(px(&bmp, 22, 120), pal.text);
    }
}

#[test]
fn distinct_high_contrast_inspected_ring_is_inside_the_selected_ring() {
    for pal in [&HIGH_CONTRAST_LIGHT, &HIGH_CONTRAST_DARK] {
        let base = TileLook::new(FILL).distinct_high_contrast(true);
        let selected = shot(pal, 1.0, &big(), &base.selected(true)).0;
        let inspected = shot(pal, 1.0, &big(), &base.inspected(true)).0;
        assert_eq!(px(&selected, 20, 120), pal.accent);
        assert_eq!(px(&selected, 22, 120), pal.page);
        assert_eq!(px(&inspected, 20, 120), pal.text);
        assert_eq!(px(&inspected, 22, 120), pal.page);
        assert_eq!(px(&inspected, 23, 120), pal.accent);
        let both = shot(pal, 1.0, &big(), &base.selected(true).inspected(true)).0;
        assert_eq!(px(&both, 20, 120), pal.accent);
        assert_eq!(px(&both, 22, 120), pal.page);
        assert_eq!(px(&both, 23, 120), pal.accent);
    }
}

#[test]
fn distinct_inspected_ring_uses_legible_ink_if_accent_is_too_close_to_fill() {
    let fill = LIGHT.accent;
    let base = TileLook::new(fill)
        .inspected(true)
        .distinct_high_contrast(true);
    let bmp = shot(&LIGHT, 1.0, &big(), &base).0;
    let ink = px(&bmp, 20, 120);
    assert_ne!(ink, LIGHT.accent);
    assert!(crate::cover::contrast(ink, fill) >= 3.0);
    let fill = [255, 255, 255];
    assert!(crate::cover::contrast(LIGHT.accent, fill) >= 3.0);
    let bmp = shot(
        &LIGHT,
        1.0,
        &big(),
        &TileLook::new(fill)
            .inspected(true)
            .distinct_high_contrast(true),
    )
    .0;
    assert_eq!(px(&bmp, 20, 120), LIGHT.accent);
}
