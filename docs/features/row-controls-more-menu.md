# The settings row's overflow button: full menu items, or a press the application answers (`RowControls::more_items_full`, `RowControls::more_reported`, 2026-12-02, `feat/row-more-own`)

Asked for by mdmail, whose list rows have a "..." button. The button's menu was only words
(`RowControls::more(&["Make primary", "Remove"])`); an address row needs a check ("Show
images"), a separator, a danger "Remove", a disabled item and a shortcut, or a menu the
application opens itself. Both are opt-in builders on `RowControls`; `more(&[&str])` is the
code it was, drawing and acting as before.

## API added

- `RowControls::more_items_full<T>(items: impl IntoIterator<Item = MarkedItem<T>>)`: the menu
  shows the items as a `Menu` would (`Item::sep`, `checked`, `radio`, `danger`, `enabled(false)`,
  `hint` (a shortcut), `icon`, and the other marked-row builders). The item ids are ignored; the
  index in the given list is the id. `Item::new((), "Remove").danger()` is a `MarkedItem<()>`;
  a plain `Item` goes in with `.into()`.
- `RowControls::more_reported()`: the button is drawn and is a Tab stop as ever, but a click,
  Enter or Space opens no menu and gives `Outcome::Action(id)`, and
  `Form::take_control_press()` gives `ControlPress { id, slot: Slot::More, item: None }`.
  The application opens its menu under `Form::slot_rect(row, Slot::More)`.
- `RowControls::is_more_reported()`; `MarkedItem` gained `PartialEq` (a `RowControls` is compared
  to the empty one to take a mark away) and two crate-private helpers (`with_id`, `label`).

No field, no variant and no signature changed. `Slot` has no new variant. The last of `more`,
`more_items_full` and `more_reported` called on a `RowControls` wins.

## Behaviour

- **Index.** `ControlPress.item` is the index in the caller's list. A separator is not an item
  of its own (`Item::sep` marks the item after it), so nothing counts it; a disabled item
  keeps its index. Its doc now says that `None` for `Slot::More` means "pressed, the
  application's own menu".
- **Disabled** items are not lit, not chosen by click, Enter or Space, and Up and Down skip
  them. A menu of only disabled items opens and chooses nothing. Opening by key lights the
  first item that can be chosen (the word menu still lights item 0).
- The menu closes after a choice, even for a row marked `stays_open`. Headings, sub-menus,
  two-line rows' own activation are not supported by the form's menu.
- `more_items()` gives the labels of the full items, in order; empty for a reported button.
  No items (an empty list) take the button away, as `more(&[])` does.
- `Form::open_more(id)` returns false for a reported button: there is no menu of the form's.
- In reported mode the button is not drawn as open (the form does not know the application's
  menu is up); the application may redraw it as it likes.
- Placement, Tab order, the keyboard ring, hover and the pointer are the same for the three
  kinds of overflow button.

## Run, and not run

Run on Windows: `cargo test -p mdshared-ui --lib settings`, then the whole `--lib`;
`cargo clippy -p mdshared-ui --all-targets -- -D warnings`, also with `--features host`;
`cargo fmt --all --check`; `bash .github/scripts/check-catalogue.sh`. New tests
(`settings/trailing_tests.rs`): the word menu is the same pixels as the menu built by hand
(the old code) and as the same words given as full items, light and dark; full items drawn
(check, separator gap, danger ink, disabled); choose by click and by key with the index in the
caller's list; disabled items cannot be chosen; keyboard opening lights the first choosable;
the reported press (click, Enter, Space, once, no menu); Tab order for both; nonsense
(empty and long labels, NaN column, form not laid out, rows replaced while open).
The specimen sheet is an `#[ignore]` test: `cargo test -p mdshared-ui --lib row_more_sheet
-- --ignored`, writing `specimen/row_more_{light,dark}_{1x,1_5x}.png`.

Not run: the full ten-command CI list (release builds, the other feature sets, Linux and
macOS); no application was built against it. **Not seen by a person**: the sheet was looked
at by the agent only.
