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
a discrete wheel, pass the usual delta and immediately call `finish_wheel()` after each
notch. When the nearest resting place is where the gesture started, advancing to the next
one requires a net movement of at least 8 logical pixels or a tenth of a column width,
whichever is larger. This lets the host's 48 px notch move one 118 px column while small
touchpad movements settle at the starting edge.
Handled navigation, explicit selection and selection clicks end a pending wheel gesture.
When the selected point changes, the strip chooses the resting place nearest the ordinary
reveal offset that keeps it in view. Reselecting the same point uses the wheel's resting
place if the entire column fits there, and reveals it otherwise. A narrow view shows the
column from its left edge or the scroll limit. A failed lookup or a points update that
moves the selected key to a new index settles as `finish_wheel()` does. A points update
that keeps the key at the same index leaves the gesture active unless the new scroll range
clamps the offset. An unused navigation key leaves the gesture active.
Replacing the points refreshes the column width and scroll range from the last view, so a
gesture can snap correctly before the next layout. If the new points move the source of
an active pan, or another press replaces the pan, the pan ends with the same snap as an
explicit cancellation. A replacement press shows the snap immediately and refreshes hover
and paging availability. The second press and its release leave the selection where it is.
A press after release or cancellation hits and arms the strip as usual.
With snapping enabled, use `take_scrolled()` after a press, points update, or selection
call to learn whether it moved the strip. The flag stays set until it is read or snapping
is turned off.

`glided` uses the paging animation to draw the move to the resting place. With reduced
motion or when drawing directly from `layout`, the strip moves to the resting place at once.
A new pan during a snap glide starts where the last frame drew the strip. During a page or
snap glide, precision wheel deltas move the strip by the distance available before its
scroll limits. The remaining distance eases away on the original curve and timing. Turning
snapping off mid-gesture, or changing the points so that the target falls outside the new
scroll range, glides from the last drawn position to the new target. Finishing a mouse
notch immediately counts from the preceding notch's snapped edge. If that snap changes
the target, the strip glides from the last drawn position to the new resting place. If the
wheel has already reached its resting place, the glide keeps its timing even when finishing
before the next frame.
Snapping is off by default, and the free offsets and drawing are the same with it off.

## Verification

On Windows with Rust 1.99.1, the release Timeline suite passed 110 tests with default features
and 115 with all UI features used in CI. The headless tests cover wheel jitter and reversals,
navigation with pending wheel movement, pan cancellation when points or input change, and
selection and missed lookups that settle pending notches. Manual-clock tests send wheel
deltas through Earlier, Later and snap glides and compare the remaining motion with an
uninterrupted glide. They cover wheel reversal, finishing at the scroll limit before drawing,
a smaller points list that keeps the selected key in place, and turning snapping off in
flight. Press tests check that a press during a held pan preserves the selection and refreshes
both paging buttons, and a fresh press after a pan still selects.
Other tests cover narrow views and the scroll report from presses, points updates and
unavailable selections.
Pixel tests compare an aligned strip to a snapped one at scales 1, 1.25 and 1.5. At 1.25 each 118 logical-pixel
column spans 147.5 device pixels. With snapping disabled, a test compares the reveal's
offset, glide and pixels against the implementation from before it shared the paging helper.

The Windows release workspace suite passed 5,098 tests. Formatting, workspace and
feature-specific Clippy, the filtered UI and host suites, the preview server suite, the
Windows example tests and host smoke run, and the catalogue and unsafe checks passed.

Linux and macOS are left to CI. Purge's live 1080 × 700 History card and physical wheel and
touchpad input still need verification in the application. The feature has not been seen by a person.
