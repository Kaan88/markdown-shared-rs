//! A native cursor handle as the window's cursor ([`Cx::set_raw_cursor`]): for a cursor the
//! toolkit's [`Cursor`](crate::cursor::Cursor) cannot name, such as the custom cursor a web
//! view hands over. The system side is `platform/raw_cursor.rs`.

use super::Cx;

impl<M: 'static> Cx<'_, M> {
    /// Shows `cursor`, a native cursor handle, over the window's client area from now on: on
    /// Windows an `HCURSOR` (WebView2's `ICoreWebView2CompositionController::get_Cursor`, in
    /// its `CursorChanged` for a page's custom cursor). The handle stays the caller's, who
    /// keeps it alive while it is shown; the host never destroys it. It lasts until the next
    /// [`set_cursor`](Self::set_cursor) or `set_raw_cursor(null)`, which go back to the
    /// toolkit's cursors; on the window's resize band the host's resize cursors show over it.
    /// True when the system took it; false elsewhere than Windows (where the handle is not
    /// looked at) and for a window the host cannot reach.
    pub fn set_raw_cursor(&mut self, cursor: *mut std::ffi::c_void) -> bool {
        #[cfg(windows)]
        {
            let Some(h) = super::run::hwnd(self.window) else {
                return false;
            };
            let raw = (!cursor.is_null()).then_some(cursor as isize);
            crate::platform::raw_cursor::set(h, raw)
        }
        #[cfg(not(windows))]
        {
            let _ = cursor;
            false
        }
    }

    /// Ends a raw cursor, when one is in force (a lookup when none is).
    #[cfg(windows)]
    pub(super) fn end_raw_cursor(&mut self) {
        if let Some(h) = super::run::hwnd(self.window)
            && crate::platform::raw_cursor::in_force(h)
        {
            crate::platform::raw_cursor::set(h, None);
        }
    }
}
