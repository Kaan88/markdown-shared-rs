# Snap Purge's History strip to columns

Purge sizes its History strip to whole columns at 1080 × 700. A free pan or a wheel can stop
between columns and cut a label. [Original TK-22 strip (#245)](https://github.com/Kaan88/markdown-shared-rs/pull/245)

## Using the opt-in

Build the strip with `Timeline::new().snap_to_columns(true)`. The strip follows the pointer during
a pan and reports `Outcome::Scrolled` if release changes the offset. The resting places are the
column edges in the scroll range, plus the far end even when it falls between two edges.
Exactly halfway between two resting places, the strip takes the larger offset, towards the
newer points.

`wheel(across, down)` takes logical pixel deltas throughout a gesture. Timeline has no wheel
phase or clock, so the caller ends the gesture with `finish_wheel()` and redraws if it returns
`true`. For a precision wheel or touchpad, call it on the platform's gesture end if available,
or schedule it once about 120 ms after the last delta, moving that deadline on each event. For
a discrete wheel, an application can pass one `layout.column_w` per notch and call
`finish_wheel()` after each event. This lets a single notch move a whole column even when the
host's 48 px per notch is less than half a column.

`glided` uses the paging animation to draw the move to the resting place. With reduced
motion or when drawing directly from `layout`, the strip moves to the resting place at once.
Snapping is off by default, and the free offsets and drawing are the same with it off.

## Verification

On Windows with Rust 1.99.1, the release Timeline suite passed 70 tests with default features
and 75 with all UI features used in CI. The headless tests cover both directions, exact ties,
free movement during a gesture, both limits and a partial end, glide, and pixels with snapping
enabled and disabled at scales 1 and 1.5.

The Windows release workspace suite passed 4,992 tests. Formatting, workspace and
feature-specific Clippy, the filtered UI and host suites, the preview server suite, and
the catalogue and unsafe checks passed.

Linux and macOS are left to CI. Purge's live 1080 × 700 History card and physical wheel and
touchpad input still need verification in the application. The feature has not been seen by a person.
