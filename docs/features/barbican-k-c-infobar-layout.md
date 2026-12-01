# InfoBar actions on the title row, action kinds, a meta line and a slot (`infobar`, 2026-12-01, Barbican K-c)

Barbican's invitation bar has three actions, none of them the accent, on the title row, and a
row of attendee chips; its blocked-images bar has two quiet actions beside its title. `InfoBar`
drew at most two actions under the text, the first always the accent. Everything here is opt in
on the model (its fields are private), so a bar that uses none of it lays out and draws as
before: a new test compares its height and parts with a copy of the old layout code at many
widths, and the existing test compares the drawing with a copy of the old drawing code.

- **`action_with(id, label, ActionKind)`**: `Accent`, `Secondary` (the old quiet button) or
  `Subtle` (no fill until hovered, the close button's lifts). Up to `MAX_KIND_ACTIONS` (6). `action`
  keeps its limit of two and its look; mixed with `action_with`, earlier actions keep their look,
  but the bar then wraps its actions as kinded ones do.
  `action_kind(i)` says what each is. Below the text, kinded actions wrap into right-aligned rows
  when they do not fit across the bar.
- **`inline_actions(true)`**: the actions sit level with the close button, at the right of the
  title row, when that leaves the text at least `MIN_INLINE_TEXT` (160) px and the title's whole
  width. Since 2026-12-01 (InfoBar F) that holds only for a one-line bar: a title and no message,
  meta line or slot. Any other bar puts its actions on a bottom row at the right, exactly as
  without the flag, as does one too narrow. `actions_inline(p, rect)` says which.
- **`meta(text)`**: one muted 12 px line under the message (`META_H` 16 px, 2 px below it).
- **`slot(height)`**: a band under the message and meta line, as wide as the text, for the
  caller's chips; `slot_rect(p, rect)`. Whole px, 0 to `MAX_SLOT`; NaN is none.

Deliberately not here: chips themselves; actions that shrink or move to an overflow menu.

Run on Windows: `cargo test -p mdshared-ui --lib infobar` (seven new tests: the plain layout against a copy of the old layout code, a title too wide for the column, kinds that match the
old pair draw the old pixels where the pair fits in one row, six actions wrap inside the bar with right-aligned rows and hits,
a subtle action's rest and hover, inline when it fits and the old layout when not, meta and
slot heights, rectangles and nonsense values) and the sheet `cargo test -p mdshared-ui
infobar_layout_sheet -- --ignored` (light and dark, scale 1 and 1.5; looked at by the agent,
not seen by a person). The CI commands are in the commit.
