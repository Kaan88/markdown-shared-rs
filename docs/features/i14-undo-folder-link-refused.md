# Undo of an unsigned run: one held library folder, and no link removed as a folder (review A1, A2)

A review (GPT-6.2 Astra, 2026-12-01) found two gaps in `runs/confined`, the way undo writes for
a record with no signature.

**A1: a race on Unix.** Removing a folder that `unlinkat(..., AT_REMOVEDIR)` refused with
`ENOTDIR` asked `fstatat` whether the name was a link, then removed it with
`unlinkat(..., 0)`. Those are two calls, and the name could be replaced by a plain file between
them, so undo could delete that file. Unix has no call that removes a name only while it is a
link, so the fix fails closed: a name asked for as a folder that is not one (a link or a file)
is refused, and stays. Undo's only caller already checks beforehand that the folder is a real
folder, so this case arises only in that race. Windows is unchanged: it removes a folder link
by the handle it checked.

**A2: the library folder was opened again by its path for every write.** Undo checks the files
by path when it makes its plan, then writes. If someone who can write to the folder above the
library swapped the library for a link to another folder after the plan, every write went to
that folder, which the plan never checked. Now the library folder is opened once, as a
`confined::Root`, before the plan (`seal::pin`, and for the removals `seal::Disposal::of`, both in
`undo_with`). Holding it no longer opens it by a path a link could be put on: see C9 in
[runs-undo-confine-2.md](runs-undo-confine-2.md).
Every write starts from that handle, and works out the folders below it from the path the root
had when it was pinned. If the library path now resolves somewhere else, the write is refused as
outside. If the folder was renamed away and another put in its place, the writes still go to the
folder that was planned against. On Windows the held root is shared for reads and writes but not
for deletion, so it cannot be renamed or removed while undo runs. If the folder cannot be
opened before the plan, every write fails, giving that reason.

**Not covered:**

- The plan's own reads go by path. A swap and swap back between the pin and the end of the plan
  is not detected.
- A group's folder outside the library (`home:`) is no longer removed from for an unsigned
  record: its files go to the Recycle Bin through `undo_with`, or stay (OH2, in
  [i14-signed-run-records.md](i14-signed-run-records.md)).
- Removing or replacing a *file* still checks it first (digest, by path or by a descriptor) and
  then unlinks or renames by name. These are the same kind of check-then-act as A1, inside
  folders that are already held, and were not part of these findings. The removal of a note or
  a picture is now read and removed through one handle (C8 in
  [runs-undo-confine-2.md](runs-undo-confine-2.md)).

**Verified on Windows:** `cargo test --release -p mdshared-app`, all of it.

- `a_library_folder_swapped_for_a_link_after_it_was_pinned_is_not_written_through` (A2) fails
  on Unix without the fix, because the write goes through the link. On Windows it checks that
  the held library cannot be renamed.
- `a_library_folder_swapped_just_before_the_walk_is_written_where_it_was_pinned` (Unix only) swaps
  the library after the names are worked out. It shows that the walk starts from the held handle,
  not from the path.
- The Unix branch of `a_folder_swapped_for_a_link_is_not_removed_through` (A1) fails without the
  fix in its link case. Its plain-file case passed before too and only guards the behaviour.

**Not run:** Linux and macOS were only checked with clippy for `x86_64-unknown-linux-gnu`; CI runs
them there. Neither race was reproduced with real timing.
