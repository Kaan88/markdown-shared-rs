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

Follow-ups on the same PR:

- **High contrast**: under a high-contrast palette the 2 px are solid (alpha 1), so the mark is
  as strong as the old bar was. `focus_glow(p, r, edge, high_contrast)`.
- **Other boxes**: the colour picker's hex field and the paged settings form's text rows
  (`settings::pages`) draw the same glow (`focus_glow_round`, 6 px corners) in place of their
  clipped bottom accent underline.
- **Left as it was**: the single-page settings form (`settings.rs`) and the frozen copies
  (`settings/frozen.rs`, `settings/pages/frozen.rs`). AGENTS-style rule in their headers: nothing
  in a frozen copy is edited, and `the_single_page_form_still_draws_what_it_drew` and the colour
  row's `a_form_never_told_draws_and_answers_as_the_frozen_form_with_hex_rows` compare the live
  single-page form with its frozen copy pixel for pixel, so a focused text row there keeps its
  bottom underline until the owner retires the single-page form. The paged form's own frozen
  comparison does not draw a focused text row, so it passes unchanged.

The colour picker's hex field takes the high-contrast solid mark only under the toolkit's own
high-contrast palettes: `colour_picker::Look` has no `high_contrast` field and adding one would
break applications that build it with a literal.
