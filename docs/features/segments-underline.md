# Underline tabs

Use `segments::draw_segments_underline` or `draw_segments_underline_animated` for a row of tabs
over the application's own background. `UNDERLINE_H` gives the preferred 42 logical px height.
`underline_width` measures the row, and `underline_rects` returns the same rectangles as the
drawing. Use `selector_at` with those rectangles. The space between tabs belongs to the row.

Build each tab with `Segment::new(label)`. `with_count(n)` formats the whole number with comma
groups and `with_pill(text)` supplies short text, such as “New”. `pill_text()` gives the current
pill text for the tab's accessibility description. `with_icon(glyph::SEARCH)` puts a leading
glyph before a label. The application owns pointer and keyboard routing. It can use
`is_disabled()` to skip tabs marked with `disabled(true)` and still give their geometry to
accessibility. Supply the chosen, hovered, pressed and keyboard-focused indices in
`UnderlineState`.

The animated drawing uses `fluent::MOVE` (167 ms) for the line's position and width. It samples
the application's `Animator` each frame. A new choice or a change to the tab layout during a
slide moves the line from its current place. An absent, disabled or out-of-range choice, a tab
with too little room for a line, or an empty or invalid row clears the line and stops scheduling
frames for it. Drawing at rest and with reduced motion gives the same pixels as the static call.

## Sprawl reference

The dimensions follow the `t1` tab row. The row has 20 px side padding and 4 px gaps, and the
tab has 14 px side padding and 8 px above and below the 18.2 px label line. Labels are 14 px
regular. The 3 px accent line with 2 px corners starts and ends at the tab's text insets, 1 px
above its bottom edge. It spans the icon and pill as well as the label when present. The pill is
17 px tall with 9 px corners, 6 px side padding and 11 px semibold text, and follows the label
after 7 px. The painter centres the visible text ink within the pill. The specimen supplies
the mockup's light and dark colour tokens through `Palette`, including the idle pill colour
blended over the row background.

- The mockup centres the pill text using a CSS line box. The toolkit centres it using the
  visible bounds of the glyphs.
- The toolkit uses its interface font and search glyph. The glyph differs slightly from the SVG
  in the mockup, and the software painter's font metrics, pixel snapping and antialiasing can
  differ from the browser's.
- The mockup gives the resting and selected looks. The toolkit adds its inset hover fill, press
  fill, keyboard focus ring and faint disabled ink. Its neutral pill fill is a palette colour
  supplied by the application. For the specimen it matches the mockup's idle background blend.
- The specimen isolates the tabs. The filter field, scanning status and rest of the window are
  composed by the application. It includes two extra rows to show a selected pill and the
  interactive states together.

Generate the light and dark specimens at 100% and 150% with
`cargo +1.99.1 test -p mdshared-ui underline_sheet -- --ignored`. They write to `target/specimen/`.

## Verification

The Windows review pass used Rust 1.99.1. Formatting, all five release Clippy checks, the UI
feature suite, the host-only tests, the preview server tests and the filtered workspace suite
passed. The workspace tests used the absolute path of `target/release/mdview-engine.exe` for
`MDV_ENGINE` because Cargo's configured intermediate build directory puts the renderer test
executable outside the engine's directory tree. The workspace run skipped registry-writing
tests, socket and real DNS tests, and the known `fixtures_match_the_goldens` failure. Nine
file and in-memory tests covered by the socket module filters passed in a separate run.

The underline tests also passed with DirectWrite disabled. The UI feature suite ran the
DirectWrite text sheet and webview child example unit tests. The catalogue and unsafe-list
scripts passed. The app-docs script needs `jq`, which was unavailable.

All four PNGs were regenerated and visually inspected by Codex. They have yet to be seen by
a person. Linux, macOS and the desktop host smoke example were not run.
