# K-rich B: drawing a styled block (`richtext::block`)

Part B of four of mdmail's rich-text editing surface (ROADMAP row K-rich), stacked on part A
([k-rich-block-layout-geometry.md](k-rich-block-layout-geometry.md)). It draws a shaped
[`RichBlock`] at an origin in three passes, so the caller draws its inline images between the
text and the caret. Caret movement (C) and the input method (D) are separate pull requests. Nothing
existing is changed: the new functions and `BlockColors` are additions, and the only edits to part
A's code are one private field on `RichBlock` (the two ink colours, for the decorations).

## API (module `mdshared_ui::richtext::block`)

- `draw_back(p, block, x, y, &BlockColors, &[Range<usize>])`: highlights (an explicit colour, kept
  whatever the theme), then the selection ranges in `BlockColors::selection` at 0.35 alpha.
- `draw_text(p, block, x, y)`: the glyphs, then underlines, strike-throughs and link underlines.
- `draw_caret(p, block, x, y, Caret, &BlockColors, on) -> Rect`: one device pixel wide; returns the
  caret's rectangle in the painter's logical px whether or not `on` drew it.
- `draw_box_selection(p, block, x, y, &BlockColors, &[Range<usize>])`: a tint over each inline box a
  selection range covers whole, for the caller to draw after its images.
- `draw(p, block, x, y, &BlockColors, selection, Option<(Caret, bool)>) -> Option<Rect>`: the three
  passes in order, for a block with no images.
- `BlockColors { selection, caret }` (`#[non_exhaustive]`), `BlockColors::new(selection, caret)`,
  `BlockColors::from_palette(&Palette)` (the palette's `selection` and `text`).

`(x, y)` is the block's top left in logical px. The painter's offset and clip are honoured. Nothing
is drawn for an origin that is not a number, nor when the painter's scale is not the scale the block
was shaped at (the glyphs would be the wrong size).

## How it behaves

- Glyphs come from `Painter::rich_text` over the layout part A kept, so they are the same glyph
  cache and masks as all other text. Text and link inks were resolved when the block was shaped
  (the block's colours), explicit `Ink::Rgb` colours override them and do not change with a theme.
- A brush carries a colour only, so K-rich draws the rest in device pixels from the font's own
  numbers: an underline and a strike use the run's font offset and thickness (at least one device
  pixel) in the run's ink and are kept inside the line box; an underline is at least one pixel
  below the baseline. A font whose strike offset is under a fifth of its ascent (the repository's
  test fonts have none) gets the strike at half the ascent. A run with a link id is underlined.
  No decoration runs over an inline box.
- A highlight is the run's content box (its font's ascent and descent on the baseline, held in the
  line box) over its stretch of each line, as a browser draws an inline background: with a line
  height above 1 there is a gap between highlighted lines. A selection is as tall as the line box
  (the `range_rects` bands).
- The box placeholder (U+2060) draws no ink (tested), so the caller's image has a clean place.
- Edges of every rectangle are rounded to device pixels the way the glyphs are placed, so
  rectangles that share an edge share a pixel row or column.

## Part A's note: exact tiling

Part A tiles lines exactly instead of using parley's overlapping 1 px heights. Confirmed for
drawing: a selection over every line of a wrapped block has the same blended colour in every pixel
row from the first line to the last, at scales 1 and 1.5, with no blank row where two lines meet
and no darker (twice blended) row. The test is
`a_selection_over_wrapped_lines_tiles_with_no_gap_and_no_double_blend`. Highlights and decorations
are inside their lines. A justified paragraph with boxes was checked too: every line but the last
reaches the full width with boxes in it, boxes lie whole inside their line, the highlight is
continuous through them, and no glyph ink falls in a box.

## Tests

In their own files, shaping with `Gfx::with_fonts` over the repository's test fonts: selection
pixels inside `range_rects` and of the blended colour in the four palettes (light, dark, both
high contrast) at 1 and 1.5; a highlight only behind its run and under the glyphs; underline and
strike rows inside the line box, inside the run's x range and on the right side of the baseline;
link underlines in the link ink and not over a box; an explicit colour unchanged by a theme switch
while a text ink changes; the placeholder draws no ink; the caret inside `caret_rect` and one device
pixel wide, none in the off phase, box-tall beside a box and shorter in small text; the three passes
pixel for pixel one call; offset and clip; NaN and infinite origins, a wrong scale, a block that
could not be shaped and an empty block; box tints; the justified paragraph with boxes.

Specimen: `rich_block_sheet` (`#[ignore]`d) writes `target/specimen/rich-block-{light,dark,hc-light,
hc-dark}[-150].png`: mixed styles, boxes as grey placeholders between the passes, a selected box, a
wrapped selection, a caret, a caret in small and large text, each alignment.

## Specimen notes

- Seen by Claude only, not by a person. Looks right in the four palettes at both scales: underline
  and strike at the right rows, highlights behind their words, bands tiling, carets of the right
  heights, boxes in place with the caret at their edge.
- Italic is drawn upright with the interface family on Windows: "Segoe UI Variable Text" has no
  italic face, and the text engine ignores parley's synthetic skew (it has no skew at all), so a
  requested italic only shows where the family has a real italic face. Part A shapes it correctly
  (the request is in the layout); drawing a synthetic slant belongs in `mdshared-text` and is not
  done here. Open for the owner.
- The selection is the palette's colour at 0.35 alpha, as fields draw it. In the dark
  high-contrast palette (`selection` 0x1f3a66-like on black) that is faint. It is the palette's
  and the fields' choice, left as it is.

## Run and not run

Run on Windows (release, `mdshared-ui`):

- `cargo fmt --all --check`.
- `cargo clippy --release --workspace --all-targets -- -D warnings`.
- `cargo clippy --release -p mdshared-ui --all-targets --features recycle,media-session,notify,a11y,host,term -- -D warnings`.
- `cargo test --release -p mdshared-ui --features recycle,media-session,notify,a11y,host,term richtext`:
  87 passed (16 new, 71 before), 2 ignored (the IME specimen and the new sheet).
- `cargo test ... rich_block_sheet -- --ignored`: wrote the eight PNGs, which were looked at.
- `bash .github/scripts/check-catalogue.sh` and `check-unsafe.sh`.

Not run: the rest of CI's ten commands; Linux and macOS (the tests use the repository's test fonts
and should agree, but nothing here ran there); a person looking at the sheets; mdmail.
