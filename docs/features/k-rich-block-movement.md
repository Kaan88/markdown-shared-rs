# K-rich C: movement in a styled block (`richtext::block`)

Part C of four of mdmail's rich-text editing surface (ROADMAP row K-rich), stacked on part B
([k-rich-block-drawing.md](k-rich-block-drawing.md), PR #229) and A
([k-rich-block-layout-geometry.md](k-rich-block-layout-geometry.md), PR #226). It moves a caret in
a shaped `RichBlock`. The input method (D) is a separate pull request. Everything is additive: new
methods on `RichBlock` and one new enum, `Step`. Two small changes to part A's code are described
under "Part A's code".

## API (module `mdshared_ui::richtext::block`)

`Step` has three variants, `To(Caret)`, `Before` (go on in the previous block) and `After`
(go on in the next block). It is `#[non_exhaustive]`, so matches outside `mdshared-ui` need a
wildcard arm.

On `RichBlock`:

- `right(caret) -> Step`, `left(caret) -> Step`: one stop as shown, by cluster, the same on either
  side of a change of writing direction. `left` is exactly the reverse of `right`.
- `word_before(offset) -> Step`, `word_after(offset) -> Step`: logical, by the word rule of the text
  field and the text area (`textfield::prev_word` / `next_word`), so Ctrl+Left in right-to-left
  text is `word_after`; an inline box is a word of its own.
- `line_start(caret) -> Caret`, `line_end(caret) -> Caret`: the first and last logical offsets of
  the visual line. `line_start` is downstream. `line_end` stops before a hard break and is
  upstream at a soft wrap, downstream otherwise.
- `line_up(caret, goal_x) -> Step`, `line_down(caret, goal_x) -> Step`, `caret_on_line(line, x) ->
  Caret`: the stop of the target line nearest `goal_x`; the first line gives `Before`, the last
  `After`. The goal x is the caller's, kept while the arrow repeats; `caret_on_line` is how the
  caller enters a block from its neighbour.
- `word_at(offset) -> Range<usize>` (double click), `grapheme_before`, `grapheme_after`, `floor`
  (logical, for Backspace, Delete and clamping an offset from outside), `base_rtl() -> bool`.

## How it behaves

- The stops of a line are the left edge of its first cell and the right edge of each cell, one for
  each distinct x (`textfield::line::Line::positions`). When two adjoining cell edges at one x
  name different offsets, the next cell's left edge can supply an offset missing from the walk
  when the earlier offset already has another edge. The right edge of a zero-width cell can
  supply that edge without adding an arrow stop. This includes direction marks at a seam, and
  the rule also applies to adjoining runs that read in the same direction at different bidi
  levels. A seam has one arrow stop, so coincident offsets can require `line_start`, `line_end`
  or a logical step. A line break's cell is left out. An inline box is one cell, so its two
  edges are two stops.
- Right at the end of a line goes on to the next line in reading order: the line below in text that
  reads from the left, the line above in text that reads from the right (`base_rtl`, from parley's
  layout), where the right end of a line is where it starts. Past the last line it is `After` in
  left-to-right text and `Before` in right-to-left text; left is the other way.
- The two sides of a wrap (end of a line upstream, start of the next downstream, one offset) are
  one step, as in most editors, so an arrow press never seems to do nothing.
- A word step that ends at the end of a wrapped line is upstream, one that begins is downstream.

## Departures from the design

- `Line::next_visual` / `prev_visual` are one function, `Line::positions`, and the walk is in the
  block (it needs the lines on both sides).
- `floor` and the grapheme steps use grapheme boundaries (the segmenter, as the text area does), not
  shaping clusters: that is what an editor deletes, and it needs no layout.
- The design says right at the visual right end of the last line is `After` (left-to-right) or
  `Before` (right-to-left). For a block of several lines in right-to-left text this is read as
  reading order: right at the right end of a line goes to the line above it, and only the first
  line gives `Before`.

## Part A's code

Found by the generated texts of this part: a line that holds an inline box alone had the range
`usize::MAX..0` from parley, and a box at the end of a line has its placeholder in the next line's
first run, so line ranges did not tile and the caret at such a box fell in the wrong line. `shape`
now makes every line's range cover its boxes' bytes and start where the line before ended
(`lines_tile_the_text_even_when_a_line_holds_only_a_box`). Text with no box at a line edge is
unchanged. `RichBlock` also keeps a copy of its text (private) for the word and grapheme steps.

## Tests

`richtext/block/nav_tests.rs`, shaping with `Gfx::with_fonts` over the repository's test fonts, and
comparing carets, lines, offsets and x positions, never a width. A seeded LCG makes 60 texts of
Latin, digits, Arabic-Indic digits, Hebrew (as the missing-glyph box: direction comes from the
characters), spaces, combining marks, `\n` and inline boxes, shaped at four widths and left aligned
or justified (480 blocks; the test asserts it reaches right-to-left blocks, wrapped ones, mixed
scripts and boxes):

- right from the first stop visits each stop once, x growing within a line, lines in reading order,
  ending with `After` / `Before` by direction; left reverses it exactly; every stop of the line is
  visited (but the shared one at a wrap);
- up and down land within 0.02 px of the best stop of the target line found by brute force, from
  every stop, for five goals each (its own x, left of the line, right of it, NaN, random);
  the first and last lines leave; `caret_on_line` agrees;
- `line_start` and `line_end` follow the line's logical range and stop before a hard break;
- word steps equal `prev_word` / `next_word` at every boundary; the box rules, `word_at` rules;
  grapheme steps and `floor` equal the segmenter's boundaries, with combining marks, ZWJ and flags;
- the two sides of a wrap, right-to-left text, a Hebrew run in left-to-right text, empty lines, and
  nonsense (offsets past the text or inside a character, NaN and infinite goals, no lines, an empty
  text).

## What was run and what was not

Run: `cargo fmt --all --check`; `cargo clippy --release --workspace --all-targets -- -D warnings`;
the same for `mdshared-ui` with `recycle,media-session,notify,a11y,host,term`; `cargo test --release
-p mdshared-ui --features recycle,media-session,notify,a11y,host,term richtext`;
`check-catalogue.sh`; `check-unsafe.sh`; on Windows.

Not run: the other CI jobs (Linux and macOS builds), the full workspace test run, the host and
preview-server checks (nothing in them changed), and nothing with a real keyboard or input method.
The test fonts have no Hebrew or Arabic, so shaping of real right-to-left text (joining, mirrored
punctuation, a system font's metrics) is not covered; the direction of the stops is. No specimen:
this part draws nothing new.
