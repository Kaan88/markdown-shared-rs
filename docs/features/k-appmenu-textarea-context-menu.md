# App commands in a text area's context menu

mdmail puts spelling suggestions above the editor commands and AI writing help below them.
The composer supplies sections for each opening, ties command IDs to the current draft and
word range, and handles commands that belong to its rich-text editor.

### Configure an opening

```rust
use mdshared_ui::{
    menu::{Item, escape_access},
    textarea::{ContextMenu, ContextSection, MenuAction},
};

// The composer looks up the word and assigns its command IDs for this opening.
let mut spelling = ContextSection::new();
if let Some((word_ids, suggestions)) = spelling_at_pointer {
    for (id, label) in suggestions.into_iter().take(6) {
        spelling = spelling.item(Item::new(id, escape_access(&label)));
    }
    spelling = spelling
        .item(Item::new(word_ids.add, "&Add to dictionary"))
        .item(Item::new(word_ids.ignore, "&Ignore"));
}
let mut writing = ContextSection::new();
if writing_enabled {
    writing = writing.submenu(
        Item::new(writing_parent_id, "AI &writing help"),
        writing_commands, // Seven Item<u32> values, each with its own enabled state.
    );
}
body.set_context_menu(Some(
    ContextMenu::new(vec![spelling], vec![writing])
        .report_edit(MenuAction::Undo, undo_id, Some(rich_can_undo)),
));
```

Set the configuration before forwarding the opening event. For keyboard openings, pass an
empty spelling section. Use `open_context_menu_at((x, y))` when the application prepares
the selection and supplies the point. Replacing the configuration, including clearing it
with `set_context_menu(None)`, affects the next opening. The open popup keeps its rows and IDs
until it closes.

Sections preserve caller order. Empty sections and submenus disappear. The six built-ins
stay visible in three groups. Undo and Redo come first, followed by Cut, Copy and Paste,
then Select all. `report_edit` can delegate any of the six under an application ID.
`Some(enabled)` supplies its state and `None` uses TextArea's own state. Undelegated commands
run in the text area. Handle `Outcome::Edited` for text changes made by TextArea and
`Outcome::AppMenu(id)` for a command the app should run. Both outcomes request a redraw through
the hosted route. Revalidate the draft and word range before applying a spelling replacement.

### Interaction and drawing

- The Menu key in a hosted window and Shift+F10 open 16 logical pixels from the area's left
  and top edges. A right press inside the area moves the caret unless the point falls
  in the selection, seals the undo step, and opens at the press.
- The configured popup takes primary press and chooses on release. Pressing outside dismisses
  it. A right press outside also goes to the target. With plain input, repaint the old
  `edit_menu_bounds()` when a dismissal returns `Unused`. With `host`, `on_event` requests
  that damage and `route` reports it in its second return value.
- Enter, Space, and mnemonics choose on key-down. In labels, use `&` before the mnemonic and
  `&&` for a literal ampersand. `Item::hint` displays shortcut text. A submenu parent can
  show a hint next to its arrow. Rows use text and enabled states, with one submenu level.
- Draw either popup with `TextArea::draw_menu`. The existing `menu` and `menu_mut` accessors
  expose the stock cascade. Use `menu_open`, `close_menu` and `edit_menu_bounds` with either
  popup. Apps that leave the configuration unset keep the stock keyboard anchor and
  press-to-choose behavior.

### Verification

Windows tests cover command dispatch, popup snapshots, both opening gestures, dismissal
and damage, submenu timing, and pixel comparisons for stock and configured menus. All 13
Windows CI commands passed on Rust 1.99.1, including 4,998 tests in the release workspace
run. The catalogue and unsafe-list scripts passed. The light and dark specimens were
generated and checked at scales 1 and 1.5. To reproduce them, run
`cargo test -p mdshared-ui textarea_context_menu_sheet -- --ignored`.
Linux and macOS were not run locally. The menu was not seen by a person.
