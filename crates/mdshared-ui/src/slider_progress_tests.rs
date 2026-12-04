//! Tests for [`super::draw_progress_with`] and [`super::ProgressLook`], and for
//! [`super::draw_progress`], which must stay as it was: pixels only, no text, so nothing
//! depends on a font's widths.
//!
//! The sheet: `cargo test -p mdshared-ui progress_sheet -- --ignored` writes
//! `target/specimen/tk8-meter-100.png`, `-125.png` and `-150.png`.

// An application builds the look as default plus assignments (the struct is non_exhaustive),
// so the tests do too.
#![allow(clippy::field_reassign_with_default)]

use super::*;
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT, selected};
use mdshared_text::Bitmap;

/// A distinct track colour and fill colour, so no blend or default can be mistaken for them.
const TRACK: Rgb = [10, 200, 10];
const FILL: Rgb = [200, 10, 10];

/// A bitmap of `w` x `h` logical px at `scale`, painted `bg`, with `draw` run on its painter.
fn shot_at(bg: Rgb, scale: f32, (w, h): (f32, f32), draw: impl FnOnce(&mut Painter<'_>)) -> Bitmap {
    let mut bmp = Bitmap::new((w * scale).ceil() as u32, (h * scale).ceil() as u32);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, w, h), bg);
        draw(&mut p);
    }
    bmp
}

/// The pixel at device column `x`, row `y`.
fn dev(bmp: &Bitmap, x: i32, y: i32) -> Rgb {
    let o = (y as usize * bmp.width as usize + x as usize) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

/// The rows of device column `x` that are not `bg`, with their colours.
fn column(bmp: &Bitmap, x: i32, bg: Rgb) -> Vec<(i32, Rgb)> {
    (0..bmp.height as i32)
        .map(|y| (y, dev(bmp, x, y)))
        .filter(|&(_, c)| c != bg)
        .collect()
}

/// How many pixels of device row `y` are `c`.
fn count_in_row(bmp: &Bitmap, y: i32, c: Rgb) -> usize {
    (0..bmp.width as i32)
        .filter(|&x| dev(bmp, x, y) == c)
        .count()
}

/// How many pixels of the whole bitmap are `c`.
fn count(bmp: &Bitmap, c: Rgb) -> usize {
    (0..bmp.height as i32)
        .map(|y| count_in_row(bmp, y, c))
        .sum()
}

/// `draw_progress` as it was before `draw_progress_with` existed, kept verbatim.
fn frozen_draw_progress(p: &mut Painter, pal: &Palette, r: Rect, fraction: f32) {
    let radius = r.h / 2.0;
    p.rbox(r, radius, mix(pal.line, pal.text, 0.18));
    let t = if fraction.is_nan() {
        0.0
    } else {
        fraction.clamp(0.0, 1.0)
    };
    if t > 0.0 {
        let w = (r.w * t).max(r.h.min(r.w));
        p.rbox(Rect::new(r.x, r.y, w, r.h), radius, pal.accent);
    }
}

/// Every case the two comparisons below run: palette, scale, bar and fraction.
fn grid() -> Vec<(Palette, f32, Rect, f32)> {
    let mut all = Vec::new();
    for pal in [LIGHT, DARK] {
        for scale in [1.0, 1.25, 1.5] {
            for (x, y) in [(20.0, 20.0), (20.3, 20.3), (48.0, 48.0), (48.6, 48.6)] {
                for h in [4.0, 6.0] {
                    for w in [1.0, 7.0, 200.0] {
                        for t in [0.0, 1e-4, 0.25, 0.5, 1.0, 7.0, -2.0, f32::NAN] {
                            all.push((pal, scale, Rect::new(x, y, w, h), t));
                        }
                    }
                }
            }
        }
    }
    all
}

#[test]
fn draw_progress_is_pixel_for_pixel_what_it_was() {
    for (pal, scale, bar, t) in grid() {
        let size = (260.0, 80.0);
        let old = shot_at(pal.pane, scale, size, |p| {
            frozen_draw_progress(p, &pal, bar, t)
        });
        let now = shot_at(pal.pane, scale, size, |p| draw_progress(p, &pal, bar, t));
        assert!(old.pixels == now.pixels, "{bar:?} {t} at {scale}");
    }
}

#[test]
fn the_default_progress_look_draws_what_draw_progress_draws_pixel_for_pixel() {
    for (pal, scale, bar, t) in grid() {
        let size = (260.0, 80.0);
        let old = shot_at(pal.pane, scale, size, |p| draw_progress(p, &pal, bar, t));
        let new = shot_at(pal.pane, scale, size, |p| {
            draw_progress_with(p, &pal, bar, t, ProgressLook::default())
        });
        assert!(old.pixels == new.pixels, "{bar:?} {t} at {scale}");
    }
}

#[test]
fn a_two_dip_bar_is_whole_device_pixels_at_every_scale_and_place() {
    let mut look = ProgressLook::default();
    look.height = Some(2.0);
    look.track = Some(TRACK);
    look.fill = Some(FILL);
    for (scale, rows) in [(1.0, 2), (1.25, 3), (1.5, 3)] {
        for k in 0..20 {
            let d = k as f32 * 0.1;
            let bar = Rect::new(20.0 + d, 10.0 + d, 200.0, 10.0);
            let (x0, x1) = (
                (bar.x * scale).round() as i32,
                (bar.right() * scale).round() as i32,
            );
            let width = x1 - x0;
            let half = shot_at(LIGHT.pane, scale, (260.0, 40.0), |p| {
                draw_progress_with(p, &LIGHT, bar, 0.5, look)
            });
            let in_fill = column(&half, x0 + width / 4, LIGHT.pane);
            let in_track = column(&half, x0 + width * 3 / 4, LIGHT.pane);
            assert_eq!(in_fill.len(), rows, "fill rows at {scale}, k {k}");
            assert_eq!(in_track.len(), rows, "track rows at {scale}, k {k}");
            assert!(in_fill.iter().all(|&(_, c)| c == FILL), "a blended row");
            assert!(in_track.iter().all(|&(_, c)| c == TRACK), "a blended row");
            let same = |a: &[(i32, Rgb)], b: &[(i32, Rgb)]| {
                a.iter().map(|v| v.0).eq(b.iter().map(|v| v.0))
            };
            assert!(
                same(&in_fill, &in_track),
                "the fill and the track differ in rows"
            );
            let full = shot_at(LIGHT.pane, scale, (260.0, 40.0), |p| {
                draw_progress_with(p, &LIGHT, bar, 1.0, look)
            });
            let col = column(&full, x0 + width / 2, LIGHT.pane);
            assert!(col.len() == rows && col.iter().all(|&(_, c)| c == FILL));
        }
    }
}

#[test]
fn a_tiny_fraction_draws_the_least_fill_and_nothing_draws_none() {
    let bar = Rect::new(20.0, 10.0, 200.0, 10.0);
    let mut look = ProgressLook::default();
    look.height = Some(2.0);
    look.radius = Some(0.0);
    look.track = Some(TRACK);
    look.fill = Some(FILL);
    for (scale, by_default, three) in [(1.0, 2, 3), (1.25, 3, 4), (1.5, 3, 5)] {
        let row = |look: ProgressLook, t: f32| {
            let bmp = shot_at(LIGHT.pane, scale, (260.0, 40.0), |p| {
                draw_progress_with(p, &LIGHT, bar, t, look)
            });
            // Any row of the bar will do: the corners are square.
            let y = (15.0 * scale - 1.0).round() as i32;
            (count_in_row(&bmp, y, FILL), bmp)
        };
        assert_eq!(row(look, 1e-4).0, by_default, "default minimum at {scale}");
        let mut wider = look;
        wider.min_fill = Some(3.0);
        assert_eq!(row(wider, 1e-4).0, three, "3 DIP minimum at {scale}");
        // Zero, below zero and not a number draw the same: the track alone.
        let (none, zero) = row(look, 0.0);
        assert_eq!(none, 0);
        assert!(zero.pixels == row(look, -1.0).1.pixels);
        assert!(zero.pixels == row(look, f32::NAN).1.pixels);
        assert_eq!(count(&zero, FILL), 0);
        assert!(count(&zero, TRACK) > 0, "the track is there");
        // A full bar covers the whole track.
        assert_eq!(count(&row(look, 1.0).1, TRACK), 0);
    }
}

#[test]
fn the_contrast_form_is_the_ink_with_no_track_and_a_ring_round_a_tall_bar() {
    let bar = Rect::new(20.0, 20.0, 200.0, 6.0);
    let mut look = ProgressLook::default();
    look.high_contrast = true;
    let bmp = shot_at(LIGHT.pane, 1.0, (260.0, 60.0), |p| {
        draw_progress_with(p, &LIGHT, bar, 0.5, look)
    });
    assert_eq!(dev(&bmp, 60, 23), LIGHT.text, "the fill is the text colour");
    assert_eq!(dev(&bmp, 180, 23), LIGHT.pane, "no track inside");
    assert_eq!(dev(&bmp, 180, 19), LIGHT.text, "the ring above");
    assert_eq!(dev(&bmp, 180, 26), LIGHT.text, "the ring below");
    assert_eq!(dev(&bmp, 180, 18), LIGHT.pane, "the ring is one pixel");
    assert_eq!(count(&bmp, LIGHT.accent), 0);
    assert_eq!(count(&bmp, mix(LIGHT.line, LIGHT.text, 0.18)), 0);
}

#[test]
fn a_thin_bar_in_the_contrast_form_is_the_fill_alone_with_the_track_blank() {
    let bar = Rect::new(20.0, 20.0, 200.0, 10.0);
    let mut look = ProgressLook::default();
    look.height = Some(2.0);
    look.high_contrast = true;
    let at_100 = |look: ProgressLook| {
        shot_at(LIGHT.pane, 1.0, (260.0, 60.0), |p| {
            draw_progress_with(p, &LIGHT, bar, 0.5, look)
        })
    };
    let thin = at_100(look);
    // The bar is rows 24 and 25 (the middle is 25).
    for y in [24, 25] {
        assert_eq!(dev(&thin, 60, y), LIGHT.text);
        assert_eq!(dev(&thin, 180, y), LIGHT.pane, "the track is blank");
    }
    assert_eq!(
        (dev(&thin, 60, 23), dev(&thin, 60, 26)),
        (LIGHT.pane, LIGHT.pane)
    );
    assert_eq!(
        (dev(&thin, 180, 23), dev(&thin, 180, 26)),
        (LIGHT.pane, LIGHT.pane)
    );
    // The ring is a choice: forced on it shows, and forced off a tall bar has none.
    look.contrast_ring = Some(true);
    assert_eq!(dev(&at_100(look), 180, 23), LIGHT.text);
    let mut tall = ProgressLook::default();
    tall.high_contrast = true;
    tall.contrast_ring = Some(false);
    let bmp = shot_at(LIGHT.pane, 1.0, (260.0, 60.0), |p| {
        draw_progress_with(p, &LIGHT, Rect::new(20.0, 20.0, 200.0, 6.0), 0.5, tall)
    });
    assert_eq!(
        (dev(&bmp, 180, 19), dev(&bmp, 180, 23)),
        (LIGHT.pane, LIGHT.pane)
    );
}

#[test]
fn thin_outline_shows_zero_and_a_partial_fill_without_changing_the_default() {
    let bar = Rect::new(20.0, 20.0, 200.0, 10.0);
    for pal in [HIGH_CONTRAST_LIGHT, HIGH_CONTRAST_DARK] {
        let mut look = ProgressLook::default();
        look.height = Some(2.0);
        let draw = |fraction, look| {
            shot_at(pal.pane, 1.0, (260.0, 60.0), |p| {
                draw_progress_with(p, &pal, bar, fraction, look)
            })
        };
        let zero_default = draw(0.0, look);
        assert_eq!(count(&zero_default, pal.text), 0);
        let partial_default = draw(0.3, look);
        assert_eq!(dev(&partial_default, 180, 23), pal.pane);
        assert_eq!(dev(&partial_default, 60, 24), pal.text);
        assert_eq!(dev(&partial_default, 180, 24), pal.pane);

        let outlined = look.thin_outline(true);
        let zero = draw(0.0, outlined);
        let partial = draw(0.3, outlined);
        assert_eq!(dev(&zero, 180, 23), pal.text);
        assert_eq!(dev(&zero, 60, 24), pal.pane);
        assert_eq!(dev(&partial, 180, 23), pal.text);
        assert_eq!(dev(&partial, 60, 24), pal.text);
        assert_eq!(dev(&partial, 180, 24), pal.pane);
        assert_ne!(partial.pixels, draw(1.0, outlined).pixels);
        let mut disabled = outlined;
        disabled.contrast_ring = Some(false);
        assert_eq!(draw(0.3, disabled).pixels, partial_default.pixels);
        assert_eq!(
            draw(0.3, outlined.thin_outline(false)).pixels,
            partial_default.pixels
        );
        for scale in [1.25_f32, 1.5, 2.0] {
            let top = (bar.cy() * scale - (2.0 * scale).round() / 2.0).round() as i32;
            let x = (180.0 * scale).round() as i32;
            for fraction in [0.0, 0.3] {
                let bmp = shot_at(pal.pane, scale, (260.0, 60.0), |p| {
                    draw_progress_with(p, &pal, bar, fraction, outlined)
                });
                assert_eq!(dev(&bmp, x, top - 1), pal.text, "ring at {scale}");
                assert_eq!(dev(&bmp, x, top), pal.pane, "empty interior at {scale}");
            }
        }
    }
}

#[test]
fn the_two_high_contrast_palettes_are_the_contrast_form_without_the_flag() {
    let bar = Rect::new(20.3, 20.0, 200.0, 6.0);
    for pal in [HIGH_CONTRAST_LIGHT, HIGH_CONTRAST_DARK] {
        for scale in [1.0, 1.5] {
            let draw = |flag: bool| {
                let mut look = ProgressLook::default();
                look.high_contrast = flag;
                shot_at(pal.pane, scale, (260.0, 60.0), |p| {
                    draw_progress_with(p, &pal, bar, 0.4, look)
                })
            };
            let (off, on) = (draw(false), draw(true));
            assert!(off.pixels == on.pixels);
            assert!(count(&off, pal.text) > 0 && count(&off, pal.accent) == 0);
        }
    }
}

#[test]
fn the_contrast_ink_is_used_on_a_selected_row_and_the_colours_are_ignored() {
    let pal = HIGH_CONTRAST_DARK;
    let (row_fill, ink) = selected(&pal, true);
    assert_ne!(row_fill, ink, "the case needs two colours");
    let bar = Rect::new(20.0, 20.0, 200.0, 10.0);
    let mut look = ProgressLook::default();
    look.height = Some(2.0);
    look.contrast_ink = Some(ink);
    let bmp = shot_at(row_fill, 1.0, (260.0, 60.0), |p| {
        draw_progress_with(p, &pal, bar, 0.5, look)
    });
    assert_eq!(dev(&bmp, 60, 24), ink);
    assert_eq!(dev(&bmp, 180, 24), row_fill, "the track is blank");
    // Neither the track nor the fill colour is looked at in this form.
    let plain = look;
    look.track = Some(TRACK);
    look.fill = Some(FILL);
    let other = shot_at(row_fill, 1.0, (260.0, 60.0), |p| {
        draw_progress_with(p, &pal, bar, 0.5, look)
    });
    let base = shot_at(row_fill, 1.0, (260.0, 60.0), |p| {
        draw_progress_with(p, &pal, bar, 0.5, plain)
    });
    assert!(other.pixels == base.pixels);
}

#[test]
fn the_colours_are_the_looks_and_a_sizeless_or_nonsense_size_is_the_default() {
    let bar = Rect::new(20.0, 20.0, 200.0, 8.0);
    let draw = |look: ProgressLook| {
        shot_at(LIGHT.pane, 1.25, (260.0, 60.0), |p| {
            draw_progress_with(p, &LIGHT, bar, 0.3, look)
        })
    };
    let base = draw(ProgressLook::default());
    let mut coloured = ProgressLook::default();
    coloured.track = Some(TRACK);
    coloured.fill = Some(FILL);
    let c = draw(coloured);
    assert!(count(&c, TRACK) > 0 && count(&c, FILL) > 0);
    assert_eq!(count(&c, LIGHT.accent), 0);
    for bad in [Some(f32::NAN), Some(-1.0), Some(f32::INFINITY)] {
        let mut look = ProgressLook::default();
        look.height = bad;
        assert!(draw(look).pixels == base.pixels, "height {bad:?}");
        let mut look = ProgressLook::default();
        look.radius = bad;
        assert!(draw(look).pixels == base.pixels, "radius {bad:?}");
        let mut look = ProgressLook::default();
        look.min_fill = bad;
        assert!(draw(look).pixels == base.pixels, "min_fill {bad:?}");
    }
    let mut zero = ProgressLook::default();
    zero.height = Some(0.0);
    assert!(draw(zero).pixels == base.pixels, "a height of 0");
    // A height above the rectangle's is the rectangle's.
    let (mut tall, mut same) = (ProgressLook::default(), ProgressLook::default());
    tall.height = Some(50.0);
    same.height = Some(8.0);
    assert!(draw(tall).pixels == draw(same).pixels);
}

#[test]
fn nonsense_fractions_rectangles_and_looks_do_not_panic() {
    let rects = [
        Rect::new(20.0, 20.0, 200.0, 10.0),
        Rect::new(0.0, 0.0, 0.0, 0.0),
        Rect::new(20.0, 20.0, -5.0, -5.0),
        Rect::new(f32::NAN, 20.0, 200.0, 10.0),
        Rect::new(20.0, f32::INFINITY, 200.0, 10.0),
        Rect::new(20.0, 20.0, f32::NAN, f32::NAN),
        Rect::new(-1000.0, -1000.0, 2000.0, 2000.0),
    ];
    let mut looks = vec![ProgressLook::default()];
    for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -3.0, 0.0, 1e4] {
        let mut look = ProgressLook::default();
        look.height = Some(v);
        look.radius = Some(v);
        look.min_fill = Some(v);
        looks.push(look);
        look.high_contrast = true;
        looks.push(look);
    }
    for fraction in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -1.0,
        0.0,
        1e-30,
        9.0,
    ] {
        for scale in [1.0, 1.5] {
            for &bar in &rects {
                for &look in &looks {
                    shot_at(LIGHT.pane, scale, (260.0, 60.0), |p| {
                        draw_progress_with(p, &LIGHT, bar, fraction, look);
                        draw_progress_with(p, &HIGH_CONTRAST_DARK, bar, fraction, look);
                    });
                }
            }
        }
    }
}

/// The sheet a person looks at: the size column's bars, as Purge draws them.
#[test]
#[ignore]
fn progress_sheet() {
    let panel = (300.0, 250.0);
    let palettes = [LIGHT, DARK, HIGH_CONTRAST_LIGHT, HIGH_CONTRAST_DARK];
    for (scale, file) in [
        (1.0, "tk8-meter-100.png"),
        (1.25, "tk8-meter-125.png"),
        (1.5, "tk8-meter-150.png"),
    ] {
        let size = (panel.0 * 2.0, panel.1 * 2.0);
        let mut bmp = Bitmap::new((size.0 * scale) as u32, (size.1 * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (n, pal) in palettes.iter().enumerate() {
            let hc = n >= 2;
            let (ox, oy) = ((n % 2) as f32 * panel.0, (n / 2) as f32 * panel.1);
            p.fill(Rect::new(ox, oy, panel.0, panel.1), pal.pane);
            let cell = Rect::new(ox + 140.0, oy + 8.0, 140.0, 28.0);
            // Purge's form: a track in the hover colour, the accent at three quarters over it.
            let mut look = ProgressLook::default();
            look.height = Some(2.0);
            look.radius = Some(1.0);
            look.min_fill = Some(2.0);
            look.track = Some(pal.hover);
            look.fill = Some(mix(pal.hover, pal.accent, 0.75));
            look.high_contrast = hc;
            let bar = |row: Rect| Rect::new(row.x + 10.0, row.cy() + 6.0, row.w - 20.0, 2.0);
            let mut row = cell;
            for t in [0.0, 1e-4, 0.1, 0.5, 1.0] {
                // A hint of the size text above the bar: a plain stub, not a font.
                p.rbox(
                    Rect::new(row.right() - 54.0, row.cy() - 6.0, 44.0, 6.0),
                    2.0,
                    pal.muted,
                );
                draw_progress_with(&mut p, pal, bar(row), t, look);
                row.y += 28.0;
            }
            // A hovered row (the trap: the track is the row's own colour) and a selected one.
            p.fill(Rect::new(ox, row.y, panel.0, 28.0), pal.hover);
            draw_progress_with(&mut p, pal, bar(Rect { x: cell.x, ..row }), 0.5, look);
            row.y += 28.0;
            let (sel, ink) = selected(pal, hc);
            p.fill(Rect::new(ox, row.y, panel.0, 28.0), sel);
            look.contrast_ink = Some(ink);
            draw_progress_with(&mut p, pal, bar(Rect { x: cell.x, ..row }), 0.5, look);
            row.y += 28.0;
            // The taller bar with the default look, ringed under contrast.
            let tall = Rect::new(ox + 12.0, row.y + 12.0, 120.0, 6.0);
            let mut plain = ProgressLook::default();
            plain.high_contrast = hc;
            draw_progress_with(&mut p, pal, tall, 0.5, plain);
            // The same bar by draw_progress, which never takes the contrast form.
            draw_progress(
                &mut p,
                pal,
                Rect::new(ox + 12.0, row.y + 28.0, 120.0, 6.0),
                0.5,
            );
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
        bmp.write_png(&out.join(file)).unwrap();
    }
}
