//! The engine limits its own memory: a job that needs more than the limit ends in a failed reply
//! or a closed pipe within moments, never a hang, and the same job fits under the default limit.

use mdshared_md_engine_proto::{
    KIND_SVG, MEMORY_LIMIT_ARG, Reply, Request, STATUS_OK, read_reply, write_request,
};
use std::io::{BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The largest raster the engine draws (4,800 by 4,800, 23 M pixels), blurred: about 360 MB at
/// its peak on Windows 11.
const HUGE: &[u8] = b"<svg xmlns='http://www.w3.org/2000/svg' width='4800' height='4800'>\
<filter id='b'><feGaussianBlur stdDeviation='30'/></filter>\
<rect width='4800' height='4800' fill='red'/>\
<circle cx='2400' cy='2400' r='2000' fill='blue' filter='url(#b)'/></svg>";

const SMALL: &[u8] = b"<svg xmlns='http://www.w3.org/2000/svg' width='40' height='20'>\
<rect width='40' height='20' fill='green'/></svg>";

/// What came back for one job: a reply, or the end of the pipe (`None`).
enum Outcome {
    Reply(Reply),
    Closed,
}

struct Engine {
    child: Child,
    stdin: std::process::ChildStdin,
    replies: mpsc::Receiver<Option<Reply>>,
}

fn start(limit: Option<u64>) -> Engine {
    let mut command = Command::new(env!("CARGO_BIN_EXE_mdview-engine"));
    if let Some(limit) = limit {
        command.arg(format!("{MEMORY_LIMIT_ARG}{limit}"));
    }
    // Without the error mode of whatever runs the test: one that turns crash reports off already
    // would hide an engine that does not do so itself.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_DEFAULT_ERROR_MODE: u32 = 0x0400_0000;
        command.creation_flags(CREATE_DEFAULT_ERROR_MODE);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start the engine");
    let stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let (tx, replies) = mpsc::channel();
    std::thread::spawn(move || {
        loop {
            let reply = read_reply(&mut stdout).ok();
            let end = reply.is_none();
            if tx.send(reply).is_err() || end {
                break;
            }
        }
    });
    Engine {
        child,
        stdin,
        replies,
    }
}

impl Engine {
    fn job(&mut self, svg: &[u8]) -> Outcome {
        let written = write_request(
            &mut self.stdin,
            &Request {
                kind: KIND_SVG,
                payload: svg.to_vec(),
            },
        )
        .and_then(|_| self.stdin.flush());
        if written.is_err() {
            return Outcome::Closed;
        }
        match self.replies.recv_timeout(Duration::from_secs(20)) {
            Ok(Some(reply)) => Outcome::Reply(reply),
            Ok(None) | Err(mpsc::RecvTimeoutError::Disconnected) => Outcome::Closed,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let _ = self.child.kill();
                panic!("the engine neither answered nor ended within 20 s");
            }
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn a_job_beyond_the_memory_limit_fails_cleanly_and_the_same_job_fits_the_default() {
    let limit = 128 << 20;
    let mut engine = start(Some(limit));
    // An ordinary job runs under the small limit.
    match engine.job(SMALL) {
        Outcome::Reply(reply) => assert_eq!(reply.status, STATUS_OK),
        Outcome::Closed => panic!("a small job ended the engine under a 128 MiB limit"),
    }
    let began = Instant::now();
    let outcome = engine.job(HUGE);
    let took = began.elapsed();
    eprintln!(
        "the huge job under 128 MiB: {:?} after {took:?}",
        describe(&outcome)
    );
    if cfg!(target_os = "macos") {
        // RLIMIT_DATA bounds nothing that macOS's allocator does; only "no hang" holds there.
    } else {
        match outcome {
            Outcome::Reply(reply) => assert_ne!(reply.status, STATUS_OK, "drawn beyond the limit"),
            Outcome::Closed => {
                let status = engine.child.wait().unwrap();
                assert!(!status.success(), "the engine ended with {status:?}");
                // Windows Error Reporting, where it is on, would hold the pipe for about 3 s.
                #[cfg(windows)]
                assert!(took < Duration::from_secs(2), "held for {took:?}");
            }
        }
    }
    drop(engine);

    // The same job with the default limit is drawn.
    let mut engine = start(None);
    let began = Instant::now();
    let outcome = engine.job(HUGE);
    let took = began.elapsed();
    match outcome {
        Outcome::Reply(reply) => {
            assert_eq!(reply.status, STATUS_OK);
            assert_eq!((reply.width, reply.height), (4800, 4800));
        }
        // macOS enforces no limit, so the job runs to the end; on the slow Intel runner that is
        // past the engine's 6 s watchdog, which exits with code 3. Only that end is allowed
        // there: an allocation failure dies another way and still fails the test.
        Outcome::Closed
            if cfg!(target_os = "macos") && engine.child.wait().unwrap().code() == Some(3) =>
        {
            eprintln!("the huge job under the default limit outlived the watchdog: {took:?}");
        }
        Outcome::Closed => {
            panic!("the huge job ended the engine under the default limit after {took:?}")
        }
    }
}

/// Whether the stack ends before the parser's own limit on nesting depends on the build, so a
/// failed reply is as good as an end; neither may keep the viewer waiting.
#[cfg(windows)]
#[test]
fn a_picture_nested_too_deep_fails_at_once() {
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='9' height='9'>{}<rect width='9' height='9'/>{}</svg>",
        "<g opacity='.5'>".repeat(800),
        "</g>".repeat(800)
    );
    let mut engine = start(None);
    let began = Instant::now();
    let outcome = engine.job(svg.as_bytes());
    let took = began.elapsed();
    eprintln!("800 deep: {:?} after {took:?}", describe(&outcome));
    assert!(took < Duration::from_secs(2), "held for {took:?}");
}

fn describe(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Reply(reply) => format!("reply with status {}", reply.status),
        Outcome::Closed => "closed pipe".to_string(),
    }
}
