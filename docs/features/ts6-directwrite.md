# Glyphs rasterised by DirectWrite on Windows (`mdshared_text::text`, TS6)

The owner compared the text-sharpness sheet ([ts-comparison-sheet.md](ts-comparison-sheet.md))
and chose native DirectWrite as the default on Windows, with a switch to turn it off. This is
that change. **What changes for applications:** every Windows application's text looks like a
native application's after its next pin, with nothing to change in its code. Nothing moves: the
toolkit's shaping, line breaking, glyph positions, line heights, measuring, caret stops, hit
testing and the terminal grid (box drawing as shapes included) are exactly as before; only the
pixels of each glyph differ. Linux and macOS are untouched.

## Design

**What stays the toolkit's.** parley shapes and lays out; the engine walks the layout's glyphs
and puts each one at the same pen position as before (x to a quarter pixel, the baseline on a
whole pixel). The glyph cache is the same: one key per font blob, face index, glyph, exact
device size, quarter-pixel x phase and variable-font instance.

**What DirectWrite does** (`text/directwrite.rs`, Windows only, the one file with `unsafe`).
On a cache miss for a glyph that is not a colour glyph, the engine gives DirectWrite a
one-glyph `DWRITE_GLYPH_Run on Windows 11 (ClearType on, RGB, DirectWrite gamma 1.8, enhanced contrast 0.5,
ClearType level 1):

- `cargo test --release -p mdshared-text`: 83 pass. New: 12 in `text/directwrite_tests.rs`,
  7 in `text/native_tests.rs` (see the commit). The tests of the toolkit's own rasteriser
  (`vertical_tests.rs`, `experiment_tests.rs`) now make their engines with DirectWrite off
  (`TextEngine::toolkit`, test only); none was changed otherwise.
- `cargo test --release --workspace --no-fail-fast`: everything passed except three, which were
  updated deliberately. `mdshared-md-render`'s goldens (approved on the toolkit's rasteriser)
  now render with the process default off under a lock, and a new test checks the DirectWrite
  pages have the same sizes. `mdshared-ui`'s link test "a link at rest is plain text in the
  accent" draws on the toolkit's rasteriser, because the link clips its text to its rectangle
  and DirectWrite's ClearType fringe can reach one pixel past the advance (two pixels of the last
  letter were trimmed); a new test checks the DirectWrite drawing inside and outside the
  rectangle. That trimmed fringe is a small real effect of the link's clip, left as it is.
- `mdshared-ui`'s new `gfx/directwrite_tests.rs`: a paragraph's layout, lines, stops, widths,
  caret stops and elision identical with DirectWrite on and off at three scales, each line's
  ink within a pixel; a terminal grid's metrics identical, box drawing the same pixels, every
  other cell's ink within a pixel.
- Clippy with `-D warnings`: the workspace, `mdshared-ui` with
  `recycle,media-session,notify,a11y,host,term` and with `host`. `check-unsafe.sh`,
  `check-catalogue.sh`, `cargo fmt --check`.
- The sheet at 100%, 125% and 150% (`text_sheet` into a directory of the build), looked at by
  the agent in enlarged crops, and the ink figures above computed from it.
- Linux: clippy of `mdshared-text`, `mdshared-md-render` and `mdshared-ui` (feature `term`,
  all targets) for `x86_64-unknown-linux-gnu` with a stub `pkg-config`: type-checked, nothing
  linked or run.
- macOS: clippy of `mdshared-text` (all targets) for `x86_64-apple-darwin`: type-checked,
  nothing linked or run.

Not run or not seen: the sheets and the change in real applications have not been seen by a
person; no application was run with it. BGR and greyscale were tested on synthetic masks only
(this screen is RGB with ClearType on). A system with ClearType tuned to another gamma or
contrast, a high-contrast theme, and Windows versions without `IDWriteFactory5` (before
Windows 10 1703) or `IDWriteFactory6` (variable instances, before 1803) were not tried: the
code falls back to the toolkit's rasteriser there by design. Changing the ClearType settings
while an application runs takes effect for threads that start afterwards.` at the device size and asks
`IDWriteFactory3::CreateGlyphRunAnalysis` for its coverage, with the pen's quarter-pixel phase
as the baseline origin's x:

- rendering mode ClearType natural symmetric, the mode Direct2D draws interface text in (the
  sheet's native column uses the same), measuring mode natural, grid fit `DEFAULT`, which is the
  font's own (its `gasp` table), as native applications get it;
- ClearType antialiasing and the 3x1 texture when the engine's `Subpixel` is RGB or BGR (BGR
  mirrors the texture), greyscale and the 1x1 texture for `Subpixel::None`. The engine still
  follows the system's ClearType on/off and stripe order through `platform::subpixel_order`,
  as before;
- the font face is made from the very bytes parley chose: DirectWrite's in-memory font file
  loader reads parley's blob in place (no copy). A tiny COM object owning a clone of the blob is
  passed as the "owner", so the bytes stay alive for as long as DirectWrite holds the file. The
  face index is parley's. A variable font at a non-default instance (Segoe UI Variable at
  semibold, for example) gets its axis values back from parley's normalised coordinates, by
  bisection through skrifa's user-to-normalised mapping (`avar` included), and is made with
  `IDWriteFactory6::CreateFontFaceReference`.

**Blending** (`text/native.rs`). Direct2D does not blend a ClearType mask linearly. It first
applies the "enhanced contrast" of the rendering parameters, less of it the lighter the ink (none
from three quarters lightness), then an alpha correction for the gamma that depends on each
channel of the ink, and mixes ink into the background with the result. The coefficients are the
ones Windows Terminal's renderer publishes for matching DirectWrite (its `dwrite.hlsl`). The
gamma, enhanced contrast and ClearType level are the analysis'
`GetAlphaBlendParams` under the system's rendering parameters (`CreateRenderingParams`, the
primary monitor's), and the greyscale contrast is `IDWriteRenderingParams1`'s. Because both
steps depend only on the ink and the coverage, never on the background, they fit the engine's
existing blend: per-channel tables of 256 values for an ink, made the first time that ink is
drawn (up to 64 kept). Light text on a dark ground is therefore drawn as DirectWrite draws it:
partly covered pixels of light ink rise, those of dark ink fall. A ClearType level under 1 mixes
each subpixel toward the pixel's mean, as the hidden TS5 switch did.

**Caching and lifetime.** The DirectWrite objects live in a per-thread cache, made on the first
miss: an isolated factory (nothing registered in the process's shared one), the loader, the
rendering parameters, and up to 256 font faces (the cache starts over past that; a face
DirectWrite refused is remembered as refused). Engines hold none of it, so a `TextEngine` stays
`Send`. `DWriteCreateFactory` needs no COM initialisation and none is done. The loader is
unregistered when the thread's cache is dropped. Cache hits are as before: the blend tables of
an entry are found by a short search in a list of inks; the mask blit is the same code.

**Fallbacks.** The engine keeps its own rasteriser for: colour glyphs (emoji; checked first,
exactly as before, so they keep swash's colour outlines and bitmaps. DirectWrite's colour layers
were not taken on: they need a per-layer colour run and a different blit, and the emoji look is
not part of this decision); a face DirectWrite cannot load (not a font it supports, a face index
past the file's last, an in-memory loader or a variable-font factory the system lacks); a glyph
id past the font's last (DirectWrite would draw the missing-glyph box where the toolkit draws
nothing); a texture with no ink or over 4 million pixels; a device size not between 0 and 1024
px; and any error from any call. Nothing is reported. The toolkit's experiments (`Experiment`,
still hidden) act on its own rasteriser only.

## API added (all additive)

In `mdshared_text::text` (re-exported paths unchanged):

```rust
pub const DIRECTWRITE_ENV: &str = "MDSHARED_DIRECTWRITE";
pub fn set_directwrite_default(on: bool);
pub fn directwrite_default() -> bool;
impl TextEngine {
    pub fn directwrite(&self) -> bool;
    pub fn set_directwrite(&mut self, on: bool);
}
```

In `mdshared-ui`: `Gfx::set_directwrite(&mut self, on: bool)`, `Gfx::directwrite(&self) ->
bool`, `termview::CellFont::set_directwrite(&mut self, on: bool)` and
`CellFont::directwrite(&self) -> bool`.

**The opt-out, and which layer.** A new engine starts with `directwrite_default()`: on on
Windows, always off elsewhere. The layer for an application is the process default, because a
window has several engines (the painter's, the terminal's, the Markdown renderer's, the rich-text
tests' own): call `set_directwrite_default(false)` once at start, before making painters, and
every engine follows. To switch live (a setting changed while the window is open), call
`Gfx::set_directwrite` and `CellFont::set_directwrite` (or `TextEngine::set_directwrite`) and
repaint; a change empties that engine's glyph cache. For comparing by eye without rebuilding, the
environment variable `MDSHARED_DIRECTWRITE=0` (or `off`, `false`, `no`) starts the default off and
`1` (`on`, `true`, `yes`) on; it is read once per process. **Code wins over it:** after any call of
`set_directwrite_default` the variable no longer counts, and an engine's own switch always wins. So
it compares the two only in an application that does not call the function. A host
`Config` setting was not added (the host is another piece of work); a host application calls
`set_directwrite_default` before `host::run`.

New dependency of `mdshared-text`, Windows only: `windows = "=0.62.2"` with
`Win32_Foundation` and `Win32_Graphics_DirectWrite`, and `windows-core = "=0.62.2"` (named for
the `implement` macro). Both were already in `Cargo.lock`; no new crate.

## The sheet

`examples/text_sheet.rs` has a tenth column, **TS6 toolkit**: the toolkit with this change (its
painter and terminal with DirectWrite on), beside **TS6**, DirectWrite's own layout and drawing
through Direct2D. Every other column, and the labels, have DirectWrite turned off, so they show
what they showed before. Sheets at 100%, 125% and 150% were drawn and looked at by the agent
(see below); the owner has not looked at them.

What the comparison showed: in the toolkit's column the glyphs look like the native column's,
the same weight, the same colour fringes, the same light-on-dark brightness. Measured over the
settings row and the two body lines of each panel, the total ink (the sum of each channel's
difference from the ground) of the two columns agrees within 1% at all three scales, light and
dark, as do the colourfulness of the fringes (sum of each pixel's channel spread) and the counts
of fully and partly covered pixels. Today's column differs from both by up to 13% in ink (at
125%, where today's unhinted fractional sizes come out heavier) and has about 13% less colour
in its fringes. What still
differs is where things are, by design: line positions and letter spacing are the toolkit's
(lines can sit a pixel apart from DirectWrite's own layout, and a word can end a pixel or two
earlier or later), and the terminal keeps its box drawing as shapes that join, where the native
column takes them from the font.

## Performance

Release builds on Windows 11, the machine shared with other builds (so each figure is the best
of several runs; single runs varied by up to 30%). `text_draw_speed` draws 6,360 glyphs of
16 px text from a warm cache; `text_miss_speed` (new) draws a page of 15 px text with a new
engine each time, every distinct glyph a miss once (96 misses a page).

| | warm frame, per glyph | a page of new text | per miss |
|---|---|---|---|
| before (the branch's base, 7f9e5b2) | 146 ns | 1.04 ms | 10.8 us |
| after, DirectWrite off | 139 ns | 1.03 ms | 10.7 us |
| after, DirectWrite on | 142 ns | 0.43 to 0.72 ms | 4.5 to 7.5 us |

A cache hit is the same blit through the same kind of table; with DirectWrite on it costs about
3% more per glyph because its masks are about 6% larger (ClearType reaches a pixel further at
the sides, natural symmetric antialiasing a row further at the top and bottom: 30,018 cached
bytes for the page against 28,410). A miss is faster with DirectWrite than with the toolkit's
rasteriser and its vertical fitting. The first page on a thread also opens the factory and the
faces: 0.9 ms instead of 0.45.

## What was run, what was not

Run on Windows 11 (ClearType on, RGB, DirectWrite gamma 1.8, enhanced contrast 0.5,
ClearType level 1):

- `cargo test --release -p mdshared-text`: 83 pass. New: 12 in `text/directwrite_tests.rs`,
  7 in `text/native_tests.rs` (see the commit). The tests of the toolkit's own rasteriser
  (`vertical_tests.rs`, `experiment_tests.rs`) now make their engines with DirectWrite off
  (`TextEngine::toolkit`, test only); none was changed otherwise.
- `cargo test --release --workspace --no-fail-fast`: everything passed except three, which were
  updated deliberately. `mdshared-md-render`'s goldens (approved on the toolkit's rasteriser)
  now render with the process default off under a lock, and a new test checks the DirectWrite
  pages have the same sizes. `mdshared-ui`'s link test "a link at rest is plain text in the
  accent" draws on the toolkit's rasteriser, because the link clips its text to its rectangle
  and DirectWrite's ClearType fringe can reach one pixel past the advance (two pixels of the last
  letter were trimmed); a new test checks the DirectWrite drawing inside and outside the
  rectangle. That trimmed fringe is a small real effect of the link's clip, left as it is.
- `mdshared-ui`'s new `gfx/directwrite_tests.rs`: a paragraph's layout, lines, stops, widths,
  caret stops and elision identical with DirectWrite on and off at three scales, each line's
  ink within a pixel; a terminal grid's metrics identical, box drawing the same pixels, every
  other cell's ink within a pixel.
- Clippy with `-D warnings`: the workspace, `mdshared-ui` with
  `recycle,media-session,notify,a11y,host,term` and with `host`. `check-unsafe.sh`,
  `check-catalogue.sh`, `cargo fmt --check`.
- The sheet at 100%, 125% and 150% (`text_sheet` into a directory of the build), looked at by
  the agent in enlarged crops, and the ink figures above computed from it.
- Linux: clippy of `mdshared-text`, `mdshared-md-render` and `mdshared-ui` (feature `term`,
  all targets) for `x86_64-unknown-linux-gnu` with a stub `pkg-config`: type-checked, nothing
  linked or run.
- macOS: clippy of `mdshared-text` (all targets) for `x86_64-apple-darwin`: type-checked,
  nothing linked or run.

Not run or not seen: the sheets and the change in real applications have not been seen by a
person; no application was run with it. BGR and greyscale were tested on synthetic masks only
(this screen is RGB with ClearType on). A system with ClearType tuned to another gamma or
contrast, a high-contrast theme, and Windows versions without `IDWriteFactory5` (before
Windows 10 1703) or `IDWriteFactory6` (variable instances, before 1803) were not tried: the
code falls back to the toolkit's rasteriser there by design. Changing the ClearType settings
while an application runs takes effect for threads that start afterwards.
