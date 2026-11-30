//! The client side of `mdview-engine`: one shared, lazy engine process.
//!
//! The first SVG starts the engine; later jobs reuse it, so the process keeps its font database
//! warm. The engine exits by itself after 10 s without a job, and a failed write or a per-job
//! deadline kills the process and forgets it, so the next job starts a fresh one. A broken or slow
//! rasterizer therefore costs a placeholder, never the viewer.
//!
//! Applications use the binary beside their executable or an explicit absolute override: one set
//! in code with [`set_engine_path`], or `MDV_ENGINE` in a debug build or after [`allow_engine_env`].
//!
//! Each engine limits its own memory ([`set_engine_memory_limit`]; 1 GiB unless the application
//! says otherwise). A job beyond it ends the engine or fails, which comes back here as a closed
//! pipe or a failed reply: a placeholder, like a deadline.

use crate::image::{DecodedImage, MAX_BYTES, MAX_PIXELS};
use mdshared_md_engine_proto::{
    KIND_MATH, KIND_MERMAID, KIND_SVG, KIND_SVG_AT, MAX_REPLY, MAX_REQUEST, MEMORY_LIMIT_ARG,
    Request, STATUS_OK, math_payload, mermaid_payload, read_reply, svg_at_payload, write_request,
};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// The plan's per-job deadline. A slow SVG is a placeholder, not a frozen window.
const DEADLINE: Duration = Duration::from_secs(5);

/// One retry covers the engine having exited between jobs (its idle timeout): the write fails
/// immediately and a fresh process takes the job. A deadline does not retry, because a file that
/// hangs the rasterizer would hang it again.
const ATTEMPTS: usize = 2;

/// The live engine, if there is one. The worker thread owns the pipes; this keeps the sender and a
/// handle for killing the process.
static SHARED: Mutex<Option<Handle>> = Mutex::new(None);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static STARTS: AtomicU64 = AtomicU64::new(0);
/// The memory limit given to each engine started from now on, in bytes; 0 for the engine's own
/// default.
static MEMORY_LIMIT: AtomicU64 = AtomicU64::new(0);

/// Sets the memory limit, in bytes, of each engine process started after this call (one that
/// runs already keeps its own until it exits, at most 10 s after its last job). The engine holds
/// its private memory to it (a job object on Windows, `RLIMIT_DATA` on Linux; on macOS it is
/// set but bounds nothing in practice), and a job that needs more becomes a placeholder.
///
/// 0 returns to the engine's default, `mdshared_md_engine_proto::DEFAULT_MEMORY_LIMIT` (1 GiB;
/// a document with dozens of diagrams peaked under 100 MB, the largest raster allowed near
/// 360 MB). A value below `MIN_MEMORY_LIMIT` (64 MiB) is raised to it by the engine;
/// `u64::MAX` is no limit in practice.
pub fn set_engine_memory_limit(bytes: u64) {
    MEMORY_LIMIT.store(bytes, Ordering::Relaxed);
}

/// The engine's argument for a limit of `bytes`, or `None` for its default.
fn memory_limit_arg(bytes: u64) -> Option<String> {
    (bytes != 0).then(|| format!("{MEMORY_LIMIT_ARG}{bytes}"))
}

struct Job {
    kind: u32,
    payload: Vec<u8>,
    reply: Sender<Option<Reply>>,
}

type Reply = mdshared_md_engine_proto::Reply;

#[derive(Clone)]
struct Handle {
    id: u64,
    tx: Sender<Job>,
    child: Arc<Mutex<Child>>,
}

fn shared() -> MutexGuard<'static, Option<Handle>> {
    SHARED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Starts one engine and its worker thread.
fn connect() -> Option<Handle> {
    let engine = engine_path()?;
    let mut command = Command::new(engine);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(arg) = memory_limit_arg(MEMORY_LIMIT.load(Ordering::Relaxed)) {
        command.arg(arg);
    }
    // The engine is a console program. Started from a GUI shell without this, Windows gives it a
    // new console, and with Windows Terminal as the default terminal that handoff can take longer
    // than the 5 s deadline, so the first diagram on a page became a placeholder.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().ok()?;
    let stdin = child.stdin.take()?;
    let stdout = child.stdout.take()?;
    let child = Arc::new(Mutex::new(child));
    let worker_child = child.clone();
    let (tx, jobs) = mpsc::channel();
    std::thread::spawn(move || worker(stdin, stdout, worker_child, jobs));
    STARTS.fetch_add(1, Ordering::Relaxed);
    Some(Handle {
        id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
        tx,
        child,
    })
}

/// Serves jobs in order over one pipe pair. On the first protocol or pipe error it answers `None`
/// and exits, which also closes stdin so the engine can go.
fn worker(
    mut stdin: ChildStdin,
    stdout: ChildStdout,
    child: Arc<Mutex<Child>>,
    jobs: mpsc::Receiver<Job>,
) {
    let mut stdout = std::io::BufReader::new(stdout);
    while let Ok(job) = jobs.recv() {
        let result = (|| -> io::Result<Reply> {
            write_request(
                &mut stdin,
                &Request {
                    kind: job.kind,
                    payload: job.payload,
                },
            )?;
            read_reply(&mut stdout)
        })();
        let ok = result.is_ok();
        let _ = job.reply.send(result.ok());
        if !ok {
            break;
        }
    }
    drop(stdin);
    // Reap the process we were talking to, whether it exited on its own or was killed.
    if let Ok(mut child) = child.lock() {
        let _ = child.wait();
    }
}

fn kill(handle: &Handle) {
    if let Ok(mut child) = handle.child.lock() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Forgets the shared engine, but only if it is still the one this caller was using: another
/// thread may already have replaced it.
fn invalidate(handle: &Handle) {
    let mut slot = shared();
    if slot.as_ref().is_some_and(|current| current.id == handle.id) {
        *slot = None;
    }
}

/// Renders SVG bytes through the shared engine. `None` when the engine is missing, times out,
/// fails, or returns something the image cache cannot use.
pub fn render_svg(bytes: &[u8]) -> Option<DecodedImage> {
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let reply = submit(KIND_SVG, bytes.to_vec())?;
    decode(reply)
}

/// Renders SVG bytes at `scale` device pixels per SVG unit, so a vector image is drawn sharp at
/// the device scale rather than stretched from its natural size.
pub fn render_svg_at(bytes: &[u8], scale: f32) -> Option<DecodedImage> {
    if !scale.is_finite() || scale < 0.05 || scale > 8.0 || bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let reply = submit(KIND_SVG_AT, svg_at_payload(scale, bytes))?;
    decode(reply)
}

/// Renders a TeX formula. `font_size` is device pixels per em; `display` asks for display style,
/// otherwise inline text style. `color` is RGB, because the theme's text colour is the formula's.
pub fn render_math(
    source: &str,
    display: bool,
    font_size: f32,
    color: [u8; 3],
) -> Option<DecodedImage> {
    if !font_size.is_finite()
        || font_size < 4.0
        || font_size > 512.0
        || source.len() > MAX_REQUEST as usize - 8
    {
        return None;
    }
    let reply = submit(KIND_MATH, math_payload(font_size, display, color, source))?;
    decode(reply)
}

/// Renders a Mermaid diagram. `scale` is device pixels per SVG unit; the renderer asks for twice
/// its own scale and halves the box, as it does for math.
pub fn render_mermaid(source: &str, scale: f32, dark: bool) -> Option<DecodedImage> {
    if !scale.is_finite() || scale < 0.1 || scale > 8.0 || source.len() > MAX_REQUEST as usize - 8 {
        return None;
    }
    let reply = submit(KIND_MERMAID, mermaid_payload(scale, dark, source))?;
    decode(reply)
}

fn submit(kind: u32, payload: Vec<u8>) -> Option<mdshared_md_engine_proto::Reply> {
    for _ in 0..ATTEMPTS {
        let handle = {
            let mut slot = shared();
            if slot.is_none() {
                *slot = connect();
            }
            slot.clone()?
        };
        let (sender, receiver) = mpsc::channel();
        let job = Job {
            kind,
            payload: payload.clone(),
            reply: sender,
        };
        if handle.tx.send(job).is_err() {
            // The worker is gone; the next attempt starts a new engine.
            invalidate(&handle);
            continue;
        }
        match receiver.recv_timeout(DEADLINE) {
            Ok(Some(reply)) => return Some(reply),
            // An engine that died between jobs, or one the worker lost: retry once.
            Ok(None) | Err(RecvTimeoutError::Disconnected) => {
                invalidate(&handle);
            }
            Err(RecvTimeoutError::Timeout) => {
                kill(&handle);
                invalidate(&handle);
                return None;
            }
        }
    }
    None
}

fn decode(reply: Reply) -> Option<DecodedImage> {
    let area = u64::from(reply.width) * u64::from(reply.height);
    if reply.status != STATUS_OK
        || !(1..=MAX_PIXELS).contains(&area)
        || reply.rgba.len() as u64 > MAX_REPLY
        || reply.rgba.len() as u64 != area * 4
    {
        return None;
    }
    Some(DecodedImage {
        width: reply.width,
        height: reply.height,
        baseline: reply.baseline,
        rgba: reply.rgba,
    })
}

/// Where another program that draws pages with this crate finds the engine (the one installed
/// beside mdview): set once, before the first formula or diagram, it wins over the search.
static ENGINE_AT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Sets the engine binary for this process, as [`ENGINE_AT`] says. The path must be absolute;
/// an invalid override leaves the engine unavailable. Later calls do nothing.
pub fn set_engine_path(path: PathBuf) {
    let _ = ENGINE_AT.set(path);
}

/// Whether a release build reads `MDV_ENGINE`: off until [`allow_engine_env`].
static ENGINE_ENV_ALLOWED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Lets this process's release build take the engine from the absolute path in the
/// `MDV_ENGINE` environment variable, as a debug build always does. A program calls it when the
/// variable comes from something it trusts: a parent program that starts it with the variable
/// set for its child (mdedit starting `mdview --preview-server`), or a flag the person typed.
/// Without it a release build ignores the variable, so one left in the environment, or set by
/// another program, cannot choose the executable a document's formulas and diagrams are handed
/// to. [`set_engine_path`] still wins over the variable. It cannot be taken back.
pub fn allow_engine_env() {
    ENGINE_ENV_ALLOWED.store(true, Ordering::Relaxed);
}

/// The path in `MDV_ENGINE`, when this build honours it: a debug build, or a release build
/// after [`allow_engine_env`].
fn engine_env() -> Option<PathBuf> {
    let honoured = cfg!(debug_assertions) || ENGINE_ENV_ALLOWED.load(Ordering::Relaxed);
    honoured
        .then(|| std::env::var_os("MDV_ENGINE").map(PathBuf::from))
        .flatten()
}

fn engine_path() -> Option<PathBuf> {
    let override_path = ENGINE_AT.get().cloned().or_else(engine_env);
    let exe = std::env::current_exe().ok();
    discover(exe.as_deref(), override_path, cfg!(test), Path::is_file)
}

fn discover(
    exe: Option<&Path>,
    override_path: Option<PathBuf>,
    unit_test: bool,
    exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    if let Some(path) = override_path {
        return (path.is_absolute() && exists(&path)).then_some(path);
    }
    let mut directory = exe?.parent()?.to_path_buf();
    let name = if cfg!(windows) {
        "mdview-engine.exe"
    } else {
        "mdview-engine"
    };
    for _ in 0..6 {
        let sibling = directory.join(name);
        if exists(&sibling) {
            return Some(sibling);
        }
        if !unit_test {
            break;
        }
        let target = directory.join("target").join("release").join(name);
        if exists(&target) {
            return Some(target);
        }
        if !directory.pop() {
            break;
        }
    }
    None
}

#[cfg(test)]
pub(crate) fn engine_starts() -> u64 {
    STARTS.load(Ordering::Relaxed)
}

/// Stops the shared engine, for tests that need a known start.
#[cfg(test)]
fn reset_engine() {
    let handle = shared().take();
    if let Some(handle) = handle {
        kill(&handle);
    }
}

/// Tests that use the engine share a process and a global slot, so they cannot run
/// concurrently: each holds this while it does.
#[cfg(test)]
pub(crate) static TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn production_discovery_checks_only_the_sibling_or_an_absolute_override() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let exe = root.join("install/viewer");
        let name = if cfg!(windows) {
            "mdview-engine.exe"
        } else {
            "mdview-engine"
        };
        let ancestor = root.join(name);
        let sibling = exe.with_file_name(name);
        assert_eq!(discover(Some(&exe), None, false, |p| p == ancestor), None);
        assert_eq!(
            discover(Some(&exe), None, true, |p| p == ancestor),
            Some(ancestor.clone())
        );
        assert_eq!(
            discover(Some(&exe), None, false, |p| p == sibling),
            Some(sibling)
        );
        assert_eq!(
            discover(Some(&exe), Some(ancestor.clone()), false, |p| p == ancestor),
            Some(ancestor)
        );
        assert_eq!(
            discover(Some(&exe), Some(name.into()), false, |_| panic!(
                "relative path was probed"
            )),
            None
        );
    }

    #[test]
    fn a_release_build_reads_mdv_engine_only_once_it_is_allowed() {
        // Read without the variable's value: whether it is honoured is the whole question. The
        // call cannot be taken back, so this is the only test that makes it.
        let before = ENGINE_ENV_ALLOWED.load(Ordering::Relaxed);
        let honoured = || cfg!(debug_assertions) || ENGINE_ENV_ALLOWED.load(Ordering::Relaxed);
        assert_eq!(honoured(), cfg!(debug_assertions) || before);
        if !honoured() {
            assert_eq!(engine_env(), None, "a release build ignores MDV_ENGINE");
        }
        allow_engine_env();
        assert!(honoured());
        assert_eq!(
            engine_env(),
            std::env::var_os("MDV_ENGINE").map(PathBuf::from)
        );
    }

    #[test]
    fn the_memory_limit_is_passed_as_an_argument_and_zero_is_the_default() {
        assert_eq!(memory_limit_arg(0), None);
        assert_eq!(
            memory_limit_arg(512 << 20).as_deref(),
            Some("--memory-limit=536870912")
        );
        assert_eq!(
            mdshared_md_engine_proto::memory_limit_from_args(memory_limit_arg(512 << 20)),
            512 << 20
        );
        assert_eq!(
            mdshared_md_engine_proto::memory_limit_from_args(memory_limit_arg(0)),
            mdshared_md_engine_proto::DEFAULT_MEMORY_LIMIT
        );
    }

    #[test]
    fn a_job_beyond_the_engines_memory_limit_is_a_placeholder_not_a_hang() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if engine_path().is_none() {
            eprintln!("skipping: no mdview-engine beside the test binary");
            return;
        }
        // The largest raster allowed, blurred: about 360 MB at its peak.
        let huge = b"<svg xmlns='http://www.w3.org/2000/svg' width='4800' height='4800'>\
            <filter id='b'><feGaussianBlur stdDeviation='30'/></filter>\
            <rect width='4800' height='4800' fill='red'/>\
            <circle cx='2400' cy='2400' r='2000' fill='blue' filter='url(#b)'/></svg>";
        reset_engine();
        set_engine_memory_limit(128 << 20);
        let started = Instant::now();
        let limited = render_svg(huge);
        let took = started.elapsed();
        // The badge still draws under the small limit, in a fresh engine if the last one ended.
        let badge_image = render_svg(badge());
        set_engine_memory_limit(0);
        reset_engine();
        eprintln!("engine: the huge job under 128 MiB gave up after {took:?}");
        // macOS does not enforce the limit, so there the job runs to the end and may take longer
        // than the deadline on a slow machine; only the other systems are held to both.
        if !cfg!(target_os = "macos") {
            assert!(
                took < DEADLINE,
                "the limit should end the job before the deadline"
            );
            assert!(limited.is_none(), "drawn beyond the limit");
        }
        assert!(
            badge_image.is_some(),
            "a small job runs under the small limit"
        );
        let started = Instant::now();
        let image = render_svg(huge);
        let took = started.elapsed();
        match image {
            Some(image) => assert_eq!((image.width, image.height), (4800, 4800)),
            // macOS enforces no limit, so the job runs to the end; on the slow Intel runner that
            // is past the 5 s deadline (the 128 MiB run above gave up at it too). A failure that
            // late is the deadline, not memory; an earlier one still fails the test.
            None if cfg!(target_os = "macos") && took >= DEADLINE => {
                eprintln!("engine: the huge job under the default limit outlived the deadline");
            }
            None => panic!("the default limit draws it (failed after {took:?})"),
        }
    }

    #[test]
    fn engine_reply_dimensions_are_bounded_before_multiplying_by_four() {
        assert!(
            decode(Reply {
                status: STATUS_OK,
                width: u32::MAX,
                height: u32::MAX,
                baseline: 0,
                rgba: vec![],
            })
            .is_none()
        );
    }

    fn badge() -> &'static [u8] {
        include_bytes!("../../../fixtures/md/assets/badge.svg")
    }

    #[test]
    fn a_missing_engine_is_not_an_error() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // When the workspace build is present a garbage job fails cleanly; when it is absent the
        // search returns nothing. Either way there is no panic and no image.
        assert!(render_svg(b"not an svg").is_none());
    }

    #[test]
    fn a_formula_comes_back_with_a_baseline() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if engine_path().is_none() {
            eprintln!("skipping: no mdview-engine beside the test binary");
            return;
        }
        let image = render_math("x_i^2 + 1", false, 32.0, [0, 0, 0]).expect("the formula renders");
        assert!(image.width > 10 && image.height > 10);
        assert_eq!(
            image.rgba.len(),
            image.width as usize * image.height as usize * 4
        );
        assert!(
            image.baseline > 0 && image.baseline <= image.height,
            "baseline {} in {} px",
            image.baseline,
            image.height
        );
        assert!(
            image.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0),
            "the raster has ink"
        );
    }

    #[test]
    fn a_diagram_comes_back() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if engine_path().is_none() {
            eprintln!("skipping: no mdview-engine beside the test binary");
            return;
        }
        let image = render_mermaid("flowchart LR\n A[Start] --> B[Done]", 2.0, false)
            .expect("the diagram renders");
        assert!(image.width > 100 && image.height > 30);
        assert!(
            image.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0),
            "the raster has ink"
        );
    }

    #[test]
    fn two_jobs_share_one_engine() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if engine_path().is_none() {
            eprintln!("skipping: no mdview-engine beside the test binary");
            return;
        }
        reset_engine();
        let before = engine_starts();
        let first = Instant::now();
        let image = render_svg(badge()).expect("the first job renders");
        let first_ms = first.elapsed().as_secs_f64() * 1000.0;
        assert_eq!((image.width, image.height), (180, 28));
        let second = Instant::now();
        let image = render_svg(badge()).expect("the second job renders");
        let second_ms = second.elapsed().as_secs_f64() * 1000.0;
        assert_eq!((image.width, image.height), (180, 28));
        assert_eq!(
            engine_starts() - before,
            1,
            "both jobs used one engine process"
        );
        eprintln!("engine: first job {first_ms:.1} ms, second {second_ms:.1} ms, one start");
        assert!(
            second_ms < first_ms,
            "the reused engine should skip startup: {first_ms:.1} vs {second_ms:.1} ms"
        );
    }

    #[test]
    #[ignore = "waits out the engine's 10 s idle window"]
    fn an_idle_engine_is_replaced_by_the_next_job() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if engine_path().is_none() {
            eprintln!("skipping: no mdview-engine beside the test binary");
            return;
        }
        reset_engine();
        render_svg(badge()).expect("the engine starts for the first job");
        let before = engine_starts();
        // The engine exits after ten seconds without a request; its stdin closes under the worker.
        std::thread::sleep(Duration::from_secs(11));
        let started = Instant::now();
        let image = render_svg(badge()).expect("a fresh engine serves the job after idle");
        assert_eq!((image.width, image.height), (180, 28));
        assert_eq!(
            engine_starts() - before,
            1,
            "the idle process was replaced exactly once"
        );
        eprintln!(
            "engine: after 11 s idle the next job took {:.1} ms and started one process",
            started.elapsed().as_secs_f64() * 1000.0
        );
    }

    #[test]
    #[ignore = "waits out the 5 s deadline"]
    fn a_stalled_engine_is_killed_and_the_next_job_starts_fresh() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if engine_path().is_none() {
            eprintln!("skipping: no mdview-engine beside the test binary");
            return;
        }
        reset_engine();
        // An engine built with the `test-hooks` feature honours MDV_ENGINE_STALL by hanging every
        // job, which is how this test hangs one without a special job kind in the protocol. Build
        // it so first: `cargo build --release -p mdshared-md-engine --features test-hooks`.
        unsafe { std::env::set_var("MDV_ENGINE_STALL", "1") };
        let started = Instant::now();
        let stalled = render_svg(badge());
        let waited = started.elapsed();
        unsafe { std::env::remove_var("MDV_ENGINE_STALL") };
        assert!(
            stalled.is_none(),
            "a stalled job becomes a placeholder (is the engine built with --features test-hooks?)"
        );
        assert!(
            waited >= Duration::from_secs(4) && waited < Duration::from_secs(8),
            "the deadline took {waited:?}"
        );
        let started = Instant::now();
        let image = render_svg(badge()).expect("a fresh engine serves the next job");
        let respawned = started.elapsed();
        assert_eq!((image.width, image.height), (180, 28));
        eprintln!(
            "engine: stalled job gave up after {:.1} ms, respawn took {:.1} ms",
            waited.as_secs_f64() * 1000.0,
            respawned.as_secs_f64() * 1000.0
        );
    }
}
