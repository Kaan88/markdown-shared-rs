# Chip shapes (`chip_shape`)

How a single-choice group of chips is drawn, as one choice an application makes and the whole
group follows. Job 6 ("the looks behind Sprawl's Theme page"), change 3 of 9.

## What it is

`ChipShape::{Standard, Pills, SoftPills, Segmented, Rectangles}`. In the mockup a "chip" is one
option of a group ("Recommended | Size | Risk", one picked), so this is the look of the selector
bar's options — `segments::draw_selector_shaped` and `draw_selector_animated_shaped` (and their
`_with` forms for counts), not `controls::chip`, which is a removable tag. `Standard` is the
default and is what the selector drew before: the plain functions are untouched and the shaped
ones with `Standard` call them (pinned pixel for pixel by tests, light, dark and both
high-contrast palettes, scales 1, 1.25, 1.5 and 2, rest, hovered, pressed, focused and disabled,
still and animated). The values of the other four are the design mockup's CSS (Sprawl's
`docs/mockups/polish-2026-11-21/theme-page.html`, the rules `.mix[data-chip=pill|soft|seg|rect]`
and `.chip`); the table is in the module doc.

| Shape | Option at rest | Option picked |
|---|---|---|
| Rectangles (`data-chip=rect`) | fill wash 10%, edge 1 px wash 10%, corners 4 px (`--rchip` at the default `r4`); 3 px inside the tile each side, so the mockup's 6 px gap | the accent, no edge, the on-accent ink, the semibold face (the mockup's weight 600) |
| Pills (`data-chip=pill`) | as Rectangles, fill wash 6%, fully round | as Rectangles' picked |
| Soft pills (`data-chip=soft`) | no fill, edge 1 px wash 16%, fully round | the accent at 24%, edge 1 px of the accent at 62%, the ink the accent, the regular face |
| Segmented (`data-chip=seg`) | one track: wash 10%, corners 7 px (`--rchip + 3`), 3 px of padding (`--tpad`); the options draw nothing | the text colour on a thumb of the popup colour (the mockup's `--row`), corners 4 px, a `0 1px 3px` shadow of `--sh` and a 1 px top highlight of `--hi`, that slides |

Washes are the mockup's `--w06`, `--w10` and `--w16`, reused from `control_shape` (white over a
dark palette, black over a light one). The options keep the selector's layout and hit
rectangles; only the drawing changes.

## Where it applies

| Control | Function | Notes |
|---|---|---|
| Selector bar | `segments::draw_selector_shaped(.., labels, selected, hovered, pressed, focused, disabled, shape)` | Same rectangles as `draw_selector`, so the hits do not move. |
| Selector bar, moving | `segments::draw_selector_animated_shaped(.., anim, id, ..)` | The Segmented thumb slides on `fluent::MOVE` (the mockup transitions the thumb's left and width with the motion setting); the hover fills fade. The other shapes change at once: the mockup's chips transition their colour and border but not their fill. |
| Options with a count | the `_with` forms | The count is drawn after the label as before, faded toward the shape's ground. |
| Your own | `ChipShape::{style, track}`, `paint_chip_box`, `paint_chip_track`, `chip_rect`, `thumb_rect` | Draw the track, the thumb, then each option's box by `paint_chip_box`, then the labels on the tiles. |

Under a high-contrast palette every shape draws the standard look: a translucent wash does not
give the edge that setting asks for.

## Choices where the mockup is silent

- **Hover and press** are the palette's `hover` and `press` fills over the option's own box. The
  mockup's hover and press are the washes of its press-feedback setting, which `press_feedback`
  owns; drawn without it, the palette's own two fills stand in, as the standard selector draws.
  A pressed option counts only while it is hovered, as `press_feedback` counts a press.
- **A picked option takes no hover or press wash in any shape**, as the standard selector draws.
  The mockup washes a picked chip on hover (its Segmented option with the text colour); here the
  picked chip keeps its fill.
- **Focus** is the toolkit's ring (`focus::draw_ring`'s 2 px of the accent) around the option
  the keyboard is on (`ChipState::focused`, one option at a time, as the underline look does).
  The ring is drawn just outside the option's own box, so it stays on the ground between the
  options and never sits on a picked chip's accent fill. The accent reads against the pane at
  more than 3:1 in both stock palettes (pinned by a test).
- **Disabled** drops the hover, the press and the ring; every label and count fades to the
  least-faded ink that still reads at 4.5:1; a Rectangles or Pills picked box quietens to the
  field and the accent mixed 40%, as `control_shape` quiets its on tick box. A Soft pills and a
  Segmented picked option keep their fills with the quiet ink.
- **The soft picked ink** is the mockup's `--acct`: the palette's accent as a text colour. The
  light palette's deep blue on the 24% wash over the pane reads 4.0:1, under WCAG's 4.5:1, so
  the ink moves toward black or white, whichever reads better, by just enough. Inks are computed
  on the palette's pane (the shapes' fills are translucent, so the ground under a label is the
  application's); an application that lays the group on something far from the pane asks
  `ChipShape::style` with its own ground and draws the boxes itself.
- **Weight 600** is the toolkit's semibold UI face (`Face::Semibold`), the face the standard
  selector's chosen option already uses; it is not drawn twice to fake it. Only Rectangles and
  Pills get it (the mockup sets the weight for those two only).
- **The thumb's colours**: the mockup's `--row` is the palette's `popup`, the raised surface the
  toolkit has (the mockup's row is lighter than its track in light and darker in dark, and so
  is the popup). Its shadow is clipped to the bar, so a partial repaint of the bar is enough;
  the mockup's shadow would spill 1 or 2 px past it.
- **Hover and press fills replace the option's fill** (drawn over the box, label after them), so
  the label keeps its ink instead of being washed with the box: the mockup's overlay lies over
  the label too, which `press_feedback` is for.

## Not done

- `segments::draw_selector_feedback` (the press-feedback drawing of the bar) has no shaped
  form: the two choices are not combined yet. The mockup draws its hover and press washes over
  the shaped chips, so combining them is the natural next step.
- The two-or-three-option switch (`segments::draw_segments`) keeps its own drawing; it shares
  the selector's code and could be given the shapes the same way if wanted.
- No fade on a shaped option's fill (the mockup transitions colour and border, not fill, so the
  picked fill appears at once); only the Segmented thumb slides.
- Not seen by a person beyond the four sheets this was reviewed on.

## What was run

`cargo test --release -p mdshared-ui --lib chip_shape` (the numbers of each shape against the
mockup's CSS; the pixels: fill, edge, corners, thumb, highlight, shadow, ring; `Standard` equal
to the plain drawing in every state and palette at scales 1, 1.25, 1.5 and 2, still and
animated; contrast of every label and count at 4.5:1 in every shape, state and stock palette;
the thumb's slide, its retarget mid-motion and its fade; reduced motion; nonsense rectangles),
and the `#[ignore]`d sheet `chip_shape_sheet`, looked at in dark and light at 100% and 150%
against the mockup's values. Not run: a window, the host's example, another operating system.
Not seen by a person beyond the sheets.
