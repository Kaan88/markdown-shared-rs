# The pointer under an open popup (`popup`)

The bug applications kept hitting: a context menu opens over a list, the pointer moves over a
menu row, and the list row under the menu lights up as well. `Menu::pointer` and
`Cascade::pointer` answer only "did the highlight change", so nothing told the application that
the point was the menu's. Every application had to remember to ask `contains` first.

## The rule

While a popup is open, give it pointer events first; when it says `over`, don't pass the event
on; and clear the hover of what's underneath when the popup opens. A release whose press the
popup took is not passed on either.

```rust
// opening, on a right press
self.menu = Some(Menu::new(items, x, y, false));
self.hover_row = None;

// a move
let out = match &mut self.menu {
    Some(menu) => menu.route_pointer(x, y), // a Cascade: route_pointer(x, y, now)
    None => PointerOutcome::default(),
};
let row = out.underneath(rows.row_at(view, x, y));
if out.changed || row != self.hover_row {
    redraw();
}
self.hover_row = row;

// a press, while the menu is open
if let Some(menu) = &mut self.menu {
    match menu.click(x, y) {
        submenu::Outcome::Chosen(id) => { self.menu = None; act(id); }
        submenu::Outcome::Outside => self.menu = None, // the press goes no further
        _ => {}
    }
    return;
}
```

## API added (all additive)

- `popup::PointerOutcome { over: bool, changed: bool }`, `#[non_exhaustive]`, `#[must_use]`,
  `Default` (a closed popup: neither), `underneath(Option<K>) -> Option<K>`.
- `Menu::route_pointer(x, y) -> PointerOutcome`
- `Menu::click(x, y) -> submenu::Outcome<T>` (a menu had no press method)
- `Menu::route_wheel(x, y, dy) -> PointerOutcome`
- `Cascade::route_pointer(x, y, now) -> PointerOutcome`
- `Cascade::route_wheel(x, y, dy) -> PointerOutcome`
- `Dropdown::route_pointer(x, y) -> PointerOutcome`, `route_wheel(x, y, dy) -> PointerOutcome`
- `Flyout::route_pointer(x, y) -> PointerOutcome`
- `colour_picker::Picker::route_pointer_with_confirmation(&layout, x, y) -> PointerOutcome`

No existing method changed what it does or returns.

## Design notes

- **What is "over".** A menu: its rectangle as last placed, padding, separators and disabled
  rows included. A cascade: any open menu, and the strip between a menu and its submenu over the
  height they share (2 px in the rounded look), so what is under that strip does not flash as
  the pointer crosses it. The shadow round a popup is not part of it. A popup not yet placed,
  closed, or asked about a point that is not a number is over nothing.
- **The gap and a press.** `over` is true in the strip, but `Cascade::contains` and `click` are
  unchanged: a click there is still `Outside`. The highlight and the submenu delay in the strip
  are `pointer`'s, as before.
- **The press that dismisses.** `Cascade::click` has always said `Outside` and left the rest to
  the application. Windows keeps that press from what is under the menu, and so do the
  toolkit's own menus (`FieldInput`, `Dropdown`, the command palette). The documentation now
  recommends the same for `Menu` and `Cascade`. A flyout keeps its own rule (`Outside` may go
  on, `Anchor` must not).
- **Outside the popup.** `over: false` leaves the event to the application. Windows lights
  nothing underneath anywhere while a menu is open; an application that wants that passes no
  hover at all until the menu closes.
- **The colour popup** is also `over` while a drag or a button press that began on it is held.

## The popups, one by one

| Popup | Before | Now |
|---|---|---|
| `menu::Menu` | `pointer -> bool`, no press or wheel method | `route_pointer`, `click`, `route_wheel` |
| `submenu::Cascade` | `pointer -> bool`, `wheel -> bool`, `click -> Outcome` | `route_pointer`, `route_wheel`; `click` already said `Outside` |
| `controls::menu_button`'s menu | a `Menu` of the caller's | covered by `Menu` |
| `dropdown::Dropdown` | `pointer`, `wheel -> bool`; `press -> Outcome` | `route_pointer`, `route_wheel`; `press` already took the dismissing press |
| `flyout::Flyout` | `pointer_down -> Outcome`, no move method | `route_pointer` |
| `colour_picker` popup | `pointer_with_confirmation -> bool`; `press_with_confirmation` | `route_pointer_with_confirmation` |
| `textfield::FieldInput`'s edit menu | already `FieldOutcome::taken` | unchanged |
| `rename::Rename`'s field menu | already `Outcome::taken` | unchanged |
| `palette::Palette` | modal: nothing reaches the page | unchanged |
| settings dialogs, the plan screen | modal screens that take their own events | unchanged |

There is no multi-line `textarea` module yet (ROADMAP K9), so it has no edit menu to change.

## The example

`examples/rename.rs` has a context menu on its rows (Rename, Duplicate), a row hover, and the
routing above.

## What was run

On Windows with Rust 1.99.1: the headless tests of the outcomes (`popup::tests`: inside,
outside, the gap between a menu and its submenu, closed popups, points that are not numbers)
and the commands of AGENTS.md. The example was built, not run: running it opens a window, and
the host has no background mode on `main` yet. Not run: Linux, macOS. Not seen by a person:
nobody has moved a pointer over the example's menu, and no application uses the new methods
yet.
