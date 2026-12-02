# K-undo: undo and redo in single-line fields (2026-12-02)

mdmail asked for undo in its single-line fields (subject, search, names). `TextArea` already had
undo; `TextField`, `FramedField` and `FieldInput` had none, and Ctrl+Z went to the application.

- **`TextField::set_undo(on)`**, off by default. On, `handle_key` takes Ctrl+Z (undo), Ctrl+Y and
  Ctrl+Shift+Z (redo), the keys the text area uses. Off, those keys are still `None` (the
  application's), so no existing field changes. `FramedField::with_undo()` is the same for a
  framed field, through `FramedField::key`; `FieldInput::key` goes through `handle_key` and
  needs nothing.
- **The history is the text area's**: `textarea::history` is now shared inside the crate (no new
  public type). Typing in one place is one step until the caret moves or a word starts after a
  space; a Backspace run and a Delete run are a step each; paste, cut, deleting a selection and
  typing over a selection are steps of their own. Undo puts the caret and selection back as
  they were. Bounded by `MAX_UNDO_STEPS` / `MAX_UNDO_BYTES`.
- `has_undo`, `can_undo`, `can_redo`, `undo()`, `redo()` for an application's own buttons or
  menu.
- `set_text` and `clear` forget the history, as `TextArea::set_text` does; turning undo off
  forgets it too. **A secret field records nothing**, so no removed part of a secret is kept.
- **Not here:** Undo and Redo in the field's right-click menu. `ContextAction` is a public enum
  without `#[non_exhaustive]`, so a new variant would break applications that match on it.
  This needs an owner decision (a new menu type beside it, or a breaking change at a pin bump).

Run: on Windows, `cargo test -p mdshared-ui --lib textfield` (8 new tests: off by default, word
steps, Backspace/Delete runs and caret moves, paste/cut/typing over a selection, redo dropped
by a new edit, set_text/clear/turning off, secret fields, multi-byte text, and 400 pseudo-random
edits undone to the start and redone to the end) and `controls::field` (1 new test through
`FramedField::key`); the text area's tests still pass. Not run: Linux and macOS (CI), a real
window in mdmail.
