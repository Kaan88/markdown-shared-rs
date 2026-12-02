# A pseudo-terminal (`mdshared-pty`, 2026-11-26, `feat/terminal-pty-grid`, roadmap T2)

A new crate, because this is where the `unsafe` system calls for a terminal live and nothing
else should carry them. `Pty::spawn(&Command, cols, rows, wake)` starts a program with a
terminal of its own and returns at once; `take_output` gives the bytes it wrote (for
`mdshared_term::Screen::feed`), `write` queues bytes for it (keys, a paste, the screen's
replies), `resize` tells it the new size, `exit` says how it ended.

Decisions:

- **Three threads a terminal, one wake.** Read, write and wait each block in the system, so
  each has a thread; the caller's side never blocks. The wake is a plain closure, as in
  `mdshared_app::job`, and it is called once per batch: after a wake nothing more comes until
  the output was taken. A program that prints fast therefore costs one wake a frame, not one a
  read.
- **Output is held back at 4 MB** (`HIGH_WATER`). Untaken output stops the reading thread, the
  system's buffer fills, and the program waits. A flood costs a fixed amount of memory. Tested
  with about 9 MB printed while nothing was taken.
- **`exit` waits for the output.** It answers only when the program has ended, the output has
  ended and all of it was taken, so the last lines a program prints before it ends are never
  lost to a caller that closes the view on `exit`.
- **Windows: the console is closed when the program ends**, by the waiting thread. That is
  what ends the output pipe, and it ends anything else still attached to the console. The
  standard handles are passed as "none" on purpose: without that a caller whose own output is
  redirected (a test runner) hands its redirected handles to the program.
- **Dropping the `Pty` ends the program.** On Windows the program is terminated and then the
  waiting thread closes the console on whatever else is attached (closing alone was measured
  to leave `cmd.exe` in `pause` alive for more than 30 seconds; the order was the other way
  round until review item 36, see `r3-review-minors-36-38-45-51-52.md`). On Unix the program
  gets `SIGHUP`.
- **The command line is built here.** Arguments are quoted by the C runtime's rules; the
  program is looked for on the `PATH` the program will get (`.exe`, `.com`, `.cmd`, `.bat`,
  the last two only for a name without an extension) and started by its full path;
  a `.cmd` or `.bat` runs through the system folder's `cmd.exe /d /v:off /s /c`, and an
  argument, or a file path, with a quote, a percent sign or a line break is refused for it,
  since no quoting makes those safe for `cmd.exe` (the path, the interpreter, `/v:off` and the
  extensions since the review of 2026-12-02: `pty-batch-guard-2.md`).
  The extension is read as the system reads it, with the name's trailing spaces and dots
  taken off (`tool.cmd ` is `tool.cmd` to Windows, which starts it through `cmd.exe` all the
  same; read as it stood, its arguments got the C runtime's quoting and an `&` in one ran a
  command: review OH1, 2026-12-01).
- **Unix: the standard library starts the child** (it forks and executes safely from a program
  with threads); the only step added between the two is a new session with the slave as its
  controlling terminal. `TERM` is `xterm-256color` unless the command sets it. After the
  program ends, the output is called ended once the master has been quiet for 50 ms, or after
  1 s of reading at the latest (time held at `HIGH_WATER` does not count), even if a
  background child still holds the terminal open and writes. What such a child writes after
  that is read and thrown away: it is not shown, and it never blocks on a full terminal.
  (Review fixes R1, I16 and I17: the reading thread waits in `poll` on the master and a wake
  pipe, so the end never cuts off output held at `HIGH_WATER`, and a drop makes it let its
  copy of the master go, so the terminal hangs up also on a program that ignores `SIGHUP`.
  The terminal's ends and the pipe are close-on-exec: from the start on Linux
  (`posix_openpt`, `pipe2`), one call after they are made elsewhere, so a child started on
  another thread in that moment can still inherit them. The program is reaped only after
  signals to it are stopped, so `kill` cannot reach a process that took its id.)
- **Dependencies:** `windows-sys` 0.59 and `libc`, both in the lock already, for the calls
  themselves. `mdshared-term` is a dev-dependency only (the doc example and one test).

Run on Windows 11: `cargo test -p mdshared-pty` (17 tests and the doctest), which start real
`cmd.exe` processes: output and exit code, typed input, environment and folder, the size seen
by the program before and after a resize, kill, drop, the flood, a batch file with arguments,
a `Screen` on the other side; and `cargo clippy -p mdshared-pty --all-targets -- -D warnings`.

Not verified: **the Unix side was never run on a machine of ours.** It was compiled and linted
from Windows for `x86_64-unknown-linux-gnu`, `aarch64-apple-darwin` and `aarch64-linux-android`
(roadmap T8). Since R1 it has five tests of its own (`on_unix` in `tests.rs`: output and exit
code, all output after an end at `HIGH_WATER`, a background child that keeps writing, a drop
that ends a program ignoring `SIGHUP`, kill), written for CI's Linux and macOS runners:
compiled, not run until the branch has been through CI.
Windows before 11 was not tried (ConPTY needs Windows 10 1809; before 11 24H2 closing the
console waits for the console to finish, untested; since review item 36 no close is made on
the caller's thread while the program runs). No
full-screen program (an editor, a pager) was driven through it by the tests, and nothing has
been seen in a window: that needs the grid drawing (roadmap T1) and an application.
