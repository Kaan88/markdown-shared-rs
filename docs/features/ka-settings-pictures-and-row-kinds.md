# Theme cards, layout previews, swatches and the inline page's other rows (Barbican's K-a, part 2; K-seg)

The second half of K-a: the row kinds of Barbican's appearance page, on the inline form
(`settings::Form::inline`, part 1), plus two small style fields Barbican asked for alongside.
No new `Row` variant (that would break applications that match on `Row`): each is a mark on an
existing row, by id, kept through `set_rows`, as `show_as_slider` is.

- **Theme cards** (`Form::show_as_theme_cards(id, Vec<ThemeCard>)`, a choice row): a 154 x 120
  card per option (the kit's `.theme-card`): a small picture of the scheme (`ThemePreview::new`
  or `ThemePreview::of(&Palette)`; `ThemeCard::split` for System, split down the middle, not on
  the kit's diagonal), a radio and the name. Lines of as many as fit, 12 apart. The row stands on
  the page outside its group's card and has no label.
- **Layout previews** (`Form::show_as_layouts(id, Vec<LayoutPreview>)`): the kit's `.lay`, a
  60 px picture of a window's columns (weights, one tinted with the accent) with the name under
  it, sharing the row's width, padding 12/14, no label.
- **Colour swatches** (`Form::show_as_swatches(id, Vec<Rgb>)`): 26 px circles 8 apart at the
  right of the row, the chosen one ringed in the text colour and ticked.
- Each picture is an option: a click chooses it (`Outcome::Changed` with `Value::Choice`), Left,
  Right, Home and End move the choice, Space and Enter take the next round; the focus ring is
  on the chosen one. `Form::option_rect(i, k)` gives a picture's rectangle. Options beyond the
  shorter of the row's options and the pictures are not drawn.
- **Slider rows** (`show_as_slider`, which already showed its value): inline the control is 260
  wide, the track first and the value after it, 12 px muted, as the kit draws it.
- **A row button with an icon** (`Form::button_icon(id, glyph)`, an action row, dialog and
  inline): the icon before the word, the button 20 px wider.
- **K-seg** (`Style::on_pill`): with `neutral_segments`, the chosen segment's pill in
  `pal.on` (the kit's `.seg.neutral .on`). Off by default.
- **`Style::card_fill: Option<Rgb>`**: the inline cards' fill; `None` (the default) is the kit's
  field on light, bar on dark.

Deliberately not here: pictures in the dialog (a form that is not inline draws these rows as
segments or a dropdown, as before), the diagonal split, an "add a colour" swatch (a colour row
does that), the applications' own scheme colours.

Verified: pixel tests (`settings::pickers_tests`) for the swatches, the chosen and plain theme
card edges, the page between cards, the K-seg pill and the card fill, in both palettes and at
scale 1 and 1.5; that a dialog with the picture marks draws as one without them; geometry,
clicks, keys, nonsense marks and too few pictures. The sheet (`cargo test -p mdshared-ui
settings_pickers_sheet -- --ignored`, `target/specimen/settings-pickers.png` and
`-150.png`) was looked at by the agent that wrote it, not by a person. Not run in an
application.
