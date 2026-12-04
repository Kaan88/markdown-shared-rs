//! The avatar's look: the corner, the fills, high contrast, the letter taken from a name, and
//! the centring of the ink. None of these depends on the width of a font's glyphs; the centring
//! runs on the test fonts, whose glyphs are bars of known heights, on every system.

use super::*;
use crate::{
    controls::tests::{PALETTES, pixel},
    gfx::Gfx,
    theme::{DARK, LIGHT},
    tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT},
};
use mdshared_text::{Bitmap, FixedFonts, fixed_fonts};
use std::path::{Path, PathBuf};

const WHITE: Rgb = [255, 255, 255];
const BLACK: Rgb = [0, 0, 0];

/// The code of `draw_avatar` as it was before the look existed, copied verbatim.
fn old_draw_avatar(p: &mut Painter, pal: &Palette, r: Rect, avatar: Avatar<'_>) {
    if !sane(r) {
        return;
    }
    let d = r.w.min(r.h);
    let square = Rect::new(r.cx() - d / 2.0, r.cy() - d / 2.0, d, d);
    match avatar {
        Avatar::Initials(text) => {
            p.rbox(square, d / 2.0, pal.accent);
            let inside = square.inset(d * 0.15);
            let clip = p.clip(inside);
            p.text_center(
                Face::Semibold,
                (d * 0.38).min(40.0),
                inside,
                text,
                pal.on_accent,
            );
            p.restore(clip);
        }
        Avatar::Picture(picture) => picture.draw(p, square, d / 2.0, 1.0),
    }
}

fn fixed() -> FixedFonts {
    let files: Vec<PathBuf> = [
        "fixed-regular.ttf",
        "fixed-semibold.ttf",
        "fixed-symbol.ttf",
    ]
    .iter()
    .map(|n| {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../mdshared-text/testdata/fonts")
            .join(n)
    })
    .collect();
    let paths: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    fixed_fonts(&paths).expect("the test fonts load")
}

fn source(side: u32) -> Picture {
    let mut rgba = Vec::new();
    for y in 0..side {
        for x in 0..side {
            rgba.extend_from_slice(&[(x * 10) as u8, (y * 10) as u8, 120, 255]);
        }
    }
    avatar_picture(Image::new(side, side, rgba).unwrap()).unwrap()
}

/// A page of `pal`'s colour, 160 by 120 logical px, with `draw` on it.
fn page(gfx: &mut Gfx, pal: &Palette, scale: f32, draw: impl FnOnce(&mut Painter<'_>)) -> Bitmap {
    let mut bmp = Bitmap::new((160.0 * scale) as u32, (120.0 * scale) as u32);
    bmp.clear(pal.page);
    draw(&mut Painter::new(&mut bmp, gfx, scale));
    bmp
}

const SCALES: [f32; 2] = [1.0, 1.5];

#[test]
fn draw_avatar_draws_exactly_as_it_did_before_the_look_existed() {
    for pal in PALETTES {
        for scale in SCALES {
            for text in ["AL", "", "Q"] {
                let r = Rect::new(10.3, 8.6, 42.0, 42.0);
                let mut gfx = Gfx::new();
                let new = page(&mut gfx, &pal, scale, |p| {
                    draw_avatar(p, &pal, r, Avatar::Initials(text));
                });
                let old = page(&mut gfx, &pal, scale, |p| {
                    old_draw_avatar(p, &pal, r, Avatar::Initials(text));
                });
                assert_eq!(new.pixels, old.pixels, "{text:?} at {scale}");
            }
            let r = Rect::new(10.3, 8.6, 50.0, 42.0);
            let (mut a, mut b) = (source(24), source(24));
            let mut gfx = Gfx::new();
            let new = page(&mut gfx, &pal, scale, |p| {
                draw_avatar(p, &pal, r, Avatar::Picture(&mut a));
            });
            let old = page(&mut gfx, &pal, scale, |p| {
                old_draw_avatar(p, &pal, r, Avatar::Picture(&mut b));
            });
            assert_eq!(new.pixels, old.pixels, "picture at {scale}");
            let (mut c, mut d) = (source(24), source(24));
            let with = page(&mut gfx, &pal, scale, |p| {
                draw_avatar_with(p, &pal, r, Avatar::Picture(&mut c), AvatarLook::default());
            });
            assert_eq!(with.pixels, new.pixels, "picture with a default look");
            // The picture is the same in high contrast.
            let hc = page(&mut gfx, &pal, scale, |p| {
                let look = AvatarLook::new().high_contrast(true);
                draw_avatar_with(p, &pal, r, Avatar::Picture(&mut d), look);
            });
            assert_eq!(hc.pixels, new.pixels, "picture in high contrast");
        }
    }
}

#[test]
fn a_radius_gives_half_the_side_a_share_of_it_or_px_and_stays_within_zero_and_half() {
    assert_eq!(Radius::default(), Radius::Round);
    assert_eq!(Radius::Round.px(40.0), 20.0);
    assert_eq!(Radius::Share(0.25).px(40.0), 10.0);
    assert_eq!(Radius::Px(4.0).px(40.0), 4.0);
    for r in [Radius::Share(0.0), Radius::Px(0.0)] {
        assert_eq!(r.px(40.0), 0.0);
    }
    // Negative gives 0, more than half gives a circle.
    assert_eq!(Radius::Share(-0.3).px(40.0), 0.0);
    assert_eq!(Radius::Px(-4.0).px(40.0), 0.0);
    assert_eq!(Radius::Share(0.9).px(40.0), 20.0);
    assert_eq!(Radius::Px(99.0).px(40.0), 20.0);
    // Not a number or infinite: a circle, as Picture::draw does.
    for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(Radius::Share(v).px(40.0), 20.0, "{v}");
        assert_eq!(Radius::Px(v).px(40.0), 20.0, "{v}");
    }
    // A side with no size has no corner.
    for side in [0.0, -5.0, f32::NAN, f32::INFINITY] {
        for r in [Radius::Round, Radius::Share(0.5), Radius::Px(3.0)] {
            assert_eq!(r.px(side), 0.0, "{r:?} at {side}");
        }
    }
}

#[test]
fn the_builders_set_one_field_each_and_the_default_is_a_plain_circle() {
    let look = AvatarLook::new();
    assert_eq!(look, AvatarLook::default());
    assert_eq!(
        (look.radius, look.fill, look.ink, look.high_contrast),
        (Radius::Round, None, None, false)
    );
    let look = look
        .radius(Radius::Px(4.0))
        .fill([1, 2, 3])
        .ink([4, 5, 6])
        .high_contrast(true);
    assert_eq!(
        (look.radius, look.fill, look.ink, look.high_contrast),
        (Radius::Px(4.0), Some([1, 2, 3]), Some([4, 5, 6]), true)
    );
}

#[test]
fn a_share_of_023_at_40_is_the_tile_a_box_of_radius_9_2_makes() {
    for pal in PALETTES {
        for scale in SCALES {
            let r = Rect::new(12.4, 9.7, 40.0, 40.0);
            let mut gfx = Gfx::new();
            let tile = page(&mut gfx, &pal, scale, |p| {
                let look = AvatarLook::new().radius(Radius::Share(0.23));
                draw_avatar_with(p, &pal, r, Avatar::Initials(""), look);
            });
            let boxed = page(&mut gfx, &pal, scale, |p| {
                if button::high_contrast(&pal, false) {
                    p.frame(r, 9.2, pal.page, pal.text);
                } else {
                    p.rbox(r, 9.2, pal.accent);
                }
            });
            assert_eq!(tile.pixels, boxed.pixels, "{scale}");
        }
    }
}

#[test]
fn each_radius_rounds_the_corner_as_far_as_it_says() {
    let pal = LIGHT;
    let r = Rect::new(10.0, 10.0, 40.0, 40.0);
    let corner = |radius| {
        let mut gfx = Gfx::new();
        let bmp = page(&mut gfx, &pal, 1.0, |p| {
            draw_avatar_with(
                p,
                &pal,
                r,
                Avatar::Initials(""),
                AvatarLook::new().radius(radius),
            );
        });
        // The corner pixel, and the middle of the top edge.
        (pixel(&bmp, 10, 10), pixel(&bmp, 30, 10))
    };
    // Share(0) is a square: its corner is the fill. Round and a large Px are circles: their
    // corner is the page.
    assert_eq!(corner(Radius::Share(0.0)).0, pal.accent);
    assert_eq!(corner(Radius::Round).0, pal.page);
    assert_eq!(corner(Radius::Px(500.0)).0, pal.page);
    assert_eq!(corner(Radius::Px(f32::NAN)).0, pal.page);
    // A 4 px corner leaves the very corner pixel off the fill but the edge's middle on it.
    let (c, m) = corner(Radius::Px(4.0));
    assert_ne!(c, pal.accent);
    assert_eq!(m, pal.accent);
}

#[test]
fn a_fill_and_an_ink_replace_the_accent_and_its_ink() {
    let fonts = fixed();
    let mut gfx = Gfx::with_fonts(&fonts);
    let (fill, ink) = ([200, 30, 60], [250, 250, 20]);
    for pal in [LIGHT, DARK] {
        let r = Rect::new(10.0, 10.0, 40.0, 40.0);
        let bmp = page(&mut gfx, &pal, 1.0, |p| {
            let look = AvatarLook::new().fill(fill).ink(ink);
            draw_avatar_with(p, &pal, r, Avatar::Initials("W"), look);
        });
        // Beside the letter, inside the circle: the fill. A pixel of the letter: the ink.
        assert_eq!(pixel(&bmp, 30, 14), fill);
        let any = |c: Rgb| (0..120).any(|y| (0..160).any(|x| pixel(&bmp, x, y) == c));
        assert!(any(ink), "the ink shows");
        assert!(!any(pal.accent) && !any(pal.on_accent));
        // Without them it is the accent and its ink.
        let plain = page(&mut gfx, &pal, 1.0, |p| {
            draw_avatar_with(p, &pal, r, Avatar::Initials("W"), AvatarLook::new());
        });
        assert_eq!(pixel(&plain, 30, 14), pal.accent);
        assert!((0..120).any(|y| (0..160).any(|x| pixel(&plain, x, y) == pal.on_accent)));
    }
}

#[test]
fn high_contrast_is_the_page_in_a_text_frame_by_the_flag_or_by_the_palette() {
    let fonts = fixed();
    let mut gfx = Gfx::with_fonts(&fonts);
    let r = Rect::new(10.0, 10.0, 40.0, 40.0);
    let cases = [
        (LIGHT, true),
        (DARK, true),
        (HIGH_CONTRAST_LIGHT, false),
        (HIGH_CONTRAST_DARK, false),
        (HIGH_CONTRAST_LIGHT, true),
    ];
    for (pal, flag) in cases {
        for scale in SCALES {
            let draw = |gfx: &mut Gfx, look: AvatarLook| {
                page(gfx, &pal, scale, |p| {
                    draw_avatar_with(p, &pal, r, Avatar::Initials("W"), look);
                })
            };
            let base = AvatarLook::new()
                .radius(Radius::Px(4.0))
                .high_contrast(flag);
            let plain = draw(&mut gfx, base);
            let s = |v: f32| (v * scale) as usize;
            // The frame is pal.text where the edge is straight; inside it is pal.page.
            assert_eq!(pixel(&plain, s(30.0), s(10.0)), pal.text);
            assert_eq!(pixel(&plain, s(10.0), s(30.0)), pal.text);
            assert_eq!(pixel(&plain, s(30.0), s(14.0)), pal.page);
            let inked = |bmp: &Bitmap| {
                (0..bmp.height as usize).any(|y| {
                    (s(14.0)..s(46.0)).any(|x| pixel(bmp, x, y) == pal.text && y > s(14.0))
                        && y < s(46.0)
                })
            };
            assert!(inked(&plain), "the letter is in the text colour");
            // Fill and ink are ignored.
            let over = draw(&mut gfx, base.fill([255, 0, 0]).ink([0, 255, 0]));
            assert_eq!(over.pixels, plain.pixels, "overrides at {scale}");
        }
    }
    // A light palette without the flag is not high contrast.
    let plain = page(&mut gfx, &LIGHT, 1.0, |p| {
        draw_avatar_with(p, &LIGHT, r, Avatar::Initials(""), AvatarLook::new());
    });
    assert_eq!(pixel(&plain, 30, 30), LIGHT.accent);
}

#[test]
fn a_picture_is_prepared_once_for_each_size_and_scale_however_it_moves() {
    let pal = LIGHT;
    let sizes = [22.0f32, 28.0, 40.0];
    let base = source(24);
    let mut clones = [base.clone(), base.clone(), base];
    let mut gfx = Gfx::new();
    for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
        let before: Vec<u32> = clones.iter().map(Picture::prepares).collect();
        let mut frames = Vec::new();
        for dx in [0.3f32, 0.55, 0.8, 1.1, 4.3] {
            let mut bmp = Bitmap::new((160.0 * scale) as u32, (120.0 * scale) as u32);
            bmp.clear(pal.page);
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            for (i, (clone, side)) in clones.iter_mut().zip(sizes).enumerate() {
                let r = Rect::new(10.0 + dx + 45.0 * i as f32, 10.4, side, side);
                let look = AvatarLook::new().radius(Radius::Share(0.23));
                draw_avatar_with(&mut p, &pal, r, Avatar::Picture(clone), look);
            }
            frames.push(bmp);
        }
        for (clone, before) in clones.iter().zip(before) {
            assert_eq!(clone.prepares(), before + 1, "scale {scale}");
        }
        // The last frame is the first moved right by 4 logical px, a whole number of device px
        // at these scales: its pixels are the first's, shifted.
        let shift = (4.0 * scale) as usize;
        assert_eq!(shift as f32, 4.0 * scale);
        let width = frames[0].width as usize;
        for row in 0..frames[0].height as usize {
            let line = |f: &Bitmap| f.pixels[row * width * 4..(row + 1) * width * 4].to_vec();
            let (first, last) = (line(&frames[0]), line(&frames[4]));
            assert_eq!(
                first[..(width - shift) * 4],
                last[shift * 4..],
                "row {row} at {scale}"
            );
        }
    }
}

/// The columns and rows `[first, last]` of the pixels whose three channels together differ
/// from `ground` by more than 24 (the rule of the text tests), as device px edges.
fn ink_box(bmp: &Bitmap, ground: Rgb) -> Option<(i32, i32, i32, i32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for y in 0..bmp.height as usize {
        for x in 0..bmp.width as usize {
            let px = pixel(bmp, x, y);
            let d: i32 = (0..3)
                .map(|c| (i32::from(px[c]) - i32::from(ground[c])).abs())
                .sum();
            if d > 24 {
                let (x, y) = (x as i32, y as i32);
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
        }
    }
    (x0 < x1).then_some((x0, y0, x1, y1))
}

/// How far, in device px, the ink of `ch` drawn in a white square tile is from the middle of
/// the tile, by `draw`, on both axes.
fn off_centre(
    gfx: &mut Gfx,
    ch: char,
    side: f32,
    scale: f32,
    draw: impl FnOnce(&mut Painter<'_>, Rect, &str),
) -> (f32, f32) {
    let mut bmp = Bitmap::new((100.0 * scale) as u32, (100.0 * scale) as u32);
    bmp.clear(WHITE);
    let r = Rect::new(20.3, 19.6, side, side);
    let mut p = Painter::new(&mut bmp, gfx, scale);
    let (x0, y0, x1, y1) = p.dev_rect(Rect::new(
        r.cx() - side / 2.0,
        r.cy() - side / 2.0,
        side,
        side,
    ));
    draw(&mut p, r, &ch.to_string());
    let (ix0, iy0, ix1, iy1) = ink_box(&bmp, WHITE).expect("the letter shows");
    (
        (ix0 + ix1 - x0 - x1) as f32 / 2.0,
        (iy0 + iy1 - y0 - y1) as f32 / 2.0,
    )
}

fn white_tile(p: &mut Painter<'_>, r: Rect, text: &str) {
    let look = AvatarLook::new().fill(WHITE).ink(BLACK);
    draw_avatar_with(p, &WHITE_PAGE, r, Avatar::Initials(text), look);
}

const WHITE_PAGE: Palette = LIGHT;

#[test]
fn the_ink_of_every_digit_and_capital_is_within_half_a_device_pixel_of_the_middle() {
    let fonts = fixed();
    let mut gfx = Gfx::with_fonts(&fonts);
    for side in [22.0f32, 28.0, 40.0] {
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            for ch in ('0'..='9').chain('A'..='Z') {
                let (dx, dy) = off_centre(&mut gfx, ch, side, scale, white_tile);
                assert!(
                    dx.abs() <= 0.5 && dy.abs() <= 0.5,
                    "{ch} at {side} px, scale {scale}: off by ({dx}, {dy})"
                );
            }
        }
    }
}

#[test]
fn centring_by_the_line_box_leaves_a_short_bar_off_the_middle_which_the_test_can_see() {
    let fonts = fixed();
    let mut gfx = Gfx::with_fonts(&fonts);
    // "." is a short bar on the baseline in the test font.
    let line_box = |p: &mut Painter<'_>, r: Rect, text: &str| {
        let d = r.w.min(r.h);
        p.text_center(Face::Semibold, d * 0.46, r, text, BLACK);
    };
    let (_, dy) = off_centre(&mut gfx, '.', 40.0, 1.0, line_box);
    assert!(dy.abs() > 0.5, "the control sits {dy} px off");
    let (dx, dy) = off_centre(&mut gfx, '.', 40.0, 1.0, white_tile);
    assert!(dx.abs() <= 0.5 && dy.abs() <= 0.5);
}

#[cfg(windows)]
#[test]
fn with_the_system_face_the_ink_of_digits_and_capitals_is_within_half_a_device_pixel() {
    let mut gfx = Gfx::new();
    for side in [22.0f32, 28.0, 40.0] {
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            for ch in ('0'..='9').chain('A'..='Z') {
                let (dx, dy) = off_centre(&mut gfx, ch, side, scale, white_tile);
                assert!(
                    dx.abs() <= 0.5 && dy.abs() <= 0.5,
                    "{ch} at {side} px, scale {scale}: off by ({dx}, {dy})"
                );
            }
        }
    }
}

#[test]
fn initial_takes_the_first_letter_or_digit_whole() {
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}";
    let cases = [
        ("visual studio", "V"),
        ("7-Zip", "7"),
        ("(x86) foo", "X"),
        ("\u{df}eta", "\u{df}"),
        ("e\u{301}clair", "E\u{301}"),
        ("\u{1c6}", "\u{1c4}"),
        ("\u{65e5}\u{672c}", "\u{65e5}"),
        ("\u{1f98a}", "\u{1f98a}"),
        (family, family),
        ("!!", "!"),
        ("", ""),
        ("   ", ""),
        ("  \t ", ""),
        ("  !a", "A"),
    ];
    for (name, want) in cases {
        assert_eq!(initial(name), want, "{name:?}");
    }
}

#[test]
fn nonsense_rectangles_draw_nothing() {
    let pal = LIGHT;
    let rects = [
        Rect::new(f32::NAN, 5.0, 40.0, 40.0),
        Rect::new(5.0, 5.0, f32::INFINITY, 40.0),
        Rect::new(5.0, 5.0, 40.0, f32::NEG_INFINITY),
        Rect::new(5.0, 5.0, 0.0, 40.0),
        Rect::new(5.0, 5.0, 40.0, -3.0),
    ];
    let mut gfx = Gfx::new();
    let blank = page(&mut gfx, &pal, 1.0, |_| {});
    for r in rects {
        for look in [AvatarLook::new(), AvatarLook::new().high_contrast(true)] {
            let mut pic = source(24);
            let drawn = page(&mut gfx, &pal, 1.0, |p| {
                draw_avatar_with(p, &pal, r, Avatar::Initials("A"), look);
                draw_avatar_with(p, &pal, r, Avatar::Picture(&mut pic), look);
            });
            assert_eq!(drawn.pixels, blank.pixels, "{r:?}");
        }
    }
}

#[test]
fn ink_centred_text_that_is_empty_blank_or_not_a_size_draws_nothing() {
    let fonts = fixed();
    let mut gfx = Gfx::with_fonts(&fonts);
    let blank = page(&mut gfx, &LIGHT, 1.0, |_| {});
    let r = Rect::new(10.0, 10.0, 40.0, 40.0);
    let cases: [(f32, Rect, &str); 8] = [
        (16.0, r, ""),
        (16.0, r, " "),
        (f32::NAN, r, "W"),
        (f32::INFINITY, r, "W"),
        (0.0, r, "W"),
        (-4.0, r, "W"),
        (16.0, Rect::new(f32::NAN, 0.0, 40.0, 40.0), "W"),
        (16.0, Rect::new(0.0, 0.0, f32::INFINITY, 40.0), "W"),
    ];
    for (size, rect, text) in cases {
        let drawn = page(&mut gfx, &LIGHT, 1.0, |p| {
            p.text_ink_center(Face::Semibold, size, rect, text, BLACK);
        });
        assert_eq!(drawn.pixels, blank.pixels, "{size} {text:?}");
    }
    // And a real one does draw, so the cases above are not blank for another reason.
    let drawn = page(&mut gfx, &LIGHT, 1.0, |p| {
        p.text_ink_center(Face::Semibold, 16.0, r, "W", BLACK);
    });
    assert_ne!(drawn.pixels, blank.pixels);
}

#[test]
fn ink_centred_text_is_clipped_to_the_clip() {
    let fonts = fixed();
    let mut gfx = Gfx::with_fonts(&fonts);
    let drawn = page(&mut gfx, &LIGHT, 1.0, |p| {
        let _ = p.clip(Rect::new(0.0, 0.0, 5.0, 5.0));
        p.text_ink_center(
            Face::Semibold,
            16.0,
            Rect::new(10.0, 10.0, 40.0, 40.0),
            "W",
            BLACK,
        );
    });
    let blank = page(&mut gfx, &LIGHT, 1.0, |_| {});
    assert_eq!(drawn.pixels, blank.pixels);
}

/// Writes the avatar sheets for a person to look at:
/// `TK19_SPECIMEN_DIR=<dir> cargo test --release -p mdshared-ui tk19_avatar_specimen -- --ignored`.
#[test]
#[ignore = "writes the specimen PNGs for visual review"]
fn tk19_avatar_specimen() {
    let dir = std::env::var_os("TK19_SPECIMEN_DIR").map_or_else(
        || PathBuf::from("target/specimen/tk19-avatar"),
        PathBuf::from,
    );
    std::fs::create_dir_all(&dir).unwrap();
    let palettes = [
        ("light", LIGHT, false),
        ("dark", DARK, false),
        ("hc-light", HIGH_CONTRAST_LIGHT, true),
        ("hc-dark", HIGH_CONTRAST_DARK, true),
    ];
    for (name, pal, hc) in palettes {
        for (scale, tag) in [(1.0f32, "100"), (1.5, "150"), (3.0, "300")] {
            let (w, h) = (560.0f32, 330.0f32);
            let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            bmp.clear(pal.page);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            let shapes = [
                ("Share 0.23", Radius::Share(0.23)),
                ("Round", Radius::Round),
                ("Px 4", Radius::Px(4.0)),
            ];
            let publishers = [
                ([0x1f, 0x6f, 0xeb], "V"),
                ([0xb0, 0x2a, 0x37], "7"),
                ([0x1a, 0x7f, 0x37], "Q"),
                ([0x82, 0x50, 0xdf], "W"),
                ([0x9a, 0x67, 0x00], "\u{df}"),
            ];
            let mut y = 12.0;
            for (label, radius) in shapes {
                p.text(Face::Ui, 11.0, 12.0, y + 20.0, label, pal.muted, 80.0);
                let mut x = 100.0;
                for side in [22.0, 28.0, 40.0] {
                    // The caller's own publisher colours, white ink.
                    for (fill, text) in publishers {
                        let look = AvatarLook::new()
                            .radius(radius)
                            .fill(fill)
                            .ink(WHITE)
                            .high_contrast(hc);
                        let r = Rect::new(x, y + 20.0 - side / 2.0, side, side);
                        draw_avatar_with(&mut p, &pal, r, Avatar::Initials(text), look);
                        x += side + 6.0;
                    }
                    x += 8.0;
                }
                y += 56.0;
            }
            // The accent default, then pictures, then the old call for comparison.
            p.text(Face::Ui, 11.0, 12.0, y + 20.0, "Accent", pal.muted, 80.0);
            let mut x = 100.0;
            for side in [22.0, 28.0, 40.0] {
                for text in ["V", "AL", ""] {
                    let look = AvatarLook::new()
                        .radius(Radius::Share(0.23))
                        .high_contrast(hc);
                    let r = Rect::new(x, y + 20.0 - side / 2.0, side, side);
                    draw_avatar_with(&mut p, &pal, r, Avatar::Initials(text), look);
                    x += side + 6.0;
                }
                x += 8.0;
            }
            y += 56.0;
            p.text(Face::Ui, 11.0, 12.0, y + 20.0, "Picture", pal.muted, 80.0);
            let mut x = 100.0;
            let base = source(24);
            for radius in [Radius::Share(0.23), Radius::Round, Radius::Px(4.0)] {
                for side in [22.0, 28.0, 40.0] {
                    let mut pic = base.clone();
                    let r = Rect::new(x, y + 20.0 - side / 2.0, side, side);
                    let look = AvatarLook::new().radius(radius).high_contrast(hc);
                    draw_avatar_with(&mut p, &pal, r, Avatar::Picture(&mut pic), look);
                    x += side + 6.0;
                }
                x += 8.0;
            }
            y += 56.0;
            p.text(
                Face::Ui,
                11.0,
                12.0,
                y + 20.0,
                "draw_avatar",
                pal.muted,
                80.0,
            );
            let mut x = 100.0;
            for side in [22.0, 28.0, 40.0] {
                for text in ["V", "AL"] {
                    let r = Rect::new(x, y + 20.0 - side / 2.0, side, side);
                    draw_avatar(&mut p, &pal, r, Avatar::Initials(text));
                    x += side + 6.0;
                }
                x += 8.0;
            }
            bmp.write_png(&dir.join(format!("tk19-avatar-{name}-{tag}.png")))
                .unwrap();
        }
    }
}
