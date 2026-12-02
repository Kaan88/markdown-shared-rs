# Q4: a text area's caret height and anchor, and the line box at the caret (2026-12-03)

mdmail asked: "TextArea caret options: a height factor and anchoring to the text's bottom, or
return the caret's line box alongside the caret rect (mdmail's caret is 1.15em standing on the
text bottom; the toolkit's is 1.25em centred)." Both were built. K-caret
([k-caret-textarea-caret-height.md](k-caret-textarea-caret-height.md)) had made the caret 1.25
times the size, centred, under a caller's line height; this builds on that rule and does not
add a second one.

## API added (all opt-in, `mdshared_ui::textarea`)

- `TextArea::caret_height(factor)` / `set_caret_height(Option<f32>)` / `caret_height_factor()`:
  the caret is `factor` times the size tall. Held to 0.5 to 2.0 and never taller than its line
  box. A NaN or infinite `factor` is ignored (the setting stays as it was; on a fresh area, no
  setting). `set_caret_height(None)` goes back to the caret the area had without it.
- `TextArea::caret_anchor(anchor)` / `set_caret_anchor` / `caret_anchoring()`, with
  `CaretAnchor::{Centred, TextBottom}`: a new enum, `#[non_exhaustive]`, default `Centred`.
  An anchor given without a height uses 1.25 times the size (what K-caret draws).
- `TextArea::caret_line_box(gfx, area) -> Option<Rect>`: the whole visual line the caret is
  on, in the same space as `caret_rect`.

## What "the text's bottom" is

Each visual line the shaper (parley) reports has a line box (`block_min..block_max`, the line
height times the size, which adds room above and below the letters), a baseline, and a content
box, the font's ascent and descent around the baseline. The text's bottom is the **bottom of
the content box: the baseline plus the font's descent**, and never below the line box. It is
not the line box's bottom (a caret standing there would hang below the letters by the leading)
and not the baseline (descenders of g, p, y would poke through). `TextBottom` puts the caret's
bottom edge there. An empty line has no letters to measure; its text bottom is guessed as its
baseline already is, a quarter of the size below a baseline at three quarters of the line. The
caret is then clamped inside its line box.

## One rectangle

`caret_rect`, the drawn caret, the rectangle `draw` returns (the input method's candidate
window through `Cx::set_ime_focus`) and the Shift+F10 / Menu key menu all come from the same
function (`caret_rect_in`), so they cannot disagree. Selection bands, the line pitch and
scrolling into view still use the whole line box, as before; a caret is always inside its line
box, so a caret whose line is in view is in view.

## The line box

`caret_line_box`: `y` and the height are the line's; `x` is the text's left edge (moved by a
horizontal scroll when the area does not wrap); the width is how wide the line's text is (0 for
an empty line), so an application can mark the line or measure its own caret against
`caret_rect`. At a soft wrap the caret has two places and the affinity decides which line it is
drawn on; the line box is the line of the caret rectangle, never the other one. An empty text
has one empty line. The last line is a line like the others. While an input method composes,
it is the line of the input method's caret, as the caret rectangle is.

## Defaults unchanged

An area that never calls `caret_height` or `caret_anchor` goes through the same code as before:
the whole line box at the default 1.45, and K-caret's 1.25 centred under another line height.
Tests (`textarea/caret_tests.rs`) work the old rectangles out by the old rules and draw the old
caret by hand (the unfocused drawing plus a filled rectangle of the old caret), then compare
pixel for pixel with the focused area, light and dark, at scale 1 and 1.5, at the default and
at line height 1.6. Naming the default anchor changes nothing either. Existing line-height and
draw tests pass untouched.

## Verified

See the run list in the pull request; the specimens are `target/specimen/textarea-caret-*.png`
from `cargo test -p mdshared-ui caret_sheet -- --ignored`: the default caret beside 1.15 times
the size on the text's bottom, enlarged six times, with the line box's edges marked.
Not seen by a person. Text-pixel tests do not look for exact colours or a font's width: they
compare rectangles and compare two drawings.
