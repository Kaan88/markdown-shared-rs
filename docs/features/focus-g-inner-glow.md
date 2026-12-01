# The default focus look of text fields: an inner glow (focus G, 2026-12-01)

The owner chose variant G from the look experiment as the new default focus mark of a text box.
Before, a focused box drew a 1 px accent border and a straight 2 px accent bar inside the bottom
edge. Now it draws the 1 px accent border and a 2 px **inner glow** of the accent at 25% alpha,
following the rounded corners. There is no bottom bar, and nothing is painted outside the box's
rectangle. This changes the default look in every application that draws these controls.

- **One helper**, `controls::field::focus_glow(p, r, edge)` (crate-private): a stroke 2 px wide
  along the rounded rectangle of `r` inset by 2 px (corner radius `RADIUS - 2`), in `edge` at 0.25
  alpha, drawn over the frame, so it covers 1 to 3 px inside the box. A box 4 px or less either way
  gets none. `focus::rounded_rect` became crate-visible for it.
- **Where**: `FramedField` (`controls::field::draw`), `ComboBox` (`draw_combo`), `NumberField`
  (`controls::number::draw`), `TokenField` (`tokenfield::draw`) and the date field of
  `DatePicker` (through `field::draw`). The glow is in the frame's colour, so an error field
  keeps its error ink (a faint glow of it), as the bar was. A disabled box shows no focus.
- **Unchanged**: `FramedField::with_underline_edge` (Barbican K-b) keeps its accent underline;
  an unfocused box draws exactly as before; the date picker's time box (accent border only) and
  the focus ring of other controls.
- **Tests**: the focused pixel tests of the field, combo box and number field now look for the
  glow, not the bar; `the_focus_glow_stays_inside_the_rectangle_in_every_framed_control` compares
  focused with unfocused drawing outside the rectangle for the four box controls at 100% and
  150% on four palettes; `unfocused_and_disabled_drawing_is_the_plain_frame_without_a_glow`.
  The pixel-equality tests between combo, number and field frames still hold. The ignored
  `focus_glow_sheet` writes the specimen PNGs (`$FOCUS_G_OUT`).

Run on Windows: fmt, clippy and `cargo test --release -p mdshared-ui` as in AGENTS.md. Not run:
Linux and macOS (CI only). The look matches the experiment's sheet (`focus2-EFGH-light.png`, G);
not seen by a person beyond the owner's choice from that sheet.

Open for the owner: under a high-contrast palette the glow is also a quarter of the accent, where
the old bar was solid; and the colour picker's hex field and the settings pages' boxes still
draw their own bottom accent bar (they are not among the controls this change names).
