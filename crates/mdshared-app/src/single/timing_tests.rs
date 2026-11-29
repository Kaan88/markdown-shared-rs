//! Drive the registration and socket deadlines without waiting for time to pass.

use super::*;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub(super) struct ManualClock(Arc<Mutex<Instant>>);

impl ManualClock {
    pub(super) fn new() -> Self {
        Self(Arc::new(Mutex::new(Instant::now())))
    }

    pub(super) fn advance(&self, delay: Duration) {
        *self.0.lock().unwrap() += delay;
    }

    pub(super) fn with_pause(self, pause: impl Fn(&Self, Duration) + Send + Sync) -> impl Clock {
        struct Pausing<F>(ManualClock, F);
        impl<F: Fn(&ManualClock, Duration) + Send + Sync> Clock for Pausing<F> {
            fn now(&self) -> Instant {
                self.0.now()
            }
            fn pause(&self, delay: Duration) {
                self.1(&self.0, delay);
            }
        }
        Pausing(self, pause)
    }
}

impl Clock for ManualClock {
    fn now(&self) -> Instant {
        *self.0.lock().unwrap()
    }
    fn pause(&self, delay: Duration) {
        self.advance(delay);
    }
}

pub(super) fn listen_on(
    app: &str,
    settings: &Path,
    clock: impl Clock + 'static,
) -> Listener<Request> {
    let (sender, receiver) = channel();
    let dispatch = delivery::filtered(sender, || {}, Some).unwrap();
    let stop = serve(app, settings, dispatch, clock).unwrap();
    Listener {
        receiver,
        registration: ListenerGuard(Some(stop)),
    }
}

pub(super) fn await_publication(listener: &Listener<Request>) {
    // The socket is bound during the deferral but the worker only answers once
    // publication is complete. An authentication challenge sends no user data.
    let stop = listener.registration.0.as_ref().unwrap();
    let mut stream = connect(stop.port(), CONNECT).unwrap();
    stream.set_read_timeout(Some(READ_DEADLINE)).unwrap();
    stream.write_all(&[0; 32]).unwrap();
    stream.read_exact(&mut [0; 64]).unwrap();
}

struct Script<'a> {
    chunks: std::slice::Iter<'a, (Duration, &'a [u8])>,
    clock: &'a ManualClock,
}

#[test]
fn the_acknowledgement_budget_scales_only_for_large_selections_and_is_bounded() {
    assert_eq!(ack_budget(0), Duration::from_secs(2));
    assert_eq!(ack_budget(256), Duration::from_secs(2));
    assert_eq!(ack_budget(257), Duration::from_millis(2_001));
    assert_eq!(ack_budget(1_256), Duration::from_secs(3));
    assert_eq!(ack_budget(usize::MAX), Duration::from_secs(10));
}

impl Transport for Script<'_> {
    fn read_for(&mut self, out: &mut [u8], left: Duration) -> io::Result<usize> {
        let &(gap, bytes) = self.chunks.next().expect("a scheduled read");
        self.clock.advance(gap.min(left));
        if gap >= left {
            return Err(io::ErrorKind::TimedOut.into());
        }
        out[..bytes.len()].copy_from_slice(bytes);
        Ok(bytes.len())
    }

    fn write_for(&mut self, _: &[u8], _: Duration) -> io::Result<usize> {
        unreachable!("read only")
    }
}

#[test]
fn the_receiver_allows_slow_progress_in_both_the_header_and_text_phases() {
    let step = Duration::from_millis(1100);
    let chunks = [
        (Duration::ZERO, b"app\n?doc=one\n?text=4\n".as_slice()),
        (step, b"\nno"),
        (step, b"te"),
    ];
    let clock = ManualClock::new();
    let mut reader = BufReader::new(Timed(
        Script {
            chunks: chunks.iter(),
            clock: &clock,
        },
        clock.now() + READ_DEADLINE,
        &clock,
    ));
    let (requests, _) = read_requests(&mut reader, "app").unwrap();
    assert_eq!(requests[0].text.as_deref(), Some("note"));
}

#[test]
fn header_progress_does_not_extend_the_overall_read_deadline() {
    let step = Duration::from_millis(750);
    let chunks = [
        (Duration::ZERO, b"app\n?doc=late\n".as_slice()),
        (step, b"?title=still\n"),
        (step, b"?from=progress\n"),
        (step, b"\n"),
    ];
    let clock = ManualClock::new();
    let start = clock.now();
    let mut reader = BufReader::new(Timed(
        Script {
            chunks: chunks.iter(),
            clock: &clock,
        },
        start + READ_DEADLINE,
        &clock,
    ));
    assert!(read_requests(&mut reader, "app").is_none());
    assert_eq!(clock.now() - start, READ_DEADLINE);
}
