# Link-coloured values in a property grid (`propgrid`, 2026-12-02)

Asked for by mdmail: a value in a `PropGrid` (a sender's address, a URL, "3 attachments")
that shows as a link and can be activated. Opt in per row; a grid with no link rows draws and
behaves as before.

## Design

- **The look is `link::draw_link`'s**, not a new one: the value in `pal.accent`, an underline
  while the pointer is over it, and while a press that began on it is held the accent mixed
  towards `pal.text` by `link::PRESS` (made `pub(crate)` for this; its value is unchanged).
  A wrapped value is underlined on every line, an ellipsized one under the shown text.
- **The grid does not open anything.** The caller feeds `hover(layout, x, y)` on every move
  (it returns whether to redraw), asks `link_at` for `link::cursor()`, and after each
  `release` and each `key` calls `take_link_click()`.
- **A click** is a single press on a link value and a release with no selection dragged out
  and no drag off the value in between. A double or triple click, or a press with Shift,
  selects as before and is no click. Dragging across a link value still selects it.
- **Keys:** Enter or Space (as `link::key`: no Ctrl, no Alt) on the active link row sets the
  same pending click. `key` still returns `Option<seltext::Action>` (none for these keys), so
  no variant was added to that enum; the caller reads `take_link_click`.
- **The hit** is the value cell, as `link::hit` uses the rectangle rather than the text's
  pixels. A link row with an empty value is no target.
- **`set_value` keeps the flag** (it is the row's property, not the text's) and cancels a
  click begun on that row; `set_link(row, false)` drops the row's hover and pending click.
- **No accessible nodes:** the grid has none; an application that builds them reads
  `is_link` and gives the role hyperlink (`a11y::link`).

## API added

`PropGrid::{link_row, with_link, set_link, is_link, link_at, hover, clear_hover,
take_link_click}`. Only private fields were added to `PropGrid` and its entries; `release`,
`key`, `press` and `drag` keep their signatures. `draw`, `measure` and `value_lines` take the
same arguments.

## Verified

Tests in `propgrid_tests.rs`: a grid with no link rows drawn pixel for pixel as a frozen copy
of the old `draw` (wrap and ellipsis, light and dark, scale 1 and 1.5, with a selection, and
after a flag was set and cleared); the link cell equal to the plain drawing with the accent as
text colour; the hover underline a single device-pixel row in the accent, gone on leaving;
every wrapped line underlined; an ellipsized link; click, drag-select, drag off, double click,
Shift, Enter, Space, Ctrl+Enter; the flag through `set_value` and `set_link`; nonsense points
and indices. The sheet `cargo test -p mdshared-ui propgrid_link_sheet -- --ignored` writes
`target/specimen/propgrid-link.png` and `propgrid-link-150.png` (light above dark; at rest and
hovered). Run on Windows only; looked at by the agent, not seen by a person; not run in an
application.
