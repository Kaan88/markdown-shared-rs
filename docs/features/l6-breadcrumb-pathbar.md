# Breadcrumb path bar (`breadcrumb::PathBar`, roadmap L6)

A clickable breadcrumb path bar with per-segment dropdown menus, middle collapsing or horizontal
scrolling with explicit overflow indicators, optional Up and Star (favourite) buttons, inline text
editing with asynchronous generation-tracked completions, an optional extra action row and a message
line under the field.

Built once in `mdshared_ui::breadcrumb` to serve both local file managers (`mdfile`, PLAN §3.3 /
mockup 09) and multi-pane remote browsers (`Inbound`, Alternative B port C3 PathBar over SFTP,
WebDAV and S3).

## Design

- **Generic segments, no filesystem assumptions.** `PathBar<K, M>` takes `Segment<K>` values
  (display `label`, opaque key `K`, optional leading glyph and spoken name) and a `Separator`
  (`Chevron`, `Slash`, `Backslash`, `Arrow`). Nothing in `PathBar` parses paths or assumes drive
  letters. Local callers may optionally use `segments_from_path` and `edit_text_from_path`,
  which strip Windows verbatim prefixes via `mdshared_app::paths::strip_verbatim`.
- **Model / layout / drawing separation.** The module is split into focused submodules (`model`,
  `layout`, `popup`, `input`, `draw`, `a11y`). `PathBar::layout_with(area, measure)` (and
  `PathBar::layout(p, area)`) computes a fresh `Layout` each frame without caching rectangles or
  reading a clock. Rectangles below 1 logical px return an empty layout without panicking.
  `PathBar::with_sizes` / `set_sizes` sets the single effective `Sizes` used uniformly across
  measurement, `field_area` and drawing.
- **Per-segment hit rectangles and space contract.** `Layout` exposes per-segment hit rectangles
  (`visible_segments`, `segment_rect`, `segment_at`) for drag-and-drop targeting (drawn via
  `DrawLook::drop_target`); in edit mode these are empty while `natural_width` stays populated.
  By default the bar fills its given `area` (`remaining_rect` is empty; call `preferred_width` to
  measure-then-layout). With `with_fit_content(true)`, the bar constrains its painted footprint
  (including Up and Star) to content width in breadcrumb mode and returns the genuinely unused
  adjacent space in `Layout::remaining_rect()`, guaranteed never to overlap any bar control.
- **Overflow modes.** `Overflow::CollapseMiddle` (default) folds middle segments into a `"…"`
  menu button (`Event::OverflowOpened`) whose items emit `Event::SegmentActivated(key)` when
  chosen, falling back to an overflow-only button listing all segments at extreme narrow widths.
  `Overflow::Scroll` keeps all segments at full width in a horizontally scrollable strip starting
  at the earliest whole-segment boundary that keeps the current folder visible (falling back to
  an overflow-only `"…"` button or elided single segment at very narrow widths so the viewport is
  never empty), with keyboard-reachable (`FocusTarget::{ScrollLeft, ScrollRight}`) and clickable
  leading/trailing overflow indicator buttons (`scroll_left_rect` / `scroll_right_rect`, visible
  in high contrast) in reserved slots outside `scroll_view_rect` whenever `can_scroll_left()` /
  `can_scroll_right()`. Wheel deltas are taken directly in logical px with
  winit/`host::Event::Wheel` sign and normalized for popup menus.
- **Explicit reconciliation & non-mutating drawing.** Use `bar.layout_mut(&mut p, area)` (or
  `layout_with_mut`) as the per-frame entry point to compute layout and reconcile focus/popups in
  one call; `set_menu_items(&layout, request, items)` and `set_menu_failed(&layout, request,
  message)` also reconcile against `layout` first so a vanished chevron can never resurrect on a
  later widen. Likewise, an open completion popup closes when `layout.field_rect` collapses to
  empty (keeping fresh suggestion data and reopening automatically once the field is visible
  again). `draw_pathbar_popup` never mutates semantic model state. Open overflow menus record
  their collapsed range and close on resize when that range changes; scroll panning reconciles
  focus to a visible segment so keyboard activation, focus ring and `a11y` focus always agree.
- **Generation-tracked asynchronous chevron menus.** Clicking a chevron or pressing Down /
  Alt+Down on a focused segment opens the menu immediately in a pending state (`"Loading…"`) and
  emits `Event::ChevronOpened(key, RequestId)`. `RequestId` is local to one `PathBar` instance
  (multi-pane callers should correlate by `(pane_id, RequestId)`). Callers populate it later via
  `set_menu_items(&layout, request, items)` or `set_menu_failed(&layout, request, message)`;
  stale, reordered, vanished-anchor, or duplicate replies are rejected.
- **Inline editing, IME, FieldInput routing and async completions.** Clicking empty space in the
  bar or calling `begin_edit` switches to `TextField` / `FieldInput` with the whole path selected
  (`Event::EditBegan`); calling `begin_edit` again while editing selects the current draft without
  replacing it (`begin_edit_with` replaces it). Programmatic edits (such as `a11y` `SetValue`)
  use `set_field_text(text)` to invalidate completions and emit `Event::TextChanged`; completion
  generation tracking is guaranteed only for text changes made through `PathBar` (`set_field_text`
  and input), while `field_mut()` is for selection, styling and caret operations only. While an
  IME preedit is active, Enter/Tab/Up/Down are consumed and the first Escape clears the preedit
  without leaving edit mode. Delayed completions arriving while `FieldInput::menu_open()` are
  stored without opening underneath the edit menu and reopen automatically when that menu closes.
  An open `FieldInput` edit menu gets first refusal on pointer, wheel, secondary press, release,
  key, and menu-key events (`edit_key`, `edit_press`, `edit_move`, `edit_release`,
  `edit_secondary_press`, `edit_menu_key`). Enter emits `Event::Submitted(text)` (keeping edit
  mode open for `set_error` / `set_message` or navigation); Escape or a click outside emits
  `Event::Cancelled`.
- **Optional Up and Star.** Both are off by default (`with_up`, `with_star`). Star left-click
  toggles and emits `Event::StarToggled`; Star right-click, Shift+F10, or `menu_key` (for
  `host::Event::MenuKey`) emits `Event::StarMenuRequested`, leaving the caller to anchor its
  favourites flyout to `Layout::star_rect()`. Pointer, keyboard and `a11y` activation share the
  same guarantee: the underlying Star/Up action is always suppressed while any menu (chevron,
  overflow, or `FieldInput` edit menu) is open (pointer and `a11y` dismiss the menu, while
  keyboard `Enter` with no highlighted row stays owned by the active menu).
- **Accessibility (`a11y`).** `PathBar::a11y` builds the AccessKit group with children in visual
  left-to-right order (Up, ScrollLeft, segments/chevrons with `"…"` overflow at its visual
  position, ScrollRight, Star), reconciles collapsed/panned focus and omits vanished-anchor or
  stale-overflow popups, exposes an open `FieldInput` edit menu via `a11y::cascade`
  (`A11yTarget::EditMenuRow`) with precedence over the completion list, maps all nodes back via
  `PathBar::a11y_target`, and dispatches checked activation for every target (including menu
  rows, completions, extra row and edit-menu rows) via `PathBar::activate_a11y`.
- **New glyphs.** Added `glyph::STAR` and `glyph::ARROW_UP` to `mdshared_ui::glyph` and
  `glyph::ALL`.

## Verification

- Headless unit tests (`layout_tests`, `input_tests`, `draw_tests` including pixel comparisons
  against palette colours, `a11y` tree ordering/precedence/reconciliation, IME preedit, async
  generation tokens, wheel deltas, `FieldInput` routing, `fit_content` non-overlap, sub-1px
  heights, extreme narrow collapse, and `glyph::tests`) run and passed on Windows.
- Specimen sheet test `breadcrumb_sheet` (`#[ignore]`) wrote `target/specimen/breadcrumb.png`
  and `breadcrumb-150.png` (inspected by the agent; **not seen by a person**).
- Linux and macOS: **not run**.
