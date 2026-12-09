//! What `autostart` asks of macOS beyond the plist file: `launchctl` in the user's GUI domain, with
//! a time limit, and whether a program's bundle will still be there at the next sign-in.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use super::{Error, LAUNCHCTL_TIMEOUT};
use crate::bundle::Blocker;

const LAUNCHCTL: &str = "/bin/launchctl";

/// The user's GUI domain, `gui/<uid>`.
fn domain() -> String {
    format!("gui/{}", crate::user_id::effective())
}

/// Refuses a program that is not the executable of a `.app` bundle, or whose bundle is
/// translocated or on a read-only volume. A folder that cannot be written is no reason here: the
/// bundle stays where it is.
pub(super) fn check_bundle(program: &Path) -> Result<(), Error> {
    let bundle = crate::updater::bundle_of(program).ok_or(Error::NotInBundle)?;
    match crate::bundle::blocker(&bundle) {
        Some(b @ (Blocker::Translocated | Blocker::ReadOnlyVolume)) => Err(Error::Bundle(b)),
        _ => Ok(()),
    }
}

/// The output of `launchctl print-disabled gui/<uid>`, or `None` when it failed or took longer
/// than [`LAUNCHCTL_TIMEOUT`].
pub(super) fn print_disabled() -> Option<String> {
    let out = run(&["print-disabled", &domain()], LAUNCHCTL_TIMEOUT)?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `launchctl enable gui/<uid>/<label>`: takes back a "turned off" in Login Items.
pub(super) fn enable(label: &str) -> Result<(), Error> {
    let service = format!("{}/{label}", domain());
    let out = run(&["enable", &service], LAUNCHCTL_TIMEOUT)
        .ok_or_else(|| Error::System("launchctl did not answer".into()))?;
    if out.status.success() {
        Ok(())
    } else {
        let said = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        Err(Error::System(if said.is_empty() {
            format!("launchctl enable failed ({})", out.status)
        } else {
            said
        }))
    }
}

/// Runs `launchctl` with `args`: [`run_program`].
fn run(args: &[&str], timeout: Duration) -> Option<Output> {
    run_program(LAUNCHCTL, args, timeout)
}

/// Runs `program` with `args`, its output read on threads of their own so a full pipe cannot hold
/// it; stopped and `None` after `timeout`.
fn run_program(program: &str, args: &[&str], timeout: Duration) -> Option<Output> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            bytes
        })
    };
    let stdout = drain(child.stdout.take().map(|p| Box::new(p) as _));
    let stderr = drain(child.stderr.take().map(|p| Box::new(p) as _));
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let (stdout, stderr) = (stdout.join().ok()?, stderr.join().ok()?);
    Some(Output {
        status: status?,
        stdout,
        stderr,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_outside_a_bundle_is_refused_before_anything_is_written() {
        for program in ["/usr/local/bin/mdmix", "/Applications/X.app/mdmix", "", "/"] {
            assert!(
                matches!(check_bundle(Path::new(program)), Err(Error::NotInBundle)),
                "{program}"
            );
        }
    }

    #[test]
    fn a_translocated_bundle_is_refused() {
        let p = "/private/var/folders/ab/cd/T/AppTranslocation/1-2/d/X.app/Contents/MacOS/x";
        assert!(matches!(
            check_bundle(Path::new(p)),
            Err(Error::Bundle(Blocker::Translocated))
        ));
    }

    #[test]
    fn a_program_that_never_ends_is_stopped_at_the_time_limit() {
        // Not launchctl: the tests call no launchctl.
        let started = Instant::now();
        let out = run_program("/bin/sleep", &["30"], Duration::from_millis(200));
        assert!(out.is_none());
        assert!(started.elapsed() < Duration::from_secs(10));
        let out = run_program("/bin/echo", &["hi"], Duration::from_secs(10)).unwrap();
        assert_eq!(out.stdout, b"hi\n");
    }
}
