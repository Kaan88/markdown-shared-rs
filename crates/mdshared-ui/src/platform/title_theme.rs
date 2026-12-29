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
//! **What it does to the window.** [`install`] puts a window procedure in front of winit's that
//! passes every message on; the host calls it when it makes the window, before anything else
//! (AccessKit's adapter) subclasses the window, so that the procedure stays in the chain when
//! that other subclass is taken off again (see **Order** below). [`keep`] records the mode for
//! the window (installing the procedure if [`install`] was not called), and from then on the
//! procedure, after winit has handled a `WM_SETTINGCHANGE`, sets the recorded mode again
//! ([`platform::style_window`](super::style_window), the DWM attribute the host set it with).
//! Being the one procedure of ours in front of every host window, it does three things more:
//!
//! - after `WM_ENTERSIZEMOVE` it calls [`owner::move_begins`](super::owner::move_begins);
//! - at `WM_STYLECHANGING` it leaves a disabled window disabled. winit knows nothing of
//!   `WS_DISABLED` and writes the whole style again after a show, a hide and a maximize, which would
//!   give the owner of an open modal window its input back. `EnableWindow`, with which the host
//!   disables and enables, writes no style in this way and is not held up;
//! - after a `WM_SYSCOMMAND` that asks for a restore it restores a window that is disabled and still
//!   minimized. The system ignores the command for a disabled window, so the owner of an open modal
//!   window could not be brought back by its taskbar button's menu, and its dialog neither.
//!
//! Nothing else is answered or changed: winit still sees the message first and still sends its
//! `ThemeChanged`. The mode is read after winit's procedure returns, so an application that
//! follows the system (it calls `Cx::set_dark` from `Event::Theme`) gets the mode it set
//! then, also when winit delivers that event inside the message.
//!
//! **Order.** A subclass that saved the procedure it replaced puts that one back when it is
//! taken off. AccessKit's adapter does so when it is dropped before the window is destroyed,
//! which is what happens when the host ends (winit only posts the window's destruction). Were
//! this procedure put in front of AccessKit's, that would take it out of the chain: no
//! `WM_SETTINGCHANGE` would reach it any more, nor the window's `WM_NCDESTROY`, and the entry of
//! a destroyed window would stay in the thread's list. Put in first, under AccessKit's, it is
//! what AccessKit puts back.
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
use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, GWL_STYLE, GWLP_WNDPROC, GetWindowLongPtrW,
    GetWindowThreadProcessId, IsIconic, SC_RESTORE, STYLESTRUCT, SW_RESTORE, SetWindowLongPtrW,
    ShowWindow, WM_ENTERSIZEMOVE, WM_NCDESTROY, WM_SETTINGCHANGE, WM_STYLECHANGING, WM_SYSCOMMAND,
    WNDPROC, WS_DISABLED,
};

/// A window whose procedure was replaced by [`procedure`], the one it replaced (winit's, or
/// one put in front of winit's before), and the mode to keep (`None` until one is pinned).
struct Entry {
    hwnd: isize,
    prev: isize,
    dark: Option<bool>,
}

thread_local! {
    /// The windows of this thread whose mode is kept. A window handles its messages on its
    /// own thread, so a thread-local is all the sharing there is.
    static ENTRIES: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
}

/// The procedure `hwnd`'s was replaced over and the mode kept for it; `None` for a window that
/// is not kept.
fn entry_of(hwnd: isize) -> Option<(isize, Option<bool>)> {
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
    entry_of(hwnd).and_then(|(_, dark)| dark)
}

/// Whether [`procedure`] is in front of `hwnd`'s procedure chain (installed and not yet gone),
/// pinned or not.
#[cfg(test)]
fn installed(hwnd: isize) -> bool {
    entry_of(hwnd).is_some()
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
    subclass(hwnd, Some(dark))
}

/// Puts the procedure in front of the window `hwnd` (the host's) with no mode kept yet, so that
/// a later [`keep`] finds it in place and changes only the mode. Call it before anything else
/// subclasses the window (see **Order** in the [module](self) doc). A window already installed
/// is left as it is, its mode included. False as for [`keep`].
pub(crate) fn install(hwnd: isize) -> bool {
    subclass(hwnd, None)
}

/// [`keep`] and [`install`]: `dark` replaces the kept mode when it is `Some`.
fn subclass(hwnd: isize, dark: Option<bool>) -> bool {
    let window = hwnd as HWND;
    if !on_this_thread(window) {
        return false;
    }
    let again = ENTRIES.with(|e| {
        e.borrow_mut()
            .iter_mut()
            .find(|x| x.hwnd == hwnd)
            .map(|x| {
                if dark.is_some() {
                    x.dark = dark;
                }
            })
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

/// Restores `hwnd`, a window of this thread, if it is minimized and disabled: what the system does
/// itself for an enabled one, maximized again if it was.
fn restore_disabled(hwnd: HWND) {
    // SAFETY: a window of this thread; no call takes a pointer.
    unsafe {
        if IsIconic(hwnd) != 0 && IsWindowEnabled(hwnd) == 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
    }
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
    if msg == WM_STYLECHANGING && wparam as i32 == GWL_STYLE {
        // SAFETY: for this message `lparam` points at the STYLESTRUCT the system passes, writable
        // for the length of the call.
        if let Some(style) = unsafe { (lparam as *mut STYLESTRUCT).as_mut() } {
            style.styleNew |= style.styleOld & WS_DISABLED;
        }
    }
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
    if msg == WM_ENTERSIZEMOVE {
        // Not this module's own: it is the one procedure of ours in front of every host window.
        super::owner::move_begins();
    } else if reasserts(msg) {
        // Read now, after winit's procedure: the application may have set another mode inside
        // it (`Cx::set_dark` from `Event::Theme`).
        if let Some(dark) = kept(hwnd as isize) {
            assert_mode(hwnd as isize, dark);
        }
    } else if msg == WM_SYSCOMMAND && wparam & 0xFFF0 == SC_RESTORE as usize {
        restore_disabled(hwnd);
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
        /// The stand-in destroys the window from inside the settings change.
        static DESTROY_INSIDE: Cell<bool> = const { Cell::new(false) };
        /// The procedure [`other_procedure`] replaced, as AccessKit's adapter keeps it.
        static OTHER_PREV: Cell<isize> = const { Cell::new(0) };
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
            if DESTROY_INSIDE.with(Cell::take) {
                // SAFETY: a window of this thread, destroyed once, from its own procedure.
                unsafe { DestroyWindow(hwnd) };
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

    /// Stands in for AccessKit's subclass: passes everything on to the procedure it replaced.
    unsafe extern "system" fn other_procedure(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let prev = OTHER_PREV.with(Cell::get);
        // SAFETY: `prev` is the procedure this one replaced on this window, as `procedure`'s
        // own call does.
        unsafe {
            CallWindowProcW(
                std::mem::transmute::<isize, WNDPROC>(prev),
                hwnd,
                msg,
                wparam,
                lparam,
            )
        }
    }

    /// Subclasses the window as AccessKit's adapter does when it is made.
    fn other_install(hwnd: HWND) {
        // SAFETY: a window of this thread; the procedure has the right signature.
        let prev = unsafe {
            SetWindowLongPtrW(
                hwnd,
                GWLP_WNDPROC,
                other_procedure as *const () as usize as isize,
            )
        };
        assert_ne!(prev, 0);
        OTHER_PREV.with(|p| p.set(prev));
    }

    /// Takes that subclass off as AccessKit's adapter does when it is dropped before the window
    /// is destroyed: the procedure it replaced is put back, whatever is in front of it.
    fn other_uninstall(hwnd: HWND) {
        let prev = OTHER_PREV.with(|p| p.replace(0));
        // SAFETY: a window of this thread; `prev` is a procedure of it.
        assert_ne!(unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, prev) }, 0);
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
    fn installed_first_the_keeper_survives_another_subclass_and_a_destroy_inside_the_message() {
        order_and_teardown();
    }

    /// The order and teardown cases, also run from the host's tests (`host::tests`).
    pub(crate) fn order_and_teardown() {
        installed_first_it_stays_in_the_chain_when_another_subclass_is_taken_off();
        put_in_front_of_another_subclass_it_is_cut_out_when_that_one_is_taken_off();
        installed_without_a_mode_it_keeps_nothing_until_pinned();
        a_destroy_inside_the_settings_change_sets_nothing_on_the_dead_window();
    }

    /// The host's order: the keeper first, then AccessKit's subclass over it.
    fn installed_first_it_stays_in_the_chain_when_another_subclass_is_taken_off() {
        let hwnd = window();
        take_notes();
        assert!(install(hwnd as isize));
        other_install(hwnd);
        assert!(keep(hwnd as isize, true), "pinned later, from App::start");
        SYSTEM.with(|s| s.set(false));
        settings_change(hwnd);
        assert_eq!(take_notes(), [Note::System(false), Note::Kept(true)]);
        // AccessKit's adapter is dropped before winit destroys the window.
        other_uninstall(hwnd);
        settings_change(hwnd);
        assert_eq!(take_notes(), [Note::System(false), Note::Kept(true)]);
        destroy(hwnd);
        assert!(!installed(hwnd as isize), "WM_NCDESTROY reached the keeper");
    }

    /// The order the host avoids, kept as the reason for it: a keeper put in front of another
    /// subclass is cut out of the chain when that subclass puts back what it replaced.
    fn put_in_front_of_another_subclass_it_is_cut_out_when_that_one_is_taken_off() {
        let hwnd = window();
        take_notes();
        other_install(hwnd);
        assert!(keep(hwnd as isize, true));
        other_uninstall(hwnd);
        SYSTEM.with(|s| s.set(false));
        settings_change(hwnd);
        assert_eq!(
            take_notes(),
            [Note::System(false)],
            "the keeper is no longer called"
        );
        destroy(hwnd);
        assert!(
            installed(hwnd as isize),
            "and its entry outlives the window"
        );
        ENTRIES.with(|e| e.borrow_mut().retain(|x| x.hwnd != hwnd as isize));
    }

    /// `install` at the window's making: nothing kept, so `Cx::set_dark` sees an unpinned window
    /// (and sets the mode even when it is the host's own, which winit may have changed); the
    /// first `keep` then needs no second procedure.
    fn installed_without_a_mode_it_keeps_nothing_until_pinned() {
        let hwnd = window();
        take_notes();
        assert!(install(hwnd as isize));
        assert!(install(hwnd as isize), "a second install is the first");
        assert!(installed(hwnd as isize));
        assert_eq!(kept(hwnd as isize), None);
        SYSTEM.with(|s| s.set(true));
        settings_change(hwnd);
        assert_eq!(
            take_notes(),
            [Note::System(true)],
            "the system's mode is left on it"
        );
        assert_eq!(kept(hwnd as isize), None);
        // The same-value first pin: light, as the host last set it, over winit's dark.
        assert!(keep(hwnd as isize, false));
        assert!(install(hwnd as isize));
        assert_eq!(
            kept(hwnd as isize),
            Some(false),
            "install leaves a kept mode alone"
        );
        settings_change(hwnd);
        assert_eq!(take_notes(), [Note::System(true), Note::Kept(false)]);
        destroy(hwnd);
        assert!(!installed(hwnd as isize));
    }

    /// winit destroys the window while handling the settings change (an application that
    /// closes from `Event::Theme`): the keeper finds no entry after the call and sets nothing.
    fn a_destroy_inside_the_settings_change_sets_nothing_on_the_dead_window() {
        let hwnd = window();
        take_notes();
        assert!(keep(hwnd as isize, true));
        SYSTEM.with(|s| s.set(false));
        DESTROY_INSIDE.with(|d| d.set(true));
        assert_eq!(settings_change(hwnd), 77);
        assert_eq!(take_notes(), [Note::System(false)]);
        assert!(!installed(hwnd as isize));
        assert_eq!(kept(hwnd as isize), None);
    }

    #[test]
    fn a_style_written_anew_leaves_a_disabled_window_disabled_and_an_enabled_one_enabled() {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
        let hwnd = window();
        assert!(install(hwnd as isize));
        // SAFETY: a live window of this thread; no call takes a pointer.
        let enable = |on: bool| unsafe { EnableWindow(hwnd, on.into()) };
        // SAFETY: as above.
        let enabled = || unsafe { IsWindowEnabled(hwnd) != 0 };
        // What winit does after a show or a maximize: the whole style, as it knows it.
        // SAFETY: as above.
        let write = || unsafe { SetWindowLongPtrW(hwnd, GWL_STYLE, WS_OVERLAPPED as isize) };
        write();
        assert!(enabled());
        for _ in 0..2 {
            enable(false);
            write();
            assert!(!enabled());
            enable(true);
            assert!(enabled(), "the host's own word counts");
            write();
            assert!(enabled());
        }
        destroy(hwnd);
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
