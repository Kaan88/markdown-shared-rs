# A table's columns hidden, shown and moved by the user (roadmap L4)

A file list or a disk viewer's tree lets the user right-click the header to tick columns on and
off, and drag a title to another place; the choice is there again at the next start. `table`
refused both ("columns that can be hidden or put in another order"). It now does them, opt-in:
a table that calls none of the new functions is laid out, hit, drawn and saved exactly as
before (tested against a copy of the old layout and the old header drawing, pixel for pixel).

The code is `crates/mdshared-ui/src/table/chooser.rs`, a second `impl Table`; the example is
`cargo run -p mdshared-ui --features host --example table_columns`.

## A column keeps its name

The application still names a column by its index in `Table::columns()`, the declared order.
`cell(row, k)`, `spans()[k]`, `HeaderHit::Title(k)`, `toggle_sort(k)` and `set_width(k, ..)`
all mean the same column wherever the user put it, so the code that draws a row does not
change. What changes is only this: draw the cells of `table.shown()` (the shown columns' indices
from left to right) in place of `0..columns().len()`. A hidden column's `cell` has no width and
sits at the table's right edge; `draw_cell_text` draws nothing into it, but a cell that draws
an icon of its own would, hence `shown()` or `is_shown(k)`.

`spans()` is still indexed by the declared index, so once a column has moved the spans no
longer run left to right in that order. `draw_header` and `draw_header_styled` needed no
change: they draw each column in its own cell.

## The model

| Call | What it does |
|---|---|
| `Table::with_pinned(&[id, ..])` | Pins columns: a pinned column is never hidden, never moved, has no row in the menu, and no other column can be moved across it. The name column, a tree's outline column. |
| `shown()`, `order()`, `is_shown(k)`, `is_pinned(k)`, `is_declared_arrangement()` | Questions. `order()` has every column, the hidden ones in the places they come back to. |
| `can_hide(k)`, `set_shown(k, on) -> bool` | Hide and show. Refused (false, nothing changes): a pinned column, a column that is not there, and **the last shown column that is not pinned**, so neither the menu nor a line can leave a table of nothing or of pinned columns only. |
| `can_move_before(k, before)`, `move_before(k, before) -> bool` | Puts column `k` just before column `before`, or last for `None`. Refused: a pinned `k`, a move across a pinned column, a place it already has. |
| `step_column(k, forward) -> bool` | One place left or right among the shown columns: what a key or a "Move left" row would call. |
| `reset_columns() -> bool` | Every column shown, in the declared order. Widths, flexes and the sort stay. |

`Column::fixed()` already meant "its edge cannot be dragged", so the new property is called
pinned, and it lives on the table (`with_pinned`), not on `Column`: `Column`'s fields are all
public, and an application that builds one with a literal would not compile with one more.

**The sort when its column hides:** kept. `sort()` still names the column, the rows stay as
they are, no title carries the mark meanwhile, and the mark is back with the column. Explorer
does the same; falling back to another column would reorder the rows under the user for
ticking a box. `toggle_sort(k)` and the sort mark follow the column when it moves.

**Widths:** a hidden column keeps its own width, its flex and its place. The width it leaves
goes to the shown columns that have a `flex` (the stretch column grows); when none of the shown
columns has one, the table is narrower and the view is empty on the right, as a table with no
flex column always was. Hiding the stretch column gives its share to another shown column with
a flex, or to nobody. An edge drag still freezes every shown column at its laid-out width, and
now leaves the hidden ones alone (they would otherwise be saved as 0). The arithmetic is the
old layout run over the shown columns in their order: a table with columns hidden and moved has
the spans of a table declared with just those columns in that order (the tests compare them).

## The header's menu

`table.column_menu("Reset columns", |c| c)` gives `Vec<menu::Item<T>>`: one checkable row per
column that is not pinned and has a title, in the **declared** order (the rows do not move
when the columns do), ticked when shown; then, after a separator, the reset row with the
caller's text. The row of the last column that could be hidden is ticked and disabled; the
reset row is disabled while there is nothing to reset. The closure makes the caller's own row
id from a `ColumnChoice` (`Toggle(k)` or `Reset`), for a menu that has other rows too.

The application opens the menu and owns its events, as with every menu:

```rust
// A secondary press in the header:
if table.hit(header, x, y).is_some() {
    table.cancel();
    self.menu = Some(Menu::new(table.column_menu("Reset columns", |c| c), x, y, false));
}
// A click while it is open:
if let Outcome::Chosen(choice) = menu.click(x, y) {
    if table.apply_choice(choice) { save(table.to_setting()); }
}
```

A column with no title (ticks, icons) has no row: pin it, or add a row of your own that
carries `ColumnChoice::Toggle(k)`.

## Dragging a title

Three calls replace `press`, `drag` and `release` in the application's handlers, and one is
new:

| Event | Call | Answer |
|---|---|---|
| Primary press | `press_movable(header, x, y)` | `Option<HeaderHit>`, as `press` |
| Pointer move with the button down | `drag_to(header, x, y)` | `bool`: redraw |
| Release | `release_at(header, x, y)` | `HeaderRelease::{Nothing, Resized(k), Click(k), Moved(k), Unmoved(k)}` |
| Escape, `host::Event::PressLost` | `cancel()` | `bool`: redraw |

**How a click, a resize and a move are told apart.**

1. A press within `EDGE_GRIP` (4 px) of the right edge of a resizable column takes hold of that
   edge, exactly as before, and can become nothing else: `drag_to` is `drag`, the release is
   `Resized(k)`. Edges are tested before titles, as `hit` always did.
2. A press on a title is only remembered. While the pointer stays within `MOVE_THRESHOLD`
   (4 px, `dnd::THRESHOLD`, a square: across or down) nothing moves, and the release on the
   same title is `Click(k)`: the application calls `toggle_sort(k)`. Released elsewhere it is
   `Nothing`, the old rule ("a press and its release on the same title"). "The same title" is
   the whole width of that column in the header, its own edge grip included: a title press let
   go within 4 px of its column's right edge is still a click, as with `press` and `release`.
3. Once the pointer has gone further, the title is on its way. From then on `hit` answers that
   title wherever the pointer is, and the release is `Moved(k)` or `Unmoved(k)`, never a click:
   a drag that ends where it began does not sort. A pinned title never moves, but past the
   threshold its gesture is not a click either: nothing is drawn and the release is `Nothing`.

While a title moves, `moving()` gives a `TitleMove { column, ghost_x, mark_x }`: where the
picture of the title is (the pointer keeps the place in the title it took hold of; the picture
stays inside the table) and where the column would be put. The place is the nearest, to the
pointer's `x`, of the lines between shown columns and the two ends **that the column may go
to**; a line across a pinned column is not one of them, so a title dragged far left over a
pinned Name is marked just after Name. `mark_x` is `None` where letting go would move nothing
(either side of the column's own place). The release moves the column to the place last
marked, not to the release's own point, so the column lands where the mark was drawn.

`draw_header_move(p, pal, &table, header)`, called after `draw_header`, draws it: the title
left behind dimmed, an opaque picture of the title at the pointer, and a 2 px accent line over
the header's height at the mark (kept whole inside the table at either end). It draws nothing
while no title is moving, so it can be called every frame. The first version drew the picture
at `dnd::IMAGE_OPACITY`; on the sheet the title underneath showed through the dragged one and
both were hard to read, so the picture is opaque.

`cancel()` puts a moving title back; an edge in hand is let go and its column keeps the width
it was dragged to (as `release` does). A call that hides, shows, moves or resets a column
lets go of a title in hand too; a call that changes nothing (and returns false) leaves it held.

**Keyboard: what is missing.** There is no keyboard way to pick a title up and carry it, and
nothing here knows which title has the keyboard. Hiding and showing are reachable through the
menu (the menu has its own keys; opening it from the keyboard is the application's).
`step_column(k, forward)` is the piece a caller needs to bind keys or to add "Move left" and
"Move right" rows. Also not here: a view that scrolls sideways while a title is held at its
edge (`dnd::AutoScroll` is the caller's to add), and columns sliding aside under the picture.

## The settings line

`to_setting()` writes two more parts after the widths and the sort:

```text
1:180,2:90,3:90,4:76,5:136,6:86;sort=2:desc;order=1,5,2,3,4,6;hidden=3,6
```

`order=` lists every column's id in the order shown (hidden ones in their places); `hidden=`
lists the hidden ids, and is written with nothing after it when none is hidden.

- **Only an arranged table writes them.** A table whose columns were never hidden, shown or
  moved, by a call or by a line it read, writes the line as it always did.
- **A line without them leaves the arrangement as it is**, like a line without `sort=`. In a
  table just built that is "all shown, declared order"; in an application that hides a column
  as its own default (`set_shown(k, false)` before `apply_setting`) the default stands. That
  is also why "all shown" is written out once the user has arranged anything: otherwise a user
  who showed everything would get the default-hidden column hidden again at the next start.
- **An older version of the application** reading a newer line skips the parts it does not
  know (`apply_setting` always skipped unknown `;` parts).
- **Columns added by a newer version** (ids the line does not name): each stands just after
  the column declared before it, or first if it is declared first, and is shown or hidden as
  the application declared it. **Columns removed** (ids the table does not have) are skipped.
- **A hand-edited line** never panics and never breaks the rules: ids twice, not numbers, out
  of range and blanks are skipped; the last `order=` or `hidden=` part counts; with only
  `hidden=` it is the whole hidden set; then pinned columns are shown and put back in their
  places, and if every column that could be hidden is hidden, the first of them is shown.
  `with_pinned` after `apply_setting` repairs in the same way, and a column on the wrong side
  of a pin goes back to the stretch between pins it was declared in, keeping the order it was
  given there. For a table with no column of the application's own hidden, the order of the
  two calls does not matter. When the application hides columns as its own default before either
  call, the result can depend on the order: call `with_pinned` first, when building the table.

## What was verified

Tests (`table/chooser_tests.rs`, `chooser_drag_tests.rs`, `chooser_draw_tests.rs`; 21 tests):

- A never-arranged table against a copy of the old layout and the old hit test written out,
  over 400 seeded tables, and its settings line checked to have no `order=` or `hidden=` part
  and only the old number of `;` (not compared byte for byte with a copy of the old writer;
  the writer's old parts are unchanged code); and its header against a copy of the old header
  drawing, pixel for pixel, light and dark, at scale 1 and 1.5, three widths.
- The order and the hidden set against a plain list of indices under 4,800 seeded hides, shows,
  moves, steps and resets, with the refusals; after every step the spans against a table
  declared with just the shown columns in the shown order.
- The header of an arranged table, pixel for pixel the header of a table declared that way;
  the sort mark in the sorted column's cell and nowhere else; no mark while it is hidden.
- Sort and resize with hidden and moved columns; widths kept while hidden; the stretch column.
- The menu's rows and every choice.
- The settings line: round trip (and 200 seeded arrangements), an older line, a line from a
  version with other columns, eight damaged lines and 3,000 seeded random ones.
- The drag: click against move at the threshold, an edge that never becomes a move, the mark's
  places, the pinned column, cancel, and 8,000 seeded presses, moves, releases and cancels
  against a plain model of what is held and a plain nearest-line rule.
- The move's drawing: the mark's pixels in the accent and no accent elsewhere, nothing outside
  the header or the columns involved, nothing at rest, and not one pixel for nonsense
  rectangles.
- A settings line that crosses a pin, a pin in the middle, two pins, pinning after an
  arrangement; a long drag on a pinned title that ends on it is not a click.

The sheet `cargo test -p mdshared-ui table_columns_sheet -- --ignored` writes
`target/specimen/table-columns.png` and `table-columns-150.png`: six columns as declared; two
hidden and one moved; the menu open; a title on its way with its mark; light and dark. The
agent opened both and looked: no title or cell is elided, the sort mark is on Size in every
panel, the mark is on the line between Name and Modified.

The example ran on Windows 11 in the background (`MDSHARED_BACKGROUND=1`) with `--script
--seconds 2` three times in a row: the first hid Allocated through the menu's own click
handler and saved the line, the second loaded it, showed five columns and ticked Allocated
back, the third loaded six. It exits by itself.

What was run: see the commit. **Not tried by a person**: nobody has right-clicked the header
or dragged a title with a real pointer; the look of the picture and the mark is **not seen by
a person**. Not run: Linux, macOS.
