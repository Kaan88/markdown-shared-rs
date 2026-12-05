# Purge P1 control follow-ups

These follow-ups are based on Purge's toolkit pin `8c864dc`.

- Call `InfoBar::set_action_enabled(id, false)` while an action is unavailable. The button
  stays visible and is measured in the same font the shared disabled button draws. The bar
  omits it from pointer hits and keyboard targets in `parts`. Call `action_enabled(id)` before
  invoking an action from saved focus or a held press. Overflow menus use the menu's own
  disabled item state, and the overflow button is disabled when every hidden action is
  disabled. Call `set_action_enabled(id, true)` to make the action available again. Adding an
  action also enables its id.
- Pass `StackLook::default().height(4.0)` to `stackbar::draw_with` to draw a compact bar
  from the supplied rectangle's top edge, within its height. Use `bar_rects_with_look` for
  matching part rectangles. The default uses the caller's rectangle height, typically 8 DIP.
  An invalid rectangle gives no drawing or part rectangles.
- Use the existing TK-9 `StatusBadge::new(label, tone).glyph(glyph::CHECK)` for a leading
  toolkit glyph. The natural width includes the 12 DIP glyph and, when there is label
  text, the 4 DIP gap. Measure with `status_badge_width` before drawing.

## Verification

The regression tests compare disabled InfoBar buttons with the shared drawing and verify
the action is skipped by input. Stacked bar tests check the four-DIP height at scales 1,
1.5 and 2. Status chip tests compare width and pixels for a label with and without a glyph.
All six review regression tests failed before the fixes and passed afterward. The Windows
release workspace tests passed with Rust 1.99.1, including 3,325 headless UI tests. The combined
UI feature tests, host-only tests, preview server tests, DirectWrite and WebView example
tests, and two-second host smoke run passed. Release Clippy, formatting, catalogue and
unsafe-code checks passed. Linux, macOS and Purge integration were not run locally.
Not seen by a person.
