# Check boxes, row codes and status lines on settings rows (K-check, 2026-12-04)

mdmail ask M3c of 2026-12-04. mdmail's AI settings page covers the form's switch with its own
check box and paints test results over the help line. This piece puts both in the form. Stacked
on K-suffix (PR #243): the Test result of an API-key row sits on a text row that has a suffix.

## API added (all on `settings::Form`; no new public type)

- `show_as_checkbox(id) -> bool`: the toggle row `id` is drawn as `controls::checkbox::draw`
  (empty label, 18 px). True when the form has such a toggle row now.
- `show_as_switch(id) -> bool`: takes the mark off again.
- `set_row_code(id, text) -> bool`: a muted Mono 11.5 text on the label's line, ending 12 px before
  the control (switch or box). Empty text removes it. Toggle rows only; false for any other row.
- `set_status(id, Option<(String, menu::ChipTone)>) -> bool`: a status line in the row's help slot.
  `None` or an empty text removes it. True when a row with that id exists.

All kept by id through `set_rows`, all off by default; no getters. State is one private struct,
`Checks`, in `settings/check_status.rs`; `settings.rs` has one field and one-line hooks.

## Behaviour and decisions

- `control_rect` of a check-box row is the 18 by 18 box (a switch's is 40 by 20), right edge at the
  switch's right edge, centred on the row. The row is as tall as a switch row. mdmail's own overlay
  over this form must go when it adopts the mark.
- A press anywhere on the row flips it (as an HTML label does); cancel or a release elsewhere does
  nothing. Enter and Space flip it, as for every control row; Left and Right return `Unused`
  (a switch takes them as off and on). This differs from `CheckBox::key`, which takes Space only.
- Looks come from `ChoiceLook` (hover, press, focus, disabled) with `high_contrast` false, as the
  form's `set_high_contrast` changes nothing `draw` draws. A disabled box is not faded again.
- No motion: `draw_animated` draws the box as `draw` does on every frame.
- The code takes its room from the label only (never the help line), leaves the label 40 px, and is
  at most 43 % of the row; it is cut at the column.
- Help slot order: note (none), disabled reason, status, `describe_action` or the row's help. A
  status makes a row as tall as one with help. Ink: muted for Neutral, the information bar's
  severity ink (`infobar::severity_colors_in`) for the others. `ChipTone` is reused. The text is drawn as given, one line: redact secrets first.
- On a text row with an M3b suffix the status is under the label, left of the box; the suffix
  parts are centred on the box, so a taller row changes none of their sizes, hits or slots.
- A note wins over every mark. A row that comes back as another kind keeps its mark and draws
  nothing from it. Decorate pattern: after `set_rows`, mark or unmark every toggle row and call
  `set_status` (`Some` or `None`) on every row it may have touched.

## Departures from the brief

- `set_row_code` and `set_status` keep nothing for a row that is not there (or not a toggle), so a
  stale id does not pile up; the brief did not say.
- An empty status text counts as `None`.
- Tests compare pixels in `ctrl.inset(-8)` (`-7` beside the bottom hairline) against a direct
  `checkbox::draw`; the dialog's specimen window is small so its lower rows scroll out.

Not here: a new row kind, a mixed state, a glyph, a reserved status line, motion, `settings::pages`.

## Verified

Run on Windows: 21 tests in `settings/check_status_tests.rs` plus the no-mark lines added to
`row_marks_tests.rs` (pixel identity of unmarked forms in light, dark and both high-contrast
palettes at scale 1 and 1.5, inline and dialog; checkbox pixels against `checkbox::draw`; hits,
keys, cancel; looks; animated; status order, tones, heights; the suffix-row case; codes; nonsense
and a seeded walk), and the specimen sheet `settings_checkbox_status_sheet` (looked at by the
agent). Not run: Linux and macOS (CI), a real window, a screen reader. Not seen by a person.
