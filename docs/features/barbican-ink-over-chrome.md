# Text and icons on a fill that fades over frosted chrome (`gfx`, 2026-12-04, Barbican)

mdmail's ask 6: "Draw text and icons through Painter so that labels can sit on a
`fill_a_over_chrome`/`rbox_a_over_chrome` fill (#214) without calling
`frost::finish_premultiplied` by hand. Today mdmail's settings hover keeps its own
`fx::fade_fill`, because ordinary label ink rendered wrong over the direct fill."

## Cause

`rbox_a_over_chrome` over a chrome pixel (alpha 254) leaves a premultiplied pixel: the chrome
and the fill mixed as the compositor shows them, with an alpha between 1 and 253 (about 128 at
half way). The ordinary text and icon blends were written for opaque pixels: they change the
three colour bytes of the destination toward the ink and never touch its alpha. Over such a
pixel that gives two faults.

- The ink is only as strong as the pixel's alpha. A full-coverage stroke has the fill's alpha,
  so the backdrop (Mica) shows through the letters. Dark text on a light fill looks washed out.
- Light ink on a dark fill drives a colour byte above the alpha, which is not a premultiplied
  colour at all; the compositor adds it to the backdrop, so the letters come out brighter than
  the ink, with coloured fringes (ClearType's three coverages disagree on an unknown ground).

The existing premultiplied text path (`draw_layout_clipped_tinted_premultiplied`, then
`frost::finish_premultiplied`) blends correctly, but it treats every pixel below 255 as
premultiplied, so it also takes bare chrome (254) for premultiplied, and `finish_premultiplied`
then turns any chrome pixel it touched opaque. And it has no icons.

## API (additions)

- `Painter::over_chrome_ink(|p| ...)`: a scope. Every text call (`text`, `text_center`,
  `text_right`, `paragraph`, field layouts) and every icon call (`icon`, `icon_rotated`, so
  `glyph::draw_*`) of that painter inside it is laid by the rule below. Returns what the closure
  returns; nests; restores the mode when it ends.
- `Painter::text_over_chrome(..)` and `icon_over_chrome(..)`: `text` and `icon` in a scope of
  their own, for the one-label case.
- `TextEngine::draw_layout_clipped_over_chrome(.., mark)` in `mdshared-text`: the engine half
  (the chrome mark is a parameter, since it lives in `mdshared-ui`).

The rule, per destination pixel by its alpha: 255 (opaque) and the chrome mark: exactly the
ordinary ink, byte for byte (bare chrome stays chrome for the key pass); any other alpha below
255: the ink is laid over the premultiplied pixel with one coverage for all three channels, and
the alpha rises with the coverage (`255*c + alpha*(1-c)`). A result that lands on the mark is
made 255. So at fill alpha 1 (every pixel opaque), outside the scope, and on anything that is
not a mixed pixel, nothing differs from `text` and `icon`. Existing drawing is unchanged: the
public `draw_layout_clipped*` calls keep their code path (only a private `bool` became a
private enum).

Rich text layouts (`rich_text`, `draw_rich`) are not covered. A ClearType mask over a mixed
pixel gives grey edges (the one coverage is the mean of the three), as the terminal view's
premultiplied text does: the coloured fringes assume a known ground, and the ground here is
the backdrop.

## How mdmail drops `fx::fade_fill`

Replace the snapshot and `fade` hover with `p.set_frost_key(frost.key().copied())` once per
frame, `p.fill_a_over_chrome(row, pal.hover, t)` for the fill, and draw the row's icon and label
in `p.over_chrome_ink(|p| { ... })`. No `finish_premultiplied`, no snapshot.

## Tests (`gfx::over_chrome_ink_tests`, `text::tests`)

- The cause as a fact: ordinary ink over the fill keeps the alpha, and light ink gives an
  invalid premultiplied colour (dark palette).
- Reference: the label in the scope equals the label drawn by hand (premultiplied path, then
  `finish_premultiplied`) byte for byte, light and dark, scale 1 and 1.5, ClearType (`Rgb`) and
  greyscale. That reference is itself right (premultiplied "over", one coverage) when no pixel
  is bare chrome, which holds here because the fill covers the bitmap.
- Independent maths: laid over a backdrop, the greyscale label equals the ordinary label on
  the flat colour the fill shows as over that backdrop, within 3 per channel.
- Icons: each pixel equals the float premultiplied composite of the mask, within 1; a solid
  pixel shows as the ink over the backdrop. (The by-hand route has no icon path, so the
  reference there is the maths.)
- Unchanged: outside the scope; inside it over opaque, bare-chrome and alpha-1 fill grounds
  the bytes equal the ordinary calls, and bare chrome keeps its mark; scopes nest; nonsense
  (empty text, NaN, size 0, empty glyph) draws nothing.
- No assertion depends on a font's width: the label is never elided and every comparison draws
  one layout two ways.

Specimens (ignored test `over_chrome_ink_specimens`, written to
`toolkit-specimens-2026-12-03/ask6/`): a hovered settings row, ordinary calls above and the
scope below, over a Mica-like backdrop, light and dark, 100% and 150%.

## Verified

See the pull request for the commands run. Not seen by a person; not run in mdmail; Linux and
macOS not run.
