# TK-23c: cut search results

A search row can lose its title or detail to the actions at its right. After drawing, `Search::cut(i)` reports which line was shortened or hidden and returns both complete strings. Only rows drawn in the last frame have an answer; closing the list or replacing results or groups clears it. Marked titles are checked run by run using the same faces and widths as drawing.

`Search::cut_tooltip()` offers the hovered row, or the current row after keyboard navigation, as a non-exhaustive `CutTooltip` when either line was cut. Its anchor is clipped to the visible list, and its text contains the complete title and detail on separate lines. The caller can convert it with `CutTooltip::into_over`; use `Search::update_cut_tooltip` to update the caller-owned `Tooltip<CutTooltipKey>` and restart its delay when results or groups change, including when an old tip was already showing. The caller schedules the tooltip deadline and draws its shown text with `Bubble::tip_wrapped`. Recompute after drawing when current row, hover, layout or results change. The caller owns keyboard focus and hides the tooltip when appropriate. Existing drawing needs no opt-in and remains unchanged.

The wrapped bubble clips text that cannot fit vertically in the window and lays out at most 16 KiB. `cut` and the tooltip candidate still return the complete strings, so a caller that needs to show unusually long text can use another presentation.

## Verification

Windows: all ten AGENTS.md checks passed on the review follow-up, as did the catalogue and unsafe scripts. The focused tests cover tooltip identity and delay, keyboard navigation, wheel scrolling, close, clipped anchors and the drawn ellipsis at scales 1, 1.25 and 1.5; the default marked-title drawing is compared pixel for pixel. Linux and macOS were not run. The appearance has not been seen by a person. Accessibility and high contrast are outside this change.
