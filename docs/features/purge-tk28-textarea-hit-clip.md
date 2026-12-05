# TK-28 TextArea input inside a scrolling pane

Build an `InputArea` with `layout.with_hit_clip(pane)`, using the full editor rectangle and
the pane rectangle in logical client coordinates. Build it again after either rectangle
moves. `layout()` gives the original `Area` for drawing and measuring. `visible()` gives
their positive intersection, and `contains(at)` is the half-open hit test for hover.

In a hosted window, call `TextArea::on_event_in(cx, input, focused, event)` and pass named
timer firings to `on_timer_in(cx, input, name)`. `route_in` gives the same routing for an
application with its own graphics and timer. With a loop of your own, use `press_in`,
`secondary_press_in`, `pointer_move_in`, `release_in`, `wheel_in`, `cursor_at_in`,
`hit_test_in`, `tick_in` and `key_in` or `key_with_repeat_in`. Forward a wheel event the
editor leaves unused to the pane, including when the editor reaches its scroll limit.
The hosted route checks the last pointer position against the current pane on every wheel
event, even if the pointer has stayed still.
The application owns focus and keeps routing focused keys, text and preedit while the pane
covers the editor.

Wrapping, text hit positions and scrollbar travel use the full layout. A new press can
start only in the visible area. A held scrollbar thumb follows the real pointer on its
original track. A held text drag scrolls at the visible text edges, which can be inside the
editor. It selects up to the last visible text point on sides the pane cuts. If the pane
hides the area or leaves only the scrollbar gutter during a text drag, the grab pauses and
its timer disarms. Replay the stationary pointer once through `pointer_move_in`, or send
`PointerMove` through `on_event_in`, whenever the pane moves during a grab. Use the current
pane for release and timer events as well. Release uses the final visible endpoint,
respects a pending scroll deadline and ends the timer.

A word or paragraph grab ignores pointer jitter within click slop, including across a
clipped edge. Replaying a stationary pointer can start an edge scroll when the pane moves
the edge under it.

Right-click menus open at the visible pointer position. The Menu key and Shift+F10
project their usual anchor into the pane when it cuts the editor. A fresh keyboard menu
opening returns `Unused` when the editor is fully covered. An open menu routes
input against the window, including rows outside the pane. Push the pane's painter clip,
draw the editor with `draw` or `draw_blinking` and `draw_bars` using the full layout, then
restore the clip before calling `draw_menu`. When the pane moves, invalidate its old and
new positions.

The editor reveals the caret line in its full viewport. On a caret-reveal action, the
application can scroll the pane by the smallest amount that reveals the actual
`caret_line_box`, using `caret_rect` horizontally where needed. Then recompute the layout
and input. Wheel scrolling and painting alone should leave the pane where the user put it.

Use `input.visible_caret(caret)` to place the IME candidate window after parent scrolling.
It intersects the actual caret, including the composition caret and its configured height,
with the visible area. If the editor still has IME focus and the result is empty, call
`cx.set_ime_focus(Some(Rect::new(0.0, 0.0, -1.0, -1.0)))` to keep permission on and skip
placement. Pass `None` when the application withdraws IME focus.

Purge's inline composers keep their single-line fields until they adopt this API.

## Verification

On Windows with Rust 1.99.1, all ten acceptance tests failed against forwarding stubs
that ignored the clip. The jitter regression failed against the first TK-28 implementation.
The updated hosted TextArea suite passed 190 tests, including the ten acceptance tests
and the regression. Both Windows CI commands using `host::` ran all four hosted acceptance
cases and the existing hosted TextArea tests. Pixel comparisons covered light and dark at
scales 1 and 1.5.

All ten Windows checks from `AGENTS.md` passed, including 5,152 workspace tests.
The catalogue and unsafe scripts passed. The host smoke example drew frames and
closed on its two-second timer.

Linux and macOS were outside this run. The clipped editor and native IME candidate
window were not seen by a person.
