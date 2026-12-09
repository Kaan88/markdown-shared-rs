//! Windows: keeps the dark title-bar mode an application pinned on its host window
//! ([`Config::dark`], [`Cx::set_dark`]) through the system's settings changes.
//!
//! [`Config::dark`]: crate::host::Config::dark
//! [`Cx::set_dark`]: crate::host::Cx::set_dark
//!
//! **Why.** winit 0.30 does not remember a mode set behind its back. For a window with no
//! preferred theme of winit's own (the host sets none, so that winit goes on reporting the
//! system's changes as `ThemeChanged`), its window procedure answers every `WM_SETTINGCHANGE`
//! by putting the *system's* app mode on the window again (`try_theme`: the window theme and
//! the dark-colours attribute). `WM_SETTINGCHANGE` is broadcast for any setting at all (the
//! wallpaper, the taskbar, a font, the accent), so a window pinned dark on a light system, or
//! light on a dark one, loses its title-bar mode at the first of them, with no event the host
//! could act on when the system's own mode did not change.
//!
//! **What it does to the window.** [`keep`] records the mode for the window and puts a window
//! procedure in front of winit's that passes every message on and, after winit has handled a
//! `WM_SETTINGCHANGE`, sets the recorded mode again
//! ([`platform::style_window`](super::style_window), the DWM attribute the host set it with).
//! Nothing else is answered or changed: winit still sees the message first and still sends its
//! `ThemeChanged`. The mode is read after winit's procedure returns, so an application that
//! follows the system (it calls `Cx::set_dark` from `Event::Theme`) gets the mode it set
//! then, also when winit delivers that event inside the message.
//!
//! The procedure is replaced with `SetWindowLongPtrW` and chained with `CallWindowProcW`, as
//! [`background`](super::background) and [`snap`](crate::snap) do, for the reason `snap` gives:
//! `SetWindowSubclass` needs comctl32 version 6.
//!
//! Deliberately not here: the palette the application draws with (it follows `Event::Theme` or
//! its own setting), a preferred theme given to winit (that would stop `ThemeChanged`), other
//! messages (winit resets the mode on this one only), and Linux and macOS, where the mode does
//! not exist.

use std::cell::RefCell;

use windows_sys::Win32::Foundation::{GetLastError, HWND, LPARAM, LRESULT, SetLastError, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, GWLP_WNDPROC, GetWindowLongPtrW, GetWindowThreadProcessId,
    SetWindowLongPtrW, WM_NCDESTROY, WM_SETTINGCHANGE, WNDPROC,
};

/// A window whose procedure was replaced by [`procedure`], the one it replaced (winit's, or
/// one put in front of winit's before), and the mode to keep.
struct Entry {
    hwnd: isize,
    prev: isize,
    dark: bool,
}

thread_local! {
    /// The windows of this thread whose mode is kept. A window handles its messages on its
    /// own thread, so a thread-local is all the sharing there is.
    static ENTRIES: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
}

/// The procedure `hwnd`'s was replaced over and the mode kept for it; `None` for a window that
/// is not kept.
fn entry_of(hwnd: isize) -> Option<(isize, bool)> {
    ENTRIES.with(|e| {
        e.borrow()
            .iter()
            .find(|x| x.hwnd == hwnd)
            .map(|x| (x.prev, x.dark))
    })
}

/// The mode kept for `hwnd`: `Some(true)` dark, `Some(false)` light, `None` when the window is
/// not kept (never pinned, not of this thread, or gone).
pub(crate) fn kept(hwnd: isize) -> Option<bool> {
    entry_of(hwnd).map(|(_, dark)| dark)
}

/// Whether `msg` is one after which the kept mode is set again: `WM_SETTINGCHANGE`, the one
/// message on which winit puts the system's mode back.
pub(crate) fn reasserts(msg: u32) -> bool {
    msg == WM_SETTINGCHANGE
}

/// Whether `hwnd` is a window of this thread (which is what every call here needs).
fn on_this_thread(hwnd: HWND) -> bool {
    // SAFETY: the call takes a handle by value and a null process id, which is allowed; a stale
    // handle makes it return 0.
    let thread = unsafe { GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) };
    // SAFETY: no arguments.
    thread != 0 && thread == unsafe { GetCurrentThreadId() }
}

/// Keeps the title-bar mode `dark` on the window `hwnd` (the host's) from now on, as the module
/// doc says. It does not set the mode now: the caller has, with
/// [`platform::style_window`](super::style_window). A later call for the same window changes
/// the mode that is kept and adds no second procedure. False, and nothing kept, for a window
/// that is not of this thread or whose procedure cannot be read or replaced: the mode then
/// lasts until the next settings change, as it did before this module.
pub(crate) fn keep(hwnd: isize, dark: bool) -> bool {
    let window = hwnd as HWND;
    if !on_this_thread(window) {
        return false;
    }
    let again = ENTRIES.with(|e| {
        e.borrow_mut()
            .iter_mut()
            .find(|x| x.hwnd == hwnd)
            .map(|x| x.dark = dark)
            .is_some()
    });
    if again {
        return true;
    }
    // SAFETY: reads the window procedure of a window of this thread.
    let prev = unsafe { GetWindowLongPtrW(window, GWLP_WNDPROC) };
    if prev == 0 {
        return false;
    }
    // The entry first, for the procedure to find from its first message.
    ENTRIES.with(|e| e.borrow_mut().push(Entry { hwnd, prev, dark }));
    // SAFETY: `procedure` is an `extern "system"` function with the signature of a window
    // procedure, which passes everything on to `prev`; the window belongs to this thread. The
    // last error is cleared first, since 0 can be a valid previous value.
    let replaced = unsafe {
        SetLastError(0);
        SetWindowLongPtrW(
            window,
            GWLP_WNDPROC,
            procedure as *const () as usize as isize,
        ) != 0
            || GetLastError() == 0
    };
    if !replaced {
        // Nothing would see the window's end and remove the entry.
        ENTRIES.with(|e| e.borrow_mut().retain(|x| x.hwnd != hwnd));
    }
    replaced
}

/// Sets the kept mode on the window again; in tests it also notes that it did.
fn assert_mode(hwnd: isize, dark: bool) {
    #[cfg(test)]
    tests::note(tests::Note::Kept(dark));
    super::style_window(hwnd, dark);
}

/// The window procedure in front of winit's for a window whose title-bar mode is kept.
///
/// # Safety
/// Called by Windows as the window procedure of a window of this thread.
unsafe extern "system" fn procedure(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let Some((prev, _)) = entry_of(hwnd as isize) else {
        // Cannot happen: the entry is made before the procedure is set and removed only after
        // the window's last message.
        // SAFETY: the default procedure for the message received.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    // SAFETY: `prev` came from `GetWindowLongPtrW(GWLP_WNDPROC)` of this window, a window
    // procedure or a handle `CallWindowProcW` knows how to call; `WNDPROC` is an optional
    // function pointer, the same size as that value. The message is the one received. No
    // borrow of `ENTRIES` is held across the call, which may come back into `keep`.
    let result = unsafe {
        CallWindowProcW(
            std::mem::transmute::<isize, WNDPROC>(prev),
            hwnd,
            msg,
            wparam,
            lparam,
        )
    };
    if reasserts(msg) {
        // Read now, after winit's procedure: the application may have set another mode inside
        // it (`Cx::set_dark` from `Event::Theme`).
        if let Some(dark) = kept(hwnd as isize) {
            assert_mode(hwnd as isize, dark);
        }
    } else if msg == WM_NCDESTROY {
        ENTRIES.with(|e| e.borrow_mut().retain(|x| x.hwnd != hwnd as isize));
    }
    result
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::Cell;
    use windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, RegisterClassW, SendMessageW, WM_NULL, WM_THEMECHANGED,
        WNDCLASSW, WS_OVERLAPPED,
    };

    /// What happened to a test window's mode, in order.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum Note {
        /// The stand-in for winit put the "system's" mode on the window.
        System(bool),
        /// [`procedure`] set the kept mode again.
        Kept(bool),
    }

    thread_local! {
        static NOTES: RefCell<Vec<Note>> = const { RefCell::new(Vec::new()) };
        /// The mode the stand-in for winit puts on the window at a settings change.
        static SYSTEM: Cell<bool> = const { Cell::new(false) };
        /// A mode the stand-in pins from inside the message, as an application does from
        /// `Event::Theme` when winit delivers it there.
        static SET_INSIDE: Cell<Option<bool>> = const { Cell::new(None) };
    }

    pub(crate) fn note(n: Note) {
        NOTES.with(|l| l.borrow_mut().push(n));
    }

    fn take_notes() -> Vec<Note> {
        NOTES.with(|l| std::mem::take(&mut *l.borrow_mut()))
    }

    /// Stands in for winit's procedure: at `WM_SETTINGCHANGE` it puts the system's mode on the
    /// window, as winit's `try_theme` does.
    unsafe extern "system" fn winit_stand_in(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_SETTINGCHANGE {
            let system = SYSTEM.with(Cell::get);
            note(Note::System(system));
            crate::platform::style_window(hwnd as isize, system);
            if let Some(dark) = SET_INSIDE.with(Cell::take) {
                crate::platform::style_window(hwnd as isize, dark);
                assert!(keep(hwnd as isize, dark));
            }
            return 77;
        }
        // SAFETY: the default procedure for the message received.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    /// A hidden top-level window of this thread with the stand-in as its procedure. Nothing is
    /// shown.
    fn window() -> HWND {
        let class: Vec<u16> = "mdshared-ui title theme test\0".encode_utf16().collect();
        // SAFETY: the class names a live, NUL-terminated string and a window procedure of the
        // right signature; a second registration fails harmlessly. The window is made hidden,
        // with no parent, menu or creation data.
        unsafe {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(winit_stand_in),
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

    /// The window's dark title-bar attribute as DWM reports it; `None` where it cannot be read
    /// (an older Windows, no desktop composition in the session).
    fn dwm_dark(hwnd: HWND) -> Option<bool> {
        let mut value: i32 = 0;
        // SAFETY: `value` is a 4-byte local valid for the write, and its size is passed.
        let hr = unsafe { DwmGetWindowAttribute(hwnd, 20, (&raw mut value).cast(), 4) };
        (hr == 0).then_some(value != 0)
    }

    /// Sends the window, and only it, the message the system broadcasts after a settings
    /// change. No setting is changed and no other window is told.
    fn settings_change(hwnd: HWND) -> LRESULT {
        // SAFETY: a live window of this thread; the message carries no pointer here.
        unsafe { SendMessageW(hwnd, WM_SETTINGCHANGE, 0, 0) }
    }

    fn destroy(hwnd: HWND) {
        // SAFETY: a window of this thread, destroyed once.
        unsafe { DestroyWindow(hwnd) };
    }

    #[test]
    fn only_a_settings_change_sets_the_mode_again() {
        assert!(reasserts(WM_SETTINGCHANGE));
        for msg in [WM_NULL, WM_THEMECHANGED, WM_NCDESTROY, 0x031A, u32::MAX] {
            assert!(!reasserts(msg), "{msg:#x}");
        }
    }

    #[test]
    fn without_the_keeper_a_settings_change_leaves_the_systems_mode_on_the_window() {
        let hwnd = window();
        assert!(!hwnd.is_null());
        take_notes();
        crate::platform::style_window(hwnd as isize, true);
        SYSTEM.with(|s| s.set(false));
        assert_eq!(settings_change(hwnd), 77);
        assert_eq!(take_notes(), [Note::System(false)]);
        if let Some(dark) = dwm_dark(hwnd) {
            assert!(!dark, "the pinned mode was lost: this is the fault");
        }
        assert_eq!(kept(hwnd as isize), None);
        destroy(hwnd);
    }

    #[test]
    fn a_kept_mode_is_set_again_after_winit_handled_the_settings_change() {
        kept_mode_is_set_again();
    }

    /// The body of the test above, also run from the host's tests (`host::tests`), which are
    /// the ones CI's `host::` filter selects.
    pub(crate) fn kept_mode_is_set_again() {
        for pinned in [true, false] {
            let hwnd = window();
            take_notes();
            crate::platform::style_window(hwnd as isize, pinned);
            assert!(keep(hwnd as isize, pinned));
            assert_eq!(kept(hwnd as isize), Some(pinned));
            SYSTEM.with(|s| s.set(!pinned));
            // The answer is winit's, and winit saw the message first.
            assert_eq!(settings_change(hwnd), 77);
            assert_eq!(take_notes(), [Note::System(!pinned), Note::Kept(pinned)]);
            if let Some(dark) = dwm_dark(hwnd) {
                assert_eq!(dark, pinned, "DWM has the pinned mode");
            }
            // Again and again: every settings change.
            settings_change(hwnd);
            settings_change(hwnd);
            assert_eq!(
                take_notes(),
                [
                    Note::System(!pinned),
                    Note::Kept(pinned),
                    Note::System(!pinned),
                    Note::Kept(pinned)
                ]
            );
            destroy(hwnd);
        }
    }

    #[test]
    fn a_second_call_changes_the_mode_kept_and_adds_no_second_procedure() {
        let hwnd = window();
        take_notes();
        assert!(keep(hwnd as isize, true));
        assert!(keep(hwnd as isize, true));
        assert!(keep(hwnd as isize, false));
        assert_eq!(kept(hwnd as isize), Some(false));
        SYSTEM.with(|s| s.set(true));
        settings_change(hwnd);
        // One stand-in call and one keep: a second procedure would give two of the second.
        assert_eq!(take_notes(), [Note::System(true), Note::Kept(false)]);
        if let Some(dark) = dwm_dark(hwnd) {
            assert!(!dark);
        }
        destroy(hwnd);
    }

    #[test]
    fn a_mode_set_inside_the_message_is_the_one_kept() {
        // An application that follows the system: winit reports the new theme inside the
        // message, the application pins it, and the keeper must not put the old one back.
        let hwnd = window();
        take_notes();
        assert!(keep(hwnd as isize, false));
        SYSTEM.with(|s| s.set(true));
        SET_INSIDE.with(|s| s.set(Some(true)));
        settings_change(hwnd);
        assert_eq!(take_notes(), [Note::System(true), Note::Kept(true)]);
        assert_eq!(kept(hwnd as isize), Some(true));
        if let Some(dark) = dwm_dark(hwnd) {
            assert!(dark);
        }
        destroy(hwnd);
    }

    #[test]
    fn other_messages_pass_through_untouched_and_the_entry_goes_with_the_window() {
        let hwnd = window();
        take_notes();
        assert!(keep(hwnd as isize, true));
        // SAFETY: a live window of this thread; the messages carry no pointer.
        unsafe {
            SendMessageW(hwnd, WM_NULL, 0, 0);
            SendMessageW(hwnd, WM_THEMECHANGED, 0, 0);
        }
        assert_eq!(take_notes(), [], "nothing is set for another message");
        destroy(hwnd);
        assert_eq!(kept(hwnd as isize), None);
        // A window that is gone, and a handle that never was one, are refused.
        assert!(!keep(hwnd as isize, true));
        assert!(!keep(0, true));
        assert!(!keep(-1, false));
        assert_eq!(kept(0), None);
    }

    #[test]
    fn a_window_of_another_thread_is_refused() {
        let hwnd = window() as isize;
        let refused = std::thread::spawn(move || !keep(hwnd, true) && kept(hwnd).is_none())
            .join()
            .unwrap();
        assert!(refused);
        assert_eq!(kept(hwnd), None);
        destroy(hwnd as HWND);
    }
}
