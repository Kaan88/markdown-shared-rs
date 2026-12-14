//! Fallback volume backend for platforms other than Windows, Linux and macOS.

use std::io;
use std::path::Path;

use super::worker::unc_share_root;
use super::{Kind, ProbeStatus, Volume, VolumeEvent};

pub(crate) fn is_remote_path(path: &Path) -> bool {
    unc_share_root(path).is_some()
}

pub(crate) fn enumerate_fast() -> Vec<Volume> {
    Vec::new()
}

pub(crate) fn probe_volume(mut vol: Volume) -> Volume {
    vol.status = ProbeStatus::Unavailable;
    vol
}

pub(crate) fn probe_path(path: &Path) -> Volume {
    Volume {
        root: path.to_path_buf(),
        letter: None,
        kind: Kind::Unknown,
        label: None,
        file_system: None,
        space: None,
        guid: None,
        remote_target: None,
        status: ProbeStatus::Unavailable,
    }
}

pub(crate) struct Watcher;

impl Watcher {
    pub(crate) fn start(_wake: Box<dyn Fn() + Send + Sync>) -> io::Result<Watcher> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "volume change notifications are not implemented on this platform",
        ))
    }

    pub(crate) fn take(&self) -> Vec<VolumeEvent> {
        Vec::new()
    }
}
