# The settings form drawn inline as a page (Barbican's K-a, part 1)

Barbican shows its settings as a page of its window, not a dialog: the rows in a column of
readable width at the left, grouped in cards, scrolling under the application's own title. Until
now `settings::Form` drew only as a centred dialog card, and Barbican placed the card so that its
body fell on the column and clipped the rest away. `Form::inline(column_w)` draws the page itself.

- **Opt-in, the dialog unchanged.** A form not made inline takes every path it took before: the
  inline geometry and drawing are a branch at the top of `layout`, `row_rect` and `draw`, and
  the dialog's frozen tests (`settings::unchanged`, `settings::style_tests`) pass unchanged.
- **The page.** The rectangle given to `draw` (or `layout`) is the viewport: the column is its
  left part, `column_w` wide (820 for Barbican; `INLINE_COLUMN_W` when the width is not a
  finite number above zero) and held to the rectangle. No card, backdrop, title, Close button or footer;
  no height cap, the column scrolls in the rectangle with the scrollbar at its right edge. An
  open dropdown is placed in the whole rectangle, so it may leave the column. The form draws no
  background: the caller fills the page and draws its title above the rectangle.
- **Groups.** Each `Row::Header` is a heading (14 px semibold) with an optional description
  (12 px muted, `Form::describe_group(heading, text)`, kept by the heading's text) above a card:
  the palette's `field` on a light palette and `bar` on a dark one (the kit's `--card-fill`), a
  1 px `line` edge, radius 8. The heading is 6 px above its card and groups are 16 px apart.
  Rows before the first heading are a card with no heading. `Form::group_rect(c)` is a group's
  card.
- **Rows.** 9 px above and below, 14 at the sides inside the card's edge; label 13.5 px, help
  11.5 px muted; a 1 px `line` between rows; at least 34 px (40 with help): a row is
  `max(least, 18 + max(text, control))`, so a label with help comes out 52, a dropdown or
  segmented row 46, a switch 38, as in the mockups. `Form::show_as_child(id)` puts a row's label
  30 px in, kept by id like the other marks. The rows have no hover fill (the kit's cards have
  none); the controls keep theirs.
- **Keys and presses.** Escape closes an open dropdown and is otherwise `Outcome::Unused`; a press
  outside the rectangle is `Outcome::None`; the keyboard's stops are the controls only. Every
  value, outcome and control behaves as in the dialog.

API added: `Form::inline`, `is_inline`, `column_rect`, `describe_group`, `show_as_child`,
`group_rect`; constants `INLINE_COLUMN_W`, `INLINE_CARD_RADIUS`, `INLINE_GROUP_GAP`,
`INLINE_HEADING_GAP`, `INLINE_ROW_PAD_X`, `INLINE_ROW_PAD_Y`, `INLINE_CHILD_INDENT`.

Deliberately not here: a hover fill on rows, the category list (an application with a page has
its own), a width chosen by the form, bottom padding (the caller's rectangle), and the paged
form (`settings::pages`), which is unchanged.

Verified: pixel tests (`settings::inline_tests`) for the card fill and edge, the line between
rows, the page left alone around and between the cards, the child's indent, in both palettes at
scale 1 and 1.5; geometry against a second sum of heights, edges and gaps; keys, presses,
scrolling with no cap, nonsense widths and sizes. The sheet (`cargo test -p mdshared-ui
settings_inline_sheet -- --ignored`, `target/specimen/settings-inline.png` and
`settings-inline-150.png`) was looked at by the agent that wrote it, not by a person. Not run in
an application.
