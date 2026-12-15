# L22: rubber-band selection and column sizing

For mdfile's Details view (item 19) and the table and marquee part of Inbound's
Neon Alternative B, C7 (INT-01, INT-02, INT-04). C7's scheduler `DaysField` is separate.
All calls are opt-in, with no feature flag. No existing input route changes.

## One `select::Marquee::default()` per list

1. Use the body rectangle, excluding the header and scrollbar, with `rows.view` equal
   to its height. On primary down call `press(&rows, body, (x, y), on_item, mods, &selection)`.
   Hit-test the drawn icon and the visible name, not the whole cell. `on_item` leaves
   that gesture to the file drag. On true, capture the pointer and defer the ordinary click.
2. Call `drag(&rows, body, (x, y))` on moves, after scrolling and on the final position.
   After the `dnd` threshold it returns true. Redraw, and call `tick(&mut rows, body, now)`.
   While that returns true, redraw and schedule another tick after `dnd::FRAME`
   (Inbound: 30 ms instead). Ticks accumulate subpixel motion even far down a list.
   The press stays in content coordinates; only the moving end stops at the viewport.
3. Draw `marquee.preview().unwrap_or(&selection)` and then
   `select::draw_marquee(p, pal, &rows, body, &marquee)`. `band` gives the unclipped
   rectangle for custom drawing. For mdfile Look A use 28 px rows, 4 px corners,
   `pal.on` for selection, hover `#ececec` (dark `#2b2b2b`), and `Painter::outline`
   in `pal.accent` for keyboard focus. `pal.selection` is for text.
4. `release(&mut selection)` commits a drag. If false on an accepted press, handle the
   click normally (`Selection::click` on a row, `clear` below the list unless modified).
   On Escape, a lost press or before remapping rows, `cancel` instead (`press::LetGo`
   also works). Stop scheduling ticks. Cancellation leaves the committed selection intact.

The press fixes modifiers and copies runs only with Ctrl. Plain replaces; Ctrl adds to
the original runs, matching `Selection::set_band`. Shift includes the previous anchor
through the band; Ctrl+Shift adds that interval. The cursor follows the moving end.
The preview inserts one interval, not one index per row. Both endpoints stay in content
coordinates until drawing. No grid or sideways scrolling.

For Inbound's tree use `Outline::visible()` as the index space, **including** open
folder rows in `Rows::count` so the geometry matches. For both preview and commit,
map selected indices to `visible[i]`, skip `row.expanded`, and use `row.id` for
the rest. A closed folder is one unit: the application applies that tick to the
subtree and computes three-state checkboxes. Cancel before changing the flat order.

## Header

Keep the declared `Vec<Column>` before loading settings. Build the table with
`with_deferred_resize(false)` for mdfile or `with_deferred_resize(true)` for Inbound.
This lets the first click pass through `press`/`release` without changing any column.
The Inbound variant uses a 7 px grip and on the first actual resize by pointer or key
fixes the displayed widths (including Name), then assigns flex to the last shown
column even after hiding or reordering. That column takes spare space and shrinks to
its minimum unless itself sized last, in which case its chosen width is a floor.

On the second primary press
of a double click, try `table.reset_edge(header, x, y, &defaults)` before `press` or
`press_movable`. Consume `Some(k)` instead of sorting or beginning another drag.
This restores width and flex by id (the switched last-column policy takes precedence);
it does not auto-fit text or reset the arrangement.
The application tracks header focus. Pass the focused declared index to
`table.resize_key(k, &key, mods)` for ten-pixel Shift+Left/Right steps from the
displayed width, limited by the minimum. Redraw and save on a change. As before,
`to_setting` stores widths, not flex; loading starts with the application's flex policy.

## Verification

Windows headless tests cover gestures, modifiers, scrolling, cancellation, bitmap
pixels and header sizing. `marquee_sheet` (ignored) writes light and dark specimens at
1× and 1.5×. Not run on Linux or macOS, not integrated in either application and not
seen by a person.
