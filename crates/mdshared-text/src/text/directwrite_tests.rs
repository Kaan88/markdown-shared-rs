//! DirectWrite's glyphs: drawn, placed where the toolkit's are, blended, refused soft.

use super::super::tests::{SAMPLE, paragraph};
use super::super::{Entry, GlyphPixels, Key, TextEngine};
use super::*;
use parley::{Layout, PositionedLayoutItem};

fn windows_font(name: &str) -> Option<FontData> {
    let path = std::path::PathBuf::from(std::env::var_os("WINDIR")?)
        .join("Fonts")
        .join(name);
    Some(FontData::new(std::fs::read(path).ok()?.into(), 0))
}

fn engine(directwrite: bool) -> TextEngine {
    let mut engine = TextEngine::new(8 << 20);
    engine.set_directwrite(directwrite);
    engine
}

fn draw(engine: &mut TextEngine, layout: &Layout<[u8; 4]>, ground: [u8; 3]) -> crate::Bitmap {
    let mut fb = crate::Bitmap::new(620, layout.height().ceil() as u32 + 12);
    fb.clear(ground);
    engine.draw_layout(&mut fb, layout, 4.25, 3.0);
    fb
}

/// Every glyph of `layout` with its pen position, as the engine keys it.
fn glyphs(layout: &Layout<[u8; 4]>) -> Vec<(FontData, u16, f32, f32, f32)> {
    let mut out = Vec::new();
    for line in layout.lines() {
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(run) = item else {
                continue;
            };
            let font = run.run().font().clone();
            let size = run.run().font_size();
            for g in run.positioned_glyphs() {
                out.push((font.clone(), g.id as u16, size, g.x, g.y));
            }
        }
    }
    out
}

fn raster(engine: &mut TextEngine, font: &FontData, glyph: u16, size: f32, sub: u8) -> Entry {
    let key = Key {
        font: font.data.id(),
        index: font.index,
        glyph,
        size: size.to_bits(),
        sub,
        coords: 0,
        skew: 0,
    };
    engine.raster(key, font, std::iter::empty(), size).unwrap()
}

/// The centre of a mask's ink, weighted by coverage, from the pen position (y down).
fn ink_centre(e: &Entry) -> Option<(f32, f32)> {
    let (mut sum, mut sx, mut sy) = (0.0f64, 0.0f64, 0.0f64);
    for y in 0..e.h as usize {
        for x in 0..e.w as usize {
            let o = (y * e.w as usize + x) * 3;
            let a: f64 = e.data[o..o + 3].iter().map(|&c| f64::from(c)).sum();
            sum += a;
            sx += a * (x as f64 + 0.5);
            sy += a * (y as f64 + 0.5);
        }
    }
    (sum > 0.0).then(|| {
        (
            (sx / sum) as f32 + e.left as f32,
            (sy / sum) as f32 - e.top as f32,
        )
    })
}

#[test]
fn directwrite_draws_common_text_with_non_empty_masks() {
    let layout = paragraph(SAMPLE, 15.0, 600.0, [30, 30, 30, 255]);
    let mut on = engine(true);
    assert!(on.directwrite());
    let fb = draw(&mut on, &layout, [255, 255, 255]);
    let native = on.map.values().filter(|e| e.native != 0).count();
    assert!(native > 40, "{native} glyphs from DirectWrite");
    for e in on.map.values().filter(|e| e.native != 0) {
        assert!(e.w > 0 && e.h > 0 && e.data.iter().any(|&c| c > 0));
        assert_eq!(e.data.len(), (e.w * e.h * 3) as usize);
        assert_eq!(e.pixels, GlyphPixels::Mask);
    }
    let inked = fb
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] < 128)
        .count();
    assert!(inked > 500, "{inked} dark pixels");
    // And it is not the toolkit's drawing.
    let mut off = engine(false);
    assert!(!off.directwrite());
    let theirs = draw(&mut off, &layout, [255, 255, 255]);
    assert!(off.map.values().all(|e| e.native == 0));
    assert_ne!(fb.pixels, theirs.pixels);
}

#[test]
fn directwrite_glyphs_sit_where_the_toolkits_do() {
    let layout = paragraph(
        "Hamburgefonstiv il1|O0 Wg 0123456789",
        15.0,
        600.0,
        [0, 0, 0, 255],
    );
    let (mut on, mut off) = (engine(true), engine(false));
    let mut compared = 0;
    for (font, glyph, size, x, _) in glyphs(&layout) {
        let sub = (((x - x.floor()) * 4.0) as u8).min(3);
        let (a, b) = (
            raster(&mut on, &font, glyph, size, sub),
            raster(&mut off, &font, glyph, size, sub),
        );
        let (Some(ca), Some(cb)) = (ink_centre(&a), ink_centre(&b)) else {
            continue;
        };
        assert!(a.native != 0, "glyph {glyph} fell back");
        assert!(
            (ca.0 - cb.0).abs() < 0.5 && (ca.1 - cb.1).abs() < 0.75,
            "glyph {glyph}: DirectWrite's ink centre {ca:?}, the toolkit's {cb:?}"
        );
        compared += 1;
    }
    assert!(compared > 20);
}

#[test]
fn a_quarter_pixel_phase_moves_directwrites_ink_by_about_a_quarter_pixel() {
    let Some(font) = windows_font("segoeui.ttf") else {
        eprintln!("skipped: Segoe UI is unavailable");
        return;
    };
    let glyph = swash::FontRef::from_index(font.data.as_ref(), 0)
        .unwrap()
        .charmap()
        .map('l');
    let mut on = engine(true);
    let x: Vec<f32> = (0..4)
        .map(|sub| {
            ink_centre(&raster(&mut on, &font, glyph, 16.0, sub))
                .unwrap()
                .0
        })
        .collect();
    for pair in x.windows(2) {
        let step = pair[1] - pair[0];
        assert!((0.1..0.4).contains(&step), "phases {x:?}");
    }
}

#[test]
fn bgr_mirrors_directwrites_masks_and_greyscale_has_three_equal_channels() {
    let Some(font) = windows_font("segoeui.ttf") else {
        eprintln!("skipped: Segoe UI is unavailable");
        return;
    };
    let glyph = swash::FontRef::from_index(font.data.as_ref(), 0)
        .unwrap()
        .charmap()
        .map('W');
    let mut entries = Vec::new();
    for mode in [Subpixel::Rgb, Subpixel::Bgr, Subpixel::None] {
        let mut e = engine(true);
        e.set_subpixel(mode);
        let entry = raster(&mut e, &font, glyph, 15.0, 1);
        assert!(entry.native != 0);
        entries.push(entry);
    }
    let (rgb, bgr, grey) = (&entries[0], &entries[1], &entries[2]);
    assert_eq!(
        (rgb.w, rgb.h, rgb.left, rgb.top),
        (bgr.w, bgr.h, bgr.left, bgr.top)
    );
    let mut fringed = 0;
    for (a, b) in rgb
        .data
        .as_chunks::<3>()
        .0
        .iter()
        .zip(bgr.data.as_chunks::<3>().0)
    {
        assert_eq!([a[2], a[1], a[0]], *b);
        fringed += (a[0] != a[2]) as usize;
    }
    assert!(fringed > 10);
    assert!(
        grey.data
            .as_chunks::<3>()
            .0
            .iter()
            .all(|p| p[0] == p[1] && p[1] == p[2])
    );
    assert!(grey.data.iter().any(|&c| c > 200));
}

#[test]
fn the_switch_off_draws_the_toolkits_pixels_and_switching_empties_the_cache() {
    let layout = paragraph(SAMPLE, 14.0, 600.0, [40, 40, 40, 255]);
    let want = draw(&mut engine(false), &layout, [250, 250, 250]);
    let mut e = engine(true);
    let native = draw(&mut e, &layout, [250, 250, 250]);
    assert!(e.stats.entries > 0);
    e.set_directwrite(false);
    assert_eq!((e.stats.entries, e.stats.bytes), (0, 0));
    assert!(draw(&mut e, &layout, [250, 250, 250]).pixels == want.pixels);
    e.set_directwrite(true);
    assert_eq!(e.stats.entries, 0);
    assert!(draw(&mut e, &layout, [250, 250, 250]).pixels == native.pixels);
}

#[test]
fn a_cache_hit_draws_what_the_miss_drew_in_any_ink() {
    let layout = paragraph(SAMPLE, 15.0, 600.0, [20, 20, 20, 255]);
    let tinted = |e: &mut TextEngine, ink: [u8; 3], ground: [u8; 3]| {
        let mut fb = crate::Bitmap::new(620, layout.height().ceil() as u32 + 12);
        fb.clear(ground);
        e.draw_layout_clipped_tinted(&mut fb, &layout, 4.25, 3.0, (0, 0, 620, 9999), ink);
        fb
    };
    let mut e = engine(true);
    let first = draw(&mut e, &layout, [255, 255, 255]);
    let misses = e.stats.misses;
    assert!(draw(&mut e, &layout, [255, 255, 255]).pixels == first.pixels);
    // Another ink reuses the masks; only its blend tables are new.
    let want = tinted(&mut engine(true), [230, 230, 230], [20, 20, 20]);
    assert!(tinted(&mut e, [230, 230, 230], [20, 20, 20]).pixels == want.pixels);
    assert_eq!(e.stats.misses, misses);
}

#[test]
fn light_text_on_dark_is_drawn_heavier_than_the_mask_alone() {
    // DirectWrite's alpha correction: light ink's partial coverage rises, dark ink's falls.
    let b = Blend::DEFAULT;
    let light = b.tables([230, 230, 230], false);
    let dark = b.tables([20, 20, 20], false);
    assert!(light[1][128] > 128, "{}", light[1][128]);
    assert!(dark[1][64] != 64);
    let layout = paragraph(SAMPLE, 13.0, 600.0, [230, 230, 230, 255]);
    let fb = draw(&mut engine(true), &layout, [20, 20, 20]);
    assert!(
        fb.pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[1] > 128)
            .count()
            > 300
    );
}

#[test]
fn a_variable_instance_is_drawn_at_its_own_weight() {
    use skrifa::MetadataProvider;
    let Some(font) = windows_font("SegUIVar.ttf") else {
        eprintln!("skipped: Segoe UI Variable is unavailable");
        return;
    };
    let face = skrifa::FontRef::from_index(font.data.as_ref(), 0).unwrap();
    let glyph = swash::FontRef::from_index(font.data.as_ref(), 0)
        .unwrap()
        .charmap()
        .map('l');
    let ink = |coords: &[i16], key: u64| -> u32 {
        let g = rasterize(&font, coords, key, glyph, 20.0, 0.0, Subpixel::Rgb).unwrap();
        g.data.iter().map(|&c| u32::from(c)).sum()
    };
    let at = |wght: f32| -> Vec<i16> {
        face.axes()
            .location([("wght", wght)])
            .coords()
            .iter()
            .map(|c| c.to_bits())
            .collect()
    };
    let (regular, bold) = (at(400.0), at(700.0));
    assert_ne!(regular, bold);
    let (r, b) = (ink(&regular, 1), ink(&bold, 2));
    assert!(b as f32 > r as f32 * 1.3, "regular {r}, bold {b}");
    // The axis values are the user values the coordinates came from.
    let values = axis_values(font.data.as_ref(), 0, &bold).unwrap();
    let wght = u32::from_le_bytes(*b"wght");
    let v = values.iter().find(|v| v.axisTag.0 == wght).unwrap().value;
    assert!((v - 700.0).abs() < 1.0, "wght {v}");
}

#[test]
fn bytes_directwrite_cannot_read_give_nothing_and_no_panic() {
    for bytes in [
        vec![],
        vec![0u8; 64],
        b"OTTO garbage that is not a font".to_vec(),
    ] {
        let font = FontData::new(bytes.into(), 0);
        assert!(rasterize(&font, &[], 0, 3, 15.0, 0.0, Subpixel::Rgb).is_none());
        assert!(rasterize(&font, &[100, -200], 9, 3, 15.0, 0.0, Subpixel::None).is_none());
    }
    // A real font, but a face index past its last face.
    if let Some(font) = windows_font("segoeui.ttf") {
        let font = FontData::new(font.data, 7);
        assert!(rasterize(&font, &[], 0, 3, 15.0, 0.0, Subpixel::Rgb).is_none());
    }
}

#[test]
fn a_glyph_directwrite_cannot_draw_falls_back_to_the_toolkit() {
    let Some(font) = windows_font("segoeui.ttf") else {
        eprintln!("skipped: Segoe UI is unavailable");
        return;
    };
    // A glyph id past the font's last glyph: DirectWrite gives nothing, the toolkit too.
    assert!(rasterize(&font, &[], 0, 65000, 15.0, 0.0, Subpixel::Rgb).is_none());
    let mut on = engine(true);
    let e = raster(&mut on, &font, 65000, 15.0, 0);
    assert_eq!((e.native, e.w, e.h), (0, 0, 0));
    // A colour glyph keeps the toolkit's colour path with DirectWrite on.
    if let Some(emoji) = windows_font("seguiemj.ttf") {
        let glyph = swash::FontRef::from_index(emoji.data.as_ref(), 0)
            .unwrap()
            .charmap()
            .map('😀');
        let e = raster(&mut on, &emoji, glyph, 32.0, 0);
        assert_eq!(e.native, 0);
        assert_eq!(e.pixels, GlyphPixels::PremultipliedRgba);
    }
}

#[test]
fn nonsense_sizes_and_phases_give_nothing_and_the_engine_still_draws() {
    let Some(font) = windows_font("segoeui.ttf") else {
        eprintln!("skipped: Segoe UI is unavailable");
        return;
    };
    for size in [
        0.0,
        -3.0,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        1e9,
        MAX_SIZE * 2.0,
    ] {
        assert!(
            rasterize(&font, &[], 0, 40, size, 0.0, Subpixel::Rgb).is_none(),
            "{size}"
        );
    }
    assert!(rasterize(&font, &[], 0, 40, 15.0, f32::NAN, Subpixel::Rgb).is_none());
    // Tiny and huge sizes through the engine: no panic.
    for size in [0.25, 1.0, 1500.0] {
        let layout = paragraph("Wg", size, 600.0, [0, 0, 0, 255]);
        let mut fb = crate::Bitmap::new(64, 64);
        engine(true).draw_layout(&mut fb, &layout, 0.0, 0.0);
    }
}

#[test]
fn many_faces_and_threads_do_not_leak_or_break() {
    let Some(font) = windows_font("segoeui.ttf") else {
        eprintln!("skipped: Segoe UI is unavailable");
        return;
    };
    // Past the face cap, the cache starts over and keeps drawing.
    for key in 0..(MAX_FACES as u64 + 10) {
        assert!(rasterize(&font, &[], key, 40, 15.0, 0.0, Subpixel::Rgb).is_some());
    }
    // Each thread opens its own factory and drops it at exit.
    let handles: Vec<_> = (0..4)
        .map(|_| {
            let font = font.clone();
            std::thread::spawn(move || {
                rasterize(&font, &[], 0, 40, 15.0, 0.25, Subpixel::Rgb).is_some()
            })
        })
        .collect();
    for h in handles {
        assert!(h.join().unwrap());
    }
}

#[test]
fn a_factory_that_could_not_be_made_is_tried_again_after_a_thousand_glyphs() {
    let mut state: State<u8> = State::Unopened;
    let mut tries = 0;
    for _ in 0..2 * (RETRY_AFTER + 1) {
        let got = state.get(|| {
            tries += 1;
            None
        });
        assert!(got.is_none());
    }
    assert_eq!(tries, 2);
    // The next try succeeds, and what it made is kept: nothing opens again.
    assert_eq!(state.get(|| Some(7)).copied(), Some(7));
    assert_eq!(state.get(|| panic!("opened twice")).copied(), Some(7));
}

#[test]
fn refused_faces_do_not_count_as_faces_and_are_not_asked_for_again() {
    let (Some(font), Some(mut native)) = (windows_font("segoeui.ttf"), Native::open()) else {
        eprintln!("skipped: Segoe UI or DirectWrite is unavailable");
        return;
    };
    assert!(native.face(&font, &[], 0).is_some());
    // As many refusals as the face cap holds, all of one blob that is no font.
    let garbage = FontData::new(vec![0u8; 64].into(), 0);
    for key in 0..MAX_FACES as u64 + 10 {
        assert!(native.face(&garbage, &[], key).is_none());
    }
    assert_eq!(native.faces.len(), 1, "the good face was thrown out");
    assert_eq!(native.refused.len(), MAX_FACES + 10);
    // A refusal is remembered without reading the file again, and outlasts a fresh start.
    native.start_over();
    assert!(native.face(&garbage, &[], 0).is_none());
    assert!(native.files.is_empty());
    // The memory of refusals is bounded.
    for key in 0..2 * MAX_REFUSED as u64 {
        assert!(native.face(&garbage, &[], key).is_none());
        assert!(native.refused.len() <= MAX_REFUSED);
    }
}

#[test]
fn a_texture_extent_that_would_overflow_or_is_too_large_is_refused() {
    assert_eq!(texture_extent(0, 0, 10, 4), Some((10, 4, 0)));
    assert_eq!(texture_extent(-3, -5, 7, 2), Some((10, 7, 5)));
    // Empty and inverted.
    assert_eq!(texture_extent(5, 0, 5, 4), None);
    assert_eq!(texture_extent(0, 9, 4, 3), None);
    // Over the pixel cap.
    assert_eq!(texture_extent(0, 0, 4096, 1025), None);
    assert!(texture_extent(0, 0, 2048, 2048).is_some());
    // Edges whose differences are near 2^32: the product does not fit an i64.
    assert_eq!(texture_extent(i32::MIN, i32::MIN, i32::MAX, i32::MAX), None);
    // A top of i32::MIN has no negation.
    assert_eq!(texture_extent(0, i32::MIN, 1, i32::MIN + 1), None);
}
