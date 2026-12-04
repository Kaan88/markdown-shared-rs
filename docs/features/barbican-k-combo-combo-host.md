# The editable combo box, routed in one call, with details, a check and a settings row (K-combo, 2026-12-04)

mdmail ask M3a, moved first with its look. mdmail's Settings > AI "Claude Code model" field was
a stand-in: its own menu, offset to the right and wider than the field, with a muted id column
(the owner called it janky). This piece makes the toolkit's `combo::ComboBox` carry that field:
free text plus a list of suggestions, each with a title and a muted secondary value, drawn as a
drop-down's list is drawn, routed by one call from a host window, and a settings `Form` row that
holds one. Everything is additive: `combo::Outcome`, `combo::Look`, `key`, `press` and the old
drawing are untouched, and a combo box that uses none of the new calls draws what it drew.

## Which value the field shows

A suggestion with a detail is a title for people and a value for the program: "Sonnet 5.5" and
`claude-sonnet-5-5`. **Choosing it puts the detail in the field**; the title is in the list only.
That is the value mdmail saves, and it is what a typed custom id looks like, so a typed id and a
chosen row read the same. A suggestion with no detail puts its title, as every row of a list made
by `ComboBox::new` does. `ComboBox::value(i)` is the text row `i` puts. There is no switch for the
other way: mdmail confirmed this one. The text is matched against both the title and the detail
(ignoring case; a row whose title or detail begins with the text comes first), so "sonnet" and
"5-5" each find it.

## API

In `combo` (no feature needed):

- `ComboBox::with_details([(title, detail), ..])`, `set_suggestions_with_details(..)`: the pairs;
  a pair with an empty title is left out. `set_suggestions(..)` still takes titles only and drops
  the details.
- `value(i) -> Option<&str>`, `detail(i) -> &str`, beside `suggestions()` (the titles).
- `with_check(bool)` / `set_check(bool)`: a check on the row whose value is the text, as a
  drop-down ticks its chosen option. Off by default; with it on every row keeps room for the check.
- `with_undo()` / `set_undo(bool)`: a commit replaces the text as ONE undoable step, with the
  history kept. Without it a commit is `set_text` as before, which forgets the history (and, with
  undo reports on, reports every step `Dropped(Cleared)`).
- `choose(i) -> Outcome`: puts suggestion `i`'s value in the field and closes the list, whether or
  not the list is open and whether or not the row is in `shown()` (the answer to a click on a row a
  screen reader reports). `Committed`; `None` and nothing changed when `i` is out of range.

With feature `host`, in `combo::input` (path `combo::input::host::` for CI's filter):

- `ComboBox::on_event(cx, &mut FieldInput, field, focused, &event) -> InputOutcome` and
  `on_timer(cx, &mut FieldInput, field, name) -> InputOutcome`.
- `InputOutcome` (`#[non_exhaustive]`): `Unused`, `Taken`, `Redraw`, `Focus`, `Edited`,
  `Chosen(usize)` (an index into `suggestions()`, not a row of the filtered list) and `Entered`;
  `taken()`, `redraw()`, `chosen()`. It is a type of its own, not variants of the drop-down's.

In `settings`:

- `Form::show_as_combo(id, [(title, detail), ..]) -> bool`, `combo_open(id)`, `close_combo()`.

## Routing order (`on_event`)

The order of what is on top. (1) An open edit menu gets the event first; the list is closed by
then. (2) The wheel over an open list scrolls it. (3) The pointer over the list moves its
highlight; off the list it goes to the input (a text drag). (4) A left press: on a row it begins
a click; on the arrow it opens or closes the list (`Focus` when not focused); outside it with the
list open it closes it and is taken; on the text the list stays open and the caret moves; outside
with the list closed it is `Unused`. (5) Another button with the list open closes it and is taken,
except a right press on the text, which closes it and opens the edit menu. (6) The release of a row
click is `Chosen(i)`. (7) Keys while focused or open: plain Up, Down, Alt+Up, Alt+Down, F4, Enter
and, with the list open, Escape, Tab, Page Up and Page Down are the list's. Enter on a lit row is
`Chosen(i)`; with none lit it is `Entered`, which is where mdmail runs Translate. Escape closes and
keeps the text and is `Redraw`; with the list closed it is `Unused`, as is Tab. A held Enter, F4 or
Alt+arrow is `Taken` without acting; Space is text. Typed text never goes through the list's key:
it goes to the input, so the input method, the caret blink and the click count see it. (8) The
context-menu key and Shift+F10 with the list open close it and open the edit menu. (9) Everything
else goes to the input through `route_for`, which keeps the host-IME path; a change is `Edited` and
the list follows the text. (10) `Focus(false)` closes the list; `PressLost` of the left button drops
a press and leaves the list open.

`Chosen` and `Entered` are reported separately: picking a row with Enter does not also run the
field, a second Enter does. When the application moves its own focus away, call
`ComboBox::focus_lost()`.

Damage: a highlight or scroll change asks for the field and the list's drawn bounds; an opened or
rebuilt list (placed only when drawn) or an edit menu not placed yet asks for the whole window; a
closed-list edit asks for the field only. It uses its own five-slot `Damage` in `combo_input.rs`
(the framed field's three-slot one is untouched).

## The list, and the settings row

The list is a `Menu<usize>` placed at the field's left, directly under it, at least as wide as the
field, and above it when there is no room below: the same `Around::Clear` placement, row height,
padding, check and muted right column the drop-down's list has (the right column is the menu's
hint column, set without `Item::hint`, which words a shortcut the platform's way). Under the
system's contrast theme `set_high_contrast(true)` lights the row in the accent.

`Form::show_as_combo` keeps a `Row::Text`: free text, `Value::Text`, `Outcome::Changed` with the
text on every edit and on a choice. The row gains an arrow at the right of the field, the text
stops short of it, and the list is the form's open menu, so the pointer, wheel and drawing are the
drop-down's. Typing filters the list (closed when nothing matches); Down, Alt+Down and F4 open it
(Up leaves the box as for any text row); Up and Down move and stop at the ends; Enter, Alt+arrow
or F4 choose; Enter with none lit closes and keeps the text; Escape closes and keeps the text and
is `Redraw`, the next Escape is the form's. Tab closes and moves on. A press on the text closes the
list and puts the caret there. A choice is one undo step with `Form::set_undo`. A secret row is not
a combo; the paged form (`settings::pages`) draws the row as plain text. A right press while the
list is open does nothing until it is closed.

## How mdmail replaces its stand-in

Settings > AI: `form.show_as_combo(AI_MODEL, [("Fable 5.1", "claude-fable-5-1"), .., ("Claude Code
default", "default")])` on the existing `Row::text` row; delete the drawn menu and its id column.
The saved value is the `Value::Text` of `Outcome::Changed`. For a combo of its own (the composer's
Language field): `ComboBox::new(..).with_undo()`, `draw_combo` then `draw_combo_menu(window)` last,
`on_event` in the event arm, `Chosen`/`Entered` as above; drop the early `Control::Language` Enter
arm, guard Escape and the outside-press close with `combo.is_open()`, call `focus_lost()` when Tab
moves focus away. A dialog that closes on Escape must route to the combo first (or check
`is_open()`), as the list's Escape is taken.

## Screen reader

Not part of this piece. When `a11y::editable_combo_box` and `a11y::combo_list` are in the tree,
the node is built from `text()`, `is_open()` and `highlighted()`; `SetValue` is `set_text` (closes
the list, forgets history), Expand is `open(field)`, Collapse is `close()`, a row's Click is
`choose(i)`. (This branch is based on #221, before that work; the module doc line naming the old
`a11y::combo_box` is left for it.)

## Verified

Run, on Windows: `combo` tests (route order and every `InputOutcome`, `choose`, undo as one step
and its step ids, details filtering, the check row against the drop-down's list pixel for pixel,
the flip above, high contrast, damage), `settings` tests (the form's combo row: open, filter,
choose by click and keys, free text, Escape keeps text, Tab away, press on the text, undo, high
contrast, flip above), the specimens in `target/specimen/m3a-combo-*.png` (light, dark and both
high-contrast palettes at 100% and 150%, a list below with a check, a list flipped above, a
settings row), looked at by the agent. None of the tests reads a font's width.

Not run: the `on_event` and `on_timer` wrappers themselves (no `Cx` outside a window; the route
under them is what is tested), in a window on any system, on Linux or macOS beyond CI, with a
screen reader or a real input method, in mdmail. Not seen by a person.
