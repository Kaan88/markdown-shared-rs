# A child leaving or entering its slot no longer shows the window's old pixels (`host`, Barbican, 2026-12-03)

mdmail reported frame captures in which a WebView2 child, parked under a menu or hidden, left
the window's *old* pixels on screen for one composed frame (13 to 20 ms): a menu closed 1.5 s
earlier, the reader's "No message selected", a whole Files list (665k px) inside the page. The
same showed through a preview as it opened. mdmail hid it with `MailWeb::prime` and
`prime_show`, which write the page's picture under the WebView by hand.

## The cause, as found in the code

- **The order.** `host/run.rs`'s `draw_place_present` ran draw, then `children.apply` (the
  `SetWindowPos` of each changed child, or the adapter's `set_bounds` and `set_visible`), then
  `present`.
- **The clip.** `present` (`host/frame.rs`) goes through softbuffer 0.4.8, whose Windows back
  end holds a DC from `GetDC` and `BitBlt`s each damage rectangle into it. winit creates the
  window with `WS_CLIPCHILDREN` (its `clip_children` defaults to true, and the host does not
  change it), so that DC clips every child out.
- **So** the window's pixels under a shown child are never written while it is there: they stay
  whatever was presented before the child came. When the child leaves, that rectangle reaches
  the window only in the present after the move, and DWM can compose in between. When a child
  enters, the present after the move skips its rectangle altogether, so until a WebView2 draws
  (a frame or more) the old pixels show through it.

Why the order was apply-then-present: with the children clipped out, presenting first cannot
write a leaving child's rectangle either (it is still there), so applying first was the only
order in which the vacated rectangle is written at all. Neither order writes both rectangles
before the move.

## The fix

A frame now runs draw, **plan**, **reveal**, place, present:

- `Children::plan` takes every child's submission and works out the changes (nothing moves).
  `Plan::new` names the rectangles to reveal: a child going from shown to hidden or parked
  reveals its old rectangle and is *lifted* (not kept out of the write); a child coming in from
  hidden, parked or nowhere, or moving, reveals its new rectangle.
- `Children::reveal` writes this frame's bitmap for those rectangles straight into the window,
  through a cache DC from `GetDCEx(parent, NULL, DCX_CACHE)` (no `DCX_CLIPCHILDREN`), with every
  visible direct child of the window that is not lifted taken out of the clip
  (`ExcludeClipRect`), so other children keep their pixels. The pixels go the way softbuffer's
  do: a 32-bit DIB with softbuffer's masks, `BitBlt` `SRCCOPY`, the frosted chrome keyed out as
  the present keys it (`frame::rect_pixels`). Then `GdiFlush`, so the writes are sent before any
  child moves.
- `Children::apply_plan` moves the children as before, and `present` presents the damage as
  before.

What DWM can now compose at any moment of the frame: before the move, the child still covers its
old rectangle (a WebView2's content is its own visual above the window's pixels), and the
rectangle it is about to enter shows this frame's picture. After the move, the vacated rectangle
and the entered one both hold this frame's picture. The reverse artefact (the new frame showing
before the child moves) cannot show old pixels: what the reveal writes is the frame's picture,
which is what the window will show there anyway. A plain GDI child that is leaving has its pixels
overwritten under it a moment before it is hidden or parked; that is the frame it is leaving
for.

**Not changed: a move within the client area.** A child that moves from one shown rectangle to
another reveals only its new rectangle, and keeps its own pixels at the old place. Windows moves
a child by copying its pixels from the old place to the new one (unless `SWP_NOCOPYBITS`, which
an adapter's own `set_bounds` does not pass either), so writing the window's picture over the old
place first would copy that picture into the child and leave it there. The part a moving child
uncovers is written by the present after the move, as before. mdmail's reports are all shown to
parked or hidden and back.

**When no placement changes**, `plan` returns an empty plan (no allocation), the reveal is not
called, and the frame is draw, place, present exactly as before. Linux and macOS: no child can
register there, so every plan is empty; `NativeChild::reveal` is a stub that writes nothing. No
public signature changed; there is no new option.

mdmail can check it with its harness: on a build pinned to this commit, with
`MDMAIL_FLICKER_NO_PRIME=1`, run `python tools/flicker/flicker.py EXE OUT park-repeat files`
(branch `v32-flicker`). Before, the Files case flashed the list (306k px light, 665k px dark)
and the reader body menu showed old pixels in up to 3 of 6 park trials; after, neither should
appear with the prime off. Then `MailWeb::prime` and `prime_show` can go.

## Tests

Headless (`host::`): the plan for each kind of change (leaving reveals the old rectangle and
lifts the child; entering reveals the new one; a move reveals only the new one and lifts
nothing; parked and hidden changes reveal nothing; rectangles are cut to the client area and
dropped when wholly outside, `i32` extremes included); 200 pseudo-random four-child frames
against a plain restatement of the rule; the order draw, plan, reveal, place, present for a
frame with an entering child, and draw, plan, place, present with no reveal for frames with no
change or changes that show nothing; `rect_pixels` equal to what `copy_rect` and `key_out` put
in the window's buffer, with and without a frost key, cut and empty cases.

The Windows example `child_windows` now checks the order on a real window: when B is hidden
under the scrim, its adapter's `set_visible(false)` (called inside the move, before the present)
reads the window's own pixel a quarter into B's slot (clear of its caption) with an unclipped
DC, and the example asserts that it is already the scrim frame's pixel there. Run with the
reveal switched off by hand, the same check failed: the window still held the button's own face
(`f0f0f0`) where the scrim frame has `adadad`.

## What was run

On Windows 11 with Rust 1.100.0 (CI uses 1.99.1), in this order and all passing: `cargo fmt
--all --check`; `check-catalogue.sh`; `check-unsafe.sh`; release Clippy `-D warnings` for
`mdshared-ui` with `host`, with `recycle,media-session,notify,a11y,host,term`, and with default
features; `cargo test --release -p mdshared-ui --features host host::` (113 passed); the combined
features command (`recycle -- media_session notify a11y host:: termview`, 235 passed, 5
ignored); the `host,a11y` example for two seconds; the `child_windows` example (all its checks,
the new one included); `cargo test --release -p mdshared-ui --features host --example
webview_child` (2 passed).

Not run or not verified: the whole-workspace commands, the preview server and `mdshared-app`
checks (nothing there changed); a WebView2 child through mdmail's harness (the captures above
are mdmail's to repeat); a frame capture of what DWM composes, so that the reveal and the move
land in the same composed frame is reasoned (the reveal is flushed with `GdiFlush` before any
`SetWindowPos`), not measured; other scales and several monitors. Linux and macOS: a Linux
type-check from Windows stopped at `yeslogic-fontconfig-sys`'s build script, so they are left to
CI (compiled there, not run; no child can register on them). Not seen by a person.

## Opting out: a child the application primes itself (mdmail, 2026-12-04)

mdmail primes its reader WebView2 itself: it paints the page's picture under the WebView before
showing or moving it. For that child the reveal is a second write of the same pixels, and the
present order of before this change was the better one. mdmail measured it with its flicker
recorder: drag-resizing the assistant panel beside a visible reader flashed 4 of 44 frames on
toolkit `d9b4e7c` (with the reveal) against 1 or 2 of 44 on `3d1bae2` (before). Opening and
closing the panel were fine on both. The choice made (mdmail's option b) is an opt-out, per
child and per frame, with the default unchanged.

**API.** `child_window::PresentOrder` (`#[non_exhaustive]`, default `Reveal`):

- `Reveal`: the order above, draw, plan, reveal, place, present. What every child gets unless
  told otherwise. On a move within the client area it reveals the new rectangle.
- `MoveThenPresent`: the order before the reveal, draw, place, present, for this child.
- `RevealWithStrips`: the usual reveal plus the exposed strips of the old rectangle when a
  child moves or shrinks. Any child can opt in. See [the strip feature](barbican-child-exposed-strip.md).

`Cx::set_child_present_order(child, order)` is the standing choice of one child (any time; an
unknown id is `UnknownChild`). `Cx::keep_child_order_this_frame(child)` asks for
`MoveThenPresent` for the frame being drawn only (call it in `App::draw`, like `place_child`;
outside a draw it is `NotDrawing`), and the next frame is back to the child's own setting unless
it is called again. A request in a frame where the child does not move is spent with that frame.

**What changes, per child.** For a child that takes `MoveThenPresent`, `Plan` adds nothing to
`reveal.rects` and does not lift it: its placement change is in the plan and `apply_plan` moves
it in registration order, as always. So in a frame where it is the only child that changes the
calls are exactly draw, plan, place, present (the reveal is not called, and the present report's
`reveal_ok` is `None`). Children that do not opt out keep the reveal: in a frame with one of each,
the reveal covers only the other child's rectangles, then both move, then the present. A
revealed rectangle still leaves an opted-out child's own pixels alone (it is not lifted, so it
stays out of the reveal's clip).

If an opted-out child leaves and a reveal-enabled child enters its slot in the same frame,
the leaving child still clips out that slot during the reveal. The entering child can briefly
show stale parent pixels through it until it paints.

The reveal can get the parent DC through a later registered child if an earlier child's handle
has been destroyed. If Windows fails to map or exclude a kept child's rectangle, the host skips
that reveal pass and reports `reveal_ok: Some(false)`.

**When to use it.** Only for a child whose content is already on screen, or painted under it by
the application, before the host moves or shows it, and only where a measurement shows the
reveal costing something, as mdmail's did. For the drag-resize case mdmail calls
`cx.keep_child_order_this_frame(reader)` in each `draw` while the panel's splitter is being
dragged, and leaves the default for opening and closing the panel, where the reveal helps. An
app that does not call either gets the behaviour of #215 unchanged; no signature changed.

**Tests** (`host::`): the default order draw, plan, reveal, move, present; an opted-out child's
draw, plan, move, present for entering, leaving and moving; one frame's override followed by a
default frame; one opted-out child and one not in one frame (one reveal, for the other only,
both moves in order); the frame report's `reveal_ok` `None` when every changing child opted out
and `Some(true)` otherwise, a failed present still reported failed; and `Children::plan` with two
placeholder children for the standing choice, the one-frame request being spent, and an unknown
id.

**What was run** (Windows 11): `cargo fmt --all --check`; release Clippy `-D warnings` for the
workspace, with `recycle,media-session,notify,a11y,host,term` and with `host`; `cargo test
--release -p mdshared-ui --features host host::`; the combined-features test command (336 passed, 5 ignored); `check-catalogue.sh`;
`check-unsafe.sh`; the `child_windows` example (its checks run with the default order, which this change leaves alone).

**Not run or not verified:** a real WebView2 child, mdmail's flicker recorder or any frame
capture, so that the opt-out brings the drag-resize back to 1 or 2 of 44 is mdmail's to confirm
after moving its pin; the example does not exercise the opt-out; the Linux and macOS builds
(compiled by CI only, no child can register there); the whole-workspace tests, the preview
server and `mdshared-app` checks (nothing outside `host` changed). `host::` ran 177 tests.

The review follow-up ran on Windows with fake child handles and a windowless memory DC. It
covered a stale registration followed by a usable one, a valid zero translation, a failed
translation, and a failed clip exclusion. The follow-up did not run with a real child window.
