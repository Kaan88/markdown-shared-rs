# Q8: Undo and Redo rows in a single-line field's edit menu (2026-12-03)

mdmail asked for Undo and Redo in the right-click menu of its single-line fields, now that
`TextField::set_undo` gives them a history (see [k-undo-single-line-fields.md](k-undo-single-line-fields.md)).
`textfield::ContextAction` is a public enum without `#[non_exhaustive]` that applications match
on, and `FieldInput::menu()` returns `Cascade<ContextAction>`, so neither can change. The design
agreed with the application is a second menu beside the first, opt in, in the text area's
`textarea::MenuAction`. With the opt-in off every existing caller gets identical menus, pixels
and outcomes.

- **`TextField::edit_menu()`** and **`edit_menu_labelled(&EditLabels)`** give `Vec<Item<MenuAction>>`:
  Undo, Redo, then Cut (separator before), Copy, Paste, Select all (separator before), the
  grouping of `TextArea::context_menu`. Cut, Copy, Paste and Select all are enabled exactly as
  `context_menu()` enables them; a secret field never offers Cut or Copy. Undo and Redo follow
  `can_undo()` and `can_redo()`, so they are disabled in a secret field. No row has a shortcut hint.
- **A field with undo off has no Undo and Redo rows at all** (not disabled ones). The menu is then
  today's four rows under `MenuAction`, with no separators at all (today's menu has none, so the
  separator before Cut and before Select all belong to the six-row form only). A test compares
  those four rows with a copy of the old code in every state.
- **`TextField::apply_edit_action(MenuAction)`**: Undo is `undo()`, Redo is `redo()`, the rest is
  `apply_context_action`.
- **`impl From<ContextAction> for MenuAction`** and **`MenuAction::context() -> Option<ContextAction>`**
  (`None` for Undo and Redo).
- **One place builds the rows**: `context_menu` now maps the edit menu's four-row form into
  `ContextAction`, so the clipboard rows are not written twice. Its rows are unchanged (the
  existing `old_rows` test compares them with the literal old code).
- **`EditLabels::undo_words(undo, redo)`** (a builder) and `undo_redo()`; English "Undo" and
  "Redo", the words `TextArea` uses. `EditLabels::new` keeps its four arguments, and `ENGLISH`
  is still a const (the two new fields are `Cow::Borrowed`).
- **`FieldInput::undo_rows(bool)` / `set_undo_rows(bool)`**, default off. On, with a field that
  has undo, the menu it opens is the edit menu, held in a second private slot; read it with
  **`edit_menu()` / `edit_menu_mut()`**. `menu()` / `menu_mut()` return `None` while it is open
  (their type cannot change); `menu_open()` covers both. `draw_menu`, `menu_bounds`,
  `edit_menu_bounds`, every key, text, wheel, press, move, release, `cancel`, `close_menu`,
  `deadline`, `tick`, `cursor_at` and the host's `event` / `timer_fired` routing cover both. A
  chosen Undo or Redo is `FieldOutcome::Edited` when the text changed. Ctrl+Z and Ctrl+Y are
  as before. A change of the opt-in applies from the next opening.
- Specimens (not seen by a person when this was written): `cargo test --release -p mdshared-ui
  q8_specimen -- --ignored` writes `target/specimen/q8-field-menu-{light,dark}-{100,150}.png`:
  the opt-in off, then on (Undo and clipboard rows enabled), then after an undo (Redo enabled).

Run: `cargo test --release -p mdshared-ui --features host --lib textfield::` and the CI
commands in AGENTS.md (see the pull request for counts). Not run: Linux and macOS (CI), a real
window in mdmail.
