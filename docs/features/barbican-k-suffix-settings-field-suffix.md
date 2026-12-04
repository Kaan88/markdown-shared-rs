# A Show/Hide word and a button on settings text rows (K-suffix, 2026-12-04)

mdmail ask 3b of 2026-12-04. mdmail's AI settings page has an API-key row: a secret text row that
should show a Show/Hide word inside the box and a "Test connection" button after it. It
switched the row to plain text to show the key, which made the key copyable and undoable. This
piece puts both parts in the form and keeps a shown key secret underneath.

## API added

- `settings::FieldSuffix` (`#[non_exhaustive]`, `Default`, `Clone`, `PartialEq`): `new()`,
  `button(word)`, `show_secret(show, hide)` (an empty word means no part), `button_text()`,
  `show_secret_words()`.
- `Form::show_with_suffix(id, FieldSuffix) -> bool`: marks a text row by id; kept through
  `set_rows`; a second call replaces the mark; `FieldSuffix::default()` removes it; true when a
  text row with that id exists.
- `Form::is_secret_shown(id)`, `Form::set_secret_shown(id, on) -> bool` (works with no Show part,
  for Ctrl+Shift+U or hiding on a page change; false for a non-secret or unknown row),
  `Form::focused_text_id()` (the text row whose box has the keyboard).
- `Slot::Field` and `Slot::ShowSecret` (`Slot` is `non_exhaustive`). The button is `Slot::Button`,
  so `take_control_press()` gives `{id, Button, None}` after `Outcome::Action(id)`.
- `TextField` gained a `pub(crate)` shown flag and a private `masks()` (secret and not shown), used
  wherever a secret only hides its text (display, double click, preedit, drawing, the masked byte
  mapping). `secret` stays where the value must not leave the field: undo, export, Copy and Cut,
  paste cleaning and the redacted `Debug`. `replace_as_step` uses neither.

All new logic is in `settings/suffix.rs` (marks and shown ids in one private struct `Suffixes`);
`settings.rs`, `trailing.rs` and `text_edit.rs` have one-line hooks.

## Behaviour

- Geometry: `control_rect` stays the text box, `TEXT_W` wide; the button sits `TRAILING_GAP` after
  it with its right edge where an unmarked box ends. The Show word is inside the box's right end,
  3 px in, 6 px shorter than the box, as wide as the wider of its two words; the text stops 6 px
  before it. Both are centred on the box, not on the help line.
- Tab order: field, Show word, button, next row; Shift+Tab back. Enter and Space act. While a part
  has the keyboard the field has not: typed keys are `Unused`, Up and Down leave the row,
  `focused_text_id()` is `None`, the edit menu and `set_preedit` refuse. A click in the text,
  `focus_row` and the context menu put the keyboard back in the box.
- A shown key still refuses Copy and Cut, has no undo and records no history (mdmail accepted this
  on 2026-12-04; no opt-in). Its accessibility node should stay `a11y::text_input(.., secret=true)`.
  No `a11y::toggle_button` was added: use `a11y::button` with the word that is drawn.
- Disabled rows have deaf parts (the button is faded with the box), plain, colour and combo rows
  have none, and a Show word on a row that is not secret is neither drawn nor a stop.
- A form without a mark, or with a mark on a non-text id, draws byte for byte as before.

## Departures from the brief

- A pointer press on the Show word leaves the keyboard in the box (the brief would move it to the
  word), so typing goes on after the click. Keyboard Tab to the word still puts the keyboard there.
- The disabled button is faded by the suffix's own code: the form's `fade_disabled` covers only
  `control_rect`, which does not include the button.
- Combo rows are excluded as colour rows are.

Out of scope: `settings::pages`, `FramedField`, several buttons, icons.

## Verified

Run on Windows: `cargo test --release -p mdshared-ui` suffix and textfield tests (35 suffix tests
and 5 shown-secret tests: geometry as relations, hit testing, shaped route, keyboard, disabled,
shown state through `set_rows`, Copy/Cut/undo refused, pixel identity of unmarked forms, light,
dark and both high-contrast palettes at scale 1 and 1.5, nonsense input and a seeded random walk),
the specimen sheet `settings_field_suffix_sheet` (looked at by the agent: light, dark, hc-light,
hc-dark at 100% and 150%), and the commands in AGENTS.md.

Not run: Linux and macOS (CI), a real window, a screen reader, an input method over the box. Not
seen by a person: the look of the in-box Show word and the focus ring on it, which touches the
box's edge.
