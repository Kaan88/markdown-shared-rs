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

## 38. REP is bounded by the grid, with xterm's screen and cursor (`mdshared-term`)

**Before.** `CSI Ps b` (REP, repeat the last printed character) printed the character `Ps`
times. The parser caps a parameter at 65,535, so 9 bytes of output cost 65,535 prints; every
other counted sequence is bounded by the grid.

**What xterm does.** xterm's `ctlseqs` says only "Repeat the preceding graphic character Ps
times (REP)", and its `charproc.c` (`case CASE_REP:`, checked on the snapshot of 2026-10-11)
loops `while (count-- > 0) dotext(...)`: no cap at the screen size. So xterm's screen after
REP is exactly the screen after the character written out `Ps` times.

**After.** `Screen::repeats` (crate-private) gives how many prints are made: all of them up to
`cols * (rows + 2)`, and beyond that only the remainder modulo one row's worth of characters
(`cols / width`). Once that many have been printed, every row the writing reaches has been
written over and each further row's worth gives the same screen, the same cursor and pending
wrap, and one more line full of the character in the scrollback. So the visible screen and
the cursor are exactly xterm's, the work is at most `cols * (rows + 3)` prints, and the
scrollback gets fewer copies of a line full of the character, never more. The plain cap the
review suggested (`cols * rows`) would have left the cursor in a different column from xterm's.

**Who sees a change.** No API changed. A program that sends a REP longer than the screen holds
leaves the same screen and cursor as before; the scrollback holds at most `rows + 2` new lines
full of the repeated character where it held up to 65,535 / `cols` (796 for `ab` and REP 65,535
on 80 by 24), and the line numbers after it count on from fewer lines.

**Run.** `cargo test --release -p mdshared-term` (56 tests and the doctest), with two new ones:
3,000 pseudo-random set-ups (sizes up to 9 by 6, a scroll region, autowrap off, insert mode,
origin mode, a narrow or a wide character, counts 1 to 400) where the screen after REP is
compared line by line, cell by cell, with the character written out, as are the cursor, the
scrollback less lines full of the character, and the screen after more text; and 65,535 on 80
by 24 against the same, with the scrollback bounded. Not compared against a running xterm.
