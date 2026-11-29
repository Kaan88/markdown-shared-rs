# Review minors the owner decided: close order, REP, local links, export images, engine limits (R3: 36, 38, 45, 51, 52)

Five of the full review's minor items (2026-11-27) that change what an application sees. The
owner decided to fix them, on one principle: a document does not reach outside its folder or
the user's machine without saying so, and shipped builds carry no test hooks. Each item was
one commit; each section says what changed, what an application that relied on the old
behaviour sees now, and what was run.

## 36. ConPTY: the program is terminated before the console is closed (`mdshared-pty`)

**Before.** Dropping a `Pty` on Windows closed the pseudo-console on the caller's thread and
then terminated the program. `ClosePseudoConsole` only sends `CTRL_CLOSE_EVENT` to what is
attached, and Microsoft's page for it says (Remarks): "Starting Windows 11 24H2 (build 26100)
ClosePseudoConsole will return immediately to avoid accidental deadlocks. Earlier versions will
wait indefinitely for the pseudoconsole to exit." A program that sits out the close event
(measured earlier: `cmd.exe` in `pause` for more than 30 seconds) could so hang the drop, on
the application's thread, on any Windows before 24H2.

**After.** `Inner::close` calls `TerminateProcess` first. The waiting thread, which already
closed the console when a program ended by itself, wakes on that end and closes the console
on its own thread; that close is what ends the output pipe and whatever else is still attached
(a grandchild that shares the console gets the close event and is ended, as before). The drop
itself makes no `ClosePseudoConsole` call while the program runs; only if terminating fails
and the program is still alive is the console closed on the caller's thread, so the program
is still asked to end. The order follows the same page's warning: "don't call
ClosePseudoConsole on the same thread that you're reading the output pipe from"; the reading
thread keeps draining until the pipe breaks.

**Who sees a change.** No signature changed. A program dropped while running no longer gets a
`CTRL_CLOSE_EVENT` before it is ended: it is terminated with code 1 (its children on the same
console still get the event). On Windows 11 24H2 and later the old order gave it no time to act
on the event either (the terminate followed at once), so nothing that ran there changes. Before
24H2 a drop no longer waits for the program. Nobody can read the exit code after a drop, so
none is lost.

**Run.** On Windows 11 (build 26300): `cargo test --release -p mdshared-pty`, 18 tests and the
doctest, with a new one,
`dropping_the_terminal_returns_at_once_and_ends_a_child_that_shares_the_console`: PowerShell
starts `cmd.exe /c pause` on the same console and prints its id; the drop returns in under 5
seconds and both processes are gone. **Not run:** Windows before 11 24H2, where the hang
was; this machine's `ClosePseudoConsole` returns at once in either order, so the test proves the
drop is prompt and complete here, not that the old order hung.
