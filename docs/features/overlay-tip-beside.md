# A tooltip beside its anchor (`mdshared-ui::overlay`)

A sidebar folded to a 48 px rail of icons wants each icon's tooltip to its right, level with
the icon: the usual place under the icon covers the next icon. An application placed these by
hand. Now:

```rust
let tip = Bubble::tip_beside(p, "Inbox", icon_rect, window_rect, 340.0, Side::Right, 6.0);
tip.draw_presence(p, pal, t);
```

## Which type

The tooltip is a `WrappedTip`, the type `Bubble::tip_wrapped` already returns, and not a bare
`Bubble`. A `WrappedTip` stays inside the area with the 8 px margin, wraps a long text, gives an
empty tip for geometry that is not numbers, and draws one line with exactly `Bubble::tip`'s
frame and text. A bare `Bubble` from `Bubble::tip` does none of the first three. Timing is
still `tooltip::Tooltip`, whose `Over::anchor` is the rectangle to pass.

## API added

- `overlay::Side::{Right, Left, Above, Below}` (default `Right`) and `Side::opposite()`.
- `overlay::beside(size: (f32, f32), anchor: Rect, area: Rect, side: Side, gap: f32,
  margin: f32) -> Beside`, the geometry alone, and `overlay::Beside { rect: Rect, side: Side }`.
  It places any bubble (a card, a popover), not only a tooltip. The rectangle's edges are not
  rounded.
- `Bubble::tip_beside(p, text, anchor: Rect, area: Rect, max_width: f32, side: Side,
  gap: f32) -> WrappedTip`. It takes an area rectangle where `tip_wrapped` takes a window's
  width and height, so a tip can be kept to a part of the window.

## The rules

The bubble goes on the asked side, `gap` px from the anchor, its centre level with the
anchor's centre along the other axis. Where it would leave the area there, it goes to the
opposite side. Where it fits on neither, it goes to the side with more room and is pushed
inside the area, over the anchor. Along the other axis it slides as far as it takes to stay
inside. A bubble larger than the area's room is cut to it. An anchor partly or wholly outside
the area still gets a bubble inside it.

## No third placer

The geometry is the submenu's. `submenu::beside_with` now calls a crate-private
`submenu::beside_at(w, h, item, area, leftward, gap, top)`, which is its old body with the two
numbers a look gave it (`look.gap`, and `item.y - look.pad` for the top edge) passed as
arguments. `overlay::beside` calls the same function with a top edge that centres the bubble,
and for above and below it calls it with the two axes of every rectangle exchanged. The
submenu's fixed 4 px margin is turned into the caller's margin by growing or shrinking the area
passed in. `Bubble::tip_wrapped`'s text layout moved into a private function that
`tip_beside` shares; `tip_wrapped` places its result as before.

Not done, on purpose: no tail pointing at the anchor, no alignment to an anchor's edge, and no
trying the two other sides when neither the asked side nor its opposite has room.

## Nonsense

For `beside`: a size that is NaN or negative is none, and an infinite one is the room; a gap or
margin that is NaN, infinite or negative is none; an anchor of a negative size is a point; an
anchor or area that is not of numbers, an area of a negative size, and an area with no room
inside its margins give an empty rectangle at the origin. For `tip_beside`: those, a width
limit that is not a number or too small for a tip, and an area beyond `layout::MAX_LENGTH`
give an empty tip that draws nothing and has empty bounds.

## What was run and what was not

Sixteen tests in `overlay/side_tests.rs`, one of them an ignored specimen. The geometry:
each side, each flip, the slides at the four edges, room on neither side, anchors partly and
wholly outside, bubbles larger than the area, nonsense in every argument, 4,000 pseudo-random
anchors and sizes on all four sides against the rules written out a second, plain way, and
above and below against right and left with the axes exchanged. The tooltip: its place beside a
rail icon, the flip at the window's right edge, one line drawn pixel for pixel as `Bubble::tip`
draws it (light, dark and both high-contrast palettes, scale 1 and 1.5, all four sides), whole
pixel edges inside the margin for 200 random anchors in an area off the origin, wrapped text,
and nonsense. The existing `submenu` and `overlay::tip` tests pass unchanged, which is the
check that `beside_with` and `tip_wrapped` behave as before.

`cargo test -p mdshared-ui tip_beside_specimen -- --ignored` writes `tip-beside-{light,dark}`
at scale 1 and 1.5 under `target/specimen/`. The agent that wrote this looked at the light
sheet at scale 1; no person has seen it. The tests were run on Windows. CI ran their first
version on Linux and macOS: on macOS the pixel comparison failed, because it laid the tip out at
scale 1 and drew it at 1.5, and the system font spaces its letters by size. Both sides are now
laid out at the drawing's scale; this version has not been run on Linux or macOS. No application uses it yet.
