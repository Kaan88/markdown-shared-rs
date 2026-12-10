# Control shapes (`control_shape`)

How a text box, a number box, a drop-down, a tick box and a switch are shaped, as one choice an
application makes and every one of these controls follows. Job 6 ("the looks behind Sprawl's Theme
page"), change 2 of 9.

## What it is

`ControlShape::{Standard, Outlined, SoftFilled, WindowsStock}`. `Standard` is the default and is
what every control drew before: the plain `draw` functions are untouched and each new `*_shaped`
function with `Standard` calls them (pinned pixel for pixel by tests, light, dark and both
high-contrast palettes, scale 1 and 1.5, every state). The values of the other three are the design
mockup's CSS (Sprawl's `docs/mockups/polish-2026-11-21/theme-page.html`, the rules
`.mix[data-field=ring|soft|win]`, and its light-mode `--w*` washes); the tables are in the module
doc.

| Kind | Text box and drop-down | Tick box | Switch |
|---|---|---|---|
| Outlined (`data-field=ring`) | fill darker than the surface; edge 1 px wash 16%, hover 30%; in use the accent edge and a 3 px ring of the accent at 32% | off: edge 1.5 px, the muted ink; on: accent fill | track wash 16%, 16 px white knob with a `0 1px 3px` 40% shadow |
| Soft filled (`data-field=soft`) | fill wash 10%, hover 16%, no edge; in use a 2 px solid accent ring | off: fill wash 16%; on: accent | as Outlined |
| Windows stock (`data-field=win`) | fill wash 6% (a drop-down's hover 10%); edge 1 px wash 10%; a text box's bottom edge wash 55%, in use 2 px accent | off: edge 1 px wash 55% | outlined track (edge wash 55%), 12 px muted knob; on: accent track |

Washes: white over a dark palette, black over a light one, at the mockup's alphas (dark 6, 10, 16,
30, 55%; light 5, 8, 14, 28, 50%). Corners 4 px.

## Where it applies

| Control | Function | Notes |
|---|---|---|
| Text box | `controls::field::draw_shaped(.., shape, hovered)` | The box only; icon, clear button, text, caret and error message as before. An error is the error ink as the edge, the bottom edge and the ring. A round-ended (pill) field keeps its radius. |
| Number box | `controls::number::draw_shaped(.., shape)` | Hovered is the pointer over any part of the box. |
| Drop-down | `dropdown::draw_dropdown_shaped(.., look, shape)` | In use is focus or an open menu. No fade. |
| Tick box | `check::draw_tick_shaped`, `draw_tick_mixed_shaped`, `draw_tick_state_shaped` | The same check mark and mixed bar. |
| Switch | `toggle::draw_toggle_shaped`, `draw_toggle_animated_shaped` | The knob slides on `fluent::MOVE` as before. |
| Your own | `ControlShape::{box_style, tick_style, switch_style}` give the numbers; `paint_box`, `paint_tick_box`, `paint_switch` paint them | Draw the text and icons after. |

Under a high-contrast palette (or `field::Look::high_contrast`) every shape draws as `Standard`:
a translucent wash does not give the edge that setting asks for.

## Choices where the mockup is silent

- The mockup has no hover for a tick box or a switch: they look the same hovered. The standard
  switch's knob that grows on hover and press is not in the shaped kinds.
- In use for a tick box and a switch: the text box's ring (Outlined 3 px at 32%; Soft filled and
  Windows stock 2 px solid).
- A Windows stock drop-down in use gets the text box's accent bottom edge (the mockup shows nothing).
- Disabled: hover and use are dropped; an outlined edge becomes wash 10%, a soft fill wash 6%, a
  stock text box loses its bottom edge; a tick box and a switch are quiet as the standard ones are.
- The outlined fill: mockup `color-mix(base 55%, card)`. Dark: the page 55% and the pane 45%.
  Light: the pane 55% and the title bar 45%, because the toolkit's light panes are darker than its
  page and the mockup's are lighter than its fields.
- The mockup's `tx3` (third text colour) is the palette's `muted`.
- `index.html` differs from `theme-page.html` in two places (a focused soft or stock box also gets a
  darker background there); `theme-page.html` was followed, as it has the light mode.

## Not done

- The labelled check box, the radio button, the settings form's own rows and the colour picker's
  hex field draw their boxes themselves and were not given a shape.
- No fade on a shaped box (the standard drop-down fades its hover); no animated tick box.
- A text box's bottom edge follows the corners of the box (clipped from the rounded outline), not
  a CSS bottom border's mitred join; the two differ by a pixel at the corners.
- Not seen by a person.
