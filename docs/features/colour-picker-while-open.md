# While a colour picker is open (`settings::Form`, 2026-11-26, `fix/colour-open`, asked by mdplay)

Two follow-ups to the colour row, from mdplay's Look dialog, whose picker card covers three rows:

- `Form::cursor_at` answers `None` while a colour picker is open, as it does with a dropdown
  open: the card may cover a draggable value, and a press there cancels the picker rather than
  starting a drag. It answers as before once the picker closes.
- While a picker is open the keys go to it, so a focused text field draws no caret and no
  selection; it keeps its focus mark (the glow in the paged form and the
  hex field, the underline in the single-page form). The selection stays in the field and shows again
  when the picker closes.

A form never given `show_as_colour` draws and answers as before. Tests (`settings::colour_tests`):
`the_rows_field_shows_no_caret_while_its_picker_is_open` (the row's pixels are the same in both
blink phases while open, and differ again after Escape) and `no_drag_cursor_while_a_picker_is_open`
(the arrow over a draggable value goes while the picker is open and comes back after Escape),
both seen failing without the change. Left for later, from Fable's review: an input-method
composition sent to the row while its picker is open is not shown; hover stays as it was when the
picker opened, as under a dropdown; the caret test does not check that the card leaves the field
uncovered. Not seen by a person.
