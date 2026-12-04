# Selection in high contrast, the Windows way (`tokens::highlight_pair`, `*_highlighted`, 2026-12-04, mdmail "HC selection colours")

In high contrast a text selection was the palette's `selection` at 0.35 alpha over the ground. On
the black of the dark contrast look that hardly shows. Windows draws a selection as an opaque
fill in the system Highlight colour with the selected text in HighlightText; the toolkit now
can, for the text field, the text area, the rich block and the framed controls that hold a text
field.

- **Where the colours come from.** The palette already has them. For the system's contrast theme
  (`Tokens::from_system_colors`) `accent` is Highlight and `on_accent` is HighlightText; the
  toolkit's own two contrast palettes carry an accent pair that reads the same way. `tokens::selected`
  already used that pair for a selected row, so nothing was added to `Palette` (a struct apps build
  with a literal).
- **`tokens::highlight_pair(pal, high_contrast) -> Option<HighlightPair>`**, `HighlightPair {
  fill, text }`. `Some` when the caller says high contrast (`platform::system_high_contrast` or
  the host's `Cx::high_contrast`) or `pal` is one of the toolkit's contrast palettes (recognised
  by identity, as `tokens::selected` does); `None` otherwise.
- **Text field**: `TextField::draw_highlighted(p, area, face, size, colors, highlight, placeholder,
  focused, caret_on) -> Rect`. **Text area**: `TextArea::draw_highlighted(p, area, colors,
  highlight, focused, caret_on)`. With `None` they are `draw_with_caret` and `draw`, which now call
  them and are pixel for pixel what they were. With `Some` the glyphs are drawn, the selection is
  filled opaque over them, and the same glyphs are drawn again in `highlight.text`, clipped to the
  selection's rectangles. A selected line break in the area is a sliver of the same fill. A find
  mark under the selection is covered by it. The text area's `draw_blinking` is not duplicated: call
  `blink_caret` and `draw_highlighted`.
- **Rich block**: `BlockColors::high_contrast(pal, flag)` (a builder; `BlockColors` is
  `#[non_exhaustive]`, so its new field `highlight` breaks no literal). With it `draw_back` fills
  the selection opaque, `draw_text_selected(p, block, x, y, colors, selection)` is `draw_text`
  plus the selected glyphs, underlines and strike-throughs again in the highlight text, and `draw`
  calls it. `draw_box_selection` draws a 2 device pixel frame in the fill around a selected inline
  box (an opaque fill would hide the caller's image). Without the builder `draw_text_selected` is
  `draw_text` and everything is as before.
- **Framed controls**: `controls::field::draw`, `controls::number::draw` and `combo::draw` already
  knew `Look::high_contrast`; with it they pass the pair, so their selection changes under high
  contrast only. Not changed, because they have no flag: the palette's query box, the plan screen's
  rename field, `rename`, the colour picker's hex field, the property grid's ellipsized value and
  the date and time pickers' marks. They keep the 0.35 look; an app that wants the new one calls
  `draw_highlighted` itself.
- **The old high-contrast look stays reachable**: `TextField::draw`, `draw_with_caret`,
  `TextArea::draw`, `draw_blinking` and a `BlockColors` without the builder draw it.
- **Readable**: the pair reads at 4.5:1 or more for both toolkit palettes and for a black, a white
  and a coloured system theme, tested; the strongest glyph pixel of each drawn selection is
  checked against the fill at 4.5:1 too.

Run on Windows (release): `cargo test --release -p mdshared-ui --lib` with the filters `hc_`,
`richtext`, `textfield`, `textarea`, `selection`; new tests are in `hc_selection_tests` (field,
area, block over wrapped lines, a selected inline box, the framed control with the flag, the pair's
contrast), `textfield/hc_tests`, `textarea/hc_tests` and `richtext/block/hc_tests` (pixels equal a
copy of the old drawing, light and dark, scale 1 and 1.5). No test assumes a font's widths. The
sheet `cargo test --release -p mdshared-ui hc_selection_sheet -- --ignored` (set `HC_SEL_OUT` for
the directory) wrote light, dark, hc-light and hc-dark at 100% and 150%; the agent looked at it, no
person has. Not run: Linux and macOS (CI), a real Windows contrast theme in a window, a bidi
selection (the field's spans may be several; each is filled and redrawn alike, not looked at), and
the controls' pixels outside the flag beyond the existing tests.
