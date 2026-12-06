//! Backend for windows that cannot embed native children. It owns no native resources.

use mdshared_text::image::Image;
#[cfg(not(all(target_os = "linux", feature = "host-gtk")))]
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::NativeChild as BackendChild;
#[cfg(not(all(target_os = "linux", feature = "host-gtk")))]
use super::Piece;
use crate::child_window::DeviceBounds;
#[cfg(not(all(target_os = "linux", feature = "host-gtk")))]
use crate::child_window::{CaptureSource, Error, Placement, SetBounds};

#[cfg(not(all(target_os = "linux", feature = "host-gtk")))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NativeChild {
    #[cfg(test)]
    id: isize,
}

#[cfg(not(all(target_os = "linux", feature = "host-gtk")))]
impl NativeChild {
    #[cfg(test)]
    pub(crate) fn fake(id: isize) -> Self {
        Self { id }
    }

    pub(crate) fn new(
        _: &impl HasWindowHandle,
        _: RawWindowHandle,
        _: bool,
    ) -> Result<Self, Error> {
        Err(Error::Unsupported)
    }

    pub(crate) fn apply(&self, _: Placement, _: bool, _: Option<&dyn SetBounds>, _: bool) -> bool {
        false
    }

    pub(crate) fn capture(&self, _: DeviceBounds, _: CaptureSource) -> Result<Image, Error> {
        Err(Error::Unsupported)
    }

    pub(crate) fn reveal(&self, _: &[&Self], _: &[Piece]) -> Option<bool> {
        None
    }

    pub(crate) fn focus_parent(&self) -> bool {
        false
    }

    pub(crate) fn has_focus(&self) -> bool {
        false
    }

    pub(crate) fn is_visible(&self) -> bool {
        false
    }
}

pub(crate) struct NativeCover;

impl NativeCover {
    pub(crate) fn show(
        _: &BackendChild,
        _: DeviceBounds,
        _: Image,
        _: Option<&Self>,
    ) -> Option<Self> {
        None
    }

    pub(crate) fn flush() -> bool {
        false
    }

    pub(crate) fn preserve_pixels(&self, _: DeviceBounds, _: &mut Image) {}
}
