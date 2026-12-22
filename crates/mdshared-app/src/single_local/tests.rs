//! Tests of `single_local`: two instances inside this one test process, in a private folder of
//! the test's own. Threads are waited for with channels and time limits, never with a sleep as
//! the condition.

use super::*;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::PermissionsExt;
use std::sync::mpsc::{self, RecvTimeoutError};

/// Long enough that a loaded machine does not fail a test; a passing test never waits it out.
const PATIENCE: Duration = Duration::from_secs(10);

/// A private folder of the test's own, empty, short enough for a socket's path.
fn scratch(what: &str) -> PathBuf {
    let dir = PathBuf::from("/tmp").join(format!("mdsl-{what}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn first(dir: &Path, app: &str) -> Guard {
    match acquire_in(dir, app).unwrap() {
        Instance::First(g) => g,
        Instance::Running(_) => panic!("expected to be first"),
    }
}

fn running(dir: &Path, app: &str) -> Running {
    match acquire_in(dir, app).unwrap() {
        Instance::Running(r) => r,
        Instance::First(_) => panic!("expected a running first instance"),
    }
}

/// `send` on a thread of its own, its answer waited for with a time limit.
fn send_on_thread(r: &Running, args: Vec<OsString>, timeout: Duration) -> mpsc::Receiver<bool> {
    let (tx, rx) = mpsc::channel();
    let r = r.clone();
    std::thread::spawn(move || {
        let _ = tx.send(r.send(&args, timeout));
    });
    rx
}

/// A guard that listens, and a channel that receives one `()` per wake.
fn listening(guard: &mut Guard) -> (Receiver<Vec<OsString>>, mpsc::Receiver<()>) {
    let (wake_tx, wake_rx) = mpsc::channel();
    let handovers = guard
        .listen(move || {
            let _ = wake_tx.send(());
        })
        .unwrap();
    (handovers, wake_rx)
}

/// Sends `bytes` on a raw connection and gives the answer byte, if one came.
fn raw(socket: &Path, bytes: &[u8]) -> Option<u8> {
    let mut s = UnixStream::connect(socket).ok()?;
    s.set_read_timeout(Some(PATIENCE)).ok()?;
    s.write_all(bytes).ok()?;
    // macOS refuses this (ENOTCONN) when the listener has already answered and closed; the answer
    // still waits to be read.
    let _ = s.shutdown(std::net::Shutdown::Write);
    let mut answer = [0];
    s.read_exact(&mut answer).ok().map(|()| answer[0])
}

#[test]
fn the_second_launch_finds_the_first_and_the_first_again_after_it_ends() {
    let dir = scratch("contend");
    let guard = first(&dir, "app");
    let _second = running(&dir, "app");
    let _third = running(&dir, "app");
    // Another application's id in the same folder is first of its own.
    let _other = first(&dir, "other-app");
    drop(guard);
    assert!(!dir.join("app.sock").exists());
    let _again = first(&dir, "app");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_hand_over_reaches_the_channel_exactly_and_wakes() {
    let dir = scratch("deliver");
    let mut guard = first(&dir, "app");
    let (handovers, woken) = listening(&mut guard);
    let args = vec![
        OsString::from("--open"),
        OsString::from(""),
        OsString::from_vec(vec![b'/', 0xff, b'\n', b'x']),
    ];
    let sent = send_on_thread(&running(&dir, "app"), args.clone(), PATIENCE);
    assert_eq!(sent.recv_timeout(PATIENCE), Ok(true));
    assert_eq!(handovers.recv_timeout(PATIENCE), Ok(args));
    assert_eq!(woken.recv_timeout(PATIENCE), Ok(()));
    let sent = send_on_thread(&running(&dir, "app"), vec![], PATIENCE);
    assert_eq!(sent.recv_timeout(PATIENCE), Ok(true));
    assert_eq!(handovers.recv_timeout(PATIENCE), Ok(vec![]));
    assert!(guard.listen(|| {}).is_err());
    drop(guard);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn garbage_oversized_claims_and_other_applications_are_refused_and_nothing_is_queued() {
    let dir = scratch("refuse");
    let mut guard = first(&dir, "app");
    let socket = dir.join("app.sock");
    let (handovers, _woken) = listening(&mut guard);
    let mut too_big = b"MDSL\x01".to_vec();
    too_big.extend_from_slice(&(MAX_BYTES as u32 + 1).to_le_bytes());
    let other_app = wire::encode("not-app", &["x".into()]).unwrap();
    for bytes in [
        b"GET / HTTP/1.0\r\n\r\n".as_slice(),
        &too_big,
        &other_app,
        b"MDSL\x01\x03\x00\x00\x00abc",
    ] {
        assert_eq!(raw(&socket, bytes), Some(wire::REFUSED), "{bytes:?}");
    }
    // A message cut short gets no answer, and the listener goes on.
    let whole = wire::encode("app", &["cut".into()]).unwrap();
    assert_eq!(raw(&socket, &whole[..whole.len() - 1]), None);
    // The first thing queued is the valid hand-over that came after all of these.
    let sent = send_on_thread(&running(&dir, "app"), vec!["ok".into()], PATIENCE);
    assert_eq!(sent.recv_timeout(PATIENCE), Ok(true));
    assert_eq!(handovers.recv_timeout(PATIENCE), Ok(vec!["ok".into()]));
    assert!(handovers.try_recv().is_err());
    drop(guard);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn arguments_over_the_limit_are_not_sent() {
    let dir = scratch("big");
    let mut guard = first(&dir, "app");
    let (handovers, _woken) = listening(&mut guard);
    let big = vec![OsString::from_vec(vec![b'x'; MAX_BYTES])];
    let sent = send_on_thread(&running(&dir, "app"), big, PATIENCE);
    assert_eq!(sent.recv_timeout(PATIENCE), Ok(false));
    assert!(handovers.try_recv().is_err());
    drop(guard);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_full_queue_refuses_the_next_hand_over() {
    let dir = scratch("full");
    let mut guard = first(&dir, "app");
    let (handovers, _woken) = listening(&mut guard);
    let r = running(&dir, "app");
    for i in 0..MAX_QUEUED {
        let sent = send_on_thread(&r, vec![i.to_string().into()], PATIENCE);
        assert_eq!(sent.recv_timeout(PATIENCE), Ok(true), "{i}");
    }
    let sent = send_on_thread(&r, vec!["one too many".into()], PATIENCE);
    assert_eq!(sent.recv_timeout(PATIENCE), Ok(false));
    assert_eq!(handovers.try_iter().count(), MAX_QUEUED);
    let sent = send_on_thread(&r, vec!["room again".into()], PATIENCE);
    assert_eq!(sent.recv_timeout(PATIENCE), Ok(true));
    drop(guard);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_stale_socket_is_replaced_by_the_lock_holder() {
    let dir = scratch("stale");
    std::fs::create_dir(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let socket = dir.join("app.sock");
    // A crashed first instance's socket: bound, then nobody listens.
    drop(UnixListener::bind(&socket).unwrap());
    assert!(socket.exists());
    let mut guard = first(&dir, "app");
    let (handovers, _woken) = listening(&mut guard);
    let sent = send_on_thread(&running(&dir, "app"), vec!["x".into()], PATIENCE);
    assert_eq!(sent.recv_timeout(PATIENCE), Ok(true));
    assert_eq!(handovers.recv_timeout(PATIENCE), Ok(vec!["x".into()]));
    drop(guard);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_launch_that_is_not_first_never_touches_the_socket() {
    let dir = scratch("notouch");
    let guard = first(&dir, "app");
    let socket = dir.join("app.sock");
    let before = std::fs::symlink_metadata(&socket).unwrap();
    let _r = running(&dir, "app");
    let after = std::fs::symlink_metadata(&socket).unwrap();
    use std::os::unix::fs::MetadataExt;
    assert_eq!((before.ino(), before.dev()), (after.ino(), after.dev()));
    drop(guard);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_first_instance_that_never_listens_gives_false_at_the_time_limit() {
    let dir = scratch("deaf");
    let guard = first(&dir, "app");
    let started = Instant::now();
    let sent = send_on_thread(
        &running(&dir, "app"),
        vec!["x".into()],
        Duration::from_millis(200),
    );
    assert_eq!(sent.recv_timeout(PATIENCE), Ok(false));
    assert!(started.elapsed() >= Duration::from_millis(200));
    let r = running(&dir, "app");
    assert!(!r.send(&[], Duration::ZERO));
    drop(guard);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_stalled_sender_is_dropped_and_the_next_is_served() {
    let dir = scratch("stall");
    let mut guard = first(&dir, "app").with_read_timeout(Duration::from_millis(100));
    let (handovers, _woken) = listening(&mut guard);
    // Connects and says nothing, and keeps the connection open.
    let _stalled = UnixStream::connect(dir.join("app.sock")).unwrap();
    let sent = send_on_thread(&running(&dir, "app"), vec!["after".into()], PATIENCE);
    assert_eq!(sent.recv_timeout(PATIENCE), Ok(true));
    assert_eq!(handovers.recv_timeout(PATIENCE), Ok(vec!["after".into()]));
    drop(guard);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_sender_that_trickles_is_dropped_by_its_deadline_and_the_next_is_served() {
    let dir = scratch("trickle");
    let mut guard = first(&dir, "app").with_read_timeout(Duration::from_millis(100));
    let (handovers, _woken) = listening(&mut guard);
    // One byte every 40 ms, each within the 100 ms a single read waits, for longer than the
    // send below may take: the listener must drop it by its deadline for the message.
    let message = wire::encode("app", &["slow".into()]).unwrap();
    let socket = dir.join("app.sock");
    let trickler = std::thread::spawn(move || {
        let mut s = UnixStream::connect(socket).unwrap();
        for byte in message.iter().cycle().take(100) {
            if s.write_all(&[*byte]).is_err() {
                return;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    });
    std::thread::sleep(Duration::from_millis(20));
    let sent = send_on_thread(
        &running(&dir, "app"),
        vec!["after".into()],
        Duration::from_secs(2),
    );
    assert_eq!(sent.recv_timeout(PATIENCE), Ok(true));
    assert_eq!(handovers.recv_timeout(PATIENCE), Ok(vec!["after".into()]));
    trickler.join().unwrap();
    drop(guard);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_guard_removes_only_the_socket_file_it_bound() {
    let dir = scratch("rebound");
    let guard = first(&dir, "app");
    // A cleaner took the socket and something else now has a file at its name.
    let socket = dir.join("app.sock");
    std::fs::remove_file(&socket).unwrap();
    let _other = UnixListener::bind(&socket).unwrap();
    drop(guard);
    assert!(socket.exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_dropped_receiver_or_guard_makes_sends_false() {
    let dir = scratch("gone");
    let mut guard = first(&dir, "app");
    let (handovers, _woken) = listening(&mut guard);
    drop(handovers);
    let r = running(&dir, "app");
    let sent = send_on_thread(&r, vec!["x".into()], PATIENCE);
    assert_eq!(sent.recv_timeout(PATIENCE), Ok(false));
    drop(guard);
    let sent = send_on_thread(&r, vec!["x".into()], Duration::from_millis(100));
    assert_eq!(sent.recv_timeout(PATIENCE), Ok(false));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn dropping_a_listening_guard_ends_its_thread() {
    let dir = scratch("end");
    let mut guard = first(&dir, "app");
    let (handovers, _woken) = listening(&mut guard);
    drop(guard);
    // The thread held the sender: it is dropped when the thread ends.
    assert_eq!(
        handovers.recv_timeout(PATIENCE),
        Err(RecvTimeoutError::Disconnected)
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn application_ids_that_cannot_name_a_file_are_refused() {
    let dir = scratch("ids");
    let long = "a".repeat(MAX_APP_ID + 1);
    for bad in [
        "",
        ".hidden",
        "-x",
        "a/b",
        "a b",
        "a\0b",
        "ü",
        "..",
        long.as_str(),
    ] {
        let e = acquire_in(&dir, bad).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidInput, "{bad:?}");
        assert_eq!(
            acquire(bad).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }
    assert!(!dir.exists(), "nothing is made for a refused id");
    let _ok = first(&dir, &"a".repeat(MAX_APP_ID));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_folder_open_to_others_or_a_link_is_refused() {
    let dir = scratch("open");
    std::fs::create_dir(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        acquire_in(&dir, "app").unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    assert!(!dir.join("app.lock").exists());
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let link = scratch("link");
    std::os::unix::fs::symlink(&dir, &link).unwrap();
    assert_eq!(
        acquire_in(&link, "app").unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    let file = dir.join("plain-file");
    std::fs::write(&file, b"").unwrap();
    assert!(acquire_in(&file, "app").is_err());
    assert!(acquire_in(&dir.join("no/such/parent"), "app").is_err());
    std::fs::remove_file(&link).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_socket_path_too_long_for_the_system_is_an_error() {
    let dir = PathBuf::from("/tmp").join("l".repeat(120));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(acquire_in(&dir, "app").is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_runtime_base_is_chosen_from_private_absolute_variables() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |name: &str| {
            pairs
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| OsString::from(v))
        }
    };
    let yes = |_: &Path| true;
    let no = |_: &Path| false;
    let vars = env(&[
        ("TMPDIR", "/var/folders/x/T/"),
        ("XDG_RUNTIME_DIR", "/run/user/7"),
        ("HOME", "/home/u"),
    ]);
    let relative = env(&[("TMPDIR", "tmp"), ("XDG_RUNTIME_DIR", "run"), ("HOME", "h")]);
    let there = |_: &Path| true;
    let missing = |_: &Path| false;
    if cfg!(target_os = "macos") {
        // `~/Library/Caches` first: `$TMPDIR` is cleaned of files unused for days.
        assert_eq!(
            runtime_base(vars, yes, there, 7),
            Some("/home/u/Library/Caches/mdshared-single".into())
        );
        // `private` is asked of `$TMPDIR` only.
        assert_eq!(
            runtime_base(vars, no, there, 7),
            Some("/home/u/Library/Caches/mdshared-single".into())
        );
        // The longest socket path is 103 bytes: a home of 34 bytes fits, one of 35 does not.
        let fits = env(&[("HOME", "/Users/uuuuuuuuuuuuuuuuuuuuuuuuuuu")]);
        assert_eq!(
            runtime_base(fits, no, there, 7),
            Some("/Users/uuuuuuuuuuuuuuuuuuuuuuuuuuu/Library/Caches/mdshared-single".into())
        );
        let too_long = env(&[("HOME", "/Users/uuuuuuuuuuuuuuuuuuuuuuuuuuuu")]);
        assert_eq!(runtime_base(too_long, no, there, 7), None);
        // A `$TMPDIR` too long for the socket is no choice either.
        let long_tmp = env(&[(
            "TMPDIR",
            "/var/folders/xx/uuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuu/T/",
        )]);
        assert_eq!(runtime_base(long_tmp, yes, there, 7), None);
        // No `~/Library`, or a home so long that the socket's path would not fit: a
        // private `$TMPDIR`, decided before any lock is taken.
        assert_eq!(
            runtime_base(vars, yes, missing, 7),
            Some("/var/folders/x/T/mdshared-single".into())
        );
        let long_home = env(&[
            (
                "HOME",
                "/Users/uuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuu",
            ),
            ("TMPDIR", "/var/folders/x/T/"),
        ]);
        assert_eq!(
            runtime_base(long_home, yes, there, 7),
            Some("/var/folders/x/T/mdshared-single".into())
        );
        assert_eq!(runtime_base(vars, no, missing, 7), None);
        let no_home = env(&[("TMPDIR", "/var/folders/x/T/")]);
        assert_eq!(
            runtime_base(no_home, yes, there, 7),
            Some("/var/folders/x/T/mdshared-single".into())
        );
        assert_eq!(runtime_base(relative, yes, there, 7), None);
    } else {
        assert_eq!(
            runtime_base(vars, yes, there, 7),
            Some("/run/user/7/mdshared-single".into())
        );
        assert_eq!(
            runtime_base(vars, no, there, 7),
            Some("/tmp/mdshared-single-7".into())
        );
        assert_eq!(
            runtime_base(relative, yes, there, 7),
            Some("/tmp/mdshared-single-7".into())
        );
    }
}

#[test]
fn this_users_runtime_folder_is_private() {
    let dir = runtime_dir().unwrap();
    private(&dir, crate::user_id::effective()).unwrap();
    assert!(dir.ends_with("mdshared-single") || dir.to_string_lossy().contains("mdshared-single-"));
}
