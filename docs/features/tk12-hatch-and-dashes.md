# Hatch fill and dashed stroke for Purge's TK-12 (2026-12-04)

Roadmap item TK12.

Purge's request TK-12 asks for the diagonal hatch its mockup draws on Footprint tiles, the Weak
band, the legend key and drive bars, and for the dashed frame round its drop target. The painter
had `fill_path` and `stroke_path` (round ends, no dashes) but no pattern fill and no dash. All of
it is new: `Painter::hatch`, `Painter::stroke_path_dashed`, `Painter::frame_dashed`, the type
`gfx::Hatch` and the helper `tokens::hatch_ink`. Nothing existing changed; the one edit to
existing code is that `draw_path` in `gfx/shapes.rs` is `pub(super)` instead of private.

## API

```rust
Hatch::new(ink).alpha(f32).pitch(f32).stroke(f32).rising(bool)   // non_exhaustive
painter.hatch(r: Rect, radius: f32, h: Hatch)
painter.stroke_path_dashed(path: &Path, width, dash, gap, c: Rgb, alpha)
painter.frame_dashed(r: Rect, radius, width, dash, gap, c: Rgb)
tokens::hatch_ink(pal: &Palette, high_contrast: bool, h: Hatch) -> Hatch
```

Defaults: alpha 1, pitch 7, stroke 1.5 (the mockup tile), rising (`/`, the mockup's 135deg).

## Design notes

- **Units.** `pitch` and `stroke` are logical px measured across the stripes, as CSS measures
  `repeating-linear-gradient`, so the mockup's 7/1.5, 6/2 and 5/2 carry over. On the pixel grid
  a 45 degree stripe cut by a row is `sqrt(2)` times wider, so `P = round(pitch * scale *
  sqrt(2))` (at least 2) and `S = round(stroke * scale * sqrt(2))` (1 to `P - 1`). A pixel is
  inked where `(x - origin_x) + (y - origin_y)` (falling: `-`) modulo `P` is under `S`.
- **Slant, not an angle.** The request's `angle: f32` is `rising: bool`. Whole-pixel stripes
  are exact only at 45 degrees and all three uses are 135deg.
- **No base fill.** `hatch` draws only the stripes; draw the tint with `rbox` first.
- **Anchored to the painter's origin, not to the bitmap.** The pattern does not swim when a
  rectangle grows, touching hatches join without a seam, and `Painter::offset` carries the
  stripes along (its contract is that what is drawn moved is pixel for pixel what is drawn in
  place; anchoring on absolute bitmap pixels would break it). A `Picture` or child window with its
  own bitmap starts its own pattern; content scrolled by changing logical coordinates slides
  under a still pattern. The doc on `hatch` says both.
- **Stripes are not antialiased**; the rows go through `span`, so clip and over-chrome fills behave
  as every other fill. Rows in the corner bands multiply by `corner_cover`, as `gradient` does.
- **Dashes are fitted.** `frame_dashed` snaps the rectangle to device pixels, takes the stroke
  width in whole device pixels and insets the centre line by half of it, so the stroke's outer
  edge is the snapped edge of `r` and its edges are sharp. With `L = 2(W + H) - (8 - 2 pi) rad` the
  centre line's length in device px and `p = (dash + gap) * scale`, there are `n = max(1,
  round(L / p))` pairs, each stretched by `L / (n p)`. zeno's dasher already joins the last dash
  of a closed path to the first, so there is no half dash at the start; the fit is for even
  spacing. While a frame is resized the dashes stretch and `n` steps now and then. The corners
  are `focus::rounded_rect`'s cubics, a hair short of arcs, so spacing is even to about a pixel.
- **Dashed in device px.** `stroke_path_dashed` uses `zeno::Stroke` with `scale(false)`, so zeno
  moves the path to device px first and dashes there. Otherwise its rule (a stroke is solid when
  every dash or every gap is under 1 unit) would be applied in logical px, and a dash and gap of
  0.75 would draw solid at scale 2. In device px the rule still holds: a dash and gap both under
  one device px draw solid. A `gap` of zero or less is a solid line on purpose.
- **Butt ends, round corners.** A round end eats the gap.
- **Contrast.** The painter does not know the palette, so `tokens::hatch_ink` carries the rule:
  under `high_contrast` or one of the two high-contrast palettes (identity, as `selected` does)
  the ink is `pal.text` at alpha 1 with pitch, stroke and slant kept; otherwise the hatch is
  returned unchanged.
- **Nonsense in, nothing out.** A pitch, stroke or alpha that is NaN, infinite or not above zero,
  a NaN radius or an empty rectangle draws nothing; the same for a dashed line's width, dash, alpha
  and for a NaN or infinite gap. An alpha above 1 is 1.

## For the applications

TK-11 (`draw_tile`) and TK-21 (the parts bar and its legend) consume `Hatch` and `hatch_ink`;
TK-13's overlay consumes `frame_dashed`. The mockup's looks: tile `Hatch::new(white).alpha(0.27)`
over `rbox_a(black, 0.13)` and a 1 px top line; key `Hatch::new(muted).pitch(6.).stroke(2.)`;
Weak band `Hatch::new(warn).pitch(5.).stroke(2.)`; drop frame `frame_dashed(inset 10, 10, 2, 6, 6,
accent)`.

## Verified

Tests in `gfx/hatch_tests.rs`: the stripe pitch and width along a row at scales 1, 1.25, 1.5 and 2;
the slant; a grown rectangle does not change the pixels they share; two touching hatches equal
one hatch of the union; an offset hatch equals the hatch in place, moved; a clip; the pixels
outside a rounded corner; alpha blending; `hatch_ink` for both high-contrast palettes, the flag
and the plain palettes; a dashed frame's dash count equals the fit and every dash is within 1.5
device px of the fitted length (plus half the stroke for the dash that turns a sharp corner), at 1, 1.5 and 2 and with radius 0 and 10; the stroke stays inside
the rectangle with sharp long edges; gap 0 is solid; a 0.75 dash and gap at scale 2 stay dashed;
dash ends are flat; NaN, infinite, zero and negative numbers and empty rectangles do not panic
and draw nothing. No test reads a font width. The ignored `tk12_hatch_specimen` (in the example
`hatch_specimen`) writes `target/specimen/hatch-{light,dark,hc-light,hc-dark}-{100,150,200}.png`.

Run on 2026-12-04, Windows: `cargo fmt --all --check`, clippy `-D warnings` (workspace and with all features), the catalogue and unsafe scripts all pass; `cargo test --release -p mdshared-ui --features recycle,media-session,notify,a11y,host,term --lib` gave 2685 passed, 0 failed, 93 ignored.

## Not verified

No person has seen the sheets; only the agents that wrote this looked at them. The mockup is HTML
and was not rendered beside them: the looks were copied from its CSS. Linux and macOS run only in
CI. Purge's side (using the API after its pin moves) was not done here.
