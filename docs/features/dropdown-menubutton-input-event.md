# One call routes a drop-down's or a menu button's events (`Dropdown::input_event`, `MenuButton::input_event`)

**Why.** mdmail asked for "a routing helper for Dropdown and MenuButton, like
`FramedField::input_event`: keys, presses, open state, focus hand-back, ring and a11y node in one
call". An application wired each control by hand: `Dropdown::{press, release, pointer, wheel,
key, cancel, close, is_open, open_menu, set_field}` or the menu button's `key`, `hit`,
`menu_under` and the menu's own pointer, wheel and keys, then drew the ring and built the
accessibility node itself.

**What it does.** With feature `host`, both controls take a host `Event` and answer with one
type, `dropdown::InputOutcome<T>` (`#[non_exhaustive]`; the `T` is the chosen index of a
drop-down and the chosen item's id of a menu button):

| Outcome | Meaning |
|---|---|
| `Unused` | not the control's: pass the event on |
| `Taken` | taken, nothing drawn changed |
| `Redraw` | taken, draw again (opened, closed, highlight moved, press began or ended) |
| `Focus` | a press landed on the control: give it the keyboard (and draw again) |
| `Chosen(t)` | an option or item was chosen, the list closed; the keyboard stays on the control |

`taken()`, `redraw()` and `chosen()` read it. The call asks the window for a redraw itself when
the outcome (or a dropped hold on an event it did not take) needs one.

- **Dropdown**: `d.input_event(cx, field, focused, &event)`. Left press on the field is `Focus`,
  the release on it opens. In the open list a press and release on one row chooses it (`Chosen`
  only when the choice differs; the same option again is a `Redraw`). A press anywhere else
  closes the list with no change and is taken, so it neither reaches what is under it nor
  reopens the list. The wheel scrolls the open list wherever the pointer is, because the event
  has no position. Keys are `Dropdown::key`'s (closed keys change the choice without opening
  and come back `Chosen`); a held Enter, Space or F4 does not repeat. `Focus(false)` closes the
  list and drops a press; `PressLost` drops a press and leaves the list open; both are not
  taken but ask for the redraw. While the list is open, `MenuKey`, `Text` and `Preedit` are taken (`Taken`) so an editor
  underneath cannot open a second menu or receive IME text; with it closed they are `Unused`.
- **MenuButton**: `b.input_event(cx, r, &mut menu, || build_menu(), focused, &event)`. The
  caller still owns the `Option<Menu<T>>`; the helper builds it with the closure when the button
  opens it (placed under the button by `menu_under`) and sets it to `None` to close. Pointer,
  wheel and press-outside as above; keys while open: Up and Down (round), Home, End, Enter and
  Space choose, Escape and Tab close, every other key is taken. A multi-check item keeps the
  menu open and is still reported once per choice. `MenuButton` gained two private fields for
  the press under way; its `PartialEq` still compares the label and the kind only.
- **Ring**: not new. `dropdown::draw_dropdown` and `draw_dropdown_animated` draw
  `focus::draw_ring` when `Look::focused`; `menu_button::draw` does when `button::Look::focused`.
  Tests compare both with a ring drawn by hand.
- **Accessibility node**: not new. `a11y::combo_box(label, author, field, d.selected_label(),
  d.is_open())` and `a11y::menu_button(label, author, r, menu.is_some(), disabled)`.
- **Timer**: none. The menu has no delay and no deadline, so there is no `timer_fired`.

**Wiring.**

```text
Event::PressLost { .. } | Event::Focus(false) | Event::PointerMove { .. } | Event::Press { .. }
| Event::Release { .. } | Event::Wheel { .. } | Event::Key(_) => {
    match self.sort.input_event(cx, FIELD, self.focus == Focus::Sort, &event) {
        InputOutcome::Chosen(i) => self.apply(self.sort.value(i)),
        InputOutcome::Focus => self.focus = Focus::Sort,
        o if o.taken() => return,
        _ => {}
    }
}
```

**Not changed.** Every existing function; no signature, public field or variant of an
existing type. `MenuButton`'s two new fields are private.

**Checked.** Unit tests of the routing (through the same `route` the window call uses, on
synthetic events): clicks, choosing, Escape, keys closed and open, Alt+Down, press outside,
`Focus(false)`, `PressLost`, the wheel, a held key, a pseudo-random run, nonsense numbers, the
ring against `focus::draw_ring` in both palettes, the accessibility node's expanded state. Run
on Windows; not run on Linux or macOS. `input_event` itself (the part that asks the window to
redraw) is not driven by a test, as `FramedField::input_event`'s is not. Not seen by a person
and not tried in a window.
