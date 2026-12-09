//! One running instance per user, with hand-over, on macOS and Linux, through a lock file and a
//! Unix domain socket in a private folder: no TCP port. Unix only; Windows has
//! [`crate::single_mutex`] for the same job.
//!
//! [`crate::single`] does this through a loopback TCP port. An application that should not open
//! a listening port at all (a control panel in the tray, mdmix) uses this module instead. The
//! first launch takes an advisory lock on `<app id>.lock` in a folder that only this user can
//! enter ([`runtime_dir`]) and listens on the socket `<app id>.sock` beside it. A later launch
//! finds the lock taken, connects to the socket, sends its arguments, and waits for the answer.
//!
//! ```no_run
//! use mdshared_app::single_local::{self, Instance, SEND_TIMEOUT};
//! let args: Vec<_> = std::env::args_os().skip(1).collect();
//! match single_local::acquire("mdmix-g6-gui") {
//!     Ok(Instance::First(mut guard)) => {
//!         // let proxy = event_loop.create_proxy();
//!         let handovers = guard.listen(move || { /* proxy.send_event(UserEvent::Handover) */ });
//!         // In the loop, when woken: for args in handovers.try_iter() { show, focus, open(args) }
//!         // Keep `guard` for as long as the application runs.
//!     }
//!     Ok(Instance::Running(first)) => {
//!         if first.send(&args, SEND_TIMEOUT) {
//!             return; // the caller's choice: the first instance has the arguments
//!         }
//!         // Not handed over: see "When nothing is handed over".
//!     }
//!     Err(_) => { /* no private folder, no lock: run anyway, as if first */ }
//! }
//! ```
//!
//! What the caller owns: the decision to exit when [`Running::send`] answers true; the
//! [`Guard`], kept for the life of the application; and what a hand-over means. The first
//! instance gets each hand-over as the arguments of one launch through the channel
//! [`Guard::listen`] gives, and the `wake` closure is called after each (an event loop proxy's
//! `send_event`), as `job` and `watch` wake. **Bringing the window to the front is the
//! application's job**, through winit: on the wake it shows the window if it was hidden to the
//! tray, unminimises it and calls `Window::focus_window`. Nothing here knows of a window. (The
//! system may refuse focus to a process the user did not just click; that is the window
//! system's rule, not this module's.)
//!
//! # The folder, the lock and the socket
//!
//! [`runtime_dir`] is `$XDG_RUNTIME_DIR/mdshared-single` on Linux when that variable names a
//! folder of this user's that no one else may enter, else `/tmp/mdshared-single-<uid>`; on macOS
//! `~/Library/Caches/mdshared-single` (when `~/Library` is there and the longest socket path
//! fits; `~/Library/Caches` is made when missing), else `$TMPDIR/mdshared-single` when the
//! path fits there, else `NotFound`. macOS deletes files in
//! `$TMPDIR` unused for three days and systemd-tmpfiles ages `/tmp`, so a [`Guard`] renews its
//! lock's times and its socket's change time every hour, and a drop removes the socket only if
//! it is still the file the guard bound. The folder is made with mode 0700, and used only when
//! it is a real folder (not a link), owned by this user, with no permission for group or others. A
//! folder of that name that someone else made first is refused, not used: that launch gets an
//! error and the application decides (it can run as if first).
//!
//! The lock is `File::try_lock` (an advisory `flock`) on `<app id>.lock`. It elects the first
//! instance and goes away with the process however it ended, so a crashed first instance never
//! blocks a launch. The lock file itself stays, empty.
//!
//! The socket is bound by the lock holder only, after it took the lock. A socket file left by a
//! first instance that crashed is removed by the next lock holder before it binds, and by no one
//! else. A [`Guard`] that is dropped removes its socket file, then lets go of the lock.
//!
//! # The hand-over
//!
//! One connection carries one launch's arguments: `MDSL`, a version byte, the length of the rest
//! (at most [`MAX_BYTES`]), the application id, and the arguments, each with its length, as the
//! bytes of an `OsString` (exactly: a Unix argument need not be UTF-8). The first instance
//! answers one byte: taken, or refused. It refuses a message that is not of this form, that
//! claims more than [`MAX_BYTES`], that names another application's id, or that arrives while
//! [`MAX_QUEUED`] hand-overs wait unread. A sender whose whole message has not come within
//! [`READ_TIMEOUT`] is dropped, however it trickles; the listener serves one connection at a
//! time on its thread, so a stalled sender delays the next by at most that.
//!
//! [`Running::send`] connects (trying again for as long as its time limit allows: the first
//! instance may have its lock and no socket yet, for a moment after it started), writes, and
//! waits for the answer, all within its time limit. True only when the first instance took the
//! arguments.
//!
//! # When nothing is handed over
//!
//! [`Running::send`] answers false when the arguments are too many bytes, when no one answers
//! in time (a first instance that is hung, still starting, or that never called
//! [`Guard::listen`]), and when the first instance refused. The application decides. It may call
//! [`acquire`] again, which gives [`Instance::First`] when the first instance has ended since;
//! otherwise it tells the user that the application runs but could not be reached, or runs as a
//! second instance. A false after the time limit does not mean the arguments were not taken: a
//! first instance that answers late may still open them, so send once.
//!
//! # Deliberately not here
//!
//! - Windows: [`crate::single_mutex`] and `mdshared_ui::handover`.
//! - Bringing a window forward: the application's, through winit (above).
//! - Authentication beyond the folder: any process of this user can send a hand-over (as any
//!   process of the user can start the application with those arguments), so they are treated
//!   as a command line is, as input from the user. Other users cannot enter the folder.
//! - One instance per machine, or across users: the folder is per user.
//! - A sandboxed macOS application, whose `$HOME` and `$TMPDIR` are inside its container: two
//!   copies with different containers do not see each other.
//! - A connection that hangs in `connect` itself: a Linux socket whose queue is full (a first
//!   instance that accepts nothing while a hundred launches wait) blocks the next `connect`
//!   until a place is free. std has no time limit for that call. Dropping a [`Guard`] does
//!   not wait for it: its own wake-up connection is given [`WAKE_WAIT`].
//! - A listener's thread that cannot be woken: when the socket's file was taken from the folder
//!   while the guard ran, the drop's wake-up reaches no one (or another instance), and the
//!   listener's thread waits in `accept` until the process ends.
//!
//! Verified: the tests (`single_local/tests.rs`), run on macOS: two instances in one test process
//! in a folder of the test's own (lock contention, a hand-over delivered with arguments that are
//! not UTF-8, garbage, an oversized claim, another application's id, a full queue, a stale
//! socket replaced, a stalled sender, a first instance that never listens, a dropped guard).
//! Compiled for Linux, not run there. Not verified: two separate processes, and a real winit
//! window brought forward by a launch from the Dock, Finder, a desktop file or a terminal.

use std::ffi::OsString;
use std::fs::{DirBuilder, File, FileTimes, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError, sync_channel};
use std::time::{Duration, Instant, SystemTime};

mod wire;

/// The most bytes one hand-over carries after its header: 1 MiB. [`Running::send`] refuses more
/// without connecting, and the listener refuses a message that claims more before reading it.
pub const MAX_BYTES: usize = 1 << 20;

/// At most this many hand-overs wait in the channel [`Guard::listen`] gives; while it is full,
/// a hand-over is refused and its sender told so.
pub const MAX_QUEUED: usize = 64;

/// A time limit for [`Running::send`] that suits a launch: two seconds.
pub const SEND_TIMEOUT: Duration = Duration::from_secs(2);

/// How long the listener waits for one sender's message before it drops the connection.
pub const READ_TIMEOUT: Duration = Duration::from_secs(2);

/// The longest application id, in bytes. A socket's path is at most 103 bytes on macOS and 107 on
/// Linux (with the final NUL, 104 and 108), and the folder takes about 65 of them under macOS's
/// `$TMPDIR` (about 39 plus the user's name under `~/Library/Caches`).
pub const MAX_APP_ID: usize = 32;

/// How long [`Running::send`] waits between tries to connect.
const RETRY: Duration = Duration::from_millis(10);

/// How long dropping a listening [`Guard`] waits for its connection that wakes the listener.
/// Past that (a Linux socket whose queue is full blocks `connect`), the drop goes on and the
/// listener's thread ends when that connection gets through.
pub const WAKE_WAIT: Duration = Duration::from_millis(200);

/// How often a [`Guard`] renews the times of its lock and socket files, so a cleaner of old
/// files in a temporary folder (systemd-tmpfiles on `/tmp`, macOS's on `$TMPDIR`) never takes
/// them while the first instance runs: once an hour.
const REFRESH: Duration = Duration::from_secs(60 * 60);

/// What a launch is.
#[derive(Debug)]
pub enum Instance {
    /// This is the first instance. Keep the guard for as long as the application runs: dropping
    /// it lets the next launch be the first.
    First(Guard),
    /// Another instance of this application already runs for this user.
    Running(Running),
}

/// What the first instance keeps: the lock, and the socket until [`Guard::listen`] takes it.
#[derive(Debug)]
pub struct Guard {
    /// Held for the life of the guard; its `flock` is the election.
    _lock: File,
    /// Dropped with the guard, which ends the thread that renews the files' times.
    _keeper: Option<SyncSender<()>>,
    /// The socket file's device and inode, so a drop removes only the file it bound.
    bound: Option<(u64, u64)>,
    listener: Option<UnixListener>,
    socket: PathBuf,
    app_id: String,
    stop: Arc<AtomicBool>,
    read_timeout: Duration,
}

/// A launch that found the first instance there.
#[derive(Clone, Debug)]
pub struct Running {
    socket: PathBuf,
    app_id: String,
}

/// The private folder this user's instances meet in, made when it is missing (see "The folder,
/// the lock and the socket"). An error of kind `PermissionDenied` when the folder there is not
/// private (not a folder, a link, another user's, open to others); `NotFound` when no base
/// folder can be told.
pub fn runtime_dir() -> io::Result<PathBuf> {
    let uid = crate::user_id::effective();
    let base = runtime_base(
        |name| std::env::var_os(name),
        |p| private(p, uid).is_ok(),
        |p| p.is_dir(),
        uid,
    )
    .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no folder for the socket"))?;
    // The choice went by `~/Library`, so a `~/Library/Caches` not made yet is made here (as any
    // application would): a launch before it existed and one after meet in the same folder.
    // Mode 0700, as macOS makes it.
    if let Some(caches) = base
        .parent()
        .filter(|p| cfg!(target_os = "macos") && p.ends_with("Library/Caches"))
    {
        match DirBuilder::new().mode(0o700).create(caches) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
    }
    make_private(&base, uid)?;
    Ok(base)
}

/// The longest socket path macOS takes, in bytes (its `sun_path` is 104, with the final NUL).
const MACOS_SOCKET_PATH: usize = 103;

/// [`runtime_dir`]'s choice, with the variables `var` gives, `private` saying whether a base
/// folder is this user's alone, and `is_dir` whether a folder (`~/Library`) is there. Pure
/// apart from what those look at. The choice is made before any lock is taken, from things
/// that stay as they are between launches, so every launch of a user meets in the same folder.
fn runtime_base(
    var: impl Fn(&str) -> Option<OsString>,
    private: impl Fn(&Path) -> bool,
    is_dir: impl Fn(&Path) -> bool,
    uid: u32,
) -> Option<PathBuf> {
    let env = |name: &str| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
    if cfg!(target_os = "macos") {
        // `~/Library/Caches` first: the system deletes files in `$TMPDIR` that were not used
        // for three days, which would take a long-running first instance's lock. `$TMPDIR`
        // when there is no `~/Library` (not a real user's home), or when the longest socket
        // path would not fit; nothing when it would not fit there either.
        let fits = |dir: &Path| {
            dir.as_os_str().len() + 1 + MAX_APP_ID + ".sock".len() <= MACOS_SOCKET_PATH
        };
        let caches = env("HOME")
            .filter(|h| is_dir(&h.join("Library")))
            .map(|h| h.join("Library/Caches/mdshared-single"))
            .filter(|d| fits(d));
        caches.or_else(|| {
            env("TMPDIR")
                .filter(|t| private(t))
                .map(|t| t.join("mdshared-single"))
                .filter(|d| fits(d))
        })
    } else {
        match env("XDG_RUNTIME_DIR").filter(|r| private(r)) {
            Some(run) => Some(run.join("mdshared-single")),
            None => Some(PathBuf::from(format!("/tmp/mdshared-single-{uid}"))),
        }
    }
}

/// Whether `path` is a real folder (not a link), owned by `uid`, that group and others cannot
/// enter, read or write.
fn private(path: &Path, uid: u32) -> io::Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.is_dir() && meta.uid() == uid && meta.mode() & 0o077 == 0 {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the folder is not this user's alone",
        ))
    }
}

/// Makes `path` with mode 0700 when it is missing (its parent must exist), then checks it is
/// [`private`].
fn make_private(path: &Path, uid: u32) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(path) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    private(path, uid)
}

/// Whether `app_id` can name the lock and the socket: 1 to [`MAX_APP_ID`] ASCII letters,
/// digits, `.`, `-` and `_`, not starting with `.` or `-`.
fn valid_app_id(app_id: &str) -> io::Result<()> {
    let ok = (1..=MAX_APP_ID).contains(&app_id.len())
        && !app_id.starts_with(['.', '-'])
        && app_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    if ok {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the application id is empty, too long or holds other characters than letters, digits, '.', '-' and '_'",
        ))
    }
}

/// [`acquire_in`] the [`runtime_dir`].
pub fn acquire(app_id: &str) -> io::Result<Instance> {
    valid_app_id(app_id)?;
    acquire_in(&runtime_dir()?, app_id)
}

/// Takes the lock of `app_id` in `dir`, or finds it taken. `dir` is made with mode 0700 when it
/// is missing (its parent must exist) and must be private: a real folder of this user's that
/// group and others cannot enter (else `PermissionDenied`). Tests pass a folder of their own.
///
/// [`Instance::First`] with the socket bound (a stale socket file removed first), or
/// [`Instance::Running`]. An error for an `app_id` that is empty, longer than [`MAX_APP_ID`]
/// or holds other characters than ASCII letters, digits, `.`, `-` and `_` (`InvalidInput`); for
/// a folder where no lock can be taken (a file system without `flock`); and for a socket path
/// too long for the system. Each is the application's to decide; none panics.
pub fn acquire_in(dir: &Path, app_id: &str) -> io::Result<Instance> {
    valid_app_id(app_id)?;
    make_private(dir, crate::user_id::effective())?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(dir.join(format!("{app_id}.lock")))?;
    let socket = dir.join(format!("{app_id}.sock"));
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => {
            return Ok(Instance::Running(Running {
                socket,
                app_id: app_id.to_owned(),
            }));
        }
        Err(TryLockError::Error(e)) => return Err(e),
    }
    // Only the lock holder gets here: whatever is at the socket's name is a crashed first
    // instance's, or nothing.
    match std::fs::remove_file(&socket) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let listener = UnixListener::bind(&socket)?;
    let bound = std::fs::symlink_metadata(&socket)
        .ok()
        .map(|m| (m.dev(), m.ino()));
    let keeper = keep_fresh(dir.join(format!("{app_id}.lock")), socket.clone());
    Ok(Instance::First(Guard {
        _lock: lock,
        _keeper: keeper,
        bound,
        listener: Some(listener),
        socket,
        app_id: app_id.to_owned(),
        stop: Arc::new(AtomicBool::new(false)),
        read_timeout: READ_TIMEOUT,
    }))
}

/// Starts the thread that renews the times of the lock and the socket every [`REFRESH`], until
/// the sender it gives is dropped. `None` when the thread cannot be made: the files then age as
/// any others do. It opens the lock by its name each time and never shares the guard's file:
/// `flock` belongs to that open file, so a copy of it here would hold the lock after the guard
/// dropped it.
fn keep_fresh(lock: PathBuf, socket: PathBuf) -> Option<SyncSender<()>> {
    let (tx, rx) = sync_channel::<()>(0);
    std::thread::Builder::new()
        .name("mdshared-single-keep".into())
        .spawn(move || {
            while let Err(mpsc::RecvTimeoutError::Timeout) = rx.recv_timeout(REFRESH) {
                let now = SystemTime::now();
                if let Ok(file) = OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_NOFOLLOW)
                    .open(&lock)
                {
                    let _ = file.set_times(FileTimes::new().set_accessed(now).set_modified(now));
                }
                // A socket cannot be opened to set its times; setting its mode again renews its
                // change time, which the cleaners also look at.
                if let Ok(meta) = std::fs::symlink_metadata(&socket) {
                    let _ = std::fs::set_permissions(&socket, meta.permissions());
                }
            }
        })
        .ok()?;
    Some(tx)
}

impl Guard {
    /// Starts the listener on a thread of its own and gives the channel each hand-over arrives
    /// on: the arguments of one launch, as [`Running::send`] was given them, oldest first.
    /// `wake` is called on that thread after each one is queued; it must be cheap, must not
    /// block and must not panic (an event loop proxy's `send_event` is right). The thread waits
    /// in `accept` while nothing comes, so an idle application does no work; it ends when the
    /// guard is dropped, or after the receiver is dropped and one more hand-over came.
    ///
    /// Called once; a second call gives an error of kind `AlreadyExists`. An error too when the
    /// thread cannot be made (the socket is then closed, and later launches are not answered).
    pub fn listen(
        &mut self,
        wake: impl Fn() + Send + 'static,
    ) -> io::Result<Receiver<Vec<OsString>>> {
        let listener = self.listener.take().ok_or_else(|| {
            io::Error::new(io::ErrorKind::AlreadyExists, "the guard already listens")
        })?;
        let (tx, rx) = sync_channel(MAX_QUEUED);
        let (app_id, stop, timeout) = (self.app_id.clone(), self.stop.clone(), self.read_timeout);
        std::thread::Builder::new()
            .name("mdshared-single-local".into())
            .spawn(move || serve(&listener, &app_id, &stop, timeout, &tx, &wake))?;
        Ok(rx)
    }

    #[cfg(test)]
    fn with_read_timeout(mut self, timeout: Duration) -> Guard {
        self.read_timeout = timeout;
        self
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if self.listener.is_none() {
            // Wake the listener's `accept`, so its thread sees `stop` and ends. On a thread, and
            // waited for at most `WAKE_WAIT`: a full queue blocks `connect` on Linux.
            let (done, waited) = sync_channel(1);
            let socket = self.socket.clone();
            let woke = std::thread::Builder::new()
                .name("mdshared-single-wake".into())
                .spawn(move || {
                    let _ = UnixStream::connect(&socket);
                    let _ = done.send(());
                });
            if woke.is_ok() {
                let _ = waited.recv_timeout(WAKE_WAIT);
            }
        }
        // Only the file this guard bound: if a cleaner took it and a later launch bound its own,
        // that one is not this guard's to remove.
        let same = std::fs::symlink_metadata(&self.socket)
            .ok()
            .map(|m| (m.dev(), m.ino()));
        if same.is_some() && same == self.bound {
            let _ = std::fs::remove_file(&self.socket);
        }
        // The lock goes with `_lock`, after the socket's file is gone.
    }
}

/// What one connection came to.
#[derive(Debug, PartialEq, Eq)]
enum Served {
    Taken,
    Refused,
    /// The receiver is gone: the listener ends.
    Gone,
}

fn serve(
    listener: &UnixListener,
    app_id: &str,
    stop: &AtomicBool,
    timeout: Duration,
    tx: &SyncSender<Vec<OsString>>,
    wake: &dyn Fn(),
) {
    for stream in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let Ok(stream) = stream else {
            // Out of file descriptors and the like: try again a moment later, not in a spin.
            std::thread::sleep(RETRY);
            continue;
        };
        match serve_one(stream, app_id, timeout, tx) {
            Served::Taken => wake(),
            Served::Refused => {}
            Served::Gone => return,
        }
    }
}

fn serve_one(
    mut stream: UnixStream,
    app_id: &str,
    timeout: Duration,
    tx: &SyncSender<Vec<OsString>>,
) -> Served {
    // macOS refuses (EINVAL) to set a limit on a socket whose sender has closed both ways; its
    // reads then end at once, so the message it left is still read.
    let deadline = Instant::now() + timeout;
    let _ = stream.set_write_timeout(Some(timeout));
    let answer = |mut stream: UnixStream, served: Served| {
        let byte = if served == Served::Taken {
            wire::TAKEN
        } else {
            wire::REFUSED
        };
        let _ = stream.write_all(&[byte]);
        served
    };
    let mut header = [0; wire::HEADER];
    if read_by(&mut stream, &mut header, deadline).is_err() {
        return Served::Refused;
    }
    let Some(len) = wire::body_len(&header) else {
        return answer(stream, Served::Refused);
    };
    let mut body = vec![0; len];
    if read_by(&mut stream, &mut body, deadline).is_err() {
        return Served::Refused;
    }
    let Some(args) = wire::decode(&body, app_id) else {
        return answer(stream, Served::Refused);
    };
    match tx.try_send(args) {
        Ok(()) => answer(stream, Served::Taken),
        Err(TrySendError::Full(_)) => answer(stream, Served::Refused),
        Err(TrySendError::Disconnected(_)) => {
            answer(stream, Served::Refused);
            Served::Gone
        }
    }
}

/// Fills `buf` from `stream` by `deadline`, however the bytes trickle in: the socket's own limit
/// counts for one `read` only, so it is set again to the time left before each.
fn read_by(stream: &mut UnixStream, buf: &mut [u8], deadline: Instant) -> io::Result<()> {
    let mut filled = 0;
    while filled < buf.len() {
        let left = time_left(deadline)?;
        // macOS refuses (EINVAL) a limit on a socket whose sender closed both ways; its reads
        // then end at once, so there is nothing to wait for.
        let _ = stream.set_read_timeout(Some(left));
        match stream.read(&mut buf[filled..]) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Writes all of `bytes` to `stream` by `deadline`, as [`read_by`] reads.
fn write_by(stream: &mut UnixStream, bytes: &[u8], deadline: Instant) -> io::Result<()> {
    let mut written = 0;
    while written < bytes.len() {
        stream.set_write_timeout(Some(time_left(deadline)?))?;
        match stream.write(&bytes[written..]) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => written += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// The time until `deadline`, or `TimedOut` when none is left.
fn time_left(deadline: Instant) -> io::Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or_else(|| io::ErrorKind::TimedOut.into())
}

impl Running {
    /// Hands `args` to the first instance and waits for its answer, all within `timeout`:
    /// connecting is tried until it has passed, and writing and the answer take the time then
    /// left. True only when it took them. False at once for arguments of more than [`MAX_BYTES`] and
    /// a zero `timeout`; false when no one answered in time or the first instance refused. See
    /// "When nothing is handed over" for what the caller does then.
    pub fn send(&self, args: &[OsString], timeout: Duration) -> bool {
        let Some(message) = wire::encode(&self.app_id, args) else {
            return false;
        };
        let deadline = Instant::now() + timeout;
        let mut stream = loop {
            match UnixStream::connect(&self.socket) {
                Ok(stream) => break stream,
                Err(_) if Instant::now() + RETRY < deadline => std::thread::sleep(RETRY),
                Err(_) => return false,
            }
        };
        // A read limit is set before anything is written: macOS refuses to set one (EINVAL) on
        // a socket whose other end has already answered and closed, and `read_by` then goes on
        // with this one.
        let Ok(left) = time_left(deadline) else {
            return false;
        };
        if stream.set_read_timeout(Some(left)).is_err()
            || write_by(&mut stream, &message, deadline).is_err()
        {
            return false;
        }
        let mut answer = [0];
        read_by(&mut stream, &mut answer, deadline).is_ok() && answer[0] == wire::TAKEN
    }
}

#[cfg(test)]
mod tests;
