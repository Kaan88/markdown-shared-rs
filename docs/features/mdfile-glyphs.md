# File manager glyphs

Pass `mdshared_ui::glyph::{HOME, NEW_FOLDER, USB, GRID_VIEW, TREE_VIEW, TERMINAL}` to
`Painter::icon`. These six paths are appended to `glyph::ALL`. Use the existing `ARROW_UP`
to go up one folder and `OUTLINE` for the list view. `GRID` is the size of the drawing grid.

The paths come from mdfile's Look A (`docs/mockups/kit.js`, lines 28 and 60–62). The
16-unit view box and 1.25-unit round stroke match `kit.css`. The pixel test compares the
painter with those reference paths rendered directly by zeno at 100%, 125%, 150% and 200%.
The ignored `mdfile_glyph_sheet` test writes light and dark samples at 100% and 150% to
`target/specimen/mdfile-glyphs.png` and `mdfile-glyphs-150.png`.

On Windows, the glyph tests, the all-icon bounds and zero-rotation checks and the sheet
test passed. Linux and macOS were not run. No browser comparison; not seen by a person.
