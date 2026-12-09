# One instance with hand-over on macOS and Linux, with no port (`single_local`, roadmap W17)

mdmix keeps one copy running (it sits in the tray) and on Windows uses `single_mutex` with
`mdshared_ui::handover`: a second launch hands its command line to the first and exits. Its
port to macOS and Linux needs the same, and the application should not open a TCP port, which
rules out `single`. `mdshared_app::single_local` is the Unix counterpart: a lock file elects the
first instance, a Unix domain socket beside it carries the hand-over.

## Why a new module

`single_mutex` is compiled on Windows only, its API is Windows-shaped (`publish_window(hwnd)`,
`wait_window`, `send(app_id, hwnd, args)`, `received(.., lparam)`), and its doc names Linux and
macOS as deliberately not there. Extending it would change what an existing module is and
does; a new module beside it is the "add, do not change" way. `single` (loopback TCP, with
paths and authenticated records) stays as it is for the Markdown applications.

## The API

```rust
pub fn runtime_dir() -> io::Result<PathBuf>;
pub fn acquire(app_id: &str) -> io::Result<Instance>;
pub fn acquire_in(dir: &Path, app_id: &str) -> io::Result<Instance>;
pub enum Instance { First(Guard), Running(Running) }
impl Guard { pub fn listen(&mut self, wake: impl Fn() + Send + 'static) -> io::Result<Receiver<Vec<OsString>>>; }
impl Running { pub fn send(&self, args: &[OsString], timeout: Duration) -> bool; }   // Running: Clone
pub const MAX_BYTES: usize;        // 1 MiB
pub const MAX_QUEUED: usize;       // 64
pub const SEND_TIMEOUT: Duration;  // 2 s, for the caller
pub const READ_TIMEOUT: Duration;  // 2 s, the listener's per-sender limit
pub const MAX_APP_ID: usize;       // 32 bytes
```

The shape follows `single_mutex::acquire` (`Instance::{First, Running}`), and the first
instance gets hand-overs as `handover::take` gives them (`Vec<OsString>` per launch), but
through a channel and a wake closure, as `job`, `pool` and `watch` do, since there is no window
procedure to hook. **Bringing the window forward is the application's job** through winit: on
the wake it shows the window (it may be hidden to the tray), unminimises it and calls
`focus_window`.

## Decisions

- **The folder.** Linux: `$XDG_RUNTIME_DIR/mdshared-single` when that variable is absolute and
  names a folder of this user's with no permission for others, else
  `/tmp/mdshared-single-<uid>`. macOS: `~/Library/Caches/mdshared-single`, else (no `$HOME`,
  no `~/Library`, or a home so long that the longest socket path would not fit, all decided
  before any lock is taken so every launch meets in the same folder; `~/Library/Caches` is
  made when missing) a private `$TMPDIR/mdshared-single`, else an error. A home without
  `flock` is an error too, not a reason to go elsewhere: macOS deletes files in `$TMPDIR` unused for three days, which
  would take a long-running first instance's lock and let a later launch be first too. A
  guard renews its lock's times (opening it by name, never sharing the guard's file, whose
  `flock` a copy would keep) and its socket's change time every hour, for `/tmp` and that
  fallback; its drop removes the socket only if it is the file it bound. Made with mode 0700
  and used only when it is a real folder (`symlink_metadata`: not a link), owned by this user, and mode
  `& 0o077 == 0`; otherwise `PermissionDenied`, and the application decides. A squatter who
  made `/tmp/mdshared-single-<uid>` first makes every launch get that error: refused, not used.
- **The lock.** `File::try_lock` (std's `flock`) on `<app id>.lock`, opened with `O_NOFOLLOW`
  and mode 0600, as mdmail's `unix_instance.rs` does. It goes away with the process, however
  it ended. It is an open file description's lock, so two acquisitions inside one test process
  contend as two processes would.
- **The socket.** `<app id>.sock`, bound right after the lock is taken (so a launch at that
  moment connects at once; one in the few microseconds between is retried). A stale socket
  file is removed only by the lock holder, before it binds. A dropped `Guard` removes its
  socket file, then lets the lock go, and wakes its listener thread so it ends.
- **The message.** `MDSL`, version 1, a `u32` body length (at most 1 MiB), the app id
  (`u16`-prefixed), the count and each argument (`u32`-prefixed bytes, exact: not UTF-8 is
  fine). The answer is one byte, taken or refused. Refused: another form, too large a claim
  (before reading the body), another application's id, a full queue (64). A body cut short gets
  no answer. A sender silent for `READ_TIMEOUT` is dropped; the listener serves one connection
  at a time, so it delays the next by at most that.
- **Every failure soft and timed.** `send` tries to connect (every 10 ms) until its time
  limit, then gives writing and the answer each the time left (both socket limits are set
  before writing: macOS answers `EINVAL` to setting one on a socket whose other end has
  already answered and closed, which a test caught one run in five); false at once for too many bytes or a zero limit. `acquire`
  answers errors, never panics: an invalid id (empty, over 32 bytes, other characters than
  ASCII letters, digits, `.`, `-`, `_`), a folder that is not private, no `flock`, a socket path
  over the system's limit (104 bytes on macOS, hence the 32-byte id).
- **`unsafe`.** None new: `geteuid` comes from the crate-private `user_id.rs` that `autostart`
  added (its `cfg` widened from macOS to Unix).

## Deliberately not here

Windows (`single_mutex`); bringing a window forward; authentication beyond the private folder
(any process of the user may send a hand-over, as it may start the application with those
arguments); one instance per machine or across users; sandboxed macOS applications (their
`$HOME` and `$TMPDIR` are in their container); a time limit on `connect` itself (a Linux socket with a full
queue blocks `connect`; std has no limit for it).

## What was run

On a Mac (Apple Silicon, macOS, Rust 1.100.1): the module's tests (two instances in one test
process, in private folders of the tests' own under `/tmp`: lock contention and release, a
hand-over delivered exactly with arguments that are not UTF-8 and a wake, garbage, an oversized
claim, another application's id, a cut message, a full queue, arguments over the limit, a
stale socket replaced, a launch that is not first leaving the socket alone, a first instance
that never listens, a stalled sender, a dropped receiver and guard, invalid ids, folders open to
others and links, a socket path too long; the wire format's round trips and refusals, with a
fixed-seed generator of garbage); one test makes the real folder. After review: a sender that trickles is dropped by one deadline
for its whole message (the socket's limit counts per `read`), `send` keeps to its limit, a
guard's drop waits at most 200 ms for the connection that wakes its listener, and `autostart`
writes its files with mode 0644 (launchd refuses a LaunchAgent others can write) and flushes
them before the rename; tests for the trickling sender and for a socket file that is no longer
the guard's. The ten commands of AGENTS.md, `check-catalogue.sh` and `check-unsafe.sh`.

Compiled, not run: Linux (`cargo clippy -p mdshared-app --all-targets --target
x86_64-unknown-linux-gnu`, a stub `pkg-config`). Windows: the module is not compiled there.

Not tried: two separate processes; `$XDG_RUNTIME_DIR` on a real Linux session; a real winit
window shown and focused on a hand-over from the Dock, Finder, a desktop file or a terminal.
Not seen by a person.
