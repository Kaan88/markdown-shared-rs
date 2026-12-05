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
let spelling_at_pointer = pointer_point
    .and_then(|at| body.hit_test(gfx, area, at))
    .and_then(|offset| spelling_at_offset(body.text(), offset));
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

Use `TextArea::hit_test` to get the byte offset under a right press before building the
configuration and forwarding the press. Over a scrollbar it reports the text offset under
the track, as a right press does. For keyboard openings, pass an empty spelling
section. If the press already opened a popup, call `set_context_menu` and then
`open_context_menu_at((x, y))` at the press point to replace it using the new rows.
The selection stays where the press put it. If repainting by parts, keep the old popup's
bounds for damage. Setting or clearing the configuration alone affects the next opening.

Sections preserve caller order. Empty sections and submenus disappear. The six built-ins
stay visible in three groups. Undo and Redo come first, followed by Cut, Copy and Paste,
then Select all. `report_edit` can delegate any of the six under an application ID.
`Some(enabled)` supplies its state and `None` uses TextArea's own state. Undelegated commands
run in the text area. Handle `Outcome::Edited` for text changes made by TextArea and
`Outcome::AppMenu(id)` for a command the app should run. Both outcomes request a redraw through
the hosted route. Revalidate the draft and word range before applying a spelling replacement.
App commands and delegated built-ins share an ID space. If an ID is repeated, its first
command in menu order wins, even when disabled. Submenu commands count at their parent's
position and the parent itself reserves no ID. Later app commands with that ID are omitted.
Later delegated built-ins stay visible and are disabled.

### Interaction and drawing

- The Menu key in a hosted window and Shift+F10 open 16 logical pixels from the area's left
  and top edges. A right press inside the area moves the caret unless the point falls
  in the selection, seals the undo step, and opens at the press.
- The configured popup chooses on primary release after a press inside the same opening.
  A press outside dismisses it. A right press outside also goes to the target. With plain
  input, repaint the old `edit_menu_bounds()` when a dismissal returns `Unused`. With
  `host`, `on_event` requests that damage and `route` reports it in its second return value.
- Enter and Space choose the highlighted row on key-down. A mnemonic chooses a unique
  enabled match or cycles the highlight through several matches. In labels, use `&` before
  the mnemonic and `&&` for a literal ampersand. The configured edit rows have default
  mnemonics and platform shortcut hints. Redo shows Ctrl+Y on Windows and ⇧⌘Z on macOS.
  Label overrides keep their own wording and
  mnemonic marks. A submenu parent can show an `Item::hint` next to its arrow.
- Home and End move to the first and last enabled rows. When a submenu is about to close,
  activation follows the current highlight. An unmatched mnemonic or activation with no
  highlighted command leaves the pending hover action in place. Both popup forms fit inside
  the drawing area.
- Hosted routing consumes repeated Enter, Space and letter events while the configured
  popup is open. After a choice, repeats of the choosing key are consumed until a fresh
  key-down. With plain input, pass the repeat flag to `key_with_repeat`. Each call to
  `key` is treated as a fresh key-down.
- Draw either popup with `TextArea::draw_menu`. The existing `menu` and `menu_mut` accessors
  expose the stock cascade. Use `menu_open`, `close_menu` and `edit_menu_bounds` with either
  popup. Apps that leave the configuration unset keep the stock keyboard anchor and
  press-to-choose behavior.

### Verification

Windows tests cover command dispatch, popup snapshots, both opening gestures, dismissal
and damage, submenu timing, and pixel comparisons for stock and configured menus. The
review regressions also cover mnemonic clashes, pending submenu closes, scrolled opening
points and both ways to build a menu for the word under the pointer. The input follow-up
reproduced both failures before the fix and tests a held letter, Space and Enter, a release
after a text drag, and pressing inside a popup that is replaced before release.

All 13 Windows CI commands passed on Rust 1.99.1, including 5,051 release workspace tests.
The focused release and debug runs passed 175 TextArea tests and 32 context menu tests,
respectively. The broader debug run hit an existing underflow in the empty-text range
fixture. That test passed in release.

The post-merge review added hosted tests for repeat suppression after a configured menu
choice. On Windows, reversing the nameless-key repeat check failed its new test, and
passing `false` for the Menu key's repeat flag failed the other. Both passed with the
original routing restored. The debug range fixture still underflows in `many_ranges`
when given empty text (ROADMAP K-range-fixture).

The catalogue and unsafe-list scripts passed. To regenerate the light and dark specimens
at scales 1 and 1.5, run
`cargo test -p mdshared-ui textarea_context_menu_sheet -- --ignored`.
The UI crate and its tests type-checked for Intel macOS from Windows for #274. The
follow-up ran on Windows. The menu was not seen by a person.
