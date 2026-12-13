//! The files of the library folder that are not groups and that this crate writes whole:
//! `library.ini` ([`super::order::FILE`]) and `opened.ini` ([`super::times::OPENED_FILE`]). They
//! sit in a folder the owner chose, beside files of the owner's, so one is written only when it is
//! not there (made new, never over a file that appeared meanwhile) or when what is there is
//! recognised as one of ours. A file that is someone else's, or that cannot be read, is left as
//! it is, and the write is an error whose text an app can show (review of mdedit #53, F17).
//!
//! **Recognised as ours** is by its lines, not by a marker: every line is blank, the file's own
//! section header (`[library]`, `[opened]`), or a `key=value` line whose key is one the file's
//! writer writes. Every file these writers have ever written reads so, those written before this
//! check included, and so does an empty file, which holds nothing to lose. A file with any other
//! line, one that is not UTF-8 text, one larger than its writer's limit, or a folder or anything
//! else that is not a file, is not ours. A marker line was not chosen: the files written before
//! it have none, and would have needed this same test by their lines anyway.
//!
//! Deliberately not here: the reading of the files for what they hold ([`super::order::Order::read`]
//! and [`super::times::Times::read`] read leniently, and a file they cannot use reads as none).

use crate::{files, settings};
use std::io;
use std::path::Path;

/// One of the files: its name in the library folder, its section header, the keys its writer
/// writes, and the most bytes a file of ours can hold.
pub(super) struct Own {
    pub name: &'static str,
    pub section: &'static str,
    pub keys: &'static [&'static str],
    pub max: usize,
}

/// The text of the file `own` in the library folder `dir`, to be rewritten: `None` when there is
/// no such file, its text when it is one of ours, and an error when it is not or cannot be read.
pub(super) fn read(dir: &Path, own: &Own) -> io::Result<Option<String>> {
    let path = dir.join(own.name);
    let meta = match std::fs::metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(refused(own, &format!("could not be read ({e})"), e.kind())),
    };
    if !meta.is_file() {
        return Err(refused(own, "is not a file", io::ErrorKind::InvalidData));
    }
    // Read through the limit: the length is asked of the open file and the read stops one
    // byte past it, so a file that grows after the check above is never read whole.
    let bytes = match files::read_bounded(&path, own.max) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) if e.kind() == io::ErrorKind::FileTooLarge => {
            return Err(refused(
                own,
                "is larger than any this app writes",
                io::ErrorKind::InvalidData,
            ));
        }
        Err(e) => return Err(refused(own, &format!("could not be read ({e})"), e.kind())),
    };
    let (text, invalid) = files::decode(&bytes);
    if invalid || files::utf16_marked(&bytes) {
        return Err(refused(
            own,
            "is not UTF-8 text",
            io::ErrorKind::InvalidData,
        ));
    }
    if !is_ours(&text, own) {
        return Err(refused(
            own,
            "holds lines this app does not write",
            io::ErrorKind::InvalidData,
        ));
    }
    Ok(Some(text.into_owned()))
}

/// Whether `text` is a file `own` describes: every line blank, its section header, or a line of
/// one of its keys.
pub(super) fn is_ours(text: &str, own: &Own) -> bool {
    text.lines().all(|line| {
        let t = line.trim();
        t.is_empty()
            || t.strip_prefix('[')
                .and_then(|t| t.strip_suffix(']'))
                .is_some_and(|section| section.trim() == own.section)
            || t.split_once('=')
                .is_some_and(|(key, _)| own.keys.contains(&key.trim()))
    })
}

/// Rewrites the file `own` in the library folder `dir` with the text `make` gives for what is
/// there now ([`read`]: `None` for no file). A file that is there is replaced whole through a
/// temporary file and a rename ([`settings::write_atomic`]); one that is not is made new
/// ([`files::create_new`]), and if another writer made it meanwhile, it is read again and the
/// whole is done once more. An error, and nothing written, when the file is not ours, cannot be
/// read, or `make` gives one.
pub(super) fn update(
    dir: &Path,
    own: &Own,
    make: impl FnMut(Option<&str>) -> io::Result<String>,
) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let lock = super::LibraryLock::try_acquire(dir)?;
    update_locked(dir, own, make, &lock)
}

pub(super) fn update_locked(
    dir: &Path,
    own: &Own,
    mut make: impl FnMut(Option<&str>) -> io::Result<String>,
    _lock: &super::LibraryLock,
) -> io::Result<()> {
    let path = dir.join(own.name);
    for _ in 0..2 {
        let now = read(dir, own)?;
        let text = make(now.as_deref())?;
        if now.is_some() {
            return settings::write_atomic(&path, &text);
        }
        match files::create_new(&path, text.as_bytes()) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            done => return done,
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        format!(
            "{} in the library folder was being made by another program at the same time; try again",
            own.name
        ),
    ))
}

/// The error of a file that is left as it is, in words an app can show.
fn refused(own: &Own, why: &str, kind: io::ErrorKind) -> io::Error {
    io::Error::new(
        kind,
        format!(
            "{} in the library folder {why}, so it was left as it is; move it away to let the app make its own",
            own.name
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::super::order::{FILE, Order, Sort};
    use super::super::times::{OPENED_FILE, record_open};
    use super::*;
    use std::path::PathBuf;
    use std::time::{Duration, UNIX_EPOCH};

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mdshared-own-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn at(secs: u64) -> std::time::SystemTime {
        UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn sorted(sort: Sort) -> Order {
        let mut order = Order::default();
        order.sort = sort;
        order
    }

    #[test]
    fn a_missing_file_is_made_and_one_of_ours_is_written_again() {
        let dir = scratch("made");
        sorted(Sort::Name).write(&dir).unwrap();
        assert_eq!(Order::read(&dir).sort, Sort::Name);
        sorted(Sort::Opened).write(&dir).unwrap();
        assert_eq!(Order::read(&dir).sort, Sort::Opened);
        record_open(&dir, &dir.join("a.md"), at(10)).unwrap();
        record_open(&dir, &dir.join("b.md"), at(20)).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join(OPENED_FILE)).unwrap(),
            "[opened]\nopened=20 b.md\nopened=10 a.md\n"
        );
        // And in a library folder that is not there yet, as before.
        let new = dir.join("new");
        sorted(Sort::Name).write(&new).unwrap();
        assert_eq!(Order::read(&new).sort, Sort::Name);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_old_file_of_ours_with_no_header_or_an_empty_one_is_read_and_written_again() {
        let dir = scratch("old");
        std::fs::write(dir.join(FILE), "sort=name\r\n\r\ngroup=b.md\n").unwrap();
        assert_eq!(Order::read(&dir).sort, Sort::Name);
        sorted(Sort::Created).write(&dir).unwrap();
        assert_eq!(Order::read(&dir).sort, Sort::Created);

        std::fs::write(dir.join(OPENED_FILE), "opened=12 b.md\n").unwrap();
        record_open(&dir, &dir.join("a.md"), at(30)).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join(OPENED_FILE)).unwrap(),
            "[opened]\nopened=30 a.md\nopened=12 b.md\n"
        );
        for empty in ["", "\n\n", "[opened]\n"] {
            std::fs::write(dir.join(OPENED_FILE), empty).unwrap();
            record_open(&dir, &dir.join("a.md"), at(40)).unwrap();
            assert_eq!(
                std::fs::read_to_string(dir.join(OPENED_FILE)).unwrap(),
                "[opened]\nopened=40 a.md\n",
                "{empty:?}"
            );
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_that_is_not_ours_or_cannot_be_read_is_refused_and_left_as_it_is() {
        let dir = scratch("foreign");
        let foreign: [&[u8]; 7] = [
            b"[Settings]\ntheme=dark\n",
            b"sort=name\ncolour=red\n",
            b"[library]\nsort=name\n",
            b"my own notes about this folder\n",
            b"\xFF\xFEs\x00o\x00r\x00t\x00=\x00n\x00",
            b"opened=1 a.md\n\xC3\x28\n",
            b"\xEF\xBB\xBF\xFF\xFEx\x00",
        ];
        for bytes in foreign {
            for name in [FILE, OPENED_FILE] {
                std::fs::write(dir.join(name), bytes).unwrap();
            }
            let (order, opened) = (
                sorted(Sort::Name).write(&dir),
                record_open(&dir, &dir.join("a.md"), at(50)),
            );
            let mine = String::from_utf8_lossy(bytes);
            // `[library]\nsort=name\n` is ours for library.ini, and not for opened.ini.
            if mine.starts_with("[library]") {
                assert!(order.is_ok());
            } else {
                let e = order.expect_err(&mine);
                assert_eq!(e.kind(), io::ErrorKind::InvalidData);
                assert!(
                    e.to_string()
                        .starts_with("library.ini in the library folder ")
                );
                assert_eq!(std::fs::read(dir.join(FILE)).unwrap(), bytes, "{mine:?}");
            }
            let e = opened.expect_err(&mine);
            assert_eq!(e.kind(), io::ErrorKind::InvalidData);
            assert!(
                e.to_string()
                    .starts_with("opened.ini in the library folder ")
            );
            assert_eq!(
                std::fs::read(dir.join(OPENED_FILE)).unwrap(),
                bytes,
                "{mine:?}"
            );
        }

        // Larger than any of ours: refused, though every line is ours.
        let large = "group=x.md\n".repeat(30_000);
        std::fs::write(dir.join(FILE), &large).unwrap();
        let e = sorted(Sort::Name).write(&dir).unwrap_err();
        assert!(e.to_string().contains("larger than any"), "{e}");
        assert_eq!(std::fs::read_to_string(dir.join(FILE)).unwrap(), large);

        // A folder by that name.
        for name in [FILE, OPENED_FILE] {
            std::fs::remove_file(dir.join(name)).unwrap();
            std::fs::create_dir(dir.join(name)).unwrap();
        }
        assert!(sorted(Sort::Name).write(&dir).is_err());
        assert!(record_open(&dir, &dir.join("a.md"), at(60)).is_err());
        assert!(dir.join(FILE).is_dir() && dir.join(OPENED_FILE).is_dir());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_is_ours_only_when_every_line_is() {
        let own = Own {
            name: "x.ini",
            section: "x",
            keys: &["a", "b"],
            max: 100,
        };
        for ours in ["", "\n", "[x]\n", " [ x ] \r\n a = 1\n\nb=\n", "a=1=2\n"] {
            assert!(is_ours(ours, &own), "{ours:?}");
        }
        for not in [
            "[y]\n",
            "c=1\n",
            "a\n",
            "[x]\na=1\n; a comment\n",
            "=1\n",
            "[]\n",
        ] {
            assert!(!is_ours(not, &own), "{not:?}");
        }
    }
}
