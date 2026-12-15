//! A bounded queue of compact batches. Only the worker owns the scan and its
//! guard. No filesystem call, sort or large deallocation under the queue lock.

use super::{CompactListing, CompactView, Record, Store, recycler};
use crate::dirlist::{BatchOptions, ReadId, StreamHooks, folder_read::next_read_id};
use crate::job::{Cancel, Job};
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

/// Updates from a [`CompactRead`]. Ignore updates from a superseded read by id.
#[non_exhaustive]
pub enum CompactEvent {
    /// A non-empty slice of the scan in folder order, already filtered. Its
    /// `total()` counts even hidden entries; `len()` may therefore be zero.
    Batch(ReadId, CompactListing),
    /// One item could not be listed. The scan continues.
    Error(ReadId, io::Error),
    /// Always last. The sorted view, or a fatal error (including opening the
    /// folder). The worker's hook guard has already been released.
    Complete(ReadId, io::Result<CompactListing>),
}

impl CompactEvent {
    /// The read which produced this update.
    pub fn id(&self) -> ReadId {
        match self {
            Self::Batch(id, _) | Self::Error(id, _) | Self::Complete(id, _) => *id,
        }
    }
}

#[derive(Default)]
struct Queue {
    events: Mutex<Vec<CompactEvent>>,
    space: Condvar,
}

/// A streaming scan and preparation job. Drain on every wake: the worker waits
/// for space once `max_pending_batches` batches or errors are waiting. Drop or
/// cancel releases that wait without joining a potentially blocked OS thread.
pub struct CompactRead {
    id: ReadId,
    queue: Arc<Queue>,
    job: Job<io::Result<CompactListing>>,
}

impl CompactRead {
    /// Starts the scan, returning a thread creation error if it cannot start.
    /// Pass `StreamHooks::new()` for local reads, or the same worker guard as
    /// [`crate::dirlist::FolderRead::start_streaming_with`] for remote reads.
    /// The cheap, non-blocking wake runs on transition to a nonempty queue and
    /// once when the worker exits. As with `FolderRead`, a panicking hook gives
    /// no completion. The caller owns generations and may discard stale wakes.
    pub fn start(
        dir: impl Into<PathBuf>,
        view: CompactView,
        options: BatchOptions,
        wake: impl Fn() + Send + Sync + 'static,
        hooks: StreamHooks,
    ) -> io::Result<Self> {
        let folder = Arc::new(dir.into());
        let id = next_read_id();
        let queue = Arc::new(Queue::default());
        let pending = queue.clone();
        let wake = Arc::new(wake);
        let finished = wake.clone();
        let job = Job::start(
            move || finished(),
            move |cancel, _| {
                let _guard = hooks.on_worker_start.map(|enter| enter());
                recycler()?;
                let send = |event| {
                    let mut events = pending.events.lock().unwrap_or_else(|e| e.into_inner());
                    while events.len() >= options.max_pending_batches() && !cancel.cancelled() {
                        events = pending
                            .space
                            .wait(events)
                            .unwrap_or_else(|e| e.into_inner());
                    }
                    if cancel.cancelled() {
                        return;
                    }
                    let notify = events.is_empty();
                    events.push(event);
                    drop(events);
                    if notify {
                        wake();
                    }
                };
                scan(folder, view, options, id, cancel, send)
            },
        )?;
        Ok(Self { id, queue, job })
    }

    /// Unique across both compact and ordinary reads.
    pub fn id(&self) -> ReadId {
        self.id
    }

    /// Whether the worker is still running, including a blocked cancelled read.
    /// Always drain on wake even if this is still true.
    pub fn running(&self) -> bool {
        self.job.running()
    }

    /// Stop between filesystem calls and discard pending results. A system
    /// call or a sort already under way may finish later on the worker.
    pub fn cancel(&self) {
        self.job.cancel();
        drop(self.drain());
        drop(self.job.take());
    }

    fn drain(&self) -> Vec<CompactEvent> {
        let mut events = self.queue.events.lock().unwrap_or_else(|e| e.into_inner());
        let out = std::mem::take(&mut *events);
        self.queue.space.notify_one();
        out
    }

    /// Take all pending events once. Returns nothing after cancellation.
    pub fn take_events(&mut self) -> Vec<CompactEvent> {
        // Check completion FIRST: after seeing a result the queue is sealed.
        // Otherwise the final wake covers any publication racing the drain.
        let result = self.job.take();
        let mut out = self.drain();
        if self.job.cancelled() {
            return Vec::new();
        }
        if let Some(result) = result {
            out.push(CompactEvent::Complete(self.id, result));
        }
        out
    }
}

impl Drop for CompactRead {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn scan(
    folder: Arc<PathBuf>,
    view: CompactView,
    options: BatchOptions,
    id: ReadId,
    cancel: &Cancel,
    send: impl Fn(CompactEvent),
) -> io::Result<CompactListing> {
    let check = || -> io::Result<()> {
        if cancel.cancelled() {
            Err(io::ErrorKind::Interrupted.into())
        } else {
            Ok(())
        }
    };
    check()?;
    let mut items = fs::read_dir(folder.as_path())?;
    let mut all = Store::default();
    let mut batch = Store::default();
    let mut started = None;
    let flush = |batch| {
        send(CompactEvent::Batch(
            id,
            CompactListing::prepare(folder.clone(), Arc::new(batch), &view, false),
        ))
    };
    loop {
        check()?;
        let Some(item) = items.next() else { break };
        check()?;
        match item.and_then(|item| Ok((item.file_name(), item.metadata()?))) {
            Ok((name, meta)) => {
                let record = Record::scan(&name, &meta);
                all.push(&name, record)?;
                batch.push(&name, record)?;
                if options.max_wait().is_some() {
                    started.get_or_insert_with(Instant::now);
                }
            }
            Err(err) => send(CompactEvent::Error(id, err)),
        }
        if batch.records.len() >= options.max_entries()
            || started
                .zip(options.max_wait())
                .is_some_and(|(start, limit)| start.elapsed() >= limit)
        {
            flush(std::mem::take(&mut batch));
            started = None;
        }
    }
    drop(items);
    check()?;
    if !batch.records.is_empty() {
        flush(batch);
    }
    check()?;
    all.records.shrink_to_fit();
    all.names.shrink_to_fit();
    all.ends.shrink_to_fit();
    all.lower.shrink_to_fit();
    all.raw.shrink_to_fit();
    Ok(CompactListing::prepare(folder, Arc::new(all), &view, true))
}
