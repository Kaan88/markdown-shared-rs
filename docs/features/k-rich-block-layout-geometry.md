# K-rich A: a styled block's layout and geometry (`richtext::block`)

Part A of four of mdmail's rich-text editing surface (ROADMAP row K-rich). mdmail asks 8 and 9 of
2026-12-04, design of the same day, approved with mdmail's answers: inline images now (opaque
boxes), role colours plus explicit RGB, the interface family and mono, no per-block direction
but a per-block alignment, a caret as tall as the text at it, a cancel is "ended" with no
commit. This part is the shaping, the cache and the geometry. It draws nothing, moves nothing
and takes no input-method text. B (drawing), C (caret movement) and D (the input method, the
acceptance example) are separate pull requests.

Two ids to settle: the M2b brief (`seltext::rich::RichView`) used "K-rich" first, so M2b needs a
new id. ROADMAP's K-f ("Rich text in the text area") is replaced by this piece.

## API (module `mdshared_ui::richtext::block`)

Input, borrowed and built each frame: `BlockText::new(text, BlockStyle).spans(&[Span]).boxes(&[InlineBox])`.

- `BlockStyle::new(size, text_rgb, link_rgb)` with `.weight`, `.line_height` (1.0 to 3.0, a
  multiple of the size), `.mono`, `.align(Align)`; `Align` is `Start`, `Center`, `End`,
  `Justify`. A bad size is `DEFAULT_SIZE`.
- `Span::new(range, RunStyle)`; `RunStyle` has `weight`, `bold`, `italic`, `underline`,
  `strike`, `size`, `mono`, `ink(Ink)`, `highlight(Rgb)`, `link(u32)` and getters. `Ink` is
  `Text` or `Link` (the block's colours, so a theme switch re-lays the block) or `Rgb(..)`
  (kept whatever the theme).
- `InlineBox::new(id, at, width, height).baseline(b)`: an opaque box at a U+FFFC of the text.

Cache: `RichLayouts::new()`, `.layout(gfx, id, revision, width, scale, &BlockText) ->
Rc<RichBlock>`, `.cached(id, revision, width, scale)`, `.forget(id)`, `.clear()`, `.len()`. A
block is shaped again only when the id, revision, width, scale or the style's digest changes.
The two-generation cache charges each entry for its text bytes plus a fixed cost, including
empty blocks. Inserting a new revision discards cached revisions for the same block id and wrap
width across both generations and all scales. A hit still returns the same `Rc`.

Geometry on `RichBlock` (byte offsets, logical px from the block's top left):
`hit_test(x, y) -> Caret`, `hit_exact(x, y) -> Option<Inside>`, `caret_rect(Caret) -> Rect`,
`caret_line_box(Caret)`, `range_rects(&[Range]) -> Vec<Vec<RangeRect>>` (batched, in order),
`lines() -> &[LineMetrics]`, `line_of(Caret)`, `boxes() -> &[PlacedBox]`, `height`, `width`,
`text_len`. `Caret { offset, affinity: Affinity }` uses a `#[non_exhaustive]` `Affinity` enum
with two variants, `Downstream` and `Upstream`.

## How it behaves

- Shaping goes through the window's own font context (a new `pub(crate)` accessor,
  `Gfx::shaping`, in `gfx/shaping.rs`), so a `Gfx::with_fonts` shapes with the test files and a
  `Gfx::new` with the system's. No second font enumeration. No parley type is in the API.
- A box's U+FFFC is shaped as U+2060 (also three bytes), so every offset is the same in the
  caller's text and the shaped one. `Line::of_items` (new, in `textfield/line.rs`, beside
  `Line::of`) walks the line's runs and boxes together and makes the box one atomic cell over its
  three bytes, and the placeholder's zero-width cluster is dropped. A box follows its
  placeholder's run direction across wraps. The block's base direction supplies the fallback
  when the layout has no run for the placeholder.
- The end of a wrapped line is `Upstream` and the start of the next `Downstream`. Both affinities
  just after a hard break belong to the next line. A hit at the last text stop before a hard
  break keeps the stop's affinity.
- Parley forces breaks at LF, CRLF, CR, U+2028 and U+2029. NEL, vertical tab and form feed do
  not force breaks. After a final break, Parley supplies and aligns the empty line using the
  block's base direction and the wrap width or measured width. An empty block has one line
  of the block style's height.
- The caret rectangle is one device pixel wide and as tall as the text at the caret (its run's
  ascent and descent on the line's baseline, held inside the line box); beside a box it is the
  box's height. `range_rects` is one rectangle per visual stretch per line, as tall as the line
  box; a line break has none.
- A width or scale that is NaN or not positive gives a block with no lines and height 0.
  Spans and boxes that are out of range, inside a character, empty, overlapping, or (boxes) not
  on a U+FFFC or without a positive size are ignored.

## Decisions and what differs from the design

- No `direction` on `BlockStyle` (mdmail's answer 4): the direction comes from the text.
- `LineMetrics` gains `content_end` (the end of the text without its line break), and
  `RichLayouts` gains `len`, `is_empty`: for the selected-break band and for tests.
- The design left the placeholder to a test (U+200B or U+2060). Five candidates (U+200B,
  U+200C, U+2060, U+2063, U+FEFF) gave identical lines and boxes in the cases tried, because
  parley breaks around a box by the box; U+2060 stays. The tests check that it takes no width.
  That it draws no ink is for part B, which draws.
- Hit testing and carets use the toolkit's own cell walk (`textfield::line`), as the design
  says, not parley's `Cursor`, which ignores inline boxes.

## Tests

In their own files under `richtext/block/`, shaping with `Gfx::with_fonts` over
`mdshared-text/testdata/fonts` (the same files on every system), asserting relations and never a
width: the cache (a hit is the same `Rc`, a miss on each key part and on a style change,
`forget`, `clear`, the one-megabyte turnover keeping a block that is asked for again, nonsense
widths and scales); sanitising of spans and boxes; a hit of a stop's own rectangle gives that
stop back (wrapped text, line breaks, accents, mixed direction, justified lines, boxes);
offsets on character boundaries; affinity at soft wraps in both directions; each caret rectangle
inside its line box; the caret in small text shorter than in large on one line; line metrics
stacking; empty text and breaks; alignment of lines, carets and the empty block; batched
`range_rects` equal to one at a time and splitting a range at any boundary conserving its area;
box stops at the box's edges, the placeholder's zero width, boxes wrapping whole; mixed-direction
hits.

A line's `height` is the distance to the next line's top (parley rounds each height but not
where a line starts, so its own lines can overlap by a pixel); the last line keeps parley's.
Lines therefore tile the block exactly, and `range_rects` bands do not overlap.

## Run and not run

Run on Windows (release, `mdshared-ui`):

- `cargo fmt --all --check`.
- `cargo clippy --release --workspace --all-targets -- -D warnings`.
- `cargo clippy --release -p mdshared-ui --all-targets --features recycle,media-session,notify,a11y,host,term -- -D warnings`.
- `cargo test --release -p mdshared-ui --features recycle,media-session,notify,a11y,host,term richtext`:
  71 passed (58 of this module and the 13 `richtext` tests that were there), 1 ignored (the
  existing IME specimen).
- `bash .github/scripts/check-catalogue.sh` and `check-unsafe.sh`.

Not run: the rest of CI's ten commands (the whole-workspace tests, the `host`, preview-server
and no-defaults checks); Linux and macOS (the tests use the repository's own test fonts, so they
should agree, but nothing here ran there); a system font (`Gfx::new`'s path is the same code, with
the families `Gfx` already uses, and was not exercised with them); a person looking at anything
(there is nothing to see: no drawing, no specimen); mdmail or any application.

Left for the next parts: drawing (B), caret movement and word and grapheme steps (C), the input
method preedit and the candidate area (D). The block keeps its parley layout and its resolved
spans for B.
