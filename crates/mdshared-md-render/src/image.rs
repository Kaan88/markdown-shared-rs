//! Decodes the images a document points at. PNG, JPEG, GIF and WebP in-process (the first frame
//! of an animated GIF or WebP; the frames after it are `crate::anim`'s, and only when a shell
//! turns animation on; the format comes from the magic bytes, never the extension); SVG through
//! `mdview-engine`, so its rasterizer and fonts never live in the viewer.
//!
//! The input is capped at 12 MiB and the decoded image at 24 million pixels. An unreadable,
//! unsupported or oversized image leaves the text placeholder the layout already draws.

use std::io::Read;
use std::path::{Path, PathBuf};

use mdshared_md_core::links::{ImageSource, classify_image};

mod local_file;
pub(crate) mod webp;

pub const MAX_BYTES: u64 = 12 * 1024 * 1024;
pub const MAX_PIXELS: u64 = 24_000_000;

/// Resolve the local spelling without consulting the filesystem. Keep literal filenames (for
/// example a wiki embed with a `%` or `#`) as the first choice, then try the URL spelling.
pub(crate) fn local_paths(src: &str, base: Option<&Path>) -> impl Iterator<Item = PathBuf> {
    resolve_local_paths(src, base).into_iter().flatten()
}

fn resolve_local_paths(src: &str, base: Option<&Path>) -> [Option<PathBuf>; 2] {
    let base = base.unwrap_or(Path::new(""));
    // Check the caller's original spelling before joining or normalizing. On Unix,
    // components() folds a leading double slash into the root of a local path.
    let trusted_disk = verbatim_disk(base);
    if has_host_prefix(base) && !trusted_disk {
        return [None, None];
    }
    let src = src.trim();
    let file_url = src
        .get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("file:"));
    // classify_image rejects document-supplied host and device prefixes, including in
    // decoded URLs. A verbatim-disk prefix may only survive resolution from the caller's base.
    let ImageSource::Local(decoded) = classify_image(src, base) else {
        return [None, None];
    };
    let decoded = if file_url && decoded.is_relative() {
        base.join(decoded)
    } else {
        decoded
    };
    if !absolute_local(&decoded, trusted_disk) {
        return [None, None];
    }
    // Check the resolved URL before considering the literal spelling. An encoded
    // network path must not cause even a probe of a same-named literal.
    let literal = (!file_url)
        .then(|| base.join(src))
        .filter(|p| *p != decoded && absolute_local(p, trusted_disk));
    [literal, Some(decoded)]
}

fn has_host_prefix(path: &Path) -> bool {
    let mut head = path
        .as_os_str()
        .as_encoded_bytes()
        .iter()
        .copied()
        .filter(|c| !c.is_ascii_control());
    let slash = |c| c == b'/' || c == b'\\';
    head.next().is_some_and(slash) && head.next().is_some_and(slash)
}

#[cfg(windows)]
pub(crate) fn verbatim_disk(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    path.is_absolute()
        && matches!(
            path.components().next(),
            Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::VerbatimDisk(_))
        )
}

#[cfg(not(windows))]
fn verbatim_disk(_: &Path) -> bool {
    false
}

fn absolute_local(path: &Path, trusted_disk: bool) -> bool {
    if !path.is_absolute() || (has_host_prefix(path) && !(trusted_disk && verbatim_disk(path))) {
        return false;
    }
    #[cfg(windows)]
    let device = path.components().any(|part| {
        matches!(part, std::path::Component::Normal(name) if device_name(&name.to_string_lossy()))
    });
    #[cfg(not(windows))]
    let device = false;
    !device
}

/// Win32 still recognizes these names in ordinary drive paths, even with an extension.
#[cfg(windows)]
fn device_name(name: &str) -> bool {
    let stem = name
        .split(['.', ':'])
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|n| {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
}

pub(crate) fn metadata(path: &Path) -> std::io::Result<std::fs::Metadata> {
    #[cfg(test)]
    if substitute_probe() {
        return Err(std::io::ErrorKind::NotFound.into());
    }
    std::fs::metadata(path)
}

#[cfg(test)]
thread_local! {
    static PROBES: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
fn substitute_probe() -> bool {
    PROBES.with(|n| match n.get() {
        Some(count) => {
            n.set(Some(count + 1));
            true
        }
        None => false,
    })
}

/// Straight-alpha RGBA, row-major.
#[derive(Debug, Clone)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    /// Distance from the top to the text baseline; the bottom for images without one.
    pub baseline: u32,
    pub rgba: Vec<u8>,
}

#[cfg(test)]
pub fn load(path: &Path) -> Option<DecodedImage> {
    decode(&read(path)?)
}

/// The real path of a local file: symbolic links and `..` resolved (`std::fs::canonicalize`).
/// `None` when it does not exist or cannot be resolved. Counts as a probe in the tests.
pub(crate) fn real_path(path: &Path) -> Option<PathBuf> {
    #[cfg(test)]
    if substitute_probe() {
        return None;
    }
    std::fs::canonicalize(path).ok()
}

/// The file's bytes, or `None` when it is unreadable or over [`MAX_BYTES`].
pub(crate) fn read(path: &Path) -> Option<Vec<u8>> {
    #[cfg(test)]
    if substitute_probe() {
        return None;
    }
    let (file, len) = local_file::open(path)?;
    if len > MAX_BYTES {
        return None;
    }
    // Capped again at the read, so a file that grows after the check still cannot exceed the limit.
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    Some(bytes)
}

/// Decodes image bytes the way a document's image is: PNG, JPEG, GIF and WebP in-process, SVG
/// through the engine at its natural size. For a caller that fetched the bytes itself (a remote
/// image) and hands the result to `DocumentRenderer::image_arrived`.
pub fn decode_image(bytes: &[u8]) -> Option<DecodedImage> {
    decode(bytes)
}

/// Picks the decoder from the leading bytes. A decoder that panics on hostile input counts as a
/// failed decode (where the build unwinds), so the page shows the placeholder.
pub(crate) fn decode(bytes: &[u8]) -> Option<DecodedImage> {
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    std::panic::catch_unwind(|| decode_unchecked(bytes))
        .ok()
        .flatten()
}

fn decode_unchecked(bytes: &[u8]) -> Option<DecodedImage> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        decode_png(bytes)
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        decode_jpeg(bytes)
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        decode_gif(bytes)
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        decode_webp(bytes)
    } else if looks_like_svg(bytes) {
        crate::engine::render_svg(bytes)
    } else {
        None
    }
}

/// A text file whose first tag is `<svg`: XML declarations, comments and whitespace may come
/// first, and there is no binary signature to rely on.
pub(crate) fn looks_like_svg(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(1024)];
    let text = String::from_utf8_lossy(head);
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    trimmed.starts_with('<') && trimmed.contains("<svg")
}

fn fits(width: u32, height: u32) -> bool {
    width > 0 && height > 0 && width as u64 * height as u64 <= MAX_PIXELS
}

fn decode_png(bytes: &[u8]) -> Option<DecodedImage> {
    use mdshared_text::image::{Limits, decode};
    let image = decode(bytes, Limits::new(u32::MAX, MAX_PIXELS)).ok()?;
    Some(DecodedImage {
        width: image.width,
        height: image.height,
        baseline: image.height,
        rgba: image.rgba,
    })
}

pub(crate) fn zeroed(len: usize) -> Option<Vec<u8>> {
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(len).ok()?;
    pixels.resize(len, 0);
    Some(pixels)
}

/// Copies a frame, adding opaque alpha to RGB and grey pixels. Reserve the complete output
/// while the decoder still owns its input, so an allocation failure can end the decode.
pub(crate) fn copy_rgba(input: &[u8], components: usize) -> Option<Vec<u8>> {
    if !matches!(components, 1 | 3 | 4) || !input.len().is_multiple_of(components) {
        return None;
    }
    let count = input.len() / components;
    let mut out = Vec::new();
    let bytes = count.checked_mul(4)?;
    #[cfg(test)]
    let bytes = if FAIL_FRAME_COPY.get() {
        usize::MAX
    } else {
        bytes
    };
    out.try_reserve_exact(bytes).ok()?;
    match components {
        1 => {
            for &grey in input {
                out.extend_from_slice(&[grey, grey, grey, 255]);
            }
        }
        3 => {
            for &[r, g, b] in input.as_chunks::<3>().0 {
                out.extend_from_slice(&[r, g, b, 255]);
            }
        }
        4 => out.extend_from_slice(input),
        _ => return None,
    }
    Some(out)
}

#[cfg(test)]
thread_local! {
    pub(crate) static FAIL_FRAME_COPY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn decode_jpeg(bytes: &[u8]) -> Option<DecodedImage> {
    let mut decoder = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(bytes));
    decoder.decode_headers().ok()?;
    let info = decoder.info()?;
    let (width, height) = (info.width as u32, info.height as u32);
    if !fits(width, height) {
        return None;
    }
    let count = (width as usize).checked_mul(height as usize)?;
    let len = decoder.output_buffer_size()?;
    if ![count, count * 3, count * 4].contains(&len) {
        return None;
    }
    let mut pixels = zeroed(len)?;
    decoder.decode_into(&mut pixels).ok()?;
    let rgba = if len == count * 4 {
        pixels
    } else {
        copy_rgba(&pixels, len / count)?
    };
    Some(DecodedImage {
        width,
        height,
        baseline: height,
        rgba,
    })
}

/// First frame of a GIF, composited onto a transparent logical screen: the frame lands at its
/// offset, transparent pixels stay transparent, everything else is the palette colour.
fn decode_gif(bytes: &[u8]) -> Option<DecodedImage> {
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    options.set_memory_limit(gif::MemoryLimit::Bytes(std::num::NonZeroU64::new(
        MAX_PIXELS * 4,
    )?));
    let mut decoder = options.read_info(std::io::Cursor::new(bytes)).ok()?;
    let (screen_w, screen_h) = (decoder.width() as u32, decoder.height() as u32);
    // Only headers have been read so far; check before anything is allocated.
    let frame = decoder.next_frame_info().ok()??;
    let (left, top) = (frame.left as u32, frame.top as u32);
    let (frame_w, frame_h) = (frame.width as u32, frame.height as u32);
    if !fits(frame_w, frame_h) {
        return None;
    }
    // A zero-sized screen turns up in the wild; the frame's own extent then defines the image.
    let width = if screen_w == 0 {
        left + frame_w
    } else {
        screen_w
    };
    let height = if screen_h == 0 {
        top + frame_h
    } else {
        screen_h
    };
    if !fits(width, height) {
        return None;
    }
    let len = frame_w as usize * frame_h as usize * 4;
    if decoder.buffer_size() != len {
        return None;
    }
    let mut pixels = zeroed(len)?;
    decoder.read_into_buffer(&mut pixels).ok()?;
    let mut rgba = zeroed(width as usize * height as usize * 4)?;
    let copy = frame_w.min(width.saturating_sub(left)) as usize * 4;
    // A frame that starts past the screen's right edge has nothing to copy, and its `to` offset
    // could lie beyond the buffer.
    let rows = if copy == 0 {
        0
    } else {
        frame_h.min(height.saturating_sub(top))
    };
    for row in 0..rows {
        let from = row as usize * frame_w as usize * 4;
        let to = ((top + row) as usize * width as usize + left as usize) * 4;
        rgba.get_mut(to..to + copy)?
            .copy_from_slice(pixels.get(from..from + copy)?);
    }
    Some(DecodedImage {
        width,
        height,
        baseline: height,
        rgba,
    })
}

/// Static lossy or lossless WebP, with alpha when the file has it; the first frame (already
/// composited by the decoder) for an animated one.
fn decode_webp(bytes: &[u8]) -> Option<DecodedImage> {
    let mut decoder = webp::decoder(bytes, MAX_PIXELS)?;
    let (width, height) = decoder.dimensions();
    if !fits(width, height) {
        return None;
    }
    let components = if decoder.has_alpha() { 4 } else { 3 };
    let len = width as usize * height as usize * components;
    if decoder.output_buffer_size() != Some(len) {
        return None;
    }
    let mut buffer = zeroed(len)?;
    decoder.read_image(&mut buffer).ok()?;
    let rgba = if decoder.has_alpha() {
        buffer
    } else {
        copy_rgba(&buffer, 3)?
    };
    Some(DecodedImage {
        width,
        height,
        baseline: height,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jpeg_expansion_can_fail_after_decoding_the_input() {
        let bytes = include_bytes!("../../mdshared-text/testdata/halves.jpg");
        assert!(decode_jpeg(bytes).is_some());
        FAIL_FRAME_COPY.set(true);
        let result = decode_jpeg(bytes);
        FAIL_FRAME_COPY.set(false);
        assert!(result.is_none());
    }

    #[test]
    fn opaque_webp_expansion_can_fail_after_decoding_the_input() {
        let bytes = asset("lossy.webp");
        assert!(decode_webp(&bytes).is_some());
        FAIL_FRAME_COPY.set(true);
        let result = decode_webp(&bytes);
        FAIL_FRAME_COPY.set(false);
        assert!(result.is_none());
    }

    #[test]
    fn rejected_image_paths_never_probe_in_layout_or_export() {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let mut observed = Vec::new();
        let mut expected_probes = Vec::new();
        for (src, base, expected) in [
            ("picture.png", None, 0),
            ("//./NUL", Some(base.clone()), 0),
            ("//example.invalid/share/picture.png", Some(base.clone()), 0),
            (
                "%2f%2fexample.invalid/share/picture.png",
                Some(base.clone()),
                0,
            ),
            (
                "file://example.invalid/share/picture.png",
                Some(base.clone()),
                0,
            ),
            (
                "picture.png",
                Some(PathBuf::from("//example.invalid/share")),
                0,
            ),
            ("picture.png", Some(base), 1),
        ] {
            let doc = mdshared_md_core::parse(&format!("![sample]({src})"));
            PROBES.set(Some(0));
            crate::render(
                &doc,
                &crate::Options {
                    base_dir: base.clone(),
                    ..Default::default()
                },
            );
            let layout_probes = PROBES.replace(Some(0)).unwrap();
            crate::export_html(
                &doc,
                &crate::ExportOptions {
                    title: "",
                    theme: crate::LIGHT,
                    base_dir: base.as_deref(),
                    remote_images: false,
                    print: false,
                },
            );
            let export_probes = PROBES.replace(None).unwrap();
            observed.push((src, layout_probes, export_probes));
            expected_probes.push((src, expected, expected));
        }
        assert_eq!(observed, expected_probes);
    }

    #[test]
    fn host_base_is_rejected_before_any_path_can_be_probed() {
        let base = Path::new("//example.invalid/share");
        let local = Path::new(env!("CARGO_MANIFEST_DIR")).join("picture.png");
        assert!(local.is_absolute());
        // The lexical policy refuses a host base before path resolution can erase its prefix,
        // even when the source could otherwise be resolved without that base.
        for src in ["picture.png", local.to_str().unwrap()] {
            assert_eq!(local_paths(src, Some(base)).next(), None, "{src}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_canonical_disk_base_can_load_images_but_document_device_paths_are_refused() {
        use std::path::{Component, Prefix};
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/md/assets")
            .canonicalize()
            .unwrap();
        assert!(matches!(
            base.components().next(),
            Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::VerbatimDisk(_))
        ));
        for src in ["badge.png", "badge%2Epng", "file:badge.png"] {
            let path = local_paths(src, Some(&base))
                .find(|path| path.is_file())
                .expect("existing local image under a canonical disk base");
            assert!(read(&path).is_some());
        }
        for src in [
            r"\\?\C:\badge.png",
            r"\\?\UNC\example.invalid\share\badge.png",
            r"\\.\CON",
            "NUL.png",
            "%5c%5c%3f%5cC%3a%5cbadge.png",
        ] {
            assert!(local_paths(src, Some(&base)).next().is_none(), "{src}");
        }
    }

    #[test]
    fn limits_are_the_plan_numbers() {
        assert!(fits(4000, 6000));
        assert!(!fits(4001, 6000));
        assert!(!fits(0, 100));
        assert_eq!(MAX_BYTES, 12 * 1024 * 1024);
        assert_eq!(MAX_PIXELS, 24_000_000);
    }

    #[test]
    fn oversized_decoder_input_is_rejected_even_if_the_image_is_valid() {
        let mut bytes = asset("badge.png");
        assert!(decode_image(&bytes).is_some());
        bytes.resize(MAX_BYTES as usize, 0);
        assert!(decode_image(&bytes).is_some());
        bytes.push(0);
        assert!(decode_image(&bytes).is_none());
    }

    fn asset(name: &str) -> Vec<u8> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/md/assets");
        std::fs::read(path.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    fn pixel(image: &DecodedImage, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * image.width + x) * 4) as usize;
        image.rgba[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn gif_offset_frame_and_transparency() {
        let image = decode(&asset("offset.gif")).expect("gif decodes");
        assert_eq!((image.width, image.height), (24, 16));
        assert_eq!(image.rgba.len(), 24 * 16 * 4);
        // Outside the frame: transparent.
        assert_eq!(pixel(&image, 0, 0)[3], 0);
        assert_eq!(pixel(&image, 5, 4)[3], 0);
        assert_eq!(pixel(&image, 6, 3)[3], 0);
        assert_eq!(pixel(&image, 18, 12)[3], 0);
        // The frame's border sits at its offset (6, 4), in palette colour 1.
        assert_eq!(pixel(&image, 6, 4), [230, 120, 20, 255]);
        assert_eq!(pixel(&image, 17, 11), [230, 120, 20, 255]);
        // Transparent index inside the frame stays transparent; white elsewhere.
        assert_eq!(pixel(&image, 7, 5)[3], 0);
        assert_eq!(pixel(&image, 10, 6), [255, 255, 255, 255]);
    }

    #[test]
    fn animated_gif_uses_first_frame() {
        let image = decode(&asset("anim.gif")).expect("gif decodes");
        assert_eq!((image.width, image.height), (16, 16));
        let [r, g, b, a] = pixel(&image, 8, 8);
        assert!(r > 150 && g < 100 && b < 100 && a == 255, "{r} {g} {b} {a}");
    }

    #[test]
    fn lossy_webp() {
        let image = decode(&asset("lossy.webp")).expect("webp decodes");
        assert_eq!((image.width, image.height), (32, 32));
        assert_eq!(image.rgba.len(), 32 * 32 * 4);
        assert_eq!(pixel(&image, 16, 16)[3], 255);
        // The source is a red/green gradient: the far corner is redder and greener than the near.
        let (near, far) = (pixel(&image, 1, 1), pixel(&image, 30, 30));
        assert!(far[0] > near[0] + 100 && far[1] > near[1] + 100);
    }

    #[test]
    fn lossless_webp_with_alpha() {
        let image = decode(&asset("alpha.webp")).expect("webp decodes");
        assert_eq!((image.width, image.height), (32, 32));
        assert_eq!(pixel(&image, 0, 0)[3], 0);
        assert_eq!(pixel(&image, 6, 16), [40, 180, 90, 255]);
        assert_eq!(pixel(&image, 15, 15)[3], 128);
    }

    #[test]
    fn animated_webp_uses_first_frame() {
        let image = decode(&asset("anim.webp")).expect("webp decodes");
        assert_eq!((image.width, image.height), (16, 16));
        let [r, g, b, _] = pixel(&image, 8, 8);
        assert!(r > 200 && g > 150 && b < 80, "{r} {g} {b}");
    }

    #[test]
    fn truncated_files_give_none() {
        for name in [
            "offset.gif",
            "anim.gif",
            "lossy.webp",
            "alpha.webp",
            "anim.webp",
        ] {
            let bytes = asset(name);
            for cut in [bytes.len() / 2, bytes.len() - 1, 14, 12, 6, 0] {
                // Must not panic or hang; a cut that removes pixel data must not decode.
                let result = decode(&bytes[..cut]);
                if cut < bytes.len() / 2 + 1 {
                    assert!(result.is_none(), "{name} cut at {cut}");
                }
            }
        }
    }

    #[test]
    fn oversized_headers_are_rejected_before_allocating() {
        // GIF: a 65535 x 65535 screen and frame, with no pixel data behind them.
        let mut gif = b"GIF89a".to_vec();
        gif.extend([0xFF, 0xFF, 0xFF, 0xFF, 0x80, 0, 0]);
        gif.extend([0, 0, 0, 255, 255, 255]);
        gif.push(0x2C);
        gif.extend([0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0]);
        gif.push(2);
        assert!(decode(&gif).is_none());

        // WebP: an extended header claiming 100000 x 100000 (24-bit fields hold width - 1).
        let canvas = 100_000u32 - 1;
        let mut vp8x = vec![0u8; 10];
        vp8x[4..7].copy_from_slice(&canvas.to_le_bytes()[..3]);
        vp8x[7..10].copy_from_slice(&canvas.to_le_bytes()[..3]);
        let mut webp = b"RIFF".to_vec();
        webp.extend((4u32 + 8 + 10).to_le_bytes());
        webp.extend(b"WEBPVP8X");
        webp.extend(10u32.to_le_bytes());
        webp.extend(vp8x);
        assert!(decode(&webp).is_none());
        // The same claim in the plain header must be refused by the pixel limit itself.
        assert!(!fits(100_000, 100_000));
    }

    #[test]
    fn format_comes_from_bytes_not_extension() {
        let dir = std::env::temp_dir().join("mdv-image-sniff");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("really-a-gif.png");
        std::fs::write(&path, asset("offset.gif")).unwrap();
        assert!(load(&path).is_some());
        let path = dir.join("really-a-webp.jpg");
        std::fs::write(&path, asset("lossy.webp")).unwrap();
        assert!(load(&path).is_some());
    }
}
