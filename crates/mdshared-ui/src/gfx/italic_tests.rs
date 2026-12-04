//! Italic text through the painter (K-italic): that a run styled italic leans in the interface
//! face, and the two ignored tests that compare upright drawing across commits and write the
//! specimens a person looks at.

use super::{Face, Gfx, MONO_FAMILY, Painter, Rect, Rgb, UI_FAMILY};
use mdshared_text::Bitmap;
use mdshared_text::text::Brush;
use parley::{
    Alignment, AlignmentOptions, FontFamily, FontStyle, FontWeight, Layout, LayoutContext,
    StyleProperty,
};

const GROUNDS: [(Rgb, Rgb); 2] = [
    ([251, 251, 251], [31, 31, 31]),
    ([32, 32, 32], [230, 230, 230]),
];

fn layout(
    family: &str,
    text: &str,
    size: f32,
    ink: Rgb,
    bold: bool,
    italic: bool,
) -> Layout<Brush> {
    let mut fonts = mdshared_text::shared_fonts();
    let mut layouts = LayoutContext::<Brush>::new();
    let mut b = layouts.ranged_builder(&mut fonts, text, 1.0, true);
    b.push_default(StyleProperty::FontFamily(FontFamily::from(family)));
    b.push_default(StyleProperty::FontSize(size));
    b.push_default(StyleProperty::Brush([ink[0], ink[1], ink[2], 255]));
    if bold {
        b.push_default(StyleProperty::FontWeight(FontWeight::BOLD));
    }
    if italic {
        b.push_default(StyleProperty::FontStyle(FontStyle::Italic));
    }
    let mut layout = b.build(text);
    layout.break_all_lines(None);
    layout.align(Alignment::Start, AlignmentOptions::default());
    layout
}

fn page(w: u32, h: u32, scale: f32, ground: Rgb, draw: impl FnOnce(&mut Painter<'_>)) -> Bitmap {
    let mut bmp = Bitmap::new(w, h);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(
            Rect::new(0.0, 0.0, w as f32 / scale, h as f32 / scale),
            ground,
        );
        draw(&mut p);
    }
    bmp
}

/// How far right the top third of the ink is of the bottom third, in device px.
fn lean(bmp: &Bitmap, ground: Rgb) -> f32 {
    let ink = |x: u32, y: u32| {
        let i = ((y * bmp.width + x) * 4) as usize;
        (0..3)
            .map(|c| (f32::from(bmp.pixels[i + 2 - c]) - f32::from(ground[c])).abs())
            .fold(0.0, f32::max)
    };
    let rows: Vec<u32> = (0..bmp.height)
        .filter(|&y| (0..bmp.width).any(|x| ink(x, y) > 8.0))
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

#[test]
fn italic_interface_and_mono_text_lean_at_every_scale_and_ground() {
    for scale in [1.0f32, 1.25, 1.5] {
        for (ground, fg) in GROUNDS {
            for family in [UI_FAMILY, MONO_FAMILY] {
                let mut leans = [0.0f32; 2];
                for (k, italic) in [false, true].into_iter().enumerate() {
                    let l = layout(family, "Hl|Il", 30.0 * scale, fg, false, italic);
                    let bmp = page(200, 90, scale, ground, |p| {
                        p.rich_text(&l, 8.0, 8.0);
                    });
                    leans[k] = lean(&bmp, ground);
                }
                let [upright, italic] = leans;
                assert!(
                    italic > upright + 1.5,
                    "{family} at {scale}: upright {upright}, italic {italic}"
                );
            }
        }
    }
}

/// Every upright scene of the interface (face, semibold, mono, rich text) at each scale on each
/// ground, hashed, written to `$MDS_UPRIGHT_DUMP`. Run at two commits and compare the files:
/// `MDS_UPRIGHT_DUMP=<file> cargo test --release -p mdshared-ui upright_dump -- --ignored`.
#[test]
#[ignore]
fn upright_dump() {
    let Some(path) = std::env::var_os("MDS_UPRIGHT_DUMP") else {
        panic!("set MDS_UPRIGHT_DUMP to the file to write");
    };
    let fnv = |bytes: &[u8]| {
        bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| {
            (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
        })
    };
    let mut out = String::new();
    for scale in [1.0f32, 1.25, 1.5] {
        for (n, (ground, fg)) in GROUNDS.into_iter().enumerate() {
            let text = "The quick brown fox, Hl|Il 0123 (jumps) over the lazy dog.";
            let rich = layout(UI_FAMILY, text, 15.0 * scale, fg, false, false);
            let rich_bold = layout(UI_FAMILY, text, 15.0 * scale, fg, true, false);
            let rich_mono = layout(MONO_FAMILY, text, 13.0 * scale, fg, false, false);
            let bmp = page(900, 220, scale, ground, |p| {
                p.text(Face::Ui, 14.0, 8.0, 14.0, text, fg, 800.0);
                p.text(Face::Semibold, 14.0, 8.0, 40.0, text, fg, 800.0);
                p.text(Face::Mono, 13.0, 8.0, 66.0, text, fg, 800.0);
                p.rich_text(&rich, 8.0, 84.0);
                p.rich_text(&rich_bold, 8.0, 110.0);
                p.rich_text(&rich_mono, 8.0, 136.0);
            });
            out += &format!("scale {scale} ground {n} {:#018x}\n", fnv(&bmp.pixels));
        }
    }
    std::fs::write(path, out).unwrap();
}

/// The sheets a person looks at: upright, italic and bold italic in the interface face, in the
/// rich-text path and in mono, light and dark, at 100% and 150%. Written to
/// `C:/Users/kaank/Desktop/toolkit-specimens-2026-12-03/k-italic/` (or `$MDS_SPECIMENS`).
#[test]
#[ignore]
fn italic_specimens() {
    let dir = std::env::var_os("MDS_SPECIMENS").map_or_else(
        || std::path::PathBuf::from("C:/Users/kaank/Desktop/toolkit-specimens-2026-12-03/k-italic"),
        Into::into,
    );
    std::fs::create_dir_all(&dir).unwrap();
    let text = "The quick brown fox jumps over the lazy dog. Hello, Illinois 0123";
    for scale in [1.0f32, 1.5] {
        for (n, (ground, fg)) in GROUNDS.into_iter().enumerate() {
            let bmp = page(
                (820.0 * scale) as u32,
                (330.0 * scale) as u32,
                scale,
                ground,
                |p| {
                    let mut y = 10.0;
                    for (family, name, size) in
                        [(UI_FAMILY, "interface", 16.0), (MONO_FAMILY, "mono", 14.0)]
                    {
                        for (label, bold, italic) in [
                            ("upright", false, false),
                            ("italic", false, true),
                            ("bold italic", true, true),
                        ] {
                            let l = layout(family, text, size * scale, fg, bold, italic);
                            p.rich_text(&l, 130.0, y);
                            p.text(
                                Face::Ui,
                                11.0,
                                10.0,
                                y + 11.0,
                                &format!("{name} {label}"),
                                fg,
                                115.0,
                            );
                            y += 30.0;
                        }
                        y += 14.0;
                    }
                    // The painter's own faces stay upright; this is what the toolkit draws by default.
                    p.text(Face::Ui, 16.0, 130.0, y + 11.0, text, fg, 680.0);
                    p.text(Face::Ui, 11.0, 10.0, y + 11.0, "Painter::text", fg, 115.0);
                    y += 40.0;
                    // A paragraph with an italic stretch inside, as a pasted Gmail line has.
                    let para =
                        "A sentence with an italic stretch in the middle of it, and more after.";
                    let from = para.find("italic").unwrap();
                    let mut fonts = mdshared_text::shared_fonts();
                    let mut layouts = LayoutContext::<Brush>::new();
                    let mut b = layouts.ranged_builder(&mut fonts, para, 1.0, true);
                    b.push_default(StyleProperty::FontFamily(FontFamily::from(UI_FAMILY)));
                    b.push_default(StyleProperty::FontSize(16.0 * scale));
                    b.push_default(StyleProperty::Brush([fg[0], fg[1], fg[2], 255]));
                    b.push(StyleProperty::FontStyle(FontStyle::Italic), from..from + 14);
                    let mut l = b.build(para);
                    l.break_all_lines(None);
                    p.rich_text(&l, 130.0, y);
                    p.text(Face::Ui, 11.0, 10.0, y + 11.0, "mixed run", fg, 115.0);
                },
            );
            bmp.write_png(&dir.join(format!(
                "italic-{}-{}.png",
                if n == 0 { "light" } else { "dark" },
                (scale * 100.0) as u32
            )))
            .unwrap();
        }
    }
}
