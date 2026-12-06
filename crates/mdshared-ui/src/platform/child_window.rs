//! The host's native child backend and its per-window capabilities. The application owns
//! the children. The host owns the temporary cover windows it creates over them.

#[cfg(windows)]
use mdshared_text::image::Image;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::child_window::Capabilities;
#[cfg(windows)]
use crate::child_window::DeviceBounds;

#[cfg(windows)]
mod cover;
#[cfg(windows)]
pub(crate) use cover::NativeCover;
#[cfg(windows)]
mod win32;
#[cfg(windows)]
pub(crate) use win32::NativeChild;

#[cfg(not(windows))]
mod unsupported;
#[cfg(not(windows))]
pub(crate) use unsupported::{NativeChild, NativeCover};

/// One rectangle of the window's own pixels to write: device x0, y0, x1, y1 in the parent's
/// client area, and its pixels, `0xAARRGGBB` in rows of `x1 - x0`.
pub(crate) type Piece = ((u32, u32, u32, u32), Vec<u32>);

pub(crate) fn capabilities(window: &impl HasWindowHandle) -> Capabilities {
    capabilities_for_handle(window.window_handle().ok().map(|h| h.as_raw()))
}

fn capabilities_for_handle(handle: Option<RawWindowHandle>) -> Capabilities {
    #[cfg(windows)]
    if let Some(RawWindowHandle::Win32(_)) = handle {
        return win32::CAPABILITIES;
    }
    #[cfg(not(windows))]
    let _ = handle;
    Capabilities::default()
}

#[cfg(test)]
mod tests {
    use std::ptr::NonNull;

    use winit::raw_window_handle::{
        AppKitWindowHandle, WaylandWindowHandle, XcbWindowHandle, XlibWindowHandle,
    };

    use super::*;

    #[test]
    fn appkit_x11_and_wayland_report_no_child_operations_yet() {
        for handle in [
            AppKitWindowHandle::new(NonNull::dangling()).into(),
            XlibWindowHandle::new(1).into(),
            XcbWindowHandle::new(std::num::NonZeroU32::MIN).into(),
            WaylandWindowHandle::new(NonNull::dangling()).into(),
        ] {
            assert_eq!(
                capabilities_for_handle(Some(handle)),
                Capabilities::default()
            );
        }
        assert_eq!(capabilities_for_handle(None), Capabilities::default());
    }

    #[cfg(windows)]
    #[test]
    fn win32_reports_all_five_child_operations() {
        use std::num::NonZeroIsize;
        use winit::raw_window_handle::Win32WindowHandle;

        let handle = Win32WindowHandle::new(NonZeroIsize::MIN).into();
        let caps = capabilities_for_handle(Some(handle));
        assert!(caps.embedding && caps.parking && caps.synchronous_capture);
        assert!(caps.reveal && caps.move_cover);
    }
}
