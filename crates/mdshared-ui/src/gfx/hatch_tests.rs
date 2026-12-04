//! Hatch fills and dashed frames, by pixels: `Painter::hatch`, `stroke_path_dashed`,
//! `frame_dashed` and `tokens::hatch_ink`. Black on white, so a pixel is ink or it is not. No
//! text, no fonts.

use super::*;
use crate::theme::LIGHT;
use crate::tokens::{HIGH_CONTRAST_DARK, hatch_ink};
use mdshared_text::Bitmap;

const WHITE: Rgb = [255, 255, 255];
const BLACK: Rgb = [0, 0, 0];
const SCALES: [f32; 4] = [1.0, 1.25, 1.5, 2.0];

fn page(w: u32, h: u32, scale: f32, draw: impl FnOnce(&mut Painter<'_>)) -> Bitmap {
    let mut bmp = Bitmap::new(w, h);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, w as f32, h as f32), WHITE);
        draw(&mut p);
    }
    bmp
}

fn at(bmp: &Bitmap, x: i32, y: i32) -> Rgb {
    let o = (y as usize * bmp.width as usize + x as usize) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

fn inked(bmp: &Bitmap, x: i32, y: i32) -> bool {
    at(bmp, x, y)[1] < 128
}

fn count(bmp: &Bitmap) -> usize {
    (0..bmp.height as i32)
        .flat_map(|y| (0..bmp.width as i32).map(move |x| (x, y)))
        .filter(|&(x, y)| at(bmp, x, y) != WHITE)
        .count()
}

/// The runs of ink on row `y` between `x0` and `x1`: (start, length).
fn runs(bmp: &Bitmap, y: i32, x0: i32, x1: i32) -> Vec<(i32, i32)> {
    let mut out: Vec<(i32, i32)> = Vec::new();
    for x in x0..x1 {
        if inked(bmp, x, y) {
            match out.last_mut() {
                Some(r) if r.0 + r.1 == x => r.1 += 1,
                _ => out.push((x, 1)),
            }
        }
    }
    out
}

fn pitch_of(pitch: f32, scale: f32) -> i32 {
    ((pitch * scale * std::f32::consts::SQRT_2).round() as i32).max(2)
}

fn stroke_of(stroke: f32, pitch: f32, scale: f32) -> i32 {
    ((stroke * scale * std::f32::consts::SQRT_2).round() as i32)
        .clamp(1, pitch_of(pitch, scale) - 1)
}

const LOOK: Hatch = Hatch::new(BLACK);

#[test]
fn device_extents_are_exact_when_i32_subtraction_would_overflow() {
    for (lo, hi) in [(i32::MIN, i32::MAX), (-2_000_000_000, 2_000_000_000)] {
        assert!(hi.checked_sub(lo).is_none());
        assert_eq!(super::hatch::extent(lo, hi), i64::from(hi) - i64::from(lo));
    }
    assert_eq!(super::hatch::extent(10, 30), 20);
}

#[test]
fn absurd_finite_rectangles_do_not_overflow_or_make_unbounded_paths() {
    for r in [
        Rect::new(0.0, -3e9, 10.0, 6e9),
        Rect::new(-3e9, 0.0, 6e9, 10.0),
    ] {
        page(32, 32, 1.0, |p| {
            p.hatch(r, 4.0, LOOK);
            p.frame_dashed(r, 4.0, 1.0, 4.0, 2.0, BLACK);
        });
    }
}

#[test]
fn the_builder_has_the_mockup_tile_as_its_defaults_and_each_method_sets_one_field() {
    let h = Hatch::new([1, 2, 3]);
    assert_eq!(
        (h.ink, h.alpha, h.pitch, h.stroke, h.rising),
        ([1, 2, 3], 1.0, 7.0, 1.5, true)
    );
    let h = h.alpha(0.27).pitch(5.0).stroke(2.0).rising(false);
    assert_eq!(
        (h.alpha, h.pitch, h.stroke, h.rising),
        (0.27, 5.0, 2.0, false)
    );
}

#[test]
fn the_stripes_are_the_same_pitch_and_width_along_a_row_at_every_scale() {
    for s in SCALES {
        let bmp = page(460, 260, s, |p| {
            p.hatch(Rect::new(10.0, 10.0, 200.0, 100.0), 0.0, LOOK)
        });
        let (p0, s0) = (pitch_of(7.0, s), stroke_of(1.5, 7.0, s));
        let (x0, x1) = ((10.0 * s).round() as i32, (210.0 * s).round() as i32);
        let y = (60.0 * s) as i32;
        let r = runs(&bmp, y, x0, x1);
        // The first and the last may be cut by the rectangle's edge.
        let inner = &r[1..r.len() - 1];
        assert!(inner.len() > 5, "scale {s}");
        for w in inner.windows(2) {
            assert_eq!(w[1].0 - w[0].0, p0, "scale {s}: pitch");
        }
        assert!(inner.iter().all(|r| r.1 == s0), "scale {s}: stroke");
        // The share of ink is the stroke over the pitch, to within one pitch of the row.
        let ink: i32 = r.iter().map(|r| r.1).sum();
        let want = (x1 - x0) as f32 * s0 as f32 / p0 as f32;
        assert!((ink as f32 - want).abs() <= p0 as f32, "scale {s}: share");
    }
}

#[test]
fn a_rising_hatch_goes_up_to_the_right_and_a_falling_one_down() {
    let r = Rect::new(0.0, 0.0, 60.0, 60.0);
    for rising in [true, false] {
        let bmp = page(60, 60, 1.0, |p| p.hatch(r, 0.0, LOOK.rising(rising)));
        // One stripe's pixels in two rows: they are one pixel apart, the way it leans.
        let a = runs(&bmp, 20, 0, 60)[2].0;
        let b = runs(&bmp, 21, 0, 60);
        let step = if rising { -1 } else { 1 };
        assert!(b.iter().any(|r| r.0 == a + step), "rising {rising}");
    }
}

#[test]
fn a_rectangle_that_grows_does_not_make_the_stripes_swim() {
    for s in SCALES {
        let small = Rect::new(10.0, 10.0, 80.0, 40.0);
        let big = Rect::new(10.0, 10.0, 117.0, 77.0);
        let a = page(320, 240, s, |p| p.hatch(small, 0.0, LOOK));
        let b = page(320, 240, s, |p| p.hatch(big, 0.0, LOOK));
        let (x0, y0, x1, y1) = {
            let mut bmp = Bitmap::new(1, 1);
            let mut g = Gfx::new();
            Painter::new(&mut bmp, &mut g, s).dev_rect(small)
        };
        for y in y0..y1 {
            for x in x0..x1 {
                assert_eq!(at(&a, x, y), at(&b, x, y), "scale {s} at {x},{y}");
            }
        }
    }
}

#[test]
fn two_touching_hatches_are_one_hatch_pixel_for_pixel() {
    for s in SCALES {
        let (a, b) = (
            Rect::new(10.0, 10.0, 50.0, 30.0),
            Rect::new(60.0, 10.0, 41.0, 30.0),
        );
        let whole = Rect::new(10.0, 10.0, 91.0, 30.0);
        let two = page(240, 100, s, |p| {
            p.hatch(a, 0.0, LOOK);
            p.hatch(b, 0.0, LOOK);
        });
        let one = page(240, 100, s, |p| p.hatch(whole, 0.0, LOOK));
        assert_eq!(two.pixels, one.pixels, "scale {s}");
    }
}

#[test]
fn an_offset_carries_the_pattern_along_pixel_for_pixel() {
    for s in SCALES {
        let r = Rect::new(10.0, 10.0, 60.0, 30.0);
        let (dx, dy) = ((3.3 * s).round() as i32, (1.7 * s).round() as i32);
        let placed = page(200, 160, s, |p| p.hatch(r, 6.0, LOOK));
        let slid = page(200, 160, s, |p| {
            p.offset(3.3, 1.7);
            p.hatch(r, 6.0, LOOK);
        });
        let w = (60.0 * s).ceil() as i32 + 4;
        let h = (30.0 * s).ceil() as i32 + 4;
        let (ox, oy) = ((10.0 * s) as i32 - 2, (10.0 * s) as i32 - 2);
        for y in oy..oy + h {
            for x in ox..ox + w {
                assert_eq!(at(&placed, x, y), at(&slid, x + dx, y + dy), "scale {s}");
            }
        }
    }
}

#[test]
fn a_hatch_under_a_clip_writes_only_inside_the_clip() {
    let bmp = page(100, 80, 1.5, |p| {
        p.clip(Rect::new(20.0, 15.0, 30.0, 20.0));
        p.hatch(Rect::new(0.0, 0.0, 100.0, 80.0), 8.0, LOOK);
    });
    let (x0, y0, x1, y1) = (30, 23, 75, 53);
    let mut inside = 0;
    for y in 0..bmp.height as i32 {
        for x in 0..bmp.width as i32 {
            let on = at(&bmp, x, y) != WHITE;
            if on {
                assert!(x >= x0 && x < x1 && y >= y0 && y < y1, "ink at {x},{y}");
                inside += 1;
            }
        }
    }
    assert!(inside > 50);
}

#[test]
fn the_pixels_outside_a_rounded_corner_are_not_touched_and_the_rest_is_hatched() {
    let r = Rect::new(4.0, 4.0, 40.0, 40.0);
    let bmp = page(48, 48, 1.0, |p| {
        p.hatch(r, 8.0, LOOK.pitch(2.0).stroke(1.2))
    });
    for (x, y) in [(4, 4), (43, 4), (4, 43), (43, 43), (5, 4), (4, 5)] {
        assert_eq!(at(&bmp, x, y), WHITE, "corner pixel {x},{y}");
    }
    // The same stripes without the radius reach those pixels, so the corner did the cutting.
    let square = page(48, 48, 1.0, |p| {
        p.hatch(r, 0.0, LOOK.pitch(2.0).stroke(1.2))
    });
    assert!(count(&square) > count(&bmp));
    // Away from the corners, the two draw the same.
    for y in 12..36 {
        for x in 12..36 {
            assert_eq!(at(&bmp, x, y), at(&square, x, y));
        }
    }
    // A half-covered corner pixel is blended, not all or nothing.
    let soft = (0..48)
        .flat_map(|y| (0..12).map(move |x| (x, y)))
        .any(|(x, y)| ![WHITE, BLACK].contains(&at(&bmp, x, y)));
    assert!(soft);
}

#[test]
fn a_translucent_hatch_blends_over_what_is_under_it() {
    let bmp = page(40, 40, 1.0, |p| {
        p.rbox(Rect::new(0.0, 0.0, 40.0, 40.0), 0.0, [200, 200, 200]);
        p.hatch(Rect::new(0.0, 0.0, 40.0, 40.0), 0.0, LOOK.alpha(0.5));
    });
    let tones: std::collections::BTreeSet<u8> = (0..40).flat_map(|x| [at(&bmp, x, 3)[0]]).collect();
    assert_eq!(tones.len(), 2);
    assert!(tones.contains(&200) && tones.iter().any(|&t| (95..=105).contains(&t)));
}

#[test]
fn hatch_ink_is_the_text_colour_at_full_opacity_under_high_contrast_and_nothing_else_changes() {
    let h = Hatch::new([10, 20, 30])
        .alpha(0.27)
        .pitch(5.0)
        .stroke(2.0)
        .rising(false);
    let a = hatch_ink(&HIGH_CONTRAST_DARK, false, h);
    assert_eq!((a.ink, a.alpha), (HIGH_CONTRAST_DARK.text, 1.0));
    assert_eq!((a.pitch, a.stroke, a.rising), (5.0, 2.0, false));
    let b = hatch_ink(&LIGHT, true, h);
    assert_eq!((b.ink, b.alpha), (LIGHT.text, 1.0));
    assert_eq!((b.pitch, b.stroke, b.rising), (5.0, 2.0, false));
    assert_eq!(hatch_ink(&LIGHT, false, h), h);
    assert_eq!(hatch_ink(&crate::theme::DARK, false, h), h);
}

#[test]
fn nonsense_numbers_in_a_hatch_draw_nothing_and_do_not_panic() {
    let r = Rect::new(2.0, 2.0, 30.0, 30.0);
    let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -1.0];
    for v in bad {
        let none = page(40, 40, 1.5, |p| {
            p.hatch(r, 4.0, LOOK.pitch(v));
            p.hatch(r, 4.0, LOOK.stroke(v));
            p.hatch(r, 4.0, LOOK.alpha(v));
        });
        assert_eq!(count(&none), 0, "{v}");
    }
    let none = page(40, 40, 1.0, |p| {
        p.hatch(Rect::new(2.0, 2.0, 0.0, 30.0), 0.0, LOOK);
        p.hatch(Rect::new(2.0, 2.0, 30.0, -4.0), 0.0, LOOK);
        p.hatch(Rect::new(f32::NAN, 2.0, 30.0, 30.0), 0.0, LOOK);
        p.hatch(Rect::new(2.0, 2.0, f32::INFINITY, 30.0), f32::NAN, LOOK);
        p.hatch(r, f32::NAN, LOOK);
    });
    assert_eq!(count(&none), 0);
    // A radius far too large, a huge pitch and an alpha above 1 are fine.
    let some = page(40, 40, 1.0, |p| {
        p.hatch(r, 1.0e9, LOOK.alpha(5.0));
        p.hatch(r, 0.0, LOOK.pitch(1.0e30));
        p.hatch(r, 0.0, LOOK.stroke(1.0e30));
    });
    assert!(count(&some) > 0);
}

// ---- dashed frames ---------------------------------------------------------------------

/// The dashed frame's centre line, walked clockwise from the top-left corner's end, as
/// device-px points: `(x, y)` every `step` px.
fn centre_line(x0: f32, y0: f32, x1: f32, y1: f32, rad: f32, step: f32) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    let q = std::f32::consts::FRAC_PI_2;
    // Each piece: a start and a function of the distance along it.
    let straight = |a: (f32, f32), b: (f32, f32), out: &mut Vec<(f32, f32)>| {
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        let n = (len / step).floor() as i32;
        for i in 0..n {
            let t = i as f32 * step / len;
            out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
        }
    };
    let arc = |c: (f32, f32), from: f32, out: &mut Vec<(f32, f32)>| {
        if rad > 0.0 {
            let n = (rad * q / step).ceil().max(1.0) as i32;
            for i in 0..n {
                let a = from + q * i as f32 / n as f32;
                out.push((c.0 + rad * a.cos(), c.1 + rad * a.sin()));
            }
        }
    };
    straight((x0 + rad, y0), (x1 - rad, y0), &mut out);
    arc((x1 - rad, y0 + rad), -q, &mut out);
    straight((x1, y0 + rad), (x1, y1 - rad), &mut out);
    arc((x1 - rad, y1 - rad), 0.0, &mut out);
    straight((x1 - rad, y1), (x0 + rad, y1), &mut out);
    arc((x0 + rad, y1 - rad), q, &mut out);
    straight((x0, y1 - rad), (x0, y0 + rad), &mut out);
    arc((x0 + rad, y0 + rad), 2.0 * q, &mut out);
    out
}

/// The lengths of the runs of ink along a closed line sampled every `step` px, the run that
/// crosses the start joined: one length for each dash. A pixel counts by how dark it is, so the
/// length is exact to a fraction of a device px and not to the pixel a dash's end falls in.
fn dashes_along(bmp: &Bitmap, line: &[(f32, f32)], step: f32) -> Vec<f32> {
    let dark: Vec<f32> = line
        .iter()
        .map(|&(x, y)| (255 - at(bmp, x.floor() as i32, y.floor() as i32)[1]) as f32 / 255.0)
        .collect();
    let Some(first_off) = dark.iter().position(|&v| v < 0.02) else {
        return vec![line.len() as f32 * step];
    };
    let mut out = Vec::new();
    let mut len = 0.0;
    let mut on = false;
    for i in 0..dark.len() {
        let d = dark[(first_off + i) % dark.len()];
        if d >= 0.02 {
            len += d * step;
            on = true;
        } else if on {
            out.push(len);
            len = 0.0;
            on = false;
        }
    }
    if on {
        out.push(len);
    }
    out
}

/// Frame at logical `r`, with `radius`, 2 wide, dash 6, gap 6 and its measured dashes: the
/// bitmap, the number of dashes there should be, the fitted dash in device px.
fn dashed(s: f32, radius: f32) -> (Bitmap, usize, f32, Vec<f32>) {
    let r = Rect::new(8.0, 8.0, 120.0, 70.0);
    let bmp = page(320, 200, s, |p| {
        p.frame_dashed(r, radius, 2.0, 6.0, 6.0, BLACK)
    });
    let (x0, y0, x1, y1) = (
        (8.0 * s).round(),
        (8.0 * s).round(),
        (128.0 * s).round(),
        (78.0 * s).round(),
    );
    let w = (2.0 * s).round().max(1.0);
    let (cx0, cy0, cx1, cy1) = (x0 + w / 2.0, y0 + w / 2.0, x1 - w / 2.0, y1 - w / 2.0);
    let rad = (radius * s - w / 2.0).max(0.0);
    let length = 2.0 * ((cx1 - cx0) + (cy1 - cy0)) - (8.0 - 2.0 * std::f32::consts::PI) * rad;
    let pair = 12.0 * s;
    let n = (length / pair).round().max(1.0);
    let step = 0.25;
    let line = centre_line(cx0, cy0, cx1, cy1, rad, step);
    let found = dashes_along(&bmp, &line, step);
    (bmp, n as usize, 6.0 * s * length / (n * pair), found)
}

#[test]
fn a_dashed_frame_has_a_whole_number_of_even_dashes_at_every_scale() {
    for s in [1.0, 1.5, 2.0] {
        let (_, n, dash, found) = dashed(s, 0.0);
        assert_eq!(found.len(), n, "scale {s}: count");
        // A dash that turns a sharp corner reads up to half a stroke long: the samples just past
        // the corner lie inside the stroke body of the dash on the other edge. Every other dash
        // is exact, so the tolerance is the stroke's half width on top of the 1.5 px.
        let tol = 1.5 + (2.0_f32 * s).round().max(1.0) / 2.0;
        for d in &found {
            assert!(
                (d - dash).abs() <= tol,
                "scale {s}: a dash of {d}, wanted {dash}, all {found:?}"
            );
        }
    }
}

#[test]
fn a_rounded_dashed_frame_has_the_same_dash_count_as_its_fit() {
    for s in [1.0, 1.5, 2.0] {
        let (_, n, _, found) = dashed(s, 10.0);
        assert_eq!(found.len(), n, "scale {s}");
    }
}

#[test]
fn a_dashed_frame_stays_inside_its_rectangle_with_sharp_long_edges() {
    for s in [1.0, 1.5, 2.0] {
        let (bmp, ..) = dashed(s, 0.0);
        let (x0, y0, x1, y1) = (
            (8.0 * s).round() as i32,
            (8.0 * s).round() as i32,
            (128.0 * s).round() as i32,
            (78.0 * s).round() as i32,
        );
        let w = (2.0 * s).round().max(1.0) as i32;
        for y in 0..bmp.height as i32 {
            for x in 0..bmp.width as i32 {
                if at(&bmp, x, y) != WHITE {
                    assert!(
                        x >= x0 && x < x1 && y >= y0 && y < y1,
                        "scale {s}: ink at {x},{y}"
                    );
                }
            }
        }
        // Along the top, every column that has ink has it in all `w` rows, whole, and the row
        // above and the row under the stroke are bare: no soft edge.
        for x in x0 + w + 2..x1 - w - 2 {
            let col: Vec<Rgb> = (y0..y0 + w).map(|y| at(&bmp, x, y)).collect();
            assert!(col.iter().all(|&c| c == col[0]), "scale {s}: column {x}");
            assert_eq!(at(&bmp, x, y0 + w), WHITE);
        }
    }
}

#[test]
fn a_dashed_frame_with_no_gap_is_solid() {
    let r = Rect::new(4.0, 4.0, 40.0, 30.0);
    let solid = page(50, 40, 1.0, |p| {
        p.frame_dashed(r, 0.0, 2.0, 5.0, 0.0, BLACK)
    });
    for x in 4..44 {
        assert!(inked(&solid, x, 4) && inked(&solid, x, 5), "top at {x}");
        assert!(
            inked(&solid, x, 32) && inked(&solid, x, 33),
            "bottom at {x}"
        );
    }
    let negative = page(50, 40, 1.0, |p| {
        p.frame_dashed(r, 0.0, 2.0, 5.0, -3.0, BLACK)
    });
    assert_eq!(solid.pixels, negative.pixels);
}

#[test]
fn a_dash_and_gap_under_a_logical_px_are_still_dashed_at_scale_two() {
    let path = Path::new().move_to(2.0, 10.0).line_to(60.0, 10.0);
    let bmp = page(130, 24, 2.0, |p| {
        p.stroke_path_dashed(&path, 2.0, 0.75, 0.75, BLACK, 1.0)
    });
    // Along the line's middle row: dashes of 1.5 device px and gaps of 1.5.
    let row = runs(&bmp, 20, 4, 120);
    assert!(row.len() > 20, "{} runs", row.len());
}

#[test]
fn a_dashed_path_has_flat_ends_so_the_gaps_keep_their_length() {
    let path = Path::new().move_to(0.0, 10.0).line_to(80.0, 10.0);
    let bmp = page(80, 20, 1.0, |p| {
        p.stroke_path_dashed(&path, 4.0, 6.0, 6.0, BLACK, 1.0)
    });
    let r = runs(&bmp, 10, 0, 80);
    assert_eq!(r[0], (0, 6));
    assert_eq!(r[1], (12, 6));
    // The pixels past a dash's end are bare: a round cap would have rounded into the gap.
    assert!(!inked(&bmp, 6, 10) && !inked(&bmp, 11, 10));
    assert!(!inked(&bmp, 6, 8) && !inked(&bmp, 6, 11));
}

#[test]
fn nonsense_numbers_in_a_dashed_line_or_frame_draw_nothing_and_do_not_panic() {
    let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -2.0];
    let path = Path::new().move_to(2.0, 10.0).line_to(30.0, 10.0);
    let r = Rect::new(2.0, 2.0, 30.0, 20.0);
    for v in bad {
        let none = page(40, 30, 1.5, |p| {
            p.stroke_path_dashed(&path, v, 3.0, 3.0, BLACK, 1.0);
            p.stroke_path_dashed(&path, 2.0, v, 3.0, BLACK, 1.0);
            p.stroke_path_dashed(&path, 2.0, 3.0, 3.0, BLACK, v);
            p.frame_dashed(r, 3.0, v, 3.0, 3.0, BLACK);
            p.frame_dashed(r, 3.0, 2.0, v, 3.0, BLACK);
        });
        assert_eq!(count(&none), 0, "{v}");
    }
    for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let none = page(40, 30, 1.0, |p| {
            p.stroke_path_dashed(&path, 2.0, 3.0, v, BLACK, 1.0);
            p.frame_dashed(r, 3.0, 2.0, 3.0, v, BLACK);
        });
        assert_eq!(count(&none), 0, "{v}");
    }
    let none = page(40, 30, 1.0, |p| {
        p.frame_dashed(r, f32::NAN, 2.0, 3.0, 3.0, BLACK)
    });
    assert_eq!(count(&none), 0);
    let none = page(40, 30, 1.0, |p| {
        p.frame_dashed(Rect::new(2.0, 2.0, 0.0, 20.0), 3.0, 2.0, 3.0, 3.0, BLACK);
        p.frame_dashed(Rect::new(2.0, 2.0, 2.0, 2.0), 3.0, 2.0, 3.0, 3.0, BLACK);
        p.frame_dashed(
            Rect::new(f32::NAN, 2.0, 20.0, 20.0),
            3.0,
            2.0,
            3.0,
            3.0,
            BLACK,
        );
        p.frame_dashed(
            Rect::new(2.0, 2.0, f32::INFINITY, 20.0),
            3.0,
            2.0,
            3.0,
            3.0,
            BLACK,
        );
        p.stroke_path_dashed(&Path::new(), 2.0, 3.0, 3.0, BLACK, 1.0);
    });
    assert_eq!(count(&none), 0);
    // A radius far too large and a width wider than the rectangle do not panic.
    let _ = page(40, 30, 1.0, |p| {
        p.frame_dashed(r, 1.0e9, 2.0, 3.0, 3.0, BLACK);
        p.frame_dashed(r, 3.0, 1.0e9, 3.0, 3.0, BLACK);
    });
}
