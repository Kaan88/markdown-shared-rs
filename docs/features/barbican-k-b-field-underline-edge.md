# A framed field's underline edge (`FramedField::with_underline_edge`, 2026-12-01, Barbican K-b)

Barbican's mockups draw a text field as Fluent's text box: a calm frame in the palette's `line`
and an accent underline on focus. The owner chose it on 2026-12-01; it replaces the earlier focus
asks 1 to 4 in Barbican's `briefs/toolkit-asks-focus.md`.

- **Opt in on the model**, `FramedField::with_underline_edge()`, `set_underline_edge(on)`,
  `underline_edge()`. The ask was a flag on `field::Look`, but `Look` is a struct of public
  fields that applications build with a literal, and a new public field would break them
  (AGENTS.md, "Compatibility"). A field that does not ask takes the unchanged old code path; the
  existing default-look pixel tests still guard it.
- **At rest**: the frame is `line` all round, and WCAG 1.4.11's 3:1 for a control's edge is
  carried by a 1 px line along the bottom in `legible(mix(line, text, 0.3), field, 3.0)`, the
  colour the default frame uses all round.
- **Focused**: top and sides stay `line`; the bottom turns the accent: the frame's device pixel and
  2 logical px inside it (three pixels at scale 1), the same depth as the default focus line and
  the mockup's `border-bottom` plus `inset 0 -2px`.
- **An error, a disabled field and a high-contrast palette** ignore it and draw the default
  look, so errors stay framed all round and a contrast theme keeps its line.
- Not here: a hover edge (`.field:hover` in the kit) and an animated underline.

Run on Windows (debug): `cargo test -p mdshared-ui --lib controls::field` (four new tests:
turned off it draws as a plain field, the rest and focus pixels and the 3:1 bottom
in light and dark, errors, disabled and high contrast unchanged, nonsense rectangles), and the
sheet `cargo test -p mdshared-ui underline_edge_sheet -- --ignored` (light and dark, scale 1 and
1.5, looked at by the agent, not seen by a person). The CI commands are in the commit.
