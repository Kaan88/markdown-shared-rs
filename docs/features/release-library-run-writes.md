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
Rewrites, cuts and restores share the account's nonblocking locks by resolved target across libraries.
Standalone writers can join them through `files::replace_coordinated` or hold a
`files::TargetLock` around their own staging and publication. The lock covers the
canonical name through replacement and uses the file identity to cover hard links.
Parts undo holds its source lock through the final whole-source check and checkpoint.
Confined restores check the staged replacement against the target in the held directory.
An independent editor or sync client can still write between the final check and rename.
Unix also has a pathname check-to-unlink interval during copy cleanup.

Verified unlink uses the exact UTF-8 body for the receipt and comparison. Call
`with_removals_verified_body` with the body from `library::read_text_bounded` and let the writer
encode the original BOM flag separately. `parts::parse_exact` and `parse_new_exact` treat trailing
spaces and tabs as line contents. `Part::exact_duplicate_lines` gives the matched range in the
original destination and excludes matches that start inside a verbatim block.

The bounded readers and run step log check the open descriptor. Unix opens those files
nonblocking. Library listing lookup and destructive undo checks share resolved file identity,
including aliases with different names. Listing edits refuse a group that exceeds the entry or
section-path budget. Destructive scans share a cumulative budget and treat exhaustion as an
incomplete library. Staged replacement checks the exact resolved target and verifies that the
original pathname still leads to it.

Move preflight can take `moves::CheckedGroup` snapshots from a bounded app scan.
`moves::preflight_with_groups` uses those bytes for listing checks. Selected files still
have bounded move-digest checks. `moves::write_with_groups` verifies the snapshots' bytes
and membership under the library locks. `GateLocking::Toolkit` keeps the locks through the gate.
`GateLocking::Gate` leaves gate calls free to take their own locks and reacquires before continuing.
Use `write_with_locking` and `undo_with_revision` to pick the contract explicitly.
`apply_edits` compares raw exact text, including a BOM. Apps that separate the BOM use
`apply_edits_body` and keep their original BOM flag.

Move and Undo require a verified signed version 3 journal and reserve space for both directions
before transferring files. A rename uses the original file's identity. Copies and delegated
rewrites record the staged file's identity before publication. A matching digest with missing
ownership evidence leaves a conflict and keeps the files. Before releasing an old copy the
toolkit checks both the surviving file and the file being removed. An older move journal without
ownership evidence can still be read and requires manual recovery.

Override `MoveGate::edit_with_publication` and `rewrite_with_publication` to delegate the disk
publication after buffer checks. The callback lets the toolkit checkpoint the staged identity
before publication without requiring a window or window-thread state. Custom disk adapters can
override `Files::create_move_copy` and `remove_move_copy` for the same proof at copy and removal.
Move history includes the record and step log under both libraries' run locks. Active histories
and unresolved undo intents block their transfer. Prune keeps pending move journals.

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
| mdedit `library_pane.rs` and `app/moving.rs` | Keep each path and its exact bounded scan bytes, including the BOM. Build `CheckedGroup` values for `preflight_with_groups` and `write_with_locking`. Send owned paths, bytes, reviewed record and revision to the move worker. Construct the borrowed snapshots and a worker gate there. Snapshot unsaved-buffer decisions before dispatch, refuse changed buffers in the gate, delegate publication, and refresh buffers from the report on the window thread. Use `undo_with_revision` with the token from the record the user reviewed. Display conflicts from the report and keep a pending journal available. Reload and review again if a checkpoint fails. |
| mdedit `app/library_write.rs` and `app/parts_write.rs`, and mdview `notes.rs` | For standalone existing-file writes that share a target with a run, use `files::replace_coordinated` and surface `WouldBlock` for retry. Keep each command's existing buffer and group revision checks. |
| mdedit `crates/mdedit-core/src/save.rs` | Take `TargetLock::try_acquire` around `save_path` for existing files. Keep streaming the encoded rope to the staging file. Check `check_current` alongside the existing save-stamp comparison immediately before renaming over `target()`. |
| mdview `notes.rs` | Hold `LibraryLock` across same-group edits and use `move_listing` across groups. Keep row/drop checks and both BOM flags. Reload both groups after a partial write. Replace both order calls with `write_merged_coordinated`. Switch to `put_note_coordinated`, pass its `Put(error)` to `not_added` and handle busy `Lock(error)` separately. |
| mdview `app/library.rs` | Use `record_open_coordinated` on the worker and keep the timestamp on a busy open for retry. |

These changes run during library reads, writes and run operations. They add no drawing, layout,
or work per keystroke or scroll frame.

## Verification

On Windows with Rust 1.99.1, formatting and all five release Clippy configurations
passed. The release workspace passed 5,914 tests with 155 ignored. The combined UI
feature suite passed 667 tests with 11 ignored. The host-only and preview-server
suites passed 396 and 43 tests respectively. The renderer golden used Cargo's
intermediate engine executable through `MDV_ENGINE`. The catalogue, unsafe-use and
application-docs checks passed.

Reverting the recovery fixes reproduced failures for identical foreign copies, changed
sources and missing survivors during cleanup, both sides of a forward rewrite, reverse copy
recovery, journal capacity and version, signing failure, shared target locks, active run
histories, and rollback ownership. Other reversion checks covered the source guard after
the last disposal, cumulative listing limits, locked undo eligibility, the exact revision
and record size, BOM comparison, legacy gate locks, and open-log serialization.

Linux x86-64 and Intel macOS were type-checked on Windows, including Linux without default
features. Native Unix behavior and both applications at the new pin still need runtime
verification.
