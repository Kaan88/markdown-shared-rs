//! Background folder reads ([`FolderRead`]) and optional incremental batch streaming.
//!
//! A plain [`FolderRead::start`] runs [`read_checked`](super::read_checked) on a worker thread
//! and hands the whole listing over once when the read finishes. For very large folders, an
//! application can opt in to [`FolderRead::start_streaming`] with [`BatchOptions`]: the worker
//! delivers usable [`ReadEvent::Batch`] slices as entries are read, reports I/O errors via
//! [`ReadEvent::Error`], and signals [`ReadEvent::Complete`] once the full listing is ready to
//! take with [`FolderRead::take`] or [`FolderRead::take_checked`].
//!
//! Every [`FolderRead`] carries a unique [`ReadId`], repeated on every [`ReadEvent`] it produces,
//! so a caller that starts a new read can ignore events from a superseded one.
//!
//! Deliberately not here: sorting, filtering, or model state (those belong to
//! [`Listing`](super::Listing)), and drawing.

use super::{Entry, read_checked, read_entry_checked};
use crate::job::Job;
use std::any::Any;
use std::fmt;
use std::fs;
use std::io;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

static NEXT_READ_ID: AtomicU64 = AtomicU64::new(1);

pub(super) fn next_read_id() -> ReadId {
    ReadId(NEXT_READ_ID.fetch_add(1, AtomicOrdering::Relaxed))
}

/// Identifies one [`FolderRead`] so a caller can drop batches and signals from a read it has
/// already superseded.
///
/// Every [`FolderRead`] receives a distinct, non-zero identifier when it starts.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct ReadId(u64);

impl ReadId {
    /// The numeric value of this identifier.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Controls how a streaming [`FolderRead`] groups entries into batches before the full listing
/// is ready.
///
/// A batch is flushed as soon as it reaches [`max_entries`](Self::max_entries) entries, or when
/// [`max_wait`](Self::max_wait) is `Some` and that duration has elapsed since the batch received
/// its first entry. `max_wait` is best-effort and checked between filesystem reads: a single
/// stalled OS call (for example on a slow network folder) cannot be interrupted and delays
/// flushing until that call returns. Empty batches are never emitted.
///
/// Pending undrained batches are bounded by [`max_pending_batches`](Self::max_pending_batches);
/// when the queue is full, the worker waits until [`FolderRead::take_events`] drains it or
/// [`FolderRead::cancel`] (or drop) unblocks and stops the read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatchOptions {
    max_entries: usize,
    max_wait: Option<Duration>,
    max_pending_batches: usize,
}

impl BatchOptions {
    /// Default maximum number of entries in one streamed batch.
    pub const DEFAULT_MAX_ENTRIES: usize = 512;

    /// Default best-effort time slice before flushing a partial batch between filesystem reads.
    pub const DEFAULT_MAX_WAIT: Duration = Duration::from_millis(16);

    /// Default maximum number of undrained batches kept in the stream queue before the worker
    /// pauses for backpressure.
    pub const DEFAULT_MAX_PENDING_BATCHES: usize = 4;

    /// Default streaming options: up to 512 entries per batch, a 16 ms best-effort time slice
    /// between reads, and at most 4 undrained batches queued at once.
    pub const fn new() -> BatchOptions {
        BatchOptions {
            max_entries: Self::DEFAULT_MAX_ENTRIES,
            max_wait: Some(Self::DEFAULT_MAX_WAIT),
            max_pending_batches: Self::DEFAULT_MAX_PENDING_BATCHES,
        }
    }

    /// Sets the maximum number of entries in one batch. A value of `0` is treated as `1` so a
    /// streaming read always makes progress without emitting empty batches.
    pub const fn with_max_entries(mut self, max_entries: usize) -> BatchOptions {
        self.max_entries = if max_entries == 0 { 1 } else { max_entries };
        self
    }

    /// Sets the best-effort maximum time to hold a partial batch before flushing it, or `None` to
    /// flush only when `max_entries` is reached (and once when the read ends).
    ///
    /// This limit is checked between filesystem reads; a single stalled `read_dir` or metadata
    /// call delays flushing until the OS call returns.
    pub const fn with_max_wait(mut self, max_wait: Option<Duration>) -> BatchOptions {
        self.max_wait = max_wait;
        self
    }

    /// Sets the maximum number of undrained batches held in the stream queue before the worker
    /// waits for [`FolderRead::take_events`] to drain them. A value of `0` is treated as `1`.
    pub const fn with_max_pending_batches(mut self, max_pending_batches: usize) -> BatchOptions {
        self.max_pending_batches = if max_pending_batches == 0 {
            1
        } else {
            max_pending_batches
        };
        self
    }

    /// Maximum number of entries in one batch (at least `1`).
    pub const fn max_entries(&self) -> usize {
        self.max_entries
    }

    /// Best-effort maximum time to hold a partial batch between reads, if any.
    pub const fn max_wait(&self) -> Option<Duration> {
        self.max_wait
    }

    /// Maximum number of undrained batches allowed in the stream queue (at least `1`).
    pub const fn max_pending_batches(&self) -> usize {
        self.max_pending_batches
    }
}

impl Default for BatchOptions {
    fn default() -> BatchOptions {
        BatchOptions::new()
    }
}

/// Opt-in lifecycle hooks for a streaming [`FolderRead`]'s worker thread.
///
/// Built with [`StreamHooks::new`] and [`StreamHooks::on_worker_start`], then passed to
/// [`FolderRead::start_streaming_with`]. Keeping hooks in a builder struct with private fields
/// lets future lifecycle hooks be added without changing `start_streaming_with`'s signature.
pub struct StreamHooks {
    pub(super) on_worker_start: Option<Box<dyn FnOnce() -> Box<dyn Any> + Send>>,
}

impl StreamHooks {
    /// Empty hooks (no callbacks).
    pub fn new() -> StreamHooks {
        StreamHooks {
            on_worker_start: None,
        }
    }

    /// Runs `enter` on the worker thread as soon as it starts, before opening the folder or
    /// issuing any filesystem call.
    ///
    /// The guard value returned by `enter` does not need to be `Send`: it is created on the
    /// worker thread, stays alive across the entire read (including blocking OS calls and
    /// backpressure waits), and is dropped on the worker thread after the last streamed event
    /// has been queued, on every exit path (completion, folder-open error, cancellation,
    /// dropping [`FolderRead`], or a panic unwind). Because the guard drops before [`Job`] marks
    /// the worker finished and wakes the caller for completion, observing [`ReadEvent::Complete`]
    /// or `!running()` guarantees the guard has already been dropped.
    ///
    /// If `enter` itself panics, the panic is not caught by the worker: no guard is held, the
    /// worker exits cleanly through [`Job`], no mutex in `FolderRead` is poisoned,
    /// [`FolderRead::running`] becomes `false`, and [`FolderRead::take_events`] stops without
    /// emitting [`ReadEvent::Complete`]. If [`FolderRead::start_streaming_with`] fails to spawn
    /// the worker thread, `enter` is dropped synchronously on the calling thread without running.
    pub fn on_worker_start<F, G>(mut self, enter: F) -> StreamHooks
    where
        F: FnOnce() -> G + Send + 'static,
        G: 'static,
    {
        self.on_worker_start = Some(Box::new(move || Box::new(enter())));
        self
    }
}

impl Default for StreamHooks {
    fn default() -> StreamHooks {
        StreamHooks::new()
    }
}

impl fmt::Debug for StreamHooks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamHooks")
            .field("on_worker_start", &self.on_worker_start.is_some())
            .finish()
    }
}

/// One incremental update from a streaming [`FolderRead`].
///
/// Every variant carries the [`ReadId`] of the read that produced it so a caller can ignore
/// events from a superseded read.
#[non_exhaustive]
#[derive(Debug)]
pub enum ReadEvent {
    /// A non-empty batch of entries read so far, in the folder's own order, usable for immediate
    /// display before the full listing is ready.
    Batch {
        /// The read that produced this batch.
        id: ReadId,
        /// Entries in this batch (always non-empty, and at most
        /// [`BatchOptions::max_entries`]).
        entries: Vec<Entry>,
    },
    /// An I/O error encountered while opening the folder or reading one of its entries.
    ///
    /// For a single unreadable entry, the read skips it and goes on with the remaining entries.
    /// For a folder that could not be opened, [`Complete`](Self::Complete) follows and
    /// [`FolderRead::take_checked`] returns the folder's error.
    Error {
        /// The read that encountered the error.
        id: ReadId,
        /// The I/O error reported by the operating system.
        error: io::Error,
    },
    /// The read finished and no further batches will arrive for this read.
    ///
    /// Once this event is returned by [`FolderRead::take_events`], the full listing (or folder
    /// open error) is immediately available via [`FolderRead::take`] or
    /// [`FolderRead::take_checked`].
    Complete {
        /// The read that completed.
        id: ReadId,
        /// Total number of entries collected across all batches.
        total: usize,
    },
}

impl ReadEvent {
    /// The [`ReadId`] of the read that produced this event.
    pub fn id(&self) -> ReadId {
        match self {
            ReadEvent::Batch { id, .. }
            | ReadEvent::Error { id, .. }
            | ReadEvent::Complete { id, .. } => *id,
        }
    }
}

struct QueueState {
    events: Vec<ReadEvent>,
    pending_batches: usize,
    #[cfg(test)]
    peak_pending_batches: usize,
    cancelled: bool,
}

struct SharedQueue {
    state: Mutex<QueueState>,
    space: Condvar,
}

impl SharedQueue {
    fn new() -> SharedQueue {
        SharedQueue {
            state: Mutex::new(QueueState {
                events: Vec::new(),
                pending_batches: 0,
                #[cfg(test)]
                peak_pending_batches: 0,
                cancelled: false,
            }),
            space: Condvar::new(),
        }
    }
}

/// Shared streaming state held only by a [`FolderRead`] started with
/// [`FolderRead::start_streaming`].
struct StreamState {
    queue: Arc<SharedQueue>,
    /// Holds the finished full-listing result once [`FolderRead::take_events`] has observed the
    /// worker's completion via [`Job::finished`] and emitted [`ReadEvent::Complete`], so a
    /// subsequent [`FolderRead::take`] or [`FolderRead::take_checked`] always finds it
    /// immediately.
    ///
    /// Wrapped in [`AssertUnwindSafe`] so [`FolderRead`] preserves `UnwindSafe` and
    /// `RefUnwindSafe` (as it did before streaming was added). This slot only holds an
    /// already-completed `io::Result<Vec<Entry>>` moved out atomically via `Option::take`, with
    /// no internal invariants that an unwind could leave half-mutated.
    finished: AssertUnwindSafe<Option<io::Result<Vec<Entry>>>>,
    complete_sent: bool,
}

/// A folder read on a worker thread, whose entries the window takes when they are ready.
///
/// [`FolderRead::start`] makes the thread; the wake it is given is called once when the work
/// ends, so the window can ask [`FolderRead::take`] or [`FolderRead::take_checked`] then.
/// [`FolderRead::start_streaming`] opts into incremental batches: the wake is coalesced (called
/// when the stream queue transitions from empty to non-empty, and once more when the read ends),
/// the window drains batches and errors with [`FolderRead::take_events`], and once
/// [`ReadEvent::Complete`] arrives the full listing is available via [`take`](Self::take) or
/// [`take_checked`](Self::take_checked) as usual.
///
/// Nothing blocks the caller, and the read is abandoned with [`FolderRead::cancel`] or by
/// dropping this handle, without waiting for the thread: a cancelled read delivers nothing, even
/// when its thread had already read something.
pub struct FolderRead {
    id: ReadId,
    dir: PathBuf,
    job: Job<io::Result<Vec<Entry>>>,
    stream: Option<StreamState>,
}

impl FolderRead {
    /// Starts reading `dir` on a worker thread. `wake` is called from that thread once the work
    /// has ended; it must be cheap, must not block on anything the caller holds, and must not
    /// panic, as a [`Job`](crate::job::Job)'s wake.
    ///
    /// The error is the thread's, when one cannot be made: nothing was read then.
    pub fn start(
        dir: impl Into<PathBuf>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<FolderRead> {
        let dir = dir.into();
        let for_work = dir.clone();
        let job = Job::start(wake, move |cancel, _| {
            read_checked(&for_work, &|| cancel.cancelled())
        })?;
        Ok(FolderRead {
            id: next_read_id(),
            dir,
            job,
            stream: None,
        })
    }

    /// Starts reading `dir` on a worker thread, streaming usable entry batches as they are read
    /// according to `options`.
    ///
    /// `wake` is coalesced: the worker calls it when the stream queue transitions from empty to
    /// non-empty, and `Job` calls it once more when the read finishes. It must be cheap, must not
    /// block on anything the caller holds, and must not panic. Call
    /// [`take_events`](Self::take_events) after each wake to drain batches, errors and the final
    /// [`ReadEvent::Complete`], after which [`take`](Self::take) or
    /// [`take_checked`](Self::take_checked) returns the full listing as usual.
    ///
    /// Memory and cloning cost: the worker retains the full `Vec<Entry>` for
    /// [`take`](Self::take) / [`take_checked`](Self::take_checked) (preserving the path for
    /// future off-thread preparation) and clones each entry into its streamed batch. Because
    /// pending undrained batches are bounded by [`BatchOptions::max_pending_batches`], in-flight
    /// queue memory stays bounded to at most `max_pending_batches * max_entries` entries rather
    /// than duplicating the entire folder in the queue.
    ///
    /// The error is the thread's, when one cannot be made: nothing was read then.
    pub fn start_streaming(
        dir: impl Into<PathBuf>,
        options: BatchOptions,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<FolderRead> {
        Self::start_streaming_with(dir, options, wake, StreamHooks::new())
    }

    /// [`start_streaming`](Self::start_streaming) with opt-in worker-thread lifecycle [`StreamHooks`].
    ///
    /// This lets a caller wrap the worker thread's blocking filesystem calls without copying the
    /// streaming worker — for example, holding a per-server concurrency permit for the worker's
    /// whole lifetime or registering the OS thread handle for `CancelSynchronousIo` while blocked.
    ///
    /// See [`StreamHooks::on_worker_start`] for guard lifetime, thread affinity and panic
    /// behaviour.
    pub fn start_streaming_with(
        dir: impl Into<PathBuf>,
        options: BatchOptions,
        wake: impl Fn() + Send + Sync + 'static,
        hooks: StreamHooks,
    ) -> io::Result<FolderRead> {
        let dir = dir.into();
        let for_work = dir.clone();
        Self::start_streaming_work(
            dir,
            options,
            wake,
            hooks,
            move |cancel, opts, on_batch, on_error| {
                read_dir_streaming(&for_work, cancel, opts, on_batch, on_error)
            },
        )
    }

    /// Shared implementation for [`start_streaming_with`](Self::start_streaming_with) and
    /// deterministic tests that supply a controlled reader.
    pub(super) fn start_streaming_work<F>(
        dir: PathBuf,
        options: BatchOptions,
        wake: impl Fn() + Send + Sync + 'static,
        hooks: StreamHooks,
        work: F,
    ) -> io::Result<FolderRead>
    where
        F: FnOnce(
                &dyn Fn() -> bool,
                BatchOptions,
                &mut dyn FnMut(Vec<Entry>),
                &mut dyn FnMut(io::Error),
            ) -> io::Result<Vec<Entry>>
            + Send
            + 'static,
    {
        let id = next_read_id();
        let queue = Arc::new(SharedQueue::new());
        let worker_queue = queue.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let worker_wake = wake.clone();
        let job_wake = move || wake();
        let max_pending = options.max_pending_batches().max(1);
        let max_queued_events = max_pending.saturating_mul(4).max(16);

        let job = Job::start(job_wake, move |cancel, _| {
            // Declared first so `_guard` outlives all work, closures and queued events, and drops
            // last on the worker thread on every exit path (normal return, error, cancel, or
            // panic unwind) before `Job`'s `Ending::drop` publishes completion.
            let _guard = hooks.on_worker_start.map(|enter| enter());
            let is_cancelled = || cancel.cancelled();
            let mut on_batch = |entries: Vec<Entry>| {
                if is_cancelled() || entries.is_empty() {
                    return;
                }
                let should_wake = {
                    let mut q = worker_queue.state.lock().unwrap_or_else(|e| e.into_inner());
                    while q.pending_batches >= max_pending && !q.cancelled && !is_cancelled() {
                        q = worker_queue
                            .space
                            .wait(q)
                            .unwrap_or_else(|e| e.into_inner());
                    }
                    if q.cancelled || is_cancelled() {
                        return;
                    }
                    let was_empty = q.events.is_empty();
                    q.events.push(ReadEvent::Batch { id, entries });
                    q.pending_batches += 1;
                    #[cfg(test)]
                    {
                        q.peak_pending_batches = q.peak_pending_batches.max(q.pending_batches);
                    }
                    was_empty
                };
                if should_wake && !is_cancelled() {
                    worker_wake();
                }
            };
            let mut on_error = |error: io::Error| {
                if is_cancelled() {
                    return;
                }
                let should_wake = {
                    let mut q = worker_queue.state.lock().unwrap_or_else(|e| e.into_inner());
                    while q.events.len() >= max_queued_events && !q.cancelled && !is_cancelled() {
                        q = worker_queue
                            .space
                            .wait(q)
                            .unwrap_or_else(|e| e.into_inner());
                    }
                    if q.cancelled || is_cancelled() {
                        return;
                    }
                    let was_empty = q.events.is_empty();
                    q.events.push(ReadEvent::Error { id, error });
                    was_empty
                };
                if should_wake && !is_cancelled() {
                    worker_wake();
                }
            };
            let result = work(&is_cancelled, options, &mut on_batch, &mut on_error);
            drop(_guard);
            result
        })?;
        Ok(FolderRead {
            id,
            dir,
            job,
            stream: Some(StreamState {
                queue,
                finished: AssertUnwindSafe(None),
                complete_sent: false,
            }),
        })
    }

    /// The unique identifier of this read, matching [`ReadEvent::id`] on every streamed event it
    /// produces.
    pub fn id(&self) -> ReadId {
        self.id
    }

    /// The folder being read.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Whether the read is still going. False once the work has ended (or was cancelled and
    /// ended), so a caller that sees false has had its last wake.
    pub fn running(&self) -> bool {
        self.job.running()
    }

    /// Asks the read to stop. It returns at once, unblocks a worker paused on backpressure, and
    /// the read stops between two entries; any queued batches and entries it had read are thrown
    /// away, so neither [`take_events`](Self::take_events) nor [`take`](Self::take) gives
    /// anything.
    pub fn cancel(&self) {
        self.job.cancel();
        if let Some(stream) = &self.stream {
            let mut q = stream.queue.state.lock().unwrap_or_else(|e| e.into_inner());
            q.cancelled = true;
            q.events.clear();
            q.pending_batches = 0;
            stream.queue.space.notify_all();
        }
    }

    /// Drains any streamed batches, errors and the final [`ReadEvent::Complete`] produced since
    /// the last call.
    ///
    /// Returns an empty list for a read started with [`FolderRead::start`] (non-streaming), while
    /// nothing new has arrived, after [`ReadEvent::Complete`] has already been returned, or once
    /// the read has been cancelled.
    ///
    /// When [`ReadEvent::Complete`] is present in the returned events, it is the last event and
    /// the full listing is already in place for [`take`](Self::take) or
    /// [`take_checked`](Self::take_checked).
    pub fn take_events(&mut self) -> Vec<ReadEvent> {
        let Some(stream) = &mut self.stream else {
            return Vec::new();
        };
        if self.job.cancelled() {
            self.discard_finished();
            return Vec::new();
        }
        let mut out = drain_queue(&stream.queue);
        #[cfg(test)]
        test_hooks::after_initial_drain();
        if !stream.complete_sent {
            match self.job.finished() {
                None => {}
                Some(Some(result)) => {
                    // Drain once more after `Job::finished()` observed the worker's result so any
                    // final batch or error pushed right before the worker returned always
                    // precedes `Complete`.
                    let mut tail = drain_queue(&stream.queue);
                    out.append(&mut tail);
                    let total = result.as_ref().map_or(0, Vec::len);
                    stream.finished = AssertUnwindSafe(Some(result));
                    stream.complete_sent = true;
                    out.push(ReadEvent::Complete { id: self.id, total });
                }
                Some(None) => {
                    // The worker panicked or the caller already took the result via `take()`.
                    stream.complete_sent = true;
                }
            }
        }
        out
    }

    /// The folder and its entries, once the read has ended: `None` while it still runs, `None`
    /// again after they were taken, and `None` for a cancelled read, whose entries are dropped
    /// here rather than handed over half read. A folder that could not be opened gives an empty
    /// list here, as [`read`](super::read) does; use [`take_checked`](Self::take_checked) to see
    /// the error.
    ///
    /// A read is handed over once: whichever of the two takes is called first takes it.
    pub fn take(&mut self) -> Option<(PathBuf, Vec<Entry>)> {
        if self.job.cancelled() {
            self.discard_finished();
            return None;
        }
        let entries = self.take_result()?.unwrap_or_default();
        Some((self.dir.clone(), entries))
    }

    /// [`take`](Self::take), with the folder's own error kept: an `Err` says the folder could
    /// not be opened, so the application can tell it from a folder that is empty.
    pub fn take_checked(&mut self) -> Option<(PathBuf, io::Result<Vec<Entry>>)> {
        if self.job.cancelled() {
            self.discard_finished();
            return None;
        }
        Some((self.dir.clone(), self.take_result()?))
    }

    fn take_result(&mut self) -> Option<io::Result<Vec<Entry>>> {
        if let Some(stream) = &mut self.stream
            && let Some(result) = stream.finished.0.take()
        {
            return Some(result);
        }
        self.job.take()
    }

    fn discard_finished(&mut self) {
        if let Some(stream) = &mut self.stream {
            stream.finished.0 = None;
            let mut q = stream.queue.state.lock().unwrap_or_else(|e| e.into_inner());
            q.cancelled = true;
            q.events.clear();
            q.pending_batches = 0;
            stream.queue.space.notify_all();
        }
        self.job.take();
    }

    #[cfg(test)]
    pub(super) fn pending_batches(&self) -> usize {
        self.stream.as_ref().map_or(0, |stream| {
            stream
                .queue
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .pending_batches
        })
    }

    #[cfg(test)]
    pub(super) fn peak_pending_batches(&self) -> usize {
        self.stream.as_ref().map_or(0, |stream| {
            stream
                .queue
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .peak_pending_batches
        })
    }
}

impl Drop for FolderRead {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn drain_queue(queue: &SharedQueue) -> Vec<ReadEvent> {
    let mut q = queue.state.lock().unwrap_or_else(|e| e.into_inner());
    let drained = std::mem::take(&mut q.events);
    q.pending_batches = 0;
    if !drained.is_empty() {
        queue.space.notify_all();
    }
    drained
}

/// Duplicates an `io::Error` so a folder-open failure can be reported both as a streamed
/// [`ReadEvent::Error`] and as the `Err` returned by [`FolderRead::take_checked`].
fn duplicate_io_error(err: &io::Error) -> io::Error {
    if let Some(code) = err.raw_os_error() {
        io::Error::from_raw_os_error(code)
    } else {
        io::Error::new(err.kind(), err.to_string())
    }
}

/// Reads `dir` entry by entry, emitting non-empty batches and per-entry errors as it goes, and
/// returns the full list of entries (or the folder-open error).
fn read_dir_streaming(
    dir: &Path,
    cancel: &dyn Fn() -> bool,
    options: BatchOptions,
    on_batch: &mut dyn FnMut(Vec<Entry>),
    on_error: &mut dyn FnMut(io::Error),
) -> io::Result<Vec<Entry>> {
    read_dir_streaming_with(
        dir,
        cancel,
        options,
        |p| fs::read_dir(p),
        read_entry_checked,
        on_batch,
        on_error,
    )
}

/// Like [`read_dir_streaming`], with directory opening and entry metadata reading supplied by
/// the caller so tests can assert cancellation checks before opening, before each iterator
/// advance, and before each entry's metadata read.
pub(super) fn read_dir_streaming_with<O, I, T, R>(
    dir: &Path,
    cancel: &dyn Fn() -> bool,
    options: BatchOptions,
    open: O,
    mut read_entry: R,
    on_batch: &mut dyn FnMut(Vec<Entry>),
    on_error: &mut dyn FnMut(io::Error),
) -> io::Result<Vec<Entry>>
where
    O: FnOnce(&Path) -> io::Result<I>,
    I: Iterator<Item = io::Result<T>>,
    R: FnMut(&T) -> io::Result<Entry>,
{
    if cancel() {
        return Ok(Vec::new());
    }
    let mut listing = match open(dir) {
        Ok(listing) => listing,
        Err(err) => {
            if !cancel() {
                on_error(duplicate_io_error(&err));
            }
            return Err(err);
        }
    };
    let entries = read_iter_streaming(
        std::iter::from_fn(|| {
            if cancel() {
                return None;
            }
            let item = listing.next()?;
            if cancel() {
                return None;
            }
            Some(item.and_then(|dir_entry| read_entry(&dir_entry)))
        }),
        cancel,
        options,
        &mut Instant::now,
        on_batch,
        on_error,
    );
    Ok(entries)
}

/// Consumes an entry iterator with batch size and best-effort time-slice flushing. Factored out
/// so unit tests can drive time slices with a manual clock and inject mid-read I/O errors
/// deterministically.
pub(super) fn read_iter_streaming<I>(
    mut items: I,
    cancel: &dyn Fn() -> bool,
    options: BatchOptions,
    now: &mut dyn FnMut() -> Instant,
    on_batch: &mut dyn FnMut(Vec<Entry>),
    on_error: &mut dyn FnMut(io::Error),
) -> Vec<Entry>
where
    I: Iterator<Item = io::Result<Entry>>,
{
    let max_entries = options.max_entries().max(1);
    let max_wait = options.max_wait();
    let batch_cap = max_entries.min(4096);
    let mut all = Vec::new();
    let mut batch = Vec::with_capacity(batch_cap);
    let mut batch_started: Option<Instant> = None;

    while !cancel() {
        let Some(result) = items.next() else {
            break;
        };
        if cancel() {
            break;
        }
        match result {
            Ok(entry) => {
                all.push(entry.clone());
                let hit_time = if let Some(limit) = max_wait {
                    let t = now();
                    let started = *batch_started.get_or_insert(t);
                    t.saturating_duration_since(started) >= limit
                } else {
                    false
                };
                batch.push(entry);
                let hit_size = batch.len() >= max_entries;
                if (hit_size || hit_time) && !cancel() {
                    let out = std::mem::replace(&mut batch, Vec::with_capacity(batch_cap));
                    batch_started = None;
                    on_batch(out);
                }
            }
            Err(err) => {
                if !cancel() {
                    on_error(err);
                    // If a partial batch has already waited long enough while an error occurred,
                    // flush it so display is not held up behind slow failing entries.
                    let hit_time = !batch.is_empty()
                        && max_wait.is_some_and(|limit| {
                            batch_started.is_some_and(|started| {
                                now().saturating_duration_since(started) >= limit
                            })
                        });
                    if hit_time && !cancel() {
                        let out = std::mem::replace(&mut batch, Vec::with_capacity(batch_cap));
                        batch_started = None;
                        on_batch(out);
                    }
                }
            }
        }
    }

    if !cancel() && !batch.is_empty() {
        on_batch(batch);
    }
    all
}

#[cfg(test)]
pub(super) mod test_hooks {
    use std::cell::RefCell;

    type Hook = Option<Box<dyn FnOnce()>>;

    thread_local! {
        static AFTER_DRAIN: RefCell<Hook> = const { RefCell::new(None) };
    }

    pub(in crate::dirlist) fn set_after_initial_drain(hook: impl FnOnce() + 'static) {
        AFTER_DRAIN.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(hook));
        });
    }

    pub(super) fn after_initial_drain() {
        if let Some(hook) = AFTER_DRAIN.with(|slot| slot.borrow_mut().take()) {
            hook();
        }
    }
}
