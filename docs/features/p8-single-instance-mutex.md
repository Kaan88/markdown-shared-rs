# One instance per session with no socket (`mdshared_app::single_mutex`, P8, Windows)
`mdshared_app::single` keeps one instance through a loopback TCP port, which Purge, an
uninstaller that runs elevated, must not open. `single_mutex` does it with kernel objects only,
which go away with the last process that holds them however it ended. The first instance creates
the mutex `Local\mdshared-single.<app id>.mutex` and keeps the `Guard`; it writes its process id,
and later its main window, into a 16-byte named file mapping beside it (the record). A second
launch finds the mutex there, reads the record, finds the window, hands it its command line in a
`WM_COPYDATA` and brings it forward. `Local\` keeps each session (console, Remote Desktop, fast
user switching) to its own instance.

API: `acquire(app_id) -> Instance::{First(Guard), Running(Running)}`; `Guard::publish_window(hwnd)`
(0 takes it back) and `held()`; `Running::pid()`, `window()` (the published window while it is
still one of that process, else the first visible, unowned, non-tool top-level window of the
process) and `wait_window(timeout)` (waits for the published one only, every 20 ms, and looks
through the process once at the deadline; `None` at once if the instance went);
`bring_forward(hwnd)` (`AllowSetForegroundWindow`, `ShowWindowAsync(SW_RESTORE)`,
`SetForegroundWindow`); `send(app_id, hwnd, &args)` with a 2 s limit (`SEND_TIMEOUT`); the unsafe
`received(app_id, msg, lparam)` for the window procedure; `windows_of(pid)`, `main_window_of(pid)`;
`MAX_BYTES` (1 MiB). The module is compiled on Windows only.

What an application does with it is in the module doc, "When nothing is handed over": when
`wait_window` gives `None` or `send` gives false, call `acquire` again (the instance may have
gone) and otherwise tell the user in a window of its own, or run anyway; never exit without a
word. `send` false after its 2 s does not mean the message was lost (Windows still delivers a sent
message to a thread that was busy), so a launch sends once: a retry can hand the same command line
over twice. No application uses the module yet, and a winit window does not receive the message
until its procedure is replaced (roadmap P8b), so for a winit application `send` gives false
today.

Not prevented, only not made worse: a process of the same user that creates the mutex or the
record first (a squatter). A first instance that finds the record's name taken tries again every
5 ms for 100 ms, since an honest mapping can be open for a moment (the instance before it closes
its mutex before its mapping; a second launch reading the record holds it open); a name still
taken after that is left alone, so the instance runs with no record, and a later launch learns
that the application runs and gets no process id and no window.

Run on Windows: `cargo test --release -p mdshared-app` with the module's 16 tests: two guards in
one process, the record, a record name held open for a moment (and the retry failing it when the
patience is zero, tried by hand) and one held by a squatter, the waits (gated by channels with
time limits, not sleeps), hidden windows of the test's own and one that counts as visible but is
layered, off screen and without a taskbar button, a `WM_COPYDATA` to the test's window, and a
second process (the test program started again) that finds the first, its window, and hands it
its arguments. Not verified: a real window brought forward by a launch from Explorer (it needs a
person at the desktop; the tests bring nothing forward), a winit window receiving the message
(P8b), an elevated first instance with a plain second launch, and `send` timing out against a
hung window. Not seen by a person.
