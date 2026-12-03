# Q3: Undo in the toolkit's own fields (2026-12-03)

mdmail asked for undo in the fields that belong to the toolkit, not to the application: a
settings form's text rows, the command palette's query box and a menu's filter field. It was
agreed with mdmail that their right-click menus get the Undo and Redo rows too, so every field
menu in the application matches. This builds on [q8-field-undo-rows.md](q8-field-undo-rows.md)
(`TextField::edit_menu`, `MenuAction`, `FieldInput::undo_rows`) and on the field's own undo
(`TextField::set_undo`, [k-undo-single-line-fields.md](k-undo-single-line-fields.md)).

Everything is opt in and off by default. With the switches off, keys, menus, outcomes and pixels
are what they were.

## Settings forms (`settings::Form` and `settings::pages::Form`)

Both forms hold their text rows' `TextField`s themselves and take the keys and the right-click
menu from the host, so the host draws and routes the menu (`context_menu(at)` returns items, the
host shows them and passes the chosen one to `apply_context_action`). The form draws and routes
no popup of its own for a text row. So the new menu is additive, beside the closed one:

- **`Form::set_undo(on)`, `Form::undo(on)` (builder), `Form::has_undo()`** turn on
  `TextField::set_undo` for every text row, and for rows that arrive later with `set_rows` /
  `set_pages`. Ctrl+Z, Ctrl+Y and Ctrl+Shift+Z in a focused text row then reach the field through
  `Form::key`, which already reports a text-changing key as `Outcome::Changed { id, value:
  Value::Text(..) }` and updates the row: an undo is reported exactly as a typed edit is. A key
  that changes no text (nothing to undo) is `Outcome::Redraw`. With undo off those keys are
  `Outcome::Unused`, as before.
- **`Form::edit_menu(at) -> Option<Vec<Item<MenuAction>>>`**: the same rules as `context_menu`
  (the field at `at`, or the focused one for `None`; `None` while a dropdown is open; the
  field takes the focus). With undo on, Undo, Redo, then Cut, Copy, Paste, Select all, as
  `TextField::edit_menu_labelled`; Undo and Redo are disabled while there is nothing to undo or
  redo, and in a secret row. With undo off it is the four rows of `context_menu`, same words and
  enabling, under `MenuAction`. The flat form words it by `set_edit_labels` (use
  `EditLabels::undo_words` for the two new rows); the paged form keeps the field's own English
  words, as its `context_menu` does. The flat form's open colour picker's hex field answers with
  its four rows and no Undo (the hex field has no history).
- **`Form::apply_edit_action(MenuAction) -> Outcome`**: Cut, Copy, Paste and Select all are
  `apply_context_action` itself; Undo and Redo go to the focused text row and report `Changed` with
  the row's new text (or `Redraw` when only the selection moved, `None` when there was nothing
  to do, undo is off, the row is secret, or a popup is open).
- `context_menu` and `apply_context_action` keep their signatures and behaviour, typed on
  `ContextAction`. The two forms share the code through the existing `text_edit_methods!` macro.
- A row's history belongs to its field: `set_value`, and `set_rows` / `set_pages` with a changed
  value, start it afresh, as they already replaced the field. The colour picker's hex field has
  no undo and the frozen single-page copy (`settings/frozen.rs`, tests only) is untouched.

## Command palette

`Palette::set_undo(on)` and `has_undo()`. The query box is a `TextField` and a `FieldInput`
inside the palette, and the palette draws and routes the box's menu itself. So undo is
turned on in both: the field (Ctrl+Z, Ctrl+Y, Ctrl+Shift+Z through `key` and `key_with_menu`,
reported as `Outcome::QueryChanged` as typing is, the list ranked again) and the input's
`undo_rows`, so the menu on the `pointer_press` route opens with Undo and Redo above the four
rows, and a chosen one is `QueryChanged` too. `open` and `set_query` start the history afresh.
Nothing new is public to route: `edit_menu_open`, `edit_menu_bounds`, `draw` and `draw_presence`
already cover either menu. Off, the menu is the four rows in the old slot.

## Menu filter field

`Menu::with_filter_undo()` / `set_filter_undo(on)` (call after `with_filter`; a menu without a
filter is unchanged). The filter's `FramedField` gets `TextField::set_undo`, so Ctrl+Z and Ctrl+Y
through `filter_key` give `FilterKey::Edited`. The menu has no right-click menu for its filter:
the application routes the field's pointer with a `FieldInput` of its own, and turns on that
input's `undo_rows` for the rows. So nothing was added for a menu, as asked. Cascades have no
filter field. `set_query` and Escape's emptying start the history afresh.

## Secret rows

#194's rule holds: a secret row records nothing, so Ctrl+Z is `Outcome::Redraw` with the text
untouched, and in `edit_menu` the Undo and Redo rows are present but disabled, and
`apply_edit_action(Undo)` does nothing.

## Verified

Tests (`settings/undo_tests.rs`, `palette.rs`, `menu_kmail_tests.rs`): per surface the keys,
the reported outcome, the menu rows, Undo applied from the menu, the default (keys unused, the
menu the old four rows, no separators), secret rows, `set_rows` / `set_pages` keeping the switch,
and the flat and paged forms drawing the same pixels with the switch never touched, set off or
on. Specimen (`cargo test --release -p mdshared-ui undo_specimen -- --ignored`):
`target/specimen/q3-form-undo-{light,dark}-{1,1.5}.png`, a text row's menu with Undo and
Redo both enabled (three typing steps, one undone). Not seen by a person.

Not run: Linux and macOS (CI), a real window in mdmail.
