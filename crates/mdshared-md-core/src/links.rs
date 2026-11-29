//! What following a link or loading an image means, per the old app's rules.

use std::path::{Component, Path, PathBuf};

pub const MARKDOWN_EXTENSIONS: [&str; 4] = ["md", "markdown", "mdown", "mkd"];

pub fn is_markdown_path(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        MARKDOWN_EXTENSIONS
            .iter()
            .any(|m| e.eq_ignore_ascii_case(m))
    })
}

/// Whether a file name ends in an extension of a picture the viewer shows: what a wiki embed
/// (`![[picture.png]]`) may be.
pub fn is_image_name(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, ext)| {
        !stem.is_empty()
            && ["png", "jpg", "jpeg", "gif", "webp", "svg"]
                .iter()
                .any(|e| ext.eq_ignore_ascii_case(e))
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkAction {
    /// Scroll within the current document. Every fragment here is as the link wrote it, still
    /// percent-encoded: `Document::resolve_fragment` is the one place that decodes it, because
    /// decoding twice would make an anchor with a literal `%` unreachable.
    Fragment(String),
    /// Open in a tab, or switch to it, then go to the fragment.
    OpenMarkdown {
        path: PathBuf,
        fragment: Option<String>,
    },
    /// A local file the viewer does not open. The shell shows `strings::ONLY_MARKDOWN_LINKS`.
    OtherLocalFile(PathBuf),
    /// http, https or mailto: hand over to the system.
    External(String),
    /// Every other scheme is silently ignored, so nothing like `javascript:` can run.
    Ignored,
}

/// What following `href` in a document in `doc_dir` means. Every local form (a relative path,
/// a drive letter such as `C:/x.md#h`, a `file:` URL) has its fragment split off and its path
/// percent-decoded, and resolves against `doc_dir`, never the process's working folder: a
/// relative `file:notes.md` is `doc_dir/notes.md`, and a drive with no root after it
/// (`C:notes.md`) is ignored. A path naming another host is ignored.
pub fn classify_link(href: &str, doc_dir: &Path) -> LinkAction {
    let href = href.trim();
    match scheme_of(href) {
        Some(s)
            if s.eq_ignore_ascii_case("http")
                || s.eq_ignore_ascii_case("https")
                || s.eq_ignore_ascii_case("mailto") =>
        {
            LinkAction::External(href.to_string())
        }
        Some(s) if s.eq_ignore_ascii_case("file") => {
            match file_url_path(&href[s.len() + 1..], doc_dir) {
                Some((path, fragment)) => local_target(path, fragment),
                None => LinkAction::Ignored,
            }
        }
        // A drive letter (`C:/x.md#h`, `C:\x%20y.md`) is a local path like a relative one: the
        // fragment is split off and the rest percent-decoded.
        Some(s) if s.len() == 1 && Path::new(href).is_absolute() => {
            let (path, fragment) = split_url(href);
            match local_path(&percent_decode(path), doc_dir) {
                Some(path) => local_target(path, fragment.map(str::to_string)),
                None => LinkAction::Ignored,
            }
        }
        Some(_) => LinkAction::Ignored,
        None => {
            let (path, fragment) = split_url(href);
            if path.is_empty() {
                return LinkAction::Fragment(fragment.unwrap_or("").to_string());
            }
            match local_path(&percent_decode(path), doc_dir) {
                Some(path) => local_target(path, fragment.map(str::to_string)),
                None => LinkAction::Ignored,
            }
        }
    }
}

/// A decoded local path made absolute against the document's folder, `.` and `..` resolved.
/// `None` for a path that names a host (see [`names_a_host`]) and for a drive with no root
/// after it (`C:notes.md`), which Windows resolves against that drive's working folder: the
/// process's, not the document's. A path that is already absolute stays as it is; on Windows
/// a path with a root and no drive (`/x.md`) takes the document's drive.
fn local_path(decoded: &str, doc_dir: &Path) -> Option<PathBuf> {
    if names_a_host(decoded) {
        return None;
    }
    let path = Path::new(decoded);
    let drive_relative =
        matches!(path.components().next(), Some(Component::Prefix(_))) && !path.has_root();
    if drive_relative {
        return None;
    }
    Some(normalize(&doc_dir.join(path)))
}

fn local_target(path: PathBuf, fragment: Option<String>) -> LinkAction {
    if is_markdown_path(&path) {
        LinkAction::OpenMarkdown { path, fragment }
    } else {
        LinkAction::OtherLocalFile(path)
    }
}

fn scheme_of(url: &str) -> Option<&str> {
    let colon = url.find(':')?;
    let s = &url[..colon];
    let valid = s.starts_with(|c: char| c.is_ascii_alphabetic())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.'));
    valid.then_some(s)
}

fn split_url(url: &str) -> (&str, Option<&str>) {
    let (rest, fragment) = match url.split_once('#') {
        Some((a, f)) => (a, Some(f)),
        None => (url, None),
    };
    (rest.split('?').next().unwrap_or(rest), fragment)
}

/// The path and fragment of a `file:` URL, given what follows `file:`. A relative one
/// (`file:notes.md`) resolves against the document's folder, like a link with no scheme.
fn file_url_path(after_scheme: &str, doc_dir: &Path) -> Option<(PathBuf, Option<String>)> {
    let (rest, fragment) = split_url(after_scheme);
    let path = match rest.strip_prefix("//") {
        Some(authority) => {
            let (host, path) = authority.split_at(authority.find('/')?);
            if !(host.is_empty() || host.eq_ignore_ascii_case("localhost")) {
                return None;
            }
            path
        }
        None => rest,
    };
    let decoded = percent_decode(path);
    if names_a_host(&decoded) {
        return None;
    }
    // file:///C:/x has a leading slash that is not part of a Windows path.
    let trimmed = match decoded.as_bytes() {
        [b'/', d, b':', ..] if d.is_ascii_alphabetic() && cfg!(windows) => &decoded[1..],
        _ => &decoded,
    };
    Some((local_path(trimmed, doc_dir)?, fragment.map(str::to_string)))
}

/// True for `//host/x`, `\\host\x` and mixes of them. On Windows these are UNC or device paths, and
/// opening a document must never make the machine contact another host, which would hand it the
/// user's NTLM credentials. Control characters are skipped because a browser strips them from URLs.
fn names_a_host(path: &str) -> bool {
    let mut leading = path.chars().filter(|c| !c.is_control());
    leading.next().is_some_and(|c| c == '/' || c == '\\')
        && leading.next().is_some_and(|c| c == '/' || c == '\\')
}

/// Resolves `.` and `..` lexically, as URL resolution does. The file need not exist.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub fn percent_decode(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%')
            .then(|| b.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| {
                Some((
                    char::from(h[0]).to_digit(16)?,
                    char::from(h[1]).to_digit(16)?,
                ))
            });
        match hex {
            Some((hi, lo)) => {
                out.push((hi * 16 + lo) as u8);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageSource {
    Local(PathBuf),
    Remote(String),
    /// Base64 `data:` payload, which is all the old app accepted.
    InlineData,
    Unsupported,
}

pub fn classify_image(src: &str, doc_dir: &Path) -> ImageSource {
    let src = src.trim();
    match scheme_of(src) {
        Some(s) if s.eq_ignore_ascii_case("http") || s.eq_ignore_ascii_case("https") => {
            ImageSource::Remote(src.to_string())
        }
        Some(s) if s.eq_ignore_ascii_case("data") => {
            let meta = src[5..].split(',').next().unwrap_or("");
            if meta.to_ascii_lowercase().ends_with(";base64") {
                ImageSource::InlineData
            } else {
                ImageSource::Unsupported
            }
        }
        Some(s) if s.eq_ignore_ascii_case("file") => match file_url_path(&src[5..], doc_dir) {
            Some((path, _)) => ImageSource::Local(path),
            None => ImageSource::Unsupported,
        },
        Some(s) if s.len() == 1 && Path::new(src).is_absolute() => {
            match local_path(&percent_decode(split_url(src).0), doc_dir) {
                Some(path) => ImageSource::Local(path),
                None => ImageSource::Unsupported,
            }
        }
        Some(_) => ImageSource::Unsupported,
        None => {
            let (path, _) = split_url(src);
            if path.is_empty() {
                return ImageSource::Unsupported;
            }
            match local_path(&percent_decode(path), doc_dir) {
                Some(path) => ImageSource::Local(path),
                None => ImageSource::Unsupported,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(path: &str, fragment: Option<&str>) -> LinkAction {
        LinkAction::OpenMarkdown {
            path: PathBuf::from(path),
            fragment: fragment.map(str::to_string),
        }
    }

    #[test]
    fn a_relative_file_url_resolves_against_the_documents_folder() {
        let dir = Path::new("/docs/sub");
        assert_eq!(
            classify_link("file:notes.md", dir),
            open("/docs/sub/notes.md", None)
        );
        assert_eq!(
            classify_link("file:../a%20b.md#h", dir),
            open("/docs/a b.md", Some("h"))
        );
        assert_eq!(
            classify_image("file:pic.png", dir),
            ImageSource::Local("/docs/sub/pic.png".into())
        );
        // Never the process's working folder, whatever that is.
        let cwd = std::env::current_dir().unwrap();
        match classify_link("file:notes.md", dir) {
            LinkAction::OpenMarkdown { path, .. } => assert!(!path.starts_with(&cwd)),
            other => panic!("{other:?}"),
        }
        // An absolute one is as before.
        assert_eq!(
            classify_link("file:///abs/x.md#h", dir),
            open("/abs/x.md", Some("h"))
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_drive_letter_link_keeps_its_fragment_and_is_percent_decoded() {
        let dir = Path::new(r"D:\docs");
        assert_eq!(classify_link("C:/x.md#h", dir), open(r"C:\x.md", Some("h")));
        assert_eq!(classify_link(r"C:\x%20y.md", dir), open(r"C:\x y.md", None));
        assert_eq!(
            classify_link(r"C:\a\..\b.md?raw=1#top", dir),
            open(r"C:\b.md", Some("top"))
        );
        assert_eq!(
            classify_link("file:///C:/x.md#h", dir),
            open(r"C:\x.md", Some("h"))
        );
        assert_eq!(classify_link("file:C:/x.md", dir), open(r"C:\x.md", None));
        assert_eq!(
            classify_link("file:notes.md", dir),
            open(r"D:\docs\notes.md", None)
        );
        // A root with no drive takes the document's drive, not the working folder's.
        assert_eq!(classify_link("file:///x.md", dir), open(r"D:\x.md", None));
        assert_eq!(
            classify_image(r"C:\a%20b.png#x", dir),
            ImageSource::Local(r"C:\a b.png".into())
        );
        assert_eq!(
            classify_link("C:/x.pdf#p", dir),
            LinkAction::OtherLocalFile(r"C:\x.pdf".into())
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_drive_with_no_root_is_refused_as_it_would_be_the_working_folders() {
        let dir = Path::new(r"D:\docs");
        for href in ["file:C:notes.md", "C%3Anotes.md", "file:///C:notes.md"] {
            assert_eq!(classify_link(href, dir), LinkAction::Ignored, "{href}");
            assert_eq!(
                classify_image(href, dir),
                ImageSource::Unsupported,
                "{href}"
            );
        }
    }

    #[test]
    fn a_unc_path_in_any_local_form_is_refused() {
        let dir = Path::new("/docs");
        for href in [
            r"\\host\share\x.md",
            "//host/share/x.md",
            "%5C%5Chost/share/x.md#h",
            "file:////host/share/x.md",
            "file://host/share/x.md",
            "file:%5C%5Chost%5Cshare%5Cx.md",
            r"\\?\C:\x.md",
        ] {
            assert_eq!(classify_link(href, dir), LinkAction::Ignored, "{href}");
            assert_eq!(
                classify_image(href, dir),
                ImageSource::Unsupported,
                "{href}"
            );
        }
    }
}
