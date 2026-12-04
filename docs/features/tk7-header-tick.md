# A tri-state tick in a table's header (2026-12-04)

Roadmap item TK7. Purge's request TK-7 (`docs/TOOLKIT_REQUESTS.md` in Purge), as settled in the
toolkit's brief and Purge's answers (`docs/TOOLKIT_ANSWERS.md`, "Final, after check").

The styled header (`HeaderStyle`, `SortMark::Chevron`, `draw_header_styled`) and the check column
(`check_column`, `check_box`, `check_hit`, `draw_check`) were already here, and
`a11y::check_box(.., None, ..)` already reported the mixed state. Missing were a box that can
show "some" in the header, a hit for it that never sorts or resizes, the sort direction for UI
Automation, and a recipe for a header over a `Sections` body.

Everything is additive. There is no `HeaderHit::Check` (the enum is exhaustive and
`cursor::of_header` matches it), no field on `Tick` (applications build it with a literal) and
no marker on `Column` (it would break `Column { width: 38.0, min: 38.0, ..check_column(id) }`).
The value type is the one that already existed, `controls::checkbox::State`.

## What was added

| Item | What it is |
|---|---|
| `check::draw_tick_mixed(p, pal, r, Tick)` | The accent fill of an on box with a bar in `on_accent` (quiet fill and `faint` bar when disabled), the same inner focus line as an on box; reads `enabled` and `focused`, never `on` |
| `check::draw_tick_state(p, pal, r, State, Tick)` | Checked and Unchecked are `draw_tick` with `on` set; Mixed is `draw_tick_mixed` |
| `check::draw_tick_state_animated(p, pal, anim, id, r, State, Tick)` | Checked and Unchecked are `draw_tick_animated`; Mixed makes the animator forget `id` and draws at rest, so a change into or out of mixed is immediate and Mixed to Checked never flashes empty |
| `checkbox::State::toggled` | Checked becomes Unchecked; Unchecked and Mixed become Checked. `CheckBox` calls it; the caller runs it for Space and for UIA Toggle or Click |
| `table::draw_header_check(p, pal, cell, State, Tick)` | `check::draw_tick_state` at `check_box(cell)`; nothing in a cell that is not sane. Usable in any cell |
| `table::header_check_hit(&table, header, k, x, y)` | True in the header cell of column `k`, except where a press would take hold of an edge (a resizable left neighbour's 4 px grip), while an edge is dragged, outside the header's height, for a missing column and for NaN |
| `HeaderStyle::skip_untitled_edges(bool)` | No hairline at the right edge of a column with no title; a hot edge still draws in the accent. Off by default |
| `a11y::set_sort(&mut Node, Option<bool>)` | `Some(false)` ascending, `Some(true)` descending (the sense of `Sort::descending`), `None` clears. Works on a `button` and on a `column_header` |

`check::mixed_bar` (crate private) is the labelled check box's bar arithmetic taken out of
`checkbox::draw`, so the two share one definition of its size; `checkbox::draw` calls it and its
output is unchanged.

## Owner decision to confirm: the mixed bar is snapped, in the new functions only

Purge's answer asks for a bar on whole device pixels at any scale. The labelled `CheckBox` keeps
its 0.48-of-the-box bar with rounded ends, pixel for pixel as before (a test compares it with a
copy of the old code, all three states, four palettes, three scales, four looks). So the new
`draw_tick_mixed` (and so `draw_tick_state`, `draw_header_check` and a Sections heading's tick)
snaps its bar, and there are now two mixed-bar geometries in the toolkit, one in `CheckBox` and
one in the tick. An application that pins both will see them side by side. The owner may decide
to snap `CheckBox` too (a change of what it draws, so not done here), or to keep two.

The snap: the bar is `round(7.68 * scale)` device pixels wide and `round(2 * scale)` thick,
centred in the box's device rectangle with an odd pixel left to the right and the bottom, filled
square with `Painter::fill_dev`. So 8 by 2 at 100% (x +4, y +7 in the 16 box, which is
`cy - 1`), 12 by 3 at 150%, 10 by 3 at 125% (2.5 rounds up) and 15 by 4 at 200%. The bar is
square-ended, not radius 1: at 2 px thick a radius-1 end blurs, which is what Purge wants
avoided.

## The recipe: a table header over a `Sections` body

Lay the table out once, at `area.w - 12.0` (the overlay scrollbar's 12 px gutter), and use that
layout for the header and every row. Draw the header at `Rect::new(area.x, y, area.w, HEADER_H)`,
and for entry `i` of the list give each cell `table.cell(sections.rect(area, i), k)`; a group's
heading takes the whole `sections.rect(area, i)`. `Sections::thumb(area)` then returns a track
at `area.right() - 12`, clear of the columns. The gutter is reserved always, so columns do not
jump when a list begins to overflow. `table/header_sections_tests.rs` checks that the cells of
every visible entry match the header's at many scroll offsets, after a group collapses, and
under a sideways shift, and that the track clears the columns. Rows' pointer targets should stop
at `area.right() - 12`, or the scrollbar be hit first, so a press on the track never reaches a row
(the caller's side).

Sortable headers stay a `button` with `a11y::set_sort`; UIA shows the direction only as the ARIA
property `sort=ascending` or `sort=descending`, so keep the direction in the label too ("Sort by
Size, descending"). The header tick's node is
`a11y::check_box("Select all in this list", author, rect, None, disabled)` for mixed.

## What stays the caller's

Which rows make the tick on, off or mixed (eligibility), the focus order of the tick before the
sort buttons, Space and the UIA Toggle mapping (both call `State::toggled`), the hover fill of
the tick's cell, and the rows' pointer targets.

## Verified

Tests, one file for each acceptance point, none depending on a font width:

| Point | File |
|---|---|
| 1, look | `check_mixed_tests.rs` (states equal `draw_tick`; the mixed corner, bar, disabled and focus pixels; the bar on whole pixels at 1, 1.25, 1.5 and 2; nothing outside the box; nonsense rectangles), `table/header_check_tests.rs` (`draw_header_check` equals `draw_check`; over a styled header) |
| 1, `CheckBox` unchanged | `controls/checkbox_toggled_tests.rs` (against a copy of the old `draw`) |
| 1, hit | `table/header_check_hit_tests.rs` (centre and right edge at index 0; false in a left neighbour's grip, outside the header, for NaN and while an edge is dragged; sort and `to_setting` unchanged after a press) |
| 2 | `controls/checkbox_toggled_tests.rs` (`toggled` for all three states; Space and a click run it), `check_state_motion_tests.rs` (on `ManualClock`: frames equal `draw_tick_animated`; Mixed then Checked is Checked at rest on the next frame) |
| 3 | `a11y_sort_tests.rs` (`set_sort` on `column_header` and `button`; the `column_header` test in `a11y_tests.rs` is unchanged) |
| 4 | `table/header_sections_tests.rs` |
| `skip_untitled_edges` | `table/skip_untitled_tests.rs` (the pixel is `pal.bar` after an untitled column and `pal.line` after a titled one, at 1 and 1.5; default style unchanged) |

The sheet `table_header_tick_sheet` (`cargo test -p mdshared-ui table_header_tick_sheet --
--ignored`) writes `target/specimen/tk7-header-tick.png` and `-150.png`: the header with the tick
off, mixed and on across and at rest, hovered and focused down, in light, dark and both
high-contrast palettes. The agent looked at both and they read as intended.

`examples/purge_mockup.rs` now draws its group ticks with `check::draw_tick_state`; its look
changes slightly (radius 3 to 4, bar 8 to 7.68 snapped to 8 px at 100%).

Run on Windows, headless: `cargo fmt --all --check`; `cargo clippy --release --workspace
--all-targets -- -D warnings`; `cargo clippy --release -p mdshared-ui --all-targets --features
recycle,media-session,notify,a11y,host,term -- -D warnings`; `cargo test --release -p mdshared-ui
--features recycle,media-session,notify,a11y,host,term` for the filters `table`, `checkbox`,
`check::` and `a11y::sort_tests`; `bash .github/scripts/check-catalogue.sh`. Not run: the rest
of the CI commands (the whole workspace tests, the `host`-only, preview server and no-defaults
builds, the Linux and macOS jobs). Not done: the UI Automation example and script
(`examples/purge_shape.rs`, `tests/uia/purge_shape.ps1`: a tri-state "Select all" tick and
`set_sort` on a header), so UIA Toggle on the mixed tick and `sort=ascending` in AriaProperties
are not run on Windows; the node builders are tested at the AccessKit level only. Not seen by a
person. Not tried with Narrator.
