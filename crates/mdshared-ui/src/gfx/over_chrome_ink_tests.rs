//! Text and icons on an over-chrome fill: `Painter::over_chrome_ink` against the ordinary
//! calls and against drawing the label by hand with `finish_premultiplied`.
//!
//! No width of any font is asserted: every comparison draws the same layout two ways.

use super::*;
use crate::frost::{self, Key, MARK};
use crate::glyph;
use crate::theme::{DARK, LIGHT, Palette};
use mdshared_text::Subpixel;

const W: u32 = 150;
const H: u32 = 40;
const LABEL: &str = "Keyboard shortcuts";
const MICA_LIGHT: Rgb = [0xd6, 0xdc, 0xe5];
const MICA_DARK: Rgb = [0x25, 0x29, 0x35];
const FILL: f32 = 0.5;

fn size(scale: f32) -> (u32, u32) {
    ((W as f32 * scale) as u32, (H as f32 * scale) as u32)
}

/// The chrome of `pal`, marked, with the hover fill of alpha `fill` laid over it all.
fn row(pal: &Palette, scale: f32, fill: f32) -> Bitmap {
    let (w, h) = size(scale);
    let mut bmp = Bitmap::new(w, h);
    bmp.clear(pal.bar);
    frost::mark(&mut bmp, (0, 0, w as i32, h as i32));
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    p.set_frost_key(Some(Key::new(frost::key_colour(pal), 0)));
    p.fill_a_over_chrome(Rect::new(0.0, 0.0, W as f32, H as f32), pal.hover, fill);
    bmp
}

/// The icon and the label of a settings row: with the ordinary calls, or inside the scope.
fn draw_row(bmp: &mut Bitmap, gfx: &mut Gfx, pal: &Palette, scale: f32, over_chrome: bool) {
    let mut p = Painter::new(bmp, gfx, scale);
    let go = |p: &mut Painter| {
        p.icon(glyph::KEYBOARD, 16.0, 18.0, 20.0, pal.text);
        p.text(Face::Ui, 13.0, 34.0, 20.0, LABEL, pal.text, f32::INFINITY);
    };
    if over_chrome {
        p.over_chrome_ink(|p| go(p));
    } else {
        go(&mut p);
    }
}

/// What the owner's app does by hand today: the premultiplied text path, then
/// `finish_premultiplied` over the whole bitmap. Text only (it has no icon path).
fn label_by_hand(bmp: &mut Bitmap, gfx: &mut Gfx, pal: &Palette, scale: f32) {
    let layout = gfx.layout(Face::Ui, 13.0 * scale, pal.text, 0.0, LABEL);
    let y = (20.0 * scale - layout.height() / 2.0).round();
    let clip = (0, 0, bmp.width as i32, bmp.height as i32);
    gfx.engine.draw_layout_clipped_tinted_premultiplied(
        bmp,
        &layout,
        (34.0 * scale).round(),
        y,
        clip,
        pal.text,
    );
    frost::finish_premultiplied(bmp, clip);
}

/// What a person sees: the bitmap keyed out and laid over the backdrop `mica`.
fn shown(bmp: &Bitmap, pal: &Palette, mica: Rgb) -> Vec<[u8; 3]> {
    let k = frost::key_colour(pal);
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
        bmp.width as usize,
        (0, 0, bmp.width as usize, bmp.height as usize),
    );
    px.iter()
        .map(|&v| {
            let (a, c) = (v >> 24, [(v >> 16) & 255, (v >> 8) & 255, v & 255]);
            let ch = |i: usize| (c[i] + (255 - a) * mica[i] as u32 / 255).min(255) as u8;
            [ch(0), ch(1), ch(2)]
        })
        .collect()
}

fn engine_mode(gfx: &mut Gfx, mode: Subpixel) {
    gfx.engine.set_subpixel(mode);
}

const CASES: [(&Palette, Rgb); 2] = [(&LIGHT, MICA_LIGHT), (&DARK, MICA_DARK)];
const SCALES: [f32; 2] = [1.0, 1.5];
const MODES: [Subpixel; 2] = [Subpixel::Rgb, Subpixel::None];

#[test]
fn the_fill_leaves_every_pixel_translucent_and_off_the_mark() {
    for (pal, _) in CASES {
        let bmp = row(pal, 1.0, FILL);
        for px in bmp.pixels.as_chunks::<4>().0 {
            assert!(px[3] > 0 && px[3] < 254, "alpha {}", px[3]);
        }
    }
}

#[test]
fn ordinary_ink_over_the_fill_keeps_its_alpha_so_the_letters_are_see_through() {
    // The cause. The pixel's alpha is that of the fill; full-coverage ink changes its colour
    // bytes only, so the backdrop still shows through the stroke and, for light ink on a dark
    // fill, the colour exceeds the alpha, which no premultiplied pixel can.
    for (pal, _) in CASES {
        let mut bmp = row(pal, 1.0, FILL);
        let before = bmp.clone();
        let mut gfx = Gfx::new();
        draw_row(&mut bmp, &mut gfx, pal, 1.0, false);
        let mut changed = 0;
        let mut invalid = 0;
        for (n, o) in bmp
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(before.pixels.as_chunks::<4>().0)
        {
            if n != o {
                changed += 1;
                assert_eq!(n[3], o[3], "ordinary ink leaves the alpha");
                if n[0].max(n[1]).max(n[2]) > n[3] {
                    invalid += 1;
                }
            }
        }
        assert!(changed > 50);
        assert!(
            pal.dark == (invalid > 0),
            "dark {} invalid {invalid}",
            pal.dark
        );
    }
}

#[test]
fn a_label_in_the_scope_is_the_label_drawn_by_hand_with_finish_premultiplied() {
    // The hand-drawn label is itself right: `blend_premultiplied` is the premultiplied "over"
    // with one coverage, and the fill covers the whole bitmap so `finish_premultiplied` only
    // moves alphas of 254 (none here). So the scope must equal it byte for byte.
    for (pal, _) in CASES {
        for scale in SCALES {
            for mode in MODES {
                let mut gfx = Gfx::new();
                engine_mode(&mut gfx, mode);
                let mut scoped = row(pal, scale, FILL);
                let mut p = Painter::new(&mut scoped, &mut gfx, scale);
                p.over_chrome_ink(|p| {
                    p.text(Face::Ui, 13.0, 34.0, 20.0, LABEL, pal.text, f32::INFINITY);
                });
                let mut by_hand = row(pal, scale, FILL);
                label_by_hand(&mut by_hand, &mut gfx, pal, scale);
                assert!(
                    scoped.pixels == by_hand.pixels,
                    "dark {} {scale} {mode:?}",
                    pal.dark
                );
                assert!(scoped.pixels != row(pal, scale, FILL).pixels, "it drew");
            }
        }
    }
}

#[test]
fn a_label_in_the_scope_shows_as_the_label_on_the_opaque_colour_the_fill_shows_as() {
    // The mathematical check, independent of the premultiplied code: lay the window over a
    // backdrop, and the label must look as if drawn with ordinary ink (grey, one coverage)
    // on the flat colour the fill gives over that backdrop.
    for (pal, mica) in CASES {
        for scale in SCALES {
            let mut gfx = Gfx::new();
            engine_mode(&mut gfx, Subpixel::None);
            let mut new = row(pal, scale, FILL);
            let flat = shown(&row(pal, scale, FILL), pal, mica)[0];
            Painter::new(&mut new, &mut gfx, scale).over_chrome_ink(|p| {
                p.text(Face::Ui, 13.0, 34.0, 20.0, LABEL, pal.text, f32::INFINITY);
            });
            let mut want = Bitmap::new(new.width, new.height);
            want.clear(flat);
            Painter::new(&mut want, &mut gfx, scale).text(
                Face::Ui,
                13.0,
                34.0,
                20.0,
                LABEL,
                pal.text,
                f32::INFINITY,
            );
            let (got, want) = (shown(&new, pal, mica), shown_opaque(&want));
            let worst = got
                .iter()
                .zip(&want)
                .flat_map(|(g, w)| (0..3).map(move |i| g[i].abs_diff(w[i])))
                .max()
                .unwrap();
            assert!(
                worst <= 3,
                "dark {} scale {scale}: off by {worst}",
                pal.dark
            );
        }
    }
}

fn shown_opaque(bmp: &Bitmap) -> Vec<[u8; 3]> {
    bmp.pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| [b[2], b[1], b[0]])
        .collect()
}

#[test]
fn an_icon_in_the_scope_is_the_mask_laid_over_the_premultiplied_pixel() {
    for (pal, mica) in CASES {
        for scale in SCALES {
            let mut gfx = Gfx::new();
            let mut bmp = row(pal, scale, FILL);
            let base = bmp.clone();
            Painter::new(&mut bmp, &mut gfx, scale).icon_over_chrome(
                glyph::KEYBOARD,
                16.0,
                18.0,
                20.0,
                pal.text,
            );
            // The mask and its place, worked out again here.
            let side = 16.0 * scale;
            let mask = gfx.icon(glyph::KEYBOARD, side);
            let x0 = (18.0 * scale - side / 2.0).round() as i32 + mask.left;
            let y0 = (20.0 * scale - side / 2.0).round() as i32 + mask.top;
            let w = bmp.width as usize;
            let mut inked = 0;
            for (i, &cov) in mask.data.iter().enumerate() {
                let (x, y) = (x0 + (i % mask.width) as i32, y0 + (i / mask.width) as i32);
                let o = (y as usize * w + x as usize) * 4;
                let d = &base.pixels[o..o + 4];
                let n = &bmp.pixels[o..o + 4];
                let cov = cov as f32 / 255.0;
                let a = d[3] as f32 * (1.0 - cov) + 255.0 * cov;
                assert!((n[3] as f32 - a).abs() <= 1.01, "alpha at {x},{y}");
                for (k, ink) in [pal.text[2], pal.text[1], pal.text[0]]
                    .into_iter()
                    .enumerate()
                {
                    let c = d[k] as f32 * (1.0 - cov) + ink as f32 * cov;
                    assert!((n[k] as f32 - c).abs() <= 1.01, "channel {k} at {x},{y}");
                    assert!(n[k] <= n[3], "a valid premultiplied colour");
                }
                inked += (cov > 0.9) as u32;
            }
            assert!(inked > 10);
            // Seen over the backdrop, a full-coverage icon pixel is the ink itself.
            let seen = shown(&bmp, pal, mica);
            let hit = mask
                .data
                .iter()
                .position(|&c| c == 255)
                .expect("a solid pixel");
            let (x, y) = (
                x0 + (hit % mask.width) as i32,
                y0 + (hit / mask.width) as i32,
            );
            let s = seen[y as usize * w + x as usize];
            assert!((0..3).all(|i| s[i].abs_diff(pal.text[i]) <= 1), "{s:?}");
        }
    }
}

#[test]
fn outside_the_scope_and_on_opaque_or_chrome_pixels_the_drawing_is_the_ordinary_drawing() {
    for (pal, _) in CASES {
        for scale in SCALES {
            // Opaque ground, bare chrome ground, a fill at alpha 1 (opaque).
            let (w, h) = size(scale);
            let grounds: [Bitmap; 3] = {
                let mut opaque = Bitmap::new(w, h);
                opaque.clear(pal.pane);
                let mut chrome = Bitmap::new(w, h);
                chrome.clear(pal.bar);
                frost::mark(&mut chrome, (0, 0, w as i32, h as i32));
                [opaque, chrome, row(pal, scale, 1.0)]
            };
            for ground in grounds {
                let mut gfx = Gfx::new();
                let (mut a, mut b) = (ground.clone(), ground.clone());
                draw_row(&mut a, &mut gfx, pal, scale, false);
                draw_row(&mut b, &mut gfx, pal, scale, true);
                assert!(a.pixels == b.pixels);
                assert!(a.pixels != ground.pixels);
            }
            // Bare chrome keeps its mark under ink drawn in the scope.
            let mut gfx = Gfx::new();
            let mut chrome = Bitmap::new(w, h);
            chrome.clear(pal.bar);
            frost::mark(&mut chrome, (0, 0, w as i32, h as i32));
            draw_row(&mut chrome, &mut gfx, pal, scale, true);
            assert!(
                chrome
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[3] == MARK)
            );
        }
    }
}

#[test]
fn the_scope_ends_with_the_closure_and_nests() {
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    assert!(!p.ink_over_chrome);
    let out = p.over_chrome_ink(|p| {
        assert!(p.ink_over_chrome);
        p.over_chrome_ink(|p| assert!(p.ink_over_chrome));
        assert!(p.ink_over_chrome);
        7
    });
    assert_eq!(out, 7);
    assert!(!p.ink_over_chrome);
}

#[test]
fn nonsense_in_the_scope_draws_nothing_and_does_not_panic() {
    let mut bmp = row(&LIGHT, 1.0, FILL);
    let base = bmp.clone();
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    p.over_chrome_ink(|p| {
        assert_eq!(p.text(Face::Ui, 13.0, 1.0, 1.0, "", LIGHT.text, 50.0), 0.0);
        p.text(
            Face::Ui,
            f32::NAN,
            f32::NAN,
            f32::NAN,
            "x",
            LIGHT.text,
            f32::NAN,
        );
        p.icon(glyph::KEYBOARD, 0.0, 5.0, 5.0, LIGHT.text);
        p.icon("", 16.0, f32::INFINITY, 5.0, LIGHT.text);
    });
    assert!(bmp.pixels == base.pixels);
}

/// The sheets a person looks at: a hovered settings row (icon and label) on the over-chrome
/// fill, the ordinary calls above and the scope below, light and dark, at 100% and 150%,
/// each laid over Mica-like backdrop and enlarged three times. Written to
/// `C:/Users/kaank/Desktop/toolkit-specimens-2026-12-03/ask6/` (or `$MDS_SPECIMENS`).
#[test]
#[ignore]
fn over_chrome_ink_specimens() {
    let dir = std::env::var_os("MDS_SPECIMENS").map_or_else(
        || std::path::PathBuf::from("C:/Users/kaank/Desktop/toolkit-specimens-2026-12-03/ask6"),
        Into::into,
    );
    std::fs::create_dir_all(&dir).unwrap();
    for (pal, mica) in CASES {
        for scale in SCALES {
            let mut gfx = Gfx::new();
            let (w, h) = size(scale);
            let mut sheet = Bitmap::new(w * 3, (h * 2 + 4) * 3);
            sheet.clear(pal.page);
            for (n, new) in [false, true].into_iter().enumerate() {
                let mut bmp = row(pal, scale, 0.6);
                draw_row(&mut bmp, &mut gfx, pal, scale, new);
                let rgb = shown(&bmp, pal, mica);
                for y in 0..h * 3 {
                    for x in 0..w * 3 {
                        let c = rgb[((y / 3) * w + x / 3) as usize];
                        let o = (((y + n as u32 * (h + 2) * 3) * w * 3 + x) * 4) as usize;
                        sheet.pixels[o..o + 4].copy_from_slice(&[c[2], c[1], c[0], 255]);
                    }
                }
            }
            let name = format!(
                "ask6-{}-{}.png",
                if pal.dark { "dark" } else { "light" },
                (scale * 100.0) as u32
            );
            sheet.write_png(&dir.join(name)).unwrap();
        }
    }
}
