# Pictures in list items, capped, whole on a click

`mdshared-md-render`, from mdedit's work plan (phase 3, item 1, the owner's): the Markdown
preview caps a picture inside a list item at the smaller of its item's text width and 400 px,
and shows it whole on a click. The case that matters is a wiki dump: a screenshot pasted
under a bullet draws as wide as the item's text column today (674 px at the default page
width), so each pasted shot fills its item. The files are unchanged; both applications'
pages render through this crate.

## Today's behaviour

A picture is an inline box in its paragraph's text, sized by `sized_image` (the HTML
`width`/`height` honoured, the natural size otherwise) and shrunk by `build_layout` to the
`Txt::max` it lays out in. For a picture in a list item that max is the item's text column -
the page's content column less 26 px of list indent for every level of nesting (22 px more
for a task item's checkbox) - so a large screenshot under a bullet is drawn as wide as that
column, however big the file is. A picture alone at the top level draws as wide as the
content column; a picture with `<img align="left|right">` leaves its line and floats, but
only when its width already leaves 120 px for text beside it, so a floated picture is never
the wide case. An unloaded local file stands in a 400 x 240 box (`GUESS_IMAGE`), so the
400 px already had a foothold: the gap opens when the file loads. Diagrams and display
formulas are block pictures, centred and shrunk to their block's width; inline formulas are
their own probe-sized boxes. None of these changes.

For a click, `hit_test` mapped the point to the nearest text line's document offset. A
formula or a diagram under the point comes back in `Hit::source`, and a floated picture gave
its own `Hit` through the float boxes - but a picture drawn inline in a line was not named
anywhere, and there was no way to get its pixels (a diagram's, only, through
`diagram_raster`). mdview's zoom view shows a `DecodedImage`; it had no source for a file
picture.

## The cap

```rust
renderer.set_list_picture_cap(true);
```

A `DocumentRenderer` flag, off by default (there is no field on `Options`: mdview,
mdv-bench and the preview server build `Options` with full struct literals, so any new
field would break them; the renderer carries it like `set_animation` and `set_subpixel`
carry theirs). `render`, `layout` and `render_slice`, the free functions, cannot see it and
draw every page as before. Turning it on or off drops the layout, so the next call that
needs one lays it out again, as a width change does.

With it on, a paragraph or a tight item's text in a `ListItem` ancestor (any depth; task
items included, their text being a paragraph like any other) lays its inline pictures out
with a cap of 400 logical px ([`containers::LIST_PICTURE_CAP`]) beside the usual column:
`build_layout` shrinks a box wider than the smaller of the two, aspect kept, which is the
same arithmetic the column shrink already ran. A picture smaller than the cap is untouched,
and so is everything else: a top-level picture, a diagram, a formula, a floated picture, a
table cell (cells already shrink to their column and take no cap). A declared `<img width>`
that reaches past the cap is capped like a natural size. Estimates do not apply the cap -
they only steer the scroll bar until the block is measured, and every block a frame shows
is measured exactly.

A box the cap, not the column, drew smaller is marked on its inline box (`CAPPED`, 1 << 34,
beside the `RESERVED` and `SPACER` marks the paint id's low 32 bits already ride under) for
the click below.

## The click

`Hit` gains `image: Option<ImageHit>`:

```rust
if let Some(hit) = renderer.hit_test(&doc, &options, x, y)
    && let Some(image) = hit.image
{
    if image.capped {
        // a cursor hint: the page is not showing this picture whole
    }
    if let Some(whole) = renderer.image_pixels(image.id) {
        // Rc<DecodedImage>, full size, whatever box the page drew
    }
}
```

`emit` records each drawn inline picture (its box, its store id, its cap mark) with the per
block cache beside the lines, formula and diagram boxes, task boxes and floats it already
keeps; `hit_test` reports the picture under the point as it reports a source box. A picture
whose pixels are not here yet (the tinted reserved box of a declared size awaiting a remote
fetch) is not recorded - there is nothing whole to show yet. `image_pixels(id)` answers the
store's full-size raster: it reloads a local file the byte cap let go, and answers `None`
for a remote picture the store let go of or that has not arrived, and for an id nothing
laid out. An animation answers the full-size frame the layout keeps, not the frame on
screen now. When a text line is available, a picture hit uses the nearest text offset
for selection. Floated pictures report their store id with `capped: false`. Formulas and
diagrams use `Hit::source` and `diagram_raster`.

## What was run

- Cargo tests of `mdshared-md-render`, release, all targets: 53 render tests (both new
  groups included), the floats, relayout, lazy, gap, incremental, many_styles and export
  suites, and the 86 lib tests, green. The goldens: `fixtures_match_the_goldens` fails on
  this machine for page size (780 x 3592 against the golden's 780 x 4644) exactly as on
  `origin/main` - a pre-existing failure of this machine, checked by stashing this work and
  running the test at the base commit. The other two golden tests pass.
- New tests, each seen failing with its piece undone (the cap's by neutering
  `set_list_picture_cap`, the click's by not recording the boxes): capped in an item at
  400 x 225 from 1600 x 900; nested two levels in takes the smaller of the item width and
  the cap (and is byte-identical to off where the item is narrower than the cap); a small
  picture unchanged; a top-level picture unchanged with only the list block shorter; the
  option off byte-identical from `render`, a fresh `page`, one told `false` and one toggled
  on and off; a click on a capped picture says `capped` and gives 1600 x 900 whole; a click
  without the cap says `capped: false`; a click on the item's text names no picture;
  `u32::MAX` gives `None`.
- The off tests and the untouched goldens hold "an app that does not opt in draws exactly
  what it drew".
- Layout budget: a page of 50 pictures in list items lays out in 1.2-1.3 ms with the cap
  off and on alike (release, best of 5, on a busy machine), the page 22,840 px tall off and
  15,140 px on. With the option off the only new work on the path is one `Option` check per
  inline box; the parent walk runs only under the opt-in, and is as deep as the nesting.
- An ignored specimen sheet (`list_pictures_sheet`) writes the capped page in both themes
  at scales 1 and 1.5 under `target/specimen/`.

## What was not verified

Nothing here was seen by a person in an application: mdedit and mdview have not moved
their pins, and the sheet has not been looked at by the owner. Not run on Linux or macOS
(CI runs them). Remote pictures (a capped one hit before its bytes arrive), animations
zoomed while playing, and scales other than 1.0 and 1.5 are covered by the shared paths
but not tested here specifically.

## Deliberately not here

- Any application change: mdview wiring the click to its zoom view, and mdedit's preview,
  move their own pins and decide their own cursors.
- A cap in table cells, headings or `<details>` summaries; the cap is the list item's text,
  which those are not.
- The 400 px as a setting: it is a constant of the layout, like the 26 px of list indent.

## In an editor's preview (2026-12-12)

mdedit draws its preview through `mdshared-md-preview` (in its own process, or `mdview
--preview-server` over a pipe), which owns the renderer, so the opt-in above could not be
reached from the editor. The preview gains one request and one answer:

```rust
pane.send(Request::Pictures { cap: true, open: true });
// later, in an update:
if let Some(picture) = update.picture {
    // picture.width, picture.height, picture.rgba (straight RGBA), picture.capped
}
```

- Turning `cap` on or off keeps unrelated measurements. Affected blocks keep their heights
  as estimates until they are needed, so a toggle can leave distant pictures unloaded.
  Measuring a long list releases earlier picture pixels as the image cache fills. Painting
  a viewport loads pixels that reach the painted rows. The next frame is sent whole and a
  followed line is brought back into view.
- Sending `Pictures` opts into settled geometry across batches. `BlockAt` and pointer
  requests measure their viewport before reading it. A press after a resize uses one hit to
  decide whether to toggle a task, start a selection or open a picture. `Align` can retry
  when measuring a destination changes the scroll map. If the map keeps moving, it keeps
  the last measured destination after four attempts. `BlockOfLine` reads the existing
  source order. The server measures selections before drawing and reads their rectangles
  without moving any rows after the frame has been captured.
- `open`: the server notes the picture under a single press (`Hit::image`); on the release, if
  the pointer stayed at the press point, the update carries that picture whole from
  `image_pixels`, once. A drag from a picture selects as before and opens nothing, even when
  the entire drag maps to one text offset. A double or triple click, a click on text and a
  picture whose pixels are gone give none. `Hover` over a picture answers `Hand`.
- If several single clicks share a batch, the last one supplies the picture answer. A later
  click on text or a task box, new `Text`, or `Pictures { open: false, .. }` clears a pending
  answer. Changing the cap cancels a picture press whose release has yet to arrive. An
  in-progress text click can still clear the earlier answer when released. The
  server shares the decoded pixels with the renderer until the batch is answered and copies
  only the picture it returns.
- The press still places the selection's anchor as before, so the page's selection behaves as
  it did.
- On the pipe: the request is kind 19 with two `u32` flags; the update appends `1`, the width,
  the height, `capped` and the pixels after the block answer, only when there is a picture,
  and only when it fits in `MAX_MESSAGE` with the rest. So an update without one is
  byte-identical to before (`tests/wire_bytes.rs` unchanged), an mdview too old to know the
  request skips it as it skips any unknown kind, and an editor too old to know the field reads
  past it.

Run: `cargo test -p mdshared-md-preview --features server` on Windows (Rust 1.99.1), with two
server tests (capped at 400 x 225 from 1600 x 900 and a click giving 1600 x 900 whole, none
without the request, none for a drag, a double click or text, cap alone and cap turned off;
the loop carrying the picture once in its update) and a wire test (written only when there is
one, a short picture neither written nor read). Each was seen to fail with its piece undone
(the request ignored; the loop not carrying it; the reader not reading it). Not run on Linux or
macOS (CI does). mdedit's wiring and its shots are in mdedit's pin move.

The #373 follow-up also reproduces stale answers after new text, disabled opening and a
later text click, a drag across a float that maps to one text offset, queries before the
next frame after a cap toggle, and eager pixel copies before the last click is known. Each
regression was seen to fail before its fix. The wire reader's extra copy, the unbounded
queues, and the largest frame's pipe limit are in [ROADMAP.md](../ROADMAP-DONE.md#markdown-preview-follow-ups-2026-12-12).

The cap toggle moves the renderer's layout pass ahead of the queries. The frame reuses that
layout, and the server shares pixels only when picture opening is enabled and the user clicks
a picture. The follow-up was checked headlessly on Windows with Rust 1.99.1. Formatting and
all five Clippy configurations passed. The preview server passed 31 tests, the combined UI
feature run passed 667 with 11 ignored, and the host-only run passed 396. The release workspace
run had 5,721 passes, 154 ignored tests and the known `showcase-light@1.0` page-size mismatch
(780 × 3593 against 780 × 4644). Linux, macOS and application visuals were outside this run.

For the second review of #373, the two geometry tests compare the same-batch answers to a
viewport drawn with the cap already enabled. The other checks cover replacing a pending
picture with a task click, releasing a picture press after a cap change, keeping unrelated
measurements through repeated toggles, and documenting the picture cursor opt-in. All six
failed at the base revision `9cbd5c57` with the tests added and passed with the fixes on
Windows. The added measurement runs for queries between a cap change and its next frame.

On Windows with Rust 1.99.1, formatting and all five Clippy configurations passed. The
preview server passed 36 tests, the combined UI features passed 667 with 11 ignored, and
the host-only run passed 396. The workspace passed 5,750 tests with 154 ignored and the
known `showcase-light@1.0` page-size failure (780 × 3593 against 780 × 4644). Linux,
macOS and application visuals were outside this run.

## Picture hits

A picture alone in a list item can be hit inside its drawn rectangle. When the hit has
a text line to use, its offset is the nearest text position for selection. When the
hit has no text line, it uses the image span's offset in `Document::text` and reports
`on_text: false`.

An inline picture now reports the link that encloses its image span. A link containing
only a picture has an empty text range, so the renderer follows the span's parents and
keeps the result with the positioned picture. Adjacent pictures can share one text
offset and still return their own links, including when right-to-left layout reverses
their order on screen. Applications can give `Hit::link` priority over `Hit::image` for
opening a destination. A reserved floated image still gives a position and an enclosing
link while its pixels load. Its hit leaves `Hit::image` empty until those pixels arrive.

Bilinear scaling also clamps both primary source indices. Very large source dimensions
can round up in single precision and otherwise put one of the four samples outside the
source pixels.

On Windows with Rust 1.99.1, the three regressions failed against the original code.
The picture-only list item gave no hit, the inline picture gave no link, and the
sampler indexed past the source buffer. The sampler test also failed with either
clamp removed independently.

With the engine unavailable, all eight fixture renders and two text-only renders had
matching dimensions and pixel hashes before and after the fixes. All four showcase
renders had the same existing size mismatch against the approved files. The table and
float renders had zero pixels outside the approved tolerance. On the busy Windows
machine, an isolated bilinear draw from 640 × 360 to 780 × 439 took a median of 6.75 ms
at the base and 6.40 ms with the clamp, over 15 batches of ten draws each.

On this machine Cargo puts the tests under its split build directory and the engine
in `target/release`. The default golden run misses the engine and stops at the known
`showcase-light@1.0` size mismatch (780 × 3593 against 780 × 4644). Pointing
`MDV_ENGINE` at the built `mdview-engine.exe` lets all three golden tests pass both
before and after the fixes.

The release workspace run passed 5,752 tests with 154 ignored and the one known
golden failure. A rerun with the engine path passed 5,753 with 154 ignored. The Windows
terminal resize test timed out during an earlier overlapping run and passed on the
retry. Formatting, all five Clippy configurations and the three repository scripts
passed. The combined UI run passed 667 tests with 11 ignored, the host-only run passed
396, and the preview server passed 31. Linux, macOS and visual checks in the
applications were outside this run.

## Preview follow-up review

The cap change reuses the index of picture blocks in the current layout. Image users and
pending corrections use sets, so repeated references do not scan an accumulating list.

In the eight-picture regression, the merged baseline decoded all eight again after a
toggle and held 2,880,000 bytes of decoded pixels against a 720,000-byte cache budget.
The corrected preview needs one reload for the viewport and stays within that budget.
A separate test covers a single long list and compares its viewport pixels with a
fresh capped layout.

The baseline also failed the next-batch block query, final Align destination, first
task press after resizing, text click across a toggle, frame and selection ordering,
and reserved-float hit tests. Turning off the long-list protection or rebuilding the
candidate index independently also failed their targeted tests.

On Windows with Rust 1.99.1, formatting, all five Clippy configurations and all three
repository scripts passed. The workspace passed 5,758 tests with 154 ignored, including
all three goldens with the local Markdown engine. The preview server passed 41 tests.
The combined UI features passed 667 with 11 ignored, and the host-only run passed 396.
Linux, macOS and visual checks in applications were outside this run.

## Picture hit edges and selection

Inline picture hits use the rounded origin and size of the painted rectangle. The left
and top edges count as inside. The right and bottom edges are exclusive. When rounding
makes pictures overlap, the last painted picture supplies the hit and its link.

The renderer uses the picture's own block to identify a disclosure summary, even when
the picture and the next block share a text offset. The same context lets
`DocumentRenderer::selection_anchor_at` expand a preview double or triple click from
the picture's text position within its block. A picture-only block yields an empty text
selection. A picture in a block with text can select a word or that block's text.

The boundary, following-disclosure and preview Copy tests failed against the base
commit. Disabling reverse hit iteration on its own reproduced the wrong link at a
1.25-scale overlap. The preview test checks Copy after the press and again after the
release for both double and triple clicks. It covers picture-only blocks, consecutive
items in one list, and a picture with text in its own block.

With the Markdown engine selected, dimensions and pixel hashes matched before and
after for the eight approved fixture configurations and two additional picture-page
renders. The changes add a text block id to each inline picture's hit data and run on
pointer queries and selection expansion.

The Windows release workspace run with Rust 1.99.1 and the Markdown engine passed
5,756 tests with 154 ignored. All three golden tests passed, along with formatting,
all five Clippy configurations and the three repository scripts. The combined UI run
passed 667 tests with 11 ignored, the host-only run passed 396, and the preview server
passed 32. Linux, macOS and visual checks in the applications were outside this run.
