# Danger, heading, two-line and multi-check menu rows (`menu`, 2026-12-01, Barbican K-e)

Barbican's mockups need four rows a `menu::Menu` did not have: a destructive action in the error
colour, headings over groups of rows (Recent, Accounts, Tags), an account switcher whose rows
carry an avatar tile over two lines, and a Tag menu that checks several tags in one visit.

All four are opt in through `MarkedItem` and `Menu::new_marked`, the route radio rows took, so
`Item`'s public fields (built by literal in applications) are unchanged, and a menu made with
`Menu::new`, or with `new_marked` of plain items, draws as before (a test compares the pixels).
The code is in `menu_rows.rs` (`menu.rs` was past a thousand lines already).

- **`Item::danger()`**: label and icon in the error ink, `controls::field::error_ink` (the
  palette's `danger`, `DARK_ERROR_INK` on a dark palette that is not high contrast), the mockup's
  `--error-ink`. Lit with the ordinary hover fill.
- **`Item::heading()`**: `HEADING_H` 26 px, `HEADING_TEXT` 11 px semibold in `muted`,
  `HEADING_PAD` 14 px from the menu's side (the kit's `.mhead`). The item is made disabled, so
  the pointer, the arrows, `highlight`, `chosen` and access keys pass it by.
- **`Item::two_line(detail)` with `MarkedItem::lead(Lead)`**: `TWO_LINE_H` 52 px, a `LEAD_SIZE`
  32 px `Lead::Tile` (initials on a rounded square, corners 23%), `Lead::Round` or `Lead::Icon`,
  the label over a `DETAIL_TEXT` 12 px muted line; a hint at the right, a check mark before it.
  The menu widens to the longer line.
- **`Item::multi_check(on)`**: a check row that keeps the menu open. `Menu::click` turns its mark
  over before answering `Chosen(id)`; `Menu::activate()` does the same for Enter, Space, or after
  `access_key` (which only lights the row) and returns `(id, stays_open)`; `Menu::keeps_open()` tells the application not to
  close. Ordinary rows are chosen as before.
- Rows of different heights: `place_in` lays out each row's own height, and the keyboard's
  scroll-into-view uses the same offsets. `row_span` / `row_span_with` still describe plain rows
  only.

Deliberately not here: multi-check rows in a `submenu::Cascade` (a `MarkedNode` draws them,
but the cascade chooses with `chosen`, so they do not turn over); a photo as a lead; a danger row with its own highlight colour.

Run on Windows: `cargo test -p mdshared-ui --lib menu` (thirteen new tests: plain marked items are
pixel for pixel a plain menu, row heights against a second sum, headings never lit or chosen and
skipped by the arrows, heading text muted from the menu's side, danger ink lit and unlit, two-line
leads and lines, width from the longer line, multi-check by click and key, nonsense indices and
areas, a tall mixed menu scrolling the lit row into view, a checked two-line row clear of its mark, high contrast on a lit danger row, an access key then `activate`) and the sheet `cargo test -p
mdshared-ui menu_rows_sheet -- --ignored` (light and dark, scale 1 and 1.5; looked at by the
agent, not seen by a person). The CI commands are in the commit.
