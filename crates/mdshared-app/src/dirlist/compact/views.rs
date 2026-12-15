//! One sleeping worker for in-memory view changes. Filesystem reads never
//! occupy it. Cancelling removes a pending request, even if the worker is busy.

use super::{CompactListing, CompactView};
use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

const WAITING: usize = 32;
static WORKER: OnceLock<Arc<Worker>> = OnceLock::new();

#[derive(Default)]
struct Worker {
    work: Mutex<VecDeque<Request>>,
    ready: Condvar,
}

struct Request {
    state: Arc<State>,
    source: CompactListing,
    view: CompactView,
    wake: Box<dyn Fn() + Send>,
}

#[derive(Default)]
struct State {
    cancelled: AtomicBool,
    result: Mutex<Option<io::Result<CompactListing>>>,
}

/// One requested view. Drop or cancel a superseded job; keeping two jobs
/// means two independent consumers even if they share a source snapshot.
pub struct ViewJob {
    state: Arc<State>,
    worker: Arc<Worker>,
}

impl ViewJob {
    /// Take the prepared view or preparation error once. `None` while pending,
    /// after cancellation, and after the result has been taken.
    pub fn finished(&self) -> Option<io::Result<CompactListing>> {
        self.state.result.lock().unwrap().take()
    }

    /// Remove pending work or ask the active worker to skip remaining phases.
    /// An already issued wake may still arrive; cancellation needs no wake.
    pub fn cancel(&self) {
        self.state.cancelled.store(true, Ordering::Release);
        drop(self.finished());
        let mut work = self.worker.work.lock().unwrap();
        let removed = work
            .iter()
            .position(|q| Arc::ptr_eq(&q.state, &self.state))
            .and_then(|i| work.remove(i));
        drop(work);
        drop(removed);
    }
}

impl Drop for ViewJob {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl Worker {
    fn push(
        self: &Arc<Self>,
        source: &CompactListing,
        view: CompactView,
        wake: impl Fn() + Send + 'static,
    ) -> io::Result<ViewJob> {
        let mut work = self.work.lock().unwrap();
        if work.len() >= WAITING {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let state = Arc::new(State::default());
        work.push_back(Request {
            state: state.clone(),
            source: source.clone(),
            view,
            wake: Box::new(wake),
        });
        self.ready.notify_one();
        Ok(ViewJob {
            state,
            worker: self.clone(),
        })
    }

    fn run(&self) {
        loop {
            let mut work = self.work.lock().unwrap();
            while work.is_empty() {
                work = self.ready.wait(work).unwrap();
            }
            let task = work.pop_front().unwrap();
            drop(work);
            task.run();
        }
    }
}

impl Request {
    fn run(self) {
        let cancelled = || self.state.cancelled.load(Ordering::Acquire);
        let result = CompactListing::prepare(
            self.source.folder,
            self.source.data,
            &self.view,
            true,
            cancelled,
        );
        let mut slot = self.state.result.lock().unwrap();
        if cancelled() {
            return;
        }
        *slot = Some(result);
        drop(slot);
        // A caller's wake must not take the process-wide worker down with it.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(self.wake));
    }
}

// Publish only after successful spawn. Serialize first use without blocking
// another pane on thread creation or starting a second permanent worker.
fn start(
    slot: &OnceLock<Arc<Worker>>,
    starting: &Mutex<()>,
    spawn: impl FnOnce(Arc<Worker>) -> io::Result<()>,
) -> io::Result<Arc<Worker>> {
    if let Some(worker) = slot.get() {
        return Ok(worker.clone());
    }
    let _guard = starting.try_lock().map_err(|_| io::ErrorKind::WouldBlock)?;
    if let Some(worker) = slot.get() {
        return Ok(worker.clone());
    }
    let worker = Arc::new(Worker::default());
    spawn(worker.clone())?;
    Ok(slot.get_or_init(|| worker).clone())
}

pub(super) fn submit(
    source: &CompactListing,
    view: CompactView,
    wake: impl Fn() + Send + 'static,
) -> io::Result<ViewJob> {
    static STARTING: Mutex<()> = Mutex::new(());
    let worker = start(&WORKER, &STARTING, |run| {
        std::thread::Builder::new()
            .name("dirlist-view".into())
            .spawn(move || run.run())?;
        Ok(())
    })?;
    worker.push(source, view, wake)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transient_spawn_failure_allows_retry_and_only_success_is_cached() {
        let slot = OnceLock::new();
        let starting = Mutex::new(());
        let failed = start(&slot, &starting, |_| Err(io::ErrorKind::Other.into()));
        assert_eq!(failed.err().unwrap().kind(), io::ErrorKind::Other);
        assert!(slot.get().is_none());
        let retry = start(&slot, &starting, |_| {
            let racing = start(&slot, &starting, |_| panic!());
            assert_eq!(racing.err().unwrap().kind(), io::ErrorKind::WouldBlock);
            Ok(())
        })
        .unwrap();
        let cached = start(&slot, &starting, |_| panic!()).unwrap();
        assert!(Arc::ptr_eq(&retry, &cached));
    }

    #[test]
    fn a_burst_replaces_cancelled_work_even_while_the_worker_cannot_run() {
        let source = super::super::tests::read(Path::new(env!("CARGO_MANIFEST_DIR")));
        use std::path::Path;
        let worker = Arc::new(Worker::default());
        let submit = || worker.push(&source, CompactView::default(), || {});
        let held = (0..WAITING).map(|_| submit().unwrap()).collect::<Vec<_>>();
        assert_eq!(submit().err().unwrap().kind(), io::ErrorKind::WouldBlock);
        drop(held);
        for _ in 0..1000 {
            drop(submit().unwrap());
        }
        assert!(worker.work.lock().unwrap().is_empty());
        let active = submit().unwrap();
        let task = worker.work.lock().unwrap().pop_front().unwrap();
        active.cancel();
        task.run();
        assert!(active.finished().is_none());
        let current = submit().unwrap();
        let task = worker.work.lock().unwrap().pop_front().unwrap();
        task.run();
        assert_eq!(current.finished().unwrap().unwrap().len(), source.len());
        assert!(current.finished().is_none());
    }
}
