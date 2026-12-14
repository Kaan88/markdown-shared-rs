# Metric-driven chrome and side panes, and placed/styled tabs (CS5)

Applications with their own skin metrics (such as `mdfile`, which reads every height, pitch and
corner radius from a `Skin` struct, or `claude-switch`, which places tabs below the title row with
custom icons and fills) need `chrome` and `pane` geometry, hit-testing and drawing driven by
caller-supplied metrics rather than the built-in `pub const` values alone.

### Relation to `tokens::Sizes`

`mdshared_ui::tokens::Sizes` already holds the toolkit's shared row height (`row`), row pitch
(`row_pitch`), control corner radius (`radius`), popup corner radius (`radius_popup`) and small
text size (`text_small`). Rather than asking callers to copy those into a second struct by hand:

- `pane::Metrics::from_sizes(&Sizes)` (and `with_sizes` / `From<&Sizes>`) reads `row`, `row_pitch`,
  `radius` (for both list rows and head switches) and `text_small` (for switch labels) from
  `Sizes`, leaving pane-only metrics (`head_h`, `head_action`, `accent_*`, `splitter_hit_w`, etc.)
  at their defaults for optional `with_*` overrides. `pane::Metrics::from_sizes(&Sizes::DEFAULT)`
  equals `pane::Metrics::DEFAULT`.
- `chrome::Metrics::from_sizes(&Sizes)` (and `with_sizes` / `From<&Sizes>`) reads `tab_radius`
  from `sizes.radius_popup` and keeps chrome-only metrics (`title_h`, `bar_h`, `win_btn_w`,
  `tab_min`, `tab_max`, `tab_floor`, `tabs_x`, `tabs_left`, `new_tab_w`, `drag_min`, etc.) in
  `chrome::Metrics`. `chrome::Metrics::from_sizes(&Sizes::DEFAULT)` equals `chrome::Metrics::DEFAULT`,
  so an app using `Sizes::DEFAULT` (such as Inbound, with 40 px title rows, a 44 px command bar
  and 28/30 px pane rows) gets matching defaults and can still override `with_bar_h(...)` or any
  chrome-only field.

## Public API added

All existing `pub const` values and functions in `mdshared_ui::chrome` and `mdshared_ui::pane`
stay unchanged and delegate to their `*_with` counterparts using `Metrics::DEFAULT` (and
`TabStyle::DEFAULT`).

### `mdshared_ui::chrome`

- `Metrics` (`Default` = `Metrics::DEFAULT`, matching `TITLE_H`, `BAR_H`, `WIN_BTN_W`, `TAB_MIN`,
  `TAB_MAX`, `TAB_FLOOR`, `TABS_X`, `TABS_LEFT`, `NEW_TAB_W`, `DRAG_MIN`, and the default radii
  and icon/text sizes), with `with_*` builders, `const fn` getters, `title_rect(width)` and
  `bar_rect(width)`. Private fields so new metrics can be added without breaking callers.
- `TabStyle<'a>` (`Default` = `TabStyle::DEFAULT`): `with_y(f32)`, `with_icon(&'a str)`,
  `with_icon_color(Rgb)`, `with_closable(bool)`, `with_active_fill(Rgb)`, `with_row_fill(Rgb)`
  and getters.
- Layout, hit-test and drawing functions: `win_button_rect_with`, `win_button_at_with`,
  `draw_win_button_with`, `draw_win_button_animated_with`, `tab_natural_width_with`,
  `tab_widths_with`, `tab_rects_with`, `draw_tab_with`, `draw_tab_animated_with`,
  `new_tab_button_rect_with`, `draw_new_tab_button_with`, `draw_new_tab_button_animated_with`.

### `mdshared_ui::pane`

- `Metrics` (`Default` = `Metrics::DEFAULT`, matching `ROW`, `ROW_H`, `HEAD`, `SWITCH_H`,
  `SWITCH_ICON_W`, `HEAD_ACTION`, and the default paddings, radii, accent bar and splitter hit
  width), with `with_*` builders, `const fn` getters, `head_rect(pane)` and `body_rect(pane)`.
- Layout, hit-test and drawing functions: `draw_head_with`, `switch_rects_with`,
  `switch_labels_fit_with`, `switch_at_with`, `draw_head_switches_with`, `row_rect_with`,
  `row_at_with`, `draw_row_fill_with`, `splitter_rect_with`, `draw_splitter_with`.

## Verification

- Headless unit tests in `chrome::tests` and `pane::metrics_tests`:
  - Default-equivalence: existing functions vs `*_with(&Metrics::DEFAULT, ...)` produce identical
    rectangles, hit-test results and pixel buffers on both `LIGHT` and `DARK`.
  - Non-default metrics: taller title rows, denser pane rows, custom corner radii and hit widths
    update layout, pixels and hit-testing together.
  - CS5 overrides: non-zero `y`, custom icon and tint, `closable(false)` (even when active,
    hovered or pinned), and custom active/row fills.
  - Nonsense inputs (`NaN`, infinities, negative values, zero) never panic.
- Ignored specimen tests (`chrome_metrics_specimen`, `pane_metrics_specimen`) write light and dark
  PNGs at scale 1 and 1.5 under `target/specimen/`; not seen by a person.
- Verified on Windows; not run on Linux or macOS.
