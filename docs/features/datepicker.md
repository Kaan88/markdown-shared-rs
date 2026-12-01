# A date picker (`datepicker`)

A framed field that shows a date and opens a month calendar in a flyout, with an optional time
field (hours and minutes) beside it. Asked for by the owner; no roadmap id.

## Design

- **Reuse.** The field is `controls::field::FramedField` (its clear button empties the date;
  the text is not editable). The popup is a `flyout::Flyout` and routes presses as one: outside
  closes and may go on, on the field closes and stops. The date and time fields sit side by
  side through `layout::Flex`. The cursor day uses `focus::draw_ring`.
- **Date math.** Days to a date come from `mdshared_app::fmt::Civil::from_unix`; only the
  other way (Hinnant's `days_from_civil`) is written here, in `datepicker/date.rs`, and tested
  against `Civil` across the years 1 to 9999. Arithmetic stops at those ends.
- **Words.** `Labels` holds the month names, the weekday short names, the first day of the
  week, the order of day, month and year in the field and the placeholder, so a translation
  replaces them. `Labels::english` is the default.
- **No clock.** Today is an argument of `press`, `key`, `open` and `draw_popup`
  (`Date::from_unix` with the caller's clock and offset).
- **Keys.** Calendar: arrows by a day or a week, Page Up/Down by a month (Shift: a year),
  Home/End to the ends of the week, Enter/Space pick, Escape closes. Closed field: Enter, Space
  or Alt+Down open. Time field: Left/Right choose the part, Up/Down step round the clock, two
  digits type a part (a digit no second digit could complete is taken alone).

## Deliberately not here

Time zones (dates and times are wall-clock values with no offset), calendars other than the
Gregorian and week numbers, seconds and a 12-hour clock, typing a date into the field, date
ranges, disabled or marked days, and accessibility nodes.

## Verified

Unit and pixel tests in `datepicker_tests.rs` and `datepicker/date.rs` (date math against
`fmt::Civil`, the six weeks for every first weekday, keys including 5000 pseudo-random ones,
hits, press and key flows, the clear button, the time field, drawing in light and dark). The
sheet `cargo test -p mdshared-ui datepicker_sheet -- --ignored` writes
`target/specimen/datepicker.png` and `datepicker-150.png` (light and dark, scale 1 and 1.5).
Run on Windows only; not yet used by an application, and not seen by the owner.
