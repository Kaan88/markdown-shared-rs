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
`apply_edits_body` and keep their original BOM flag. Convert a raw edit expectation with
`Expected::for_body(bom)` when switching to the decoded body. A literal leading U+FEFF in
that body remains part of the exact comparison.

New moves require a verified signed version 3 journal. Before transferring files, Move and Undo
check that journalled paths round-trip and reserve space for both directions, including edits
to parsed home rows. They take nonblocking target locks for transfers, rewrites, rollback and
copy retirement. The copy and delegated rewrite hooks record the staged file's identity
before publication. A matching digest without creator evidence keeps the copy during
recovery. Unix durable file identity includes a creation timestamp. A filesystem that cannot
supply stable identity can cause a refusal. Reservation uses the resolved parents from
containment preflight, with exact canonical spellings even on Windows and macOS. Move and
rollback recheck both parents immediately before transferring
a file. Undo accounts for every recorded group edit
before the first reverse transfer. On retry, either side of the latest rewrite checkpoint can
authenticate the group for outstanding edits. Undo checks the returned notes' listings before
closing, using the proved current location of each group.
The Undo gate checks both copies of a resumed transfer
when it will remove one. Undo checks current groups and listings before retiring a copy
after a gate has released and reacquired its library locks. `recoverable_move_folders` lists proved empty folders that
can be cleaned up even without return rows. `prepare` and Undo report unproved directories and
leftover directory staging paths as kept. Failed staging cleans up a directory when its
creator identity can still be verified and reports the staging path when it remains.

Before retiring a cross-volume source, the toolkit flushes the published survivor and
its containing directory. A newly published directory's parent entry is synced at creation.
The directory carries a pending sync marker through publication. A retry finishes the sync
before using that directory. Checking for pending markers past the destination needs only
search permission on established ancestors. A sync failure keeps the source and appears in
the report. Move setup also persists the first journal's directory entry. If that last
sync fails, the start error includes the published journal in
`Report::record_path` for review. A retry checks the journal directory before creating another
record. Move checkpoints require a successful directory sync on Unix before the next mutation.
Windows uses `FlushFileBuffers` for the file and requests
`MOVEFILE_WRITE_THROUGH` for move publications, including link rewrites and checkpoints.
Microsoft documents the move flag's flush guarantee for copy-and-delete operations.
Before a legacy disk adapter retires a cross-volume source, it also syncs the ancestors of
the survivor's reserved, resolved parent. A retry through an alias uses the same physical
ancestry. The original directory hook supplies no receipt that distinguishes an established
ancestor from one left by an earlier failed sync. A sync failure keeps both copies and is
reported. Windows parent and ancestor persistence is best effort. [FlushFileBuffers](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-flushfilebuffers), [MoveFileExW](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-movefileexw).

The original Move and Undo calls checkpoint batches of ordinary notes before renaming them
and sync both sets of directories before checkpointing completion. Move checks the reviewed
note bytes for actual link work even when carry is enabled. On restart the recorded
file identities distinguish returned notes from notes whose transfer has yet to start.
Mixed Undo still batches the notes without link edits and checkpoints the link-edit rows
individually. Cross-volume copies checkpoint their own progress and are verified against
their copy receipts after the source is retired. The original gate checks the live
group after staging and checkpointing, just before publication. The final check and rename
are separate filesystem operations.

## Target lock contention

A move budgets target and run-history lock handles together, leaving room for the app under
a 256-descriptor limit. It reserves an account-level target lock when the targets cannot fit
in that budget. A move with many histories takes an account-level history lock, which excludes
other toolkit run writers while the histories move. Smaller moves reserve the individual run names.
Coordinated writers can receive a busy result on any target until the move releases it.
This affects Parts cuts today and ordinary document saves once an app adopts `TargetLock`.
A Parts cut takes the target lock before saving the outcome, so a busy result leaves the
record ready to retry. Parts Undo skips oversized loose root notes, as Split Undo does.

## Version 1 move recovery

The original `prepare` and `undo` can recover signed version 1 records, including an interrupted
move whose copied or renamed files and group text can be verified. For ordinary note moves,
the older entry points can still return unaffected notes and leave a changed note where it is.
The preview and Undo check the current links in kept notes, including links added since
the move. Undo keeps notes whose return would break one of those links or whose restored link
would point away from a kept note. The preview resolves each dependency path once and follows
those dependencies as more notes are kept. Undo checks the selection again before returning
the independent notes.
A carried file returns only with its note.
The original Undo can also reverse intact recorded listings in a stationary group while
preserving unrelated paragraphs and listings added since the move. The explicit revision-bound entry
point still uses `undo_legacy_with_approval` for version 1. `review_legacy_move` gives both
paths, expected and observed digests, and recovery conflicts. Use `review_legacy_move_with_approval` on a worker
with its exact record revision to retain the observed identities, digests and resolved paths
in a token. Show the full reviewed paths and get the user's confirmation before
`undo_legacy_with_approval`. That call checks the same evidence and persists a signed version 3
checkpoint before returning files. Unsigned v1 requires a separate review and confirmation.
Migrate both together at the pin move. Re-review a changed file even when
its digest still matches. Version 3 records the line numbers
of changed note links and checks the reconstructed original digest. If a rewrite grew
past the normal note limit, Undo reads up to the signed length and verifies the digest
before parsing. V1 review can verify an expanded note within the same recovery bound
and carries its verified length into the upgraded record. If a resumed note is already
back with a pending link edit, its kept result names its actual location. Version 1
directories stay in place.

Version 3 journals from unpublished pins of this branch are unsupported.

Released mdedit 1.7.0 used toolkit `e7342ff`. Released mdedit 1.7.1 and mdview 1.3.0 used
`7613c96`. Both toolkit revisions wrote plain, unsigned v1 move journals. The journal must still
be in the library's run folder. Ordinary `prepare` reports the need for a separate review without
reading the proposed files. Treat recovery as a new move. Show the resolved current and return
paths and the exact before-and-after file contents from `LegacyMoveApproval::edits`. Use the
same token after the user confirms both. For a whole-library move, ask the user to choose the
return folder and pass it to
`review_legacy_move_with_return_root`. For an unsigned group move, the existing approval review
uses the current library as the return root. The root variant also accepts the group's declared
folder when independently chosen by the user.

Unsigned review reads each distinct file once within its evidence budget. It takes the group's
declared folder from the listing snapshot and checks the note paths before reading their contents.
It derives claimed link edits from the approved mapping.
The historical text is a consistency check. Loose notes at the library root can return when their
contents distinguish them from group listings. Notes moved without link carry return byte for byte.
The approval binds each source identity and digest to its resolved return path in order, as well
as the exact edits. The signed checkpoint persists the locations and rewrite digests for restart.

Automatic recovery keeps all files and reports full paths for manual recovery when a whole-library
move would also rewrite a stationary group, when a filename is required as a directory, or when
the review would exceed its bounded read, link or rewrite budget. It also keeps files with ambiguous
identities or duplicate paths, unsupported carried attachments or run history, conflicting journal
text, occupied names, or an unavailable signing key. A redirected endpoint requires another review
before signing. A restart after signing refuses to follow the redirected path.

## Decision: Undo returns the complete selection

**2026-12-13.** Deliberate partial Undo made each group and note link depend on a changing
subset of returned files. A retry could see a rewritten group at its old path, a note at both
paths, or a valid receipt for just some of the desired listing edits. Treating those results as
completion made it possible for a group or a remaining note to name a vacated path.

Undo now checks the complete selection before transferring anything. An occupied name, a file
that the gate or OS cannot release, or a missing or ambiguous copy blocks the request. The
report includes the occupied destination path so the user can free it and retry the complete
Undo. If a transfer is refused after preflight, the toolkit attempts to roll back the transfers
from this attempt before editing group listings.
An interrupted Undo can still resume from proved files that are already home, with their targets
reserved through completion. A failed rollback or a journal conflict remains visible for recovery.
Its first checkpoint also records forward rows that never began. Completed transfer receipts
keep a missing file in the review even when a different file has appeared at its old name.
Directory preparation reports
all known failures before returning any file. A destination folder with no ownership receipt
is reported and kept while its proved files can return. Folder-only Undo can still remove
proved empty folders in the same journal and finish after a restart once those folders are gone.

Apps should show every blocking path in the report and offer a fresh review after the user
clears the blockers. The existing review and confirmation calls still apply.

The library policy still excludes writes to files brought in from outside the library's reach.
Before the first transfer, the journal saves the reviewed identity of each selected import.
Undo identifies untouched imports before reviewing links, so a note can return with a link
to an import that is still at its proved original name. Undo reserves imported referrers and
the import paths that supply target proofs, then rechecks them under the reservations. On
case-insensitive directories, a missing mixed-case name still triggers the import check. The
link's immediate directory must establish how its names are compared. A missing directory or
unknown case behavior makes the link ambiguous and blocks Undo. Undo also refuses a missing name
if it could be an alternate Unicode spelling of a kept import. An existing link uses its exact
resolved target and file identity.

**2026-12-13.** Move and Undo refuse endpoints that differ only in case, including case-only
library roots. This keeps the file mapping, listing verification and library locking in
agreement on volumes where those spellings can name distinct paths.

**2026-12-13.** Review of an existing version 1 case-only move reports each full path pair
for manual recovery and issues no automatic Undo approval. The shared recovery code can
fold those names during transfer and listing checks, so preserving the files is the safe
outcome until those checks can distinguish the paths end to end.

Override `MoveGate::edit_with_publication` and `rewrite_with_publication` to delegate the disk
publication after buffer checks. The inherited whole-note writer can also use the move's
reservation through the gate's veto. The callback checkpoints the staged identity before
publication and can run on a worker. A custom disk adapter returns true from
`Files::provides_move_proofs` and implements `create_move_dir_with_receipt`,
`create_move_copy` and `remove_move_copy`. Forward the `MoveDirectoryReceipt` from the disk
after the adapter's own checks. The receipt identifies the staged directory before its
exclusive publication. The checked entry points require these hooks for proof-aware
directory or cross-volume work. The original `write` and `write_at` keep calling the legacy
disk hooks. An adapter that delegates `create_new` to the toolkit, as mdedit's `CheckedDisk`
does, can still copy and verify a group, link-carry note, or paired history before retiring
the source. The toolkit checkpoints the staged file's identity inside that call. An adapter
that creates its own file can still finish a live forward copy after reading it back. Updates
through a legacy gate that calls `files::replace` receive the same checkpoint before publication.
Recovery keeps a digest-only copy without creator proof. Folders made through the legacy hook
are reported as kept.
History files travel under both libraries' run locks. A step log follows its proved
record. If a move stops before the log transfers, Undo can return the record to a proved
original log. Active histories and unresolved undo intents block transfer. Prune keeps
pending move journals.

Same-volume renames sync both affected directories on Unix before the completion checkpoint.
Windows durability is best effort and uses the adapter's rename semantics. Move journals can
reserve up to 32 MiB for the transfer and rewrite progress of a full 2,000-entry group. The
original move APIs use the library reader's 1 MiB listing cutoff. Checked move APIs require
the full listing scan. For an interactive note lookup, `tree::listing` filters by basename
before probing the disk. Use `tree::listing_resolved` for ownership decisions that must find
aliases with a different basename.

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
| mdedit `app/moving.rs` disk adapter | Opt `CheckedDisk` into `provides_move_proofs`. In `create_move_dir_with_receipt`, keep the check before mutation, delegate to the disk, refresh the directory and parent, and return the receipt. In `create_move_copy`, keep the copying-picture check, pass the staged-file proof callback through, and refresh the destination and parent after publication. In `remove_move_copy`, pass the descriptor check through and refresh the removed path and parent after success. Give decoded gate edits `expect.for_body(bom)` and keep the BOM for writing. |
| mdedit `app/moving.rs` recovery | Run legacy review on a worker. Show the resolved paths and `LegacyMoveApproval::edits` before explicit confirmation with `undo_legacy_with_approval`. For an unsigned library move, let the user choose the return folder and call `review_legacy_move_with_return_root`. Reload and re-review on mismatch. Show unproved and manual-recovery paths alongside the proved folder and file rows. |
| mdedit `app/library_write.rs` and `app/parts_write.rs`, and mdview `notes.rs` | For standalone existing-file writes that share a target with a run, use `files::replace_coordinated` and surface `WouldBlock` for retry. Keep each command's existing buffer and group revision checks. |
| mdedit `crates/mdedit-core/src/save.rs` | Take `TargetLock::try_acquire` around `save_path` for existing files. Keep streaming the encoded rope to the staging file. Check `check_current` alongside the existing save-stamp comparison immediately before renaming over `target()`. |
| mdview `notes.rs` | Hold `LibraryLock` across same-group edits and use `move_listing` across groups. Keep row/drop checks and both BOM flags. Reload both groups after a partial write. Replace both order calls with `write_merged_coordinated`. Switch to `put_note_coordinated`, pass its `Put(error)` to `not_added` and handle busy `Lock(error)` separately. |
| mdview `app/library.rs` | Use `record_open_coordinated` on the worker and keep the timestamp on a busy open for retry. |
| mdview file move and run recovery | Use `write_with_locking`, the receipt-aware `Disk` or the same three hooks on a custom adapter, and `undo_with_revision` for current journals. Run v1 review on a worker, let the user choose the return root for unsigned library moves, and show full resolved paths and `LegacyMoveApproval::edits` before `undo_legacy_with_approval`. Show kept copies, folders and staging paths in recovery. |

These changes run during library reads, writes and run operations. They add no drawing, layout,
or work per keystroke or scroll frame.

## Known limits

- If another app saves a group between the final check and the gate's write in `GateLocking::Gate` mode, unsigned Undo can write group text that differs from the approved preview.
- If someone moves a file back by hand after the first signed Undo checkpoint, resumed Undo can skip the pending edit and leave the returned file with its moved link text.
- On case-sensitive storage, returning a loose `travel.md` beside a `Travel.md` group can leave Undo pending.
- If a move's `.done` log is a hard link to another file, logging a step adds the line to that other file too.
- On macOS, if a return filename and a required directory use composed and decomposed spellings of the same name, the collision can pass review and stop Undo when it tries to use both paths.
- Review refuses an unchanged UTF-16 note from an unsigned move made with link carry off and sends it to manual recovery.
- If a restored link has a missing target and an unrelated imported note in the same folder has a non-ASCII name, Undo can report an ambiguous spelling and send the move to manual recovery.
- Account-level target-lock files persist after their locks are released, so coordinated saves can accumulate empty lock files.
- A move using the account-level lock can temporarily block a Parts cut in another library or a document save that uses `TargetLock`. [Target lock contention](#target-lock-contention)
- A move with many histories can also temporarily block other run writers under the same account. [Target lock contention](#target-lock-contention)
- Signed-v1 Undo reads kept notes as UTF-8. If a kept, edited note is UTF-16, Undo keeps every remaining candidate. The notes stay where they were moved.
- If a sync client or an older app adds a link to a kept note after signed-v1 Undo's final recheck, the link can break when its target returns. This needs a partial legacy Undo and a concurrent edit linking to a returning file; neither file's contents are lost.
- Account-wide history exclusion covers writers using the new guard. An older toolkit process uses only per-record locks.
- Toolkit pin `9d016e82` labels a v3 journal over 4 MiB unreadable because it checks size before version. It preserves the journal.

## Verification

The round 20 Windows release benchmark ran `plan_group`, `carry` and `write` on 200 notes
on the same volume. Over five runs, `write` took 280 ms on `main` at `5011bfb2` and 368 ms on
this branch for link-free notes. With one link rewrite, the medians were 296 ms and 394 ms.
The full caller sequence took 427 ms and 466 ms with link-free notes, and 426 ms and 484 ms
with one rewrite. The signed-v1 preview took 296 ms for an edited index linking to 200 notes.
Its regression observed 1,605 filesystem checks and 2,814 canonicalization calls. Restoring the
previous dependency loop raised the check count to 41,404. Both forward regressions also failed
with their fixes reverted.

The round 19 Windows release benchmark measured the original Undo call on a same-volume group
of 200 short notes with carry enabled and one link rewrite. The median of five samples was
199 ms on `main` at `5011bfb2` and 582 ms on this branch. The timing starts after loading and
preparing the record. Reversions reproduced all five findings, including copy verification in
both directions. The 128-history test's Unix child with a 256-descriptor limit was type-checked
on Linux and Intel macOS.

The round 18 Windows release benchmark used the original Move and Undo calls on 200 short notes
on one volume. In the back-to-back run after the release tests, the median of five samples was
361 ms for Move and 210 ms for Undo on `main` at `5011bfb2`. This branch took 399 ms for Move and
597 ms for Undo. Separate runs during development measured Undo medians of 182 ms on `main` and
595–847 ms on the branch. Undo timing starts after the record is loaded and the plan is prepared.
Reversion tests reproduced all five findings, including each of the three Parts library scans
separately. The Unix test that lowers the child process's descriptor limit to 256 was type-checked
on Linux and Intel macOS.

The round 17 Windows release timing measured the original writer around a same-volume move of
200 short notes and their group listing, including journal publication and excluding test setup
and plan creation. The median of five runs was 278 ms on `main` at `5011bfb2` and 380 ms on this
branch (1.37×). Ten reversion tests reproduced the original failures, including an interrupted
batch, a post-checkpoint group save, a removed-folder retry, and the missing-listing probe count.

On Windows with Rust 1.99.1, formatting and all five release Clippy configurations
passed. The workspace passed 6,119 release tests with 159 ignored. The standalone
`mdshared-app` suite passed 1,426 with 8 ignored. The combined UI feature filters passed
667 with 11 ignored. The host-only and preview-server suites passed 396 and 65 respectively.
The renderer golden used Cargo's intermediate engine executable through `MDV_ENGINE`.
The catalogue, unsafe-use and application-docs checks passed.

An earlier unfiltered UI run with `layers` reached the painter coverage assertion
for `stroke_control_path` and `soft_shadow_tinted`. The assertion and both methods
are unchanged from `266b436f`.

Reverting the recovery fixes reproduced failures for identical foreign copies, changed
sources and missing survivors during cleanup, both sides of a forward rewrite, reverse copy
recovery, journal capacity and version, signing failure, shared target locks, active run
histories, and rollback ownership. Other reversion checks covered the source guard after
the last disposal, cumulative listing limits, locked undo eligibility, the exact revision
and record size, BOM comparison, legacy gate locks, and open-log serialization.

Additional reversion checks covered foreign files at rewrite targets, group proofs before
the first reverse transfer, padded mixed-case home rows at the journal capacity boundary,
concurrent listings, target lock contention and partial acquisition, recorded rollback returns,
policy keeps, filename round trips, unavailable file generations, adapter hooks, signed v1
recovery, run history pairs, directory-only recovery and a literal U+FEFF in a decoded body.
The readers at `9d016e82` and `669c29a9` opened v1 history and left a v3 record unread and
unpruned.

The previous round's reversion checks reproduced failures for the dirty resumed copy, redirected
transfer and rollback parents, inherited note publication and gate veto, the identical-byte
v1 replacement, missing and substituted directory receipts, an archived group, a fenced
home example, the large note, first-line BOM reservation, a directory interrupted before
its receipt checkpoint, the original cross-volume adapter hooks and a late listing just
before copy removal.

The preceding twelve reversion checks covered the containment-to-reservation interval,
destination ancestor sync and directory publication sync, the digest-only legacy copy,
repeated and drive-qualified link occurrences, the original note digest and link count,
legacy-created folders, and staging cleanup and reporting during failure and recovery.

Eleven further reversion checks covered a lock-created library's ancestry, strict
checkpoint publication, the directory handle flush itself, early refusal for legacy
cross-volume rewrites, unchanged identical link lines, a note that grew past 8 MiB,
exact canonical parents, dependent notes during review and transfer failure, absent
staging paths, and the write-through flags for editing files and checkpoints.

Round 8's sixteen reversion checks covered retrying a partial group rewrite and checking
its final listings, expanded signed v1 notes and their saved lengths, working links in kept
notes, the actual path and pending edit of a resumed note, paired history, link-carry opt-in,
proof reuse and revalidation, setup directory sync and published-journal reporting, and
exact resolved containment.

Round 9's seventeen reversion checks covered the default gate's new receipt, the visible side of
an interrupted rewrite, listings in a returned group, exact roots and source admission, initial
and retried directory sync, refusal of a partial Undo, the occupied destination path, rollback
on a late transfer refusal, a Windows handle without delete sharing, both copies of an excluded
import, reservation of an already-returned target, bounded survivor sync, and the final Undone
checkpoint.

Round 10's nine reversion checks covered the first Undo checkpoint after an incomplete forward
move, keeping an unowned directory, retrying a failed legacy parent sync, case-only file paths
and library roots, a restored link to a kept import, an identical-byte replacement at that
import's old path, reservation of both import names, and a directory setup failure before the
first reverse transfer.

Round 11's nine reversion checks covered early classification and identity capture for an
untouched import, signed v1 case-only review and Undo reporting, legacy directory sync through
a junction, a missing mixed-case import link, folder-only cleanup, selective import
reservations and fresh target proof after the Undo gate.

Round 12's nine reversion checks covered persisted forward transfer evidence, resuming
folder-only Undo after removal, distinct names on case-sensitive NTFS, complete full-path
reporting for case-only v1 moves, unsigned v1 group and library adoption, the first signed
checkpoint, and rejection of an unverifiable signature.

Round 13's eight reversion checks covered forged link-line prose, a journal-chosen return
root, duplicate resolved names, resumed path redirection, preparation without file reads,
checking the journal location before collecting proofs, ambiguous case behavior when a link's
own directory is missing, and recovery from a standalone `7613c966`-format fixture.

Round 14 replaced that fixture with the journal captured from the released `7613c966` planner
and writer. The thirteen reversion checks cover stationary groups, exact displayed and published bytes,
swapped aliases, file-and-directory collisions, root-level notes, byte-preserving moves, Unicode
ambiguity, link allocation and growth, and the review's actual content reads and reach checks.

Round 16's eighteen reversion checks cover the original signed v1 Undo and interrupted edits,
legacy gate publication before library lock reacquisition, syncs of both rename directories,
identity probe counts, legacy cross-volume adapters, the oversized loose-note cutoff and the
full-group checkpoint budget and reader.

Linux x86-64 and Intel macOS were type-checked on Windows, including Linux without default
features. Native Unix behavior, actual power-loss recovery, and both applications at the
new pin still need runtime verification.
