//! Windows: a one-shot timer for a held layer frame ([`Cx::hold_layers`]), so that its time
//! limit is kept inside the system's own message loops too.
//!
//! The host's loop wakes at its deadlines through winit's `ControlFlow::WaitUntil`, which the
//! system's modal loops know nothing of: while a person drags the window's border and holds
//! the pointer still, the sizing loop waits for input alone, and a held frame whose content
//! never answers would stay uncommitted, and the window undrawn at its new size, until the
//! pointer moved again (measured with `examples/layers webresize --drag --silent`). A timer
//! made with `SetTimer` and a timer procedure is dispatched by every message loop of the
//! thread, the modal ones included: [`arm`] sets one on the host's window, and its procedure
//! calls the wake the host gave, which sends the host's loop a message (delivered inside the
//! modal loop too). The host then commits the frame and draws what waited.
//!
//! Who owns what: the host owns the wake and calls [`arm`] after each held frame; a later
//! [`arm`] for the same window replaces the timer. The timer ends itself when it fires.
//! Deliberately not here: deciding whether a hold is due (the host's books), other systems.
//!
//! [`Cx::hold_layers`]: crate::host::Cx::hold_layers

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

/// The timer's id on the host's window. The host sets no other timer of its own there.
const ID: usize = 0x4d44_4c48; // "MDLH"

/// What a timer calls when it fires.
type Wake = Rc<dyn Fn()>;

thread_local! {
    /// The wake of each window of this thread that armed a timer once.
    static WAKES: RefCell<Vec<(isize, Wake)>> = const { RefCell::new(Vec::new()) };
}

/// Calls `wake` once, on this thread, `after` from now (at least the system's least timer
/// period, about 10 ms, and rounded up to whole milliseconds), from whichever message loop
/// the thread is in. `hwnd` is a window of this thread. A timer armed before for the window
/// is replaced, and its wake with it. False when the system refused the timer.
pub(crate) fn arm(hwnd: isize, after: Duration, wake: Wake) -> bool {
    WAKES.with(|w| {
        let mut w = w.borrow_mut();
        match w.iter_mut().find(|e| e.0 == hwnd) {
            Some(e) => e.1 = wake,
            None => w.push((hwnd, wake)),
        }
    });
    let ms = u32::try_from(after.as_micros().div_ceil(1000)).unwrap_or(u32::MAX);
    // SAFETY: `fired` has a timer procedure's signature; the window belongs to this thread
    // (the host's), and a stale handle only makes the call fail.
    unsafe { SetTimer(hwnd as HWND, ID, ms.max(1), Some(fired)) != 0 }
}

/// The timer procedure: ends the timer and calls the window's wake.
///
/// # Safety
/// Called by the system's message dispatch on the window's thread.
unsafe extern "system" fn fired(hwnd: HWND, _msg: u32, id: usize, _time: u32) {
    // SAFETY: the timer of this window that called us.
    unsafe { KillTimer(hwnd, id) };
    let wake = WAKES.with(|w| {
        w.borrow()
            .iter()
            .find(|e| e.0 == hwnd as isize)
            .map(|e| e.1.clone())
    });
    if let Some(wake) = wake {
        wake();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::time::Instant;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE,
        PeekMessageW, RegisterClassW, TranslateMessage, WNDCLASSW, WS_POPUP,
    };

    fn window() -> HWND {
        let name: Vec<u16> = "mdshared-hold-timer-test\0".encode_utf16().collect();
        // SAFETY: the class and the window are made with live, NUL-terminated strings; a
        // class registered twice only fails the registration.
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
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

    /// Dispatches this thread's messages until `done` or two seconds have passed.
    fn pump_until(done: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(2);
        // SAFETY: a message record on the stack, filled and dispatched on this thread.
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while !done() && Instant::now() < end {
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                std::thread::yield_now();
            }
        }
    }

    #[test]
    fn an_armed_timer_calls_its_wake_once_and_a_second_arming_replaces_the_first() {
        let hwnd = window();
        assert!(!hwnd.is_null());
        let h = hwnd as isize;
        let first = Rc::new(Cell::new(0));
        let second = Rc::new(Cell::new(0));
        let f = first.clone();
        assert!(arm(
            h,
            Duration::from_millis(10),
            Rc::new(move || f.set(f.get() + 1))
        ));
        let s = second.clone();
        assert!(arm(
            h,
            Duration::from_millis(10),
            Rc::new(move || s.set(s.get() + 1))
        ));
        pump_until(|| second.get() > 0);
        assert_eq!((first.get(), second.get()), (0, 1));
        // One-shot: more pumping calls it no more.
        let more = Instant::now() + Duration::from_millis(80);
        pump_until(|| Instant::now() >= more);
        assert_eq!(second.get(), 1);
        // SAFETY: the window made above, on this thread.
        unsafe { DestroyWindow(hwnd) };
    }
}
