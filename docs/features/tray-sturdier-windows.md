# A sturdier tray on Windows (`tray`, 2026-11-29, `fix/tray-robust`)

A review of mdplay's tray icon found five weak places in `tray`'s Windows backend. All of the
changes are additive: `Tray::new` and the other existing calls behave as before, and the
`Event` enum is unchanged (mdplay matches it exhaustively, so a new variant would break it).

- **Panics stop at the system's edge.** The application's `wake` is called from the tray's
  thread, inside the window's procedure, where a panic unwinding into Win32 aborts the process.
  The wake is now called under `catch_unwind` (in the shared `Inbox`, so Linux's bus threads
  get it too): that one wake is lost, the event stays queued for the next `Tray::events`, and
  the tray keeps running. The window procedure itself is guarded as well: a message whose
  handling panicked gets the system's default answer, and a panic while the window is being
  taken down still deletes the icon (with data that reads no state and takes no lock) and
  destroys the window, so dropping a `Tray` never waits forever. The tray's popup menu is held
  by a guard that destroys it on every way out, a panic's unwinding included.
  Under `panic = "abort"` nothing can be caught.
- **Elevated programs hear Explorer restart.** The window lets `TaskbarCreated` through the
  message filter (`ChangeWindowMessageFilterEx(.., MSGFLT_ALLOW, ..)`); before, a program run as
  administrator lost its icon for good when Explorer restarted.
- **Putting the icon back.** After `TaskbarCreated` the tray tries `NIM_ADD`, and when the shell
  refuses that (the broadcast can come while the icon still exists) `NIM_MODIFY`, and asks for
  the version 4 messages again after either. Before, a
  refused add was ignored and the tray thought itself gone, so later changes and the final
  delete were skipped. When both fail, the icon is lost: `Tray::is_shown()` turns false and
  `wake` is called. The next tooltip or icon the application sets, or the next restart of
  Explorer, tries again, and `is_shown()` turns true (with a wake) when it works. A method was
  chosen over an event because `Event` is not `#[non_exhaustive]` and applications match it.
- **A bounded wait.** `Tray::new` still waits for the shell without a limit (documented now);
  `Tray::new_within(identity, icon, wake, timeout)` waits at most `timeout` and answers
  `TimedOut` past it. The answer is handed over under a lock, so either the caller takes the
  window or the thread learns nobody did: it then stops waking the application and posts its
  own quit, which deletes the icon. This is not a full clean-up: if the shell never answers,
  the thread and its hidden window stay blocked until the process ends (a loop retrying during
  a hang leaves one per try), and a late add just before the process ends can leave an icon on
  the taskbar until the pointer passes over it. On Linux the bus calls keep their own
  five-second limit.
- **An icon from a handle** (Windows): `Tray::from_hicon(identity, hicon, wake, timeout:
  Option<Duration>)` and `Tray::set_hicon(hicon)`. The tray copies the handle with `CopyIcon`
  before returning, so the caller keeps its own and may destroy it at once; a null handle is
  `InvalidInput`.

What mdplay can drop: its conversion of foobar2000's icon to RGBA for the tray (give the
`HICON` to `from_hicon`); the risk of freezing foobar2000's main thread on a hung Explorer (use
`new_within`); and treating "the `Tray` exists" as "the icon is up" (read `is_shown()` after a
wake, and offer the window another way, or drop the tray, when it is false).

**Run and not run.** Windows, Rust 1.99.1: `cargo fmt --check`; clippy with warnings as errors
for the workspace, for `mdshared-ui` with `recycle,media-session,notify,a11y,host,term` and with
`host`; the Linux and macOS type-checks of `mdshared-ui` from Windows (stub `pkg-config` for
Linux; nothing linked or run); the `tray` tests (19, release), which cover the add-or-modify
decision, the lost-icon report and its wakes, a panicking wake and a panicking procedure body,
the timed hand-over (in time, too late with the answer given back, zero time, a thread that
ends), a muted inbox that never wakes, the menu guard under a panic, the bare delete data, and
the icon copy. Not run: a real tray icon (no test makes one), a real Explorer restart,
an elevated process, a hung Explorer, the `tray` example, and mdplay against this branch.
