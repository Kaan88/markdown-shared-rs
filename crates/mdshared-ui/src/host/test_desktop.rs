//! For the loop's tests on Windows: a desktop of their own, and the few system calls with which
//! they do to a window what a person or the system would.
//!
//! The windows of a thread are on the thread's desktop. One made by [`enter`] is never switched
//! to, so nothing on it is ever seen, takes the keyboard from the person at work or reads what
//! they type. Every call here is for windows of the calling thread.
//!
//! Deliberately not here: the loop and the application of the tests (`loop_tests.rs`), which need
//! no system call of their own.

use std::cell::{Cell, RefCell};
use std::ptr::null;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::System::StationsAndDesktops::{CreateDesktopW, SetThreadDesktop};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetActiveWindow, IsWindowEnabled, SetActiveWindow,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DestroyWindow, DispatchMessageW, EnumThreadWindows, GW_OWNER, GWL_STYLE,
    GWLP_WNDPROC, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextW, IsIconic, IsWindow,
    IsWindowVisible, MSG, PM_REMOVE, PeekMessageW, PostMessageW, SC_RESTORE, SW_MINIMIZE,
    SW_RESTORE, SWP_NOSIZE, SendMessageW, SetWindowLongPtrW, ShowWindow, SwitchToThisWindow,
    TranslateMessage, WINDOWPOS, WM_APP, WM_CLOSE, WM_DPICHANGED, WM_ENTERSIZEMOVE,
    WM_EXITSIZEMOVE, WM_SYSCOMMAND, WM_WINDOWPOSCHANGED, WNDPROC, WS_THICKFRAME,
};

/// Moves this thread, which must not have a window yet, to a desktop that is never shown. Panics
/// when it cannot: a test must not open its windows where the person works.
pub(super) fn enter() {
    let name: Vec<u16> = format!("mdshared-host-tests-{}", std::process::id())
        .encode_utf16()
        .chain([0])
        .collect();
    const GENERIC_ALL: u32 = 0x1000_0000;
    // SAFETY: the name ends with a zero and lives through the call; the others may be null.
    let desktop = unsafe { CreateDesktopW(name.as_ptr(), null(), null(), 0, GENERIC_ALL, null()) };
    assert!(!desktop.is_null(), "no desktop for the tests");
    // SAFETY: the handle was just made, and is kept until the process ends.
    let moved = unsafe { SetThreadDesktop(desktop) };
    assert!(moved != 0, "the thread could not go to its own desktop");
}

/// Whether a person could work in the window: not disabled.
pub(super) fn enabled(h: isize) -> bool {
    // SAFETY: a handle by value; a stale one answers 0.
    unsafe { IsWindowEnabled(h as HWND) != 0 }
}

pub(super) fn visible(h: isize) -> bool {
    // SAFETY: as in `enabled`.
    unsafe { IsWindowVisible(h as HWND) != 0 }
}

pub(super) fn exists(h: isize) -> bool {
    // SAFETY: as in `enabled`.
    unsafe { IsWindow(h as HWND) != 0 }
}

pub(super) fn minimized(h: isize) -> bool {
    // SAFETY: as in `enabled`.
    unsafe { IsIconic(h as HWND) != 0 }
}

/// The window of this thread that has the keyboard, 0 for none. A desktop that is not shown has
/// no foreground window, but each thread on it has an active one, which showing a window and
/// `SetForegroundWindow` change as they change the foreground on a desktop that is shown. (A hide
/// does not: on a shown desktop the system then activates another window.)
pub(super) fn active() -> isize {
    // SAFETY: no arguments; the answer may be null.
    unsafe { GetActiveWindow() as isize }
}

/// Gives the keyboard to the window, a visible one of this thread.
pub(super) fn activate(h: isize) {
    // SAFETY: as in `enabled`.
    unsafe { SetActiveWindow(h as HWND) };
}

/// The window's owner as the system knows it; 0 for none.
pub(super) fn owner(h: isize) -> isize {
    // SAFETY: as in `enabled`.
    unsafe { GetWindow(h as HWND, GW_OWNER) as isize }
}

/// Whether the system lets a person size the window by its frame.
pub(super) fn sizable(h: isize) -> bool {
    // SAFETY: as in `enabled`.
    let style = unsafe { GetWindowLongPtrW(h as HWND, GWL_STYLE) };
    style as u32 & WS_THICKFRAME != 0
}

/// The window's rectangle on the desktop: left, top, right, bottom.
pub(super) fn rect(h: isize) -> (i32, i32, i32, i32) {
    let mut r = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: `r` is live and writable.
    unsafe { GetWindowRect(h as HWND, &mut r) };
    (r.left, r.top, r.right, r.bottom)
}

/// Asks the window to close, as its taskbar button or Alt+F4 does.
pub(super) fn ask_to_close(h: isize) {
    // SAFETY: a message without pointers.
    unsafe { PostMessageW(h as HWND, WM_CLOSE, 0, 0) };
}

/// Destroys the window without a word to its application.
pub(super) fn destroy(h: isize) {
    // SAFETY: a window of this thread, which alone may destroy it.
    unsafe { DestroyWindow(h as HWND) };
}

pub(super) fn minimize(h: isize) {
    // SAFETY: as in `enabled`.
    unsafe { ShowWindow(h as HWND, SW_MINIMIZE) };
}

pub(super) fn restore(h: isize) {
    // SAFETY: as in `enabled`.
    unsafe { ShowWindow(h as HWND, SW_RESTORE) };
}

/// Asks the window to come back from being minimized, as its taskbar button's menu does. It does so
/// with the thread's next messages.
pub(super) fn ask_to_restore(h: isize) {
    // SAFETY: a message without pointers.
    unsafe { PostMessageW(h as HWND, WM_SYSCOMMAND, SC_RESTORE as WPARAM, 0) };
}

/// Switches to the window, as Alt+Tab and the taskbar button do.
pub(super) fn switch_to(h: isize) {
    // SAFETY: as in `enabled`.
    unsafe { SwitchToThisWindow(h as HWND, 1) };
}

/// Tells the window that it is on a monitor of `dpi` now, as a move there does, and suggests the
/// rectangle it has.
pub(super) fn change_dpi(h: isize, dpi: u32) {
    let (left, top, right, bottom) = rect(h);
    let r = RECT {
        left,
        top,
        right,
        bottom,
    };
    let both = (dpi | dpi << 16) as usize;
    // SAFETY: the rectangle lives through the call, which returns when the window has handled it.
    unsafe { SendMessageW(h as HWND, WM_DPICHANGED, both, &raw const r as LPARAM) };
}

thread_local! {
    /// The procedure in front of which `change_dpi_when_sized` put its own, and the dots per inch.
    static SIZED: Cell<(isize, u32)> = const { Cell::new((0, 0)) };
}

/// The next time the window is given a size, tells it in the middle of that call that it is on a
/// monitor of `dpi` now: what the system does when the size takes the greater part of the window
/// over the edge between two monitors.
pub(super) fn change_dpi_when_sized(h: isize, dpi: u32) {
    // SAFETY: a window of this thread; `sized_procedure` has a window procedure's signature and
    // passes every message on to the procedure it replaced, which it puts back.
    unsafe {
        let prev = GetWindowLongPtrW(h as HWND, GWLP_WNDPROC);
        SIZED.set((prev, dpi));
        SetWindowLongPtrW(
            h as HWND,
            GWLP_WNDPROC,
            sized_procedure as *const () as usize as isize,
        );
    }
}

unsafe extern "system" fn sized_procedure(
    h: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let (prev, dpi) = SIZED.get();
    // SAFETY: for this message `lparam` points at the WINDOWPOS of the change.
    let sized = msg == WM_WINDOWPOSCHANGED
        && unsafe { (*(lparam as *const WINDOWPOS)).flags & SWP_NOSIZE == 0 };
    if sized {
        // SAFETY: the window's own procedure goes back before anything else runs.
        unsafe { SetWindowLongPtrW(h, GWLP_WNDPROC, prev) };
    }
    // SAFETY: `prev` is the procedure `change_dpi_when_sized` read from this window.
    let result = unsafe {
        CallWindowProcW(
            std::mem::transmute::<isize, WNDPROC>(prev),
            h,
            msg,
            wparam,
            lparam,
        )
    };
    if sized {
        change_dpi(h as isize, dpi);
    }
    result
}

/// Asks the window for its accessibility tree, as a screen reader's first question does. True
/// when it has one to answer with.
#[cfg(feature = "a11y")]
pub(super) fn ask_for_tree(h: isize) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::WM_GETOBJECT;
    const ROOT: i32 = -25; // UiaRootObjectId
    // SAFETY: a message without pointers.
    unsafe { SendMessageW(h as HWND, WM_GETOBJECT, 0, ROOT as LPARAM) != 0 }
}

/// The titles of this thread's top-level windows that have one.
pub(super) fn titles() -> Vec<String> {
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> i32 {
        let mut text = [0u16; 128];
        // SAFETY: the buffer is live and its length is given.
        let n = unsafe { GetWindowTextW(h, text.as_mut_ptr(), text.len() as i32) };
        if n > 0 {
            // SAFETY: `out` is the vector `titles` waits with, on this thread.
            let out = unsafe { &mut *(out as *mut Vec<String>) };
            out.push(String::from_utf16_lossy(&text[..n as usize]));
        }
        1
    }
    let mut out: Vec<String> = Vec::new();
    // SAFETY: `each` has the callback's signature and gets the live vector.
    unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(each), &raw mut out as LPARAM) };
    out
}

/// The message that has [`hold_frame`]'s procedure run its loop.
const HOLD: u32 = WM_APP + 77;

thread_local! {
    /// The procedure in front of which `hold_frame` put its own.
    static HELD: Cell<isize> = const { Cell::new(0) };
    /// What the person who holds the frame waits for.
    static UNTIL: RefCell<Option<Box<dyn Fn() -> bool>>> = const { RefCell::new(None) };
    /// When the loop of `hold_frame` began last.
    static BEGAN: Cell<Option<Instant>> = const { Cell::new(None) };
    /// The loop of `hold_frame` runs now.
    static HOLDING: Cell<bool> = const { Cell::new(false) };
}

/// Whether this is inside the loop that [`hold_frame`] began.
pub(super) fn holding() -> bool {
    HOLDING.get()
}

/// When the loop that [`hold_frame`] asked for began; `None` when it has not.
pub(super) fn hold_began() -> Option<Instant> {
    BEGAN.get()
}

/// Has the window behave as while a person holds its frame without moving it, until `until` says
/// so (ten seconds at most): its procedure runs a message loop of its own, begun with
/// `WM_ENTERSIZEMOVE` and ended with `WM_EXITSIZEMOVE`. It begins with the thread's next message,
/// outside every call of the host's, as the real one does.
pub(super) fn hold_frame(h: isize, until: impl Fn() -> bool + 'static) {
    let window = h as HWND;
    BEGAN.set(None);
    UNTIL.set(Some(Box::new(until)));
    // SAFETY: a window of this thread; `hold_procedure` has a window procedure's signature and passes
    // every message but its own on to the procedure it replaced, which it puts back.
    unsafe {
        let prev = GetWindowLongPtrW(window, GWLP_WNDPROC);
        HELD.set(prev);
        SetWindowLongPtrW(
            window,
            GWLP_WNDPROC,
            hold_procedure as *const () as usize as isize,
        );
        PostMessageW(window, HOLD, 0, 0);
    }
}

unsafe extern "system" fn hold_procedure(
    h: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let prev = HELD.get();
    if msg != HOLD {
        // SAFETY: `prev` is the procedure `hold_frame` read from this window.
        return unsafe {
            CallWindowProcW(
                std::mem::transmute::<isize, WNDPROC>(prev),
                h,
                msg,
                wparam,
                lparam,
            )
        };
    }
    // SAFETY: the window's own procedure goes back before anything else runs.
    unsafe {
        SetWindowLongPtrW(h, GWLP_WNDPROC, prev);
        SendMessageW(h, WM_ENTERSIZEMOVE, 0, 0);
    }
    let until = UNTIL.take().unwrap_or_else(|| Box::new(|| true));
    BEGAN.set(Some(Instant::now()));
    HOLDING.set(true);
    pump_until(&*until);
    HOLDING.set(false);
    // SAFETY: a message without pointers.
    unsafe { SendMessageW(h, WM_EXITSIZEMOVE, 0, 0) };
    0
}

/// Handles this thread's messages until `until`, as the system's own loops do.
fn pump_until(until: &dyn Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !until() && Instant::now() < end {
        // SAFETY: `msg` is live; the messages are this thread's own.
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
