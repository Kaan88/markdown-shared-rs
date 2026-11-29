# Input before a field's first draw, and the blink of a field drawn without `Cx` (`FramedField::on_event`, 2026-11-29, `fix/field-early-keys-blink`)

Two things Barbican's sign-in dialog asked for.

## Keys before the first draw

The dialog opens with a field focused and the user types at once. The field keeps no layout:
keys, typed and committed text, paste and Escape never needed a draw. What did depend on one is
the application's: `on_event` takes the field's rectangle, an application learns it from the
layout its draw records, and with none it skips the field, so the key goes to nobody. The
contract, now written on `FramedField::on_event`, is to pass `Rect::default()` for a focused
field that has no rectangle yet. Pointer events then find nothing and come back `Unused`.

**Behaviour change.** With a rectangle that cannot be drawn, `on_event` and `on_timer` edited the
field but asked for no redraw at all (`damage_rect` is `None` for it), so a caret move or an edit
could stay unseen until something else drew. A change to such a field now asks for the whole
window. Nothing changes for a rectangle that can be drawn. No API was added or changed.

With the host's input method (`Cx::set_ime_focus`), an application that gave `None` because it
did not know the caret's place yet has to give the place after the first draw; until it does,
the input method is off for that field (plain typing still works).

## A blink without `Cx`

No new API: `anim::Animator` is an ordinary value and `TextField::blink_caret` already gives the
`caret_on` that `field::draw` takes, with the deadline from `Animator::end_frame`, the restart on
an edit or a caret move, and a steady caret when the system's blink time is `None` or motion is
reduced. It was not written down for a framed field. `controls::field`'s module doc now has the
steps and an example that runs as a doctest. A hosted application whose drawing code is not given
the `Cx` takes the `bool` in `App::draw` from `cx.anim()` and passes it down.

## Run and not run

Windows, Rust 1.99.1. New headless tests: typing, Backspace, committed text, paste (the test
fixture, not the desktop clipboard) and caret keys through the host route with no rectangle,
then the drawing compared pixel for pixel with the same text set directly; Escape and Enter;
pointer events left unused; and on a hand-moved clock, a framed field drawn with plain `draw`:
deadlines and phases, the restart after typing, Backspace, a caret key, a press and a clear,
and no deadline with blinking off, reduced motion, no focus or a selection. `on_event` itself
needs a window and has no headless test. Not run: typing into a dialog in a real window; Linux
and macOS (CI only). Not seen by a person.
