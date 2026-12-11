//! Tests of the blurred copy of the frame: the blur against a Gaussian worked out the plain
//! way, the scale, the edges, alpha, nonsense, and laying the copy down.
//!
//! The cost: `cargo test --release -p mdshared-ui blurred_cost -- --ignored --nocapture`.

use super::*;
use crate::gfx::Gfx;

/// A frame of `w` x `h` device px whose pixel at `x`, `y` is `f(x, y)` (red, green, blue),
/// opaque.
fn frame(w: u32, h: u32, f: impl Fn(u32, u32) -> Rgb) -> Bitmap {
    let mut bmp = Bitmap::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let c = f(x, y);
            let o = ((y * w + x) * 4) as usize;
            bmp.pixels[o..o + 4].copy_from_slice(&[c[2], c[1], c[0], 255]);
        }
    }
    bmp
}

/// The colour of the device pixel `x`, `y`.
fn at(bmp: &Bitmap, x: i32, y: i32) -> Rgb {
    let o = (y as usize * bmp.width as usize + x as usize) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

/// The whole frame blurred in place at `scale`, with no tint.
fn blurred_whole(mut bmp: Bitmap, scale: f32, radius: f32) -> Bitmap {
    let (w, h) = (bmp.width as f32 / scale, bmp.height as f32 / scale);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    p.blur_in_place(Rect::new(0.0, 0.0, w, h), 0.0, radius, [0; 3], 0.0);
    bmp
}

/// The frame blurred by a Gaussian of deviation `sigma` the plain way: every pixel the
/// weighted mean of its row, then of its column, the edge pixels repeated beyond the edge.
fn gaussian(bmp: &Bitmap, sigma: f64) -> Vec<[f64; 3]> {
    let (w, h) = (bmp.width as i64, bmp.height as i64);
    let reach = (sigma * 4.0).ceil() as i64;
    let weights: Vec<f64> = (-reach..=reach)
        .map(|k| (-(k * k) as f64 / (2.0 * sigma * sigma)).exp())
        .collect();
    let total: f64 = weights.iter().sum();
    let src: Vec<[f64; 3]> = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| at(bmp, x as i32, y as i32).map(f64::from))
        .collect();
    let pass = |src: &[[f64; 3]], dx: i64, dy: i64| -> Vec<[f64; 3]> {
        (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| {
                let mut sum = [0.0; 3];
                for (k, wt) in (-reach..=reach).zip(&weights) {
                    let (sx, sy) = ((x + k * dx).clamp(0, w - 1), (y + k * dy).clamp(0, h - 1));
                    for c in 0..3 {
                        sum[c] += src[(sy * w + sx) as usize][c] * wt;
                    }
                }
                sum.map(|v| v / total)
            })
            .collect()
    };
    pass(&pass(&src, 1, 0), 0, 1)
}

/// A picture with hard edges, a coloured block and a ramp: what a blur is easy to get wrong
/// on.
fn busy(w: u32, h: u32) -> Bitmap {
    frame(w, h, |x, y| {
        if x > w / 2 && y < h / 3 {
            [230, 60, 40]
        } else if y > 2 * h / 3 {
            [(x * 255 / w) as u8, 120, 255 - (x * 255 / w) as u8]
        } else if (x / 9 + y / 7) % 2 == 0 {
            [20, 24, 30]
        } else {
            [240, 240, 236]
        }
    })
}

#[test]
fn the_blur_is_a_gaussians_within_a_few_levels_at_every_width_it_is_made_at() {
    // 1.5 and 3 are made at full size, 8 on a half frame, 16 and 30 on a quarter frame.
    for sigma in [1.5f32, 3.0, 8.0, 16.0, 30.0] {
        let src = busy(150, 110);
        let want = gaussian(&src, sigma as f64);
        let got = blurred_whole(src, 1.0, sigma);
        let mut worst = 0.0f64;
        for y in 0..110 {
            for x in 0..150 {
                let (g, w) = (at(&got, x, y), want[(y * 150 + x) as usize]);
                for c in 0..3 {
                    worst = worst.max((g[c] as f64 - w[c]).abs());
                }
            }
        }
        // Three boxes are within a few hundredths of a Gaussian, of a range of 255.
        assert!(worst <= 9.0, "sigma {sigma}: {worst} levels off");
    }
}

#[test]
fn a_flat_field_stays_exactly_its_colour_at_every_radius_scale_and_edge() {
    for scale in [1.0f32, 1.5, 2.0] {
        for radius in [0.0f32, 0.4, 2.0, 5.0, 12.0, 16.0, 64.0, 500.0] {
            for c in [[0u8, 0, 0], [255, 255, 255], [17, 130, 201], [254, 1, 77]] {
                let got = blurred_whole(frame(97, 61, |_, _| c), scale, radius);
                for (x, y) in [(0, 0), (96, 60), (48, 30), (0, 60), (96, 0), (13, 7)] {
                    assert_eq!(at(&got, x, y), c, "scale {scale} radius {radius}");
                }
            }
        }
    }
}

/// How many device px the blurred step takes to go from a tenth to nine tenths of the way.
fn rise(bmp: &Bitmap, y: i32) -> i32 {
    let v = |x: i32| at(bmp, x, y)[0] as i32;
    let lo = (0..bmp.width as i32).find(|&x| v(x) >= 26).unwrap();
    let hi = (0..bmp.width as i32).find(|&x| v(x) >= 230).unwrap();
    hi - lo
}

#[test]
fn the_radius_is_the_gaussians_deviation_in_logical_px_at_scale_1_and_at_1_5() {
    for radius in [4.0f32, 8.0, 16.0, 24.0] {
        let step = |w: u32| frame(w, 40, move |x, _| if x < w / 2 { [0; 3] } else { [255; 3] });
        let one = rise(&blurred_whole(step(400), 1.0, radius), 20);
        let more = rise(&blurred_whole(step(600), 1.5, radius), 20);
        // A Gaussian goes from 10 % to 90 % over 2.563 deviations.
        let want = 2.563 * radius;
        assert!(
            (one as f32 - want).abs() <= want * 0.08 + 1.0,
            "radius {radius} at 1: {one}, want {want}"
        );
        assert!(
            (more as f32 - want * 1.5).abs() <= want * 1.5 * 0.08 + 1.0,
            "radius {radius} at 1.5: {more}, want {}",
            want * 1.5
        );
    }
}

#[test]
fn a_blurred_edge_rises_steadily_with_no_step_back_and_no_band() {
    for (scale, radius) in [(1.0f32, 16.0f32), (1.5, 16.0), (1.0, 8.0), (1.0, 40.0)] {
        let src = frame(500, 24, |x, _| {
            if x < 250 {
                [30, 30, 30]
            } else {
                [220, 220, 220]
            }
        });
        let got = blurred_whole(src, scale, radius);
        let sigma = radius * scale;
        // The steepest a Gaussian edge of 190 levels climbs in one pixel.
        let steepest = (190.0 / (sigma * 2.5066)).ceil() as i32 + 1;
        for y in [0, 11, 23] {
            let mut flat = 0;
            for x in 1..500 {
                let (a, b) = (at(&got, x - 1, y)[1] as i32, at(&got, x, y)[1] as i32);
                // The weave may write a value one under its neighbour, never more.
                assert!(b >= a - 1, "scale {scale} radius {radius}: falls at {x}");
                assert!(
                    b - a <= steepest,
                    "scale {scale} radius {radius}: jumps at {x}"
                );
                // In the middle of the rise no value stays for long: that would be a band.
                flat = if b == a && (60..190).contains(&b) {
                    flat + 1
                } else {
                    0
                };
                assert!(
                    flat as f32 <= sigma / 6.0 + 3.0,
                    "a band at {x}, radius {radius}"
                );
            }
        }
    }
}

#[test]
fn past_the_frames_edge_the_edge_is_repeated_so_a_surface_there_does_not_darken() {
    // White at the left edge, black from 40 on: the edge column stays nearly white.
    let src = frame(200, 60, |x, _| if x < 40 { [255; 3] } else { [0; 3] });
    let got = blurred_whole(src, 1.0, 8.0);
    assert!(at(&got, 0, 30)[0] >= 253, "{:?}", at(&got, 0, 30));
    assert!(at(&got, 0, 0)[0] >= 253);
    // And a part taken at the corner is the same pixels as that part of the whole.
    let mut src = frame(200, 60, |x, _| if x < 40 { [255; 3] } else { [0; 3] });
    let mut gfx = Gfx::new();
    let p = Painter::new(&mut src, &mut gfx, 1.0);
    let part = p.blur_behind(Rect::new(-50.0, -50.0, 110.0, 80.0), 8.0, [0; 3], 0.0);
    assert_eq!(part.dev_rect(), (0, 0, 60, 30));
    for (x, y) in [(0, 0), (30, 10), (59, 29)] {
        let o = ((y * 60 + x) * 4) as usize;
        let c = [part.pixels[o + 2], part.pixels[o + 1], part.pixels[o]];
        let whole = at(&got, x, y);
        for k in 0..3 {
            assert!(
                (c[k] as i32 - whole[k] as i32).abs() <= 2,
                "{c:?} {whole:?}"
            );
        }
    }
}

#[test]
fn the_tint_is_mixed_in_by_its_strength_and_alone_at_1() {
    let tint = [200u8, 40, 100];
    for (strength, want) in [(0.0f32, [60u8, 60, 60]), (1.0, tint), (0.5, [130, 50, 80])] {
        let mut bmp = frame(80, 80, |_, _| [60, 60, 60]);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.blur_in_place(Rect::new(10.0, 10.0, 50.0, 50.0), 0.0, 6.0, tint, strength);
        assert_eq!(at(&bmp, 30, 30), want, "strength {strength}");
        assert_eq!(at(&bmp, 5, 5), [60, 60, 60], "outside the rectangle");
    }
}

/// A frame of one pixel value, alpha included.
fn raw(w: u32, h: u32, px: [u8; 4]) -> Bitmap {
    let mut bmp = Bitmap::new(w, h);
    for d in bmp.pixels.as_chunks_mut::<4>().0 {
        *d = px;
    }
    bmp
}

#[test]
fn see_through_pixels_are_blurred_premultiplied_and_show_the_tint_where_they_let_through() {
    let tint = [200u8, 100, 50];
    let take = |px: [u8; 4], strength: f32| {
        let mut bmp = raw(64, 64, px);
        let mut gfx = Gfx::new();
        let p = Painter::new(&mut bmp, &mut gfx, 1.0);
        let b = p.blur_behind(Rect::new(8.0, 8.0, 40.0, 40.0), 6.0, tint, strength);
        (
            [b.pixels[2], b.pixels[1], b.pixels[0]],
            b.pixels.as_chunks::<4>().0.iter().all(|d| d[3] == 255),
        )
    };
    // Nothing drawn at all (alpha 0): the tint, whatever its strength.
    assert_eq!(take([0, 0, 0, 0], 0.0), (tint, true));
    // The chrome's mark and 255 are the colour as drawn.
    assert_eq!(take([10, 20, 30, 254], 0.0), ([30, 20, 10], true));
    assert_eq!(take([10, 20, 30, 255], 0.0), ([30, 20, 10], true));
    // Half there, premultiplied: its colour plus what is left of the tint.
    let (c, opaque) = take([20, 40, 60, 128], 0.0);
    assert!(opaque);
    let left = 127.0 / 255.0;
    for (got, want) in c
        .iter()
        .zip([60.0 + 200.0 * left, 40.0 + 100.0 * left, 20.0 + 50.0 * left])
    {
        assert!((*got as f32 - want).abs() <= 1.0, "{c:?}");
    }
    // A colour above its alpha cannot be premultiplied: taken as drawn.
    assert_eq!(take([90, 20, 30, 40], 0.0), ([30, 20, 90], true));
}

#[test]
fn a_see_through_block_beside_an_opaque_one_blurs_without_a_dark_fringe() {
    // Left half opaque white, right half fully see-through, tint white: every pixel is white,
    // where blurring unpremultiplied colours would grey the border.
    let mut bmp = Bitmap::new(120, 40);
    for (i, d) in bmp.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        *d = if i % 120 < 60 { [255; 4] } else { [0; 4] };
    }
    let mut gfx = Gfx::new();
    let p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let b = p.blur_behind(Rect::new(0.0, 0.0, 120.0, 40.0), 10.0, [255; 3], 0.0);
    assert!(b.pixels.iter().all(|&v| v == 255));
}

#[test]
fn nonsense_gives_an_empty_copy_or_a_sane_blur_and_never_panics() {
    let mut bmp = busy(64, 48);
    let before = bmp.pixels.clone();
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    for r in [
        Rect::new(f32::NAN, 0.0, 10.0, 10.0),
        Rect::new(0.0, 0.0, f32::INFINITY, 10.0),
        Rect::new(0.0, 0.0, 0.0, 10.0),
        Rect::new(0.0, 0.0, 10.0, -4.0),
        Rect::new(500.0, 500.0, 10.0, 10.0),
        Rect::new(-90.0, -90.0, 10.0, 10.0),
    ] {
        let b = p.blur_behind(r, 8.0, [1, 2, 3], 0.5);
        assert!(b.is_empty(), "{r:?}");
        p.blurred(&b, r, 4.0);
        p.blurred_frame(&b, r, 4.0, [9; 3]);
    }
    assert_eq!(p.bmp.pixels, before, "nothing was drawn");
    let whole = Rect::new(0.0, 0.0, 64.0, 48.0);
    let plain = p.blur_behind(whole, 0.0, [1, 2, 3], 1.0);
    for (radius, strength) in [(f32::NAN, f32::NAN), (-3.0, 7.0), (f32::NEG_INFINITY, 1.0)] {
        // No radius is no blur, and a strength that is no number is the tint alone.
        let b = p.blur_behind(whole, radius, [1, 2, 3], strength);
        assert_eq!(b.pixels, plain.pixels);
    }
    let wide = p.blur_behind(whole, f32::INFINITY, [0; 3], 0.0);
    assert_eq!(wide.pixels, p.blur_behind(whole, 0.0, [0; 3], 0.0).pixels);
    let most = p.blur_behind(whole, 1.0e9, [0; 3], 0.0);
    assert_eq!(
        most.pixels,
        p.blur_behind(whole, MAX_BLUR, [0; 3], 0.0).pixels
    );
    // A scale out of all reason: the blur is no wider than the widest there is.
    let mut small = busy(40, 30);
    let p = Painter::new(&mut small, &mut gfx, 1.0e6);
    let all = Rect::new(0.0, 0.0, 1.0, 1.0);
    let huge = p.blur_behind(all, MAX_BLUR, [0; 3], 0.0);
    assert_eq!(huge.dev_rect(), (0, 0, 40, 30));
    let p = Painter::new(&mut small, &mut gfx, 8.0);
    let widest = p.blur_behind(Rect::new(0.0, 0.0, 5.0, 3.75), MAX_BLUR, [0; 3], 0.0);
    assert_eq!(huge.pixels, widest.pixels);
    // A frame of one pixel, and a scale that is no scale.
    let mut one = raw(1, 1, [5, 6, 7, 255]);
    let mut p = Painter::new(&mut one, &mut gfx, 1.0);
    p.blur_in_place(Rect::new(0.0, 0.0, 1.0, 1.0), 0.0, 30.0, [0; 3], 0.0);
    assert_eq!(one.pixels, [5, 6, 7, 255]);
    let p = Painter::new(&mut one, &mut gfx, f32::NAN);
    let none = p.blur_behind(Rect::new(0.0, 0.0, 1.0, 1.0), 3.0, [0; 3], 0.0);
    assert!(none.is_empty());
}

#[test]
fn taking_a_copy_does_not_change_the_frame_and_ignores_the_clip() {
    let mut bmp = busy(120, 90);
    let before = bmp.pixels.clone();
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.5);
    let old = p.clip(Rect::new(0.0, 0.0, 10.0, 10.0));
    let b = p.blur_behind(Rect::new(20.0, 10.0, 40.0, 30.0), 6.0, [0; 3], 0.2);
    p.restore(old);
    assert_eq!(b.dev_rect(), (30, 15, 90, 60));
    assert_eq!(p.bmp.pixels, before);
}

#[test]
fn a_copy_of_the_tint_alone_is_laid_down_as_rbox_and_frame_draw_the_same_shapes() {
    let (tint, line) = ([40u8, 90, 160], [250u8, 250, 0]);
    for scale in [1.0f32, 1.5] {
        for corner in [0.0f32, 3.0, 8.0, 40.0] {
            let r = Rect::new(21.0, 17.0, 90.0, 61.0);
            let draw = |frost: bool, framed: bool| {
                let mut bmp = busy(240, 180);
                let mut gfx = Gfx::new();
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                let old = p.clip(Rect::new(0.0, 0.0, 100.0, 70.0));
                match (frost, framed) {
                    (false, false) => p.rbox(r, corner, tint),
                    (false, true) => p.frame(r, corner, tint, line),
                    (true, framed) => {
                        // Strength 1: every pixel of the copy is the tint.
                        let b = p.blur_behind(r.inset(-4.0), 9.0, tint, 1.0);
                        if framed {
                            p.blurred_frame(&b, r, corner, line);
                        } else {
                            p.blurred(&b, r, corner);
                        }
                    }
                }
                p.restore(old);
                bmp.pixels
            };
            assert!(
                draw(true, false) == draw(false, false),
                "rbox, {scale} {corner}"
            );
            assert!(
                draw(true, true) == draw(false, true),
                "frame, {scale} {corner}"
            );
        }
    }
}

#[test]
fn a_copy_is_laid_down_only_where_it_was_taken_and_only_into_its_own_frame() {
    let mut bmp = frame(100, 100, |_, _| [10, 10, 10]);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let b = p.blur_behind(Rect::new(20.0, 20.0, 30.0, 30.0), 4.0, [200; 3], 1.0);
    // Asked to cover more than it holds: only what it holds is drawn.
    p.blurred(&b, Rect::new(0.0, 0.0, 100.0, 100.0), 0.0);
    assert_eq!(at(p.bmp, 20, 20), [200; 3]);
    assert_eq!(at(p.bmp, 49, 49), [200; 3]);
    assert_eq!(at(p.bmp, 19, 30), [10; 3]);
    assert_eq!(at(p.bmp, 50, 30), [10; 3]);
    // Another frame size, another scale: nothing.
    let mut other = frame(90, 100, |_, _| [10, 10, 10]);
    let mut q = Painter::new(&mut other, &mut gfx, 1.0);
    q.blurred(&b, Rect::new(0.0, 0.0, 90.0, 100.0), 0.0);
    assert!(other.pixels.as_chunks::<4>().0.iter().all(|d| d[0] == 10));
    let mut scaled = frame(100, 100, |_, _| [10, 10, 10]);
    let mut q = Painter::new(&mut scaled, &mut gfx, 2.0);
    q.blurred(&b, Rect::new(0.0, 0.0, 50.0, 50.0), 0.0);
    assert!(scaled.pixels.as_chunks::<4>().0.iter().all(|d| d[0] == 10));
}

#[test]
fn a_copy_serves_a_rectangle_it_holds_with_the_same_blur_tint_frame_and_scale() {
    let mut bmp = busy(200, 200);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let r = Rect::new(40.0, 40.0, 80.0, 80.0);
    let b = p.blur_behind(r.inset(-8.0), 12.0, [9; 3], 0.7);
    assert!(b.serves(&p, r, 12.0, [9; 3], 0.7));
    assert!(b.serves(&p, r.inset(-8.0), 12.0, [9; 3], 0.7));
    assert!(
        !b.serves(&p, r.inset(-9.0), 12.0, [9; 3], 0.7),
        "more than it holds"
    );
    assert!(!b.serves(&p, r, 13.0, [9; 3], 0.7), "another blur");
    assert!(!b.serves(&p, r, 12.0, [9, 9, 8], 0.7), "another tint");
    assert!(!b.serves(&p, r, 12.0, [9; 3], 0.71), "another strength");
    // Moved by the painter's offset: served within what is held, not beyond.
    let origin = p.offset(0.0, -6.0);
    assert!(b.serves(&p, r, 12.0, [9; 3], 0.7));
    p.restore_offset(origin);
    let origin = p.offset(0.0, -9.0);
    assert!(!b.serves(&p, r, 12.0, [9; 3], 0.7));
    p.restore_offset(origin);
    // A copy at the frame's edge serves the part of a rectangle that is in the frame.
    let edge = p.blur_behind(Rect::new(150.0, 150.0, 100.0, 100.0), 12.0, [9; 3], 0.7);
    assert!(edge.serves(&p, Rect::new(160.0, 160.0, 90.0, 90.0), 12.0, [9; 3], 0.7));
    // Another frame, another scale.
    let mut other = busy(200, 201);
    let q = Painter::new(&mut other, &mut gfx, 1.0);
    assert!(!b.serves(&q, r, 12.0, [9; 3], 0.7));
    let mut same = busy(200, 200);
    let q = Painter::new(&mut same, &mut gfx, 1.25);
    assert!(!b.serves(&q, r, 12.0, [9; 3], 0.7));
}

#[test]
fn a_copy_whose_strength_is_fitted_is_the_copy_made_at_that_strength() {
    for scale in [1.0f32, 1.5] {
        let mut bmp = busy((200.0 * scale) as u32, (160.0 * scale) as u32);
        let mut gfx = Gfx::new();
        let p = Painter::new(&mut bmp, &mut gfx, scale);
        let r = Rect::new(30.0, 20.0, 120.0, 100.0);
        for radius in [0.0f32, 2.0, 6.0, 16.0] {
            for strength in [0.0f32, 0.4, 0.73, 1.0] {
                let plain = p.blur_behind(r, radius, [40, 50, 60], strength);
                let fitted = p.blur_behind_fit(r, radius, [40, 50, 60], 1.0, |spread| {
                    assert!(!spread.low.is_empty() && !spread.high.is_empty());
                    strength
                });
                assert!(plain == fitted, "{scale} {radius} {strength}");
                assert_eq!(fitted.strength(), strength);
            }
        }
    }
}

#[test]
fn the_last_measurable_capture_is_fitted_and_the_next_uses_the_fallback() {
    let mut bmp = frame(513, 512, |_, _| [80; 3]);
    let mut gfx = Gfx::new();
    let p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let limit = Rect::new(0.0, 0.0, 512.0, 512.0);
    assert_eq!(512 * 512, MAX_MEASURED_BLUR_CELLS);
    let fitted = p.blur_behind_fit(limit, 0.0, [40; 3], 0.8, |_| 0.4);
    assert_eq!(fitted.strength(), 0.4);
    let over = Rect::new(0.0, 0.0, 513.0, 512.0);
    let held = p.blur_behind_fit(over, 0.0, [40; 3], 0.8, |_| {
        panic!("over-limit captures must not be measured")
    });
    assert!(held == p.blur_behind(over, 0.0, [40; 3], 0.8));
}

#[test]
#[ignore = "measures the cost and contributing cells of a full 4K capture"]
fn blurred_4k_capture_cost() {
    let tint = [44; 3];
    let mut bmp = busy(3840, 2160);
    let mut gfx = Gfx::new();
    let p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let r = Rect::new(0.0, 0.0, 3840.0, 2160.0);
    let cells = Cells::blur(p.bmp, (0, 0, 3840, 2160), 16.0, tint, false);
    let contributing = |map: &[(usize, u32)], size: usize| {
        (map.last().unwrap().0 + 1).min(size - 1) - map[0].0 + 1
    };
    let (w, h) = (
        contributing(&cells.cols, cells.lw),
        contributing(&cells.rows, cells.lh),
    );
    assert_eq!((w, h), (962, 542));
    assert!(cells.spread().is_none());
    drop(cells);
    let start = std::time::Instant::now();
    let copy = p.blur_behind_fit(r, 16.0, tint, 0.82, |_| panic!("over limit"));
    println!(
        "4K radius 16: {w} × {h} = {} cells, capture {:?}",
        w * h,
        start.elapsed()
    );
    assert_eq!(copy.strength(), 0.82);
}

/// Whether some colour of `corners`, tinted at `s` by `low` or `high`, is on the right side
/// of `px` in every channel: no lighter than it for the least, no darker for the most.
fn bounded(corners: &[[u16; 3]], tint: Rgb, s: u32, px: Rgb, least: bool) -> bool {
    corners.iter().any(|u| {
        (0..3).all(|k| {
            if least {
                tinted_low(u[k], tint[k], s) <= px[k]
            } else {
                tinted_high(u[k], tint[k], s) >= px[k]
            }
        })
    })
}

#[test]
fn the_spread_bounds_every_pixel_of_the_copy_at_every_strength() {
    // Random frames of blocks, lines and see-through pixels, at several blurs and scales.
    let mut seed = 0x1234_5678u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        seed >> 8
    };
    let mut pixels = 0usize;
    for trial in 0..36 {
        let scale = [1.0f32, 1.5, 2.0][trial % 3];
        let radius = [0.0f32, 1.5, 3.0, 6.0, 13.0, 30.0][trial / 6 % 6];
        let (w, h) = ((90.0 * scale) as u32, (70.0 * scale) as u32);
        let colours: Vec<[u8; 4]> = (0..6)
            .map(|_| {
                let c = [next() as u8, next() as u8, next() as u8];
                if next() % 4 == 0 {
                    // See-through: premultiplied, the colour bytes at most the alpha.
                    let a = (next() % 250) as u8;
                    let pm = |v: u8| (v as u32 * a as u32 / 255) as u8;
                    [pm(c[2]), pm(c[1]), pm(c[0]), a]
                } else {
                    [c[2], c[1], c[0], 255]
                }
            })
            .collect();
        let cut = (next() % 40 + 5, next() % 30 + 5, next() % 7 + 2);
        let mut bmp = Bitmap::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let k = if (x / cut.2) % 5 == 0 {
                    5
                } else {
                    ((x / cut.0 + 2 * (y / cut.1)) % 5) as usize
                };
                let o = ((y * w + x) * 4) as usize;
                bmp.pixels[o..o + 4].copy_from_slice(&colours[k]);
            }
        }
        let tint = [next() as u8, next() as u8, next() as u8];
        let mut gfx = Gfx::new();
        let p = Painter::new(&mut bmp, &mut gfx, scale);
        let r = Rect::new(7.0, 5.0, 60.0, 50.0);
        let mut spread = Spread::default();
        for strength in [0.0f32, 0.3, 0.77, 1.0] {
            let b = p.blur_behind_fit(r, radius, tint, 1.0, |s| {
                spread = s.clone();
                strength
            });
            let s = (strength * 256.0).round() as u32;
            for px in b.pixels.as_chunks::<4>().0 {
                let px = [px[2], px[1], px[0]];
                assert!(
                    bounded(&spread.low, tint, s, px, true),
                    "{trial} {px:?} low"
                );
                assert!(bounded(&spread.high, tint, s, px, false), "{trial} {px:?}");
                pixels += 1;
            }
        }
        assert!(spread.low.len() <= 4096 && spread.high.len() <= 4096);
    }
    assert!(pixels > 100_000, "{pixels}");
}

#[test]
fn the_spread_of_one_colour_is_that_colour_within_its_bin_and_of_nothing_is_empty() {
    let c = [200u8, 100, 50];
    for scale in [1.0f32, 1.5] {
        for radius in [0.0f32, 6.0, 16.0] {
            let mut bmp = frame(120, 90, |_, _| c);
            let mut gfx = Gfx::new();
            let p = Painter::new(&mut bmp, &mut gfx, scale);
            let mut spread = Spread::default();
            p.blur_behind_fit(
                Rect::new(10.0, 10.0, 40.0, 30.0),
                radius,
                [0; 3],
                1.0,
                |s| {
                    spread = s.clone();
                    0.5
                },
            );
            assert_eq!((spread.low.len(), spread.high.len()), (1, 1), "{radius}");
            for (k, channel) in c.into_iter().enumerate() {
                let want = channel as i32 * 16;
                // A sixty-fourth of the range in red and green, a sixteenth of a level and
                // the slack in blue.
                let (lo, hi) = (spread.low[0][k] as i32, spread.high[0][k] as i32);
                assert!(lo <= want && want - lo <= 66, "{k} {lo}");
                assert!(hi >= want && hi - want <= 66, "{k} {hi}");
            }
        }
    }
    // White and black bound anything.
    assert_eq!(Spread::any().low, vec![[4080; 3], [0; 3]]);
    // Nothing of the frame under the rectangle: an empty spread, an empty copy, a sane
    // strength.
    let mut bmp = frame(40, 40, |_, _| c);
    let mut gfx = Gfx::new();
    let p = Painter::new(&mut bmp, &mut gfx, 1.0);
    for (r, answer, want) in [
        (Rect::new(100.0, 100.0, 10.0, 10.0), 0.3f32, 0.3f32),
        (Rect::new(f32::NAN, 0.0, 10.0, 10.0), f32::NAN, 1.0),
        (Rect::new(5.0, 5.0, 10.0, 10.0), 7.0, 1.0),
        (Rect::new(5.0, 5.0, 10.0, 10.0), -2.0, 0.0),
    ] {
        let mut asked = None;
        let b = p.blur_behind_fit(r, 8.0, [9; 3], 1.0, |s| {
            asked = Some(s.low.is_empty());
            answer
        });
        assert_eq!(b.strength(), want);
        assert_eq!(asked, Some(b.is_empty()));
    }
    // The tinted bounds at the ends: the tint alone at 256, the content alone at 0.
    assert_eq!(
        (tinted_low(4080, 30, 256), tinted_high(0, 30, 256)),
        (30, 30)
    );
    assert_eq!(
        (tinted_low(1600, 30, 0), tinted_high(1600, 30, 0)),
        (100, 100)
    );
    assert_eq!(
        (tinted_low(u16::MAX, 255, 999), tinted_high(u16::MAX, 0, 0)),
        (255, 255)
    );
}

/// What taking the copy and laying it down cost, for the feature note:
/// `cargo test --release -p mdshared-ui blurred_cost -- --ignored --nocapture`. A 320 x 700
/// menu's rectangle with the 8 px a menu keeps round it, over a busy frame, at scale 1 and
/// 1.5; the least and the middle of 200 runs, on the calling thread.
#[test]
#[ignore = "prints timings for a person to read"]
fn blurred_cost() {
    for scale in [1.0f32, 1.5] {
        let (w, h) = ((1280.0 * scale) as u32, (800.0 * scale) as u32);
        let mut bmp = busy(w, h);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        let r = Rect::new(400.0, 50.0, 320.0, 700.0);
        for radius in [8.0f32, 16.0, 32.0] {
            let timed = |f: &mut dyn FnMut()| {
                let mut all: Vec<_> = (0..200)
                    .map(|_| {
                        let t = std::time::Instant::now();
                        f();
                        t.elapsed()
                    })
                    .collect();
                all.sort();
                (all[0], all[100])
            };
            let mut held = p.blur_behind(r.inset(-8.0), radius, [44; 3], 0.72);
            let take = timed(&mut || held = p.blur_behind(r.inset(-8.0), radius, [44; 3], 0.72));
            let mut sizes = (0, 0);
            let measured = timed(&mut || {
                held = p.blur_behind_fit(r.inset(-8.0), radius, [44; 3], 1.0, |s| {
                    sizes = (s.low.len(), s.high.len());
                    0.72
                })
            });
            let lay = timed(&mut || p.blurred_frame(&held, r, 8.0, [66; 3]));
            let flat = timed(&mut || p.frame(r, 8.0, [44; 3], [66; 3]));
            println!(
                "scale {scale} radius {radius}: take {take:?}, take and measure {measured:?} \
                 (spread {sizes:?}), lay down {lay:?}, an opaque frame {flat:?} (least, middle \
                 of 200)"
            );
        }
    }
}
