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
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

static NEXT_READ_ID: AtomicU64 = AtomicU64::new(1);

fn next_read_id() -> ReadId {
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
/// its first entry. Empty batches are never emitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatchOptions {
    max_entries: usize,
    max_wait: Option<Duration>,
}

impl BatchOptions {
    /// Default maximum number of entries in one streamed batch.
    pub const DEFAULT_MAX_ENTRIES: usize = 512;

    /// Default time slice before flushing a partial batch.
    pub const DEFAULT_MAX_WAIT: Duration = Duration::from_millis(16);

    /// Default streaming options: up to 512 entries per batch, or 16 ms since the batch's first
    /// entry.
    pub const fn new() -> BatchOptions {
        BatchOptions {
            max_entries: Self::DEFAULT_MAX_ENTRIES,
            max_wait: Some(Self::DEFAULT_MAX_WAIT),
        }
    }

    /// Sets the maximum number of entries in one batch. A value of `0` is treated as `1` so a
    /// streaming read always makes progress without emitting empty batches.
    pub const fn with_max_entries(mut self, max_entries: usize) -> BatchOptions {
        self.max_entries = if max_entries == 0 { 1 } else { max_entries };
        self
    }

    /// Sets the maximum time to hold a partial batch before flushing it, or `None` to flush only
    /// when `max_entries` is reached (and once when the read ends).
    pub const fn with_max_wait(mut self, max_wait: Option<Duration>) -> BatchOptions {
        self.max_wait = max_wait;
        self
    }

    /// Maximum number of entries in one batch (at least `1`).
    pub const fn max_entries(&self) -> usize {
        self.max_entries
    }

    /// Maximum time to hold a partial batch before flushing it, if any.
    pub const fn max_wait(&self) -> Option<Duration> {
        self.max_wait
    }
}

impl Default for BatchOptions {
    fn default() -> BatchOptions {
        BatchOptions::new()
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

/// Shared streaming state held only by a [`FolderRead`] started with
/// [`FolderRead::start_streaming`].
struct StreamState {
    events: Arc<Mutex<Vec<ReadEvent>>>,
    /// Holds the finished full-listing result once [`FolderRead::take_events`] has observed the
    /// worker's completion and emitted [`ReadEvent::Complete`], so a subsequent
    /// [`FolderRead::take`] or [`FolderRead::take_checked`] always finds it immediately.
    finished: Option<io::Result<Vec<Entry>>>,
    complete_sent: bool,
}

/// A folder read on a worker thread, whose entries the window takes when they are ready.
///
/// [`FolderRead::start`] makes the thread; the wake it is given is called once when the work
/// ends, so the window can ask [`FolderRead::take`] or [`FolderRead::take_checked`] then.
/// [`FolderRead::start_streaming`] opts into incremental batches: the wake is also called as
/// batches or errors arrive, the window drains them with [`FolderRead::take_events`], and once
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
    /// `wake` is called from the worker thread whenever a batch or error is queued and once more
    /// when the read finishes; it must be cheap, must not block on anything the caller holds, and
    /// must not panic. Call [`take_events`](Self::take_events) after each wake to drain batches,
    /// errors and the final [`ReadEvent::Complete`], after which [`take`](Self::take) or
    /// [`take_checked`](Self::take_checked) returns the full listing as usual.
    ///
    /// The error is the thread's, when one cannot be made: nothing was read then.
    pub fn start_streaming(
        dir: impl Into<PathBuf>,
        options: BatchOptions,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<FolderRead> {
        let dir = dir.into();
        let for_work = dir.clone();
        Self::start_streaming_with(
            dir,
            options,
            wake,
            move |cancel, opts, on_batch, on_error| {
                read_dir_streaming(&for_work, cancel, opts, on_batch, on_error)
            },
        )
    }

    /// Shared implementation for [`start_streaming`](Self::start_streaming) and deterministic
    /// tests that supply a controlled reader.
    pub(super) fn start_streaming_with<F>(
        dir: PathBuf,
        options: BatchOptions,
        wake: impl Fn() + Send + Sync + 'static,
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
        let events = Arc::new(Mutex::new(Vec::new()));
        let queue = events.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let worker_wake = wake.clone();
        let job_wake = move || wake();
        let job = Job::start(job_wake, move |cancel, _| {
            let is_cancelled = || cancel.cancelled();
            let mut on_batch = |entries: Vec<Entry>| {
                if is_cancelled() || entries.is_empty() {
                    return;
                }
                let pushed = {
                    let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                    if is_cancelled() {
                        false
                    } else {
                        q.push(ReadEvent::Batch { id, entries });
                        true
                    }
                };
                if pushed && !is_cancelled() {
                    worker_wake();
                }
            };
            let mut on_error = |error: io::Error| {
                if is_cancelled() {
                    return;
                }
                let pushed = {
                    let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                    if is_cancelled() {
                        false
                    } else {
                        q.push(ReadEvent::Error { id, error });
                        true
                    }
                };
                if pushed && !is_cancelled() {
                    worker_wake();
                }
            };
            work(&is_cancelled, options, &mut on_batch, &mut on_error)
        })?;
        Ok(FolderRead {
            id,
            dir,
            job,
            stream: Some(StreamState {
                events,
                finished: None,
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

    /// Asks the read to stop. It returns at once and the read stops between two entries; any
    /// queued batches and entries it had read are thrown away, so neither
    /// [`take_events`](Self::take_events) nor [`take`](Self::take) gives anything.
    pub fn cancel(&self) {
        self.job.cancel();
        if let Some(stream) = &self.stream {
            stream
                .events
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clear();
        }
    }

    /// Drains any streamed batches, errors and the final [`ReadEvent::Complete`] produced since
    /// the last call.
    ///
    /// Returns an empty list for a read started with [`FolderRead::start`] (non-streaming), while
    /// nothing new has arrived, after [`ReadEvent::Complete`] has already been returned, or once
    /// the read has been cancelled.
    ///
    /// When [`ReadEvent::Complete`] is present in the returned events, the full listing is
    /// already in place for [`take`](Self::take) or [`take_checked`](Self::take_checked).
    pub fn take_events(&mut self) -> Vec<ReadEvent> {
        let Some(stream) = &mut self.stream else {
            return Vec::new();
        };
        if self.job.cancelled() {
            stream
                .events
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clear();
            stream.finished = None;
            self.job.take();
            return Vec::new();
        }
        let mut out = std::mem::take(&mut *stream.events.lock().unwrap_or_else(|e| e.into_inner()));
        if !stream.complete_sent {
            let result = self.job.take().or_else(|| {
                if !self.job.running() {
                    self.job.take()
                } else {
                    None
                }
            });
            if let Some(result) = result {
                // Drain once more after the job's result appeared so any final batch pushed right
                // before the worker returned always precedes `Complete`.
                let mut tail =
                    std::mem::take(&mut *stream.events.lock().unwrap_or_else(|e| e.into_inner()));
                out.append(&mut tail);
                let total = result.as_ref().map_or(0, Vec::len);
                stream.finished = Some(result);
                stream.complete_sent = true;
                out.push(ReadEvent::Complete { id: self.id, total });
            } else if !self.job.running() {
                // The worker panicked or the caller already took the result via `take()`.
                stream.complete_sent = true;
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
            && let Some(result) = stream.finished.take()
        {
            return Some(result);
        }
        self.job.take()
    }

    fn discard_finished(&mut self) {
        if let Some(stream) = &mut self.stream {
            stream.finished = None;
            stream
                .events
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clear();
        }
        self.job.take();
    }
}

impl Drop for FolderRead {
    fn drop(&mut self) {
        self.job.cancel();
    }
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
    if cancel() {
        return Ok(Vec::new());
    }
    let listing = match fs::read_dir(dir) {
        Ok(listing) => listing,
        Err(err) => {
            if !cancel() {
                on_error(duplicate_io_error(&err));
            }
            return Err(err);
        }
    };
    let entries = read_iter_streaming(
        listing.map(|item| item.and_then(|dir_entry| read_entry_checked(&dir_entry))),
        cancel,
        options,
        &mut Instant::now,
        on_batch,
        on_error,
    );
    Ok(entries)
}

/// Consumes an entry iterator with batch size and time-slice flushing. Factored out so unit tests
/// can drive time slices with a manual clock and inject mid-read I/O errors deterministically.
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
