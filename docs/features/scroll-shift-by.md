# Correct a scroll offset during a glide

`mdshared_ui::scroll::SmoothScroll::shift_by(anim, id, delta)` shifts the current offset and the glide target by the same amount. It keeps the spring’s speed and the tween’s elapsed time. The next offset sample applies the current content and view limits.

Use it after a measurement changes the position of content already in view. For windowed selectable text, pass `frame.top - asked_top` after `LongText::frame`, using the same animator and ID as the offset sample. Use `scroll_by` for a wheel notch, which moves the destination, and `jump_to` for a deliberate move such as End or a scrollbar thumb drag, which ends any glide. [TK-27 windowed text](purge-tk27-windowed-long-text.md)

## Verification

The tests use a manual clock to compare corrected spring and tween glides with uncorrected glides. A windowed-text test jumps to the end of a 64 KiB request, wheels up through a height correction and checks that the full wheel distance is travelled. Both regressions failed on Windows when the correction used `jump_to`. The 64 KiB request stopped 242 logical pixels short.

Both regressions passed with `shift_by`. All ten Windows checks in `AGENTS.md` passed with Rust 1.99.1. The release workspace run passed 5,208 tests and doctests, including the existing pixel comparisons. The combined UI features passed 529 tests, host alone passed 345, and the preview server passed 22. The catalogue and unsafe scripts, both Windows example test suites and the two-second host smoke test passed. Linux, macOS and the Purge application were not run locally.
