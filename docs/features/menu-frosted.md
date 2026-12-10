# Frosted menus (`menu::Glass`, `gfx::Blurred`)

A menu whose fill shows what the window drew under it, blurred and tinted with the menu's own
fill colour: what people call a frosted or acrylic menu. The corners, the line round the menu
and the shadow are the opaque menu's. It was asked for by Sprawl's port.

This is not the system backdrop. `frost` (and `mdshared_app::backdrop`) let the desktop
behind the window through the chrome, and the compositor does the blur. Here the pixels are
the window's own, read from the frame where the menu is about to stand, and the toolkit blurs
them. The names are kept apart on purpose: the primitive is `gfx::Blurred`, the menus' style
is `menu::Glass`, and nothing new is called "frost" or "backdrop".

## Turning it on

```rust
let mut look = menu::Look::ROUNDED;
look.glass = Some(menu::Glass::DEFAULT);          // or Glass::new(radius, tint)
let menu = Menu::new(items, x, y, false).with_look(look);
// the same look for a cascade, a menu strip, a field's edit menu:
Cascade::at(nodes, x, y).with_look(look);
MenuStrip::new(menus).with_menu_look(look);
FieldInput::new().menu_look(look);
```

`Look::glass` is `None` in `Look::ROUNDED` and `Look::FLAT`, and a menu without it draws what
it always drew, by the same calls. `Glass` has two numbers:

- `radius`: the blur's standard deviation in logical px, the number CSS's
  `backdrop-filter: blur()` takes, so a look made in a browser carries over. `DEFAULT` is 16.
- `tint`: how much of the fill is the palette's `popup`, 0 to 1. `DEFAULT` is 0.40. It is a
  least: the menu raises it as far as the content under it needs, see "The text on it".
  `Glass::any_content()` holds it at the floor for any content instead.

Under high contrast (`Menu::set_high_contrast`, and the cascade's and the strip's) the menu is
the opaque one, whatever the look says.

## How the application says the content changed

The menu keeps a blurred copy of what is under it. It takes the copy at its first draw, before
its shadow, and lays the same copy down on every later frame. A frame on which only the
highlight moved costs a copy of the menu's pixels: no blur, and the frame under the menu is
not read at all.

The menu takes a new copy by itself when it moved or grew past what the copy holds (8 px round
the menu, `menu::KEPT`, so an entrance that slides the menu 6 px uses one copy), when the
frame's size or scale changed, and when the palette's `popup` or the glass changed (a theme
switch).

What it cannot know is that the content under it changed while it stayed open. The
application says so, the way it passes any other event to a model:

```rust
// the list under the open menu scrolled, new data came, a picture loaded:
menu.under_changed();        // or cascade.under_changed(), strip.under_changed()
// ... then draw as usual
```

The next draw takes a new copy. There is no callback and no clock: an application that never
calls it shows the content as it was when the menu opened; one whose content never stands
still calls it before every draw and pays the blur on every frame.

The application must have drawn what is under the menu before the menu's draw, which it
already does for an opaque menu's shadow. On a draw that takes a new copy this matters more:
the frame under the menu, and for three radii round it (the blur reads that far), must hold
the content and not last frame's menu. An application that draws the whole window on every
frame does that anyway. One that repaints by damage marks the menu's bounds
(`Menu::drawn_bounds()`, grown by three radii) when it calls `under_changed`; otherwise the
new copy is a blur of the old menu.

`Menu::glass_taken()` counts the copies taken, for a test or a counter.

The copy belongs to the `Menu` value. A menu that is cloned, or kept and shown again later
at the same place, still holds the copy it took and lays that down: call `under_changed()`
when a kept menu is shown again. A menu made anew each time it opens (the usual way) starts
with none.

## Submenus

A submenu takes its copy when it is drawn, which is after its parent menus, so it frosts the
window's content and the parent as drawn: where a submenu stands over its parent (there was no
room beside it), the parent's rows show through it blurred, like the rest.

Its copy depends on what its parents draw, so before each submenu is drawn the cascade reads
what the menus under it have just drawn where the submenu's blur would read it (the submenu's
rectangle and three radii round it, inside each parent's rectangle), hashes those pixels with
each parent's count of copies, and drops the submenu's copy when the hash is not the one it
was taken at. It is the drawn pixels that are compared and not a list of the parent's
properties, so nothing a parent draws is left out: its lit row, scroll, words, ticks, icons,
separators, a filter field's text and caret, a folder picker's rows, a look or palette
change, a row that fades. A frame on which only the submenu's highlight moves takes no copy
anywhere; it costs the hash of that strip of the parent (tens of microseconds).

Two limits. While a whole cascade enters (`draw_in_presence`, `draw_animated` below 1) its
menus are drawn a few px off their places on every frame, so an open submenu takes a copy on
each of those frames and once more at rest. And under a clip that leaves out part of what
would be read (an application repainting by damage), the frame there may be the frame
before's, so the comparison is skipped and the copy kept until a draw with the whole of it
inside the clip.

## The joined tab

`Menu::draw_join_under(p, pal, tab)` and `Menu::draw_join_over(p, pal, tab)` are
`menu::join_under` and `join_over` for a menu that may be frosted. `draw_join_under` takes the
copy under the menu and the tab together before it draws the tab's shadow, and
`draw_join_over` fills the tab, the opened seam, the squared corner and the curve from that
copy, so tab and menu are one frosted surface. For an opaque menu they are the free functions,
pixel for pixel. A caller that uses the free functions with a frosted menu gets an opaque tab.

## The text on it

A tint lets the content's colours through, so the text's contrast would depend on what lies
under the menu. Two things hold it.

**The tint is measured from the content.** When a menu takes its blurred copy
(`Painter::blur_behind_fit`), it measures the copy's pixels before the tint: the worst of every
pixel in the menu's rectangle, kept as two short lists of colours (the darkest and the lightest
the content can be, bounded cell by cell, so nothing between two cells is missed; the lists
stay under a few hundred colours after a blur). It then takes the lightest tint, from the
glass's least (`tint`, 0.40 by default) up to the floor, at which every protected ink keeps its
contrast over the worst pixel, against both ends as `Glass::fill_range` does for any content:
`text` 4.5 to 1 (`menu::TEXT_CONTRAST`), `muted` and the shortcut ink 3 to 1
(`menu::HINT_CONTRAST`), and `text` 4.5 to 1 on the lit row (`hover` at 0.62 over the fill).
The search works in the copy's own arithmetic, rounding included, so the floor holds for every
pixel under text, and tests read it back from the composed frame over random content and
palettes. A palette that cannot reach the floor gets tint 1.

The tint changes only when the copy is retaken (the menu opened or moved, the scale, the
palette or `under_changed`), never on a frame that reuses it; a submenu measures its own copy,
with its parent as drawn in it. `Menu::glass_tint()` says what was taken. The least is 0.40
because the pictures (`target/specimen/menu-frosted-adaptive*.png`, from
`frosted_adaptive_sheet`) show the content still reading as content there and the text at 9 to
14 to 1 over a file list; lower, the menu stops looking like a menu over busy content.

**The floor for any content.** `Glass::least_tint(pal)` is the strength at which the inks hold
over white and over black, the most a measured tint is ever raised to, and the tint of a glass
held with `Glass::any_content()` (the behaviour before the tint measured: the menu looks the same
over everything and reads as almost opaque over ordinary content). 0.69 on `LIGHT`, 0.81 on
`DARK` (0.72 and 0.82 before: the old search gave itself two steps more). `Glass::tint_on(pal)`
is that floor or the glass's own tint when higher.

**The shortcut texts get an ink of their own.** An opaque menu writes them in `faint`, which
no reasonable tint holds (1.7 to 1.8 over the worst content at the tints above). On glass an
enabled row's shortcut is written in `Glass::held_ink(pal, pal.faint)`: `faint` moved toward
`text`, a sixteenth at a time, until it keeps 3 to 1 over any content. The tint is not raised
for it. An opaque menu's pixels are unchanged, and a greyed row keeps `faint` everywhere.

| Palette | floor for any content | tint used with `any_content()` | fill over the worst content | `text` | `muted` | shortcut ink | `accent` | `faint` (greyed rows) |
|---|---|---|---|---|---|---|---|---|
| `LIGHT` | 0.69 | 0.69 | `#b5b5b5` | 8.4 | 3.3 | `#5d5d5d` 3.2 | 3.1 | 1.8 |
| `DARK` | 0.81 | 0.81 | `#535353` | 6.2 | 3.1 | `#a7a7a7` 3.2 | 4.3 | 1.7 |
| `LIGHT`, opaque menu | | | `#fcfcfc` | 16.8 | 6.5 | `faint` 3.6 | 6.2 | 3.6 |
| `DARK`, opaque menu | | | `#2c2c2c` | 11.2 | 5.5 | `faint` 3.1 | 7.8 | 3.1 |

The numbers are contrast ratios against the fill. What is held and what is not:

- `text` is at or above 4.5 whatever is under the menu, on the fill and on the lit row; tests
  check both pixel by pixel over white and over black.
- `muted` and the shortcut ink are held to 3, not to 4.5. The opaque menu has `muted` at 5.5
  to 6.5, so over content far from the page colour they read worse than there.
- The tick's `accent`, icons drawn in their own colours and the greyed rows' `faint` are not
  held at all.
- A palette whose inks do not reach the floor on its own `popup` gets tint 1, the opaque
  fill. That makes it no more readable than its opaque menu is; it only adds nothing.

The first two rows are the any-content floor; the default glass measures and is lighter wherever
the content allows. Tints measured on the sheet (light, dark): file list 0.40, 0.40; saturated
blocks 0.68, 0.81; mixed page 0.40, 0.75 (scale 1; 0.67 and 0.81 at 1.5). A stricter
application sets a higher `tint` or `any_content()`.

Cost of the measuring, 320 x 700 at radius 16, release: 0.0 to 0.3 ms on top of the copy's
1.9 ms (scale 1) and 4.0 ms (1.5); frames that reuse the copy do none of it.

The lit row is the palette's `hover` at 0.62 over the frosted fill, whatever the tint, so it
reads as part of the glass; over the worst content `text` on it is 7.8 (dark) and 11.3
(light). A glass of tint 1 is therefore the opaque menu pixel for pixel only while no row is
lit.

## The blur (`gfx::Blurred`)

- `Painter::blur_behind(r, radius, tint, strength) -> Blurred` reads the frame under `r`,
  blurs it and mixes it with the tint. The frame is not changed.
- `Painter::blurred(&b, r, corner)` lays it down with rounded corners, inside the clip;
  `blurred_frame(&b, r, corner, stroke)` is `frame` with the copy for the fill, pixel for pixel
  the same shape. `blur_in_place` is both steps for a surface drawn once.
- `Blurred::serves(&p, r, radius, tint, strength)` says whether a kept copy can stand in for a
  new one.

Three box blurs across and three down, their widths chosen so that their variances add up to
the Gaussian's (Kovesi's choice), on 12-bit values so that a slow gradient is not banded; the
last step rounds with a 4 x 4 ordered weave, which never changes a value that is already a
whole byte. A wide blur (a deviation of 5 device px or more) is worked out on a frame shrunk
to a half, and from 12 px to a quarter, and enlarged again: against a Gaussian worked out
directly the result is within 9 levels of 255 on a picture of hard edges at every width
tested (1.5 to 30). The radius is multiplied by the scale. Beyond the frame's edge the edge's
pixels are repeated, so a menu at the window's side does not darken there.

Alpha: a pixel whose alpha byte is 255 or the chrome's mark (254) is opaque as drawn. Any
other alpha is a premultiplied, see-through pixel (a fill laid over frosted chrome, the
terminal view's translucent cells): it is blurred premultiplied, colour and alpha together,
and what it leaves see-through shows the tint, since the desktop that would show there is
not known. The copy is always opaque, so the rows are drawn on it by the ordinary calls.

## Cost

Measured in release on the developer's Windows PC, on the calling thread (the UI thread in an
application), each test run alone with `--test-threads 1`; the middle of 200 runs, the least
within 6 % of it.

The copy alone, `cargo test --release -p mdshared-ui blurred_cost -- --ignored --nocapture`:
a 320 x 700 menu's rectangle with the 8 px kept round it, over a 1280 x 800 frame of hard
edges.

| Scale | Radius | Taking the copy (capture, blur, tint) | Laying it down, with the line | `Painter::frame`, the opaque card |
|---|---|---|---|---|
| 1 | 8 | 2.5 ms | 0.12 ms | 0.20 ms |
| 1 | 16 | 1.9 ms | 0.12 ms | 0.20 ms |
| 1 | 32 | 2.1 ms | 0.12 ms | 0.20 ms |
| 1.5 | 8 | 3.6 ms | 0.32 ms | 0.45 ms |
| 1.5 | 16 | 4.0 ms | 0.32 ms | 0.45 ms |
| 1.5 | 32 | 4.6 ms | 0.32 ms | 0.45 ms |

A whole menu, `cargo test --release -p mdshared-ui frosted_menu_cost -- --ignored
--nocapture`: 21 rows with shortcut texts, 320 x 682, `Glass::DEFAULT`, over busy content,
the labels already shaped.

| Scale | Menu | The draw that opens it | Each later draw (the lit row moves) |
|---|---|---|---|
| 1 | opaque | 1.7 ms | 1.7 ms |
| 1 | frosted | 3.2 ms | 1.6 ms |
| 1.5 | opaque | 3.9 ms | 3.8 ms |
| 1.5 | frosted | 7.6 ms | 3.6 ms |

So frosting adds about 1.5 ms at scale 1 and 3.7 ms at scale 1.5 to the one draw that opens
the menu, and to each draw after an `under_changed`; every other frame costs what an opaque
menu costs, a little less (the copy is laid down in one pass where `frame` fills the card
twice). The radius hardly matters, because a wide blur is worked out on a smaller frame.
Nothing is added to a frame with no menu open, and so nothing to an application's first
frame: no copy exists until a frosted menu is drawn, a menu that is not frosted holds none
and runs none of this, and a closed menu's copy goes with the menu.

## Verified

- Tests: `gfx/blurred_tests.rs` (the blur against a directly computed Gaussian, the scale,
  the edges, alpha, nonsense, laying down against `rbox` and `frame` pixel for pixel) and
  `menu_glass_tests.rs` (a glass of tint 1 with no row lit is the opaque menu pixel for pixel;
  high contrast; one copy for many frames; `under_changed`; palette, glass, scale and place;
  entrances, `Unfold` included; submenus; the joined tab; contrast, by arithmetic and by
  pixels) and `menu_glass_more_tests.rs` (a submenu's copy after a parent's icon, glass or
  filter text changed, over three levels and after an entrance; inks on either side of the
  fill; the shortcut ink and the lit row by pixels).
- Every existing sheet of the crate (603 PNGs written by the 118 `sheet` and `specimen`
  tests at the base commit, default features) is byte for byte what it was before the change.
- Sheet: `cargo test --release -p mdshared-ui frosted_menus_sheet -- --ignored` writes
  `target/specimen/menu-frosted.png` and `menu-frosted-150.png`. Looked at by the agent that
  wrote it; not seen by a person.
- Run on Windows only. Not run on Linux or macOS; nothing in it is platform code.
- Not done: a frosted card for other popups (flyouts, the palette, tooltips, dialogs, the
  title-row search, which share `menu::draw_card` and stay opaque); noise over the tint. A
  caller that draws a cascade's levels itself, menu by menu, gets none of the cascade's
  watching of the parents and calls `under_changed()` on the submenu. The sticky headings of a
  grouped list are filled from the copy; the filter header of a menu was not looked at
  frosted.
