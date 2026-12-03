# TK-2, a navigation rail that collapses from labels to icons (`rail`)

Purge's request TK-2 (its `docs/TOOLKIT_REQUESTS.md`): the 1.0 shell's one sidebar, 200 DIP with
labels and 64 DIP with icons only, which Purge draws by hand today (`screens/mod.rs`, twice, once
per former design). A new module, `mdshared_ui::rail`, model plus drawing. Nothing existing was
changed. Provisional; written on Windows and run headless there; no person has seen it.

## What it is

- **Model** (`Rail`): `Item::new(id, glyph, label)` with `.badge(Badge)` (a muted or an accent
  count), `.at_foot()` and `.shortcut("Ctrl+1")`; `Rail::new(items).collapse_row("Collapse",
  "Expand")` for the optional collapse row (id `COLLAPSE`, always last). Head rows stack down from
  the top, foot rows up from the bottom, the collapse row lowest. `layout`, `hit`, `press`,
  `release` (a click when it ends on the row it began on: `Outcome::Chose(id)` or
  `Outcome::Collapsed(bool)`), `cancel` (a lost press, `Event::PressLost`: nothing held, nothing
  chosen, and a release after it does nothing), `hover`, `leave`, and `key` (Up, Down, Home, End
  move the keyboard without wrapping and without changing the selection; Enter and Space take the
  row). Every row, the collapse row included, is reachable by key in both states.
- **Collapsing** changes one flag. The selection and the keyboard's row are untouched. `width(anim,
  &look)` is the animated width between `Look::wide` (200) and `Look::narrow` (64) on
  `fluent::MOVE`; under reduced motion (or `Policy::Never`) it is the target at once and asks for
  no frame. The icons keep their place while the width moves, and the labels go once the rail is
  narrower than half way between the two.
- **Drawing** (`draw(p, pal, area, &look)`): the selected row has the `tokens::selected` fill (the
  palette's `on`; the accent with `on_accent` text under the toolkit's high-contrast palettes), a
  3 DIP rule at the leading edge (the accent; the ink on an accent fill, set 4 DIP in from the
  edge) and the semibold face; hover and press fills are the palette's. A count is a pill at the
  right of an expanded row (`draw_badge_sized`) and the small corner badge on the icon of a
  collapsed one (`badge_corner`). `Look::background` is `None`, `Flat(colour)` or `Wash { top,
  bottom }` (drawn with `Painter::gradient`). Text and icons are the palette's `text` (or the
  selected ink), so they keep their contrast on whatever the caller's background is, as long as
  the background is one that `text` reads on; the module checks it for four palettes over a
  `title` to `page` wash, but a caller's own colours are the caller's to check.
- **Tips**: `tip(area, &look, id)` and `tip_shown` (the row under the pointer, else the row the
  keyboard is on) give label, shortcut and anchor, only while collapsed; `Tip::place` hands them
  to `Bubble::tip_shortcut_beside`, to the right of the rail.
- **Accessibility** (feature `a11y`): `Rail::a11y` adds a tab list of tabs, each named with its
  count ("Programs, 27"; large counts with the toolkit's separators), and the collapse row as a
  button named by what it will do.

## How Purge uses it

One `Rail` in the model, built from the three pages (Programs with its count, Uninstall with
`set_badge(.., Some(Badge::accent(queue)))` while a run is live, History), Settings `at_foot()`
and `collapse_row`. Each frame: `rail.width(anim, &look)` gives the rail's width, the content card
starts there; `draw` takes the rectangle. Bold's wash is `Look::background`. Events go in as the
window loop gets them and the `Outcome` becomes the page change; the collapsed state is one bool
for Purge's settings. After everything else, `tip_shown(..)` then `place(..).draw(..)` draws the
bubble above the page. Purge's own rail rows are 44 DIP in the compact (icons) case; set
`Look::row_h` if that is kept.

## Not here

The pages; persistence; the tooltip's delay (Purge's own timer decides when to show `tip_shown`);
motion of the rows themselves (a fade of the hover fill, a slide of the selection); a scrolling
rail (rows past the area are clipped); drag to reorder.

## Not verified

- Not seen by a person. The specimens (`cargo test -p mdshared-ui rail_sheet -- --ignored`,
  `target/specimen/rail-{light,dark,hc-light,hc-dark}[-150].png`) were looked at by the agent only:
  expanded and collapsed, flat and wash, with counts, a foot row, a selected and a hovered row,
  and the keyboard's ring and tip, at 100% and 150%.
- Purge's tooltip for a collapsed icon also says the page's current operation (a second line).
  `Tip` has label and shortcut only; the caller adds the line when it draws its own bubble.
  Not built.
- A collapsed row's count badge is `badge_corner`'s: a two-digit count grows left over the icon,
  as the toolkit's corner badge always does, so "27" covers part of a 14 DIP icon.
- Not run on Linux or macOS (CI will). The tests read fills and compare drawings and do not
  depend on a font's widths. Not run: Purge itself with the module, the animation on a real
  frame loop, a screen reader on the tab list.
