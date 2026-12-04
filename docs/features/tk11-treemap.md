# A treemap for Purge's TK-11 (2026-12-04)

Roadmap item TK11.

Purge's Footprint view shows each program as a tile whose area is the space it takes. Nothing in
the toolkit laid out weighted rectangles, so this adds the module `treemap` (layout, hit test,
keys, one tile's drawing) and `a11y::tile_list` (the screen-reader list). It is all new; no
existing signature or drawing changed. The edits to existing files are `pub mod treemap;` in
`lib.rs`, a `mod`/`pub use` pair in `a11y.rs`, and the docs. It came as one change, not the two
(model, then drawing) the brief proposed, because TK-12's hatch had already merged.

## API

```rust
layout(area: Rect, items: &[(usize, f64)], opts: &Options) -> Vec<Tile>
Options::new().layout(Layout).gap(f32).group_below(f32).snap(f32)     // non_exhaustive, private fields
Layout::{Squarified (default), Balanced { flip: f32 }}                 // non_exhaustive
Tile { rect, key: Option<usize>, weight, members: Vec<usize>, share_w, share_h }   // non_exhaustive
tile_at(&tiles, x, y) -> Option<usize>
nav(&tiles, cursor: Option<usize>, Nav) -> Option<usize>               // Nav: Left Right Up Down Home End Next Prev
position(&tiles, key: Option<usize>) -> Option<usize>
ink_on(pal, &grounds) -> Rgb          REST_KEY = usize::MAX
tile_fill(pal, colour) -> Rgb
draw_tile(p, pal, &tile, &TileLook) -> bool                            // whether the label was drawn
TileLook::new(fill).hatch(share).label(&str).value(&str).hover(b).selected(b)
         .high_contrast(b).radius(f32).min_label_share(f32)           // non_exhaustive
a11y::tile_list(tree, label, author, area, rows) -> NodeId             // TileRow::new(key, label).author .value .description .bounds .selected
```

## How Purge uses it

```rust
let opts = Options::new().layout(Layout::Balanced { flip: 1.7 }).gap(3.0)
    .group_below(0.01).snap(1.0 / scale);
let tiles = layout(map.inset(1.5), &programs_by_size, &opts);     // tiles 3 apart, 1.5 from the edge
for t in &tiles { draw_tile(p, pal, t, &TileLook::new(tile_fill(pal, colour)).hatch(leftovers_share)
    .label(name).value(size).selected(selected == key(t)).min_label_share(0.09)); }
// then focus::draw_ring(p, pal, tiles[cursor].rect, 5.0) for the tile with the keyboard
```

The selection is Purge's key; `position(&tiles, selected)` gives the cursor for `nav`. Under high
contrast Purge passes `.high_contrast(cx.high_contrast())`, and the two contrast palettes count by
themselves. A pressed tile is cleared on `Event::PressLost`.

## Design notes

- **Order.** Weight descending, ties in input order (a stable sort that never sees geometry), the
  Rest tile last whatever its weight. Both layouts run over the sorted real tiles followed by
  Rest; nothing is sorted again. Keyboard and accessibility order is this order, not the screen's.
- **Weights.** Zero, negative, NaN and infinite weights are dropped. The rest are divided by the
  largest before any arithmetic, so 1e308 does not overflow and 1e-300 does not vanish.
- **Squarified** is Bruls, Huizing and van Wijk. **Balanced** is Purge's mockup split, replicated
  step for step including the strict `<` of the greedy loop, and tested against a copy of the
  mockup's `divide` in percent units on 26 real sizes in four area shapes. The flip test
  `w * flip >= h` runs on shares of the whole area's width and height, so the first cut is
  side by side in any window. A `flip` that is NaN, negative or infinite is 1.7. The split uses an
  explicit stack: weights that halve each time make a tree as deep as the list.
- **Edges.** Each cut is computed once and shared by the two tiles it separates, and the outer
  edges are the area's own, so the exact tiles tile the area with nothing between. Inner edges are
  snapped once to `snap` (`1 / scale`), so neighbours share an edge. The gap is cut out of the
  tiles at inner edges only: the earlier tile ends `floor_step(g/2)` before the edge and the later
  starts `g - floor_step(g/2)` after it, with `g` snapped and at least one step when above zero
  (the ratio is taken in `f32`, as the caller's numbers are: 1 px at 1/1.5 is exactly 1.5 steps).
  A tile the gap or snap squeezes out gets a zero rectangle inside the area; it is never hit and
  the keyboard and list still reach it by size order. The same holds for an empty or nonsense
  area (NaN place or size, negative size): every tile stays, all empty.
- **Rest.** An item under `group_below` of the total goes in; the tile forms only for two or more
  (one small item keeps its tile). `members` lists the keys, largest first.
- **`share_w` / `share_h`** are the tile's exact size as a share of the area, kept so that
  Purge's rule (no label under 9% of the area in either direction, `w<9||h<9` in the mockup's
  percent units) can sit beside the font-fit check as `min_label_share(0.09)`.
- **Arrow keys.** Candidates are tiles with room lying wholly beyond the cursor tile's edge (a
  quarter pixel of slack). Ranking: a tile that overlaps the cursor tile on the other axis first,
  then the nearest edge, then the larger overlap, then the nearer centre, then size order. No
  candidate: stay. The brief ranked overlap first; on 500 random weights that jumped over thin
  neighbours and left tiles that no arrow reached, so the nearest edge now comes first. Reachability
  from the first tile is tested on the programs, 500 random weights, 1000x40 and 40x1000 strips,
  64 equal tiles, and 120 random layouts in both layouts, with gaps and snapping. It is a test,
  not a proof.
- **Drawing.** `rbox(fill)`; the band (height `hatch * h`, whole device pixels, from the tile's
  bottom): the fill darkened 13%, TK-12's stripes in white at 0.27, a one-pixel line at 0.53,
  all clipped to the tile's rounded shape; then the hover ring (one device pixel) or the selected
  ring (2 logical px, so 3 device px at 150%), both in the ink; then the name (12 px semibold,
  7 px down, 9 px in, elided with `Painter::elide`) and the value (12 px, a line below). The name
  needs a tile 30 px high and more than an ellipsis of width; the value needs 46 px and must fit
  whole. Under high contrast the fill is the palette's `page` with a one-pixel `text` outline,
  stripes in `text` through `hatch_ink`, ink `text`, a plate of the page colour behind the name
  and value wherever they reach into the hatched band (the line's height plus 2 px of padding
  round the text's width, over the stripes and under the text, so the stripes still show beside
  it and the text has the page under it at 7:1 or more), and the selected ring is the palette's accent
  (the system's Highlight).
- **Fill and ink (Purge's answers).** `tile_fill` is the colour mixed 78% with the palette's
  `pane`. The ink is `ink_on`: white first (the mockup's), then the palette's `text`, `page`,
  black, the first that reaches 4.5:1 on every ground (the fill, the fill under the band's tint,
  and under tint plus stripe). `draw_tile` uses the solid grounds alone when no one colour
  reaches 4.5 on all three. The mockup's text shadow is not drawn: the contrast rule is what
  keeps the text legible, and the painter has no blur.
- **Dark ink in the light theme is a deliberate departure from the mockup** (owner's decision,
  2026-12-04): where white falls below 4.5:1 the ink is dark, and the fills stay as they are.
- **Contrast in practice.** Over the mockup's ten colours, white on the 78% mix reaches 4.5 on
  the fill in the dark palette (5.9 to 12) but not in the light one (3.2 to 3.9 for nine of the ten),
  so most light-theme tiles get dark ink, unlike the mockup's white. No single ink does better than 4.23 on the darkened band of the
  lightest fills or 3.78 on the stripes of the dark tiles; the test asks 4.5 on the fill, 4.2
  on the tint and 3.5 on the stripes and says why.

## Deliberately not here

No animation. No press state. No stored selection or hover. No nested treemap. No layout of zero
or unknown sizes. No focus ring (it lies outside the tile; the caller draws `focus::draw_ring`).
No text shadow. No `min_label` in `Options` (label fit is decided when drawing, with the real
font).

## Departures from the brief and Purge's answers

- One change instead of two PRs (TK-12 is on main).
- `Layout::Balanced { flip }` beside the default squarified layout (Purge's final answer).
- White ink first, not `pal.text` first, and the 78% fill (Purge's final answer); the footer
  legend is Purge's, and Rest replaces the mockup's under-1-MB exclusion.
- `Tile` has `share_w` and `share_h`, and `TileLook` has `min_label_share`, for the 9% rule.
- The selected ring is 2 logical px (3 device px at 150%), not 2 device px, to match the mockup's
  2 px outline; it is the ink colour, not the accent, so it reads on every fill (the mockup's
  accent ring is not tested for contrast on ten fills). High contrast uses the accent.
- Arrow ranking as above.
- `ink_on` ranks white, `text`, `page`, black; the brief had `text`, `page`, black or white.
- `a11y::tile_list` lives in `a11y_treemap.rs` (re-exported from `a11y`) so `a11y.rs` stays short.
- Under high contrast the text stands on a page-coloured plate over the hatch (owner's decision
  after the first sheets showed it unreadable).
- The `purge_mockup` example has no Footprint panel; the sheet is an ignored test instead.

## Verified

Run, on Windows (release): `cargo test --release -p mdshared-ui --features a11y --lib treemap`:
the layout, snapping, gap, Rest, hit test, keys, ink, a seeded 300-round random check of every
promise at once, the pixel tests of `draw_tile` at scales 1 and 1.5 in the light, dark and both
high-contrast palettes, and the accessibility list. The 500-item layout takes a median of 9.5 us
(squarified) and 11.1 us (balanced), both with gap, 1/1.5 snap and a Rest tile
(`treemap_speed_of_layout_of_500_items_is_under_a_millisecond`, ignored, run alone). The sheets
(`TK11_SPECIMEN_DIR=<dir> cargo test --release -p mdshared-ui treemap_sheet -- --ignored`) write
light, dark and both contrast themes at 100% and 150%.

Not run: Linux and macOS (CI only); a UIA client or Narrator against `tile_list` (the tree is
tested as data); the mockup rendered beside the sheets (compared by test against a copy of its
algorithm, not by eye). **Not seen by a person.**

## TK-11b: two opt-in tile looks

Purge's preview showed two things, and both are builder methods of `TileLook` that default to
off, so `draw_tile` draws what it drew before unless an application calls them (the rule against
changing what an existing function draws).

- `band_line_inside_only(true)`: the band's one-device-pixel top line (white at 53%, or `text`
  under high contrast) is drawn only when the band starts more than half a device pixel under the
  tile's top. A fully hatched tile (`hatch(1.0)`) had that line along its own top edge, which read
  as a hard light edge; now the line only marks where the estimate starts. Under high contrast the
  same rule holds: the `text` outline already marks the edge, so a full band gets no line of its
  own there. A bool method, not an enum, matches `hover` and `selected` and leaves room for no
  third state.
- `inspected(true)`: the mockup's `outline: 2px` in the accent, over the tile's whole rectangle
  (the box the caller passes, so the leaf's card edge is inside it), following the corner radius,
  2 logical px (2 device px at 100%, 3 at 150%). The colour is `pal.accent` in every palette,
  which is also the colour of the selected ring under high contrast. It is drawn after the hover
  and selected rings at the same place and width, so it covers them and in effect replaces them;
  the label is inset and untouched.

Verified, on Windows (release): `cargo test --release -p mdshared-ui --lib treemap`. The digests
of 72 old-style drawings (4 palettes, scales 1 and 1.5, hatch 0, 0.3 and 1, hover or selected, with
label and value) taken before the change are pinned and equal after it; a full band has no light top
row and only that row changes; a partial band is identical with the option on in every palette; the
ring has the accent colour, is 2 and 3 device px wide, stays in the box and under the corner radius.
The sheet marks Discord inspected and turns the first option on; the 150% light and hc-dark PNGs were
looked at by the agent. Not seen by a person; Linux and macOS run only in CI.
