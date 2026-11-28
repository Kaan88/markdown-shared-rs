use super::super::{Face, Gfx, MONO_FAMILY, Painter, Rect, UI_FAMILY};
use mdshared_text::{Bitmap, FixedFonts, fixed_fonts};
use parley::{
    Alignment, AlignmentOptions, FontFamily, FontWeight, Layout, LayoutContext,
    PositionedLayoutItem, StyleProperty,
};
use std::path::{Path, PathBuf};

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../mdshared-text/testdata/fonts")
        .join(name)
}

/// The test fonts of `mdshared-text/testdata/fonts/gen.py`, by file name, in the order given.
fn fonts(names: &[&str]) -> FixedFonts {
    let files: Vec<PathBuf> = names.iter().map(|n| data(n)).collect();
    let paths: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    fixed_fonts(&paths).expect("the test fonts load")
}

fn three() -> FixedFonts {
    fonts(&[
        "fixed-regular.ttf",
        "fixed-semibold.ttf",
        "fixed-symbol.ttf",
    ])
}

/// `text` in `face` at 20 px, black on white, drawn with `gfx`.
fn drawn(gfx: &mut Gfx, face: Face, text: &str) -> Vec<u8> {
    let mut bmp = Bitmap::new(160, 40);
    {
        let mut p = Painter::new(&mut bmp, gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, 160.0, 40.0), [255, 255, 255]);
        p.text(face, 20.0, 4.0, 20.0, text, [0, 0, 0], 150.0);
    }
    bmp.pixels
}

fn inked(pixels: &[u8]) -> bool {
    pixels.chunks(4).any(|px| px[..3] != [255, 255, 255])
}

/// Each glyph of `layout`: its font's bytes, its id and where it stands.
fn glyphs(layout: &Layout<[u8; 4]>) -> Vec<(Vec<u8>, u32, u32, u32)> {
    let mut out = Vec::new();
    for line in layout.lines() {
        for item in line.items() {
            if let PositionedLayoutItem::GlyphRun(run) = item {
                let font = run.run().font().data.as_ref().to_vec();
                for g in run.positioned_glyphs() {
                    out.push((font.clone(), g.id, g.x.to_bits(), g.y.to_bits()));
                }
            }
        }
    }
    out
}

#[test]
fn a_face_asks_for_600_when_semibold_and_400_otherwise() {
    assert_eq!(Face::Semibold.weight(), 600.0);
    assert_eq!(Face::Ui.weight(), 400.0);
    assert_eq!(Face::Mono.weight(), 400.0);
}

#[test]
fn the_fixed_list_draws_the_first_files_glyphs_and_the_semibold_files_for_semibold() {
    let mut three = Gfx::with_fonts(&three());
    let mut regular = Gfx::with_fonts(&fonts(&["fixed-regular.ttf"]));
    let ui = drawn(&mut three, Face::Ui, "AxB");
    assert!(inked(&ui));
    assert_eq!(ui, drawn(&mut regular, Face::Ui, "AxB"));
    let semibold = drawn(&mut three, Face::Semibold, "AxB");
    let mut semibold_only = Gfx::with_fonts(&fonts(&["fixed-semibold.ttf"]));
    assert_ne!(semibold, ui, "the semibold file draws the semibold face");
    assert_eq!(semibold, drawn(&mut semibold_only, Face::Semibold, "AxB"));
}

#[test]
fn a_character_the_semibold_file_lacks_comes_from_the_regular_file_as_has_glyph_says() {
    let list = three();
    assert!(list.has_glyph(Face::Semibold.weight(), '\u{e9}'));
    let mut gfx = Gfx::with_fonts(&list);
    let semibold = drawn(&mut gfx, Face::Semibold, "\u{e9}");
    let notdef = drawn(&mut gfx, Face::Semibold, "\u{65e5}");
    assert!(inked(&semibold));
    assert_ne!(semibold, notdef, "it is not the .notdef box");
}

#[test]
fn a_character_no_file_has_is_the_first_families_notdef_and_nothing_from_outside() {
    let list = three();
    let mut gfx = Gfx::with_fonts(&list);
    let mut regular = Gfx::with_fonts(&fonts(&["fixed-regular.ttf"]));
    for face in [Face::Ui, Face::Semibold] {
        assert!(!list.has_glyph(face.weight(), '\u{65e5}'));
        let han = drawn(&mut gfx, face, "\u{65e5}");
        assert!(inked(&han), "the .notdef box is drawn");
        // Two characters no file has draw alike: both are the same .notdef.
        assert_eq!(han, drawn(&mut gfx, face, "\u{672c}"));
        assert_eq!(han, drawn(&mut gfx, face, "\u{1f600}"));
    }
    // With the regular file first, the regular face's .notdef is that file's, whatever follows.
    assert_eq!(
        drawn(&mut gfx, Face::Ui, "\u{65e5}"),
        drawn(&mut regular, Face::Ui, "\u{65e5}")
    );
}

#[test]
fn the_warning_mark_comes_from_the_last_file_that_has_it() {
    let list = three();
    let mut gfx = Gfx::with_fonts(&list);
    let mut symbol = Gfx::with_fonts(&fonts(&["fixed-symbol.ttf"]));
    for face in [Face::Ui, Face::Semibold] {
        assert!(list.has_glyph(face.weight(), '\u{26a0}'));
        let mark = drawn(&mut gfx, face, "\u{26a0}");
        assert_eq!(mark, drawn(&mut symbol, Face::Ui, "\u{26a0}"));
        assert_ne!(mark, drawn(&mut gfx, face, "\u{65e5}"));
    }
}

#[test]
fn the_monospace_face_lays_out_with_the_same_list() {
    let mut gfx = Gfx::with_fonts(&three());
    let text = "Ax \u{26a0} \u{65e5}";
    assert_eq!(
        drawn(&mut gfx, Face::Mono, text),
        drawn(&mut gfx, Face::Ui, text)
    );
}

#[test]
fn every_glyph_a_fixed_gfx_lays_out_comes_from_one_of_its_files() {
    let list = three();
    let files: Vec<Vec<u8>> = list
        .files()
        .iter()
        .map(|f| std::fs::read(f).unwrap())
        .collect();
    let mut gfx = Gfx::with_fonts(&list);
    let text = "C:\\\u{65e5}\u{672c}\\app.exe \u{26a0} \u{2022} \u{430} \u{1f600} \u{2764}\u{fe0f} \
        \u{627}\u{644} Segoe UI Inter sans-serif";
    for face in [Face::Ui, Face::Semibold, Face::Mono] {
        let layout = gfx.layout(face, 20.0, [0, 0, 0], 0.0, text);
        let all = glyphs(&layout);
        assert!(!all.is_empty());
        assert!(all.iter().all(|g| files.contains(&g.0)), "{face:?}");
    }
}

#[test]
fn a_fixed_gfx_holds_only_the_files_families_before_and_after_drawing() {
    let mut gfx = Gfx::with_fonts(&three());
    let ours = ["MDS Fixed Test", "MDS Fixed Test Symbol"];
    let mut names = gfx.family_names();
    names.sort();
    assert_eq!(
        names, ours,
        "a FontContext::new() would list the system's families"
    );
    for face in [Face::Ui, Face::Semibold, Face::Mono] {
        assert!(inked(&drawn(&mut gfx, face, "Ax \u{65e5} \u{1f600}")));
    }
    let mut names = gfx.family_names();
    names.sort();
    assert_eq!(names, ours, "drawing loaded nothing more");
}

/// The layout `Gfx::new` made before `with_fonts` existed, copied from it: the system's family
/// lists, the weight by face, the emoji runs.
fn old_layout(face: Face, size: f32, text: &str) -> Layout<[u8; 4]> {
    let mut fonts = mdshared_text::shared_fonts();
    let mut layouts = LayoutContext::<[u8; 4]>::new();
    let mut b = layouts.ranged_builder(&mut fonts, text, 1.0, true);
    let family = if face == Face::Mono {
        MONO_FAMILY
    } else {
        UI_FAMILY
    };
    b.push_default(StyleProperty::FontFamily(FontFamily::from(family)));
    b.push_default(StyleProperty::FontSize(size));
    let weight = if face == Face::Semibold { 600.0 } else { 400.0 };
    b.push_default(StyleProperty::FontWeight(FontWeight::new(weight)));
    b.push_default(StyleProperty::Brush([0, 0, 0, 255]));
    mdshared_text::push_emoji_runs(&mut b, text, family);
    let mut layout = b.build(text);
    layout.break_all_lines(None);
    layout.align(Alignment::Start, AlignmentOptions::default());
    layout
}

#[test]
fn gfx_new_lays_out_as_it_did_before_with_fonts_existed() {
    let mut gfx = Gfx::new();
    let text =
        "Delete 3 items \u{26a0} \u{2022} C:\\\u{65e5}\u{672c}\\app.exe \u{2764}\u{fe0f} \u{430}";
    for face in [Face::Ui, Face::Semibold, Face::Mono] {
        let now = gfx.layout(face, 20.0, [0, 0, 0], 0.0, text);
        assert_eq!(
            glyphs(&now),
            glyphs(&old_layout(face, 20.0, text)),
            "{face:?}"
        );
    }
}
