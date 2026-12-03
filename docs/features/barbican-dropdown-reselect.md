# A drop-down that reports a re-pick, and one with no choice yet (`dropdown`, 2026-12-03, Barbican)

mdmail asked for "a Dropdown with no initial selection, or one where activating the
already-selected option still fires, so reminder and custom-repeat choices can drop their extra
placeholder entries." The case: a reminder list "None, 5 minutes before, 1 day before,
Custom...". Choosing "Custom..." opens a dialog. With "Custom..." already chosen, picking it
again reported nothing, so the user could not reopen the dialog, and mdmail put an extra entry
in and took it out.

## API (all additions; nothing existing changes)

- `Dropdown::reselect(bool) -> Self` (default off) and `reselects() -> bool`. On, choosing the
  chosen option from the open list (a click on its row; Enter, Space, F4, Alt+Up or Alt+Down on
  it) reports `Outcome::Changed(i)` with the same index, and with `host`
  `InputOutcome::Chosen(i)`. The list closes, as for any pick.
- `Dropdown::with_placeholder(text) -> Self`, `placeholder() -> Option<&str>`, `has_choice() -> bool`.
  The closed field shows `text` in the muted colour until a pick (or `select`).

## Decisions

- **Same outcomes, no new variants.** `Outcome` is not `#[non_exhaustive]`, so a variant would
  break an application's exhaustive `match`; `InputOutcome` is `#[non_exhaustive]` but a new
  variant would still be a second thing every caller must handle. A re-pick is exactly "the
  option at index i was chosen", so it reuses `Changed(i)` and `Chosen(i)`. An application that
  acts on those needs no new arm.
- **Only picks from the open list re-pick.** Closed Up, Down, Left, Right, Home, End and a letter
  move the choice, so they never choose the same option and are unchanged (tested, and a random
  run compares on and off). Escape, Tab and a press outside the list still close with
  `Outcome::Closed`. A press on the chosen row released elsewhere chooses nothing.
- **Placeholder without touching `selected() -> Option<usize>`.** While nothing is chosen
  `selected()` and `selected_value()` are `None` and `selected_label()` is empty, the answers a
  drop-down with no options already gave, so a caller that handles those is right. No row is
  ticked or highlighted in the open list, no lead dot shows on the field, and any pick of any
  row is reported (even the index `new` started from), by click, Enter or host. The `selected`
  argument of `new` is still where Up, Down and the first arrow in the open list start from.
  After the first pick it is an ordinary drop-down; there is no "clear".
- **Settings dialog:** not added. `settings::pages::Item::dropdown` and `Form::show_as_dropdown`
  draw their own choice rows and do not wrap `Dropdown<T>`; a row's value is the dialog's, so a
  re-pick has no meaning there (the row sets a value, it does not run an action).

## Default unchanged

- With neither opted in, `Dropdown` takes the same paths as before: the new fields default to
  `reselect = false`, `chosen = true`, no placeholder, so `commit` keeps its test `k != selected`.
  The old tests (including the frozen-copy pixel tests for the settings dialogs and the dot
  field) pass untouched.
- New tests: the default and `reselect(false)` give `Closed` for every re-pick route; the field
  and open list draw the same pixels as a drop-down with `reselect(true)`, in four palettes and
  four looks; a seeded random run of keys and clicks differs between off and on only where off
  says `Closed` for a pick, and then on says `Changed` of the same index; the closed-key script
  gives equal answers.
- Placeholder pixels, light, dark and both high contrast, at scale 1 and 1.5, are compared as
  two renders, not by colour: the same words as a label and as a placeholder ink the same
  pixels and differ in colour; a dotted placeholder field equals the undotted one.

## Run

See the commit. Specimen: `cargo test -p mdshared-ui dropdown_reselect_sheet -- --ignored` writes
`target/specimen/dropdown-reselect.png` and `-150.png` (light, dark, high contrast light; plain,
hovered with a dot on a later option, focused, disabled, chosen). Looked at by the agent, not seen by a person. Not run: Linux and macOS.
