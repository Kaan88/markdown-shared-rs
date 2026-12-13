# Shared library writes and checked run revisions

The library's `.library.lock` is shared by writers in both applications. The OS releases it
when the holder exits. Keep the empty lock file in place. A single group write takes
`library::LibraryLock::try_acquire(dir)` before reading the group and holds the guard through
its final check and replacement. Order writes, `put::put_note`, `times::record_open`, and
toolkit-owned group creation and removal take the lock themselves. Group edits and order writes
return immediately when another writer holds the lock. The opened-log worker waits up to 750 ms
so concurrent opens can both be recorded. On contention, repeat the whole operation from its
read.

For a cross-group move, compose the destination addition and source removal from the reviewed
group bodies. Pass them to one call to `library::move_listing`, with the BOM flag for each file.
It checks both revisions and parsed listings, writes the destination first, and rechecks before
removing the source listing. If its error has `destination_written` set, refresh both groups and
report that the destination was written before the refusal. A process exit between the two
renames can leave both listings. A sync client or editor that does not take the lock can still
write between the last check and a rename.

Run records use a separate lock. `Record::close_if_current` takes the last revision the application
read or wrote. `Record::remove_if_current` deletes that revision and its step log. Prune also checks
the revision it listed. Run locks explicitly unlock before closing their handles. Both initial
creation and later record writes open the lock through the standard library's close-on-exec route
on Unix.

Undo intents include a fresh token. Obtain an `UndoIntentApproval` at review time and pass it to
`clear_undo_intent_if_current` after confirmation. The clear compares the marker and record under the
run lock. If either changed, review again. Parts undo keeps the cut digest until it verifies the
restored source after putting the destination text back. Forward parts cuts and rewrites stage
their replacements before the final source check.

Verified unlink uses the exact UTF-8 body for the receipt and comparison. Call
`with_removals_verified_body` with the body from `library::read_text_bounded` and let the writer
encode the original BOM flag separately. `parts::parse_exact` and `parse_new_exact` treat trailing
spaces and tabs as line contents. `Part::exact_duplicate_lines` gives the matched range in the
original destination and excludes matches that start inside a verbatim block.

The bounded and stable readers check the open descriptor. Unix opens nonblocking, including the
library title fallback and the final rewrite read. Move preflight refuses a group it cannot list in
full. The library's listing lookup uses resolved file identity so a differently named alias still
counts as a listing of its target.

## Application changes

Paths below are relative to each app's source directory.

| Application file | Change at the new pin |
|---|---|
| mdedit `app/library_write.rs` | Take the guard in `library_attempt_checked` and across group creation, rename and deletion. Use `move_listing` for the cross-group branch of `library_move_before`. Keep both unsaved-buffer checks, the source row and drop-anchor checks, and the existing composition of the two group bodies. Use the partial-move message when the error reports a published destination. |
| mdedit `app/plan_write.rs` and `ui.rs` | Guard direct group precreation and the matching cleanup in `remove_own_file`. In `PlanGate::remove_links_verified`, pass the decoded group body to `with_removals_verified_body` and keep the BOM flag in the group writer. Store `UndoIntentApproval` in the recovery dialog and clear through `clear_undo_intent_if_current`. Preserve the previous record when closing the group-created checkpoint through `close_if_current`. |
| mdedit `app/task.rs` and `app/parts_write.rs` | In `save_rewrite_checkpoint`, pass the previous record to `next.close_if_current` in place of a separate load and close. Use the same pattern for the copy-only parts close. Existing `rewrite_into` and `write_parts_source` calls get the late checks with the pin. |
| mdedit `app/note.rs` | Pass the record returned in the write report and the library directory into `discard_run`. Call `Record::remove_if_current` on that saved revision in place of unlinking the record path and step log. |
| mdedit `task_parts.rs` and `app/parts_write.rs` | Use `parse_new_exact` and remove the loop and `exact_duplicate` helper that recheck whitespace-folded candidates. The plan gives the proved range and its receipts account for the exact destination edits. |
| mdedit `library_pane.rs` and `app/library_opens.rs` | The shared bounded readers can replace the equivalent app-level reads. Keep `checked_groups` for deletion and the existing `tree::listing` re-export so aliases protect their targets. Keep the opened log on its worker and retry a busy write within the worker's close budget. Existing order and `put_note` calls acquire the library lock at the new pin. |
| mdedit `app/moving.rs` | Keep the existing move preflight at the new pin. Its gate's group edits use the guard through `library_attempt_at`. |
| mdview `notes.rs` | Hold `LibraryLock` across the same-group branch of `Notes::move_note` and use `move_listing` in the cross-group branch. Keep the row/drop checks, pass both exact bodies and BOM flags, and reload both groups after a partial write. Keep existing `Order::write_merged` and `put::put_note` calls. |
| mdview `app/library.rs` | Keep `record_open` on the worker and handle or retry `WouldBlock` there. |

These changes run during library reads, writes and run operations. They add no drawing, layout,
or work per keystroke or scroll frame.

## Verification

On Windows with Rust 1.99.1, formatting and all five release Clippy checks passed. The
release workspace ran 5,873 passing tests with 155 ignored. The combined UI feature suite
ran 667 passing tests with 11 ignored. The host-only and preview-server suites passed
396 and 43 tests respectively. The catalogue, unsafe-use and application-docs checks
also passed. The renderer golden needed `MDV_ENGINE` set to Cargo's intermediate
engine executable on this machine.

Fifteen Windows regressions failed when their fixes were reverted. Additional runs
confirmed the failures for a reused undo token and record cleanup without a revision
check. Linux x86-64 and Intel macOS were type-checked on Windows, including the Linux
build without default features. Unix FIFO, symlink and native lock behavior still need
runtime verification, as do the applications after they take the new pin and call sites.
