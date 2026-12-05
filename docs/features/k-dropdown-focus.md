# K-dropdown-focus

A fresh Tab or Shift+Tab closes an open dropdown and moves from its button to the next or
previous Tab stop in the containing form. A fresh plain Escape closes it and returns focus to
the button. Both preserve the committed choice, including a placeholder with no selection.
When the list is closed, fresh Tab and Escape go to the form. Modified chords outside plain
Escape and Tab with optional Shift follow the existing key handling.

## Routing the keys

Pass the original event's repeat bit to [`Dropdown::key_with_repeat`] and handle its
`FocusKeyOutcome` before the form's Tab and Escape handlers. Apply `after` once using
`FocusAfter::apply`. Give the dropdown that handled the dismissal first refusal on its
repeats, even after focus moves. Held arrows and first-letter search still navigate,
and held activation follows the existing host rules.

For non-host input, call `Dropdown::reset_key_repeat` on the pending dropdown **before
dispatching every fresh key**, including keys another control will take. Also clear it
on window focus loss or when the button gains focus in a later event. Keep the repeat
state set by a dismissal while applying that same dismissal's focus instruction.
The one-focus-move policy is the default pending mdmail's confirmation.

[`Dropdown::key_with_repeat`]: ../../crates/mdshared-ui/src/dropdown_focus.rs

With the `host` feature, call `Dropdown::observe_key_event` on the pending dropdown
before dispatching keys, including when an editor or popup will consume the event.
Then route to the topmost open list, the dropdown with a pending dismissal repeat,
and the focused control in that order. Stop on a taken outcome. The hosted
`Dropdown::input_event_with_focus` also observes any key it receives and clears stale
repeats if focus returns to the button between calls. A dismissal returns `Redraw`, a
swallowed repeat returns `Taken`, and an explicit choice uses the usual
`Chosen(index)` contract. Fields take pointer focus on press. Broadcast `Focus(false)`
and `PressLost` from the innermost scope out. On resize, supply the new field rectangle
and place the list before the next hit.

Use `list_scope = None` when the button keeps logical focus while the list is open. Tab
can still start from the button's position when it is declared without a Tab stop.
For a list with its own scope, open it with
`flyout::open_scope_returning(focus, list, button, first)` and keep declaring the button in
the containing form. If the button disappears or loses its Tab stop, closing the list
focuses the surviving stop in the direction of travel. Escape uses the usual returning
scope fallback. If a nested popup covers the list scope, or the supplied scope belongs
to another button, the host adapter leaves the list open and the event unused. Window
focus loss and capture loss still cancel a held press. The form owns the scope for
programmatic closes. With non-host routing, the form routes input to the topmost scope and
also unwinds the list scope after ordinary commit, outside dismissal and window deactivation.

## Verification

All four review regressions reproduced against the original PR commit. With the fixes,
all 23 focused dropdown tests passed. All 13 Windows CI commands passed on Rust 1.99.1,
including the two-second host smoke run and both Windows example test targets.
The workspace suite passed 5,010 tests with 128 ignored. The combined UI feature run
passed 478 tests and the host-only run passed 297. Both ran all 13 dropdown host routing
tests. The catalogue and unsafe checks passed under Git Bash.

Linux, macOS and live mdmail integration were outside the local run.
