# Long read-only text (`mdshared_ui::seltext::LongText`, P7)

A mail reader showing a 1 MB plain-text body with `seltext` inside a scroll area spent its first
frame laying out the whole body. `LongText` is an addition beside `SelectableText`: it splits the
text at its line breaks, shapes only the paragraphs near the view, estimates the heights of the
others, and gives the model the lines it needs. `SelectableText`'s API and behaviour, and
`seltext::lines` and `seltext::draw`, are unchanged, so **an application gets the speed only by
calling `LongText`**; moving the pin alone changes nothing.

## What an application changes

Keep a `LongText` beside the model. Instead of `paragraph_height_wrapped` and `seltext::draw`:

```text
let f = long.frame(&mut p, &pal, view.w, face, size, &model, scroll.offset().1, view.h as f64);
scroll.set_view((view.w as f64, view.h as f64));
scroll.set_content((view.w as f64, f.height));   // before the offset: it clamps to this
scroll.set_offset((0.0, f.top));
let saved = scroll.scrolled(&mut p, view);
long.draw(&mut p, &pal, Rect::new(0.0, 0.0, view.w, f.height as f32), face, size, &model, true);
saved.restore(&mut p);
```

Instead of `seltext::lines` for a press or a drag, `long.lines_at(.., y)`; before a key,
`model.set_lines(&long.lines_at_caret(..))`; to scroll to the caret, `long.caret_rect(..)`.
Content above the body in the same scroll area (a header) is handled by passing the offset less
its height, which may be negative, and adding it back to `Frame::top`.

## API added

- `seltext::LongText`: `new`, `frame(p, pal, width, face, size, &model, top, view_h) -> Frame`,
  `draw(p, pal, area, face, size, &model, focused)`,
  `lines_at(p, pal, width, face, size, &model, y) -> Vec<Line>`,
  `lines_at_caret(p, pal, width, face, size, &model) -> Vec<Line>`,
  `caret_rect(p, pal, width, face, size, &model) -> Option<Rect>`,
  `exact_height(p, pal, width, face, size, &model) -> f64`, `paragraphs`, `shaped_paragraphs`.
- `seltext::Frame { top: f64, height: f64 }`, `seltext::WHOLE_TEXT_LIMIT` (16 KiB).

## Design

- **Small texts are the old path.** At most `WHOLE_TEXT_LIMIT` bytes: no split; `draw`, `lines`
  and the height are `seltext::draw`, `seltext::lines` and the paragraph's height.
- **Paragraphs.** One per line break (`\n`, `\r`, `\r\n`, U+2028, U+2029), the break included in
  it, so parley gives the same lines, stops and cluster edges as in the whole layout. Shaped
  layouts live in the painter's cache with every other label; `LongText` keeps only heights.
- **Where the rows are.** Heights are kept unrounded, as parley sums them, so when the paragraphs
  above are measured a paragraph's first line is on the device row the whole layout would use:
  unwrapped lines come out pixel for pixel. The later lines of a wrapped paragraph may be one
  device px away, since parley rounds a running sum.
- **Estimates** are `textarea`'s (`estimated_lines`, now `pub(crate)` and shared): half the size
  per byte, wrapped to the width.
- **Total height is an estimate** until every paragraph is shaped. `exact_height` shapes them all
  and answers the true height, at the full cost.
- **Anchor.** `LongText` remembers the byte of the line at the top of the view and how far into it
  the view starts. The same offset again keeps that text there; an offset up to two views away is
  walked from it through the paragraphs passed; a farther one (a dragged thumb) is looked up in
  the estimates. The offset 0 is the start; one that reaches the end of the content shows the end.
  A change of width, size, face, wrap or scale forgets the heights and keeps the anchor.
- **One enormous paragraph is shaped whole.** The unit of work is a paragraph: a megabyte with no
  line break costs what it cost before. The same limit as `textarea`.
- **No find:** `seltext` has none, and none was added.
- Behind it: `Painter::paragraph_lines_wrapped`'s body became `gfx::layout_lines` (`pub(crate)`,
  no change in what it reports), and `draw`'s highlight loop became a function both draws use.
  `SelectableText` gained a private number that `set_text` changes, so `LongText` sees a new text;
  it is not part of `==`.

## Timings

Release build, Windows 11, the development machine, a 1 MB body of 20,000 lines of 52 or 53
bytes (CRLF included) in a 700 by 800 pane. "Before" is `paragraph_height_wrapped` and
`seltext::draw`; "after" is `frame` and `LongText::draw`. "First" includes `set_text`; "reopen" is
a new model (and `LongText`) with the painter's cache warm; "steady" is the mean of 50 further
frames. The ranges are over five runs.

| Scale | | First frame | Reopen | Steady |
|---|---|---|---|---|
| 1.0 | before | 211 to 216 ms | 0.93 ms | 0.76 to 0.93 ms |
| 1.0 | after | 2.0 to 2.1 ms | 1.4 ms | 0.49 to 0.52 ms |
| 1.5 | before | 210 to 229 ms | 1.4 ms | 1.2 to 1.3 ms |
| 1.5 | after | 2.5 to 2.8 ms | 1.9 to 2.2 ms | 0.96 to 1.04 ms |

The first frame shapes 64 of 20,000 paragraphs. **Reopening is not faster here: it is about half a
millisecond slower**, since the whole layout was still in the cache before and `LongText` splits
the text again. The application's own 36 ms reopen was not reproduced, so it is not known what
part of it this removes.

## What was run, and what was not

Run on Windows, release: `cargo test -p mdshared-ui --lib seltext` (the old tests and the new
ones in `seltext/long_tests.rs`) and the ignored `long_text_timings`. The new tests check, against
the whole layout as a second way of computing the same thing: pixels of a small text at scale 1
and 1.5, both wraps and palettes; pixels of a long text of unwrapped lines at the top, in the
middle and at the end with a selection, at 1 and 1.5; the lines, stops and cluster edges of a
mixed text; and 2,000 pseudo-random clicks, drags and keys. They also check the work counts, a
drag across unshaped text, select all and copy of 1 MB, the wheel into unshaped text, a change of
width and scale, the ends and a header above, a far caret, one enormous paragraph, a new text and
nonsense.

Not run: a real window, pointer, wheel or thumb; no person has seen it. Right-to-left text is not
tested (in a long text each paragraph takes its own base direction, which may differ from the
whole layout's). Linux and macOS were not run. The application's own reader has not been changed
to use it.
