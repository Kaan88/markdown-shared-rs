# RichView and Feed review fixes (slice F)

RichView keeps a link press armed through four logical pixels of pointer movement and extends a double or triple click by whole words or logical lines. Reads of a scroller offset clamp to the current range without changing the view, including drawing, hit tests and bars. `relayout(&flow)` persists that clamp when the flow changes, so a later expansion cannot restore an old offset; wheel, pointer, key and timer calls with a usable flow also reconcile the saved offsets. A missing scroller keeps its saved offset. An in-range drawing is unchanged pixel for pixel.

The wheel remainder has the host sign, positive towards the top: pass `-f64::from(rest.1)` to `Feed::scroll_by`. The hand-off is tested over plain text and a code block.

Feed includes zero-height items at the top of the view. `set_unstick_on_any_user_scroll(true)` opts into stopping following on an upward scroll, until the user scrolls back to the end. The default keeps the existing slop rule.

On the base, the new regressions for link jitter, multiple-click drag, persistent clamping, opt-in unfollow, and zero-height items failed. The unchanged default and the wheel hand-off passed on the base; the wheel problem was the documented sign. On Windows, formatting, catalogue and unsafe checks, release workspace and all-features UI clippy, the rich and feed filtered release tests, the full release workspace suite, and the separate host, preview-server and no-defaults checks passed. The rich filter ran 219 tests and the feed filter 31. Not run on Linux or macOS, or in mdmail; not seen by a person.
