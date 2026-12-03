# The text area's visible range and batched range rectangles (2026-12-03)

`mdmail`'s composer draws its own marks (spell-check squiggles, highlights) over words. For each
word it called `TextArea::range_rects`, and every call shaped the paragraphs that show again, so
a long wrapped paragraph cost its whole length once per word: words times paragraph. Two
additive methods fix that.

## API added

- `TextArea::visible_range(&mut self, gfx, area) -> Range<usize>`: the bytes of the lines that
  show. Line-granular: from the start of the first visual line that is at least partly in the
  view to the end of the last one, so a line cut by an edge is inside whole and the range covers
  a little more than the pixels, never less. Both ends are on character boundaries (a soft wrap
  breaks between clusters). A paragraph's end is before its `\n`. Without wrapping the lines are
  the paragraphs' lines and a horizontal scroll changes nothing. An empty text, or an area that
  cannot show text, gives `0..0`. Like `range_rects` it first brings the caret into view if a
  change asked for it.
- `TextArea::range_rects_many(&mut self, gfx, area, &[Range<usize>]) -> Vec<Vec<Rect>>`: element
  `i` is exactly what `range_rects` returns for `ranges[i]`. The paragraphs that show are shaped
  once for the whole call.

## Design

- **A batch call, not a handle.** A borrowing handle (`area.geometry(gfx, area)` with
  `rects(range)`) would hold `&mut TextArea` and `&mut Gfx` for as long as the caller marks
  words, which the caller usually cannot do while it also reads the text, and it would need the
  kept layout to live across calls. The toolkit's rule is that nothing remembers the layout and
  the area is passed on every call; a batch keeps to that, needs no cache and so has no
  invalidation to get wrong. The layout inside one call is the one `range_rects` builds.
- **One code path.** `range_rects` and `range_rects_many` both call one private function over the
  shown paragraphs, so the rectangles are equal by construction, including for empty, inverted,
  out-of-range and mid-character ranges (they give what the single call gives). The function
  also finds the first paragraph a range touches by binary search instead of walking all shown
  paragraphs.
- **No cache added.** Heights are kept as before (`Measure`) and are untouched. The painter's
  shared layout cache is unchanged.
- **Default unchanged.** `range_rects` has the same signature and results; its body is the same
  per-paragraph loop, now behind the shared function. The only other source change is a
  `cfg(test)` counter of shaped paragraphs in `layout.rs`. No public field, signature or
  behaviour changed.

## Tests

`textarea/ranges_tests.rs`, eleven tests, none depending on a font's widths:

- the visible range for an empty text, an area that cannot show text, a short text, and at the
  top, in the middle and at the bottom of 300 paragraphs, with and without wrap; the rectangles
  of the range equal the whole text's rectangles that touch the view (so the range covers every
  line in view and no line out of it); a long wrapped single paragraph; multi-byte text
  (combining marks, CJK, emoji, tabs) at three widths and four scrolls with every end on a
  character boundary; a horizontal scroll changing nothing;
- many ranges equal to single ranges (words, empty, spanning lines and paragraphs, inverted,
  past the end, `usize::MAX`, mid-character) over four texts, wrap on and off, three scrolls;
  any order and repeats; an area that cannot show text;
- after an edit, a new width and a new scale the batch equals a fresh area's answer and the
  single call's;
- the layout count (a `cfg(test)` thread-local counting `shape` calls, not time): a batch of
  about 500 words shapes exactly what one `range_rects` call does, and 500 single calls shape
  500 times that.

## Run and not run

See the pull request for the exact commands and counts. Not seen by a person (no drawing
changed); run on Windows only for what the pull request lists, Linux and macOS in CI.
