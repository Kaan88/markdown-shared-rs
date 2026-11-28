//! Drawing with a fixed list of font files (roadmap TK1, Purge's TK-1), with no window:
//! `cargo run --release -p mdshared-ui --example fixed_fonts [-- <out.png> [font files...]]`.
//!
//! It makes [`mdshared_text::FixedFonts`] from the three test fonts of
//! `crates/mdshared-text/testdata/fonts` (or from the font files named after the PNG path), a
//! [`Gfx::with_fonts`] from them, and draws a few lines of a consent dialog in the regular and
//! the semibold face into a bitmap, which it writes as a PNG (by default
//! `target/specimen/fixed_fonts.png` under the repository). Each line first goes through the
//! escape rule the way Purge's broker should apply it: every character of a cluster that a layout
//! of the whole line draws with a `.notdef` in either face ([`FixedFonts::undrawn`] with
//! [`Face::weight`]) is written as `\u{hex}`. The lines as escaped are printed on stdout. Before
//! that it checks the broker's first rule with [`FixedFonts::has_glyph`]: if the fonts lack a
//! glyph for a printable ASCII character, U+26A0, U+2022, U+00B7 or U+2026 (the painter's
//! ellipsis), it draws nothing and exits with 1, as the broker then asks with the TaskDialog.
//!
//! The test fonts draw every glyph as a rectangle or a triangle, so the picture shows which
//! characters were drawn and which were escaped, not what a real font looks like. Nothing is
//! read from the system's font collection.

use mdshared_text::{Bitmap, FixedFonts, fixed_fonts};
use mdshared_ui::gfx::{Face, Gfx, Painter, Rect};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// `line` with every character of a cluster the fonts cannot draw in either face written as
/// `\u{hex}` (lower case, no padding), the form Purge's `consent::text::shown` uses.
fn escaped(fonts: &FixedFonts, line: &str) -> String {
    let mut undrawn = fonts.undrawn(Face::Ui.weight(), line);
    undrawn.extend(fonts.undrawn(Face::Semibold.weight(), line));
    let mut out = String::new();
    for (i, c) in line.char_indices() {
        if undrawn.iter().any(|r| r.contains(&i)) {
            let _ = write!(out, "\\u{{{:x}}}", c as u32);
        } else {
            out.push(c);
        }
    }
    out
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut args = std::env::args_os().skip(1);
    let out = args
        .next()
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("target/specimen/fixed_fonts.png"));
    let mut files: Vec<PathBuf> = args.map(PathBuf::from).collect();
    if files.is_empty() {
        let dir = root.join("crates/mdshared-text/testdata/fonts");
        files = [
            "fixed-regular.ttf",
            "fixed-semibold.ttf",
            "fixed-symbol.ttf",
        ]
        .iter()
        .map(|f| dir.join(f))
        .collect();
    }
    let paths: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    let fonts = match fixed_fonts(&paths) {
        Ok(fonts) => fonts,
        Err(e) => {
            // The broker's rule: no fonts, no toolkit window (it asks with the TaskDialog).
            eprintln!("no window: {e}");
            std::process::exit(1);
        }
    };
    println!("families: {:?}", fonts.family_names());
    // The broker's first rule: the characters its own words and every escape are made of must
    // all be drawable, or there is no toolkit window.
    // U+2026 too: the painter ends a line it shortens with it.
    let fixed = ('\u{21}'..='\u{7e}').chain(['\u{26a0}', '\u{2022}', '\u{b7}', '\u{2026}']);
    for c in fixed {
        if !(fonts.has_glyph(Face::Ui.weight(), c) && fonts.has_glyph(Face::Semibold.weight(), c)) {
            eprintln!("no window: the fonts have no glyph for {c:?}");
            std::process::exit(1);
        }
    }

    let lines = [
        (Face::Semibold, "\u{26a0} Delete 3 items?"),
        (Face::Ui, "\u{2022} C:\\\u{65e5}\u{672c}\\app.exe"),
        (
            Face::Ui,
            "\u{2022} AxB \u{430}\u{e9} \u{1f600} x\u{20dd} A\u{20dd}",
        ),
        (Face::Semibold, "Delete"),
    ];
    let (w, h, scale) = (480u32, 180u32, 1.5f32);
    let mut bmp = Bitmap::new(w, h);
    let mut gfx = Gfx::with_fonts(&fonts);
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        let (lw, lh) = (w as f32 / scale, h as f32 / scale);
        p.fill(Rect::new(0.0, 0.0, lw, lh), [250, 250, 250]);
        for (i, (face, line)) in lines.iter().enumerate() {
            let shown = escaped(&fonts, line);
            println!("{face:?}: {shown}");
            let cy = 18.0 + i as f32 * 28.0;
            p.text(*face, 14.0, 12.0, cy, &shown, [20, 20, 20], lw - 24.0);
        }
    }
    if let Some(dir) = out.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match bmp.write_png(&out) {
        Ok(()) => println!("wrote {}", out.display()),
        Err(e) => {
            eprintln!("cannot write {}: {e}", out.display());
            std::process::exit(1);
        }
    }
}
