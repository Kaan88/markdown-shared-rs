# Rich text through the painter (`richtext`, `Painter::rich_text`, `Painter::wavy_underline`, 2026-11-26, `feat/k7-rich-text`, roadmap K7, Barbican BT1)

An application that shapes its own text with parley can now hand that layout to the painter
and get it drawn with a brush per run: a colour, a family, a size, a weight and the fourth byte
of the brush (raised, lowered, marked) as the layout says them. The painter draws the layout's
glyph runs through its own `TextEngine::draw_layout_clipped`, so the glyph cache, the subpixel
masks and the antialiasing are the ones every other text draw uses, and nothing is shaped or
rasterized twice. A spelling squiggle is one path, drawn under a run of the caller's choosing.

API added, all of it additive:

- `gfx::Brush` is public (it was a private alias in `gfx.rs`): red, green, blue and a fourth
  byte that is 255 on the baseline or `mdshared_text::text::{RAISED, LOWERED, MARKED}`. It is
  the same type as `mdshared_text::text::Brush`. `RAISED` and `LOWERED` move the run;
  `MARKED` (a `<mark>`) only splits the run, so that a caller can find its box and draw a
  highlight behind it. Nothing here draws that highlight.
- `Painter::rich_text(&layout, x, y) -> Rect` draws the whole layout at a point in logical px,
  at the painter's scale, offset and clip, and answers the rectangle the lines occupy in
  logical px, so a caller can put a background, a caret or a squiggle against it without
  measuring again.
- `Painter::wavy_underline(band, thickness, wavelength, c, alpha)` draws a squiggle across the
  whole width of `band` and fills its height.
- New module `richtext`: `runs(&layout) -> Vec<RunBox>` gives every glyph run's byte range, the
  box it was placed in and its line's baseline, in the layout's own units; `RunBox` (`#[non_exhaustive]`,
  so a field can be added later); and `parley` and `Brush` re-exported, so an application names
  one version of parley (the one this crate draws with) and needs no dependency of its own on
  it.

Decisions:

- **The layout is in device units.** Parley is shaped at a size, so a caller shapes at
  `size * scale`, as `Painter::paragraph` already does internally, and passes the place in
  logical px. The returned rectangle is the union of the glyph runs' advance boxes (the same
  rectangles `runs` gives), measured in logical px: the leftmost run's inline start (its
  alignment offset) to the rightmost run's end. A centred or end-aligned line, a right-to-left
  one and a justified one's added spacing are all in those places and widths, so the rectangle
  covers them where they are drawn; it is the runs' advance box, not their ink, so a raised or
  lowered run may reach past it. Earlier it was the layout's width from `x` (which left out
  alignment and justification), then each line's `advance` (which leaves out justification);
  the review found both, and the blocks' own widths are used now.
- **The band is the squiggle's clip.** A round stroke end reaches half its thickness past the
  path's end, so a squiggle that must not paint outside its band (the test's requirement, and a
  spelling checker's) is drawn with the band intersected into the painter's clip for the one
  call, and the clip is restored after it. Nothing else about the caller's clip changes. A
  thickness more than the band's height is held to the band's height: the stroke would be cut
  back to the band anyway, and the rasterizer would otherwise be asked for a mask far taller
  than the band.
- **The wave is one path of quadratics.** A whole number of equal half waves across the band
  starts and ends it on the middle line whatever the width; each half wave is one quadratic
  whose control point is twice the amplitude out, which puts its top exactly half the band's
  height less half the stroke from the middle line. So the stroke fills the band edge to edge
  and no later mark is needed to close a gap: the pixels of every column of the band are inked,
  which is what "continuous under a run" means here. A wavelength that is zero, negative or not
  a number gives one arch, as wide as the band (a half wave, not a whole one); a wavelength far
  below a pixel is cut at a thousand half waves, since nothing on a display would show the
  rest. A band with no width or height is refused before a path is built. Only the half waves
  the clip can show are put in the path, widened by the stroke's thickness at each end and
  taken as whole half waves: every join inside the clip is then the one the whole band draws,
  the path's ends and their round caps are cut by the clip itself, and a band far wider than
  the window costs a mask about as wide as the window, while the wave inside the clip is the
  unclipped drawing pixel for pixel.
- **Where `runs` gets a byte range.** Parley places glyph runs, split at style changes, but a
  glyph run carries no byte range of its own: `Run::text_range` is the part of the shaped run on
  that line, which a style change does not split. Parley groups by shaped cluster (atom), not by
  grapheme, and a brush change is not a shaping change, so a ligature's second letter can carry
  another style while belonging to the first letter's glyph. So the run's clusters are walked in
  **logical** order and gathered into atoms: a cluster that is not a continuation opens one, and
  continuations extend it; an atom takes the style of its first cluster and notes whether it has
  glyphs. A right-to-left run's atoms are then turned round, because parley places that run's
  glyph runs in visual order, and neighbouring atoms of one style are grouped. An atom with no
  glyph of its own (a soft hyphen) makes no glyph run: its bytes join the group before it, or
  wait for the one after it. A run of nothing but such atoms has no entry of its own and leaves
  its bytes to the last run of the line before it that has glyphs (a line with no glyph run at
  all keeps none of them); every byte of a run that has glyphs is in exactly one range — a
  branch no font here reaches, which is why it has no test of its own. The k-th group is then
  the k-th glyph run.
  Walking *visual* clusters instead fails two ways: a ligature's continuation comes before the
  cluster that starts it, so `لا` with the alef in another brush gave `2..4` and lost `0..2`, and
  `بلا` with the alef alone blue gave `4..6` for a box covering the whole word. Both are in the
  tests, which fail with that grouping.
- **Mixed families need no code.** Each run's font, size and normalized coordinates come from
  the layout, as `TextEngine` already reads them, so a run in the mono family is drawn with it;
  the test checks that the pixels are the engine's own and that parley shaped the two runs in
  two different fonts, and says so and passes where the machine has no family of another width
  to show that with.
- **For the owner: `parley` is part of the public API now.** `richtext` re-exports it, and
  `Painter::rich_text` takes a `parley::Layout<Brush>`; a caller cannot draw a rich layout
  without naming the type, so parley's version is in this crate's signature either way. A
  later parley bump is therefore a change to a public path and type, and under "add, do not
  change" it is a stop-and-ask, not a routine dependency bump. If the owner would rather not
  re-export it, dropping the `pub use` costs nothing else; the signature stays as it is.

Tests (`cargo test -p mdshared-ui --lib rich`), each of which is new and does not compile
against the tree before this change; each assertion was also shown failing under a mutation:

- `gfx::rich::tests::two_runs_are_drawn_in_their_own_colours`: two runs of one text in red and
  blue; the strongest pixel inside each run's box is nearer that run's colour than the other's
  and within 60 of it, and the whole drawing is the `TextEngine`'s own draw of the same layout
  at the same place, pixel for pixel. Drawing every run in the first run's colour fails it with
  "run 1 is [200, 30, 30], not near [20, 60, 220]".
- `a_run_of_another_family_is_drawn_as_that_family_shaped_it`: the mono family on the second
  half; `runs` reports two ranges, parley resolved two different fonts, and the pixels are the
  engine's.
- `a_ligature_across_a_brush_change_keeps_its_bytes_in_one_run`: two sets of cases. The Arabic
  lam-alef is tried on every machine, in Cambria, Times and DejaVu/Noto Naskh Arabic, because
  its ligature is not optional wherever Arabic is shaped; the Latin `find` with the `fi` halves
  in two brushes is tried in Calibri, Georgia and DejaVu. The first family of each set that
  shapes the ligature is used and its ranges asserted (`0..4` for the lam-alef, `0..2` and
  `2..4` for `find`). If no Arabic font forms the lam-alef, or no font forms `fi`, the test
  prints a note and goes on without that set, so it does not depend on the machine. With the
  style-only grouping the Arabic case gives `[2..4]` and `find` gives `[0..1, 1..4]` — both seen
  on this machine.
- `richtext::tests::a_ligature_in_a_right_to_left_line_keeps_its_bytes` and
  `a_brush_on_a_continuation_in_a_right_to_left_word_keeps_the_word_whole`: `لا` with the alef
  in another brush is one run covering the whole text, and `بلا` with only the alef blue keeps
  the ligature's bytes (`2..6`) in one run; both skip with a note where no Arabic font ligates.
  With the visual-cluster grouping they fail with `2..4` and `4..6`.
- `a_wavy_underline_is_continuous_across_its_band_and_stays_inside_it`: every device column of
  the band has ink in it, nothing outside the band is touched, the crest and the trough reach
  the band's first and last row, the two halves of one wavelength are on opposite sides of the
  middle line, a band thinner than the stroke is a straight line filling it, a stroke a million
  px thick on a four-px band inks exactly the band, and zero or negative thickness, alpha or
  band, or a NaN of either or of a place, draw nothing. A straight line instead of a wave fails
  it ("no crest").
- `the_painter_clip_cuts_the_layout_and_the_wave`: outside the clip the bitmap is the page
  before the draw; inside it every pixel is the unclipped drawing's, text and wave alike;
  the text ink is on both sides of the clip's edge, the clipped one keeps its share and
  some of the text was cut off. A `rich_text` that draws nothing fails it.
- `a_line_placed_by_its_alignment_is_drawn_and_the_rect_covers_it`: `OK` broken at 300 and
  aligned to the end sits at about 270, and a clip over only 150 to 320 keeps all of it; the
  pixels inside the clip are the unclipped ones and nothing is drawn left of 150. The answered
  rectangle is the line's own place, the same with and without the clip. It fails with the
  earlier box taken from the layout's width ("the aligned line was not drawn inside the clip").
- `a_justified_line_answers_the_width_its_words_were_spread_over`: a paragraph broken at 200 and
  justified; the answered rectangle reaches past the widest line's `advance`, by the
  justification's own spacing, and agrees with the runs. It fails with a rectangle measured from
  the lines' `advance`.
- `the_offset_moves_the_text_and_the_squiggle_by_whole_pixels`: with `Painter::offset(7, 9)` the
  text and the wave are the un-offset drawing moved by seven across and nine down, whole
  device pixels, and the answered rectangle does not move.
- `the_scale_places_the_layout_and_keeps_the_wave_in_its_band`: at scale 1, 1.5 and 2, the
  answered rectangle is the layout's size divided by the scale, the pixels are the engine's at
  the device place the scale names, and the wave's ink box is exactly the band in device px
  (120 by 10 at scale 2).
- `richtext::tests::each_run_gives_its_text_and_the_box_it_was_placed_in`,
  `a_colour_that_changes_back_makes_the_middle_word_a_run_of_its_own`,
  `a_right_to_left_line_keeps_each_range_with_its_own_box`,
  `a_right_to_left_line_split_between_two_fonts_reports_each_part`, and
  `a_wrapped_layout_reports_its_runs_line_by_line` share one helper (`checked`) that asserts
  what holds whatever fonts the machine has, since a fallback may split a line into more runs
  by itself: the ranges tile the text in reading order, every brush boundary is a run boundary,
  and the boxes of one line touch in visual order; the widths of the boxes add up to the same
  line drawn in one colour, which is what "each range's box is where its text was drawn" means
  here. The RTL test finds its boxes by the byte they start at and checks that the three-letter
  range is the wide one and sits left of the one-letter range; the split test asks for the space
  in the mono family so that a font fallback's own split (the shape a Mac gives of its own
  accord) is exercised on every machine, and notes and passes where the machine has no mono
  family to split with. All of them fail when `runs` reports the shaped run's own range (`0..11` three times, `0..10` for both halves); the RTL test also fails when the
  atoms are not turned round for a right-to-left run (the boxes no longer touch and the narrow
  range gets the wide box).

Run on Windows 11: `cargo fmt --all --check`; `cargo clippy --workspace --all-targets
--features mdshared-ui/host,mdshared-ui/a11y -- -D warnings`; `cargo test --workspace
--features mdshared-ui/host,mdshared-ui/a11y --no-fail-fast -- --skip explorer_tests` (every
test binary passes; the `mdshared-ui` library alone ran 1138 tests with 34 ignored and 4
filtered, and the doctests passed); and the sheet
`cargo test -p mdshared-ui --lib rich_text_sheet -- --ignored`, which writes
`target/specimen/richtext.png` and `richtext-150.png` (light and dark, each with a mixed line,
a marked word squiggled under, and raised and lowered runs). The agent that wrote it looked at
both sheets; the owner has not. Not run on Linux or macOS. Not seen in a window: no application
uses it yet.

Reviewed; its ten findings are fixed in the second commit of the branch. The two blocking ones
first: the skip that lost an end-aligned line is gone, and the returned rectangle now comes from
the lines' own offsets; and `runs` keeps a ligature's bytes together, which the style-only
grouping split (`find` gave `0..1` and `1..4`). Then: the squiggle's thickness is held to its
band, the "one wave" wording became "one arch", the scale figure is 120 by 10, `Run::text_range`
is described as the part of a run on its line, the wrapped test also checks that runs begin and
end where the style does, the clip test asserts that some text was cut off, negative band,
thickness and alpha joined the nonsense inputs, `MARKED` is written down as a split that draws
no highlight, `RunBox` is `#[non_exhaustive]`, a `Painter::offset` test was added, and the
parley re-export is recorded above as an owner decision.

The re-review found two more blockers, fixed in the third commit of the branch. First, `runs`
grouped clusters in visual order, which is right to left for an RTL run, so a ligature's
continuation came before the cluster that starts it: `لا` with the alef in another brush lost
`0..2`, and `بلا` with only the alef blue answered a box as wide as the alef. The grouping now
walks the clusters in logical order into atoms, turns them round for a right-to-left run and
folds an atom with no glyph into the group next to it, which is what parley's own glyph runs
are; the two cases are tests, and both failed with the old grouping (`2..4`, `4..6`). Second,
the ligature test made the Arabic case depend on the Latin fonts it tried first and failed the
whole test on a machine without either; the Arabic lam-alef is now tried on every machine and
the Latin `fi` cases are skipped with a note when no font forms them (as is the Arabic case
when no Arabic font is there). From the non-blocking list: the answered rectangle now comes
from the glyph runs, so a justified line's added spacing is in it (with a test); the drawing
doc says what the engine really skips (lines above or below the clip, not beside it); the wave
is built only over the half waves the clip can show, widened by the stroke at each end and taken
whole, so a band far wider than the window costs a mask about as wide as the window while the
pixels inside the clip are the unclipped drawing's; and this section's sentences about the
Arabic fallback say what the test now does.

A last pass made three small fixes. A run of nothing but atoms without glyphs used to keep its
bytes in the grouping's waiting range and drop them; they now join the last run of the line
before it that has glyphs (a branch no font here reaches, so it has no test of its own, and the
doc says "every byte of a run that has glyphs"). An empty layout now answers
`Rect(x, y, 0, layout.height() / scale)` rather than no height, so a caret or a field's
background has its place (with a test). And the wave is now cut a stroke's thickness beyond the
clip on each side and taken as whole half waves rather than shortened inside it, so the pixels
inside the clip are exactly the unclipped drawing's and the clip test demands equality again.

PR #38 then failed on both macOS runners: `a_right_to_left_line_keeps_each_range_with_its_own_box`
expected two runs, and a Mac's font fallback splits `א אאא` into three (the space comes from
another font), so the count and the exact ranges were a statement about the machine, not about
`runs`. Every test that counted runs was rewritten to assert what holds on any font: the ranges
tile the text, every brush boundary is a run boundary, the boxes of a line touch in visual
order, and their widths add up to the same line drawn in one colour; boxes are found by the byte
they start at, never by index. A new test pins the split shape on purpose — the space asked for
in the mono family — so the three-run case is exercised on Windows and Linux too. The awkward
half of this was that a single-atom run cannot show a range paired with the wrong box, which is
what the RTL test is for; the split test therefore checks the split shape while the pairing test
keeps its two runs (still three on a Mac, where the properties hold). Both still fail when the
atoms are not turned round (the boxes stop touching and the narrow range gets the wide box).
