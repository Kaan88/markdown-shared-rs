# K-dropdown-focus

A fresh Tab or Shift+Tab closes an open dropdown and moves from its button to the next or
previous Tab stop in the containing form. A fresh plain Escape closes it and returns focus to
the button. Both preserve the committed choice, including a placeholder with no selection.
When the list is closed, fresh Tab and Escape go to the form. Modified chords outside plain
Escape and Tab with optional Shift follow the existing key handling.

## Routing the keys

Pass the original event's repeat bit to [`Dropdown::key_with_repeat`] and handle its
`FocusKeyOutcome` before the form's Tab and Escape handlers. `outcome` reports the usual
`dropdown::Outcome`. Apply `after` once using `FocusAfter::apply`. Give the dropdown that
handled the dismissal first refusal on repeats of that key, even after focus moved. A held
dismissal key is consumed until the next fresh key or window focus loss. For non-host input,
call `Dropdown::reset_key_repeat` on window focus loss or a fresh key without a name. The
one-focus-move policy is the default pending mdmail's confirmation. Held arrows and
first-letter search still navigate, and held activation follows the existing host rules.

[`Dropdown::key_with_repeat`]: ../../crates/mdshared-ui/src/dropdown_focus.rs

With the `host` feature, `Dropdown::input_event_with_focus` applies the focus instruction and
requests redraw as needed. Route events to the topmost open list first, then offer key events
to the dropdown that just dismissed its list, then route to the focused control. Stop on a
taken outcome. A dismissal returns `Redraw`, a swallowed repeat returns `Taken`, and an
explicit choice uses the usual `Chosen(index)` contract. Fields take pointer focus on press.
If a different control takes a fresh key before the dropdown sees it, clear that dropdown's
repeat state with `reset_key_repeat`. Continue broadcasting `Focus(false)` and `PressLost`. On resize,
supply the new field rectangle and place the list before the next hit.

Use `list_scope = None` when the button keeps logical focus while the list is open. For a
list with its own scope, open it with `flyout::open_scope_returning(focus, list, button, first)`
and keep declaring the button in the containing form. The helper closes the exact topmost
returning scope for that button. If the button disappears or loses its Tab stop, focus stays
on the fallback selected when the list scope closes. The form owns the scope for programmatic
closes, and any nested popup above the list must be closed by its owner first. With non-host
routing, the form also unwinds the scope after ordinary commit, outside dismissal and window
deactivation.

## Verification

All 13 Windows CI commands passed with Rust 1.99.1, including the host's two-second
window smoke run and the `text_sheet` and `webview_child` example tests. The workspace
suite passed 5,008 tests, with 128 ignored. The combined UI feature run passed 473 tests
and the host-only run passed 292. Both ran all eight dropdown host routing tests.
The focused release run passed all 16 new tests. The catalogue and unsafe checks passed
under Git Bash.

Linux and macOS were outside the local run, including the Linux engine hook tests.
Live mdmail integration awaits a manual check.
