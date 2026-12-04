# TK-16, a property grid as a checklist: a lead icon's tone per row and the severity inks

Purge's request TK-16 (its `docs/TOOLKIT_REQUESTS.md`, with its answers in `TOOLKIT_ANSWERS.md`,
the "Final, after check" entries): the details pane's "What Purge expects" is a list of sentences,
each with a state glyph (a tick, a warning, an info mark) at the left, in the ink of its state, and a
figure ("252 MB") at the right. Most of it was in `propgrid` already (`set_lead_icon`, `set_note`,
the wrapping value, `with_lead_icon_size`, `with_columns`). Added in `propgrid.rs`, all additive:
the severity inks as tones, a tone per row for the lead icon, a high-contrast flag, and the
"Checklist rows" paragraph of the module doc. Provisional.

## API

| Item | Meaning |
|---|---|
| `Tone::{Success, Warning, Error}` | The ink `infobar::severity_colors` gives that severity (`Tone` was already `#[non_exhaustive]`). `Info` is `Tone::Accent`, the same `pal.accent`. `Tone::colour(pal)` keeps its signature |
| `impl From<infobar::Severity> for Tone` | `Info` to `Accent`, the others to their own. `Severity::glyph()` then gives the matching icon |
| `PropGrid::{with_lead_tone, set_lead_tone(row, Option<Tone>), lead_tone}` | A lead icon's tone of one row; it wins over the grid-wide `with_lead_icon_tone`. `None` hands the row back to the grid. A heading or an index past the end is left alone. Colour only: no new layout needed |
| `PropGrid::{set_high_contrast, high_contrast}` | Tells the grid that its palette is high contrast, so the severity inks are those of `severity_colors_in(.., true)`. The toolkit's two high-contrast palettes are recognised by identity without it; a palette from `Tokens::from_system_colors` is not. Off by default; the three older tones do not change with it. `draw`'s signature is unchanged |

No field was added to a public struct (`Entry` and `PropGrid` fields are private), and `Severity`
got no variant. The module doc's "never per row" for typography now names the lead tone as the one
exception.

## The checklist recipe

```rust
let mut g = PropGrid::new().with_lead_icon_size(14.0).with_note_size(12.5);
let w = g.lead_width();
g = g.with_columns(w, 0.0);            // after with_lead_icon_size: the column is fixed when set
let i = g.row("", "Uninstaller removes program files");
g.set_lead_icon(i, Some(glyph::CHECK));
g.set_lead_tone(i, Some(Tone::from(Severity::Success)));
g.set_note(i, "252 MB");
g.set_high_contrast(system_high_contrast);
```

There is no plain-rows mode and no checklist module: with the column fixed at `lead_width()` and no
gap, the lead takes the whole label cell, so the glyph is at the row's left, on the first line, the
value starts `lead_width()` after it (8 px gap after the glyph), the note is at the row's right on the
first line, and the sentence wraps between words (`Wrap::Anywhere` breaks at a space first). The
order matters: call `with_columns(lead_width(), 0.0)` after `with_lead_icon_size`.

A pane narrower than `lead_width()` has no room for the glyph; the existing arithmetic hangs it to the
left of the row (`parts` was not touched). Purge's panes are at least 280 px.

## Figures are not elided in normal use

The note is at most `NOTE_SHARE` (0.4) of the value column and first line only; past that it is cut
with an ellipsis. Purge keeps each figure to one short quantity ("252 MB", "19 values", "a few
keys"): in a 280 px pane that is about 224 px of value column and 89 px of note, and the widest figure
needs well under it. There is no per-grid note-share option. The cut is a safety net only; the grid has
no accessible nodes, so the full figure reaches UI Automation through the caller's own item name (below),
never through the grid. Not added: a tooltip for a cut note.

## Accessibility is the caller's

Each item is one `a11y::plain_list` item whose name is `State: sentence, figure` (no trailing comma
without a figure), the glyph decorative, the basis as the list's description, set through
`Tree::get_mut(id)` and `Node::set_description`. The test
`a_checklist_item_carries_its_state_sentence_and_figure_in_its_name_and_the_basis_on_the_list` shows
the calls. No field was added to `a11y::Item`. Narrator was not run.

## Contrast

`cover::contrast` of the severity inks (Success, Warning, Error) and Accent on the pane, the page and
the popup, for `LIGHT`, `DARK` and both high-contrast palettes, reads at least 3:1. The flag true is
tested on the two high-contrast palettes only: `DARK` told that it is high contrast uses its `danger`,
which reads 2.67:1 on its pane. That is a misuse of the flag (it is for system-colour palettes), not a
palette the toolkit draws, so the Error tone stays, and no ink was changed.

## Departures from the brief

- The contrast test sets the flag true only for the high-contrast palettes, for the reason above.
- The specimen's info row uses the grid's own muted tone (no per-row tone), since the mockup's `q`
  mark is the faint ink, not the accent; Purge may set `Tone::Accent` per row instead.
- The note-size and glyph-size in the specimen follow the mockup (12.5 and 14) and so do the pitch
  and gap; the card and its heading are drawn by the test, not the grid.

## What was run, and what was not

Run on Windows: `cargo fmt --all --check`; both `cargo clippy` forms (workspace, and
`recycle,media-session,notify,a11y,host,term`) with `-D warnings`; `cargo test --release -p
mdshared-ui --features recycle,media-session,notify,a11y,host,term propgrid`; the a11y test;
`check-catalogue.sh` and `check-unsafe.sh`. The tests are in `propgrid_checklist_tests.rs` and need no
font width: the geometry of the recipe from numbers alone (lead at the row's left and on the first line,
value at `lead_width()` with and without a lead, note at the top right, a row three lines tall, at the
default and 14 and 12 px glyphs and four widths); figures drawn whole in a 280 px pane at scales 1 and
1.5, compared with measured widths; a compound figure cut with an ellipsis at the share and never into
the value; the getters, headings, indexes past the end; NaN, infinite, negative and tiny widths and an
empty grid; narrow panes; a grid with no new option drawing as a frozen copy of the old code, pixel for
pixel, with the flag on and off, in four palettes at scales 1 and 1.5; a row's own tone equal to the
grid-wide tone in its glyph's square and nothing else changed; taking it away restoring the grid's
pixels; an unrecognised high-contrast palette given the high-contrast ink when told; the contrast table.
The sheet `propgrid_checklist_sheet` (ignored; `TK16_SPECIMEN_DIR`) wrote light, dark, hc-light and
hc-dark at 100 and 150 %, which were read as images.

Not run: Narrator or any screen reader; Linux and macOS (CI only); the full workspace test run and the
remaining CI lines. **Not seen by a person.**
