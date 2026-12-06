//! A standalone Windows probe for replacing a running executable without first renaming it.
//! Build with rustc and run it with a writable directory on the filesystem to test.

use std::ffi::c_void;
use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::mem::{offset_of, size_of};
use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::ptr;
use std::sync::mpsc;
use std::time::Duration;

const DELETE: u32 = 0x0001_0000;
const FILE_RENAME_INFO_EX: i32 = 22;
const FILE_RENAME_FLAG_REPLACE_IF_EXISTS: u32 = 0x1;
const FILE_RENAME_FLAG_POSIX_SEMANTICS: u32 = 0x2;

#[repr(C)]
struct RenameInfo {
    flags: u32,
    root_directory: *mut c_void,
    file_name_length: u32,
    file_name: [u16; 1],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetFileInformationByHandle(
        file: *mut c_void,
        class: i32,
        information: *const c_void,
        information_size: u32,
    ) -> i32;

    fn ReplaceFileW(
        replaced: *const u16,
        replacement: *const u16,
        backup: *const u16,
        flags: u32,
        exclude: *mut c_void,
        reserved: *mut c_void,
    ) -> i32;
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

fn rename_posix(app: &Path, stage: &Path, _: Option<&Path>) -> io::Result<()> {
    let source = OpenOptions::new().access_mode(DELETE).open(stage)?;
    let destination = wide(app);
    let name_offset = offset_of!(RenameInfo, file_name);
    let length = name_offset + destination.len() * size_of::<u16>();
    let mut buffer = vec![0usize; length.div_ceil(size_of::<usize>())];
    let info = buffer.as_mut_ptr().cast::<RenameInfo>();

    // SAFETY: The aligned, zeroed buffer has room for the header and the entire wide name.
    // The staged file's handle and the buffer stay live for the synchronous call.
    let renamed = unsafe {
        (*info).flags = FILE_RENAME_FLAG_REPLACE_IF_EXISTS | FILE_RENAME_FLAG_POSIX_SEMANTICS;
        (*info).file_name_length = ((destination.len() - 1) * size_of::<u16>()) as u32;
        ptr::copy_nonoverlapping(
            destination.as_ptr(),
            info.cast::<u8>().add(name_offset).cast(),
            destination.len(),
        );
        SetFileInformationByHandle(
            source.as_raw_handle(),
            FILE_RENAME_INFO_EX,
            info.cast(),
            length as u32,
        )
    };
    if renamed == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn replace_file(app: &Path, stage: &Path, backup: Option<&Path>) -> io::Result<()> {
    let app = wide(app);
    let stage = wide(stage);
    let backup = backup.map(wide);
    // SAFETY: Both paths are NUL-terminated UTF-16 arrays. The backup is another live array
    // or null, and both reserved parameters are null.
    let replaced = unsafe {
        ReplaceFileW(
            app.as_ptr(),
            stage.as_ptr(),
            backup.as_ref().map_or(ptr::null(), |path| path.as_ptr()),
            0,
            ptr::null_mut(),
            ptr::null_mut(),
        )
    };
    if replaced == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

struct ProbeDirectory(PathBuf);

impl Drop for ProbeDirectory {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.0);
    }
}

struct RunningImage(Child);

impl RunningImage {
    fn start(app: &Path) -> Self {
        let mut image = Self(
            Command::new(app)
                .arg("--hold-image")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let stdout = image.0.stdout.take().unwrap();
        let (send, recv) = mpsc::channel();
        std::thread::spawn(move || {
            let mut ready = String::new();
            BufReader::new(stdout).read_line(&mut ready).unwrap();
            _ = send.send(ready);
        });
        assert_eq!(
            recv.recv_timeout(Duration::from_secs(10)).unwrap().trim(),
            "ready"
        );
        assert!(image.0.try_wait().unwrap().is_none());
        image
    }

    fn exit(&mut self) {
        drop(self.0.stdin.take());
        assert!(self.0.wait().unwrap().success());
    }
}

impl Drop for RunningImage {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

fn file_version(path: &Path, original: &[u8], replacement: &[u8]) -> &'static str {
    match fs::read(path) {
        Ok(bytes) if bytes == original => "original",
        Ok(bytes) if bytes == replacement => "replacement",
        Ok(_) => "unexpected bytes",
        Err(e) if e.kind() == io::ErrorKind::NotFound => "absent",
        Err(e) => panic!("cannot read {}: {e}", path.display()),
    }
}

#[derive(Clone, Copy)]
enum Backup {
    None,
    HardLink,
    ReplaceFile,
}

fn probe(
    root: &Path,
    name: &str,
    backup: Backup,
    replace: fn(&Path, &Path, Option<&Path>) -> io::Result<()>,
) {
    let dir = root.join(name);
    fs::create_dir(&dir).unwrap();
    let app = dir.join("app.exe");
    let stage = dir.join("app.exe.new");
    let old = dir.join("app.exe.old");
    let original = fs::read(std::env::current_exe().unwrap()).unwrap();
    // A PE overlay distinguishes the two files while leaving both executable.
    let mut replacement = original.clone();
    replacement.push(0xA5);
    fs::write(&app, &original).unwrap();
    fs::write(&stage, &replacement).unwrap();
    let mut image = RunningImage::start(&app);
    let _target_guard = if matches!(backup, Backup::HardLink) {
        let guard = OpenOptions::new().access_mode(DELETE).open(&app).unwrap();
        fs::hard_link(&app, &old).unwrap();
        // A crash before the rename would leave both names. Cleanup must be able to remove
        // the extra name while the original image is still running.
        fs::remove_file(&old).unwrap();
        fs::hard_link(&app, &old).unwrap();
        Some(guard)
    } else {
        None
    };
    let backup_arg = matches!(backup, Backup::ReplaceFile).then_some(old.as_path());
    let version = |path: &Path| file_version(path, &original, &replacement);

    let running = replace(&app, &stage, backup_arg);
    assert!(
        image.0.try_wait().unwrap().is_none(),
        "the original child must still be running"
    );
    println!(
        "{name}, running: {running:?}; exe={}, new={}, old={}",
        version(&app),
        version(&stage),
        version(&old)
    );
    if running.is_ok() {
        assert_eq!(version(&app), "replacement");
        RunningImage::start(&app).exit();
        if matches!(backup, Backup::HardLink | Backup::ReplaceFile) {
            assert_eq!(version(&old), "original");
            assert!(fs::remove_file(&old).is_err());
        }
    } else {
        assert_eq!(version(&app), "original");
        assert_eq!(version(&stage), "replacement");
    }
    image.exit();

    if running.is_err() {
        let stopped = replace(&app, &stage, backup_arg);
        println!(
            "{name}, after exit: {stopped:?}; exe={}, new={}, old={}",
            version(&app),
            version(&stage),
            version(&old)
        );
        stopped.expect("same API and paths must work after the child exits");
        assert_eq!(version(&app), "replacement");
        RunningImage::start(&app).exit();
    }
}

fn main() {
    let arg = std::env::args_os()
        .nth(1)
        .expect("pass a writable test directory");
    if arg == "--hold-image" {
        println!("ready");
        io::stdout().flush().unwrap();
        io::copy(&mut io::stdin().lock(), &mut io::sink()).unwrap();
        return;
    }

    // Keep a drive-qualified path for SetFileInformationByHandle's name buffer.
    let root = std::path::absolute(arg)
        .unwrap()
        .join(format!("running-exe-probe-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let root = ProbeDirectory(root);
    probe(&root.0, "posix", Backup::None, rename_posix);
    probe(&root.0, "posix-hard-link", Backup::HardLink, rename_posix);
    probe(&root.0, "replacefile", Backup::None, replace_file);
    probe(
        &root.0,
        "replacefile-backup",
        Backup::ReplaceFile,
        replace_file,
    );
}
