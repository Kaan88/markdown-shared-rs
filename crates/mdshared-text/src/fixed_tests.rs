use super::*;
use parley::fontique::{FallbackKey, GenericFamily, Script};
use parley::{Alignment, AlignmentOptions, FontWeight, Layout, LayoutContext, StyleProperty};

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("testdata/fonts")
        .join(name)
}

/// The three test fonts of `testdata/fonts/gen.py`, in the order a caller like Purge lists
/// them: regular, semibold, symbol.
fn three() -> FixedFonts {
    let files = [
        data("fixed-regular.ttf"),
        data("fixed-semibold.ttf"),
        data("fixed-symbol.ttf"),
    ];
    let paths: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    fixed_fonts(&paths).expect("the test fonts load")
}

/// `text` laid out on one line with `fonts` at `weight`, as `Gfx::with_fonts` lays it out.
fn layout(fonts: &FixedFonts, weight: f32, text: &str) -> Layout<[u8; 4]> {
    let mut context = fonts.font_context();
    let mut layouts = LayoutContext::<[u8; 4]>::new();
    let mut b = layouts.ranged_builder(&mut context, text, 1.0, true);
    b.push_default(StyleProperty::FontFamily(fonts.families()));
    b.push_default(StyleProperty::FontSize(20.0));
    b.push_default(StyleProperty::FontWeight(FontWeight::new(weight)));
    let mut layout = b.build(text);
    layout.break_all_lines(None);
    layout.align(Alignment::Start, AlignmentOptions::default());
    layout
}

/// Every glyph of `layout`: the bytes of the font it was drawn from, and its glyph id.
fn glyphs(layout: &Layout<[u8; 4]>) -> Vec<(Vec<u8>, u32)> {
    let mut out = Vec::new();
    for line in layout.lines() {
        for item in line.items() {
            if let parley::PositionedLayoutItem::GlyphRun(run) = item {
                let font = run.run().font().data.as_ref().to_vec();
                for g in run.positioned_glyphs() {
                    out.push((font.clone(), g.id));
                }
            }
        }
    }
    out
}

#[test]
fn an_empty_list_is_an_error_of_its_own() {
    assert!(matches!(fixed_fonts(&[]), Err(FixedFontsError::Empty)));
    assert_eq!(
        FixedFontsError::Empty.to_string(),
        "the list of font files is empty"
    );
}

#[test]
fn a_missing_file_is_a_read_error_that_names_it() {
    let missing = data("no-such-font.ttf");
    match fixed_fonts(&[&data("fixed-regular.ttf"), &missing]) {
        Err(FixedFontsError::Read { file, error }) => {
            assert_eq!(file, missing);
            assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
        }
        other => panic!("expected a read error, got {other:?}"),
    }
}

#[test]
fn a_file_that_cannot_be_read_is_a_read_error_and_not_a_shorter_list() {
    // A folder opens on no system as a file to read whole.
    let folder = data("");
    match fixed_fonts(&[&data("fixed-regular.ttf"), &folder]) {
        Err(FixedFontsError::Read { file, .. }) => assert_eq!(file, folder),
        other => panic!("expected a read error, got {other:?}"),
    }
}

#[test]
fn a_file_that_is_not_a_font_is_said_so_even_after_good_ones() {
    let bad = data("not-a-font.ttf");
    match fixed_fonts(&[&data("fixed-regular.ttf"), &bad, &data("fixed-symbol.ttf")]) {
        Err(FixedFontsError::NotAFont { file }) => assert_eq!(file, bad),
        other => panic!("expected not a font, got {other:?}"),
    }
    let source = fixed_fonts(&[&data("gen.py")]).unwrap_err();
    assert!(matches!(source, FixedFontsError::NotAFont { .. }));
    assert!(std::error::Error::source(&source).is_none());
}

#[test]
fn the_families_are_the_files_own_once_each_in_the_order_of_the_files() {
    let fonts = three();
    assert_eq!(
        fonts.family_names(),
        ["MDS Fixed Test", "MDS Fixed Test Symbol"]
    );
    assert_eq!(fonts.files().len(), 3);
    let reversed = fixed_fonts(&[
        &data("fixed-symbol.ttf"),
        &data("fixed-semibold.ttf"),
        &data("fixed-regular.ttf"),
        &data("fixed-symbol.ttf"),
    ])
    .unwrap();
    assert_eq!(
        reversed.family_names(),
        ["MDS Fixed Test Symbol", "MDS Fixed Test"],
        "a file listed twice adds nothing"
    );
    let FontFamily::List(list) = fonts.families() else {
        panic!("the family list is a list of names");
    };
    assert_eq!(
        list.as_ref(),
        [
            FontFamilyName::Named("MDS Fixed Test".into()),
            FontFamilyName::Named("MDS Fixed Test Symbol".into())
        ]
    );
    let shown = format!("{fonts:?}");
    assert!(shown.contains("files: 3") && shown.contains("MDS Fixed Test Symbol"));
    assert!(!shown.contains(".ttf"), "no path is printed: {shown}");
}

#[test]
fn the_collection_resolves_no_family_outside_the_list() {
    let mut context = three().font_context();
    let names: Vec<String> = context
        .collection
        .family_names()
        .map(str::to_string)
        .collect();
    assert_eq!(names.len(), 2, "only the files' families: {names:?}");
    for name in [
        "Segoe UI",
        "Segoe UI Variable Text",
        "Segoe UI Symbol",
        "Segoe UI Emoji",
        "Inter",
        "Noto Sans",
        "DejaVu Sans",
        "Arial",
        "Microsoft YaHei",
        "Cascadia Mono",
    ] {
        assert!(context.collection.family_id(name).is_none(), "{name}");
    }
    for generic in [
        GenericFamily::SansSerif,
        GenericFamily::Serif,
        GenericFamily::Monospace,
        GenericFamily::SystemUi,
        GenericFamily::Emoji,
    ] {
        assert_eq!(context.collection.generic_families(generic).count(), 0);
    }
    for script in [b"Latn", b"Hani", b"Zyyy", b"Cyrl", b"Arab"] {
        let key = FallbackKey::new(Script::from_bytes(*script), None);
        assert_eq!(context.collection.fallback_families(key).count(), 0);
    }
}

#[test]
fn every_glyph_of_any_text_comes_from_one_of_the_files() {
    let fonts = three();
    let files: Vec<Vec<u8>> = fonts
        .files()
        .iter()
        .map(|f| std::fs::read(f).unwrap())
        .collect();
    let text = "Ax \u{e9} \u{430}\u{442} \u{26a0} \u{2022} \u{65e5}\u{672c} \u{1f600} \u{2764}\u{fe0f} \
        \u{627}\u{644} \u{915}\u{94d}\u{937} \u{1d11e} 1\u{fe0f}\u{20e3}";
    for weight in [400.0, 600.0, 700.0] {
        let all = glyphs(&layout(&fonts, weight, text));
        assert!(!all.is_empty());
        for (font, _) in &all {
            assert!(files.contains(font), "a glyph from a font outside the list");
        }
    }
}

#[test]
fn a_character_no_file_has_is_the_first_familys_notdef() {
    let fonts = three();
    let regular = std::fs::read(data("fixed-regular.ttf")).unwrap();
    let semibold = std::fs::read(data("fixed-semibold.ttf")).unwrap();
    for (weight, file) in [(400.0, &regular), (600.0, &semibold)] {
        for c in ['\u{65e5}', '\u{1f600}', '\u{627}'] {
            let all = glyphs(&layout(&fonts, weight, &c.to_string()));
            assert_eq!(all, [(file.clone(), 0)], "{c:?} at {weight}");
            assert!(!fonts.has_glyph(weight, c));
        }
    }
}

#[test]
fn has_glyph_says_what_the_layout_draws_at_both_weights() {
    let fonts = three();
    let symbol = std::fs::read(data("fixed-symbol.ttf")).unwrap();
    let regular = std::fs::read(data("fixed-regular.ttf")).unwrap();
    let mut chars: Vec<char> = (0x21u8..0x7f).map(char::from).collect();
    chars.extend([
        '\u{e9}',
        '\u{430}',
        '\u{26a0}',
        '\u{2022}',
        '\u{b7}',
        '\u{65e5}',
        '\u{1f600}',
    ]);
    for weight in [400.0, 600.0] {
        for &c in &chars {
            let all = glyphs(&layout(&fonts, weight, &c.to_string()));
            assert_eq!(all.len(), 1, "{c:?}");
            let drawn = all[0].1 != 0;
            assert_eq!(fonts.has_glyph(weight, c), drawn, "{c:?} at {weight}");
        }
    }
    // The semibold file has no U+00E9; at 600 the layout takes it from the regular file of the
    // same family, and has_glyph says so.
    assert!(fonts.has_glyph(600.0, '\u{e9}'));
    let e = glyphs(&layout(&fonts, 600.0, "\u{e9}"));
    assert_eq!(e[0].0, regular);
    // U+26A0 is only in the last file.
    assert!(fonts.has_glyph(400.0, '\u{26a0}') && fonts.has_glyph(600.0, '\u{26a0}'));
    assert_eq!(glyphs(&layout(&fonts, 600.0, "\u{26a0}"))[0].0, symbol);
    for c in [
        'A', 'x', '~', '0', '\u{b7}', '\u{430}', '\u{2022}', '\u{26a0}',
    ] {
        assert!(
            fonts.has_glyph(400.0, c) && fonts.has_glyph(600.0, c),
            "{c:?}"
        );
    }
    for c in ['\u{65e5}', '\u{1f600}', '\u{627}', '\u{2764}'] {
        assert!(
            !fonts.has_glyph(400.0, c) && !fonts.has_glyph(600.0, c),
            "{c:?}"
        );
    }
}

#[test]
fn a_weight_that_is_not_a_number_asks_for_the_regular_one() {
    let fonts = three();
    for w in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -5.0,
        0.0,
        5000.0,
    ] {
        assert!(fonts.has_glyph(w, 'A'));
        assert!(fonts.has_glyph(w, '\u{e9}'));
        assert!(!fonts.has_glyph(w, '\u{65e5}'));
    }
}

#[test]
fn the_fonts_are_shared_across_threads_and_clones() {
    fn send_sync<T: Send + Sync + Clone>() {}
    send_sync::<FixedFonts>();
    let fonts = three();
    let clone = fonts.clone();
    assert!(Arc::ptr_eq(&fonts.inner, &clone.inner));
    let answer = std::thread::spawn(move || clone.has_glyph(400.0, '\u{26a0}'))
        .join()
        .unwrap();
    assert!(answer);
}

#[test]
fn making_and_using_fixed_fonts_never_enumerates_the_systems_fonts() {
    std::thread::spawn(|| {
        let fonts = three();
        assert!(fonts.has_glyph(400.0, 'A'));
        let _ = glyphs(&layout(&fonts, 400.0, "Ax \u{65e5}"));
        assert!(
            !crate::fonts::shared_fonts_loaded(),
            "this thread enumerated them"
        );
        let _ = crate::shared_fonts();
        assert!(crate::fonts::shared_fonts_loaded());
    })
    .join()
    .unwrap();
}

#[test]
fn a_copy_of_the_context_changed_by_its_caller_changes_no_other() {
    let fonts = three();
    let mut copy = fonts.font_context();
    copy.collection
        .set_generic_families(GenericFamily::SansSerif, std::iter::empty());
    copy.collection.clear();
    assert_eq!(copy.collection.family_names().count(), 0);
    assert_eq!(fonts.font_context().collection.family_names().count(), 2);
    assert!(fonts.has_glyph(400.0, 'A'));
}

/// A list of one range (clippy reads `[a..b]` as a mistaken range of numbers).
fn one(r: std::ops::Range<usize>) -> Vec<std::ops::Range<usize>> {
    std::iter::once(r).collect()
}

#[test]
fn undrawn_sees_a_cluster_no_single_file_covers_where_has_glyph_cannot() {
    let fonts = three();
    for weight in [400.0, 600.0] {
        // x is in the regular file only, U+20DD in the symbol file only: each character alone
        // is drawable, the cluster is not.
        assert!(fonts.has_glyph(weight, 'x') && fonts.has_glyph(weight, '\u{20dd}'));
        let text = "x\u{20dd}";
        let all = glyphs(&layout(&fonts, weight, text));
        assert!(all.iter().any(|g| g.1 == 0), "the layout draws a .notdef");
        assert_eq!(fonts.undrawn(weight, text), one(0..text.len()));
        // The symbol file has A and the mark, so that cluster is drawn whole.
        assert!(fonts.undrawn(weight, "A\u{20dd}").is_empty());
        // In a line, only the cluster is reported, and two missing neighbours join.
        let line = "C:\\x\u{20dd}\\app \u{65e5}\u{672c}.";
        let x = line.find('x').unwrap();
        let han = line.find('\u{65e5}').unwrap();
        assert_eq!(
            fonts.undrawn(weight, line),
            [x..x + 4, han..han + 6],
            "at {weight}"
        );
    }
}

#[test]
fn undrawn_agrees_with_the_layout_and_is_empty_for_what_the_files_draw() {
    let fonts = three();
    assert!(fonts.undrawn(400.0, "").is_empty());
    assert!(
        fonts
            .undrawn(400.0, "Delete 3 items? \u{26a0} \u{2022} \u{b7} \u{2026}")
            .is_empty()
    );
    assert!(fonts.undrawn(600.0, "\u{e9}\u{430}").is_empty());
    assert!(
        fonts.undrawn(400.0, "two\nlines").is_empty(),
        "a line break is not reported"
    );
    assert_eq!(fonts.undrawn(f32::NAN, "a\u{1f600}"), one(1..5));
    // Against the layout, character by character over a mixed line.
    let text = "Ax\u{e9} \u{430}\u{20dd} \u{65e5} \u{26a0}\u{fe0f} \u{627}\u{644}";
    for weight in [400.0, 600.0] {
        let reported = fonts.undrawn(weight, text);
        let mut context = fonts.font_context();
        let mut layouts = LayoutContext::<[u8; 4]>::new();
        let mut b = layouts.ranged_builder(&mut context, text, 1.0, true);
        b.push_default(StyleProperty::FontFamily(fonts.families()));
        b.push_default(StyleProperty::FontWeight(FontWeight::new(weight)));
        let mut l = b.build(text);
        l.break_all_lines(None);
        for line in l.lines() {
            for run in line.runs() {
                for cluster in run.clusters() {
                    let r = cluster.text_range();
                    let notdef = cluster.glyphs().any(|g| g.id == 0);
                    let inside = reported
                        .iter()
                        .any(|x| x.start <= r.start && r.end <= x.end);
                    assert_eq!(notdef, inside, "{:?} at {weight}", &text[r]);
                }
            }
        }
    }
}

#[test]
fn a_path_that_is_not_a_regular_file_is_refused_without_reading_it() {
    let folder = data("");
    match fixed_fonts(&[&folder]) {
        Err(FixedFontsError::Read { error, .. }) => {
            assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput)
        }
        other => panic!("expected a read error, got {other:?}"),
    }
}

#[test]
fn a_file_over_the_cap_is_too_large_and_one_at_the_cap_is_read() {
    let file = data("fixed-regular.ttf");
    let len = std::fs::metadata(&file).unwrap().len();
    match fixed_fonts_capped(&[&file], len - 1) {
        Err(e @ FixedFontsError::TooLarge { .. }) => {
            let FixedFontsError::TooLarge { file: f, len: l } = &e else {
                unreachable!()
            };
            assert_eq!((f, *l), (&file, len));
            assert!(e.to_string().contains("more than"));
        }
        other => panic!("expected too large, got {other:?}"),
    }
    assert!(fixed_fonts_capped(&[&file], len).is_ok());
    assert!(len < MAX_FONT_FILE);
}
