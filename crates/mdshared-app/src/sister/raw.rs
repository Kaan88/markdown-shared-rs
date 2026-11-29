//! A path carried losslessly on a hand-over line: the `?raw=` option.
//!
//! The hand-over is text, one UTF-8 line per path. A path that is not valid Unicode (a Unix name
//! in another encoding, a Windows name with an unpaired surrogate) or that holds a line feed or
//! a NUL cannot be written as such a line: before, it went through `display()`, which replaced
//! what it could not show and let a line feed start a new line. Such a path now goes as
//! `?raw=<bytes>`, its bytes percent-escaped so the line is printable ASCII:
//!
//! - on Unix the bytes are the path's own (`OsStrExt::as_bytes`);
//! - on Windows they are the path's UTF-16 units written as WTF-8: UTF-8 for every character,
//!   and the three-byte form of the code point for an unpaired surrogate. Written and read here,
//!   not taken from `OsStr::as_encoded_bytes`, whose form the standard library does not promise.
//!
//! Sender and receiver are on one machine, so they share the form. Every path that the old line
//! could carry still goes as before, byte for byte; only the rest use the option, which a
//! receiver that predates it skips like any option it does not know (see `single` for how a
//! sender learns that). Deliberately not here: any change to how a plain path line is read.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// The option's key: `?raw=<escaped bytes>`.
pub(crate) const KEY: &str = "raw";

/// Whether `path` can go as a plain line, as every path did before: valid Unicode, with no line
/// feed and no NUL. (A path that ends in a carriage return is plain; the writer ends its line
/// with CRLF so the reader keeps that byte.)
pub(crate) fn plain(path: &Path) -> Option<&str> {
    path.to_str().filter(|s| !s.contains(['\n', '\0']))
}

/// The escaped form of `path`, the value of a `?raw=` line: printable ASCII only, so the line has
/// no line break and is valid UTF-8 whatever the path holds.
pub(crate) fn escape(path: &Path) -> String {
    let bytes = bytes_of(path.as_os_str());
    let mut out = String::with_capacity(bytes.len());
    for byte in bytes {
        if (0x20..0x7f).contains(&byte) && byte != b'%' {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The path an escaped value names, or `None` for anything [`escape`] cannot have written: a
/// character outside printable ASCII, a `%` without two hex digits after it, or (on Windows)
/// bytes that are not WTF-8. An empty value is no path.
pub(crate) fn unescape(value: &str) -> Option<PathBuf> {
    let mut bytes = Vec::with_capacity(value.len());
    let mut rest = value.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        if !(0x20..0x7f).contains(&first) {
            return None;
        }
        if first == b'%' {
            let &[high, low, ..] = tail else {
                return None;
            };
            let digit = |b: u8| char::from(b).to_digit(16);
            bytes.push(u8::try_from(digit(high)? * 16 + digit(low)?).ok()?);
            rest = &tail[2..];
        } else {
            bytes.push(first);
            rest = tail;
        }
    }
    if bytes.is_empty() {
        return None;
    }
    from_bytes(bytes).map(PathBuf::from)
}

#[cfg(unix)]
fn bytes_of(path: &OsStr) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    path.as_bytes().to_vec()
}

#[cfg(unix)]
fn from_bytes(bytes: Vec<u8>) -> Option<OsString> {
    use std::os::unix::ffi::OsStringExt;
    Some(OsString::from_vec(bytes))
}

#[cfg(windows)]
fn bytes_of(path: &OsStr) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    wtf8(path.encode_wide())
}

#[cfg(windows)]
fn from_bytes(bytes: Vec<u8>) -> Option<OsString> {
    use std::os::windows::ffi::OsStringExt;
    Some(OsString::from_wide(&units(&bytes)?))
}

/// UTF-16 units as WTF-8: UTF-8, with an unpaired surrogate as the three bytes of its code point.
#[cfg(any(windows, test))]
fn wtf8(units: impl Iterator<Item = u16>) -> Vec<u8> {
    let mut out = Vec::new();
    for unit in char::decode_utf16(units) {
        match unit {
            Ok(c) => out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes()),
            Err(e) => {
                let u = e.unpaired_surrogate();
                out.extend_from_slice(&[
                    0xE0 | (u >> 12) as u8,
                    0x80 | ((u >> 6) & 0x3F) as u8,
                    0x80 | (u & 0x3F) as u8,
                ]);
            }
        }
    }
    out
}

/// WTF-8 back to UTF-16 units; `None` for a byte sequence that is not one (a stray continuation
/// byte, a sequence cut short, an overlong form, a code point past U+10FFFF).
#[cfg(any(windows, test))]
fn units(bytes: &[u8]) -> Option<Vec<u16>> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let lead = bytes[i];
        let (len, min, init) = match lead {
            0x00..=0x7F => (1, 0, u32::from(lead)),
            0xC2..=0xDF => (2, 0x80, u32::from(lead & 0x1F)),
            0xE0..=0xEF => (3, 0x800, u32::from(lead & 0x0F)),
            0xF0..=0xF4 => (4, 0x1_0000, u32::from(lead & 0x07)),
            _ => return None,
        };
        let tail = bytes.get(i + 1..i + len)?;
        let mut cp = init;
        for &b in tail {
            if b & 0xC0 != 0x80 {
                return None;
            }
            cp = (cp << 6) | u32::from(b & 0x3F);
        }
        if cp < min || cp > 0x10_FFFF {
            return None;
        }
        if cp >= 0x1_0000 {
            let c = cp - 0x1_0000;
            out.push(0xD800 | (c >> 10) as u16);
            out.push(0xDC00 | (c & 0x3FF) as u16);
        } else {
            // A lone surrogate's three bytes come here too, as the unit itself.
            out.push(cp as u16);
        }
        i += len;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_unicode_path_without_line_breaks_stays_plain_and_others_do_not() {
        assert_eq!(
            plain(Path::new("/home/u/notes.md")),
            Some("/home/u/notes.md")
        );
        assert_eq!(
            plain(Path::new("/tmp/ends in cr\r")),
            Some("/tmp/ends in cr\r")
        );
        assert_eq!(plain(Path::new("/tmp/two\nlines")), None);
        assert_eq!(plain(Path::new("/tmp/nul\0")), None);
    }

    #[test]
    fn escaping_round_trips_every_byte_and_writes_printable_ascii_only() {
        let all: String = (1..=0x7f_u8).map(char::from).collect();
        let path = PathBuf::from(format!("/x/{all}%25 é 漢"));
        let escaped = escape(&path);
        assert!(escaped.bytes().all(|b| (0x20..0x7f).contains(&b)));
        assert!(!escaped.contains(['\n', '\r']));
        assert_eq!(unescape(&escaped), Some(path));
    }

    #[test]
    fn a_value_escape_cannot_have_written_is_no_path() {
        for bad in ["", "%", "%4", "%G0", "/a%zz", "/a\u{e9}", "/a\tb", "/a\nb"] {
            assert_eq!(unescape(bad), None, "{bad:?}");
        }
        assert_eq!(unescape("%2Fa"), Some(PathBuf::from("/a")));
        assert_eq!(
            unescape("%2fa"),
            Some(PathBuf::from("/a")),
            "either case of hex"
        );
    }

    #[test]
    fn wtf8_round_trips_unpaired_surrogates_and_refuses_what_is_not_wtf8() {
        let samples: [&[u16]; 5] = [
            &[0x43, 0x3A, 0x5C, 0xD800],
            &[0xDC00, 0x61],
            &[0xD83D, 0xDE00, 0xDFFF, 0xD800, 0xD800],
            &[0x7F, 0x80, 0x7FF, 0x800, 0xFFFF],
            &[],
        ];
        for units_in in samples {
            let bytes = wtf8(units_in.iter().copied());
            assert_eq!(units(&bytes).as_deref(), Some(units_in));
        }
        assert_eq!(wtf8([0xD800].into_iter()), [0xED, 0xA0, 0x80]);
        for bad in [
            &[0x80][..],
            &[0xC0, 0x80],
            &[0xE0, 0x80, 0x80],
            &[0xF4, 0x90, 0x80, 0x80],
            &[0xE2, 0x82],
            &[0xFF],
        ] {
            assert_eq!(units(bad), None, "{bad:02X?}");
        }
    }

    /// A name that is not UTF-8, as Linux and macOS allow: kept byte for byte.
    #[cfg(unix)]
    #[test]
    fn a_unix_name_that_is_not_utf8_round_trips() {
        use std::os::unix::ffi::OsStrExt;
        let path = Path::new(OsStr::from_bytes(b"/tmp/caf\xe9 \xff\xfe.md"));
        assert_eq!(plain(path), None);
        let escaped = escape(path);
        assert_eq!(escaped, "/tmp/caf%E9 %FF%FE.md");
        assert_eq!(unescape(&escaped).as_deref(), Some(path));
    }

    /// A name with an unpaired surrogate, as Windows allows: kept unit for unit.
    #[cfg(windows)]
    #[test]
    fn a_windows_name_with_an_unpaired_surrogate_round_trips() {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        let wide: Vec<u16> = r"C:\notes\a".encode_utf16().chain([0xD800, 0x62]).collect();
        let path = PathBuf::from(OsString::from_wide(&wide));
        assert_eq!(plain(&path), None);
        let escaped = escape(&path);
        assert_eq!(escaped, r"C:\notes\a%ED%A0%80b");
        let back = unescape(&escaped).unwrap();
        assert_eq!(back.as_os_str().encode_wide().collect::<Vec<_>>(), wide);
    }
}
