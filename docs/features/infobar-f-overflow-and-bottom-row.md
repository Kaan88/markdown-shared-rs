# InfoBar F: the primary action, the "..." overflow and B's placement (2026-12-01)

The owner looked at rendered variants of the InfoBar and chose F. Nothing changes for a bar that
opts into none of these.

- **Hierarchy.** The bar's primary action is the `ActionKind::Accent` one (a filled accent
  button); the others are `Secondary` (quiet) or `Subtle`. That already existed (K-c); the caller
  marks which action is primary.
- **Overflow.** `InfoBar::overflow_after(n)` shows the first `n` actions (at least one) as buttons
  and puts the rest behind a "..." button, `OVERFLOW_W` (30 px) by `ACTION_H`, after them. The
  button is one more entry of `Parts::actions` with the id `OVERFLOW_ID` (`u32::MAX`; a caller's
  own action must not use it), so `hit`, `Look`'s hover, press and focus ring and the caller's
  keyboard walk need no new case; the hidden actions are not in `parts`. `overflowed()` lists
  them, and `overflow_menu(p, rect)` returns a `menu::Menu<u32>` of them hung from the button
  (item id = the action's id). The caller opens it when a hit is `Hit::Action(OVERFLOW_ID)` and
  routes it as any popup; its choice is the id a button would have reported.
- **Placement.** `inline_actions(true)` keeps the actions on the title row only for a one-line
  bar: a title and no message, meta line or slot, and the actions fit. Any other bar puts its
  actions on a bottom row at the right. Bars without `inline_actions` are unchanged.

Not verified: an application using the menu in a real window; the toolkit tests cover the model
and pixels. Specimens before and after: `toolkit-specimens-2026-12-01/infobar-f`.
