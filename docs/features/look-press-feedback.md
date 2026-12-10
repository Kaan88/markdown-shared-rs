# Press feedback (`press_feedback`)

How a button, a chip, a tab and a row answer the pointer, as one choice an application makes and
every control follows. Job 6 ("the looks behind Sprawl's Theme page"), change 1 of 9.

## What it is

`PressFeedback::{Standard, LiftSink, PressIn, ClearFade, Faint}`. `Standard` is the default and is
what every control drew before: the plain `draw` functions are untouched and each new
`draw_feedback` with `Standard` calls them (pinned pixel for pixel by tests, light and dark, scale
1 and 1.5, every state). The values of the other four are the design mockup's CSS (Sprawl's
`docs/mockups/polish-2026-11-21/index.html`); the table is in the module doc.

## Where it applies

| Control | Function | Notes |
|---|---|---|
| Button | `controls::button::draw_feedback` | Primary is accent-filled (washed in its label's colour, accent shadow); the other kinds are plain. A disabled button shows nothing. |
| Chip | `controls::chip::draw_feedback` | The body; the remove button keeps its own hover through `ChoiceLook`. |
| Tab | `segments::draw_selector_feedback` | Wash only: a tab is a fill inside the bar's frame, so it neither moves nor casts a shadow. The chosen tab is accent-filled. |
| Row | `table::draw_row_fill_feedback` | Returns the rectangle it drew (lifted), so the caller draws the cells in it. A row's washes are 0.55 of a button's. |
| Your own | `PressFeedback::begin` / `finish`, `feel`, `pose`, `wash`, `lift` | Shadow and moved rectangle first, draw at rest, wash last. |

Kept out: the other controls (check box, radio, field, menu rows, rail rows, the tree) were not
touched; they do not share a "button, chip, tab, row" fill the toolkit can wrap. The split and
menu buttons draw through `button::draw_box`, which this does not reach; wrap them with `begin` /
`finish`.

## How it is drawn and animated

- `PressFeedback::feel(anim, id, hovered, pressed)` asks the `Animator` for four `toggle`s: the
  move (hover and press) with the kind's curve, and the wash and shadow (hover and press) with
  CSS `ease`, all over the kind's time (140, 130, 90 ms; Faint snaps). That is how CSS
  does `transition: transform 140ms cubic-bezier(.2,.8,.2,1)` beside `opacity 140ms ease`. The
  curve is `Easing::bezier(.2,.8,.2,1)`, the toolkit's own CSS-compatible Bezier, so the 140 ms
  easing is the existing `Motion::tween` and nothing new. Press-in's `(.2,.9,.3,1.35)` overshoots,
  which is the spring back. Reduced motion snaps all four.
- The pose is the rest pose moved toward the hover pose by the hover move, then toward the pressed
  pose by the press move (lift and sink: up 1 px; down 1 px and scale 0.98 pressed).
- The shadow is `Painter::soft_shadow_tinted`, new: `soft_shadow` in a colour (the primary
  button's is the accent at 48%), as CSS draws it. `soft_shadow` is unchanged.
- The wash is `rbox_a` over the whole control, label included, as the mockup's overlay is. Its
  colour is chosen at once when a press starts or ends; only its alpha animates (as the mockup).

## Colours

The plan noted the mockup's pressed wash is black where the app's was white. Here: the pressed
wash is black in Lift, Press-in and Clear fade, in dark and light. The hover wash is white over a
dark page and black over a light one (a white wash does not show on a light button; the mockup
is dark only, so this is a judgement). Faint's pressed wash has the hover colour. An accent-filled
control is washed in its label's colour (`on_accent`) at 16% on hover and black at 26% pressed.

## What was not done

- A label is not scaled: the box scales (0.98, 0.95, a row 0.992) and the label stays at its size,
  centred. A real scale of text needs a painter transform the toolkit does not have.
- Destructive buttons are washed as plain controls, not as accent-filled.
- A chip's and a row's hit rectangles are the rest ones (a lift is under a pixel).
- Not seen by a person.
