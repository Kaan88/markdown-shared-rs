//! One scale for every shadow the toolkit draws.
//!
//! [`set_shadow_scale`] sets a number from 0 to 1 that multiplies the darkness of every shadow:
//! a menu's and a dropdown's, a dialog card's, the palette's card, a toast's, a tip's, a
//! flyout's and a popup's (all of them come down to [`Painter::shadow_with`] or
//! [`Painter::soft_shadow`], which read it), and the shadow of a client-drawn window
//! ([`crate::shadow`], when its tiles are next rendered). 1, the default, is the toolkit's own
//! shadows pixel for pixel, at whatever strength a caller draws them; 0 draws none; 0.5 is half
//! as dark: the total darkening a shadow causes is the scale times what the same shadow, at the
//! same strength, causes at the scale 1 (the shadow applications see), to within the rounding
//! of a level of 255, on a light page and on a dark one alike. How far a shadow reaches does not
//! change, so a popup's bounds do not depend on the scale.
//!
//! Why that holds: [`Painter::shadow_with`] at a strength `k` is ten very faint boxes, each at
//! `k` times a small alpha, and blending them one after another rounds each step to a whole
//! level, which loses most of a faint alpha unevenly. At the scale 1 it still blends them that
//! way, at the caller's `k`, so the toolkit's own shadows, every menu `Look` strength and every
//! application's screenshots do not move by a level. At any other scale it works out what the
//! ten blends at that `k` would leave of each pixel and moves the pixel the scale's share of the
//! way there, rounding once. The scale therefore does not multiply `k` (the ten blends at
//! `k` times the scale are not that share as dark); it scales the drawing that `k` gives.
//! [`Painter::soft_shadow`] and the window shadow's tiles already blend once per pixel, and so
//! scale evenly as they are.
//!
//! Why a process-wide setting, and not a field on the palette or a parameter: a [`Palette`]
//! (`crate::theme::Palette`) is built by literal by every application, so it cannot gain a field,
//! and the shadow drawing functions take no palette that carries settings (`Painter::shadow`
//! takes a `dark` flag). Threading a value through them would change signatures. The scale is a
//! user's taste for the whole window, like the theme, so one setting that the shadows read at
//! draw time reaches all of them, including those of widgets an application did not draw
//! itself. It is stored in an atomic, so any thread may set it and any thread's drawing sees it
//! on its next frame. It acts on top of the strength a [`crate::menu::Look`] or an
//! [`crate::appearance::Appearance`] already sets; it does not replace it.
//!
//! Deliberately not here: the shadow Windows draws round an undecorated window (the system's, it
//! cannot be scaled from here), a different scale per widget, and a redraw: the application
//! redraws after changing the scale, as after changing the theme.

use super::Painter;

/// The scale as the bits of an `f32`; 1.0 until set.
#[cfg(not(test))]
static SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);

#[cfg(test)]
thread_local! {
    // Tests run on threads of their own and one test's scale must not reach another's pixels,
    // so a test build keeps the scale per thread.
    static SCALE: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
}

/// Holds a scale to 0..=1; a number that is not finite is 1 (the toolkit's own).
fn held(k: f32) -> f32 {
    if k.is_finite() {
        k.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// Sets the scale of every shadow: 0 (none) to 1 (the toolkit's own, the default). A value
/// outside that range is held to it, and one that is not a number is taken as 1. The
/// application redraws afterwards; a window shadow drawn by the client takes it when it is next
/// rendered ([`crate::shadow::Shadow::restyle`]).
pub fn set_shadow_scale(k: f32) {
    let k = held(k);
    #[cfg(not(test))]
    SCALE.store(k.to_bits(), std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    SCALE.with(|s| s.set(k));
}

/// The scale [`set_shadow_scale`] set, 1 when it was not.
pub fn shadow_scale() -> f32 {
    #[cfg(not(test))]
    return f32::from_bits(SCALE.load(std::sync::atomic::Ordering::Relaxed));
    #[cfg(test)]
    SCALE.with(|s| s.get())
}

impl Painter<'_> {
    /// [`shadow_scale`], for the shadow functions beside it.
    pub(super) fn shadow_k() -> f32 {
        shadow_scale()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::{Gfx, Rect};
    use mdshared_text::Bitmap;

    fn drawn(f: impl Fn(&mut Painter)) -> Vec<u8> {
        let mut bmp = Bitmap::new(160, 160);
        bmp.clear([200; 3]);
        let mut gfx = Gfx::new();
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            f(&mut p);
        }
        bmp.pixels.clone()
    }

    const BOX: Rect = Rect::new(50.0, 50.0, 60.0, 60.0);

    #[test]
    fn the_scale_is_one_until_it_is_set_and_is_held_to_zero_and_one() {
        assert_eq!(shadow_scale(), 1.0);
        set_shadow_scale(0.25);
        assert_eq!(shadow_scale(), 0.25);
        set_shadow_scale(7.0);
        assert_eq!(shadow_scale(), 1.0);
        set_shadow_scale(-3.0);
        assert_eq!(shadow_scale(), 0.0);
        set_shadow_scale(f32::NAN);
        assert_eq!(shadow_scale(), 1.0);
        set_shadow_scale(f32::NEG_INFINITY);
        assert_eq!(shadow_scale(), 1.0);
    }

    #[test]
    fn a_scale_of_one_draws_every_shadow_as_it_was_and_zero_draws_none() {
        let plain = drawn(|p| {
            p.shadow(BOX, 8.0, false);
            p.shadow_with(BOX, 8.0, true, 2.0);
            p.shadow_under_frame(BOX, 8.0, false, 1.0);
            p.soft_shadow(BOX, 8.0, &crate::gfx::Shade::POPUP, 1.0);
        });
        assert_ne!(plain, drawn(|_| {}), "the shadows show");
        set_shadow_scale(1.0);
        assert_eq!(
            plain,
            drawn(|p| {
                p.shadow(BOX, 8.0, false);
                p.shadow_with(BOX, 8.0, true, 2.0);
                p.shadow_under_frame(BOX, 8.0, false, 1.0);
                p.soft_shadow(BOX, 8.0, &crate::gfx::Shade::POPUP, 1.0);
            })
        );
        set_shadow_scale(0.0);
        assert_eq!(
            drawn(|p| {
                p.shadow(BOX, 8.0, false);
                p.shadow_with(BOX, 8.0, true, 2.0);
                p.shadow_under_frame(BOX, 8.0, false, 1.0);
                p.soft_shadow(BOX, 8.0, &crate::gfx::Shade::POPUP, 1.0);
            }),
            drawn(|_| {}),
            "no shadow at 0"
        );
    }

    // `shadow_with` at the scale a half is not `shadow_with` at strength a half: the strength
    // is the old ten blends at that strength (every caller's pixels), and the scale takes the
    // pixels of whatever strength halfway to the ground. The soft shadow, which blends once,
    // makes no such difference.
    #[test]
    fn a_soft_shadow_at_the_scale_a_half_is_as_dark_as_the_soft_shadow_at_strength_a_half() {
        set_shadow_scale(1.0);
        let soft_by_k = drawn(|p| p.soft_shadow(BOX, 8.0, &crate::gfx::Shade::POPUP, 0.5));
        set_shadow_scale(0.5);
        let soft = drawn(|p| p.soft_shadow(BOX, 8.0, &crate::gfx::Shade::POPUP, 1.0));
        assert_eq!(soft, soft_by_k);
    }

    /// A copy of `shadow_with` as it was before the exact path (PR #187; the code of 3059a83^1):
    /// ten blends at the strength times the scale, every strength. At the scale 1 it is what
    /// every caller drew at its own strength, and what `shadow_with` must still draw.
    fn old_shadow_with(p: &mut Painter, r: Rect, radius: f32, dark: bool, k: f32) {
        if k.is_nan() || k <= 0.0 {
            return;
        }
        let base: f32 = if dark { 0.024 } else { 0.010 };
        let strength = base * k.min(4.0) * Painter::shadow_k();
        if strength <= 0.0 {
            return;
        }
        for i in (1..=10).rev() {
            let d = i as f32 * 1.4;
            let rr = Rect::new(r.x - d, r.y - d + 3.0, r.w + 2.0 * d, r.h + 2.0 * d);
            p.rbox_a(rr, radius + d, [0, 0, 0], strength);
        }
    }

    /// `f` drawn over a flat ground of `ground`, on a bitmap of 300 x 300, at `scale`.
    fn on(ground: u8, scale: f32, f: impl Fn(&mut Painter)) -> Bitmap {
        let mut bmp = Bitmap::new(300, 300);
        bmp.clear([ground; 3]);
        let mut gfx = Gfx::new();
        f(&mut Painter::new(&mut bmp, &mut gfx, scale));
        bmp
    }

    /// The sum of every colour channel's drop below `ground`.
    fn darkening(bmp: &Bitmap, ground: u8) -> f64 {
        bmp.pixels
            .chunks(4)
            .map(|c| c[..3].iter().map(|&v| f64::from(ground - v)).sum::<f64>())
            .sum()
    }

    const BIG: Rect = Rect::new(100.0, 100.0, 100.0, 80.0);

    #[test]
    fn at_a_strength_of_exactly_one_the_shadow_is_the_old_ten_blends_pixel_for_pixel() {
        for scale in [1.0, 1.5] {
            for dark in [false, true] {
                for radius in [0.0, 8.0, 40.0, f32::NAN] {
                    for clip in [None, Some(Rect::new(90.0, 95.0, 70.0, 60.0))] {
                        let new = on(200, scale, |p| {
                            p.offset(2.3, -1.7);
                            if let Some(c) = clip {
                                p.clip(c);
                            }
                            p.shadow_with(BIG, radius, dark, 1.0);
                        });
                        let old = on(200, scale, |p| {
                            p.offset(2.3, -1.7);
                            if let Some(c) = clip {
                                p.clip(c);
                            }
                            old_shadow_with(p, BIG, radius, dark, 1.0);
                        });
                        assert_eq!(new.pixels, old.pixels, "{scale} {dark} {radius}");
                        assert_ne!(new.pixels, on(200, scale, |_| {}).pixels);
                    }
                }
            }
        }
    }

    #[test]
    fn the_blend_toward_the_old_shadow_at_its_strength_is_that_shadow_pixel_for_pixel_when_whole() {
        for scale in [1.0, 1.5] {
            for dark in [false, true] {
                for radius in [0.0, 8.0, 40.0] {
                    for clip in [None, Some(Rect::new(90.0, 95.0, 70.0, 60.0))] {
                        for k in KS {
                            let base: f32 = if dark { 0.024 } else { 0.010 };
                            let draw = |p: &mut Painter, old: bool| {
                                p.offset(2.3, -1.7);
                                if let Some(c) = clip {
                                    p.clip(c);
                                }
                                if old {
                                    old_shadow_with(p, BIG, radius, dark, k);
                                } else {
                                    p.shadow_toward(BIG, radius, base * k, 1.0);
                                }
                            };
                            let sim = on(200, scale, |p| draw(p, false));
                            let old = on(200, scale, |p| draw(p, true));
                            assert!(
                                sim.pixels == old.pixels,
                                "{scale} {dark} {radius} {clip:?} {k}: {} pixels differ",
                                differ(&sim, &old)
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_shadow_at_a_scale_is_that_share_of_the_shadow_at_its_strength_on_light_and_dark_grounds() {
        for (ground, dark) in [(0xf3, false), (0x20, true)] {
            for k in [0.5f32, 1.0, 2.0] {
                set_shadow_scale(1.0);
                // The shadow at this strength as every caller had it: the old ten blends.
                let full = darkening(
                    &on(ground, 1.0, |p| old_shadow_with(p, BIG, 8.0, dark, k)),
                    ground,
                );
                assert!(full > 1000.0);
                for s in [0.7f32, 0.5, 0.25] {
                    set_shadow_scale(s);
                    let d = darkening(
                        &on(ground, 1.0, |p| p.shadow_with(BIG, 8.0, dark, k)),
                        ground,
                    );
                    let old = darkening(
                        &on(ground, 1.0, |p| old_shadow_with(p, BIG, 8.0, dark, k)),
                        ground,
                    );
                    println!(
                        "ground {ground:#x} k {k} scale {s}: now {:.1}% before {:.1}% \
                         of the shadow at k",
                        100.0 * d / full,
                        100.0 * old / full
                    );
                    let want = f64::from(s) * full;
                    // 3% of the target, and at 0.25 within 5 points of the shadow at scale 1:
                    // on a dark ground the shadow darkens a pixel by a level or two, a quarter
                    // of that rounds to no level at all, so a little of the faint edge is lost.
                    let tol = if s >= 0.5 { 0.03 * want } else { 0.05 * full };
                    assert!(
                        (d - want).abs() <= tol,
                        "ground {ground:#x} k {k} scale {s}: {d} against {want}"
                    );
                }
            }
        }
        set_shadow_scale(1.0);
    }

    #[test]
    fn above_one_the_shadow_goes_on_darkening_and_never_wraps() {
        for s in [1.0f32, 0.5] {
            for (ground, dark) in [(0xf3, false), (0x20, true), (0x00, true)] {
                set_shadow_scale(s);
                let at = |k: f32| {
                    darkening(
                        &on(ground, 1.0, |p| p.shadow_with(BIG, 8.0, dark, k)),
                        ground,
                    )
                };
                println!(
                    "scale {s} k 1/2/4 on {ground:#x}: {} {} {}",
                    at(1.0),
                    at(2.0),
                    at(4.0)
                );
                assert!(at(1.0) <= at(2.0) && at(2.0) <= at(4.0));
            }
        }
        set_shadow_scale(1.0);
    }

    #[test]
    fn the_soft_shadow_and_the_window_shadow_tiles_darken_in_proportion_to_the_scale() {
        for (ground, k) in [(0xf3u8, 0.45f32), (0x80, 1.0), (0x20, 1.0)] {
            set_shadow_scale(1.0);
            let full = darkening(
                &on(ground, 1.0, |p| {
                    p.soft_shadow(BIG, 8.0, &crate::gfx::Shade::POPUP, k)
                }),
                ground,
            );
            for s in [0.7f32, 0.5, 0.25] {
                set_shadow_scale(s);
                let d = darkening(
                    &on(ground, 1.0, |p| {
                        p.soft_shadow(BIG, 8.0, &crate::gfx::Shade::POPUP, k)
                    }),
                    ground,
                );
                println!(
                    "soft ground {ground:#x} scale {s}: {:.1}%",
                    100.0 * d / full
                );
                let want = f64::from(s) * full;
                let tol = if ground < 0x40 { 0.07 } else { 0.03 };
                assert!(
                    (d - want).abs() <= tol * full,
                    "soft {ground:#x} {s}: {d} {want}"
                );
            }
        }
        let alpha_sum = |active| -> f64 {
            crate::shadow::render(1.0, active)
                .tiles
                .iter()
                .map(|t| t.2.chunks(4).map(|c| f64::from(c[3])).sum::<f64>())
                .sum()
        };
        for active in [true, false] {
            set_shadow_scale(1.0);
            let full = alpha_sum(active);
            for s in [0.7f32, 0.5, 0.25] {
                set_shadow_scale(s);
                let d = alpha_sum(active);
                println!("tiles active {active} scale {s}: {:.1}%", 100.0 * d / full);
                let want = f64::from(s) * full;
                assert!(
                    (d - want).abs() <= 0.03 * full,
                    "tiles {active} {s}: {d} {want}"
                );
            }
        }
        set_shadow_scale(1.0);
    }

    #[test]
    fn at_every_scale_the_shadow_reaches_as_far_and_stays_in_the_clip_and_scale_zero_draws_nothing()
    {
        let touched = |b: &Bitmap, g: u8| -> (usize, usize, usize, usize) {
            let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
            for (i, c) in b.pixels.chunks(4).enumerate() {
                if c[0] != g {
                    let (x, y) = (i % 300, i / 300);
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                }
            }
            (x0, y0, x1, y1)
        };
        for scale in [1.0f32, 1.5] {
            set_shadow_scale(1.0);
            let full = touched(&on(120, scale, |p| p.shadow(BIG, 8.0, true)), 120);
            for s in [0.9f32, 0.7, 0.5] {
                set_shadow_scale(s);
                let b = on(120, scale, |p| p.shadow(BIG, 8.0, true));
                let t = touched(&b, 120);
                assert!(t.0 >= full.0 && t.1 >= full.1 && t.2 <= full.2 && t.3 <= full.3);
                assert!(
                    t.0 <= full.0 + 2
                        && t.1 <= full.1 + 2
                        && t.2 + 2 >= full.2
                        && t.3 + 2 >= full.3
                );
                let clipped = on(120, scale, |p| {
                    p.clip(Rect::new(110.0, 110.0, 40.0, 30.0));
                    p.shadow(BIG, 8.0, true);
                });
                let inside = |i: usize| {
                    let (x, y) = (i % 300, i / 300);
                    let (a, b) = ((110.0 * scale) as usize, (110.0 * scale) as usize);
                    x >= a
                        && y >= b
                        && x < a + (40.0 * scale) as usize
                        && y < b + (30.0 * scale) as usize
                };
                for (i, c) in clipped.pixels.chunks(4).enumerate() {
                    assert!(inside(i) || c[0] == 120, "pixel {i} outside the clip");
                }
            }
            set_shadow_scale(0.0);
            assert_eq!(
                on(120, scale, |p| p.shadow(BIG, 8.0, true)).pixels,
                on(120, scale, |_| {}).pixels
            );
        }
        set_shadow_scale(1.0);
    }

    #[test]
    fn nonsense_does_not_panic_in_the_exact_path() {
        set_shadow_scale(0.6);
        let nan = f32::NAN;
        let inf = f32::INFINITY;
        for r in [
            Rect::new(nan, 5.0, 10.0, 10.0),
            Rect::new(5.0, 5.0, inf, 10.0),
            Rect::new(5.0, 5.0, -10.0, 10.0),
            Rect::new(5.0, 5.0, 0.0, 0.0),
            Rect::new(-1e9, 5.0, 10.0, 10.0),
        ] {
            for radius in [nan, inf, -4.0, 0.0] {
                for k in [nan, inf, -1.0, 0.0, 0.5, 9.0] {
                    on(120, 1.5, |p| p.shadow_with(r, radius, true, k));
                }
            }
        }
        set_shadow_scale(1.0);
    }

    #[test]
    fn a_lower_scale_never_draws_a_darker_pixel_and_never_reaches_further() {
        let at = |k: f32| {
            set_shadow_scale(k);
            drawn(|p| p.shadow(BOX, 8.0, true))
        };
        let (full, mid, low) = (at(1.0), at(0.5), at(0.2));
        let touched = |v: &[u8]| v.chunks(4).filter(|c| c[0] != 200).count();
        assert!(touched(&mid) <= touched(&full) && touched(&low) <= touched(&mid));
        assert!(
            full.iter().zip(&mid).all(|(a, b)| b >= a) && mid.iter().zip(&low).all(|(a, b)| b >= a),
            "a pixel is lighter or equal as the scale falls"
        );
        set_shadow_scale(1.0);
    }

    /// Strengths a caller may pass (a menu `Look`, `shadow_with` itself), on both sides of 1.
    const KS: [f32; 7] = [0.25, 0.5, 0.7, 1.0, 1.5, 2.0, 4.0];

    /// How many pixels of `a` and `b` differ.
    fn differ(a: &Bitmap, b: &Bitmap) -> usize {
        a.pixels
            .chunks(4)
            .zip(b.pixels.chunks(4))
            .filter(|(x, y)| x != y)
            .count()
    }

    #[test]
    fn at_scale_one_the_shadow_at_any_strength_is_the_old_ten_blends_at_that_strength() {
        set_shadow_scale(1.0);
        for scale in [1.0, 1.5] {
            for (ground, dark) in [(0xf3, false), (0x20, true), (0xf3, true), (0x20, false)] {
                for radius in [0.0, 8.0, 40.0] {
                    for clip in [None, Some(Rect::new(90.0, 95.0, 70.0, 60.0))] {
                        for k in KS {
                            let draw = |p: &mut Painter, old: bool| {
                                p.offset(2.3, -1.7);
                                if let Some(c) = clip {
                                    p.clip(c);
                                }
                                if old {
                                    old_shadow_with(p, BIG, radius, dark, k);
                                } else {
                                    p.shadow_with(BIG, radius, dark, k);
                                }
                            };
                            let new = on(ground, scale, |p| draw(p, false));
                            let old = on(ground, scale, |p| draw(p, true));
                            assert!(
                                new.pixels == old.pixels,
                                "scale {scale} ground {ground:#x} dark {dark} radius {radius} \
                                 clip {clip:?} k {k}: {} pixels differ",
                                differ(&new, &old)
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_channel_at_32_under_all_ten_light_boxes_at_strength_two_ends_at_22_and_halfway_at_half_scale()
     {
        // Worked by hand: at strength 2 a light box blends at 0.02, 5/256, so each of the ten
        // blends keeps 251/256 of the channel, shifted down: 32 31 30 29 28 27 26 25 24 23 22.
        let at = |s: f32| {
            set_shadow_scale(s);
            let b = on(32, 1.0, |p| p.shadow_with(BIG, 8.0, false, 2.0));
            b.pixels[(140 * 300 + 150) * 4]
        };
        assert_eq!(at(1.0), 22);
        // Half the scale: halfway from the ground to that, 32 - 5.
        assert_eq!(at(0.5), 27);
        set_shadow_scale(1.0);
    }

    #[test]
    fn infinite_or_huge_geometry_under_an_offset_does_not_overflow_device_pixels() {
        // Run in a debug build, where an i32 that overflows panics.
        let (nan, inf) = (f32::NAN, f32::INFINITY);
        for s in [0.6f32, 0.1] {
            set_shadow_scale(s);
            for r in [
                Rect::new(5.0, 5.0, inf, 10.0),
                Rect::new(5.0, 5.0, 10.0, inf),
                Rect::new(-inf, 5.0, 10.0, 10.0),
                Rect::new(5.0, nan, 10.0, 10.0),
                Rect::new(1e10, 5.0, 10.0, 10.0),
                Rect::new(-1e10, -1e10, 10.0, 10.0),
                Rect::new(5.0, 5.0, 1e10, 1e10),
                Rect::new(f32::MAX, 5.0, f32::MAX, 10.0),
            ] {
                for (dx, dy) in [(60.0, 40.0), (-60.0, -40.0)] {
                    for k in [0.5, 1.0, 3.0] {
                        on(120, 1.5, |p| {
                            p.offset(dx, dy);
                            p.shadow_with(r, 8.0, true, k);
                        });
                    }
                }
            }
        }
        set_shadow_scale(1.0);
    }
}
