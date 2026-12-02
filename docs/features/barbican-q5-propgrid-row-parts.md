# Lead icon, note and trailing button on a property grid row (`propgrid`, 2026-12-03)

Asked for by mdmail: "PropGrid rows with a lead icon, a trailing button and a right-hand muted
label (contact cards)". A row such as `[mail icon] Email   jane@example.com   work   [copy]`.
All three parts are opt in per row; a grid with none lays out, draws and behaves as before.

## Design

- **Lead icon** (`set_lead_icon`): a 16 px glyph in `pal.muted` before the label. The label's
  cell moves right by `LEAD_W` (24). With a column that follows the labels, the column is
  `LEAD_W` wider for such a row; with a fixed column (`with_columns`) its width is kept and the
  label gives up the room, so values still line up.
- **Note** (`set_note`): muted text at the row's right, right aligned, first line only. As wide
  as its text, at most `NOTE_SHARE` (0.4) of the value column, elided beyond.
- **Trailing button** (`set_button(entry, Some(IconButton))`): the toolkit's own
  `controls::icon_button::draw` (its subtle box, hover and pressed looks) in a `BUTTON_SIZE`
  (20) square at the row's right edge, centred on the first line (so it may stand 1.5 px
  above and below a one-line row; rows are further apart than that). The `IconButton`'s name is
  its tooltip (`button_over`) and its accessible name (`button_name`).
- **What gives way first: the value.** The parts are cut from the right of the value column,
  with `PART_GAP` (8) before each, so the value's cell is narrower (it wraps or is elided at
  that width, down to nothing in a very narrow grid). The note is capped, so it never reaches
  into the value; when even the button does not fit, the parts shrink to what is left (the note
  first, then the button's width). They never overlap the value, each other or the label.
  `layout_parts` is `layout` with the notes' measured widths; `layout` calls it with none, and
  `measure` calls it with the measured notes.
- **Rectangles** come from `parts(&layout, entry) -> RowParts { lead, note, button }`, computed
  from the row's place, so `Layout` and `Place` gained nothing (both are public structs).
- **Reporting follows the link's:** `hover` also tracks the button (and returns true when its
  hover changed), `button_at` is the hit test (for the hand cursor), a `press` on it arms it
  and leaves the selection alone (a copy button does not clear what is selected), a `release`
  while the pointer is still on it makes a press, and `take_button_press()` gives the row once.
  Moving off it (`hover` or `drag`), or any other press, drops the armed press.
- **Keys:** Enter or Space on the active row presses its button, unless the row is a link (then
  they follow the link as before); Ctrl+Enter presses it on any row. `key` still returns
  `Option<seltext::Action>` (none for these keys): the caller asks `take_button_press`. No
  separate focus ring: the grid is one Tab stop and the keys go to the active row.
- **No accessible nodes** in the grid: a caller builds `a11y::button` from `button_name`.

## API added

`PropGrid::{with_lead_icon, set_lead_icon, lead_icon, with_note, set_note, note, with_button,
set_button, button_name, parts, button_at, button_over, take_button_press, layout_parts}`,
`RowParts`, `LEAD_ICON`, `LEAD_W`, `BUTTON_SIZE`, `PART_GAP`, `NOTE_SHARE`. Only private fields
were added to `PropGrid` and its entries; `layout`, `measure`, `draw`, `value_lines`, `press`,
`drag`, `release`, `key`, `hover` and `clear_hover` keep their signatures and, for a grid with
no parts, their behaviour.

## Verified

Tests in `propgrid_tests.rs`: each part alone and all together (exact cells), a fixed label
column, a capped note, widths from 400 down to 0, negative, NaN and infinite (no overlap, no
negative size, no panic), the value's height asked at the narrower width, `layout` equal to
`layout_parts` with no parts; a grid drawn pixel for pixel as the frozen old `draw` (wrap and
ellipsis, light and dark, 1x and 1.5x), also after parts were set and removed again, and a row
without parts unchanged beside a row with them; the parts inked, the gap before the note empty,
the note flush right; the button's three looks and its hover; the hit square; press, release,
drag-off, other presses; Enter, Space, Ctrl+Enter, link rows; removal; nonsense input.

Specimen: `cargo test -p mdshared-ui propgrid_parts_sheet -- --ignored` writes
`target/specimen/propgrid-parts.png` and `propgrid-parts-150.png` (light above dark; wide at
rest, wide with the button hovered, narrow with it pressed). Run on Windows only; looked at by
the agent, not seen by a person; not run in an application; Linux and macOS not run.
