# TK25: a fixed Information fill

Purge's TK-25 (`docs/TOOLKIT_REQUESTS.md` in Purge). InfoBar F (`f9b2c5d`) made an Information
bar's fill a tint of the palette's accent, so border, glyph and fill share a hue. With Purge's
Violet accent the fill became `#F9F3FF` (light) and `#262533` (dark) instead of its mockup's
`#EEF5FC` and `#1B2A33`. This adds an opt-in to the fixed blue, off by default.

## API

- `infobar::InfoFill`, `#[non_exhaustive]`, `Default`: `Accent` (today's tint) and `Fixed`.
- `InfoBar::info_fill(InfoFill) -> InfoBar` and `InfoBar::info_fill_kind()`.
- `infobar::severity_colors_with(severity, pal, high_contrast, InfoFill)`. `severity_colors_in`
  now calls it with `Accent`, so `severity_colors` and `severity_colors_in` are unchanged.
- `draw_infobar` and `draw_infobar_with` read the bar's choice.

With `Fixed`, an Info bar's fill is `#EEF5FC` on a light palette and `#1B2A33` on a dark one for
any accent. The glyph is the accent and the frame is `mix(fill, accent, 0.45)`, as before.
Success, warning and error do not read the choice. Nothing else in the toolkit calls
`severity_colors*` (the examples do, and keep their behaviour).

## How Purge opts in

`InfoBar::new(Severity::Info, ..).info_fill(InfoFill::Fixed)`. For its own chips and notices that
use `severity_colors`, call `severity_colors_with(severity, pal, hc, InfoFill::Fixed)`.

## Departures from the request

- **A builder on the bar, not a field of `Look`.** Purge chose a `Look` field. `Look`'s fields are
  all public and the struct is not `#[non_exhaustive]`, so an application that builds it with a
  full literal would stop compiling with a new field (AGENTS.md "Compatibility"). The bar's own
  fields are private, so the builder is safe. The effect for Purge is the same: one call per
  bar. If the owner wants the `Look` field anyway, that is a breaking change to decide.
- **High contrast keeps its colours** (the page as the fill, the ink as the frame), opted in or
  not: a fixed pale blue would break the high-contrast contract, and the request is about the
  mockup's light and dark.

## Contrast

Text and muted text on the fixed fill reach 4.5:1 in light and dark for five accents (the text
colours do not depend on the accent, so the fill is the only variable).

## Tests

In `infobar_tests.rs`: default colours equal a frozen copy of the old function (four palettes,
five accents including Violet, all severities, both `high_contrast` values); default bars draw
pixel for pixel as with `InfoFill::Accent` (four palettes, scales 1 and 1.5, five accents);
`Fixed` gives the exact fills and the edge for five accents; other severities and high contrast
are equal with and without it; drawn pixels show the fill; contrast. The sheet
`infobar_tk25_sheet` (ignored) writes eight PNGs.

## What was run and what was not

Run on Windows: `cargo fmt`, both clippy runs, the `infobar` tests, the specimen sheet (light,
dark, hc-light, hc-dark at 100% and 150%, in `toolkit-specimens-2026-12-03/tk25`; looked at by the
agent: the fixed fill shows the same blue for Violet and the default accent, the default path is
the old lilac tint, warning is the same in both, high contrast is the same in both). Not run: the
full workspace test suite, Linux and macOS (CI only), and Purge with its pin moved. Not seen by
a person.
