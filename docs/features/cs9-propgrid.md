# A label and value grid (`propgrid`)

ROADMAP CS9. A properties panel: labels in a column on the left, values beside them, rows
grouped under headings.

## Design

- **The label column** is as wide as the widest label of a row (headings do not count), but no
  more than `MAX_LABEL_SHARE` (45 %) of the grid's width; a label wider than that is elided.
  The two columns are cut by `layout::Flex` with `COLUMN_GAP` between them.
- **Long values** wrap (`Overflow::Wrap`, the default; breaking inside a path with
  `Wrap::Anywhere`, so the row grows) or stay on one line cut with an ellipsis
  (`Overflow::Ellipsis`).
- **Selection** is `seltext::SelectableText`, one per value. A press goes to the value under
  it and drops the selection of any other, so one value at most shows a selection. A press on
  a label, or on an ellipsized value, selects the whole value: the text drawn is not the whole
  text, so a part cannot be picked out. Ctrl+C gives `seltext::Action::Copy`; the caller owns
  the clipboard.
- **Model and drawing apart.** `PropGrid::layout` places the rows from numbers alone (label
  widths, a line height, a height for each value at a width) and is tested without a painter;
  `measure` feeds it from a `Painter`. Nothing keeps the layout.

## API

`PropGrid::new`, `with_overflow`, `heading`, `row`, `len`, `is_empty`, `is_heading`, `label`,
`value`, `set_value`, `text`, `active`, `selected_text`, `clear_selection`, `layout`, `press`,
`drag`, `release`, `key`; `Layout::{hit, place}`, `Place`, `Overflow`; `measure`,
`value_lines`, `draw`, `line_height`; `TEXT`, `COLUMN_GAP`, `ROW_GAP`, `HEADING_GAP`,
`MAX_LABEL_SHARE`.

## Deliberately not here

Editing a value, sorting or collapsing groups, scrolling (a `scrollarea` around it), a
selection across several values, icons or controls in a value cell, keyboard moves between
rows, and accessibility nodes.

## Verified

Unit and pixel tests in `propgrid_tests.rs` (layout against a second computation, hits, nonsense
sizes, selection by press, drag, label and ellipsis, drawing in light and dark). The sheet
`cargo test -p mdshared-ui propgrid_sheet -- --ignored` writes `target/specimen/propgrid.png`
and `propgrid-150.png` (light and dark, scale 1 and 1.5). Run on Windows only; not yet used by
an application, and not seen by the owner.
