# Pane groups: F6 between a window's panes (`focus`, 2026-11-29, `feat/focus-groups`)

A request from Barbican, a mail client with three panes (sidebar, message list, reader). Keyboard
users move between panes with F6 and Shift+F6, as in Outlook and Explorer. `focus` had a Tab
order, rings and scopes, but no notion of panes. All of the additions are new methods: `add`,
`add_with`, `add_in` and `add_in_with` are unchanged, and `Options` gains no field (applications
may build it as a literal).

- **Groups are declared per frame,** like everything else in `focus`. `add_in_group(group, id)`
  and `add_in_group_with(group, id, options)` declare a base-scope widget in a group; the group
  id is any value of the application's id type. Groups are ordered by the first widget declared
  in each, and a group's widgets need not be declared one after another. As with every
  declaration, the first declaration of an id in a frame stands, group included.
- **`next_group(shift)` is the F6 handler.** It moves to the next group (the previous one with
  `shift`), wrapping at either end, and shows the rings as a key does. It lands on the widget
  that last had the focus in that group if that widget is still declared there (a press-focused
  widget counts, even one that is not a Tab stop), else on the group's first Tab stop. A group
  with no Tab stop is passed over. From a widget in no group (a toolbar), F6 goes to the first
  group that starts after it and Shift+F6 to the last group that starts before it; with nothing
  focused, F6 goes to the first group and Shift+F6 to the last. With one group, F6 returns to
  where the focus was in it. It answers `false` and moves nothing when there is no group with a
  Tab stop, an empty frame included.
- **Memory.** The focused widget is remembered for its group after each Tab, press, F6 and ended
  frame. An ended frame forgets a remembered widget it no longer declares in that group, so a
  removed widget gives way to the group's first Tab stop, even if it comes back later; a group
  that disappears is forgotten whole and starts on its first stop when it returns.
- **Scopes.** While a scope (a dialog, a menu) is open, F6 does nothing and answers `false`. The
  scope holds the keyboard and promises to give the focus back on closing, and a jump into a
  pane behind it would break that; the panes are the window's, so there is nothing inside a
  scope for F6 to move between. The answer lets the application route the key to the dialog or
  close the menu.
- **Tab is unchanged.** It walks the whole order, across groups and ungrouped widgets.
- **`group_of(id)` and `focused_group()`** say which pane to draw with its active head;
  `focused_group()` is `None` with no focus, on an ungrouped widget, or inside a scope.

Twelve tests in `focus_tests.rs`: order and wrap both ways, from no focus too; the remembered
widget per group across frames, a press counting; a removed remembered widget giving way to the
first Tab stop and not remembered when it comes back; a group with no Tab stop passed over both
ways; a press-focused non-stop remembered; a group that disappears and comes back new; F6 inert
inside a scope with the ring still shown, and working again after `pop_scope`; Tab across groups
declared out of order; F6 from ungrouped widgets before, between and after the groups and from an
undeclared focus; no group and empty frames answering `false`; the ring after a click then F6;
`group_of` with first-declaration-wins, a scope's widget and an undeclared id.

**Run and not run.** Windows 11, Rust 1.99.1: `cargo fmt --all --check`; clippy with warnings as
errors for the workspace and for `mdshared-ui` with `recycle,media-session,notify,a11y,host,term`;
the release `mdshared-ui` library tests filtered to `focus` (31 in `focus::`). Written by a Claude
worker, reviewed by the lead. Not run: Linux and macOS (CI only), Barbican or any application.
Nothing drawn changed.
