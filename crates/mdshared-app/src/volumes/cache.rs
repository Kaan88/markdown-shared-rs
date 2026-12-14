//! Small, human-readable cache file format for [`Volume`] lists.
//!
//! The application owns the cache file's path and decides when to read and write it. Every value
//! is encoded onto one line using [`crate::settings`] escaping, and hand-edited or corrupted
//! lines are skipped without panicking.

use std::fs::File;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use crate::settings::{decode_path, encode_path, escape, unescape, write_atomic};

use super::{Kind, ProbeStatus, Space, Volume, drive_letter_of};

/// Current format version written by [`encode_cache`] and accepted by [`decode_cache`].
pub const CACHE_VERSION: u32 = 1;

/// Maximum number of volumes [`decode_cache`] will return from one cache file.
pub const MAX_CACHED_VOLUMES: usize = 256;

/// Maximum cache size in bytes (256 KiB) accepted by [`read_cache`] and [`decode_cache`].
pub const MAX_CACHE_BYTES: usize = 256 * 1024;

/// Serialises `volumes` into a small UTF-8 text cache holding roots, letters, kinds, labels,
/// file systems, GUIDs, remote targets and last known free/total space.
///
/// Output is bounded to at most [`MAX_CACHED_VOLUMES`] entries and [`MAX_CACHE_BYTES`] bytes
/// (whole entries that would exceed the byte cap are omitted) so anything written by
/// [`encode_cache`] or [`write_cache`] is always accepted back by [`decode_cache`] and
/// [`read_cache`].
pub fn encode_cache(volumes: &[Volume]) -> String {
    let mut out = String::new();
    out.push_str("[volumes]\n");
    out.push_str(&format!("version={CACHE_VERSION}\n"));
    let mut entry = String::new();
    for vol in volumes.iter().take(MAX_CACHED_VOLUMES) {
        entry.clear();
        entry.push_str("\n[volume]\n");
        entry.push_str("root=");
        entry.push_str(&encode_path(&vol.root));
        entry.push('\n');
        if let Some(letter) = vol.letter.filter(|c| c.is_ascii_alphabetic()) {
            entry.push_str("letter=");
            entry.push(letter.to_ascii_uppercase());
            entry.push('\n');
        }
        entry.push_str("kind=");
        entry.push_str(vol.kind.name());
        entry.push('\n');
        if let Some(label) = vol.label.as_deref().filter(|s| !s.is_empty()) {
            entry.push_str("label=");
            entry.push_str(&escape(label));
            entry.push('\n');
        }
        if let Some(fs) = vol.file_system.as_deref().filter(|s| !s.is_empty()) {
            entry.push_str("fs=");
            entry.push_str(&escape(fs));
            entry.push('\n');
        }
        if let Some(space) = vol.space {
            entry.push_str(&format!("total={}\n", space.total));
            entry.push_str(&format!("available={}\n", space.available));
            entry.push_str(&format!("free={}\n", space.free));
        }
        if let Some(guid) = vol.guid.as_deref().filter(|s| !s.is_empty()) {
            entry.push_str("guid=");
            entry.push_str(&escape(guid));
            entry.push('\n');
        }
        if let Some(remote) = vol.remote_target.as_deref().filter(|s| !s.is_empty()) {
            entry.push_str("remote=");
            entry.push_str(&escape(remote));
            entry.push('\n');
        }
        if out.len() + entry.len() > MAX_CACHE_BYTES {
            break;
        }
        out.push_str(&entry);
    }
    out
}

/// Parses cache text written by [`encode_cache`].
///
/// Every decoded volume has [`ProbeStatus::Cached`]. Returns an empty list for empty text, input
/// larger than [`MAX_CACHE_BYTES`], unknown format versions or garbage input; malformed fields
/// inside a `[volume]` section are ignored, and entries missing a non-empty `root` are skipped.
/// At most [`MAX_CACHED_VOLUMES`] volumes are returned.
pub fn decode_cache(text: &str) -> Vec<Volume> {
    if text.len() > MAX_CACHE_BYTES {
        return Vec::new();
    }
    enum Section {
        None,
        Header,
        Volume,
        Other,
    }

    let mut section = Section::None;
    let mut version: Option<u32> = None;
    let mut current: Option<PartialVolume> = None;
    let mut out = Vec::new();

    let flush = |current: &mut Option<PartialVolume>, out: &mut Vec<Volume>| {
        if out.len() >= MAX_CACHED_VOLUMES {
            *current = None;
            return;
        }
        if let Some(partial) = current.take()
            && let Some(vol) = partial.finish()
        {
            out.push(vol);
        }
    };

    for raw_line in text.lines() {
        let line = raw_line.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            flush(&mut current, &mut out);
            section = match trimmed {
                "[volumes]" => Section::Header,
                "[volume]" => {
                    if version == Some(CACHE_VERSION) && out.len() < MAX_CACHED_VOLUMES {
                        current = Some(PartialVolume::default());
                        Section::Volume
                    } else {
                        Section::Other
                    }
                }
                _ => Section::Other,
            };
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        match section {
            Section::Header => {
                if key == "version" {
                    version = value.trim().parse::<u32>().ok();
                }
            }
            Section::Volume => {
                if let Some(partial) = current.as_mut() {
                    partial.apply(key, value);
                }
            }
            Section::None | Section::Other => {}
        }
    }
    flush(&mut current, &mut out);

    if version != Some(CACHE_VERSION) {
        return Vec::new();
    }
    out
}

/// Atomically writes `volumes` to `path` in the cache format.
pub fn write_cache(path: &Path, volumes: &[Volume]) -> io::Result<()> {
    write_atomic(path, &encode_cache(volumes))
}

/// Reads and decodes a cache file written by [`write_cache`].
///
/// Returns `Ok(Vec::new())` when `path` does not exist yet (or contains unreadable/unknown cache
/// text). Rejects files larger than [`MAX_CACHE_BYTES`] with [`io::ErrorKind::InvalidData`]
/// before reading them into memory, and returns `Err` on other I/O errors.
pub fn read_cache(path: &Path) -> io::Result<Vec<Volume>> {
    let file = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    if file.metadata()?.len() > MAX_CACHE_BYTES as u64 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "volumes cache exceeds maximum byte size",
        ));
    }
    let mut bytes = Vec::new();
    file.take(MAX_CACHE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_CACHE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "volumes cache exceeds maximum byte size",
        ));
    }
    let text = String::from_utf8_lossy(&bytes);
    Ok(decode_cache(&text))
}

#[derive(Default)]
struct PartialVolume {
    root: Option<PathBuf>,
    letter: Option<char>,
    kind: Option<Kind>,
    label: Option<String>,
    file_system: Option<String>,
    total: Option<u64>,
    available: Option<u64>,
    free: Option<u64>,
    guid: Option<String>,
    remote_target: Option<String>,
}

impl PartialVolume {
    fn apply(&mut self, key: &str, value: &str) {
        match key {
            "root" => {
                if !value.is_empty() {
                    let path = decode_path(value);
                    if !path.as_os_str().is_empty() {
                        self.root = Some(path);
                    }
                }
            }
            "letter" => {
                let mut chars = value.trim().chars();
                if let (Some(c), None) = (chars.next(), chars.next())
                    && c.is_ascii_alphabetic()
                {
                    self.letter = Some(c.to_ascii_uppercase());
                }
            }
            "kind" => {
                if let Some(kind) = Kind::from_name(value) {
                    self.kind = Some(kind);
                }
            }
            "label" => {
                let text = unescape(value);
                if !text.is_empty() {
                    self.label = Some(text);
                }
            }
            "fs" => {
                let text = unescape(value);
                if !text.is_empty() {
                    self.file_system = Some(text);
                }
            }
            "total" => {
                self.total = value.trim().parse::<u64>().ok();
            }
            "available" => {
                self.available = value.trim().parse::<u64>().ok();
            }
            "free" => {
                self.free = value.trim().parse::<u64>().ok();
            }
            "guid" => {
                let text = unescape(value);
                if !text.is_empty() {
                    self.guid = Some(text);
                }
            }
            "remote" => {
                let text = unescape(value);
                if !text.is_empty() {
                    self.remote_target = Some(text);
                }
            }
            _ => {}
        }
    }

    fn finish(self) -> Option<Volume> {
        let root = self.root?;
        let letter = self.letter.or_else(|| drive_letter_of(&root));
        let kind = match self.kind {
            Some(k) => k,
            None if self.remote_target.is_some() => Kind::Network,
            None => Kind::Unknown,
        };
        let space = match (self.total, self.available, self.free) {
            (Some(total), Some(available), Some(free)) => Some(Space {
                total,
                available,
                free,
            }),
            (Some(total), Some(available), None) => Some(Space {
                total,
                available,
                free: available,
            }),
            (Some(total), None, Some(free)) => Some(Space {
                total,
                available: free,
                free,
            }),
            _ => None,
        };
        Some(Volume {
            root,
            letter,
            kind,
            label: self.label,
            file_system: self.file_system,
            space,
            guid: self.guid,
            remote_target: self.remote_target,
            identity_confirmed: false,
            status: ProbeStatus::Cached,
        })
    }
}
