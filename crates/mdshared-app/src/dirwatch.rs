//! Watches one folder and says what changed in it, one [`dirlist::Change`] per entry, so a
//! file manager's [`Listing`](crate::dirlist::Listing) can apply the report without reading the
//! folder again.
//!
//! The OS watcher ([`FileWatcher`](crate::watch::FileWatcher)) says only "something in this
//! folder". This module turns a burst of raw events into a short, settled report:
//!
//! - a creation followed by modifications is one [`Change::Created`](crate::dirlist::Change::Created);
//! - a creation followed by a removal is nothing at all (the list never saw it);
//! - a removal followed by a creation of the same path is a
//!   [`Change::Modified`](crate::dirlist::Change::Modified);
//! - a rename chain `a` to `b` to `c` is one rename from `a` to `c`;
//! - a burst of modifications is one [`Change::Modified`](crate::dirlist::Change::Modified).
//!
//! A report is ordered so that it can be applied top to bottom: anything that takes a name away
//! (a rename's old name, or a removal) comes before anything that puts an entry under that name
//! (a creation, a modification, or a rename's new name). A backup on save, which renames `f` to
//! `f~` and then writes a new `f`, is therefore a rename followed by a creation, and log
//! rotation moves the oldest file first. When the pending verdicts cannot be ordered — two
//! renames that swap their names, say — only the renames in the cycle are broken into a removal
//! and a modification, and each name's fate is read from the disk instead; a rename outside the
//! cycle is reported as a rename, so the selection can follow it.
//!
//! The work is split the way the rest of the repository splits a model from its edges:
//!
//! - [`Coalescer`] is the model. It has no clock and no disk: its events arrive with the
//!   [`Instant`] they happened at, and it answers [`Verdict`]s that name paths, so it can be
//!   tested with nothing but numbers and lists;
//! - [`DirWatcher`] is the edge. It watches one folder with `notify`, feeds the coalescer on its
//!   own thread, reads each changed path's details there, and wakes the application the way
//!   [`FileWatcher`](crate::watch::FileWatcher) does: once, and none again until
//!   [`woken`](DirWatcher::woken) is called.
//!
//! The root the OS watcher is given is worked out once, at start (`std::path::absolute` on
//! Windows and Linux, `canonicalize` on macOS), and every event path is compared against it as
//! it is: the callback touches no disk. The watcher then rewrites every path as the folder the
//! caller gave, joined with the event's own file name, so the paths match
//! [`Listing`](crate::dirlist::Listing)'s exact matching even where the platform reports another
//! spelling (`/private/var` for `/var` on macOS). An event whose parent is not that root is
//! dropped. A name inside the folder is still the platform's own: on Windows it may come back in
//! 8.3 short form, which is a different path to the list.
//!
//! Rename pairing differs by platform. Windows reports the old and the new name as two events,
//! Linux pairs them with an inotify cookie (and also reports a pair carrying both names), and
//! macOS FSEvents cannot pair them at all. A rename that cannot be paired falls back to a
//! removal of the name that went and a creation of the name that arrived: an unpaired old name
//! is a [`Change::Removed`](crate::dirlist::Change::Removed) when the quiet period ends, and an
//! unpaired new name is a [`Change::Created`](crate::dirlist::Change::Created) at once. macOS
//! reports a rename as one path with no side; it requests a rescan so the list uses the actual
//! names in the directory, even on case-insensitive volumes.
//!
//! An overflow, ambiguous rename, or unreadable entry can yield [`Signal::Rescan`] instead of
//! changes. A fresh read of the directory is needed then. When the watched folder itself is
//! deleted or renamed, the callback only says the
//! folder may be gone; the worker confirms it (the folder is not there, or on Unix is not the
//! same folder) before [`Signal::Lost`] is emitted, and a folder that is still the same one is
//! a [`Signal::Rescan`] instead. On Windows, notify 8.2.1 can silently fail to start or continue
//! a watch, and can miss overflows without asking for a rescan. Periodic full reads and
//! re-registration recover the current listing without depending on a native event.
//!
//! A burst is eligible to settle after [`DEBOUNCE`] without a new event, or at [`MAX_WAIT`]
//! after its first callback. This bounds the coalescer's wait, not the OS or disk read.
//!
//! Only entries directly inside the watched folder are reported. A rename out of the folder is
//! its removal, a rename into it its creation, and an event about any other path (a file's
//! contents, a subfolder's entries) is dropped.
//!
//! Deliberately not here:
//!
//! - no recursion: a subfolder's own entries are not watched, and F1's `Listing` reads a
//!   subfolder when it is expanded;
//! - no file operations and no undo (F3), no volumes (F4), no icons (F5);
//! - no drawing and no selection: the application owns both;
//! - no clock read inside [`Coalescer`], and no disk read inside it either; the watcher is what
//!   reads the clock and the disk.

mod backend;
mod order;
mod queues;
mod reconcile;
mod resolve;
mod translate;
mod worker;

use crate::dirlist::{Change, Entry};
use notify::{RecursiveMode, Watcher as _};
use order::{Item, settled};
use queues::{Inbox, Shared};
use reconcile::{DEFAULT_INTERVAL, Periodic};
#[cfg(test)]
use resolve::{lost_signal, signal_of};
use resolve::{read_from_root, register};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use translate::{Translator, translation};

/// How long the coalescer waits for the events of one operation to stop before it reports them,
/// unless the caller asks for another quiet period with [`DirWatcher::with_debounce`].
pub const DEBOUNCE: Duration = Duration::from_millis(100);

/// The longest the coalescer defers eligibility to flush, even while more events keep arriving.
pub const MAX_WAIT: Duration = Duration::from_secs(1);

/// One raw event, as a platform watcher saw it, before the quiet period settles it.
///
/// The variants mirror [`Change`], except that every one carries a path where a `Change` carries
/// the details read from the disk: reading those is the watcher's job, not the model's. The
/// platform adapter decides which variant a raw event is; [`DirWatcher`] builds them from
/// `notify`'s events, and a test builds them by hand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RawChange {
    /// A name appeared.
    Created(PathBuf),
    /// A name vanished.
    Removed(PathBuf),
    /// A name's details changed.
    Modified(PathBuf),
    /// A rename started at this old name; the matching [`RenamedTo`](Self::RenamedTo) follows.
    RenamedFrom(PathBuf),
    /// A rename arrived at this new name; it pairs with an earlier
    /// [`RenamedFrom`](Self::RenamedFrom), or is a creation when none is waiting.
    RenamedTo(PathBuf),
    /// A rename whose old and new names arrived together.
    Renamed {
        /// The name the entry had.
        from: PathBuf,
        /// The name the entry has now.
        to: PathBuf,
    },
    /// Some events were lost: the folder must be read again in full.
    Rescan,
    /// The watched folder itself may have been deleted or renamed: the worker confirms it
    /// before the application is told the watch is over.
    Lost,
}

/// What the coalescer decided happened to one entry, before its details are read.
///
/// A [`Verdict`] names paths only. [`DirWatcher`] turns each one into a [`Signal`] by reading
/// the path it names; the conversion is the private `signal_of`, and its edge cases are tested
/// with entries made by hand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// An entry appeared, or a path was created that the list may already hold.
    Created(PathBuf),
    /// An entry is gone.
    Removed(PathBuf),
    /// An entry moved from one name to another.
    Renamed {
        /// The name the entry had.
        from: PathBuf,
        /// The name the entry has now.
        to: PathBuf,
    },
    /// An entry's details changed.
    Modified(PathBuf),
    /// Events were lost; the folder must be read again in full.
    Rescan,
    /// The watched folder may have been deleted or renamed; the watcher confirms it.
    Lost,
}

/// One report from a [`DirWatcher`], ready for a [`Listing`](crate::dirlist::Listing).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Signal {
    /// One settled change in the watched folder, to hand to
    /// [`Listing::apply`](crate::dirlist::Listing::apply).
    Changed(Change),
    /// Incremental changes are not reliable. The application must read the folder again, as with
    /// [`read`](crate::dirlist::read) and
    /// [`Listing::set_entries`](crate::dirlist::Listing::set_entries), because the changes that
    /// were missed or could not be resolved cannot be guessed.
    Rescan,
    /// The watch is over: the folder itself was deleted or renamed (confirmed by the worker),
    /// or the OS watcher failed. The application should drop the watcher and read the folder
    /// again, which will probably fail too; the list is what it was.
    Lost,
}

/// What is known about one path since the quiet period began.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Track {
    /// Created, and not removed or renamed since.
    Created,
    /// Modified, or removed and then created again.
    Modified,
    /// Removed, and not created again since.
    Removed,
    /// A rename landed here: `from` is the first name of the chain when the entry moved,
    /// and `None` when it was created (or came from outside the folder). A removal or a rename
    /// of this name reports the name itself as removed, because the list may hold the entry the
    /// landing replaced.
    Landed {
        /// The first name of the rename chain that ends here, when it moved.
        from: Option<PathBuf>,
    },
}

/// What a rename turns into at its destination.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Origin {
    /// The entry did not exist under its old name: it was created and then renamed.
    Fresh,
    /// The entry existed under this first name and moved.
    Moved(PathBuf),
}

/// A rename whose old name was seen and whose new name has not arrived yet.
#[derive(Clone, Debug, PartialEq, Eq)]
struct OpenFrom {
    /// The old name.
    path: PathBuf,
    /// What the new name will become.
    origin: Origin,
}

/// The coalescing itself: raw events with timestamps in, settled [`Verdict`]s out, and no I/O.
///
/// Feed every raw event with the [`Instant`] it was seen at through [`push`](Self::push), then
/// ask [`deadline`](Self::deadline) when the current burst will be ready and call
/// [`flush`](Self::flush) no earlier than that. A flush before the deadline gives nothing and
/// keeps the burst open, so an application may call it on any schedule.
///
/// The paths are compared exactly, as [`dirlist`](crate::dirlist) compares them: a path is inside
/// the folder when its parent is exactly the folder, the same spelling the folder's own reading
/// gives its entries.
#[derive(Clone, Debug)]
pub struct Coalescer {
    folder: PathBuf,
    debounce: Duration,
    max_wait: Duration,
    /// What is pending for each path, by path.
    paths: HashMap<PathBuf, Track>,
    /// Renames whose old name has been seen and whose new name has not, oldest first.
    open: VecDeque<OpenFrom>,
    /// Tracked halves are independent of the public, untracked FIFO.
    tracked: HashMap<usize, OpenFrom>,
    /// Compatibility for callers that echo an untracked pair immediately after its halves.
    last_pair: Option<(PathBuf, PathBuf)>,
    /// Only pairs made from untracked halves can have a redundant complete event.
    split_pairs: HashSet<(PathBuf, PathBuf)>,
    /// The time of the most recent accepted event; `None` when nothing is pending.
    last_at: Option<Instant>,
    /// The time of the first accepted event since the last flush.
    first_at: Option<Instant>,
    /// Events were lost, so nothing pending matters any more.
    rescan: bool,
    /// The watch is over; nothing pending matters any more.
    lost: bool,
}

impl Coalescer {
    /// A coalescer for entries directly inside `folder`, settling each burst `debounce` after
    /// its last event, and never later than [`MAX_WAIT`] after its first.
    ///
    /// A zero debounce settles at once: the next [`flush`](Self::flush) reports what it has,
    /// which is what a caller that wants no delay asks for.
    pub fn new(folder: impl Into<PathBuf>, debounce: Duration) -> Coalescer {
        Coalescer::with_max_wait(folder, debounce, MAX_WAIT)
    }

    /// [`new`](Self::new), with a longest wait of the caller's choosing, for a test or an
    /// application that wants a different ceiling.
    pub fn with_max_wait(
        folder: impl Into<PathBuf>,
        debounce: Duration,
        max_wait: Duration,
    ) -> Coalescer {
        Coalescer {
            folder: folder.into(),
            debounce,
            max_wait,
            paths: HashMap::new(),
            open: VecDeque::new(),
            tracked: HashMap::new(),
            last_pair: None,
            split_pairs: HashSet::new(),
            last_at: None,
            first_at: None,
            rescan: false,
            lost: false,
        }
    }

    /// The folder whose entries are reported; its subfolders are not.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Feeds one raw event seen at `at`.
    ///
    /// An event about a path that is not directly inside the folder is dropped and does not
    /// extend the quiet period. After a [`RawChange::Rescan`] every later event is dropped until
    /// [`flush`](Self::flush) reports the rescan, because the events that follow may be
    /// duplicates of what the fresh read will find anyway; a [`RawChange::Lost`] replaces
    /// whatever was pending, and needs no events after it.
    /// A complete rename that might be a delayed echo of untracked halves requests a rescan.
    pub fn push(&mut self, change: RawChange, at: Instant) {
        self.push_tracked(change, at, None);
    }

    fn push_tracked(&mut self, change: RawChange, at: Instant, cookie: Option<usize>) {
        let last_pair = self.last_pair.take();
        if self.lost {
            return;
        }
        if let RawChange::Lost = change {
            self.lost = true;
            self.rescan = false;
            self.paths.clear();
            self.open.clear();
            self.tracked.clear();
            self.split_pairs.clear();
            self.touch(at);
            return;
        }
        if self.rescan {
            return;
        }
        match change {
            RawChange::Lost => {}
            RawChange::Rescan => {
                self.rescan = true;
                self.paths.clear();
                self.open.clear();
                self.tracked.clear();
                self.split_pairs.clear();
                self.touch(at);
            }
            RawChange::Created(path) => {
                if self.inside(&path) {
                    self.created(path);
                    self.touch(at);
                }
            }
            RawChange::Removed(path) => {
                if self.inside(&path) {
                    self.removed(path);
                    self.touch(at);
                }
            }
            RawChange::Modified(path) => {
                if self.inside(&path) {
                    self.modified(path);
                    self.touch(at);
                }
            }
            RawChange::RenamedFrom(path) => {
                if self.inside(&path) {
                    self.from(path, cookie);
                    self.touch(at);
                }
            }
            RawChange::RenamedTo(path) => {
                if self.inside(&path) {
                    self.to(path, cookie);
                    self.touch(at);
                }
            }
            RawChange::Renamed { from, to } => {
                let inside_from = self.inside(&from);
                let inside_to = self.inside(&to);
                if inside_from && inside_to {
                    let pair = (from, to);
                    if self.split_pairs.contains(&pair) {
                        let source_absent =
                            matches!(self.paths.get(&pair.0), None | Some(Track::Removed));
                        if last_pair.as_ref() != Some(&pair) || !source_absent {
                            self.push(RawChange::Rescan, at);
                        }
                    } else {
                        let (from, to) = pair;
                        let origin = self.depart(&from);
                        self.land(to, origin);
                        self.touch(at);
                    }
                    return;
                } else if inside_from {
                    self.removed(from);
                } else if inside_to {
                    self.land(to, Origin::Fresh);
                } else {
                    return;
                }
                self.touch(at);
            }
        }
    }

    /// When the burst that is open now may be reported: the last accepted event plus the
    /// debounce, but never the first accepted event plus the longest wait. `None` when nothing
    /// is pending.
    ///
    /// A flush before this instant gives nothing. When the addition overflows an `Instant`,
    /// this is the last event's own time, so the burst is reported at once rather than never.
    pub fn deadline(&self) -> Option<Instant> {
        let last = self.last_at?;
        if self.is_idle() {
            return None;
        }
        let mut deadline = last.checked_add(self.debounce).unwrap_or(last);
        if let Some(first) = self.first_at
            && let Some(cap) = first.checked_add(self.max_wait)
        {
            deadline = deadline.min(cap);
        }
        Some(deadline)
    }

    /// Reports the settled burst as one verdict per entry, at `now`, and forgets it.
    ///
    /// `now` before [`deadline`](Self::deadline) gives an empty list and keeps the burst. At or
    /// after it, every pending path is reported once; a rename whose new name never arrived is
    /// reported as a removal of its old name.
    ///
    /// The report is ordered so that it can be applied top to bottom: anything that takes a name
    /// away comes before anything that puts an entry under that name. If no such order exists
    /// (two renames that swap their names), the renames are broken into a removal and a
    /// modification, and each name's fate is read from the disk instead.
    pub fn flush(&mut self, now: Instant) -> Vec<Verdict> {
        let Some(deadline) = self.deadline() else {
            return Vec::new();
        };
        if now < deadline {
            return Vec::new();
        }
        self.last_at = None;
        self.first_at = None;
        self.last_pair = None;
        self.split_pairs.clear();
        if self.lost {
            self.lost = false;
            self.paths.clear();
            self.open.clear();
            return vec![Verdict::Lost];
        }
        if self.rescan {
            self.rescan = false;
            self.paths.clear();
            self.open.clear();
            return vec![Verdict::Rescan];
        }
        let mut named: Vec<(PathBuf, Track)> = self.paths.drain().collect();
        // The map has no order of its own; sorting keeps the report the same for the same
        // events in every run.
        named.sort_by(|a, b| a.0.cmp(&b.0));
        let mut items = Vec::with_capacity(named.len() + self.open.len() + self.tracked.len());
        for (path, track) in named {
            let verdict = match track {
                Track::Created => Verdict::Created(path),
                Track::Modified => Verdict::Modified(path),
                Track::Removed => Verdict::Removed(path),
                Track::Landed { from: Some(from) } if from == path => Verdict::Modified(path),
                Track::Landed { from: Some(from) } => Verdict::Renamed { from, to: path },
                Track::Landed { from: None } => Verdict::Created(path),
            };
            items.push(Item::new(verdict));
        }
        let mut tracked: Vec<_> = self.tracked.drain().collect();
        tracked.sort_unstable_by(|(a, left), (b, right)| left.path.cmp(&right.path).then(a.cmp(b)));
        for open in self
            .open
            .drain(..)
            .chain(tracked.into_iter().map(|(_, open)| open))
        {
            // A rename whose new name never arrived: the old name is gone. When its old name
            // was itself the destination of an earlier rename, the entry is gone under that
            // first name too, and the list may still hold it.
            if let Origin::Moved(first) = &open.origin
                && first != &open.path
            {
                items.push(Item::new(Verdict::Removed(first.clone())));
            }
            items.push(Item::new(Verdict::Removed(open.path)));
        }
        settled(items)
    }

    /// Whether nothing is pending.
    pub fn is_idle(&self) -> bool {
        !self.rescan
            && !self.lost
            && self.paths.is_empty()
            && self.open.is_empty()
            && self.tracked.is_empty()
    }

    /// Whether `path` is directly inside the folder, as the folder spells it.
    fn inside(&self, path: &Path) -> bool {
        path.parent() == Some(self.folder.as_path())
    }

    /// Remembers that `at` is the newest accepted event, and the first of the burst if it is.
    ///
    /// A burst whose events cancel each other out leaves nothing pending; its times are
    /// forgotten too, so a later event starts its own burst instead of inheriting a wait that
    /// has nearly run out.
    fn touch(&mut self, at: Instant) {
        self.last_at = Some(match self.last_at {
            Some(last) if last > at => last,
            _ => at,
        });
        if self.first_at.is_none() {
            self.first_at = Some(at);
        }
        if self.is_idle() {
            self.last_at = None;
            self.first_at = None;
            self.split_pairs.clear();
        }
    }

    /// A name appeared.
    fn created(&mut self, path: PathBuf) {
        match self.paths.insert(path.clone(), Track::Created) {
            // A creation after a removal of the same name: the entry is back, changed.
            Some(Track::Removed) => {
                self.paths.insert(path, Track::Modified);
            }
            // A rename was landing here and the name was created instead: the entry that was
            // moving is replaced, so its first name is gone.
            Some(Track::Landed { from: Some(from) }) => {
                self.paths.entry(from).or_insert(Track::Removed);
            }
            Some(Track::Landed { from: None })
            | Some(Track::Created)
            | Some(Track::Modified)
            | None => {}
        }
    }

    /// A name's details changed.
    fn modified(&mut self, path: PathBuf) {
        match self.paths.get_mut(&path) {
            // A removal and then a change of the same name is the entry back, changed.
            Some(track) => {
                if *track == Track::Removed {
                    *track = Track::Modified;
                }
            }
            None => {
                self.paths.insert(path, Track::Modified);
            }
        }
    }

    /// A name vanished.
    fn removed(&mut self, path: PathBuf) {
        match self.paths.remove(&path) {
            // Created and then removed: the list never saw it.
            Some(Track::Created) => {}
            // A rename landed here and the name is gone again. The list may hold the entry this
            // name had before the rename landed, so this name is removed too, as well as the
            // first name the entry came from.
            Some(Track::Landed { from }) => {
                self.paths.insert(path, Track::Removed);
                if let Some(from) = from {
                    self.paths.entry(from).or_insert(Track::Removed);
                }
            }
            Some(Track::Modified) | Some(Track::Removed) | None => {
                self.paths.insert(path, Track::Removed);
            }
        }
    }

    /// A rename left `path`.
    fn from(&mut self, path: PathBuf, cookie: Option<usize>) {
        if let Some(cookie) = cookie {
            if !self.tracked.contains_key(&cookie) {
                let origin = self.depart(&path);
                self.tracked.insert(cookie, OpenFrom { path, origin });
            }
            return;
        }
        // Some platforms repeat an old name; it is the same move.
        if self.open.iter().any(|open| open.path == path) {
            return;
        }
        let origin = self.depart(&path);
        self.open.push_back(OpenFrom { path, origin });
    }

    fn depart(&mut self, path: &Path) -> Origin {
        match self.paths.remove(path) {
            // A name a rename landed on, or a creation, is vacated: the list may still hold the
            // entry that was at this name before the burst, so this name is removed too. The
            // collapsed rename no longer names it (a chain keeps only its first and last names,
            // and a creation moved on becomes a creation at the destination).
            Some(Track::Landed { from }) => {
                self.paths.insert(path.to_owned(), Track::Removed);
                from.map(Origin::Moved).unwrap_or(Origin::Fresh)
            }
            Some(Track::Created) | Some(Track::Removed) => {
                self.paths.insert(path.to_owned(), Track::Removed);
                Origin::Fresh
            }
            Some(Track::Modified) | None => Origin::Moved(path.to_owned()),
        }
    }

    /// A rename arrived at `path`.
    fn to(&mut self, path: PathBuf, cookie: Option<usize>) {
        let open = match cookie {
            Some(cookie) => self.tracked.remove(&cookie),
            None => self.open.pop_front(),
        };
        let origin = match open {
            Some(open) => {
                if cookie.is_none() {
                    let pair = (open.path, path.clone());
                    self.split_pairs.insert(pair.clone());
                    self.last_pair = Some(pair);
                }
                open.origin
            }
            // No old name waiting: the entry was renamed into the folder from outside.
            None => Origin::Fresh,
        };
        self.land(path, origin);
    }

    fn land(&mut self, path: PathBuf, origin: Origin) {
        let track = match origin {
            Origin::Fresh => Track::Landed { from: None },
            Origin::Moved(from) => Track::Landed { from: Some(from) },
        };
        self.put(path, track);
    }

    /// Stores `track` for `path`, recording the removal of an entry that was moving here when
    /// the new one replaces it.
    fn put(&mut self, path: PathBuf, track: Track) {
        let landed_from = match &track {
            Track::Landed { from } => from.clone(),
            Track::Created | Track::Modified | Track::Removed => None,
        };
        if let Some(Track::Landed { from: Some(from) }) = self.paths.insert(path, track)
            && landed_from.as_ref() != Some(&from)
        {
            self.paths.entry(from).or_insert(Track::Removed);
        }
    }
}

/// What the OS watcher is given, and what its events are built from: the folder made absolute
/// without touching a disk (Windows and Linux report the path it was given), and canonicalised
/// on macOS, where FSEvents reports the canonical path.
fn notify_root(folder: &Path) -> io::Result<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        std::fs::canonicalize(folder)
    }
    #[cfg(not(target_os = "macos"))]
    {
        std::path::absolute(folder)
    }
}

/// Reads a path's entry, keeping filesystem errors for the worker.
type Read = dyn Fn(&Path) -> io::Result<Entry> + Send + Sync;

/// Settings for a new [`DirWatcher`]. Use [`DirWatcher::builder`] to start.
pub struct DirWatcherBuilder {
    folder: PathBuf,
    debounce: Duration,
    interval: Option<Duration>,
    initial: Option<Vec<Entry>>,
}

impl DirWatcherBuilder {
    /// Sets the quiet period before reporting native events, as in [`DirWatcher::with_debounce`].
    pub fn debounce(mut self, quiet: Duration) -> Self {
        self.debounce = quiet;
        self
    }

    /// Sets the time between the end of a full read and the next recovery cycle.
    ///
    /// The default is 30 seconds on Windows, to catch missed events without constantly
    /// enumerating large or remote directories. Other platforms default to disabled.
    /// `None` or a zero duration disables recovery; positive durations below one second
    /// are rounded up to one second.
    pub fn reconcile_interval(mut self, interval: Option<Duration>) -> Self {
        self.interval = interval.filter(|duration| !duration.is_zero());
        self
    }

    /// Supplies the caller's current full listing as the first comparison baseline.
    ///
    /// Use unfiltered entries with paths under the folder spelling passed to the builder.
    /// Without a baseline, the first successful recovery scan provides a snapshot through
    /// [`DirWatcher::take_with_snapshot`].
    /// This setting has no effect when recovery is disabled.
    pub fn initial_entries(mut self, entries: Vec<Entry>) -> Self {
        self.initial = Some(entries);
        self
    }

    /// Registers the watcher and starts its worker. Unlike [`DirWatcher::new`], this returns
    /// an error with details, including `WouldBlock` when 64 watcher worker pairs are outstanding.
    pub fn start(self, wake: impl Fn() + Send + Sync + 'static) -> io::Result<DirWatcher> {
        let root = notify_root(&self.folder)?;
        let read_root = root.clone();
        let periodic = self
            .interval
            .map(|interval| Periodic::new(interval, Instant::now(), self.initial))
            .transpose()?;
        DirWatcher::start(
            self.folder,
            root,
            self.debounce,
            wake,
            Arc::new(move |path| read_from_root(&read_root, path)),
            periodic,
        )
    }
}

/// Watches one folder and reports what changed in it, settled, as [`Signal`]s.
///
/// [`DirWatcher::new`] waits for registration. After that, a metadata worker owns the
/// [`Coalescer`] and reads changed entries, so neither the drawing thread nor the callback
/// performs that I/O. When a report is ready the worker calls the wake it was given
/// (once, until [`woken`](Self::woken) is called) and the application takes the report with
/// [`take`](Self::take).
///
/// Dropping the watcher signals both threads without waiting: a metadata read or native watcher
/// teardown may be blocked on a share. The metadata worker exits after any in-flight read
/// returns, without reading another entry or delivering its result.
pub struct DirWatcher {
    folder: PathBuf,
    /// Disconnects the native watcher's owner after `Drop` stops the inbox.
    _backend: backend::Owner,
    inbox: Arc<Inbox>,
    shared: Arc<Shared>,
}

impl DirWatcher {
    /// Configures a new watcher. This does not start threads or access the filesystem.
    pub fn builder(folder: impl Into<PathBuf>) -> DirWatcherBuilder {
        DirWatcherBuilder {
            folder: folder.into(),
            debounce: DEBOUNCE,
            interval: DEFAULT_INTERVAL,
            initial: None,
        }
    }

    /// Watches `folder` with a [`DEBOUNCE`] quiet period, calling `wake` when a report is ready.
    ///
    /// `None` on a reported startup error; use [`Self::builder`] for the reason. Windows
    /// enables periodic reconciliation for silent native failures by default.
    /// `wake` runs on the metadata worker: it must be cheap,
    /// must not block on anything the application holds, and must not panic. It is called with
    /// the watcher's inbox locked (so no report is published after a drop has begun), so it
    /// must not wait for a thread that is dropping this watcher: that drop waits for the lock.
    ///
    /// Every path in the report is this folder joined with the entry's own name, so the list's
    /// exact matching works wherever the platform spells paths another way. An entry's name is
    /// the platform's own; on Windows it may be the 8.3 short form, which is a different path to
    /// the list.
    pub fn new(
        folder: impl Into<PathBuf>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Option<DirWatcher> {
        DirWatcher::with_debounce(folder, DEBOUNCE, wake)
    }

    /// [`new`](Self::new), with a quiet period of the caller's choosing.
    ///
    /// A shorter period reports sooner and splits one operation into more reports; a longer one
    /// settles a save that writes several files. [`MAX_WAIT`] caps the coalescer's deadline
    /// regardless of the quiet period, not the time needed to read metadata or deliver a report.
    pub fn with_debounce(
        folder: impl Into<PathBuf>,
        debounce: Duration,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Option<DirWatcher> {
        Self::builder(folder).debounce(debounce).start(wake).ok()
    }

    /// Starts the watcher with the reader given, which tests may replace.
    fn start(
        folder: PathBuf,
        root: PathBuf,
        debounce: Duration,
        wake: impl Fn() + Send + Sync + 'static,
        read: Arc<Read>,
        periodic: Option<Periodic>,
    ) -> io::Result<DirWatcher> {
        let inbox = Arc::new(Inbox::default());
        let shared = Arc::new(Shared::default());
        let names = Translator::new(folder.clone(), root.clone());
        let for_events = Arc::clone(&inbox);
        let watch_root = root.clone();
        let restart_root = root.clone();
        let (backend, identity, permit) = backend::start(
            move || {
                let mut watcher =
                    notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                        let at = Instant::now();
                        for (change, cookie) in translation(event, &names) {
                            for_events.push(change, at, cookie);
                        }
                    })
                    .map_err(io::Error::other)?;
                let (watcher, identity) = register(&watch_root, || {
                    watcher
                        .watch(&watch_root, RecursiveMode::NonRecursive)
                        .map_err(io::Error::other)?;
                    Ok(watcher)
                })?;
                Ok(((watcher, identity), identity))
            },
            move |(watcher, original)| {
                #[cfg(unix)]
                if resolve::identity(&restart_root) != *original {
                    return Err(io::Error::other("watched directory changed before restart"));
                }
                #[cfg(not(unix))]
                let _ = original;
                // A backend that silently unwatched may legitimately return WatchNotFound.
                _ = watcher.unwatch(&restart_root);
                watcher
                    .watch(&restart_root, RecursiveMode::NonRecursive)
                    .map_err(io::Error::other)
            },
        )?;
        let worker = worker::Worker {
            inbox: Arc::clone(&inbox),
            shared: Arc::clone(&shared),
            coalescer: Coalescer::new(folder.clone(), debounce),
            read,
            root,
            started: identity,
            periodic,
        };
        let restart = backend.restart_handle();
        // The handle is dropped at once: the thread is not waited for. See `DirWatcher`.
        let for_ack = Arc::clone(&inbox);
        _ = permit.spawn(move || {
            worker.run(&wake, || {
                let for_ack = Arc::clone(&for_ack);
                restart.request(move |result| for_ack.restart_finished(result.is_ok()));
            });
        })?;
        Ok(DirWatcher {
            folder,
            _backend: backend,
            inbox,
            shared,
        })
    }

    /// The folder being watched, as it was given.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The settled reports waiting, in the order they were settled, and forgets them.
    ///
    /// A pending rescan can supersede incremental changes. A rescan deferred for a
    /// native rename follows that rename in the report instead. A lost watch supersedes both.
    /// This method discards any attached snapshot; recovery cannot assume an independent
    /// reread installed the same entries. With periodic recovery, that can mean reading the
    /// folder twice every interval, once by the worker and once by the caller in response to
    /// `Rescan`, even when nothing changed. Use [`Self::take_with_snapshot`] to install the
    /// worker's snapshot directly and continue with incremental recovery.
    ///
    /// Call [`woken`](Self::woken) before this, as [`FileWatcher::woken`](crate::watch::FileWatcher::woken)
    /// is called, so a report settled during the call wakes again instead of being missed.
    pub fn take(&self) -> Vec<Signal> {
        self.shared.take()
    }

    /// Drains reports and any exact directory snapshot attached to the first `Rescan`.
    ///
    /// Call [`Self::woken`] first. If entries are present, install them with
    /// [`crate::dirlist::Listing::set_entries`] instead of rereading for that first signal.
    /// Then apply the subsequent signals in order. `Some` with no entries means the folder
    /// was empty; `None` means there is no snapshot and a `Rescan` still needs a full read.
    /// The watcher compares future changes with the entries returned by this call, so
    /// install them before applying or taking any later reports.
    pub fn take_with_snapshot(&self) -> (Vec<Signal>, Option<Vec<Entry>>) {
        self.shared.take_with_snapshot()
    }

    /// Says the reports taken so far have been dealt with, so the next one wakes again.
    pub fn woken(&self) {
        self.shared.woken();
    }
}

impl Drop for DirWatcher {
    fn drop(&mut self) {
        // Ignore further callbacks before the owner's channel disconnects and starts teardown.
        self.inbox.stop();
    }
}

#[cfg(test)]
#[path = "dirwatch_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "dirwatch_model_tests.rs"]
mod model_tests;

#[cfg(test)]
#[path = "dirwatch_watcher_tests.rs"]
mod watcher_tests;
