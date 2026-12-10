# Two columns of cards on an inline settings page

In `mdshared-ui`, call `settings::Form::new(title, rows).inline(width).with_two_columns()`
and give `draw` the current content viewport. `width` is the preferred total width including
the gutter. The form uses the smaller of that width and the viewport width.
`settings::INLINE_TWO_COLUMNS_MIN_W` is 862 logical px. That fits two 420 px columns and a
22 px gutter. A narrower page uses the usual inline layout. A page wide enough for two
columns but with fewer than two groups containing rows (a search that leaves one group)
keeps one column's width and the two-column sizes, at the left of the page: the mockup's
cards are one column wide, and a search should not make them twice as wide while the user
types. The caller still supplies the page background, title and any navigation.

Give groups in reading order, down the left column and then down the right. The form measures
headings, descriptions, rows, card edges and the gaps at the current column width. It picks
the boundary that brings the two column heights closest and takes the earlier boundary on a
tie. Rows before the first heading count as one group. A heading with no rows takes up its
usual space but does not make a column on its own. The taller column sets the scroll range
for the whole viewport, so the shorter column scrolls out of view before the taller one
ends. Tab and Shift+Tab keep their row order, and a category jump and a
focused row use their position in their own column. The regular form events still apply.
Use `column_rects` for both columns (the right one is `None` when the rows were not split),
`column_rect` for the first column alone, and `group_rect` or `rect_of_row` for the position
of a specific group or row. When a layout changes the split (the page crosses 862 px, new
rows) and the focus ring is shown, the focused row is brought into view, as a key would.

An open drop-down, combo list or overflow ("more") menu follows its control when a new
layout moves it (a resize, new rows). When no part of the control is left in the viewport,
above or below it, the menu closes, so it cannot stand off the page and keep the wheel;
while any part is visible it stays open and is kept inside the viewport. A form without
`with_two_columns` and every other menu keep their placement unchanged.

The two-column style follows the Sprawl Cleaning mockup's 22 px gutter, 14 px gaps between
groups, 8 px card corners, 14 px horizontal row padding and compact rows at least 38 px high.
The headings sit 6 px above the cards. Against the single column, two columns use groups
14 px apart instead of 16, rows with 4 px above and below (instead of 9) and at least 38 px
high, headings at 13.5 px and descriptions at 11.5 px (instead of 14 and 12), both 2 px
further in. A choice shows segments only when they leave its label 120 px of the column, so
a 420 px column takes segments up to 254 px wide and turns wider ones into a drop-down; a
510 px column keeps the usual 330 px limit. The form uses the toolkit palette, controls and
one-device-pixel outlines. The specimen represents Sprawl's two list rows
with action rows and help text, with extra vertical padding on the help rows to approximate
the taller list blocks. It uses the same six groups, their 16 rows, and 1042 px of
content width from the mockup. Sprawl supplies its own search box and can give the form
filtered rows through `set_rows`. The editable combo box's own suggestions still filter as
the user types.

Deliberately not here: a scroll offset for each column (the columns scroll together), and a
split chosen by the caller (the form picks it from the heights it measures).

## Verification

Run `cargo test --release -p mdshared-ui --lib settings::inline` (`inline_tests` and
`inline_columns_tests`) for split arithmetic, hits, focus, scrolling, resizing, combo
filtering, open menus on a new layout, new rows, invalid viewports and the single-column
pixel comparison. That comparison freezes the geometry and the headings of the inline
drawing from before this change (row offsets, card bounds, dividers, heading text) and
draws the controls with the current row painter, so it pins the layout and the headings,
not the controls' own drawing. Run `cargo test --release -p mdshared-ui settings_two_column_sheet -- --ignored`
for the light and dark sheets at 1× and 1.5× in `target/specimen/settings-two-columns*.png`.

On Windows all 19 inline settings tests passed. The four sheets were compared with the
headless Cleaning mockup. The labels fit, both sets of card edges line up, and the right
column ends 68 logical px below the left, within the height of its last card. The sheets
have yet to be seen by a person.

Formatting, the five release Clippy checks, the all-feature UI tests, the host-only UI
tests, the preview-server tests and the catalogue and unsafe scripts passed. The
workspace tests reproduced the existing Windows page-size mismatch in
`mdshared-md-render::fixtures_match_the_goldens`. The Windows autostart test that creates
and deletes a registry key was excluded. Verification was Windows-only. The
`check-app-docs.sh` script requires `jq`, which was unavailable.

Review round two (z.ai): focus reveal on a new split, `column_rects`, one column's width for a
single group on a wide page, segments-or-drop-down by column width, and tests for the colour
picker, `slot_rect` and `option_rect` in two columns. Ran on Windows (Rust 1.99.1, release):
fmt, the five clippy sets, mdshared-ui tests with all features (4,220 passed; the Windows
autostart test skipped) and host-only `host::` tests. Sheets not regenerated; not seen by a person.
