//! An immutable folder and its visible rows. Only the worker builds either of them.
//! Deliberately not here: file operations, watching and selection. A changed folder
//! needs a fresh scan; keep paths for selection, never indices into an older view.

use super::{Column, Kind, Sort, natural_cmp};
use std::cmp::Ordering;
use std::ffi::{OsStr, OsString};
use std::fs::Metadata;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

mod reader;
pub use reader::{CompactEvent, CompactRead};
mod disposal;
use disposal::{Deferred, Permit};
mod views;
pub use views::ViewJob;

/// What the scan knows without opening a link or asking for its target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReparseKind {
    /// Neither a link nor a Windows reparse point.
    None,
    /// A Windows directory link (includes junctions and volume mount points).
    DirectoryLink,
    /// A Windows file link, or a Unix symlink (target type deliberately unknown).
    Link,
    /// Another Windows reparse point, possibly a cloud provider's.
    Other,
}

/// Flags taken from the directory entry itself. The reparse classification uses
/// the standard library's file type, not a second open to query the reparse tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attributes {
    /// Hidden attribute on Windows; a leading dot elsewhere.
    pub hidden: bool,
    /// Windows system attribute; false elsewhere.
    pub system: bool,
    /// Read-only permission bit, not an access check.
    pub read_only: bool,
    /// Windows offline attribute; false elsewhere.
    pub offline: bool,
    /// Windows recall-on-open, recall-on-data-access or unpinned hint.
    /// Absence does not prove a file is local. Also check `offline` and `reparse`.
    pub placeholder: bool,
    /// Link or other redirection reported by the scan.
    pub reparse: ReparseKind,
}

#[cfg(windows)]
fn windows_attributes(bits: u32, link: bool) -> Attributes {
    use windows_sys::Win32::Storage::FileSystem::*;
    Attributes {
        hidden: bits & FILE_ATTRIBUTE_HIDDEN != 0,
        system: bits & FILE_ATTRIBUTE_SYSTEM != 0,
        read_only: bits & FILE_ATTRIBUTE_READONLY != 0,
        offline: bits & FILE_ATTRIBUTE_OFFLINE != 0,
        placeholder: bits
            & (FILE_ATTRIBUTE_RECALL_ON_OPEN
                | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
                | FILE_ATTRIBUTE_UNPINNED)
            != 0,
        reparse: if link && bits & FILE_ATTRIBUTE_DIRECTORY != 0 {
            ReparseKind::DirectoryLink
        } else if link {
            ReparseKind::Link
        } else if bits & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            ReparseKind::Other
        } else {
            ReparseKind::None
        },
    }
}

/// One borrowed row. Use `name` for identity, `name.to_string_lossy()` for display.
#[derive(Clone, Copy, Debug)]
pub struct CompactEntry<'a> {
    /// Lossless final component, even for an unpaired surrogate or non-UTF-8 bytes.
    pub name: &'a OsStr,
    /// As in [`super::Entry`], links are `Other`.
    pub kind: Kind,
    /// Size reported by the scan; folder contents are never counted.
    pub size: u64,
    /// Last modification, if available.
    pub modified: Option<SystemTime>,
    /// Creation time, if available.
    pub created: Option<SystemTime>,
    /// Flags of this entry, not of any target.
    pub attributes: Attributes,
}

/// Options for a worker-prepared view. By default sort by name, hide hidden
/// entries and apply no text filter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompactView {
    /// Folders first in both directions, with the same ties as [`super::Listing`].
    pub sort: Sort,
    /// Include hidden entries when true.
    pub show_hidden: bool,
    /// Case-insensitive substring of the display name. Empty matches everything.
    pub filter: String,
}

impl Default for CompactView {
    fn default() -> Self {
        Self {
            sort: Sort::DEFAULT,
            show_hidden: false,
            filter: String::new(),
        }
    }
}

// Preserve native precision. Windows directory records carry both integer FILETIMEs.
// Elsewhere keep the platform's integer seconds/nanoseconds including missing times.
#[cfg(windows)]
type Stamp = u64;
#[cfg(not(windows))]
type Stamp = Option<SystemTime>;

#[cfg(windows)]
fn time(t: Stamp) -> Option<SystemTime> {
    use std::time::{Duration, UNIX_EPOCH};
    let epoch = UNIX_EPOCH.checked_sub(Duration::from_secs(11_644_473_600))?;
    epoch.checked_add(Duration::new(t / 10_000_000, (t % 10_000_000) as u32 * 100))
}

#[cfg(not(windows))]
fn time(t: Stamp) -> Option<SystemTime> {
    t
}

#[derive(Clone, Copy)]
struct Record {
    size: u64,
    modified: Stamp,
    created: Stamp,
    end: u32,
    kind: Kind,
    flags: u8,
    reparse: ReparseKind,
}

impl Record {
    const HIDDEN: u8 = 1;
    const SYSTEM: u8 = 2;
    const READ_ONLY: u8 = 4;
    const OFFLINE: u8 = 8;
    const PLACEHOLDER: u8 = 16;
    const RAW: u8 = 32;

    fn scan(name: &OsStr, meta: &Metadata) -> Self {
        let ty = meta.file_type();
        #[cfg(windows)]
        use std::os::windows::fs::MetadataExt;
        #[cfg(windows)]
        let (modified, created, a) = (
            meta.last_write_time(),
            meta.creation_time(),
            windows_attributes(meta.file_attributes(), ty.is_symlink()),
        );
        #[cfg(not(windows))]
        let (modified, created, a) = (
            meta.modified().ok(),
            meta.created().ok(),
            Attributes {
                hidden: name.as_encoded_bytes().first() == Some(&b'.'),
                system: false,
                read_only: meta.permissions().readonly(),
                offline: false,
                placeholder: false,
                reparse: if ty.is_symlink() {
                    ReparseKind::Link
                } else {
                    ReparseKind::None
                },
            },
        );
        let kind = if ty.is_symlink() {
            Kind::Other
        } else if ty.is_dir() {
            Kind::Folder
        } else if ty.is_file() {
            Kind::File
        } else {
            Kind::Other
        };
        let mut flags = 0;
        for (set, bit) in [
            (a.hidden, Self::HIDDEN),
            (a.system, Self::SYSTEM),
            (a.read_only, Self::READ_ONLY),
            (a.offline, Self::OFFLINE),
            (a.placeholder, Self::PLACEHOLDER),
            (name.to_str().is_none(), Self::RAW),
        ] {
            if set {
                flags |= bit;
            }
        }
        Self {
            size: meta.len(),
            modified,
            created,
            end: 0,
            kind,
            flags,
            reparse: a.reparse,
        }
    }

    fn attributes(self) -> Attributes {
        Attributes {
            hidden: self.flags & Self::HIDDEN != 0,
            system: self.flags & Self::SYSTEM != 0,
            read_only: self.flags & Self::READ_ONLY != 0,
            offline: self.flags & Self::OFFLINE != 0,
            placeholder: self.flags & Self::PLACEHOLDER != 0,
            reparse: self.reparse,
        }
    }
}

// One UTF-8 arena doubles as the OS name store for ordinary names. Stable Rust
// cannot slice arbitrary OsStr safely, so only exceptional names need a side table.
// Repeated lower-case offsets mean "use the display name", not an empty key.
#[derive(Default)]
struct Store {
    records: Vec<Record>,
    names: String,
    raw: Vec<(u32, OsString)>,
    lower: String,
    ends: Vec<u32>,
    #[cfg(test)]
    disposal: Option<tests::Probe>,
}

fn offset(n: usize) -> io::Result<u32> {
    u32::try_from(n).map_err(|_| io::Error::other("compact folder exceeds 32-bit arena"))
}

impl Store {
    fn push(&mut self, name: &OsStr, mut record: Record) -> io::Result<()> {
        let i = offset(self.records.len())?;
        let display = name.to_string_lossy();
        self.names.push_str(&display);
        record.end = offset(self.names.len())?;
        if record.flags & Record::RAW != 0 {
            self.raw.push((i, name.to_owned()));
        }
        if !display.is_ascii() || display.bytes().any(|b| b.is_ascii_uppercase()) {
            let lower = display.to_lowercase();
            if lower != display {
                self.lower.push_str(&lower);
            }
        }
        self.ends.push(offset(self.lower.len())?);
        self.records.push(record);
        Ok(())
    }

    fn display(&self, i: usize) -> &str {
        let start = if i == 0 { 0 } else { self.records[i - 1].end };
        &self.names[start as usize..self.records[i].end as usize]
    }

    fn key(&self, i: usize) -> &str {
        let start = if i == 0 { 0 } else { self.ends[i - 1] };
        let end = self.ends[i];
        if start == end {
            self.display(i)
        } else {
            &self.lower[start as usize..end as usize]
        }
    }

    fn name(&self, i: usize) -> &OsStr {
        if self.records[i].flags & Record::RAW != 0 {
            let j = self.raw.partition_point(|&(index, _)| (index as usize) < i);
            &self.raw[j].1
        } else {
            OsStr::new(self.display(i))
        }
    }

    fn compare(&self, i: usize, j: usize, sort: Sort) -> Ordering {
        let (a, b) = (&self.records[i], &self.records[j]);
        (b.kind == Kind::Folder)
            .cmp(&(a.kind == Kind::Folder))
            .then_with(|| {
                let by_column = match sort.column {
                    Column::Name => natural_cmp(self.key(i), self.key(j)),
                    Column::Kind => a.kind.cmp(&b.kind),
                    Column::Size => a.size.cmp(&b.size),
                    Column::Modified => a.modified.cmp(&b.modified),
                    Column::Created => a.created.cmp(&b.created),
                };
                if sort.descending {
                    by_column.reverse()
                } else {
                    by_column
                }
            })
            .then_with(|| natural_cmp(self.display(i), self.display(j)))
            .then_with(|| self.name(i).cmp(self.name(j)))
    }
}

impl Store {
    fn publish(self) -> io::Result<Arc<Deferred<Self>>> {
        let bytes = self.records.capacity() * size_of::<Record>()
            + self.names.capacity()
            + self.lower.capacity()
            + self.ends.capacity() * size_of::<u32>()
            + self.raw.capacity() * size_of::<(u32, OsString)>()
            + self.raw.iter().map(|(_, s)| s.capacity()).sum::<usize>();
        Deferred::new(self, bytes)
    }
}

#[derive(Default)]
struct Rows {
    visible: Vec<u32>,
    by_name: Vec<u32>,
}

/// Immutable, cheap to clone. A batch has folder order; a completed read or
/// prepared view has the requested sort. Releasing the last large view queues its data
/// for disposal on a background thread, including abandoned job results.
#[derive(Clone)]
pub struct CompactListing {
    folder: Arc<PathBuf>,
    data: Arc<Deferred<Store>>,
    rows: Arc<Deferred<Rows>>,
    #[cfg(test)]
    prepared_by: std::thread::ThreadId,
}

impl CompactListing {
    fn prepare(
        folder: Arc<PathBuf>,
        data: Arc<Deferred<Store>>,
        view: &CompactView,
        sorted: bool,
        cancelled: impl Fn() -> bool,
    ) -> io::Result<Self> {
        let check = || -> io::Result<()> {
            if cancelled() {
                Err(io::ErrorKind::Interrupted.into())
            } else {
                Ok(())
            }
        };
        check()?;
        let needle = view.filter.to_lowercase();
        let mut visible = Vec::new();
        for (i, r) in data.records.iter().enumerate() {
            if i % 1024 == 0 {
                check()?;
            }
            if (view.show_hidden || r.flags & Record::HIDDEN == 0)
                && (needle.is_empty() || data.key(i).contains(&needle))
            {
                visible.push(i as u32);
            }
        }
        check()?;
        if sorted {
            visible.sort_by(|&i, &j| data.compare(i as usize, j as usize, view.sort));
        }
        check()?;
        visible.shrink_to_fit();
        let mut by_name: Vec<u32> = (0..visible.len() as u32).collect();
        check()?;
        by_name.sort_unstable_by_key(|&row| data.name(visible[row as usize] as usize));
        check()?;
        let bytes = (visible.capacity() + by_name.capacity()) * size_of::<u32>();
        Ok(Self {
            folder,
            data,
            rows: Deferred::new(Rows { visible, by_name }, bytes)?,
            #[cfg(test)]
            prepared_by: std::thread::current().id(),
        })
    }

    /// Re-sort or re-filter on a worker without re-reading or copying entries.
    /// Drop or cancel the previous job before submitting its replacement.
    /// One worker serves up to 32 waiting requests. A full queue returns
    /// `WouldBlock`, as does racing the first worker startup. Retry later.
    /// Cancellation skips subsequent phases, not an ongoing sort. Wake must
    /// only signal the event loop and return without blocking the shared worker.
    pub fn prepare_view(
        &self,
        view: CompactView,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<ViewJob> {
        views::submit(self, view, wake)
    }

    /// The folder as supplied by the caller.
    pub fn folder(&self) -> &Path {
        &self.folder
    }
    /// Count before applying the hidden switch and text filter.
    pub fn total(&self) -> usize {
        self.data.records.len()
    }
    /// Number of visible rows.
    pub fn len(&self) -> usize {
        self.rows.visible.len()
    }
    /// True when the folder is empty or every entry is filtered out.
    pub fn is_empty(&self) -> bool {
        self.rows.visible.is_empty()
    }
    /// One visible row, or `None` beyond the view.
    pub fn entry(&self, row: usize) -> Option<CompactEntry<'_>> {
        let i = *self.rows.visible.get(row)? as usize;
        let r = self.data.records[i];
        Some(CompactEntry {
            name: self.data.name(i),
            kind: r.kind,
            size: r.size,
            modified: time(r.modified),
            created: time(r.created),
            attributes: r.attributes(),
        })
    }
    /// Build an owned path only when needed, e.g. for a selected row.
    pub fn path_at(&self, row: usize) -> Option<PathBuf> {
        Some(self.folder.join(self.entry(row)?.name))
    }
    /// Look up a visible path in logarithmic time. The parent must match the read
    /// folder and the name is compared losslessly and case-sensitively.
    pub fn row_of(&self, path: &Path) -> Option<usize> {
        if path.parent()? != self.folder() {
            return None;
        }
        self.row_of_name(path.file_name()?)
    }

    fn row_of_name(&self, name: &OsStr) -> Option<usize> {
        let index = self
            .rows
            .by_name
            .binary_search_by(|&row| {
                self.data
                    .name(self.rows.visible[row as usize] as usize)
                    .cmp(name)
            })
            .ok()?;
        Some(self.rows.by_name[index] as usize)
    }

    /// For selection remapping between snapshots of the same folder. Looks up
    /// only the rows asked for; hidden, missing and out-of-folder entries map
    /// to `None`. No path allocation or disk access.
    pub fn mapping_from<'a>(&'a self, old: &'a Self) -> impl Fn(usize) -> Option<usize> + 'a {
        let same = self.folder() == old.folder();
        move |row| {
            if !same {
                return None;
            }
            self.row_of_name(old.entry(row)?.name)
        }
    }
}

/// A streamed view and its reserved place in a [`CompactBatches`] collection.
/// Dereferences to the immutable listing. Move the part into the collection;
/// cloning its listing cannot duplicate the reservation.
pub struct CompactPart {
    listing: CompactListing,
    slot: Permit,
}

impl std::ops::Deref for CompactPart {
    type Target = CompactListing;
    fn deref(&self) -> &Self::Target {
        &self.listing
    }
}

/// An optional append-only view while one scan is in flight. Feed it the batches
/// of the active read in order, after checking the read id. Keeps one end offset
/// per batch, so the caller never walks all entries to grow the view or drop it.
#[derive(Default)]
pub struct CompactBatches {
    parts: Vec<(usize, CompactListing)>,
    retirement: Option<Permit>,
    total: usize,
}

impl CompactBatches {
    /// Append one batch without copying its entries. Start a new collection for
    /// a new read. Fully filtered batches count towards `total` only.
    pub fn push(&mut self, batch: CompactPart) {
        self.total = self.total.saturating_add(batch.total());
        if !batch.is_empty() {
            let end = self.len().saturating_add(batch.len());
            if let Some(reservation) = &mut self.retirement {
                reservation.combine(batch.slot);
            } else {
                self.retirement = Some(batch.slot);
            }
            self.parts.push((end, batch.listing));
        }
    }

    /// How many entries have arrived, before filtering.
    pub fn total(&self) -> usize {
        self.total
    }

    /// How many visible rows have arrived.
    pub fn len(&self) -> usize {
        self.parts.last().map_or(0, |p| p.0)
    }

    /// True until the first visible row arrives.
    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    fn locate(&self, row: usize) -> Option<(&CompactListing, usize)> {
        let i = self.parts.partition_point(|(end, _)| *end <= row);
        let (end, part) = self.parts.get(i)?;
        Some((part, row - (end - part.len())))
    }

    /// One visible row in arrival order, or `None` beyond the view.
    pub fn entry(&self, row: usize) -> Option<CompactEntry<'_>> {
        let (part, local) = self.locate(row)?;
        part.entry(local)
    }

    /// Build the path of one visible row, or `None` beyond the view.
    pub fn path_at(&self, row: usize) -> Option<PathBuf> {
        let (part, local) = self.locate(row)?;
        part.path_at(local)
    }

    /// Map selected rows to their places in the final sorted listing, without
    /// building a path or visiting any other streamed rows.
    pub fn mapping_to<'a>(
        &'a self,
        result: &'a CompactListing,
    ) -> impl Fn(usize) -> Option<usize> + 'a {
        move |row| {
            let (part, local) = self.locate(row)?;
            result.mapping_from(part)(local)
        }
    }
}

impl Drop for CompactBatches {
    fn drop(&mut self) {
        if let Some(permit) = self.retirement.take() {
            permit.retire(std::mem::take(&mut self.parts));
        }
    }
}

#[cfg(test)]
mod tests;
