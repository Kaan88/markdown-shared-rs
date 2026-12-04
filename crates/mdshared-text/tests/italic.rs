//! Italic text leans (K-italic): a run styled italic in a face with no italic is drawn with
//! parley's synthetic skew, a face with a real italic draws that, and neither moves an advance.
//! The repository's own test fonts (the same files on every system) have no italic; the Windows
//! system faces tell a real italic (Segoe UI) from a synthetic one (Segoe UI Variable Text), and
//! those tests skip where the fonts are absent. No test asserts a font's exact pixel width.

#[cfg(windows)]
use mdshared_text::shared_fonts;
use mdshared_text::{Bitmap, Subpixel, TextEngine, fixed_fonts};
use parley::{
    Alignment, AlignmentOptions, FontContext, FontFamily, FontStyle, Layout, LayoutContext,
    PositionedLayoutItem, StyleProperty,
};
use std::path::{Path, PathBuf};

const INK: [u8; 4] = [0, 0, 0, 255];

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("testdata/fonts")
        .join(name)
}

fn laid_out(
    mut context: FontContext,
    family: &str,
    text: &str,
    size: f32,
    italic: bool,
) -> Layout<[u8; 4]> {
    let mut layouts = LayoutContext::<[u8; 4]>::new();
    let mut b = layouts.ranged_builder(&mut context, text, 1.0, true);
    b.push_default(StyleProperty::FontFamily(FontFamily::from(family)));
    b.push_default(StyleProperty::FontSize(size));
    b.push_default(StyleProperty::Brush(INK));
    if italic {
        b.push_default(StyleProperty::FontStyle(FontStyle::Italic));
    }
    let mut layout = b.build(text);
    layout.break_all_lines(None);
    layout.align(Alignment::Start, AlignmentOptions::default());
    layout
}

fn test_font(text: &str, size: f32, italic: bool) -> Layout<[u8; 4]> {
    let files = [data("fixed-regular.ttf")];
    let paths: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    let fonts = fixed_fonts(&paths).expect("the test fonts load");
    laid_out(
        fonts.font_context(),
        fonts.family_names()[0].as_str(),
        text,
        size,
        italic,
    )
}

fn draw(layout: &Layout<[u8; 4]>, directwrite: bool, sub: Subpixel) -> Bitmap {
    let mut engine = TextEngine::new(1 << 20);
    engine.set_directwrite(directwrite);
    engine.set_subpixel(sub);
    let mut bmp = Bitmap::new(300, 90);
    bmp.clear([255, 255, 255]);
    engine.draw_layout(&mut bmp, layout, 10.0, 10.0);
    bmp
}

/// How far right of the bottom rows' ink the top rows' ink is, in px: the centroid of the top
/// third of the ink's rows minus that of the bottom third. Positive leans right.
fn lean(bmp: &Bitmap) -> f32 {
    let ink = |x: u32, y: u32| {
        let i = ((y * bmp.width + x) * 4) as usize;
        255.0 - f32::from(bmp.pixels[i..i + 3].iter().copied().min().unwrap_or(255))
    };
    let rows: Vec<u32> = (0..bmp.height)
        .filter(|&y| (0..bmp.width).any(|x| ink(x, y) > 0.0))
        .collect();
    let (first, last) = (rows[0], rows[rows.len() - 1]);
    let third = ((last - first + 1) / 3).max(1);
    let centroid = |from: u32, to: u32| {
        let (mut sum, mut weight) = (0.0, 0.0);
        for y in from..=to {
            for x in 0..bmp.width {
                sum += ink(x, y) * x as f32;
                weight += ink(x, y);
            }
        }
        sum / weight
    };
    centroid(first, first + third - 1) - centroid(last + 1 - third, last)
}

fn positions(layout: &Layout<[u8; 4]>) -> Vec<(u32, f32)> {
    let mut out = Vec::new();
    for line in layout.lines() {
        for item in line.items() {
            if let PositionedLayoutItem::GlyphRun(run) = item {
                out.extend(run.positioned_glyphs().map(|g| (g.id, g.x)));
            }
        }
    }
    out
}

fn modes() -> Vec<(bool, Subpixel)> {
    let mut v = vec![(false, Subpixel::Rgb), (false, Subpixel::None)];
    if cfg!(windows) {
        v.extend([(true, Subpixel::Rgb), (true, Subpixel::None)]);
    }
    v
}

#[test]
fn a_synthetic_italic_leans_and_an_upright_run_does_not() {
    let upright = test_font("lll", 48.0, false);
    let italic = test_font("lll", 48.0, true);
    for (dw, sub) in modes() {
        let (u, i) = (
            lean(&draw(&upright, dw, sub)),
            lean(&draw(&italic, dw, sub)),
        );
        assert!(u.abs() < 0.3, "upright leans {u} ({dw} {sub:?})");
        // 14 degrees is a quarter px of lean per px of height; the figure depends on the bar.
        assert!(i > 1.5, "italic leans only {i} ({dw} {sub:?})");
    }
}

#[test]
fn a_slant_moves_no_advance_or_caret_position() {
    for size in [13.0, 20.0, 48.0] {
        let (u, i) = (
            test_font("Hello lll", size, false),
            test_font("Hello lll", size, true),
        );
        assert_eq!(positions(&u), positions(&i), "{size}");
        assert_eq!(u.width(), i.width(), "{size}");
        assert_eq!(u.height(), i.height(), "{size}");
    }
}

#[test]
fn an_italic_cache_entry_is_not_an_upright_one() {
    // One engine draws the same glyph upright, italic, then upright again: the cache keeps
    // them apart.
    let (u, i) = (test_font("l", 48.0, false), test_font("l", 48.0, true));
    let mut engine = TextEngine::new(1 << 20);
    engine.set_directwrite(false);
    let mut shot = |layout: &Layout<[u8; 4]>| {
        let mut bmp = Bitmap::new(100, 90);
        bmp.clear([255, 255, 255]);
        engine.draw_layout(&mut bmp, layout, 10.0, 10.0);
        bmp.pixels
    };
    let (a, b, c) = (shot(&u), shot(&i), shot(&u));
    assert_ne!(a, b);
    assert_eq!(a, c);
}

#[cfg(windows)]
fn windows_font(file: &str) -> bool {
    std::env::var_os("WINDIR").is_some_and(|w| Path::new(&w).join("Fonts").join(file).exists())
}

#[test]
#[cfg(windows)]
fn segoe_ui_has_a_real_italic_and_segoe_ui_variable_text_is_slanted() {
    for (family, file, synthetic) in [
        ("Segoe UI", "segoeuii.ttf", false),
        ("Segoe UI Variable Text", "SegUIVar.ttf", true),
    ] {
        if !windows_font(file) {
            eprintln!("skipping {family}: {file} is absent");
            continue;
        }
        let upright = laid_out(shared_fonts(), family, "Hlil", 40.0, false);
        let italic = laid_out(shared_fonts(), family, "Hlil", 40.0, true);
        let skew = |l: &Layout<[u8; 4]>| {
            l.lines()
                .flat_map(|line| line.items())
                .find_map(|item| match item {
                    PositionedLayoutItem::GlyphRun(run) => Some(run.run().synthesis().skew()),
                    _ => None,
                })
                .expect("a run")
        };
        assert_eq!(skew(&upright), None, "{family}");
        // Whatever the system holds, a leaning face is drawn leaning, however it got there.
        assert_eq!(
            skew(&italic).is_some(),
            synthetic,
            "{family} skew {:?}",
            skew(&italic)
        );
        for (dw, sub) in modes() {
            let (u, i) = (
                lean(&draw(&upright, dw, sub)),
                lean(&draw(&italic, dw, sub)),
            );
            assert!(
                i > u + 2.0,
                "{family}: upright {u}, italic {i} ({dw} {sub:?})"
            );
        }
    }
}
