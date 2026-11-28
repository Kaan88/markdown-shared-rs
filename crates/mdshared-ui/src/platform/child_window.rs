//! The system side of the host's native children. HWNDs are borrowed, never destroyed here.

use mdshared_text::image::Image;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::child_window::{CaptureSource, DeviceBounds, Error, Placement, SetBounds};

#[cfg(windows)]
use self::win::{apply, capture, focus_parent, has_focus, register};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NativeChild {
    #[cfg(windows)]
    hwnd: isize,
    #[cfg(windows)]
    parent: isize,
}

impl NativeChild {
    pub(crate) fn new(
        window: &impl HasWindowHandle,
        raw: RawWindowHandle,
        enabled: bool,
    ) -> Result<Self, Error> {
        #[cfg(windows)]
        return register(window, raw, enabled);
        #[cfg(not(windows))]
        {
            let _ = (window, raw, enabled);
            Err(Error::Unsupported)
        }
    }

    pub(crate) fn apply(
        self,
        placement: Placement,
        was_visible: bool,
        adapter: Option<&dyn SetBounds>,
    ) -> bool {
        #[cfg(windows)]
        return apply(self, placement, was_visible, adapter);
        #[cfg(not(windows))]
        {
            let _ = (placement, was_visible, adapter);
            false
        }
    }

    pub(crate) fn capture(
        self,
        bounds: DeviceBounds,
        source: CaptureSource,
    ) -> Result<Image, Error> {
        #[cfg(windows)]
        return capture(self, bounds, source);
        #[cfg(not(windows))]
        {
            let _ = (bounds, source);
            Err(Error::Unsupported)
        }
    }

    pub(crate) fn focus_parent(self) -> bool {
        #[cfg(windows)]
        return focus_parent(self);
        #[cfg(not(windows))]
        false
    }

    pub(crate) fn has_focus(self) -> bool {
        #[cfg(windows)]
        return has_focus(self);
        #[cfg(not(windows))]
        false
    }
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr::null_mut;

    use super::*;
    use crate::child_window::{capture_len, crop_rgba};
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, GdiFlush, RGBQUAD, SelectObject,
    };
    use windows_sys::Win32::Storage::Xps::{PW_CLIENTONLY, PrintWindow};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GA_PARENT, GWL_STYLE, GetAncestor, GetClientRect, GetForegroundWindow, GetWindowLongW,
        GetWindowThreadProcessId, IsChild, IsWindowVisible, SWP_HIDEWINDOW, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos, WS_CHILD,
    };

    const PW_RENDERFULLCONTENT: u32 = 2;

    pub(super) fn register(
        window: &impl HasWindowHandle,
        raw: RawWindowHandle,
        enabled: bool,
    ) -> Result<NativeChild, Error> {
        if !enabled {
            return Err(Error::Disabled);
        }
        let (RawWindowHandle::Win32(parent), RawWindowHandle::Win32(child)) = (
            window
                .window_handle()
                .map_err(|_| Error::InvalidWindow)?
                .as_raw(),
            raw,
        ) else {
            return Err(Error::InvalidWindow);
        };
        let child = NativeChild {
            hwnd: child.hwnd.get(),
            parent: parent.hwnd.get(),
        };
        child.handles().map(|_| child)
    }

    impl NativeChild {
        fn handles(self) -> Result<(HWND, HWND), Error> {
            let hwnd = self.hwnd as HWND;
            let parent = self.parent as HWND;
            // SAFETY: These queries accept HWND values and return zero for a dead window. They
            // write no memory when the optional process id is null. Recheck identity and thread
            // before operating on either window.
            let valid = unsafe {
                let thread = GetCurrentThreadId();
                GetWindowThreadProcessId(hwnd, null_mut()) == thread
                    && GetWindowThreadProcessId(parent, null_mut()) == thread
                    && GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CHILD != 0
                    && GetAncestor(hwnd, GA_PARENT) == parent
            };
            if valid {
                Ok((hwnd, parent))
            } else {
                Err(Error::InvalidWindow)
            }
        }
    }

    fn contains_focus(hwnd: HWND) -> bool {
        // SAFETY: hwnd was checked on this thread. These calls only query the input queue.
        unsafe {
            let focus = GetFocus();
            focus == hwnd || (!focus.is_null() && IsChild(hwnd, focus) != 0)
        }
    }

    fn give_focus(parent: HWND) -> bool {
        // SAFETY: SetFocus targets the checked parent on this thread.
        unsafe {
            SetFocus(parent);
            GetFocus() == parent
        }
    }

    pub(super) fn focus_parent(child: NativeChild) -> bool {
        child
            .handles()
            .is_ok_and(|(hwnd, parent)| contains_focus(hwnd) && give_focus(parent))
    }

    pub(super) fn has_focus(child: NativeChild) -> bool {
        child.handles().is_ok_and(|(hwnd, parent)| {
            // SAFETY: This is a handle-only query. A thread may retain its last focused HWND
            // when another application's window is in front, so check foreground ownership too.
            let foreground = unsafe { GetForegroundWindow() };
            foreground == parent && contains_focus(hwnd)
        })
    }

    fn hide(hwnd: HWND) -> bool {
        // SAFETY: hwnd was checked on this thread. No activation, z-order or geometry change;
        // the insertion handle is ignored by SWP_NOZORDER.
        unsafe {
            SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_HIDEWINDOW,
            ) != 0
        }
    }

    pub(super) fn apply(
        child: NativeChild,
        placement: Placement,
        was_visible: bool,
        adapter: Option<&dyn SetBounds>,
    ) -> bool {
        let bounds = match placement {
            Placement::Hidden => return conceal(child, adapter),
            Placement::Shown(b) | Placement::Parked(b) => b,
        };
        let Ok((hwnd, parent)) = child.handles() else {
            return false;
        };
        if matches!(placement, Placement::Parked(_)) && contains_focus(hwnd) {
            give_focus(parent);
            if child.handles().is_err() {
                return false;
            }
        }
        let mut flags = SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW;
        if let Some(adapter) = adapter {
            if !adapter.set_device_bounds(bounds) {
                conceal(child, Some(adapter));
                return false;
            }
            if child.handles().is_err() {
                return false;
            }
            flags |= SWP_NOMOVE | SWP_NOSIZE;
        }
        // SAFETY: hwnd was checked, again after any adapter call. The rectangle has positive
        // device dimensions; the insertion handle is ignored by SWP_NOZORDER.
        if unsafe {
            SetWindowPos(
                hwnd,
                null_mut(),
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
                flags,
            )
        } != 0
        {
            if let Some(adapter) = adapter.filter(|_| !was_visible) {
                if child.handles().is_err() {
                    return false;
                }
                adapter.set_visible(true);
            }
            true
        } else {
            conceal(child, adapter);
            false
        }
    }

    fn conceal(child: NativeChild, adapter: Option<&dyn SetBounds>) -> bool {
        let Ok((hwnd, parent)) = child.handles() else {
            return false;
        };
        let focused = contains_focus(hwnd);
        if focused {
            give_focus(parent);
        }
        if let Some(adapter) = adapter {
            if focused && child.handles().is_err() {
                return false;
            }
            adapter.set_visible(false);
        }
        // Recheck only after a call that can run the application's window procedure.
        if (focused || adapter.is_some()) && child.handles().is_err() {
            return false;
        }
        hide(hwnd)
    }

    pub(super) fn capture(
        child: NativeChild,
        bounds: DeviceBounds,
        source: CaptureSource,
    ) -> Result<Image, Error> {
        let (hwnd, parent) = child.handles()?;
        // SAFETY: hwnd was checked above. This only checks WS_VISIBLE on it and its ancestors.
        if unsafe { IsWindowVisible(hwnd) } == 0 {
            return Err(Error::NotShown);
        }
        let (target, crop) = match source {
            CaptureSource::Child => (hwnd, None),
            CaptureSource::Parent => (parent, Some(bounds)),
        };
        print(target, crop).ok_or(Error::CaptureFailed)
    }

    fn print(hwnd: HWND, crop: Option<DeviceBounds>) -> Option<Image> {
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: hwnd was checked on this thread and rect is writable for the duration.
        if unsafe { GetClientRect(hwnd, &mut rect) } == 0 {
            return None;
        }
        let (width, height) = (rect.right, rect.bottom);
        let len = capture_len(width, height)?;
        let crop = crop.unwrap_or(DeviceBounds {
            x: 0,
            y: 0,
            width,
            height,
        });
        if crop.x < 0
            || crop.y < 0
            || crop.x.checked_add(crop.width)? > width
            || crop.y.checked_add(crop.height)? > height
        {
            return None;
        }
        let out_len = capture_len(crop.width, crop.height)?;
        let mut rgba = Vec::new();
        rgba.try_reserve_exact(out_len).ok()?;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbReserved: 0,
            }],
        };
        // SAFETY: CreateCompatibleDC with null uses the current screen. The DIB has a checked
        // size and 32-bit rows, so `len` is exactly its storage. We initialize it before printing
        // (a child can leave pixels untouched) and flush GDI before reading. The DC and bitmap
        // are local, restored and freed on each path, and the slice never outlives the DIB.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let mut bits: *mut c_void = null_mut();
            let dib = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let mut printed = false;
            if !dib.is_null() && !bits.is_null() {
                let old = SelectObject(dc, dib);
                if !old.is_null() && old as isize != -1 {
                    bits.cast::<u8>().write_bytes(0, len);
                    printed = PrintWindow(hwnd, dc, PW_CLIENTONLY | PW_RENDERFULLCONTENT) != 0;
                    GdiFlush();
                    if printed {
                        crop_rgba(
                            std::slice::from_raw_parts(bits.cast(), len),
                            width,
                            crop,
                            &mut rgba,
                        );
                    }
                    SelectObject(dc, old);
                }
            }
            DeleteDC(dc);
            if !dib.is_null() {
                DeleteObject(dib);
            }
            if !printed {
                return None;
            }
        }
        Image::new(crop.width as u32, crop.height as u32, rgba)
    }
}
