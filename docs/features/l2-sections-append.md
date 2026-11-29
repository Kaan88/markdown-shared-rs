# Rows added to a sectioned list without a rebuild (`mdshared-ui::sections`)

A message list loads mail a page at a time. Building `Sections` again for each page loses the
measured heights, so the view jumps or the rows have to be measured again. The list now grows
in place.

```rust
let at_top = list.scroll <= 0.0;
let new = list.append_rows(group, page.len());      // or insert_rows(group, 0, n) for new mail
selection.remap(|i| Some(Sections::index_after(i, &new)));
if at_top && wants_to_follow { list.scroll = 0.0; } // only for mail arriving at the top
```

## API added

- `Sections::append_rows(group, count) -> Range<usize>`.
- `Sections::insert_rows(group, row, count) -> Range<usize>`: before row `row` of the group.
- `Sections::index_after(index, &inserted) -> usize` (an associated function).
- `Sections::MOST_ENTRIES` (2^26).

`add_group` is unchanged. It already worked on a list that had been drawn, scrolled and
measured, because the model keeps no layout besides its heights; a test and its doc comment
now say so. It does not touch `scroll`.

## What stays and what moves

Heights, measured marks, group numbers and collapsed groups stay. New rows are at the estimate
and unmeasured; in a collapsed group they have no height until it opens.

**There is one flat index space, so rows added anywhere but at the end of the list move every
later entry up by their number.** The answer is the range of the new indices. The caller must
move what it keeps by index with `index_after`: a `select::Selection` (its `remap`), its own
cursor or hover, a `sections::Anchor`, a drag's source, heights still being measured. Row
numbers (`Entry::Row`) of later rows in the same group move too; group numbers do not. A
selected run that spans the insertion point is split, and the new rows are not selected. After
several additions, apply the ranges in the order they were made.

## The screen stays still

If the entry at the top of the viewport is one that moved, `scroll` moves down by the new
rows' height (the estimate each), and measuring them then moves it further by `set_height`'s
rule. The entry at the top stays where it is.

This holds at offset 0 too: in a list with no heading, rows inserted at the top go in above
the view and are not seen. Under a heading at offset 0 the heading is the top entry, so rows
inserted at row 0 show under it. An application that wants new mail to show to a reader who is
at the top sets `scroll = 0.0` after, as above.

`insert_rows` also stores `scroll` clamped to the list. An offset left past the end would
otherwise be inside the longer list and move the view. A call that adds nothing leaves it.

## Cost

The heights' tree is built again from the first new row to the end, at a logarithm for each of
those rows. At the end of the list that is the new rows alone (a test counts 10,000 for 10,000
rows added to 400,103 entries). Into a middle group it also walks every later entry, and moves
two vectors' tails: 220,001 for 10,000 rows with 210,001 entries after them. Rows inserted
near the top of a long list therefore cost about as much as building the tree again, though
nothing is lost.

## Nonsense

An unknown group, a count of 0, a row past the group's end, or a count that would take the
list past `MOST_ENTRIES` adds nothing and answers an empty range. `add_group` has no such
limit, as before: a count near `usize::MAX` given to it still fails to allocate.

## Not here

Removing rows (a deleted or moved message) and removing a group: `Sections` still has only
`clear` for that.

## What was run and what was not

Fifteen new tests in `sections_tests.rs`: appends to the last, a middle and a collapsed group;
the top entry kept at many offsets and insertion points; measurements after an insertion;
offset 0; an offset past the end; a `Selection` remapped; `add_group` after use; the sticky
heading; `nav`, `reveal` and `entry_at` across the new rows; the counted work of a 10,000-row
page; nonsense; and 300 pseudo-random operations checked against plain sums. Run on Windows
only. Nothing was drawn or seen by a person, no time was measured, and no application uses it
yet.
