# Breadcrumb path bar (`breadcrumb::PathBar`, roadmap L6)

A clickable breadcrumb path bar with per-segment dropdown menus, middle collapsing or horizontal
scrolling when narrow, optional Up and Star (favourite) buttons, inline text editing with
asynchronous completions, an optional extra action row and a message line under the field.

Built once in `mdshared_ui::breadcrumb` to serve both local file managers (`mdfile`, PLAN §3.3 /
mockup 09) and multi-pane remote browsers (`Inbound`, Alternative B port C3 PathBar over SFTP,
WebDAV and S3).

## Design

- **Generic segments, no filesystem assumptions.** `PathBar<K, M>` takes `Segment<K>` values
  (display `label`, opaque key `K`, optional leading glyph and spoken name) and a `Separator`
  (`Chevron`, `Slash`, `Backslash`, `Arrow`). Nothing in `PathBar` parses paths or assumes drive
  letters. Local callers may optionally use `segments_from_path` and `edit_text_from_path`,
  which strip Windows verbatim prefixes via `mdshared_app::paths::strip_verbatim`.
- **Model / layout / drawing separation.** `PathBar::layout_with(area, measure)` (and
  `PathBar::layout(p, area)`) computes a fresh `Layout` each frame without caching rectangles
  or reading a clock. `Layout` exposes per-segment hit rectangles (`visible_segments`,
  `segment_rect`, `segment_at`) for drag-and-drop targeting (drawn via `DrawLook::drop_target`),
  plus `used_rect`, `remaining_rect` and `natural_width` so callers such as Inbound can place an
  inline filter box beside the bar.
- **Overflow modes.** `Overflow::CollapseMiddle` (default) folds middle segments into a `"…"`
  menu button (`Event::OverflowOpened`) whose items emit `Event::SegmentActivated(key)` when
  chosen. `Overflow::Scroll` keeps all segments at full width in a horizontally scrollable strip
  that starts scrolled to the current segment and pans via mouse wheel or keyboard focus.
- **Asynchronous chevron menus.** Clicking a chevron or pressing Down / Alt+Down on a focused
  segment opens the menu immediately in a pending state (`"Loading…"`) and emits
  `Event::ChevronOpened(key)`. Callers populate it later via `set_menu_items(&key, items)` or
  `set_menu_failed(&key, message)`; stale replies for another key are ignored.
- **Inline editing and completions.** Clicking empty space in the bar or calling `begin_edit`
  switches to `TextField` / `FieldInput` with the whole path selected (`Event::EditBegan`).
  Typing is never blocked and emits `Event::TextChanged(text)`. Callers provide completions via
  `set_completions(for_text, items)` (stale-guarded) or `replace_completions(items)`, an
  optional `ExtraRow` (e.g. `"Search for '…'"`, emitting `Event::ExtraRowActivated`), and an
  error/info message line under the field (`set_error` / `set_message`). Tab accepts a
  completion into the field, Up/Down walk the list, Enter emits `Event::Submitted(text)` (keeping
  edit mode open so an error can be shown or `set_segments` / `end_edit` can restore
  breadcrumbs), and Escape or a click outside restores breadcrumbs (`Event::Cancelled`).
- **Optional Up and Star.** Both are off by default (`with_up`, `with_star`). Star left-click
  toggles and emits `Event::StarToggled`; Star right-click (or Shift+F10 / Menu key) emits
  `Event::StarMenuRequested`, leaving the caller to anchor its favourites flyout to
  `Layout::star_rect()`.
- **Accessibility (`a11y`).** `PathBar::a11y` builds the AccessKit group, Up button, segment
  buttons, chevron menu buttons (`HasPopup::Menu`), `"…"` overflow menu button, Star toggle
  button, `EditableComboBox` edit field, polite live message line, and open popup menu, with
  `PathBar::a11y_target` for request dispatch.
- **New glyphs.** Added `glyph::STAR` and `glyph::ARROW_UP` to `mdshared_ui::glyph` and
  `glyph::ALL`.

## Verification

- Headless unit tests (layout across widths, middle collapse, scroll overflow, used/remaining
  space, per-segment hit rects, Up/Star optional toggles, keyboard navigation, async chevron
  menus and stale reply rejection, edit mode transitions, async completions, Tab/Down/Enter/extra
  row, generic remote S3/SFTP keys, local path helpers, nonsense inputs, `press::LetGo`, and
  `a11y` tree nodes) run on Windows.
- Draw smoke tests across `LIGHT`, `DARK`, `HIGH_CONTRAST_LIGHT` and `HIGH_CONTRAST_DARK` at
  scales 1.0 and 1.5 run on Windows.
- Specimen sheet test `breadcrumb_sheet` (`#[ignore]`) writes `target/specimen/breadcrumb.png`
  and `breadcrumb-150.png`; **not seen by a person**.
- Linux and macOS not run here (Windows workspace only; verified by CI).
