# A table's row fill with a marked selection, and a check box column (`table`)

Barbican's request K-i: its message and file tables want a column of check boxes and the
selected row drawn as the kit's lists draw it, the selected row's fill (`on`) with a 3 px
accent mark at the left edge, rather than the text-selection blue (`selection`) the
application fills its rows with today.

## Design

- **Opt-in helpers, nothing changed.** `table` drew only the header and cell text; the rows'
  backgrounds were the application's. The new functions sit beside them, and `draw_header`,
  `draw_cell_text` and the model are untouched, so a table that calls none of them draws
  exactly as before. The tests of `table.rs` moved, unchanged, to `table_tests.rs` to keep the
  file well under a thousand lines; the helpers are `table/rows.rs`.
- **The selected look is the caller's choice per call:** `Selection::Fill` (the default, the
  palette's `selection` over the row, what an application drawing rows by hand used) or
  `Selection::Marked` (`on`, and a `MARK_W` accent mark `MARK_INSET` clear of the top and
  bottom, as `pane::draw_row_fill` draws it but square, fill and mark, since table rows
  sit flush). Under high contrast the marked fill is `tokens::selected`'s pair: the accent, with the
  mark in `on_accent`; the row's text then takes `on_accent`, and `draw_check_in_row` draws
  its check with accent and `on_accent` swapped so a ticked box still shows.
- **The check column** is an ordinary `Column` (`check_column(id)`: no title, 36 px, fixed, not
  sortable, centred). `check_box(cell)` places a `check::TICK` box centred on whole logical pixels,
  `check_hit(cell, x, y)` takes the whole cell as the target (in the header, give `Table::press`
  first refusal, since a neighbour's resize grip reaches into the cell), and `draw_check` draws it with
  `check::draw_tick`, also for the header's "all rows" box in the header's cell. Which rows are
  ticked is the caller's.

## API

`draw_row_fill(p, pal, row, RowState, Selection)`, `RowState { selected, hovered, pressed,
high_contrast }`, `Selection::{Fill, Marked}`, `mark_rect`, `check_column`, `check_box`,
`check_hit`, `draw_check`, `draw_check_in_row`; `CHECK_COLUMN_W`, `MARK_W`, `MARK_INSET`. All re-exported from
`table`.

## Deliberately not here

A mixed mark for the header's box when some rows are ticked (`check::Tick` has none;
`controls::checkbox::State::Mixed` draws a labelled box); the selection itself (which rows,
Shift and Ctrl clicks, the keyboard); rounded row fills; motion.

## Verified

Unit and pixel tests in `table/rows.rs`: the marked row's fill, mark position and width at
scale 1 and 1.5 in light and dark, the plain look's `selection` fill, the high-contrast pair,
hover and press fills, nothing drawn at rest or for a nonsense rectangle, the mark in low and
empty rows, the check column's properties and centred box (against the cell's centre), and
`draw_check` pixel for pixel equal to `check::draw_tick` at the box. The sheet (`cargo test -p
mdshared-ui table_rows_sheet -- --ignored`) writes light and dark at scale 1 and 1.5; looked at
by the agent, not seen by a person. Run on Windows only; Linux and macOS by CI. Not yet used by
an application.
