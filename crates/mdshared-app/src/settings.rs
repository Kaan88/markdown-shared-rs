//! The settings file layer: `key=value` lines under a `[section]` header, text escaping that keeps
//! a value on one line (paths included, byte for byte on Unix), an atomic save and the per-user
//! data folder. What the keys mean is up to the application.

use std::io;
use std::path::{Path, PathBuf};

/// The per-user application data folder for `app`: `%LOCALAPPDATA%\<app>` on Windows,
/// `~/Library/Application Support/<app>` on macOS, `$XDG_DATA_HOME/<app>` or
/// `~/.local/share/<app>` elsewhere. `None` if no base is known.
///
/// A variable that holds a relative path is taken as not set: a relative base would put the
/// files in whatever folder the application was started from.
pub fn data_dir(app: &str) -> Option<PathBuf> {
    data_base(|name| std::env::var_os(name)).map(|b| b.join(app))
}

/// The base of [`data_dir`] from the variables `var` gives, every one of them only when absolute.
fn data_base(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    let env = |name: &str| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
    if cfg!(windows) {
        env("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        env("XDG_DATA_HOME").or_else(|| env("HOME").map(|h| h.join(".local/share")))
    }
}

/// `settings.ini` in [`data_dir`].
pub fn default_settings_path(app: &str) -> Option<PathBuf> {
    data_dir(app).map(|d| d.join("settings.ini"))
}

/// The `(key, value)` pair of each line that has an `=`. The key is trimmed, the value is not.
/// Section headers and other lines are skipped.
pub fn pairs(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines()
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.trim(), value))
}

/// Builds the text of a settings file.
pub struct Writer {
    out: String,
}

impl Writer {
    /// Starts with a `[section]` header line.
    pub fn new(section: &str) -> Writer {
        Writer {
            out: format!("[{section}]\n"),
        }
    }

    /// Adds `key=value`. The value must already be one line: see [`escape`] and [`encode_path`].
    pub fn line(&mut self, key: &str, value: &str) {
        self.out.push_str(key);
        self.out.push('=');
        self.out.push_str(value);
        self.out.push('\n');
    }

    pub fn finish(self) -> String {
        self.out
    }
}

/// Reads a settings file: `None` when there is none yet. Any other failure is an error, never
/// an empty file: a session read as empty would be written back over the real one (audit 2).
pub fn read(path: &Path) -> io::Result<Option<String>> {
    match std::fs::read(path) {
        Ok(b) => Ok(Some(String::from_utf8_lossy(&b).into_owned())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// [`read`], tried again for up to two seconds while it fails: another program (a scanner, a
/// sync client, a window of the family writing it) may have the file open a moment.
pub fn read_patiently(path: &Path) -> io::Result<Option<String>> {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        match read(path) {
            Ok(s) => return Ok(s),
            Err(e) if std::time::Instant::now() >= end => return Err(e),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
        }
    }
}

/// Writes through a temporary file and rename, so a crash cannot leave half a settings file.
/// The temporary file is on the disk before the rename, so a power cut just after cannot leave
/// the new name on an empty or older file (files listed in it may already be gone by then).
///
/// This is the write for the app's own files (its settings, session, macros, a run's record,
/// the thumbnail cache): the temporary is `<name>.<process id>.<number>.tmp` in the same folder,
/// made new, never over a file that has that name (the next number is tried instead). So two
/// writers of one file, in one process or in two, each write a temporary of their own, and the
/// last rename wins whole. A successful save then removes old temporaries of this file that a
/// crash left behind ([`write_atomic_bytes`] says which). A file of the owner's is written with [`crate::files::replace`],
/// whose temporary can never be one of the owner's.
pub fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    write_atomic_bytes(path, text.as_bytes())
}

/// [`write_atomic`] with the bytes as given. A write that fails after the temporary file was
/// made removes it, so no temporary is left behind. Only a crash or a power cut between the
/// temporary's creation and its rename leaves one (`<name>.<pid>.<n>.tmp`).
///
/// A later successful save of the same file removes such leftovers: the files in its folder
/// named `<name>.<digits>.<digits>.tmp` whose last change is more than 24 hours old, at most 32
/// a save. A younger one may belong to a save still running and is kept. What cannot be listed or
/// removed is left, without an error.
pub fn write_atomic_bytes(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_atomic_inner(path, bytes, false)
}

/// Publishes a move checkpoint and requires its directory sync to succeed.
#[cfg(feature = "full")]
pub(crate) fn write_move_checkpoint(path: &Path, text: &str) -> io::Result<()> {
    write_atomic_inner(path, text.as_bytes(), true)
}

fn write_atomic_inner(path: &Path, bytes: &[u8], move_checkpoint: bool) -> io::Result<()> {
    use std::io::Write;
    #[cfg(test)]
    if refused::is(path) {
        return Err(io::Error::other("a write this test refuses"));
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let (tmp, mut file) = create_temporary(path)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    #[cfg(not(feature = "full"))]
    let _ = move_checkpoint;
    if let Err(e) = written.and_then(|()| {
        #[cfg(feature = "full")]
        if move_checkpoint {
            return crate::files::replace_move_path(&tmp, path);
        }
        std::fs::rename(&tmp, path)
    }) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    #[cfg(feature = "full")]
    if move_checkpoint {
        crate::files::sync_move_directory(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        sweep_temporaries(path, std::time::SystemTime::now());
        return Ok(());
    }
    // The rename itself, on systems where a folder can be synced.
    #[cfg(unix)]
    if let Some(dir) = path.parent()
        && let Ok(d) = std::fs::File::open(dir)
    {
        let _ = d.sync_all();
    }
    sweep_temporaries(path, std::time::SystemTime::now());
    Ok(())
}

/// How old a temporary must be to count as a leftover.
const LEFTOVER_AGE: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);
/// The most leftovers one save removes.
const SWEEP_LIMIT: usize = 32;

/// Whether `name` is a temporary of the file `of`: `<of>.<digits>.<digits>.tmp`.
fn is_temporary_of(name: &std::ffi::OsStr, of: &std::ffi::OsStr) -> bool {
    let digits = |part: &[u8]| !part.is_empty() && part.iter().all(u8::is_ascii_digit);
    let Some(rest) = name
        .as_encoded_bytes()
        .strip_prefix(of.as_encoded_bytes())
        .and_then(|rest| rest.strip_prefix(b"."))
        .and_then(|rest| rest.strip_suffix(b".tmp"))
    else {
        return false;
    };
    let mut parts = rest.split(|&b| b == b'.');
    parts.next().is_some_and(digits) && parts.next().is_some_and(digits) && parts.next().is_none()
}

/// Removes the temporaries of `path` last changed more than [`LEFTOVER_AGE`] before `now`, up to
/// [`SWEEP_LIMIT`] of them. Every error is ignored: the save has already succeeded.
fn sweep_temporaries(path: &Path, now: std::time::SystemTime) {
    let Some(name) = path.file_name() else {
        return;
    };
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    entries
        .flatten()
        .filter(|entry| is_temporary_of(&entry.file_name(), name))
        .filter(|entry| {
            // The entry's own metadata: a link or a folder with such a name is not ours.
            entry.metadata().is_ok_and(|m| {
                m.is_file()
                    && m.modified()
                        .ok()
                        .and_then(|changed| now.duration_since(changed).ok())
                        .is_some_and(|age| age > LEFTOVER_AGE)
            })
        })
        .filter(|entry| std::fs::remove_file(entry.path()).is_ok())
        .take(SWEEP_LIMIT)
        .for_each(drop);
}

/// The temporaries made by this process so far, for their numbers.
static TEMPORARIES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// `<name>.<pid>.<n>.tmp`: the temporary number `n` of `path` for process `pid`.
fn temporary_name(path: &Path, pid: u32, n: u64) -> PathBuf {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{pid}.{n}.tmp"));
    PathBuf::from(tmp)
}

/// Creates a temporary for `path` beside it, one that did not exist before. A name that is taken
/// (a leftover of a crashed process that had this id, or anything else) is left alone and the
/// next number is tried, up to 64 times; any other error is returned at once.
fn create_temporary(path: &Path) -> io::Result<(PathBuf, std::fs::File)> {
    let pid = std::process::id();
    let mut last = None;
    for _ in 0..64 {
        let n = TEMPORARIES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = temporary_name(path, pid, n);
        match std::fs::File::create_new(&tmp) {
            Ok(file) => return Ok((tmp, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => last = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or_else(|| io::Error::other("no free temporary name")))
}

/// For tests that need a save to fail: the paths whose [`write_atomic`] is refused on this
/// thread while a guard lives. (A folder in the way of the temporary did this while there was one
/// name for it.)
#[cfg(test)]
pub(crate) mod refused {
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};

    thread_local! {
        static PATHS: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
    }

    /// Refuses every write to `path` on this thread until the guard is dropped.
    #[must_use]
    pub(crate) fn writes_to(path: &Path) -> Guard {
        PATHS.with(|p| p.borrow_mut().push(path.to_path_buf()));
        Guard(path.to_path_buf())
    }

    pub(crate) fn is(path: &Path) -> bool {
        PATHS.with(|p| p.borrow().iter().any(|q| q == path))
    }

    pub(crate) struct Guard(PathBuf);

    impl Drop for Guard {
        fn drop(&mut self) {
            PATHS.with(|p| {
                let mut p = p.borrow_mut();
                if let Some(i) = p.iter().position(|q| *q == self.0) {
                    p.remove(i);
                }
            });
        }
    }
}

fn escape_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    let mut rest = bytes;
    while !rest.is_empty() {
        let (valid, invalid) = match std::str::from_utf8(rest) {
            Ok(v) => (v, &[][..]),
            Err(e) => {
                let (a, b) = rest.split_at(e.valid_up_to());
                (std::str::from_utf8(a).unwrap_or_default(), b)
            }
        };
        for c in valid.chars() {
            match c {
                '%' | '\n' | '\r' => out.push_str(&format!("%{:02X}", c as u32)),
                c => out.push(c),
            }
        }
        match invalid.first() {
            Some(b) => {
                out.push_str(&format!("%{b:02X}"));
                rest = &invalid[1..];
            }
            None => rest = &[],
        }
    }
    out
}

fn unescape_bytes(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%')
            .then(|| b.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| {
                Some(char::from(h[0]).to_digit(16)? * 16 + char::from(h[1]).to_digit(16)?)
            });
        match hex {
            Some(v) => {
                out.push(v as u8);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    out
}

pub fn escape(s: &str) -> String {
    escape_bytes(s.as_bytes())
}

pub fn unescape(s: &str) -> String {
    String::from_utf8_lossy(&unescape_bytes(s)).into_owned()
}

#[cfg(unix)]
pub fn encode_path(p: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    escape_bytes(p.as_os_str().as_bytes())
}

#[cfg(unix)]
pub fn decode_path(s: &str) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    PathBuf::from(std::ffi::OsString::from_vec(unescape_bytes(s)))
}

#[cfg(not(unix))]
pub fn encode_path(p: &Path) -> String {
    escape(&p.to_string_lossy())
}

#[cfg(not(unix))]
pub fn decode_path(s: &str) -> PathBuf {
    PathBuf::from(unescape(s))
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_settings_file_that_cannot_be_read_is_an_error_not_an_empty_file() {
        let d = std::env::temp_dir().join(format!("mdshared-read-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert!(matches!(read(&d.join("none.ini")), Ok(None)));
        std::fs::write(
            d.join("s.ini"),
            "a: 1
",
        )
        .unwrap();
        assert_eq!(
            read(&d.join("s.ini")).unwrap().as_deref(),
            Some(
                "a: 1
"
            )
        );
        // A folder in the file's place: it cannot be read, and that is not "no file".
        assert!(read(&d).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
    use super::*;

    #[test]
    fn escaping_round_trips_line_breaks_and_percent() {
        let text = "a%b\nc\r\nd";
        let escaped = escape(text);
        assert!(!escaped.contains(['\n', '\r']));
        assert_eq!(unescape(&escaped), text);
        assert_eq!(unescape("100%"), "100%", "a stray percent is kept");
    }

    #[test]
    fn paths_round_trip() {
        let path = PathBuf::from("dir with 50% and = signs").join("a.md");
        assert_eq!(decode_path(&encode_path(&path)), path);
    }

    #[test]
    fn writer_and_pairs_agree() {
        let mut w = Writer::new("app");
        w.line("zoom", "120");
        w.line("tab", &encode_path(Path::new("x.md")));
        let text = w.finish();
        assert!(text.starts_with("[app]\n"));
        let got: Vec<_> = pairs(&text).collect();
        assert_eq!(got, [("zoom", "120"), ("tab", "x.md")]);
    }

    #[test]
    fn a_save_replaces_the_file_and_leaves_no_temporary() {
        let dir = std::env::temp_dir().join(format!("mdshared-settings-{}", std::process::id()));
        let path = dir.join("sub").join("settings.ini");
        write_atomic(&path, "a=1\n").unwrap();
        write_atomic(&path, "a=2\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a=2\n");
        assert_eq!(names(path.parent().unwrap()), ["settings.ini"]);
        _ = std::fs::remove_dir_all(&dir);
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// Review minor 18: two writers of one file each write a temporary of their own, so neither
    /// renames the other's half-written bytes into place, and every read sees one whole version.
    #[test]
    fn two_writers_of_one_file_never_publish_half_a_file() {
        let dir =
            std::env::temp_dir().join(format!("mdshared-settings-race-{}", std::process::id()));
        let path = dir.join("shared.ini");
        let a = "a".repeat(256 * 1024);
        let b = "b".repeat(256 * 1024);
        write_atomic(&path, &a).unwrap();
        std::thread::scope(|s| {
            for text in [&a, &b] {
                let path = &path;
                s.spawn(move || {
                    for _ in 0..20 {
                        // Windows can refuse a rename over a file another thread is renaming
                        // over or reading: a failed save, never a torn one.
                        _ = write_atomic(path, text);
                    }
                });
            }
            s.spawn(|| {
                for _ in 0..200 {
                    if let Ok(got) = std::fs::read_to_string(&path) {
                        assert!(got == a || got == b, "a torn file of {} bytes", got.len());
                    }
                }
            });
        });
        let got = std::fs::read_to_string(&path).unwrap();
        assert!(got == a || got == b);
        assert_eq!(names(&dir), ["shared.ini"], "no temporary is left");
        _ = std::fs::remove_dir_all(&dir);
    }

    /// A file that has a temporary's name is not written over or removed: the next name is used.
    #[test]
    fn a_file_with_the_temporary_s_name_is_left_alone() {
        let dir =
            std::env::temp_dir().join(format!("mdshared-settings-taken-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app.ini");
        let next = TEMPORARIES.load(std::sync::atomic::Ordering::Relaxed);
        // The numbers the next writes in this process take, with room for other tests' writes.
        let taken: Vec<_> = (next..next + 16)
            .map(|n| temporary_name(&path, std::process::id(), n))
            .collect();
        for t in &taken {
            std::fs::write(t, "someone else's\n").unwrap();
        }
        write_atomic(&path, "a=1\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a=1\n");
        for t in &taken {
            assert_eq!(std::fs::read_to_string(t).unwrap(), "someone else's\n");
        }
        _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_refused_write_changes_nothing_and_ends_with_its_guard() {
        let dir =
            std::env::temp_dir().join(format!("mdshared-settings-refused-{}", std::process::id()));
        let path = dir.join("r.ini");
        write_atomic(&path, "a=1\n").unwrap();
        {
            let _refused = refused::writes_to(&path);
            assert!(write_atomic(&path, "a=2\n").is_err());
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a=1\n");
        write_atomic(&path, "a=3\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a=3\n");
        _ = std::fs::remove_dir_all(&dir);
    }

    /// A file at `path` whose last change was `hours` ago.
    fn aged(path: &Path, hours: u64) {
        let file = std::fs::File::create(path).unwrap();
        let then = std::time::SystemTime::now() - std::time::Duration::from_secs(hours * 3600);
        file.set_modified(then).unwrap();
    }

    #[test]
    fn a_save_removes_old_temporaries_of_its_file_and_nothing_else() {
        let dir =
            std::env::temp_dir().join(format!("mdshared-settings-sweep-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app.ini");
        aged(&dir.join("app.ini.11.0.tmp"), 25);
        aged(&dir.join("app.ini.4000000000.18.tmp"), 24 * 400);
        let kept = [
            "app.ini.12.0.tmp",   // young: perhaps a save still running
            "app.ini.future.tmp", // not two numbers, as all the rest
            "app.ini.1.tmp",
            "app.ini.1.2.3.tmp",
            "app.ini.1..tmp",
            "app.ini.1.x.tmp",
            "app.ini.tmp",
            "app.ini.1.2.bak",
            "other.ini.1.2.tmp",
            "app.ini1.2.tmp",
        ];
        for name in kept {
            aged(
                &dir.join(name),
                if name == "app.ini.12.0.tmp" { 23 } else { 48 },
            );
        }
        std::fs::create_dir(dir.join("app.ini.13.0.tmp")).unwrap();
        write_atomic(&path, "a=1\n").unwrap();
        let mut expected: Vec<_> = kept.iter().map(|n| n.to_string()).collect();
        expected.extend(["app.ini".to_string(), "app.ini.13.0.tmp".to_string()]);
        expected.sort();
        assert_eq!(names(&dir), expected);
        _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_save_removes_at_most_thirty_two_leftovers() {
        let dir =
            std::env::temp_dir().join(format!("mdshared-settings-bound-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app.ini");
        for n in 0..40 {
            aged(&dir.join(format!("app.ini.1.{n}.tmp")), 48);
        }
        write_atomic(&path, "a=1\n").unwrap();
        assert_eq!(names(&dir).len(), 1 + 40 - SWEEP_LIMIT);
        write_atomic(&path, "a=2\n").unwrap();
        assert_eq!(names(&dir), ["app.ini"]);
        // A path with no folder or no name is nothing to sweep, not a panic.
        sweep_temporaries(Path::new(""), std::time::SystemTime::now());
        sweep_temporaries(Path::new(".."), std::time::SystemTime::UNIX_EPOCH);
        _ = std::fs::remove_dir_all(&dir);
    }

    /// Audit 3, C9: a save whose rename fails takes its temporary away again.
    #[test]
    fn a_failed_save_leaves_no_temporary() {
        let dir =
            std::env::temp_dir().join(format!("mdshared-settings-fail-{}", std::process::id()));
        let path = dir.join("taken.ini");
        // A folder where the file would go: the rename cannot put a file over it.
        std::fs::create_dir_all(path.join("inside")).unwrap();
        assert!(write_atomic(&path, "a=1\n").is_err());
        assert_eq!(names(&dir), ["taken.ini"], "no temporary is left");
        assert!(path.join("inside").is_dir());
        _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_relative_base_variable_counts_as_not_set() {
        use std::ffi::OsString;
        let abs = if cfg!(windows) {
            r"C:\Users\u\AppData\Local"
        } else {
            "/home/u"
        };
        let var = if cfg!(windows) {
            "LOCALAPPDATA"
        } else {
            "HOME"
        };
        let only = |value: &'static str| move |n: &str| (n == var).then(|| OsString::from(value));
        let base = super::data_base(only(abs)).expect("an absolute base");
        assert!(base.starts_with(abs), "{base:?}");
        assert_eq!(super::data_base(only("relative/home")), None);
        assert_eq!(super::data_base(only("")), None);
        assert_eq!(super::data_base(|_| None), None);
        if cfg!(all(unix, not(target_os = "macos"))) {
            let xdg = |n: &str| (n == "XDG_DATA_HOME").then(|| OsString::from("data"));
            assert_eq!(super::data_base(xdg), None);
        }
    }

    #[test]
    fn the_data_folder_is_named_after_the_application() {
        if let Some(p) = default_settings_path("some-app") {
            assert!(p.ends_with(Path::new("some-app").join("settings.ini")));
        }
    }
}
