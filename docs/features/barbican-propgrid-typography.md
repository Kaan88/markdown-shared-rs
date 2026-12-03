# Size and colour of a property grid's labels, notes and icons (`propgrid`, 2026-12-03)

Asked for by mdmail: "Give PropGrid separate typography for labels and notes (size and
colour), plus a size and tint for the lead and button icons. mdmail's contact rows need small,
muted labels and 12 px icons to match their old look." Built on the row parts of
[barbican-q5-propgrid-row-parts.md](barbican-q5-propgrid-row-parts.md). Every option is opt in
and off by default; a grid that sets none lays out, draws and behaves as before.

## API added

On `PropGrid`, builders in the style of `with_columns` (the options belong to the grid, not to
a row): `with_label_size`, `with_label_tone`, `with_note_size`, `with_note_tone`,
`with_lead_icon_size`, `with_lead_icon_tone`, `with_button_icon_size`, `with_button_icon_tone`;
getters `label_size`, `label_tone`, `note_size`, `note_tone`, `lead_icon_size`,
`lead_icon_tone`, `button_icon_size`, `button_icon_tone` (the last is `Option<Tone>`: `None` is
the button's own ink); `lead_width`, `button_side`; the numbers-only layout
`layout_styled(x, y, width, label_widths, note_widths, &RowMetrics, value_h)`.

New types and constants: `Tone` (`Text`, `Muted`, `Accent`, with `colour(&Palette)`),
`TextMetrics`, `RowMetrics` (with `uniform(line_h)`), `TEXT_MIN` (8), `TEXT_MAX` (32),
`ICON_MIN` (8), `ICON_MAX` (32), `BUTTON_PAD` (4). In `gfx`: `Painter::text_metrics(face,
size) -> (height, baseline)`, the one measure the alignment needed that the painter did not give.
Only private fields were added to `PropGrid`; no existing signature, field or constant changed.

## Design

- **Colours are palette roles, not `Rgb`.** The toolkit had no role type for this (the nearest,
  `controls::button::IconTint`, is `Ink` or `Muted` for one control), so `Tone` is new and is
  looked up in the palette given to `draw`. A theme change or a high-contrast palette therefore
  recolours the grid with no work by the caller. Defaults are today's colours: labels, notes and
  lead icons `Muted`; the button's glyph in the button's own ink. A tone on the button replaces
  that ink for the glyph only; the box keeps its subtle, hovered and pressed looks. The values
  stay in `pal.text` (or the link's accent) and headings are not labels.
- **Sizes** are logical px, clamped (text 8 to 32, icons 8 to 32). NaN and infinity are ignored:
  the option keeps what it had (unset stays unset).
- **Label column:** labels are measured at the label size (notes at the note size), so the
  column and the note's cap follow.
- **Lead room:** the icon's size plus the 8 px gap `LEAD_W` has over `LEAD_ICON`; a 12 px icon
  takes 20, a 16 px icon 24 (today's).
- **Button hit square:** the glyph's size plus `BUTTON_PAD`, never below `BUTTON_SIZE`: 12 px
  and 16 px glyphs both keep 20, a 24 px glyph has 28. `parts` and `button_at` use this square,
  the value gives up the same room, and the tooltip anchor is that square.
- **Mixed sizes in a row:** the first line of a row is as tall as the tallest of the value's
  line and, for each option that is set, the label's line, the note's line (when the row has a
  note), the lead icon's side (when the row has one) and the button's square (when the row has
  one and the square is larger than the default 20, so a 12 px glyph does not change the
  line). An option left unset contributes nothing, which is why the unsized default is exact (the
  default button still overhangs a line by 1.5 px as it did). The value's baseline is taken in
  the paragraph's line, which has 1.45 times the size of height and half the extra leading above
  the text. The baselines of the label, the
  value and the note are one line: the value's, pushed down (`Place::value` starts below the
  row's top) by the difference of the ascents, or, when an icon makes the line taller than the
  text, centred in it. Icons and the button are centred on the first line. `Place::label` is
  that whole first line; `RowParts::note` is that line's height, with the note drawn on the
  baseline inside it. A row is never shorter than the first line, and a wrapped value keeps its
  own height below the push.
- **`layout`/`layout_parts`** still take one `line_h`; they treat the label and the note as the
  value's size (so nothing is shifted). `measure` takes the real heights and baselines from the
  painter and calls `layout_styled`; a caller that lays out by numbers and uses sizes passes
  `RowMetrics` itself.
- Geometry in `draw` changes only when a size is set; tones alone recolour and nothing else.

## Verified

Tests in `propgrid_type_tests.rs` (new file, so `propgrid_tests.rs` is untouched): the default
grid laid out and drawn pixel for pixel as a frozen copy of the pre-change `measure`, `draw` and
`draw_parts` (light, dark, both high-contrast palettes; 1x and 1.5x; wrap and ellipsis; three
widths; at rest, button hovered, button pressed, link hovered), `parts` equal to the old
arithmetic, `layout` equal to `layout_parts` equal to `layout_styled` with nothing set; each
option alone (label size and the column, note size, lead size and room, button size and square;
each tone changes only its own cells, and takes the palette's role, shown by swapping the
palette instead of looking for a colour); mdmail's case (11 px labels, 12 px icons); mixed
sizes, with the heights and pushes worked out a second way and the ink of label, value and note
ending on one baseline within 1 device px; widths from 400 down to 0, negative, NaN and
infinite with every option set; hit testing after the resize, exactly over the square and just
outside; press, release and the tooltip anchor on a resized button; high contrast with role
colours; clamping and non-numbers.

Pixel tests compare two renderings or look for where ink is; none looks for an exact colour in
anti-aliased text or depends on a font's widths.

Specimen: `cargo test -p mdshared-ui propgrid_type_sheet -- --ignored` writes
`target/specimen/propgrid-type.png` and `propgrid-type-150.png`: a contact card in the default
styling (left) beside mdmail's (right), light, dark, high-contrast light and high-contrast dark.
Looked at by the agent, not seen by a person; Windows only; not run in an application; Linux and
macOS not run.
