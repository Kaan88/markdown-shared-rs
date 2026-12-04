# A status chip with a tone and a leading glyph (`mdshared-ui::controls::display`, Purge TK-9)

Purge marks states with small pills ("Clean", "Likely", "Signed by ..."), and drew them itself.
`Badge` has no tone and no glyph, and `controls::chip` is an interactive, removable chip. This
adds a passive chip of its own beside `Badge`.

```rust
let chip = StatusBadge::new("Signed by Mozilla Corporation", StatusTone::Success).glyph(glyph::CHECK);
let w = display::status_badge_width(p, chip);
display::draw_status_badge(p, pal, Rect::new(x, y, w, display::STATUS_BADGE_H), chip, high_contrast);
```

## API added

- `StatusTone::{Neutral, Outline, Info, Success, Warning, Error}` (`#[non_exhaustive]`).
- `StatusBadge<'a>`: `new(label, tone)`, `.glyph(path)`, `label()`, `tone()`. Its fields are private.
- `STATUS_BADGE_H` (20.0).
- `status_badge_width(p, badge) -> f32`, `draw_status_badge(p, pal, r, badge, high_contrast)`,
  `status_colors(pal, tone, high_contrast) -> infobar::SeverityColors`.

Nothing existing changed: `Badge`, `BadgeSize`, `badge_width*`, `draw_badge*`, `badge_corner`,
`severity_colors_in`, `menu::ChipTone` and `button.rs` are as they were. It is not a
`Badge::Status` variant because `Badge` and `BadgeSize` are not `#[non_exhaustive]`.

## Colours

- Info, success, warning and error are `infobar::severity_colors_in(severity, pal, false)`.
- Neutral is the hover fill, the line and the muted ink. Outline is the page, `popup_line` and
  the muted ink.
- The ink is then lifted with `tokens::legible` to 4.5:1 on its fill; the line is not
  recomputed from it. On the toolkit's own light and dark palettes the lift changes nothing
  (checked against `severity_colors_in`). It matters when an application's surfaces lean towards
  its accent: dark Neutral (muted on hover) falls to about 4.15 under Purge's presets.
- High contrast (the flag, or `HIGH_CONTRAST_LIGHT` / `HIGH_CONTRAST_DARK` by identity, as
  `button::high_contrast` recognises them) overrides every tone: the page as fill, the text
  colour as line and ink, no lift. The glyph is still drawn, so the tone is carried by it and
  the label.

## Size and drawing

20 px high, a pill (radius half the height), 8 px padding at each end, a 12 px glyph, a 4 px gap
before a label, the label in `Face::Ui` at 11.5 px (as Purge draws it; `Badge` uses Semibold at
11 px). `status_badge_width` is the padding, the glyph with its gap, the label measured, rounded
up, never below 20: an empty label with a glyph is 28, with neither it is 20. It is the full
width and never elided.

In a narrower rectangle the glyph stays whole and `Painter::text` elides the label with an
ellipsis, short of the right padding; everything is clipped to the rectangle. The glyph and the
label are centred as a group between the paddings.

## Accessibility is the caller's

The chip is passive, with no hit, focus or key model. Give `a11y::text` the unelided
`badge.label()`, and a tooltip if wanted; `status_badge_width` is what the label needs.

## How it differs from its neighbours

`menu::ChipTone` is a fill-only chip for menus (its Neutral mixes popup and text, with no line)
and stays untouched. The settings pill (`settings/trailing.rs`) is a different recipe.
`propgrid::Tone` is another enum, hence the name `StatusTone`. Purge's `Tone::Accent` is
`StatusTone::Info`.

## What was run and what was not

`controls/status_badge_tests.rs`, 15 tests and an ignored sheet, none depending on a font's
widths: width from label and glyph (scale 1 and 1.5, against `Painter::measure`); the four
severities equal `severity_colors_in` on light and dark; neutral and outline from the palette;
4.5:1 for every tone on light and dark, over 108 accents (36 hues, 3 lightnesses) on both, and
again with the surfaces leaning towards the accent by 0.03 and 0.06 as Purge's do; high contrast
on both palettes and with the flag; fill, line and nothing outside the box by pixels, on four
palettes at two scales; the elided label keeping out of the padding; a glyph-only chip equal to
a hand-drawn frame and icon; the glyph under high contrast; NaN, negative, infinite and empty
rectangles and labels; and `draw_badge` unchanged after a chip. The existing
`a_badge_of_the_normal_size_measures_and_draws_as_it_did_before_the_sizes` passes unchanged.
Run on Windows, headless.

`cargo test -p mdshared-ui status_badge_sheet -- --ignored` writes
`status-badge-{light,dark,hc-light,hc-dark}{,-150}.png` (set `TK9_OUT` for the folder);
`examples/controls_specimen.rs` has a "Status chips" block. The agent that wrote this looked at
the light and dark sheets beside Purge's mockup (rev 4, rendered in Edge with the mockup's own
chip CSS and the toolkit's glyph paths) and at the high-contrast sheets alone: the shapes,
spacing, tones and elision agree; the toolkit's default accent is blue where the mockup's is
violet. The mockup has no high-contrast chip. Not seen by a person. Not run on Linux or macOS
(CI does); no application uses it yet.
