//! The audit of the layered painter ([`Painter::layered`]): every public drawing call of the
//! painter is driven over a layer's slot and its pixels are checked against what the same
//! call leaves over two grounds, black and white. A call that changes a pixel's colour raises
//! its alpha by exactly what it covered, or the host could not take the ground out again: too
//! little alpha is a pixel with more light than its alpha allows (an additive glow on the
//! front surface), too much hides the layer's content.
//!
//! `every_public_drawing_call_of_the_painter_is_driven_here` reads every source file of the
//! crate when it runs and finds each function of the painter (any `pub` method of an `impl`
//! block of `Painter`, and every method of a trait's), so a drawing call added later, in any
//! file, fails it until it is driven here (or named as drawing nothing).
//! `every_function_that_takes_a_bitmap_to_write_is_named` does the same for functions that
//! take `&mut Bitmap`, and `the_painter_hands_text_to_the_engine_in_one_place` for every call
//! of the text engine's drawing. Not seen by these scans: a write through the painter's public
//! `bmp` field, or into a pixel slice taken from it, by code that holds a painter.

use mdshared_text::Bitmap;

use super::{
    Along, Blurred, ControlStroke, Face, Gfx, Hatch, Painter, Path, Rect, Rgb, Shade, Wrap,
};

const W: u32 = 200;
const H: u32 = 150;
const INK: Rgb = [200, 60, 40];
/// A frosted menu's tint, a light popup fill.
const TINT: Rgb = [236, 236, 240];

type Call = (&'static str, fn(&mut Painter));

const SYSTEM_ICON_CODE: char = '\u{E74D}';
// This icon only draws when a Windows system icon font is available. It has no pre-layers hash.
const SYSTEM_ICON: Call = ("system_icon", |p| {
    p.system_icon(SYSTEM_ICON_CODE, 32.0, area(), INK)
});

fn area() -> Rect {
    Rect::new(20.0, 20.0, 110.0, 70.0)
}

/// A picture with an opaque half and a half at alpha 128.
fn picture() -> Vec<u8> {
    (0..200)
        .flat_map(|i| [220, 30, 30, if i % 20 < 10 { 255 } else { 128 }])
        .collect()
}

/// A blurred copy as a frosted menu holds one, taken from a bitmap of its own the size of
/// `p`'s (colours that change across it, every pixel opaque), so that what is laid down over
/// a slot is the same over every ground.
fn held_copy(p: &mut Painter) -> Blurred {
    let mut src = Bitmap::new(p.bmp.width, p.bmp.height);
    let w = src.width as usize;
    for (i, px) in src.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i % w, i / w);
        *px = [
            (x * 3 % 256) as u8,
            (y * 5 % 256) as u8,
            ((x + y) * 2 % 256) as u8,
            255,
        ];
    }
    Painter::new(&mut src, p.gfx, p.scale).blur_behind(
        Rect::new(0.0, 0.0, W as f32, H as f32),
        6.0,
        TINT,
        0.3,
    )
}

/// Every public drawing call of the painter, by the name it has in the source.
const CALLS: &[Call] = &[
    ("fill", |p| p.fill(Rect::new(30.0, 30.0, 40.3, 20.6), INK)),
    ("fill_a", |p| p.fill_a(area(), [128, 128, 128], 0.6)),
    ("fill_a_over_chrome", |p| {
        p.fill_a_over_chrome(area(), INK, 0.4)
    }),
    ("rbox", |p| p.rbox(area(), 14.0, INK)),
    ("rbox_a", |p| p.rbox_a(area(), 14.0, INK, 0.7)),
    ("rbox_a_over_chrome", |p| {
        p.rbox_a_over_chrome(area(), 14.0, INK, 0.7)
    }),
    ("over_chrome_ink", |p| {
        p.over_chrome_ink(|p| p.text(Face::Ui, 14.0, 24.0, 40.0, "Over chrome ink", INK, 150.0));
    }),
    ("text_over_chrome", |p| {
        p.text_over_chrome(Face::Ui, 14.0, 24.0, 40.0, "Text over chrome", INK, 150.0);
    }),
    ("icon_over_chrome", |p| {
        p.icon_over_chrome(crate::glyph::BOOKMARK, 32.0, 60.0, 60.0, INK)
    }),
    ("frame", |p| p.frame(area(), 10.0, [90, 90, 96], INK)),
    ("fill_dev", |p| p.fill_dev(31, 33, 97, 71, INK, 0.55)),
    ("shadow", |p| p.shadow(area(), 8.0, true)),
    ("shadow_with", |p| p.shadow_with(area(), 8.0, false, 3.0)),
    ("shadow_under_frame", |p| {
        p.shadow_under_frame(area(), 8.0, true, 2.0)
    }),
    ("soft_shadow", |p| {
        p.soft_shadow(area(), 8.0, &[Shade::new(0.0, 4.0, 12.0, 0.35)], 1.0)
    }),
    ("soft_shadow_tinted", |p| {
        p.soft_shadow_tinted(area(), 8.0, &[Shade::new(0.0, 4.0, 12.0, 0.35)], 1.0, INK)
    }),
    ("fill_outside", |p| {
        // The curve at the foot of a tab: a corner's square less a round hole in it.
        let corner = Rect::new(40.0, 40.0, 24.0, 24.0);
        p.fill_outside(corner, Rect::new(16.0, 16.0, 48.0, 48.0), 24.0, INK)
    }),
    ("polygon", |p| {
        p.polygon(&[(30.0, 30.0), (120.0, 44.0), (60.0, 100.0)], INK)
    }),
    ("blit", |p| {
        // A source that was never cleared: its fourth byte is 0.
        let mut src = Bitmap::new(40, 30);
        for px in src.pixels.as_chunks_mut::<4>().0 {
            *px = [10, 200, 90, 0];
        }
        p.blit(&src, 0, 30, 40, 40);
    }),
    ("text", |p| {
        p.text(Face::Ui, 14.0, 24.0, 40.0, "Text on a slot", INK, 150.0);
    }),
    ("text_with_cut", |p| {
        p.text_with_cut(
            Face::Ui,
            14.0,
            24.0,
            40.0,
            "Text that is cut short",
            INK,
            70.0,
        );
    }),
    ("text_center", |p| {
        p.text_center(Face::Semibold, 15.0, area(), "Centre", INK)
    }),
    ("text_right", |p| {
        p.text_right(Face::Ui, 13.0, 150.0, 50.0, "Right", INK);
    }),
    ("text_ink_center", |p| {
        p.text_ink_center(Face::Ui, 15.0, area(), "Ink", INK)
    }),
    ("underline_range", |p| {
        p.underline_range(Face::Ui, 14.0, 24.0, 40.0, "Underlined text", 0..10, INK)
    }),
    ("strikethrough_range", |p| {
        p.strikethrough_range(Face::Ui, 14.0, 24.0, 40.0, "Struck text", 0..6, INK)
    }),
    ("icon", |p| {
        p.icon(crate::glyph::BOOKMARK, 32.0, 60.0, 60.0, INK)
    }),
    ("icon_rotated", |p| {
        p.icon_rotated(crate::glyph::BOOKMARK, 32.0, 60.0, 60.0, 30.0, INK)
    }),
    ("paragraph", |p| {
        p.paragraph(
            Face::Ui,
            13.0,
            24.0,
            24.0,
            120.0,
            "A paragraph that wraps over a slot",
            INK,
        );
    }),
    ("paragraph_wrapped", |p| {
        let text = "Awordthatiswiderthanthecolumn wraps";
        p.paragraph_wrapped(Face::Ui, 13.0, 24.0, 24.0, 90.0, text, INK, Wrap::Anywhere);
    }),
    ("hatch", |p| p.hatch(area(), 8.0, Hatch::new(INK))),
    ("stroke_path_dashed", |p| {
        let path = Path::polygon(&[(30.0, 30.0), (140.0, 44.0), (60.0, 110.0)]);
        p.stroke_path_dashed(&path, 3.0, 8.0, 5.0, INK, 0.8)
    }),
    ("frame_dashed", |p| {
        p.frame_dashed(area(), 8.0, 2.0, 6.0, 4.0, INK)
    }),
    ("image", |p| {
        p.image(
            &picture(),
            20,
            10,
            Rect::new(30.0, 30.0, 70.0, 45.0),
            6.0,
            0.9,
        )
    }),
    ("blit_rgba", |p| {
        let ready = super::prepare_image(&picture(), 20, 10, 40, 20, 4.0).expect("pixels");
        p.blit_rgba(&ready, 40, 20, 35, 35, 200, 150, 0.8);
    }),
    ("wavy_underline", |p| {
        p.wavy_underline(Rect::new(24.0, 50.0, 120.0, 6.0), 1.5, 8.0, INK, 0.9)
    }),
    ("round_off", |p| p.round_off(area(), 12.0, [240, 240, 240])),
    ("outline", |p| p.outline(area(), 10.0, INK)),
    ("fill_path", |p| {
        let path = Path::polygon(&[(30.0, 30.0), (140.0, 44.0), (60.0, 110.0)]);
        p.fill_path(&path, INK, 0.7)
    }),
    ("stroke_path", |p| {
        let path = Path::polygon(&[(30.0, 30.0), (140.0, 44.0), (60.0, 110.0)]);
        p.stroke_path(&path, 3.5, INK, 0.7)
    }),
    ("stroke_control_path", |p| {
        // The cached stroke of a tick's outline.
        let r = Rect::new(40.3, 40.6, 18.0, 18.0);
        let path = |r| crate::focus::rounded_rect(r, 4.0);
        p.stroke_control_path((ControlStroke::TickOutline, 4.0), r, 1.5, INK, 0.7, path)
    }),
    ("blend_mask", |p| {
        // Every coverage from 0 to 255, as a live chart's line hands its own mask over.
        let mask: Vec<u8> = (0..=255).collect();
        p.blend_mask(40, 40, 32, &mask, INK, 0.7)
    }),
    ("ring", |p| p.ring(70.0, 70.0, 30.0, 4.0, INK, 0.8)),
    ("arc", |p| p.arc(70.0, 70.0, 30.0, 5.0, 0.3, 4.0, INK, 0.8)),
    ("columns", |p| {
        p.columns(area(), &[(0.0, 0.4), (0.2, 0.9), (0.1, 0.6)], 3.0, INK, 0.7)
    }),
    ("gradient", |p| {
        p.gradient(area(), 10.0, INK, [20, 40, 220], Along::X, 0.7)
    }),
    ("rich_text", |p| {
        let layout = p.gfx.area_layout_lined(
            Face::Ui,
            14.0,
            1.0,
            Some(120.0),
            "Rich text on a slot",
            1.45,
        );
        p.rich_text(&layout, 24.0, 24.0);
    }),
    ("draw_layout_tinted", |p| {
        let layout =
            p.gfx
                .area_layout_lined(Face::Ui, 14.0, 1.0, Some(120.0), "Tinted on a slot", 1.45);
        p.draw_layout_tinted(&layout, 24.0, 24.0, INK);
    }),
    ("paint_field_layout", |p| {
        let layout = p
            .gfx
            .area_layout_lined(Face::Ui, 14.0, 1.0, None, "A field's text", 1.45);
        p.paint_field_layout(&layout, 24.0, 50.0);
    }),
    ("paint_field_layout_tinted", |p| {
        let layout = p
            .gfx
            .area_layout_lined(Face::Ui, 14.0, 1.0, None, "A field's text", 1.45);
        p.paint_field_layout_tinted(&layout, 24.0, 50.0, INK);
    }),
    ("fade", |p| {
        // What is drawn after the snapshot, shown at one opacity.
        let under = p.snapshot(Rect::new(0.0, 0.0, W as f32, H as f32));
        p.rbox(area(), 10.0, INK);
        p.shadow(area(), 10.0, true);
        p.text(Face::Ui, 13.0, 30.0, 110.0, "Fading in", INK, 120.0);
        p.fade(&under, 0.4);
    }),
    ("blurred", |p| {
        let copy = held_copy(p);
        p.blurred(&copy, area(), 12.0);
    }),
    ("blurred_frame", |p| {
        let copy = held_copy(p);
        p.blurred_frame(&copy, area(), 10.0, [90, 90, 96]);
    }),
    ("blur_in_place", |p| {
        // Over content of the toolkit's: a blur of the open ground is the ground's colour,
        // which differs from ground to ground by design (see the test of it below).
        p.fill(Rect::new(0.0, 0.0, W as f32, H as f32), [235, 235, 240]);
        p.rbox(Rect::new(40.0, 30.0, 60.0, 50.0), 12.0, INK);
        p.blur_in_place(area(), 12.0, 6.0, TINT, 0.3);
    }),
];

/// Public functions of the painter that draw nothing: they measure, move or answer.
const DRAW_NOTHING: &[&str] = &[
    "new",
    "set_layered",
    "layered",
    "set_frost_key",
    "frost_key",
    "px",
    "offset",
    "restore_offset",
    "origin",
    "snapshot",
    "clip",
    "clip_to_dev",
    "restore",
    "dev_rect",
    "measure",
    "elide",
    "text_metrics",
    "paragraph_height",
    "paragraph_height_wrapped",
    "paragraph_lines",
    "paragraph_lines_wrapped",
    "caret_stops",
    "clip_dev",
    "protected_caret_stops",
    "paragraph_metrics_wrapped",
    "field_layout",
    "shadow_k",
    // A blurred copy of the frame, and a hash of it: they read it and draw nothing.
    "blur_behind",
    "blur_behind_fit",
    "hash_frame",
];

/// Functions of the painter that only other drawing calls of it use, each driven through
/// those: named so that the list of what is driven stays complete.
const DRIVEN_THROUGH: &[(&str, &str)] = &[
    ("draw_path", "fill_path, stroke_path, ring, arc"),
    ("blit_icon_mask", "icon, icon_rotated"),
    ("blit_icon_coverage", "icon, icon_rotated, system_icon"),
    ("lay", "every text call"),
    (
        "blurred_dev",
        "blurred, blurred_frame, blur_in_place (and a frosted menu's joined tab)",
    ),
];

/// Every source file of this crate that is not a test file, read from disk, as (path from
/// `src/` with `/`, code). The code stops at the file's inline `mod tests {`, if it has one.
/// Read when the test runs, so a file added later is read too.
fn sources() -> Vec<(String, String)> {
    fn walk(dir: &std::path::Path, root: &std::path::Path, out: &mut Vec<(String, String)>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .expect("the source folder")
            .map(|e| e.expect("an entry").path())
            .collect();
        entries.sort();
        for path in entries {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if path.is_dir() {
                walk(&path, root, out);
            } else if name.ends_with(".rs") && !name.ends_with("_tests.rs") && name != "tests.rs" {
                let text = std::fs::read_to_string(&path).expect("a source file");
                let code = text
                    .split_once("\nmod tests {")
                    .map_or(text.as_str(), |(code, _)| code)
                    .to_string();
                let rel = path.strip_prefix(root).expect("under src");
                let rel = rel.to_string_lossy().replace('\\', "/");
                out.push((rel, code));
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = Vec::new();
    walk(&root, &root, &mut out);
    out
}

/// The names of the functions of the painter in a source file: in every `impl` block whose
/// line names `Painter` (`impl Painter<'_>`, `impl<'a> Painter<'a>`, and a trait's
/// `impl ... for Painter`), each function with any `pub` in front (`pub`, `pub(crate)`,
/// `pub(super)`, `pub(in ...)`, then `const`, `unsafe` or `async` if any), and in a trait's
/// block every function, which is as public as the trait. Private methods are left out: they
/// are reached only through the others.
fn painter_functions(source: &str) -> Vec<String> {
    let mut names = Vec::new();
    let (mut inside, mut trait_impl) = (false, false);
    for line in source.lines() {
        if line.starts_with("impl") {
            inside = line.contains("Painter");
            trait_impl = inside && line.contains(" for ");
        } else if line.starts_with('}') || line.starts_with("#[cfg(test)]") {
            inside = false;
        }
        let Some(rest) = line.strip_prefix("    ").filter(|_| inside) else {
            continue;
        };
        let rest = if rest.starts_with("pub ") || rest.starts_with("pub(") {
            rest.split_once(' ').map_or("", |(_, r)| r)
        } else if trait_impl {
            rest
        } else {
            continue;
        };
        let mut rest = rest;
        for word in ["const ", "unsafe ", "async ", "extern \"C\" "] {
            rest = rest.strip_prefix(word).unwrap_or(rest);
        }
        if let Some(rest) = rest.strip_prefix("fn ") {
            let end = rest
                .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            names.push(rest[..end].to_string());
        }
    }
    names
}

#[test]
fn every_public_drawing_call_of_the_painter_is_driven_here() {
    // Every file of the crate is read, not a list of the painter's files: a drawing call in a
    // file added later is found too.
    let mut found = Vec::new();
    for (file, code) in sources() {
        if file != "gfx.rs" && code.contains("struct Painter") {
            // A type of its own of that name (the client-side shadow's), not this painter.
            continue;
        }
        for name in painter_functions(&code) {
            found.push((file.clone(), name));
        }
    }
    let files: std::collections::BTreeSet<_> = found.iter().map(|(f, _)| f.as_str()).collect();
    assert!(
        found.len() > 70 && files.contains("gfx.rs") && files.contains("gfx/turned.rs"),
        "the sources were read: {} functions in {files:?}",
        found.len()
    );
    let missing: Vec<_> = found
        .iter()
        .filter(|(_, name)| {
            !(CALLS.iter().chain([&SYSTEM_ICON]).any(|(n, _)| n == name)
                || DRAW_NOTHING.contains(&name.as_str())
                || DRIVEN_THROUGH.iter().any(|(n, _)| n == name))
        })
        .collect();
    assert!(
        missing.is_empty(),
        "painter functions neither driven over a slot nor named as drawing nothing: \
         {missing:?}"
    );
}

/// The functions of the crate, outside the painter's own methods, that take a bitmap to
/// write (`&mut Bitmap`): each draws outside the layered painter's rule, and why that is
/// right or a stated limit.
const BITMAP_WRITERS: &[(&str, &str, &str)] = &[
    ("gfx.rs", "new", "the painter itself"),
    (
        "gfx/turned.rs",
        "blit_icon_coverage",
        "receives the layered ink mode from the icon drawing calls",
    ),
    (
        "frost.rs",
        "mark",
        "the backdrop's chrome; a backdrop key refuses a layer",
    ),
    (
        "frost.rs",
        "finish_premultiplied",
        "the backdrop's chrome; a backdrop key refuses a layer",
    ),
    (
        "anim/page.rs",
        "apply_dev",
        "a page switch: mixes or moves snapshots, whole pixels with their alpha",
    ),
    (
        "anim/page.rs",
        "apply_with_key",
        "a page switch: mixes or moves snapshots, whole pixels with their alpha",
    ),
    (
        "anim/region.rs",
        "restore",
        "puts a snapshot back, whole pixels",
    ),
    (
        "anim/region.rs",
        "crossfade",
        "mixes whole pixels, alpha with colour: right for a fade in place over one ground",
    ),
    (
        "anim/region.rs",
        "crossfade_keyed",
        "as crossfade, with the backdrop's key",
    ),
    (
        "anim/region.rs",
        "slide_fade",
        "moves whole pixels: a limit across a slot's edge or after a ground change",
    ),
    (
        "anim/region.rs",
        "slide_fade_keyed",
        "as slide_fade, with the backdrop's key",
    ),
    (
        "anim/region.rs",
        "push",
        "moves whole pixels: a limit across a slot's edge or after a ground change",
    ),
    ("anim/region.rs", "moved", "the body of slide_fade and push"),
    (
        "host/frame.rs",
        "let_go",
        "drops the frame's bitmap, draws nothing",
    ),
    (
        "host/layers.rs",
        "open",
        "makes the slot: ground at alpha 0",
    ),
    (
        "host/layers.rs",
        "open_rounded",
        "makes a rounded slot: ground at alpha 0, the curve's edge at the share outside",
    ),
    (
        "host/run.rs",
        "paint_regions",
        "the host's frame: makes the painters",
    ),
    (
        "host/run.rs",
        "draw_place_present",
        "the host's frame: makes the painters",
    ),
    (
        "termview/font.rs",
        "draw",
        "the terminal view's glyphs, by the engine: a stated limit",
    ),
];

#[test]
fn every_function_that_takes_a_bitmap_to_write_is_named() {
    // A function that writes a bitmap without the painter does not raise the alpha over a
    // slot. Each one in the crate is named here with the reason it may; a new one fails this.
    let mut found = Vec::new();
    for (file, code) in sources() {
        let mut rest = code.as_str();
        while let Some(at) = rest.find("fn ") {
            let after = &rest[at + 3..];
            let boundary =
                at == 0 || !rest[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_');
            let name_end = after
                .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                .unwrap_or(after.len());
            let sig_end = after.find(['{', ';']).unwrap_or(after.len());
            let sig: String = after[..sig_end].split_whitespace().collect();
            if boundary
                && name_end > 0
                && (sig.contains("mutBitmap") || sig.contains("mutmdshared_text::Bitmap"))
            {
                found.push((file.clone(), after[..name_end].to_string()));
            }
            rest = &after[name_end..];
        }
    }
    let unnamed: Vec<_> = found
        .iter()
        .filter(|(f, n)| !BITMAP_WRITERS.iter().any(|(bf, bn, _)| bf == f && bn == n))
        .collect();
    let gone: Vec<_> = BITMAP_WRITERS
        .iter()
        .filter(|(bf, bn, _)| !found.iter().any(|(f, n)| f == bf && n == bn))
        .collect();
    assert!(
        unnamed.is_empty() && gone.is_empty(),
        "functions taking `&mut Bitmap` not named: {unnamed:?}; named but gone: {gone:?}"
    );
}

#[test]
fn the_painter_hands_text_to_the_engine_in_one_place() {
    // Every draw of the text engine into the frame through the painter is in `Painter::lay`,
    // where a layered painter picks the ink that raises the alpha. Every file of the crate is
    // read, and every engine draw counted (`engine.draw_layout`, `engine.draw_layout_clipped`
    // and the rest, however the lines break): `gfx/ink.rs` also draws into a scratch bitmap
    // of its own to measure, and the terminal view draws its glyphs itself (a stated limit).
    let allowed = [("gfx.rs", 4), ("gfx/ink.rs", 1), ("termview/font.rs", 2)];
    let mut wrong = Vec::new();
    for (file, code) in sources() {
        let flat: String = code.split_whitespace().collect();
        let n = flat.matches("engine.draw_").count();
        let want = allowed
            .iter()
            .find(|(f, _)| *f == file)
            .map_or(0, |(_, n)| *n);
        if n != want {
            wrong.push(format!("{file}: {n} engine draws, {want} expected"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let gfx = include_str!("../gfx.rs").replace("\r\n", "\n");
    let lay = gfx
        .split_once("pub(super) fn lay(")
        .expect("Painter::lay")
        .1;
    let lay = lay.split_once("\n    }\n").expect("its end").0;
    let flat: String = lay.split_whitespace().collect();
    assert_eq!(flat.matches("engine.draw_").count(), 4, "the four in `lay`");
}

/// The whole bitmap as a slot of `ground`, with `call` drawn over it.
fn over(gfx: &mut Gfx, ground: Rgb, scale: f32, call: fn(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new((W as f32 * scale) as u32, (H as f32 * scale) as u32);
    for px in bmp.pixels.as_chunks_mut::<4>().0 {
        *px = [ground[2], ground[1], ground[0], 0];
    }
    let mut p = Painter::new(&mut bmp, gfx, scale);
    p.set_layered();
    call(&mut p);
    bmp
}

/// What the audit found wrong with one call, worst first: the pixel, and the numbers. `slack`
/// is how many levels the alpha may be from the cover the two grounds show: 1 for one draw,
/// which rounds the colour over each ground and the alpha once each, more for a stack of
/// draws, where each draw rounds them again.
fn audit(
    gfx: &mut Gfx,
    name: &str,
    scale: f32,
    call: fn(&mut Painter),
    slack: i32,
) -> Result<usize, String> {
    let black = over(gfx, [0, 0, 0], scale, call);
    let white = over(gfx, [255, 255, 255], scale, call);
    let width = black.width as usize;
    let mut drawn = 0;
    for (i, (b, w)) in black
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(white.pixels.as_chunks::<4>().0)
        .enumerate()
    {
        let at = format!("{name} at scale {scale}, pixel {},{}", i % width, i / width);
        if b[3] != w[3] {
            return Err(format!(
                "{at}: alpha {} over black, {} over white",
                b[3], w[3]
            ));
        }
        let a = i32::from(b[3]);
        drawn += usize::from(a != 0);
        for c in 0..3 {
            let (cb, cw) = (i32::from(b[c]), i32::from(w[c]));
            // Over black the colour is the toolkit's own light: never above its alpha.
            if cb > a + slack {
                return Err(format!("{at}: colour {cb} above alpha {a} (a glow)"));
            }
            // Over white, what is not white is covered: the two grounds differ by 255 where
            // nothing covers, so the cover is 255 less their difference.
            let cover = 255 - (cw - cb);
            if (cover - a).abs() > slack {
                return Err(format!(
                    "{at}: channel {c} is {cb} over black and {cw} over white, a cover of \
                     {cover}, but the alpha is {a}"
                ));
            }
        }
    }
    Ok(drawn)
}

#[test]
fn every_drawing_call_over_a_slot_raises_the_alpha_by_what_it_covers() {
    let mut gfx = Gfx::new();
    let mut wrong = Vec::new();
    for scale in [1.0f32, 1.5] {
        for (name, call) in CALLS {
            match audit(&mut gfx, name, scale, *call, 1) {
                Ok(0) => wrong.push(format!("{name} at scale {scale}: drew nothing")),
                Ok(_) => {}
                Err(what) => wrong.push(what),
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn a_system_icon_over_a_slot_raises_the_alpha_by_what_it_covers() {
    let mut gfx = Gfx::new();
    let has_icon = gfx.has_system_icon(SYSTEM_ICON_CODE);
    let (name, call) = SYSTEM_ICON;
    for scale in [1.0, 1.5] {
        let drawn =
            audit(&mut gfx, name, scale, call, 1).expect("the system icon keeps true alpha");
        assert_eq!(drawn > 0, has_icon, "{name} at scale {scale}");
    }
}

// ---- a painter with no slot, against the base ----------------------------------------------

/// The bitmap every call of the frozen comparison starts from, `W` by `H` at `scale`: colours
/// that change from pixel to pixel, and a fourth byte that runs through 0, 77, the chrome's
/// mark and 255, so that a write to any byte of any kind of pixel is seen.
#[cfg(windows)]
fn frozen_start(scale: f32) -> Bitmap {
    let mut bmp = Bitmap::new((W as f32 * scale) as u32, (H as f32 * scale) as u32);
    for (i, px) in bmp.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let i = i as u32;
        *px = [
            (i * 37 % 256) as u8,
            ((i * 91 + 13) % 256) as u8,
            ((i * 53 + 101) % 256) as u8,
            [0, 77, crate::frost::MARK, 255][i as usize % 4],
        ];
    }
    bmp
}

/// FNV-1a over every byte of the bitmap, the fourth of each pixel included.
#[cfg(windows)]
fn frozen_hash(bmp: &Bitmap) -> u64 {
    bmp.pixels.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// Every driven call by a painter that was never told of a layer, at scale 1 and 1.5 and, for
/// the three shadows, at the shadow scale 0.6 too: the call's name and scale, and the hash of
/// the whole bitmap after it.
#[cfg(windows)]
fn frozen_now() -> Vec<(String, u64)> {
    let mut gfx = Gfx::new();
    let mut out = Vec::new();
    for (name, call) in CALLS {
        for scale in [1.0f32, 1.5] {
            let shadow_scales: &[f32] = if name.starts_with("shadow") {
                &[1.0, 0.6]
            } else {
                &[1.0]
            };
            for &k in shadow_scales {
                super::set_shadow_scale(k);
                let mut bmp = frozen_start(scale);
                call(&mut Painter::new(&mut bmp, &mut gfx, scale));
                super::set_shadow_scale(1.0);
                out.push((format!("{name} {scale} {k}"), frozen_hash(&bmp)));
            }
        }
    }
    out
}

/// The hashes [`frozen_now`] gave at `959ffc62`, the tree before the layered painter, on
/// Windows (the system's fonts make the text calls' pixels, so another system's differ). The
/// three frosted calls, which came later, by the frosted menus' code before they met the
/// layered painter (`8daf1b28`'s `gfx/blurred.rs`, unchanged in the merge `d2d37b44`). The
/// tinted soft shadow, the fill outside a hole, the cached control stroke and the coverage
/// mask came after the layered painter and were driven here late: theirs are of `480d3c9b`.
#[cfg(windows)]
const FROZEN: &[(&str, u64)] = &[
    ("fill 1 1", 0x5b675b2d59f5be25),
    ("fill 1.5 1", 0xbc77fe8354e4b5e9),
    ("fill_a 1 1", 0xc6132cea61d53102),
    ("fill_a 1.5 1", 0xc15d947c2665532a),
    ("fill_a_over_chrome 1 1", 0x255540f3a47c5eaf),
    ("fill_a_over_chrome 1.5 1", 0x70cc114f4525c92e),
    ("rbox 1 1", 0x223d1309456d3142),
    ("rbox 1.5 1", 0xd6224eeb12a84abe),
    ("rbox_a 1 1", 0xa093212cb97ac8e1),
    ("rbox_a 1.5 1", 0xb5d868b9360beafb),
    ("rbox_a_over_chrome 1 1", 0xa093212cb97ac8e1),
    ("rbox_a_over_chrome 1.5 1", 0xb5d868b9360beafb),
    ("over_chrome_ink 1 1", 0x6a3f6402796128e4),
    ("over_chrome_ink 1.5 1", 0x6b664cb294c96f2f),
    ("text_over_chrome 1 1", 0x79157d2f2493f69a),
    ("text_over_chrome 1.5 1", 0x93fdde374890bc9f),
    ("icon_over_chrome 1 1", 0xe58fecdaccf72e23),
    ("icon_over_chrome 1.5 1", 0x32780e990d80406b),
    ("frame 1 1", 0xeb3f12ea4fe597fc),
    ("frame 1.5 1", 0xdf3d7ada623a422e),
    ("fill_dev 1 1", 0xbc19fb5d32a7f0a9),
    ("fill_dev 1.5 1", 0xaac6410ae211ece0),
    ("shadow 1 1", 0xaae8cd68150ebf32),
    ("shadow 1 0.6", 0x6c954d78a65a0384),
    ("shadow 1.5 1", 0x49d02260061ae014),
    ("shadow 1.5 0.6", 0x402385448322f042),
    ("shadow_with 1 1", 0x3f1d8f7f9000022b),
    ("shadow_with 1 0.6", 0x4b2b1cbefd2be161),
    ("shadow_with 1.5 1", 0xf00eea91578eded0),
    ("shadow_with 1.5 0.6", 0x032dc9d2aff21651),
    ("shadow_under_frame 1 1", 0x2e18a93289bdb6c7),
    ("shadow_under_frame 1 0.6", 0x348969eb92a60e62),
    ("shadow_under_frame 1.5 1", 0xeb0f6d38119c1db7),
    ("shadow_under_frame 1.5 0.6", 0x0331a40132612c22),
    ("soft_shadow 1 1", 0x552d376a16ecf96b),
    ("soft_shadow 1.5 1", 0x7b6d610a1a11ed10),
    ("soft_shadow_tinted 1 1", 0xa7e24b87053b0caa),
    ("soft_shadow_tinted 1.5 1", 0x0b052495c51ccdad),
    ("fill_outside 1 1", 0xb9ea1874126dfd1d),
    ("fill_outside 1.5 1", 0xd077e4c5686475c3),
    ("polygon 1 1", 0xef2b1038d3521e69),
    ("polygon 1.5 1", 0xdcd5f83d844b197a),
    ("blit 1 1", 0xffdfa27fef69a105),
    ("blit 1.5 1", 0x73f08a6e3aa87afd),
    ("text 1 1", 0xb1efc628de07d0e3),
    ("text 1.5 1", 0xa463de4de19e58d1),
    ("text_with_cut 1 1", 0x667b21fb2ed8b3e5),
    ("text_with_cut 1.5 1", 0x0a008c10309417ae),
    ("text_center 1 1", 0xaf813aba9ae88b05),
    ("text_center 1.5 1", 0xe44f8ab69a105839),
    ("text_right 1 1", 0xc09dedf0c0e45272),
    ("text_right 1.5 1", 0x65581dc0d4cc8dbe),
    ("text_ink_center 1 1", 0x50750891d36bada5),
    ("text_ink_center 1.5 1", 0x46c785ee5de36397),
    ("underline_range 1 1", 0xba22cbc0124a520d),
    ("underline_range 1.5 1", 0x9aa0ae1f267a0d43),
    ("strikethrough_range 1 1", 0xdfe5d222072cbafb),
    ("strikethrough_range 1.5 1", 0x09679883791cd022),
    ("icon 1 1", 0xba474bd7be11bfda),
    ("icon 1.5 1", 0xf8bb1688b846934f),
    ("icon_rotated 1 1", 0xa869b9aaa855279d),
    ("icon_rotated 1.5 1", 0x04957aae9a91589d),
    ("paragraph 1 1", 0x0c50f327e7346046),
    ("paragraph 1.5 1", 0x0610a3a7f8e94bc9),
    ("paragraph_wrapped 1 1", 0x5f5a34b06ff44699),
    ("paragraph_wrapped 1.5 1", 0x913de85898e4d233),
    ("hatch 1 1", 0x9f8db9c76933d487),
    ("hatch 1.5 1", 0xb3057f893dc8b8f9),
    ("stroke_path_dashed 1 1", 0x088cef22fc2784cd),
    ("stroke_path_dashed 1.5 1", 0xb1e19128436b30b2),
    ("frame_dashed 1 1", 0x7ea9130abc0985a3),
    ("frame_dashed 1.5 1", 0xf243c304706b6aa5),
    ("image 1 1", 0x247959095b2c93ea),
    ("image 1.5 1", 0x6f2b92bbbc465ed9),
    ("blit_rgba 1 1", 0x3d4382f1e91d9080),
    ("blit_rgba 1.5 1", 0xd8117715eb51a55f),
    ("wavy_underline 1 1", 0xe02547ff0c387927),
    ("wavy_underline 1.5 1", 0x87b241adefa433b8),
    ("round_off 1 1", 0xfc35fecc2f65383a),
    ("round_off 1.5 1", 0xad1702650b1670c0),
    ("outline 1 1", 0x4237db899597bb4d),
    ("outline 1.5 1", 0xa113870e33b9125e),
    ("fill_path 1 1", 0x9b8e06824f850dca),
    ("fill_path 1.5 1", 0xc0ef0cb84ca38c3e),
    ("stroke_path 1 1", 0x10b08dcb8696bd79),
    ("stroke_path 1.5 1", 0xd3629ccd2ab84adb),
    ("stroke_control_path 1 1", 0xedd0cd469f7edfd3),
    ("stroke_control_path 1.5 1", 0xdafe5cf8b959dae5),
    ("blend_mask 1 1", 0xb1c93cbe0072a99d),
    ("blend_mask 1.5 1", 0x87c84f9ba59de74f),
    ("ring 1 1", 0x3ff2bd6615531860),
    ("ring 1.5 1", 0xc98b1562ddd11233),
    ("arc 1 1", 0xb4f111eddd8bd34c),
    ("arc 1.5 1", 0xc13f163b82c3fc8b),
    ("columns 1 1", 0x346553db8cbcbeb6),
    ("columns 1.5 1", 0xe9ff362cc95f1c1b),
    ("gradient 1 1", 0xb8d898035c0a1bf0),
    ("gradient 1.5 1", 0xe024090e04e2bbaa),
    ("rich_text 1 1", 0xc68afa644b785365),
    ("rich_text 1.5 1", 0x66e8f630eabc2732),
    ("draw_layout_tinted 1 1", 0x132f27426bc5a4f9),
    ("draw_layout_tinted 1.5 1", 0xd064a3caa480d25e),
    ("paint_field_layout 1 1", 0x0770737bc018f5ef),
    ("paint_field_layout 1.5 1", 0x7023fec1bcfea1c6),
    ("paint_field_layout_tinted 1 1", 0x90df9246423cab8c),
    ("paint_field_layout_tinted 1.5 1", 0x95880dc3d3e1a821),
    ("fade 1 1", 0x4f5bb6774d753b32),
    ("fade 1.5 1", 0xe7f136d6199cb94a),
    ("blurred 1 1", 0x914a165fe6ce0653),
    ("blurred 1.5 1", 0xe9b6ef9bf3520714),
    ("blurred_frame 1 1", 0x861c586f907527e6),
    ("blurred_frame 1.5 1", 0x2ff5eda259907b6e),
    ("blur_in_place 1 1", 0x2763a15a6387329c),
    ("blur_in_place 1.5 1", 0xd6e1299995340a53),
];

#[cfg(windows)]
#[test]
fn a_painter_with_no_slot_writes_every_byte_the_base_wrote() {
    // Every driven call, by a painter that was never made layered, over a bitmap whose
    // fourth byte runs through 0, 77, the chrome's mark and 255: the whole BGRA buffer after
    // it, the fourth byte included, is the buffer `959ffc62` left. (A PNG drops the fourth
    // byte; this does not.)
    let now = frozen_now();
    assert_eq!(
        now.len(),
        FROZEN.len(),
        "every call is frozen and no frozen call is gone"
    );
    let mut wrong = Vec::new();
    for ((name, hash), (frozen_name, frozen)) in now.iter().zip(FROZEN) {
        assert_eq!(name, frozen_name, "the calls in the frozen order");
        if hash != frozen {
            wrong.push(format!("{name}: 0x{hash:016x}, was 0x{frozen:016x}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "changed without a slot:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn a_painter_with_no_slot_writes_the_fourth_byte_as_it_always_did() {
    // The weaker check of every system (the frozen comparison above is Windows only, the
    // fonts being the system's): the same calls by a painter that was never made layered,
    // over pixels of every alpha, leave the fourth byte as the painter without the feature
    // leaves it, which is to say untouched by every blend and 255 under every opaque write.
    // Pinned by the two bytes a blend may not write: an alpha that was 0 or 77 stays 0 or 77
    // unless the pixel became opaque.
    let mut gfx = Gfx::new();
    for (name, call) in CALLS {
        if matches!(
            *name,
            "fill_a_over_chrome"
                | "rbox_a_over_chrome"
                | "over_chrome_ink"
                | "text_over_chrome"
                | "icon_over_chrome"
                | "fade"
                | "blit"
        ) {
            // These write alpha by their own older rules, with or without layers.
            continue;
        }
        for start in [0u8, 77] {
            let mut bmp = Bitmap::new(W, H);
            for px in bmp.pixels.as_chunks_mut::<4>().0 {
                *px = [30, 30, 30, start];
            }
            call(&mut Painter::new(&mut bmp, &mut gfx, 1.0));
            for (i, px) in bmp.pixels.as_chunks::<4>().0.iter().enumerate() {
                assert!(
                    px[3] == start || px[3] == 255,
                    "{name}: alpha {} from {start} at {},{}",
                    px[3],
                    i % W as usize,
                    i / W as usize
                );
            }
        }
    }
}

// ---- a frosted surface over open ground -----------------------------------------------------

#[test]
fn a_frosted_surface_over_open_ground_is_opaque_and_shows_the_ground_blurred() {
    // The layer's content is in no pixel of the frame: a blur over a slot sees the ground the
    // application gave, as the window's own pixels show it, and covers the slot with it,
    // tinted (a black ground too, which a premultiplied reading took for see-through and
    // showed as the tint alone). Its curved edge raises the alpha by what it covers, exactly
    // as `rbox` raises it, and its colour there is the copy over the ground by that cover.
    let mut gfx = Gfx::new();
    let s = (0.3f32 * 256.0).round() / 256.0;
    for scale in [1.0f32, 1.5] {
        for ground in [[0, 0, 0], [255, 255, 255], [40, 90, 160]] {
            let bmp = over(&mut gfx, ground, scale, |p| {
                p.blur_in_place(area(), 12.0, 6.0, TINT, 0.3)
            });
            let shape = over(&mut gfx, ground, scale, |p| p.rbox(area(), 12.0, INK));
            let width = bmp.width as usize;
            let mut edge = 0;
            for (i, (px, want)) in bmp
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .zip(shape.pixels.as_chunks::<4>().0)
                .enumerate()
            {
                let at = format!("{ground:?} at {scale}, pixel {},{}", i % width, i / width);
                assert_eq!(px[3], want[3], "{at}: the alpha rbox gives");
                edge += usize::from(px[3] != 0 && px[3] != 255);
                let a = f32::from(px[3]) / 255.0;
                for c in 0..3 {
                    let g = f32::from(ground[2 - c]);
                    let copy = g * (1.0 - s) + f32::from(TINT[2 - c]) * s;
                    let expect = copy * a + g * (1.0 - a);
                    assert!(
                        (f32::from(px[c]) - expect).abs() <= 1.5,
                        "{at}: channel {c} is {}, the tinted ground over the ground by \
                         {a:.3} is {expect:.1}",
                        px[c]
                    );
                }
            }
            assert!(
                edge > 20,
                "{ground:?} at {scale}: the curve was drawn: {edge}"
            );
        }
    }
}

// ---- draws stacked on one another ----------------------------------------------------------------

/// Draws that lie on one another, as an interface stacks them: each one blended over what
/// the ones before left.
const STACKS: &[Call] = &[
    ("four fills at 25/256", |p| {
        for _ in 0..4 {
            p.fill_a(area(), [0, 0, 0], 25.0 / 256.0);
        }
    }),
    ("a scrim, a fill, a hover and a pressed state", |p| {
        p.fill_a(Rect::new(0.0, 0.0, W as f32, H as f32), [0, 0, 0], 0.28);
        p.fill_a(area(), [128, 128, 128], 0.6);
        p.rbox_a(area(), 6.0, [60, 120, 220], 0.12);
        p.rbox_a(area(), 6.0, [60, 120, 220], 0.2);
    }),
    ("fill, fill, shadow, text, hover", |p| {
        p.fill_a(area(), [128, 128, 128], 0.45);
        p.fill_a(area(), INK, 0.3);
        p.shadow(Rect::new(40.0, 36.0, 60.0, 30.0), 8.0, true);
        p.text(
            Face::Ui,
            14.0,
            24.0,
            100.0,
            "Text over them",
            [240, 240, 240],
            150.0,
        );
        p.rbox_a(area(), 6.0, [60, 120, 220], 0.15);
    }),
];

#[test]
fn stacked_draws_over_a_slot_keep_colour_and_alpha_together() {
    // The audit of single calls, for stacks: on a black and on a white ground the alpha must
    // still be the cover the two grounds show, to within two levels (the five draws of a
    // stack each round the colour over each ground and the alpha to the nearest level; a
    // painter that cut the colour down and rounded the alpha drifted three levels apart in
    // four fills, and further with every one more).
    let mut gfx = Gfx::new();
    let mut wrong = Vec::new();
    for scale in [1.0f32, 1.5] {
        for (name, call) in STACKS {
            if let Err(what) = audit(&mut gfx, name, scale, *call, 2) {
                wrong.push(what);
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn a_faint_shadow_over_a_slot_is_drawn_by_its_boxes_joint_cover() {
    // Each of the ten boxes alone rounds to nothing at this strength; together they do not.
    let mut gfx = Gfx::new();
    let bmp = over(&mut gfx, [255, 255, 255], 1.0, |p| {
        p.shadow_with(Rect::new(40.0, 40.0, 80.0, 50.0), 8.0, true, 0.1);
    });
    let joint = 1.0 - (1.0f32 - 0.0024).powi(10);
    let want = (joint * 255.0).round() as i32;
    assert!(want >= 5, "the joint cover is some levels: {want}");
    let at = |x: u32, y: u32| i32::from(bmp.pixels[((y * W + x) * 4) as usize + 3]);
    assert!(
        (at(80, 65) - want).abs() <= 1,
        "inside every box: {}",
        at(80, 65)
    );
    // The tail: further out fewer boxes cover, and it falls off without a hole.
    let tail: Vec<i32> = (27..40).map(|x| at(x, 65)).collect();
    assert!(tail.windows(2).all(|w| w[0] <= w[1]), "{tail:?}");
    assert!(tail.iter().any(|&a| a > 0 && a < want), "{tail:?}");
    // At full strength the outermost box alone is 6 parts of 256 and the tail starts with it.
    let full = over(&mut gfx, [255, 255, 255], 1.0, |p| {
        p.shadow(Rect::new(40.0, 40.0, 80.0, 50.0), 8.0, true);
    });
    let a = i32::from(full.pixels[((65 * W + 80) * 4) as usize + 3]);
    assert!((a - 55).abs() <= 1, "0.216 of 255: {a}");
}

/// Prints how long each driven call takes, by a painter that is not layered (a window without
/// layers) and, where the feature is on, by a layered one: the median of 41 runs of 20 calls,
/// in microseconds, over a bitmap at scale 1.5. A measurement for a person to compare with the
/// same lines printed at another commit (`COST <call> plain <us>`); run it alone in release,
/// `--ignored --nocapture --test-threads 1`.
#[test]
#[ignore = "release measurement: run alone with --ignored --nocapture"]
fn painter_cost() {
    let mut gfx = Gfx::new();
    let start = {
        let mut b = Bitmap::new((W as f32 * 1.5) as u32, (H as f32 * 1.5) as u32);
        b.clear([0x26, 0x26, 0x26]);
        b
    };
    let mut total = [0f64; 2];
    for (name, call) in CALLS {
        let mut line = format!("COST {name:<28}");
        for (k, layered) in [false, true].into_iter().enumerate() {
            if layered && !cfg!(feature = "layers") {
                continue;
            }
            let mut runs = Vec::new();
            for _ in 0..41 {
                let mut bmp = start.clone();
                let t = std::time::Instant::now();
                for _ in 0..20 {
                    let mut p = Painter::new(&mut bmp, &mut gfx, 1.5);
                    #[cfg(feature = "layers")]
                    if layered {
                        p.set_layered();
                    }
                    call(&mut p);
                }
                runs.push(t.elapsed().as_secs_f64() * 1e6 / 20.0);
            }
            runs.sort_by(f64::total_cmp);
            total[k] += runs[20];
            line.push_str(&format!(
                " {} {:9.2}",
                if layered { "layered" } else { "plain" },
                runs[20]
            ));
        }
        println!("{line}");
    }
    println!(
        "COST all plain {:.1} us, layered {:.1} us",
        total[0], total[1]
    );
}
