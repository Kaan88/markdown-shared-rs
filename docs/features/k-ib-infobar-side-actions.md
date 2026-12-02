# K-ib: InfoBar actions beside a message of several lines (2026-12-02)

mdmail's reader banners (a spam warning, blocked remote images) have a message of two or three
lines and two actions. Since #170, `inline_actions(true)` keeps actions on the title row only for
a one-line bar (the owner's B rule), so these banners put their actions on a bottom row. mdmail's
design shows them beside the message instead. The owner chose (2026-12-02) to add that as a
separate opt-in and keep the B rule as it is for `inline_actions` and every other bar.

- **`InfoBar::side_actions(on)`** puts the actions in one row at the right, between the text and
  the close button, centred top to bottom on the text block (title, message, meta line). The
  message wraps narrower to make the room. The "..." button of `overflow_after` sits in the row
  too, and `overflow_menu` hangs from it as before.
- **When it applies.** The bar has actions and no slot, the text keeps at least
  `MIN_INLINE_TEXT` (160 px) and the title its whole width, and the narrowed message does not
  make the bar taller than the bottom row would. Otherwise the bar is laid out exactly as
  without the flag (tests compare the parts and heights). A one-line bar that also asked for
  `inline_actions` and fits keeps the title row.
- **`InfoBar::actions_beside(p, rect)`** says whether the column applied; `actions_inline` still
  answers for the title row only.
- Off by default; no existing bar changes, and no signature changed.

Run: `cargo test -p mdshared-ui --lib infobar::` on Windows (four new tests: placement and
centring, the narrow and taller fall-backs, the title row winning, nonsense sizes and nothing
drawn outside the card). Sheets: `infobar_side_actions_sheets` (ignored) writes
`target/specimen/infobar-side-{wide,narrow}-{light,dark}[-150].png`, each the bottom row above
and the column below. Not run: Linux and macOS (CI), a real window in mdmail. Not seen by a person.
