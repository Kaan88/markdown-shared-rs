# The strip a visible child exposes when it moves or shrinks is refreshed first (`host`, mdmail ask 7, 2026-12-04)

mdmail's follow-up to #215 (`barbican-child-present-order.md`): when a VISIBLE child (the reader's
WebView2) goes from one shown rectangle to another that does not cover all of it (the assistant
panel opens or resizes beside it), the strip of its old rectangle that becomes exposed showed the
window's old pixels for one composed frame. mdmail's recorder on d9b4e7c without priming:
assistant opening 1/22 flashes, assistant resize 4/44, splitter drags and sidebar fold 0/12.

## Design

**Why #215 left it.** A child moving between two shown rectangles reveals only its *new*
rectangle. Its old one is still under the child, `Children::reveal` keeps every visible child out
of its clip (`ExcludeClipRect`), and Windows moves a native child by copying its pixels, so
writing the window's picture under it would copy that picture into the child.

**The strip.** For a change from `Shown(old)` to `Shown(new)` with `old != new`:
`strip = clip(old) - clip(new) - { clip(r) : r is another child's shown rectangle now }`. All are
device px, `(x0, y0, x1, y1)` half open, cut to the client area first (`device_rect`, as for the
reveal), so a rectangle partly off the window uncovers only what is inside it, and DPI needs
nothing more: the placement is already resolved at the window's scale (logical 10..50 at 1.5 is
device 15..75) before any rectangle is taken. The result is a handful of disjoint rectangles
(`host/strip.rs`: `subtract` gives up to four, `subtract_all`, `exposed`; pure functions, tested
against a brute-force pixel set). Grow gives nothing (new covers old). Hidden or parked children
occupy nothing. A change that is not shown-to-shown (entering, leaving, parked) is #215's and is
unchanged, as is a move's new-rectangle reveal.

**Where in the frame.** draw, plan, reveal, move, present, as #215. The strips go in the same
reveal step, after the #215 rectangles, so they are on screen (`GdiFlush`ed) before any child
moves: DWM can compose, before the move, the child over its old place and this frame's picture
under the part about to be exposed; after it, the picture everywhere.

**What pixels.** The frame's bitmap, already drawn (the parent has drawn what belongs under the
old slot this frame), through `frame::rect_pixels` with the frost key, as the #215 reveal does.

**The Windows calls.** The #215 mechanism, unchanged and a second time: `GetDCEx(parent, NULL,
DCX_CACHE)`, `ExcludeClipRect` for every visible direct child, `BitBlt` `SRCCOPY` from a DIB,
`GdiFlush`. The one difference is whom the clip lifts: for the strip write the *mover* is lifted
out (the strip is under it), every other visible child (registered or not) stays excluded, which
backs up the rectangle arithmetic. No new `unsafe`; no file added to `unsafe-allowed.txt`.

**Moving a native child after its strip was written.** The strip is part of the old pixels
Windows would copy to the new place, so for a child whose strip was written `apply` passes
`SWP_NOCOPYBITS` (its client area repaints as it would after any resize). An adapter child
(`SetBounds`) is moved by the adapter and `SetWindowPos` there passes `SWP_NOMOVE | SWP_NOSIZE`,
so nothing is copied by the toolkit; a WebView2's content is its own visual, not the window's
bits. An adapter whose window keeps its own GDI bits and copies them on `set_bounds` would show
the strip's pixels where they land; use the opt-out below for such a child.

## Behaviour change and opt-out

For an application with visible children that move or shrink, this changes *when* pixels appear:
the exposed strip shows this frame's picture before the child moves instead of one frame after.
That is a fix of a one-frame stale strip. An application without such a child, or one whose
children never go from shown to a different shown rectangle, sees no difference: such frames plan
no strip, reveal nothing extra and allocate nothing extra. Native children moved after a strip
get `SWP_NOCOPYBITS`.

**Opt-out, with PR #239.** #239 (`PresentOrder::{Reveal, MoveThenPresent}`, per child and per
frame) is not on `main` yet. This change is built on `main`, so it has no opt-out of its own:
`Children::plan` calls `plan.add_strips(&moves, &occupied, client, skip)` with `skip` empty. When
#239 merges, `skip` is its `keep` list (the children that are `MoveThenPresent` or have the
one-frame request), one line in `Children::plan`: a child in `skip` gets no strip, hence no
`SWP_NOCOPYBITS`, and keeps exactly the pre-#215 order (move, then present). Other children keep
the default. Tests for the skip list exist here (`a_child_in_the_skip_list_gets_no_strip...`).
`NativeChild::fake` is added with the same text and place as in #239, and the test helpers are named so they do not collide (`placements_for_test`, `with_fakes`). Merging #239 by hand was tried on a scratch branch: the conflicts were `Children::plan` (use `Plan::with_orders(changes, client, &keep)` and pass `&keep` to `add_strips`), the two sets of appended tests, `with_fakes` needing `order` and `keep_once` in its `Child`, and the CATALOGUE row; the merged tree passed `host::` (194 tests).

## Tests

`host::strip`: `subtract` against a pixel set for 3000 seeded random pairs, `exposed` for 4000
seeded random (old, new or none, 0 to 3 others) with disjointness checked, hand cases (grow,
same place, shrink, L-shape, others). `host::children`: `add_strips` only for shown-to-shown,
skip list. `host::tests` (the order draw, plan, reveal, move, present with the real
`Children::plan` on fake children): move, shrink (twice), grow (no strip), move and shrink,
two children (one under the other, and both shrinking), one hidden, one hidden in the same frame,
partly off the window, wholly off (becomes parked, #215's reveal), entering from off the window,
DPI 1.5, and no change (no reveal).

## What was run

Windows 11, Rust 1.100.0: `cargo fmt --all --check`; release Clippy `-D warnings` for the
workspace, for `mdshared-ui` with `recycle,media-session,notify,a11y,host,term` and with `host`;
`cargo test --release -p mdshared-ui --features host host::` (183 passed); the combined features
test command (345 passed, 5 ignored); the `host,a11y` example for two seconds; the `child_windows`
example (its checks pass; it has no check of the strip itself); `check-catalogue.sh`,
`check-unsafe.sh`.

Not run or not verified: mdmail's flicker recorder and a real WebView2 (that the flash goes away
is reasoned, not measured); a composed-frame capture; a native GDI child's look after
`SWP_NOCOPYBITS` on screen; scales other than 1.5 in tests and several monitors; the workspace
test command, the preview server and `mdshared-app` checks (nothing there changed); Linux and
macOS (no child can register; the stub `apply` takes the new flag and ignores it; CI compiles it).
Not seen by a person.
