//! Windows: keeps a window of the host in the background ([`Config::background`]), so that a
//! test run, an automation run or a screenshot run never takes the keyboard from what the person
//! at the machine is doing, and never comes up over it.
//!
//! [`Config::background`]: crate::host::Config::background
//!
//! **What it does to the window.** [`keep`] puts the window, still hidden, just behind the
//! window that is in the foreground now (unless that one is always on top, or is the process's
//! own), gives it the extended style `WS_EX_NOACTIVATE`, and puts a window procedure in front of
//! winit's that
//!
//! - answers `WM_MOUSEACTIVATE` with `MA_NOACTIVATE`: a press in the window is delivered to the
//!   application, but does not activate the window;
//! - keeps `WS_EX_NOACTIVATE` through `WM_STYLECHANGING`: winit writes the whole extended style
//!   again after many of its own calls (a show, a maximize), which would drop it. With the style
//!   the system does not activate the window when the foreground window is closed or minimized,
//!   and a move by its title row (`drag_window`) runs without activating it;
//! - inside [`quietly`], adds `SWP_NOACTIVATE` and `SWP_NOZORDER` to every change of the
//!   window's place (`WM_WINDOWPOSCHANGING`): the `ShowWindow` calls winit makes for a show, a
//!   maximize and a restore (`SW_SHOW`, `SW_MAXIMIZE`, `SW_RESTORE`) then neither activate the
//!   window nor raise it. The host wraps its own calls in it; what the person does (a click on the
//!   taskbar button, Alt+Tab) is not inside it and activates the window as usual.
//!
//! `SW_MAXIMIZE` activates the window whatever those flags and the style say. So [`quietly`] also
//! sets a hook of the thread for as long as it lasts (`WH_CBT`), which refuses to activate a window
//! that is kept. [`without_activating`] refuses it for one window that is not kept in the background
//! but must not take the keyboard by its first show.
//!
//! A minimize is made here ([`minimize`], `SW_SHOWMINNOACTIVE`), not by winit: winit's
//! `SW_MINIMIZE` activates the next window, which would move the foreground.
//!
//! A window that is hidden stays hidden through [`minimize`] and [`restore`]: the commands that
//! change its state (`SW_SHOWMINNOACTIVE`, `SW_MAXIMIZE`, `SW_SHOWNOACTIVATE`) also make it
//! visible, so each is followed by `SW_HIDE`, as winit does for its own. The window can be on
//! screen between the two calls.
//!
//! The procedure is replaced with `SetWindowLongPtrW` and chained with `CallWindowProcW`, for the
//! reason [`snap`](crate::snap) gives: `SetWindowSubclass` needs comctl32 version 6.
//!
//! Deliberately not here: refusing activation the application itself asks for
//! (`Window::focus_window`, a `SetForegroundWindow` of its own), which is the application's to
//! leave out in background mode; and Linux and macOS, which have no such procedure (the host's
//! module doc says what holds there).

use std::cell::{Cell, RefCell};

use windows_sys::Win32::Foundation::{GetLastError, HWND, LPARAM, LRESULT, SetLastError, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CallWindowProcW, DefWindowProcW, GWL_EXSTYLE, GWLP_WNDPROC,
    GetForegroundWindow, GetWindowLongPtrW, GetWindowLongW, GetWindowPlacement,
    GetWindowThreadProcessId, HCBT_ACTIVATE, HHOOK, IsIconic, IsWindowVisible, IsZoomed,
    MA_NOACTIVATE, STYLESTRUCT, SW_HIDE, SW_MAXIMIZE, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowLongW,
    SetWindowPlacement, SetWindowPos, SetWindowsHookExW, ShowWindow, UnhookWindowsHookEx, WH_CBT,
    WINDOWPLACEMENT, WINDOWPOS, WM_MOUSEACTIVATE, WM_NCDESTROY, WM_STYLECHANGING,
    WM_WINDOWPOSCHANGING, WNDPROC, WPF_RESTORETOMAXIMIZED, WS_EX_NOACTIVATE, WS_EX_TOPMOST,
};

/// A window whose procedure was replaced by [`procedure`], and the one it replaced (winit's).
struct Entry {
    hwnd: isize,
    prev: isize,
}

thread_local! {
    /// The windows of this thread kept in the background. A window handles its messages on its
    /// own thread, so a thread-local is all the sharing there is.
    static ENTRIES: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
    /// How deep the thread is in [`quietly`].
    static QUIET: Cell<u32> = const { Cell::new(0) };
    /// The window [`without_activating`] works on now, 0 for none.
    static HELD_BACK: Cell<isize> = const { Cell::new(0) };
}

fn prev_of(hwnd: isize) -> Option<isize> {
    ENTRIES.with(|e| e.borrow().iter().find(|x| x.hwnd == hwnd).map(|x| x.prev))
}

/// Whether `hwnd` is a window of this thread (which is what every call here needs).
fn on_this_thread(hwnd: HWND) -> bool {
    // SAFETY: the call takes a handle by value and a null process id, which is allowed; a stale
    // handle makes it return 0.
    let thread = unsafe { GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) };
    // SAFETY: no arguments.
    thread != 0 && thread == unsafe { GetCurrentThreadId() }
}

/// Keeps the window `hwnd` (the host's, still hidden) in the background from now on, as the
/// module doc says. False, and nothing done, for a window that is not of this thread; false,
/// without the style or the procedure, when the procedure cannot be replaced or the style
/// cannot be written (the procedure is then put back). A second
/// call for the same window does nothing more and answers true.
pub(crate) fn keep(hwnd: isize) -> bool {
    let window = hwnd as HWND;
    if !on_this_thread(window) {
        return false;
    }
    if prev_of(hwnd).is_some() {
        return true;
    }
    behind_foreground(window);
    // SAFETY: reads the window procedure of a window of this thread.
    let prev = unsafe { GetWindowLongPtrW(window, GWLP_WNDPROC) };
    if prev == 0 {
        return false;
    }
    let replaced = enter(hwnd, prev, || {
        // SAFETY: `procedure` is an `extern "system"` function with the signature of a window
        // procedure, which passes everything on to `prev`; the window belongs to this thread.
        // The last error is cleared first, since 0 can be a valid previous value.
        unsafe {
            SetLastError(0);
            SetWindowLongPtrW(
                window,
                GWLP_WNDPROC,
                procedure as *const () as usize as isize,
            ) != 0
                || GetLastError() == 0
        }
    });
    if !replaced {
        return false;
    }
    if add_no_activate(window) {
        return true;
    }
    // The style could not be written: put winit's procedure back, so that the window is not
    // half kept. When even that fails the procedure stays (with its entry, which it needs) and
    // the answer is still false.
    // SAFETY: restores the procedure this function replaced, on a window of this thread.
    let restored = unsafe {
        SetLastError(0);
        SetWindowLongPtrW(window, GWLP_WNDPROC, prev) != 0 || GetLastError() == 0
    };
    if restored {
        ENTRIES.with(|e| e.borrow_mut().retain(|x| x.hwnd != hwnd));
    }
    false
}

/// Adds `WS_EX_NOACTIVATE` to the extended style of `window`, of this thread. False when the
/// style could not be read or written: both calls answer 0 for failure and for a style that is
/// 0, so the last error is cleared before each and read after it.
fn add_no_activate(window: HWND) -> bool {
    // SAFETY: reads and writes the extended style of a window of this thread; the procedure in
    // place sees the write (`WM_STYLECHANGING`) and keeps the style it adds.
    unsafe {
        SetLastError(0);
        let ex = GetWindowLongW(window, GWL_EXSTYLE) as u32;
        if ex == 0 && GetLastError() != 0 {
            return false;
        }
        SetLastError(0);
        let before = SetWindowLongW(window, GWL_EXSTYLE, (ex | WS_EX_NOACTIVATE) as i32);
        !(before == 0 && GetLastError() != 0)
    }
}

/// Makes the entry of `hwnd` and then runs `swap`, which puts [`procedure`] in place and
/// answers whether it did. The entry comes first, for the procedure to find, and is taken out
/// again when the swap failed: nothing would see the window's end and remove it, and a later
/// [`keep`] would take the window as kept.
fn enter(hwnd: isize, prev: isize, swap: impl FnOnce() -> bool) -> bool {
    ENTRIES.with(|e| e.borrow_mut().push(Entry { hwnd, prev }));
    let swapped = swap();
    if !swapped {
        ENTRIES.with(|e| e.borrow_mut().retain(|x| x.hwnd != hwnd));
    }
    swapped
}

/// Puts `window` just behind the foreground window, so that it opens under what the person is
/// working in. Nothing when there is no foreground window, when it is this process's own (a run
/// started from a window of the program itself), or when it is always on top (a window put
/// after one of those would be made always on top too).
fn behind_foreground(window: HWND) {
    // SAFETY: no arguments; the answer may be null.
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_null() || fg == window {
        return;
    }
    let mut pid = 0u32;
    // SAFETY: `pid` is a local valid for the write; a stale handle returns 0 and writes nothing.
    unsafe { GetWindowThreadProcessId(fg, &mut pid) };
    // SAFETY: reads a style; a stale handle answers 0.
    let topmost = unsafe { GetWindowLongW(fg, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST != 0;
    if pid == 0 || pid == std::process::id() || topmost {
        return;
    }
    // SAFETY: both handles are windows (a stale `fg` makes the call fail); the flags change only
    // the Z order.
    unsafe {
        SetWindowPos(
            window,
            fg,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    };
}

/// Runs `f` with every change of place of a window kept in the background made without
/// activating it and without raising it (`SWP_NOACTIVATE | SWP_NOZORDER`, and [`Refusal`]). Nested calls are
/// fine; the guard ends with the outermost, also when `f` panics.
pub(crate) fn quietly<R>(f: impl FnOnce() -> R) -> R {
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            QUIET.with(|q| q.set(q.get().saturating_sub(1)));
        }
    }
    QUIET.with(|q| q.set(q.get() + 1));
    let _guard = Guard;
    let _refusal = Refusal::begin();
    f()
}

/// Runs `f` without activating the window `hwnd` of this thread by it, kept in the background or not.
/// Other windows are activated as usual, and so is this one afterwards. It ends with `f`, also when
/// `f` panics.
pub(crate) fn without_activating<R>(hwnd: isize, f: impl FnOnce() -> R) -> R {
    struct Guard(isize);
    impl Drop for Guard {
        fn drop(&mut self) {
            HELD_BACK.set(self.0);
        }
    }
    let _guard = Guard(HELD_BACK.replace(hwnd));
    let _refusal = Refusal::begin();
    f()
}

/// Whether `hwnd` is not to be activated now.
fn refuses(hwnd: isize) -> bool {
    hwnd != 0 && (HELD_BACK.get() == hwnd || QUIET.get() > 0 && prev_of(hwnd).is_some())
}

/// The thread's hook that refuses the activations [`refuses`] names, from [`begin`](Refusal::begin)
/// until it is dropped. Null when the system gave none: the flags and the style are then all there is.
struct Refusal(HHOOK);

impl Refusal {
    fn begin() -> Refusal {
        // SAFETY: `refuse` has a hook procedure's signature. The hook is for this thread alone, so
        // it needs no module.
        Refusal(unsafe {
            SetWindowsHookExW(
                WH_CBT,
                Some(refuse),
                std::ptr::null_mut(),
                GetCurrentThreadId(),
            )
        })
    }
}

impl Drop for Refusal {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the hook `begin` made, taken off once, on its thread.
            unsafe { UnhookWindowsHookEx(self.0) };
        }
    }
}

/// The hook of [`Refusal`].
///
/// # Safety
/// Called by Windows as a `WH_CBT` hook of this thread.
unsafe extern "system" fn refuse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // For this code `wparam` is the window about to be activated; 1 keeps it from that.
    if code == HCBT_ACTIVATE as i32 && refuses(wparam as isize) {
        return 1;
    }
    // SAFETY: passes on what was received; the first argument is not looked at.
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

/// Runs `change`, which may make `window` (of this thread) visible, and hides it again when it
/// was hidden before.
fn keeping_hidden(window: HWND, change: impl FnOnce()) {
    // SAFETY: the call takes a handle by value.
    let hidden = unsafe { IsWindowVisible(window) } == 0;
    change();
    if hidden {
        // SAFETY: a window of this thread; the command takes no pointer.
        quietly(|| unsafe { ShowWindow(window, SW_HIDE) });
    }
}

/// Minimizes `hwnd` without activating any window (`SW_SHOWMINNOACTIVE`). A maximized window
/// is restored maximized afterwards, as after winit's own minimize: `SW_SHOWMINNOACTIVE` does not
/// say so in the window's placement (`WPF_RESTORETOMAXIMIZED`), which is set here. A hidden
/// window stays hidden. Nothing for a window that is not of this thread.
pub(crate) fn minimize(hwnd: isize) {
    let window = hwnd as HWND;
    if !on_this_thread(window) {
        return;
    }
    keeping_hidden(window, || minimize_shown(window));
}

/// [`minimize`] for a window of this thread, which it may make visible.
fn minimize_shown(window: HWND) {
    // SAFETY: a window of this thread; the calls take no pointer.
    let zoomed = unsafe { IsZoomed(window) } != 0;
    // SAFETY: as above.
    unsafe { ShowWindow(window, SW_SHOWMINNOACTIVE) };
    if zoomed {
        // SAFETY: `place` is a local with its length set, as both calls require; the placement
        // written back is the one read with one flag added, and its show command is the
        // minimize just made, which does not activate.
        unsafe {
            let mut place: WINDOWPLACEMENT = std::mem::zeroed();
            place.length = size_of::<WINDOWPLACEMENT>() as u32;
            if GetWindowPlacement(window, &mut place) != 0
                && place.flags & WPF_RESTORETOMAXIMIZED == 0
            {
                place.flags |= WPF_RESTORETOMAXIMIZED;
                place.showCmd = SW_SHOWMINNOACTIVE as u32;
                SetWindowPlacement(window, &place);
            }
        }
    }
}

/// Brings a minimized `hwnd` back without activating or raising it: maximized when it was
/// maximized before (the placement's `WPF_RESTORETOMAXIMIZED`, by `SW_MAXIMIZE`), else to its
/// normal place (`SW_SHOWNOACTIVATE`, which does not activate but can raise on its own), either
/// one inside [`quietly`]. winit's own restore (`SW_RESTORE`, followed by its rewrite
/// of the window's style from what it last recorded) leaves a window minimized by [`minimize`] at
/// its normal size. A hidden window stays hidden. Nothing for a window that is not minimized or
/// not of this thread.
pub(crate) fn restore(hwnd: isize) {
    let window = hwnd as HWND;
    // SAFETY: the call takes a handle by value; a stale one answers 0.
    if !on_this_thread(window) || unsafe { IsIconic(window) } == 0 {
        return;
    }
    // SAFETY: `place` is a local with its length set, as the call requires.
    let maximized = unsafe {
        let mut place: WINDOWPLACEMENT = std::mem::zeroed();
        place.length = size_of::<WINDOWPLACEMENT>() as u32;
        GetWindowPlacement(window, &mut place) != 0 && place.flags & WPF_RESTORETOMAXIMIZED != 0
    };
    let command = if maximized {
        SW_MAXIMIZE
    } else {
        SW_SHOWNOACTIVATE
    };
    keeping_hidden(window, || {
        // SAFETY: a window of this thread; the command takes no pointer.
        quietly(|| unsafe { ShowWindow(window, command) });
    });
}

/// The window procedure in front of winit's for a window kept in the background.
///
/// # Safety
/// Called by Windows as the window procedure of a window of this thread.
unsafe extern "system" fn procedure(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let Some(prev) = prev_of(hwnd as isize) else {
        // Cannot happen: the entry is made before the procedure is set and removed only after
        // the procedure is gone (the window's last message, or the restore in `keep`).
        // SAFETY: the default procedure for the message received.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    // SAFETY: `prev` came from `GetWindowLongPtrW(GWLP_WNDPROC)` of this window, a window
    // procedure or a handle `CallWindowProcW` knows how to call; `WNDPROC` is an optional
    // function pointer, the same size as that value. The message is the one received.
    let pass = |lparam: LPARAM| unsafe {
        CallWindowProcW(
            std::mem::transmute::<isize, WNDPROC>(prev),
            hwnd,
            msg,
            wparam,
            lparam,
        )
    };
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_STYLECHANGING if wparam as i32 == GWL_EXSTYLE => {
            // SAFETY: for this message and `GWL_EXSTYLE`, `lparam` points at the STYLESTRUCT
            // the system passes, writable for the length of the call.
            unsafe {
                let style = lparam as *mut STYLESTRUCT;
                if !style.is_null() {
                    (*style).styleNew |= WS_EX_NOACTIVATE;
                }
            }
            pass(lparam)
        }
        WM_WINDOWPOSCHANGING if QUIET.with(Cell::get) > 0 => {
            // SAFETY: for this message `lparam` points at the WINDOWPOS the system passes,
            // writable for the length of the call; the changed flags are read after it returns.
            unsafe {
                let pos = lparam as *mut WINDOWPOS;
                if !pos.is_null() {
                    (*pos).flags |= SWP_NOACTIVATE | SWP_NOZORDER;
                }
            }
            pass(lparam)
        }
        WM_NCDESTROY => {
            let result = pass(lparam);
            ENTRIES.with(|e| e.borrow_mut().retain(|x| x.hwnd != hwnd as isize));
            result
        }
        _ => pass(lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GW_HWNDPREV, GWL_STYLE, GetWindow, HWND_TOP,
        RegisterClassW, SWP_FRAMECHANGED, SendMessageW, WNDCLASSW, WS_OVERLAPPED,
        WS_OVERLAPPEDWINDOW,
    };

    /// A hidden top-level window of this thread, with the default procedure standing in for
    /// winit's. Nothing is shown.
    fn window() -> HWND {
        let class: Vec<u16> = "mdshared-ui background test\0".encode_utf16().collect();
        // SAFETY: the class names a live, NUL-terminated string and the default procedure; a
        // second registration fails harmlessly. The window is made hidden, with no parent,
        // menu or creation data.
        unsafe {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&wc);
            CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                WS_OVERLAPPED,
                0,
                0,
                100,
                100,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        }
    }

    fn ex_style(hwnd: HWND) -> u32 {
        // SAFETY: reads a style of a live window of this thread.
        unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 }
    }

    #[test]
    fn a_window_kept_in_the_background_refuses_the_activation_of_a_press() {
        let hwnd = window();
        assert!(!hwnd.is_null());
        // SAFETY: a live window of this thread; the message carries no pointer.
        let before = unsafe { SendMessageW(hwnd, WM_MOUSEACTIVATE, 0, 0) };
        assert_ne!(before, MA_NOACTIVATE as LRESULT);
        assert!(keep(hwnd as isize));
        // SAFETY: as above.
        let after = unsafe { SendMessageW(hwnd, WM_MOUSEACTIVATE, 0, 0) };
        assert_eq!(after, MA_NOACTIVATE as LRESULT);
        // SAFETY: a window of this thread, destroyed once.
        unsafe { DestroyWindow(hwnd) };
        assert!(
            prev_of(hwnd as isize).is_none(),
            "the entry goes with the window"
        );
    }

    #[test]
    fn a_style_that_cannot_be_written_is_reported_and_a_good_one_is_set() {
        let hwnd = window();
        assert!(add_no_activate(hwnd));
        assert!(ex_style(hwnd) & WS_EX_NOACTIVATE != 0);
        // SAFETY: a window of this thread, destroyed once.
        unsafe { DestroyWindow(hwnd) };
        assert!(
            !add_no_activate(hwnd),
            "a destroyed window's style is not written"
        );
    }

    #[test]
    fn the_no_activate_style_survives_a_write_of_the_whole_extended_style() {
        let hwnd = window();
        assert!(keep(hwnd as isize));
        assert!(ex_style(hwnd) & WS_EX_NOACTIVATE != 0);
        // What winit does after a show or a maximize: the whole extended style, without it.
        // SAFETY: writes a style of a live window of this thread.
        unsafe { SetWindowLongW(hwnd, GWL_EXSTYLE, 0) };
        assert!(ex_style(hwnd) & WS_EX_NOACTIVATE != 0);
        assert!(keep(hwnd as isize), "a second call answers true");
        // SAFETY: a window of this thread, destroyed once.
        unsafe { DestroyWindow(hwnd) };
    }

    #[test]
    fn quietly_adds_no_activate_and_no_z_order_only_inside_it_and_unwinds() {
        let hwnd = window();
        assert!(keep(hwnd as isize));
        let send = |flags: u32| {
            let mut pos = WINDOWPOS {
                hwnd,
                hwndInsertAfter: std::ptr::null_mut(),
                x: 0,
                y: 0,
                cx: 0,
                cy: 0,
                flags,
            };
            // SAFETY: `pos` is a local WINDOWPOS valid for the call, as the message expects.
            unsafe { SendMessageW(hwnd, WM_WINDOWPOSCHANGING, 0, &mut pos as *mut _ as LPARAM) };
            pos.flags
        };
        assert_eq!(send(SWP_NOMOVE), SWP_NOMOVE);
        let inside = quietly(|| quietly(|| send(SWP_NOMOVE)));
        assert_eq!(inside, SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOZORDER);
        let _ = std::panic::catch_unwind(|| quietly(|| panic!("unwinds")));
        assert_eq!(
            send(SWP_NOMOVE),
            SWP_NOMOVE,
            "the guard ends with the outermost call"
        );
        // SAFETY: a window of this thread, destroyed once.
        unsafe { DestroyWindow(hwnd) };
    }

    #[test]
    fn only_the_windows_meant_are_refused_and_only_for_as_long_as_it_lasts() {
        let kept = window() as isize;
        let other = window() as isize;
        assert!(keep(kept));
        assert!(!refuses(kept) && !refuses(other) && !refuses(0));
        quietly(|| assert!(refuses(kept) && !refuses(other) && !refuses(0)));
        without_activating(other, || {
            assert!(refuses(other) && !refuses(kept) && !refuses(0));
            without_activating(kept, || assert!(refuses(kept) && !refuses(other)));
            assert!(refuses(other));
        });
        let _ = std::panic::catch_unwind(|| without_activating(other, || panic!("unwinds")));
        assert!(!refuses(kept) && !refuses(other));
        for hwnd in [kept, other] {
            // SAFETY: a window of this thread, destroyed once.
            unsafe { DestroyWindow(hwnd as HWND) };
        }
    }

    /// A hidden window of this thread with a frame that can be maximized, far off every screen
    /// so that nothing is seen while a state change has it visible.
    fn framed_window() -> HWND {
        let hwnd = window();
        // SAFETY: writes the style and place of a live, hidden window of this thread.
        unsafe {
            SetWindowLongW(hwnd, GWL_STYLE, WS_OVERLAPPEDWINDOW as i32);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                -20000,
                -20000,
                300,
                200,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_FRAMECHANGED,
            );
        }
        hwnd
    }

    /// Visible, minimized, maximized.
    fn state(hwnd: HWND) -> (bool, bool, bool) {
        // SAFETY: each reads the state of a live window of this thread.
        unsafe {
            (
                IsWindowVisible(hwnd) != 0,
                IsIconic(hwnd) != 0,
                IsZoomed(hwnd) != 0,
            )
        }
    }

    #[test]
    #[ignore = "shows real windows (off screen, never activated); AGENTS.md keeps the default run headless. Run with: cargo test -p mdshared-ui --features host --lib -- --ignored platform::background"]
    fn a_hidden_window_stays_hidden_through_minimize_and_restore() {
        let hwnd = framed_window();
        assert!(keep(hwnd as isize));
        assert_eq!(state(hwnd), (false, false, false));
        minimize(hwnd as isize);
        assert_eq!(state(hwnd), (false, true, false));
        restore(hwnd as isize);
        assert_eq!(state(hwnd), (false, false, false));
        // And from maximized, which it comes back as.
        // SAFETY: a window of this thread; neither command takes a pointer.
        quietly(|| unsafe {
            ShowWindow(hwnd, SW_MAXIMIZE);
            ShowWindow(hwnd, SW_HIDE);
        });
        assert_eq!(state(hwnd), (false, false, true));
        minimize(hwnd as isize);
        assert_eq!(state(hwnd), (false, true, false));
        restore(hwnd as isize);
        assert_eq!(state(hwnd), (false, false, true));
        // SAFETY: a window of this thread, destroyed once.
        unsafe { DestroyWindow(hwnd) };
    }

    /// Whether `above` comes before `below` in the Z order.
    fn is_above(above: HWND, below: HWND) -> bool {
        let mut at = below;
        loop {
            // SAFETY: walks the Z order; a stale handle answers null.
            at = unsafe { GetWindow(at, GW_HWNDPREV) };
            if at.is_null() || at == above {
                return !at.is_null();
            }
        }
    }

    /// Both windows are shown (off every screen, without activating): the Z order of windows
    /// on screen is what a restore would change.
    #[test]
    #[ignore = "shows real windows (off screen, never activated); AGENTS.md keeps the default run headless. Run with: cargo test -p mdshared-ui --features host --lib -- --ignored platform::background"]
    fn a_restore_to_normal_size_does_not_raise_the_window() {
        let (kept, other) = (framed_window(), framed_window());
        assert!(keep(kept as isize));
        // SAFETY: live windows of this thread; the calls take no pointer.
        unsafe {
            ShowWindow(kept, SW_SHOWNOACTIVATE);
            ShowWindow(other, SW_SHOWNOACTIVATE);
        }
        minimize(kept as isize);
        // SAFETY: as above; only the Z order changes.
        unsafe {
            SetWindowPos(
                other,
                HWND_TOP,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        assert!(is_above(other, kept), "the case is set up");
        restore(kept as isize);
        assert_eq!(state(kept), (true, false, false));
        assert!(is_above(other, kept));
        // SAFETY: windows of this thread, each destroyed once.
        unsafe {
            DestroyWindow(kept);
            DestroyWindow(other);
        }
    }

    #[test]
    fn a_procedure_that_cannot_be_replaced_leaves_no_entry() {
        assert!(!enter(1, 2, || false));
        assert!(prev_of(1).is_none());
        assert!(enter(1, 2, || prev_of(1) == Some(2)));
        assert_eq!(prev_of(1), Some(2));
        ENTRIES.with(|e| e.borrow_mut().clear());
    }

    #[test]
    fn nothing_is_done_for_a_window_that_is_not_one() {
        assert!(!keep(0));
        assert!(!keep(-1));
        minimize(0);
        minimize(-1);
    }
}
