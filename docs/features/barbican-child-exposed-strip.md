# Opt-in refresh for the strip a visible child exposes when it moves or shrinks (`host`, mdmail ask 7, 2026-12-04)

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

**The strip.** For a change from `Shown(old)` to `Shown(new)`, start with the old rectangle
minus the new one. Cut out the current rectangles of other shown children, except children
lifted for leaving, and every other child's shown rectangle after placement. A swap therefore
has no exposed strips. With `RevealWithStrips`, where a strip owner's vacated rectangle overlaps
an entering child's destination, the overlap can show stale parent pixels until the entering
child paints, just as with the default order. All rectangles are half-open device px,
`(x0, y0, x1, y1)`, cut to the client area first (`device_rect`, as for the reveal), so a
rectangle partly off the window uncovers only what is inside it, and DPI needs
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
`GdiFlush`. The strip pass lifts the movers whose strips are written and the children already
lifted for leaving. Every other visible child stays excluded, including unregistered children.

**Moving a child after its strip was written.** The host passes `SWP_NOCOPYBITS` for a child
whose plan includes a strip. For a plain native child, Windows repaints the client area
instead of copying its old pixels. An adapter (`SetBounds`) moves its child itself, and the
toolkit's `SetWindowPos` also passes `SWP_NOMOVE | SWP_NOSIZE`. A WebView2 supplies its
content as a separate visual. An adapter that copies old GDI pixels during its own move can
carry the strip into the new rectangle.

## Default and per-child opt-in

Follow-up measurements in mdmail found no benefit from the strip refresh and more flashes
when opening the panel. All children default to the pre-#254 behavior: the host reveals the
new rectangle on a move and leaves the exposed strip to the regular present. It omits
`SWP_NOCOPYBITS`, preserving Windows' normal bit copying.

Set `PresentOrder::RevealWithStrips` with `Cx::set_child_present_order` to refresh exposed
strips before moving a particular child. This works for both plain native children and
children with bounds adapters. A move that leaves no exposed strip uses the normal copy flags.

**Opt-out, with PR #239.** #239 (`PresentOrder::{Reveal, MoveThenPresent}`, per child and per
frame) is on `main`. `Children::plan` builds its `keep` list (the children that are
`MoveThenPresent`, or that asked `keep_child_order_this_frame` for this frame), plans with
`Plan::with_orders(changes, client, &keep)` and omits those children from the strip passes.
A child in `keep` gets no strip, hence no `SWP_NOCOPYBITS`, and keeps exactly the pre-#215 order
(move, then present). Tests cover the standing choice and the one-frame override, including
an override of `RevealWithStrips`.

## Tests

`host::strip`: `subtract` against a pixel set for 3000 seeded random pairs, `exposed` for 4000
seeded random (old, new or none, 0 to 3 others) with disjointness checked, hand cases (grow,
same place, shrink, L-shape, others). `host::children` covers shown-to-shown eligibility, copy
flags for both kinds of child, swaps and overlap with a departing child. `host::tests` uses fake children
to trace draw, plan, reveal, move, present for a move, shrink (twice), grow, move and shrink,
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

The review follow-up ran the strip planning tests on Windows with fake children. They cover
the default and opt-in for both kinds of child, the per-child and per-frame opt-outs, a swap, and a move
overlapping a departure. The follow-up was headless and did not run a real GDI or WebView2 child.
