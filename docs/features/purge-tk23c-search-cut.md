# TK-23c: cut search results

A search row can lose its title or detail to the actions at its right. After drawing, `Search::cut(i)` reports which line was shortened or hidden and returns both complete strings. Only rows drawn in the last frame have an answer; replacing results clears it. Marked titles are checked run by run using the same faces and widths as drawing.

`Search::cut_tooltip()` offers the hovered row, or the current row when no row is hovered, as a `tooltip::Over<usize>` when either line was cut. Its text contains the full title and detail on separate lines. The caller passes it to `Tooltip::hover` or `hover_at`, schedules its deadline and draws the shown text with `Bubble::tip_wrapped`. Recompute after drawing when the current row, hover, layout or results change. The caller owns keyboard focus and hides the tooltip when appropriate. Existing drawing needs no opt-in and remains unchanged; applications opt in by using this answer.

The wrapped bubble clips text that cannot fit vertically in the window and lays out at most 16 KiB. `cut` and the tooltip candidate still return the complete strings, so a caller that needs to show unusually long text can use another presentation.

## Verification

Windows: all ten checks in AGENTS.md passed, including the release workspace tests and the separate feature configurations. The focused cut, tooltip and pixel tests run at scales 1 and 1.5; the catalogue and unsafe scripts passed. The all-features test preceded the final close guard, which was tested separately and included in the final workspace tests. Linux and macOS were not run. The appearance has not been seen by a person. Accessibility and high contrast are outside this change.
