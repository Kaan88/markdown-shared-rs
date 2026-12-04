# Undo of a run, second confinement review: one file read and removed, the record written in the held library, the library pinned where its path says, a bin's say (C7 to C10)

A read-only security review of the undo code (`runs`, at 752c30a) found four more gaps after the
first round (A1, A2 in [i14-undo-folder-link-refused.md](i14-undo-folder-link-refused.md), OH2 in
[i14-signed-run-records.md](i14-signed-run-records.md)). Each was checked against the code and,
where the platform allowed, by a test that fails without the fix. All four were real.

## C8: the file checked was not the file removed

Undo removes a note or a picture only while it holds the bytes the record names. It read the
file by path to hash it, let it go, and then removed it by name: on Windows by opening the name
again with `DELETE`, on Unix by `unlinkat`. An editor that saves the note in between (a new file
written beside it and renamed over it, which is how most editors save) had its new, unchecked
file removed for good. No attacker is needed; it is the most practical of the four.

**Fix.** A note or a picture is read and removed through one handle
(`confined::remove_checked`):

- **Windows:** the file is opened as itself, relative to its folder's handle, with
  `FILE_READ_DATA | DELETE`, sharing reads only. While it is open nobody can write to it, rename
  it, or rename another file over it: replacing a file takes opening it for deletion, which is
  not shared. It is read and hashed through that handle, and removed by the same handle
  (`FileDispositionInfoEx`, as before). The bytes read are the bytes removed. A test saves over
  the file at that moment and checks that the save is refused and the file read is what goes.
- **Unix:** the file is opened with `O_NOFOLLOW`, read through that descriptor, and removed only
  while it stayed the file read: its length and the times of its last change of content and of
  state are the same after the read as before, and the name still leads to the same device and
  inode, asked just before `unlinkat`. A save that renamed a new file over it, or bytes written
  into it while it was read, keep it.

The removal judges the bytes itself, so undo no longer trusts its earlier look. A note that
changed in between is kept, listed in `bin_failures` with "changed after undo checked it", and
the record says "undo pending"; undo pressed again finds the note changed and keeps it as an
edit. This holds for signed records too: for them the folder is opened by its path, following
links on the way as a removal by path always did (`confined::remove_checked_at`), and only the
file itself is not followed.

**Who removes.** For this, undo no longer hands a note or a picture to a bin that removes for good
(`Bin::removes_for_good`, `true` for `Delete`): it asks the bin's `may_remove` (below) and removes
the file itself. `undo` passes `Delete`, so `undo` always removes this way. A bin that recycles
(the Recycle Bin) is still handed each file by path, right after the check: a save in that instant
goes to the Recycle Bin, where it can be taken back. That is not closed; it would take the bin
taking a handle.

## C7: the record was written by path at the end of undo

Undo ends by writing the record again ("undone", "undo pending") with `Record::close`, which
writes a temporary file and renames it over the record by path (`settings::write_atomic`). Undo
of an unsigned record holds the library folder from before its plan, but this write did not use
it. Whoever can write the library could swap `.runs` for a link to another folder while undo ran,
and the record's text would be written over the file of the same name there.

**Fix.** For a record with no signature undo writes the record through the held library folder
(`seal::Writes::close`): the file must lie directly in the library's `.runs` folder, reached
from the held folder without crossing a link; it must be a run's record when it is read there,
through the same folders; and it is replaced by a file written beside it and renamed over it in
that folder (the same confined replace undo uses for notes). A `.runs` that is a link by then is
refused: the record stays as it was, and `UndoReport::mark_error` says why. Whether the new text
is signed is decided on the file read there, not on what the path leads to. `finish` writes an
unsigned record the same way, holding the library folder from when it starts. A signed record is
written by path, as before.

## C9: the held library folder could be another folder than its path (Unix, and Windows too)

Holding the library worked out where it is (`canonicalize`) and then opened that path. On Unix
`File::open` follows links, so a link put in place of the library, or of a folder above it, in
between had the descriptor name another folder than the path kept; every write then went to that
folder, under names worked out from the library's path. It needs write access to the library's
parent (or a folder above). Windows opened the last name without following it, but followed a
junction put in place of a folder above it, so the same could happen with write access to a
folder above the parent.

**Fix.** On Unix the library is opened from `/` down, one name at a time, with `O_NOFOLLOW` and
`O_DIRECTORY` (on Linux the folders on the way with `O_PATH`, which needs no leave to list them),
and each is checked to be a folder: a link anywhere on the way is refused, and the descriptor kept
is the folder the path names. On Windows the folder opened is asked where it is
(`GetFinalPathNameByHandleW`, the call `canonicalize` makes, with the same flags) and must be
where its path said; otherwise holding it fails, and undo writes nothing, with that reason.

## C10: what a bin says of itself

PR #173 (OH2) let an unsigned record's files outside the library go to any bin that did not say it
removes for good, `false` being the default. An application's bin that deletes and says nothing
(any bin written before that method) was still handed them. And a bin that did say `true` was
never called: undo removed inside the library by handle in its place, so a file the bin would
have refused (a note a tab holds with changes not saved) was removed all the same.

**Fix, additive.** Two methods with defaults on `runs::Bin`:

- `recoverable(&self) -> bool`, default `false`: whether every file `recycle` takes can be taken
  back (the system's Recycle Bin, which refuses a file where it has no bin rather than delete it).
  For a record with no signature, a file outside the library folder goes only to a bin that says
  `true`; with any other bin it is kept, with "the application's bin does not say that what it
  takes can be taken back" in `bin_failures`. Inside the library, and for signed records, nothing
  changes.

  An application's bin that does not remove files for good must override `recoverable()` to
  return `true`. Otherwise undo of an unsigned record keeps files outside the library and reports
  them in `bin_failures` instead of handing them to the bin. Files inside the library can still
  be handed to the bin, subject to the other undo checks.
- `may_remove(&mut self, path) -> Result<(), String>`, default: what `may_write` says. Asked of a
  bin that removes for good just before undo removes a file in its place; `Err` keeps the file,
  with the reason in `bin_failures`. A bin that refused files in `recycle` says so here.

**Compatibility.** No signature changes, no type changes, no method's default changes. What an
existing application sees after moving its pin:

- A bin that implements neither new method is taken as one that may delete. A file of an
  **unsigned** record that lies **outside** the library (in a group's `home:` folder) is then
  kept, with the reason, where before it was handed to that bin. That loses nothing: the file
  stays. An application whose bin is the system's Recycle Bin adds
  `fn recoverable(&self) -> bool { true }` to have those files recycled again. The default is the
  safe side on purpose: the crate cannot see what a bin does, and an older bin that deletes for
  good must not be handed paths a planted record chose.
- A bin that says `removes_for_good` (`Delete`, or an application's since PR #173 a day earlier)
  is no longer handed notes and pictures for signed records either: undo removes them itself, by
  handle (C8), after `may_remove`. `Delete::recycle` itself is unchanged for any other caller.
- A note another program has open to write to, or to remove, is kept on Windows (the handle that
  reads and removes it shares reads only), where before its name went. A reader that shares
  deletion (most do, the standard library's does) does not stand in the way.
- A record file that is read-only, or a `.runs` that is a link, is not written again by undo of
  an unsigned record: the report's `mark_error` says why, and undo can be pressed again.

## API added (`mdshared_app::runs`)

```rust
pub trait Bin {
    // ... as before, and:
    fn recoverable(&self) -> bool { false }
    fn may_remove(&mut self, path: &Path) -> Result<(), String> { self.may_write(path) }
}
```

Inside the crate: `seal::Disposal` (how undo disposes of a file, chosen once from the record's
standing and what the bin says) replaces `ConfinedDelete` and `InsideOnly`; `seal::Writes::close`;
`confined::{read, remove_checked, remove_checked_at, folders_to}`; `Folder::{at, read,
remove_checked}` on both systems. The new `unsafe` is one call, `GetFinalPathNameByHandleW`, in
`confined/windows.rs`, which was listed already; Unix needed no new `unsafe`.

## What is still open

- **Unix:** between the last look at the name and `unlinkat` there are two system calls; a rename
  over the name in exactly that moment is not seen. Bytes written into the file in the same
  second on a file system that keeps times to the second (HFS+, FAT) are not seen either. Closing
  it fully would take a rename to a name of undo's own first and a way to put back what it took,
  which not every file system has.
- **The application's bin** still takes files by path ("Recycle" above): a save, or a link put in
  the way, in the instant after undo's check goes to the bin, where it can be taken back.
- **Signed records** are written and removed by path through their folders, as they always were;
  a link put in place of a folder of the library while a signed undo runs is followed. Only the
  file itself is read and removed by one handle.
- The plan's own reads go by path, as in A2.

## Tests

In `runs::tests::disposal` (new) and `runs::confined::tests`:

- `a_note_saved_over_between_the_check_and_the_removal_is_kept_with_what_was_saved` (C8, signed
  and unsigned): a hook between undo's check and the removal saves over the note.
- `a_file_is_removed_only_as_it_was_read` (C8, by the pinned root and by path): a hook between the
  read and the removal saves over the file, and on Unix also writes into it. On Windows the save
  is refused and the file read is removed; on Unix the file is kept.
- `a_link_under_the_name_is_not_removed_as_a_checked_file` (Unix).
- `a_note_nobody_touched_is_removed_as_before_signed_and_unsigned`.
- `an_unsigned_undo_does_not_write_its_record_through_a_runs_folder_swapped_for_a_link` (C7): the
  file of the same name where the link leads is itself a copy of the record, so only the link
  check stops the write; and `an_unsigned_undo_writes_its_record_only_over_a_record_in_the_runs_folder`.
- `a_library_folder_whose_way_is_swapped_for_a_link_while_it_is_pinned_is_refused` (C9): a hook
  between `canonicalize` and the open swaps the library, or the folder it is in, for a link and
  back after.
- `an_unsigned_undo_hands_a_bin_that_does_not_say_it_gives_back_nothing_outside_the_library` and
  `a_bin_that_removes_for_good_still_refuses_a_file_before_undo_removes_it` (C10).
- The OH2 test's stand-in for the system's bin now says `recoverable`; the race test of the
  unsigned removal goes through `Disposal`.

Each new undo-level test, and the C9 test on Windows, was run against the code with only its own
fix taken out, and failed there: C8's on a note removed with the saved bytes, C7's on the file
where the link led written over, C9's on a file made where the junction led, C10's on the file
outside handed to the bin and on the veto passed over.

## What was run and what was not

Windows 11, Rust 1.100.0 (CI uses 1.99.1): `cargo fmt --all`; `cargo clippy -p mdshared-app
--all-targets -- -D warnings` and with `--no-default-features`; `cargo test -p mdshared-app runs`
(225 passed) and `cargo test -p mdshared-app --lib` (932 passed, 3 ignored);
`check-unsafe.sh`, `check-catalogue.sh`. `cargo clippy -p mdshared-app --all-targets -- -D
warnings` for `x86_64-unknown-linux-gnu` and `aarch64-apple-darwin`: compiled, not linked or run.

Not run here: the Unix branches and the Unix-only tests (no Linux or macOS on this machine); CI
runs them. The release builds and the other crates' checks of AGENTS.md were left to CI: nothing
outside `mdshared-app` changed. No race was reproduced with real timing; the tests put the other
program's act at the exact moment with a hook built only into the tests.
