# A tooltip with a shortcut beside its anchor (`mdshared-ui::overlay`)

mdmail's rail is a vertical icon strip at the window's edge, and its tooltips ("Archive  E")
must sit to the right of the icon, or to the left of it on a right-hand rail. `tip_shortcut`
only went under or over its anchor. Now:

```rust
let tip = Bubble::tip_shortcut_beside(p, "Archive", "E", icon, win_w, win_h, Side::Right, 6.0);
tip.draw_presence(p, pal, t); // or tip.draw(p, pal)
```

## Behaviour

- It returns the same `ShortcutTip` as `tip_shortcut`: the same card, shadow, 26 px height,
  label and greyed shortcut, the same width rule and the same cutting of a long label.
- The placement is not new code. It is `overlay::beside` (the geometry of `Bubble::tip_beside`
  and of a submenu): on `side` of the anchor, `gap` px away, centred on it along the other axis;
  on the opposite side where it does not fit (the last icon of a rail on the window's right edge
  flips to the left); on the side with more room, over the anchor, where it fits on neither;
  slid to stay 8 px inside the window, so near the top or foot it is not centred.
- Edges are at whole logical px. A NaN, infinite or negative gap is none. Unusable geometry
  gives an empty tip that draws nothing, as `tip_shortcut` does.
- `Side::Above` and `Side::Below` work too, with the `gap` given.
- An empty shortcut gives the label alone, without the 12 px gap.

## Default unchanged

`tip_shortcut` keeps its signature and its arithmetic. Its width, rectangle and text-fitting
code moved into two private helpers (`sane`, `compose`) that it and the new function share; the
statements are the same, and the old tests of `tip_shortcut` (pixel equality with `Bubble::tip`
for an empty shortcut, placement against the plain tip, long labels, nonsense input) pass
unchanged. `Side` and `Kind` have no new variants; nothing public changed.

## API added

- `overlay::Bubble::tip_shortcut_beside(p, label, shortcut, anchor, win_w, win_h, side, gap) -> ShortcutTip`

## Verified

Tests in `overlay/shortcut_tests.rs` (default placement; right; left; flip at both edges;
sliding at top and foot; fits on neither side; long label; empty shortcut and ink inside the
bounds, both palettes; muted shortcut ink right of the label; nonsense input; above and below)
and the ignored specimen `tip_shortcut_beside_specimen`, which writes
`target/specimen/tip-shortcut-beside-{light,dark}[-150].png`. Run on Windows only. Pictures were
looked at by the agent that wrote this, not seen by a person. Linux and macOS were not run.
