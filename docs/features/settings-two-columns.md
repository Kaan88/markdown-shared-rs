# Two columns of cards on an inline settings page

In `mdshared-ui`, call `settings::Form::new(title, rows).inline(width).with_two_columns()`
and give `draw` the current content viewport. `width` is the preferred total width including
the gutter. The form uses the smaller of that width and the viewport width.
`settings::INLINE_TWO_COLUMNS_MIN_W` is 862 logical px. That fits two 420 px columns and a
22 px gutter. A narrower page or a page with fewer than two groups containing rows uses the
usual inline layout. The caller still supplies the page background, title and any navigation.

Give groups in reading order, down the left column and then down the right. The form measures
headings, descriptions, rows, card edges and the gaps at the current column width. It picks
the boundary that brings the two column heights closest and takes the earlier boundary on a
tie. Rows before the first heading count as one group. A heading with no rows takes up its
usual space but does not make a column on its own. The taller column sets the scroll range
for the whole viewport. Tab and Shift+Tab keep their row order, and a category jump and a
focused row use their position in their own column. The regular form events still apply.
Use `column_rect` for the first column and `group_rect` or `rect_of_row` for the position of
a specific group or row.

The two-column style follows the Sprawl Cleaning mockup's 22 px gutter, 14 px gaps between
groups, 8 px card corners, 14 px horizontal row padding and compact rows at least 38 px high.
The headings sit 6 px above the cards. The form uses the toolkit palette, controls and
one-device-pixel outlines. The specimen represents Sprawl's two list rows
with action rows and help text, with extra vertical padding on the help rows to approximate
the taller list blocks. It uses the same six groups, their 16 rows, and 1042 px of
content width from the mockup. Sprawl supplies its own search box and can give the form
filtered rows through `set_rows`. The editable combo box's own suggestions still filter as
the user types.

## Verification

Run `cargo test --release -p mdshared-ui --lib settings::inline_tests` for split arithmetic,
hits, focus, scrolling, resizing, combo filtering and the pixel comparison with the original
inline drawing. Run `cargo test --release -p mdshared-ui settings_two_column_sheet -- --ignored`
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
