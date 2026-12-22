//! Update foundation: version ordering, the update manifest, and SHA-256 verification.
//!
//! This module does no I/O of its own beyond reading a file handed to [`verify_sha256_file`].
//! Downloading and applying are [`crate::updater`]'s job, with a transport the shell hands in.
//!
//! # Manifest format (version 1; `mdview-update.txt` for the viewer)
//!
//! A small, strict, line-based UTF-8 text format. Rules:
//!
//! * At most [`MAX_MANIFEST_BYTES`] bytes and [`MAX_LINES`] lines; anything larger is rejected.
//! * Lines end in `\n` (a trailing `\r` is tolerated). Blank lines and lines starting with `#`
//!   are ignored. Every other line is `key: value`, split at the first `:`, both sides trimmed.
//! * The first meaningful line must be `manifest: 1`.
//! * Keys (all lower-case, no others are accepted; duplicates are rejected):
//!   * `version: MAJOR.MINOR.PATCH[-pre]` (required)
//!   * `notes: text` (optional, at most [`MAX_NOTES_BYTES`] bytes, no control characters)
//!   * per platform `P` in `windows-x86_64`, `linux-x86_64`, `macos-aarch64`, `macos-x86_64`:
//!     `P.asset: file name` (letters, digits, `.`, `_`, `-`; no path separators; <= 128 bytes),
//!     `P.url: https://...` (https only, <= 512 bytes, no whitespace/control characters, no
//!     userinfo), `P.sha256: 64 hex digits` (either case, stored lower-case).
//!     A platform is present only if all three of its keys are present. These three describe
//!     the application's own executable.
//!     `P.size: bytes` (optional; decimal digits, no sign, no leading zero, at most
//!     [`MAX_SIZE_DIGITS`] of them) says how long the application's file is. A download of
//!     another length is refused before its hash is looked at. It needs the three keys above.
//!     Only a manifest whose every reader knows this key may carry it: builds of this crate from
//!     before it, which are all that mdview, mdedit and Hub have released so far, reject the
//!     whole manifest as one with an unknown key.
//!     `P.engine.url` and `P.engine.sha256` (same rules; both or neither) describe the engine
//!     executable that ships beside it. A build that updates itself in place needs both files, so
//!     it ignores a platform entry without them.
//! * A manifest whose header is `manifest: 2` may also list further executables per platform:
//!   `P.<stem>.url` and `P.<stem>.sha256` (both; same rules as above), where `<stem>` is the
//!   file stem (`mdedit-ai`): lower-case letters, digits and `-`. At most [`MAX_EXTRAS`] per
//!   platform. Builds before this format refuse such keys and the `2` header, so an application
//!   that has further executables publishes them in a manifest file of its own (mdedit:
//!   `mdedit-update-2.txt`) beside the format-1 one the older builds read.
//! * At least one platform must be present.
//! * A key for a platform this build does not know (`os-arch.field`, such as a later
//!   `linux-aarch64.url`) is skipped, so a manifest can grow new platforms without stopping older
//!   builds. Builds up to mdview 0.5.0 and mdedit 0.7.0 reject such keys; the macOS builds
//!   therefore read their own manifest file (see `updater::App::manifest_url`).
//!
//! Example:
//!
//! ```text
//! manifest: 1
//! version: 0.2.0
//! notes: Faster scrolling; fixes a crash on empty files.
//! windows-x86_64.asset: mdview.exe
//! windows-x86_64.url: https://github.com/Kaan88/markdown-viewer-rs/releases/download/v0.2.0/mdview.exe
//! windows-x86_64.sha256: 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
//! windows-x86_64.engine.url: https://github.com/Kaan88/markdown-viewer-rs/releases/download/v0.2.0/mdview-engine.exe
//! windows-x86_64.engine.sha256: fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210
//! ```
//!
//! Anything else (other unknown key, unknown field of a known platform, bad value, http URL, short hash) rejects the whole manifest. The
//! manifest is data: the only thing a valid one can do is name a newer version and an https
//! download whose hash the shell must check before use.
//!
//! # SHA-256
//!
//! `Cargo.lock` carries `sha2` only transitively and `mdview-core` has no dependency on it, so this
//! module includes its own small SHA-256 (FIPS 180-4), checked against the standard test vectors
//! (including the million-`a` vector) in the tests below.

use std::fmt;
use std::io::Read;
use std::num::NonZeroU64;
use std::path::Path;

pub const MAX_MANIFEST_BYTES: usize = 8 * 1024;
pub const MAX_LINES: usize = 64;
pub const MAX_NOTES_BYTES: usize = 1024;
const MAX_URL_BYTES: usize = 512;
const MAX_ASSET_BYTES: usize = 128;
/// The most digits a `P.size` has.
pub const MAX_SIZE_DIGITS: usize = 15;

/// Why a version or manifest was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    BadVersion,
    TooLarge,
    NotUtf8,
    TooManyLines,
    BadLine(usize),
    BadHeader,
    UnknownKey(String),
    DuplicateKey(String),
    BadValue(&'static str),
    MissingField(&'static str),
    NoAssets,
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadVersion => write!(f, "malformed version"),
            Self::TooLarge => write!(f, "manifest too large"),
            Self::NotUtf8 => write!(f, "manifest is not UTF-8"),
            Self::TooManyLines => write!(f, "manifest has too many lines"),
            Self::BadLine(n) => write!(f, "malformed line {n}"),
            Self::BadHeader => write!(f, "missing or unsupported `manifest: 1` (or `2`) header"),
            Self::UnknownKey(k) => write!(f, "unknown key `{k}`"),
            Self::DuplicateKey(k) => write!(f, "duplicate key `{k}`"),
            Self::BadValue(k) => write!(f, "invalid value for `{k}`"),
            Self::MissingField(k) => write!(f, "missing field `{k}`"),
            Self::NoAssets => write!(f, "manifest lists no platform assets"),
        }
    }
}

impl std::error::Error for UpdateError {}

/// `MAJOR.MINOR.PATCH[-pre]`. Ordering follows SemVer precedence (build metadata is not accepted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    /// Dot-separated pre-release identifiers; empty for a release.
    pre: Vec<String>,
}

fn parse_num(s: &str) -> Option<u64> {
    if s.is_empty() || s.len() > 9 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if s.len() > 1 && s.starts_with('0') {
        return None;
    }
    s.parse().ok()
}

impl Version {
    pub fn parse(s: &str) -> Result<Version, UpdateError> {
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (s, None),
        };
        let mut it = core.split('.');
        let (Some(a), Some(b), Some(c), None) = (it.next(), it.next(), it.next(), it.next()) else {
            return Err(UpdateError::BadVersion);
        };
        let mut ids = Vec::new();
        if let Some(p) = pre {
            if p.len() > 32 {
                return Err(UpdateError::BadVersion);
            }
            for id in p.split('.') {
                let ok = !id.is_empty()
                    && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    && (!id.bytes().all(|b| b.is_ascii_digit()) || parse_num(id).is_some());
                if !ok {
                    return Err(UpdateError::BadVersion);
                }
                ids.push(id.to_string());
            }
        }
        match (parse_num(a), parse_num(b), parse_num(c)) {
            (Some(major), Some(minor), Some(patch)) => Ok(Version {
                major,
                minor,
                patch,
                pre: ids,
            }),
            _ => Err(UpdateError::BadVersion),
        }
    }

    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl std::str::FromStr for Version {
    type Err = UpdateError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Version::parse(s)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.pre.is_empty() {
            write!(f, "-{}", self.pre.join("."))?;
        }
        Ok(())
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering::*;
        let core =
            (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch));
        if core != Equal {
            return core;
        }
        match (self.pre.is_empty(), other.pre.is_empty()) {
            (true, true) => return Equal,
            (true, false) => return Greater,
            (false, true) => return Less,
            _ => {}
        }
        for (a, b) in self.pre.iter().zip(&other.pre) {
            let an = a
                .parse::<u64>()
                .ok()
                .filter(|_| a.bytes().all(|c| c.is_ascii_digit()));
            let bn = b
                .parse::<u64>()
                .ok()
                .filter(|_| b.bytes().all(|c| c.is_ascii_digit()));
            let o = match (an, bn) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => Less,
                (None, Some(_)) => Greater,
                (None, None) => a.cmp(b),
            };
            if o != Equal {
                return o;
            }
        }
        self.pre.len().cmp(&other.pre.len())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    WindowsX64,
    LinuxX64,
    MacArm64,
    MacX64,
}

impl Platform {
    /// The platform this binary was built for, if it is one we ship.
    pub fn current() -> Option<Platform> {
        if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            Some(Platform::WindowsX64)
        } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            Some(Platform::LinuxX64)
        } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            Some(Platform::MacArm64)
        } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
            Some(Platform::MacX64)
        } else {
            None
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            Platform::WindowsX64 => "windows-x86_64",
            Platform::LinuxX64 => "linux-x86_64",
            Platform::MacArm64 => "macos-aarch64",
            Platform::MacX64 => "macos-x86_64",
        }
    }

    /// The manifest's key prefix of this platform (`macos-aarch64`).
    pub fn key_prefix(self) -> &'static str {
        self.prefix()
    }

    /// Whether this is one of the macOS builds, which do not update themselves.
    pub fn is_macos(self) -> bool {
        matches!(self, Platform::MacArm64 | Platform::MacX64)
    }
}

const PLATFORMS: [Platform; 4] = [
    Platform::WindowsX64,
    Platform::LinuxX64,
    Platform::MacArm64,
    Platform::MacX64,
];

/// `key` has the shape of a platform's key, `os-arch.field` (lower-case letters and digits, `_`
/// in the architecture), for a platform not in [`PLATFORMS`].
fn other_platform_key(key: &str) -> bool {
    let Some((prefix, field)) = key.split_once('.') else {
        return false;
    };
    let Some((os, arch)) = prefix.split_once('-') else {
        return false;
    };
    let word = |w: &str, extra: &[u8]| {
        !w.is_empty()
            && w.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || extra.contains(&b))
    };
    word(os, b"")
        && word(arch, b"_")
        && !field.is_empty()
        && PLATFORMS.iter().all(|p| p.prefix() != prefix)
}

/// A file to download and the hash it must have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    pub url: String,
    /// Lower-case 64-digit hex.
    pub sha256: String,
    /// Private, so that the manifest's optional size could be added: see [`Download::size`].
    /// Eight bytes and no more, so that [`crate::updater::Event`], which holds these, does not
    /// grow into a size that lints warn of.
    size: Option<NonZeroU64>,
}

impl Download {
    /// A file at `url` that must hash to `sha256` (lower-case 64-digit hex), of no stated size.
    pub fn new(url: impl Into<String>, sha256: impl Into<String>) -> Download {
        Download {
            url: url.into(),
            sha256: sha256.into(),
            size: None,
        }
    }

    /// The same download, which must also be exactly `size` bytes long. `None`, and zero, which
    /// no file to install is, state no size.
    pub fn with_size(mut self, size: Option<u64>) -> Download {
        self.size = size.and_then(NonZeroU64::new);
        self
    }

    /// The length in bytes the file must have, if the manifest states one (`P.size`).
    pub fn size(&self) -> Option<u64> {
        self.size.map(NonZeroU64::get)
    }
}

/// A platform's release: the application's executable, and the engine's when the manifest lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    /// Lower-case 64-digit hex.
    pub sha256: String,
    pub engine: Option<Download>,
    /// Further executables beside the application's, by file stem (`mdedit-ai`), in the order
    /// the manifest lists them. Only a format-2 manifest has them.
    pub extras: Vec<(String, Download)>,
    size: Option<u64>,
}

impl Asset {
    /// The length in bytes of the application's file, if the manifest states one (`P.size`).
    pub fn size(&self) -> Option<u64> {
        self.size
    }

    /// The further executable of this stem, if the manifest lists it.
    pub fn extra(&self, stem: &str) -> Option<&Download> {
        self.extras.iter().find(|(s, _)| s == stem).map(|(_, d)| d)
    }
}

/// A further executable while the manifest is read: stem, url, sha256.
type PartFile = (String, Option<String>, Option<String>);

/// At most this many further executables per platform.
pub const MAX_EXTRAS: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateManifest {
    pub version: Version,
    pub notes: Option<String>,
    /// One entry per platform, in the order of [`PLATFORMS`].
    assets: [Option<Asset>; 4],
}

impl UpdateManifest {
    pub fn asset(&self, platform: Platform) -> Option<&Asset> {
        let i = PLATFORMS.iter().position(|p| *p == platform)?;
        self.assets[i].as_ref()
    }

    pub fn parse(bytes: &[u8]) -> Result<UpdateManifest, UpdateError> {
        if bytes.len() > MAX_MANIFEST_BYTES {
            return Err(UpdateError::TooLarge);
        }
        let text = std::str::from_utf8(bytes).map_err(|_| UpdateError::NotUtf8)?;
        if text.lines().count() > MAX_LINES {
            return Err(UpdateError::TooManyLines);
        }
        let mut seen: Vec<&str> = Vec::new();
        let mut header = false;
        let mut format2 = false;
        let mut version = None;
        // Per platform: stem, url, sha256 of each further executable (format 2).
        let mut extras: [Vec<PartFile>; 4] = Default::default();
        let mut notes = None;
        let mut fields: [[Option<String>; 5]; 4] = Default::default();
        let mut sizes: [Option<u64>; 4] = Default::default();
        for (i, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once(':') else {
                return Err(UpdateError::BadLine(i + 1));
            };
            let (k, v) = (k.trim(), v.trim());
            if !header {
                if k != "manifest" || !matches!(v, "1" | "2") {
                    return Err(UpdateError::BadHeader);
                }
                header = true;
                format2 = v == "2";
                continue;
            }
            if seen.contains(&k) {
                return Err(UpdateError::DuplicateKey(k.chars().take(40).collect()));
            }
            match k {
                "version" => version = Some(Version::parse(v)?),
                "notes" => {
                    if v.len() > MAX_NOTES_BYTES || v.chars().any(char::is_control) {
                        return Err(UpdateError::BadValue("notes"));
                    }
                    notes = Some(v.to_string());
                }
                _ => {
                    let Some((pi, field)) = PLATFORMS.iter().enumerate().find_map(|(pi, p)| {
                        let rest = k.strip_prefix(p.prefix())?.strip_prefix('.')?;
                        Some((pi, rest))
                    }) else {
                        if other_platform_key(k) {
                            seen.push(k);
                            continue;
                        }
                        return Err(UpdateError::UnknownKey(k.chars().take(40).collect()));
                    };
                    let (slot, val) = match field {
                        "asset" if valid_asset(v) => (0, v.to_string()),
                        "asset" => return Err(UpdateError::BadValue("asset")),
                        "url" if valid_url(v) => (1, v.to_string()),
                        "url" => return Err(UpdateError::BadValue("url")),
                        "sha256" if valid_sha(v) => (2, v.to_ascii_lowercase()),
                        "sha256" => return Err(UpdateError::BadValue("sha256")),
                        "engine.url" if valid_url(v) => (3, v.to_string()),
                        "engine.url" => return Err(UpdateError::BadValue("engine.url")),
                        "engine.sha256" if valid_sha(v) => (4, v.to_ascii_lowercase()),
                        "engine.sha256" => return Err(UpdateError::BadValue("engine.sha256")),
                        "size" => {
                            let size = parse_size(v).ok_or(UpdateError::BadValue("size"))?;
                            sizes[pi] = Some(size);
                            seen.push(k);
                            continue;
                        }
                        _ => {
                            let extra = field
                                .rsplit_once('.')
                                .filter(|(stem, _)| format2 && valid_stem(stem));
                            let Some((stem, which)) = extra else {
                                return Err(UpdateError::UnknownKey(k.chars().take(40).collect()));
                            };
                            let list = &mut extras[pi];
                            let at = match list.iter().position(|(s, _, _)| s == stem) {
                                Some(at) => at,
                                None if list.len() < MAX_EXTRAS => {
                                    list.push((stem.to_string(), None, None));
                                    list.len() - 1
                                }
                                None => return Err(UpdateError::BadValue("too many files")),
                            };
                            match which {
                                "url" if valid_url(v) => list[at].1 = Some(v.to_string()),
                                "url" => return Err(UpdateError::BadValue("url")),
                                "sha256" if valid_sha(v) => {
                                    list[at].2 = Some(v.to_ascii_lowercase())
                                }
                                "sha256" => return Err(UpdateError::BadValue("sha256")),
                                _ => {
                                    return Err(UpdateError::UnknownKey(
                                        k.chars().take(40).collect(),
                                    ));
                                }
                            }
                            seen.push(k);
                            continue;
                        }
                    };
                    fields[pi][slot] = Some(val);
                }
            }
            seen.push(k);
        }
        if !header {
            return Err(UpdateError::BadHeader);
        }
        let version = version.ok_or(UpdateError::MissingField("version"))?;
        let mut assets: [Option<Asset>; 4] = Default::default();
        for (pi, ((f, more), size)) in fields.into_iter().zip(extras).zip(sizes).enumerate() {
            let [name, url, sha256, engine_url, engine_sha256] = f;
            let mut extras = Vec::new();
            for (stem, url, sha256) in more {
                match (url, sha256) {
                    (Some(url), Some(sha256)) => extras.push((stem, Download::new(url, sha256))),
                    _ => return Err(UpdateError::MissingField("platform file url/sha256")),
                }
            }
            let engine = match (engine_url, engine_sha256) {
                (None, None) => None,
                (Some(url), Some(sha256)) => Some(Download::new(url, sha256)),
                _ => {
                    return Err(UpdateError::MissingField(
                        "platform engine.url/engine.sha256",
                    ));
                }
            };
            match (name, url, sha256) {
                (None, None, None) if engine.is_none() && extras.is_empty() && size.is_none() => {}
                (Some(name), Some(url), Some(sha256)) => {
                    assets[pi] = Some(Asset {
                        name,
                        url,
                        sha256,
                        engine,
                        extras,
                        size,
                    })
                }
                _ => return Err(UpdateError::MissingField("platform asset/url/sha256")),
            }
        }
        if assets.iter().all(Option::is_none) {
            return Err(UpdateError::NoAssets);
        }
        Ok(UpdateManifest {
            version,
            notes,
            assets,
        })
    }
}

/// The file stem of a further executable: lower-case letters, digits and `-`, not one of the
/// three fields of every platform.
fn valid_stem(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 40
        && !matches!(v, "asset" | "url" | "sha256" | "engine")
        && v.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// A `P.size`: a positive whole number of bytes, written one way only.
fn parse_size(v: &str) -> Option<u64> {
    let plain = !v.is_empty()
        && v.len() <= MAX_SIZE_DIGITS
        && !v.starts_with('0')
        && v.bytes().all(|b| b.is_ascii_digit());
    plain.then(|| v.parse().ok())?
}

fn valid_asset(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= MAX_ASSET_BYTES
        && !v.starts_with('.')
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn valid_url(v: &str) -> bool {
    let Some(rest) = v.strip_prefix("https://") else {
        return false;
    };
    if v.len() > MAX_URL_BYTES || !v.bytes().all(|b| b.is_ascii_graphic()) {
        return false;
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty() && !host.contains('@') && !host.starts_with('.')
}

fn valid_sha(v: &str) -> bool {
    v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The asset to offer, if the manifest's version is strictly newer than `current` and has a build
/// for `platform`.
pub fn newer(current: &Version, manifest: &UpdateManifest, platform: Platform) -> Option<Asset> {
    if manifest.version > *current {
        manifest.asset(platform).cloned()
    } else {
        None
    }
}

// ---- SHA-256 ----

/// Incremental SHA-256: the `sha2` crate's, behind the three calls this crate has always had.
///
/// Feed it with [`update`](Sha256::update) in pieces of any size, the empty one included; where
/// the pieces are cut does not change the digest. The applications need not name `sha2`.
#[derive(Default)]
pub struct Sha256(sha2::Sha256);

impl Sha256 {
    /// A digest of nothing yet.
    pub fn new() -> Sha256 {
        Sha256::default()
    }

    /// Adds `data` after what was given before.
    pub fn update(&mut self, data: &[u8]) {
        sha2::Digest::update(&mut self.0, data);
    }

    /// The 32 bytes of the digest of everything given.
    pub fn finish(self) -> [u8; 32] {
        sha2::Digest::finalize(self.0).into()
    }
}

fn hex(bytes: &[u8]) -> String {
    use fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// Lower-case hex SHA-256 of `data`.
pub fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    hex(&h.finish())
}

/// Constant-shape comparison of the digest of `data` with a 64-hex `expected` (either case).
pub fn verify_sha256(data: &[u8], expected: &str) -> bool {
    valid_sha(expected) && sha256_hex(data).eq_ignore_ascii_case(expected)
}

/// Streams a file through SHA-256 and compares with `expected`. I/O errors are returned.
pub fn verify_sha256_file(path: &Path, expected: &str) -> std::io::Result<bool> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(valid_sha(expected) && hex(&h.finish()).eq_ignore_ascii_case(expected))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn manifest(extra: &str) -> String {
        format!(
            "manifest: 1\nversion: 0.2.0\nwindows-x86_64.asset: mdview-setup-0.2.0.exe\n\
             windows-x86_64.url: https://example.com/a/mdview-setup-0.2.0.exe\n\
             windows-x86_64.sha256: {SHA}\n{extra}"
        )
    }

    #[test]
    fn a_size_is_read_beside_the_hash_and_kept_with_the_asset() {
        let size = |m: &str| {
            UpdateManifest::parse(m.as_bytes())
                .unwrap()
                .asset(Platform::WindowsX64)
                .unwrap()
                .size()
        };
        assert_eq!(
            size(&manifest("")),
            None,
            "a manifest without it, as before"
        );
        assert_eq!(size(&manifest("windows-x86_64.size: 1234\n")), Some(1234));
        assert_eq!(
            size(&manifest("windows-x86_64.size: 999999999999999\n")),
            Some(999_999_999_999_999)
        );
        for bad in [
            "",
            "0",
            "012",
            "-1",
            "+1",
            "1.5",
            "1 2",
            "12MB",
            "1000000000000000",
        ] {
            let m = manifest(&format!("windows-x86_64.size: {bad}\n"));
            assert_eq!(
                UpdateManifest::parse(m.as_bytes()),
                Err(UpdateError::BadValue("size")),
                "{bad:?}"
            );
        }
        let twice = manifest("windows-x86_64.size: 1\nwindows-x86_64.size: 1\n");
        assert!(matches!(
            UpdateManifest::parse(twice.as_bytes()),
            Err(UpdateError::DuplicateKey(_))
        ));
        // A size for a platform whose asset, url and hash are not there.
        assert_eq!(
            UpdateManifest::parse(manifest("linux-x86_64.size: 5\n").as_bytes()),
            Err(UpdateError::MissingField("platform asset/url/sha256"))
        );
        // Only the application's own file has one; a size of the engine stays an unknown key.
        for unknown in ["engine.size", "mdedit-ai.size"] {
            let m = manifest(&format!("windows-x86_64.{unknown}: 5\n"));
            assert!(
                matches!(
                    UpdateManifest::parse(m.as_bytes()),
                    Err(UpdateError::UnknownKey(_))
                ),
                "{unknown}"
            );
        }
    }

    #[test]
    fn a_download_has_no_size_unless_one_is_given() {
        let d = Download::new("https://example.com/a", SHA);
        assert_eq!(d.size(), None);
        assert_eq!(d.clone().with_size(Some(7)).size(), Some(7));
        assert_eq!(d.clone().with_size(Some(0)).size(), None);
        assert_ne!(d.clone().with_size(Some(7)), d);
        assert_eq!(d.clone().with_size(Some(7)).with_size(None), d);
    }

    #[test]
    fn version_parse_and_display() {
        assert_eq!(v("1.2.3").to_string(), "1.2.3");
        assert_eq!(v("1.2.3-rc.1").to_string(), "1.2.3-rc.1");
        assert!(v("1.2.3-rc.1").is_prerelease());
        for bad in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "01.2.3",
            "1.2.x",
            "1.2.3-",
            "1.2.3-a..b",
            "v1.2.3",
            "1.2.3+b",
            "-1.2.3",
            "1.2.3-01",
            "1.2.99999999999",
        ] {
            assert!(Version::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn version_ordering() {
        let order = [
            "0.9.9",
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0-rc.1",
            "1.0.0",
            "1.0.1",
            "1.2.0",
            "2.0.0",
            "10.0.0",
        ];
        for w in order.windows(2) {
            assert!(v(w[0]) < v(w[1]), "{} < {}", w[0], w[1]);
            assert!(v(w[1]) > v(w[0]));
        }
        assert_eq!(v("1.2.3"), v("1.2.3"));
        assert_eq!(v("1.2.3").cmp(&v("1.2.3")), std::cmp::Ordering::Equal);
        assert!(v("1.10.0") > v("1.9.0"));
    }

    #[test]
    fn manifest_valid() {
        let m = UpdateManifest::parse(manifest("# c\n\nnotes: hello\r\n").as_bytes()).unwrap();
        assert_eq!(m.version, v("0.2.0"));
        assert_eq!(m.notes.as_deref(), Some("hello"));
        let a = m.asset(Platform::WindowsX64).unwrap();
        assert_eq!(a.name, "mdview-setup-0.2.0.exe");
        assert_eq!(a.sha256, SHA);
        assert!(m.asset(Platform::LinuxX64).is_none());
    }

    #[test]
    fn manifest_engine_is_both_keys_or_neither() {
        let plain = UpdateManifest::parse(manifest("").as_bytes()).unwrap();
        assert!(plain.asset(Platform::WindowsX64).unwrap().engine.is_none());
        let url = "windows-x86_64.engine.url: https://example.com/a/mdview-engine.exe
";
        let sha = format!(
            "windows-x86_64.engine.sha256: {}
",
            SHA.to_uppercase()
        );
        let m = UpdateManifest::parse(manifest(&format!("{url}{sha}")).as_bytes()).unwrap();
        let engine = m
            .asset(Platform::WindowsX64)
            .unwrap()
            .engine
            .clone()
            .unwrap();
        assert_eq!(engine.url, "https://example.com/a/mdview-engine.exe");
        assert_eq!(engine.sha256, SHA);
        for half in [url.to_string(), sha.clone()] {
            assert!(UpdateManifest::parse(manifest(&half).as_bytes()).is_err());
        }
        let http = "windows-x86_64.engine.url: http://example.com/e.exe
";
        assert!(UpdateManifest::parse(manifest(&format!("{http}{sha}")).as_bytes()).is_err());
        // An engine alone does not make a platform.
        let lone = format!(
            "linux-x86_64.engine.url: https://example.com/e
linux-x86_64.engine.sha256: {SHA}
"
        );
        assert!(UpdateManifest::parse(manifest(&lone).as_bytes()).is_err());
    }

    #[test]
    fn manifest_uppercase_hash_normalised() {
        let t = manifest("").replace(SHA, &SHA.to_uppercase());
        assert_eq!(
            UpdateManifest::parse(t.as_bytes())
                .unwrap()
                .asset(Platform::WindowsX64)
                .unwrap()
                .sha256,
            SHA
        );
    }

    #[test]
    fn manifest_rejections() {
        let ok = manifest("");
        assert!(UpdateManifest::parse(ok.as_bytes()).is_ok());
        let cases: Vec<(String, UpdateError)> = vec![
            (
                ok.replace("https://", "http://"),
                UpdateError::BadValue("url"),
            ),
            (
                ok.replace("https://", "file://"),
                UpdateError::BadValue("url"),
            ),
            (
                ok.replace("https://example.com", "https://u:p@example.com"),
                UpdateError::BadValue("url"),
            ),
            (
                ok.replace("https://example.com", "https://"),
                UpdateError::BadValue("url"),
            ),
            (
                ok.replace("exe\nwindows-x86_64.sha", "exe x\nwindows-x86_64.sha"),
                UpdateError::BadValue("url"),
            ),
            (ok.replace(SHA, &SHA[..63]), UpdateError::BadValue("sha256")),
            (
                ok.replace(SHA, &format!("{SHA}0")),
                UpdateError::BadValue("sha256"),
            ),
            (
                ok.replace(SHA, &SHA.replace('0', "g")),
                UpdateError::BadValue("sha256"),
            ),
            (
                ok.replace(
                    "mdview-setup-0.2.0.exe\nwindows-x86_64.url",
                    "../evil.exe\nwindows-x86_64.url",
                ),
                UpdateError::BadValue("asset"),
            ),
            (ok.replace("manifest: 1\n", ""), UpdateError::BadHeader),
            (
                ok.replace("manifest: 1", "manifest: 3"),
                UpdateError::BadHeader,
            ),
            (
                // Further files are format 2 only.
                format!("{ok}windows-x86_64.mdedit-ai.url: https://example.com/a\n"),
                UpdateError::UnknownKey("windows-x86_64.mdedit-ai.url".into()),
            ),
            (
                ok.replace("version: 0.2.0", "version: nope"),
                UpdateError::BadVersion,
            ),
            (
                ok.replace("version: 0.2.0\n", ""),
                UpdateError::MissingField("version"),
            ),
            (
                format!("{ok}version: 0.3.0\n"),
                UpdateError::DuplicateKey("version".into()),
            ),
            (
                format!("{ok}bogus: 1\n"),
                UpdateError::UnknownKey("bogus".into()),
            ),
            (
                format!("{ok}windows-x86_64.exec: 1\n"),
                UpdateError::UnknownKey("windows-x86_64.exec".into()),
            ),
            (format!("{ok}garbage\n"), UpdateError::BadLine(6)),
            (
                format!("{ok}notes: a\x07b\n"),
                UpdateError::BadValue("notes"),
            ),
            (
                format!("{ok}notes: {}\n", "x".repeat(MAX_NOTES_BYTES + 1)),
                UpdateError::BadValue("notes"),
            ),
            (
                "manifest: 1\nversion: 1.0.0\n".into(),
                UpdateError::NoAssets,
            ),
            (
                ok.replace("windows-x86_64.asset: mdview-setup-0.2.0.exe\n", ""),
                UpdateError::MissingField("platform asset/url/sha256"),
            ),
        ];
        for (text, want) in cases {
            assert_eq!(
                UpdateManifest::parse(text.as_bytes()).unwrap_err(),
                want,
                "{text}"
            );
        }
    }

    #[test]
    fn manifest_size_and_encoding_limits() {
        let big = format!("{}{}", manifest(""), "# x\n".repeat(MAX_MANIFEST_BYTES));
        assert_eq!(
            UpdateManifest::parse(big.as_bytes()).unwrap_err(),
            UpdateError::TooLarge
        );
        let many = format!("{}{}", manifest(""), "#\n".repeat(MAX_LINES));
        assert_eq!(
            UpdateManifest::parse(many.as_bytes()).unwrap_err(),
            UpdateError::TooManyLines
        );
        assert_eq!(
            UpdateManifest::parse(&[0xff, 0xfe]).unwrap_err(),
            UpdateError::NotUtf8
        );
        assert!(UpdateManifest::parse(b"").is_err());
        let long_url = manifest("").replace(
            "example.com/a/",
            &format!("example.com/{}/", "a".repeat(600)),
        );
        assert_eq!(
            UpdateManifest::parse(long_url.as_bytes()).unwrap_err(),
            UpdateError::BadValue("url")
        );
    }

    #[test]
    fn macos_platforms_are_read_and_other_platforms_skipped() {
        let mac = format!(
            "{}macos-aarch64.asset: mdview-macos-aarch64.zip\nmacos-aarch64.url: https://example.com/a.zip\nmacos-aarch64.sha256: {SHA}\n\
             macos-x86_64.asset: mdview-macos-x86_64.zip\nmacos-x86_64.url: https://example.com/x.zip\nmacos-x86_64.sha256: {SHA}\n",
            manifest("")
        );
        let m = UpdateManifest::parse(mac.as_bytes()).unwrap();
        assert_eq!(
            m.asset(Platform::MacArm64).unwrap().name,
            "mdview-macos-aarch64.zip"
        );
        assert_eq!(
            m.asset(Platform::MacX64).unwrap().url,
            "https://example.com/x.zip"
        );
        assert!(m.asset(Platform::LinuxX64).is_none());
        assert!(Platform::MacArm64.is_macos() && !Platform::LinuxX64.is_macos());

        // A platform this build does not know is skipped, its keys checked for nothing.
        let later = format!(
            "{}linux-aarch64.asset: x\nlinux-aarch64.url: whatever\nlinux-aarch64.engine.sha256: 1\n",
            manifest("")
        );
        let m = UpdateManifest::parse(later.as_bytes()).unwrap();
        assert!(m.asset(Platform::WindowsX64).is_some());
        // ... but only a key of that shape: other unknown keys, unknown fields of a known
        // platform, and duplicates are still refused.
        for (extra, key) in [
            ("bogus: 1\n", "bogus"),
            ("Linux-aarch64.url: x\n", "Linux-aarch64.url"),
            ("linux-.url: x\n", "linux-.url"),
            ("macos-aarch64.exec: x\n", "macos-aarch64.exec"),
        ] {
            let text = format!("{}{extra}", manifest(""));
            assert_eq!(
                UpdateManifest::parse(text.as_bytes()),
                Err(UpdateError::UnknownKey(key.into())),
                "{extra}"
            );
        }
        let twice = format!(
            "{}linux-aarch64.url: a\nlinux-aarch64.url: b\n",
            manifest("")
        );
        assert_eq!(
            UpdateManifest::parse(twice.as_bytes()),
            Err(UpdateError::DuplicateKey("linux-aarch64.url".into()))
        );
        // A manifest of unknown platforms only names nothing to install.
        let none = "manifest: 1\nversion: 0.2.0\nlinux-aarch64.url: x\n";
        assert_eq!(
            UpdateManifest::parse(none.as_bytes()),
            Err(UpdateError::NoAssets)
        );
    }

    #[test]
    fn newer_and_platform_selection() {
        let both = format!(
            "{}linux-x86_64.asset: mdview.AppImage\nlinux-x86_64.url: https://example.com/mdview.AppImage\nlinux-x86_64.sha256: {SHA}\n",
            manifest("")
        );
        let m = UpdateManifest::parse(both.as_bytes()).unwrap();
        assert_eq!(
            newer(&v("0.1.0"), &m, Platform::WindowsX64).unwrap().name,
            "mdview-setup-0.2.0.exe"
        );
        assert_eq!(
            newer(&v("0.1.0"), &m, Platform::LinuxX64).unwrap().name,
            "mdview.AppImage"
        );
        assert!(newer(&v("0.2.0"), &m, Platform::WindowsX64).is_none());
        assert!(newer(&v("0.3.0"), &m, Platform::WindowsX64).is_none());
        assert!(newer(&v("0.2.0-rc.1"), &m, Platform::WindowsX64).is_some());
        let win_only = UpdateManifest::parse(manifest("").as_bytes()).unwrap();
        assert!(newer(&v("0.1.0"), &win_only, Platform::LinuxX64).is_none());
        let pre =
            UpdateManifest::parse(manifest("").replace("0.2.0\n", "0.2.0-beta.1\n").as_bytes())
                .unwrap();
        assert!(newer(&v("0.2.0"), &pre, Platform::WindowsX64).is_none());
    }

    #[test]
    fn sha256_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert_eq!(
            sha256_hex(b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu"),
            "cf5b16a778af8380036ce59e7b0492370b249b11e8f07a51afac45037afee9d1"
        );
        let mut h = Sha256::new();
        for _ in 0..1000 {
            h.update(&[b'a'; 1000]);
        }
        assert_eq!(
            hex(&h.finish()),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    /// The SHA-256 this module had written by hand until it moved to the `sha2` crate, kept as a
    /// second way of computing the same thing.
    mod by_hand {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
            0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
            0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
            0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
            0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
            0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
            0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
            0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
            0xc67178f2,
        ];

        /// Incremental SHA-256.
        pub(super) struct Sha256 {
            h: [u32; 8],
            buf: [u8; 64],
            buf_len: usize,
            total: u64,
        }

        impl Default for Sha256 {
            fn default() -> Self {
                Self::new()
            }
        }

        impl Sha256 {
            pub(super) fn new() -> Sha256 {
                Sha256 {
                    h: [
                        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c,
                        0x1f83d9ab, 0x5be0cd19,
                    ],
                    buf: [0; 64],
                    buf_len: 0,
                    total: 0,
                }
            }

            fn block(&mut self, b: &[u8]) {
                let mut w = [0u32; 64];
                for (i, c) in b.as_chunks::<4>().0.iter().enumerate() {
                    w[i] = u32::from_be_bytes([c[0], c[1], c[2], c[3]]);
                }
                for i in 16..64 {
                    let s0 =
                        w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
                    let s1 =
                        w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
                    w[i] = w[i - 16]
                        .wrapping_add(s0)
                        .wrapping_add(w[i - 7])
                        .wrapping_add(s1);
                }
                let [mut a, mut b_, mut c, mut d, mut e, mut f, mut g, mut h] = self.h;
                for i in 0..64 {
                    let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
                    let ch = (e & f) ^ (!e & g);
                    let t1 = h
                        .wrapping_add(s1)
                        .wrapping_add(ch)
                        .wrapping_add(K[i])
                        .wrapping_add(w[i]);
                    let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
                    let maj = (a & b_) ^ (a & c) ^ (b_ & c);
                    let t2 = s0.wrapping_add(maj);
                    h = g;
                    g = f;
                    f = e;
                    e = d.wrapping_add(t1);
                    d = c;
                    c = b_;
                    b_ = a;
                    a = t1.wrapping_add(t2);
                }
                for (s, v) in self.h.iter_mut().zip([a, b_, c, d, e, f, g, h]) {
                    *s = s.wrapping_add(v);
                }
            }

            pub(super) fn update(&mut self, mut data: &[u8]) {
                self.total = self.total.wrapping_add(data.len() as u64);
                if self.buf_len > 0 {
                    let n = (64 - self.buf_len).min(data.len());
                    self.buf[self.buf_len..self.buf_len + n].copy_from_slice(&data[..n]);
                    self.buf_len += n;
                    data = &data[n..];
                    if self.buf_len < 64 {
                        return;
                    }
                    let b = self.buf;
                    self.block(&b);
                    self.buf_len = 0;
                }
                let (blocks, rem) = data.as_chunks::<64>();
                for c in blocks {
                    self.block(c);
                }
                self.buf[..rem.len()].copy_from_slice(rem);
                self.buf_len = rem.len();
            }

            pub(super) fn finish(mut self) -> [u8; 32] {
                let bits = self.total.wrapping_mul(8);
                let mut pad = vec![0x80u8];
                let used = (self.buf_len + 1) % 64;
                pad.resize(1 + (if used <= 56 { 56 - used } else { 120 - used }), 0);
                pad.extend_from_slice(&bits.to_be_bytes());
                self.update(&pad);
                debug_assert_eq!(self.buf_len, 0);
                let mut out = [0u8; 32];
                for (o, v) in out.as_chunks_mut::<4>().0.iter_mut().zip(self.h) {
                    o.copy_from_slice(&v.to_be_bytes());
                }
                out
            }
        }
    }

    #[test]
    fn the_crate_gives_what_the_hand_written_digest_gave_however_the_data_is_cut() {
        let mut seed = 0x2545_f491u32;
        let mut next = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as usize
        };
        for round in 0..600 {
            // Every length around the first blocks, then longer ones.
            let len = if round < 200 { round } else { next() % 5000 };
            let data: Vec<u8> = (0..len).map(|_| next() as u8).collect();
            let mut old = by_hand::Sha256::new();
            old.update(&data);
            let old = old.finish();
            assert_eq!(sha256_hex(&data), hex(&old), "{len} bytes at once");
            let (mut cut, mut rest) = (Sha256::new(), &data[..]);
            while !rest.is_empty() {
                let (piece, after) = rest.split_at((next() % 200).min(rest.len()));
                cut.update(piece);
                rest = after;
            }
            assert_eq!(cut.finish(), old, "{len} bytes in pieces");
        }
    }

    #[test]
    fn sha256_boundaries_and_chunking() {
        // Padding edge lengths (55/56/63/64/65) hashed whole and byte-by-byte must agree.
        for n in [0usize, 1, 55, 56, 57, 63, 64, 65, 119, 120, 128, 1000] {
            let data: Vec<u8> = (0..n).map(|i| (i * 7) as u8).collect();
            let whole = sha256_hex(&data);
            let mut h = Sha256::new();
            for b in &data {
                h.update(std::slice::from_ref(b));
            }
            assert_eq!(hex(&h.finish()), whole, "len {n}");
        }
        assert_eq!(
            sha256_hex(&[b'a'; 55]),
            "9f4390f8d30c2dd92ec9f095b65e2b9ae9b0a925a5258e241c9f1e910f734318"
        );
        assert_eq!(
            sha256_hex(&[b'a'; 64]),
            "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb"
        );
    }

    #[test]
    fn verify_bytes_and_file() {
        let good = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(verify_sha256(b"abc", good));
        assert!(verify_sha256(b"abc", &good.to_uppercase()));
        assert!(!verify_sha256(b"abd", good));
        assert!(!verify_sha256(b"abc", &good[..63]));
        assert!(!verify_sha256(b"abc", ""));
        let p = std::env::temp_dir().join(format!("mdview-update-test-{}", std::process::id()));
        std::fs::write(&p, b"abc").unwrap();
        assert!(verify_sha256_file(&p, good).unwrap());
        assert!(!verify_sha256_file(&p, SHA).unwrap());
        std::fs::remove_file(&p).unwrap();
        assert!(verify_sha256_file(&p, good).is_err());
    }

    #[test]
    fn format_2_lists_further_files() {
        let sha = "ab".repeat(32);
        let base = format!(
            "manifest: 2\nversion: 1.1.0\nwindows-x86_64.asset: mdedit.exe\n\
             windows-x86_64.url: https://example.com/mdedit.exe\nwindows-x86_64.sha256: {sha}\n\
             windows-x86_64.engine.url: https://example.com/mdview-engine.exe\n\
             windows-x86_64.engine.sha256: {sha}\n"
        );
        let full = format!(
            "{base}windows-x86_64.mdedit-ai.url: https://example.com/mdedit-ai.exe\n\
             windows-x86_64.mdedit-ai.sha256: {}\n",
            "CD".repeat(32)
        );
        let m = UpdateManifest::parse(full.as_bytes()).unwrap();
        let a = m.asset(Platform::WindowsX64).unwrap();
        assert_eq!(a.extras.len(), 1);
        let ai = a.extra("mdedit-ai").unwrap();
        assert_eq!(ai.url, "https://example.com/mdedit-ai.exe");
        assert_eq!(ai.sha256, "cd".repeat(32));
        assert_eq!(a.extra("other"), None);
        // A format-2 manifest without further files is a plain one.
        let plain = UpdateManifest::parse(base.as_bytes()).unwrap();
        assert!(plain.asset(Platform::WindowsX64).unwrap().extras.is_empty());

        let bad = [
            // Half a file.
            (
                format!("{base}windows-x86_64.mdedit-ai.url: https://example.com/x\n"),
                UpdateError::MissingField("platform file url/sha256"),
            ),
            (
                format!("{base}windows-x86_64.mdedit-ai.url: http://example.com/x\n"),
                UpdateError::BadValue("url"),
            ),
            (
                format!("{base}windows-x86_64.mdedit-ai.sha256: 12\n"),
                UpdateError::BadValue("sha256"),
            ),
            // Not a stem: upper case, a reserved word, another field.
            (
                format!("{base}windows-x86_64.Mdedit.url: https://example.com/x\n"),
                UpdateError::UnknownKey("windows-x86_64.Mdedit.url".into()),
            ),
            (
                format!("{base}windows-x86_64.asset.url: https://example.com/x\n"),
                UpdateError::UnknownKey("windows-x86_64.asset.url".into()),
            ),
            (
                format!("{base}windows-x86_64.mdedit-ai.size: 12\n"),
                UpdateError::UnknownKey("windows-x86_64.mdedit-ai.size".into()),
            ),
            // A file alone does not make a platform.
            (
                format!(
                    "{base}linux-x86_64.mdedit-ai.url: https://example.com/x\n\
                     linux-x86_64.mdedit-ai.sha256: {sha}\n"
                ),
                UpdateError::MissingField("platform asset/url/sha256"),
            ),
        ];
        for (text, want) in bad {
            assert_eq!(
                UpdateManifest::parse(text.as_bytes()).unwrap_err(),
                want,
                "{text}"
            );
        }
        let mut many = base.clone();
        for i in 0..=MAX_EXTRAS {
            many.push_str(&format!(
                "windows-x86_64.f{i}.url: https://example.com/{i}\nwindows-x86_64.f{i}.sha256: {sha}\n"
            ));
        }
        assert_eq!(
            UpdateManifest::parse(many.as_bytes()).unwrap_err(),
            UpdateError::BadValue("too many files")
        );
    }
}
