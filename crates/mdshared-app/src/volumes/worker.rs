//! Per-volume and single-path worker probes with deadlines, mount-generation deduplication,
//! per-volume concurrency caps, and a process-wide thread bound.
//!
//! Every probe (both [`VolumeProbe`] batches and [`PathVolumeQuery`] single-path lookups) runs
//! through a process-wide scheduler capped at [`MAX_CONCURRENT_PROBES`] live OS threads:
//!
//! - **In-memory mount snapshot (no caller-thread I/O):** [`enumerate_fast`] and completed probes
//!   update a lightweight in-memory mount table tracking each mount's root, [`Kind`] and
//!   monotonic generation. [`PathVolumeQuery::start`] maps paths to their volume purely from this
//!   snapshot and path syntax, never calling filesystem or drive APIs on the caller thread.
//! - **Fixed-local fast lane:** only known [`Kind::Fixed`] local volumes may use the
//!   [`LOCAL_PROBE_RESERVE`] reserved slots. Network, removable, optical, RAM-disk and
//!   unclassified targets share the non-reserved pool (`MAX_CONCURRENT_PROBES -
//!   LOCAL_PROBE_RESERVE`) and can never starve healthy fixed local drives.
//! - **Per-volume concurrency cap:** at most [`MAX_IN_FLIGHT_PER_VOLUME`] live probe runs per
//!   active `(volume, generation)` at a time, so querying dozens of directories on one stalled
//!   NFS, SMB, USB or optical mount occupies at most one worker thread while further queries wait
//!   in the queue (or time out cleanly).
//! - **Generation- and kind-scoped deduplication:** deduplication keys include the mount's
//!   generation (bumped on removal, replacement or kind change) and freshly detected [`Kind`].
//!   A replacement drive on the same letter never attaches to a hung probe for the previous
//!   volume; obsolete-generation workers keep counting against the global thread cap until they
//!   return, and their results are discarded.
//! - **No retained batches or wakes:** workers hold only weak waiter handles, which are detached
//!   on timeout, cancellation or drop.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::thread;
use std::time::{Duration, Instant};

use super::{Kind, ProbeStatus, Volume, VolumeEvent, drive_letter_of, platform};

/// Default per-volume probe deadline before a non-answering volume is reported as
/// [`ProbeStatus::NotResponding`].
pub const DEFAULT_PROBE_DEADLINE: Duration = Duration::from_secs(2);

/// Process-wide maximum number of live OS probe threads shared across all [`VolumeProbe`] and
/// [`PathVolumeQuery`] calls.
pub const MAX_CONCURRENT_PROBES: usize = 64;

/// Number of live probe thread slots reserved exclusively for known [`Kind::Fixed`] local
/// volumes so stalled network, removable, optical or unclassified targets cannot starve them.
pub const LOCAL_PROBE_RESERVE: usize = 16;

/// Maximum number of concurrent live probe threads allowed per active `(volume, generation)`.
pub const MAX_IN_FLIGHT_PER_VOLUME: usize = 1;

/// Maximum number of distinct targets queued while all eligible live probe threads are busy.
const MAX_PENDING_PROBES: usize = 512;

// -----------------------------------------------------------------------------------------------
// In-memory mount snapshot (no I/O)
// -----------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct KnownMount {
    root: PathBuf,
    root_key: String,
    kind: Kind,
    generation: u64,
}

#[derive(Default)]
struct MountSnapshot {
    next_gen: u64,
    active: HashMap<String, KnownMount>,
    /// Last known generation per root key, retained after removal so a mount returning on the
    /// same letter gets a strictly newer generation than any hung probe from before removal.
    last_gen: HashMap<String, u64>,
}

impl MountSnapshot {
    fn bump_gen(&mut self) -> u64 {
        self.next_gen = self.next_gen.saturating_add(1).max(1);
        self.next_gen
    }

    fn record_fast(&mut self, volumes: &[Volume]) {
        let mut present = HashMap::with_capacity(volumes.len());
        for vol in volumes {
            let key = normalize_key(&vol.root);
            present.insert(key, (vol.root.clone(), vol.kind));
        }

        // Any previously active mount that disappeared gets its generation bumped on removal.
        let removed_keys: Vec<String> = self
            .active
            .keys()
            .filter(|k| !present.contains_key(*k))
            .cloned()
            .collect();
        for key in removed_keys {
            self.active.remove(&key);
            let g = self.bump_gen();
            self.last_gen.insert(key, g);
        }

        for (key, (root, kind)) in present {
            let needs_new_gen = match self.active.get(&key) {
                Some(existing) => existing.kind != kind,
                None => true,
            };
            let generation = if needs_new_gen {
                self.bump_gen()
            } else {
                self.active[&key].generation
            };
            self.last_gen.insert(key.clone(), generation);
            self.active.insert(
                key.clone(),
                KnownMount {
                    root,
                    root_key: key,
                    kind,
                    generation,
                },
            );
        }
    }

    fn notify_event(&mut self, event: &VolumeEvent) {
        match event {
            VolumeEvent::Arrived { root, .. } | VolumeEvent::Removed { root, .. } => {
                if let Some(r) = root {
                    let key = normalize_key(r);
                    self.active.remove(&key);
                    let g = self.bump_gen();
                    self.last_gen.insert(key, g);
                } else {
                    self.bump_all();
                }
            }
            VolumeEvent::Changed { root: None } => {
                self.bump_all();
            }
            VolumeEvent::Changed { root: Some(_) } | VolumeEvent::WatcherFailed => {}
        }
    }

    fn bump_all(&mut self) {
        let g = self.bump_gen();
        for (key, mount) in &mut self.active {
            mount.generation = g;
            self.last_gen.insert(key.clone(), g);
        }
    }

    fn record_probed(&mut self, vol: &Volume, expected_gen: u64) {
        let key = normalize_key(&vol.root);
        if self.is_stale(&key, expected_gen) {
            return;
        }
        if vol.kind == Kind::Unknown {
            return;
        }
        let current_gen = self.last_gen.get(&key).copied().unwrap_or(expected_gen);
        let gen_to_store = match self.active.get(&key) {
            Some(existing) if existing.kind != vol.kind => self.bump_gen(),
            _ => current_gen,
        };
        self.last_gen.insert(key.clone(), gen_to_store);
        self.active.insert(
            key.clone(),
            KnownMount {
                root: vol.root.clone(),
                root_key: key,
                kind: vol.kind,
                generation: gen_to_store,
            },
        );
    }

    fn is_stale(&self, volume_key: &str, generation: u64) -> bool {
        self.last_gen
            .get(volume_key)
            .is_some_and(|&latest| generation < latest)
    }

    /// Resolves `(volume_key, kind, generation, is_fixed_local)` for a `VolumeProbe` target.
    /// If a freshly enumerated (`status != ProbeStatus::Cached`) volume's kind conflicts with the
    /// previously recorded kind for `root`, bumps generation immediately so the probe never merges
    /// with an obsolete probe for the previous drive.
    fn resolve_volume(
        &mut self,
        root: &Path,
        fresh_kind: Kind,
        is_cached: bool,
    ) -> (String, Kind, u64, bool) {
        let key = normalize_key(root);
        let generation = match self.active.get(&key) {
            Some(existing) if existing.kind == fresh_kind => existing.generation,
            Some(existing) if is_cached => existing.generation,
            Some(_) => {
                let g = self.bump_gen();
                self.last_gen.insert(key.clone(), g);
                self.active.insert(
                    key.clone(),
                    KnownMount {
                        root: root.to_path_buf(),
                        root_key: key.clone(),
                        kind: fresh_kind,
                        generation: g,
                    },
                );
                g
            }
            None => {
                let g = *self.last_gen.entry(key.clone()).or_insert_with(|| {
                    self.next_gen = self.next_gen.saturating_add(1).max(1);
                    self.next_gen
                });
                if !is_cached && fresh_kind != Kind::Unknown {
                    self.active.insert(
                        key.clone(),
                        KnownMount {
                            root: root.to_path_buf(),
                            root_key: key.clone(),
                            kind: fresh_kind,
                            generation: g,
                        },
                    );
                }
                g
            }
        };
        let is_fixed_local = !is_cached && fresh_kind == Kind::Fixed;
        (key, fresh_kind, generation, is_fixed_local)
    }

    /// Maps an arbitrary `path` to `(volume_key, kind, generation, is_fixed_local)` purely from
    /// the cached mount snapshot and path syntax (no filesystem or OS drive API calls).
    /// Unclassified paths default to `Kind::Unknown` (`is_fixed_local = false`).
    fn resolve_path(&mut self, path: &Path) -> (String, Kind, u64, bool) {
        if let Some(hit) = self.longest_prefix_match(path) {
            return (
                hit.root_key.clone(),
                hit.kind,
                hit.generation,
                hit.kind == Kind::Fixed,
            );
        }

        // Not in snapshot: derive synthetic volume key purely from path syntax and classify
        // conservatively (non-reserved pool).
        let (volume_key, kind) = if let Some(unc) = unc_share_root(path) {
            (normalize_key(Path::new(&format!("{unc}\\"))), Kind::Network)
        } else if let Some(letter) = leading_drive_letter(path) {
            (format!("{letter}:\\"), Kind::Unknown)
        } else {
            (synthetic_unix_volume_key(path), Kind::Unknown)
        };
        let generation = *self.last_gen.entry(volume_key.clone()).or_insert_with(|| {
            self.next_gen = self.next_gen.saturating_add(1).max(1);
            self.next_gen
        });
        (volume_key, kind, generation, false)
    }

    fn longest_prefix_match(&self, path: &Path) -> Option<&KnownMount> {
        if let Some(unc) = unc_share_root(path) {
            let key = normalize_key(Path::new(&format!("{unc}\\")));
            return self.active.get(&key);
        }
        if let Some(letter) = leading_drive_letter(path) {
            let key = format!("{letter}:\\");
            return self.active.get(&key);
        }

        let target = posix_clean(path);
        let mut best: Option<(usize, &KnownMount)> = None;
        for mount in self.active.values() {
            let mp = posix_clean(&mount.root);
            if is_posix_ancestor(&mp, &target) {
                let len = mp.len();
                if best.is_none_or(|(best_len, _)| len > best_len) {
                    best = Some((len, mount));
                }
            }
        }
        best.map(|(_, m)| m)
    }
}

fn posix_clean(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    let trimmed = s.trim_end_matches('/');
    if trimmed.is_empty() && s.starts_with('/') {
        "/".to_string()
    } else {
        trimmed.to_string()
    }
}

fn is_posix_ancestor(ancestor: &str, path: &str) -> bool {
    if ancestor.is_empty() || path.is_empty() {
        return false;
    }
    if ancestor == "/" {
        return path.starts_with('/');
    }
    if path == ancestor {
        return true;
    }
    path.strip_prefix(ancestor)
        .is_some_and(|rest| rest.starts_with('/'))
}

fn synthetic_unix_volume_key(path: &Path) -> String {
    let clean = posix_clean(path);
    if !clean.starts_with('/') {
        return clean;
    }
    // Group paths under standard Unix mount roots (`/Volumes/<name>`, `/mnt/<name>`,
    // `/media/<user>/<name>`, `/run/media/<user>/<name>`) so multiple paths on an uncached
    // stalled mount still share one per-volume concurrency slot.
    let parts: Vec<&str> = clean.split('/').filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        ["Volumes", name, ..] => format!("/Volumes/{name}"),
        ["mnt", name, ..] => format!("/mnt/{name}"),
        ["media", a, b, ..] => format!("/media/{a}/{b}"),
        ["media", a] => format!("/media/{a}"),
        ["run", "media", a, b, ..] => format!("/run/media/{a}/{b}"),
        _ => "/".to_string(),
    }
}

// -----------------------------------------------------------------------------------------------
// Target keys, waiter sinks, and process-wide ProbeRegistry
// -----------------------------------------------------------------------------------------------

/// Deduplication key scoped by target, freshly detected [`Kind`], and mount generation.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum TargetKey {
    Volume {
        volume_key: String,
        kind: Kind,
        generation: u64,
    },
    Path {
        path_key: String,
        volume_key: String,
        kind: Kind,
        generation: u64,
    },
}

impl TargetKey {
    fn volume_key(&self) -> &str {
        match self {
            TargetKey::Volume { volume_key, .. } | TargetKey::Path { volume_key, .. } => volume_key,
        }
    }

    fn generation(&self) -> u64 {
        match self {
            TargetKey::Volume { generation, .. } | TargetKey::Path { generation, .. } => {
                *generation
            }
        }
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
    is_fixed_local: bool,
    work: WorkFn,
    waiters: Vec<Waiter>,
}

struct RunningTask {
    key: TargetKey,
    is_fixed_local: bool,
    work: WorkFn,
}

struct InFlight {
    waiters: Vec<Waiter>,
}

struct RegistryState {
    max_live: usize,
    max_non_reserved: usize,
    live_threads: usize,
    live_non_reserved_threads: usize,
    snapshot: MountSnapshot,
    in_flight: HashMap<TargetKey, InFlight>,
    in_flight_per_volume: HashMap<(String, u64), usize>,
    pending: VecDeque<PendingTask>,
}

impl RegistryState {
    fn volume_in_flight(&self, volume_key: &str, generation: u64) -> usize {
        self.in_flight_per_volume
            .get(&(volume_key.to_string(), generation))
            .copied()
            .unwrap_or(0)
    }

    fn inc_volume_in_flight(&mut self, volume_key: &str, generation: u64) {
        *self
            .in_flight_per_volume
            .entry((volume_key.to_string(), generation))
            .or_insert(0) += 1;
    }

    fn dec_volume_in_flight(&mut self, volume_key: &str, generation: u64) {
        let k = (volume_key.to_string(), generation);
        if let Some(count) = self.in_flight_per_volume.get_mut(&k) {
            if *count <= 1 {
                self.in_flight_per_volume.remove(&k);
            } else {
                *count -= 1;
            }
        }
    }

    fn can_start_now(&self, is_fixed_local: bool, volume_key: &str, generation: u64) -> bool {
        if self.live_threads >= self.max_live {
            return false;
        }
        if !is_fixed_local && self.live_non_reserved_threads >= self.max_non_reserved {
            return false;
        }
        self.volume_in_flight(volume_key, generation) < MAX_IN_FLIGHT_PER_VOLUME
    }

    fn can_reuse_thread_for(
        &self,
        is_fixed_local: bool,
        volume_key: &str,
        generation: u64,
    ) -> bool {
        if !is_fixed_local && self.live_non_reserved_threads >= self.max_non_reserved {
            return false;
        }
        self.volume_in_flight(volume_key, generation) < MAX_IN_FLIGHT_PER_VOLUME
    }

    /// Drops dead/cancelled or stale-generation waiters from the pending queue and pops the first
    /// eligible task.
    fn pop_next_eligible(&mut self) -> Option<RunningTask> {
        let mut idx = 0;
        while idx < self.pending.len() {
            let stale = self.snapshot.is_stale(
                self.pending[idx].key.volume_key(),
                self.pending[idx].key.generation(),
            );
            if stale {
                self.pending.remove(idx);
                continue;
            }
            self.pending[idx]
                .waiters
                .retain(|w| w.sink.strong_count() > 0);
            if self.pending[idx].waiters.is_empty() {
                self.pending.remove(idx);
                continue;
            }
            let can_run = self.can_reuse_thread_for(
                self.pending[idx].is_fixed_local,
                self.pending[idx].key.volume_key(),
                self.pending[idx].key.generation(),
            );
            if can_run {
                let task = self.pending.remove(idx)?;
                self.in_flight.insert(
                    task.key.clone(),
                    InFlight {
                        waiters: task.waiters,
                    },
                );
                self.inc_volume_in_flight(task.key.volume_key(), task.key.generation());
                if !task.is_fixed_local {
                    self.live_non_reserved_threads += 1;
                }
                return Some(RunningTask {
                    key: task.key,
                    is_fixed_local: task.is_fixed_local,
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

/// Updates the process-wide in-memory mount snapshot from a fresh [`super::enumerate_fast`] call.
pub(crate) fn record_fast_snapshot(volumes: &[Volume]) {
    global_registry().record_snapshot(volumes);
}

/// Bumps mount generations in the process-wide snapshot when a [`super::VolumeWatcher`] reports
/// an arrival, removal or general change.
pub(crate) fn notify_watcher_event(event: &VolumeEvent) {
    global_registry().notify_event(event);
}

impl ProbeRegistry {
    pub(crate) fn new(max_live: usize, local_reserve: usize) -> Arc<ProbeRegistry> {
        let max_live = max_live.max(1);
        let max_non_reserved =
            max_live.saturating_sub(local_reserve.min(max_live.saturating_sub(1)));
        Arc::new(ProbeRegistry {
            next_waiter_id: AtomicU64::new(1),
            state: Mutex::new(RegistryState {
                max_live,
                max_non_reserved,
                live_threads: 0,
                live_non_reserved_threads: 0,
                snapshot: MountSnapshot::default(),
                in_flight: HashMap::new(),
                in_flight_per_volume: HashMap::new(),
                pending: VecDeque::new(),
            }),
        })
    }

    pub(crate) fn record_snapshot(&self, volumes: &[Volume]) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.snapshot.record_fast(volumes);
    }

    pub(crate) fn notify_event(&self, event: &VolumeEvent) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.snapshot.notify_event(event);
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

    fn submit_volume(
        self: &Arc<Self>,
        vol: Volume,
        slot: usize,
        sink: Weak<dyn WaiterSink>,
        prober: Arc<dyn Fn(Volume) -> Volume + Send + Sync>,
    ) -> Result<(TargetKey, u64), ()> {
        let (key, is_fixed_local) = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let (volume_key, kind, generation, is_fixed_local) =
                st.snapshot
                    .resolve_volume(&vol.root, vol.kind, vol.status == ProbeStatus::Cached);
            (
                TargetKey::Volume {
                    volume_key,
                    kind,
                    generation,
                },
                is_fixed_local,
            )
        };
        self.submit(
            key,
            is_fixed_local,
            slot,
            sink,
            Box::new(move || (prober)(vol)),
        )
    }

    fn submit_path(
        self: &Arc<Self>,
        path: PathBuf,
        slot: usize,
        sink: Weak<dyn WaiterSink>,
        prober: Box<dyn FnOnce(&Path) -> Volume + Send>,
    ) -> Result<(TargetKey, u64), ()> {
        let (key, is_fixed_local) = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let (volume_key, kind, generation, is_fixed_local) = st.snapshot.resolve_path(&path);
            let path_key = normalize_key(&path);
            (
                TargetKey::Path {
                    path_key,
                    volume_key,
                    kind,
                    generation,
                },
                is_fixed_local,
            )
        };
        self.submit(
            key,
            is_fixed_local,
            slot,
            sink,
            Box::new(move || prober(&path)),
        )
    }

    /// Submits a target probe, deduplicating against already in-flight or queued probes for the
    /// same `(target, kind, generation)` and enforcing both the process-wide and per-volume caps.
    fn submit(
        self: &Arc<Self>,
        key: TargetKey,
        is_fixed_local: bool,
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
            if st.can_start_now(is_fixed_local, key.volume_key(), key.generation()) {
                st.live_threads += 1;
                if !is_fixed_local {
                    st.live_non_reserved_threads += 1;
                }
                st.inc_volume_in_flight(key.volume_key(), key.generation());
                st.in_flight.insert(
                    key.clone(),
                    InFlight {
                        waiters: vec![waiter],
                    },
                );
                Some(RunningTask {
                    key: key.clone(),
                    is_fixed_local,
                    work,
                })
            } else {
                // Reap any cancelled or stale pending tasks before checking the queue cap.
                let st_mut = &mut *st;
                let snapshot = &st_mut.snapshot;
                let mut kept = VecDeque::with_capacity(st_mut.pending.len());
                for mut p in st_mut.pending.drain(..) {
                    if snapshot.is_stale(p.key.volume_key(), p.key.generation()) {
                        continue;
                    }
                    p.waiters.retain(|w| w.sink.strong_count() > 0);
                    if !p.waiters.is_empty() {
                        kept.push_back(p);
                    }
                }
                st_mut.pending = kept;
                if st.pending.len() >= MAX_PENDING_PROBES {
                    return Err(());
                }
                st.pending.push_back(PendingTask {
                    key: key.clone(),
                    is_fixed_local,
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
        let fixed_on_err = first.is_fixed_local;
        if let Err(err) = thread::Builder::new()
            .name("mdshared-vol-probe".into())
            .spawn(move || {
                registry.worker_loop(first);
            })
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.in_flight.remove(&key_on_err);
            st.dec_volume_in_flight(key_on_err.volume_key(), key_on_err.generation());
            st.live_threads = st.live_threads.saturating_sub(1);
            if !fixed_on_err {
                st.live_non_reserved_threads = st.live_non_reserved_threads.saturating_sub(1);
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
                is_fixed_local: task.is_fixed_local,
            };
            let result = (task.work)();
            guard.disarm();

            let (waiters, stale, next) = {
                let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let waiters = st
                    .in_flight
                    .remove(&task.key)
                    .map(|e| e.waiters)
                    .unwrap_or_default();
                st.dec_volume_in_flight(task.key.volume_key(), task.key.generation());
                if !task.is_fixed_local {
                    st.live_non_reserved_threads = st.live_non_reserved_threads.saturating_sub(1);
                }
                let stale = st
                    .snapshot
                    .is_stale(task.key.volume_key(), task.key.generation());
                if !stale {
                    st.snapshot.record_probed(&result, task.key.generation());
                }
                let next = st.pop_next_eligible();
                if next.is_none() {
                    st.live_threads = st.live_threads.saturating_sub(1);
                }
                (waiters, stale, next)
            };

            if stale {
                deliver_waiters(waiters, Err(()));
            } else {
                deliver_waiters(waiters, Ok(result));
            }

            match next {
                Some(next_task) => task = next_task,
                None => return,
            }
        }
    }

    fn finish_panicked(self: &Arc<Self>, key: TargetKey, is_fixed_local: bool) {
        let (waiters, stale, replacement) = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let waiters = st
                .in_flight
                .remove(&key)
                .map(|e| e.waiters)
                .unwrap_or_default();
            st.dec_volume_in_flight(key.volume_key(), key.generation());
            if !is_fixed_local {
                st.live_non_reserved_threads = st.live_non_reserved_threads.saturating_sub(1);
            }
            let stale = st.snapshot.is_stale(key.volume_key(), key.generation());
            if let Some(next_task) = st.pop_next_eligible() {
                (waiters, stale, Some(next_task))
            } else {
                st.live_threads = st.live_threads.saturating_sub(1);
                (waiters, stale, None)
            }
        };

        if !stale {
            deliver_waiters(waiters, Err(()));
        }

        if let Some(next_task) = replacement {
            let _ = self.spawn_worker(next_task);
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
    is_fixed_local: bool,
}

impl TaskPanicGuard<'_> {
    fn disarm(&mut self) {
        self.key = None;
    }
}

impl Drop for TaskPanicGuard<'_> {
    fn drop(&mut self) {
        if let Some(key) = self.key.take() {
            self.registry.finish_panicked(key, self.is_fixed_local);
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
/// ([`MAX_CONCURRENT_PROBES`] live threads, with [`LOCAL_PROBE_RESERVE`] reserved for known
/// [`Kind::Fixed`] local drives), per-volume concurrency limits, and generation-scoped
/// deduplication.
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
            let submitted =
                registry.submit_volume(vol, index, Arc::downgrade(&sink_arc), prober.clone());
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
// PathVolumeQuery (single-path probe sharing the same process-wide bound, zero caller I/O)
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
/// network share).
///
/// Performs no filesystem or OS drive API calls on the caller thread: target classification uses
/// the in-memory mount snapshot (unclassified targets use the non-reserved pool) and shares the
/// process-wide and per-volume concurrency caps with [`VolumeProbe`].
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
    /// after `deadline`. Performs no filesystem or drive API calls on the calling thread.
    pub fn start_with_deadline(
        path: impl Into<PathBuf>,
        deadline: Duration,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<PathVolumeQuery> {
        Self::start_with_registry(
            global_registry(),
            path.into(),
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
        Self::start_with_registry(
            ProbeRegistry::new(MAX_CONCURRENT_PROBES, LOCAL_PROBE_RESERVE),
            path.into(),
            deadline,
            wake,
            prober,
        )
    }

    pub(crate) fn start_with_registry(
        registry: Arc<ProbeRegistry>,
        path: PathBuf,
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
        let submitted = registry.submit_path(path, 0, Arc::downgrade(&sink_arc), prober);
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
            identity_confirmed: false,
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
            identity_confirmed: false,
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
        identity_confirmed: false,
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
