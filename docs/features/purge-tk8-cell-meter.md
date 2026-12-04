# TK-8, a thin proportional bar for a table cell (`slider::draw_progress_with`)

Purge's request TK-8 (its `docs/TOOLKIT_REQUESTS.md`, with its answer in `TOOLKIT_ANSWERS.md`, the
"Final, after check" entry): Programs shows each size with a 2 DIP bar under it, the share of the
largest program; leftover groups and History drives show the same kind of bar beside a figure.
`slider::draw_progress` draws one fixed look (as thick as its rectangle, a quiet track, the accent,
a dot for the least fill, no snapping, no contrast form). Added beside it, in `slider.rs`:
`draw_progress_with(p, pal, r, fraction, look)` and `ProgressLook`. Nothing existing was changed.
Provisional.

## API

`ProgressLook` is `#[non_exhaustive]` with `Default`, so an application writes
`let mut look = ProgressLook::default(); look.height = Some(2.0);`. Every field at its default draws
what `draw_progress` draws.

| Field | Meaning |
|---|---|
| `height: Option<f32>` | `None`: as thick as `r` is high. `Some(h)`: held to `r.h`, rounded to whole device pixels (at least one), centred on `r`'s middle, edges and fill end snapped (see below) |
| `radius: Option<f32>` | `None`: half the bar's height (the snapped height under `Some` height) |
| `min_fill: Option<f32>` | DIP, for any fraction above zero. `None`: as wide as the bar is high, never wider than the bar. Under a `Some` height it is rounded to device pixels, at least one |
| `track`, `fill: Option<Rgb>` | `None`: `mix(pal.line, pal.text, 0.18)` and `pal.accent`. The track is always drawn off contrast: there is no "no track" form there (Purge never wants one) |
| `high_contrast: bool` | Contrast form, ORed with the two toolkit high-contrast palettes (`controls::button::high_contrast`) |
| `contrast_ring: Option<bool>` | Contrast form only. `None`: ring a bar 4 DIP or thicker, not a thinner one |
| `contrast_ink: Option<Rgb>` | Contrast ink. `None`: `pal.text`. On a selected row pass `tokens::selected(pal, hc).1` |

A height, radius or minimum that is not finite or is negative counts as `None` (a height of 0 also).
A fraction of NaN, 0 or below is no fill; above 1 is 1. The fill always grows from the left inside a
track the full width of `r`.

## Snapping

With `height: Some(h)`, at scale `s`: the bar is `hd = round(min(h, r.h) * s)` device rows (at least
1), top `round(r.cy * s - hd / 2)`, left and right `round(r.x * s)` and `round(r.right * s)`. The fill's
device width is `round(W * t)`, at least the minimum (`round(min_fill * s)`, at least 1, or `hd` when
`min_fill` is `None`), at most `W`. The track and the fill are the same rows in the same device
rectangle, so a 2 DIP bar is 2, 3 and 3 whole rows at 100, 125 and 150 %, every one in the track or
fill colour and none blended.

## The contrast form, and why it differs from the brief

The settled brief (and the toolkit's first plan) drew a 1 device px ring round the whole track and
the fill in the text colour. Purge's answer, after checking the mockup (`mockups-1.0.html:260`), says
that is wrong for a 2 DIP bar: at 100 % the ring's top and bottom rows fill the 2 px track, so every
bar looks full and the share is lost. Forced colours turn the track into the canvas and the border
sits on the fill. So for a thin bar the contrast form is **the fill alone in the ink, the track left
blank, no ring**. The ring remains the default for a bar 4 DIP or thicker (it sits just outside the
bar, so a 4 DIP bar keeps its interior, and it reaches one device pixel outside `r` when `height` is
`None`), and `contrast_ring: Some(true | false)` decides either way. `contrast_ring` is the one
addition to the brief's field list (the "way to turn the track off" Purge asked for).

## Why `draw_progress` does not call it

On a high-contrast palette the new function draws the contrast form, which would change what
`draw_progress` draws. Its body is untouched, and a test compares it with a verbatim copy of itself,
and the default look with it, pixel for pixel on a grid.

## The cell recipe

The value is `table::draw_cell_text` in the cell; the bar is under it, inset by `table::CELL_PAD`
(10 DIP) each side, 3 DIP below the text, 2 DIP high. Purge's look: `height 2`, `radius 1`,
`min_fill 2`, `track = pal.hover`, `fill = mix(pal.hover, pal.accent, 0.75)`, `fraction = bytes / the
largest visible bytes`, `contrast_ink = tokens::selected(pal, hc).1` on a selected row. The bar is
decorative: its value belongs in the row's own name (or `a11y::progress` for a separate node, which
Purge does not want).

Two traps. A track in `pal.hover` vanishes on a hovered row, whose fill is `pal.hover`
(`draw_row_fill`). The 0.75 fill is `mix(track, accent, 0.75)`, exact only over an opaque track.

## `examples/purge_mockup.rs`

The Programs Size bar (right-anchored, 3 DIP, no track) now uses `draw_progress_with` with the values
above, so the example shows the rev 4 look. This is the owner's default; one change to revert.

## What was run, and what was not

Run on Windows: `cargo fmt --all --check`; both `cargo clippy` forms (default features and
`recycle,media-session,notify,a11y,host,term`) with `-D warnings`; `cargo test --release -p
mdshared-ui --features recycle,media-session,notify,a11y,host,term` filtered to `slider` and to
`progress`; `bash .github/scripts/check-catalogue.sh`. The tests are in `slider_progress_tests.rs`
(pixels only, no text, nothing depends on a font's width): `draw_progress` against a frozen copy and
the default look against `draw_progress` over scales 1, 1.25, 1.5, whole and fractional positions,
widths 1, 7, 200 and fractions including NaN; a 2 DIP bar crisp over 20 sub-pixel positions at three
scales; the minimum fill and nothing at 0; the contrast form on a tall bar, a thin bar, both
high-contrast palettes, `contrast_ink`; NaN and infinities in every argument. The sheet
(`progress_sheet`, ignored) wrote the specimens (light, dark, both high-contrast palettes at 100, 125
and 150 %), which were read as images.

Not run: the full workspace test run and the other CI lines; Linux and macOS (not even type-checked
here). **Not seen by a person.**
