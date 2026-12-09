use super::*;
use mdshared_text::Bitmap;

const DELETE: char = '\u{E74D}';

#[test]
fn a_painter_with_fixed_fonts_has_no_system_icon_face() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../mdshared-text/testdata/fonts/fixed-regular.ttf");
    let fonts = mdshared_text::fixed_fonts(&[&path]).unwrap();
    let mut gfx = Gfx::with_fonts(&fonts);
    assert_eq!(gfx.system_icon_family(), None);
    assert!(!gfx.has_system_icon(DELETE));
    let mut bmp = Bitmap::new(24, 24);
    Painter::new(&mut bmp, &mut gfx, 1.0).system_icon(
        DELETE,
        16.0,
        Rect::new(0.0, 0.0, 24.0, 24.0),
        [255; 3],
    );
    assert!(bmp.pixels.iter().all(|&byte| byte == 0));
}

#[test]
fn a_missing_code_or_nonsense_size_box_or_scale_draws_nothing() {
    let mut gfx = Gfx::new();
    let mut bmp = Bitmap::new(32, 32);
    let box_ = Rect::new(2.0, 2.0, 24.0, 24.0);
    assert!(!gfx.has_system_icon('\u{10FFFF}'));
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    p.system_icon('\u{10FFFF}', 16.0, box_, [255; 3]);
    for size in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::MAX] {
        p.system_icon(DELETE, size, box_, [255; 3]);
    }
    for rect in [
        Rect::default(),
        Rect {
            w: f32::NAN,
            ..box_
        },
        Rect {
            y: f32::INFINITY,
            ..box_
        },
        Rect {
            x: f32::MAX,
            ..box_
        },
    ] {
        p.system_icon(DELETE, 16.0, rect, [255; 3]);
    }
    for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        p.scale = scale;
        p.system_icon(DELETE, 16.0, box_, [255; 3]);
    }
    assert!(bmp.pixels.iter().all(|&byte| byte == 0));
}

#[cfg(not(windows))]
#[test]
fn a_system_icon_draws_nothing_off_windows() {
    let mut gfx = Gfx::new();
    assert_eq!(gfx.system_icon_family(), None);
    assert!(!gfx.has_system_icon(DELETE));
    let mut bmp = Bitmap::new(32, 32);
    Painter::new(&mut bmp, &mut gfx, 1.5).system_icon(
        DELETE,
        16.0,
        Rect::new(2.0, 2.0, 20.0, 20.0),
        [255; 3],
    );
    assert!(bmp.pixels.iter().all(|&byte| byte == 0));
}

#[cfg(windows)]
const SIZES: [f32; 3] = [12.0, 16.0, 20.0];

#[cfg(windows)]
fn sprawl_codes() -> Vec<char> {
    let codes: Vec<char> = include_str!("../../../../docs/features/icon-face.md")
        .lines()
        .filter_map(|line| line.strip_prefix("| U+")?.split_whitespace().next())
        .map(|hex| char::from_u32(u32::from_str_radix(hex, 16).unwrap()).unwrap())
        .collect();
    assert_eq!(codes.len(), 45);
    assert!(codes.windows(2).all(|pair| pair[0] < pair[1]));
    codes
}

#[cfg(windows)]
#[test]
fn the_icon_ink_is_centered_unclipped_and_uses_one_coverage_at_each_size_and_scale() {
    let mut gfx = Gfx::new();
    let Some(family) = gfx.system_icon_family() else {
        eprintln!("Skipping icon pixels: neither Segoe icon family is available");
        return;
    };
    assert!(gfx.has_system_icon(DELETE));
    let codes = sprawl_codes();
    for code in codes {
        if !gfx.has_system_icon(code) {
            eprintln!("Skipping U+{:04X}: {family} has no glyph", code as u32);
            continue;
        }
        for scale in [1.0, 1.5] {
            for size in SIZES {
                let covered = Rect::new(26.0 - size / 2.0, 26.0 - size / 2.0, size, size);
                let roomy = Rect::new(covered.x - 4.0, covered.y - 4.0, size + 8.0, size + 8.0);
                let mut tight = Bitmap::new(80, 80);
                let mut loose = Bitmap::new(80, 80);
                // On complementary RGB colours, any disparity beyond rounding exposes
                // separate channel coverages even when the mask is drawn in a saturated ink.
                let bg = [0, 255, 0];
                let ink = [255, 0, 255];
                tight.clear(bg);
                loose.clear(bg);
                let mut p = Painter::new(&mut tight, &mut gfx, scale);
                let (l, t, r, b) = p.dev_rect(covered);
                p.system_icon(code, size, covered, ink);
                Painter::new(&mut loose, &mut gfx, scale).system_icon(code, size, roomy, ink);
                let case = format!("{family} U+{:04X}, {size} px at {scale}x", code as u32);
                if tight.pixels != loose.pixels {
                    assert!(
                        loose
                            .pixels
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .enumerate()
                            .any(|(index, pixel)| {
                                let (x, y) = ((index % 80) as i32, (index / 80) as i32);
                                pixel[..3] != bg && !(x >= l && x < r && y >= t && y < b)
                            }),
                        "shrunk ink that already fits: {case}"
                    );
                    let original_size = (size * scale).round() as u32;
                    assert!(
                        (1..original_size).rev().any(|smaller| {
                            loose.clear(bg);
                            Painter::new(&mut loose, &mut gfx, scale).system_icon(
                                code,
                                smaller as f32 / scale,
                                roomy,
                                ink,
                            );
                            tight.pixels == loose.pixels
                        }),
                        "ink differs from every smaller raster: {case}"
                    );
                }
                let (mut x0, mut y0, mut x1, mut y1) = (r, b, l, t);
                let mut antialiased = false;
                for (index, &[blue, green, red, alpha]) in
                    tight.pixels.as_chunks::<4>().0.iter().enumerate()
                {
                    assert_eq!(alpha, 255);
                    assert_eq!(blue, red, "blue and red coverage: {case}");
                    assert!(
                        (i32::from(blue) + i32::from(green) - 255).abs() <= 1,
                        "green coverage: {case}"
                    );
                    if [red, green, blue] != bg {
                        let x = (index % 80) as i32;
                        let y = (index / 80) as i32;
                        assert!(
                            x >= l && x < r && y >= t && y < b,
                            "outside the box: {case}"
                        );
                        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
                        antialiased |= (1..255).contains(&red);
                    }
                }
                assert!(x0 < x1 && y0 < y1, "no ink: {case}");
                if code == DELETE {
                    assert!(antialiased, "no antialiasing: {case}");
                }
                assert!((x0 + x1 - l - r).abs() <= 2, "horizontal centre: {case}");
                assert!((y0 + y1 - t - b).abs() <= 2, "vertical centre: {case}");
            }
        }
    }
}

/// `cargo test --release -p mdshared-ui system_icon_sheet -- --ignored --nocapture`
/// writes sheets with Sprawl's icons and stock glyphs under `target/specimen/`.
#[cfg(windows)]
#[test]
#[ignore]
fn system_icon_sheet() {
    use crate::gfx::Face;
    use crate::{glyph, theme};

    let mut gfx = Gfx::new();
    let Some(family) = gfx.system_icon_family() else {
        eprintln!("Skipping the icon sheets: neither Segoe icon family is available");
        return;
    };
    let codes = sprawl_codes();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    let pairs = [
        ('\u{E70D}', glyph::DOWN),
        ('\u{E711}', glyph::CLOSE),
        ('\u{E721}', glyph::SEARCH),
        ('\u{E768}', glyph::PLAY),
        ('\u{E8B7}', glyph::FOLDER),
    ];
    let cols = pairs.len();
    let column_width = 146.0;
    let w = column_width * cols as f32 + 16.0;
    let h = 128.0 + 54.0 * codes.len().div_ceil(cols) as f32;
    for (theme, pal) in [("light", theme::LIGHT), ("dark", theme::DARK)] {
        for (scale, percent) in [(1.0, 100), (1.5, 150)] {
            let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            bmp.clear(pal.page);
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            p.text(Face::Semibold, 15.0, 12.0, 24.0, family, pal.text, w);
            p.text(
                Face::Ui,
                11.0,
                12.0,
                46.0,
                "12, 16 and 20 px. Each pair shows the font icon beside a stock glyph.",
                pal.muted,
                w,
            );
            for (index, (code, path)) in pairs.into_iter().enumerate() {
                let x = 12.0 + column_width * index as f32;
                for (i, size) in SIZES.into_iter().enumerate() {
                    let cx = x + 10.0 + 48.0 * i as f32;
                    p.system_icon(code, size, Rect::new(cx - 12.0, 64.0, 24.0, 24.0), pal.text);
                    p.icon(path, size, cx + 23.0, 76.0, pal.text);
                }
            }
            p.fill(Rect::new(12.0, 92.0, w - 24.0, 1.0), pal.line);
            for (index, &code) in codes.iter().enumerate() {
                let x = 12.0 + column_width * (index % cols) as f32;
                let y = 112.0 + 54.0 * (index / cols) as f32;
                let label = format!("U+{:04X}", code as u32);
                p.text(Face::Mono, 10.0, x, y, &label, pal.muted, 110.0);
                for (i, size) in SIZES.into_iter().enumerate() {
                    p.system_icon(
                        code,
                        size,
                        Rect::new(x + 33.0 * i as f32, y + 3.0, 26.0, 26.0),
                        pal.text,
                    );
                }
            }
            let file = out.join(format!("system-icons-{theme}-{percent}.png"));
            bmp.write_png(&file).unwrap();
            eprintln!("{}", file.display());
        }
    }
}
