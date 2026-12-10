# The menu bar's joined mode (`MenuStrip::joined`)

With `MenuStrip::joined(true)` the open title of a [`menu_strip`](menu-strip.md) and its menu
are drawn as one shape hanging from the bar: the title is a tab in the menu's fill, the menu's
line runs round the tab's top and sides and is opened between the two, both cast one shadow,
and a small curve carries the tab's side into the top of a wider menu. It is what
`menu::join_under` and `menu::join_over` draw; mdplay and Sprawl's preview called them by hand
round `draw_menus`, and the strip now does the steps itself. Off by default: a strip that does
not ask draws what it always drew.

## Using it

```rust
let mut strip = MenuStrip::new(menus).with_menu_look(look).joined(true);
// drawing, unchanged:
strip.layout(p, bar);
menu_strip::draw_bar(p, &pal, &strip);
// ... the rest of the window ...
menu_strip::draw_menus(p, &pal, &mut strip, area);
```

`set_joined(on)` changes it on a strip that exists, `is_joined()` reads it, and
`tab_rect(index)` is the tab: the title's fill carried down to the bar's foot.

## What is drawn, and in which order

`draw_bar` draws every title but the one whose menu is open. `draw_menus` then:

1. places the cascade, and asks whether the root menu joins the tab (`menu::joins`: flush
   under it and across it);
2. draws the tab's shadow (`Menu::draw_join_under`), before the menu, so tab and menu cast
   one shadow; a frosted menu takes its blurred copy under tab and menu together first;
3. draws the root menu, clipped to `area` as before;
4. draws the tab over the menu's top line (`Menu::draw_join_over`): the fill, the opened seam,
   the squared corner under a tab at the menu's edge, the curve;
5. draws the title's text on the tab in the palette's `text`, with its access key underlined
   when the underlines show (Alt held, the keyboard in the bar, or `set_access_always`);
6. draws the submenus, over all of that. A submenu that had no room beside its menu stands
   over it and may reach up over the tab: it covers the tab, and a frosted one blurs the
   finished tab.

Call `draw_bar` and `draw_menus` with the strip in the same state, one after the other in a
frame. An event passed to the strip between the two (a key that opens another menu) leaves
one title drawn twice or not at all for that frame.

The tab, its shadow and its text are drawn in the bar and are not cut by `area`. Give
`draw_menus` an area that starts at the bar's top or above it (the whole window, or the
window from the bar down, as Sprawl does): a menu is placed a few px inside its area, so with
an area that starts at the bar's foot the menu hangs 4 px under the bar and does not join.

A menu that cannot hang flush under its title is not joined: one that opened above the bar
because there was no room below, one pushed sideways off its title or down from the bar by its
area, and one whose title is cut off by the bar's right edge. `draw_menus` then draws the title on its `hover` fill, exactly as
an unjoined strip's `draw_bar` does, and the menu apart.

The tab follows the open menu along the bar, by the pointer or by Left and Right, with no
state of its own: it is drawn from `open()` on each frame.

Under high contrast the tab keeps the menu's colours (`popup`, `popup_line`, `text`), where
an unjoined strip fills the open title with `accent`: `set_high_contrast`'s "the lit title in
accent" holds for a title that is lit and not open, and for the unjoined fallback.

An application that draws the bar and the menus with two palettes (Sprawl does: the window's
for the bar, one with another `hover` for the menus) gets the tab and its text in the palette
it gives `draw_menus`, as its hand-written join did. The unjoined title, in the rare frame
where the menu cannot join, is drawn by `draw_menus` too and so takes its `hover` from that
palette, not from the bar's.

One thing differs from the hand-written version in Sprawl's preview: there `draw_bar` had
already drawn the open title on its rounded `hover` fill, which the tab then covered, and the
fill's corners (4 px) showed outside the tab's rounder ones (8 px). The strip does not draw
that fill under a tab.

## Frosted

A menu look with `glass` ([frosted menus](menu-frosted.md)) frosts the tab with the menu: one
blurred copy is taken under both before either shadow is drawn, and the tab, the seam, the
corner and the curve are filled from it. `MenuStrip::under_changed()` tells the open menus
that the content under them was drawn anew.

## Code moved

`draw_bar` and `draw_menus` moved from `menu_strip.rs` (1,010 lines) into
`menu_strip_draw.rs`, re-exported from `menu_strip` under the same names, with the joined
drawing beside them.

## Verified

- Tests, `menu_strip_joined_tests.rs`: off is the old drawing pixel for pixel; a joined strip
  with nothing open is an unjoined one pixel for pixel; a joined strip with a menu open is
  the hand-written four steps pixel for pixel (three looks, two palettes, scale 1 and 1.5,
  opened by the pointer and by Alt+O with the underline); unjoined when the menu opens above
  or the title is cut off, pixel for pixel an unjoined strip; the tab follows the pointer and
  the keys; the area that leaves the bar out; high contrast; the frosted tab (one copy, no
  seam, `under_changed`). The existing tests of `menu_strip`, `menu_join` and `menu` pass
  unchanged, and every existing sheet is byte for byte what it was.
- Sheet: `cargo test --release -p mdshared-ui menu_strip_joined_sheet -- --ignored` writes
  `target/specimen/menu-strip-joined.png` and `menu-strip-joined-150.png` (opaque left,
  frosted right, light over dark, Options opened by Alt+O with its Map submenu). Looked at by
  the agent that wrote it; not seen by a person.
- The example `menu_strip` has both as ticks under Options and as `--joined` and `--frosted`;
  it was run in the background on Windows for a few seconds (it starts, draws and closes).
  Nobody clicked through it.
- Run on Windows only.
- Not done: a tab for a menu that opens above the bar; an entrance animation (the strip does
  not animate its menus; an application that draws `cascade_mut()` itself with
  `draw_animated` calls `Menu::draw_join_under` and `draw_join_over` round it).
