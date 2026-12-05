# The text area's open edit menu, for the caller (`mdshared-ui::textarea`)

A mail application draws its popups with its own shadow and inside its own area, and wanted
the same for the multi-line `TextArea`'s right-click menu. The area drew that menu only through
`draw_menu`, with no way to reach the `Cascade` behind it; the single-line `FieldInput` already
had `menu` and `menu_mut`.

```rust
if let Some(menu) = area.menu_mut() {
    menu.draw_in_presence(&mut p, &pal, window, t); // or draw_animated, place_in
}
let bounds = area.edit_menu_bounds(); // as before, for damage
```

## API added

- `TextArea::menu() -> Option<&Cascade<MenuAction>>` and `TextArea::menu_mut() -> Option<&mut Cascade<MenuAction>>`, named as `FieldInput`'s are. `None` while the menu is closed.

## Behaviour

- `draw_menu` is unchanged and is the menu's `Cascade::draw_in`; drawing through `menu_mut` with `draw_in` gives the same pixels (tested, light at 1x and dark at 1.5x).
- The area still owns the menu: it opens it on a right press or Shift+F10, routes keys and the pointer to it, and closes it. The caller only places and draws it.
- The shadow's strength comes from the menu's `Look` (`TextArea::menu_look`) and the process-wide `gfx::set_shadow_scale`, as for every other menu.
- For app commands in TextArea's popup, see [configured context menus](k-appmenu-textarea-context-menu.md). These typed accessors expose the stock cascade.
