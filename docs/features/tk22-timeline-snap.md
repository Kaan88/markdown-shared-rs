# Snap Purge's History strip to columns

Purge sizes its History strip to whole columns at 1080 × 700. A free pan or a wheel can stop
between columns and cut a label. [Original TK-22 strip (#245)](https://github.com/Kaan88/markdown-shared-rs/pull/245)

## Using the opt-in

Build the strip with `Timeline::new().snap_to_columns(true)`. The strip follows the pointer during
a pan and snaps when the pan is released or cancelled. Release reports `Outcome::Scrolled` if
snapping changes the offset. The resting places are the column edges in the scroll range,
plus the far end even when it falls between two edges.
Exactly halfway between two resting places, the strip takes the larger offset, towards the
newer points.

`wheel(across, down)` takes logical pixel deltas throughout a gesture. Timeline has no wheel
phase or clock, so the caller ends the gesture with `finish_wheel()` and redraws if it returns
`true`. For a precision wheel or touchpad, call it on the platform's gesture end if available,
or schedule it once about 120 ms after the last delta, moving that deadline on each event. For
a discrete wheel, pass the usual delta and call `finish_wheel()` after each notch. When the
nearest resting place is where the gesture started, advancing to the next one requires a net
movement of at least 8 logical pixels or a tenth of a column width, whichever is larger. This
lets the host's 48 px notch move one 118 px column while small touchpad movements settle at the
starting edge.
Handled navigation, explicit selection and a click that changes the selection end a pending
wheel gesture. If a reveal moves or ends a gesture, the strip chooses the resting place nearest
the ordinary reveal offset that keeps the point in view. In a view narrower than a column, it shows the column from
its left edge or the scroll limit. An unused key leaves the wheel gesture active. A failed
index or key lookup, or a points update that changes the selected index, settles a pending
wheel gesture at the nearest edge.
Replacing the points refreshes the column width and scroll range from the last view, so a
gesture can snap correctly before the next layout. If the new points move the source of
an active pan, or another press replaces the pan, the pan ends with the same snap as an
explicit cancellation. Use `take_scrolled()` after a press, points update, or selection call
to learn whether it moved the strip. The flag stays set until it is read or snapping is
turned off.

`glided` uses the paging animation to draw the move to the resting place. With reduced
motion or when drawing directly from `layout`, the strip moves to the resting place at once.
A new pan during a snap glide starts where the last frame drew the strip. During a page or
snap glide, the wheel moves the target offset and retargets the glide from the last drawn
position. Successive mouse notches advance from the preceding notch's snapped edge.
Snapping is off by default, and the free offsets and drawing are the same with it off.

## Verification

On Windows with Rust 1.99.1, the release Timeline suite passed 97 tests with default features
and 102 with all UI features used in CI. The headless tests cover wheel jitter and reversals,
navigation with pending wheel movement, pan cancellation when points or input change, and
click selection that settles pending wheel movement, and wheel and drag input during glides
on a manual clock.
They also check the final scroll limit, narrow views and the scroll report from presses,
points updates and unavailable selections. Pixel tests compare
an aligned strip to a snapped one at scales 1, 1.25 and 1.5. At 1.25 each 118 logical-pixel
column spans 147.5 device pixels. With snapping disabled, a test compares the reveal's
offset, glide and pixels against the implementation from before it shared the paging helper.

The Windows release workspace suite passed 5,035 tests. Formatting, workspace and
feature-specific Clippy, the filtered UI and host suites, the preview server suite, the
Windows example tests and host smoke run, and the catalogue and unsafe checks passed.

Linux and macOS are left to CI. Purge's live 1080 × 700 History card and physical wheel and
touchpad input still need verification in the application. The feature has not been seen by a person.
