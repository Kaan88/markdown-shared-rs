//! Admission control for published buffers, including those waiting to be freed.
//! Never wait for a pane to release an old snapshot in order to build its replacement.

use std::io;
use std::ops::Deref;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, mpsc};

const LIMIT: usize = 256 * 1024 * 1024;
const HEADER: usize = 512;
static AVAILABLE: AtomicUsize = AtomicUsize::new(LIMIT);
type Trash = Box<dyn Send>;
static SENDER: OnceLock<mpsc::Sender<Trash>> = OnceLock::new();

// Only called on workers. Concurrent initializers may race; the losing
// sender disconnects its empty receiver and only the installed thread stays.
fn sender() -> io::Result<&'static mpsc::Sender<Trash>> {
    if SENDER.get().is_none() {
        let (tx, rx) = mpsc::channel::<Trash>();
        std::thread::Builder::new()
            .name("dirlist-dispose".into())
            .spawn(move || {
                for value in rx {
                    drop(value);
                }
            })?;
        let _ = SENDER.set(tx);
    }
    Ok(SENDER.get().expect("installed above"))
}

/// Each queued item must own a unique, nonzero reservation. The transport
/// itself needs no blocking send or preallocated ring. Even zero-length stores
/// consume credit. Payloads here contain only toolkit buffers, no user code.
pub(super) struct Permit {
    bytes: usize,
    available: &'static AtomicUsize,
    tx: &'static mpsc::Sender<Trash>,
}

impl Permit {
    pub(super) fn reserve(bytes: usize) -> io::Result<Self> {
        Self::from_budget(&AVAILABLE, bytes)
    }

    fn from_budget(available: &'static AtomicUsize, bytes: usize) -> io::Result<Self> {
        let tx = sender()?;
        let bytes = bytes.saturating_add(HEADER);
        let mut left = available.load(Ordering::Relaxed);
        loop {
            let Some(next) = left.checked_sub(bytes) else {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "compact listing disposal budget exhausted",
                ));
            };
            match available.compare_exchange_weak(left, next, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => break,
                Err(current) => left = current,
            }
        }
        Ok(Self {
            bytes,
            available,
            tx,
        })
    }

    // A part pays for a possible collection message AND one vector element,
    // including growth slack. Merge those reservations until the vector is freed.
    pub(super) fn combine(&mut self, mut other: Self) {
        self.bytes += std::mem::take(&mut other.bytes);
    }

    pub(super) fn retire<T: Send + 'static>(self, value: T) {
        // Tuple drop order releases the reservation after the buffers. The
        // process-wide receiver has no shutdown path and runs no callbacks.
        let tx = self.tx;
        let _ = tx.send(Box::new((value, self)));
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        self.available.fetch_add(self.bytes, Ordering::Relaxed);
    }
}

pub(super) struct Deferred<T: Default + Send + 'static> {
    value: T,
    permit: Option<Permit>,
}

impl<T: Default + Send + 'static> Deferred<T> {
    pub(super) fn new(value: T, bytes: usize) -> io::Result<Arc<Self>> {
        let permit = Permit::reserve(bytes)?;
        Ok(Arc::new(Self {
            value,
            permit: Some(permit),
        }))
    }
}

impl<T: Default + Send + 'static> Deref for Deferred<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.value
    }
}

impl<T: Default + Send + 'static> Drop for Deferred<T> {
    fn drop(&mut self) {
        if let Some(permit) = self.permit.take() {
            permit.retire(std::mem::take(&mut self.value));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retained_and_queued_values_share_the_limit_until_disposal_finishes() {
        static CREDIT: AtomicUsize = AtomicUsize::new(2 * HEADER);
        let (tx, rx) = mpsc::channel();
        static TX: OnceLock<mpsc::Sender<Trash>> = OnceLock::new();
        let tx = TX.get_or_init(|| tx);
        let mut part = Permit::from_budget(&CREDIT, 0).unwrap();
        part.tx = tx;
        let mut collection = Permit::from_budget(&CREDIT, 0).unwrap();
        collection.tx = tx;
        assert!(Permit::from_budget(&CREDIT, 0).is_err());
        part.retire(vec![0u8; 256]);
        collection.retire(Vec::<usize>::new());
        assert!(Permit::from_budget(&CREDIT, 0).is_err());
        drop(rx.try_recv().unwrap());
        assert_eq!(CREDIT.load(Ordering::Relaxed), HEADER);
        drop(rx.try_recv().unwrap());
        assert!(Permit::from_budget(&CREDIT, HEADER).is_ok());
    }
}
