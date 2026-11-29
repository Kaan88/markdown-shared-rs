//! Windows' explicit composition cancellation for the host. The caller owns the editor
//! and the decision to discard its preedit; this does not change IME permission or focus.

use windows_sys::Win32::UI::Input::Ime::{
    CPS_CANCEL, ImmGetContext, ImmNotifyIME, ImmReleaseContext, NI_COMPOSITIONSTR,
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

pub(crate) fn cancel(window: &Window) -> bool {
    let Ok(handle) = window.window_handle() else {
        return false;
    };
    let RawWindowHandle::Win32(raw) = handle.as_raw() else {
        return false;
    };
    let hwnd = raw.hwnd.get() as _;
    // SAFETY: The borrowed window handle keeps the HWND valid on the host's window thread.
    let context = unsafe { ImmGetContext(hwnd) };
    if context.is_null() {
        return false;
    }
    // SAFETY: The context was obtained above for this HWND; the action and index request
    // cancellation and need no additional data. Release the same context even on failure.
    unsafe {
        let cancelled = ImmNotifyIME(context, NI_COMPOSITIONSTR, CPS_CANCEL, 0) != 0;
        ImmReleaseContext(hwnd, context);
        cancelled
    }
}
