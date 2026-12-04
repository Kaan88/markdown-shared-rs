# A scrollbar's thumb drag and track paging (2026-12-04)

Roadmap item TK4. Purge's request TK-4 (`docs/TOOLKIT_REQUESTS.md` in Purge).

The toolkit drew scrollbars (`scroll::scrollbar`, `scrollbars`, `draw_scrollbar[_animated]`) and
had the arithmetic for a dragged thumb (`offset_for_thumb`), but nothing public drove a bar with
the mouse: each page wired the pieces by hand, and four widgets (the text area, the palette, the
plan list and the settings form) still drive their own bars privately. Purge has no `ScrollArea`:
its lists use `Rows::thumb`, `Sections::thumb` and bare `scrollbar`. So the model sits beside the
geometry, works on any bar pair, and `ScrollArea` wraps it.

All of it is additive. `scrollbars`, `offset_for_thumb`, `draw_bars`, `draw_bars_animated`,
`Viewport::bars` and `ScrollArea::bars` draw and answer exactly what they did (a test compares
`draw_pair` and `draw_bars_live[_animated]` at rest with them, pixel for pixel, and
`ScrollArea::bars` at the default inset with `Viewport::bars` and `scrollbars`).

## What was added

In `scroll` (new file `scroll/pointer.rs`, re-exported from `scroll`):

| Item | What it is |
|---|---|
| `BarPointer` | The model: plain `Copy` state, no clock, no rectangle remembered. `press`, `other_press`, `pointer_move`, `release`, `leave`, `cancel`, `tick`; `deadline`, `held`, `dragging`, `hovered`, `active`; builders `timing(delay, interval)`, `overlap(px)`, `timer_name(name)`, and `timer()` |
| `BarOutcome` | `over` (the event is the bar's), `changed` (draw again), `scrolled` (the offset moved); `underneath`, `taken`, `redraw`. `#[non_exhaustive]`, in the style of the popups' `PointerOutcome` |
| `Bar`, `BarHit` | `Bar::{Down, Across}` (exhaustive: a view has two axes) and `BarHit::{Thumb, Before, After}(Bar)` (`#[non_exhaustive]`). Not `Axis` and `Side`: those names are taken |
| `Bars` | The pair the geometry returns (vertical first), as a type name |
| `bar_at(bars, x, y)` | What a point is on. The 12 px corner square, and NaN, are on nothing |
| `scrollbars_inset`, `corner_ends` | Tracks shortened at both ends so a bar stays on the straight edge of a rounded card; `corner_ends(r)` is `r - 2` (the track already stands 2 px in), 0 for NaN |
| `draw_pair`, `draw_pair_animated` | Draw a pair with an `active` flag per bar; the animated ids are `id.with("down")` and `id.with("across")`, as `draw_bars_animated` has them |
| `REPEAT_DELAY`, `REPEAT_INTERVAL`, `BAR_TIMER` | 200 ms, 50 ms, and the host timer's name |

With the feature `host`: `BarPointer::input_event(cx, vp, bars, &event)` and `on_timer(cx, vp,
bars, name)`, which also set and cancel the host timer and ask for the redraw.

`Viewport::bars_inset(area, ends)` is the one new `Viewport` method (no new field: applications
build it with a literal). `ScrollArea` gains private state only, so it stays `Copy`:
`pointer_press(area, x, y, now)`, `other_press`, `pointer_move`, `pointer_release`,
`pointer_leave`, `cancel`, `tick`, `deadline`, `held`, `dragging`, `hovered`, `bar_active`,
`over_bar`, `bar_at`; builders `bar_ends(px)` / `set_bar_ends`, `bar_timing`, `timer_name` (and
`bar_timer()`); `draw_bars_live` and `draw_bars_live_animated`; with `host`, `input_event(cx,
area, &event)` and `on_timer(cx, area, name)`.

## How it behaves

The thumb. A press holds it where it was taken and moves nothing (the offset stays bit for
bit). After the pointer has been anywhere else along the bar, the offset is the pointer less the
grab, as a share of the room the thumb has, times the furthest offset, worked out in `f64` from
the bars the caller gives on that call. Every move and the release are `over`, also outside the
bar and the window. If the bar is gone (the content now fits) the hold ends.

The track. A press pages once towards the press and holds. A page is the view less an overlap,
at least 1 px: the overlap is 0 on a bare `BarPointer` and `LINE` on a `ScrollArea`, so its track
page equals Page Down (a test). The repeat waits 200 ms, then pages every 50 ms (the classic
Windows scroll bar's values, as Wine's `scroll.c` has them; no system value is read). It stops
for good when the thumb reaches the pointer or the offset reaches the end; moving the pointer
back does not start it again. The position across the bar does not matter.

Lost presses. `cancel` (and `Focus(false)`, `PressLost`, `Scale` through `input_event`) drops the
hold, the deadline and the hover and keeps the offset; the release that may come later is not
the bar's.

What is the bar's. `bar_at` is pure geometry. A press on a bar is `over`; so is a right or
middle press (nothing else happens) and its release; a press beside the bar is not. While a thumb
is held the outcome says `over` for everything, as `TextArea` does. `underneath` clears the hover
of the row beneath.

## Recipes

A list on `Rows` or `Sections`: each event, build `Viewport::new((0.0, content), (0.0, view))`
with `offset.1 = scroll`, pass `(rows.thumb(area), None)` as the bars (or
`scrollbars_inset(area, (0.0, content), (0.0, view), (0.0, scroll), corner_ends(12.0))` for the
drawing and the pointer both), and write `vp.offset.1` back when `scrolled`. A test checks that
this `Viewport` gives the bar `scrollbar` gives. A caller with a `SmoothScroll` builds the
viewport from `target_f64`, and on `scrolled` calls `jump_to` while `dragging()` is `Some` and
`scroll_to` otherwise.

A `ScrollArea` in a `host` window: give every pointer event to `area.input_event(cx, rect, &event)`
first, store the row hover with `out.underneath(row)`, answer the timer with `area.on_timer`, and
draw with `draw_bars_live_animated`. `examples/scroll_dialog.rs` does exactly this.

## Departures and choices

* The request asked for methods on `ScrollArea` only, with `Option<BarHit>`, `Axis` and
  `Side`; the settled design puts the model beside the geometry (Purge's panes do not use
  `ScrollArea`), names the types `Bar` and `BarHit`, and answers `BarOutcome`.
* The repeat's delay is a constant, not read from the system; reading it is a later additive
  item. The same constants are changed with `timing`.
* The drag is not rounded to whole pixels: it is exact in `f64` (checked at 1e8 px, where an
  `f32` offset would step by 8). The painter rounds to device pixels as it always did.
* `scrollbars_inset` holds an `ends` that is too large at what leaves a 20 px track, so a bar
  that showed still shows.
* The four private bars (`TextArea`, the palette, the plan list, the settings form) are not
  touched or unified. The hold-and-repeat could later serve `NumberBox`; no public helper was
  made for it.
* The test of the card pixel check at radius 12 uses `corner_ends(12)`, at rest and active.
  With no ends at radius 12 the 8 px active pill stays about 0.2 px inside the arc by
  arithmetic, but the 3 px thumb at rest pokes about 0.8 px past the corner, so ends 0 is not
  enough there; a companion test shows the check can fail by using radius 20 with no ends.
* A track page is the view less `LINE`, at least `LINE`, as Page Down is, for `ScrollArea`
  (`ScrollArea::default()` is `new()`); a bare `BarPointer` floors at 1 px.
* A right or middle press taken on a bar takes its release wherever it lands
  (`other_press_taken`, `other_release`; `other_press` is unchanged). While a left press
  taken elsewhere is down, the bars take no hover and answer `over` false.
* A `timing` too long to add to the clock never repeats instead of panicking.

## Verified

Run the specimen sheet with `cargo test -p mdshared-ui scroll_bar_pointer_sheet -- --ignored`.

Tests in `scroll/pointer_tests.rs` (and `pointer_host_tests.rs` for the events): a thumb press
keeps the offset bit for bit; a drag matches `offset_for_thumb` and `offset_for_hthumb` within
0.5 px over a seeded generator, both axes; a drag outside the bar and window; 1e8 px exact; content
that shrinks and a bar that vanishes mid drag; a track pages once towards the press on both
axes; the delay and the interval on a hand-made clock (nothing at +199 ms, a page at +200 ms,
the next deadline +250 ms); stops at the pointer and at the end; a release; builders given
nonsense; cancel and a late release; both bars `over` and a press 1 px beside them not; the
corner square; right press; hover redraws; `scrollbars_inset` with no ends equal to
`scrollbars` over 400 random cases; the card's corner pixels at scale 1 and 1.5, light and dark,
both bars active, at offset 0 and at the end; a state machine on 4000 random events; the host
routes without a window. The ignored `scroll_bar_pointer_sheet` writes
`target/specimen/scroll_bar_pointer_{light,dark}_{1,1.5}.png` (12 px cards, both bars at rest,
hovered and held, with no ends above and `corner_ends(12)` below).

Run on Windows, headless: `cargo fmt --all --check`; `cargo clippy --release --workspace
--all-targets -- -D warnings`; `cargo clippy --release -p mdshared-ui --all-targets --features
recycle,media-session,notify,a11y,host,term -- -D warnings` (this builds `examples/scroll_dialog.rs`);
`cargo test --release -p mdshared-ui --features recycle,media-session,notify,a11y,host,term
scroll`; `bash .github/scripts/check-catalogue.sh`. The sheet was written and looked at by the
agent. Also run: the `host`-only clippy. Not run: the other CI commands (the whole workspace tests, the
Linux and macOS jobs); the example was compiled, not run in a window. Not seen by a person.
