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

## 45. Drive-letter links are decoded like other local links; `file:` resolves against the document (`mdshared-md-core`)

**Before.** In `links::classify_link` and `classify_image`, a link starting with a drive
letter (`C:/x.md#h`, `C:\x%20y.md`, Windows only) was taken whole as a path: the fragment
stayed in the file name (`C:/x.md#h` named a file `x.md#h`) and `%20` was not decoded. A
relative `file:` URL (`file:notes.md`) gave the relative path `notes.md`, which whatever opened
it resolved against the process's working folder.

**After.** Every local form goes through one function, `local_path`: the fragment (and a
`?query`) is split off, the path percent-decoded, checked for a host as before, joined to the
document's folder and its `.` and `..` resolved. So `C:/x.md#h` opens `C:\x.md` at `h`;
`C:\x%20y.md` is `C:\x y.md`; `file:notes.md` is `<document folder>/notes.md`;
`file:///C:/x.md` is `C:\x.md` as before; on Windows `file:///x.md` (a root, no drive) takes
the document's drive. A drive with no root after it (`file:C:notes.md`, or `C%3Anotes.md`
decoded), which Windows resolves against that drive's working folder, is now ignored
(`Ignored` / `Unsupported`). UNC and device paths in any form are refused as before.

**Who sees a change.** No signature changed. An application that passes these results on to
open a file now gets:

- for a drive-letter link with `#`: the file without the fragment, plus the fragment to scroll
  to (a real file whose name contains `#` can no longer be named that way, as with relative
  links already);
- for a drive-letter link with `%xx`: the decoded name (a file whose name holds a literal `%20`
  needs `%2520`, as with relative links);
- for a relative `file:` link or image: an absolute path in the document's folder where it got
  a relative path; `mdshared-md-render`'s image loader already joined a relative `file:`
  path to its base, so pictures are unchanged there;
- for `file:C:x.md` and other drive-relative forms: `Ignored` where it got a path.

**Run.** On Windows 11: `cargo test --release -p mdshared-md-core` (all pass; four new tests
in `links.rs` for `C:/x.md#h`, `C:\x%20y.md`, `C:\a\..\b.md?raw=1#top`, `file:notes.md`,
`file:../a%20b.md#h`, `file:///C:/x.md#h`, `file:C:/x.md`, `file:///x.md`, drive-relative
forms, and seven UNC or device spellings including encoded ones), `cargo test --release -p
mdshared-md-render` (all pass, the goldens with the engine built), clippy for Windows and for
`x86_64-unknown-linux-gnu`. The Windows-only tests are `cfg(windows)`; the others were not run
on Linux or macOS here.

## 51. HTML export takes local images only from inside the document's folder (`mdshared-md-render`)

**Before.** `export_html` embedded any local image the document named (`../../x.png`, an
absolute path, a `file:` URL, a symbolic link inside the folder that points out of it), and
for a file over 4 MiB wrote its absolute `file://` address. A document received from someone
else, exported and sent back, could so carry a file of the reader's out.

**After.** New, additive:

```rust
pub enum LocalImages { InsideBaseDir /* default */, Anywhere }
pub fn export_html_with_images(doc: &Document, opts: &ExportOptions, local_images: LocalImages) -> String
```

`export_html(doc, opts)` is `export_html_with_images(doc, opts, LocalImages::InsideBaseDir)`.
Inside the base folder means: the image's real path (`std::fs::canonicalize`: symbolic links
and `..` resolved) starts with the real path of `ExportOptions::base_dir`, compared by whole
path components (a sibling `doc-other` is not inside `doc`). The real path is also what is
read, so what was checked is what goes into the file. With no base folder no local image is
taken. `ExportOptions` did not change (a new field would break applications that build it with
a literal), so the choice is a second function.

**An image outside is its alt text**, as a missing image already is, chosen over a link:
a `file://` link would still write the absolute path of the user's file (and their user name)
into a file that may be sent away, and it opens on this machine only anyway. Images inside the
folder over 4 MiB are still linked by their (now real) `file://` address, as before.

**Who sees a change.** An application that calls `export_html` (mdview's "Export as HTML" and
"Print") now gets the alt text, not the picture, for an image outside the document's folder or
reached through a link out of it, and no `file://` address for such an image. Images in the
folder and its subfolders are embedded as before. An application that wants the old behaviour
for documents it trusts calls `export_html_with_images(.., LocalImages::Anywhere)`. A hard link
inside the folder cannot be told from the file and counts as inside.

**Run.** On Windows 11: `cargo test --release -p mdshared-md-render` (all pass), with five new
tests: an image outside by `../`, by `sub/../../`, by absolute path and by `file:` URL (alt
text, no path written) against three inside (embedded), and all seven with `Anywhere`; a
sibling folder whose name starts with the folder's; no base folder; a symbolic link to a file
outside and (Unix only) to a folder outside; a base folder reached through a symbolic link.
Windows let this process make symbolic links (developer mode), so the symbolic-link tests ran
here; where it cannot, they say so and check nothing. The existing test that counts file
probes counts the real-path lookup as the one probe. Clippy for Windows and Linux. Not run on
Linux or macOS.

## 52. The engine's stall hook only in test builds; the engine limits its own memory (`mdshared-md-engine`)

**Before.** The shipped `mdview-engine` read `MDV_ENGINE_STALL` and, when it was set, hung every
job for 60 s: a test hook anyone could switch on in a user's environment. And the engine had no
memory limit: an SVG with nested `<use>` or a huge filter could allocate for the whole 5 s
before the viewer killed it.

**After: the hook.** It exists only in a build with the new `test-hooks` cargo feature
(`[features] test-hooks = []` in `mdshared-md-engine`). A plain build, which is what an
application ships, has neither the lookup nor the string (checked: `MDV_ENGINE_STALL` occurs 0
times in the plain release binary and once in the `test-hooks` one). The two tests that use it
are `#[ignore]`d, as before, and are run so:

```sh
cargo test --release -p mdshared-md-engine --features test-hooks -- --ignored
cargo build --release -p mdshared-md-engine --features test-hooks
cargo test --release -p mdshared-md-render --lib stalled -- --ignored
```

CI's Linux job runs these three as its last step. The watchdog test is compiled only with the feature (`#![cfg(feature = "test-hooks")]`); the
renderer's deadline test says to build the engine so when it finds a plain one.

**After: the memory limit.** The engine limits its own private memory at startup, before it
reads a job (`src/limit.rs`, listed in `.github/unsafe-allowed.txt`):

- Windows: a new job object with `JOB_OBJECT_LIMIT_PROCESS_MEMORY` (committed memory; mapped
  font files do not count). Nested jobs (Windows 8 and later) let it join one even when the
  viewer itself runs in a job.
- Unix: `setrlimit(RLIMIT_DATA)`, soft and hard, never above an existing hard limit. Linux has
  counted private anonymous mappings in it since 4.7. macOS applies it only to the `brk` heap,
  which its allocator does not use: there the call succeeds and bounds nothing. `RLIMIT_AS` was
  not chosen because it counts every mapped file and stack reservation.

Why the engine sets the limit on itself, not the viewer at spawn time: std's `Command` cannot
start a process suspended, so a job object assigned by the parent would come after the child
had already run. Setting it before the first read leaves no moment without it, needs no
`unsafe` in the renderer, and works the same from any parent. If the system refuses, the
engine runs without a limit, as before; the 5 s deadline and 6 s watchdog still bound a job.

`limit_own_memory` (private to the binary) returns `Enforced`, `Accepted` (macOS: set, not
enforced) or `Refused(reason)`, and anything but `Enforced` is one line on the engine's stderr.
**A viewer cannot read this status:** the renderer discards the engine's stderr, and the
protocol has no handshake or other message that could carry it (a job and its reply are all
there is), so none was added. The line is for a person who runs the engine by hand. Tests: on
Windows the limit is `Enforced`; only an enforced limit is silent. The `Accepted` and `Refused`
lines were not seen from a real system.

The size is the caller's: `mdshared_md_render::set_engine_memory_limit(bytes)` (new) passes
`--memory-limit=<bytes>` to each engine started after the call; 0 goes back to the default. The
protocol crate has `DEFAULT_MEMORY_LIMIT` (1 GiB), `MIN_MEMORY_LIMIT` (64 MiB; a smaller value is
raised to it), `MEMORY_LIMIT_ARG` and `memory_limit_from_args` (the last valid argument wins,
nonsense is ignored).

**Measured** (Windows 11, release build, peak private bytes of the engine process from
`Get-Process`): every fixture in `fixtures/md` as one 43 KB document (dozens of Mermaid
diagrams, formulas, SVGs) drawn at 900 px wide peaked at **37 MB** at scale 1 and **96 MB** at
scale 2; the largest raster the engine allows (4,800 by 4,800, blurred) at **359 MB**. The
default of 1 GiB is ten times the real document and nearly three times the worst allowed job.

**A job beyond the limit** fails its allocation; the drawing code aborts the process, so the
viewer reads a closed pipe and gives `None`, a placeholder. The client retries once on a closed
pipe (that retry exists for an engine that exited while idle), so such a job costs two short
engine starts. Measured: under a 128 MiB limit the 4,800-pixel job ended the engine after
131 ms (engine test) and came back to the renderer as `None` after 373 ms, both tries included.

**Who sees a change.** A user who set `MDV_ENGINE_STALL` no longer sees every diagram time
out. A job that needs more than 1 GiB, which before could take up to 5 s and that much memory,
is now a placeholder at once; nothing in the fixtures comes near it. An application that
ships an older engine binary beside a newer renderer gets no limit (the old engine ignores the
argument), and an older renderer with a newer engine gets the 1 GiB default.

**Run.** On Windows 11: `cargo test --release -p mdshared-md-engine` with the new
`tests/memory.rs` (a small job under 128 MiB, the huge one failing cleanly under it, and drawn
under the default); `cargo test --release -p mdshared-md-engine-proto` with the argument test;
`cargo test --release -p mdshared-md-render` with two new tests (the argument, and the huge job a
placeholder under 128 MiB before the deadline, then drawn under the default); the two hook tests
with an engine built with `test-hooks` (the stalled job gave up after 5.1 s, the watchdog ended
the engine with code 3). Clippy with and without `test-hooks`, and for `x86_64-unknown-linux-gnu`
and `x86_64-apple-darwin`. **Not run:** the Unix limit (Linux `RLIMIT_DATA` was compiled only;
the engine test expects a clean failure there and only "no hang" on macOS), Windows before 11.
