//! One running window per user. The first instance listens on a loopback port recorded beside the
//! settings file or in a private runtime directory; a later launch sends its file paths there.
//! Both processes prove
//! they hold the fresh key from the owner's private port file before any paths travel. The listener
//! thread only forwards paths into a channel that the GUI thread drains on its poll tick.
//!
//! `app` is the application's name. It opens each hand-over message, so a launch of one application
//! never feeds paths to another application's instance that happens to share a settings folder.

#[cfg(test)]
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

#[cfg(test)]
use crate::sister::MAX_TEXT;
use crate::sister::{Delivery, Request};
mod delivery;
mod endpoint;
mod legacy;
mod record;
mod registration;
mod timing;
mod wire;
use delivery::{Pending, Stop};
use record::{Directory, Record};
use registration::Discovery;
#[cfg(test)]
use registration::{hold_lock, retry};
use timing::{Clock, SystemClock, Timed, Transport, ack_budget, retry_at};

const CONNECT: Duration = Duration::from_millis(300);
const STARTUP: Duration = Duration::from_secs(2);
const LEGACY_DEFER: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(20);

fn settings_dir(settings: &Path) -> &Path {
    settings
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

#[cfg(test)]
fn private_dir(settings: &Path) -> PathBuf {
    endpoint::primary_path(settings)
}

#[cfg(test)]
fn directory(settings: &Path, create: bool) -> Option<Directory> {
    if create {
        fs::create_dir_all(settings_dir(settings)).ok()?;
    }
    Directory::open(&private_dir(settings), create)
}

/// Where older builds recorded their decimal port, beside the settings file. This
/// is not the authenticated listener's record, and new listeners do not write it.
pub fn port_file(settings: &Path) -> PathBuf {
    settings.with_file_name(record::PORT)
}

#[cfg(test)]
fn authenticated_port_file(settings: &Path) -> PathBuf {
    private_dir(settings).join(record::file_name(record::PORT).as_ref())
}

fn connect(port: u16, timeout: Duration) -> io::Result<TcpStream> {
    TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, port)), timeout)
}

/// Hands `paths` to a running instance. Large selections are sent in bounded batches,
/// queued only once the whole selection is received. Paths that cannot fit on a wire
/// line are skipped. A nonempty selection with no frameable path returns false.
/// A genuinely empty selection can still be acknowledged as a no-op.
///
/// A path that is not valid Unicode or holds a line feed goes losslessly as a `?raw=` line
/// ([`Request::encode`]). A receiver that predates those lines skips them and opens nothing:
/// then this returns false, and nothing was queued, so the caller opens the paths itself. With
/// such a path and others in one selection, it first asks the receiver whether it reads them,
/// with a message that does nothing (one more connection), so an older receiver is not handed
/// half the selection.
pub fn forward(app: &str, settings: &Path, paths: &[PathBuf]) -> bool {
    let lines: Vec<_> = paths.iter().filter_map(|p| wire::path_line(p)).collect();
    let raw = lines.iter().any(|(_, raw)| *raw);
    if raw
        && lines.iter().any(|(_, raw)| !*raw)
        && exchange(settings, &wire::raw_probe(app)).as_deref() != Some(OK_RAW)
    {
        return false;
    }
    let wanted = if raw { OK_RAW } else { OK };
    exchange_writing(settings, |writer| wire::write_paths(app, paths, writer))
        .is_some_and(|reply| reply == wanted)
}

/// [`forward`] for a file with a place to show: see [`Request::encode`] for the payload.
/// A port recorded by a build without authentication is not used.
pub fn forward_request(app: &str, settings: &Path, request: &Request) -> bool {
    deliver_request(app, settings, request) == Delivery::Taken
}

/// What a receiver answers to a message it has taken, and to one that names a document without
/// a file (`?doc=`). A receiver that predates such documents answers [`OK`] to those too, having
/// found no file in them: that is how the sender knows it was not understood.
const OK: &str = "ok";
const OK_DOC: &str = "ok doc";
/// What a receiver that reads `?raw=` paths answers to a message that holds one (`?raw` alone
/// included), in place of [`OK`] and [`OK_DOC`]. A receiver that predates them answers those,
/// having skipped the line.
const OK_RAW: &str = "ok raw";
const OK_DOC_RAW: &str = "ok doc raw";

/// [`forward_request`], saying which of three things happened: see [`Delivery`]. A request for a
/// document without a file is `Taken` only by a receiver that knows such documents. An
/// older listener that cannot be reached over the authenticated protocol is `Older`
/// for any kind of request and receives no request at all.
///
/// For a document beside a path that goes as `?raw=`, it first asks the receiver whether it reads
/// such lines (one more connection, as [`forward`] does): a receiver that knows documents and not
/// those lines would otherwise take the request without its path, so it is `Older` and sent
/// nothing more.
pub fn deliver_request(app: &str, settings: &Path, request: &Request) -> Delivery {
    let mut request = request.clone();
    if !request.path.as_os_str().is_empty() {
        request.path = std::path::absolute(&request.path).unwrap_or(request.path);
    }
    // A path that goes as `?raw=` (see `Request::encode`): an older receiver skipped it.
    let raw = crate::sister::raw::plain(&request.path).is_none();
    let wanted = match (request.doc.is_some(), raw) {
        (true, true) => OK_DOC_RAW,
        (true, false) => OK_DOC,
        (false, true) => OK_RAW,
        (false, false) => OK,
    };
    let reply =
        match (request.doc.is_some() && raw).then(|| exchange(settings, &wire::raw_probe(app))) {
            // Not a reader of `?raw=` lines, or no answer: the request is not sent.
            Some(probe) if probe.as_deref() != Some(OK_RAW) => probe,
            _ => exchange(settings, &request.to_wire(app)),
        };
    match reply {
        Some(reply) if reply == wanted => Delivery::Taken,
        Some(reply) if reply == OK || reply == OK_DOC => Delivery::Older,
        _ if !matches!(discovery(settings), Discovery::Ready(_))
            && legacy::alive(settings, CONNECT) =>
        {
            Delivery::Older
        }
        _ => Delivery::Nobody,
    }
}

fn discovery(settings: &Path) -> Discovery {
    endpoint::discover(settings)
}

fn wait_for_record(
    settings: &Path,
    end: Instant,
    now: impl Fn() -> Instant,
    mut pause: impl FnMut(Duration),
) -> Option<Record> {
    loop {
        match discovery(settings) {
            Discovery::Ready(record) => return Some(record),
            Discovery::Starting if retry_at(now(), end, &mut pause) => {}
            _ => return None,
        }
    }
}

#[cfg(test)]
fn instance_record(settings: &Path) -> Option<Record> {
    match discovery(settings) {
        Discovery::Ready(record) => Some(record),
        _ => None,
    }
}

/// Whether a listener is present, including a legacy one. This is not an authenticated
/// request: at most it opens a connection and closes it without sending anything.
/// A connection can take 300 ms, so call this off the UI thread.
pub fn alive(settings: &Path) -> bool {
    let end = Instant::now() + CONNECT;
    let record = wait_for_record(settings, end, Instant::now, std::thread::sleep);
    let left = end
        .saturating_duration_since(Instant::now())
        .max(Duration::from_millis(1));
    match record {
        Some(record) => connect(record.port, left).is_ok(),
        None => legacy::alive(settings, left),
    }
}

/// Waits until no instance for `settings` is running, for at most `timeout`. True
/// when none is. A restarted process calls this before [`forward`]: the old process, still closing,
/// would otherwise answer, take the hand-over, and leave no window behind. A listener that
/// has not published yet also counts as running, as does a detected legacy predecessor.
pub fn wait_gone(settings: &Path, timeout: Duration) -> bool {
    wait_gone_on(settings, timeout, &SystemClock)
}

fn wait_gone_on(settings: &Path, timeout: Duration, clock: &dyn Clock) -> bool {
    let start = clock.now();
    let remaining = || timeout.saturating_sub(clock.now().saturating_duration_since(start));
    loop {
        if matches!(discovery(settings), Discovery::Absent)
            && !legacy::predecessor(
                settings,
                remaining().clamp(Duration::from_millis(1), CONNECT),
            )
        {
            return true;
        }
        let left = remaining();
        if left.is_zero() {
            return false;
        }
        clock.pause(left.min(POLL));
    }
}

/// Writes `message` to the instance recorded beside `settings` and waits for its `ok`.
#[cfg(test)]
fn send(settings: &Path, message: &[u8]) -> bool {
    exchange(settings, message).is_some_and(|reply| reply == OK)
}

/// Writes `message` to the instance recorded beside `settings` and returns the line it answers,
/// trimmed; `None` when nothing listens or no answer comes.
fn exchange(settings: &Path, message: &[u8]) -> Option<String> {
    exchange_writing(settings, |writer| writer.write_all(message).map(|()| 0))
}

fn exchange_writing(
    settings: &Path,
    write: impl FnOnce(&mut Timed<'_>) -> io::Result<usize>,
) -> Option<String> {
    exchange_on(settings, write, &SystemClock)
}

fn exchange_on(
    settings: &Path,
    write: impl FnOnce(&mut Timed<'_>) -> io::Result<usize>,
    clock: &dyn Clock,
) -> Option<String> {
    let record = wait_for_record(
        settings,
        clock.now() + STARTUP,
        || clock.now(),
        |d| clock.pause(d),
    )?;
    let stream = connect(record.port, CONNECT).ok()?;
    stream.set_nodelay(true).ok()?;
    let end = clock.now() + READ_DEADLINE;
    let mut reader = BufReader::new(Timed(&stream, end, clock));
    let mut writer = Timed(&stream, end, clock);
    let proof = wire::challenge(&mut reader, &mut writer, &record.key)?;
    writer.1 = clock.now() + READ_DEADLINE * 2;
    writer.write_all(&proof).ok()?;
    let paths = write(&mut writer).ok()?;
    // The challenge already arrived, so the listener's remaining header, text and reply
    // time fit inside this fresh budget, even if Windows buffered the entire upload.
    reader.get_mut().1 = clock.now() + READ_DEADLINE * 2 + ack_budget(paths) + CONNECT;
    wire::reply(&mut reader)
}

/// Starts listening and records the port. `None` when immediate setup fails. When a legacy
/// predecessor is detected, registration waits in the background until it is gone or
/// until the independent endpoint can be published at the deferral deadline.
pub fn listen(app: &str, settings: &Path) -> Option<Receiver<PathBuf>> {
    listen_waking(app, settings, || {})
}

/// A hand-over receiver that owns its registration. Dropping it releases the registration
/// immediately, even if no more launches arrive or publication is still deferred.
/// It borrows as an ordinary [`Receiver`], so receive and drain operations work as before.
pub struct Listener<T> {
    receiver: Receiver<T>,
    registration: ListenerGuard,
}

struct ListenerGuard(Option<Stop>);

impl Drop for ListenerGuard {
    fn drop(&mut self) {
        if let Some(stop) = &self.0 {
            stop.request();
        }
    }
}

impl<T> std::ops::Deref for Listener<T> {
    type Target = Receiver<T>;

    fn deref(&self) -> &Self::Target {
        &self.receiver
    }
}

impl<T> Listener<T> {
    fn unmanaged(mut self) -> Receiver<T> {
        self.registration.0.take();
        self.receiver
    }
}

/// [`listen`] with a receiver that releases the registration on drop.
pub fn listen_guarded(app: &str, settings: &Path) -> Option<Listener<PathBuf>> {
    listen_waking_guarded(app, settings, || {})
}

/// `listen`, calling `wake` from the delivery worker after each launch's paths are queued, so the
/// shell can drain them at once instead of on a timer. What a launch asked beyond opening its
/// files is dropped: see [`listen_requests_waking`].
pub fn listen_waking(
    app: &str,
    settings: &Path,
    wake: impl Fn() + Send + 'static,
) -> Option<Receiver<PathBuf>> {
    listen_waking_guarded(app, settings, wake).map(Listener::unmanaged)
}

/// [`listen_waking`] with a receiver that releases the registration on drop.
pub fn listen_waking_guarded(
    app: &str,
    settings: &Path,
    wake: impl Fn() + Send + 'static,
) -> Option<Listener<PathBuf>> {
    listen_files_guarded(app, settings, wake, Path::is_file)
}

#[cfg(test)]
fn listen_files(
    app: &str,
    settings: &Path,
    wake: impl Fn() + Send + 'static,
    is_file: impl Fn(&Path) -> bool + Send + 'static,
) -> Option<Receiver<PathBuf>> {
    listen_files_guarded(app, settings, wake, is_file).map(Listener::unmanaged)
}

fn listen_files_guarded(
    app: &str,
    settings: &Path,
    wake: impl Fn() + Send + 'static,
    is_file: impl Fn(&Path) -> bool + Send + 'static,
) -> Option<Listener<PathBuf>> {
    listen_filtered(app, settings, wake, move |request| {
        (!request.closed && is_file(&request.path)).then_some(request.path)
    })
}

fn listen_filtered<T: Send + 'static>(
    app: &str,
    settings: &Path,
    wake: impl Fn() + Send + 'static,
    filter: impl Fn(Request) -> Option<T> + Send + 'static,
) -> Option<Listener<T>> {
    let (sender, receiver) = channel();
    let stop = serve(
        app,
        settings,
        delivery::filtered(sender, wake, filter).ok()?,
        SystemClock,
    )?;
    Some(Listener {
        receiver,
        registration: ListenerGuard(Some(stop)),
    })
}

/// [`listen_waking`] handing over whole requests: the file and what the launch asked for it. A
/// window that wants to know about them calls this instead; it must not also call `listen_waking`.
/// One worker keeps every request in arrival order and checks ordinary paths for an existing
/// file or folder.
/// Documents, closed views and unplace requests do not need an existing path.
pub fn listen_requests_waking(
    app: &str,
    settings: &Path,
    wake: impl Fn() + Send + 'static,
) -> Option<Receiver<Request>> {
    listen_requests_waking_guarded(app, settings, wake).map(Listener::unmanaged)
}

/// [`listen_requests_waking`] with a receiver that releases the registration on drop.
pub fn listen_requests_waking_guarded(
    app: &str,
    settings: &Path,
    wake: impl Fn() + Send + 'static,
) -> Option<Listener<Request>> {
    listen_checked_requests_guarded(app, settings, wake, |path| {
        path.metadata().is_ok_and(|m| m.is_file() || m.is_dir())
    })
}

#[cfg(test)]
fn listen_checked_requests(
    app: &str,
    settings: &Path,
    wake: impl Fn() + Send + 'static,
    exists: impl Fn(&Path) -> bool + Send + 'static,
) -> Option<Receiver<Request>> {
    listen_checked_requests_guarded(app, settings, wake, exists).map(Listener::unmanaged)
}

fn listen_checked_requests_guarded(
    app: &str,
    settings: &Path,
    wake: impl Fn() + Send + 'static,
    exists: impl Fn(&Path) -> bool + Send + 'static,
) -> Option<Listener<Request>> {
    listen_filtered(app, settings, wake, move |request| {
        (request.doc.is_some() || request.closed || request.unplace || exists(&request.path))
            .then_some(request)
    })
}

/// [`listen_requests_waking`] without a filesystem check. Do not register both on the same
/// settings. The caller decides what to do with a missing or otherwise unusable path.
pub fn listen_unresolved_requests_waking(
    app: &str,
    settings: &Path,
    wake: impl Fn() + Send + 'static,
) -> Option<Receiver<Request>> {
    listen_unresolved_requests_waking_guarded(app, settings, wake).map(Listener::unmanaged)
}

/// [`listen_unresolved_requests_waking`] with registration released on receiver drop.
pub fn listen_unresolved_requests_waking_guarded(
    app: &str,
    settings: &Path,
    wake: impl Fn() + Send + 'static,
) -> Option<Listener<Request>> {
    listen_filtered(app, settings, wake, Some)
}

/// How long a message's text may take to arrive, in all.
const READ_DEADLINE: Duration = Duration::from_secs(2);

/// The `n` bytes of text after a message, as UTF-8, or `None` when they do not arrive within
/// [`READ_DEADLINE`] or are not valid text. Runs on the listener thread, never the window's.
fn read_text(reader: &mut BufReader<Timed<'_, impl Transport>>, n: usize) -> Option<String> {
    let mut bytes = vec![0; n];
    let mut filled = 0;
    while filled < n {
        reader.get_ref().left().ok()?;
        match reader.read(&mut bytes[filled..]) {
            Ok(0) | Err(_) => return None,
            Ok(got) => filled += got,
        }
    }
    String::from_utf8(bytes).ok()
}

/// Binds the port and owns the registration until the listener exits. If a legacy
/// predecessor is detected, keep only the lifetime lock while waiting for it.
fn serve(
    app: &str,
    settings: &Path,
    dispatch: impl Fn(Pending, &Stop) -> bool + Send + 'static,
    clock: impl Clock + 'static,
) -> Option<Stop> {
    let (dir, mut registration) = endpoint::claim(settings, &clock)?;
    #[cfg(unix)]
    let old_port = legacy::snapshot(settings);
    let deferred = legacy::predecessor(settings, CONNECT);
    if deferred {
        registration.defer(&dir)?;
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).ok()?;
    let port = listener.local_addr().ok()?.port();
    let (stop, lifetime) = Stop::new(port, registration);
    let running = stop.clone();
    let app = app.to_string();
    let settings = settings.to_owned();
    let retire = move |settings: &Path| {
        #[cfg(unix)]
        if let Some(old_port) = old_port {
            record::retire_legacy(&port_file(settings), &old_port);
        }
        #[cfg(windows)]
        let _ = settings;
    };
    let run = move |record, _dir: Directory, clock: &dyn Clock| {
        let _lifetime = lifetime;
        receive(listener, &app, record, &running, dispatch, clock);
    };
    let start = if deferred {
        let pending = stop.clone();
        std::thread::Builder::new().spawn(move || {
            legacy::wait(&settings, &pending, &clock);
            if !pending.requested()
                && let Some(record) = pending.publish_deferred(&dir, &clock)
            {
                retire(&settings);
                run(record, dir, &clock);
            }
        })
    } else {
        let record = stop.publish(&dir)?;
        retire(&settings);
        std::thread::Builder::new().spawn(move || run(record, dir, &clock))
    };
    start.ok().map(|_| stop)
}

fn accept_next<T>(
    mut accept: impl FnMut() -> io::Result<T>,
    stopped: impl Fn() -> bool,
    mut pause: impl FnMut(Duration),
) -> Option<T> {
    while !stopped() {
        let connection = accept();
        if stopped() {
            return None;
        }
        match connection {
            Ok(stream) => return Some(stream),
            Err(e) if invalid_listener(&e) => return None,
            // Firewall, protocol and resource errors can affect just one connection.
            Err(_) => pause(POLL),
        }
    }
    None
}

fn invalid_listener(error: &io::Error) -> bool {
    #[cfg(unix)]
    return matches!(
        error.raw_os_error(),
        Some(libc::EBADF | libc::ENOTSOCK | libc::EINVAL)
    );
    #[cfg(windows)]
    {
        const WSAEBADF: i32 = 10009;
        const WSAEINVAL: i32 = 10022;
        const WSAENOTSOCK: i32 = 10038;
        matches!(
            error.raw_os_error(),
            Some(WSAEBADF | WSAEINVAL | WSAENOTSOCK)
        )
    }
}

/// The requests of one message, and whether it held a `?raw` line (see [`OK_RAW`]).
fn read_requests(
    reader: &mut BufReader<Timed<'_, impl Transport>>,
    app: &str,
) -> Option<(Vec<Request>, bool)> {
    let body = match wire::read_header(reader, app)? {
        wire::Header::Message(body) => body,
        wire::Header::Selection(requests, raw) => return Some((requests, raw)),
    };
    let raw = wire::has_raw(&body);
    let destinations = wire::bounded_destinations(&body)?;
    let text_len = wire::checked_text_length(&body)?;
    if text_len.is_some() && destinations != 1 {
        return None;
    }
    let mut requests = Request::parse(body.iter().map(String::as_str));
    if let Some(n) = text_len {
        let [request] = requests.as_mut_slice() else {
            return None;
        };
        let timed = reader.get_mut();
        timed.1 = timed.2.now() + READ_DEADLINE;
        request.text = Some(read_text(reader, n)?);
    }
    Some((requests, raw))
}

/// Authenticate, parse, and queue the message without resolving paths. A valid empty
/// launch is still acknowledged as a no-op. Exit when the receiver can no longer deliver.
fn receive(
    listener: TcpListener,
    app: &str,
    record: Record,
    stop: &Stop,
    dispatch: impl Fn(Pending, &Stop) -> bool,
    clock: &dyn Clock,
) {
    while let Some(stream) = accept_next(
        || listener.accept().map(|(stream, _)| stream),
        || stop.requested(),
        |delay| clock.pause(delay),
    ) {
        let end = clock.now() + READ_DEADLINE;
        let mut reader = BufReader::new(Timed(&stream, end, clock));
        let mut writer = Timed(&stream, end, clock);
        if wire::authenticate(&mut reader, &mut writer, &record.key).is_none() {
            continue;
        }
        let Some((requests, raw)) = read_requests(&mut reader, app) else {
            continue;
        };
        let pending = Pending::new(stream, requests, raw, Instant::now());
        if stop.requested() || !dispatch(pending, stop) {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_fixture::{
        alive, ask, deliver_request, forward, forward_request, hold_lock, listen,
        listen_requests_waking, listen_waking, lock_file, old_serve, wait_gone,
    };
    use super::*;

    const APP: &str = "test-app";

    #[test]
    fn port_file_keeps_the_old_decimal_port_path() {
        for settings in ["settings.ini", "profile/settings.ini"] {
            let settings = Path::new(settings);
            assert_eq!(
                port_file(settings),
                settings.with_file_name("instance.port")
            );
        }
    }

    #[test]
    fn a_restart_waits_for_the_old_instance_to_end() {
        let dir = std::env::temp_dir().join(format!("mdshared-wait-{}", std::process::id()));
        let settings = dir.join("settings.ini");
        _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let clock = timing_tests::ManualClock::new();
        assert!(
            wait_gone(&settings, Duration::from_secs(1), &clock),
            "none runs"
        );
        // An instance by hand: its port, its port file and its lock, which it lets go of later.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        std::fs::write(
            port_file(&settings),
            listener.local_addr().unwrap().port().to_string(),
        )
        .unwrap();
        let lock = hold_lock(&settings);
        assert!(
            !wait_gone(&settings, Duration::from_millis(150), &clock),
            "a running instance is waited for, not skipped"
        );
        let instance = std::sync::Mutex::new(Some((listener, lock)));
        let clock = clock.with_pause(move |clock, delay| {
            drop(instance.lock().unwrap().take().expect("one wait"));
            clock.advance(delay);
        });
        assert!(wait_gone(&settings, Duration::from_secs(10), &clock));
        // The ordinary launch that follows finds nothing to hand its files to.
        assert!(!forward(APP, &settings, &[]));
    }

    #[test]
    fn a_second_launch_reaches_the_first() {
        let dir = std::env::temp_dir().join(format!("mdshared-single-{}", std::process::id()));
        let settings = dir.join("settings.ini");
        assert!(!forward(APP, &settings, &[]), "nothing listens yet");
        let receiver = listen(APP, &settings).expect("listen");
        let file = dir.join("a.md");
        std::fs::write(&file, "# a\n").unwrap();
        assert!(forward(
            APP,
            &settings,
            &[file.clone(), dir.join("missing.md")]
        ));
        assert_eq!(receiver.recv_timeout(Duration::from_secs(2)).unwrap(), file);
        assert!(
            !forward("other-app", &settings, std::slice::from_ref(&file)),
            "another application's name is not accepted"
        );
        assert!(
            receiver.try_recv().is_err(),
            "a missing file is not forwarded"
        );
        _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_reaches_a_request_receiver_and_not_a_paths_one() {
        let dir = std::env::temp_dir().join(format!("mdshared-single-dir-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let requests = dir.join("requests.ini");
        let receiver = listen_requests_waking(APP, &requests, || {}).expect("listen");
        assert!(forward(APP, &requests, &[dir.join("sub")]));
        let got = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(got.path, dir.join("sub"));
        let paths = dir.join("paths.ini");
        let only = listen(APP, &paths).expect("listen");
        assert!(forward(APP, &paths, &[dir.join("sub")]));
        assert!(only.recv_timeout(Duration::from_millis(300)).is_err());
        _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_closed_reaches_a_request_receiver_though_its_file_is_gone_and_opens_nothing() {
        let dir =
            std::env::temp_dir().join(format!("mdshared-single-closed-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let settings = dir.join("settings.ini");
        let receiver = listen_requests_waking(APP, &settings, || {}).expect("listen");
        let request = Request {
            closed: true,
            ..Request::new(dir.join("deleted.md"))
        };
        assert_eq!(deliver_request(APP, &settings, &request), Delivery::Taken);
        let got = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(got.closed && got.follow && got.path == dir.join("deleted.md"));
        // A receiver that takes files only is not asked to open one that exists.
        let file = dir.join("a.md");
        std::fs::write(&file, "# a\n").unwrap();
        let paths = dir.join("paths.ini");
        let only = listen(APP, &paths).expect("listen");
        let request = Request {
            closed: true,
            ..Request::new(&file)
        };
        assert_eq!(deliver_request(APP, &paths, &request), Delivery::Taken);
        assert!(only.recv_timeout(Duration::from_millis(300)).is_err());
        _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unplace_reaches_a_request_receiver_though_it_names_no_file() {
        let dir =
            std::env::temp_dir().join(format!("mdshared-single-unplace-{}", std::process::id()));
        let settings = dir.join("settings.ini");
        let receiver = listen_requests_waking(APP, &settings, || {}).expect("listen");
        let request = Request {
            unplace: true,
            ..Request::default()
        };
        assert_eq!(
            deliver_request(APP, &settings, &request),
            Delivery::Taken,
            "answered ok"
        );
        let got = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(got.unplace && got.follow && got.path.as_os_str().is_empty());
        // A receiver that takes files only gets nothing.
        let paths = dir.join("paths.ini");
        let only = listen(APP, &paths).expect("listen");
        assert_eq!(deliver_request(APP, &paths, &request), Delivery::Taken);
        assert!(only.recv_timeout(Duration::from_millis(300)).is_err());
        _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn alive_is_a_bare_connection_that_changes_nothing() {
        let dir = std::env::temp_dir().join(format!("mdshared-alive-{}", std::process::id()));
        let settings = dir.join("settings.ini");
        assert!(!alive(&settings), "nothing listens yet");
        let receiver = listen(APP, &settings).expect("listen");
        assert!(alive(&settings));
        assert!(alive(&settings));
        // The listener took the connections for empty messages: nothing was delivered, and it
        // still serves the next real one.
        let file = dir.join("a.md");
        std::fs::write(&file, "# a\n").unwrap();
        assert!(forward(APP, &settings, std::slice::from_ref(&file)));
        assert_eq!(receiver.recv_timeout(Duration::from_secs(2)).unwrap(), file);
        assert!(receiver.try_recv().is_err());
        _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_old_receiver_ignores_text_and_does_nothing_with_it() {
        let dir = std::env::temp_dir().join(format!("mdshared-oldtext-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.md");
        std::fs::write(&file, "# a\n").unwrap();
        let (tx, rx) = channel();
        let port = old_serve("test-app", tx);
        // Small, larger than the old reader's buffer, and the cap. The bytes after the empty line
        // are never read by it. It must not deliver them as paths, and must not be broken by
        // them. What the sender sees is another matter: closing with bytes unread resets the
        // connection, so a large text may get "no" instead of "ok" (a small one, already in the
        // reader's buffer, gets "ok"). Either is an answer the editor treats as no live link.
        let mut answers = Vec::new();
        for size in [10, 4_000, 20_000, MAX_TEXT] {
            let mut request = Request::new(&file);
            request.text = Some("x".repeat(size));
            request.line = Some(3);
            answers.push(ask(port, &request.to_wire("test-app")));
        }
        eprintln!("old receiver answers for 10 B, 4 KB, 20 KB, 2 MiB: {answers:?}");
        assert!(answers[0], "a small text is answered");
        let mut off = Request::new(&file);
        off.live_off = true;
        assert!(ask(port, &off.to_wire("test-app")));
        // A text that looks like a message of its own is not read as one either.
        let mut tricky = Request::new(&file);
        tricky.text = Some(format!("test-app\n{}\n\n", file.display()));
        assert!(ask(port, &tricky.to_wire("test-app")));
        // Exactly one request per message, each the follow request itself, which the viewer of
        // that release treats as a follow: no raise, no open, and no text.
        let got: Vec<Request> = (0..6)
            .map(|_| rx.recv_timeout(Duration::from_secs(2)).unwrap())
            .collect();
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
        assert!(got.iter().all(|r| r.follow && r.path == file));
        assert!(got.iter().all(|r| r.text.is_none()));
        _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn text_arrives_with_its_request_and_only_within_the_cap() {
        let dir = std::env::temp_dir().join(format!("mdshared-text-{}", std::process::id()));
        let settings = dir.join("settings.ini");
        let receiver = listen_requests_waking(APP, &settings, || {}).expect("listen");
        let file = dir.join("a.md");
        std::fs::write(&file, "# a\n").unwrap();
        let mut request = Request::new(&file);
        request.text = Some("# live \u{e9}\u{1f600}\n".repeat(1000));
        request.line = Some(7);
        assert!(forward_request(APP, &settings, &request));
        let got = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(got.text, request.text);
        assert!(got.follow && got.line == Some(7));

        let mut off = Request::new(&file);
        off.live_off = true;
        assert!(forward_request(APP, &settings, &off));
        let got = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(got.live_off && got.follow && got.text.is_none());

        // The cap is exact: the largest passes, one byte more is refused unanswered.
        let mut big = Request::new(&file);
        big.text = Some("a".repeat(MAX_TEXT));
        assert!(forward_request(APP, &settings, &big));
        assert_eq!(
            receiver.recv_timeout(Duration::from_secs(2)).unwrap().text,
            big.text
        );
        big.text = Some("a".repeat(MAX_TEXT + 1));
        assert!(!forward_request(APP, &settings, &big));
        assert!(receiver.try_recv().is_err());

        // Text that is not UTF-8, or that is shorter than announced, delivers nothing.
        let port: u16 = std::fs::read_to_string(port_file(&settings))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let mut head = Request::new(&file);
        head.text = Some("abcd".into());
        let mut message = head.encode(APP).into_bytes();
        message.extend_from_slice(&[0xff, 0xfe, b'a', b'b']);
        assert!(!ask(port, &message));
        let mut message = head.encode(APP).into_bytes();
        message.extend_from_slice(b"ab");
        assert!(!ask(port, &message), "two bytes short, never completes");
        assert!(receiver.try_recv().is_err());
        // The listener is still serving.
        assert!(forward_request(APP, &settings, &Request::new(&file)));
        assert!(receiver.recv_timeout(Duration::from_secs(2)).is_ok());
        _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_round_trip_of_200_kb_is_quick() {
        let dir = std::env::temp_dir().join(format!("mdshared-rtt-{}", std::process::id()));
        let settings = dir.join("settings.ini");
        let receiver = listen_requests_waking(APP, &settings, || {}).expect("listen");
        let file = dir.join("a.md");
        std::fs::write(&file, "# a\n").unwrap();
        let mut request = Request::new(&file);
        request.text = Some("line of text\n".repeat(200 * 1024 / 13));
        let mut worst = Duration::ZERO;
        for _ in 0..20 {
            let t = std::time::Instant::now();
            assert!(forward_request(APP, &settings, &request));
            receiver.recv_timeout(Duration::from_secs(2)).unwrap();
            worst = worst.max(t.elapsed());
        }
        eprintln!("200 KB send + receive, worst of 20: {worst:?}");
        assert!(worst < Duration::from_millis(250));
        _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stale_port_file_does_not_cost_the_connection_timeout() {
        let dir = std::env::temp_dir().join(format!("mdshared-stale-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = dir.join("settings.ini");
        // What an instance that has exited leaves: its port, and a lock nobody holds.
        let free = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        std::fs::write(port_file(&settings), port.to_string()).unwrap();
        std::fs::write(lock_file(&settings), "").unwrap();
        let started = std::time::Instant::now();
        assert!(!forward(APP, &settings, &[]));
        if cfg!(windows) {
            assert!(
                started.elapsed() < Duration::from_millis(100),
                "{:?}",
                started.elapsed()
            );
        }
        _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_document_without_a_file_arrives_and_is_answered_as_understood() {
        let dir = std::env::temp_dir().join(format!("mdshared-doc-{}", std::process::id()));
        let settings = dir.join("settings.ini");
        let receiver = listen_requests_waking(APP, &settings, || {}).expect("listen");
        let show = Request {
            open: true,
            text: Some("# never saved \u{e9}\n".into()),
            line: Some(1),
            ..Request::document("mdedit-1-2", "Untitled 2")
        };
        assert_eq!(deliver_request(APP, &settings, &show), Delivery::Taken);
        let got = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(
            got, show,
            "nothing on disk is needed, and the path stays empty"
        );
        // An empty document is a text of no bytes.
        let empty = Request {
            text: Some(String::new()),
            ..Request::document("mdedit-1-2", "Untitled 2")
        };
        assert!(forward_request(APP, &settings, &empty));
        let got = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(got.follow && got.text.as_deref() == Some(""));
        // Saved: the file it became comes with the name it had.
        let file = dir.join("new.md");
        std::fs::write(&file, "# saved\n").unwrap();
        let saved = Request {
            follow: true,
            doc: Some("mdedit-1-2".into()),
            ..Request::new(&file)
        };
        assert_eq!(deliver_request(APP, &settings, &saved), Delivery::Taken);
        let got = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!((got.path, got.doc), (file.clone(), saved.doc.clone()));
        // A paths-only receiver never sees a document: there is no file in it.
        let dir2 = dir.join("paths");
        let settings2 = dir2.join("settings.ini");
        let paths = listen_waking(APP, &settings2, || {}).expect("listen");
        assert_eq!(deliver_request(APP, &settings2, &show), Delivery::Taken);
        assert!(paths.recv_timeout(Duration::from_millis(200)).is_err());
        // Nobody there.
        let nobody = dir.join("none").join("settings.ini");
        assert_eq!(deliver_request(APP, &nobody, &show), Delivery::Nobody);
        assert_eq!(
            deliver_request(APP, &nobody, &Request::new(&file)),
            Delivery::Nobody
        );
        _ = std::fs::remove_dir_all(&dir);
    }

    // The raw legacy probe and the authenticated copy of the same payload reader
    // check the old acknowledgement semantics, not interoperability with legacy transport.
    #[test]
    fn an_old_receiver_does_nothing_with_a_document_and_the_sender_can_tell() {
        let dir = std::env::temp_dir().join(format!("mdshared-olddoc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = dir.join("settings.ini");
        let (tx, rx) = channel();
        let port = old_serve("test-app", tx);
        std::fs::write(port_file(&settings), port.to_string()).unwrap();
        let _lock = hold_lock(&settings);
        let show = Request {
            open: true,
            text: Some("# never saved\n".into()),
            ..Request::document("mdedit-1-2", "Untitled 2")
        };
        // It answers `ok` as it does to anything, having found no file to open.
        assert!(ask(port, &show.to_wire("test-app")));
        assert_eq!(
            deliver_request("test-app", &settings, &show),
            Delivery::Older
        );
        assert!(!forward_request("test-app", &settings, &show));
        let off = Request {
            live_off: true,
            ..Request::document("mdedit-1-2", "Untitled 2")
        };
        assert_eq!(
            deliver_request("test-app", &settings, &off),
            Delivery::Older
        );
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
        // A request for a file is taken by it as before.
        let file = dir.join("a.md");
        std::fs::write(&file, "# a\n").unwrap();
        assert_eq!(
            deliver_request("test-app", &settings, &Request::new(&file)),
            Delivery::Taken
        );
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap().path, file);
        _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
#[path = "single/overlap_tests.rs"]
mod overlap_tests;

#[cfg(test)]
mod timing_tests;

#[cfg(test)]
mod raw_tests;

#[cfg(test)]
mod test_fixture;
