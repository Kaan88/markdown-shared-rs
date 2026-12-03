//! Win32 edge of the example: create two ordinary controls and inspect their native geometry.
//! The parent owns their destruction; the demo never starts an external program or service.

use std::iter::once;
use std::num::NonZeroIsize;
use std::ptr::null_mut;

use mdshared_ui::child_window::DeviceBounds;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    CLR_INVALID, DCX_CACHE, GetDCEx, GetPixel, MapWindowPoints, ReleaseDC,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BS_CENTER, CreateWindowExW, ES_AUTOHSCROLL, GetWindowRect, IsWindowVisible, SWP_NOACTIVATE,
    SWP_NOZORDER, SetWindowPos, WS_CHILD,
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle, Win32WindowHandle};
use winit::window::Window;

pub(super) fn raw(window: &Window) -> RawWindowHandle {
    window
        .window_handle()
        .expect("parent window handle")
        .as_raw()
}

pub(super) struct Control {
    hwnd: HWND,
    parent: HWND,
}

impl Control {
    pub(super) fn edit(window: &Window, text: &str) -> Self {
        Self::new(window, "EDIT", ES_AUTOHSCROLL as u32, text)
    }

    pub(super) fn button(window: &Window, text: &str) -> Self {
        Self::new(window, "BUTTON", BS_CENTER as u32, text)
    }

    fn new(window: &Window, class: &str, style: u32, text: &str) -> Self {
        let RawWindowHandle::Win32(win) = raw(window) else {
            panic!("expected a Win32 parent")
        };
        let parent = win.hwnd.get() as HWND;
        let wide = |s: &str| s.encode_utf16().chain(once(0)).collect::<Vec<_>>();
        let class = wide(class);
        let text = wide(text);
        // SAFETY: Built-in Win32 control classes, null-terminated strings live through the call,
        // a live parent on this thread and no optional pointers. The parent destroys its children.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                text.as_ptr(),
                WS_CHILD | style,
                0,
                0,
                1,
                1,
                parent,
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        assert!(!hwnd.is_null(), "create {class:?}");
        Self { hwnd, parent }
    }

    pub(super) fn raw(&self) -> RawWindowHandle {
        Win32WindowHandle::new(NonZeroIsize::new(self.hwnd as isize).expect("live control")).into()
    }

    pub(super) fn bounds(&self) -> (i32, i32, i32, i32) {
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: The demo calls while the parent and its control live on the same thread;
        // rect and the two points are writable for the duration of their calls.
        unsafe {
            assert_ne!(GetWindowRect(self.hwnd, &mut rect), 0);
            let mut pts = [
                POINT {
                    x: rect.left,
                    y: rect.top,
                },
                POINT {
                    x: rect.right,
                    y: rect.bottom,
                },
            ];
            MapWindowPoints(null_mut(), self.parent, pts.as_mut_ptr(), 2);
            (pts[0].x, pts[0].y, pts[1].x, pts[1].y)
        }
    }

    /// The parent window's own pixel at device (x, y) of its client area as `0x00BBGGRR`, read
    /// without clipping the children out: what the window holds there under any child.
    pub(super) fn parent_pixel(&self, x: i32, y: i32) -> Option<u32> {
        // SAFETY: The demo calls while the parent lives on this thread. The cache DC is
        // released before returning; GetPixel only reads.
        unsafe {
            let dc = GetDCEx(self.parent, null_mut(), DCX_CACHE);
            if dc.is_null() {
                return None;
            }
            let px = GetPixel(dc, x, y);
            ReleaseDC(self.parent, dc);
            (px != CLR_INVALID).then_some(px)
        }
    }

    pub(super) fn visible(&self) -> bool {
        // SAFETY: The demo calls while the control is live on this thread.
        unsafe { IsWindowVisible(self.hwnd) != 0 }
    }

    pub(super) fn set_device_bounds(&self, b: DeviceBounds) -> bool {
        // SAFETY: The demo owns this live control on the calling thread and the insertion
        // handle is ignored by SWP_NOZORDER.
        unsafe {
            SetWindowPos(
                self.hwnd,
                null_mut(),
                b.x,
                b.y,
                b.width,
                b.height,
                SWP_NOACTIVATE | SWP_NOZORDER,
            ) != 0
        }
    }
}
