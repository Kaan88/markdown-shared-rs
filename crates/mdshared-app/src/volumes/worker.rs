//! Per-volume and single-path worker probes with deadlines, a strict per-physical-target thread
//! cap across generations, an in-memory mount snapshot, and a process-wide thread bound.
//!
//! Every probe (both [`VolumeProbe`] batches and [`PathVolumeQuery`] single-path lookups) runs
//! through a process-wide scheduler capped at [`MAX_CONCURRENT_PROBES`] live OS threads:
//!
//! - **At most one live OS thread per physical mount root, ever:** exact-root probes
//!   ([`VolumeProbe`] and [`PathVolumeQuery`] for an exact known mount root) are bounded to one
//!   live OS thread per normalised mount root *across generations*. If a thread for that root is
//!   already running — even an abandoned old-generation one — a new request never spawns a second
//!   thread: it attaches as a waiter only if the result-sharing key, generation and kind all
//!   match; otherwise it queues behind the active worker (timing out at its own deadline as
//!   [`ProbeStatus::NotResponding`]) and runs once the slot frees.
//! - **Dedicated path-query pool (never takes a mount root's slot):** any [`PathVolumeQuery`] for
//!   a path that is not an exact known mount root runs in the non-reserved path-query pool,
//!   deduplicated by normalised path, capped at [`MAX_PATH_PROBES_PER_ENCLOSING`] (2) live
//!   workers per enclosing key (drive letter, UNC share, known mount root, or `/`) and
//!   [`MAX_UNCERTAIN_PATH_PROBES`] (4) live workers overall, released only when the OS call
//!   returns. A stalled symlink or mount point under `/` or `C:\` therefore never blocks the
//!   root's [`VolumeProbe`] or another local path query.
//! - **Minimal generation bumps & mount-root-only generation history:** a mount's generation bumps
//!   only on an actual change to that root (removal, arrival, [`Kind`] change, or confirmed
//!   identity change). General refreshes or `VolumeEvent::Changed { root: None }` never bump
//!   unchanged mounts. Durable generation records are kept only for mount roots — never per path.
//!   Each submission also captures the snapshot's global generation counter so a late path query
//!   that resolves to a different nested mount root cannot overwrite a newer identity for that
//!   nested root.
//! - **In-memory mount snapshot (no caller-thread I/O):** [`enumerate_fast`], completed probes
//!   (which also teach nested mount roots such as `C:\mnt\archive\`), and watcher events update
//!   an in-memory mount table. On Unix, the first standalone [`PathVolumeQuery`] triggers a
//!   one-time background mount-table read on a worker thread if [`enumerate_fast`] has not run
//!   yet (treating paths as uncertain until it lands). [`PathVolumeQuery::start`] matches longer
//!   nested mount roots before drive-letter roots without calling filesystem or drive APIs on the
//!   caller thread.
//! - **Fixed-local fast lane:** only targets whose root and [`Kind::Fixed`] match the live mount
//!   snapshot (including cache-seeded rows whose root and kind match fresh enumeration) may use
//!   the [`LOCAL_PROBE_RESERVE`] reserved slots. Network, removable, optical, RAM-disk and
//!   unclassified targets share the non-reserved pool (`MAX_CONCURRENT_PROBES -
//!   LOCAL_PROBE_RESERVE`).
//! - **No retained batches or wakes:** workers hold only weak waiter handles, which are detached
//!   on timeout, cancellation or drop.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::thread;
use std::time::{Duration, Instant};

use super::{
    Kind, ProbeStatus, Volume, VolumeEvent, drive_letter_of, eq_ascii_trimmed, eq_remote, platform,
};

/// Default per-volume probe deadline before a non-answering volume is reported as
/// [`ProbeStatus::NotResponding`].
pub const DEFAULT_PROBE_DEADLINE: Duration = Duration::from_secs(2);

/// Process-wide maximum number of live OS probe threads shared across all [`VolumeProbe`] and
/// [`PathVolumeQuery`] calls.
pub const MAX_CONCURRENT_PROBES: usize = 64;

/// Number of live probe thread slots reserved exclusively for known [`Kind::Fixed`] local
/// volumes so stalled network, removable, optical or unclassified targets cannot starve them.
pub const LOCAL_PROBE_RESERVE: usize = 16;

/// Maximum number of concurrent live probe threads allowed per physical target across all
/// generations.
pub const MAX_IN_FLIGHT_PER_VOLUME: usize = 1;

/// Process-wide maximum number of live OS probe threads allowed in the path-query pool
/// (counted inside the non-reserved pool and released only when the OS call returns).
pub const MAX_UNCERTAIN_PATH_PROBES: usize = 4;

/// Maximum number of live path-query pool threads allowed per enclosing key (drive letter, UNC
/// share, known mount root, or `/`).
pub const MAX_PATH_PROBES_PER_ENCLOSING: usize = 2;

/// Maximum number of distinct targets queued while their physical target or the global pool is
/// busy.
const MAX_PENDING_PROBES: usize = 512;

// -----------------------------------------------------------------------------------------------
// In-memory mount snapshot (no I/O)
// -----------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct KnownMount {
    root: PathBuf,
    root_key: String,
    kind: Kind,
    /// True once a completed probe has confirmed `kind` (false when only from `enumerate_fast`,
    /// e.g. Linux `/proc/self/mountinfo` which skips sysfs removable detection).
    kind_confirmed: bool,
    generation: u64,
    /// True when added by `enumerate_fast`, false when learned from a probe (e.g. a Windows
    /// nested NTFS mount point `C:\mnt\archive\`) so drive-letter `enumerate_fast` keeps it.
    from_fast_enum: bool,
    confirmed_guid: Option<String>,
    confirmed_remote: Option<String>,
}

#[derive(Default)]
struct MountSnapshot {
    next_gen: u64,
    active: HashMap<String, KnownMount>,
    /// Invalidation generation per mount root key. Starts at `0` on first discovery and only
    /// advances on removal, re-appearance after removal, `Kind` change, or conflicting identity,
    /// so compatible first discoveries never invalidate in-flight probes.
    last_gen: HashMap<String, u64>,
}

impl MountSnapshot {
    fn bump_gen(&mut self) -> u64 {
        self.next_gen = self.next_gen.saturating_add(1).max(1);
        self.next_gen
    }

    /// Updates active mounts from a fresh [`super::enumerate_fast`] call.
    ///
    /// Advances invalidation generations ONLY for roots that were removed, re-appeared after a
    /// prior invalidation, changed `Kind`, or changed a known `remote_target`. Compatible first
    /// discovery keeps invalidation generation `0`. Learned nested mounts
    /// (`from_fast_enum == false`, such as `C:\mnt\archive\`) are preserved as long as their
    /// enclosing mount root is still present.
    fn record_fast(&mut self, volumes: &[Volume]) {
        let mut present: HashMap<String, (PathBuf, Kind, Option<String>)> =
            HashMap::with_capacity(volumes.len());
        for vol in volumes {
            let key = normalize_key(&vol.root);
            present.insert(key, (vol.root.clone(), vol.kind, vol.remote_target.clone()));
        }

        // Remove fast-enumerated mounts that disappeared, plus any learned nested mount whose
        // enclosing drive/ancestor disappeared.
        let removed_keys: Vec<String> = self
            .active
            .iter()
            .filter(|(k, m)| {
                if present.contains_key(*k) {
                    return false;
                }
                if m.from_fast_enum {
                    return true;
                }
                // Learned nested mount: keep while its parent drive/root is still present.
                let parent_present = present
                    .values()
                    .any(|(p_root, _, _)| is_path_ancestor(p_root, &m.root));
                !parent_present
            })
            .map(|(k, _)| k.clone())
            .collect();
        for key in removed_keys {
            self.active.remove(&key);
            let g = self.bump_gen();
            self.last_gen.insert(key, g);
        }

        for (key, (root, kind, remote)) in present {
            let (generation, confirmed_guid, confirmed_remote) = match self.active.get(&key) {
                Some(existing) => {
                    let remote_changed = matches!(
                        (existing.confirmed_remote.as_deref(), remote.as_deref()),
                        (Some(a), Some(b)) if !eq_remote(a, b)
                    );
                    if existing.kind != kind || remote_changed {
                        (self.bump_gen(), None, remote)
                    } else {
                        (
                            existing.generation,
                            existing.confirmed_guid.clone(),
                            existing.confirmed_remote.clone().or(remote),
                        )
                    }
                }
                None => {
                    // First discovery keeps invalidation generation 0; re-appearance after a
                    // prior removal/invalidation (> 0) bumps to a strictly newer generation.
                    let g = match self.last_gen.get(&key).copied() {
                        Some(prev) if prev > 0 => self.bump_gen(),
                        _ => 0,
                    };
                    (g, None, remote)
                }
            };
            self.last_gen.insert(key.clone(), generation);
            self.active.insert(
                key.clone(),
                KnownMount {
                    root,
                    root_key: key,
                    kind,
                    kind_confirmed: false,
                    generation,
                    from_fast_enum: true,
                    confirmed_guid,
                    confirmed_remote,
                },
            );
        }
    }

    /// Bumps generation ONLY for an explicitly named arrived/removed root (and nested mounts
    /// under a removed root). General refreshes (`Changed { root: None }`) never bump unchanged
    /// mounts.
    fn notify_event(&mut self, event: &VolumeEvent) {
        match event {
            VolumeEvent::Arrived { root: Some(r), .. }
            | VolumeEvent::Removed { root: Some(r), .. } => {
                let key = normalize_key(r);
                let removed = matches!(event, VolumeEvent::Removed { .. });
                self.active.remove(&key);
                let g = self.bump_gen();
                self.last_gen.insert(key, g);
                if removed {
                    let nested: Vec<String> = self
                        .active
                        .iter()
                        .filter(|(_, m)| is_path_ancestor(r, &m.root))
                        .map(|(k, _)| k.clone())
                        .collect();
                    for nk in nested {
                        self.active.remove(&nk);
                        let ng = self.bump_gen();
                        self.last_gen.insert(nk, ng);
                    }
                }
            }
            VolumeEvent::Arrived { root: None, .. }
            | VolumeEvent::Removed { root: None, .. }
            | VolumeEvent::Changed { .. }
            | VolumeEvent::WatcherFailed => {}
        }
    }

    /// Records a completed probe's fresh mount root, `Kind`, and confirmed identity.
    /// Returns `true` if the result is stale relative to `gen_root_key` / `expected_gen` or
    /// (when the resolved root differs from `gen_root_key`) relative to `submitted_global_gen`.
    fn record_probed(
        &mut self,
        vol: &Volume,
        gen_root_key: Option<&str>,
        expected_gen: u64,
        submitted_global_gen: u64,
    ) -> bool {
        let key = normalize_key(&vol.root);
        let same_gen_root = gen_root_key == Some(key.as_str());
        if same_gen_root {
            if self.is_stale(&key, expected_gen) {
                return true;
            }
        } else if self
            .last_gen
            .get(&key)
            .is_some_and(|&latest| latest > submitted_global_gen)
        {
            return true;
        }
        if vol.kind == Kind::Unknown && !vol.identity_confirmed {
            return false;
        }

        let prev = self.active.get(&key);
        let identity_changed = prev.is_some_and(|existing| {
            let guid_diff = matches!(
                (existing.confirmed_guid.as_deref(), vol.guid.as_deref()),
                (Some(a), Some(b)) if vol.identity_confirmed && !eq_ascii_trimmed(a, b)
            );
            let remote_diff = matches!(
                (existing.confirmed_remote.as_deref(), vol.remote_target.as_deref()),
                (Some(a), Some(b)) if vol.identity_confirmed && !eq_remote(a, b)
            );
            guid_diff || remote_diff
        });

        let confirmed_kind_changed = prev.is_some_and(|existing| {
            existing.kind_confirmed && existing.kind != vol.kind && vol.kind != Kind::Unknown
        });

        // If a query started before `key` was known (`!same_gen_root`) and `key` already has a
        // conflicting CONFIRMED identity (`guid` / `remote_target`) or CONFIRMED `Kind` from a
        // completed probe, reject this late result rather than overwriting the newer mount's
        // identity. A preliminary (unconfirmed) `Kind` from fast enumeration may still be refined
        // when no invalidation happened in between.
        if !same_gen_root && (identity_changed || confirmed_kind_changed) {
            return true;
        }

        let from_fast_enum = prev.is_some_and(|existing| existing.from_fast_enum);
        let confirmed_guid = if vol.identity_confirmed {
            vol.guid.clone()
        } else {
            prev.and_then(|e| e.confirmed_guid.clone())
        };
        let confirmed_remote = if vol.identity_confirmed {
            vol.remote_target.clone()
        } else {
            prev.and_then(|e| e.confirmed_remote.clone())
        };

        let generation = if confirmed_kind_changed || identity_changed {
            self.bump_gen()
        } else if prev.is_none() {
            match self.last_gen.get(&key).copied() {
                Some(prev_inv) if prev_inv > 0 => self.bump_gen(),
                _ => 0,
            }
        } else {
            self.last_gen.get(&key).copied().unwrap_or(0)
        };

        self.last_gen.insert(key.clone(), generation);
        self.active.insert(
            key.clone(),
            KnownMount {
                root: vol.root.clone(),
                root_key: key,
                kind: vol.kind,
                kind_confirmed: vol.kind != Kind::Unknown,
                generation,
                from_fast_enum,
                confirmed_guid,
                confirmed_remote,
            },
        );
        false
    }

    fn is_stale(&self, volume_key: &str, generation: u64) -> bool {
        self.last_gen
            .get(volume_key)
            .is_some_and(|&latest| generation < latest)
    }

    fn is_task_stale(&self, gen_root_key: Option<&str>, generation: u64) -> bool {
        gen_root_key.is_some_and(|gk| self.is_stale(gk, generation))
    }

    /// Resolves scheduling parameters for a `VolumeProbe` target.
    ///
    /// Reserve eligibility is decided from the live mount snapshot: a cache-seeded row whose root
    /// and `Kind::Fixed` match the live snapshot keeps Fixed-local reserve eligibility.
    fn resolve_volume(&mut self, root: &Path, kind: Kind, is_cached: bool) -> ResolvedTarget {
        let key = normalize_key(root);
        let (generation, is_fixed_local) = match self.active.get(&key) {
            Some(existing) if existing.kind == kind => {
                (existing.generation, existing.kind == Kind::Fixed)
            }
            Some(existing) if is_cached => {
                // Stale cached kind does not overwrite the live snapshot and does not get reserve.
                (existing.generation, false)
            }
            Some(_) => {
                let g = self.bump_gen();
                self.last_gen.insert(key.clone(), g);
                self.active.insert(
                    key.clone(),
                    KnownMount {
                        root: root.to_path_buf(),
                        root_key: key.clone(),
                        kind,
                        kind_confirmed: false,
                        generation: g,
                        from_fast_enum: true,
                        confirmed_guid: None,
                        confirmed_remote: None,
                    },
                );
                (g, kind == Kind::Fixed)
            }
            None => {
                let g = *self.last_gen.entry(key.clone()).or_insert(0);
                if !is_cached && kind != Kind::Unknown {
                    self.active.insert(
                        key.clone(),
                        KnownMount {
                            root: root.to_path_buf(),
                            root_key: key.clone(),
                            kind,
                            kind_confirmed: false,
                            generation: g,
                            from_fast_enum: true,
                            confirmed_guid: None,
                            confirmed_remote: None,
                        },
                    );
                }
                (g, !is_cached && kind == Kind::Fixed)
            }
        };
        let dedupe_key = format!("vol:{key}");
        ResolvedTarget {
            slot_key: key.clone(),
            dedupe_key,
            enclosing_key: None,
            gen_root_key: Some(key),
            kind,
            generation,
            submitted_global_gen: self.next_gen,
            is_fixed_local,
        }
    }

    /// Maps an arbitrary `path` to scheduling parameters purely from the cached mount snapshot
    /// and path syntax (no filesystem or OS drive API calls, and never mutates `last_gen`).
    ///
    /// - Searches known nested mount roots before drive-letter roots.
    /// - If `path` is an exact known mount root in `self.active`, it uses that root's slot
    ///   (and the fixed-local reserve when `Kind::Fixed`), while keeping `dedupe_key = "path:..."`
    ///   separate from `VolumeProbe`'s `"vol:..."`.
    /// - Any `path` that is NOT an exact known mount root NEVER uses that root's slot: it runs in
    ///   the non-reserved path-query pool, deduplicated by normalised path (`slot_key =
    ///   "path:<norm>"`), capped at [`MAX_PATH_PROBES_PER_ENCLOSING`] (2) live workers per
    ///   enclosing key and [`MAX_UNCERTAIN_PATH_PROBES`] (4) live workers overall.
    fn resolve_path(&self, path: &Path) -> ResolvedTarget {
        let path_key = normalize_key(path);
        let dedupe_key = format!("path:{path_key}");
        let submitted_global_gen = self.next_gen;

        if let Some(hit) = self.longest_prefix_match(path) {
            if path_key == hit.root_key {
                return ResolvedTarget {
                    slot_key: hit.root_key.clone(),
                    dedupe_key,
                    enclosing_key: None,
                    gen_root_key: Some(hit.root_key.clone()),
                    kind: hit.kind,
                    generation: hit.generation,
                    submitted_global_gen,
                    is_fixed_local: hit.kind == Kind::Fixed,
                };
            }

            // Non-exact path under a known mount root: never take the mount root's slot. Run in
            // the path-query pool under its normalised path, bounded per enclosing root and
            // overall.
            return ResolvedTarget {
                slot_key: dedupe_key.clone(),
                dedupe_key,
                enclosing_key: Some(hit.root_key.clone()),
                gen_root_key: Some(hit.root_key.clone()),
                kind: hit.kind,
                generation: hit.generation,
                submitted_global_gen,
                is_fixed_local: false,
            };
        }

        // Not in snapshot: run in the path-query pool under its normalised path, bounded per
        // enclosing drive letter / UNC share / `/` and overall, reading (never writing) `last_gen`.
        let (enclosing, kind) = if let Some(unc) = unc_share_root(path) {
            (
                Some(normalize_key(Path::new(&format!("{unc}\\")))),
                Kind::Network,
            )
        } else if let Some(letter) = leading_drive_letter(path) {
            (Some(format!("{letter}:\\")), Kind::Unknown)
        } else if path.to_string_lossy().starts_with('/') {
            (Some("/".to_string()), Kind::Unknown)
        } else {
            (None, Kind::Unknown)
        };

        let generation = enclosing
            .as_deref()
            .and_then(|k| self.last_gen.get(k).copied())
            .unwrap_or(0);
        let enclosing_key = Some(enclosing.clone().unwrap_or_default());

        ResolvedTarget {
            slot_key: dedupe_key.clone(),
            dedupe_key,
            enclosing_key,
            gen_root_key: enclosing,
            kind,
            generation,
            submitted_global_gen,
            is_fixed_local: false,
        }
    }

    /// Finds the deepest known mount in `self.active` that is an ancestor of `path`, always
    /// preferring longer nested roots (such as `C:\mnt\archive\`) over shorter drive roots
    /// (`C:\`).
    fn longest_prefix_match(&self, path: &Path) -> Option<&KnownMount> {
        let mut best: Option<(usize, &KnownMount)> = None;
        for mount in self.active.values() {
            if is_path_ancestor(&mount.root, path) {
                let len = normalized_prefix_len(&mount.root);
                if best.is_none_or(|(best_len, _)| len > best_len) {
                    best = Some((len, mount));
                }
            }
        }
        best.map(|(_, m)| m)
    }
}

/// Normalizes a path into slash-separated form for pure ancestor comparison across Windows drive
/// paths (`C:\mnt\archive\`), UNC paths (`\\server\share`), and POSIX paths (`/mnt/nas`).
fn canonical_match_str(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let replaced = stripped.replace('\\', "/");
    let is_windows_style = drive_letter_of(path).is_some()
        || leading_drive_letter(path).is_some()
        || raw.starts_with(r"\\");
    let trimmed = replaced.trim_end_matches('/');
    let out = if trimmed.is_empty() && replaced.starts_with('/') {
        "/".to_string()
    } else if trimmed.len() == 2 && trimmed.as_bytes()[1] == b':' {
        format!("{trimmed}/")
    } else {
        trimmed.to_string()
    };
    if is_windows_style {
        out.to_ascii_lowercase()
    } else {
        out
    }
}

fn normalized_prefix_len(path: &Path) -> usize {
    canonical_match_str(path).len()
}

fn is_path_ancestor(ancestor: &Path, path: &Path) -> bool {
    let anc = canonical_match_str(ancestor);
    let tgt = canonical_match_str(path);
    if anc.is_empty() || tgt.is_empty() {
        return false;
    }
    if anc == "/" {
        return tgt.starts_with('/');
    }
    if anc == tgt {
        return true;
    }
    if anc.ends_with('/') {
        return tgt.starts_with(&anc);
    }
    tgt.strip_prefix(&anc)
        .is_some_and(|rest| rest.starts_with('/'))
}

fn normalize_key(path: &Path) -> String {
    if let Some(letter) = drive_letter_of(path) {
        return format!("{letter}:\\");
    }
    let raw = path.to_string_lossy();
    if raw.starts_with(r"\\") {
        return raw
            .trim()
            .trim_end_matches(['\\', '/'])
            .to_ascii_lowercase();
    }
    if leading_drive_letter(path).is_some() {
        return raw
            .trim()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase();
    }
    let trimmed = raw.trim_end_matches('/');
    if trimmed.is_empty() && raw.starts_with('/') {
        "/".to_string()
    } else {
        trimmed.to_string()
    }
}

// -----------------------------------------------------------------------------------------------
// Waiter sinks, per-physical-target InFlightTarget, and process-wide ProbeRegistry
// -----------------------------------------------------------------------------------------------

/// Callback target notified when a probe completes. Stored behind a `Weak` inside
/// [`ProbeRegistry`] so abandoned OS calls never retain a batch or wake closure.
trait WaiterSink: Send + Sync {
    fn deliver(&self, slot: usize, result: Result<Volume, ()>);
}

struct Waiter {
    id: u64,
    slot: usize,
    expected_remote: Option<String>,
    sink: Weak<dyn WaiterSink>,
}

type WorkFn = Box<dyn FnOnce() -> Volume + Send>;

struct ResolvedTarget {
    slot_key: String,
    dedupe_key: String,
    enclosing_key: Option<String>,
    gen_root_key: Option<String>,
    kind: Kind,
    generation: u64,
    submitted_global_gen: u64,
    is_fixed_local: bool,
}

struct PendingTask {
    slot_key: String,
    dedupe_key: String,
    enclosing_key: Option<String>,
    gen_root_key: Option<String>,
    kind: Kind,
    generation: u64,
    submitted_global_gen: u64,
    is_fixed_local: bool,
    work: WorkFn,
    waiters: Vec<Waiter>,
}

struct RunningTask {
    slot_key: String,
    enclosing_key: Option<String>,
    gen_root_key: Option<String>,
    generation: u64,
    submitted_global_gen: u64,
    is_fixed_local: bool,
    work: WorkFn,
}

/// The single live OS thread currently running for one physical `slot_key`, across all
/// generations.
struct InFlightTarget {
    dedupe_key: String,
    kind: Kind,
    generation: u64,
    waiters: Vec<Waiter>,
}

struct RegistryState {
    max_live: usize,
    max_non_reserved: usize,
    max_path_pool: usize,
    max_per_enclosing: usize,
    live_threads: usize,
    live_non_reserved_threads: usize,
    live_path_pool_threads: usize,
    live_per_enclosing: HashMap<String, usize>,
    snapshot: MountSnapshot,
    /// Keyed strictly by `slot_key` across all generations: at most ONE live OS thread per
    /// mount root (for exact-root probes) or per normalised path (for path-pool queries).
    in_flight: HashMap<String, InFlightTarget>,
    pending: VecDeque<PendingTask>,
}

impl RegistryState {
    fn can_start_now(
        &self,
        is_fixed_local: bool,
        enclosing_key: Option<&str>,
        slot_key: &str,
    ) -> bool {
        if self.live_threads >= self.max_live {
            return false;
        }
        self.can_reuse_thread_for(is_fixed_local, enclosing_key, slot_key)
    }

    fn can_reuse_thread_for(
        &self,
        is_fixed_local: bool,
        enclosing_key: Option<&str>,
        slot_key: &str,
    ) -> bool {
        if self.in_flight.contains_key(slot_key) {
            return false;
        }
        if !is_fixed_local && self.live_non_reserved_threads >= self.max_non_reserved {
            return false;
        }
        if let Some(enc) = enclosing_key {
            if self.live_path_pool_threads >= self.max_path_pool {
                return false;
            }
            if self.live_per_enclosing.get(enc).copied().unwrap_or(0) >= self.max_per_enclosing {
                return false;
            }
        }
        true
    }

    fn acquire_slot_counts(&mut self, is_fixed_local: bool, enclosing_key: Option<&str>) {
        if !is_fixed_local {
            self.live_non_reserved_threads += 1;
        }
        if let Some(enc) = enclosing_key {
            self.live_path_pool_threads += 1;
            *self.live_per_enclosing.entry(enc.to_string()).or_insert(0) += 1;
        }
    }

    fn release_slot_counts(&mut self, is_fixed_local: bool, enclosing_key: Option<&str>) {
        if !is_fixed_local {
            self.live_non_reserved_threads = self.live_non_reserved_threads.saturating_sub(1);
        }
        if let Some(enc) = enclosing_key {
            self.live_path_pool_threads = self.live_path_pool_threads.saturating_sub(1);
            if let Some(count) = self.live_per_enclosing.get_mut(enc) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    self.live_per_enclosing.remove(enc);
                }
            }
        }
    }

    /// Drops dead/cancelled or stale-generation tasks from the pending queue and pops the first
    /// eligible task whose slot and pool caps allow it to run.
    fn pop_next_eligible(&mut self) -> Option<RunningTask> {
        let mut idx = 0;
        while idx < self.pending.len() {
            if self.snapshot.is_task_stale(
                self.pending[idx].gen_root_key.as_deref(),
                self.pending[idx].generation,
            ) {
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
            if self.can_reuse_thread_for(
                self.pending[idx].is_fixed_local,
                self.pending[idx].enclosing_key.as_deref(),
                &self.pending[idx].slot_key,
            ) {
                let task = self.pending.remove(idx)?;
                self.in_flight.insert(
                    task.slot_key.clone(),
                    InFlightTarget {
                        dedupe_key: task.dedupe_key,
                        kind: task.kind,
                        generation: task.generation,
                        waiters: task.waiters,
                    },
                );
                self.acquire_slot_counts(task.is_fixed_local, task.enclosing_key.as_deref());
                return Some(RunningTask {
                    slot_key: task.slot_key,
                    enclosing_key: task.enclosing_key,
                    gen_root_key: task.gen_root_key,
                    generation: task.generation,
                    submitted_global_gen: task.submitted_global_gen,
                    is_fixed_local: task.is_fixed_local,
                    work: task.work,
                });
            }
            idx += 1;
        }
        None
    }
}

const SEED_IDLE: u8 = 0;
#[cfg(any(target_os = "linux", target_os = "macos", test))]
const SEED_IN_PROGRESS: u8 = 1;
const SEED_DONE: u8 = 2;

pub(crate) struct ProbeRegistry {
    next_waiter_id: AtomicU64,
    seed_state: AtomicU8,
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
/// a specific root's arrival or removal.
pub(crate) fn notify_watcher_event(event: &VolumeEvent) {
    global_registry().notify_event(event);
}

impl ProbeRegistry {
    pub(crate) fn new(max_live: usize, local_reserve: usize) -> Arc<ProbeRegistry> {
        let max_live = max_live.max(1);
        let max_non_reserved =
            max_live.saturating_sub(local_reserve.min(max_live.saturating_sub(1)));
        let max_path_pool = MAX_UNCERTAIN_PATH_PROBES.min(max_non_reserved);
        let max_per_enclosing = MAX_PATH_PROBES_PER_ENCLOSING.min(max_path_pool);
        Arc::new(ProbeRegistry {
            next_waiter_id: AtomicU64::new(1),
            seed_state: AtomicU8::new(SEED_IDLE),
            state: Mutex::new(RegistryState {
                max_live,
                max_non_reserved,
                max_path_pool,
                max_per_enclosing,
                live_threads: 0,
                live_non_reserved_threads: 0,
                live_path_pool_threads: 0,
                live_per_enclosing: HashMap::new(),
                snapshot: MountSnapshot::default(),
                in_flight: HashMap::new(),
                pending: VecDeque::new(),
            }),
        })
    }

    pub(crate) fn record_snapshot(&self, volumes: &[Volume]) {
        if !volumes.is_empty() {
            self.seed_state.store(SEED_DONE, Ordering::Release);
        }
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.snapshot.record_fast(volumes);
    }

    /// Populates the Unix mount snapshot once on a background worker thread before the first
    /// standalone [`PathVolumeQuery`] if [`super::enumerate_fast`] has never run yet. Never
    /// performs I/O on the calling thread; keeps at most one seed worker active and retries on
    /// spawn failure or empty/failed enumeration.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn ensure_unix_snapshot_seeded(self: &Arc<Self>) {
        self.ensure_snapshot_seeded_with(platform::enumerate_fast);
    }

    #[cfg(any(target_os = "linux", target_os = "macos", test))]
    pub(crate) fn ensure_snapshot_seeded_with(
        self: &Arc<Self>,
        enumerate: impl FnOnce() -> Vec<Volume> + Send + 'static,
    ) {
        if self
            .seed_state
            .compare_exchange(
                SEED_IDLE,
                SEED_IN_PROGRESS,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_err()
        {
            return;
        }
        let registry = self.clone();
        if thread::Builder::new()
            .name("mdshared-vol-seed".into())
            .spawn(move || {
                struct SeedResetGuard<'a>(&'a ProbeRegistry);
                impl Drop for SeedResetGuard<'_> {
                    fn drop(&mut self) {
                        let _ = self.0.seed_state.compare_exchange(
                            SEED_IN_PROGRESS,
                            SEED_IDLE,
                            Ordering::AcqRel,
                            Ordering::Acquire,
                        );
                    }
                }
                let _guard = SeedResetGuard(&registry);
                let vols = enumerate();
                if !vols.is_empty() {
                    registry.record_snapshot(&vols);
                }
            })
            .is_err()
        {
            let _ = self.seed_state.compare_exchange(
                SEED_IN_PROGRESS,
                SEED_IDLE,
                Ordering::AcqRel,
                Ordering::Acquire,
            );
        }
    }

    #[cfg(test)]
    pub(crate) fn is_snapshot_seeded(&self) -> bool {
        self.seed_state.load(Ordering::Acquire) == SEED_DONE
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
    pub(crate) fn live_uncertain_count(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .live_path_pool_threads
    }

    #[cfg(test)]
    pub(crate) fn in_flight_count(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .in_flight
            .len()
    }

    #[cfg(test)]
    pub(crate) fn last_gen_len(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .snapshot
            .last_gen
            .len()
    }

    #[cfg(test)]
    pub(crate) fn confirmed_guid_for(&self, root: &Path) -> Option<String> {
        let key = normalize_key(root);
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .snapshot
            .active
            .get(&key)
            .and_then(|m| m.confirmed_guid.clone())
    }

    #[cfg(test)]
    pub(crate) fn longest_match_root(&self, path: &Path) -> Option<PathBuf> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .snapshot
            .longest_prefix_match(path)
            .map(|m| m.root.clone())
    }

    fn submit_volume(
        self: &Arc<Self>,
        vol: Volume,
        slot: usize,
        sink: Weak<dyn WaiterSink>,
        prober: Arc<dyn Fn(Volume) -> Volume + Send + Sync>,
    ) -> Result<(String, u64), ()> {
        let expected_remote = (vol.status != ProbeStatus::Cached)
            .then(|| vol.remote_target.clone())
            .flatten();
        let target = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.snapshot
                .resolve_volume(&vol.root, vol.kind, vol.status == ProbeStatus::Cached)
        };
        self.submit(
            target,
            expected_remote,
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
    ) -> Result<(String, u64), ()> {
        let target = {
            let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.snapshot.resolve_path(&path)
        };
        self.submit(target, None, slot, sink, Box::new(move || prober(&path)))
    }

    /// Submits a probe under its physical `slot_key` and result-sharing `dedupe_key`:
    /// - If `slot_key` already has a live thread with matching `(dedupe_key, generation, kind)`,
    ///   attaches as a waiter onto that thread.
    /// - If `slot_key` already has a live thread with a different `dedupe_key`, generation or
    ///   kind, NEVER spawns a second thread and NEVER shares the unrelated/obsolete result:
    ///   queues behind it so this request runs only after the active thread exits (or times out
    ///   cleanly at its own deadline).
    /// - Otherwise starts immediately if the global/lane/uncertain caps allow, else queues in
    ///   `pending`.
    fn submit(
        self: &Arc<Self>,
        target: ResolvedTarget,
        expected_remote: Option<String>,
        slot: usize,
        sink: Weak<dyn WaiterSink>,
        work: WorkFn,
    ) -> Result<(String, u64), ()> {
        let id = self.next_waiter_id.fetch_add(1, Ordering::Relaxed);
        let waiter = Waiter {
            id,
            slot,
            expected_remote,
            sink,
        };
        let slot_key = target.slot_key;

        let to_spawn = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(active) = st.in_flight.get_mut(&slot_key) {
                if active.dedupe_key == target.dedupe_key
                    && active.generation == target.generation
                    && active.kind == target.kind
                {
                    active.waiters.push(waiter);
                    return Ok((slot_key, id));
                }
                // Different path, generation, or kind while a thread is still live on this
                // physical slot: never spawn a second thread and never share the result.
                if let Some(p) = st.pending.iter_mut().find(|p| {
                    p.slot_key == slot_key
                        && p.dedupe_key == target.dedupe_key
                        && p.generation == target.generation
                        && p.kind == target.kind
                }) {
                    p.waiters.push(waiter);
                    return Ok((slot_key, id));
                }
                Self::reap_pending(&mut st);
                if st.pending.len() >= MAX_PENDING_PROBES {
                    return Err(());
                }
                st.pending.push_back(PendingTask {
                    slot_key: slot_key.clone(),
                    dedupe_key: target.dedupe_key,
                    enclosing_key: target.enclosing_key,
                    gen_root_key: target.gen_root_key,
                    kind: target.kind,
                    generation: target.generation,
                    submitted_global_gen: target.submitted_global_gen,
                    is_fixed_local: target.is_fixed_local,
                    work,
                    waiters: vec![waiter],
                });
                return Ok((slot_key, id));
            }

            if let Some(p) = st.pending.iter_mut().find(|p| {
                p.slot_key == slot_key
                    && p.dedupe_key == target.dedupe_key
                    && p.generation == target.generation
                    && p.kind == target.kind
            }) {
                p.waiters.push(waiter);
                return Ok((slot_key, id));
            }

            if st.can_start_now(
                target.is_fixed_local,
                target.enclosing_key.as_deref(),
                &slot_key,
            ) {
                st.live_threads += 1;
                st.acquire_slot_counts(target.is_fixed_local, target.enclosing_key.as_deref());
                st.in_flight.insert(
                    slot_key.clone(),
                    InFlightTarget {
                        dedupe_key: target.dedupe_key,
                        kind: target.kind,
                        generation: target.generation,
                        waiters: vec![waiter],
                    },
                );
                Some(RunningTask {
                    slot_key: slot_key.clone(),
                    enclosing_key: target.enclosing_key,
                    gen_root_key: target.gen_root_key,
                    generation: target.generation,
                    submitted_global_gen: target.submitted_global_gen,
                    is_fixed_local: target.is_fixed_local,
                    work,
                })
            } else {
                Self::reap_pending(&mut st);
                if st.pending.len() >= MAX_PENDING_PROBES {
                    return Err(());
                }
                st.pending.push_back(PendingTask {
                    slot_key: slot_key.clone(),
                    dedupe_key: target.dedupe_key,
                    enclosing_key: target.enclosing_key,
                    gen_root_key: target.gen_root_key,
                    kind: target.kind,
                    generation: target.generation,
                    submitted_global_gen: target.submitted_global_gen,
                    is_fixed_local: target.is_fixed_local,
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

        Ok((slot_key, id))
    }

    fn reap_pending(st: &mut RegistryState) {
        let snapshot = &st.snapshot;
        let mut kept = VecDeque::with_capacity(st.pending.len());
        for mut p in st.pending.drain(..) {
            if snapshot.is_task_stale(p.gen_root_key.as_deref(), p.generation) {
                continue;
            }
            p.waiters.retain(|w| w.sink.strong_count() > 0);
            if !p.waiters.is_empty() {
                kept.push_back(p);
            }
        }
        st.pending = kept;
    }

    fn spawn_worker(self: &Arc<Self>, first: RunningTask) -> io::Result<()> {
        let registry = self.clone();
        let slot_on_err = first.slot_key.clone();
        let fixed_on_err = first.is_fixed_local;
        let enclosing_on_err = first.enclosing_key.clone();
        if let Err(err) = thread::Builder::new()
            .name("mdshared-vol-probe".into())
            .spawn(move || {
                registry.worker_loop(first);
            })
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.in_flight.remove(&slot_on_err);
            st.live_threads = st.live_threads.saturating_sub(1);
            st.release_slot_counts(fixed_on_err, enclosing_on_err.as_deref());
            return Err(err);
        }
        Ok(())
    }

    fn worker_loop(self: Arc<Self>, mut task: RunningTask) {
        loop {
            let mut guard = TaskPanicGuard {
                registry: &self,
                slot_key: Some(task.slot_key.clone()),
                enclosing_key: task.enclosing_key.clone(),
                gen_root_key: task.gen_root_key.clone(),
                generation: task.generation,
                is_fixed_local: task.is_fixed_local,
            };
            let result = (task.work)();
            guard.disarm();

            let (waiters, stale, next) = {
                let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let waiters = st
                    .in_flight
                    .remove(&task.slot_key)
                    .map(|e| e.waiters)
                    .unwrap_or_default();
                st.release_slot_counts(task.is_fixed_local, task.enclosing_key.as_deref());
                let stale = st
                    .snapshot
                    .is_task_stale(task.gen_root_key.as_deref(), task.generation)
                    || st.snapshot.record_probed(
                        &result,
                        task.gen_root_key.as_deref(),
                        task.generation,
                        task.submitted_global_gen,
                    );
                let next = st.pop_next_eligible();
                if next.is_none() {
                    st.live_threads = st.live_threads.saturating_sub(1);
                }
                (waiters, stale, next)
            };

            deliver_waiters(waiters, stale, Ok(result));

            match next {
                Some(next_task) => task = next_task,
                None => return,
            }
        }
    }

    fn finish_panicked(
        self: &Arc<Self>,
        slot_key: String,
        enclosing_key: Option<String>,
        gen_root_key: Option<String>,
        generation: u64,
        is_fixed_local: bool,
    ) {
        let (waiters, stale, replacement) = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let waiters = st
                .in_flight
                .remove(&slot_key)
                .map(|e| e.waiters)
                .unwrap_or_default();
            st.release_slot_counts(is_fixed_local, enclosing_key.as_deref());
            let stale = st
                .snapshot
                .is_task_stale(gen_root_key.as_deref(), generation);
            if let Some(next_task) = st.pop_next_eligible() {
                (waiters, stale, Some(next_task))
            } else {
                st.live_threads = st.live_threads.saturating_sub(1);
                (waiters, stale, None)
            }
        };

        deliver_waiters(waiters, stale, Err(()));

        if let Some(next_task) = replacement {
            let _ = self.spawn_worker(next_task);
        }
    }

    fn unregister_many(&self, tickets: &[(String, u64)]) {
        if tickets.is_empty() {
            return;
        }
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        for (slot_key, id) in tickets {
            if let Some(entry) = st.in_flight.get_mut(slot_key) {
                entry.waiters.retain(|w| w.id != *id);
            }
            let mut i = 0;
            while i < st.pending.len() {
                if &st.pending[i].slot_key == slot_key {
                    st.pending[i].waiters.retain(|w| w.id != *id);
                    if st.pending[i].waiters.is_empty() {
                        st.pending.remove(i);
                        continue;
                    }
                }
                i += 1;
            }
        }
    }
}

fn deliver_waiters(waiters: Vec<Waiter>, stale: bool, result: Result<Volume, ()>) {
    for waiter in waiters {
        let Some(sink) = waiter.sink.upgrade() else {
            continue;
        };
        if stale {
            sink.deliver(waiter.slot, Err(()));
            continue;
        }
        match &result {
            Ok(vol) => {
                // Discard if a same-kind network replacement changed `remote_target` relative to
                // what fresh enumeration already observed for this waiter.
                let remote_mismatch = matches!(
                    (
                        waiter.expected_remote.as_deref(),
                        vol.remote_target.as_deref(),
                    ),
                    (Some(expected), Some(actual)) if !eq_remote(expected, actual)
                );
                if remote_mismatch {
                    sink.deliver(waiter.slot, Err(()));
                } else {
                    sink.deliver(waiter.slot, Ok(vol.clone()));
                }
            }
            Err(()) => sink.deliver(waiter.slot, Err(())),
        }
    }
}

/// Ensures a panicking worker thread always releases its process-wide and per-target slots.
struct TaskPanicGuard<'a> {
    registry: &'a Arc<ProbeRegistry>,
    slot_key: Option<String>,
    enclosing_key: Option<String>,
    gen_root_key: Option<String>,
    generation: u64,
    is_fixed_local: bool,
}

impl TaskPanicGuard<'_> {
    fn disarm(&mut self) {
        self.slot_key = None;
    }
}

impl Drop for TaskPanicGuard<'_> {
    fn drop(&mut self) {
        if let Some(slot_key) = self.slot_key.take() {
            self.registry.finish_panicked(
                slot_key,
                self.enclosing_key.take(),
                self.gen_root_key.take(),
                self.generation,
                self.is_fixed_local,
            );
        }
    }
}

// -----------------------------------------------------------------------------------------------
// VolumeProbe (batch of per-volume probes)
// -----------------------------------------------------------------------------------------------

struct Slot {
    original: Volume,
    ticket: Option<(String, u64)>,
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
/// [`Kind::Fixed`] local drives) and a strict limit of one live thread per physical mount root
/// across all generations.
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
    ticket: Option<(String, u64)>,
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
/// the in-memory mount snapshot (searching nested mount roots before drive-letter roots;
/// uncertain paths run in the non-reserved pool capped at [`MAX_UNCERTAIN_PATH_PROBES`] live
/// workers and at most one per enclosing drive letter or UNC share) and shares the process-wide
/// and per-physical-slot caps with [`VolumeProbe`]. Results are shared only between requests for
/// the same normalised path.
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
        let registry = global_registry();
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        registry.ensure_unix_snapshot_seeded();
        Self::start_with_registry(
            registry,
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
