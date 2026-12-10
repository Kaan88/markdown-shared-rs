# Chip shapes (`chip_shape`)

How a single-choice group of chips is drawn, as one choice an application makes and the whole
group follows. Job 6 ("the looks behind Sprawl's Theme page"), change 3 of 9.

## What it is

`ChipShape::{Standard, Pills, SoftPills, Segmented, Rectangles}`. In the mockup a "chip" is one
option of a group ("Recommended | Size | Risk", one picked), so this is the look of the selector
bar's options — `segments::draw_selector_shaped` and `draw_selector_animated_shaped` (and their
`_with` forms for counts), not `controls::chip`, which is a removable tag. `Standard` is the
default and is what the selector drew before: the plain functions are untouched and the shaped
ones with `Standard` call them with a clip to the bar. Tests compare every pixel inside the bar
in light, dark and both high-contrast palettes at scales 1, 1.25, 1.5 and 2, at rest, hovered,
pressed, focused and disabled, still and animated. The other four take their shape values from
the design mockup's CSS (Sprawl's `docs/mockups/polish-2026-11-21/theme-page.html`, the rules
`.mix[data-chip=pill|soft|seg|rect]` and `.chip`). The module doc lists the values.

| Shape | Option at rest | Option picked |
|---|---|---|
| Rectangles (`data-chip=rect`) | fill wash 10%, edge 1 px wash 10%, corners 4 px (`--rchip` at the default `r4`); 3 px inside the tile each side, so the mockup's 6 px gap | the accent, no edge, the on-accent ink, the semibold face (the mockup's weight 600) |
| Pills (`data-chip=pill`) | as Rectangles, fill wash 6%, fully round | as Rectangles' picked |
| Soft pills (`data-chip=soft`) | no fill, edge 1 px wash 16%, fully round | the accent at 24%, edge 1 px of the accent at 62%, the ink the accent, the regular face |
| Segmented (`data-chip=seg`) | one track: wash 10%, corners 7 px (`--rchip + 3`), 3 px of padding (`--tpad`); the options draw nothing | the text colour on a thumb of the popup colour (the mockup's `--row`), corners 4 px, a `0 1px 3px` shadow of `--sh` and a 1 px top highlight of `--hi`, that slides |

Washes are the mockup's `--w06`, `--w10` and `--w16`, reused from `control_shape` (white over a
dark palette, black over a light one). The names are nominal: the alphas are the mockup's own
bytes, which differ by palette. Dark: `0x0f`, `0x1a`, `0x29` of 255 (5.9%, 10.2%, 16.1%);
light: `0x0d`, `0x14`, `0x24` (5.1%, 7.8%, 14.1%). "Wash 6%" below means `--w06` in the
palette's own alpha, and so on.

**What is the mockup's and what is not.** The washes, corners, paddings and the thumb are the
mockup's. The layout and the widths are the selector's own (`segments::selector_rects`: each
option as wide as its label in the semibold face plus 14 px a side), not the mockup's CSS boxes
(a 28 px chip with 12 px of padding and a 1 px border): the shapes are drawn inside the tiles
the selector has always given its options, so the hit rectangles do not move. The colours are
the toolkit palette's (its pane, popup, accent, on-accent ink, text and field), not the mockup's Ink
surfaces (`--base`, `--card`, `--row`, `--acc`, `--acct`).

Each option's box (`ChipShape::option_box`) is 3 px inside its tile at the sides (`chip_rect`,
the mockup's 6 px gap); a Segmented option's box is 3 px inside the track at the top and bottom
and at the track's two ends (`thumb_rect`, the mockup's `--tpad` on every side), and fills its
tile between two options; its columns are cut to the inside of the track, so an option whose
tile ends within 3 px of the bar's end (the last tile left less than that) keeps the padding
too. A Segmented tile with a non-finite horizontal edge gives an empty box. Labels and counts
are centred in the box, laid out in and clipped to its text area
(`ChipStyle::text_area`): inside the box's edge, and clear of a pill's round ends at the height
of the text (half a pixel more for the edge's antialiasing). Where the shape has neither (a
Segmented option, a picked Rectangles chip) the text area is the box. A label that fits is drawn
where it was; one that does not is elided to the text area, so no glyph lands on the edge (a
picked Soft pill's edge is the accent at 62%, on which its ink reads at 2:1).

## Where it applies

| Control | Function | Notes |
|---|---|---|
| Selector bar | `segments::draw_selector_shaped(.., labels, selected, hovered, look, shape)` | `look` is a `segments::SelectorLook { pressed, focused, disabled, high_contrast }`. Same rectangles as `draw_selector`, so the hits do not move. |
| Selector bar, moving | `segments::draw_selector_animated_shaped(.., anim, id, ..)` | Every shape's hover and press fade on `fluent::FADE`. The Segmented thumb slides on `fluent::MOVE` (the mockup transitions the thumb's left and width with the motion setting) and fades in or out where a choice is made from none or taken away. The other shapes' picked fills change at once: the mockup's chips transition their colour and border but not their fill. |
| Options with a count | the `_with` forms | The count follows the label in `ChipStyle::count`, faded as the selector fades counts and still reading at 4.5:1 on what is painted under it. |
| A partial repaint | `ChipShape::bounds(bar)` | Pills, Soft pills and Rectangles reach 3 px above and below the bar (a focused option's gap and ring); Segmented stays in the bar; both then 1 px more on every side, for a ring's antialiased edge between two device pixels, so at scale 0.5 or higher the rectangle can be given as it is to `Painter::clip`, which rounds each side to the nearest device pixel. `Standard` answers the bar, and the shaped drawing keeps the standard look inside it (the plain functions do not: an ellipsis in an option narrower than one, or the old-width accent fill of the frame after a bar shrinks, reaches past). Tests compare a whole drawing with one clipped by `Painter::clip(bounds)`, the caller's own path: still, every shape, scales 1, 1.25, 1.5 and 2, three origins (two fractional), the bar at its labels' width, 40 px under it and 1 px over it, seven states (rest, hover, press, focus on the first, a middle and the last option, picked and not, disabled); animated, every shape at 1, 1.25 and 1.5 through a slide, a choice taken away and made again, a resize to a wider and taller bar mid-slide and a shrink under the old width; Segmented with the last tile left 0 to 3 px, focus on the tile before it, still and sliding; `Standard` with an ellipsis past the bar and a shrink mid-fill. |
| Your own | `ChipShape::{style, track, thumb, option_box}`, `ChipStyle::text_area`, `paint_chip_track`, `paint_chip_box`, `paint_chip_thumb`, `paint_chip_ring`, `chip_rect`, `thumb_rect` | In this order: the track; every option's box (`paint_chip_box` paints the fill, the edge, and the hover or press the state asks for); the thumb under the picked option; every label, centred in its style's `text_area` of the box at 13 px and clipped to it, in the style's ink and face (a count in `ChipStyle::count`); last the focused option's ring (`paint_chip_ring`, the gap and the ring), so nothing covers it. An integration test (`tests/chip_shape_parts.rs`, built as an outside crate, so a part made private breaks it) draws a group this way and holds it equal to `draw_selector_shaped`, at the labels' width and squeezed. |

Under high contrast every shape draws the standard look: a translucent wash does not give the
edge that setting asks for. The toolkit's two high-contrast palettes are recognised by
themselves; a palette made from the system's colours (`Tokens::from_system_colors`) is not, so
the application sets `SelectorLook::high_contrast`, as a text box's `field::Look` does.

## Choices where the mockup is silent

- **Hover and press** are washes, as the mockup's overlays are: wash 6% over the option's box
  when hovered and wash 10% more when held, in every shape; over Segmented's track they lie
  under the thumb, so a hover never covers the thumb as it slides. The mockup's own washes are
  those of its press-feedback setting, which `press_feedback` owns; these are the shapes' own
  steps. The palette's `hover` and `press` fills, which the standard selector uses, are not
  used: they are the colour of a wash 10% box itself in both stock palettes (`#3A3A3A` on
  `#3C3C3C` dark, `#E2E2E2` on `#E0E0E0` light) and would not show on a Rectangles chip or a
  Segmented track. A pressed option counts only while it is hovered, as `press_feedback`
  counts a press. Both fade in and out on `fluent::FADE` in the animated drawing.
- **A picked option takes no hover or press in any shape**, as the standard selector draws.
  The mockup washes a picked chip on hover (its Segmented option with the text colour); here the
  picked chip keeps its fill.
- **Focus** is the toolkit's ring (`focus::draw_ring`'s 2 px of the accent, starting 1 px out)
  around the option the keyboard is on (`SelectorLook::focused`, one option at a time, as the
  underline look does). The 1 px between the box and the ring is painted in the ground's
  colour (the pane, or Segmented's track), so a focused picked chip is not read as a slightly
  larger chip: the ring reads at 3:1 or more against the pane outside it and the gap inside it,
  and the gap against a Pills or Rectangles accent fill, in both stock palettes (pinned by a
  test). The ring is painted after every option, so a neighbour's hover or the thumb never
  covers it.
- **Disabled** drops the hover, the press and the ring; every label and count fades to the
  least-faded ink that still reads at 4.5:1; a Rectangles or Pills picked box quietens to the
  field and the accent mixed 40%, as `control_shape` quiets its on tick box. A Soft pills and a
  Segmented picked option keep their fills with the quiet ink.
- **The soft picked ink** is the mockup's `--acct` in role: the palette's accent as a text
  colour. Where it does not read at 4.5:1 on the picked fill, it moves toward black or white,
  whichever reads better, by just enough. The mockup's own light `--acct` reads 6.83:1 on its
  soft chip; it is the toolkit's light accent (`#005FB8`) that reads 4.0:1 on the 24% wash over
  the pane, and so moves.
- **Contrast is measured on the painted pixel.** The ground under a label is computed the way
  the painter blends a translucent fill (alpha in 256ths, truncated), so the light Soft pills
  picked ground is `#B9CFE4` as painted, and its counts read 4.5:1 there. A Segmented option's
  label can sit on the track, on the thumb (sliding or fading under it) or on the track beside
  the thumb, in its shadow (at most half the shadow's alpha there); its ink and count read at
  4.5:1 on all of them whichever option is picked. The thumb is always as tall as the track's
  inside, even while a resized bar's thumb is still sliding to its new place, so no label sits
  under its bottom edge, where the shadow is darker (it did before: a light disabled count read
  4.43:1 on the first frame of a bar grown taller). Inks are computed on the palette's pane;
  an application that lays the group on something else asks `ChipShape::style` with its own
  ground and draws the group itself. The text colour then moves toward black or white by the
  least that reads on that ground, as the soft picked ink does; a Segmented label also sits on
  the thumb (the palette's popup colour), so on a ground far from the palette's own surfaces no
  ink reads on both, and it takes black or white, whichever reads better on the worse.

  What the tests check: for each of the four shapes in both stock palettes, at rest, hovered,
  pressed and disabled, picked and not, the label and count inks against the painted pixel
  beside the label (and, Segmented, against the thumb, the track beside it and the track of
  another option); a Segmented option's inks against eleven mixes of track and thumb and the
  modelled shadow; every pixel of a Segmented label's rows on every frame as the bar grows
  wider and taller and shrinks back with the middle option selected, enabled and disabled,
  at scales 1 and 1.25. This checks contrast as the height changes. The separate repaint test
  changes the selection and resizes the bar during the slide, comparing whole and clipped
  frames. The contrast tests also check the first frame of a new choice, the counts' own glyph
  pixels, and whether every label pixel lies on the plain fill of a narrow box. Not checked: every
  pixel of every frame of every motion, palettes other than the two stock ones and the two
  high-contrast ones, other scales.
- **Weight 600** is the toolkit's semibold UI face (`Face::Semibold`), the face the standard
  selector's chosen option already uses; it is not drawn twice to fake it. Only Rectangles and
  Pills get it (the mockup sets the weight for those two only).
- **The thumb's colours**: the mockup's `--row` is the palette's `popup`, the raised surface the
  toolkit has (the mockup's row is lighter than its track in light and darker in dark, and so
  is the popup). Its shadow is clipped to the bar. Use `ChipShape::bounds(bar)` for a partial
  repaint, including the allowance for antialiasing. Its 1 px top highlight is the
  mockup's `inset 0 1px 0`: it follows the thumb's rounded corners. The thumb is moved to whole
  device pixels before it is painted, as the painter places a box, and the highlight is cut
  from that same outline, so at a fractional origin it lights no pixel outside the fill.
- **The label is drawn after the hover and press washes**, in its own ink, so it is not washed
  with the box: the mockup's overlay lies over the label too, which `press_feedback` is for.

## Not done

- `segments::draw_selector_feedback` (the press-feedback drawing of the bar) has no shaped
  form: the two choices are not combined yet. The mockup draws its hover and press washes over
  the shaped chips, so combining them is the natural next step.
- The two-or-three-option switch (`segments::draw_segments`) keeps its own drawing; it shares
  the selector's code and could be given the shapes the same way if wanted.
- No fade on a shaped option's picked fill (the mockup transitions colour and border, not
  fill, so the picked fill appears at once); the Segmented thumb slides, and every hover and
  press fades.
- A Segmented group on a ground far from the palette's own surfaces: the thumb is the palette's
  popup colour whatever the ground, so no ink may read on both the thumb and the track; `style`
  then gives black or white, whichever reads better on the worse. A thumb coloured from the
  caller's ground is not offered.
- The plain selector's half-way ink on the accent (1.90:1 light, in `draw_selector_animated`'s
  slide) is older than this and is left for later.
- Not seen by a person beyond the four sheets this was reviewed on.

## What was run

`cargo test --release -p mdshared-ui --lib chip_shape`: the numbers of each shape against the
mockup's CSS and the order and names of `ALL`; the pixels (fill, edge, corners, the end
padding of the track, the thumb, its highlight along the top and bending down at both corners,
the shadow's darkness one and two rows under the thumb, the hover wash); the highlight lighting
no pixel the fill leaves bare at fractional origins, scales 1, 1.25 and 1.5; `Standard` equal to
the plain drawing, hit rectangles included, in every state and palette at scales 1, 1.25, 1.5
and 2, still and animated; the caller's high-contrast flag; the contrast cases listed under
"Contrast is measured on the painted pixel" above, and the inks on seven grounds an application
might give (the pane, the page, the text colour, the accent, black, white, mid grey); the count
glyphs' own ink; the ring, its gap and its contrast on a focused picked chip in every shape,
and the ring over a hovered neighbour and the thumb; narrow chips keeping their labels in their
boxes, on their plain fill and, in an option narrower than an ellipsis, inside the text area;
the bounds through `Painter::clip(bounds)`, the cases listed in the table above; the thumb's
slide at the motion's own positions, its retarget mid-motion, its fade at a pinned opacity; the
hover fade and the press fade, in and out, at pinned opacities; reduced motion; the first frame
of a new choice; nonsense rectangles. `cargo test --release -p mdshared-ui --test
chip_shape_parts`: a group drawn from the public parts by an outside crate, equal to the shaped
selector. Every test added in the third round was seen to fail without its fix: against the
second round's code (`79f07a9b`) for the bounds, the end padding, `Standard`'s bounds, the labels
on the edge, the resize, the application's ground and the highlight at fractional origins; with
the fix taken out by hand for the rounded highlight (a shortened straight strip), the press fade
(a press shown at once), the ellipsis's clip and the public parts (one made crate-private: the
outside crate does not build). And the `#[ignore]`d sheet `chip_shape_sheet` (rest, hovered,
pressed, focused, focused and picked, disabled, and a frame of the slide), looked at in dark and
light at 100% and 150%. Not run: a window, the host's example, another operating system. Not
seen by a person beyond the sheets.

### Round 4

The public `thumb_rect` test paints the result for tiles whose x coordinate or width is NaN
or positive or negative infinity. With the guard removed, a tile with a NaN x coordinate
painted a thumb. The width-shrink test starts a slide toward the last option and measures the
rightmost pixel of the thumb's fill on the first narrower frame. With only the animated
horizontal clamp bypassed, the fill extended three pixels into the new track padding.
Both tests pass with the final code.

On Windows, `cargo test -p mdshared-ui --lib chip_shape` passed 44 tests and left the specimen
sheet ignored. The frozen field and number hashes and the plain selector pixel comparison
also passed. The release workspace run passed 5,586 tests, including 3,869 UI unit tests
and the public-parts integration test. It reproduced both failures from round 3 on this
machine. The Markdown render golden reported a different page height, and the Windows PTY
console resize test timed out. The six-feature UI run passed 579 selected tests, the
separate host run passed 394, and the preview server run passed 22. Formatting, all five
release Clippy runs with `-D warnings`, and the catalogue, unsafe, application documentation
and changes-entry scripts passed.

This round was run headless on Windows. The host window example and other operating
systems were outside this run. The round 4 output was not seen by a person.
