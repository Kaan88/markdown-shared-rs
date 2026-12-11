//! Windows: a native cursor handle (`HCURSOR`) shown over a window's client area in place of
//! winit's cursor, for [`Cx::set_raw_cursor`](crate::host::Cx::set_raw_cursor): a custom cursor
//! a web view hands over (WebView2's `CursorChanged`, `ICoreWebView2CompositionController::
//! Cursor`), which winit's cursor types cannot carry.
//!
//! winit sets its own cursor at every `WM_SETCURSOR`, so a cursor set beside it lasts until the
//! pointer next moves. While a raw cursor is in force for a window, a procedure put in front of
//! the window's own (as [`snap`](crate::snap) does, with `SetWindowLongPtrW`, not
//! `SetWindowSubclass`, for the same reason) answers `WM_SETCURSOR` over the client area with
//! it, and passes everything else, and every `WM_SETCURSOR` while none is in force or the raw
//! cursor stands aside ([`stand_aside`]: the host shows a resize cursor on the edge band), to
//! winit. The procedure is put in front the first time a raw cursor is set and stays for the
//! life of the window; with no raw cursor it only passes messages on.
//!
//! Who owns what: the handle stays the caller's, who keeps it alive while it is in force; this
//! module never destroys it. Deliberately not here: loading or making cursors, and other
//! systems.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, GWLP_WNDPROC, GetCursorPos, GetWindowLongPtrW,
    GetWindowThreadProcessId, HTCLIENT, SendMessageW, SetCursor, SetWindowLongPtrW, WM_MOUSEMOVE,
    WM_NCDESTROY, WM_SETCURSOR, WNDPROC, WindowFromPoint,
};

/// What is kept for a window whose procedure was replaced by [`raw_cursor_proc`].
struct Entry {
    hwnd: isize,
    /// The window procedure that was in place (winit's, or another stand-in's).
    prev: isize,
    /// The raw cursor in force, if any.
    cursor: Cell<Option<isize>>,
    /// The host shows a cursor of its own (a resize cursor): winit's goes through.
    aside: Cell<bool>,
}

thread_local! {
    /// The windows of this thread that were given a raw cursor once. A window handles its
    /// messages on its own thread, so a thread-local is all the sharing there is.
    static ENTRIES: RefCell<Vec<Rc<Entry>>> = const { RefCell::new(Vec::new()) };
}

fn entry(hwnd: isize) -> Option<Rc<Entry>> {
    ENTRIES.with(|e| e.borrow().iter().find(|x| x.hwnd == hwnd).cloned())
}

/// Whether a raw cursor is in force for `hwnd` (set, whether or not it stands aside).
pub(crate) fn in_force(hwnd: isize) -> bool {
    entry(hwnd).is_some_and(|e| e.cursor.get().is_some())
}

/// Shows `cursor` (an `HCURSOR`) over the client area of `hwnd`, a window of this thread, from
/// now on, or with `None` goes back to winit's cursor. False when nothing was done: a window
/// of another thread, or one whose procedure cannot be read. The change shows at once when the
/// pointer is over the window.
pub(crate) fn set(hwnd: isize, cursor: Option<isize>) -> bool {
    let window = hwnd as HWND;
    // SAFETY: the two calls take no pointers (a null process id is allowed); a stale handle
    // only makes the first return 0.
    let same_thread =
        unsafe { GetWindowThreadProcessId(window, std::ptr::null_mut()) == GetCurrentThreadId() };
    if !same_thread {
        return false;
    }
    let entry = match entry(hwnd) {
        Some(entry) => entry,
        None if cursor.is_none() => return true,
        None => {
            // SAFETY: reads the window procedure of a live window of this thread.
            let prev = unsafe { GetWindowLongPtrW(window, GWLP_WNDPROC) };
            if prev == 0 {
                return false;
            }
            let entry = Rc::new(Entry {
                hwnd,
                prev,
                cursor: Cell::new(None),
                aside: Cell::new(false),
            });
            // The entry is in place before the procedure that looks for it.
            ENTRIES.with(|e| e.borrow_mut().push(entry.clone()));
            // SAFETY: `raw_cursor_proc` is an `extern "system"` function with a window
            // procedure's signature that calls `prev` for everything it does not answer; the
            // window belongs to this thread.
            unsafe {
                SetWindowLongPtrW(
                    window,
                    GWLP_WNDPROC,
                    raw_cursor_proc as *const () as usize as isize,
                )
            };
            entry
        }
    };
    if entry.cursor.replace(cursor) != cursor {
        refresh(window);
    }
    true
}

/// While `aside` is true the raw cursor of `hwnd` stands aside and winit's shows (the host
/// shows a resize cursor on the window's edge band); it comes back when `aside` is false again.
/// Nothing for a window that never had a raw cursor.
pub(crate) fn stand_aside(hwnd: isize, aside: bool) {
    if let Some(entry) = entry(hwnd)
        && entry.aside.replace(aside) != aside
        && entry.cursor.get().is_some()
    {
        refresh(hwnd as HWND);
    }
}

/// Has the cursor set again now when the pointer is over `window`: the window is sent the
/// `WM_SETCURSOR` a move would bring.
fn refresh(window: HWND) {
    let mut pt = POINT { x: 0, y: 0 };
    // SAFETY: `pt` is a live local; the message carries no pointer, and is sent to a window of
    // this thread (checked by the callers), so it is handled before the call returns.
    unsafe {
        if GetCursorPos(&mut pt) != 0 && WindowFromPoint(pt) == window {
            let lparam = (HTCLIENT & 0xffff) | (WM_MOUSEMOVE << 16);
            SendMessageW(window, WM_SETCURSOR, window as WPARAM, lparam as LPARAM);
        }
    }
}

/// What the window procedure answers `WM_SETCURSOR` with: `Some(cursor)` to set it and answer
/// TRUE, `None` to pass the message on. Over the client area only (the low word of `lparam`).
fn answer(cursor: Option<isize>, aside: bool, lparam: LPARAM) -> Option<isize> {
    let hit = (lparam as u32 & 0xffff) as u16;
    cursor.filter(|_| !aside && u32::from(hit) == HTCLIENT)
}

/// The window procedure that stands in front of the window's own.
///
/// # Safety
/// Called by Windows as the window procedure of a window of this thread.
unsafe extern "system" fn raw_cursor_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let Some(state) = entry(hwnd as isize) else {
        // Cannot happen: the entry is made before the procedure is set, and removed only after
        // the window's last message.
        // SAFETY: the default procedure for the message received.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    // SAFETY: `prev` came from `GetWindowLongPtrW(GWLP_WNDPROC)` of this window, a window
    // procedure or a handle `CallWindowProcW` knows how to call; `WNDPROC` is an optional
    // function pointer of the same size. `hwnd` is the live window being handled.
    let pass = |msg, wparam, lparam| unsafe {
        CallWindowProcW(
            std::mem::transmute::<isize, WNDPROC>(state.prev),
            hwnd,
            msg,
            wparam,
            lparam,
        )
    };
    match msg {
        WM_SETCURSOR => match answer(state.cursor.get(), state.aside.get(), lparam) {
            Some(cursor) => {
                // SAFETY: the caller keeps the handle alive while it is in force; a dead one
                // only fails to show.
                unsafe { SetCursor(cursor as _) };
                1
            }
            None => pass(msg, wparam, lparam),
        },
        WM_NCDESTROY => {
            let result = pass(msg, wparam, lparam);
            ENTRIES.with(|e| e.borrow_mut().retain(|x| x.hwnd != hwnd as isize));
            result
        }
        _ => pass(msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, HTCAPTION, IDC_HAND, LoadCursorW, RegisterClassW,
        WNDCLASSW, WS_POPUP,
    };

    thread_local! {
        /// How many `WM_SETCURSOR` reached the window's own procedure (winit's stand-in).
        static PASSED: Cell<usize> = const { Cell::new(0) };
    }

    unsafe extern "system" fn inner(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if msg == WM_SETCURSOR {
            PASSED.with(|p| p.set(p.get() + 1));
            return 0;
        }
        // SAFETY: the default procedure for the message received.
        unsafe { DefWindowProcW(hwnd, msg, w, l) }
    }

    fn window() -> HWND {
        let name: Vec<u16> = "mdshared-raw-cursor-test\0".encode_utf16().collect();
        // SAFETY: the class and the window are made with live, NUL-terminated strings; a
        // class registered twice (a second test) only fails the registration.
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(inner),
                lpszClassName: name.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&class);
            CreateWindowExW(
                0,
                name.as_ptr(),
                name.as_ptr(),
                WS_POPUP,
                0,
                0,
                10,
                10,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        }
    }

    fn send(hwnd: HWND, hit: u32) -> LRESULT {
        // SAFETY: a message without pointers to a window of this thread.
        unsafe { SendMessageW(hwnd, WM_SETCURSOR, hwnd as WPARAM, (hit & 0xffff) as LPARAM) }
    }

    #[test]
    fn the_answer_sets_the_raw_cursor_over_the_client_area_only_and_not_while_aside() {
        let client = HTCLIENT as LPARAM | ((WM_MOUSEMOVE as LPARAM) << 16);
        assert_eq!(answer(Some(7), false, client), Some(7));
        assert_eq!(answer(Some(7), true, client), None);
        assert_eq!(answer(None, false, client), None);
        assert_eq!(answer(Some(7), false, HTCAPTION as LPARAM), None);
        assert_eq!(answer(Some(7), false, -1), None);
    }

    #[test]
    fn a_raw_cursor_answers_set_cursor_until_cleared_and_stands_aside_on_asking() {
        let hwnd = window();
        assert!(!hwnd.is_null());
        let h = hwnd as isize;
        // SAFETY: a shared system cursor; it is never destroyed.
        let hand = unsafe { LoadCursorW(std::ptr::null_mut(), IDC_HAND) } as isize;
        PASSED.with(|p| p.set(0));
        // Clearing a window that never had one does nothing and puts nothing in front.
        assert!(set(h, None));
        assert!(entry(h).is_none());
        assert_eq!(send(hwnd, HTCLIENT), 0);
        assert_eq!(PASSED.with(Cell::get), 1);
        // In force: answered here, not passed on; over the caption, passed on.
        assert!(set(h, Some(hand)));
        assert!(in_force(h));
        let before = PASSED.with(Cell::get);
        assert_eq!(send(hwnd, HTCLIENT), 1);
        assert_eq!(PASSED.with(Cell::get), before);
        send(hwnd, HTCAPTION);
        assert_eq!(PASSED.with(Cell::get), before + 1);
        // Aside: winit's.
        stand_aside(h, true);
        let before = PASSED.with(Cell::get);
        assert_eq!(send(hwnd, HTCLIENT), 0);
        assert_eq!(PASSED.with(Cell::get), before + 1);
        stand_aside(h, false);
        assert_eq!(send(hwnd, HTCLIENT), 1);
        // Cleared: winit's again.
        assert!(set(h, None));
        assert!(!in_force(h));
        let before = PASSED.with(Cell::get);
        assert_eq!(send(hwnd, HTCLIENT), 0);
        assert_eq!(PASSED.with(Cell::get), before + 1);
        // The window's end takes the entry away.
        // SAFETY: the window made above, on this thread.
        unsafe { DestroyWindow(hwnd) };
        assert!(entry(h).is_none());
    }
}
