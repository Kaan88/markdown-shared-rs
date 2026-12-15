# Compact streamed listings (F1b part 2)

For mdfile and Inbound's This PC pane. A separate opt-in path through
[`mdshared_app::dirlist`](../../crates/mdshared-app/src/dirlist/compact.rs)
avoids retaining a full `Vec<Entry>` or doing `Listing::set_entries` on the
window thread. The original mutable listing and read APIs still work as before.

## Wiring a pane

1. Start `CompactRead::start(folder, view, options, wake, hooks)` with a
   `CompactView { sort, filter, show_hidden }`, the existing `BatchOptions`
   and `StreamHooks`. For a remote share move the permit and thread cancellation
   registration into `on_worker_start` as for `FolderRead::start_streaming_with`.
   The guard covers the scan, waits for queue space and final preparation;
   it drops on that worker before completion becomes visible. Both scan and
   view wakes must be nonblocking signals to the event loop. A blocked view
   wake stalls all other view requests.
2. Drain `take_events()` on every wake, even while `running()` is true. Reject
   stale `event.id()` values. `CompactEvent::Batch(_, part)` carries a folder-order
   `CompactPart` which dereferences to `CompactListing`. Move it into one
   `CompactBatches::default()` per generation with `push`. Draw with
   `len()` and `entry(row)`. `total()` includes filtered entries; an all-hidden
   batch can have no visible rows. `Error(_, error)` skips one item.
3. `Complete(_, Ok(list))` carries the final sorted `CompactListing` directly.
   Remap selection with `batches.mapping_to(&list)` before replacing the batches.
   `Complete(_, Err(error))` is a failed read, including failure to open the folder.
   Cancel before interrupting synchronous I/O. Cancel and drop wake a blocked
   producer and discard results without joining. One OS call or sort may still
   finish. Pending errors and batches share the requested queue limit capped
   at 32 events, plus one completion slot. Publication and cancellation drain
   use the same lock. Wakes are coalesced except for the final wake. Time limits
   are checked between filesystem calls.
4. Call `list.prepare_view(new_view, wake)` for a new sort, filter or hidden
   switch. Drop or cancel the previous `ViewJob` **before** submitting its
   replacement. One process-wide view worker serves up to 32 pending requests;
   keeping separate handles requests independent work. `prepare_view` returns
   `WouldBlock` if full or another pane is starting the worker. Thread creation
   errors are returned directly; a later request can retry. `ViewJob::finished()`
   returns `Option<io::Result<CompactListing>>`: take the result once on wake;
   `None` while pending, after cancellation or once taken. Use
   `next.mapping_from(&list)` for selection. Cancellation removes queued work
   and checks active work during filtering, between sorts and before publication.
   A sort already in progress can finish and a stale wake can arrive.
   During a scan, restart with the new view or prepare it after completion.
   These snapshots are immutable: refresh on watcher changes. Use the original
   `Listing` if applying individual `Change`s or following renames is required.

## Storage and limits

The folder is shared. `CompactEntry::name` borrows an `OsStr`; use lossy text
only for display. Ordinary names share one UTF-8 arena. Stable Rust cannot slice
arbitrary OS strings safely, so names that would lose bytes or surrogates also
have a sparse exact-name table. Lower-case keys reuse unchanged names. Two
32-bit row arrays hold visible order and an exact-name index into that order;
`row_of` also checks the parent. `path_at` builds a path on demand. An arena
exceeding 32-bit offsets fails the scan. Windows stores integer FILETIMEs;
elsewhere the native optional `SystemTime` preserves missing times and precision.

Windows `Attributes` records hidden, system, read-only, offline, recall/unpinned
hints and `ReparseKind`. A junction and a directory symlink both report
`DirectoryLink`; the standard library does not expose the exact reparse tag.
`Other` may include hydrated or remote provider entries. Treat any reparse,
offline or placeholder flag conservatively; these are hints, not proof that an
open is safe. No file contents or link targets are read. On Unix, links have
unknown target type, hidden means a leading dot and read-only comes from permissions.

The worker keeps the final store and a partial batch. Keeping all streamed
parts until completion temporarily costs a second compact copy plus spare
capacity. A worker reserves disposal credit before publishing stores, indexes,
streamed collection parts and the pending event queue. A 256 MiB process-wide
budget covers published and retiring buffers (backing capacities plus fixed
allowances). The disposal thread releases credit after freeing them. Even tiny
filtered stores go there; dropping a batch collection or cancelling a read hands
over its entire vector. The consumer never waits for queue space or frees a
large buffer on budget exhaustion.

Exhaustion gives `WouldBlock` through `Complete(_, Err(_))` or
`ViewJob::finished()` instead of waiting for a retained listing. Release stale
views and streamed parts before retrying; a single oversized result cannot fit.
This is **not** a process memory limit. Unpublished scan builders, sort scratch
space, caller allocations, allocator overhead and concurrent scan threads are
outside it. Applications must still limit simultaneous reads.

## Verification

The ignored `measure_compact_scan` test takes `DIRLIST_FIXTURE` pointing at
an existing folder. It checks every path lookup and reports final backing
capacities, excluding the folder, fixed headers, allocator overhead, temporary
buffers and streamed parts. It now also reports the separately retained streamed
buffers and collection vector. This is not process memory or a window benchmark.

Windows x64, 2026-12-15, three consecutive release test processes per size on
mdfile's persistent S8 folders, during other builds. Times from before starting
the worker to receiving the first batch and the sorted result, in run order.
Default batching, name ascending, hidden shown. No cache flush or quiet-run claim.

| Rows | First batch (ms) | Sorted (ms) | Records + names (B) | Keys (B) | Row + path indexes (B) | Total (B) |
|---:|---|---|---:|---:|---:|---:|
| 1,000 | 9.92 / 0.64 / 0.96 | 17.22 / 1.48 / 2.39 | 53,093 | 8,198 | 8,000 | 69,291 |
| 100,000 | 9.64 / 1.19 / 0.87 | 1,142.30 / 282.90 / 271.52 | 5,499,334 | 786,477 | 800,000 | 7,085,811 |

For scale, the earlier S8 Windows headless allocation measurements were
44.55 MB in entries and 13.95 MB in the listing. Those included full paths
under a different root and counted heap allocations rather than buffer capacities.

After adding disposal reservations, one Windows release run retaining all
parts through completion measured 79,712 B streamed plus 69,291 B final for
1,000 entries; 7,946,281 B streamed (197 parts) plus 7,085,811 B final for
100,000 entries. The latter is 15,032,092 B together, before releasing parts.

Windows release tests and the fixture runs above check bounded disposal,
view queue saturation and cancellation, retry after injected worker startup
failure, cancellation at final publication and filtered-batch disposal. Tests
compare all sort directions and filtering against the original `Listing`, check
a real junction, synthetic cloud bits and unpaired surrogate names, exercise
guard lifetime and cancellation, and observe a 100,000-entry store's disposal
thread. Linux x64 and macOS ARM64 compile-checked only. Not run in mdfile or
Inbound, against a stalled share or a real cloud provider, or with a window,
thumbnail grid or process private-memory trace.
