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

## Slices C and E: drawing, the bars and the edge scroll (PR 2)

`seltext/rich/draw.rs` and `seltext/rich/scrolling.rs`.

**Drawing.** `draw(p, pal, &flow, &view, look)` with `Look` (`#[non_exhaustive]`, `Default`;
`.show_selection(bool)`, default true, and `.rings(bool)`, default false: pass
`Focus::ring_visible`). For each text piece in flow order: the selection behind the text, in
`pal.selection` at 0.35 alpha, from parley's `Selection::geometry_with` of the selected bytes as
`draw_preedit` does it (an empty line inside the selection gets a little width so it shows); the
layout through `Painter::rich_text`; `richtext::draw_decorations`; then, for the hovered link, a
one-device-pixel underline at the same row under each fragment, only over the glyph runs whose
style has no underline of their own. A piece in a scroller is clipped to the scroller's window; one
scrolled wholly out of it is not drawn. After all the text: a focus ring (`focus::draw_ring`,
radius 3, as a link draws it) for each visible fragment of the focused target, then the
controls made with `.button(label, kind)` through `button::draw` (hovered; pressed while armed and
under the pointer; focused with rings; disabled), then each overflowing scroller's bar through
`scroll::draw_pair`, wide while the pointer is on it or holds it. No press tint: the brush is in
the layout the caller shaped (left out, documented). `draw` changes nothing.

**Bars.** One `BarPointer` for the whole view and the id of the scroller it is on or holds: a
`BarPointer` arms and cancels its timer by its single name, so one per scroller would collide.
Every call builds a `Viewport` from the scroller's rectangle, extent and offset, runs the pointer
model on it (`press`, `pointer_move`, `tick`, `release`, `cancel`) and keeps the offset it
leaves. The point in the band belongs to the bar: it never places a caret or starts a drag, and
the cursor there is the arrow. The bar is 12 px against the far edge of the scroller's rect
(`hscrollbar` at the bottom, `scrollbar` at the right) whatever `bar_band` is; the band only says
how much room the text gives up. A thumb drag keeps following the pointer outside the window;
a press on the track pages by the window's length and repeats after 200 ms and then every 50 ms
(`scroll::REPEAT_DELAY`, `REPEAT_INTERVAL`), stopping when the thumb reaches the pointer.

**Edge scrolling while dragging.** A drag that started in a scroller and goes past its window
along its axis scrolls it, by the distance past the edge held to 2..24 px, at once and then every
16 ms (the text field's rule, `textfield/pointer.rs`), and extends the selection to the piece the
pointer is on in the content as it moves; a move on the same side within the interval does not
scroll again; it stops when the pointer comes back, when the content's end is reached, and on
release or `cancel`.

**One timer.** `deadline() -> Option<Instant>` is the earlier of the edge scroll's and the bar's
repeat; `tick(&flow, now) -> Outcome` does what is due (`Redraw` if something moved, `Taken` if a
deadline passed with no change, `Unused` if nothing was due). A hosted view arms one timer from
`deadline()` (PR 3), named `RICH_TIMER` unless `timer_name` says otherwise. `press` and
`pointer_move` take the clock for this; PR 1 had them take it already, unused, so that this
pull request changes no signature.

## Slice D: the host's routing (PR 3, feature `host`)

`seltext/rich/hosted.rs`, after `textarea/hosted.rs`.

- `on_event(cx, &flow, &Event) -> Outcome` handles `PointerMove`, `Press` and `Release` of the
  left button, `PointerLeave` and `Key`. `Focus(false)`, `PressLost` and `Scale` call `cancel` and
  come back `Unused` for the application. **`Wheel` answers `Unused`**: with only the turn given
  the view does not know where the pointer is, and what it does not use belongs to whatever holds
  the row, so the caller hit-tests, calls `wheel()` and uses `rest` (documented on `on_event`).
  Presses and releases of other buttons, text and everything else are the application's. The
  auto-repeat of a held Enter or Space is `Taken` while a target has the keyboard, so it does not
  activate twice.
- It arms the view's timer from `deadline()` (`timer_at`) and cancels it once when the last
  deadline goes; `on_timer(cx, &flow, name) -> Outcome` answers only the view's own name **and only
  if this view armed it**, so a transcript may keep one view per row, all with `RICH_TIMER`
  (`"mdshared-ui.seltext.rich"`, the crate's public-constant convention), and only the one that
  set it reacts. A view that did not set the timer neither cancels it nor answers.
- Damage: the union of the pieces outside scrollers and of the scrollers' rects, 4 px larger for
  a ring, through `controls::field::Damage` (`ask` is now `pub(crate)`; no third helper was
  written), asked only when the outcome says redraw or the view's state changed (a clone
  compared before and after; the "timer armed" flag is left out of the comparison). A row with
  nothing to name asks for the whole window.
- The routing is also `route(flow, mods, now, event)`, with no window, for the tests and for a
  caller with its own loop; `Cx` itself has no test constructor, so what is tested is
  the routing, `timer_plan` (set, cancel once, keep) and `damage`, which `on_event` and
  `on_timer` only apply.
- The tests are mounted as `mod host` (`#[cfg(all(test, feature = "host"))]`, path
  `seltext::rich::host::`) so that CI's `host::` filter runs them.

## Departures from the brief

- **K-sel, not K-rich** (above).
- **`context_menu_items(&flow)`** takes the flow, where the brief had none: `Action::Copy` carries
  the text, and the text is in the pieces, not in the model.
- **`char_at`** is a free function in `rich.rs`, not the private method of `SelectableText`.
- **`Outcome::redraw()`** is true for `Redraw` and for `Activated` (the focus moved).
- **Ctrl+A with `select_across`** selects the whole flow (the brief only says the anchor's
  scroller or the top level).
- **`Piece::text` rect.** Its size is what a click lands in; the layout is drawn at its top left.
- **`press` takes `now`** (the brief has it only on `pointer_move`): a press on a bar's track
  sets the repeat's deadline, and a model reads no clock of its own.
- **`controls::field::Damage::ask` is `pub(crate)`** (one word): the correction asks for that
  helper to be reused; M3a widens the same line.
- **Slices C and E are one commit**: the bars are drawn by `draw` and driven through the same
  `press`/`pointer_move` paths as the text, so they were not separable after the fact.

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

**Not run (pull request 1):** `cargo test --workspace`, the preview-server and no-defaults
checks; anything on Linux or macOS (CI only); the host example.

**Pull request 2 (slices C and E):** the same chain; `seltext` 98 tests pass (48 of the view's,
one ignored), `richtext` 99, `host::` 166. Pixel tests: `draw` with no selection, hover or focus
is `rich_text` plus `draw_decorations` pixel for pixel, in the four palettes at 1.0 and 1.5; the
selection's pixels lie inside the lines' rectangles worked out from the layout's stops and a
bare pixel takes the selection colour at 0.35; a scrolled piece paints nothing outside its
window and only the bar is in the band; a hovered link adds exactly one device row (and nothing
when its text is underlined); the ring appears only with `rings(true)` and stays within 5 px of
the link or control; a button piece is `button::draw` pixel for pixel when at rest, hovered,
pressed, focused and disabled; the bars are `draw_pair`'s, active while hovered. Behaviour on a
clock moved by hand: band, thumb drag, cancel, track repeat (200 ms, then 50 ms), edge scroll
(16 ms, both sides, the end of the content, the throttle, release), a down scroller, a scroller
that fits, a scroller that leaves the flow while its bar is held.

**Specimen.** `rich_view_sheet` (ignored) wrote `rich_view_{light,dark,hc-light,hc-dark}_{100,150}.png`
to `C:\Users\kaank\Desktop\toolkit-specimens-2026-12-03\m2b\` (or `RICH_VIEW_SHEET_DIR`). The agent
looked at light and dark at 150 %, hc-light at 100 % and hc-dark at 100 %: a paragraph with two
links (one hovered and so underlined, one focused with its ring), struck and muted text, a
selection from the middle of the paragraph through a table of three cells (the cells are chosen
by the pointer, not by the line they share) to the start of the reply, the code block scrolled
by 60 px with its bar in the band and clipped at both edges, the capped details block scrolled
with its bar at the right, and a primary button drawn by the view. What the agent noticed: under
high contrast dark the selection (the palette's colour at 0.35) is faint against the page, as it
is in every other widget (mdmail's "HC selection" item). **Not seen by a person.**

**Not run (pull request 2):** as above; the host's routing and timer are PR 3.

**Pull request 3 (slice D):** the chain again, `seltext` 107 and `host::` 175 tests pass with the
new ones (nine of them `seltext::rich::host::`), and `cargo test --release --workspace --no-fail-fast` (4,404 passed, none failed), with the
preview-server and no-default-features clippy lines (clean). Routing: press lost, focus lost and a scale change end a held press (a drag past an
edge, an armed link) and its timer, keep the selection and stay the application's; routed events
equal the direct calls; the wheel, other buttons and text are `Unused` and change nothing; keys,
and a held Enter. The timer: set from the deadline, cancelled once, a view that did not arm it
does not answer, two views with the same name. Damage: the union, and the whole window for a
row with nothing to name.

**Not run (pull request 3):** `on_event` and `on_timer` themselves, which need a `Cx`, that only
the running host builds (they apply `route`, `timer_plan` and `damage`, which are tested); the
Windows host example (`cargo run --release -p mdshared-ui --features host,a11y --example host --
--seconds 2`), since `host` itself did not change; mdmail's use of it in a window; Linux and
macOS (CI).
