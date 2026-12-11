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
frame's size or scale changes, or when the glass or one of the palette colours used in the
contrast fit changes.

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

The menu measures the blurred copy before tinting it and chooses a tint between the requested
minimum and the tint for any content. Each pixel is bounded by the blur cells it draws from,
including rounding. The fit uses the adverse bound for each ink. Enabled labels, shortcuts,
secondary text and headings target 4.5:1. Muted icons and arrows and accent marks target
3:1. An enabled danger row keeps these goals using the same error ink as the solid menu.
The goals apply on plain rows, lit rows and during the highlight fade.

Each ink's goal is capped at its contrast against the opaque `popup`. With black text,
`popup = #505050` and a white highlight, the solid fill gives about 2.60:1. Over white
content the menu accepts the requested tint of 0.40. Over black it needs full tint to reach
the capped goal. Custom hover colours can be blended at less than the usual 0.62 when they
would reduce an ink's contrast even at full tint. The selection gets two contrasting
strokes when the highlight's rounded blend at the row's centre differs from the blurred
fill there by less than 1.10:1. The strokes stay inside the row. A one-device-pixel row
gets whichever of black and white contrasts more. In a folder picker the mark follows the
keyboard selection, and the pointer still uses its weaker hover fill. A current row keeps
one fitted fill as the pointer or keyboard highlight moves on or off it. Selecting a current
row always draws the mark because its fill and accent bar are already visible.

Enabled shortcut and secondary text can move from `faint` and `muted` toward `text` in
sixteenths. A fallback keeps the original role's capped contrast, even when the ink changes.
An enabled shortcut pill is fitted against its own opaque fill, keeping at least the solid
pill's contrast. Disabled text and caller-supplied inks keep their colours.

`Glass::least_tint(pal)` fits the standard inks against white and black using the same rounding
as a real capture. `Glass::tint_on(pal)` also respects the glass's requested minimum. A menu
with enabled danger rows includes their ink when it calculates its any-content tint. The menu
uses that tint for `Glass::any_content()` or when measuring would visit more than **262,144 blur
cells**. The cap is on the cells that contribute to the copy, including cells used to
interpolate its edges. It bounds measurement scratch space at 1.5 MiB for those cells, plus
the small colour tables and index lists. The blur and final pixel copy still run.

A 3840 × 2160 full-window capture at the default radius uses 962 × 542 contributing cells
(521,404), so it uses the any-content tint. With no downsampling the same capture has
8,294,400 cells. At the default radius, a square 2040 × 2040 device-pixel capture fits
exactly at the limit. A 2044 × 2044 capture exceeds it.

The tint is picked only when a copy is taken. `Menu::glass_tint()` reports that value.
`frosted_adaptive_sheet` writes the comparisons to `target/specimen/menu-frosted-adaptive*.png`.
The stock any-content tints are 0.711 for `LIGHT` and 0.8125 for `DARK`. At scale 1, the
measured tints (light, dark) are (0.40, 0.40) for the file list, (0.70, 0.81) for saturated
blocks, and (0.42, 0.75) for the mixed page.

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

Over a composition layer's slot (a window with `Config::layers`, feature `layers`, whose
painters are layered: [j1-layers-core.md](j1-layers-core.md)) the frame holds the slot's
ground colour, not the layer's content: the web page or swap chain is shown by the system's
compositor and is in no pixel the painter can read. So a layered painter takes every pixel
as the colour it shows in the frame, whatever its alpha byte; over open ground that is the
ground the application gave `place_layer`, with whatever the toolkit drew over it. **The
limit: a frosted menu over a slot shows the ground blurred and tinted, not the page, and is
opaque there; the page never shows through it.** Pass the page's own background as the
ground (which `place_layer` asks for anyway) and a menu over a page that is mostly its
background looks right; over a busy page it is a tinted flat colour. Before this rule a black
ground (0, 0, 0 at alpha 0) was read as see-through and showed the tint alone (236, 236, 240
for a light popup tint at 0.3, where the ground's blur gives 71, 71, 72), a translucent
overlay over a dark ground was read partly see-through, and every other ground was opaque.
Laid down over a slot, the copy raises each pixel's alpha by what it covers, as `rbox` does:
255 inside, the curve's coverage on its corners and a joined tab's edges (before, the
corners' colour was blended and their alpha left at 0, a glow the front surface cannot show).
A painter that is not layered, and so every window without layers, writes every byte it
wrote before (`gfx/layered_tests.rs`: `blurred`, `blurred_frame` and `blur_in_place` driven
over a slot, frozen against `8daf1b28`, and a test of the blur over open ground).

## Cost

These measurements are from the initial implementation in release on the developer's Windows
PC. Each test ran on the calling thread (the UI thread in an application) with
`--test-threads 1`, and the numbers are the middle of 200 runs.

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
  `menu_glass_tests.rs` (a glass of tint 1 with plain labels matches the unlit opaque menu
  pixel for pixel; high contrast; one copy for many frames; `under_changed`; palette, glass, scale and place;
  entrances, `Unfold` included; submenus; the joined tab; contrast, by arithmetic and by
  pixels) and `menu_glass_more_tests.rs` (a submenu's copy after a parent's icon, glass or
  filter text changed, over three levels and after an entrance; inks on either side of the
  fill; the shortcut ink and the lit row by pixels).
- Round-two regressions on Windows cover plain and lit rows in both stock palettes over
  black and white, capped contrast on a custom palette, and the any-content fallback above
  the cell limit. All three fail at `d380ec9a` with the regression tests added.
- The round-two sheet run compared 619 PNGs against `d380ec9a`. Of these, 613 were
  byte-identical. The six changes were the two frosted menu sheets, two adaptive tint sheets,
  and the frosted halves of the two joined strip sheets. The opaque halves had zero changed
  pixels. The two sheets with hard-coded desktop paths were skipped.
- Every existing sheet of the crate (603 PNGs written by the 118 `sheet` and `specimen`
  tests at the base commit, default features) is byte for byte what it was before the change.
- Sheet: `cargo test --release -p mdshared-ui frosted_menus_sheet -- --ignored` writes
  `target/specimen/menu-frosted.png` and `menu-frosted-150.png`. Looked at by the agent that
  wrote it; not seen by a person.
- Round four checked the selection mark against a nonzero blend that rounds to the same
  colour, a mark in short and narrow rows at both scales, and a folder picker with separate
  pointer and keyboard rows. Each regression test failed with the previous behaviour.
- Round four ran 123 headless sheet and specimen tests on Windows. Against `d0857afa`,
  653 of 661 PNGs were byte-identical. The two adaptive tint sheets, two row sheets and two
  joined strip sheets changed only at frosted selection marks. The two menu sheets also
  changed where a submenu blurs its marked parent. Glass-off and high-contrast comparison
  panels were pixel-identical. The round-four sheets were compared by pixels and have not
  been seen by a person.
- Round five checked Down onto an already-current frosted row with the stock light palette
  at full tint. The regression failed at both scales before the fix. All 673 merge specimens
  were byte-identical. In the two new before-and-after sheets, the fix changed 436 pixels at
  scale 1 and 654 at scale 1.5, all in the selected row's two strokes.
- Run on Windows only. Not run on Linux or macOS; nothing in it is platform code.
- Not done: a frosted card for other popups (flyouts, the palette, tooltips, dialogs, the
  title-row search, which share `menu::draw_card` and stay opaque); noise over the tint. A
  caller that draws a cascade's levels itself, menu by menu, gets none of the cascade's
  watching of the parents and calls `under_changed()` on the submenu. The sticky headings of a
  grouped list are filled from the copy; the filter header of a menu was not looked at
  frosted.
