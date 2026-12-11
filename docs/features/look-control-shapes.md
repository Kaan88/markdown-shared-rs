# Control shapes (`control_shape`)

How a text box, a number box, a drop-down, a tick box and a switch are shaped, as one choice an
application makes and every one of these controls follows. Job 6 ("the looks behind Sprawl's Theme
page"), change 2 of 9.

## What it is

`ControlShape::{Standard, Outlined, SoftFilled, WindowsStock}`. `Standard` is the default and is
the controls' usual drawing. For drawable rectangles, the drop-down's, tick box's and switch's
`*_shaped` functions with `Standard` call their plain functions. Both field drawing routes share
`field::draw_with_caret_shaped`. The plain `field::draw` reaches it through `draw_with_caret` with
`Standard`, and `field::draw_shaped` reaches it directly. The plain `number::draw` calls
`number::draw_shaped` with `Standard`. Tests pin `Standard` against the plain functions pixel for
pixel in light, dark and both high-contrast palettes at scales 1, 1.25, 1.5 and 2. A plain or
shaped field leaves the clear button out of drawing and hit-testing when it is too short for
the button or too narrow for the button, its end padding and any reserved trailing room. Text
boxes, number boxes and closed drop-downs clip their contents to the box. The frame and focus
ring are drawn outside that clip. The plain text box and number box are also pinned against
frozen pixel hashes taken at `2ad01c4d`, before the shaped boxes.
The hashes cover eleven states (text box: normal,
focused, disabled, error, placeholder, selection; number box: the same but the placeholder), the
same four palettes and four scales, 176 hashes. Those are drawn with the repository's own test
fonts, the toolkit's own rasteriser and greyscale antialiasing, so they are the same pixels on
every system: taken on Windows, they passed on CI's Linux and Apple Silicon runners (the Intel
Mac runs only on pushes to `main`, so not yet there). The recipe is in the test's comment.

The values of the three shapes other than `Standard` are the design mockup's CSS (Sprawl's
`docs/mockups/polish-2026-11-21/theme-page.html`, the rules `.mix[data-field=ring|soft|win]`,
and its light-mode `--w*` washes); the tables are in the module doc.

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
| Text box | `controls::field::draw_shaped(.., shape, hovered)` | The shape sets the box. The control draws the icon, clear button, text, caret and error message. An error uses the error ink for the edge, bottom edge and ring. A round-ended (pill) field keeps its radius. |
| Number box | `controls::number::draw_shaped(.., shape)` | Hovered is the pointer over any part of the box. |
| Drop-down | `dropdown::draw_dropdown_shaped(.., look, shape)` | In use is focus or an open menu. No fade. |
| Tick box | `check::draw_tick_shaped`, `draw_tick_mixed_shaped`, `draw_tick_state_shaped` | The control draws the check mark and mixed bar. A shaped tick box with zero width or height draws nothing, including under high contrast. |
| Switch | `toggle::draw_toggle_shaped`, `draw_toggle_animated_shaped` | The knob slides on `fluent::MOVE` as before. |
| Your own | `ControlShape::{box_style, tick_style, switch_style}` give the numbers; `paint_box`, `paint_tick_box`, `paint_switch` paint them | Draw the text and icons after. |

Under a high-contrast palette (or `field::Look::high_contrast`) every shape draws as `Standard`:
a translucent wash does not give the edge that setting asks for.

## Choices where the mockup is silent

- The mockup has no hover for a tick box or a switch: they look the same hovered. The standard
  switch's knob that grows on hover and press is not in the shaped kinds.
- In use for a tick box and a switch: 2 px of the accent, solid, in every shape. The mockup is
  silent there, and the outlined halo alone (what a text box gets) measures under 3:1 against
  the pane, about 2.1:1 dark and 1.6:1 light.
- A Windows stock drop-down in use gets the text box's accent bottom edge (the mockup shows nothing).
- Disabled: hover and use are dropped; an outlined edge becomes wash 10%, a soft fill wash 6%, a
  stock text box loses its bottom edge. A disabled off tick box is the only fallback: its
  `tick_style` answers `None` and the control draws its plain box (the field and the line),
  whatever the shape. A disabled on or mixed tick box is painted by the shape in the standard's
  colours (the field and the accent mixed 40%, the mark faint), the same pixels as the standard
  one. A disabled switch is the shape's own switch, washed with the popup colour as the standard
  switch is washed.
- The outlined fill: mockup `color-mix(base 55%, card)`. Dark: the page 55% and the pane 45%.
  Light: the pane 55% and the title bar 45%, because the toolkit's light panes are darker than its
  page and the mockup's are lighter than its fields.
- The mockup's `tx3` (third text colour) is the palette's `muted`.
- `index.html` differs from `theme-page.html` in two places (a focused soft or stock box also gets a
  darker background there); `theme-page.html` was followed, as it has the light mode.

## The rectangle to repaint

A shaped drawing can reach past the control's own rectangle: the ring in use, and a switch's knob
shadow. `ControlShape::bounds(rect)` answers what the shape can touch: 3 px all round for every
shape but `Standard` (the shapes' own rings are 2 or 3 px, and under a high-contrast palette a
shaped function draws the standard look, whose focus ring lies 3 px out; `bounds` takes no
palette), and for Outlined and Soft filled, whose knob casts a shadow, 4 px past a switch's sides
and 5 px past its bottom. At very small scales the shadow is clipped to its logical damage
area rounded out to device pixels. A shaped switch's knob is sized from the shorter side of the
rectangle, so a switch narrower than it is tall keeps its knob inside it; the standard switch's
knob does not (it is 12 to 14 px, 4 px from the ends), so for a rectangle narrower than 22 px or
shorter than 14 px the answer also holds where that knob reaches, for the high-contrast case. `Standard` answers the
rectangle itself, the standard controls keeping their own documented margins.

That rectangle is the shape's part only. An application that redraws part of its window joins it
with the control's own damage (`FramedField::damage_rect` or `NumberField::damage_rect`, which
includes the error band). The band stays 18 logical px high regardless of the message. Its
warning icon and the message are clipped to the band, so the field's height and damage can be
computed without measuring text. The message's line breaks become spaces, and an ellipsis
marks where the text was shortened to fit the width. A checked tick box clips its mark to the
box, including when the box is narrower than the mark. Save the whole joined damage area for
the next frame. When the control moves, resizes or changes shape, request the union of the
previous and current damage areas to erase the old drawing, including its error band. Tests draw
each control whole and again clipped
to the answered rectangle as the host clips a redraw (device px, rounded outwards). They cover
all four palettes, whole and fractional origins, and scales 1, 1.25, 1.5 and 2. They draw
controls at rest, hovered, in use and disabled, with off, on and mixed tick boxes and usual and
narrow switches at rest and in motion. A separate test checks the switch shadow at scale 1/16.

## Kept after the outside review, with the reasons

- **Focus of a text box and a drop-down, outlined:** in use the box's edge itself turns solid
  accent, and that edge carries the focus; the 3 px ring of the accent at 32% is the mockup's
  addition on top of it. The review measured the halo alone, which is why it came out under 3:1.
- **Off-state boundaries:** the soft tick box's off fill (wash 16%, no edge) and the outlined and
  soft switch's off track (wash 16%) measure about 1.7:1 against the dark pane and 1.4:1 against
  the light one. They stay as the mockup draws them (`theme-page.html` 110, 116, the `--w16`
  wash); contrast work is a later step for Sprawl, not part of this choice.
- **Switch width:** the shaped switch draws in the caller's rectangle, normally
  `toggle::TOGGLE_W` = 40 px, not the mockup's 38. The mockup's 38 × 20 track is border-box with
  a 1 px border, so its 16 px knob sits 2 px from each end; the shaped kinds repeat that with an
  inset of 2 px (Windows stock 4 px, for its 12 px knob). Only the width differs.
- **High contrast:** under a high-contrast palette every shape draws the standard controls (see
  "Where it applies" above): a translucent wash does not give the edge that setting asks for.

## Not done

- The labelled check box, the radio button, the settings form's own rows and the colour picker's
  hex field draw their boxes themselves and were not given a shape.
- No fade on a shaped box (the standard drop-down fades its hover); no animated tick box.
- A text box's bottom edge follows the corners of the box (clipped from the rounded outline), not
  a CSS bottom border's mitred join; the two differ by a pixel at the corners.
- Not seen by a person.

## Round 3 verification

On Windows, all 34 control-shape tests passed, including the 176 frozen hashes. Restoring the
three drawing defects or removing the behavior exercised by the five other checks produced the
expected test failures. The regenerated light and dark sheets at 100% and 150% match the
starting sheets byte for byte. The agent inspected all four headless sheets.

## Round 4 verification

On Windows at scale 1, both new repaint tests failed on the round 3 code and passed with the
fixes. They compare a full draw with a draw clipped to the reported damage for a short field
with its clear button hovered and a narrow drop-down with a selected colour dot. All 36
control-shape tests passed, including the 176 frozen hashes. All four regenerated sheets were
byte-identical to their round 3 counterparts and were inspected by the agent.

## Round 5 verification

On Windows, 522 of 1,536 comparisons in the repaint grid failed with the round 4
drawing. Clearing a multiline error within its old damage also left stale pixels
in both field types. Both tests pass with the clips in place. All 38 control-shape
tests passed, including the 176 frozen hashes. The agent inspected the four
regenerated sheets, which were byte-identical to the baseline.

## Round 6 verification

On Windows, restoring the first-line error drawing failed the test that compares full,
elided and leading-break messages. Removing the check clip failed the repaint grid, including
the 2 × 16 px Standard tick box. Both tests passed with the fixes restored. All 39
control-shape tests and all 176 frozen hashes passed. The agent inspected the four headless
sheets, which matched the baseline byte for byte.
The Windows release checks had one existing failure in the local Markdown renderer golden
test. The local gate ran headless at the owner's request.
