//! Win32 edge of the example: read the window's dark title-bar attribute, and send the
//! example's own window the message the system broadcasts after a settings change. No setting
//! is changed and no other window is told.

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute;
use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_SETTINGCHANGE};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// `DWMWA_USE_IMMERSIVE_DARK_MODE`.
const DARK_MODE: u32 = 20;

fn hwnd(window: &Window) -> Option<HWND> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
        _ => None,
    }
}

/// The window's dark title-bar attribute as DWM has it; `None` where it cannot be read.
pub(super) fn dark(window: &Window) -> Option<bool> {
    let hwnd = hwnd(window)?;
    let mut value: i32 = 0;
    // SAFETY: `value` is a 4-byte local valid for the write, and its size is passed; the
    // handle is the live window's.
    let hr = unsafe { DwmGetWindowAttribute(hwnd, DARK_MODE, (&raw mut value).cast(), 4) };
    (hr == 0).then_some(value != 0)
}

/// Sends `window`, and only it, a `WM_SETTINGCHANGE` naming the colour set, as the system
/// does to every top-level window when the app mode or the accent changes. False when the
/// window has no Win32 handle.
pub(super) fn settings_change(window: &Window) -> bool {
    let Some(hwnd) = hwnd(window) else {
        return false;
    };
    let area: Vec<u16> = "ImmersiveColorSet\0".encode_utf16().collect();
    // SAFETY: the window is this thread's own and alive; `area` is a NUL-terminated string
    // that outlives the call, which returns when the window's procedure has handled it.
    unsafe { SendMessageW(hwnd, WM_SETTINGCHANGE, 0, area.as_ptr() as isize) };
    true
}
