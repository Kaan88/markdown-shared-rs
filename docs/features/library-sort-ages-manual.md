# Library sorts, the age beside a note, and the manual order

For mdedit's work plan of December 2026, phase 3, items 2 to 4: the notes library sorted by name,
last changed, last opened, created or by hand, kept per library; inside a group, how long ago a
note's file changed in place of the group's name (mdedit's D-307); and a manual order the owner
drags notes and groups into, kept with the library. The model is here, in `mdshared-app`; both
apps draw it in their own panes and opt in when their pins move. Nothing an app calls today
changed.

## What was added

| Item | What it is |
|---|---|
| `fmt::age(secs)` | "now", "5 min", "2 h", "3 d" (to 30 days), "4 mo", "2 y"; each unit rounded down. The toolkit had no short age form (`fmt` had size, count, duration and dates) |
| `library::order::Sort` | `Name`, `Changed`, `Opened`, `Created`, `Manual` (the default); `ALL`, `key`, `from_key`, `label` ("Last changed"...). `#[non_exhaustive]` |
| `library::order::Order` | The sort and the groups' dragged order of one library: `read(dir)`, `write(dir)`, `parse`, `to_text`, `groups`, `manual(&library)`, `move_group(&library, file, before)`; `pub sort` |
| `library::order::FILE` | `library.ini`, the file in the library folder that holds them |
| `library::order::arranged(&library, &order, &times)` | The library in the chosen order, to hand to `tree::rows` or a search |
| `library::move_note_before(text, line, before)` | A note's line moved just above another note's, in one file (also `library::order::`) |
| `library::add_note_before(text, before, title, path)` | A note written just above another, for a drop from another group (also `library::order::`) |
| `library::times::{Times, FileTimes}` | Each note's change, creation and last-open time, taken once: `Times::read(&library)`, `get`, `age(note, now)`, `refresh(note)`, `opened(note, when)` |
| `library::times::record_open(dir, note, when)` | Writes an open into the library's log |
| `library::times::{OPENED_FILE, OPENED_MAX}` | `opened.ini`, at most 1,000 lines |
| `library::tree::{note_drop, group_drop, NoteDrop}` | A drop between two rows of the tree (`dnd::place::Place::Before(at)`) as the place the note or the group goes |
| `library::written_note(text, line)` | The note on a line as written, less its indentation and marker (added with the review's fixes, below) |
| `library::add_written_before(text, before, written)`, `library::add_written_in_group(text, section, written)` | That note written into another group's file, just above a note or at the end of a section, exactly as it was written (also `library::order::add_written_before`) |
| `job::Job::finished()` | A job's result polled in one call that cannot miss it |

## Where things are kept, and why

- **The order of the notes is the order of their lines** in their group's file, as it always
  was. A manual drag rewrites that file; a note added later is written at the end of its
  section, so it shows at the end of its group. Nothing new is written for it, so a library file
  with no order reads exactly as before.
- **The sort and the order of the groups** belong to the whole library, which has no file of its
  own, so they are in `library.ini` in the library folder, beside the group files:
  `[library]`, `sort=<key>`, then one `group=<file name>` line per group. It travels with the
  folder (synced, copied or moved), and every app that shows the library reads the same file.
  A line in each group file was the other choice; it was not taken because moving one group
  would rewrite several of the owner's Markdown files and their text would carry the toolkit's
  bookkeeping. With no `library.ini`, the sort is manual and the groups are in file-name order:
  the library reads as it always did. A group whose file the list does not name (made later,
  or renamed) comes after the named ones, in file-name order.
- **Last opened** is a log in the library folder, `opened.ini`: `opened=<seconds> <path>`,
  newest first, one line per note, at most 1,000 lines; a note inside the folder is written
  relative to it with forward slashes, as its link is. It is kept in the library folder rather
  than in an app's settings so that mdedit and mdview, which show the same library, share one
  "last opened", and it travels with the folder. It is a separate file from `library.ini` so the
  frequent writes of opens never put the owner's chosen order at risk: two apps writing at once
  can lose, at worst, the other's one line of the log.
- Neither file is a `.md` file, so no reader takes either for a group, `Library::changed` does
  not see them, and mdedit 1.7.1 and mdview 1.3.0 (toolkit `7613c96`) read the library exactly as
  before (the test below).

## What the sorts do

- **Manual**: the groups in `Order::manual`'s order, the notes as written.
- **Name**: groups by name, notes by title, with `fmt::natural_cmp` ("taxes 9" before
  "taxes 10", case folded).
- **Last changed, Last opened, Created**: the newest first; a group by its newest note. A note
  with no such time (not on disk, never opened since the log began) comes after those with one,
  and so does a group with none.
- Every sort is stable: what it cannot tell apart keeps the manual order. The sorts order the
  notes inside each section and the groups; **sections keep the order they are written in**, as
  the owner's structure and not a list of files. A drag to reorder makes sense only in Manual:
  an app offers it only there (a drop *into* a section or group still works in every sort).
- **"Created"** is the file system's creation time. Windows keeps one, and mdedit's saves keep
  it (they replace the file with `ReplaceFileW`; mdedit's own test checks it). A save that renames
  a new file over the old one gives the note a new creation time: mdedit saves that way on macOS
  and Linux, and so does `mdshared_app::files::replace` on Windows too (measured: the creation
  time became the save's). There "created" reads as the last such save. Where the system keeps no
  creation time at all (a Linux file system or kernel without a birth time) it falls back to the
  last change.

## What an app wires

**The sort.** A control in the pane's header (a `MenuButton` or the pane's "…" menu) listing
`Sort::ALL` by `label()` with a tick on `order.sort`. On a choice: `order.sort = choice;
order.write(&dir)`, then rebuild the rows. Read the order with `Order::read(&dir)` where the
library is read (and when the folder watch reports `library.ini` changed: the other app may have
changed it).

**The rows.** Where the app now calls `tree::rows(&library, &folded)`, call
`tree::rows(&order::arranged(&library, &order, &times), &folded)`, with `times =
Times::read(&library)` taken beside `library::read` (on the same worker or at the same moment:
30 ms for 2,000 notes on Windows, as `read` itself is). A search over the library searches the
arranged library too, so its results come in the chosen order.

**The age.** Where the pane draws a note row's secondary text (today the group's name), draw
`times.age(path, now)` for a note inside a group, with `now = SystemTime::now()` taken once per
frame (or when the rows are built), and nothing when it answers `None` (the note is missing).
Search results, which mix groups, keep the group's name. `age` is one hash look-up and a short
`format!`; no disk is read. After the app saves a note: `times.refresh(&path)`.

**Last opened.** When a tab opens a file the library lists (`tree::listing(&library, &path)`
finds its entry): `times::record_open(&library.dir, &entry.path, SystemTime::now())` on a worker
(it is a read, a write and an fsync: 4 to 5 ms on Windows), and `times.opened(&entry.path, now)`
so the open sort shows it at once. Only for listed notes, so the log holds nothing else.

**The drag (Manual only).** `mdshared-ui`'s `dnd::Drag` with `dnd::place::in_rows` (or the
pane's own row hit) gives `Place::Before(at)` between rows. mdedit's pane already holds a note
and drops it onto a group or section (`hold`, `drop_row`, `let_go`, `library_move`); in Manual it
adds the between-rows place:

- A held note: `tree::note_drop(&rows, at)` gives the group's row, the section and `before`.
  In the same file: `before: Some(line)` is `move_note_before(text, note_line, line)`; `None` is
  the end of the section, `move_note` (or `move_note_in_group` for the group's own notes), as
  today. Into another file: `add_note_before` (or `add_note_in_group` for `None`) in the new
  file first and `remove_note` in the old, the order `library_move` already keeps. Better, since
  the review's fixes: take the note's line as written with `written_note(old_text, line)` and
  write it with `add_written_before` (or `add_written_in_group` for `None`), so its link is not
  rebuilt from the title and path.
- A held group row: `tree::group_drop(&rows, at)` is the row of the group it goes above
  (`None`: the end); `order.move_group(&library, &held_file, before_file.as_deref())`, then
  `order.write(&dir)` when it answers `true`. Pass the library the rows were made from.
- Escape and a lost press (`Focus(false)`, `Event::PressLost`) cancel the drag, as the
  toolkit's rule for every held press says.

## The review's fixes (mdedit #53)

An outside review of mdedit #53 (its last comment) found these in the toolkit's half; each was
first shown by a test that failed, then fixed, and each test fails again with its fix undone.

- **F5, a note moved to another group keeps its link as written.** The move rebuilt the line
  from the pane's title and a path made again: brackets left the title, `%20` became `<>`, a
  path with no title took a fixed one, a relative path out of the library folder became
  absolute, a backslash became a folder on Linux. New, beside the old writers:
  `written_note`, `add_written_before`, `add_written_in_group` (the table above). A relative
  target is kept as written, which reads as the same file from every group file, since each
  takes one from the library folder. An app opts in; `add_note_before` and `add_note_in_group`
  are unchanged.
- **F6, a section is found by the heading written as its path names it.** With `## Money` and
  `## money` (two sections to the reader), a writer took the first heading that matched in any
  case. Now the exact heading first, then any case as before; for every writer that takes a
  section path and for `section_line`. A path written twice exactly alike is still the first.
- **F8, line endings.** A writer split the file with `str::lines` and joined it with one ending
  (CRLF if any line had it) and an ending after the last line. Each line now keeps its own; a
  line added takes the file's (CRLF when any line has it); a last line with no ending stays so
  while it is last, and an untouched line that becomes last loses its ending. A line a writer
  adds at the end is still ended, as `add_note` always wrote it.
- **F14, a job's result can be missed between `take()` and `running()`.** `Job::finished()`
  looks once more for a result after it sees the job stopped (the result is stored before the
  flag, now with Release and Acquire). Callers move to it; `take` and `running` are unchanged.
- **F15, the log of opens stays within its reader's limit.** `record_open` kept 1,000 lines but
  the reader takes 256 KiB, and a log larger reads as none. The oldest lines now go until the
  text fits as well.
- **F16, one identity for a logged note.** `record_open` wrote a note under the file its links
  lead to (`tree::link_path` resolves them); the reader and the dedup look it up by its listed
  path. It now writes the listed path, relative to the library folder by its text alone.
- **F17, `library.ini` and `opened.ini` are written only when missing or ours.** One that is not
  there is made new (`files::create_new`, read again and redone once if another writer made it
  meanwhile). One that is there is replaced only when every line is blank, the section header
  (`[library]`, `[opened]`) or a line of one of the writer's keys (`sort`, `group`; `opened`):
  every file these writers ever wrote reads so, old ones with no header among them, so no marker
  line was added (a marker would have needed this test for the old files anyway). A file with
  any other line, not UTF-8 text, larger than any of ours (256 KiB for `library.ini`, 4 MiB for
  `opened.ini`, so an old log over the reader's limit is still written small), a folder by that
  name, or one that cannot be read is left byte for byte, and the write gives an `io::Error`
  (`InvalidData`, or the read's own kind) whose text names the file and says it was left as it
  is: an app shows it. The readers are unchanged and read such a file as none.
- **F11, two opens at once in one process.** `record_open` holds a lock of the library folder
  (one per folder, every spelling of it, for the process's life) from its read to its write, and
  merges newest-wins: when the log has a later open of the note, the later one stays, and a line
  goes in by its time so the log stays newest first. Two processes are not held by it: the
  later rename still drops the other's line, a roadmap row ("The notes library's logs between
  processes").

Tests: `library/writer_tests.rs` (F5, F6, F8), `job::tests` (F14, a test hook ends the work
between the two looks), `library/times_tests.rs` (F15; F16, through a junction on Windows and a
symbolic link elsewhere; F11, a test hook runs a second thread's open between the first's read
and write), `library/own.rs`'s tests (F17).

## Verified

Run on Windows (release and debug), headless: `cargo test -p mdshared-app --lib` (the new tests
in `fmt`, `library/order_tests.rs`, `library/times_tests.rs`, `library/tree.rs` and
`library/compat_tests.rs`). `compat_tests` builds a library folder, drags notes within a file and
between files with the new writers, moves a group, chooses a sort and records two opens, then
reads it with a frozen copy of toolkit `7613c96`'s reader (`library/old_reader.rs`): the same
two groups, every note with its title and path, the moved ones in their new sections, and
today's reader reads exactly the same. Pseudo-random tests check `move_note_before` (every line
kept, the moved note right above its place) and `move_group` (against a plain list moved by
hand). Each behaviour's test was checked to fail with its fix undone.

Measured on a busy Windows 11 machine, release, a library of 2,000 notes: `library::read`
28 ms, `Times::read` 30 ms, `record_open` 4 to 5 ms.

Not done: no app draws any of it yet (the panes and the pin moves are the apps' next branch), so
nothing here has been seen by a person. Linux and macOS only in CI; "created" on a Linux file
system with no birth time was not tried.
