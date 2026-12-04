# One row of rich, selectable text (K-sel, 2026-12-04)

mdmail ask M2b of 2026-12-04, for the redesigned AI panel. A transcript row is made of pieces the
application lays out itself: paragraphs shaped with parley, the lines of a code block, the cells
of a table, buttons. Nothing joined them: `seltext` selected one paragraph, `richtext` drew a
layout but not its underline or strike-through, `scroll` had bars. `seltext::rich::RichView` is
the model that makes one row of such pieces one thing to select, copy, click and scroll.

The roadmap id is **K-sel**. The brief and its correction named K-rich for it; that id was taken
meanwhile by the composer's styled-text surface (`richtext::block`), whose ROADMAP row says the
selectable text "needs a new one". Same row table ("Barbican's later K pieces"), file named
`barbican-k-sel-...` as the corrections ask for the file scheme.

It is built as stacked pull requests, one commit per slice of the brief:

| PR | Slices | What |
|---|---|---|
| 1 | A, B | `richtext::{lines, draw_decorations, inline_boxes}`; the model: pieces, links, controls, scrollers, selection, copy, keys, targets, wheel |
| 2 | C, E | drawing (selection, decorations, hover underline, rings, buttons, bars), the bars' pointer, edge scrolling while dragging |
| 3 | D | the host's routing and timer (`on_event`, `on_timer`) |

Slice F (the screen reader's nodes, feature `a11y`) is **not built**: mdmail does not turn `a11y`
on yet and said it is not needed now. It stays a ROADMAP row (K-sel).

## Slice A: `richtext` helpers

- `richtext::lines(&layout, text, scale) -> Vec<gfx::Line>`: a wrapper over `gfx::layout_lines`
  (what `Painter::paragraph_lines_wrapped` reports), here for a layout the caller shapes. A scale
  that is not a positive number gives no lines.
- `richtext::draw_decorations(p, &layout, x, y)`: draws only the underline and the
  strike-through of each run's style, in the decoration's brush (the run's colour unless the
  caller set another), one device pixel thick. Placement is the house one, as
  `underline_range`, `strikethrough_range` and `draw_preedit` do it: the underline on the row
  `baseline.round() + 2`, the strike on `(baseline.round() - 0.3 * font size in device px).round()`,
  in device px from the layout's place rounded as `rich_text` rounds it. A run raised or lowered
  by the brush's baseline byte takes its decorations with it; the brush's last byte is never read
  as alpha. It obeys the painter's clip and offset, and a place or scale that is not a number
  draws nothing. `Painter::rich_text` is untouched (a test shows it still draws no decoration).
- `richtext::inline_boxes(&layout, scale) -> Vec<BoxAt { id, rect }>` (`BoxAt` is
  `#[non_exhaustive]`): each box's rectangle in logical px from the layout's top left, parley's
  device px divided by the scale. This is how a caller learns where to put a button inside a run.

**What was reused.** `gfx::layout_lines`, `Painter::fill_dev`, the placement of
`underline_range` and `strikethrough_range` and the baseline-shift rule of the glyph engine
(`mdshared_text::text::baseline_shift`). The decorations of K-rich part B (`richtext::block`)
were *not* reused: they are drawn from a `RichBlock`'s own spans and the font's own offsets and
thickness, and the input here is an arbitrary parley layout; a link in a transcript must sit at
the same row as a link in a settings page.

## Slice B: the model

`seltext/rich.rs` (the model and its events), `seltext/rich/flow.rs` (what a frame hands over and
the geometry that follows from it), `seltext/rich/tests.rs`. A child of `seltext`, so it uses the
module's own helpers (`offset_in_line`, `word_at`, `edge_table`, `logical_line`, `content_end`,
`bounds`, `fits`); `char_at`, which is a method of `SelectableText` there, is a small free
function here.

**What the caller gives each frame.** A `Flow::new(scale, &pieces).scrollers(&scrollers)`:

- `Piece::text(key, rect, &layout, text)` and `Piece::control(key, rect)`, with `.links(&spans)`,
  `.in_scroller(id)`, `.enabled(bool)` and `.button(label, kind)` (the last is for the drawing of
  PR 2). The slice order is the reading order. A rectangle is in the flow's coordinates, or, with
  `in_scroller`, in the scroller's content coordinates measured from its rect's top left, before
  the offset. The layout is shaped at device size (`size * scale`), as `rich_text` expects.
- `Span::new(range, id)`: a link over bytes. A span that is empty, reversed, past the end or off
  a char boundary is no link.
- `Scroller::across(id, rect, extent)` and `Scroller::down(id, rect, extent)`, with
  `.bar_band(px)` (default `BAR_BAND`, 12 px). When the content is longer than the window (by more
  than half a px) the text shows in the rect less the band: the bottom for an across scroller, the
  right for a down scroller.

**The model keeps** two selection ends as (piece key, byte), the unit two or three clicks
selected, the drag and the armed target, the hovered and focused targets, and one offset per
scroller. It keeps no text and no layout. Every call clamps a byte to the piece's text, to a char
boundary, so a piece whose text grew while streaming keeps its selection with no `text_grew`
call; an end whose key is not in the flow drops the selection (the next event cleans the model).
The ends are ordered by the position of their pieces in the slice, never by key value.

**Rules** (all tested):

- One click places the caret at the nearest character edge of the piece under the point; two select
  the word (`word_at` with the `edge_table` of that piece's lines); three the logical line; Shift
  extends from the anchor, or from the far edge of the word or line.
- While dragging, the candidates are the text pieces of the anchor's scroller (the top level, for
  a drag that started outside any), or every piece with `select_across(true)`: the piece that
  shows the point, else the nearest by vertical gap and then horizontal gap. Cells side by side
  are chosen by the pointer, not by the line they share.
- Ctrl+C gives `Outcome::Copy` of the selected parts joined with `"\n"` (an empty piece in the
  middle gives an empty line: mdmail's "two\n\nth"). Pieces of another scroller than the first
  end's are left out unless `select_across` is on. Ctrl+A selects the text pieces of the anchor's
  scroller, or of the top level with nothing selected (the whole flow with `select_across`).
  Alt refuses every key; the arrow keys are `Unused` (mdmail scrolls its log with them).
- Click versus drag follows `propgrid`: a press on a link arms it only for a single click without
  Shift and still starts a selection; the arm drops when the pointer leaves the link or the drag
  has selected anything; a release on the armed link with no selection gives `Activated`. A press
  on an enabled control arms it, leaves the selection alone and starts no drag; a release on it
  gives `Activated`. A disabled control takes the press (`Taken`) and arms nothing. A press on a
  target focuses it. `cancel()` drops the arm and the drag and keeps the selection. A press on no
  piece drops the selection.
- A wrapped link is hit on every fragment (parley's selection geometry of its bytes, one rect a
  line).
- `targets(&flow)` lists links and enabled controls in reading order with their visible fragment
  rects (cut to the scroller's window) and a `bounds`: the union of the visible ones, or, while
  the target is scrolled out of sight, where it would be. **Tab stays the caller's**: it declares
  these to its own focus order and says which has the keyboard with `set_focused`; Enter and
  Space (`link::key`, `button::key`) activate it.
- Wheel: `wheel_delta` handles Shift. Over a scroller that overflows, an across scroller takes
  the across share whole and gives back `rest = (0, down)`; a down scroller takes the vertical
  share only if its offset moved, giving back `(across, 0)`, and otherwise gives back the whole
  turn. Anywhere else, and over a scroller that fits, the whole turn is the rest. The sign is
  `host::Event::Wheel`'s, so `rest.1` goes straight to M2a's `Feed::scroll_by`, which takes the
  same sign and units.
- Hit x and y add the scroller's offset (a piece in an across scroller is placed at
  `scroller.x + rect.x - offset`).
- `cursor_at`: the hand on a link, the arrow on a control, the text cursor on text, `None` where
  the view has no opinion.

## Departures from the brief

- **K-sel, not K-rich** (above).
- **`context_menu_items(&flow)`** takes the flow, where the brief had none: `Action::Copy` carries
  the text, and the text is in the pieces, not in the model.
- **`char_at`** is a free function in `rich.rs`, not the private method of `SelectableText`.
- **`Outcome::redraw()`** is true for `Redraw` and for `Activated` (the focus moved).
- **Ctrl+A with `select_across`** selects the whole flow (the brief only says the anchor's
  scroller or the top level).
- **`Piece::text` rect.** Its size is what a click lands in; the layout is drawn at its top left.

## Left out, on purpose

The Tab order, opening an address and judging its safety, the approval guard, the clipboard and
the "Copied" label (all stay in mdmail); the caret and the arrow keys; the highlight of
right-to-left text beyond one rectangle a line; the UI Automation text pattern; a tint while a
link is pressed (the colour is in the layout the caller shaped); announcing a new message (M2c's
`Cx::announce`, not this view's); slice F.

## What was run

**Pull request 1 (slices A and B), on Windows 11, release builds, headless:**

- `cargo fmt --all --check`; `cargo clippy --release --workspace --all-targets -- -D warnings`;
  the same for `-p mdshared-ui` with `recycle,media-session,notify,a11y,host,term` and with
  `host` alone: clean.
- `cargo test --release -p mdshared-ui --features recycle,media-session,notify,a11y,host,term
  seltext` (80 passed, 2 ignored: 30 are this view's) and `richtext` (99 passed; 12 are the
  helpers'); `cargo test --release -p mdshared-ui --features host host::` (166 passed);
  `check-catalogue.sh` and `check-unsafe.sh`.
- Tests read no glyph width: every x comes from the stops of the test's own layout and every y
  from the lines or the rectangles. Pixel tests of the decorations compare a layout with and
  without the style (the only differing pixels are the one row, at scale 1 and 1.5). A seeded
  random sequence of 3,000 events on a flow with a scroller, a link, a control and pieces that
  come and go, with and without `select_across`, checks the selection stays ordered, on char
  boundaries and inside its scroller, and the offsets inside their range.

**Not run:** `cargo test --workspace`, the preview-server and no-default-features checks
(nothing outside `mdshared-ui` and one doc line changed); anything on Linux or macOS (CI only);
the host example. Nothing here draws yet: the specimen comes with the drawing.
