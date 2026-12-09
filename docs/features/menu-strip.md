# A menu bar inside the window (`menu_strip`)

`mdshared-ui`'s `menu_strip` is the classic menu bar under a window's title row: File,
Options, Help, each dropping a menu. It was written for Sprawl, a Windows disk-space viewer
that keeps its bar when it moves to the toolkit; the target was the "Options menu" state of
that port's mock-up. `menu_bar` is something else, the Mac's system bar, which is why this
module is called a strip.

## How it is built

A `MenuStrip<T>` holds the titles, each a `TopMenu` (a title and the nodes of a
`submenu::Cascade`), and three things of its own: which title the pointer is on, which title
has the keyboard, and whether Alt is half-pressed. When a title opens, the strip makes a
`Cascade` from that title's nodes, anchored to the title, and drops it when the menu closes.
So everything inside a menu is the cascade's and is drawn by `menu`: rows, ticks, radio dots,
shortcut texts, separators, greyed rows, submenus with their hover delay and aim test, access
keys, scrolling, high contrast. The strip never draws a row.

The split of the keys follows what `Cascade` already answers. The strip passes a key to the
open cascade first; `submenu::Outcome::Ignored` for Left or Right means "not mine" (Left in the
root menu, Right on a row without a submenu), and the strip opens the neighbour's menu.
`Outcome::Close` (Escape in the root) closes the menu and leaves its title lit. The cascade is
made with `keys_cancel_wait(true)`, so Escape and Left right after the pointer moved off a
submenu's row close that submenu only.

One addition outside the module: `Cascade::set_anchor`, `pub(crate)`, moves the rectangle an
open cascade hangs from, so the open menu follows its title when the bar's rectangle changes.
It also forgets the anchor an open folder picker kept (`anchor_space`), so a picker submenu
follows its row too; a picker otherwise keeps its first anchor until the placement area or the
scale changes. No existing caller calls `set_anchor`. Nothing else in `menu` or `submenu`
changed.

## Using it

```rust
let mut strip = MenuStrip::new(vec![
    TopMenu::new("&File", vec![Item::new(Cmd::Open, "&Open...").hint("Ctrl+O").into()]),
    TopMenu::new("&Options", options_nodes),
    TopMenu::new("&Help", help_nodes),
]);

// events (a host application)
Event::PointerMove { x, y } => redraw_if(strip.route_pointer(x, y, cx.now()).changed),
Event::PointerLeave => redraw_if(strip.pointer_left()),
Event::Press { x, y, button: Button::Left, .. } => act(strip.press(x, y)),
Event::Modifiers(mods) => act(strip.modifiers(mods)),      // how it hears of Alt
Event::Key(k) => if let Some(name) = k.name { act(strip.key(&name, k.mods)) },
Event::Focus(false) => redraw_if(strip.close()),            // Alt+Tab eats Alt's release
Event::Wake(now) => redraw_if(strip.tick(now)),
// after each: if let Some(due) = strip.deadline() { cx.wake_at(due) }

// drawing
strip.layout(p, Rect::new(0.0, title_h, w, menu_strip::HEIGHT));
menu_strip::draw_bar(p, &pal, &strip);
// ... the rest of the window ...
menu_strip::draw_menus(p, &pal, &mut strip, window);        // last, over everything
```

`act` matches the `Outcome`: `Chosen(id)` runs the command; `Left` and `Outside` mean the strip
went idle and the keyboard goes back to what had it; `Changed` asks for a redraw; `Ignored`
means the event was not the strip's and the application handles it as it would with no bar.
While `strip.is_active()` the application gives it every key and draws no caret elsewhere.
While a menu is open the strip is a popup: nothing under it is lit, and the press that
dismisses it is kept from what is under it (or passed on; the application decides).

Ticks are the application's: it changes its own state on `Chosen` and gives the menu again with
`set_menu(index, TopMenu::new(...))`. A multi-check row (`Item::multi_check`) turns over inside
the open menu and keeps it open; the strip then stays active after `Chosen`.

The example `menu_strip` (feature `host`) is a whole application of this shape.

## Decisions

- **Alt comes in as modifiers, not as a key.** `modifiers(Mods)` takes every change of the
  modifiers, which both winit (`ModifiersChanged`) and the host (`Event::Modifiers`) give. Alt
  going down alone arms the bar; any key or press, or Control or Shift joining it, disarms it;
  Alt coming up while armed lights the first title. So AltGr (Control+Alt on Windows) and
  Alt+Shift (the layout switch) light nothing, and Alt+Tab lights nothing once the application
  calls `close` on losing the keyboard.
- **Turning Alt off** is `set_alt_keys(false)` (on by default), which both `modifiers` and
  `key` honour: Alt let go lights nothing and Alt+letter opens no title (with the keyboard in
  the bar the letter is read as typed alone). Only not calling `modifiers` is not enough, since
  `key` sees Alt in the key's own modifiers.
- **Modified letters.** Control (Command on a Mac, and the Mac's Control) or AltGr with a
  letter never chooses an item, opens a submenu or opens a title: in an open menu or on a lit
  title the strip swallows it (`Outcome::Nothing`) before the cascade sees it, because
  `Cascade::key` reads no modifiers and would take Ctrl+W as W. Shift with a letter is the
  letter (an access key matches either case, as on Windows). Alt with a letter in an open menu
  is that menu's access key first, then another title's.
- **The pointer leaving the window** drops a submenu open or close that still waits for its
  delay (`Cascade::cancel_wait`); the open menus stay as they are.
- **`draw_menus` clips to `area`.** `Menu::draw_in` paints a menu's card and shadow before it
  clips to the menu's body, and does not clip to `area` at all, so a shadow could cross an area
  smaller than the window. `draw_menus` pushes a clip of `area` (inside the painter's own) and
  restores it after, so `area` both places and bounds the menus; with the whole window, the
  usual case, nothing is cut. A non-finite or empty `area` is not clipped to. `Cascade::draw_in`
  is unchanged for its other callers.
- **The underlines** show while Alt is held and from the first key the strip takes until it
  goes idle; a menu opened by the pointer has none until a key is pressed in it.
  `set_access_always(true)` keeps them on, for Windows' "Underline access keys" setting, which
  the application reads. Never on a Mac, as in `menu`.
- **The titles' rectangles are kept from `layout`**, as a menu keeps its placement, because a
  title's width needs the painter to measure its text and the pointer events have none. Widths
  are rounded up to whole px, so with a bar, inset and gap on whole px the menu's left side is
  exactly its title's. A fractional bar origin, inset or gap puts the titles between pixels,
  while a menu is placed on whole px; the two may then differ by under a pixel. Left so.
- **A title's hit area is the bar's whole height**; its fill is 28 px in a bar of 40.
- **A menu hangs from the bar's lower edge**, its left side at the title fill's left.
- **Colours are the palette's**: `hover` behind the hovered, lit and open title, `text` for the
  titles. The bar has no background of its own.
- **Inside Windows' own handling:** winit 0.30.13 answers `WM_SYSKEYUP` itself for a window with
  no native menu, so letting Alt go does not start the system's menu loop. This was read in
  winit's source, not tried.

## Against the mock-up

The sheet draws the mock-up's `t1`, state `menu`, with the mock-up's colours given as two
palettes and `menu::Look` set to its 4 px paddings and soft shadow. What differs:

- The mock-up places the Options menu at x 60, 10 px left of its title's fill (the position is
  a hand-written number there). Here the menu's left side is the fill's, as Windows has it.
- The mock-up fixes the menus' widths (320 and 300 px). Here a menu is as wide as its rows
  need (about 263 and 283 px for the same items).
- A tick is drawn in the palette's `accent`; the mock-up draws it in the text colour.
- A separator runs the menu's whole width in the border's colour; the mock-up's stops at the
  padding and is fainter.
- The palette has one `hover`. The mock-up's hover is a wash, so it comes out lighter over the
  window's ground (the bar) than over a menu. The sheet passes one palette to `draw_bar` and
  another to `draw_menus`; an application with one palette gets one of the two tones in both
  places.
- The shadow is the toolkit's soft shadow, weaker on the light palette than the mock-up's.
- The arrow of a row that opens a submenu is the toolkit's 12 px glyph, not a 16 px icon.

All but the first are `menu`'s drawing, which this work did not change.

## Not here

A disabled or hidden title; titles that wrap or overflow when the window is narrow (they are
cut off at the bar's edge); choosing by press, drag and release; the menu's entrance animation
(`cascade_mut()` can be drawn with `Cascade::draw_animated` by the application); the
accessibility nodes of the titles (the open menu's are `a11y::cascade` over `cascade()`); a
least width for a menu under its title. Underlines under a letter with combining marks and the
dotted `İ` as an access key behave as in `menu`, whose shared code this module did not change.

## Tests

`menu_strip_tests.rs` (layout and keys, with the shared menus and helpers),
`menu_strip_pointer_tests.rs` (the pointer and the rest of the model) and
`menu_strip_draw_tests.rs` (pixels, the mock-up and the sheet): 68 tests and one sheet. The
review fixes added: Control, AltGr and the Mac's Control with a matching letter in an open menu
and its submenu, on a lit title and idle; Shift+letter; `set_alt_keys`; duplicate and missing
title access keys; a menu whose rows are all disabled; the pointer leaving with a submenu open
or close waiting; moving to another title with a submenu open; a press outside a cascade three
deep; a folder picker that follows the bar; `draw_menus` clipping to `area`. Before that: the layout against a plain sum and a plain
search; Alt, AltGr, Alt+Shift, F10 and Shift+F10; every key of the module's list, in the bar,
in a menu and in a submenu; the pointer following along the bar, presses on titles, items,
greyed items and outside; the submenu delay on `ManualClock`; a multi-check row; replacing a
menu; an empty menu and an empty strip; NaN points and rectangles; 30,000 pseudo-random keys,
modifier changes, moves, presses, ticks and re-layouts from a fixed seed, with the strip's
invariants checked after each. By pixels: no fill at rest, the hover fill behind the hovered,
lit and open title at scale 1 and 1.5 on both palettes, the accent under high contrast, the
underline as one device row under each marked letter and nothing else, clipping at the bar's
edge, and the open menu equal pixel for pixel to a `Cascade` made by hand. The mock-up's scene
is asserted on both palettes at both scales: the open title's fill, the menu's place, the lit
row, the submenu level with its row, the rows' geometry, no label cut, the shortcut texts
ending in one column, the ticks on the mock-up's rows and no others, the arrows.

The sheet: `cargo test -p mdshared-ui menu_strip_sheet -- --ignored` writes
`target/specimen/menu-strip.png` and `menu-strip-150.png`: the scene as the pointer opens it
(left) and as the keyboard does (right, with the underlines and a greyed row), light over dark.

**Run and not run, on the final head** (Windows 11, `cargo +1.99.1`): `cargo fmt --all
--check`; Clippy on the workspace, on `mdshared-ui` with
`recycle,media-session,notify,a11y,host,term` and with `host`; `cargo test --release -p
mdshared-ui` (3,643 passed), the same with all six features (4,266 passed) and with `host`
filtered to `host::` (384 passed); `check-catalogue.sh` and `check-unsafe.sh`. All passed.
Each fix's test was seen to fail with that fix taken out. Not run on the final head: the
workspace-wide test run (it includes registry-writing and network tests on this machine), the
preview server's Clippy and tests, the no-defaults `mdshared-app` Clippy, the example,
`check-app-docs.sh`, Linux and macOS (CI only; the underline test is skipped on macOS, which
draws none). An earlier head ran all ten AGENTS.md commands; the only failure was
`mdshared-md-render`'s `fixtures_match_the_goldens`, which fails the same way on `main` on this
machine. Not tried by a person: the keyboard in a real window, Alt above all; whether Windows'
own Alt handling stays out of the way was read in winit's source and not tried. Not seen by a
person.
