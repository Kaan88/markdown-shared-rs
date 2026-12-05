# K-dropdown-focus

A fresh Tab or Shift+Tab closes the active dropdown list and moves from its button to the next
or previous Tab stop in the containing form. A fresh plain Escape closes it and returns focus
to the button. Both preserve the committed choice, including a placeholder with no selection.
When the list is closed, fresh Tab and Escape go to the form. Modified chords outside plain
Escape and Tab with optional Shift follow the existing key handling.

## Routing the keys

For model input, pass the original event's repeat bit to [`Dropdown::key_with_focus`] before
the form's Tab and Escape handlers. This entry point checks the list scope and applies the
focus instruction in the same call. When the list has no scope of its own, the form can use
`Dropdown::key_with_repeat` and apply its `FocusKeyOutcome::after` with `FocusAfter::apply`.
Callers can read both fields of the non-exhaustive `FocusKeyOutcome` returned by the helper.

Before dispatching **every fresh key**, call `Dropdown::reset_key_repeat` on each dropdown
whose `has_pending_dismissal()` returns true, including when another control will take that key.
For model routing, the form also clears latches on window focus loss or when the button
gains focus in a later event. Keep the latch set by a dismissal while applying that same
event's focus instruction. Give any remaining dismissal repeats first refusal before
ordinary form traversal. Held arrows and first-letter search still navigate, and held
activation follows the existing host rules. The one-focus-move policy is the default
pending mdmail's confirmation.

[`Dropdown::key_with_focus`]: ../../crates/mdshared-ui/src/dropdown_focus.rs

With the `host` feature, call `Dropdown::observe_key_event` on each dropdown whose
`has_pending_dismissal()` returns true before dispatching keys, including when an editor or
popup will consume the event. Route to the topmost open list, any dropdown with a pending
dismissal repeat, and the focused control in that order. Stop on a taken outcome. The hosted
`Dropdown::input_event_with_focus` clears latches automatically on fresh keys it receives
or when focus returns to the button between calls. A dismissal returns `Redraw`, a
swallowed repeat returns `Taken`, and an explicit choice uses the usual
`Chosen(index)` contract. Fields take pointer focus on press. Broadcast `Focus(false)`
and `PressLost` from the innermost scope out. On resize, supply the new field rectangle
and place the list before the next hit.

Use `list_scope = None` when the list has no focus scope of its own. Tab can start from a
button declared without a Tab stop. If the button is gone, Tab starts at the first stop
and Shift+Tab starts at the last. For a list with its own scope, open it with
`flyout::open_scope_returning(focus, list, button, first)` and keep declaring the button in
the containing form. If the button disappears or loses its Tab stop, closing the list
chooses the fallback in the direction of travel. Escape uses the usual returning
scope fallback.

Both scope-aware routes let input reach the list while its returning scope is waiting to
be pushed, including when the form pushes it on the next frame. Route to a waiting list
only while the list's containing scope is active. If input dismisses the list first,
focus follows the unscoped rules. A successful `open_menu` clears the held dismissal
key and starts a new wait for the scope if it is missing.

Once the helper sees the list's scope, including underneath another scope, it closes
the list if that scope disappears. A scope on top with a wrong or missing return anchor
also closes the list. Both cases preserve the choice and focus and log a diagnostic in
debug builds. The model takes the triggering key with `Redraw`. Read `is_open()` after
a redraw to tell whether the list closed. The host returns `Redraw` when a healthy
open list would take the event. That includes presses of any button, wheel events,
left-button releases, keys, text, preedit and pointer motion that hits the list or
changes its hover. Other events, including non-left releases, resize and window close
requests, return `Unused` and still request a redraw.

Both routes latch the key that triggered an invalid-scope close and take its repeats
until the latch clears. The host distinguishes named keys and the Menu key. It groups
keys without a name for repeat suppression because the host event gives them no stable
key identity. A covered list stays open and lets the covering popup handle the event.
The form owns any remaining scope and unwinds scopes for programmatic closes.
In model routing, the form also unwinds the list scope after a pointer choice, outside
dismissal or window deactivation. In host routing, window focus loss and capture loss
still cancel a held press.

## Verification

The covered model Tab, wrong anchor, non-returning scope and missing scope regressions
all failed before the fix. All 28 focused dropdown tests passed afterward, including
traversal with a missing button and no list scope.

All 13 Windows CI commands passed with Rust 1.99.1, including the two-second host smoke
run and both Windows example test targets. The workspace passed 5,012 tests, with 128
ignored. The combined UI feature run passed 481 tests and the host-only run passed 300.
Both ran all 16 dropdown host routing tests. The wrong-anchor and non-returning-scope
debug tests both emitted the expected diagnostic. The catalogue and unsafe checks passed
under Git Bash.

The post-merge Windows regression run reproduced three failures on the original code.
Pointer motion closed a list waiting for its first scope, invalid-scope closure consumed
the pointer motion, and the event that revealed a previously seen scope had disappeared
was also consumed. All three passed after the fix, along with the existing dropdown
focus tests and the latch getter assertions. All 13 Windows CI commands passed on Rust
1.99.1, including 5,063 workspace release tests, 483 combined UI feature tests, 302
host-only tests, and the two-second host example. The catalogue and unsafe-list checks
passed under Git Bash.

The follow-up to #281 failed five tests on the original Windows code. The failures
covered keys escaping through the host route, an invalid-scope Escape returning
`Closed` on the model route, and reopening with scope tracking from the previous
menu. Removing the waiting-state allowance and removing the covered-scope tracking
assignment each failed its own test. All 35 focused tests passed after the fixes
and the removal of the temporary mutations. Both Windows check lists passed on Rust
1.99.1, including 5,085 workspace release tests, the standalone feature tests, and the
two-second host smoke run. The catalogue and unsafe-list scripts passed under Git Bash.

The follow-up to #285 failed six tests on the original Windows code. The tests
reproduced swallowed window and right-button events, along with repeats of the keys
that closed lists with invalid scopes. All 38 focused tests passed in debug and release
after the fix. All 13 Windows CI commands passed on Rust 1.99.1, including 5,093
workspace release tests and the two-second host smoke run. The catalogue and unsafe-list
scripts passed under Git Bash.

The review of #287 exposed seven failing assertions on Windows, including the
right-button press, wheel and pointer routing, repeats of the Menu key and of
the text-only key `é`, and a dismissal key that survived reopening. All 44
focused tests passed in debug and release. All 13 Windows CI commands passed
with Rust 1.99.1, including 5,094 workspace release tests and the host smoke run.
The catalogue and unsafe-list scripts passed under Git Bash.

Linux, macOS and live mdmail integration were outside the local run.
