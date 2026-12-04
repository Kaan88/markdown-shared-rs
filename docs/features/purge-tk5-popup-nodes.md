# UI Automation nodes for open popups, and refusing requests behind them (Purge's TK-5, 2026-12-04)

Roadmap item TK5. Feature `a11y` (and `host` for one method). The text of the API is in the
"Popups" section of the `a11y` module's documentation; this page says what was built, how it
differs from Purge's request, and what was run.

## Why

Purge's UI probe opened a menu and a drop-down on a hidden desktop and found no descendants: the
choices were only painted, so a screen reader, a switch or a voice user could neither read nor
choose them. The nodes of the closed controls existed (`combo_box`, `menu_button`) and nothing
turned an open popup into nodes.

## What was added

Everything is new; no existing function, type, variant or drawing changed.

| Piece | What it is |
|---|---|
| `a11y::menu(tree, &Menu, label, author) -> PopupNodes` | A `Menu` node with a row for each shown row: `MenuItem`, `MenuItemCheckBox`, `MenuItemRadio`; a heading is a label; a submenu row is expandable and never invocable; a disabled row has no actions. Name as drawn (`&Save` reads "Save"), the access key, the shortcut, bounds cut to the menu's body, position among the actionable rows, a filter field when the menu has one |
| `a11y::cascade(tree, &Cascade, label, author) -> PopupNodes` | Level 0 as `menu`; the open submenu of a row is that row's only child (expanded); closed submenus are collapsed rows with no children; a lazy placeholder is a disabled row. `FieldInput::menu()` and `TextArea::menu()` are cascades |
| `a11y::dropdown_list`, `a11y::combo_list` (`-> Option<PopupNodes>`) | A `ListBox` of `ListBoxOption`s, the chosen one selected; `None` while closed. A combo row's key is its suggestion's index, so a filter keeps the ids |
| `a11y::editable_combo_box(label, author, rect, text, open) -> Node` | The owner of a combo box: value, expanded, Expand, Collapse, Focus, SetValue. `combo_box` is unchanged |
| `a11y::palette(tree, &Palette, label, author) -> PopupNodes` | The card as a modal dialog; the query box; the results as a `ListBox`, in `Group`s labelled by the group names while the headers show; headings and notes as labels; the message row as a button, enabled only while no entry is selected; the footer |
| `a11y::set_active_descendant`, `a11y::set_controls` | The current row of a field-like owner, and the popup an owner controls |
| `a11y::cascade_row`, `a11y::palette_entry`, `Request::node()` | Map a request back to a row (the existing `key_of` does it for menu, drop-down and combo rows) |
| `Tree::hide_behind(front)`, `Tree::accepts(node)` | Hide every top-level node but the popup (or the modal dialog); say whether a request is for a node that a reader can reach |
| `Cx::accessibility_accepts(node)` (feature `host`) | `Tree::accepts` for a host window, whose tree the host owns; true off Windows and while the tree is being built |
| `Cascade::highlight(level, row) -> bool`, `Palette::select(position) -> bool` | Models, no feature: light a row by its place, then `key` with Enter or Right. The one way into a row that did not have one |

`PopupNodes` is `#[non_exhaustive]` and holds the popup's node, the row that is current and the
popup's own field.

## How Purge's request was changed, and why

- Each builder takes a label as well as an author id, as every other helper does, and returns
  `PopupNodes` (the popup, the active row, the field), not a bare `NodeId`. Submenus have their own
  `cascade` builder.
- There is no separate "invoke" method: an application highlights the row and then passes Enter
  (`Cascade::highlight` + `key`, `Palette::select` + `key`, `menu_mut().highlight(i)` + `key` for the
  drop-down and combo box). That keeps one path to every outcome, so a request gives exactly what a
  click gives (a test compares them).
- Drop-down, combo and radio rows are `SelectionItem`, not `Invoke` (AccessKit makes a selected or
  toggled node non-invocable). `Select` on the row that is already selected sends nothing, so
  `Dropdown::reselect` cannot be driven through UIA. Purge accepted this (its Dropdowns do not use
  `reselect`).
- The shortcut and access key are on the nodes, but `accesskit_windows` 0.35 maps neither
  AcceleratorKey nor AccessKey, so UIA never sees them. The menu row's description carries the shortcut
  (and a two-line row's detail line before it, joined with ", "; the shortcut is not added again
  when the detail already contains it). Purge's answer asks that the description be exactly the
  shortcut; for a row with no detail line it is. A row with neither gets no description of the
  toolkit's; an application may set one with `Tree::get_mut`. A palette row's description is the
  hint it shows, once. When AccessKit is upgraded so that UIA gets the shortcut, the copy in the
  description is to go (Purge's preference, the owner's call: not done here).
- A list anchored to a field (drop-down, combo) does not hide the page behind it; the menu and the
  palette are meant to be used with `hide_behind`. The owner of a menu stays reachable (so that
  Collapse can close the menu, which Purge asked for) by putting the owner and the menu in one group
  and hiding the rest behind the group; `examples/popup_access.rs` does it.
- Collapse on an owner, and Escape, close a popup with no change: the owners' nodes take Expand and
  Collapse and the application answers them (the example does, and the UIA script checks it).
- A check menu item reads as a UIA `CheckBox` and a radio menu item as a `RadioButton` (what
  `accesskit_windows` maps), not as `MenuItem`.
- The palette's query box's private edit menu is not exposed.

## How an application answers a request

First `if !cx.accessibility_accepts(req.node()) { return }`. Then: a menu row's `Click` is
`highlight` + `activate`; a cascade row's `Click` is `Cascade::highlight` + `key(Enter)`, `Expand`
is `highlight` + `key(Right)`, `Collapse` is `highlight`; a drop-down row is
`menu_mut().highlight(i)` + `key(field, Enter, ..)`; a combo row the same with its place in `shown()`;
a palette row `select(position)` + `key(Enter, ..)`. A palette row is never `selected` (the
highlight is only the active descendant), so every enabled row takes Invoke, the current one
included; UIA offers no SelectionItem on it. A menu with an owner puts the owner and the menu in
one `group`, and `hide_behind` takes the group, so the owner's `Collapse` is still accepted; a
context menu with no owner is given to `hide_behind` as it is. Through UIA the palette closes only
by choosing (its owner is hidden behind it, a dialog has no close action); the keyboard closes it
with Escape. Focus stays on the owner: pass the lit row as
the focus of `Tree::end` for a menu or cascade, the field for a combo box or the palette (with
`set_active_descendant`). Once the popup closes, the application ends the next frame with the
owner as the focus (the example remembers it), after a choice, Collapse or Escape. The host delivers `Event::Action` as it comes and does not drop the
requests itself, so that nothing changes for an application that does not ask.

## Verified

Run on Windows (this laptop, 2026-12-04), headless unless said: `cargo fmt --all --check`;
`cargo clippy --release --workspace --all-targets -- -D warnings`; `cargo clippy --release -p
mdshared-ui --all-targets --features recycle,media-session,notify,a11y,host,term -- -D warnings`;
`cargo test --release -p mdshared-ui --features recycle,media-session,notify,a11y,host,term a11y`
(62 tests, 32 of them new, in `a11y_popup_tests.rs` and `a11y_front_tests.rs`; the models' tests
are in `submenu_levels_tests.rs` and at the foot of `palette_access.rs`); `bash
.github/scripts/check-catalogue.sh` and `check-unsafe.sh`. The tests place the popups with a painter
and assert relations (a row's bounds against its rectangle and the menu's body, names, roles,
states, ids, which nodes an update holds), never a font's widths or a pixel position.

`tests/uia/popup_access.ps1` against `examples/popup_access.rs`: 58 checks pass on the host, with
the window in the background. It expands a menu with a submenu, a drop-down, a combo box and the
palette, reads the rows (name, control type, toggle, selection and expand state, rectangle),
chooses rows with Invoke and Select and sees the choice and the closing on the app's output,
collapses an owner (the menu, the drop-down and the combo box), chooses the palette's current row
with Invoke, checks that focus is the owner after a choice and after Collapse, and invokes the
button behind an open menu: the script asserts that the app logged `refused` for it, and that the
button's counter did not move. Escape is not tried through UIA (it is a key; the script uses no
keyboard). `purge_shape.ps1`
(50 of 50) and `host.ps1` still pass.

Not done: the examples were not looked at by a person and nothing is drawn by the new code, so there
is no specimen sheet. **Not tried with Narrator** or any other screen reader. The UIA script does
not read FullDescription (the managed client has no property for it); the unit tests check the
description on the tree. `Cx::accessibility_accepts` has no unit test of its own (the host's tree
is behind the adapter); the UIA script exercises it on Windows. Linux and macOS: the tree builds
there (CI), nothing serves it.
