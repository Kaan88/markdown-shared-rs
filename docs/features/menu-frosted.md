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
- `tint`: how much of the fill is the palette's `popup`, 0 to 1. `DEFAULT` is 0.72. It is a
  least, see "The text on it".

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

## Submenus

A submenu takes its copy when it is drawn, which is after its parent menus, so it frosts the
window's content and the parent as drawn: where a submenu stands over its parent (there was no
room beside it), the parent's rows show through it blurred, like the rest. Its copy depends on
what the parent draws, so the cascade drops it when the parent's drawing changes (its place,
its lit row, its scroll, its rows' words and ticks: a hash, chained from the root) and when
the parent is about to take a new copy itself. A frame on which only the submenu's highlight moves takes no copy anywhere.

## The joined tab

`Menu::draw_join_under(p, pal, tab)` and `Menu::draw_join_over(p, pal, tab)` are
`menu::join_under` and `join_over` for a menu that may be frosted. `draw_join_under` takes the
copy under the menu and the tab together before it draws the tab's shadow, and
`draw_join_over` fills the tab, the opened seam, the squared corner and the curve from that
copy, so tab and menu are one frosted surface. For an opaque menu they are the free functions,
pixel for pixel. A caller that uses the free functions with a frosted menu gets an opaque tab.

## The text on it

A tint lets the content's colours through, so the text's contrast would depend on what lies
under the menu. The tint asked for is therefore a least. On each palette it is raised to
`Glass::least_tint(pal)`: the strength at which the palette's `text` keeps 4.5 to 1
(`menu::TEXT_CONTRAST`, the rule of `cover::contrast`) and its `muted` (shortcut texts, icons)
3 to 1 (`menu::HINT_CONTRAST`) over the worst content there can be, white under a dark menu
and black under a light one. `Glass::tint_on(pal)` is the strength used.

| Palette | least tint | tint used with `DEFAULT` | fill over the worst content | `text` | `muted` | `accent` | `faint` |
|---|---|---|---|---|---|---|---|
| `LIGHT` | 0.70 | 0.72 | `#b5b5b5` | 8.4 | 3.3 | 3.1 | 1.8 |
| `DARK` | 0.82 | 0.82 | `#535353` | 6.2 | 3.1 | 4.3 | 1.7 |
| `LIGHT`, opaque menu | | | `#fcfcfc` | 16.8 | 6.5 | 6.2 | 3.6 |
| `DARK`, opaque menu | | | `#2c2c2c` | 11.2 | 5.5 | 7.8 | 3.1 |

The numbers are contrast ratios against the fill. So `text` is at or above 4.5 whatever is
under the menu, which a test checks pixel by pixel (white under a dark frosted menu, black
under a light one). `muted`, which the opaque menu has at 5.5 to 6.5, is held to 3 only, and
the tick's `accent` and the greyed rows' `faint` are not held at all: over content that is
far from the palette's page colour, shortcut texts and ticks read worse than on an opaque
menu. Over ordinary content, which is near the page colour, every number is close to the
opaque menu's. A stricter application sets a higher `tint`.

The lit row is the palette's `hover` at 0.62 over the frosted fill, so it reads as part of the
glass; over the worst content `text` on it is 7.0 (dark) and 11.3 (light) at tint 0.72.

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
  `menu_glass_tests.rs` (a glass of tint 1 is the opaque menu pixel for pixel; high contrast;
  one copy for many frames; `under_changed`; palette, glass, scale and place; entrances;
  submenus; the joined tab; contrast, by arithmetic and by pixels).
- Every existing sheet of the crate (603 PNGs written by the 118 `sheet` and `specimen`
  tests at the base commit, default features) is byte for byte what it was before the change.
- Sheet: `cargo test --release -p mdshared-ui frosted_menus_sheet -- --ignored` writes
  `target/specimen/menu-frosted.png` and `menu-frosted-150.png`. Looked at by the agent that
  wrote it; not seen by a person.
- Run on Windows only. Not run on Linux or macOS; nothing in it is platform code.
- Not done: a frosted card for other popups (flyouts, the palette, tooltips, dialogs, the
  title-row search, which share `menu::draw_card` and stay opaque); noise over the tint. A
  caller that draws a cascade's levels itself with `Menu::draw_in_animated` (the fading lit
  row) gets a submenu copy taken while its parent's highlight is mid-fade, not taken again
  when the fade ends; `Cascade`'s own draws do not fade rows. The sticky headings of a
  grouped list are filled from the copy; the filter header of a menu was not looked at
  frosted.
