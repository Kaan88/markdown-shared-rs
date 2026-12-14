# Streaming batches from `dirlist::FolderRead` (F1b part 1)

Opt-in incremental batch streaming from [`mdshared_app::dirlist::FolderRead`](../../crates/mdshared-app/src/dirlist/folder_read.rs) so a file manager can display usable rows while a large folder is still being read, before the full listing is prepared.

## Motivation

In `mdfile`'s S8 spike on a 100,000-entry folder, reading finished in ~127.5 ms median, while the full listing only became usable at ~247 ms because the entire result was collected and handed to `Listing::set_entries` on the UI thread before anything showed. Streaming batches lets the UI render early rows while the worker finishes the folder, while keeping the full-listing hand-off (`take` / `take_checked`) unchanged once the read completes.

Part 2 (compact entries, OS-string names, off-thread preparation and disposal) is a separate follow-up; this design keeps `BatchOptions` fields private and `ReadEvent` `#[non_exhaustive]` so part 2 can extend them additively.

## API added (`mdshared-app`, `dirlist`)

- `ReadId` (`ReadId::get() -> u64`): unique, monotonic non-zero identifier assigned to every `FolderRead` (`FolderRead::id()`) and repeated on every `ReadEvent` (`ReadEvent::id()`), so a caller that starts a new read can drop events from a superseded one.
- `BatchOptions`:
  - `BatchOptions::new()` / `Default`: `512` entries per batch (`DEFAULT_MAX_ENTRIES`), `Some(16 ms)` best-effort time slice (`DEFAULT_MAX_WAIT`), `4` undrained batches in flight (`DEFAULT_MAX_PENDING_BATCHES`).
  - `with_max_entries(usize)` (`0` clamped to `1`), `with_max_wait(Option<Duration>)`, `with_max_pending_batches(usize)` (`0` clamped to `1`), and getters `max_entries()`, `max_wait()`, `max_pending_batches()`.
- `ReadEvent` (`#[non_exhaustive]`):
  - `ReadEvent::Batch { id, entries }` — non-empty batch of entries in folder order (`<= max_entries`).
  - `ReadEvent::Error { id, error }` — open or mid-read I/O error. Single unreadable entries are skipped and reading continues; a folder-open error is followed by `Complete` and returned by `take_checked()`.
  - `ReadEvent::Complete { id, total }` — always the last event for a non-cancelled read; once returned by `take_events()`, the full listing (or folder-open `Err`) is immediately available via `take()` / `take_checked()`.
- `StreamHooks` (`StreamHooks::new()` / `Default`, `StreamHooks::on_worker_start(enter)`): opt-in worker-thread lifecycle hook. `enter` is `FnOnce() -> G + Send + 'static` where the returned guard `G: 'static` does not need to be `Send`.
- `FolderRead::start_streaming(dir, options, wake)`, `FolderRead::start_streaming_with(dir, options, wake, hooks)` and `FolderRead::take_events(&mut self) -> Vec<ReadEvent>`.

## Behaviour and limits

- **Compatibility:** `FolderRead::start`, `dir`, `running`, `cancel`, `take` and `take_checked` keep their exact signatures and behaviour. `FolderRead` preserves `Send`, `Sync`, `UnwindSafe` and `RefUnwindSafe`. Calling `take_events()` on a non-streaming read returns an empty `Vec` and does not interfere with `take()` / `take_checked()`.
- **Wake coalescing:** the worker calls `wake` only when the stream queue transitions from empty to non-empty, plus `Job`'s final wake when the read ends, avoiding wake storms for slow consumers.
- **Bounded backpressure:** when the queue holds `max_pending_batches` undrained batches (or the bounded error queue is full), the worker waits on a `Condvar` until `take_events()` drains the queue or `cancel()` / `Drop` unblocks and stops the read.
- **Memory cost:** the worker retains the full `Vec<Entry>` for `take()` / `take_checked()` (preserving the path for part 2's off-thread preparation) and clones each entry into its streamed batch. Because pending batches are bounded, in-flight queue memory stays within `max_pending_batches * max_entries` entries rather than duplicating the entire folder in the queue.
- **`max_wait` is best-effort between reads:** the time slice is checked between filesystem calls; a single stalled `read_dir` or metadata call (such as on a slow network share) cannot be interrupted and delays flushing until that OS call returns.
- **Worker-thread guard lifecycle (`StreamHooks::on_worker_start`):** runs on the worker thread before opening the directory or issuing any filesystem call. The returned guard stays alive across all blocking OS calls and backpressure waits and drops on the worker thread after the last streamed event has been queued, on every exit path (success, open error, cancellation, dropping `FolderRead`, or panic unwind), before `Job` publishes completion and sets `running` to `false`. If `enter` itself panics, no lock in `FolderRead` is poisoned, `running()` becomes `false`, and `take_events()` stops without emitting `Complete`. If thread creation fails, `enter` drops synchronously on the caller's thread without running.
- **Cancellation before blocking OS calls:** the streaming worker checks cancellation before opening the directory (`fs::read_dir`), before each directory-iterator advance (`ReadDir::next`), and before reading per-entry metadata (`read_entry_checked`), so a read cancelled before one of those checks starts no further filesystem call. Cancellation is cooperative at those boundaries: a `cancel()` that arrives between a check and the call it guards does not stop that call, so one more network operation can still begin, and an app that must interrupt it cancels the blocked thread itself (for example with `CancelSynchronousIo` from a `StreamHooks` guard).

## Verification

- Verified on Windows: `cargo fmt --all --check`, `cargo test -p mdshared-app dirlist`, `cargo test --release -p mdshared-app dirlist`, `cargo test --release -p mdshared-app --no-fail-fast`, `cargo test --release -p mdshared-app --no-default-features`, and all `cargo clippy --release` configurations listed in `AGENTS.md`.
- Not run: Linux and macOS builds/tests (Windows host only), non-`mdshared-app` test suites, and bash CI scripts (`bash` not in `PATH` on this host). Not yet exercised in a running application (`mdfile`).
