# An editable combo box (`mdshared_ui::combo`, 2026-12-01)

`combo::ComboBox` is a text field joined to a drop-down list of suggestions, the typed
sibling of `dropdown`: for a font picker, or a path with its recent entries. The field is
drawn as the framed field is (focus edge and inner glow, error band, disabled), with an arrow
button at the right; the list is a `menu::Menu` placed as the drop-down's (under the field,
flipped above where there is no room, never over the field), drawn last.

Decisions worth keeping:

- Typing filters: a suggestion matches when it contains the text, ignoring case; those that
  begin with it come first, otherwise the given order; at most `MAX_ROWS` (200). The list
  opens on matches and closes when there are none. Typing highlights nothing, so Enter
  commits what was typed.
- Opening on a text that is a suggestion shows all of them with it highlighted.
- Up/Down move the highlight and stop at the ends; the text changes only when a suggestion
  is chosen (Enter, a row click, F4 or Alt+arrow on a highlight). Escape closes and keeps
  the text; with the list closed it is the caller's, as is Tab.
- A press on the text keeps the list open and is the caller's, for `FieldInput`; after an
  edit through it the caller calls `edited(field)` so the list follows.

Not done: a pixel comparison with `controls::field::draw` (the frame code is a copy).

Deliberately not here: inline autocomplete, fuzzy ranking, reading the file system,
remembering recents, font previews, motion, and the accessible node.

Run on Windows: the module's tests, fmt, the CI lines touching `mdshared-ui`,
`check-unsafe.sh`, `check-catalogue.sh`. The sheet (`combo_sheet`, light and dark at scale 1
and 1.5) was looked at by the agent, not by a person. Not run in an application.
