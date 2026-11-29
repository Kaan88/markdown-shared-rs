# A scroll area, and a dialog whose body scrolls (`scrollarea`, 2026-11-26, `feat/k11-scroll-area`, roadmap K11, Barbican BT1)

`mdshared_ui::scrollarea::ScrollArea` is one model that ties the pieces a scrolling region
already had together: a `viewport::Viewport` (content and view sizes, both offsets), both
overlay scrollbars (`scroll::scrollbars`), the painter's clip and offset, the wheel and the
keys, and the reveal of a focused control. It is the dialog whose body is taller than the card;
it also suits a form, a pane or a page.

Decisions:

- **Content pixels, one space for everything.** `layout_column` lays the body out in a rectangle
  `Flex::natural(&items)` long — its own length, not the view's, so flexible items keep their
  natural sizes instead of squeezing into the card — and returns the rectangles with the
  content's top left at (0, 0). `scrolled(p, area)` clips the painter to the area and moves it
  by the area's top left less the offset, so a caller draws with those rectangles directly.
  `reveal`, `reveal_focus` and `to_content` speak the same space.
- **The offset is always inside the limits.** `set_view`, `set_content` and `set_offset` clamp
  at once, so content that shrinks pulls the view back in the frame it is told, and no question
  about what is visible can be off the end. `layout_column` sets both sizes before clamping
  once, so a view and a content that grow in the same frame keep the offset. A size that is
  negative or not finite is 0; a NaN component of an offset or a delta leaves that axis where
  it is; an infinite movement goes to the end (as `Viewport` clamps).
- **Wheel and keys answer whether they moved.** A wheel that does not move the area is one for
  a parent. `host::Event::Wheel` gives a notch away from the user as positive, which scrolls
  up, so both axes are subtracted; Shift turns a vertical wheel across (`viewport::wheel_delta`)
  and a notch away then scrolls left. Page Down and Space move a page (the view less `LINE`),
  Page Up and Shift+Space back; arrows move `LINE`; Home and End go to the vertical ends, with
  Ctrl to the content's top left and bottom right; Alt chords are left to menus. Deltas arrive
  in the caller's unit (`host::Event::Wheel` already gives pixels).
- **The focus is passed in, not held.** `reveal_focus(&focus, id, at, extent)` reveals the
  control the frame says has the focus, the first time the focus comes to it; the focus it
  last revealed is remembered (as the hash of `focus.focused()`, since the model holds no
  `K`), so giving the same focus again moves nothing and the wheel or a page key can scroll
  inside a control taller than the view instead of being pinned back. The application calls it
  every frame for each control it lays out (or once, while the focus is outside), so the area
  sees the focus leave and reveals the control again when it comes back. A resize or a
  relayout of the same focus does not reveal again; an application calls `reveal` itself for
  that. The body is still drawn by the application's own widgets.
- **Drawing is two calls.** `draw_bars` draws only the bars that are needed (a bar `None` when
  the content fits that way), clear of the corner when both show; `draw_bars_animated` is the
  same with each bar's fade, and at rest is pixel for pixel `draw_bars`.
- **Gliding is opt-in and stays outside.** The model's offsets are plain `f64`; an application
  that wants the wheel to glide keeps a `scroll::SmoothScroll` per axis and gives
  `set_offset` what it draws each frame, as `viewport` already documents.

Added: `scrollarea::{ScrollArea, Scrolled, draw_bars, draw_bars_animated, LINE}`; the example
`scroll_dialog` (feature `host`): a card whose body of fourteen rows scrolls with the wheel,
Page Up / Page Down, Home and End, with Tab moving the focus and the area revealing it when it
moves. No existing signature, field or drawing changed.

Tests (in `scrollarea_tests.rs` since the split below, 19 and the ignored sheet). Model: content shorter than the view,
exact fit and a pixel more (no scroll, no bars), a content that shrinks pulling the offset in,
a wheel notch away from the user scrolling up and Shift turning it across, the page keys and
Home/End, reveal above, below and taller than the view, `reveal_focus` only for the focused
id and only once (a page key and a wheel then leave the offset alone, even for a control taller
than the view), and a focus that leaves the area for a control outside it and comes back being
revealed again (the per-control calls see it leave), `layout_column` keeping a flexible item at
its natural size and the rectangles still in content pixels after a scroll, `layout_column`
keeping the offset when the view and the content grow in one frame, points between content and
area, a NaN component keeping its axis from a non-zero offset, and sizes, offsets and points
that are not numbers. Drawing, in
both palettes where colour matters: the body draws nothing outside the area, everything inside
it, and a mark at its translated place (so a missing move fails the test); a bar shows only on
the axis that overflows (vertical, horizontal, both, and none) with the thumb's pixel differing
from the page and the corner both bars leave to each other left as the page; a frame at offset
40 shows rows 2 to 5 and the page above and below; after `restore`, drawing outside the area is
unclipped and in place; and `draw_bars_animated` at rest is `draw_bars` pixel for pixel with no
frame asked for. Each new test was seen failing under its broken implementation: the old wheel
sign, `reveal_focus` revealing every frame, a focus that left and came back not revealing (the
earlier id-keyed code), `set_offset` without NaN keeping, `layout_column`'s two clamps, an
empty `Scrolled::restore`, `scrolled` without the move, and a horizontal bar drawn unshortened
— each failed its test, and the earlier round's mutations failed every model and drawing test
(13 of 14 in one pass; the exact-fit test needed `scrolls` to answer `>=` instead of `>`, and
failed then too). The file was restored afterwards.

The sheet `cargo test -p mdshared-ui --lib scrollarea_sheet -- --ignored` writes
`target/specimen/scrollarea.png`: the dialog at the top and scrolled to row 6, light above and
dark below; the writing agent looked at it.

Run on Windows 11: `cargo test -p mdshared-ui --lib scrollarea::` (19 pass, the sheet ignored);
`cargo run -p mdshared-ui --features host --example scroll_dialog -- --seconds 2` opened the
window, drew two frames at offset 0 and closed; `cargo fmt --all --check`, and the workspace
clippy and test commands listed in AGENTS.md (results in the commit message). Not run on Linux
or macOS. Not seen in a real window by the owner, and the wheel, the keys, Tab and the click
were not driven in the example by a person or a machine: only the drawing path ran.

Known limits for later:

- At a scale above 1, hit testing and drawing can differ by up to about one device pixel:
  `scrolled` rounds its move to whole device pixels on its own, while `to_content` works from
  the logical offset.
- The overlay bars are drawn over the body: the right edge of the rows (about 9 px where the
  thumb is) and, when both show, the bottom 12 px are covered.
- The example's own rough edges: a press on a scrollbar focuses the row under it, the bars are
  drawn active whenever a row is hovered, and the hovered row stays as it was after a wheel
  turn until the pointer moves.
- If an application stops calling `reveal_focus` while its area is hidden, the area cannot see
  the focus leave; when it reopens with the focus still on the same control, that control is
  not revealed. Call `reveal` directly when the area reopens, or keep offering the controls
  while it is hidden (which costs nothing).

The file was split when it passed the house limit: the test module (617 of its 1011 lines) moved
to `scrollarea_tests.rs` beside it, in the `submenu_tests.rs` pattern, leaving the model and the
two drawing functions in `scrollarea.rs` (397 lines). No test was edited: the body of the module
moved out of its `mod tests` wrapper unchanged but for one level of indentation, and
`cargo test -p mdshared-ui --lib scrollarea -- --list` gives the same 20 names before and after. Run on Windows 11: `cargo fmt --all --check`; the workspace clippy with
`host` and `a11y`; and the workspace tests with `--skip explorer_tests`, 1139 passed and 34
ignored in `mdshared-ui`. Not run on Linux or macOS.

Left for later: momentum and rubber-banding at the ends; dragging a thumb and the bar's hover
fade (`scroll::draw_scrollbar_animated` is ready for it, `draw_bars_animated` takes `active`
from the caller); a scroll area that also reports how much is left to a screen reader (roadmap
K12); and an application or Barbican screen using it, which is what would show it to a person
first.
