# Radio marks for menu choices

`mdshared-ui` gives an on radio item a dot in the same column and colour as a check mark.
An off item has no mark, like an off toggle. A highlighted high-contrast row uses
`on_accent`, just as it does for a check. In a shared lead column an on mark takes the place
of the icon; an off item can still show its icon. The application decides which items are
selected. Pointer and keyboard activation still return ids without changing selection.

Use `Item::radio(on)` and `Menu::new_marked` for a popup; convert ordinary items and toggles
with `.into()`. For a context menu or submenu, use `MarkedNode::new` or
`MarkedNode::submenu` with `Cascade::new_marked`. Existing `Item` and `Node` literals still
work. The mark kind belongs to the row; update `Menu::items[i].checked` to change its
selection, or make a new menu to reorder rows. `Menu::is_radio(i)` distinguishes radio
rows even when off. The toolkit's `a11y` module does not currently expose popup menu item
state, and native menus are not changed.

The pixel tests compare a mixed menu against one with a blank mark, and compare a menu
without radios to a copy of the previous drawing. They cover light, dark, both high-contrast
palettes and both column layouts at 1x and 1.5x. A cascade test checks that reopening retains
the mark kind and that clicking or pressing Enter does not select an item for the application.

For visual review, the ignored `menu_radio_specimen` test writes `menu-radio-1x.png`
and `menu-radio-1_5x.png` to `target/specimen/`.

**Run and not run.** Windows, Rust 1.99.1: formatting, all five CI Clippy checks and the
catalogue check passed. The release workspace passed 2,604 tests, the combined UI feature
run 176, host-only 59, preview server 22, and the focused menu run 85. The specimen test
wrote both sheets. A separate run of the default UI suite passed 1,228 tests and hit the
reported `gfx::covered` pixel failure outside these modules. The new tests are not
platform-specific; Linux and macOS are CI only. No application or host smoke window was
opened, and the result was not seen by a person.
