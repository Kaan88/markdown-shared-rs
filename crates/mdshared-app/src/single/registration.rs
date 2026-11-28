//! Coordinate publishing and discovery without reading another generation's record.
//! A listener takes the exclusive publication gate before claiming its lifetime lock.
//! A deferred listener clears the previous generation's record under the gate, then
//! releases the gate until it can publish. Readers take the shared gate while checking
//! the lifetime lock and record, so an old record cannot be read as a new listener's.

use super::timing::{Clock, retry_at};
use super::{STARTUP, record};
use record::{Directory, Record};
use std::fs::{File, TryLockError};
#[cfg(test)]
use std::time::{Duration, Instant};

pub(super) struct Registration {
    _lifetime: File,
    gate: Option<File>,
}

impl Registration {
    pub(super) fn defer(&mut self, dir: &Directory) -> Option<()> {
        self.gate.as_ref()?;
        Record::clear(dir)?;
        drop(self.gate.take());
        Some(())
    }

    pub(super) fn resume(&mut self, gate: File) {
        self.gate = Some(gate);
    }

    pub(super) fn publish_held(&mut self, dir: &Directory, port: u16) -> Option<Record> {
        self.gate.as_ref()?;
        let record = Record::publish(dir, port)?;
        drop(self.gate.take());
        Some(record)
    }

    #[cfg(test)]
    pub(super) fn publish(mut self, dir: &Directory, port: u16) -> Option<(File, Record)> {
        let record = self.publish_held(dir, port)?;
        Some((self._lifetime, record))
    }
}

fn listener_holds(file: &File) -> bool {
    matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock))
}

pub(super) fn instance_alive(dir: &Directory) -> bool {
    record::lock(dir, false).is_some_and(|file| listener_holds(&file))
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ClaimError {
    Busy,
    Unavailable,
}

pub(super) fn claim(dir: &Directory, clock: &dyn Clock) -> Result<Registration, ClaimError> {
    let end = clock.now() + STARTUP;
    claim_locks(
        dir,
        || retry_at(clock.now(), end, |delay| clock.pause(delay)),
        File::try_lock,
    )
}

#[cfg(test)]
pub(super) fn hold_lock(dir: &Directory, mut pause: impl FnMut(Duration)) -> Option<Registration> {
    let end = Instant::now() + STARTUP;
    claim_locks(dir, || retry(end, &mut pause), File::try_lock).ok()
}

pub(super) fn claim_locks(
    dir: &Directory,
    mut again: impl FnMut() -> bool,
    mut try_lock: impl FnMut(&File) -> Result<(), TryLockError>,
) -> Result<Registration, ClaimError> {
    let gate = hold_gate(dir, &mut again, &mut try_lock)?;
    let lifetime = record::lock(dir, true).ok_or(ClaimError::Unavailable)?;
    loop {
        match try_lock(&lifetime) {
            Ok(()) => {
                return Ok(Registration {
                    _lifetime: lifetime,
                    gate: Some(gate),
                });
            }
            Err(TryLockError::WouldBlock) => {
                // An exclusive lifetime lock means another listener is published
                // or deferred; a passing shared reader is the only one to retry.
                if instance_alive(dir) || !again() {
                    return Err(ClaimError::Busy);
                }
            }
            Err(TryLockError::Error(_)) => return Err(ClaimError::Unavailable),
        }
    }
}

fn hold_gate(
    dir: &Directory,
    mut again: impl FnMut() -> bool,
    mut try_lock: impl FnMut(&File) -> Result<(), TryLockError>,
) -> Result<File, ClaimError> {
    let gate = record::gate(dir, true).ok_or(ClaimError::Unavailable)?;
    loop {
        match try_lock(&gate) {
            Ok(()) => return Ok(gate),
            Err(TryLockError::WouldBlock) if again() => {}
            Err(TryLockError::WouldBlock) => return Err(ClaimError::Busy),
            Err(TryLockError::Error(_)) => return Err(ClaimError::Unavailable),
        }
    }
}

pub(super) fn publishing_gate(dir: &Directory, clock: &dyn Clock) -> Option<File> {
    let end = clock.now() + STARTUP;
    hold_gate(
        dir,
        || retry_at(clock.now(), end, |delay| clock.pause(delay)),
        File::try_lock,
    )
    .ok()
}

pub(super) enum Discovery {
    Absent,
    Starting,
    Deferred,
    Ready(Record),
}

pub(super) fn discover(dir: &Directory) -> Discovery {
    let Some(gate) = record::gate(dir, false) else {
        return Discovery::Absent;
    };
    match gate.try_lock_shared() {
        Err(TryLockError::WouldBlock) => Discovery::Starting,
        Err(TryLockError::Error(_)) => Discovery::Absent,
        Ok(()) if instance_alive(dir) => {
            Record::load(dir).map_or(Discovery::Deferred, Discovery::Ready)
        }
        Ok(()) => Discovery::Absent,
    }
}

#[cfg(test)]
pub(super) fn retry(end: Instant, pause: &mut impl FnMut(Duration)) -> bool {
    retry_at(Instant::now(), end, pause)
}
