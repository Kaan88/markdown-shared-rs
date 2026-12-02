# A time list for the date picker (`datepicker`)

An opt-in list of times for the date picker's time field, a 12-hour clock, and an "Add a time"
link with a "No time" row to add a time to a date-only picker and take it away again. Asked for
by `mdmail` from its mock-up (the time list, and adding and removing a time); no roadmap id.

## API

All of it is new; no existing signature, field or enum changed. A picker that is not given a
`TimeList` draws, lays out and answers as before.

```rust
TimeList::new()                          // 15 minute rows, 24-hour clock, no row, no link
    .with_step(minutes: u16)             // 0 is 15; above 720 is 720
    .with_twelve_hour(on: bool)
    .with_suffixes(am, pm)               // the words after a 12-hour time
    .with_no_time_row(label)             // a first row that takes the time away
    .with_add_link(text)                 // the link a picker with no time shows
    .with_add_default(time: Time)        // what the link adds, instead of the next row
// getters: step, twelve_hour, no_time_label, add_label, add_default
// pure: rows, time_of(k), row_at_or_after(time), next_after(time), format(time)

DatePicker::with_time_list(self, TimeList) -> DatePicker
DatePicker::{time_list, set_now(Time), now, time_list_open, time_menu}
DatePicker::open_time_list(&mut self, r: Rect) -> bool
DatePicker::time_key_in(&mut self, key, mods, r: Rect) -> Outcome
DatePicker::{time_list_pointer(x, y) -> bool, time_list_wheel(x, y, dy) -> bool}
draw_time_list(p, pal, &mut DatePicker, area)
TIME_LIST_W (104), DEFAULT_STEP (15), MAX_STEP (720)
```

Existing methods that now also serve the list (only when it is open or the picker has one):
`parts` (the cell is `TIME_LIST_W` wide, and a time-less picker with a link has it too), `press`,
`key` and `time_key` (the open list takes the keys and presses first), `is_open` (true while the
list is open), `close`, `set_time(None)` and `open` (each closes the list), and `draw` (draws the
field or the link).

## Design

- **Reuse.** The list is a `menu::Menu` placed with `Around::Clear`, the way
  `dropdown::Dropdown::open_menu` places its list: under the field, left edges level, above or
  at the side where there is no room, ticked and highlighted row brought into view, scrolling.
  The field is `dropdown::field`, the settings dialog's drop-down field, so the pixels are the
  drop-down's (a test draws a `Dropdown` over the same ground and compares every pixel of the
  cell). The part being edited keeps its highlight, drawn under the text as the old field did.
- **`Menu` is now `Clone`.** `DatePicker` is `Clone` and now holds an open `Menu`; the derive was
  added to `Menu` (a new trait impl, nothing else of it changed).
- **The time of day comes in by `set_now`,** a stored argument, not a clock. Only the link and
  `open_time_list` on a picker with no time read it. `press` and `time_key` have fixed
  signatures and no room for a new argument, and the app already calls a setter for the time.
- **Rows.** A row every `step` minutes from midnight. The highlighted row is the time's own
  (ticked) or the first row after it (not ticked); after the last row it is midnight. The link
  adds the first row strictly after now (09:30 gives 09:45; 23:50 gives 00:00).
- **Outcomes.** `Outcome` and `TimePart` are not `#[non_exhaustive]`, so there is no new
  variant. A row picked is `Changed` (`Closed` when it is the time already); a press that
  opens the list is `Opened`; the link adds a time and opens the list and answers `Changed`,
  because the time changed, and `is_open` tells the caller the list is open.
- **Removing a time: a "No time" row, not a clear x.** The date field already has a clear x,
  but the time field is a drop-down field with its arrow at the right; a second button would
  have to take room from 104 px and carry its own hit, hold and focus state. A row costs none
  of that, the keys reach it (Home, or Up from the first time), and a drop-down already has
  "none" as a row. With a link, the link is back after it is picked.
- **Keys.** Closed: as before (`time_key`); `time_key_in` adds Enter, Space and Alt+Down, which
  open the list or, on the link, add a time. Open: Up, Down, Page Up, Page Down move the
  highlight and stop at the ends, Home and End go to the ends, Enter and Space pick, Escape
  closes, Tab closes and is left to the caller.
- **A 12-hour clock is how the time is shown.** Typing and stepping still use the 24-hour
  clock's hours; the words "AM" and "PM" are the caller's (`with_suffixes`).

## Deliberately not here

The list's enter animation (no `_animated` variant), the list following its field after a
resize or a scroll (close and open again), typing with a 12-hour clock's hour numbers, seconds,
a link that fits more than about 100 px of text (it is elided), and a hover look on the link.
The highlighted row comes into view at the foot of the list, as a drop-down's does, not in its
middle.

## Verified

Windows, debug build. `cargo test -p mdshared-ui --lib datepicker`: 44 passed, 2 ignored (the two
sheets). The whole `--lib`: 1971 passed, 67 ignored. Tests (in `datepicker/timelist_tests.rs`):
the list opens scrolled to and highlighting the time, with times off the rows; the rows against
a slow search for every minute and for steps 1, 5, 7, 15, 30, 60 and 720; the next quarter after
now; a caller's default; pick by click and by keys; Escape, Tab, and presses away; the pointer
and the wheel; 12-hour text and the words; adding and removing a time; typing as before; the
calendar and the list never open together; the field against a `Dropdown` pixel for pixel; the
unchanged default (the old `draw` frozen in the test, compared over both palettes, both scales,
every look, with and without a date and a time, and with the calendar open; the old answers and
layout); nonsense (NaN, infinities, huge rectangles, empty words, a 1440-row list); 6000
pseudo-random events. The sheet `cargo test -p mdshared-ui --lib datepicker_time_list_sheet --
--ignored` writes `target/specimen/datepicker-time-list-{light,dark}[-150].png`. Clippy with
`-D warnings` passes for `mdshared-ui` and with `--features host`; `check-catalogue.sh` passes.

Not run: Linux and macOS, the release builds, the rest of CI's ten commands, and any
application using it. The sheet was looked at by the agent that made it and not seen by a person.
