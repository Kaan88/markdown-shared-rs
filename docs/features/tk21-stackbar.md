# A stacked bar and its legend for Purge's TK-21 (2026-12-04)

Roadmap item TK21.

Purge's request TK-21 asks for one bar split into proportional parts (a scan by evidence band, a
drive by category) and the legend under it. Nothing like it existed: `slider::draw_progress` has
one fill, and Purge drew its own `Ui::parts_bar` with a pill per part. All of it is new, in
`controls::stackbar`, plus `a11y::image`. No existing signature, field or drawing changed, and
`gfx.rs` was not touched.

## API

```rust
Part::new(weight, fill, label, value)      // non_exhaustive; .hatched()
StackLook::default().high_contrast(b).track(rgb).whole(total)   // non_exhaustive
stackbar::bar_rects(r, &parts, scale) -> Vec<Option<Rect>>
stackbar::bar_rects_with(r, &parts, scale, whole: Option<f32>)
stackbar::draw(p, pal, r, &parts, high_contrast)
stackbar::draw_with(p, pal, r, &parts, &StackLook)
stackbar::legend(p, area, caption, &parts) -> Legend { caption, items, height }
stackbar::draw_legend(p, pal, &legend, caption, &parts, high_contrast)
stackbar::describe(caption, &parts) -> String
a11y::image(label, author, r) -> Node       // feature a11y
```

Constants: `GAP` 2, `MIN_PART` 3, `MARKER` 8, `MARKER_GAP` 6, `LABEL_GAP` 4, `LEGEND_TEXT` 12,
`LEGEND_LINE` 16, `LEGEND_GAP_X` 16, `LEGEND_GAP_Y` 4 (the mockup's CSS).

## Design notes

- **Layout is `layout::Flex`**: `Flex::row().gap(GAP).snap(1/scale)` with `Item::flex(weight).min(MIN_PART)`.
  Edges are device pixels, so the parts and gaps tile the bar. Weights are divided by the largest
  first, so weights near `f32::MAX` keep their proportions. A weight that is NaN, infinite or not
  above zero is not live: `None` in `bar_rects`, no extra gap, but it keeps its legend item and its
  place in `describe`.
- **Round ends without arithmetic.** Each part is the bar's own pill (`rbox(r, r.h / 2)`, or the
  hatch) drawn under a clip to the part's rectangle. The outer ends are therefore round, the inner
  edges square, and a bar whose last part stops short (see `whole`) has a square end there. gfx
  needed no change.
- **The track is the caller's.** Purge's answer (`TOOLKIT_ANSWERS.md`, TK-21 Q1, final): the three
  places the track shows (the 2 DIP gaps, between the Weak stripes, the unfilled rest of the
  History storage bar) are part of the approved look and use `pal.hover`, which is lighter than
  the quiet track in Light and darker in Dark. `StackLook::track` is that knob, `None` is
  `mix(line, text, 0.18)` as `slider::draw_progress`. Purge passes `Some(pal.hover)`. The track is
  redundant with text, not information-free: the storage bar's rest stands for free capacity, and
  the same fact is in the legend and `describe`. `draw_progress` is unchanged; the mockup's
  `.prog` also uses `--hover`, so that mismatch is a separate item.
- **`whole`.** The storage bar's parts are 22% and 4% of 10 GB: `StackLook::whole(total)` makes the
  parts take `sum / total` of the length and leaves the rest bare track. Without it, or when the
  parts add up to more, they fill the bar.
- **Least width.** A live part is at least `MIN_PART` (3 DIP) wide; the room comes from the others
  by the layout's rule, so the last part still ends at the bar's end (to within a device pixel at a
  fractional scale: the snapped edge). Eight live parts fit in 40 DIP (8 x 3 + 7 x 2 = 38); with
  more, the last parts are cut off by the bar's end, with zero width at worst.
- **Hatch.** A hatched part draws `Painter::hatch` over the track, pitch 5, stroke 2, rising, in
  its `fill`: the mockup's Weak band. No base fill, so the track shows between the stripes.
- **High contrast** (the flag, or either high-contrast palette by identity): the track is `pal.page`
  (Canvas), as the final answer says; every part gets a one device pixel `pal.text` edge (the
  clipped outline of the bar plus a column on each inner square edge); a hatched part's stripes are
  `pal.text` (`tokens::hatch_ink`); legend markers are `pal.text`, a solid dot or an open one for
  hatched. The parts are told apart by edge and pattern, not by colour. When `whole` is more than
  the parts add up to, the whole bar's pill also gets a one device pixel `pal.text` outline, so the
  bare remainder has a visible extent (the owner's call, which Purge may veto; the outline is the
  bar's edge, so "edges mark the parts" still holds). Outside high contrast, and when `whole` does
  not exceed the parts, nothing changes.
- **Legend.** `Flex` wrapping row; each part item is fixed at its natural width, shrinkable down to
  marker plus value, so a long label is elided (`Painter::elide`) and the value never is. The
  caption is the first item. The layout snaps an item to device pixels, which can be a pixel under
  the measured text, so a text is shortened only when it is more than a logical pixel over.
- **`describe`**: "Caption: Label value, Label value", values as given, zero parts included.

## For Purge

```rust
let parts = [Part::new(60.0, ok, "Safe", "6 GB"), /* ... */ Part::new(10.0, warn, "Weak", "1 GB").hatched(), /* ... */];
let look = StackLook::default().high_contrast(hc).track(pal.hover);
stackbar::draw_with(&mut p, pal, bar, &parts, &look);
let lg = stackbar::legend(&mut p, area, Some("Whole scan"), &parts);
stackbar::draw_legend(&mut p, pal, &lg, Some("Whole scan"), &parts, hc);
// a11y: a11y::image(&stackbar::describe(Some("Whole scan"), &parts), "ScanBar", bar)
```

## Departures from the brief

- `draw_with`, `StackLook` and `bar_rects_with` are added because Purge's final answer needs the
  hover track now and the bar for a share of a whole; `draw` keeps the brief's signature.
- Under high contrast the track is `pal.page` and a caller's track is ignored, per the final answer.
  The storage bar's bare rest is enclosed by the outline described above (added on the owner's
  decision after the first version, which left it with no visible extent).
- The brief's "centre pixel equals its fill exactly" holds for parts inside the bar; for a part in a
  round end (3 DIP wide) the pixel is within 12 per channel, because the curve blends it.
- The legend's `area` height is ignored (only x, y and width matter), so a caller can pass 0.

## Verified

Tests in `controls/stackbar_tests.rs` (28, plus the ignored sheet) and one in `a11y_tests.rs`:
zero weight is `None` and draws as if absent, still in the legend and name; every live part at
least 1 device pixel and at least `MIN_PART`, first at `r.x`, last at the end, neighbours a gap
apart, the colour at each part's centre, widths against a plain proportional computation, at scales
1, 1.25, 1.5 and widths 40.5 to 320; more parts than fit; NaN, infinite, negative, `f32::MAX`
weights and a NaN or zero scale; empty input and a rectangle that is not sane; round outer ends and
square inner edges; the track (default, own, high contrast, both palettes by identity); `whole`;
the hatch; edges and stripes under high contrast on four palettes at three scales; the legend wrap
at three scales, a long item alone on its line, height, caption, open and solid markers,
a mismatched legend; `describe`; 300 random bars tiled without overlap. No test depends on glyph
widths. The sheet (`stackbar_sheet`) wrote light, dark, hc-light and hc-dark at 100 and 150 % and
the images were read.

Not run: Linux and macOS (not type-checked here); the example `controls_specimen` was not changed.
Not compared with Purge's mockup in a browser. **Not seen by a person.**
