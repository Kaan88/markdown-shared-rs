//! Reading one library file's text with a limit: what every writer of a library file here
//! reads through, and what an app reads a library file through before it changes it. The file
//! is never read further than [`MAX_FILE_BYTES`], whatever its length says, and only UTF-8
//! text is given: a writer that got anything else would write every letter back changed.
//!
//! Deliberately not here: the read that waits out a save in progress
//! ([`crate::files::read_stable`], which [`super::read`] lists the library with), and any
//! guess at another encoding.

use super::MAX_FILE_BYTES;
use crate::files;
use std::path::Path;

/// Why [`read_text_bounded`] gave no text.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ReadTextError {
    /// There is no such file.
    NotFound,
    /// The file holds more than [`MAX_FILE_BYTES`]: the library lists such a file empty, and
    /// nothing here reads or writes it.
    TooLarge,
    /// The file is UTF-16 (a byte order mark says so, also just after a UTF-8 one) or holds
    /// bytes that are not UTF-8 text.
    NotUtf8,
    /// The file could not be opened or read; the system's words.
    Io(String),
}

impl std::fmt::Display for ReadTextError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReadTextError::NotFound => f.write_str("the file is not there"),
            ReadTextError::TooLarge => write!(
                f,
                "the file is larger than a library file can be ({} KB)",
                MAX_FILE_BYTES / 1024
            ),
            ReadTextError::NotUtf8 => f.write_str("the file is not UTF-8 text"),
            ReadTextError::Io(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for ReadTextError {}

/// The text of the library file `path`, and whether it began with a UTF-8 byte order mark (the
/// text is given without it; a writer puts it back). The file is read once, at most
/// [`MAX_FILE_BYTES`] of it ([`files::read_bounded`]): a larger one is
/// [`ReadTextError::TooLarge`] and costs no more memory than the limit. A UTF-16 file and one
/// with bytes that are not UTF-8 are [`ReadTextError::NotUtf8`], never text with letters
/// replaced. An empty file is empty text.
pub fn read_text_bounded(path: &Path) -> Result<(String, bool), ReadTextError> {
    read_text_within(path, MAX_FILE_BYTES)
}

/// [`read_text_bounded`] with the limit given.
pub(super) fn read_text_within(path: &Path, max: usize) -> Result<(String, bool), ReadTextError> {
    let bytes = files::read_bounded(path, max).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => ReadTextError::NotFound,
        std::io::ErrorKind::FileTooLarge => ReadTextError::TooLarge,
        _ => ReadTextError::Io(e.to_string()),
    })?;
    let utf16 = files::utf16_marked(&bytes);
    let (text, invalid) = files::decode(&bytes);
    if utf16 || invalid {
        return Err(ReadTextError::NotUtf8);
    }
    Ok((text.into_owned(), bytes.starts_with(&[0xEF, 0xBB, 0xBF])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("mdshared-bounded-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn utf8_text_is_given_without_its_mark_and_the_mark_is_told() {
        let dir = scratch("text");
        let file = dir.join("a.md");
        std::fs::write(&file, "# A \u{e9}\n").unwrap();
        assert_eq!(read_text_bounded(&file), Ok(("# A \u{e9}\n".into(), false)));
        std::fs::write(&file, "\u{FEFF}# A\n").unwrap();
        assert_eq!(read_text_bounded(&file), Ok(("# A\n".into(), true)));
        std::fs::write(&file, "").unwrap();
        assert_eq!(read_text_bounded(&file), Ok((String::new(), false)));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_at_the_limit_is_read_and_one_byte_more_is_refused() {
        let dir = scratch("limit");
        let file = dir.join("a.md");
        std::fs::write(&file, "a".repeat(MAX_FILE_BYTES)).unwrap();
        assert_eq!(read_text_bounded(&file).unwrap().0.len(), MAX_FILE_BYTES);
        std::fs::write(&file, "a".repeat(MAX_FILE_BYTES + 1)).unwrap();
        assert_eq!(read_text_bounded(&file), Err(ReadTextError::TooLarge));
        // The mark counts: it is bytes of the file.
        std::fs::write(&file, format!("\u{FEFF}{}", "a".repeat(MAX_FILE_BYTES - 2))).unwrap();
        assert_eq!(read_text_bounded(&file), Err(ReadTextError::TooLarge));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn utf16_other_code_pages_missing_files_and_folders_give_no_text() {
        let dir = scratch("refused");
        let file = dir.join("a.md");
        assert_eq!(read_text_bounded(&file), Err(ReadTextError::NotFound));
        let mut utf16 = vec![0xFF, 0xFE];
        for u in "# A\n".encode_utf16() {
            utf16.extend_from_slice(&u.to_le_bytes());
        }
        let mut marked = vec![0xEF, 0xBB, 0xBF];
        marked.extend_from_slice(&utf16);
        let cp1254: &[u8] = b"- [\xC7a\xF0r\xFD](<cagri.md>)\n";
        for bytes in [&utf16[..], &marked[..], cp1254] {
            std::fs::write(&file, bytes).unwrap();
            assert_eq!(
                read_text_bounded(&file),
                Err(ReadTextError::NotUtf8),
                "{bytes:?}"
            );
        }
        assert!(matches!(read_text_bounded(&dir), Err(ReadTextError::Io(_))));
        assert!(!ReadTextError::TooLarge.to_string().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
