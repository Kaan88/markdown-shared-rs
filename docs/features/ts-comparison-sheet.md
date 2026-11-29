# The text-sharpness comparison sheet (`examples/text_sheet.rs`, TS2 to TS6)

An example that draws the same interface text once for each candidate of the "Text sharpness"
rows of [ROADMAP.md](../ROADMAP.md#text-sharpness), side by side, so the owner can decide TS2 to
TS6 by looking. It opens no window:

```sh
cargo run --release -p mdshared-ui --features term --example text_sheet -- <out dir>
```

It writes `text-100.png`, `text-125.png` and `text-150.png` (one per display scale, every pixel a
device pixel) and a `README.txt` into `<out dir>` (by default `target/sheets`), and prints their
paths. The README says what each column is, how to view the sheets (at 100% zoom, "actual
size"), the system's text settings as read on the machine, and how many pixels of each column
differ from today's.

## What a sheet shows

Each column draws the same panel twice, dark text on `LIGHT`, then light text on `DARK`: a
settings row (13 px label and value), a hovered menu item (13.5 px, `menu::TEXT`, with a 12 px
shortcut), two lines of 15 px body text, 11 and 12 px captions, and five lines of a `termview`
grid at 13 px with box drawing, digits and `il1|O0`. Under them, "hidden" from each column's
settings row (light and dark) and the terminal's `il1|O0` (dark) are enlarged four times,
nearest neighbour, each from its own column's position. The column labels and section titles
are the toolkit's own text at 17 to 24 px, the same in every column.

The columns:

- **today**: the painter as it is on `main`.
- **TS2**: each text asked for at the logical size whose device size is the nearest whole
  number (`whole_device_size` in the example; 13 px at 125% is 16 device px, so it is hinted).
  The terminal's cells are measured at that size too. Done in the example; nothing in the
  library.
- **TS3**: glyphs of runs under 14 × scale device px on whole pixels (the pen's x rounded,
  phase 0). Body text keeps quarter pixels. The terminal grid already draws each character from
  its own layout at a whole-pixel origin (`CellFont::draw`), so TS3 changes nothing there.
- **TS4 a**: small light text (a run under 14 × scale device px whose brush's channel mean is
  at least 128) with its outline widened by 0.3 device px horizontally, centred.
- **TS4 b**: the same text through its own blend table, gamma 1.8 and contrast 0.5 applied on
  any ground. Today's table (gamma 1.4, contrast 0.5 scaled by how dark the text is) gives light
  text no contrast boost.
- **TS5**: on/off and stripe order as today (`platform::subpixel_order`), plus
  `SPI_GETFONTSMOOTHINGCONTRAST / 1000` as the gamma and DirectWrite's default enhanced
  contrast and ClearType level. Then the same with BGR and with greyscale.
- **TS6**: DirectWrite through Direct2D into a WIC bitmap (`examples/text_sheet/directwrite.rs`,
  Windows only): ClearType, rendering mode natural symmetric, the gamma, enhanced contrast,
  ClearType level and pixel geometry of `IDWriteFactory::CreateRenderingParams`, render target
  DPI 96 × scale, in the first installed of the same families (Segoe UI Variable Text, Cascadia
  Mono here). Each line's box is centred on the y the painter centres its own on. The terminal
  draws every character from the font in the same cells, box drawing included (the toolkit's
  grid draws those as shapes). Elsewhere the column says "Windows only".

- **TS6 toolkit** (added with TS6 itself, [ts6-directwrite.md](ts6-directwrite.md)): the
  toolkit as it is after TS6, its own layout and terminal grid with DirectWrite's glyphs. Every
  other column, and the labels, are drawn with DirectWrite off (`Gfx::set_directwrite(false)`,
  `CellFont::set_directwrite(false)`), so they show what they showed before.

## What was added to library code

All of it hidden from the documentation (`#[doc(hidden)]`) and not part of the supported API.
An engine that is never given an experiment draws exactly as before.

- `mdshared_text::text::Experiment` (new file `text/experiment.rs`): a struct of switches whose
  default is today's rendering: `whole_pixel_below`, `light_below`, `darken`, `light_blend`,
  `blend`, `cleartype_level`, `subpixel`.
- `TextEngine::set_experiment(&mut self, Experiment)` and `TextEngine::experiment(&self)`.
  A change empties the glyph cache, as `set_subpixel` does; nonsense values (NaN, infinities,
  out-of-range gamma) fall back to today's.
- Inside the engine: the blend table gets a `Lut::build(gamma, contrast, follow_ground)` beside
  `Lut::new` (which calls it with today's `true`); darkened glyphs are cached under X phase + 4;
  `vertical::Vertical::darken` widens the outline after the vertical fit.
- `mdshared_ui::gfx::Gfx::set_text_experiment` and
  `mdshared_ui::termview::CellFont::set_text_experiment`, which pass the switches to their
  engines.
- `mdshared-ui`'s Windows dev-dependency `windows` gains the Direct2D, Direct2D common,
  DirectWrite, DXGI common and Imaging features, and `windows-numerics = "=0.3.1"` (already in
  `Cargo.lock` through windows 0.62) is named for Direct2D's points. No new crate.

## What was run

On Windows 11 (ClearType on, RGB, contrast 1200; DirectWrite gamma 1.8, enhanced contrast 0.5,
level 1.0): the example at the three scales, and the sheets were looked at by the agent for
clipping, overlap and blank columns (the TS2 zoom crop at 150% was cut off and was fixed by
cropping each column at its own word). Seven tests of the switches in `mdshared-text`
(`experiment_tests.rs`): the default is today's pixels, whole-pixel phases only under the size,
darkening widens a 40 px `l` by about the width given without moving it, the light-text
switches leave dark and large text alone, level 0 is grey, nonsense draws as today. The checks
named in the commit.

Linux: Clippy of `mdshared-text` and `mdshared-ui` with `term` (example included) for
`x86_64-unknown-linux-gnu` with a stub `pkg-config` type-checked; nothing was linked or run.
macOS: not checked (the build ran out of disk). On both the example builds without TS6. The sheets have not been judged by a person. The ROADMAP rows are unchanged: the
owner's decision changes them.
