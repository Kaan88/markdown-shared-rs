//! Per-volume and single-path worker probes with deadlines.
//!
//! Each volume runs on its own worker thread so a dead network share or slow optical drive never
//! holds up other volumes or the caller's UI thread. One lightweight watchdog thread enforces the
//! deadline for a batch and marks still-running probes as [`ProbeStatus::NotResponding`] without
//! waiting for hung kernel calls.

use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::{Kind, ProbeStatus, Volume, drive_letter_of, platform};

/// Default per-volume probe deadline before a non-answering volume is reported as
/// [`ProbeStatus::NotResponding`].
pub const DEFAULT_PROBE_DEADLINE: Duration = Duration::from_secs(2);

/// Maximum number of concurrent per-volume worker threads started by a single [`VolumeProbe`].
/// Any volumes beyond this cap are reported immediately with [`ProbeStatus::Unavailable`] so an
/// unusual mount table cannot exhaust OS threads.
pub const MAX_CONCURRENT_PROBES: usize = 64;

struct Slot {
    original: Volume,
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
    state: Mutex<BatchState>,
    done: Condvar,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl BatchShared {
    fn wake(&self) {
        let _ = catch_unwind(AssertUnwindSafe(|| (self.wake)()));
    }

    fn complete_slot(&self, index: usize, result: Volume) {
        let should_wake = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.cancelled || state.slots[index].finished {
                return;
            }
            state.slots[index].finished = true;
            state.remaining = state.remaining.saturating_sub(1);
            state.ready.push(result);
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
        let should_wake = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.cancelled || state.remaining == 0 {
                return;
            }
            let mut timed_out = Vec::new();
            for slot in &mut state.slots {
                if !slot.finished {
                    slot.finished = true;
                    let mut vol = slot.original.clone();
                    vol.status = ProbeStatus::NotResponding;
                    timed_out.push(vol);
                }
            }
            state.ready.extend(timed_out);
            state.remaining = 0;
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
}

/// Ensures a panicking worker never leaves its slot stuck in `running` forever.
struct SlotPanicGuard {
    shared: Arc<BatchShared>,
    index: usize,
    fallback: Option<Volume>,
}

impl SlotPanicGuard {
    fn disarm(&mut self) {
        self.fallback = None;
    }
}

impl Drop for SlotPanicGuard {
    fn drop(&mut self) {
        if let Some(mut vol) = self.fallback.take() {
            vol.status = ProbeStatus::Unavailable;
            self.shared.complete_slot(self.index, vol);
        }
    }
}

/// Non-blocking per-volume probe batch: spawns one worker thread per volume (up to
/// [`MAX_CONCURRENT_PROBES`]) and enforces a deadline so hung network or optical drives report
/// [`ProbeStatus::NotResponding`] without blocking fast drives or the caller.
///
/// Fast local volumes finish and arrive via [`take`](Self::take) immediately; slow or hung
/// volumes arrive as [`ProbeStatus::NotResponding`] once the deadline expires. Dropping the
/// handle cancels delivery of any remaining results without blocking on hung OS calls.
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
        Self::start_with_prober(volumes, deadline, wake, Arc::new(platform::probe_volume))
    }

    pub(crate) fn start_with_prober(
        volumes: Vec<Volume>,
        deadline: Duration,
        wake: impl Fn() + Send + Sync + 'static,
        prober: Arc<dyn Fn(Volume) -> Volume + Send + Sync>,
    ) -> io::Result<VolumeProbe> {
        let mut slots = Vec::with_capacity(volumes.len());
        let mut overflow = Vec::new();
        for (idx, vol) in volumes.into_iter().enumerate() {
            if idx < MAX_CONCURRENT_PROBES {
                slots.push(Slot {
                    original: vol,
                    finished: false,
                });
            } else {
                let mut unavailable = vol;
                unavailable.status = ProbeStatus::Unavailable;
                overflow.push(unavailable);
            }
        }
        let active_count = slots.len();
        let has_overflow = !overflow.is_empty();
        let shared = Arc::new(BatchShared {
            state: Mutex::new(BatchState {
                slots,
                remaining: active_count,
                ready: overflow,
                woken: false,
                cancelled: false,
            }),
            done: Condvar::new(),
            wake: Box::new(wake),
        });

        if active_count == 0 {
            if has_overflow {
                let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
                state.woken = true;
                drop(state);
                shared.wake();
            }
            return Ok(VolumeProbe { shared });
        }

        // Start the single watchdog thread before workers so the deadline is always enforced.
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
            let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
            state.cancelled = true;
            state.remaining = 0;
            return Err(err);
        }

        for index in 0..active_count {
            let vol = {
                let state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
                state.slots[index].original.clone()
            };
            let worker_shared = shared.clone();
            let worker_prober = prober.clone();
            let fallback = vol.clone();
            if thread::Builder::new()
                .name("mdshared-vol-probe".into())
                .spawn(move || {
                    let mut guard = SlotPanicGuard {
                        shared: worker_shared.clone(),
                        index,
                        fallback: Some(fallback),
                    };
                    let probed = (worker_prober)(vol);
                    guard.disarm();
                    worker_shared.complete_slot(index, probed);
                })
                .is_err()
            {
                let mut unavailable = {
                    let state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
                    state.slots[index].original.clone()
                };
                unavailable.status = ProbeStatus::Unavailable;
                shared.complete_slot(index, unavailable);
            }
        }

        if has_overflow {
            let should_wake = {
                let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
                if !state.cancelled && !state.ready.is_empty() && !state.woken {
                    state.woken = true;
                    true
                } else {
                    false
                }
            };
            if should_wake {
                shared.wake();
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

    /// Cancels delivery of any unfinished volume probes and wakes the deadline thread to exit.
    /// Does not block on hung OS calls.
    pub fn cancel(&self) {
        let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        state.cancelled = true;
        state.remaining = 0;
        state.ready.clear();
        self.shared.done.notify_all();
    }
}

impl Drop for VolumeProbe {
    fn drop(&mut self) {
        self.cancel();
    }
}

struct PathQueryState {
    finished: bool,
    cancelled: bool,
    result: Option<Volume>,
}

struct PathQueryShared {
    path: PathBuf,
    state: Mutex<PathQueryState>,
    done: Condvar,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl PathQueryShared {
    fn wake(&self) {
        let _ = catch_unwind(AssertUnwindSafe(|| (self.wake)()));
    }

    fn finish(&self, volume: Volume) {
        let should_wake = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.cancelled || state.finished {
                return;
            }
            state.finished = true;
            state.result = Some(volume);
            self.done.notify_all();
            true
        };
        if should_wake {
            self.wake();
        }
    }
}

struct PathPanicGuard {
    shared: Arc<PathQueryShared>,
    armed: bool,
}

impl Drop for PathPanicGuard {
    fn drop(&mut self) {
        if self.armed {
            self.shared.finish(fallback_volume_for_path(
                &self.shared.path,
                ProbeStatus::Unavailable,
            ));
        }
    }
}

/// Non-blocking, deadline-bounded query for the single volume containing a given file or folder
/// path (for example, to draw a free-space bar for one folder without ever stalling on a dead
/// network share).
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
        Self::start_with_prober(path, deadline, wake, Box::new(platform::probe_path))
    }

    pub(crate) fn start_with_prober(
        path: impl Into<PathBuf>,
        deadline: Duration,
        wake: impl Fn() + Send + Sync + 'static,
        prober: Box<dyn FnOnce(&Path) -> Volume + Send>,
    ) -> io::Result<PathVolumeQuery> {
        let path = path.into();
        let shared = Arc::new(PathQueryShared {
            path,
            state: Mutex::new(PathQueryState {
                finished: false,
                cancelled: false,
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
                    watch_shared.finish(vol);
                }
            })
        {
            let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
            state.cancelled = true;
            state.finished = true;
            return Err(err);
        }

        let worker_shared = shared.clone();
        if let Err(err) = thread::Builder::new()
            .name("mdshared-vol-path".into())
            .spawn(move || {
                let mut guard = PathPanicGuard {
                    shared: worker_shared.clone(),
                    armed: true,
                };
                let volume = prober(&worker_shared.path);
                guard.armed = false;
                worker_shared.finish(volume);
            })
        {
            let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
            state.cancelled = true;
            state.finished = true;
            shared.done.notify_all();
            return Err(err);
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

    /// Cancels delivery of the result and wakes the deadline thread to exit. Does not block on
    /// hung OS calls.
    pub fn cancel(&self) {
        let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        state.cancelled = true;
        state.finished = true;
        state.result = None;
        self.shared.done.notify_all();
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
