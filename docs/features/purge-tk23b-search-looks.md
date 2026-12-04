# TK-23b, the search's looks: a pill field, a shaded footer band and caps headings (Purge's TK-23b, 2026-12-04)

Roadmap item TK23b, after TK-23 ([purge-tk23-title-row-search.md](purge-tk23-title-row-search.md)).
Three opt-ins so Purge's search matches its mockup rev 4: `FramedField::with_round_ends` and
`with_trailing_room` (the 40 px pill with room for the Ctrl K keycaps), `Footer::shaded` (the
band under the results) and `Search::with_caps_headings` (the group headings in capitals). All
default to off; nothing another application draws changes.

## What was added

| Piece | What it does |
|---|---|
| `FramedField::with_round_ends()`, `set_round_ends`, `round_ends` | The frame's ends are half circles. `height()` answers `field::PILL_HEIGHT` (40 px). The icon, the clear button and the text sit `field::PILL_INSET` (8 px) in from the ends, the clear button is centred in the curve (its hover fill is a circle), and the focus glow follows the curve. The underline edge is ignored by a pill. The error state and the high-contrast edge are as without it |
| `FramedField::with_trailing_room(px)`, `set_trailing_room`, `trailing_room`, `trailing_rect(r)` | `px` logical px kept free at the right end for something the caller draws (Ctrl K as `overlay::draw_keycaps`). The text stops short of it and the clear button sits left of it, also while there is text. NaN, infinity and negatives are 0. Works with or without round ends |
| `Footer::shaded()` (public field `shaded`) | The footer is filled a little off the card's colour (`popup` 4.5 % toward `text`), inside the card's frame, with the card's rounded bottom corners, under the line at its top |
| `Search::with_caps_headings()`, `caps_headings()` | A group heading is drawn in capitals, 10 px semibold, 0.8 px between letters, muted ink. The heading rectangle, the rows and the nodes are unchanged (the nodes keep the label as written) |

## How Purge uses it

```rust
let field = FramedField::new()
    .with_icon(glyph::SEARCH)
    .with_placeholder("Search programs, history, settings…")
    .with_round_ends()
    .with_trailing_room(64.0);
let mut search = Search::new(field).with_caps_headings();
search.set_footer(Some(Footer::new().key("Enter", "run") /* ... */.shaded()));
// The field's rectangle is `field.height()` (40) tall. After `draw_search`, draw the keycaps in
// `search.field().trailing_rect(field_rect)`, as the sheet does, while the field is empty or not.
```

The pill is 40 px, so the title row must be at least that and the application places the field
in it; `draw_search_list` still takes any field rectangle.

## Departures

- **Pill height is a constant on `height()`**, not a separate argument: a pill reports 40 px, and
  a caller that passes another height gets half of that for the radius.
- **The underline edge is ignored by a pill** (a half-circle frame has no flat bottom for it).
- **The band has no fill under a high-contrast palette**: the line and the card's own colour stay,
  so the muted keys and note keep the palette's own contrast (7:1). Elsewhere the band's colour
  is at least 4.5:1 against the muted ink (tested, in both light and dark).
- **Letter spacing is done a letter at a time** (the painter has none), so kerning is lost in the
  caps headings; capitals have little. A heading too long for the row is cut, not elided with an
  ellipsis.
- **The keycaps are the caller's**: `trailing_rect` says where, nothing is drawn there (the same
  split as the title-row search's footer keys).
- **`Footer` gained a public field.** `Footer` is `#[non_exhaustive]`, so no application can build
  it with a literal: this is safe.

## What was run

On Windows, headless, release. `search::looks_tests`: the base commit's digests (captured on
464b57a before any edit) of a field in five states and a search with and without a footer match
in four palettes at 1 and 1.5 (Windows only, they include text); a frozen copy of the old field
drawing (no text) matches pixel for pixel on every system, with the underline and quiet edges and
the clear button; the pill, the trailing room, the band and the headings are tested as geometry
and as pixels (the band changes only the footer's pixels, the headings only the heading rows);
contrast of the field's, the footer's and the headings' inks in four palettes (7:1 in
high contrast, 4.5:1 otherwise); nonsense numbers. The sheet `looks_sheet` (ignored) writes 24 PNGs,
`search-pill-<state>-<palette>@<scale>.png`; looked at by the builder (light and hc-dark at 150 %,
dark empty at 100 %), **not seen by a person**.

Not run: nothing in a real window; Linux and macOS only in CI; Purge has not built against it.
