# Press feedback (`press_feedback`)

How a button, a chip, a tab and a row answer the pointer, as one choice an application makes and
every control follows. Job 6 ("the looks behind Sprawl's Theme page"), change 1 of 9.

## What it is

`PressFeedback::{Standard, LiftSink, PressIn, ClearFade, Faint}`. `Standard` is the default and is
what every control drew before: the plain `draw` functions are untouched and each new
`draw_feedback` with `Standard` calls them (pinned pixel for pixel by tests: a button in every
combination of hovered, pressed, open, focused, disabled and default, and a destructive one in
high contrast; a chip with and without a remove button, hovered, pressed, focused, disabled and
held; a row in every state, picked either way, round and square; each in the dark, light and the
two high-contrast palettes, at scales 1, 1.25, 1.5 and 2. The tab bar's default is pinned at one
state, scale 1 and 1.5). The values of the other four are the design mockup's CSS (Sprawl's
`docs/mockups/polish-2026-11-21/index.html`); the table is in the module doc.

## Where it applies

| Control | Function | Notes |
|---|---|---|
| Button | `controls::button::draw_feedback` | Primary is accent-filled (washed in its label's colour, accent shadow); the other kinds are plain. A disabled button shows nothing; an open one is not washed again over its pressed fill. The label is drawn after the wash. |
| Chip | `controls::chip::draw_feedback` | The pill scales and moves; the label and the remove button keep their rest layout. The remove button keeps its own hover through `ChoiceLook`. No chip is accent-filled. |
| Tab | `segments::draw_selector_feedback` | Wash only: a tab is a fill inside the bar's frame, so it neither moves nor casts a shadow. The wash follows how much of the option the sliding accent fill covers. |
| Row | `table::draw_row_fill_feedback` | Returns the rectangle to draw the cells in: the row's own width and height, lifted. The fill alone is scaled by a press-in. A row's washes are 0.55 of a button's. |
| Your own | `PressFeedback::begin` / `finish` / `finish_reading`, `feel`, `pose`, `wash`, `lift`, `bounds`, `layout`, `legible_ink`, `capped` | Shadow and moved rectangle first, draw at rest, wash last (or the label after the wash, in `legible_ink`). |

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
- The pose is the rest pose moved by the hover pose as far as the hover move exceeds the press
  move (never below 0), and by the pressed pose as far as the press move goes (lift and sink: up
  1 px; down 1 px and scale 0.98 pressed). The shadow is that same excess, so idle to pressed
  and a drag off show no shadow or lift on the way. The move is rounded to whole device pixels
  (`begin`), so a box that only moves keeps its height at 125% too.
- When the kind changes, `feel` forgets the four numbers (the kind is remembered in the
  `Animator`), so nothing of the old kind runs on and a snap leaves no deadline. A selector also
  clears its plain hover fades.
- `PressFeedback::bounds(part, accent_fill, rect)` is everything a control can draw (poses,
  shadow, focus ring): give it to `Cx::request_redraw` and `Cx::animating`, not the control's
  rectangle.
- The shadow is `Painter::soft_shadow_tinted`, new: `soft_shadow` in a colour (the primary
  button's is the accent at 48%), as CSS draws it. `soft_shadow` is unchanged.
- The wash is `rbox_a` over the control. Its colour goes with the press number (hover colour to
  pressed colour and back) and its alpha with the wash numbers; the mockup flips the colour at
  once, which here would flash while 26% of it still shows.

## Colours

The plan noted the mockup's pressed wash is black where the app's was white. Here: the pressed
wash is black in Lift, Press-in and Clear fade, in dark and light. The hover wash is white over a
dark page and black over a light one (a white wash does not show on a light button; the mockup
is dark only, so this is a judgement). Faint's pressed wash has the hover colour. An accent-filled
control is washed in its label's colour (`on_accent`) at 16% on hover and black at 26% pressed;
where the hover wash in the label's colour would take the label under 4.5:1 (the light palette's
white label on its blue, lightened toward white) the hover wash is black or white the other way.

**Labels stay readable (changes to the mockup's values).** A button's and a tab's label is drawn
after the wash, in its own ink where that reads at 4.5:1 on the washed ground and in black or
white where it does not (a primary button on a mid-grey accent such as `#878787` turns its label
white when pressed; a dark primary's pressed fill is `4.29:1` on its own at `Standard`, and is
read in black or white here). A chip's and a row's label is drawn first, so the wash is cut
(`capped`) to the most that keeps it at 4.5:1, or at what the ground gave without a wash. The
mockup does neither; these are contrast fixes and the only places a wash is not the mockup's.

## What was not done

- A label is not scaled: the box scales (0.98, 0.95, a row 0.992) and the label stays at its size,
  in the rest layout. A real scale of text needs a painter transform the toolkit does not have.
- Destructive buttons are washed as plain controls, not as accent-filled.
- A chip's and a row's hit rectangles are the rest ones (a lift is one logical pixel).
- A subtle button's label is read against the page (`pal.page`), as it has no fill of its own; a
  row's against the page and the pane.
- Not seen by a person.

## What was run

`cargo test --release -p mdshared-ui` (the review tests: contrast in every phase of every kind
and stock palette, with a custom accent `#878787`; no shadow between two states without one;
kind change in mid-motion; bounds against the pixels drawn and a partial against a full
repaint; chip and row layout; whole-pixel moves at 125%; the default in every state), and the
`#[ignore]`d sheet `press_feedback_sheet`, looked at in dark and light at 100% and 150%. Not run:
a window, the host's example, another operating system. Not seen by a person.
