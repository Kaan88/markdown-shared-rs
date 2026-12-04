//! Where the mouse cursor is, in a window's own client coordinates (Windows). The host asks it
//! when the first file of a drop arrives ([`Config::file_drop_points`](crate::host::Config)).
//!
//! Deliberately not here: the conversion to logical pixels and the test for "outside"; those are
//! [`client_point`](crate::host) arithmetic on plain numbers, kept out of the system's edge.

use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, GetCursorPos};

/// The cursor's position relative to the top-left of `hwnd`'s client area, and the client area's
/// size, both in device px: `((x, y), (width, height))`. The position may be negative or past
/// the size when the cursor is outside. `None` when the system refuses any of the three calls.
pub fn cursor_in_client(hwnd: isize) -> Option<((i32, i32), (i32, i32))> {
    let h = hwnd as HWND;
    let mut pt = POINT { x: 0, y: 0 };
    let mut client = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: both out-pointers reference live locals of the right type for the calls.
    unsafe {
        if GetCursorPos(&mut pt) == 0 || ScreenToClient(h, &mut pt) == 0 {
            return None;
        }
        if GetClientRect(h, &mut client) == 0 {
            return None;
        }
    }
    Some(((pt.x, pt.y), (client.right, client.bottom)))
}
