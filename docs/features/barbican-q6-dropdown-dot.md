# A lead colour dot per drop-down option (`dropdown`, 2026-12-03, Barbican Q6)

mdmail asked for "Dropdown with a lead colour dot per item and on the closed field, so mdmail's
11 own dropdowns can move to `Dropdown::input_event` (#191)": a calendar, label or account
picker where each item shows a small coloured circle before its text, and the closed field
shows the chosen item's dot too.

## API (all additions; nothing existing changes)

`Dropdown::new` still takes `(value, label)` pairs and its `options()` still return them, so
nothing an application builds or matches changes. The dots are a private list beside the
options, set with builders that default to off:

- `Dropdown::with_dot(i, rgb) -> Self`, `with_dots(impl IntoIterator<Item = Option<Rgb>>) -> Self`
- `Dropdown::set_dot(i, Option<Rgb>) -> bool` (true if it changed; an open list shows it from its
  next opening, the closed field at once)
- `Dropdown::dot(i)`, `selected_dot()`, `has_dots()`
- `dropdown::DOT_ROOM` (20 px), the room a dot takes on the closed field.

## Decisions

- **Same dot as a menu row.** The list is built with `Item::inline_lead(Lead::Dot(c), 12.0)`
  through `Menu::new_marked`, the swatch row K-mail added, and the closed field draws its dot
  with the same `rows::draw_lead` (through `menu::draw_dot`, `pub(crate)`), 12 px, centred in a
  12 px box. So the dot is the same size and look everywhere, and the half-strength fade of a
  disabled row is the same code.
- **The list lines up.** The menu's lead column is menu-wide: when any option has a dot, every
  row's label moves right by the same amount (rows without a dot leave the slot empty), exactly
  as rows with and without icons do in any menu. The labels thus stay in one column. A list with
  no dot at all keeps its old layout (the old `Menu::new` path is taken, not a marked menu with
  nothing marked).
- **The closed field moves its text only when the chosen option has a dot**, by `DOT_ROOM`, and
  cuts the label in the room left (`w - 36 - 20`). A field never holds room for a dot it does not
  show; the field is a single value, so there is nothing to line up with.
- **Disabled.** A disabled field draws its dot at half strength with its faint text. A disabled
  row of the list (set through `menu_mut().items[i].enabled`) dims its dot as a menu does.
  `Dropdown` has no disabled option of its own, and none was added.
- **High contrast.** The existing swatch has no high-contrast treatment: it keeps its colour and
  has no outline. The dot does the same, so that it looks as in menus; the field and list take
  their high-contrast look from the palette (`HIGH_CONTRAST_LIGHT` / `_DARK`). A dot colour near
  the ground's therefore can vanish in high contrast; the application picks its colours.
- Not here: shapes or letters other than a circle (a menu's `Lead` rows), an outline.

## Default unchanged

A drop-down with no dots (never given, given and taken away, or whose chosen option has none)
draws its field pixel for pixel as a frozen copy of the old `field_in` does, in four palettes
(light, dark, both high contrast), at scale 1 and 1.5, at rest, hovered and disabled; its open
list is pixel for pixel, and in the same rectangle, a `Menu::new` list built as `open_menu` built
it before. Keys, highlights and choices are the same with and without dots (a key script run on
both). The settings dialog and the date picker's time list call the same field with no dot.

## Run

On Windows: see the commit for the exact commands and counts. Specimens: the ignored test
`dropdown_dot_sheet` (`cargo test -p mdshared-ui dropdown_dot_sheet -- --ignored`) writes
`target/specimen/dropdown-dot.png` and `dropdown-dot-150.png`: light, dark and high contrast
light, closed fields with a dot, with a chosen option without one, hovered, disabled, focused and
undotted, and an open list. Looked at by the agent, not seen by a person. Not run: Linux and
macOS (compiled by CI only); no screen reader check.
