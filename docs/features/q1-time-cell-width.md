# A width of the caller's for the date picker's time cell (`datepicker`)

An opt-in width for the time list's cell, so a picker fits a narrow row. Asked for by `mdmail`:
"DatePicker time list: a cell no wider than 76 px, or a caller-set width (the task panel's 232 px
row can't fit a full date plus the 104 px cell)." No roadmap id.

## API

All of it is new; no existing signature, field or enum changed. A picker that is never given a
width lays out, draws and answers as before.

```rust
DatePicker::with_time_cell_width(w: f32) -> DatePicker   // builder; the time list's cell is w wide
DatePicker::time_cell_width() -> Option<f32>             // what was set, after the least applied
TIME_LIST_MIN_W: f32 = 72.0                              // the least width
```

- The width is the cell of a picker with a time and the place of the "Add a time" link alike;
  `parts`, the hit test, the open list's anchor and minimum width all follow it. The date field
  takes the rest of the row. It does nothing on a picker with no `TimeList`.
- A `w` below `TIME_LIST_MIN_W` is raised to it; a NaN or infinite `w` is ignored (the default
  104 px stays). A wider `w` is allowed, and a row too narrow for it leaves the date field none.

## Legibility: how text that does not fit is handled

Two things, and the choice is documented on the method. A cell narrower than `TIME_LIST_W` (104)
draws the time with an 8 px left margin instead of 11 and gives the text `w - 32` px instead of
`w - 36`; the arrow stays where it was. A 24-hour time ("00:00" to "23:59", checked for every
minute) is at most 40 px wide, so it shows whole from 72 px up, which is why 72 is the least.
Text that still does not fit, a 12-hour time such as "12:30 PM" at 76 px, is cut short with an ellipsis by the
painter at the room the cell has; a 12-hour clock wants about 96 px. The format is not
shortened for the caller. A cell of 104 or more is drawn by the unchanged code path.

## Default unchanged

`time_cell_w` is a private field that defaults to `None`, and `parts` falls back to
`TIME_LIST_W`. The existing frozen-draw and layout tests of the time list still pass; new tests
also show that asking for exactly `TIME_LIST_W` draws the same pixels as not asking (both
palettes, keyboard on either part), and that the default text starts 11 px in.

## Verified

Tests (in `datepicker/timelist_tests.rs`): the default unchanged in layout and pixels; the text at
11 px; the cell, the date field and the link at a caller's width; the least, NaN and infinities,
a row narrower than the cell; a press hitting the narrow cell's edges and missing where the old
cell reached; the open list's width and place; every 24-hour time fitting at the least width; the
narrow text margin and the arrow; the link and the keyboard highlight in a narrow cell. The sheet
`cargo test -p mdshared-ui --lib datepicker_time_cell_sheet -- --ignored` writes
`target/specimen/datepicker-time-cell-{light,dark}[-150].png`.

Not run: Linux and macOS, and any application using it. The sheet was looked at by the agent
that made it and not seen by a person.
