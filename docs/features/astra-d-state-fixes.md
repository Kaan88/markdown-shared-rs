# Seven state fixes from a review (D2 to D8)

Each finding was read in the code and given a test that failed before the fix. All changes are
additive in behaviour terms: no signature, public field or enum variant changed, and the default
drawing is untouched. What changed is what a few calls do in a state they were never meant to
meet.

- **D8, `Drag::card_image` panicked.** With an area at a fractional origin (`x = 0.2`, width 120)
  and a card as wide as the area, `hi - lo` rounded so the card "fit", but `hi - len` came out
  below `lo`, and `f32::clamp` panics on reversed bounds. The upper bound is now never below the
  lower one (`dnd.rs`). Tested on that case and a sweep of origins and equal or near-equal sizes.
- **D2, an open drop-down or menu button let events through.** `Event::MenuKey`, `Event::Text`
  and `Event::Preedit` came back `Unused` while the popup was open, so an editor underneath could
  open a second menu or receive IME text. `Dropdown::input_event` and `MenuButton::input_event`
  now take them (`Taken`) while the popup is open, as `TextArea`'s hosted route does for its edit
  menu; closed, they are still `Unused`. The routing docs say so.
- **D3, a secret field's history.** With undo on, typing `abc`, making the field secret,
  replacing it with `xyz` and undoing deleted `xyz`, and redo put `abc` into the secret.
  `TextField::set_secret(true)` now forgets both the undo and the redo steps.
- **D4, a stale time list.** An open time list kept the rows of the old settings, so choosing the
  visible 00:15 row of a replaced 30-minute list committed 00:30; `set_time(Some(..))` left the
  old time ticked, and Enter could restore it. `DatePicker::with_time_list` now closes an open
  list, and `set_time` closes it when the time changes (the same time keeps it).
- **D5, a drag on a row disabled mid-drag.** `Form::set_disabled` during a slider or number drag
  left the drag live, so more motion wrote the value of a disabled row, and Escape rolled it
  back. The drag is now frozen once the row is inert: no more motion, no rollback; the release
  still reports a change made before.
- **D6, `open_more` on a disabled row.** It succeeded, and Down or Enter then chose items of a
  row that is not a control. `Form::open_more` and the menu opener now refuse inert rows
  (disabled or note).
- **D7, a stale overflow menu.** An open "..." menu is a copy of the row's items, so after
  `Form::show_with_controls` replaced the controls, Enter reported an index of items that no
  longer existed. Replacing a row's controls (when they differ) now closes that row's open menu.

**Run.** On Windows: the new tests (each also run against the code before the fix, where it
failed), the library tests with and without `host`, clippy with and without `host` and `a11y`.
Not run on Linux or macOS. Not seen by a person.
