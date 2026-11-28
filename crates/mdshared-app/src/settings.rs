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
/// This is the write for the app's own files (its settings, session, macros, a run's record):
/// the temporary is `<name>.tmp`, made over whatever has that name. A file of the owner's is
/// written with [`crate::files::replace`], whose temporary can never be one of the owner's.
pub fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    write_atomic_bytes(path, text.as_bytes())
}

/// [`write_atomic`] with the bytes as given. A write that fails after the temporary file was
/// made removes it, so no `<name>.tmp` is left behind.
pub fn write_atomic_bytes(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let mut file = std::fs::File::create(&tmp)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = written.and_then(|()| std::fs::rename(&tmp, path)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    // The rename itself, on systems where a folder can be synced.
    #[cfg(unix)]
    if let Some(dir) = path.parent()
        && let Ok(d) = std::fs::File::open(dir)
    {
        let _ = d.sync_all();
    }
    Ok(())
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
        assert!(!path.with_extension("ini.tmp").exists());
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
        assert!(!dir.join("taken.ini.tmp").exists());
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
