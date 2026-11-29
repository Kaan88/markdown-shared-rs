//! Pixel comparison against the approved images in `fixtures/md/golden/`.
//!
//! The goldens use this host's system fonts (Segoe UI, Consolas), so they are compared only on
//! Windows; elsewhere the test passes with a note until the renderer bundles its fonts. Rendering
//! is on the CPU and deterministic: with nothing changed, no pixel differs. The small allowance is
//! for a font or library update nudging an edge, not for real changes. A share of the page would
//! be too loose: a gantt axis that lost half its labels changed 646 pixels, 0.02% of a 4071 px page.
//!
//! The goldens are the toolkit's own glyph rasteriser: on Windows the text engine draws with
//! DirectWrite by default (roadmap TS6), so these renders turn it off for the process while
//! they run, under a lock, and put it back afterwards, a panic included. `render` makes its own
//! engine, so there is no engine to switch instead. A call in code wins over the
//! `MDSHARED_DIRECTWRITE` environment variable, so these tests pass with it set to either value.
//! A separate test checks that the DirectWrite renders lay out the same pages.
//!
//! After an intended visual change, regenerate with `MDV_BLESS=1 cargo test --release -p
//! mdshared-md-render --test golden` and review the new images before committing them.

use mdshared_md_render::{DARK, LIGHT, Options, Theme, render};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Held while a test renders with the process's DirectWrite default changed, so no other test
/// of this file renders meanwhile.
static DEFAULT: Mutex<()> = Mutex::new(());

/// Puts the process's DirectWrite default back to what it was when dropped, also while a failed
/// render unwinds.
struct Restore(bool);

impl Drop for Restore {
    fn drop(&mut self) {
        mdshared_text::text::set_directwrite_default(self.0);
    }
}

/// The page of `fixture` at `scale` in `theme`, with DirectWrite's glyphs or the toolkit's.
fn render_with(
    fixture: &str,
    theme: Theme,
    scale: f32,
    directwrite: bool,
) -> mdshared_text::Bitmap {
    let showcase = root().join(format!("fixtures/md/{fixture}.md"));
    let doc = mdshared_md_core::parse_bytes(&std::fs::read(&showcase).unwrap());
    let _held = DEFAULT.lock().unwrap_or_else(|e| e.into_inner());
    // Declared after the lock, so it is dropped, and the default restored, before the lock goes.
    let _restore = Restore(mdshared_text::text::directwrite_default());
    mdshared_text::text::set_directwrite_default(directwrite);
    let rendered = render(
        &doc,
        &Options {
            width: 780.0,
            scale,
            theme,
            max_height: None,
            base_dir: showcase.parent().map(Path::to_path_buf),
        },
    );
    rendered.bitmap
}

mod common;

/// A pixel counts as different when any channel differs by more than this.
const CHANNEL_TOLERANCE: u8 = 24;
/// At most this many pixels may differ.
const MAX_DIFFERENT: usize = 64;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Decodes an 8-bit RGB PNG into (width, height, RGB bytes).
fn read_rgb(path: &Path) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::BufReader::new(
        std::fs::File::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display())),
    ));
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgb, "{}", path.display());
    assert_eq!(info.bit_depth, png::BitDepth::Eight, "{}", path.display());
    buf.truncate(info.buffer_size());
    (info.width, info.height, buf)
}

fn check(fixture: &str, name: &str, theme: Theme, scale: f32) {
    common::engine_available();
    let bitmap = &render_with(fixture, theme, scale, false);
    let golden = root().join(format!("fixtures/md/golden/{fixture}-{name}.png"));
    if std::env::var_os("MDV_BLESS").is_some() {
        bitmap.write_png(&golden).unwrap();
        return;
    }
    let (width, height, expected) = read_rgb(&golden);
    assert_eq!(
        (bitmap.width, bitmap.height),
        (width, height),
        "{fixture}-{name}: page size changed"
    );
    let mut different = 0usize;
    let mut first = None;
    for (i, (actual, expected)) in bitmap
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(expected.as_chunks::<3>().0.iter())
        .enumerate()
    {
        // The bitmap is BGRA, the PNG RGB.
        let actual = [actual[2], actual[1], actual[0]];
        if actual
            .iter()
            .zip(expected)
            .any(|(a, e)| a.abs_diff(*e) > CHANNEL_TOLERANCE)
        {
            different += 1;
            first.get_or_insert((i as u32 % width, i as u32 / width));
        }
    }
    let share = different as f64 / (width as f64 * height as f64);
    if different > MAX_DIFFERENT {
        let dir = std::env::temp_dir();
        let out = dir.join(format!("mdshared-golden-actual-{fixture}-{name}.png"));
        _ = bitmap.write_png(&out);
        panic!(
            "{fixture}-{name}: {different} pixels ({:.3}%) differ, first at {first:?}; actual written to {}",
            share * 100.0,
            out.display()
        );
    }
}

#[test]
fn fixtures_match_the_goldens() {
    if !cfg!(windows) {
        eprintln!("golden comparison skipped: the goldens use Windows system fonts");
        return;
    }
    for (name, theme, scale) in [
        ("light@1.0", LIGHT, 1.0),
        ("light@1.5", LIGHT, 1.5),
        ("dark@1.0", DARK, 1.0),
        ("dark@1.5", DARK, 1.5),
    ] {
        check("showcase", name, theme, scale);
    }
    // Table widths: narrow, wrapping, spans, stated widths, inside a list and a quote.
    check("tables", "light@1.0", LIGHT, 1.0);
    check("tables", "dark@1.5", DARK, 1.5);
}

/// `fixtures/floats.md`: floated images with paragraphs, a heading, lists, a quote, code, a table
/// and a rule beside or below them, a float inside a list item and one at the end of the page.
#[test]
fn floats_match_the_golden() {
    if !cfg!(windows) {
        eprintln!("golden comparison skipped: the goldens use Windows system fonts");
        return;
    }
    check("floats", "light@1.0", LIGHT, 1.0);
    check("floats", "dark@1.5", DARK, 1.5);
}

/// DirectWrite's glyphs (TS6) change pixels, never the page: the same size at every fixture,
/// theme and scale, and on Windows different pixels.
#[test]
fn directwrite_renders_lay_out_the_same_pages() {
    common::engine_available();
    for (fixture, theme, scale) in [
        ("showcase", LIGHT, 1.0),
        ("showcase", DARK, 1.5),
        ("tables", LIGHT, 1.25),
        ("floats", DARK, 1.0),
    ] {
        let toolkit = render_with(fixture, theme, scale, false);
        let native = render_with(fixture, theme, scale, true);
        assert_eq!(
            (native.width, native.height),
            (toolkit.width, toolkit.height),
            "{fixture} at {scale}"
        );
        assert_eq!(native.pixels != toolkit.pixels, cfg!(windows), "{fixture}");
    }
}
