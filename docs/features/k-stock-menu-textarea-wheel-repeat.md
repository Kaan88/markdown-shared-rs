# Wheel and key repeats in the stock TextArea edit menu

These are two intended behavior changes for every application using the stock menu
(owner approved 2026-12-05).

- When the window is too short for all six rows, wheel down brings later rows into view
  and wheel up returns toward the first row. This follows the configured edit menu's
  wheel direction.
- When a key chooses a row, repeats of that key are consumed after the popup closes until
  a fresh key-down. For example, holding Enter on Select all leaves the text selected.
  Hosted input forwards the repeat flag automatically. Applications routing their own
  events can pass it to `TextArea::key_with_repeat`.

## Verification

Before either fix, the wheel regression got `Taken` on wheel down, with no scroll. The
key regression got `Edited` on the first repeated Enter after Select all. These failures
were reproduced on Windows with Rust 1.99.1.

With the fixes, the wheel test scrolls far enough to reveal Select all, then returns to
the starting view. Enter and Space both preserve the selection on repeat and resume
editing on a fresh press. The existing stock menu comparison checks pixels, row geometry
and click outcomes against the original cascade in light at scale 1 and dark at scale 1.5.
All three tests passed in the Windows release workspace suite, which passed 5,101 tests.
With all six optional UI features enabled, the focused TextArea run passed 179 tests,
including hosted input.

All 13 Windows CI commands passed, including the two-second host smoke run. The catalogue
and unsafe-list checks passed as well. The engine watchdog and renderer deadline tests
also ran and passed on Windows.

Linux and macOS were not run locally. The stock menu was not seen by a person in a window.
