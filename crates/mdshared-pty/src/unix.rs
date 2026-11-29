//! `openpty`: a master and a slave end, and a child process whose terminal is the slave.
//!
//! The child is started by the standard library, which forks and executes safely from a
//! program with threads; the one step done between the two is making the slave the child's
//! controlling terminal. Three threads per terminal, as on Windows: read, write, wait.
//!
//! The reading thread waits in `poll` on the master and on a pipe of its own, the nudge. The
//! nudge is written when the program has ended and when the handle is dropped, so the reader
//! never sits in `read` while there is something to decide. Its read end lives as long as any
//! of its write ends, so a nudge never goes to a pipe without a reader (no `SIGPIPE`).
//!
//! After the program's end the reader reads on, and calls the output ended once the master has
//! been quiet for [`QUIET_AFTER_EXIT_MS`], or after [`ENDING_LIMIT`] of reading at the latest.
//! So output still in the system's buffer, or held back at [`crate::HIGH_WATER`] when the end
//! came, is not cut off (time held there does not count), and a background child that keeps
//! the slave open, however much it writes, does not keep [`crate::Pty::exit`] from answering.
//! What such a child writes after that is read and thrown away, so it never blocks on a full
//! terminal; it is not shown.
//!
//! After a drop the reader stops at once and lets its copy of the master go; with the handle's
//! own copy gone too, the master closes and the slave hangs up, also for a program that ignores
//! `SIGHUP`.
//!
//! The terminal's two ends and the nudge are close-on-exec, so no child started on another
//! thread inherits them. On Linux they are made so (`posix_openpt`, `pipe2`); elsewhere the
//! flag is set one call after they are made, and a child started on another thread in that
//! moment can still inherit them.
//!
//! Deliberately not here: a writing thread blocked in a write to a program that never reads
//! its input keeps its copy of the master until the program ends.
//!
//! From Windows this side is only type-checked; its tests (`on_unix` in `tests.rs`) are meant
//! for CI's Linux and macOS runners (`docs/features/t2-pty.md`).

use crate::{Command, Exit, Shared};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::Stdio;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

/// How long, in milliseconds, the master must be quiet after the program's end before the
/// output is called ended.
const QUIET_AFTER_EXIT_MS: libc::c_int = 50;

/// How long the reader reads on after the program's end before it calls the output ended
/// even though the master is not quiet (a background child that keeps writing). Time spent
/// held at [`crate::HIGH_WATER`] does not count.
const ENDING_LIMIT: Duration = Duration::from_secs(1);

/// The reading thread's nudge: a pipe whose two ends live together, so a write always has a
/// reader.
struct Nudge {
    read: OwnedFd,
    write: OwnedFd,
}

impl Nudge {
    /// Both ends close-on-exec, both non-blocking (the read end is only read after `poll`).
    fn new() -> io::Result<Nudge> {
        let mut fds = [-1; 2];
        #[cfg(target_os = "linux")]
        {
            // SAFETY: `fds` has room for the two descriptors the call writes.
            if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) } == -1 {
                return Err(io::Error::last_os_error());
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            // SAFETY: `fds` has room for the two descriptors the call writes.
            if unsafe { libc::pipe(fds.as_mut_ptr()) } == -1 {
                return Err(io::Error::last_os_error());
            }
        }
        // SAFETY: the pipe was made, so both are open descriptors that nothing else owns.
        let (read, write) = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
        #[cfg(not(target_os = "linux"))]
        for fd in [&read, &write] {
            close_on_exec(fd);
            // SAFETY: plain status-flag calls on an open descriptor.
            unsafe {
                let flags = libc::fcntl(fd.as_raw_fd(), libc::F_GETFL);
                libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK);
            }
        }
        Ok(Nudge { read, write })
    }

    /// Writes one byte. A full pipe already holds a nudge, so a failure is nothing.
    fn send(&self) {
        // SAFETY: the descriptor is open and the buffer is one valid byte.
        unsafe {
            libc::write(self.write.as_raw_fd(), b"!".as_ptr().cast(), 1);
        }
    }

    /// Takes what nudges there are.
    fn drain(&self) {
        let mut buffer = [0u8; 16];
        // SAFETY: the descriptor is open and `buffer` has room for what is asked.
        unsafe {
            libc::read(
                self.read.as_raw_fd(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
            );
        }
    }
}

/// The system side of a [`crate::Pty`].
pub(crate) struct Inner {
    master: OwnedFd,
    pid: libc::pid_t,
    shared: Arc<Shared>,
    nudge: Arc<Nudge>,
}

impl Inner {
    pub(crate) fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        set_size(&self.master, cols, rows)
    }

    pub(crate) fn kill(&self) -> io::Result<()> {
        self.signal(libc::SIGKILL)
    }

    /// The terminal is going away: what a closed terminal window sends. The handle is marked
    /// closed by then, and the nudge makes the reading thread let its master go.
    pub(crate) fn close(&self) {
        let _ = self.signal(libc::SIGHUP);
        self.nudge.send();
    }

    fn signal(&self, signal: libc::c_int) -> io::Result<()> {
        // Under the shared lock and only while the program has not begun to be reaped: until
        // the reap its id cannot be given to another process, and the reap is announced under
        // the same lock.
        let sent = self.shared.while_alive(|| {
            // SAFETY: a plain system call on a process id that is still this child's (see above).
            unsafe { libc::kill(self.pid, signal) }
        });
        if sent == Some(-1) {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}

/// Sets close-on-exec on a descriptor, so no child started elsewhere in the process gets it.
#[cfg(not(target_os = "linux"))]
fn close_on_exec(fd: &OwnedFd) {
    // SAFETY: plain descriptor-flag calls on an open descriptor.
    unsafe {
        let flags = libc::fcntl(fd.as_raw_fd(), libc::F_GETFD);
        libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, flags | libc::FD_CLOEXEC);
    }
}

/// A new terminal's master and slave, both close-on-exec from the start.
#[cfg(target_os = "linux")]
fn open_terminal() -> io::Result<(OwnedFd, OwnedFd)> {
    let flags = libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC;
    // SAFETY: a plain system call; the result is checked.
    let master = unsafe { libc::posix_openpt(flags) };
    if master == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: posix_openpt succeeded, so this is an open descriptor that nothing else owns.
    let master = unsafe { OwnedFd::from_raw_fd(master) };
    let mut name = [0 as libc::c_char; 128];
    // SAFETY: the descriptor is an open master; `name` has the room the call is told of, and
    // ptsname_r ends what it writes with a NUL.
    let slave = unsafe {
        if libc::grantpt(master.as_raw_fd()) == -1
            || libc::unlockpt(master.as_raw_fd()) == -1
            || libc::ptsname_r(master.as_raw_fd(), name.as_mut_ptr(), name.len()) != 0
        {
            return Err(io::Error::last_os_error());
        }
        libc::open(name.as_ptr(), flags)
    };
    if slave == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: open succeeded, so this is an open descriptor that nothing else owns.
    Ok((master, unsafe { OwnedFd::from_raw_fd(slave) }))
}

/// A new terminal's master and slave, made close-on-exec one call after `openpty`.
#[cfg(not(target_os = "linux"))]
fn open_terminal() -> io::Result<(OwnedFd, OwnedFd)> {
    use std::ptr::null_mut;
    let mut master = -1;
    let mut slave = -1;
    // SAFETY: both out-pointers are valid; the name, the terminal settings and the size are
    // left out (null), the size being set by the caller.
    if unsafe { libc::openpty(&mut master, &mut slave, null_mut(), null_mut(), null_mut()) } == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: openpty succeeded, so both are open descriptors that nothing else owns.
    let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
    close_on_exec(&master);
    close_on_exec(&slave);
    Ok((master, slave))
}

/// Where the reader is, from the program's start to the end of the output.
#[derive(Clone, Copy)]
enum Phase {
    /// The program runs.
    Running,
    /// The program has ended; the output is called ended at the first quiet moment or at this
    /// moment, which moves on by the time spent held at the high-water mark.
    Ending(Instant),
    /// The output was called ended; what still comes is read and thrown away.
    Ended,
}

/// The reading thread, described in the module doc.
fn read_loop(mut from: File, nudge: &Nudge, shared: &Shared) {
    let mut buffer = vec![0u8; 64 * 1024];
    let mut phase = Phase::Running;
    loop {
        if let Phase::Ending(limit) = phase
            && Instant::now() >= limit
        {
            shared.end_of_output();
            phase = Phase::Ended;
        }
        let mut fds = [
            libc::pollfd {
                fd: from.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: nudge.read.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        let timeout = match phase {
            Phase::Ending(limit) => {
                let left = limit.saturating_duration_since(Instant::now()).as_millis();
                QUIET_AFTER_EXIT_MS.min(left as libc::c_int).max(1)
            }
            Phase::Running | Phase::Ended => -1,
        };
        // SAFETY: `fds` is two valid pollfd records and the count says so.
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), 2, timeout) };
        if ready == -1 {
            if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }
        if ready == 0 {
            // Quiet since the program's end (or its time is up, which the top of the loop says).
            if matches!(phase, Phase::Ending(_)) {
                shared.end_of_output();
                phase = Phase::Ended;
            }
            continue;
        }
        if fds[1].revents != 0 {
            nudge.drain();
            if shared.is_closed() {
                return;
            }
            if matches!(phase, Phase::Running) && shared.has_exited() {
                phase = Phase::Ending(Instant::now() + ENDING_LIMIT);
            }
        }
        if fds[0].revents != 0 {
            match from.read(&mut buffer) {
                // Linux answers EIO, others 0, when the last slave descriptor is closed.
                Ok(0) => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break,
                Ok(n) => match phase {
                    Phase::Ended => {}
                    Phase::Running => {
                        if !shared.push(&buffer[..n]) {
                            return;
                        }
                    }
                    Phase::Ending(limit) => {
                        let held = Instant::now();
                        if !shared.push(&buffer[..n]) {
                            return;
                        }
                        phase = Phase::Ending(limit + held.elapsed());
                    }
                },
            }
        }
    }
    shared.end_of_output();
}

fn set_size(master: &OwnedFd, cols: u16, rows: u16) -> io::Result<()> {
    let size = libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // SAFETY: the descriptor is open and `size` is a valid winsize for the call to read.
    if unsafe { libc::ioctl(master.as_raw_fd(), libc::TIOCSWINSZ as _, &size) } == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub(crate) fn spawn(
    command: &Command,
    cols: u16,
    rows: u16,
    shared: Arc<Shared>,
    input: mpsc::Receiver<Vec<u8>>,
) -> io::Result<(Inner, u32)> {
    // The child must not keep the master open, or the terminal would never close; and no child
    // started on another thread (a second terminal, a helper) may inherit either end. The
    // standard library makes the child's own copies of the slave on descriptors 0 to 2.
    let (master, slave) = open_terminal()?;
    set_size(&master, cols, rows)?;
    let nudge = Arc::new(Nudge::new()?);

    let mut child = std::process::Command::new(&command.program);
    child.args(&command.args);
    if let Some(dir) = &command.cwd {
        child.current_dir(dir);
    }
    // What this crate's companion understands. A caller's own TERM, set below, wins.
    child.env("TERM", "xterm-256color");
    for (name, value) in &command.env {
        match value {
            Some(value) => child.env(name, value),
            None => child.env_remove(name),
        };
    }
    child.stdin(Stdio::from(slave.try_clone()?));
    child.stdout(Stdio::from(slave.try_clone()?));
    child.stderr(Stdio::from(slave));
    // SAFETY: the closure runs in the child between fork and exec and makes only two
    // async-signal-safe system calls: a new session, and the terminal on descriptor 0 (the
    // slave by then) as its controlling terminal. It allocates nothing and takes no lock.
    unsafe {
        child.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            if libc::ioctl(0, libc::TIOCSCTTY as _, 0) == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut running = child.spawn()?;
    // The builder holds the parent's copies of the slave; they must go, or reading the master
    // would never end.
    drop(child);
    let pid = running.id();

    let mut to = File::from(master.try_clone()?);
    thread::Builder::new()
        .name("pty-write".into())
        .spawn(move || {
            for chunk in input {
                if to.write_all(&chunk).is_err() {
                    return;
                }
            }
        })?;

    let waiter = shared.clone();
    let waiter_nudge = nudge.clone();
    thread::Builder::new()
        .name("pty-wait".into())
        .spawn(move || {
            // Wait for the end without reaping, so the id stays this child's until signals are
            // stopped; then reap. Should that wait fail otherwise than by an interruption, the
            // stop comes only after the reap, a moment that cannot be closed then.
            loop {
                // SAFETY: `info` is a zeroed siginfo record, valid for the call to fill.
                let waited = unsafe {
                    let mut info: libc::siginfo_t = std::mem::zeroed();
                    libc::waitid(
                        libc::P_PID,
                        pid as libc::id_t,
                        &mut info,
                        libc::WEXITED | libc::WNOWAIT,
                    )
                };
                if waited == 0 {
                    waiter.begin_reap();
                    break;
                }
                if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                    break;
                }
            }
            let exit = match running.wait() {
                Ok(status) => Exit {
                    code: status.code().map(|c| c as u32),
                    signal: status.signal(),
                },
                Err(_) => Exit {
                    code: None,
                    signal: None,
                },
            };
            waiter.begin_reap();
            waiter.exited(exit);
            // The reader reads on until the master is quiet (see the module doc).
            waiter_nudge.send();
        })?;

    // Started last, so a thread that fails to start above leaves no reader behind. A nudge
    // sent before it runs waits in the pipe.
    let from = File::from(master.try_clone()?);
    let reader = shared.clone();
    let reader_nudge = nudge.clone();
    thread::Builder::new()
        .name("pty-read".into())
        .spawn(move || read_loop(from, &reader_nudge, &reader))?;

    Ok((
        Inner {
            master,
            pid: pid as libc::pid_t,
            shared,
            nudge,
        },
        pid,
    ))
}
