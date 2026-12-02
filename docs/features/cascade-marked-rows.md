# Rich rows at every level of a cascade (`submenu::Cascade`, 2026-12-02, `feat/cascade-marked`, asked by mdmail)

mdmail builds rich menus with `Menu::new_marked` (danger and heading rows, two-line rows with a
lead, inline leads, chips, current rows, hint pills) and could not open a rich submenu at the
side of a rich menu: `submenu::Cascade` made its menus from plain items, so the app swapped the
second menu in place. The roadmap said "Not supported in `submenu::Cascade`" for K-e.

## What was found

The part that carries the rows was already there: `Cascade::new_marked(Vec<MarkedNode<T>>,
anchor)` (added with the radio marks) builds every level's menu with `Menu::new_marked` from
`MarkedNode`s, which hold a `MarkedItem` (the rich part is `Menu`'s own side table of `Rich`
beside the plain `Item`s), and `Cascade::new` is `new_marked` of its `Node`s converted. So no
new constructor, no change to `Node` (its fields are public, so it could not take one) and no
second code path were needed: `MarkedNode::new(Item::new(..).two_line(..).lead(..))` and
`MarkedNode::submenu(rich_item, children)` already worked at every level. What was missing was
the proof, the sheet, the documentation, and one behaviour.

## Added

- `Cascade::keeps_open(&self) -> bool`: true when the item of the last `Outcome::Chosen` is a
  multi-check row (`Item::multi_check`). Before, a cascade chose with `Menu::chosen`, so such a
  row did not turn its mark over and the app could not know it should leave the menu open. Now a
  click, Enter, Space and an access key choose with `Menu::activate`: the mark turns over and
  `keeps_open` says so. For every other item it is false, and a cascade of plain nodes is
  unchanged (the new field starts false and nothing else reads it).
- Tests, `submenu_rich_tests.rs`: a two-line row opens its submenu beside its own row
  rectangle after the delay; hit-testing and the anchor use the marked heights (a click at the
  bottom edge of the 52 px row opens it, a heading opens and closes nothing); danger, checked and
  multi-check rows report their ids by pointer and by keys; the keys skip headings at both levels
  (Down, Up wrap, Home, End, Right into a submenu that starts with a heading); Right opens and
  Left closes; a heading with children opens nothing; **a cascade of plain nodes draws the same
  pixels (both palettes) as the copy of the old path, a `Menu::new` with `submenu_rows` and a
  `Menu::new` submenu placed beside its row, and gives the same outcomes**; nonsense (an empty
  tree, NaN anchor and points, only headings, a 40 px area) does nothing and does not panic.
- The `#[ignore]`d sheet `cascade_marked_sheet`: an account menu (heading, two-line row, a
  danger row, a checked row, a multi-check row) with a submenu of colour rows
  (`inline_lead(Lead::Dot(..), 12.0)`) open beside the two-line row, written to
  `target/specimen/cascade-marked-{light,dark}[-150].png`.
- The module docs of `submenu` and `menu_rows` say that rich rows work at every level, and
  that a filter field does not.

## Behaviour

Everything of a cascade is as it was: the hover delay, the aim triangle, Right, Left, Enter,
Escape, access keys, drawing and the entrance. The submenu's anchor is the parent's
`row_rect`, so it follows rows of any height; a two-line row draws its arrow at the right,
centred on its height. A heading is disabled: neither the pointer nor the keys land on it, and
it opens nothing even with children.

## Left out

`Menu::with_filter` (a text field in the header that takes the typed keys) is not supported in a
cascade level: the cascade's key walk between levels does not know the field, and half of it
would be worse than none. Use a plain `Menu` for a filtered list.

## Run, and not run

Run on Windows: `cargo fmt --all`; `cargo clippy -p mdshared-ui --all-targets -- -D warnings`
and with `--features host`; `cargo test -p mdshared-ui --lib` (submenu, menu, then the whole
library); `bash .github/scripts/check-catalogue.sh`; the sheet, whose PNGs were looked at by
the author of the change in light and dark (not seen by a person). Not run: Linux and macOS (no
platform code touched), the other CI jobs of AGENTS.md, mdmail against this change.
