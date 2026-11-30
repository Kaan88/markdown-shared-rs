# A number field with step buttons (`mdshared_ui::controls::number`, 2026-11-30)

`controls::number::NumberField` is a spin box: a framed field, drawn as `controls::field`
draws its frame (the accent edge and bottom line when focused, the error ink with a message
under the box, the line when disabled), with an up and a down button sharing a column at its
right. It holds a least, a greatest, a step and the committed value as `f64`, with whole
numbers or a fixed number of decimals (never fewer than the step and the least need, so every
step shows: 0.25 shows two). An infinite end is open (the greatest finite number).

Decisions worth keeping:

- **Typed text is free until it is committed.** Enter and a lost focus (`commit`, the
  caller's call on blur) read it; a number is clamped to the range and rounded to the
  decimals, anything else reverts to the value. Escape puts typed text back and is the
  caller's when there is none, so a dialog still closes; Enter with nothing typed is the
  caller's too, so a default button still fires. Typed values are not snapped to the
  step, as WinUI's `NumberBox` does not.
- **Steps land on the grid `least + n × step`** and start from the typed text when it reads as
  a number, so 7 in a field stepped by 5 goes up to 10 and down to 5. Up/Down step,
  PageUp/PageDown step a page (ten steps unless `page_steps`), the wheel at least one step a
  notch, a button press one step at once. The kind of step is `slider::Step`.
- **A button press steps on the press**, as Windows' spin buttons do, and the button is held
  until the release for its pressed look. Repeating while held needs a clock and is the
  caller's (`step_by` on its own timer).
- The button at the end the value has reached is drawn faint and takes no hover.
- Text editing, selection and the edit menu are the `textfield::FieldInput` route, through
  `input_area` (which leaves the button column out) and `field_mut`.

Deliberately not here: hold-to-repeat, dragging the value (`settings::Form::make_draggable`),
expressions, a unit suffix, locale digit grouping (a comma is the decimal point only when there
is no full stop), a logarithmic scale, motion, a `host` wiring and the accessible node.

Run: the module's tests (debug and release), the CI lines that touch `mdshared-ui`,
`check-unsafe.sh` and `check-catalogue.sh`, on Windows. The sheet
(`cargo test -p mdshared-ui number_sheet -- --ignored`, `target/specimen/number.png` and
`number-150.png`, light and dark at scale 1 and 1.5) was looked at by the agent that wrote it,
not by a person. Not run in an application or a window; compiled and tested on Linux and macOS
only by CI.
