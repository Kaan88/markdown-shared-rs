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
  row). Every row, the collapse row included, is reachable by key in both states. Tab is the
  caller's: Tab into the rail is `enter()` (the keyboard goes to the selected row, else the first),
  Tab out is `focus(None)`; until then Enter and Space are `Ignored`. After `Outcome::Collapsed`
  the rail's width changes under a pointer that has not moved, so the caller calls `hover` again
  at the new width.
- **Collapsing** changes one flag. The selection and the keyboard's row are untouched. `width(anim,
  &look)` is the animated width between `Look::wide` (200) and `Look::narrow` (64) on
  `fluent::MOVE`; under reduced motion (or `Policy::Never`) it is the target at once and asks for
  no frame. The icons keep their place while the width moves, and the labels go once the rail is
  narrower than half way between the two, in both directions (an expanding rail is drawn as a
  collapsed one until it is past half way, so no count pill lands on an icon).
- **Drawing** (`draw(p, pal, area, &look)`): the selected row has the `tokens::selected` fill (the
  palette's `on`; the accent with `on_accent` text under the toolkit's high-contrast palettes, or
  under any palette when `Look::high_contrast` is set, which Purge sets from `cx.high_contrast()`
  because the system's contrast theme is not one of the two constants), a
  3 DIP rule at the leading edge (the accent; the ink on an accent fill, set 4 DIP in from the
  edge) and the semibold face; an accent count on a row selected in the accent is drawn inverted so
  its pill still shows; hover and press fills are the palette's. An accent count is a filled pill at the
  right of an expanded row (`draw_badge_sized`), a muted one plain muted text; a collapsed row
  draws none (see the opt-ins below). `Look::background` is `None`, `Flat(colour)` or `Wash { top,
  bottom }` (drawn with `Painter::gradient`). Text and icons are the palette's `text` (or the
  selected ink), so they keep their contrast on whatever the caller's background is, as long as
  the background is one that `text` reads on; the module checks it for four palettes over a
  `title` to `page` wash, but a caller's own colours are the caller's to check.
- **Follows the rev 4 mockup by default** (`.rail` CSS), each with an opt-in `Look` field for the
  toolkit's earlier drawing. A collapsed row draws no count (`.compact .rail button>span{display:none}`);
  the count is in the row's tip ("Programs, 27") and its accessible name, and
  `Look::collapsed_badges` brings back the corner badge on the icon (off). A muted count in an
  expanded row is plain muted text with its right edge 12 DIP in, no fill and no frame
  (`.rail .badge`); `Look::count_pill` brings back the framed pill (off); an accent count is a
  filled pill either way. The collapse row is `Look::fold_h` high (30) in the muted ink
  (`Look::fold_muted`, on), as `.rail .fold`; `fold_h: 36.0, fold_muted: false` is the earlier
  full row. Hits, keys and the accessible node are the same.
- **Tips**: `tip(area, &look, id)` and `tip_shown` (the row under the pointer, else the row the
  keyboard is on) give label (with the count when the row has one), shortcut and anchor, only while collapsed; `Tip::place` hands them
  to `Bubble::tip_shortcut_beside`, to the right of the rail.
- **Accessibility** (feature `a11y`): `Rail::a11y` adds a tab list of tabs, each named with its
  count ("Programs, 27"; large counts with the toolkit's separators), and the collapse row as a
  button named by what it will do and carrying its expanded state. A tab's node is
  `a11y::item_id(a11y::id(author), id)`; `a11y_node` and `a11y_row` map a row to its node and a
  node (a screen reader's click or focus) back to the row, and `RailNodes::focus` is the node of
  the row the keyboard is on, for `Tree::end`.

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
- Not run on Linux or macOS (CI will). The tests read fills and compare drawings and do not
  depend on a font's widths. Not run: Purge itself with the module, the animation on a real
  frame loop, a screen reader on the tab list.

## Run

On Windows: `cargo fmt --all --check`; `cargo clippy --release --workspace --all-targets -- -D
warnings`; the same for `-p mdshared-ui` with `--features recycle,media-session,notify,a11y,host,
term`; `cargo test --release -p mdshared-ui --features recycle,media-session,notify,a11y,host,term
rail::` (the rail's tests including the three-plus `a11y_tests`, the sheet ignored);
`bash .github/scripts/check-catalogue.sh`. Not run: the ignored sheet test again after the
review's changes, and anything on Linux or macOS.
