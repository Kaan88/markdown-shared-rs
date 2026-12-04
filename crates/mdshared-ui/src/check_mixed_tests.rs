//! Acceptance 1, the look: the tick box's mixed state and the state-driven drawing, by pixels.
//! `cargo test -p mdshared-ui check::mixed_tests`.

use super::*;
use crate::gfx::{Gfx, Rgb};
use crate::theme::{DARK, LIGHT};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;

const PALETTES: [Palette; 4] = [LIGHT, DARK, HIGH_CONTRAST_LIGHT, HIGH_CONTRAST_DARK];
const BOX: Rect = Rect {
    x: 12.0,
    y: 12.0,
    w: TICK,
    h: TICK,
};

/// A 40 by 40 logical area on the popup colour with `draw` run on it at `scale`.
fn sheet(pal: &Palette, scale: f32, draw: impl FnOnce(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new((40.0 * scale) as u32, (40.0 * scale) as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    p.fill(Rect::new(0.0, 0.0, 40.0, 40.0), pal.popup);
    draw(&mut p);
    bmp
}

fn mixed(pal: &Palette, scale: f32, tick: Tick) -> Bitmap {
    sheet(pal, scale, |p| draw_tick_mixed(p, pal, BOX, tick))
}

fn at(bmp: &Bitmap, x: usize, y: usize) -> Rgb {
    let i = 4 * (y * bmp.width as usize + x);
    [bmp.pixels[i + 2], bmp.pixels[i + 1], bmp.pixels[i]]
}

/// The device pixels of `bmp` that are exactly `ink`, as (left, top, right, bottom) and a count.
fn ink_box(bmp: &Bitmap, ink: Rgb) -> Option<(usize, usize, usize, usize, usize)> {
    let mut found: Option<(usize, usize, usize, usize, usize)> = None;
    for y in 0..bmp.height as usize {
        for x in 0..bmp.width as usize {
            if at(bmp, x, y) == ink {
                let f = found.get_or_insert((x, y, x + 1, y + 1, 0));
                *f = (
                    f.0.min(x),
                    f.1.min(y),
                    f.2.max(x + 1),
                    f.3.max(y + 1),
                    f.4 + 1,
                );
            }
        }
    }
    found
}

#[test]
fn a_state_of_checked_or_unchecked_is_draw_tick_pixel_for_pixel() {
    for pal in &PALETTES {
        for scale in [1.0, 1.5] {
            for tick in [
                Tick::new(false),
                Tick::disabled(false),
                Tick::new(false).with_focus(),
                Tick::disabled(true).with_focus(),
            ] {
                for (state, on) in [(State::Checked, true), (State::Unchecked, false)] {
                    // `tick.on` is ignored: the state decides.
                    for stale in [true, false] {
                        let via_state = sheet(pal, scale, |p| {
                            draw_tick_state(p, pal, BOX, state, Tick { on: stale, ..tick })
                        });
                        let plain =
                            sheet(pal, scale, |p| draw_tick(p, pal, BOX, Tick { on, ..tick }));
                        assert_eq!(via_state.pixels, plain.pixels);
                    }
                }
            }
        }
    }
}

#[test]
fn a_state_of_mixed_is_draw_tick_mixed_whatever_the_tick_says_of_on() {
    for pal in &PALETTES {
        for tick in [
            Tick::new(false),
            Tick::disabled(false),
            Tick::new(true).with_focus(),
        ] {
            let a = sheet(pal, 1.0, |p| {
                draw_tick_state(p, pal, BOX, State::Mixed, tick)
            });
            assert_eq!(a.pixels, mixed(pal, 1.0, tick).pixels);
            let flipped = Tick {
                on: !tick.on,
                ..tick
            };
            assert_eq!(a.pixels, mixed(pal, 1.0, flipped).pixels);
        }
    }
}

#[test]
fn the_mixed_box_is_the_accent_with_an_on_accent_bar_across_the_middle() {
    for pal in &PALETTES {
        let bmp = mixed(pal, 1.0, Tick::new(false));
        // A corner of the fill, clear of the rounding and the bar.
        assert_eq!(at(&bmp, 14, 15), pal.accent);
        // The bar is 8 by 2 on whole pixels in the 16 box: x 16..24, y 19..21.
        for x in [16, 20, 23] {
            for y in [19, 20] {
                assert_eq!(at(&bmp, x, y), pal.on_accent, "bar at {x},{y}");
            }
        }
        for (x, y) in [(15, 19), (24, 19), (20, 18), (20, 21), (16, 21), (23, 18)] {
            assert_eq!(at(&bmp, x, y), pal.accent, "beside the bar at {x},{y}");
        }
        // Not by colour alone: the bar contrasts with the fill.
        assert!(crate::cover::contrast(pal.on_accent, pal.accent) >= 3.0);
    }
}

#[test]
fn a_disabled_mixed_box_is_the_quiet_fill_with_the_faint_bar() {
    for pal in &PALETTES {
        let bmp = mixed(pal, 1.0, Tick::disabled(false));
        let fill = mix(pal.field, pal.accent, 0.4);
        assert_eq!(at(&bmp, 14, 15), fill);
        assert_eq!(at(&bmp, 20, 19), pal.faint);
        assert_eq!(at(&bmp, 20, 20), pal.faint);
        assert_eq!(at(&bmp, 20, 18), fill);
        // The keyboard marks nothing on a disabled box.
        assert_eq!(
            bmp.pixels,
            mixed(pal, 1.0, Tick::disabled(false).with_focus()).pixels
        );
    }
}

#[test]
fn the_keyboard_on_a_mixed_box_draws_the_inner_line_of_an_on_box() {
    for pal in &PALETTES {
        let plain = mixed(pal, 1.0, Tick::new(false));
        let focused = mixed(pal, 1.0, Tick::new(false).with_focus());
        assert_ne!(plain.pixels, focused.pixels);
        // The same line as an on box: a pixel of the line is the same in both, and the bar is
        // untouched.
        let on = sheet(pal, 1.0, |p| {
            draw_tick(p, pal, BOX, Tick::new(true).with_focus())
        });
        let line = mix(pal.accent, pal.on_accent, 0.6);
        assert_eq!(at(&focused, 20, 13), line);
        assert_eq!(at(&focused, 20, 13), at(&on, 20, 13));
        assert_eq!(at(&focused, 20, 19), pal.on_accent);
    }
}

#[test]
fn the_mixed_bar_lies_on_whole_device_pixels_at_every_scale() {
    for scale in [1.0_f32, 1.25, 1.5, 2.0] {
        let bmp = mixed(&LIGHT, scale, Tick::new(false));
        let (l, t, r, b, n) = ink_box(&bmp, LIGHT.on_accent).expect("a bar");
        // Width and thickness are the bar's logical size rounded to device pixels, a second
        // way: the box's 0.48 and 2 logical pixels times the scale.
        let w = (TICK * 0.48 * scale).round() as usize;
        let h = (2.0 * scale).round() as usize;
        assert_eq!((r - l, b - t), (w, h), "size at {scale}");
        // Every pixel in that rectangle is the ink exactly, none blended: a bar on whole pixels.
        assert_eq!(n, w * h, "a blurred edge at {scale}");
        // Centred in the box to within one device pixel (the odd one goes right and down).
        let (bx, by) = (
            (12.0 * scale).round() as usize,
            (12.0 * scale).round() as usize,
        );
        let side = (TICK * scale).round() as usize;
        let (gl, gr) = (l - bx, bx + side - r);
        let (gt, gb) = (t - by, by + side - b);
        assert!(gl <= gr && gr - gl <= 1, "left {gl} right {gr} at {scale}");
        assert!(gt <= gb && gb - gt <= 1, "top {gt} bottom {gb} at {scale}");
    }
    // The numbers the owner asked for.
    let one = ink_box(&mixed(&LIGHT, 1.0, Tick::new(false)), LIGHT.on_accent).unwrap();
    assert_eq!((one.2 - one.0, one.3 - one.1, one.0, one.1), (8, 2, 16, 19));
    let half = ink_box(&mixed(&LIGHT, 1.5, Tick::new(false)), LIGHT.on_accent).unwrap();
    assert_eq!((half.2 - half.0, half.3 - half.1), (12, 3));
}

#[test]
fn a_mixed_box_draws_nothing_outside_its_rectangle_and_nonsense_draws_nothing() {
    for pal in &PALETTES {
        let blank = sheet(pal, 1.0, |_| {});
        for tick in [
            Tick::new(false),
            Tick::disabled(false),
            Tick::new(false).with_focus(),
        ] {
            let bmp = mixed(pal, 1.0, tick);
            for y in 0..40 {
                for x in 0..40 {
                    if !((12..28).contains(&x) && (12..28).contains(&y)) {
                        assert_eq!(at(&bmp, x, y), at(&blank, x, y), "outside at {x},{y}");
                    }
                }
            }
        }
        for r in [
            Rect::new(f32::NAN, 0.0, 16.0, 16.0),
            Rect::new(0.0, 0.0, 0.0, 0.0),
            Rect::new(0.0, 0.0, f32::INFINITY, 16.0),
            Rect::new(0.0, 0.0, -16.0, 16.0),
        ] {
            sheet(pal, 1.0, |p| draw_tick_mixed(p, pal, r, Tick::new(false)));
        }
    }
}

#[test]
fn the_mixed_bar_helper_is_the_labelled_check_boxs_old_arithmetic() {
    let m = Rect::new(8.0, 10.0, 16.0, 16.0);
    let size = m.w * 0.72;
    assert_eq!(
        mixed_bar(m),
        Rect::new(m.cx() - size / 3.0, m.cy() - 1.0, size * 2.0 / 3.0, 2.0)
    );
}
