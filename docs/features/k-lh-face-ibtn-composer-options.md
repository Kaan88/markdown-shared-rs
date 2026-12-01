# Three opt-in options for an email composer (`textarea`, `controls::field`, `controls::button`, 2026-12-01)

Barbican's email composer asked for three small things. Each is opt-in: an application that
changes nothing draws pixel for pixel as before.

- **K-lh, `TextArea::line_height(multiple)`** (and `set_line_height`, `line_height_multiple`):
  the height of a line as a multiple of the size, 1.45 by default, held to 1.0 to 3.0, a
  non-number giving the default. It is a setting of the text area, not a field of `Area`,
  because `Area` is built with a literal by applications. The shaper takes the number
  (`Gfx::area_layout_lined`); the old call is the same call with 1.45, and the layout cache key
  of a paragraph at 1.45 is unchanged. The shaper rounds a line to whole device pixels, as it
  already did for 1.45, so lines are `multiple * size` apart to half a pixel.
- **K-face, `FramedField::with_face(Face)`** (and `face()`): the face of the field's text and
  placeholder, `Face::Ui` by default, so a Subject field can be `Face::Semibold`. The size and
  so the height do not change; `input_area` carries the face to `FieldInput`.
- **K-ibtn, `button::draw_with_icon(p, pal, r, icon, label, kind, look)`** and
  `button::width_with_icon`, with `LEADING_ICON` (16) and `LEADING_GAP` (6): `draw` with an
  optional glyph before the label, in the label's ink; the icon and label are centred as one
  group. With `None` it is `draw`. The 32 by 32 subtle icon button already exists
  (`controls::icon_button`, whose drawing is `draw_with_icon` with an empty label, tested equal).
  One glyph was missing for the Send button: `glyph::SEND`, a paper plane.

Tests: the default equals the explicit old value and the old function, by pixels, in light and
dark at scales 1 and 1.5; the new values change the drawing and the geometry as stated;
nonsense numbers and rectangles. Sheets (`line_height_sheet`, `leading_icon_sheet`, `--ignored`)
write light and dark PNGs at scales 1 and 1.5 under `target/specimen/`.

Not done: a line height per paragraph, a leading icon on the menu and split buttons, a
trailing icon.

Run on Windows: the new tests, fmt and the CI lines touching `mdshared-ui`,
`check-unsafe.sh`, `check-catalogue.sh`. The sheets were written, not seen by a person. Not
run on Linux or macOS beyond CI, and not in an application.
