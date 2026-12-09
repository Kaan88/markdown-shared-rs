//! A private D-Bus session bus for tests: a `dbus-daemon` of its own, started with a
//! configuration that activates no service (so no real tray or notification server answers in
//! it), and killed when the [`TestBus`] is dropped.
//!
//! The tray's and the notifications' tests put fake servers on it to show that a slow or absent
//! server does not hold the caller. A machine without `dbus-daemon` has no bus to give:
//! [`TestBus::start`] answers `None` and the test says so and passes, as tests that need a
//! desktop service must.
//!
//! Deliberately not here: the desktop's real session bus. Nothing here reads or changes
//! `DBUS_SESSION_BUS_ADDRESS`; the code under test is handed [`TestBus::address`].

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

pub(crate) struct TestBus {
    child: Child,
    dir: PathBuf,
    address: String,
}

impl TestBus {
    /// Starts a bus, or `None` (with a line on stderr) where `dbus-daemon` cannot be run.
    pub(crate) fn start() -> Option<TestBus> {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "mdshared-testbus-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).ok()?;
        let config = dir.join("bus.conf");
        let text = format!(
            "<!DOCTYPE busconfig PUBLIC \"-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN\" \
             \"http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd\">\n\
             <busconfig><type>session</type><listen>unix:dir={}</listen>\
             <auth>EXTERNAL</auth><policy context=\"default\">\
             <allow send_destination=\"*\" eavesdrop=\"true\"/><allow eavesdrop=\"true\"/>\
             <allow own=\"*\"/></policy></busconfig>\n",
            dir.display()
        );
        std::fs::write(&config, text).ok()?;
        let child = Command::new("dbus-daemon")
            .arg(format!("--config-file={}", config.display()))
            .args(["--nofork", "--print-address=1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let mut child = match child {
            Ok(c) => c,
            Err(e) => {
                eprintln!("no private bus for this test (dbus-daemon: {e}); skipped");
                _ = std::fs::remove_dir_all(&dir);
                return None;
            }
        };
        let mut line = String::new();
        let read = child
            .stdout
            .take()
            .map(|out| BufReader::new(out).read_line(&mut line));
        if !matches!(read, Some(Ok(n)) if n > 0) {
            eprintln!("no private bus for this test (dbus-daemon printed no address); skipped");
            _ = child.kill();
            _ = child.wait();
            _ = std::fs::remove_dir_all(&dir);
            return None;
        }
        Some(TestBus {
            child,
            dir,
            address: line.trim().to_string(),
        })
    }

    pub(crate) fn address(&self) -> &str {
        &self.address
    }
}

impl Drop for TestBus {
    fn drop(&mut self) {
        _ = self.child.kill();
        _ = self.child.wait();
        _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A gate a fake server's method waits at until the test opens it: a server that "does not
/// answer" for as long as the test needs, without a sleep. It stays open once opened, and a
/// wait gives up after `limit` so a failing test cannot hang.
#[derive(Clone, Default)]
pub(crate) struct Gate(Arc<(Mutex<bool>, Condvar)>);

impl Gate {
    pub(crate) fn open(&self) {
        *self.0.0.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.0.1.notify_all();
    }

    pub(crate) fn wait(&self, limit: Duration) {
        let guard = self.0.0.lock().unwrap_or_else(PoisonError::into_inner);
        _ = self
            .0
            .1
            .wait_timeout_while(guard, limit, |open| !*open)
            .unwrap_or_else(PoisonError::into_inner);
    }
}
