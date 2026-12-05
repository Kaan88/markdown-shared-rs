# Purge P1 control follow-ups

These follow-ups are based on Purge's toolkit pin `8c864dc`.

- Call `InfoBar::set_action_enabled(id, false)` while an action is unavailable. The button
  keeps its size, position and label font and uses the shared disabled frame and faint ink.
  The bar omits it from pointer hits and keyboard targets in `parts`. Call `action_enabled(id)`
  before invoking an action from saved focus or a held press. `OVERFLOW_ID` checks whether the
  overflow button can open when the bar has one. Overflow menus use the menu's own
  disabled item state, and the overflow button is disabled when every hidden action is
  disabled. Call `set_action_enabled(id, true)` to make the action available again. Adding an
  action also enables its id.
- Pass `StackLook::default().height(4.0)` to `stackbar::draw_with` to draw a compact bar
  from the supplied rectangle's top edge, within its height. Use `bar_rects_with_look` for
  matching part rectangles. The default uses the caller's rectangle height, typically 8 DIP.
  An invalid rectangle gives no drawing or part rectangles. The `height` builder can be
  called in a constant expression.
- Use the existing TK-9 `StatusBadge::new(label, tone).glyph(glyph::CHECK)` for a leading
  toolkit glyph. The natural width includes the 12 DIP glyph and, when there is label
  text, the 4 DIP gap. Measure with `status_badge_width` before drawing.

## Verification

The InfoBar tests check stable button rectangles and height, an inline title at its width
limit, the disabled frame and label pixels, and the overflow button's availability. Stacked
bar tests use the const height builder and check four DIP at scales 1, 1.5 and 2. Status chip
tests compare width and pixels for a label with and without a glyph. The Windows release
workspace tests passed with Rust 1.99.1, including 3,331 headless UI tests. The combined
UI feature tests, host-only tests, preview server tests, DirectWrite and WebView example
tests, and two-second host smoke run passed. Release Clippy, formatting, catalogue and
unsafe-code checks passed. Linux, macOS and Purge integration were not run locally.
Not seen by a person.
