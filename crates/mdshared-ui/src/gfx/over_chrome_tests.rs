//! Fills that fade over frosted chrome: `Painter::rbox_a_over_chrome` against `rbox_a`.
//! Raw pixel buffers only: no text, no fonts.

use super::*;
use crate::frost::{self, Key, MARK};
use crate::theme::{DARK, LIGHT, Palette};

const W: u32 = 6;
const H: u32 = 4;
const FRAMES: usize = 20;

/// A bitmap of `chrome` marked as frosted chrome, as `frost::mark` leaves it.
fn chrome_bitmap(chrome: Rgb) -> Bitmap {
    let mut bmp = Bitmap::new(W, H);
    for px in bmp.pixels.as_chunks_mut::<4>().0 {
        *px = [chrome[2], chrome[1], chrome[0], 255];
    }
    frost::mark(&mut bmp, (0, 0, W as i32, H as i32));
    bmp
}

/// One frame of a hover at `alpha`: the chrome, then the fill, then what the window shows over
/// the backdrop `mica` once the present has keyed the chrome out (the compositor's
/// premultiplied "over"). The pixel at (2, 2), inside the fill.
fn shown(pal: &Palette, mica: Rgb, alpha: f32, over_chrome: bool, key: bool) -> [u8; 3] {
    let k = frost::key_colour(pal);
    let mut bmp = chrome_bitmap(pal.bar);
    {
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        if key {
            p.set_frost_key(Some(Key::new(k, 0)));
        }
        let r = Rect::new(0.0, 0.0, W as f32, H as f32);
        if over_chrome {
            p.rbox_a_over_chrome(r, 0.0, pal.hover, alpha);
        } else {
            p.rbox_a(r, 0.0, pal.hover, alpha);
        }
    }
    let mut px: Vec<u32> = bmp
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| u32::from_le_bytes(*b))
        .collect();
    frost::key_out(
        &Key::new(k, 0),
        &mut px,
        W as usize,
        (0, 0, W as usize, H as usize),
    );
    let v = px[2 * W as usize + 2];
    let (a, c) = (v >> 24, [(v >> 16) & 255, (v >> 8) & 255, v & 255]);
    let ch = |i: usize| (c[i] + (255 - a) * mica[i] as u32 / 255).min(255) as u8;
    [ch(0), ch(1), ch(2)]
}

/// The largest step in any channel between consecutive frames of the fade 0 to 1.
fn largest_step(pal: &Palette, mica: Rgb, over_chrome: bool) -> u8 {
    let frames: Vec<[u8; 3]> = (0..=FRAMES)
        .map(|i| shown(pal, mica, i as f32 / FRAMES as f32, over_chrome, true))
        .collect();
    frames
        .windows(2)
        .flat_map(|w| (0..3).map(move |i| w[0][i].abs_diff(w[1][i])))
        .max()
        .unwrap()
}

const MICA_LIGHT: Rgb = [0xd6, 0xdc, 0xe5];
const MICA_DARK: Rgb = [0x25, 0x29, 0x35];

#[test]
fn the_plain_blend_over_chrome_steps_on_the_last_frame_as_reported() {
    // The cause, kept as a fact: rbox_a stays see-through below alpha 1 and is opaque at 1.
    assert!(largest_step(&LIGHT, MICA_LIGHT, false) >= 9);
    assert!(largest_step(&DARK, MICA_DARK, false) >= 9);
}

#[test]
fn a_hover_fade_over_chrome_has_no_step_in_light_and_dark() {
    // d6dce5 to e2e2e2 and 252935 to 3a3a3a over 20 frames: at most 3 levels a frame.
    assert!(largest_step(&LIGHT, MICA_LIGHT, true) <= 3);
    assert!(largest_step(&DARK, MICA_DARK, true) <= 3);
}

#[test]
fn the_fade_starts_on_the_backdrop_and_ends_on_the_opaque_fill() {
    for (pal, mica) in [(&LIGHT, MICA_LIGHT), (&DARK, MICA_DARK)] {
        // Alpha 0 draws nothing: the chrome as it is, the same as rbox_a at 0.
        assert_eq!(
            shown(pal, mica, 0.0, true, true),
            shown(pal, mica, 0.0, false, true)
        );
        // Alpha 1 is the flat hover colour, whatever the backdrop.
        assert_eq!(shown(pal, mica, 1.0, true, true), pal.hover);
        assert_eq!(shown(pal, [9, 99, 199], 1.0, true, true), pal.hover);
    }
}

#[test]
fn an_opaque_fill_over_chrome_is_the_same_pixels_as_before() {
    for pal in [&LIGHT, &DARK] {
        let mut a = chrome_bitmap(pal.bar);
        let mut b = chrome_bitmap(pal.bar);
        let mut gfx = Gfx::new();
        let r = Rect::new(1.0, 1.0, 4.0, 2.0);
        // Square corners: a rounded corner's edge pixels are blends (coverage below 1) and are
        // mixed over chrome like any other blend; see the next test for the interior.
        Painter::new(&mut a, &mut gfx, 1.0).rbox_a(r, 0.0, pal.hover, 1.0);
        let mut p = Painter::new(&mut b, &mut gfx, 1.0);
        p.set_frost_key(Some(Key::new(frost::key_colour(pal), 0)));
        p.rbox_a_over_chrome(r, 0.0, pal.hover, 1.0);
        assert_eq!(a.pixels, b.pixels);
        assert_eq!(a.pixels[(2 * W as usize + 2) * 4 + 3], 255);
    }
}

#[test]
fn without_a_key_or_off_chrome_it_is_rbox_a_pixel_for_pixel() {
    let mut gfx = Gfx::new();
    let r = Rect::new(0.0, 0.0, W as f32, H as f32);
    for alpha in [0.1, 0.5, 0.99] {
        // No key: chrome stays marked and blends, as rbox_a does.
        let mut a = chrome_bitmap(LIGHT.bar);
        let mut b = chrome_bitmap(LIGHT.bar);
        Painter::new(&mut a, &mut gfx, 1.0).rbox_a(r, 0.0, LIGHT.hover, alpha);
        Painter::new(&mut b, &mut gfx, 1.0).rbox_a_over_chrome(r, 0.0, LIGHT.hover, alpha);
        assert_eq!(a.pixels, b.pixels);
        assert_eq!(a.pixels[3], MARK);
        // A key but opaque pixels: the ordinary blend, including at the rounded edges.
        let mut a = chrome_bitmap(LIGHT.bar);
        for px in a.pixels.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        let mut b = Bitmap::new(W, H);
        b.pixels.copy_from_slice(&a.pixels);
        Painter::new(&mut a, &mut gfx, 1.0).rbox_a(r, 1.5, LIGHT.hover, alpha);
        let mut p = Painter::new(&mut b, &mut gfx, 1.0);
        p.set_frost_key(Some(Key::new(frost::key_colour(&LIGHT), 0)));
        p.rbox_a_over_chrome(r, 1.5, LIGHT.hover, alpha);
        assert_eq!(a.pixels, b.pixels);
    }
}

#[test]
fn stacked_fills_over_chrome_compose_colour_and_alpha() {
    let colour = [0xe2; 3];
    let key = [0xf3; 3];
    let mut bmp = chrome_bitmap(key);
    let mut gfx = Gfx::new();
    let r = Rect::new(0.0, 0.0, W as f32, H as f32);
    let half = Rect::new(0.0, 0.0, (W / 2) as f32, H as f32);

    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    p.set_frost_key(Some(Key::new(key, 0)));
    p.rbox_a_over_chrome(r, 0.0, colour, 0.5);
    p.rbox_a_over_chrome(half, 0.0, colour, 0.5);

    for row in bmp.pixels.as_chunks::<{ W as usize * 4 }>().0 {
        for (x, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
            assert!(pixel[..3].iter().all(|&c| c <= pixel[3]), "{pixel:?}");
            let expected = if x < (W / 2) as usize {
                [169, 169, 169, 191]
            } else {
                [113, 113, 113, 128]
            };
            assert_eq!(*pixel, expected);
        }
    }

    // Over the single fill, this would yield the alpha byte reserved for chrome.
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    p.set_frost_key(Some(Key::new(key, 0)));
    p.rbox_a_over_chrome(r, 0.0, [255; 3], 255.0 / 256.0);
    assert!(
        bmp.pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == [254, 254, 254, 255])
    );
}

#[test]
fn the_plain_fill_preserves_the_legacy_colour_blend_and_alpha_byte() {
    let key = [0xf3; 3];
    let mut bmp = chrome_bitmap(key);
    let mut gfx = Gfx::new();
    let r = Rect::new(0.0, 0.0, W as f32, H as f32);
    let half = Rect::new(0.0, 0.0, (W / 2) as f32, H as f32);
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    p.set_frost_key(Some(Key::new(key, 0)));
    p.rbox_a_over_chrome(half, 0.0, [0xe2; 3], 0.5);
    p.rbox_a(r, 0.0, [0xe2; 3], 0.5);
    for row in bmp.pixels.as_chunks::<{ W as usize * 4 }>().0 {
        for (x, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
            let expected = if x < (W / 2) as usize {
                [169, 169, 169, 128]
            } else {
                [234, 234, 234, MARK]
            };
            assert_eq!(*pixel, expected);
        }
    }
}

#[test]
fn the_flag_does_not_leak_into_later_plain_calls() {
    let mut gfx = Gfx::new();
    let mut bmp = chrome_bitmap(LIGHT.bar);
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    p.set_frost_key(Some(Key::new(frost::key_colour(&LIGHT), 0)));
    p.rbox_a_over_chrome(Rect::new(0.0, 0.0, 1.0, 1.0), 0.0, LIGHT.hover, 0.5);
    p.rbox_a(Rect::new(2.0, 2.0, 1.0, 1.0), 0.0, LIGHT.hover, 0.5);
    assert_eq!(bmp.pixels[(2 * W as usize + 2) * 4 + 3], MARK);
}

#[test]
fn nonsense_alpha_draws_nothing_or_the_opaque_fill() {
    let mut gfx = Gfx::new();
    for alpha in [f32::NAN, -1.0, 0.0] {
        let mut bmp = chrome_bitmap(LIGHT.bar);
        let before = bmp.pixels.clone();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.set_frost_key(Some(Key::new(frost::key_colour(&LIGHT), 0)));
        p.fill_a_over_chrome(Rect::new(0.0, 0.0, 9.0, 9.0), LIGHT.hover, alpha);
        assert_eq!(bmp.pixels, before);
    }
    let mut bmp = chrome_bitmap(LIGHT.bar);
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    p.set_frost_key(Some(Key::new(frost::key_colour(&LIGHT), 0)));
    p.fill_a_over_chrome(Rect::new(0.0, 0.0, 9.0, 9.0), LIGHT.hover, 7.0);
    assert!(bmp.pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
}
