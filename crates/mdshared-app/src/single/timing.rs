//! Clock and bounded waits for registration and the wire. Tests advance the clock
//! themselves; socket timeouts still bound an actual blocking system call.

use super::POLL;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

pub(super) trait Clock: Send + Sync {
    fn now(&self) -> Instant;
    fn pause(&self, delay: Duration);
}

pub(super) struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn pause(&self, delay: Duration) {
        std::thread::sleep(delay);
    }
}

pub(super) fn retry_at(now: Instant, end: Instant, pause: impl FnOnce(Duration)) -> bool {
    let left = end.saturating_duration_since(now);
    if left.is_zero() {
        return false;
    }
    pause(left.min(POLL));
    true
}

/// Keep the two-second budget for an ordinary header. Large selections give the
/// ordered filesystem worker one more millisecond per extra path, up to ten seconds in all.
pub(super) fn ack_budget(paths: usize) -> Duration {
    Duration::from_millis(2_000 + paths.saturating_sub(256).min(8_000) as u64)
}

pub(super) trait Transport {
    fn read_for(&mut self, out: &mut [u8], left: Duration) -> io::Result<usize>;
    fn write_for(&mut self, bytes: &[u8], left: Duration) -> io::Result<usize>;
}

impl Transport for &TcpStream {
    fn read_for(&mut self, out: &mut [u8], left: Duration) -> io::Result<usize> {
        self.set_read_timeout(Some(left))?;
        self.read(out)
    }

    fn write_for(&mut self, bytes: &[u8], left: Duration) -> io::Result<usize> {
        self.set_write_timeout(Some(left))?;
        self.write(bytes)
    }
}

/// Recompute the remaining time before every blocking call, even inside a single line.
pub(super) struct Timed<'a, S = &'a TcpStream>(pub S, pub Instant, pub &'a dyn Clock);

impl<S: Transport> Read for Timed<'_, S> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.0.read_for(out, self.left()?)
    }
}

impl<S: Transport> Write for Timed<'_, S> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write_for(bytes, self.left()?)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<S> Timed<'_, S> {
    pub(super) fn left(&self) -> io::Result<Duration> {
        let left = self.1.saturating_duration_since(self.2.now());
        (!left.is_zero())
            .then_some(left)
            .ok_or_else(|| io::ErrorKind::TimedOut.into())
    }
}
