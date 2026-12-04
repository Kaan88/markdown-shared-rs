//! Upright text draws exactly as it did before italic was slanted (K-italic): the pixels of a
//! set of upright lines, in the repository's own test fonts (the same files on every system) and
//! the toolkit's own rasteriser, at the sizes of a 16 px face at scales 1, 1.25 and 1.5, on light
//! and dark grounds, in each antialiasing mode, hashed. The hashes were taken from the code of
//! commit dc4e428, which has no slant code, and must never change with the slant.

use mdshared_text::{Bitmap, Subpixel, TextEngine, fixed_fonts};
use parley::{Alignment, AlignmentOptions, FontFamily, LayoutContext, StyleProperty};
use std::path::{Path, PathBuf};

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("testdata/fonts")
        .join(name)
}

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// Every upright scene, as `(name, hash)`.
fn scenes() -> Vec<(String, u64)> {
    let files = [data("fixed-regular.ttf"), data("fixed-semibold.ttf")];
    let paths: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    let fonts = fixed_fonts(&paths).expect("the test fonts load");
    let text = "Hlx 0123 Agy.,; Hello";
    let mut out = Vec::new();
    for (ground, ink) in [
        ([255, 255, 255], [20, 20, 20, 255]),
        ([30, 30, 30], [235, 235, 235, 255]),
    ] {
        for sub in [Subpixel::Rgb, Subpixel::Bgr, Subpixel::None] {
            for weight in [400.0f32, 600.0] {
                for scale in [1.0f32, 1.25, 1.5] {
                    let mut context = fonts.font_context();
                    let mut layouts = LayoutContext::<[u8; 4]>::new();
                    let mut b = layouts.ranged_builder(&mut context, text, 1.0, true);
                    b.push_default(StyleProperty::FontFamily(FontFamily::from(
                        fonts.family_names()[0].as_str(),
                    )));
                    b.push_default(StyleProperty::FontSize(16.0 * scale));
                    b.push_default(StyleProperty::FontWeight(parley::FontWeight::new(weight)));
                    b.push_default(StyleProperty::Brush(ink));
                    let mut layout = b.build(text);
                    layout.break_all_lines(None);
                    layout.align(Alignment::Start, AlignmentOptions::default());
                    let mut engine = TextEngine::new(1 << 20);
                    engine.set_directwrite(false);
                    engine.set_subpixel(sub);
                    let mut bmp = Bitmap::new(480, 60);
                    bmp.clear(ground);
                    engine.draw_layout(&mut bmp, &layout, 5.25, 8.0);
                    out.push((
                        format!("{ground:?} {sub:?} {weight} {scale}"),
                        fnv(&bmp.pixels),
                    ));
                }
            }
        }
    }
    out
}

/// Hashes of `scenes()`, in order, taken at commit dc4e428.
const GOLDEN: &[u64] = &[
    0x6d995f7968b058b4,
    0x8ace11c27ce412bc,
    0x36f2ae80d999a9b8,
    0xc70eced5f4d0f589,
    0xcd68117abf1437ec,
    0x144365d0ae248fbd,
    0xcba47395f6901d24,
    0xfc311cdf61568c10,
    0x3e338fbb34596ff4,
    0x83c456ec8dff9109,
    0xc0a4e1f3c45f0f50,
    0xc54d3829ce0c4205,
    0x140cdf1a27d54a27,
    0xf6ad7b9a16a685f4,
    0xfd60a9f5bc00143f,
    0x3d1fdd02729bc24b,
    0x93aa6e2a6d11075c,
    0x22e93a709abc102d,
    0x817daa28f97b947b,
    0xcaa46ac6e518812e,
    0x2e9e0c291177de60,
    0x8f15b29c8ecaa83e,
    0x8cf0d379a9f4892e,
    0x3028e4f793330915,
    0xd3eb94506634bc83,
    0xb4355e7afa1f9df2,
    0xca59f0484afec42c,
    0xefbf8ff1aa48772e,
    0x4814aafc9ad67cea,
    0xde48e2fda8dcbbfd,
    0x78fcc01322e473be,
    0x9e19a4c9292add36,
    0x54f4713d2a344b52,
    0x8a7a90a49ad04f1e,
    0x24f55a7151028786,
    0x6b9d0128bad59df0,
];

#[test]
fn upright_text_is_drawn_as_before_the_slant() {
    let now = scenes();
    if GOLDEN.is_empty() {
        for (name, h) in &now {
            println!("{name} {h:#018x},");
        }
        panic!("no goldens yet");
    }
    assert_eq!(now.len(), GOLDEN.len());
    for ((name, h), g) in now.iter().zip(GOLDEN) {
        assert_eq!(h, g, "{name}");
    }
}
