# K-set: the inline settings page's opt-in knobs and the row with several controls

Eleven asks from mdmail's (formerly Barbican's) settings mock-ups, on `settings::Form` drawn
inline (`Form::inline`). Every one is off until it is set: a form that sets none draws and lays
out as before, pinned by a pixel hash taken on the commit before (`settings::kset_tests`, a page of
shapes with no text in it, light and dark at 1 and 1.5). `Style` is `non_exhaustive`, so its new
fields break no one; the new public enums (`Slot`) are `non_exhaustive` too; no signature changed.

| # | Ask | API |
|---|---|---|
| 1 | Help-row height 54 / 55 | `Style::row_pad_y_help: Option<f32>` (2 x pad + the 34 px of text: 10 gives 54, 10.5 gives 55) |
| 2 | Plain-row pad 5.5 px, height 39 | `Style::row_pad_y: Option<f32>` (2 x pad + the 28 px control; a row is 34 at least) |
| 3 | A quieter search-field edge | `controls::field::FramedField::with_quiet_edge()`, `set_quiet_edge`, `quiet_edge`: the resting edge is the palette's `line`. A field of `Look` flags was not extended (public fields built by literal) |
| 4 | Heading inset | `Style::heading_inset: f32` (heading and description start this far in; 0 is as before) |
| 5 | Segment-track colours | `Style::segment_track: Option<(Rgb, Rgb)>` (fill, edge) of a `neutral_segments` track |
| 6 | Drop-down colours | `Style::dropdown_colours: Option<(Rgb, Rgb)>` (fill, edge); hovered or open, mixed towards the text as the default is |
| 7 | Drop-down width 200 | `Style::dropdown_width: Option<f32>`, held to 40..=600 |
| 8 | Force segments | `Form::show_as_segments(id)`, kept through `set_rows` |
| 9 | Preview label height | `Style::layout_label_h: Option<f32>`, the label line's height under a layout preview (default 16, held to 8..=48; the row grows with it) |
| 10 | Action rows' help line | `Form::describe_action(id, text)`, kept through `set_rows`. Not `Row::help`: `Row::Action` has no field for it and a new field breaks applications that match the row; `help` on an action row stays ignored |
| 11 | A row with several trailing controls | `Form::show_with_controls(id, RowControls)` on an action row; `RowControls::{new, pill, pill_pressable, button, more}` and accessors; `Slot::{Pill, Button, More}`; `Form::slot_rect(i, slot)`, `focus_slot()`, `open_more(id)`, `take_control_press() -> Option<ControlPress { id, slot, item }>`; `TRAILING_MORE_W`, `TRAILING_GAP` |

Item 11 in detail: the overflow button (32 x 28) is held at the row's right edge and the button sits
against it, so rows of a list that lack one control keep the others in their columns (an empty slot,
no shift). The pill follows the label's text and is hidden when there is no room. Each control has a
hit rectangle, hover, and acts when the button comes up on the control it went down on; the button and
the keyboard's Tab stops step through the row's controls before leaving it; Enter and Space act. A
press of the button or a pressable pill, and a menu choice, are `Outcome::Action(id)` (no new `Outcome`
variant: it is not `non_exhaustive`); `take_control_press` says which. Opening the menu is `Redraw`.

Deliberately not here: the dialog's geometry (the paddings and inset are the inline page's), colours
that follow the palette (the caller sets the style again on a theme change), a disabled control, items
in the overflow menu other than words, more than one button.

Open question for the owner of the ask: item 9 ("label area 34 not 33") could not be tied to a number in
the toolkit (the area under the picture is 6 + 16 + 12 = 34 already), so the knob is the label line's
height; pass 17 for one more pixel.

Verified (Windows, release): the pin; geometry and pixels for each knob in light and dark; the new row's
rectangles, columns, pointer, Tab and Shift+Tab, Enter and Space, menu, marks and pixels. The sheet
(`cargo test -p mdshared-ui settings_kset_sheet -- --ignored`, `target/specimen/settings-kset-*.png`) was
looked at by the agent that wrote it, not by a person. Not run on Linux or macOS beyond CI; not run in an
application.
