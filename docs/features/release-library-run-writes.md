# Shared library writes and checked run revisions

The library's `.library.lock` is shared by writers in both applications. The OS releases it
when the holder exits. Keep the empty lock file in place. A single group write takes
`library::LibraryLock::try_acquire(dir)` before reading the group and holds the guard through
its final check and replacement. Opt in with `Order::write_coordinated`,
`Order::write_merged_coordinated`, `put::put_note_coordinated` and
`times::record_open_coordinated`. A busy lock returns `WouldBlock` immediately. The coordinated
put reports it as `CoordinatedPutError::Lock`. Keep the timestamp on a pending open and retry
on the app's existing worker. The original entry points retain their previous write behavior.
Toolkit undo holds the lock from the last complete listing scan through note disposal.
A busy lock keeps the notes and the recorded claims for retry.

For a cross-group move, compose the destination addition and source removal from the reviewed
group bodies. Pass them to one call to `library::move_listing`, with the BOM flag for each file.
It checks both revisions and parsed listings, writes the destination first, and rechecks before
removing the source listing. If its error has `destination_written` set, refresh both groups and
report that the destination was written before the refusal. A process exit between the two
renames can leave both listings. A sync client or editor that does not take the lock can still
write between the last check and a rename.

Run records use a separate lock. `Record::close_if_current` and
`Record::remove_if_current` compare the exact canonical bytes written for a caller's expected
record under that lock. To cover legacy and noncanonical files, `runs::load_with_revision` returns
a `RecordRevision` over the exact bytes read, including incomplete or unknown rows. Use
`Record::close_if_revision` and retain the token it returns for the next checkpoint.
Use `runs::remove_if_revision` for cleanup. Prune also checks the exact revision it listed.
Run locks explicitly unlock before closing their close-on-exec handles.

Undo intents include a fresh token. Obtain an `UndoIntentApproval` at review time and pass it to
`clear_undo_intent_if_current` after confirmation. The clear compares the marker and record under the
run lock. Capturing a tokenless legacy marker first gives it a persisted fresh token. If the
marker or record changed, review again. Parts undo keeps the cut digest through made-note cleanup
and verifies the whole source before destructive steps and before marking the record undone.
Forward cuts recheck all successful destination and made-note receipts after staging the source.
Rewrites, cuts and restores share the library lock across runs. The restore check reads the
replacement target after staging, through the held directory for confined undo. An independent
editor or sync client can still write in the interval between that check and rename.

Verified unlink uses the exact UTF-8 body for the receipt and comparison. Call
`with_removals_verified_body` with the body from `library::read_text_bounded` and let the writer
encode the original BOM flag separately. `parts::parse_exact` and `parse_new_exact` treat trailing
spaces and tabs as line contents. `Part::exact_duplicate_lines` gives the matched range in the
original destination and excludes matches that start inside a verbatim block.

The bounded readers and run step log check the open descriptor. Unix opens those files
nonblocking. Library listing lookup and destructive undo checks share resolved file identity,
including aliases with different names. Listing edits refuse a group that exceeds the entry or
section-path budget. Staged replacement checks the exact resolved target and verifies that the
original pathname still leads to it.

Move preflight can take `moves::CheckedGroup` snapshots from a bounded app scan.
`moves::preflight_with_groups` uses those bytes for listing checks. Selected files still
have bounded move-digest checks. `moves::write_with_groups` verifies the snapshots' bytes
and membership under the library locks. Move and Undo hold the locks through the group edits
and recheck membership before committing. Decode one BOM for planning and use
`moves::apply_edits_body` when the app already separated the BOM flag. The gate preserves that
flag when writing.

Move and Undo require a durable checkpoint before changing files and before proceeding to
another mutation. The signed record keeps the old and intended digests before a rewrite.
It also records transfer intent and progress for each file. If a checkpoint stops the run,
reload the record. Undo recognizes an interrupted rewrite by its staged digest and resumes
already-returned files through the recorded reverse intent. Prune keeps pending move journals.

## Application changes

Paths below are relative to each app's source directory.

| Application file | Change at the new pin |
|---|---|
| mdedit `app/library_write.rs` | Take the guard in `library_attempt_checked` and across group creation, rename and deletion. Use `move_listing` for the cross-group branch of `library_move_before`. Keep both unsaved-buffer checks, the source row and drop-anchor checks, and the existing composition of the two group bodies. Use the partial-move message when the error reports a published destination. |
| mdedit `app/plan_write.rs` and `ui.rs` | Guard group precreation and matching cleanup. In `PlanGate::remove_links_verified` pass the decoded body to `with_removals_verified_body` and keep the BOM flag. Capture `UndoIntentApproval` on review and pass it to `clear_undo_intent_if_current`. Use the previous record or its exact token when closing the group-created checkpoint. |
| mdedit `app/task.rs` and `app/parts_write.rs` | In `write_rewrite_record`, call `rewrite_into` for the source check and conditional write. In `save_rewrite_checkpoint`, pass the caller's previous canonical record to `next.close_if_current` in place of a separate load and close. When persisting an exact disk revision, use the token from `load_with_revision` and `next.close_if_revision`. Apply the same pattern to copy-only parts closes. Keep `write_parts_source` for cuts. |
| mdedit `app/note.rs` | Carry the owned record revision into `discard_run`. Use `remove_if_revision` with an exact token, or `Record::remove_if_current` with the previous canonical record. |
| mdedit `task_parts.rs` and `app/parts_write.rs` | Use `parse_new_exact` and remove the loop and `exact_duplicate` helper that recheck whitespace-folded candidates. The plan gives the proved range and its receipts account for the exact destination edits. |
| mdedit `library_pane.rs` and `app/library_write.rs` | Keep the bounded scan and the `tree::listing` re-export. In the order writer use `write_merged_coordinated` and handle `WouldBlock` before replacing the displayed order. |
| mdedit `app/library.rs` and `app/library_opens.rs` | Use `put_note_coordinated`. Match `CoordinatedPutError::Put(PutError::Changed)` for the changed-group message and `Lock(error)` with `WouldBlock` for the busy message. Use `record_open_coordinated` in both worker job branches and retain the original timestamp for a busy open. |
| mdedit `library_pane.rs` and `app/moving.rs` | Keep each path and its exact bytes from the bounded scan for this move, including the BOM. Borrow those bytes with `CheckedGroup::from_bytes` for `preflight_with_groups` and `write_with_groups`. Use `apply_edits_body` and the group writer's in-lock variant for the move gate. On a checkpoint error reload the move record before retrying Undo. |
| mdview `notes.rs` | Hold `LibraryLock` across same-group edits and use `move_listing` across groups. Keep row/drop checks and both BOM flags. Reload both groups after a partial write. Replace both order calls with `write_merged_coordinated`. Switch to `put_note_coordinated`, pass its `Put(error)` to `not_added` and handle busy `Lock(error)` separately. |
| mdview `app/library.rs` | Use `record_open_coordinated` on the worker and keep the timestamp on a busy open for retry. |

These changes run during library reads, writes and run operations. They add no drawing, layout,
or work per keystroke or scroll frame.

## Verification

On Windows with Rust 1.99.1, formatting and all five release Clippy checks passed. The
release workspace passed 5,893 tests with 155 ignored. The combined UI feature suite
passed 667 tests with 11 ignored. The host-only and preview-server suites passed 396
and 43 tests respectively. The catalogue, unsafe-use and application-docs checks passed.
The renderer golden used Cargo's intermediate engine executable through `MDV_ENGINE`.

This follow-up reproduced 22 Windows regression failures by reverting their fixes.
Those checks covered differently named aliases, disposal under lock, parts source
and receipt checks, staged rewrite and restore, group target identity, listing budgets
and BOM, library membership, tokenless markers, exact checkpoints and cleanup,
legacy writer compatibility, checked scan revisions, and move and Undo recovery.
The recovery checks injected checkpoint failures before the first move, after a moved
group was rewritten, and after Undo returned the first file.

Linux x86-64 and Intel macOS were type-checked on Windows, including the Linux build
without default features. Native Unix FIFO, symlink and lock behavior and the apps at
the new pin still need runtime verification.
