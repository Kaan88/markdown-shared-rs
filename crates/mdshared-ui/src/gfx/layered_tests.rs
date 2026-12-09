//! The audit of the layered painter ([`Painter::layered`]): every public drawing call of the
//! painter is driven over a layer's slot and its pixels are checked against what the same
//! call leaves over two grounds, black and white. A call that changes a pixel's colour raises
//! its alpha by exactly what it covered, or the host could not take the ground out again: too
//! little alpha is a pixel with more light than its alpha allows (an additive glow on the
//! front surface), too much hides the layer's content.
//!
//! `every_public_drawing_call_of_the_painter_is_driven_here` reads the painter's sources, so a
//! drawing call added later fails it until it is driven here (or named as drawing nothing).

use mdshared_text::Bitmap;

use super::{Along, Face, Gfx, Hatch, Painter, Path, Rect, Rgb, Shade, Wrap};

const W: u32 = 200;
const H: u32 = 150;
const INK: Rgb = [200, 60, 40];

type Call = (&'static str, fn(&mut Painter));

fn area() -> Rect {
    Rect::new(20.0, 20.0, 110.0, 70.0)
}

/// A picture with an opaque half and a half at alpha 128.
fn picture() -> Vec<u8> {
    (0..200)
        .flat_map(|i| [220, 30, 30, if i % 20 < 10 { 255 } else { 128 }])
        .collect()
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
];

/// Public functions of the painter that draw nothing: they measure, move or answer.
const DRAW_NOTHING: &[&str] = &[
    "new",
    "note_layer_slot",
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
];

/// Functions of the painter that only other drawing calls of it use, each driven through
/// those: named so that the list of what is driven stays complete.
const DRIVEN_THROUGH: &[(&str, &str)] = &[
    ("draw_path", "fill_path, stroke_path, ring, arc"),
    ("blit_icon_mask", "icon, icon_rotated"),
    ("lay", "every text call"),
];

/// The names of the public functions in the `impl Painter` blocks of a source file.
fn public_functions(source: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut inside = false;
    for line in source.lines() {
        if line.starts_with("impl") {
            inside = line.contains("Painter");
        } else if line.starts_with("mod tests") || line.starts_with("#[cfg(test)]") {
            inside = false;
        }
        let rest = line
            .strip_prefix("    pub fn ")
            .or_else(|| line.strip_prefix("    pub(crate) fn "))
            .or_else(|| line.strip_prefix("    pub(super) fn "));
        if let (true, Some(rest)) = (inside, rest) {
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
    let sources = [
        include_str!("../gfx.rs"),
        include_str!("covered.rs"),
        include_str!("fixed.rs"),
        include_str!("hatch.rs"),
        include_str!("ink.rs"),
        include_str!("metrics.rs"),
        include_str!("painted.rs"),
        include_str!("rich.rs"),
        include_str!("rounding.rs"),
        include_str!("shadow_scale.rs"),
        include_str!("shapes.rs"),
        include_str!("shaping.rs"),
        include_str!("soft.rs"),
        include_str!("turned.rs"),
    ];
    let mut found = 0;
    let mut missing = Vec::new();
    for name in sources.iter().flat_map(|s| public_functions(s)) {
        found += 1;
        let known = CALLS.iter().any(|(n, _)| *n == name)
            || DRAW_NOTHING.contains(&name.as_str())
            || DRIVEN_THROUGH.iter().any(|(n, _)| *n == name);
        if !known {
            missing.push(name);
        }
    }
    assert!(found > 50, "the sources were read: {found} functions");
    assert!(
        missing.is_empty(),
        "public painter functions neither driven over a slot nor named as drawing nothing: \
         {missing:?}"
    );
}

#[test]
fn the_painter_hands_text_to_the_engine_in_one_place() {
    // Every draw of the text engine into the painter's bitmap is in `Painter::lay`, where a
    // layered painter picks the ink that raises the alpha. (`ink.rs` also draws into a
    // scratch bitmap of its own, to measure.)
    let count = |s: &str| s.matches(".draw_layout_clipped").count();
    let gfx = include_str!("../gfx.rs");
    let before_tests = gfx
        .split_once(
            "
mod tests {",
        )
        .map_or(gfx, |(code, _)| code);
    assert_eq!(count(before_tests), 4, "gfx.rs: the four inks of `lay`");
    let lay = gfx
        .split_once("pub(super) fn lay(")
        .expect("Painter::lay")
        .1;
    let lay = lay
        .split_once(
            "
    }
",
        )
        .expect("its end")
        .0;
    assert_eq!(count(lay), 4, "and they are in `lay`");
    for (name, source, allowed) in [
        ("covered.rs", include_str!("covered.rs"), 0),
        ("hatch.rs", include_str!("hatch.rs"), 0),
        ("ink.rs", include_str!("ink.rs"), 1),
        ("metrics.rs", include_str!("metrics.rs"), 0),
        ("painted.rs", include_str!("painted.rs"), 0),
        ("rich.rs", include_str!("rich.rs"), 0),
        ("rounding.rs", include_str!("rounding.rs"), 0),
        ("shapes.rs", include_str!("shapes.rs"), 0),
        ("soft.rs", include_str!("soft.rs"), 0),
        ("turned.rs", include_str!("turned.rs"), 0),
    ] {
        let code = source
            .split_once(
                "
#[cfg(test)]",
            )
            .map_or(source, |(code, _)| code);
        assert_eq!(count(code), allowed, "{name}");
    }
}

/// The whole bitmap as a slot of `ground`, with `call` drawn over it.
fn over(gfx: &mut Gfx, ground: Rgb, scale: f32, call: fn(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new((W as f32 * scale) as u32, (H as f32 * scale) as u32);
    for px in bmp.pixels.as_chunks_mut::<4>().0 {
        *px = [ground[2], ground[1], ground[0], 0];
    }
    let mut p = Painter::new(&mut bmp, gfx, scale);
    p.note_layer_slot();
    call(&mut p);
    bmp
}

/// What the audit found wrong with one call, worst first: the pixel, and the numbers.
fn audit(gfx: &mut Gfx, name: &str, scale: f32, call: fn(&mut Painter)) -> Result<usize, String> {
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
            if cb > a + 1 {
                return Err(format!("{at}: colour {cb} above alpha {a} (a glow)"));
            }
            // Over white, what is not white is covered: the two grounds differ by 255 where
            // nothing covers, so the cover is 255 less their difference.
            let cover = 255 - (cw - cb);
            if (cover - a).abs() > 1 {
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
            match audit(&mut gfx, name, scale, *call) {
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
fn a_painter_with_no_slot_writes_the_fourth_byte_as_it_always_did() {
    // The same calls by a painter that was never told of a slot: over pixels of every alpha
    // the fourth byte ends as the painter without the feature leaves it, which is to say
    // untouched by every blend and 255 under every opaque write. Pinned by the two bytes a
    // blend may not write: an alpha that was 0 or 77 stays 0 or 77 unless the pixel became
    // opaque.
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
