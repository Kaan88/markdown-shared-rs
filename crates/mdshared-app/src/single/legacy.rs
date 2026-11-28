//! Recognize listeners that predate authentication for liveness and bounded restart
//! waits only. Neither a decimal port nor a legacy lock authorizes sending data.

use super::timing::{Clock, retry_at};
use super::{LEGACY_DEFER, Stop, connect, port_file, record};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

fn decimal(file: &File) -> Option<u16> {
    let mut text = String::new();
    if file.take(16).read_to_string(&mut text).ok()? == 16 {
        return None;
    }
    let text = text.trim();
    text.bytes().all(|b| b.is_ascii_digit()).then_some(())?;
    text.parse().ok().filter(|&port| port != 0)
}

pub(super) fn alive(settings: &Path, timeout: Duration) -> bool {
    let Some(port) = record::legacy_file(&port_file(settings)).and_then(|file| decimal(&file))
    else {
        return false;
    };
    #[cfg(windows)]
    match record::legacy_lock_privacy(&settings.with_file_name(record::LOCK)) {
        Some(true) => return true,
        Some(false) => {}
        None => return false,
    }
    !timeout.is_zero() && connect(port, timeout).is_ok()
}

pub(super) fn predecessor(settings: &Path, timeout: Duration) -> bool {
    #[cfg(windows)]
    {
        let _ = timeout;
        record::legacy_file(&port_file(settings)).is_some_and(|file| decimal(&file).is_some())
            && record::legacy_locked(&settings.with_file_name(record::LOCK))
    }
    #[cfg(unix)]
    alive(settings, timeout)
}

pub(super) fn wait(settings: &Path, stop: &Stop, clock: &dyn Clock) {
    // The caller already saw a predecessor. Check again after each pause, but do
    // not start another socket probe once the deadline has arrived.
    let end = clock.now() + LEGACY_DEFER;
    while !stop.requested() && retry_at(clock.now(), end, |delay| clock.pause(delay)) {
        let left = end.saturating_duration_since(clock.now());
        if left.is_zero() || !predecessor(settings, left.min(super::CONNECT)) {
            break;
        }
    }
}

#[cfg(unix)]
pub(super) fn snapshot(settings: &Path) -> Option<std::fs::Metadata> {
    let file = record::legacy_file(&port_file(settings))?;
    let meta = file.metadata().ok()?;
    decimal(&file)?;
    Some(meta)
}
