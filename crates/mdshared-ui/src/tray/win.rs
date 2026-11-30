//! The Windows backend: `Shell_NotifyIconW`, heard through a hidden window of its own.
//!
//! The icon belongs to a window, and its clicks come as that window's messages, so a thread of
//! the backend's own makes a hidden window and runs its message loop: the application's thread
//! never needs to pump anything. The application's changes are put in [`Shared`] and the window
//! is told with a posted message; the window adds, changes and deletes the icon, shows the menu
//! with `TrackPopupMenuEx` (which needs the window in front first, or the menu does not close
//! when the person clicks elsewhere), and adds the icon again when Explorer restarts
//! (`TaskbarCreated`). A hidden top-level window is used, not a message-only one, because only
//! top-level windows hear that broadcast. The window lets that broadcast through the message
//! filter (`ChangeWindowMessageFilterEx`), because an elevated program is otherwise never told
//! (Explorer runs at a lower integrity level, and Windows drops its broadcast to a higher one).
//!
//! When Explorer restarts, the icon is added again; when the shell still has it (the broadcast
//! can come while the icon is there), it is changed instead; when both fail, the icon is lost:
//! `Inbox::set_shown` tells the application (`Tray::is_shown`), and the next tooltip or icon
//! the application sets, or the next restart of Explorer, tries again.
//!
//! A panic inside the window's procedure (the application's `wake` is caught earlier, in
//! `Inbox`) is caught there too, because unwinding out of a Win32 callback aborts the process:
//! the message is dropped (the system's default answer is given instead) and the tray keeps
//! running. A panic while the window is being taken down still takes it down, so dropping the
//! tray never waits forever.
//!
//! Re-entry. The menu's `TrackPopupMenuEx` runs a message loop of its own, and a call that
//! waits on another thread (`Shell_NotifyIconW` waits on Explorer) can be handed messages sent
//! meanwhile, so the window's procedure can be entered again while an outer call of it is still
//! running. The window's state is therefore only ever borrowed shared (`&State`), its changing
//! parts are `Cell`s, and it is never freed while any call of the procedure is inside it: a
//! `QUIT` only marks the tray as going (closing an open menu with `EndMenu`), and the icon is
//! deleted and the window destroyed when the outermost call returns ([`Reentry`]).

use std::cell::Cell;
use std::io;
use std::mem::ManuallyDrop;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use mdshared_text::image::Image;
use windows_sys::Win32::Foundation::ERROR_CLASS_ALREADY_EXISTS;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, GetDC, ReleaseDC,
};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CREATESTRUCTW, ChangeWindowMessageFilterEx, CopyIcon, CreateIconIndirect,
    CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow,
    DispatchMessageW, EndMenu, GWLP_USERDATA, GetClassInfoExW, GetCursorPos, GetMessageW,
    GetSystemMetrics, GetWindowLongPtrW, HICON, HMENU, ICONINFO, IsWindow, MF_CHECKED, MF_GRAYED,
    MF_SEPARATOR, MF_STRING, MSG, MSGFLT_ALLOW, PostMessageW, PostQuitMessage, RegisterClassW,
    RegisterWindowMessageW, SM_CXSMICON, SetForegroundWindow, SetWindowLongPtrW, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, TranslateMessage, WM_APP, WM_CLOSE,
    WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONUP, WM_MBUTTONUP, WM_NCCREATE, WM_NULL, WM_RBUTTONUP,
    WNDCLASSEXW, WNDCLASSW, WS_OVERLAPPED,
};

use super::{Entry, Event, Identity, Inbox, marked, tooltip_units};

/// The icon's messages to its window.
const CALLBACK: u32 = WM_APP + 1;
/// The application changed something in [`Shared`].
const CHANGED: u32 = WM_APP + 2;
/// The application dropped the tray.
const QUIT: u32 = WM_APP + 3;
/// Enter or Space on the icon: `NIN_SELECT | NINF_KEY`, which windows-sys does not name.
const NIN_KEYSELECT: u32 = NIN_SELECT | 0x1;

/// A picture for the icon, as the application gave it.
pub(super) enum Picture {
    /// RGBA pixels, made into an icon of the small icon's size on the window's thread.
    Pixels(Image),
    /// A copy of the application's icon handle, the tray's own.
    Handle(OwnedIcon),
}

/// An icon handle the tray owns: destroyed when dropped, unless given away with
/// [`OwnedIcon::into_raw`].
pub(super) struct OwnedIcon(HICON);

// SAFETY: an icon is a USER object of the process, usable from any of its threads; this handle
// is owned by the value alone, so moving it moves its only owner.
unsafe impl Send for OwnedIcon {}

impl OwnedIcon {
    /// A copy of `icon` (`CopyIcon`), so the caller may destroy its own handle at once. An
    /// error when the handle is null or not an icon.
    pub(super) fn copy(icon: HICON) -> io::Result<OwnedIcon> {
        if icon.is_null() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a null icon handle",
            ));
        }
        // SAFETY: CopyIcon reads the handle and answers null for one that is not an icon.
        let copy = unsafe { CopyIcon(icon) };
        if copy.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(OwnedIcon(copy))
        }
    }

    /// The handle, which the receiver now destroys.
    fn into_raw(self) -> HICON {
        ManuallyDrop::new(self).0
    }
}

impl Drop for OwnedIcon {
    fn drop(&mut self) {
        // SAFETY: the copy is ours and was given to no one.
        unsafe { DestroyIcon(self.0) };
    }
}

/// What the application set, read by the window's thread.
struct Shared {
    icon: Option<Picture>,
    tooltip: String,
    menu: Vec<Entry>,
}

/// The window's own state, behind its `GWLP_USERDATA`. Only ever borrowed shared, because
/// the window's procedure can be entered again while an outer call of it holds a borrow (see
/// the module's "Re-entry"); what changes is in `Cell`s.
struct State {
    shared: Arc<Mutex<Shared>>,
    inbox: Arc<Inbox>,
    /// Set once, at WM_NCCREATE, before any borrow of the state exists.
    taskbar_created: u32,
    hicon: Cell<HICON>,
    added: Cell<bool>,
    /// Whether the shell took `NOTIFYICON_VERSION_4`; when it refused, its callbacks come in
    /// the old form and are read so ([`decode`]).
    version4: Cell<bool>,
    reentry: Reentry,
}

impl Drop for State {
    fn drop(&mut self) {
        let icon = self.hicon.get();
        if !icon.is_null() {
            // SAFETY: the tray's own icon (made by `hicon`, or a `CopyIcon` copy); the state is
            // dropped only by `run` after its loop, when the shell is no longer given it.
            unsafe { DestroyIcon(icon) };
        }
    }
}

/// Who is inside the window's procedure, so the state is freed only when nobody is.
///
/// Every call of the procedure that borrows the state holds a [`Frame`] for as long as it
/// does, so `depth` counts the borrows alive. A `QUIT` never takes the window down inside a
/// call: it marks the tray as going ([`Reentry::quit`]), and the outermost call, once its
/// frame is gone, takes the mark ([`Reentry::take_quit`]) and deletes the icon and destroys
/// the window with no borrow alive. The menu is opened at most once at a time.
#[derive(Default)]
struct Reentry {
    depth: Cell<u32>,
    quitting: Cell<bool>,
    menu_open: Cell<bool>,
}

/// A borrow of the state inside the procedure; counted while it lives, even through a panic's
/// unwinding.
struct Frame<'a>(&'a Reentry);

impl Drop for Frame<'_> {
    fn drop(&mut self) {
        self.0.depth.set(self.0.depth.get() - 1);
    }
}

/// The menu open; closed when dropped.
struct MenuOpen<'a>(&'a Reentry);

impl Drop for MenuOpen<'_> {
    fn drop(&mut self) {
        self.0.menu_open.set(false);
    }
}

impl Reentry {
    fn enter(&self) -> Frame<'_> {
        self.depth.set(self.depth.get() + 1);
        Frame(self)
    }

    /// Whether any call is inside: the state may not be freed then.
    fn busy(&self) -> bool {
        self.depth.get() > 0
    }

    /// Marks the tray as going; answers whether a menu is open (to be closed, so the outer
    /// call returns soon).
    fn quit(&self) -> bool {
        self.quitting.set(true);
        self.menu_open.get()
    }

    /// True once, when the tray is going and nobody is inside: take it down now.
    fn take_quit(&self) -> bool {
        if self.quitting.get() && !self.busy() {
            self.quitting.set(false);
            true
        } else {
            false
        }
    }

    /// Opens the menu, or `None` when it is open already (a second right click from inside
    /// the menu's own loop) or the tray is going.
    fn open_menu(&self) -> Option<MenuOpen<'_>> {
        if self.menu_open.get() || self.quitting.get() {
            return None;
        }
        self.menu_open.set(true);
        Some(MenuOpen(self))
    }
}

// SAFETY: the icon handle is owned by the state alone; the state moves once, to the window's
// thread, before any of its handles is made, and is used only there afterwards.
unsafe impl Send for State {}

pub(super) struct Icon {
    shared: Arc<Mutex<Shared>>,
    /// The hidden window, as an integer so the handle can cross threads.
    hwnd: isize,
    thread: Option<JoinHandle<()>>,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

impl Icon {
    /// Makes the window and its thread and adds the icon. With a `timeout`, waits that long for
    /// the shell at most: past it, `TimedOut`. The thread is left to itself then: if the shell
    /// answers at last, it takes its icon away again (and no longer wakes the application) and
    /// ends; if the shell never answers, it stays blocked with its window for the life of the
    /// process, and an icon added just before the process ends may stay on the taskbar until
    /// the pointer passes over it.
    pub(super) fn open(
        identity: &Identity,
        icon: Picture,
        inbox: Arc<Inbox>,
        timeout: Option<Duration>,
    ) -> io::Result<Icon> {
        let shared = Arc::new(Mutex::new(Shared {
            icon: Some(icon),
            tooltip: identity.name.to_string(),
            menu: Vec::new(),
        }));
        let (tx, rx) = handoff::<io::Result<isize>>();
        let state = State {
            shared: shared.clone(),
            inbox,
            taskbar_created: 0,
            hicon: Cell::new(std::ptr::null_mut()),
            added: Cell::new(false),
            version4: Cell::new(false),
            reentry: Reentry::default(),
        };
        let thread = std::thread::Builder::new()
            .name("tray".into())
            .spawn(move || run(state, tx))?;
        let hwnd = match rx.wait(timeout) {
            Ok(answer) => answer?,
            Err(Waited::Ended) => {
                return Err(io::Error::other(
                    "the tray's thread ended before its window",
                ));
            }
            Err(Waited::TimedOut) => {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "the shell did not answer in time",
                ));
            }
        };
        Ok(Icon {
            shared,
            hwnd,
            thread: Some(thread),
        })
    }

    fn changed(&self) -> io::Result<()> {
        // SAFETY: the window lives until QUIT, which only Drop posts.
        let ok = unsafe { PostMessageW(self.hwnd as HWND, CHANGED, 0, 0) };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    fn shared(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn set_icon(&mut self, icon: &Image) -> io::Result<()> {
        self.set_picture(Picture::Pixels(icon.clone()))
    }

    /// A picture not yet taken by the window is replaced (and a handle in it destroyed).
    pub(super) fn set_picture(&mut self, picture: Picture) -> io::Result<()> {
        self.shared().icon = Some(picture);
        self.changed()
    }

    pub(super) fn set_tooltip(&mut self, text: &str) -> io::Result<()> {
        self.shared().tooltip = text.to_string();
        self.changed()
    }

    pub(super) fn set_menu(&mut self, menu: &[Entry]) -> io::Result<()> {
        // The menu is read when it opens; nothing on screen changes now.
        self.shared().menu = menu.to_vec();
        Ok(())
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: as in `changed`; the window deletes the icon and ends its loop.
        unsafe { PostMessageW(self.hwnd as HWND, QUIT, 0, 0) };
        if let Some(t) = self.thread.take() {
            _ = t.join();
        }
    }
}

/// How a wait for the window's thread ended without an answer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Waited {
    /// The time ran out; the answer, when it comes, is given back to the thread.
    TimedOut,
    /// The thread ended (or dropped its side) without answering.
    Ended,
}

/// The thread's side of [`handoff`].
struct Deliver<T> {
    tx: Sender<T>,
    abandoned: Arc<Mutex<bool>>,
}

/// The waiting caller's side of [`handoff`].
struct Await<T> {
    rx: Receiver<T>,
    abandoned: Arc<Mutex<bool>>,
}

/// A one-time answer from a thread to a caller who may stop waiting: either the caller takes
/// the answer, or the thread is given it back and knows it must clean up, never both and never
/// neither. The decision is made under one lock: the thread looks and sends under it, and the
/// caller who stops waiting looks once more and gives up under it.
fn handoff<T>() -> (Deliver<T>, Await<T>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let abandoned = Arc::new(Mutex::new(false));
    (
        Deliver {
            tx,
            abandoned: abandoned.clone(),
        },
        Await { rx, abandoned },
    )
}

impl<T> Deliver<T> {
    /// Gives `value` to the caller; `Err(value)` when the caller stopped waiting (or is gone),
    /// so whatever `value` holds is the thread's to undo.
    fn deliver(self, value: T) -> Result<(), T> {
        let gone = self
            .abandoned
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if *gone {
            return Err(value);
        }
        self.tx.send(value).map_err(|e| e.0)
    }
}

impl<T> Await<T> {
    /// Waits for the answer, forever with `None`. A timeout of zero looks once.
    fn wait(self, timeout: Option<Duration>) -> Result<T, Waited> {
        let Some(timeout) = timeout else {
            return self.rx.recv().map_err(|_| Waited::Ended);
        };
        match self.rx.recv_timeout(timeout) {
            Ok(v) => Ok(v),
            Err(RecvTimeoutError::Disconnected) => Err(Waited::Ended),
            Err(RecvTimeoutError::Timeout) => {
                let mut gone = self
                    .abandoned
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                // An answer sent between the timeout and this lock is still taken.
                match self.rx.try_recv() {
                    Ok(v) => Ok(v),
                    Err(TryRecvError::Disconnected) => Err(Waited::Ended),
                    Err(TryRecvError::Empty) => {
                        *gone = true;
                        Err(Waited::TimedOut)
                    }
                }
            }
        }
    }
}

/// The tray's window class, registered once by this copy of the toolkit; its atom, or the
/// error. The name holds the address of this copy's window procedure, so another copy of the
/// toolkit in the same process (another version linked in) registers a class of its own, and
/// its windows never hand their state to this copy's procedure, nor this copy's to its. A class
/// of that name already there is used only when its procedure is this copy's `proc_` (this
/// copy, unloaded and loaded again at the same address); otherwise it is refused. A failure is
/// not kept: the next tray tries again.
fn class() -> io::Result<u16> {
    static CLASS: Mutex<u16> = Mutex::new(0);
    let mut atom = CLASS.lock().unwrap_or_else(PoisonError::into_inner);
    if *atom != 0 {
        return Ok(*atom);
    }
    let name = wide(&class_name(proc_ as *const () as usize));
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc_),
        lpszClassName: name.as_ptr(),
        // SAFETY: an all-zero WNDCLASSW is valid for the fields not set.
        ..unsafe { std::mem::zeroed() }
    };
    // SAFETY: `wc` and the name outlive the call; the system copies the name.
    let made = unsafe { RegisterClassW(&wc) };
    if made != 0 {
        *atom = made;
        return Ok(made);
    }
    let e = io::Error::last_os_error();
    if e.raw_os_error() != Some(ERROR_CLASS_ALREADY_EXISTS as i32) {
        return Err(e);
    }
    // SAFETY: an all-zero WNDCLASSEXW is valid as the answer's place; its size is set, and the
    // name outlives the call.
    let (found, info) = unsafe {
        let mut info: WNDCLASSEXW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        (
            GetClassInfoExW(std::ptr::null_mut(), name.as_ptr(), &mut info),
            info,
        )
    };
    let ours =
        info.lpfnWndProc.map(|p| p as *const () as usize) == Some(proc_ as *const () as usize);
    if found == 0 || !ours {
        return Err(io::Error::other(
            "the tray's window class is taken by another procedure",
        ));
    }
    *atom = found as u16;
    Ok(*atom)
}

/// The class name for a window procedure at `address`.
fn class_name(address: usize) -> String {
    format!("mdshared-tray-{address:x}")
}

/// Makes the hidden window with `state`. The state is the caller's to free (with
/// `Box::from_raw`), and only once no call of the window's procedure can be inside it: after the
/// window's loop has ended, or when no loop ran. The window keeps a pointer to it in its user
/// data until WM_DESTROY.
fn make_window(state: State) -> io::Result<(HWND, *mut State)> {
    let class = class()?;
    let title = wide("");
    let state = Box::into_raw(Box::new(state));
    // SAFETY: the class is registered by this copy (`class`), so its procedure is `proc_`, which
    // reads `state` as a `State`; `state` is handed to WM_NCCREATE, which keeps it in the
    // window, and outlives the window (see above). An atom stands for the class name
    // (MAKEINTATOM).
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class as usize as *const u16,
            title.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            state.cast(),
        )
    };
    if hwnd.is_null() {
        let e = io::Error::last_os_error();
        // SAFETY: the window was not made, so nothing else holds `state`.
        drop(unsafe { Box::from_raw(state) });
        return Err(e);
    }
    Ok((hwnd, state))
}

/// The window's thread: makes the window, adds the icon, answers `tx`, and runs the loop. When
/// the caller stopped waiting, the loop runs only to take the icon away again and end. The
/// state is freed here, after the loop: never inside a call of the window's procedure.
fn run(state: State, tx: Deliver<io::Result<isize>>) {
    let (hwnd, state) = match make_window(state) {
        Ok(made) => made,
        Err(e) => {
            _ = tx.deliver(Err(e));
            return;
        }
    };
    serve(hwnd, state, tx);
    // The loop can end on a WM_QUIT the window did not post (another thread's, or a failed
    // GetMessageW): the window is taken down now, so WM_DESTROY deletes a shown icon and
    // clears the window's pointer to the state before the state goes.
    // SAFETY: the window is ours, on this thread, and no call of its procedure is inside.
    unsafe {
        if IsWindow(hwnd) != 0 {
            DestroyWindow(hwnd);
        }
    }
    // SAFETY: the loop has ended (or never ran), so no call of the window's procedure is inside
    // the state, and the window is destroyed (just above, if not before), so none is to come:
    // WM_DESTROY cleared its pointer to it.
    drop(unsafe { Box::from_raw(state) });
}

/// `run` with its window made: returns once the window is destroyed and its loop ended.
fn serve(hwnd: HWND, state: *mut State, tx: Deliver<io::Result<isize>>) {
    // SAFETY: the window is ours and the state is alive (WM_NCCREATE ran). Explorer's
    // TaskbarCreated is let through to an elevated process; a failure leaves the filter as it
    // was, which is harmless for a process that is not elevated.
    unsafe {
        ChangeWindowMessageFilterEx(
            hwnd,
            (*state).taskbar_created,
            MSGFLT_ALLOW,
            std::ptr::null_mut(),
        );
    }
    // SAFETY: the window's state is set (WM_NCCREATE ran) and only this thread touches it. The
    // borrow is shared and counted by a frame, so a message handed to the procedure while the
    // shell is asked (a sent one; QUIT is posted and waits for the loop) cannot free it.
    let added = unsafe {
        let s = &*state;
        let _frame = s.reentry.enter();
        add(hwnd, s)
    };
    if let Err(e) = added {
        // SAFETY: the window is ours, and no call of its procedure is inside.
        unsafe { DestroyWindow(hwnd) };
        _ = tx.deliver(Err(e));
        return;
    }
    if tx.deliver(Ok(hwnd as isize)).is_err() {
        // Nobody holds the window: its loop deletes the icon at QUIT, destroys it, and ends.
        // Until then nothing it hears (a TaskbarCreated, say) wakes the application, which
        // never got this tray.
        // SAFETY: the state is alive until `run` frees it, and the window is ours and alive.
        unsafe {
            (*state).inbox.mute();
            PostMessageW(hwnd, QUIT, 0, 0);
        }
    }
    // SAFETY: an ordinary message loop on the window's own thread.
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// The icon's data for `Shell_NotifyIconW`.
fn data(hwnd: HWND, state: &State) -> NOTIFYICONDATAW {
    // SAFETY: an all-zero NOTIFYICONDATAW is valid; the fields used are set below.
    let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    d.hWnd = hwnd;
    d.uID = 1;
    d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    d.uCallbackMessage = CALLBACK;
    d.hIcon = state.hicon.get();
    let tip = tooltip_units(
        &state
            .shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .tooltip,
        d.szTip.len() - 1,
    );
    d.szTip[..tip.len()].copy_from_slice(&tip);
    d
}

/// The least data that names the icon, enough for `NIM_DELETE`. It reads no state and takes
/// no lock, so it is safe to use after a panic.
fn bare(hwnd: HWND) -> NOTIFYICONDATAW {
    // SAFETY: an all-zero NOTIFYICONDATAW is valid; the fields that name the icon are set.
    let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    d.hWnd = hwnd;
    d.uID = 1;
    d
}

/// Makes the icon's picture anew from what the application set, if it set one.
fn refresh_icon(state: &State) {
    let image = state
        .shared
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .icon
        .take();
    if let Some(picture) = image {
        let new = match picture {
            Picture::Pixels(image) => hicon(&image),
            Picture::Handle(owned) => owned.into_raw(),
        };
        if !new.is_null() {
            let old = state.hicon.replace(new);
            if !old.is_null() {
                // SAFETY: the tray's own (made by `hicon`, or a `CopyIcon` copy) and no
                // longer given to the shell after this.
                unsafe { DestroyIcon(old) };
            }
        }
    }
}

/// Adds the icon (again, after Explorer restarted) and asks for the version 4 messages.
///
/// # Safety
/// `hwnd` is the tray's window, on its own thread.
unsafe fn add(hwnd: HWND, state: &State) -> io::Result<()> {
    refresh_icon(state);
    let mut d = data(hwnd, state);
    // SAFETY: `d` is filled for this window.
    if unsafe { Shell_NotifyIconW(NIM_ADD, &d) } == 0 {
        return Err(io::Error::other("the shell refused the tray icon"));
    }
    d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    // SAFETY: as above.
    let v4 = unsafe { Shell_NotifyIconW(NIM_SETVERSION, &d) } != 0;
    state.version4.set(v4);
    state.added.set(true);
    Ok(())
}

/// What putting the icon back gave.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Back {
    /// The shell took it anew.
    Added,
    /// The shell still had it and took the change.
    Changed,
    /// The shell took neither: no icon is shown.
    Lost,
}

/// Puts the icon back: `add`, and when the shell refuses that (it still has the icon), `modify`.
/// `modify` is not tried after an add that worked.
fn put_back(add: impl FnOnce() -> bool, modify: impl FnOnce() -> bool) -> Back {
    if add() {
        Back::Added
    } else if modify() {
        Back::Changed
    } else {
        Back::Lost
    }
}

/// Puts the icon back after Explorer restarted, or after it was lost, and tells the
/// application whether it is shown.
///
/// # Safety
/// `hwnd` is the tray's window, on its own thread.
unsafe fn restore(hwnd: HWND, state: &State) {
    refresh_icon(state);
    let mut d = data(hwnd, state);
    let back = put_back(
        // SAFETY: `d` is filled for this window.
        || unsafe { Shell_NotifyIconW(NIM_ADD, &d) } != 0,
        // SAFETY: as above.
        || unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) } != 0,
    );
    if back != Back::Lost {
        // Asked after a change too: the shell that kept the icon may not keep its version.
        d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        // SAFETY: as above.
        let v4 = unsafe { Shell_NotifyIconW(NIM_SETVERSION, &d) } != 0;
        state.version4.set(v4);
    }
    state.added.set(back != Back::Lost);
    state.inbox.set_shown(back != Back::Lost);
}

/// An icon from RGBA pixels, at the size of a small icon: a 32-bit colour bitmap with its
/// alpha and an empty mask. Null when the system refuses.
pub(crate) fn hicon(image: &Image) -> HICON {
    // SAFETY: a plain metric.
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 256) as u32;
    let scaled;
    let image = if image.width == size && image.height == size {
        image
    } else {
        match image.scaled(size, size) {
            Some(s) => {
                scaled = s;
                &scaled
            }
            None => return std::ptr::null_mut(),
        }
    };
    let (w, h) = (image.width as i32, image.height as i32);
    // SAFETY: an all-zero BITMAPINFO is valid; the header is filled below.
    let mut info: BITMAPINFO = unsafe { std::mem::zeroed() };
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w,
        // Negative: the rows top down, as the image's.
        biHeight: -h,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..info.bmiHeader
    };
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY: the screen's DC is taken and given back; the section's bits are written within
    // its w * h * 4 bytes; the bitmaps are deleted once the icon holds its own copies.
    unsafe {
        let dc = GetDC(std::ptr::null_mut());
        let color = CreateDIBSection(
            dc,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        ReleaseDC(std::ptr::null_mut(), dc);
        if color.is_null() || bits.is_null() {
            return std::ptr::null_mut();
        }
        let out = std::slice::from_raw_parts_mut(bits.cast::<u8>(), (w * h * 4) as usize);
        for (o, i) in out
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(image.rgba.as_chunks::<4>().0)
        {
            o.copy_from_slice(&[i[2], i[1], i[0], i[3]]);
        }
        let mask = CreateBitmap(w, h, 1, 1, std::ptr::null());
        let info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info);
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}

/// Shows the menu at `(x, y)` and answers the chosen item's id.
///
/// # Safety
/// `hwnd` is the tray's window, on its own thread.
unsafe fn show_menu(hwnd: HWND, menu: &[Entry], x: i32, y: i32) -> Option<u32> {
    if menu.is_empty() {
        return None;
    }
    // SAFETY: the menu is made, filled, shown and destroyed here; the strings outlive the
    // calls that read them.
    unsafe {
        let hmenu = CreatePopupMenu();
        if hmenu.is_null() {
            return None;
        }
        // Destroyed on every way out, a panic's unwinding included.
        let _menu = MenuGuard(hmenu);
        let mut ids = Vec::new();
        for entry in menu {
            match entry {
                Entry::Separator => {
                    AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
                }
                Entry::Item {
                    id,
                    text,
                    access,
                    hint,
                    enabled,
                    checked,
                } => {
                    let mut label = marked(text, *access, '&');
                    if !hint.is_empty() {
                        label.push('\t');
                        label.push_str(hint);
                    }
                    let label = wide(&label);
                    let mut flags = MF_STRING;
                    if !enabled {
                        flags |= MF_GRAYED;
                    }
                    if *checked == Some(true) {
                        flags |= MF_CHECKED;
                    }
                    // Command 0 means "nothing chosen", so the commands count from 1.
                    ids.push(*id);
                    AppendMenuW(hmenu, flags, ids.len(), label.as_ptr());
                }
            }
        }
        SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenuEx(
            hmenu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            x,
            y,
            hwnd,
            std::ptr::null(),
        );
        // The documented nudge so the next opening works.
        PostMessageW(hwnd, WM_NULL, 0, 0);
        usize::try_from(chosen)
            .ok()
            .and_then(|c| c.checked_sub(1))
            .and_then(|i| ids.get(i).copied())
    }
}

/// A popup menu destroyed when this is dropped.
struct MenuGuard(HMENU);

impl Drop for MenuGuard {
    fn drop(&mut self) {
        // SAFETY: the menu was made by `show_menu` and is destroyed once, here.
        unsafe { DestroyMenu(self.0) };
    }
}

/// The low and high words of a version 4 callback's `lParam`, and its anchor in `wParam`.
fn split(wparam: WPARAM, lparam: LPARAM) -> (u32, i32, i32) {
    let event = (lparam as u32) & 0xffff;
    let x = (wparam & 0xffff) as u16 as i16 as i32;
    let y = ((wparam >> 16) & 0xffff) as u16 as i16 as i32;
    (event, x, y)
}

/// A callback's event and anchor, read in the form the shell sends: version 4's (see [`split`])
/// when it took that version, else the old one, where `lParam` is the mouse message alone and
/// there is no anchor (`(0, 0)`, so the menu opens at the pointer). The old form's left and
/// right button releases are given as version 4's select and context menu, so they are heard
/// the same either way.
fn decode(version4: bool, wparam: WPARAM, lparam: LPARAM) -> (u32, i32, i32) {
    if version4 {
        return split(wparam, lparam);
    }
    let event = match lparam as u32 {
        WM_LBUTTONUP => NIN_SELECT,
        WM_RBUTTONUP => WM_CONTEXTMENU,
        m => m,
    };
    (event, 0, 0)
}

/// Runs `f`, and `None` when it panicked: the panic stops here.
fn guarded<T>(f: impl FnOnce() -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(f)).ok()
}

/// The window's state, or null before WM_NCCREATE and from WM_DESTROY on. It is owned by
/// `run`, which frees it only after the window's loop has ended.
///
/// # Safety
/// `hwnd` is the tray's window, on its own thread.
unsafe fn state_of(hwnd: HWND) -> *const State {
    // SAFETY: reading the window's own user data.
    unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const State }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: the window's own procedure, called by the system on the window's thread.
    let r = guarded(|| unsafe { handle(hwnd, msg, wparam, lparam) }).unwrap_or_else(|| {
        // The message panicked: it is dropped. The window is still taken down when it was
        // going, so the loop ends and dropping the tray does not wait forever.
        // SAFETY: the window is ours, on its thread. The state, when there is one, is alive:
        // `run` frees it only after the loop has ended, and the panicking call's frame was
        // dropped by the unwinding.
        unsafe {
            match msg {
                QUIT => {
                    let state = state_of(hwnd);
                    if !state.is_null() {
                        (*state).reentry.quit();
                    }
                    0
                }
                WM_DESTROY => {
                    PostQuitMessage(0);
                    0
                }
                _ => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
    });
    // SAFETY: as above; the state stays alive through the destroy (`run` frees it after the
    // loop), and the window is ours, on its thread.
    unsafe {
        let state = state_of(hwnd);
        if !state.is_null() && (*state).reentry.take_quit() {
            if (*state).added.replace(false) {
                Shell_NotifyIconW(NIM_DELETE, &bare(hwnd));
            }
            DestroyWindow(hwnd);
        }
    }
    r
}

/// The window's messages.
///
/// # Safety
/// Called only from [`proc_`], on the window's thread.
unsafe fn handle(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY (whole function): the state pointer is set at WM_NCCREATE from the Box made in
    // `make_window`, used only on this thread, cleared at WM_DESTROY, and freed by `run` only
    // after the window's loop has ended, when no call of the procedure is inside it. Below, the
    // state is only borrowed shared and under a `Frame`, so a call entered again (from the menu's loop, or from a message sent
    // while the shell is asked) makes another shared borrow, never a second `&mut`, and cannot
    // free the state under the outer one.
    unsafe {
        if msg == WM_NCCREATE {
            let create = &*(lparam as *const CREATESTRUCTW);
            let state = create.lpCreateParams.cast::<State>();
            (*state).taskbar_created = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let state = state_of(hwnd);
        if state.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        if msg == WM_CLOSE {
            // Not DefWindowProc's destroy: the tray is taken down by `QUIT` alone, once nobody
            // is inside (another program asking every window to close, say, is ignored).
            return 0;
        }
        if msg == WM_DESTROY {
            // The state stays alive for calls still inside; `run` frees it after the loop. The
            // icon goes with the window, if it is still shown.
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            if (*state).added.replace(false) {
                Shell_NotifyIconW(NIM_DELETE, &bare(hwnd));
            }
            PostQuitMessage(0);
            return 0;
        }
        let s = &*state;
        let _frame = s.reentry.enter();
        match msg {
            CALLBACK => {
                let (event, x, y) = decode(s.version4.get(), wparam, lparam);
                match event {
                    NIN_SELECT | NIN_KEYSELECT => s.inbox.push(Event::Clicked),
                    WM_MBUTTONUP => s.inbox.push(Event::MiddleClicked),
                    WM_CONTEXTMENU => {
                        let Some(_open) = s.reentry.open_menu() else {
                            return 0;
                        };
                        let menu = s
                            .shared
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .menu
                            .clone();
                        let (mut x, mut y) = (x, y);
                        if x == 0 && y == 0 {
                            let mut p = POINT { x: 0, y: 0 };
                            GetCursorPos(&mut p);
                            (x, y) = (p.x, p.y);
                        }
                        if let Some(id) = show_menu(hwnd, &menu, x, y) {
                            s.inbox.push(Event::Chosen(id));
                        }
                    }
                    _ => {}
                }
                0
            }
            CHANGED => {
                if s.added.get() {
                    refresh_icon(s);
                    let d = data(hwnd, s);
                    Shell_NotifyIconW(NIM_MODIFY, &d);
                } else {
                    // The icon was lost: a change from the application tries again.
                    restore(hwnd, s);
                }
                0
            }
            QUIT => {
                // Taken down by `proc_` once nobody is inside; an open menu is closed so its
                // loop returns.
                if s.reentry.quit() {
                    EndMenu();
                }
                0
            }
            m if m == s.taskbar_created && m != 0 => {
                // Explorer restarted: the icon is gone from the new taskbar (or, now and then,
                // still there); add it again, or change it.
                restore(hwnd, s);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_callbacks_words_are_read_as_version_4_gives_them() {
        // The event in the low word of lParam, the icon's id in the high; the anchor in wParam.
        let lparam = ((1u32 << 16) | WM_CONTEXTMENU) as LPARAM;
        let wparam = ((300usize) << 16) | ((-20i16 as u16) as usize);
        assert_eq!(split(wparam, lparam), (WM_CONTEXTMENU, -20, 300));
    }

    #[test]
    fn an_icon_is_made_from_pixels_of_any_size() {
        let image = Image::new(40, 40, vec![255; 40 * 40 * 4]).unwrap();
        let icon = hicon(&image);
        assert!(!icon.is_null());
        // SAFETY: made just above and not given to anyone.
        unsafe { DestroyIcon(icon) };
    }

    #[test]
    fn a_menu_is_destroyed_when_a_panic_unwinds_past_it() {
        use windows_sys::Win32::UI::WindowsAndMessaging::IsMenu;
        // SAFETY: a menu made for the test, destroyed by the guard.
        let hmenu = unsafe { CreatePopupMenu() };
        assert!(!hmenu.is_null());
        assert_eq!(
            guarded(|| {
                let _menu = MenuGuard(hmenu);
                panic!("a test's panic");
            }),
            None
        );
        // SAFETY: IsMenu only asks whether the handle is still a menu.
        assert_eq!(unsafe { IsMenu(hmenu) }, 0);
    }

    #[test]
    fn the_bare_data_names_the_icon_and_nothing_else() {
        let d = bare(std::ptr::null_mut());
        assert_eq!(d.cbSize as usize, std::mem::size_of::<NOTIFYICONDATAW>());
        assert_eq!((d.uID, d.uFlags), (1, 0));
        assert!(d.hIcon.is_null());
    }

    #[test]
    fn a_quit_waits_until_nobody_is_inside() {
        let r = Reentry::default();
        assert!(!r.take_quit(), "nothing asked");
        let outer = r.enter();
        {
            // A QUIT handed to the procedure from inside the outer call.
            let _inner = r.enter();
            assert!(!r.quit(), "no menu open");
            assert!(!r.take_quit());
        }
        assert!(
            r.busy() && !r.take_quit(),
            "the outer call still holds the state"
        );
        drop(outer);
        assert!(!r.busy());
        assert!(r.take_quit(), "taken down once nobody is inside");
        assert!(!r.take_quit(), "and only once");
    }

    #[test]
    fn a_quit_during_the_menu_closes_it_and_waits_for_it() {
        let r = Reentry::default();
        let frame = r.enter();
        let open = r.open_menu().expect("the first menu opens");
        assert!(r.open_menu().is_none(), "never two menus at once");
        {
            let _inner = r.enter();
            assert!(r.quit(), "a menu is open: close it");
        }
        drop(open);
        assert!(r.open_menu().is_none(), "no menu once the tray is going");
        assert!(!r.take_quit());
        drop(frame);
        assert!(r.take_quit());
    }

    #[test]
    fn a_frame_and_the_menu_are_given_back_by_a_panic() {
        let r = Reentry::default();
        assert_eq!(
            guarded(|| {
                let _frame = r.enter();
                let _open = r.open_menu();
                panic!("a test's panic");
            }),
            None
        );
        assert!(!r.busy());
        assert!(
            r.open_menu().is_some(),
            "the menu was closed by the unwinding"
        );
    }

    #[test]
    fn putting_the_icon_back_adds_it_or_changes_it_or_reports_it_lost() {
        assert_eq!(put_back(|| true, || panic!("not tried")), Back::Added);
        assert_eq!(put_back(|| false, || true), Back::Changed);
        assert_eq!(put_back(|| false, || false), Back::Lost);
    }

    #[test]
    fn a_panic_in_the_windows_procedure_stops_at_the_guard() {
        assert_eq!(guarded(|| 7), Some(7));
        assert_eq!(guarded(|| -> i32 { panic!("a test's panic") }), None);
    }

    #[test]
    fn an_answer_in_time_is_taken() {
        let (tx, rx) = handoff::<u32>();
        let t = std::thread::spawn(move || tx.deliver(5));
        assert_eq!(rx.wait(Some(Duration::from_secs(30))), Ok(5));
        assert_eq!(t.join().unwrap(), Ok(()));
        let (tx, rx) = handoff::<u32>();
        assert_eq!(tx.deliver(6), Ok(()));
        assert_eq!(rx.wait(None), Ok(6));
    }

    #[test]
    fn an_answer_after_the_timeout_goes_back_to_the_thread() {
        let (tx, rx) = handoff::<u32>();
        let (go, gate) = std::sync::mpsc::channel::<()>();
        let t = std::thread::spawn(move || {
            gate.recv().unwrap();
            tx.deliver(5)
        });
        assert_eq!(
            rx.wait(Some(Duration::from_millis(20))),
            Err(Waited::TimedOut)
        );
        go.send(()).unwrap();
        assert_eq!(t.join().unwrap(), Err(5));
    }

    #[test]
    fn an_answer_already_sent_is_taken_even_with_no_time_to_wait() {
        let (tx, rx) = handoff::<u32>();
        assert_eq!(tx.deliver(5), Ok(()));
        assert_eq!(rx.wait(Some(Duration::ZERO)), Ok(5));
    }

    #[test]
    fn a_thread_that_ends_without_answering_ends_the_wait() {
        let (tx, rx) = handoff::<u32>();
        drop(tx);
        assert_eq!(rx.wait(None), Err(Waited::Ended));
        let (tx, rx) = handoff::<u32>();
        drop(tx);
        assert_eq!(rx.wait(Some(Duration::from_secs(30))), Err(Waited::Ended));
        let (tx, rx) = handoff::<u32>();
        drop(rx);
        assert_eq!(tx.deliver(5), Err(5));
    }

    #[test]
    fn an_icon_handle_is_copied_and_a_null_one_refused() {
        let image = Image::new(16, 16, vec![200; 16 * 16 * 4]).unwrap();
        let mine = hicon(&image);
        assert!(!mine.is_null());
        let copy = OwnedIcon::copy(mine).unwrap();
        // The caller's handle may go at once; the copy is the tray's own.
        // SAFETY: made just above and not given to anyone.
        unsafe { DestroyIcon(mine) };
        assert!(!copy.0.is_null() && copy.0 != mine);
        drop(copy);
        assert_eq!(
            OwnedIcon::copy(std::ptr::null_mut())
                .err()
                .map(|e| e.kind()),
            Some(io::ErrorKind::InvalidInput)
        );
    }

    #[test]
    fn an_old_form_callback_is_heard_as_version_4s() {
        // Version 4 refused: lParam is the mouse message, wParam the icon's id.
        assert_eq!(decode(false, 1, WM_LBUTTONUP as LPARAM), (NIN_SELECT, 0, 0));
        assert_eq!(
            decode(false, 1, WM_RBUTTONUP as LPARAM),
            (WM_CONTEXTMENU, 0, 0)
        );
        assert_eq!(
            decode(false, 1, WM_MBUTTONUP as LPARAM),
            (WM_MBUTTONUP, 0, 0)
        );
        // Version 4 taken: read as `split` reads it.
        let lparam = ((1u32 << 16) | WM_CONTEXTMENU) as LPARAM;
        let wparam = (300usize << 16) | 20;
        assert_eq!(decode(true, wparam, lparam), (WM_CONTEXTMENU, 20, 300));
    }

    #[test]
    fn the_class_is_this_copys_own_and_registered_once() {
        let name = class_name(proc_ as *const () as usize);
        assert!(name.starts_with("mdshared-tray-") && name.len() > "mdshared-tray-".len());
        assert_ne!(name, class_name(proc_ as *const () as usize + 16));
        let atom = class().unwrap();
        assert_ne!(atom, 0);
        assert_eq!(class().unwrap(), atom);
    }

    #[test]
    fn a_close_is_ignored_and_the_state_outlives_the_window() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, SendMessageW};
        // On a thread of its own: the window's quit message goes to its thread's queue.
        std::thread::spawn(|| {
            let inbox = Inbox::new(Box::new(|| {}));
            let state = State {
                shared: Arc::new(Mutex::new(Shared {
                    icon: None,
                    tooltip: String::new(),
                    menu: Vec::new(),
                })),
                inbox: inbox.clone(),
                taskbar_created: 0,
                hicon: Cell::new(std::ptr::null_mut()),
                added: Cell::new(false),
                version4: Cell::new(false),
                reentry: Reentry::default(),
            };
            let (hwnd, state) = make_window(state).unwrap();
            // SAFETY: the window is this thread's; the state is freed once, after it is gone.
            unsafe {
                SendMessageW(hwnd, WM_CLOSE, 0, 0);
                assert_ne!(
                    IsWindow(hwnd),
                    0,
                    "a close does not destroy the tray's window"
                );
                SendMessageW(hwnd, QUIT, 0, 0);
                assert_eq!(IsWindow(hwnd), 0, "a quit does");
                assert_eq!(
                    Arc::strong_count(&inbox),
                    2,
                    "the state is not freed by the window"
                );
                drop(Box::from_raw(state));
            }
            assert_eq!(Arc::strong_count(&inbox), 1);
        })
        .join()
        .unwrap();
    }
}
