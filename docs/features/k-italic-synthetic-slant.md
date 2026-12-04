# K-italic: italic text leans, with a real italic face or parley's synthetic slant (2026-12-04)

mdmail's composer needs Ctrl+I and pasted Gmail or Word italics to show. K-rich part B found
that with the interface face "Segoe UI Variable Text", which has no italic face, a run styled
italic drew upright: parley resolved the request and reported a synthetic skew
(`Run::synthesis().skew()`, whole degrees, 14 for a missing italic), and `mdshared-text`'s
glyph engine never read it.

## What changed

- `TextEngine` reads the skew of each glyph run and puts it in the glyph cache key (`Key::skew`,
  whole degrees clamped to 45; 0 for upright text and for any face that has a real italic).
  An italic glyph and an upright one are different cache entries.
- **Toolkit rasteriser.** The outline is sheared right about the baseline (`x += y * tan(skew)`)
  after the vertical fit, so the hinted rows stay hinted; zeno rasterises the sheared outline.
  A skew of 0 skips the shear and the code path is the one that ran before.
- **DirectWrite (Windows).** The same shear is the `transform` of `CreateGlyphRunAnalysis` (a
  `DWRITE_MATRIX` with `m21 = -tan(skew)`, DirectWrite's y runs down). With no skew no matrix
  is passed (`None`, as before). The glyph keeps DirectWrite's ClearType rendering and blend.
- Advances are untouched: parley's positions are the upright positions, so layout, wrapping,
  measuring and every caret and selection rectangle of an italic run equal the upright run's.
  The slanted ink may reach a little past its cell on the right (the same as any italic).
- Colour glyphs (emoji) are never slanted: they are drawn before the slant is applied.

## Real italic or synthetic, per face

parley picks the closest face of the family for the requested style. A family that has an
italic (Segoe UI, Cascadia Mono, Consolas, Inter) resolves to it: real italic outlines, no
skew, nothing for this change to do. A family without one (Segoe UI Variable Text, a font
with an upright only) gets the synthetic skew. `UI_FAMILY` lists "Segoe UI Variable Text"
first, so the interface face is synthetic on a current Windows. It was not swapped for Segoe
UI's own italic: that would mix two designs in one line and change which family italic text
is measured in; the owner can ask for it.

## Not done

- **Synthetic embolden** (`Synthesis::embolden`, asked for a bold the family lacks): not
  applied. A faux bold must also widen the advances to look right, which moves layout, so it
  is not the same small change; see the ROADMAP row.
- Variable-font `slnt` and `ital` axes: parley already turns them into normalised coordinates
  when the family has them; nothing here.

## Upright drawing is unchanged

- `crates/mdshared-text/tests/upright.rs` draws 36 upright scenes (the repository's test
  fonts, the toolkit rasteriser, three antialiasing modes, regular and semibold, sizes of a
  16 px face at scales 1, 1.25 and 1.5, light and dark grounds) and compares the hash of each
  bitmap with the hash taken at `dc4e428`, the commit before this change.
- `MDS_UPRIGHT_DUMP=<file> cargo test --release -p mdshared-ui upright_dump -- --ignored`
  hashes six pages of the system fonts through DirectWrite (`Painter::text` in the interface,
  semibold and mono faces, and `Painter::rich_text` in the interface, bold interface and mono
  faces, at scales 1, 1.25 and 1.5, light and dark). It was run at `dc4e428` and at this
  commit: the two files are identical.

## Tests

- `mdshared-text/tests/italic.rs`: a synthetic italic leans (ink of the top third of the rows
  right of the bottom third's; upright does not), in the toolkit rasteriser and in DirectWrite,
  with ClearType and greyscale; glyph ids and positions, width and height of an italic layout
  equal the upright layout's; an italic and an upright glyph do not share a cache entry; on
  Windows, Segoe UI reports no skew and leans, Segoe UI Variable Text reports a skew and leans.
- `mdshared-ui` `gfx::italic_tests`: italic interface and mono text lean through
  `Painter::rich_text` at scales 1, 1.25 and 1.5 on light and dark grounds.
- Ignored: `italic_specimens` writes the sheets of upright, italic and bold italic to
  `toolkit-specimens-2026-12-03/k-italic/` (or `$MDS_SPECIMENS`).

## What was run, and what was not

Run on Windows 11: the tests above, `cargo fmt`, both clippy lines, `mdshared-text` and the
`mdshared-ui` `text` and `richtext` tests, `check-catalogue.sh`, `check-unsafe.sh`. The
specimens (interface and mono, light and dark, 100% and 150%) were looked at: the interface
italic is a clean slant, the mono face (Cascadia, a real italic) has its own italic shapes,
bold italic and a mixed run in a sentence read well. Not run: Linux and macOS (CI; the fixed
fonts make the lean tests system-independent there, the DirectWrite path is Windows only), a
real mdmail window, a face that has a `slnt` axis. Not approved by the owner's eye.
