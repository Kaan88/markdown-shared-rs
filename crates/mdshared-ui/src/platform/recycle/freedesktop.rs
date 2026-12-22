//! One file into the Trash of the owner's home, as the desktops of Linux keep it (the
//! freedesktop.org Trash specification 1.0): the file in `files`, and beside it in `info` a small
//! text that says where it came from, so that a file manager can put it back.
//!
//! Only the home's own Trash, and only by a rename: [`super::recycle_refusal`] has already refused
//! a file on another drive. The time of the deletion is not written, as the toolkit has no local
//! time; file managers then show none.

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::Path;

/// Names tried for a file whose name is taken in the Trash.
const TRIES: u32 = 100_000;

/// Moves the regular file at `path`, whose folder has no links in its name, into the Trash folder
/// `bin`, which is made when it is not there. On an error the file is where it was.
pub(super) fn send(path: &Path, bin: &Path) -> io::Result<()> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "the file has no name"))?;
    let (files, info) = (bin.join("files"), bin.join("info"));
    fs::create_dir_all(&files)?;
    fs::create_dir_all(&info)?;
    let text = format!("[Trash Info]\nPath={}\n", encoded(path));
    for n in 1..=TRIES {
        let mut own: OsString = name.to_owned();
        if n > 1 {
            own.push(format!(".{n}"));
        }
        let mut info_name = own.clone();
        info_name.push(".trashinfo");
        // Making the info file is what claims the name, against other programs too.
        let info_path = info.join(info_name);
        let mut file = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&info_path)
        {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        let written = file.write_all(text.as_bytes());
        drop(file);
        let moved = written.and_then(|()| move_new(path, &files.join(own)));
        match moved {
            Ok(()) => return Ok(()),
            Err(e) => {
                let _ = fs::remove_file(&info_path);
                if e.kind() != ErrorKind::AlreadyExists {
                    return Err(e);
                }
            }
        }
    }
    Err(io::Error::other(
        "the Trash has too many files of this name",
    ))
}

/// Renames `from` to `to`, which must not be there. A rename alone would write over a file there,
/// so an empty one takes the place first.
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    drop(OpenOptions::new().write(true).create_new(true).open(to)?);
    fs::rename(from, to).inspect_err(|_| {
        let _ = fs::remove_file(to);
    })
}

/// The path as the info file has it: every byte but `/` and the characters a web address leaves
/// alone as `%XX`.
fn encoded(path: &Path) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for &b in path.as_os_str().as_encoded_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Folder(PathBuf);

    impl Folder {
        fn new(tag: &str) -> Folder {
            let dir =
                std::env::temp_dir().join(format!("mdshared-trash-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Folder(dir)
        }
        fn file(&self, name: &str, text: &str) -> PathBuf {
            let p = self.0.join(name);
            fs::write(&p, text).unwrap();
            p
        }
        /// The names in a folder of the bin, sorted.
        fn names(&self, of: &str) -> Vec<String> {
            let mut v: Vec<String> = fs::read_dir(self.0.join("bin").join(of))
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            v.sort();
            v
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_file_goes_to_the_bin_with_the_place_it_came_from() {
        let f = Folder::new("one");
        let (path, bin) = (f.file("a b.md", "text"), f.0.join("bin"));
        send(&path, &bin).unwrap();
        assert!(!path.exists());
        assert_eq!(
            fs::read_to_string(bin.join("files/a b.md")).unwrap(),
            "text"
        );
        assert_eq!(
            fs::read_to_string(bin.join("info/a b.md.trashinfo")).unwrap(),
            format!("[Trash Info]\nPath={}\n", encoded(&path))
        );
    }

    #[test]
    fn files_of_one_name_are_all_kept() {
        let f = Folder::new("many");
        let bin = f.0.join("bin");
        for n in 0..3 {
            send(&f.file("a.md", &n.to_string()), &bin).unwrap();
        }
        // A file in the bin that has no info file is not written over either.
        fs::write(bin.join("files/a.md.4"), "other").unwrap();
        send(&f.file("a.md", "3"), &bin).unwrap();
        assert_eq!(
            f.names("files"),
            ["a.md", "a.md.2", "a.md.3", "a.md.4", "a.md.5"]
        );
        assert_eq!(
            f.names("info"),
            [
                "a.md.2.trashinfo",
                "a.md.3.trashinfo",
                "a.md.5.trashinfo",
                "a.md.trashinfo"
            ]
        );
        let read = |n: &str| fs::read_to_string(bin.join("files").join(n)).unwrap();
        assert_eq!(
            (read("a.md"), read("a.md.4"), read("a.md.5")),
            ("0".into(), "other".into(), "3".into())
        );
    }

    #[test]
    fn a_move_that_fails_leaves_nothing_in_the_bin() {
        let f = Folder::new("gone");
        let bin = f.0.join("bin");
        assert!(send(&f.0.join("never.md"), &bin).is_err());
        assert!(f.names("files").is_empty() && f.names("info").is_empty());
        // The bin cannot be made: the file stays.
        let (path, not_a_folder) = (f.file("a.md", "x"), f.file("flat", ""));
        assert!(send(&path, &not_a_folder).is_err());
        assert!(path.exists());
    }

    #[test]
    fn the_path_is_written_as_the_specification_asks() {
        assert_eq!(encoded(Path::new("/a-b/c_d.~1")), "/a-b/c_d.~1");
        assert_eq!(encoded(Path::new("/a b/%/ş\n")), "/a%20b/%25/%C5%9F%0A");
    }

    #[cfg(unix)]
    #[test]
    fn a_name_that_is_no_text_goes_byte_for_byte() {
        use std::os::unix::ffi::OsStrExt;
        let raw = Path::new(std::ffi::OsStr::from_bytes(b"/a\xff"));
        assert_eq!(encoded(raw), "/a%FF");
    }
}
