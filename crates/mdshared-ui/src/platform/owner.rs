//! Windows: which window is in front, bringing one there, and whether the thread is in the
//! system's own move loop: what the host needs for several windows and winit does not give.
//!
//! winit's `Window::focus_window` presses and releases the Alt key (`SendInput`) to be allowed to
//! take the foreground. The person may be typing elsewhere, so the host does not use it here:
//! [`bring_forward`] asks plainly, and when the system refuses (another application is in use)
//! it flashes the taskbar button instead, as it does for every application.
//!
//! The move loop begins without a word from winit, and a person who holds the frame still causes
//! no event in it at all. [`on_move`] keeps a wake that [`move_begins`] calls when it begins; the
//! host's own window procedure ([`title_theme`](super::title_theme)), which is in front of every
//! host window, tells it.
//!
//! Deliberately not here: the ownership itself and the disabled owner of a modal window, which
//! winit does (`with_owner_window`, `set_enable`), and any window that is not the host's.

use std::cell::RefCell;
use std::rc::Rc;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GUI_INMOVESIZE, GUITHREADINFO, GetForegroundWindow, GetGUIThreadInfo, SetForegroundWindow,
};

thread_local! {
    /// What to call when the system's move loop begins on this thread.
    static ON_MOVE: RefCell<Option<Rc<dyn Fn()>>> = const { RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// Makes [`in_move_loop`] answer true, for a test that runs a loop of its own as the
    /// system's: the real one would need the pointer.
    pub(crate) static MOVING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Has `wake` called each time the system's move loop begins on this thread, in place of the one
/// given before; `None` for none.
pub(crate) fn on_move(wake: Option<Rc<dyn Fn()>>) {
    ON_MOVE.with(|m| *m.borrow_mut() = wake);
}

/// The system's move loop begins (`WM_ENTERSIZEMOVE` came to a window of this thread).
pub(crate) fn move_begins() {
    // Cloned out: the wake may come back into `on_move`.
    let wake = ON_MOVE.with(|m| m.borrow().clone());
    if let Some(wake) = wake {
        wake();
    }
}

/// Whether `hwnd` is the foreground window, also while a child of it has the keyboard.
pub(crate) fn in_front(hwnd: isize) -> bool {
    // SAFETY: no arguments; the answer may be null, which is no window's handle.
    let front = unsafe { GetForegroundWindow() };
    #[cfg(test)]
    let front = if front.is_null() {
        // The desktop of the loop's tests is never shown and has no foreground window: the
        // thread's active window is what would be it.
        // SAFETY: no arguments; the answer may be null.
        unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow() }
    } else {
        front
    };
    hwnd != 0 && front as isize == hwnd
}

/// Makes `hwnd`, a visible window of this process, the foreground window. False when the system
/// refuses, or for a handle that is no window.
pub(crate) fn bring_forward(hwnd: isize) -> bool {
    // SAFETY: the call takes a handle by value; a stale one makes it answer 0.
    unsafe { SetForegroundWindow(hwnd as HWND) != 0 }
}

/// Whether this thread is in the loop the system runs while a person moves or resizes a window.
/// winit's own loop stands still then, and with it every deadline of the other windows.
pub(crate) fn in_move_loop() -> bool {
    #[cfg(test)]
    if MOVING.with(std::cell::Cell::get) {
        return true;
    }
    // SAFETY: a record of plain numbers and handles, for which all zero is a value.
    let mut info: GUITHREADINFO = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
    // SAFETY: `info` is a live record with its size set; the thread is this one.
    let read = unsafe { GetGUIThreadInfo(GetCurrentThreadId(), &mut info) };
    read != 0 && info.flags & GUI_INMOVESIZE != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_window_is_not_in_front_and_cannot_be_brought_there() {
        assert!(!in_front(0));
        assert!(!bring_forward(0));
        assert!(!in_front(-1) && !bring_forward(-1));
    }

    #[test]
    fn the_wake_given_last_is_called_when_a_move_begins_and_none_is_after_it_was_taken_back() {
        let count = Rc::new(std::cell::Cell::new((0, 0)));
        move_begins();
        let first = count.clone();
        on_move(Some(Rc::new(move || {
            first.set((first.get().0 + 1, first.get().1));
        })));
        move_begins();
        let second = count.clone();
        on_move(Some(Rc::new(move || {
            second.set((second.get().0, second.get().1 + 1));
            // Taking it back from inside is allowed.
            on_move(None);
        })));
        move_begins();
        move_begins();
        assert_eq!(count.get(), (1, 1));
    }

    #[test]
    fn a_thread_that_moves_no_window_is_not_in_the_move_loop() {
        assert!(!in_move_loop());
    }
}
