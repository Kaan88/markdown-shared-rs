# The tray's window entered again while its menu is open (`tray`, 2026-11-29, `fix/tray-menu-reentry`)

A reviewer found an older soundness bug in `tray`'s Windows backend. The menu's
`TrackPopupMenuEx` runs a message loop of its own, and a call that waits on Explorer
(`Shell_NotifyIconW`) can be handed messages sent meanwhile, so the hidden window's procedure
can run again inside itself. The outer call held a `&mut State` the whole time, so a `CHANGED`
or `TaskbarCreated` arriving during the menu made a second `&mut` to the same state (undefined
behaviour), and a `QUIT` there (the application dropping its `Tray` with the menu open)
destroyed the window and freed the state under the outer call.

The fix keeps every path sound with one rule: the state is only ever borrowed shared. Its
changing parts (`added`, the icon handle) are `Cell`s, so a call entered again makes another
shared borrow. Each call that borrows the state holds a counted frame (`Reentry`), and the
state is never freed while any frame is alive. A `QUIT` now only marks the tray as going and,
when the menu is open, closes it with `EndMenu`; once the outermost call has returned, with no
borrow left, the procedure deletes the icon and destroys the window. A second right click from
inside the menu's own loop opens no second menu. A `WM_DESTROY` the tray did not ask for,
arriving from inside a call, leaks the state rather than freeing it under the outer call; the
tray never does this itself. The public API is unchanged. Dropping a `Tray` while its menu is
open now closes the menu instead of freeing the state under it.

**Run and not run.** Windows, Rust 1.99.1: `cargo fmt --check`; clippy with warnings as errors
for the workspace, for `mdshared-ui` with `recycle,media-session,notify,a11y,host,term` and with
`host`; the Linux type-check of `mdshared-ui` from Windows (stub `pkg-config`; nothing linked or
run); the `tray` tests (22, release). The new tests cover the deferral rules on their own:
a `QUIT` from inside a call waits until nobody is inside and is taken once; a `QUIT` during the
menu asks for it to be closed, and no second menu opens; a panic gives back its frame and the
menu. Not run: a real menu with a message arriving while it is open, a real tray icon, an
Explorer restart, the `tray` example, and mdplay against this branch.
