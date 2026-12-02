# Four row marks of the settings form (`settings::Form`, 2026-12-02, `feat/form-row-marks`)

A request from mdmail, whose Settings screen is the single-page `settings::Form` drawn inline
(`Form::inline`). The paged dialog's `Item` already has `disabled(reason)` and `dropdown()`; `Form`
had neither, and had no way to show an empty state or a read-only value. All four are marks on the
form by the row's id, kept through `Form::set_rows` as `show_as_segments` and `describe_action`
are. Nothing was added to `Row`, `Value`, `Outcome` or any public struct: only new methods and a
private field, so an application that matches `Row` without `..` still compiles. The code is in
`settings/row_marks.rs`; `settings.rs`, `inline.rs`, `kset.rs`, `pickers.rs` and `colour_row.rs`
have the few lines that ask it.

## API

```rust
Form::show_as_note(&mut self, id: u32) -> bool
Form::show_as_value(&mut self, id: u32) -> bool
Form::show_as_dropdown(&mut self, id: u32) -> bool
Form::set_disabled(&mut self, id: u32, reason: Option<String>) -> bool
Form::disabled_reason(&self, id: u32) -> Option<&str>
```

Each setter answers whether the form has a matching row now (as `show_as_segments` does).

## How each behaves

- **Note.** The row is one muted line of its label (13 px), with no control and no help line, at the
  padding of a row: 36 px high inline, where a row with a control is 46. It is not a keyboard stop,
  the pointer finds nothing on it, and it reports nothing. Any kind of row with an id can be one,
  and it wins over every other mark on the row. A row of a picture kind (theme cards and the rest)
  that is a note is the line instead of its pictures.
- **Disabled.** Drawn as the paged dialog draws a disabled `Item`: the label in `faint`, the control
  faded (the row's ground over it at 55 %, as the dialog fades a switch), and the reason where the
  help line goes, muted, so the row is as tall as a row with help. The row's own help is not drawn
  while the reason is. It is skipped by Tab, Shift+Tab and the arrows; a press, a drag and a key do
  nothing on it (the form answers `Outcome::None` to a press and `Unused` to a key); the wheel
  scrolls the page over it as over any row and changes no value. `set_value` still works and the
  new value is drawn. `None` or an empty reason enables it again, with the help it had. Marking
  the row the keyboard is on takes the keyboard off it (the next Tab starts from the top); an open
  drop-down or colour picker on it is closed. `focus_row` refuses a disabled row.
- **Value.** A text, number or choice row drawn as the label at the left and the value as plain
  muted text at the right, ending 14 px from the row's edge where a control would end: the text, the
  number with its unit, or the chosen option's words. The label gives way to the value, down to
  40 px. It is as tall as a row with a control, so a row that changes between a field and a value
  does not make the page jump. It is not a field or a button, not a stop, and the pointer finds
  nothing on it. A secret text row is refused: `false`, and nothing is marked. A mark set before a
  row became secret is kept but not drawn.
- **Dropdown.** A choice row is the drop-down even with four or fewer short options. It is the
  mirror of `show_as_segments`: each call takes the other mark off the id, so the later call
  wins. A row drawn as pictures stays pictures.

A note and a value mark on one row also take the later call. A disabled value row is drawn faint
with its reason.

`control_rect(i)` is empty for a note and a value row. The marks work in the dialog form too,
since they change what a row is and not where it stands; they were tested there but the sheet is of
the inline page.

## Choices made

- `set_disabled(id, Option<String>)` over a `disable` and `enable` pair: one call states the whole
  state, and a re-sent `set_rows` carries nothing the application has to repeat. The reason is
  required to disable, as in `Item::disabled(reason)`; an empty one is no reason and enables.
- A value row keeps the height of a control row, a note does not. A note is a line between rows, a
  value is a row whose control has become text.
- The value text is muted (the help line's colour) and 13 px, one step below the 13.5 px label.
- A press already held on a row when it is disabled is not cancelled: its release reports what it
  changed, so a slider's last value is not lost.

## Verified

`cargo test -p mdshared-ui --lib settings`, then the whole `--lib`, on Windows (debug): 240 passed in `settings`, 1970 in the whole `--lib`, none failed; clippy with `-D warnings` on the default and the `host` features, `check-catalogue.sh` exit 0. See the
commit for the counts. `row_marks_tests.rs` has 24 tests: an unmarked form drawn pixel for pixel
as before (light and dark, at 1 and 1.5, with marks on ids the form lacks, on rows of the wrong
kind, and set then taken off), and the existing pins (`kset_tests`' hash of a page, `unchanged.rs`
against the frozen copy) still pass; each public function; Tab, Shift+Tab and the arrows; presses,
moves, releases and keys on each kind of row; the reason against the help line's pixels; value
text and no frame by pixels; the forced drop-down's menu; `set_rows`; the dialog form; nonsense
input and a seeded random walk of marks and events keeping the keyboard off every row that is no
control. An ignored sheet writes `target/specimen/settings-row-marks-{light,dark}[-150].png`
(`cargo test -p mdshared-ui settings_row_marks_sheet -- --ignored`); I looked at them: no clipping,
no text over the control column, the faded controls read as disabled.

Not run: Linux and macOS (the code is platform-independent drawing and was not built there); the
`host` and `a11y` features' tests beyond clippy; an application on top of it. **Not seen by a
person.**
