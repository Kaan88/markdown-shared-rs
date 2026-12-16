//! Decode one Shell notification. Only the owned path may leave the lock;
//! drive queries and delivery to the application happen after release.

use super::{Kind, PathBuf, VolumeEvent, drive_type_of, ensure_trailing_backslash, wide_path};
use windows_sys::Win32::UI::Shell::{
    SHCNE_DRIVEADD, SHCNE_DRIVEADDGUI, SHCNE_DRIVEREMOVED, SHCNE_FREESPACE, SHCNE_INTERRUPT,
    SHCNE_MEDIAINSERTED, SHCNE_MEDIAREMOVED, SHCNE_NETSHARE, SHCNE_NETUNSHARE,
};

const PATH_EVENTS: u32 = SHCNE_DRIVEADD
    | SHCNE_DRIVEADDGUI
    | SHCNE_DRIVEREMOVED
    | SHCNE_MEDIAINSERTED
    | SHCNE_MEDIAREMOVED
    | SHCNE_NETSHARE
    | SHCNE_NETUNSHARE;
pub(super) const EVENTS: u32 = PATH_EVENTS | SHCNE_FREESPACE;

struct Lock<H: Copy, F: Fn(H)>(H, F);

impl<H: Copy, F: Fn(H)> Drop for Lock<H, F> {
    fn drop(&mut self) {
        (self.1)(self.0);
    }
}

pub(super) fn decode<H: Copy>(
    handle: Option<H>,
    event: u32,
    unlock: impl Fn(H),
    read_path: impl FnOnce() -> Option<PathBuf>,
) -> Option<VolumeEvent> {
    let lock = Lock(handle?, unlock);
    let event = event & !SHCNE_INTERRUPT;
    if event & EVENTS == 0 {
        return None;
    }
    // Windows can combine events sharing a payload. Refresh rather than
    // choosing one meaning or treating a free-space drive mask as a path.
    if event == SHCNE_FREESPACE || !event.is_power_of_two() {
        return Some(VolumeEvent::Changed { root: None });
    }
    let root = read_path();
    drop(lock);
    let media = matches!(event, SHCNE_MEDIAINSERTED | SHCNE_MEDIAREMOVED);
    let network = matches!(event, SHCNE_NETSHARE | SHCNE_NETUNSHARE)
        || (matches!(event, SHCNE_DRIVEADD | SHCNE_DRIVEADDGUI)
            && root.as_deref().is_some_and(|p| {
                drive_type_of(&wide_path(&ensure_trailing_backslash(p))) == Kind::Network
            }));
    let arrived = !matches!(
        event,
        SHCNE_DRIVEREMOVED | SHCNE_MEDIAREMOVED | SHCNE_NETUNSHARE
    );
    Some(arrival_or_removal(arrived, root, media, network))
}

pub(super) fn arrival_or_removal(
    arrived: bool,
    root: Option<PathBuf>,
    media: bool,
    network: bool,
) -> VolumeEvent {
    if arrived {
        VolumeEvent::Arrived {
            root,
            media,
            network,
        }
    } else {
        VolumeEvent::Removed {
            root,
            media,
            network,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn failed_lock_neither_reads_nor_unlocks() {
        assert_eq!(
            decode(None::<u32>, SHCNE_DRIVEADD, |_| panic!(), || panic!()),
            None
        );
    }

    #[test]
    fn path_is_copied_before_the_only_unlock_even_if_missing() {
        for path in [Some(PathBuf::from(r"R:\")), None] {
            let unlocks = Cell::new(0);
            let event = decode(
                Some(42),
                SHCNE_DRIVEREMOVED | SHCNE_INTERRUPT,
                |h| {
                    assert_eq!(h, 42);
                    unlocks.set(unlocks.get() + 1);
                },
                || {
                    assert_eq!(unlocks.get(), 0);
                    path.clone()
                },
            );
            assert_eq!(unlocks.get(), 1);
            assert_eq!(
                event,
                Some(VolumeEvent::Removed {
                    root: path,
                    media: false,
                    network: false
                })
            );
        }
    }

    #[test]
    fn combined_subscriptions_refresh_but_unrelated_events_are_ignored() {
        use windows_sys::Win32::UI::Shell::{SHCNE_CREATE, SHCNE_DELETE};
        let refresh = Some(VolumeEvent::Changed { root: None });
        for (flags, expected) in [
            (SHCNE_DRIVEADD | SHCNE_MEDIAINSERTED, refresh.clone()),
            (SHCNE_INTERRUPT | SHCNE_NETSHARE | SHCNE_CREATE, refresh),
            (SHCNE_CREATE | SHCNE_DELETE, None),
            (SHCNE_INTERRUPT, None),
        ] {
            let unlocks = Cell::new(0);
            let event = decode(
                Some(()),
                flags,
                |_| unlocks.set(unlocks.get() + 1),
                || panic!("ambiguous or unrelated payload"),
            );
            assert_eq!(unlocks.get(), 1);
            assert_eq!(event, expected);
        }
    }

    #[test]
    fn free_space_skips_the_payload_and_unlocks_once() {
        for flags in [0, SHCNE_INTERRUPT, SHCNE_DRIVEADD] {
            let unlocks = Cell::new(0);
            let event = decode(
                Some(()),
                SHCNE_FREESPACE | flags,
                |_| unlocks.set(unlocks.get() + 1),
                || panic!(),
            );
            assert_eq!(unlocks.get(), 1);
            assert_eq!(event, Some(VolumeEvent::Changed { root: None }));
        }
    }
}
