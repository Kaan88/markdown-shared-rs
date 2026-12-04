# Purge P1 control follow-ups

These follow-ups are based on Purge's toolkit pin `8c864dc`.

- Call `InfoBar::set_action_enabled(id, false)` while an action is unavailable. The button
  keeps its place and uses the shared disabled button drawing. The bar omits it from pointer
  hits and keyboard targets in `parts`. Call `action_enabled(id)` before invoking an action
  from saved focus or a held press. Overflow menus use the menu's own disabled item state.
  Call `set_action_enabled(id, true)` to make the action available again.
- Pass `StackLook::default().height(4.0)` to `stackbar::draw_with` to draw a compact bar
  from the supplied rectangle's top edge. Use `bar_rects_with_look` for matching part
  rectangles. The default uses the caller's rectangle height, typically 8 DIP.
- Use the existing TK-9 `StatusBadge::new(label, tone).glyph(glyph::CHECK)` for a leading
  toolkit glyph. The natural width includes the 12 DIP glyph and, when there is label
  text, the 4 DIP gap. Measure with `status_badge_width` before drawing.

## Verification

The regression tests compare disabled InfoBar buttons with the shared drawing and verify
the action is skipped by input. Stacked bar tests check the four-DIP height at scales 1,
1.5 and 2. Status chip tests compare width and pixels for a label with and without a glyph.
The Windows release workspace tests passed, including 3,319 headless UI tests. The combined
UI feature tests, host-only tests and preview server tests passed, as did the release Clippy,
formatting, catalogue and unsafe-code checks. Linux, macOS and Purge integration were not
run locally. Not seen by a person.
