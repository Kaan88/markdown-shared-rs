# An avatar's look: rounding, fill, ink and the initial (2026-12-04)

Roadmap item TK19. Purge's request TK-19 asks for a square program tile with an initial, the
fallback for an application icon.

## What was added

In `mdshared_ui::controls::display`, beside the avatar code. Nothing existing changed:
`Avatar`, `avatar_picture` and `draw_avatar` draw what they drew (a test compares
`draw_avatar` with a verbatim copy of its old body, pixel for pixel, in the four palettes at
scales 1 and 1.5).

- `Radius::{Round, Share(f32), Px(f32)}` (`#[non_exhaustive]`, default `Round`) and
  `Radius::px(side)`: half the side, `side * s`, or the value, kept between 0 and half the
  side; a value that is not finite gives half the side (the rule of `Picture::draw` and
  `Painter::image`, not the cover's); a side that is not a positive finite number gives 0.
- `AvatarLook` (`#[non_exhaustive]`, built with `new()` or `default()` and the methods
  `radius`, `fill`, `ink`, `high_contrast`; it cannot be a struct literal outside the crate).
- `draw_avatar_with(p, pal, r, avatar, look)`.
  - A picture is drawn by `Picture::draw` at `look.radius.px(side)`, in every palette.
  - Initials: a `rbox` of `look.fill` (default `pal.accent`), the text in `look.ink` (default
    `pal.on_accent`, never a fixed white), 46% of the side, its ink centred in the square,
    clipped to the square inset by 10%. Empty text draws the tile alone.
  - High contrast (`look.high_contrast`, or `HIGH_CONTRAST_LIGHT` or `HIGH_CONTRAST_DARK` by
    identity, as the buttons recognise them): `frame(square, rad, pal.page, pal.text)` and
    `pal.text` ink; fill and ink are ignored.
  - For initials this is not `draw_avatar` with the default look (46% and ink-centred, against
    38% capped at 40 px and line-box centred), which is why `draw_avatar` does not call it.
- `initial(name)`: the first grapheme whose first character is a letter or digit, else the
  first grapheme that is not blank, else `""`; upper-cased only when that keeps the number of
  characters (`ß` stays, `ǆ` becomes `Ǆ`, a combining accent is kept). It allocates: once per
  name, not per frame.
- `Painter::text_ink_center(face, size, r, text, c)` (new `gfx/ink.rs`): one unelided line placed
  so the box of the pixels it shows is centred on `dev_rect(r)`, within half a device pixel
  (the painter places text at whole device pixels, so that is the best possible). The box is
  measured once by drawing the line into a scratch bitmap (a pixel is ink when its channels
  differ from white by more than 24 in total) and kept in a private table in `Gfx`, keyed by
  face, device size and text, emptied at 2000 entries and by `release_caches`. It uses no font
  metric, so it is right for any family. Empty text, a size that is not a positive number, a
  rectangle that is not finite, a blank line, or a line whose scratch bitmap would pass four
  million pixels draws nothing.
- `Picture`: documented as one per drawn size (clone it); a test-only `prepares()` reads its
  counter.

## Using it from Purge

```rust
let tile = AvatarLook::new().radius(Radius::Share(0.23)).fill(publisher_colour).ink([255, 255, 255]);
let letter = initial(&name); // once per name
draw_avatar_with(p, pal, rect, Avatar::Initials(&letter), tile.high_contrast(hc));
```

A program icon is a 24 px `Picture`, one clone per drawn size (22, 28, 40), drawn with
`Avatar::Picture`. Its icons are BGRA: swap to RGBA once before `Picture::new`. The ten-colour
publisher hash stays in Purge.

## Departures from the brief

- The initials are centred on the square, not on the square inset by 10%: the two have one
  centre, but rounding the inset's edges to device pixels moved it by one pixel in the tests
  (22 px tile, scale 1). The clip is still the inset.
- The ink table is emptied when full, not turned over in two halves as the layout cache is.

## Tests

`controls/avatar_tests.rs` and `gfx/ink.rs`: the old `draw_avatar` against a verbatim copy
(initials `AL`, empty, `Q`; a picture; default look equals `draw_avatar` for a picture; a
picture in high contrast); `Radius::px` over every variant, zero, negative, over half, NaN,
infinities and a side of 0; builders; `Share(0.23)` at 40 equals `rbox(.., 9.2)`; each corner;
fill and ink; high contrast by flag and by palette, overrides ignored; one prepare per clone
and per scale over five frames at 22, 28 and 40 (scales 1 to 2) with the fifth frame equal to
the first moved; the ink of `0-9` and `A-Z` within half a device pixel of the middle at 22, 28,
40 and scales 1, 1.25, 1.5, 2 on the test fonts of `mdshared-text/testdata/fonts` (bars of
known heights, so no font width matters), with a control showing line-box centring of a short
bar is more than half a pixel off; the same on the system face under `cfg(windows)`; the
`initial` table; nonsense rectangles and sizes; the ink table. `tk19_avatar_specimen`
(ignored) writes the sheets, and `examples/controls_specimen.rs` has a "Program tiles" block.

## What was run, and what was not

Run on Windows 11: `cargo fmt --all --check`; workspace Clippy; Clippy with
`recycle,media-session,notify,a11y,host,term`; with `host`; the preview server; no-default
`mdshared-app`; workspace tests (4,128 passed, 100 ignored); `mdshared-ui` with all features,
`--lib`: 2,802 passed, 95 ignored, among them 16 avatar tests and 2 for the ink table;
`host::` 130 passed; `check-catalogue.sh`; `check-unsafe.sh`. The specimens (light, dark,
high contrast light and dark, at 100%, 150% and 300%) and `controls_specimen` were written and
looked at by the agent that built this.

Not run: Linux and macOS (CI only); the system-face centring test only runs on Windows; not
seen by a person; not tried inside Purge.
