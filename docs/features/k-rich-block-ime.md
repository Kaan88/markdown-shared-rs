# K-rich D: an input method in a styled block (`richtext::block`, `richtext::ime`)

Part D of four of mdmail's rich-text editing surface (ROADMAP row K-rich), stacked on part C
([k-rich-block-movement.md](k-rich-block-movement.md)), B
([k-rich-block-drawing.md](k-rich-block-drawing.md)) and A
([k-rich-block-layout-geometry.md](k-rich-block-layout-geometry.md)). With it the surface is complete:
a block can be laid out, hit, drawn, moved in, and now composed in by an input method, with the
candidate window placed beside the composition. Everything is additive: no existing public type
or function changed shape (`BlockColors` gained a field, which is allowed because it is
`#[non_exhaustive]`, and `BlockColors::new` has the signature it had). It also closes ROADMAP K-f
("Rich text in the text area"), which K-rich replaces.

## API

In `mdshared_ui::richtext::block`:

- `Composition { block, replace, preedit }` (`#[non_exhaustive]`, `Composition::new`): a preedit shown
  in place of `replace` in block `block`. `preedit` is the toolkit's own `textfield::Preedit` (text
  and the input method's caret or clause).
- `RichLayouts::compose(gfx, id, revision, width, scale, &BlockText, &Composition) -> Rc<RichBlock>`:
  the block shaped with the preedit in place of `replace`. One composed block is kept, apart from
  the two generations; the same key, style and composition give it again without shaping.
  `RichLayouts::end_composition()` drops it. `forget` and `clear` drop it too.
- On a composed block (`RichBlock::is_composed()`) every offset taken or given is the document's:
  an offset inside `replace` is `replace.start`, one after it is where it stands in the document
  (the rule of `TextArea`'s `Shaped::display` and `model`), a hit in the preedit is `replace.start`,
  `lines()` and `boxes()` are in document offsets, `text_len()` is the document's. `caret_rect` and
  `caret_line_box` of a caret anywhere in `replace` are at the input method's own caret in the
  preedit, so `draw_caret` with the caller's caret (at `replace.start`) follows it.
- `RichBlock::ime_area() -> Option<Rect>`: from the start of the preedit to its end on the line the
  input method's caret is on (only the clause when the input method gives one), as tall as that
  line, containing the caret. `None` for a block that is not composed.
- `draw_composition(p, block, x, y, &BlockColors)`: a thin underline under the whole preedit (one
  logical pixel, at least one device pixel) and a thick one (two logical pixels) under the clause,
  on the font's underline position, across every line a wrapped preedit touches. `draw` calls it
  after the text; a caller that draws the three passes itself calls it after `draw_text`.
- `BlockColors::preedit` (the underline's colour; `BlockColors::new` sets it to the caret colour,
  `from_palette` to the palette's text colour, `with_preedit(rgb)` changes it).

In `mdshared_ui::richtext::ime`:

- `Composer` with `composition()`, `preedit(Option<Preedit>, at)`, `commit(&str, at)`, `disabled()`,
  `cancel()`, and (feature `host`) `on_event(cx, focused, &Event, at)`. `at` is `(block id,
  selection range in it)` at the moment of the event.
- `ImeOutcome` (`#[non_exhaustive]`): `Unused`, `Composing`, `Ended { block, replace }`,
  `Committed { block, replace, text }`. Nothing is applied: `Committed` is the caller's edit, as one
  undo step.
- `candidate_area(area, viewport) -> Option<Rect>`: the area held inside the visible part of the
  composer, so the candidate list stays by the visible edge when the composition is scrolled out of
  view; `None` for NaN or infinite numbers, a negative size or a viewport with no size.

## How mdmail wires it

1. In its event handler, before its own handling: `let out = composer.on_event(cx, body_has_keyboard,
   &event, (caret_block_id, selection_in_block));`. On `Composing` it redraws; on `Ended` it calls
   `layouts.end_composition()` and redraws; on `Committed { block, replace, text }` it calls
   `layouts.end_composition()`, replaces `replace` of block `block` with `text` as one undo step and
   puts the caret after it. When the first preedit comes with a selection over several blocks,
   mdmail deletes it (its own edit) and passes the collapsed caret: the composer knows one block.
2. In each draw, for the block with the keyboard: `layouts.compose(..., composer.composition())` when
   there is a composition and `layouts.layout(...)` otherwise; the usual three passes (or `draw`);
   then `cx.set_ime_focus(candidate_area(area, body_viewport))` with `area = block.ime_area()` (or the
   caret rectangle) offset by the block's client origin (`p.origin() / p.scale` if it draws through
   `Painter::offset`). The host keeps the last area and scale and calls winit only when either
   changes, so every frame is cheap, and the area follows a caret move, a scroll and a change of scale
   because it is worked out from the layout again each frame (the old `sync_ime` returned early when
   the focused part had not changed, which is why the rectangle moved only on focus).
3. When the keyboard leaves the block with a composition open: `composer.cancel()` and
   `cx.cancel_ime_composition()`; `on_event` does both for an event that finds the block unfocused.
4. `examples/rich_block.rs` is exactly this over a toy model.

## The two orders of the end

winit on Windows (IMM) and macOS sends an empty preedit and then the commit: `Composing`, ...,
`Ended`, `Committed`. The commit then replaces the selection `at` the caller still has, which is the
range the composition replaced because nothing was applied. A cancel (Escape, Backspacing to empty)
is the empty preedit with no commit: `Ended` and nothing else, so mdmail has nothing to undo. An input
method that commits first and ends the preedit after gets one `Committed` (which ends the
composition) and the empty preedit after it is `Unused`. Both are tested, on the toolkit's own
reduction of winit's `Ime` events (`host/ime/composer_tests.rs`) and on scripted `Event`s.
`Event::ImeDisabled` ends a composition and never commits. Text with no preedit (a dead key, Win+.)
is a `Committed` over the selection.

## Departures from the design, and why

1. `draw_text` keeps part B's signature (no `BlockColors`), so the preedit's underline is a pass of
   its own, `draw_composition`, which `draw` calls. Changing `draw_text` would have broken part B's
   callers; the cost is that a caller drawing the passes itself adds one call.
2. `RichLayouts::end_composition()` exists. The design said the slot is "dropped when composition
   ends"; the cache cannot see that, so the caller says so. The slot is also dropped when another
   block composes, on `forget(id)` and on `clear`.
3. `Composer::commit` after an `Ended` uses the `at` it is given instead of remembering the ended
   range. Nothing is applied between the two events, so they are the same range, and a remembered
   range could go stale (an Escape followed much later by a dead key).
4. A caret anywhere in `replace` (not only at its start) draws at the input method's caret, so a
   composition over a selection still shows the caret in the preedit.
5. The preedit takes the style of the run before the caret (the run that ends at `replace.start` or
   contains it); at the start of the text, the run that begins there; after unstyled text, the
   block's own style (typing after plain text is plain, before bold text is plain).
6. `lines()` entries that lie wholly inside a wrapped preedit have the empty range at
   `replace.start`; a line that ends inside it ends at `replace.start`.
7. `Composition::preedit` is `textfield::Preedit`, not a copy, so the toolkit has one preedit type.
8. The specimen writes to the directory in `KRICH_D_OUT` (default `target/specimen`); the
   test is `rich_block_acceptance_sheet`. The host tests are `host::ime::composer_tests`, mounted so
   CI's `host::` filter runs them.

## Tests

`compose_tests`: text before the preedit stays and text after moves by the preedit's width (scales
1 and 1.5); a replaced range is gone and the shaped text equals the document with the preedit typed
over it; offsets inside it answer the input method's caret; the caret at the cursor, at a clause's
end and with no cursor; hits in and after the preedit; `ime_area` holds the caret, is inside its line
and a clause's is narrower; a wrapped preedit's area is on the caret's line and the document's lines
tile the document; the preedit's style from the run before; inline boxes before, between and inside
the replaced range; the cache (one slot, same composition gives the same `Rc`, the plain block
survives, `end_composition`, other scale, other block); nonsense (replace past the text, reversed,
inside a character, huge; cursors out of range; empty preedit; control characters; NaN or zero width
and scale); an empty preedit moves nothing.

`compose_draw_tests`: the underline's pixels at scales 1 and 1.5: inside the preedit, under the
baseline, inside the line, thin (1 and 2 device px) and thick (2 and 3) under the clause, on the
same row; none for a block that is not composed or a painter at another scale; selection in
document offsets over a composed block.

`ime::tests`: both orders, Escape, `ImeDisabled`, a commit with no preedit, a commit while composing
keeps the composition's range whatever `at` says, nonsense (empty commit, huge ranges, a hand-made
bad cursor, control characters), events after the application cleared the focus,
`candidate_area` clamping above, below, left and right, larger than the view, and nonsense.

`host::ime::composer_tests`: winit's `Ime` events through the host's reduction into the composer
(Enabled, Preedit, empty Preedit, Commit; Escape; Disabled mid-composition; commit first; a dead
key; events after the focus is cleared), and the area the host sends: a scroll sends a new area
shifted by exactly the scroll, an unchanged frame sends nothing, an area scrolled far out is held at the
edge, and a new scale sends it again.

Specimen: `rich_block_acceptance_sheet` (`#[ignore]`d) writes `krich-d-{light,dark,hc-light,
hc-dark}[-150].png`: mixed styles, two inline boxes, a selection over wrapped lines, a composing
frame with a clause, a composing frame with a preedit that wraps, the frame after the commit and the
frame after a cancel, from the composer's answers to scripted events.

## Specimen notes

- Seen by Claude only, not by a person: light, dark and high contrast at 100% and 150%. The thin
  underline spans the preedit, the thick one sits under the clause, the text after the preedit is
  pushed along (and wraps), the box stays whole before and after, the caret stands in the preedit,
  the commit frame shows the committed text with the caret after it and the cancel frame is the
  original. The mock candidate list is drawn under the area as the system would place it.
- Kana and kanji are drawn by the system's fallback font on this machine.

## What was run and what was not

Run (Windows): `cargo fmt --all --check`; `cargo clippy --release --workspace --all-targets -- -D
warnings`; the same for `mdshared-ui` with `recycle,media-session,notify,a11y,host,term` and with
`host` alone; `cargo test --release -p mdshared-ui --features recycle,media-session,notify,a11y,host,term
richtext`; `cargo test --release -p mdshared-ui --features host host::`; the ignored specimen;
`check-catalogue.sh`; `check-unsafe.sh`; `examples/rich_block.rs` for two seconds
(`-- --seconds 2`), which opens, draws and closes.

Not run: the Linux and macOS builds, the full workspace test run, the preview-server and no-default
`mdshared-app` checks (nothing in them changed). **Nothing with a real input method**: no Japanese
or Chinese IME was available. A person on Windows needs to check, in `examples/rich_block.rs` and
then in mdmail:

- Microsoft IME Japanese and Microsoft Pinyin: compose, convert, choose another clause, commit
  with Enter, cancel with Escape and by Backspacing to empty.
- That the candidate list sits beside the composition and does not cover it, follows the caret, and
  follows a wheel scroll during composition.
- The window dragged to a monitor of another scale in the middle of a composition.
- Win+. emoji and dead-key accents.
- How the thin and thick underlines look with a real clause.

macOS and Linux input methods are compiled and unit-tested only. winit 0.30 uses IMM32 on Windows,
with no TSF reconversion and no surrounding text, so a TSF-only input method may place its list its
own way.
