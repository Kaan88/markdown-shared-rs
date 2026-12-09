//! Tests for [`super::draw_bipolar`], [`super::draw_bipolar_animated`] and
//! [`super::draw_track`], and for [`super::draw`], which must stay as it was: the fill from the
//! middle shares its drawing with it, so `draw` is held to a copy of the code it had before.
//!
//! The sheet: `cargo test -p mdshared-ui bipolar_slider_sheet -- --ignored` writes
//! `target/specimen/slider-bipolar.png` and `slider-bipolar-150.png`.

use super::*;
use crate::anim::{Clock, ManualClock};
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

/// A slider's rectangle: the thumb's middle travels from x 29 to 211, the track's middle is at
/// x 120, and the track runs along rows 48 to 51.
const R: Rect = Rect::new(20.0, 40.0, 200.0, 20.0);
/// An upright slider's rectangle: the thumb's middle travels from y 86 to 14, the middle at 50.
const TALL: Rect = Rect::new(110.0, 5.0, 20.0, 90.0);

fn at(bmp: &Bitmap, x: f32, y: f32) -> [u8; 3] {
    let o = (y as usize * bmp.width as usize + x as usize) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

fn shot_at(scale: f32, pal: &Palette, draw: impl FnOnce(&mut Painter<'_>)) -> Bitmap {
    let mut bmp = Bitmap::new((240.0 * scale) as u32, (100.0 * scale) as u32);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, 240.0, 100.0), pal.pane);
        draw(&mut p);
    }
    bmp
}

fn shot(pal: &Palette, draw: impl FnOnce(&mut Painter<'_>)) -> Bitmap {
    shot_at(1.0, pal, draw)
}

fn quiet(pal: &Palette) -> Rgb {
    mix(pal.line, pal.text, 0.18)
}

/// `paint` as it was before the fill from the middle, copied word for word: what [`draw`] drew.
fn old_paint(p: &mut Painter, pal: &Palette, r: Rect, s: &Slider, look: &Look, at: f32, dot: f32) {
    let quiet = mix(pal.line, pal.text, 0.18);
    let ink = if look.disabled { pal.faint } else { pal.accent };
    p.rbox(track_piece(s, r, 0.0, 1.0), TRACK / 2.0, quiet);
    if let Some((from, to)) = look.buffered {
        let (from, to) = (s.fraction_of(from), s.fraction_of(to));
        if to > from {
            let loaded = mix(quiet, pal.text, 0.35);
            p.rbox(track_piece(s, r, from, to), TRACK / 2.0, loaded);
        }
    }
    if at > 0.0 {
        p.rbox(track_piece(s, r, 0.0, at), TRACK / 2.0, ink);
    }
    let along = s.along(r, at);
    let (cx, cy) = match s.axis {
        Axis::Horizontal => (along, r.cy()),
        Axis::Vertical => (r.cx(), along),
    };
    if look.focused && !look.disabled {
        p.ring(cx, cy, THUMB / 2.0 + 2.5, 1.5, pal.accent, 1.0);
    }
    let thumb = Rect::new(cx - THUMB / 2.0, cy - THUMB / 2.0, THUMB, THUMB);
    p.frame(thumb, THUMB / 2.0, pal.popup, mix(pal.line, pal.text, 0.25));
    p.ring(cx, cy, dot / 2.0, dot, ink, 1.0);
}

/// The looks a slider is drawn in: at rest, under the pointer, in hand, focused, disabled, and
/// a seek bar's loaded part.
fn looks() -> [Look; 6] {
    let hot = Look {
        hot: true,
        ..Look::default()
    };
    [
        Look::default(),
        hot,
        Look {
            pressed: true,
            ..hot
        },
        Look {
            focused: true,
            ..Look::default()
        },
        Look {
            disabled: true,
            focused: true,
            ..Look::default()
        },
        Look {
            buffered: Some((10.0, 80.0)),
            ..Look::default()
        },
    ]
}

#[test]
fn draw_is_pixel_for_pixel_what_it_drew_before_the_fill_from_the_middle() {
    for scale in [1.0, 1.5] {
        for pal in [&LIGHT, &DARK] {
            for value in [0.0, 0.4, 35.0, 50.0, 99.0, 100.0] {
                for vertical in [false, true] {
                    let (s, r) = if vertical {
                        (Slider::new(0.0, 100.0, value).vertical(), TALL)
                    } else {
                        (Slider::new(0.0, 100.0, value), R)
                    };
                    for look in looks() {
                        let new = shot_at(scale, pal, |p| draw(p, pal, r, &s, look));
                        let old = shot_at(scale, pal, |p| {
                            old_paint(p, pal, r, &s, &look, s.fraction(), dot_for(&look))
                        });
                        assert!(
                            new.pixels == old.pixels,
                            "{value} at {scale}x, vertical {vertical}, {look:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn at_the_middle_the_fill_is_empty() {
    for pal in [&LIGHT, &DARK] {
        // The middle of the track, on a range about zero and on one from 0 to 1.
        for s in [
            Slider::new(-100.0, 100.0, 0.0),
            Slider::new(0.0, 1.0, 0.5),
            Slider::new(-12.0, 12.0, 0.0).step(0.5),
        ] {
            let bmp = shot(pal, |p| draw_bipolar(p, pal, R, &s, Look::default()));
            // The track left and right of the thumb (which covers 111 to 129) is quiet all along.
            for x in (28..=108).chain(132..=211) {
                assert_eq!(at(&bmp, x as f32, 50.0), quiet(pal), "x {x}, {s:?}");
            }
            // The thumb is drawn, its dot in the accent.
            assert_eq!(at(&bmp, 120.0, 50.0), pal.accent);
            assert_eq!(at(&bmp, 120.0, 43.0), pal.popup);
        }
        // A hair off the middle, as a glide may end, is still no fill.
        let near = Slider::new(0.0, 1000.0, 501.0);
        let bmp = shot(pal, |p| draw_bipolar(p, pal, R, &near, Look::default()));
        assert_eq!(at(&bmp, 108.0, 50.0), quiet(pal));
        assert_eq!(at(&bmp, 132.0, 50.0), quiet(pal));
    }
}

#[test]
fn the_fill_runs_from_the_middle_to_the_thumb_on_either_side() {
    for pal in [&LIGHT, &DARK] {
        let q = quiet(pal);
        // Left: the thumb's middle at 29 + 182 * 0.2 = 65.4, its disc from 56 to 75.
        let left = Slider::new(-100.0, 100.0, -60.0);
        let bmp = shot(pal, |p| draw_bipolar(p, pal, R, &left, Look::default()));
        for x in [78.0, 100.0, 118.0] {
            assert_eq!(at(&bmp, x, 50.0), pal.accent, "left, x {x}");
            assert_eq!(at(&bmp, x, 48.0), pal.accent, "left, x {x}: 4 px thick");
            assert_eq!(at(&bmp, x, 47.0), pal.pane, "left, x {x}: and no more");
        }
        for x in [30.0, 40.0, 52.0, 124.0, 160.0, 205.0] {
            assert_eq!(at(&bmp, x, 50.0), q, "left, x {x}");
        }
        // Right: the thumb's middle at 29 + 182 * 0.8 = 174.6, its disc from 165 to 184.
        let right = Slider::new(-100.0, 100.0, 60.0);
        let bmp = shot(pal, |p| draw_bipolar(p, pal, R, &right, Look::default()));
        for x in [122.0, 140.0, 162.0] {
            assert_eq!(at(&bmp, x, 50.0), pal.accent, "right, x {x}");
        }
        for x in [30.0, 60.0, 80.0, 116.0, 188.0, 205.0] {
            assert_eq!(at(&bmp, x, 50.0), q, "right, x {x}");
        }
        // The two are mirror images about the middle, give or take the pixel the grid puts
        // between them: as many columns of fill on one side as on the other.
        let lb = shot(pal, |p| draw_bipolar(p, pal, R, &left, Look::default()));
        let rb = shot(pal, |p| draw_bipolar(p, pal, R, &right, Look::default()));
        let count = |bmp: &Bitmap, disc: std::ops::Range<usize>| {
            (0..240)
                .filter(|&x| at(bmp, x as f32, 50.0) == pal.accent && !disc.contains(&x))
                .count()
        };
        let (l, r) = (count(&lb, 55..77), count(&rb, 164..186));
        assert!(l > 30 && l.abs_diff(r) <= 1, "{l} {r}");
    }
    // Upright: below the middle the fill is between the thumb and the middle, above it too.
    let down = Slider::new(-1.0, 1.0, -0.6).vertical();
    let bmp = shot(&LIGHT, |p| {
        draw_bipolar(p, &LIGHT, TALL, &down, Look::default())
    });
    assert_eq!(at(&bmp, 120.0, 60.0), LIGHT.accent);
    assert_eq!(at(&bmp, 120.0, 30.0), quiet(&LIGHT));
    let up = Slider::new(-1.0, 1.0, 0.6).vertical();
    let bmp = shot(&LIGHT, |p| {
        draw_bipolar(p, &LIGHT, TALL, &up, Look::default())
    });
    assert_eq!(at(&bmp, 120.0, 40.0), LIGHT.accent);
    assert_eq!(at(&bmp, 120.0, 70.0), quiet(&LIGHT));
}

#[test]
fn at_the_low_end_the_bipolar_slider_differs_from_draw_only_by_the_fill_left_of_the_middle() {
    for pal in [&LIGHT, &DARK] {
        for look in looks() {
            let s = Slider::new(0.0, 1.0, 0.0);
            let ours = shot(pal, |p| draw_bipolar(p, pal, R, &s, look));
            let theirs = shot(pal, |p| draw(p, pal, R, &s, look));
            let mut differ = Vec::new();
            for (i, (a, b)) in ours
                .pixels
                .chunks(4)
                .zip(theirs.pixels.chunks(4))
                .enumerate()
            {
                if a != b {
                    differ.push((i % 240, i / 240));
                }
            }
            assert!(!differ.is_empty(), "the fill from the middle is drawn");
            assert!(
                differ
                    .iter()
                    .all(|&(x, y)| x < 123 && (47..=52).contains(&y)),
                "only the track left of the middle differs: {look:?} {differ:?}"
            );
        }
    }
}

#[test]
fn a_disabled_bipolar_slider_is_faint_and_has_no_accent() {
    for pal in [&LIGHT, &DARK] {
        let s = Slider::new(-1.0, 1.0, 0.5);
        let off = Look {
            disabled: true,
            hot: true,
            focused: true,
            ..Look::default()
        };
        let bmp = shot(pal, |p| draw_bipolar(p, pal, R, &s, off));
        assert!(
            !bmp.pixels
                .chunks(4)
                .any(|c| [c[2], c[1], c[0]] == pal.accent)
        );
        assert_eq!(at(&bmp, 140.0, 50.0), pal.faint);
    }
}

#[test]
fn the_bare_track_is_draws_track_alone_with_no_fill_and_no_thumb() {
    for pal in [&LIGHT, &DARK] {
        for (s, r) in [
            (Slider::new(0.0, 1.0, 0.7), R),
            (Slider::new(0.0, 1.0, 0.7).vertical(), TALL),
        ] {
            let bare = shot(pal, |p| draw_track(p, pal, r, &s));
            // The same pixels as draw's track with the thumb at the low end and nothing filled,
            // everywhere but under that thumb.
            let low = {
                let mut l = s;
                l.set(0.0);
                l
            };
            let full = shot(pal, |p| draw(p, pal, r, &low, Look::default()));
            let thumb = low.thumb_rect(r);
            let mut compared = 0;
            for y in 0..100 {
                for x in 0..240 {
                    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                    let near_thumb = fx > thumb.x - 1.0
                        && fx < thumb.right() + 1.0
                        && fy > thumb.y - 1.0
                        && fy < thumb.bottom() + 1.0;
                    if !near_thumb {
                        assert_eq!(at(&bare, fx, fy), at(&full, fx, fy), "{x}, {y}");
                        compared += 1;
                    }
                }
            }
            assert!(compared > 20_000);
            // No thumb and no accent anywhere: only the pane and the quiet track (and the
            // blend of the two at its round ends).
            assert!(
                !bare
                    .pixels
                    .chunks(4)
                    .any(|c| [c[2], c[1], c[0]] == pal.accent)
            );
            assert!(
                !bare
                    .pixels
                    .chunks(4)
                    .any(|c| [c[2], c[1], c[0]] == pal.popup)
            );
        }
        assert_eq!(
            at(
                &shot(pal, |p| draw_track(p, pal, R, &Slider::new(0.0, 1.0, 0.5))),
                120.0,
                50.0
            ),
            quiet(pal),
            "where a thumb would be, the track"
        );
    }
}

#[test]
fn nonsense_rectangles_and_values_draw_without_panicking() {
    // An infinite rectangle is left out: the painter's `frame` (the thumb, as in `draw`)
    // overflows on it in a debug build, which is the painter's matter, not this drawing's.
    let odd = [
        Rect::new(0.0, 0.0, 0.0, 0.0),
        Rect::new(10.0, 10.0, -50.0, 5.0),
        Rect::new(f32::NAN, 0.0, 100.0, 20.0),
    ];
    let mut anim = Animator::new();
    for r in odd {
        for s in [
            Slider::new(f32::NAN, f32::NAN, f32::NAN),
            Slider::new(-1.0, 1.0, f32::INFINITY),
            Slider::new(5.0, 5.0, 5.0).vertical(),
        ] {
            shot(&LIGHT, |p| {
                draw_bipolar(p, &LIGHT, r, &s, Look::default());
                draw_bipolar_animated(p, &LIGHT, &mut anim, "odd", r, &s, Look::default());
                draw_track(p, &LIGHT, r, &s);
            });
        }
    }
}

/// A bipolar slider drawn through the animator, frame after frame.
struct Moving {
    clock: ManualClock,
    anim: Animator,
    gfx: Gfx,
}

impl Moving {
    fn new() -> Moving {
        Moving {
            clock: ManualClock::new(),
            anim: Animator::new(),
            gfx: Gfx::new(),
        }
    }

    fn frame(&mut self, ms: u64, s: &Slider, look: Look) -> (Bitmap, bool) {
        self.clock.advance_ms(ms);
        self.anim.begin_frame(self.clock.now());
        let mut bmp = Bitmap::new(240, 100);
        {
            let mut p = Painter::new(&mut bmp, &mut self.gfx, 1.0);
            p.fill(Rect::new(0.0, 0.0, 240.0, 100.0), LIGHT.pane);
            draw_bipolar_animated(&mut p, &LIGHT, &mut self.anim, "bal", R, s, look);
        }
        (bmp, self.anim.end_frame().is_some())
    }

    fn settle(&mut self, s: &Slider, look: Look) -> Bitmap {
        for _ in 0..100 {
            let (bmp, more) = self.frame(10, s, look);
            if !more {
                return bmp;
            }
        }
        panic!("the slider never comes to rest");
    }
}

/// The columns of row 50 in the accent outside the thumb's disc, which is popup-coloured on
/// row 43: the fill.
fn fill_columns(bmp: &Bitmap) -> Vec<usize> {
    let disc: Vec<usize> = (0..240)
        .filter(|&x| at(bmp, x as f32, 43.0) == LIGHT.popup)
        .collect();
    let (d0, d1) = (disc[0].saturating_sub(4), disc[disc.len() - 1] + 4);
    (0..240)
        .filter(|&x| at(bmp, x as f32, 50.0) == LIGHT.accent && !(d0..=d1).contains(&x))
        .collect()
}

#[test]
fn the_animated_bipolar_slider_at_rest_is_the_plain_one_and_glides_between() {
    let mut m = Moving::new();
    let mut s = Slider::new(-1.0, 1.0, 0.0);
    let first = m.settle(&s, Look::default());
    let plain = shot(&LIGHT, |p| draw_bipolar(p, &LIGHT, R, &s, Look::default()));
    assert!(first.pixels == plain.pixels, "first seen, it is at rest");
    assert!(fill_columns(&first).is_empty());

    // Set to the right end: on the way the fill grows from the middle, and at rest it is the
    // plain drawing of the new value.
    s.set(1.0);
    let (_, more) = m.frame(16, &s, Look::default());
    assert!(more);
    let (mid, _) = m.frame(40, &s, Look::default());
    let partway = fill_columns(&mid);
    assert!(!partway.is_empty(), "part of the way, some fill");
    assert!(partway[0] >= 118, "it starts at the middle: {partway:?}");
    let rest = m.settle(&s, Look::default());
    let plain = shot(&LIGHT, |p| draw_bipolar(p, &LIGHT, R, &s, Look::default()));
    assert!(rest.pixels == plain.pixels, "at rest, the plain drawing");
    assert!(fill_columns(&rest).len() > partway.len());

    // In hand the thumb is under the pointer at once.
    let held = Look {
        pressed: true,
        hot: true,
        ..Look::default()
    };
    s.set(-1.0);
    let (bmp, _) = m.frame(16, &s, held);
    let fill = fill_columns(&bmp);
    assert!(
        fill.iter().all(|&x| x < 122),
        "in hand, the fill is left of the middle at once: {fill:?}"
    );
}

/// The sheet a person looks at: bipolar sliders from the low end to the high end, in their
/// states, a bare track above a slider of the same width, and upright ones, light and dark, at
/// two scales. Beside each bipolar one, the plain slider at the same value.
/// `cargo test -p mdshared-ui bipolar_slider_sheet -- --ignored`, then open
/// target/specimen/slider-bipolar.png and slider-bipolar-150.png.
#[test]
#[ignore]
fn bipolar_slider_sheet() {
    let h = 260.0;
    for (scale, file) in [(1.0, "slider-bipolar.png"), (1.5, "slider-bipolar-150.png")] {
        let mut bmp = Bitmap::new((560.0 * scale) as u32, (2.0 * h * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (half, pal) in [&LIGHT, &DARK].into_iter().enumerate() {
            let oy = half as f32 * h;
            p.fill(Rect::new(0.0, oy, 560.0, h), pal.pane);
            let o = p.offset(0.0, oy);
            let row = |k: usize, x: f32| Rect::new(x, 10.0 + 26.0 * k as f32, 220.0, 20.0);
            // Rows 0 to 4: bipolar at -1, -0.5, 0, 0.5, 1 on the left, the plain slider at the
            // same value on the right.
            for (k, v) in [-1.0, -0.5, 0.0, 0.5, 1.0].into_iter().enumerate() {
                let s = Slider::new(-1.0, 1.0, v);
                draw_bipolar(&mut p, pal, row(k, 20.0), &s, Look::default());
                draw(&mut p, pal, row(k, 300.0), &s, Look::default());
            }
            // Rows 5 to 8 on the left: a bipolar slider at -0.3 under the pointer, in hand,
            // focused and disabled.
            let s = Slider::new(-1.0, 1.0, -0.3);
            for (k, look) in looks()[1..5].iter().enumerate() {
                draw_bipolar(&mut p, pal, row(5 + k, 20.0), &s, *look);
            }
            // Rows 5 and 6 on the right: a value not known, the bare track, and under it the
            // slider it becomes.
            draw_track(&mut p, pal, row(5, 300.0), &s);
            draw_bipolar(&mut p, pal, row(6, 300.0), &s, Look::default());
            // Upright, from -12 to 12 in steps of 6, and a bare upright track.
            let v = Slider::new(-12.0, 12.0, 0.0).step(0.5).vertical();
            for k in 0..5 {
                let tall = Rect::new(300.0 + 34.0 * k as f32, 182.0, 20.0, 72.0);
                let mut one = v;
                one.set(-12.0 + 6.0 * k as f32);
                draw_bipolar(&mut p, pal, tall, &one, Look::default());
            }
            draw_track(&mut p, pal, Rect::new(480.0, 182.0, 20.0, 72.0), &v);
            p.restore_offset(o);
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
        std::fs::create_dir_all(&out).unwrap();
        bmp.write_png(&out.join(file)).unwrap();
    }
}
