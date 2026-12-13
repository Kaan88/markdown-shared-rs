# Picture decoding and drawing limits

The Markdown renderer checks a 12 MiB encoded size and a 24-million-pixel decoded size for
document pictures. PNG now shares the `mdshared-text` decoder with thumbnails, picture widgets
and window icons. It checks the IHDR before reading image data, keeps the PNG decoder's
allocation limit, and requests no text or colour profile data. JPEG checks the dimensions from
the decoder's headers and the required output byte count before requesting pixels. The decoder's
own progressive scan limit remains in effect. The legacy `decode_png_rgba` entry point retains
its 4096 px side limit. The generic PNG/JPEG API takes the caller's `Limits`.

GIF checks the screen and frame dimensions before allocating pixels, including the extent a
first frame supplies when the screen is zero. WebP checks the RIFF boundaries and the sizes in
both the container and its image bitstreams before opening the decoder. The animation worker
checks the encoded size too. The existing playback caps are 4 million pixels and 10,000 frames.
A delay of 10 ms or less plays as 100 ms. The longest delay fits in the format's field
(16-bit hundredths of a second for GIF or 24-bit milliseconds for WebP). Pictures that exceed
the playback limits can still display a first frame within the still-picture limits.
Playback uses the same overflow-safe size comparison when requesting and preparing a
small frame. The renderer checks source bytes and clips the fitted frame before copying.

The image resampler refuses outputs over 65,536 px on either axis or 40 million pixels.
`Bitmap::new` returns an empty bitmap for an unrepresentable size, an allocation over 256 MiB,
or a failed reservation. Bitmap drawing clips before iterating and checks source buffer lengths.
The UI painter checks that scaled edges are finite and sides fit in device coordinates.
It bounds its intermediate buffer at 256 MiB.
Thumbnail file reads enforce the encoded byte limit on the file handle, including cached PNGs.
The glyph draw path skips invalid fonts and unrepresentable placements.

## Application paths

- mdedit's Markdown preview uses the toolkit server and renderer. Pasting a PNG writes the
  clipboard bytes to a file and inserts a link, so the preview uses the same PNG decoder.
  Windows DIB-to-PNG conversion is in mdedit. Its notes view uses `decode_png_rgba` for the
  PNG thumbnail bytes. The separate mdedit-ai image resize utility calls decoders directly.
- mdview uses the renderer for local pictures and passes fetched bodies into
  `DocumentRenderer::remote_arrived`. Its zoom receives already decoded pixels. Both
  applications pick up the toolkit changes when their pins move.
- `mdshared-fetch` supplies bounded encoded bytes and `mdshared-app::pool` runs the thumbnail
  job. Their unwind guards do not change decoder behavior in an abort build.
- Raw RGBA from the preview protocol and cover art, and BGRA from `live_picture`, already
  have checked size or stride arithmetic. They bypass the encoded-image decoders.
- Markdown SVG already goes through the separate `mdview-engine` process, which has a
  deadline and a memory limit. A helper crash leaves the placeholder. ICO has no toolkit
  decoder. An application that supplies a `picture::Decoder` for ICO, SVG or another format
  owns its pre-decode checks and decoder behavior.

## Residual risk

The pinned in-process codecs are `png` 0.18.1, `zune-jpeg` 0.5.15, `gif` 0.14.2 and
`image-webp` 0.2.5. An internal panic or allocation failure in one of those codecs can still
end an abort build. Bounds checks and fuzz coverage reduce the risk for tested inputs.
There is no measured failure rate for arbitrary pictures. The SVG helper uses `resvg` and
`usvg` 0.47.0.

PNG, GIF and WebP publish fuzz harnesses. Zune runs JPEG fuzzing in CI. Image-rs also
exercises these formats through OSS-Fuzz. No dedicated upstream resvg fuzz run was verified.
[PNG](https://github.com/image-rs/image-png/tree/master/fuzz),
[GIF](https://github.com/image-rs/image-gif/tree/master/fuzz),
[WebP](https://github.com/image-rs/image-webp/tree/main/fuzz),
[Zune](https://github.com/etemesi254/zune-image/actions),
[image-rs OSS-Fuzz](https://raw.githubusercontent.com/google/oss-fuzz/master/projects/image-rs/build.sh)

## Regression cases

| Input | Guard |
|---|---|
| NaN rounded-rectangle sides, or a rounded rectangle extending beyond the largest integer coordinate | Refuse non-finite geometry and clip the opaque span with saturating arithmetic |
| Unrepresentable bitmap or source size, or an image origin at an extreme integer coordinate | Check the byte count and clip before either sampling loop |
| A resample wider than its limit, or an image whose public dimensions no longer match its pixels | Check the requested size before allocating weights and validate the source buffer |
| Absent font face or glyph placement at an extreme integer coordinate | Skip an unreadable face and clip the glyph with saturating offsets |
| An animation target whose doubled width would overflow, or an encoded animation over 12 MiB | Compare safely and check the encoded size before opening |
| A pre-scaled animation frame with an extreme viewport offset or a short pixel buffer | Clip its destination and check the source byte count before copying rows |
| A standalone PNG header over the pixel limit, or a cached PNG over the encoded file limit | Check the header before reading data and the file length before reading the cache |
| A picture with non-finite edges, an unrepresentable scaled size, or too much scratch space | Check the geometry before conversion and bound the horizontal pass |

## Verification

On Windows, the release workspace passed 5,879 tests with 155 ignored. The combined UI
feature run passed 667 tests, the host-only run passed 396, and the preview server run
passed 43. Formatting and all six Clippy runs passed. A headless release executable built with
`panic = "abort"` processed 1,652 mutated or truncated PNG, JPEG, GIF and WebP inputs.
The deterministic PNG and JPEG mutation test also exercises the decoders directly.

All 20 cases selected for guard removal failed when their checks were disabled. The
resampling test used 65,537 pixels for the guard-removal run to keep its memory bounded.
The guarded test also rejects `Image::scaled(u32::MAX, 1)`. Five other UI debug tests
failed with arithmetic overflow on the starting revision and still fail in debug.

The Windows workspace run supplied `MDV_ENGINE` for the golden tests so they found the
engine executable in Cargo's shared build folder.

On the shared Windows machine, the release glyph benchmark drew 6,360 cached glyphs in
about 0.89 ms on the starting revision and 1.05 ms with the checks (median of three runs
each). After the first cold-cache round, the page benchmark measured 0.43–0.47 ms before
and 0.44–0.45 ms after. These timings cover the text engine. Application frame times,
launch and memory budgets were not measured. The application binaries, Linux and macOS
were not run. Visual verification used the automated Windows goldens.
