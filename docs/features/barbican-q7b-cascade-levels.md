# Cascade levels: a filter at the top of a level, and children that arrive later (`submenu::Cascade`, 2026-12-03, `feat/q7b-cascade-levels`, asked by mdmail)

This is the second half of mdmail's request for the cascade menu (the first, root placement
options, is `barbican-q7a-cascade-placement.md`; this branch is built on it and merges after it).

1. "Filtered levels (so Move to can be a cascade)": Move to, a field to type in, then a long list
   of folders. A level of a cascade (the root or a submenu) can have a filter field at its top.
2. "Set/replace a submenu's children after build while open, with a loading placeholder row until
   they arrive": Copy to account, then an account, then that account's folders, loaded on a worker
   thread. Until now mdmail had to close the cascade and open a separate menu.

Both are opt-in. A cascade that uses neither is built, placed, drawn and answers keys as before.

## What was found

- Every level of a cascade is already a `Menu`, so `Menu::with_filter`, `filter_key` and the
  header drawing needed no new machinery; only a way to ask for them per level and a way to give
  the filter the key first. `Cascade::key` has no text or modifiers, so a new `key_typed` carries
  them and `key` is `key_typed` of none.
- The filter hides rows, it never removes them, so a row keeps its index. `path()`, the opener
  of a submenu and `opens()` all stay right after filtering, and a row with children is still
  openable once shown.
- `Node` has public fields, so it could not grow; `MarkedNode`'s are private, which is where the
  new per-node state (a filter placeholder, a lazy state) lives. `Outcome` is exhaustive, so the
  "children wanted" report is a polled accessor, not a new outcome.

## API

All additions; nothing existing changed signature, and the new public struct is
`#[non_exhaustive]`.

- `Cascade::root_filter(placeholder)`: a filter field on the root (closes submenus, like the other
  builders).
- `MarkedNode::with_filter(placeholder)`: a filter field on the submenu this node opens.
- `Cascade::key_typed(key, mods, typed, repeat) -> Outcome`: `key` for a cascade with filtered
  levels. `key` is `key_typed(key, Mods::default(), None, false)`.
- `Cascade::matches(level) -> usize`: rows on show at a level.
- `MarkedNode::lazy(item, loading)`, `MarkedNode::when_empty(words)`: a row whose children are
  loaded later, and what its submenu says when they arrive empty (default "Empty").
- `Cascade::take_wanted() -> Vec<ChildrenWanted<T>>`, `ChildrenWanted { path, id }`: the rows whose
  children are wanted, once each; `path` is the rows from the root, as `Cascade::path` names them.
- `Cascade::set_children(path, items) -> bool`, `set_failed(path, words) -> bool`,
  `refresh(path) -> bool`.
- `From<Item<T>> for MarkedNode<T>`, so a list of items is a list of nodes.
- Private: the placeholder menu, the rebuild in place, `Cascade` fields `root_filter`, `wanted`,
  `by_key`.

## Behaviour and choices

**Filter scope: the level only.** A filter searches its own level's rows and never descends. The
field filters what the user sees at that level; searching below would show rows from submenus that
are not open, which has no place to draw a submenu opener. (It would need a flat list, which is a
plain `Menu::with_filter`.) Rows keep their place, so nothing about paths changes.

**Keys.** `key_typed` gives the keyboard's level's filter the key first.
- Typing edits the query and lets the lit row go; a submenu that row had open closes.
- Down lights the first match, Up and Down move among the matches only (wrapping), Up from the
  first returns to the field, Up in the field does nothing.
- Enter in the field lights the first match and chooses it, or opens its submenu.
- Escape empties a query (`Outcome::Changed`), as in a filtered `Menu`; with nothing to empty it is
  the cascade's Escape (close the innermost submenu, or `Outcome::Close` in the root). A held Escape
  that cleared the query is swallowed.
- Left moves the caret while the field holds text and no row is lit; otherwise it is the cascade's
  Left (an empty field, or a lit row).
- Right and Space on a lit row are the cascade's. Access keys do not work in a filtered level:
  letters are typed. When `typed` is `None` a `Char` key is taken as the letter it names.
- The pointer: moving into a level's header unlights the level's rows, which is the keyboard being in
  the field. Presses on the field go to `menu_mut(level)` and `filter_field_mut()`, as for a plain
  filtered menu.

**A submenu's query starts empty each time the submenu opens;** the root's lasts as long as the
cascade.

**Lazy rows.** A lazy row opens a submenu holding one disabled row in the caller's words and queues
one `ChildrenWanted` (path and the row's item id). It is reported once: closing and reopening while
it still loads asks nothing again. The application polls `take_wanted` after the events it passes in
(a submenu opens from a tick, a click or a key) and calls `set_children`.

**Closed meanwhile: stored.** Children set while the submenu is closed are written into the tree and
shown when it next opens, with no request. (The alternative, dropping them, would make a slow
answer lost for no reason.) The same holds for a row never opened.

**Open: rebuilt in place.** Deeper submenus close; a filter's query is kept; the lit row stays on
the row with the same label, else the same place clamped to the new length, else the first row; if
the keys had just entered the placeholder (Right, Enter) the first row is lit, if the pointer opened
it nothing is lit; the menu is placed again at the next draw, so a longer list slides up at the
bottom edge and a taller-than-the-area list scrolls. The animation is asked of the same id as before
so the entrance does not play again, and the shadow is the same look. Hit-testing waits for that
draw (the cascade owns no painter); the app marks damage for `presence_bounds` before the call and
after the next draw.

**Replacing existing children (refresh).** `set_children` replaces whatever a row had, lazy or
plain. `refresh` queues another request and leaves what is shown, so old rows stay until the new
ones arrive. A plain (non-lazy) submenu cannot be emptied (`set_children` returns false), because a
submenu of no children is a leaf. A lazy row can: its disabled row says `when_empty`.

**Failure.** `set_failed(path, words)` shows the words in the disabled row and drops the children.
Opening the row again retries (queues a request, shows the loading words).

**No filter while only a placeholder is shown.** A lazy node given `with_filter` gets its field when
its children arrive; a placeholder row the query could hide would leave an empty menu.

## Default unchanged

No public signature, field or enum changed. Without `root_filter`, `with_filter` or `lazy` no menu
gets a filter, no row is lazy, nothing is queued, and every path through the old code is the same
call.

- `a_cascade_that_uses_neither_ability_draws_as_the_menus_built_by_hand`: light and dark, root and an
  open submenu, pixel for pixel against `Menu::new` menus built by hand the way the cascade built them
  before (and no request).
- `a_cascade_of_marked_nodes_and_one_of_nodes_are_the_same_cascade`: `Cascade::new` and
  `new_marked` of converted nodes, same pixels.
- `a_level_without_a_filter_takes_keys_as_before_whatever_is_typed_or_held`: `key` and `key_typed`
  (with text and the repeat flag set) answer identically, with the same highlight and depth, for a
  run of keys on a cascade with access keys.
- All the existing `submenu`, `menu` and q7a tests pass unmodified.

## Tests (`submenu_levels_tests.rs`)

Filter at the root and in a submenu: keys and matches, no matches, opening a child after filtering by
key, Enter and click, Escape clearing then closing, Left with and without text, a held Escape, the
filter not descending, a submenu's query reset on reopening. Lazy rows: the placeholder shown (drawn
as a hand-built disabled one-row menu, so no text colour is compared), the request reported once,
from a click, a hover tick and a key, `set_children` while open and while closed, refresh, empty and
failure words and the retry, the keyboard position after replacing (by label, by place, first row, and
none for the pointer), submenus beside it closing, a query kept, re-placement near the bottom edge,
the animation at rest equal to `draw_in_presence`, damage inside `presence_bounds`, nonsense paths.
Measured values only: no test assumes a font width or an exact colour in text.

## Specimens

`#[ignore]`d `q7b_cascade_sheet` writes `target/specimen/q7b-{filter,loading,loaded}-{light,dark}[-150].png`.
Copied to `C:\Users\kaank\Desktop\toolkit-specimens-2026-12-03\q7b\`.

## Left out

A filter that searches below its level, a timeout on a load, a result channel (the application owns
its worker), a filter while only the placeholder shows, right-to-left.

## Run, and not run

See the pull request for the commands and counts. Not seen by a person: the specimens. Linux and
macOS were not run.
