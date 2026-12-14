//! Per-volume and single-path worker probes with deadlines and a process-wide thread bound.
//!
//! Every probe (both [`VolumeProbe`] batches and [`PathVolumeQuery`] single-path lookups) runs
//! through a process-wide scheduler capped at [`MAX_LIVE_PROBE_THREADS`] live OS threads:
//!
//! - **Per-target deduplication:** at most one probe per mount root (or per queried path) runs at
//!   a time across the process. Repeated refreshes against a stalled network share attach as
//!   waiters onto the existing in-flight probe instead of spawning additional hung threads.
//! - **No retained batches or wakes:** workers hold only weak waiter handles, which are detached
//!   on timeout, cancellation or drop. An abandoned hung OS call never retains a [`VolumeProbe`],
//!   a [`PathVolumeQuery`] or the caller's `wake` closure, and releases its process-wide thread
//!   slot only when the OS call actually returns.
//! - **Local fast lane:** remote/network probes may occupy at most
//!   `MAX_LIVE_PROBE_THREADS - LOCAL_PROBE_RESERVE` threads, so dead network shares cannot starve
//!   healthy local drives.
//! - **Bounded queueing:** batches larger than the live thread cap queue excess targets and run
//!   them on returning worker threads rather than failing them immediately as unavailable.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::thread;
use std::time::{Duration, Instant};

use super::{Kind, ProbeStatus, Volume, drive_letter_of, platform};

/// Default per-volume probe deadline before a non-answering volume is reported as
/// [`ProbeStatus::NotResponding`].
pub const DEFAULT_PROBE_DEADLINE: Duration = Duration::from_secs(2);

/// Process-wide maximum number of live OS probe threads shared across all [`VolumeProbe`] and
/// [`PathVolumeQuery`] calls.
///
/// Kept under the original name for compatibility; previously a per-batch cap, now enforced
/// across the whole process with abandoned threads holding their slot until they actually exit.
pub const MAX_CONCURRENT_PROBES: usize = 64;

/// Number of live probe thread slots reserved exclusively for non-remote (local) targets so dead
/// network shares can never starve healthy local drives.
pub const LOCAL_PROBE_RESERVE: usize = 16;

/// Maximum number of distinct targets queued while all eligible live probe threads are busy.
const MAX_PENDING_PROBES: usize = 512;

/// Stable key used to deduplicate in-flight and queued probes across the process.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum TargetKey {
    Volume(String),
    Path(String),
}

impl TargetKey {
    fn for_volume(root: &Path) -> TargetKey {
        TargetKey::Volume(normalize_key(root))
    }

    fn for_path(path: &Path) -> TargetKey {
        TargetKey::Path(normalize_key(path))
    }
}

fn normalize_key(path: &Path) -> String {
    if let Some(letter) = drive_letter_of(path) {
        return format!("{letter}:\\");
    }
    if let Some(s) = path.to_str() {
        if s.starts_with(r"\\") {
            return s.trim().trim_end_matches(['\\', '/']).to_ascii_lowercase();
        }
        #[cfg(windows)]
        {
            return s.to_ascii_lowercase();
        }
        #[cfg(not(windows))]
        {
            return s.to_string();
        }
    }
    path.to_string_lossy().into_owned()
}

/// Callback target notified when a deduplicated probe completes. Stored behind a `Weak` inside
/// [`ProbeRegistry`] so abandoned OS calls never retain a batch or wake closure.
trait WaiterSink: Send + Sync {
    fn deliver(&self, slot: usize, result: Result<Volume, ()>);
}

struct Waiter {
    id: u64,
    slot: usize,
    sink: Weak<dyn WaiterSink>,
}

type WorkFn = Box<dyn FnOnce() -> Volume + Send>;

struct PendingTask {
    key: TargetKey,
    is_remote: bool,
    work: WorkFn,
    waiters: Vec<Waiter>,
}

struct RunningTask {
    key: TargetKey,
    is_remote: bool,
    work: WorkFn,
}

struct InFlight {
    waiters: Vec<Waiter>,
}

struct RegistryState {
    max_live: usize,
    max_remote: usize,
    live_threads: usize,
    live_remote_threads: usize,
    in_flight: HashMap<TargetKey, InFlight>,
    pending: VecDeque<PendingTask>,
}

impl RegistryState {
    fn can_start_now(&self, is_remote: bool) -> bool {
        if self.live_threads >= self.max_live {
            return false;
        }
        if is_remote && self.live_remote_threads >= self.max_remote {
            return false;
        }
        true
    }

    fn can_reuse_thread_for(&self, is_remote: bool) -> bool {
        !is_remote || self.live_remote_threads < self.max_remote
    }

    /// Drops dead/cancelled waiters from the pending queue and pops the first eligible task.
    fn pop_next_eligible(&mut self) -> Option<RunningTask> {
        let mut idx = 0;
        while idx < self.pending.len() {
            self.pending[idx]
                .waiters
                .retain(|w| w.sink.strong_count() > 0);
            if self.pending[idx].waiters.is_empty() {
                self.pending.remove(idx);
                continue;
            }
            if self.can_reuse_thread_for(self.pending[idx].is_remote) {
                let task = self.pending.remove(idx)?;
                self.in_flight.insert(
                    task.key.clone(),
                    InFlight {
                        waiters: task.waiters,
                    },
                );
                if task.is_remote {
                    self.live_remote_threads += 1;
                }
                return Some(RunningTask {
                    key: task.key,
                    is_remote: task.is_remote,
                    work: task.work,
                });
            }
            idx += 1;
        }
        None
    }
}

pub(crate) struct ProbeRegistry {
    next_waiter_id: AtomicU64,
    state: Mutex<RegistryState>,
}

static GLOBAL_REGISTRY: OnceLock<Arc<ProbeRegistry>> = OnceLock::new();

fn global_registry() -> Arc<ProbeRegistry> {
    GLOBAL_REGISTRY
        .get_or_init(|| ProbeRegistry::new(MAX_CONCURRENT_PROBES, LOCAL_PROBE_RESERVE))
        .clone()
}

impl ProbeRegistry {
    pub(crate) fn new(max_live: usize, local_reserve: usize) -> Arc<ProbeRegistry> {
        let max_live = max_live.max(1);
        let max_remote = max_live.saturating_sub(local_reserve.min(max_live.saturating_sub(1)));
        Arc::new(ProbeRegistry {
            next_waiter_id: AtomicU64::new(1),
            state: Mutex::new(RegistryState {
                max_live,
                max_remote,
                live_threads: 0,
                live_remote_threads: 0,
                in_flight: HashMap::new(),
                pending: VecDeque::new(),
            }),
        })
    }

    #[cfg(test)]
    pub(crate) fn live_thread_count(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .live_threads
    }

    #[cfg(test)]
    pub(crate) fn in_flight_count(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .in_flight
            .len()
    }

    /// Submits a target probe, deduplicating against already in-flight or queued probes for `key`.
    /// Returns the waiter ticket `(key, id)` if accepted, or `Err(())` if the pending queue itself
    /// overflowed or a thread could not be spawned (the caller should complete the slot as
    /// [`ProbeStatus::Unavailable`]).
    fn submit(
        self: &Arc<Self>,
        key: TargetKey,
        is_remote: bool,
        slot: usize,
        sink: Weak<dyn WaiterSink>,
        work: WorkFn,
    ) -> Result<(TargetKey, u64), ()> {
        let id = self.next_waiter_id.fetch_add(1, Ordering::Relaxed);
        let waiter = Waiter { id, slot, sink };

        let to_spawn = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(entry) = st.in_flight.get_mut(&key) {
                entry.waiters.push(waiter);
                return Ok((key, id));
            }
            if let Some(entry) = st.pending.iter_mut().find(|p| p.key == key) {
                entry.waiters.push(waiter);
                return Ok((key, id));
            }
            if st.can_start_now(is_remote) {
                st.live_threads += 1;
                if is_remote {
                    st.live_remote_threads += 1;
                }
                st.in_flight.insert(
                    key.clone(),
                    InFlight {
                        waiters: vec![waiter],
                    },
                );
                Some(RunningTask {
                    key: key.clone(),
                    is_remote,
                    work,
                })
            } else {
                // Reap any cancelled pending tasks before checking the queue cap.
                st.pending.retain_mut(|p| {
                    p.waiters.retain(|w| w.sink.strong_count() > 0);
                    !p.waiters.is_empty()
                });
                if st.pending.len() >= MAX_PENDING_PROBES {
                    return Err(());
                }
                st.pending.push_back(PendingTask {
                    key: key.clone(),
                    is_remote,
                    work,
                    waiters: vec![waiter],
                });
                None
            }
        };

        if let Some(task) = to_spawn
            && self.spawn_worker(task).is_err()
        {
            return Err(());
        }

        Ok((key, id))
    }

    fn spawn_worker(self: &Arc<Self>, first: RunningTask) -> io::Result<()> {
        let registry = self.clone();
        let key_on_err = first.key.clone();
        let remote_on_err = first.is_remote;
        if let Err(err) = thread::Builder::new()
            .name("mdshared-vol-probe".into())
            .spawn(move || {
                registry.worker_loop(first);
            })
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.in_flight.remove(&key_on_err);
            st.live_threads = st.live_threads.saturating_sub(1);
            if remote_on_err {
                st.live_remote_threads = st.live_remote_threads.saturating_sub(1);
            }
            return Err(err);
        }
        Ok(())
    }

    fn worker_loop(self: Arc<Self>, mut task: RunningTask) {
        loop {
            let mut guard = TaskPanicGuard {
                registry: &self,
                key: Some(task.key.clone()),
                is_remote: task.is_remote,
            };
            let result = (task.work)();
            guard.disarm();

            let (waiters, next) = {
                let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let waiters = st
                    .in_flight
                    .remove(&task.key)
                    .map(|e| e.waiters)
                    .unwrap_or_default();
                if task.is_remote {
                    st.live_remote_threads = st.live_remote_threads.saturating_sub(1);
                }
                let next = st.pop_next_eligible();
                if next.is_none() {
                    st.live_threads = st.live_threads.saturating_sub(1);
                }
                (waiters, next)
            };

            deliver_waiters(waiters, Ok(result));

            match next {
                Some(next_task) => task = next_task,
                None => return,
            }
        }
    }

    fn finish_panicked(self: &Arc<Self>, key: TargetKey, is_remote: bool) {
        let (waiters, replacement) = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let waiters = st
                .in_flight
                .remove(&key)
                .map(|e| e.waiters)
                .unwrap_or_default();
            if is_remote {
                st.live_remote_threads = st.live_remote_threads.saturating_sub(1);
            }
            // This thread is unwinding and will exit. If eligible work is waiting in `pending`,
            // keep the slot accounted for and spawn a replacement thread below.
            if let Some(next_task) = st.pop_next_eligible() {
                (waiters, Some(next_task))
            } else {
                st.live_threads = st.live_threads.saturating_sub(1);
                (waiters, None)
            }
        };

        deliver_waiters(waiters, Err(()));

        if let Some(next_task) = replacement
            && self.spawn_worker(next_task).is_err()
        {
            // Thread spawn failed for the replacement; waiters will hit their deadlines or
            // see `Unavailable` if we fail them here. `spawn_worker` already cleaned up state.
        }
    }

    fn unregister_many(&self, tickets: &[(TargetKey, u64)]) {
        if tickets.is_empty() {
            return;
        }
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        for (key, id) in tickets {
            if let Some(entry) = st.in_flight.get_mut(key) {
                entry.waiters.retain(|w| w.id != *id);
            }
            if let Some(pos) = st.pending.iter().position(|p| &p.key == key) {
                st.pending[pos].waiters.retain(|w| w.id != *id);
                if st.pending[pos].waiters.is_empty() {
                    st.pending.remove(pos);
                }
            }
        }
    }
}

fn deliver_waiters(waiters: Vec<Waiter>, result: Result<Volume, ()>) {
    for waiter in waiters {
        if let Some(sink) = waiter.sink.upgrade() {
            sink.deliver(waiter.slot, result.clone());
        }
    }
}

/// Ensures a panicking worker thread always releases its process-wide slot and notifies waiters.
struct TaskPanicGuard<'a> {
    registry: &'a Arc<ProbeRegistry>,
    key: Option<TargetKey>,
    is_remote: bool,
}

impl TaskPanicGuard<'_> {
    fn disarm(&mut self) {
        self.key = None;
    }
}

impl Drop for TaskPanicGuard<'_> {
    fn drop(&mut self) {
        if let Some(key) = self.key.take() {
            self.registry.finish_panicked(key, self.is_remote);
        }
    }
}

// -----------------------------------------------------------------------------------------------
// VolumeProbe (batch of per-volume probes)
// -----------------------------------------------------------------------------------------------

struct Slot {
    original: Volume,
    ticket: Option<(TargetKey, u64)>,
    finished: bool,
}

struct BatchState {
    slots: Vec<Slot>,
    remaining: usize,
    ready: Vec<Volume>,
    woken: bool,
    cancelled: bool,
}

struct BatchShared {
    registry: Arc<ProbeRegistry>,
    state: Mutex<BatchState>,
    done: Condvar,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl BatchShared {
    fn wake(&self) {
        let _ = catch_unwind(AssertUnwindSafe(|| (self.wake)()));
    }

    fn complete_slot(&self, index: usize, result: Result<Volume, ()>) {
        let should_wake = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.cancelled || state.slots[index].finished {
                return;
            }
            state.slots[index].finished = true;
            state.slots[index].ticket = None;
            state.remaining = state.remaining.saturating_sub(1);
            let vol = match result {
                Ok(v) => v,
                Err(()) => {
                    let mut v = state.slots[index].original.clone();
                    v.status = ProbeStatus::Unavailable;
                    v
                }
            };
            state.ready.push(vol);
            if state.remaining == 0 {
                self.done.notify_all();
            }
            if state.woken {
                false
            } else {
                state.woken = true;
                true
            }
        };
        if should_wake {
            self.wake();
        }
    }

    fn expire_unfinished(&self) {
        let (tickets, should_wake) = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.cancelled || state.remaining == 0 {
                return;
            }
            let mut tickets = Vec::new();
            let mut timed_out = Vec::new();
            for slot in &mut state.slots {
                if !slot.finished {
                    slot.finished = true;
                    if let Some(t) = slot.ticket.take() {
                        tickets.push(t);
                    }
                    let mut vol = slot.original.clone();
                    vol.status = ProbeStatus::NotResponding;
                    timed_out.push(vol);
                }
            }
            state.ready.extend(timed_out);
            state.remaining = 0;
            let should_wake = if state.woken {
                false
            } else {
                state.woken = true;
                true
            };
            (tickets, should_wake)
        };
        self.registry.unregister_many(&tickets);
        if should_wake {
            self.wake();
        }
    }

    fn cancel(&self) {
        let tickets = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.cancelled = true;
            state.remaining = 0;
            state.ready.clear();
            let mut tickets = Vec::new();
            for slot in &mut state.slots {
                if let Some(t) = slot.ticket.take() {
                    tickets.push(t);
                }
            }
            self.done.notify_all();
            tickets
        };
        self.registry.unregister_many(&tickets);
    }
}

impl WaiterSink for BatchShared {
    fn deliver(&self, slot: usize, result: Result<Volume, ()>) {
        self.complete_slot(slot, result);
    }
}

/// Non-blocking per-volume probe batch backed by a process-wide bounded thread pool
/// ([`MAX_CONCURRENT_PROBES`] live threads, with [`LOCAL_PROBE_RESERVE`] reserved for local
/// drives) and per-volume deduplication.
///
/// Fast local volumes finish and arrive via [`take`](Self::take) immediately; slow or hung
/// volumes arrive as [`ProbeStatus::NotResponding`] once the deadline expires. Repeated refreshes
/// against a stalled volume reuse the existing in-flight probe rather than spawning another hung
/// thread. Dropping or cancelling the handle detaches all waiters immediately without blocking on
/// hung OS calls and without retaining this batch or its `wake` closure on abandoned threads.
pub struct VolumeProbe {
    shared: Arc<BatchShared>,
}

impl VolumeProbe {
    /// Starts probing `volumes` with [`DEFAULT_PROBE_DEADLINE`]. `wake` is called from a worker
    /// or the deadline thread when newly finished results are ready to drain with
    /// [`take`](Self::take); it must be cheap, must not block and must not panic.
    pub fn start(
        volumes: Vec<Volume>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<VolumeProbe> {
        Self::start_with_deadline(volumes, DEFAULT_PROBE_DEADLINE, wake)
    }

    /// Starts probing `volumes`, marking any volume whose probe has not completed within
    /// `deadline` as [`ProbeStatus::NotResponding`].
    pub fn start_with_deadline(
        volumes: Vec<Volume>,
        deadline: Duration,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<VolumeProbe> {
        Self::start_with_registry(
            global_registry(),
            volumes,
            deadline,
            wake,
            Arc::new(platform::probe_volume),
        )
    }

    #[cfg(test)]
    pub(crate) fn start_with_prober(
        volumes: Vec<Volume>,
        deadline: Duration,
        wake: impl Fn() + Send + Sync + 'static,
        prober: Arc<dyn Fn(Volume) -> Volume + Send + Sync>,
    ) -> io::Result<VolumeProbe> {
        Self::start_with_registry(
            ProbeRegistry::new(MAX_CONCURRENT_PROBES, LOCAL_PROBE_RESERVE),
            volumes,
            deadline,
            wake,
            prober,
        )
    }

    pub(crate) fn start_with_registry(
        registry: Arc<ProbeRegistry>,
        volumes: Vec<Volume>,
        deadline: Duration,
        wake: impl Fn() + Send + Sync + 'static,
        prober: Arc<dyn Fn(Volume) -> Volume + Send + Sync>,
    ) -> io::Result<VolumeProbe> {
        let count = volumes.len();
        let slots: Vec<Slot> = volumes
            .into_iter()
            .map(|vol| Slot {
                original: vol,
                ticket: None,
                finished: false,
            })
            .collect();

        let shared = Arc::new(BatchShared {
            registry: registry.clone(),
            state: Mutex::new(BatchState {
                slots,
                remaining: count,
                ready: Vec::new(),
                woken: false,
                cancelled: false,
            }),
            done: Condvar::new(),
            wake: Box::new(wake),
        });

        if count == 0 {
            return Ok(VolumeProbe { shared });
        }

        // Start the batch deadline watchdog before submitting work so the deadline always holds.
        let watch_shared = shared.clone();
        if let Err(err) = thread::Builder::new()
            .name("mdshared-vol-deadline".into())
            .spawn(move || {
                let end = Instant::now() + deadline;
                let mut state = watch_shared.state.lock().unwrap_or_else(|e| e.into_inner());
                while !state.cancelled && state.remaining > 0 {
                    let now = Instant::now();
                    if now >= end {
                        break;
                    }
                    let (next, _) = watch_shared
                        .done
                        .wait_timeout(state, end - now)
                        .unwrap_or_else(|e| e.into_inner());
                    state = next;
                }
                let should_expire = !state.cancelled && state.remaining > 0;
                drop(state);
                if should_expire {
                    watch_shared.expire_unfinished();
                }
            })
        {
            shared.cancel();
            return Err(err);
        }

        let sink_arc: Arc<dyn WaiterSink> = shared.clone();
        for index in 0..count {
            let vol = {
                let state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
                if state.cancelled || state.slots[index].finished {
                    continue;
                }
                state.slots[index].original.clone()
            };
            let key = TargetKey::for_volume(&vol.root);
            let is_remote = vol.is_remote();
            let worker_prober = prober.clone();
            let submitted = registry.submit(
                key,
                is_remote,
                index,
                Arc::downgrade(&sink_arc),
                Box::new(move || (worker_prober)(vol)),
            );
            match submitted {
                Ok(ticket) => {
                    let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
                    if state.cancelled || state.slots[index].finished {
                        drop(state);
                        registry.unregister_many(&[ticket]);
                    } else {
                        state.slots[index].ticket = Some(ticket);
                    }
                }
                Err(()) => {
                    shared.complete_slot(index, Err(()));
                }
            }
        }

        Ok(VolumeProbe { shared })
    }

    /// True while at least one volume has neither finished nor reached its deadline (and the
    /// probe has not been cancelled).
    pub fn running(&self) -> bool {
        let state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        !state.cancelled && state.remaining > 0
    }

    /// Number of volumes still being probed. Zero once all have finished, timed out or been
    /// cancelled.
    pub fn pending(&self) -> usize {
        let state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.cancelled { 0 } else { state.remaining }
    }

    /// Drains all volume results that have finished (or timed out as
    /// [`ProbeStatus::NotResponding`]) since the last call, and re-arms the wake.
    pub fn take(&self) -> Vec<Volume> {
        let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        state.woken = false;
        std::mem::take(&mut state.ready)
    }

    /// Cancels delivery of any unfinished volume probes, detaches all waiters from the shared
    /// probe registry and wakes the deadline thread to exit. Does not block on hung OS calls.
    pub fn cancel(&self) {
        self.shared.cancel();
    }
}

impl Drop for VolumeProbe {
    fn drop(&mut self) {
        self.cancel();
    }
}

// -----------------------------------------------------------------------------------------------
// PathVolumeQuery (single-path probe sharing the same process-wide bound)
// -----------------------------------------------------------------------------------------------

struct PathQueryState {
    finished: bool,
    cancelled: bool,
    ticket: Option<(TargetKey, u64)>,
    result: Option<Volume>,
}

struct PathQueryShared {
    registry: Arc<ProbeRegistry>,
    path: PathBuf,
    state: Mutex<PathQueryState>,
    done: Condvar,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl PathQueryShared {
    fn wake(&self) {
        let _ = catch_unwind(AssertUnwindSafe(|| (self.wake)()));
    }

    fn finish(&self, volume: Volume, unregister: bool) {
        let (ticket, should_wake) = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.cancelled || state.finished {
                return;
            }
            state.finished = true;
            state.result = Some(volume);
            let ticket = if unregister {
                state.ticket.take()
            } else {
                state.ticket = None;
                None
            };
            self.done.notify_all();
            (ticket, true)
        };
        if let Some(t) = ticket {
            self.registry.unregister_many(&[t]);
        }
        if should_wake {
            self.wake();
        }
    }

    fn cancel(&self) {
        let ticket = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.cancelled = true;
            state.finished = true;
            state.result = None;
            let ticket = state.ticket.take();
            self.done.notify_all();
            ticket
        };
        if let Some(t) = ticket {
            self.registry.unregister_many(&[t]);
        }
    }
}

impl WaiterSink for PathQueryShared {
    fn deliver(&self, _slot: usize, result: Result<Volume, ()>) {
        let vol = match result {
            Ok(v) => v,
            Err(()) => fallback_volume_for_path(&self.path, ProbeStatus::Unavailable),
        };
        self.finish(vol, false);
    }
}

/// Non-blocking, deadline-bounded query for the single volume containing a given file or folder
/// path (for example, to draw a free-space bar for one folder without ever stalling on a dead
/// network share). Shares the process-wide probe thread cap and per-target deduplication with
/// [`VolumeProbe`].
pub struct PathVolumeQuery {
    shared: Arc<PathQueryShared>,
}

impl PathVolumeQuery {
    /// Starts querying the volume containing `path` with [`DEFAULT_PROBE_DEADLINE`]. `wake` is
    /// called once when the result is ready (or when the deadline expires with
    /// [`ProbeStatus::NotResponding`]).
    pub fn start(
        path: impl Into<PathBuf>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<PathVolumeQuery> {
        Self::start_with_deadline(path, DEFAULT_PROBE_DEADLINE, wake)
    }

    /// Starts querying the volume containing `path`, timing out as [`ProbeStatus::NotResponding`]
    /// after `deadline`.
    pub fn start_with_deadline(
        path: impl Into<PathBuf>,
        deadline: Duration,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<PathVolumeQuery> {
        let path = path.into();
        let is_remote = platform::is_remote_path(&path);
        Self::start_with_registry(
            global_registry(),
            path,
            is_remote,
            deadline,
            wake,
            Box::new(platform::probe_path),
        )
    }

    #[cfg(test)]
    pub(crate) fn start_with_prober(
        path: impl Into<PathBuf>,
        deadline: Duration,
        wake: impl Fn() + Send + Sync + 'static,
        prober: Box<dyn FnOnce(&Path) -> Volume + Send>,
    ) -> io::Result<PathVolumeQuery> {
        let path = path.into();
        let is_remote = unc_share_root(&path).is_some();
        Self::start_with_registry(
            ProbeRegistry::new(MAX_CONCURRENT_PROBES, LOCAL_PROBE_RESERVE),
            path,
            is_remote,
            deadline,
            wake,
            prober,
        )
    }

    pub(crate) fn start_with_registry(
        registry: Arc<ProbeRegistry>,
        path: PathBuf,
        is_remote: bool,
        deadline: Duration,
        wake: impl Fn() + Send + Sync + 'static,
        prober: Box<dyn FnOnce(&Path) -> Volume + Send>,
    ) -> io::Result<PathVolumeQuery> {
        let shared = Arc::new(PathQueryShared {
            registry: registry.clone(),
            path: path.clone(),
            state: Mutex::new(PathQueryState {
                finished: false,
                cancelled: false,
                ticket: None,
                result: None,
            }),
            done: Condvar::new(),
            wake: Box::new(wake),
        });

        let watch_shared = shared.clone();
        if let Err(err) = thread::Builder::new()
            .name("mdshared-vol-path-deadline".into())
            .spawn(move || {
                let end = Instant::now() + deadline;
                let mut state = watch_shared.state.lock().unwrap_or_else(|e| e.into_inner());
                while !state.cancelled && !state.finished {
                    let now = Instant::now();
                    if now >= end {
                        break;
                    }
                    let (next, _) = watch_shared
                        .done
                        .wait_timeout(state, end - now)
                        .unwrap_or_else(|e| e.into_inner());
                    state = next;
                }
                let expired = !state.cancelled && !state.finished;
                drop(state);
                if expired {
                    let vol =
                        fallback_volume_for_path(&watch_shared.path, ProbeStatus::NotResponding);
                    watch_shared.finish(vol, true);
                }
            })
        {
            shared.cancel();
            return Err(err);
        }

        let sink_arc: Arc<dyn WaiterSink> = shared.clone();
        let key = TargetKey::for_path(&path);
        let submitted = registry.submit(
            key,
            is_remote,
            0,
            Arc::downgrade(&sink_arc),
            Box::new(move || prober(&path)),
        );
        match submitted {
            Ok(ticket) => {
                let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
                if state.cancelled || state.finished {
                    drop(state);
                    registry.unregister_many(&[ticket]);
                } else {
                    state.ticket = Some(ticket);
                }
            }
            Err(()) => {
                shared.finish(
                    fallback_volume_for_path(&shared.path, ProbeStatus::Unavailable),
                    false,
                );
            }
        }

        Ok(PathVolumeQuery { shared })
    }

    /// The path passed to [`start`](Self::start).
    pub fn path(&self) -> &Path {
        &self.shared.path
    }

    /// True while the query has neither completed nor reached its deadline (and has not been
    /// cancelled).
    pub fn running(&self) -> bool {
        let state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        !state.cancelled && !state.finished
    }

    /// Cancels delivery of the result, detaches from the shared probe registry and wakes the
    /// deadline thread to exit. Does not block on hung OS calls.
    pub fn cancel(&self) {
        self.shared.cancel();
    }

    /// Takes the queried [`Volume`] once finished (or timed out as [`ProbeStatus::NotResponding`]).
    /// Returns `None` while still running, after already taken, or if cancelled.
    pub fn take(&mut self) -> Option<Volume> {
        let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.cancelled {
            state.result = None;
            return None;
        }
        state.result.take()
    }
}

impl Drop for PathVolumeQuery {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Builds a best-effort [`Volume`] skeleton from `path` without doing any I/O, used when a
/// [`PathVolumeQuery`] times out or panics before the OS returns a mount root.
pub(crate) fn fallback_volume_for_path(path: &Path, status: ProbeStatus) -> Volume {
    if let Some(unc) = unc_share_root(path) {
        let root = PathBuf::from(format!("{unc}\\"));
        return Volume {
            root,
            letter: None,
            kind: Kind::Network,
            label: None,
            file_system: None,
            space: None,
            guid: None,
            remote_target: Some(unc),
            status,
        };
    }
    if let Some(letter) = leading_drive_letter(path) {
        let root = PathBuf::from(format!("{letter}:\\"));
        return Volume {
            root,
            letter: Some(letter),
            kind: Kind::Unknown,
            label: None,
            file_system: None,
            space: None,
            guid: None,
            remote_target: None,
            status,
        };
    }
    let letter = drive_letter_of(path);
    Volume {
        root: path.to_path_buf(),
        letter,
        kind: Kind::Unknown,
        label: None,
        file_system: None,
        space: None,
        guid: None,
        remote_target: None,
        status,
    }
}

/// Extracts `\\server\share` from a Windows UNC path (including `\\?\UNC\server\share\...`).
pub(crate) fn unc_share_root(path: &Path) -> Option<String> {
    let s = path.to_str()?;
    let rest = if let Some(r) = s.strip_prefix(r"\\?\UNC\") {
        r
    } else if let Some(r) = s.strip_prefix(r"\\?\unc\") {
        r
    } else {
        let r = s.strip_prefix(r"\\")?;
        if r.starts_with("?\\") || r.starts_with(".\\") {
            return None;
        }
        r
    };
    let mut parts = rest.split(['\\', '/']).filter(|p| !p.is_empty());
    let server = parts.next()?;
    let share = parts.next()?;
    Some(format!(r"\\{server}\{share}"))
}

/// Extracts the leading Windows drive letter from any path such as `C:\Users\me` or `\\?\D:\foo`.
pub(crate) fn leading_drive_letter(path: &Path) -> Option<char> {
    let s = path.to_str()?;
    let s = s.strip_prefix(r"\\?\").unwrap_or(s);
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        Some((bytes[0] as char).to_ascii_uppercase())
    } else {
        None
    }
}
