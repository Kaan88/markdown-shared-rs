//! An icon in the system's tray, with a tooltip and a menu: for a player or a control panel that
//! keeps running with its window closed.
//!
//! The model is plain: the application makes a [`Tray`] with its icon, gives it a tooltip and a
//! menu of [`menu::Item`]s (the same data its drawn menus take, with `u32` ids) and changes
//! them when they change (the track's name in the tooltip, Play turned into Pause). What the
//! person does arrives on the system's threads, is queued, and the `wake` the application gave
//! is called (send the window an event); the next frame takes the queue with [`Tray::events`]:
//! a click on the icon ([`Event::Clicked`], show or hide the window), a middle click, or an item
//! of the menu chosen ([`Event::Chosen`] with its id). There are no callbacks into the
//! application. The menu is the system's own, drawn by it, so it opens without a window.
//!
//! The backends are hand-written, with no crate of their own: on Windows `Shell_NotifyIconW`
//! with a hidden window of its own on a thread of its own (its message loop hears the icon and
//! shows the menu with `TrackPopupMenuEx`), which puts the icon back when Explorer restarts; on
//! Linux a StatusNotifierItem with its menu as `com.canonical.dbusmenu`, served by zbus on the
//! session bus, registered with the desktop's StatusNotifierWatcher (KDE Plasma, and GNOME with
//! the AppIndicator extension; a desktop without a watcher answers an error). On macOS an
//! `NSStatusItem` in the menu bar, through `objc2-app-kit`.
//!
//! macOS. The primary click on the icon is [`Event::Clicked`], as on the other systems, and
//! does not open the menu (which is what many of a Mac's menu bar icons do): the menu opens on
//! a secondary click (a right click, a two-finger tap) or a Control-click, and another button
//! is [`Event::MiddleClicked`]. A press without a pointer (VoiceOver) is a click. The tray is
//! made and changed on the main thread only, which is the thread winit's loop runs on there:
//! call [`Tray::new`] from the loop once it runs; off the main thread it and every change
//! answer an error and do nothing. `wake` is called on that thread too. Dropping the tray takes the icon away (from another thread,
//! when the main run loop next turns). The icon is drawn 18 points high, its shape kept (at
//! most 36 points wide), for screens of one and of two pixels a point. The icon of
//! [`Tray::new`] and [`Tray::set_icon`] keeps its colours. A Mac's menu bar icons are as a rule
//! one-colour template images, which the system draws dark on a light menu bar, light on a dark
//! one and highlighted while pressed: give one with [`Tray::set_template_icon`]. A menu item's
//! `hint` is its tooltip, and there are no access keys. macOS keeps the item's place under
//! [`Identity::id`], and may leave out an item for which the menu bar has no room, which
//! [`Tray::is_shown`] does not tell.
//!
//! Robustness. [`Tray::new`] waits for the shell to take the icon, without a limit (a hung
//! Explorer holds the caller); [`Tray::new_within`] waits at most a given time. When Explorer
//! restarts and the icon cannot be put back, [`Tray::is_shown`] turns false and `wake` is
//! called; the next change the application makes ([`Tray::set_tooltip`], [`Tray::set_icon`]),
//! or the next restart of Explorer, tries again. On Windows an icon can also be given as a
//! handle ([`Tray::from_hicon`], [`Tray::set_hicon`]), which the tray copies. A panic in `wake`
//! is caught where it is called: that one wake is lost, the event stays queued for the next
//! [`Tray::events`], and the tray keeps running (a panic unwinding into the system's callback
//! would abort the process). Under `panic = "abort"` nothing is caught, as everywhere.
//!
//! Linux and a busy desktop. Every call to the bus is made on a thread of the tray's own (one
//! per [`Tray`]), never on the caller's: the signals that tell the tray of a new icon, tooltip or
//! menu are handed to it and the setter returns at once, so a socket that backs up while the
//! desktop's shell is starved (a machine at full load with its swap full) cannot freeze the
//! application's window. [`Tray::new`] still waits for the watcher's answer (at most five
//! seconds) to answer an error as it always did; [`Tray::new_background`] does not wait at all:
//! it answers at once, the registration is made on the tray's thread, and its outcome comes as
//! [`Tray::presence`] turning from [`Presence::Unknown`] to [`Presence::Shown`] or
//! [`Presence::Hidden`], with a call of `wake`. Either way the thread then keeps the icon up: a
//! watcher that did not answer in time is asked again after a pause that grows (5 s, 10 s, ...,
//! a minute at most), one that is absent is asked again when it appears on the bus (the desktop's
//! shell starting after the application, or restarting), and any change the application makes
//! asks again too. Dropping the tray closes its connection at once, without waiting for the
//! socket, which takes the icon away even while the watcher still holds the registration. A
//! [`Tray::new`] that fails does not call `wake`.
//!
//! Status: on Windows the example (`cargo run -p mdshared-ui --example tray`) was run and the
//! icon looked for through the shell; clicks and the menu were not used by a person. The Linux
//! backend was run against a fake watcher on a private bus in the tests (a watcher that does not
//! answer, one that is absent and then appears); it is **unverified** against a real tray. The
//! macOS backend was compiled and run on CI's macOS 15 runner only (see
//! `docs/features/w10-macos-tray.md` for what that showed); it was **not seen by a person on a
//! real Mac**.
//!
//! Deliberately not here: submenus in the tray's menu (roadmap L1 is the drawn menus'); icons
//! beside the menu's items; balloon messages (notifications are [`crate::notify`]'s); an
//! animated icon; and the order among other programs' icons.

use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use mdshared_text::image::Image;
#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::HICON;

use crate::menu::{self, Item};

#[cfg(any(target_os = "macos", test))]
mod bar;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "linux")]
mod sni;
#[cfg(windows)]
pub(crate) mod win;

/// What the person did with the icon.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    /// A click on the icon (or Enter on it from the keyboard): show the window, or hide it.
    /// On macOS the primary button's click; the menu opens on the secondary one.
    Clicked,
    /// A middle click: a player plays or pauses.
    MiddleClicked,
    /// An item of the menu was chosen: its [`Item::id`].
    Chosen(u32),
}

/// How the program is named to the system.
#[derive(Clone, Copy, Debug)]
pub struct Identity<'a> {
    /// The name people read: "mdplay". The tooltip's first line on Linux, and the tooltip on
    /// Windows and macOS until one is set.
    pub name: &'a str,
    /// A name for the bus and the tray's settings, letters, digits, `-` and `_`: "mdplay". On
    /// macOS the name the item's place in the menu bar is saved under.
    pub id: &'a str,
}

/// Whether the system shows the icon, as far as the tray knows: [`Tray::presence`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Presence {
    /// Not known yet: a [`Tray::new_background`] whose registration has not been answered.
    Unknown,
    /// The system took the icon.
    Shown,
    /// The system does not show it: on Linux no watcher, a watcher that refused or did not
    /// answer in time, or no session bus; on Windows an icon lost when Explorer restarted.
    Hidden,
}

impl Presence {
    fn from_u8(v: u8) -> Presence {
        match v {
            1 => Presence::Shown,
            2 => Presence::Hidden,
            _ => Presence::Unknown,
        }
    }

    fn to_u8(self) -> u8 {
        match self {
            Presence::Unknown => 0,
            Presence::Shown => 1,
            Presence::Hidden => 2,
        }
    }
}

/// The queue the system's threads add to.
pub(crate) struct Inbox {
    events: Mutex<Vec<Event>>,
    /// The [`Presence`] as a number; shown from the start for a tray made by waiting (it
    /// exists only once its icon was taken), unknown for one made in the background.
    presence: AtomicU8,
    /// No [`Tray`] holds this inbox (the caller stopped waiting): `wake` is not called.
    muted: AtomicBool,
    #[cfg_attr(
        not(any(windows, target_os = "linux", target_os = "macos")),
        allow(dead_code)
    )]
    wake: Box<dyn Fn() + Send + Sync>,
}

impl Inbox {
    fn new(wake: Box<dyn Fn() + Send + Sync>) -> Arc<Inbox> {
        Inbox::with_presence(wake, Presence::Shown)
    }

    fn with_presence(wake: Box<dyn Fn() + Send + Sync>, presence: Presence) -> Arc<Inbox> {
        Arc::new(Inbox {
            events: Mutex::new(Vec::new()),
            presence: AtomicU8::new(presence.to_u8()),
            muted: AtomicBool::new(false),
            wake,
        })
    }

    #[cfg_attr(
        not(any(windows, target_os = "linux", target_os = "macos")),
        allow(dead_code)
    )]
    pub(crate) fn push(&self, event: Event) {
        self.events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(event);
        self.wake();
    }

    /// Records whether the icon is shown, and wakes the application when that changed.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn set_shown(&self, shown: bool) {
        self.set_presence(if shown {
            Presence::Shown
        } else {
            Presence::Hidden
        });
    }

    /// Records the presence, and wakes the application when that changed.
    #[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
    pub(crate) fn set_presence(&self, presence: Presence) {
        if self.presence.swap(presence.to_u8(), Ordering::SeqCst) != presence.to_u8() {
            self.wake();
        }
    }

    /// Stops calling `wake`, for a backend whose caller stopped waiting for it.
    #[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
    pub(crate) fn mute(&self) {
        self.muted.store(true, Ordering::SeqCst);
    }

    fn shown(&self) -> bool {
        self.presence() == Presence::Shown
    }

    fn presence(&self) -> Presence {
        Presence::from_u8(self.presence.load(Ordering::SeqCst))
    }

    /// Calls the application's `wake`. A panic in it stops here: it is called from the
    /// system's threads (on Windows inside a window's procedure, where unwinding aborts the
    /// process), so that wake is lost and what it announced stays queued.
    #[cfg_attr(
        not(any(windows, target_os = "linux", target_os = "macos")),
        allow(dead_code)
    )]
    fn wake(&self) {
        if self.muted.load(Ordering::SeqCst) {
            return;
        }
        _ = catch_unwind(AssertUnwindSafe(|| (self.wake)()));
    }

    fn take(&self) -> Vec<Event> {
        std::mem::take(&mut *self.events.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[cfg(windows)]
type Backend = win::Icon;
#[cfg(target_os = "linux")]
type Backend = sni::Item;
#[cfg(target_os = "macos")]
type Backend = mac::Icon;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
type Backend = ();

/// The program's icon in the tray. Dropping it takes the icon away.
pub struct Tray {
    inbox: Arc<Inbox>,
    backend: Backend,
}

impl Tray {
    /// Puts `icon` in the tray (any size: it is scaled to the tray's). `wake` is called from the
    /// system's threads when an event waits; it must be cheap and must not block.
    /// The error is the system's (no session bus, no tray on the desktop, the shell refusing
    /// the icon); on macOS an error off the main thread and `InvalidInput` for an icon with no
    /// pixels; `Unsupported` on a system with no backend.
    ///
    /// It returns once the shell took the icon, and waits for that without a limit: on
    /// Windows a hung Explorer holds the calling thread. [`Tray::new_within`] bounds the wait.
    /// On Linux it waits for the watcher's answer (at most five seconds); after that every
    /// change is handed to the tray's own thread and nothing waits for the bus.
    /// [`Tray::new_background`] does not wait at all.
    pub fn new(
        identity: &Identity,
        icon: &Image,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Tray> {
        Tray::start(wake, |inbox| open(identity, icon, inbox, None))
    }

    /// [`Tray::new`], waiting at most `timeout` for the shell to take the icon: past it, an
    /// error of kind `TimedOut`. The tray's own thread is then left to finish alone: if the
    /// shell takes the icon at last, the thread takes it away again and ends, and it never
    /// calls `wake` for the tray the application did not get. If the shell never answers,
    /// that thread and its hidden window stay blocked until the process ends, so a loop that
    /// retries during a hang leaves one of each per try; and if the process ends just after
    /// a late add, the icon may stay on the taskbar until the pointer passes over it (as for
    /// any program that ends without removing its icon). A zero timeout still takes an
    /// answer that is already there. On Linux the bus calls keep their own limit (five
    /// seconds each) and `timeout` adds none; on macOS nothing is waited for.
    pub fn new_within(
        identity: &Identity,
        icon: &Image,
        wake: impl Fn() + Send + Sync + 'static,
        timeout: Duration,
    ) -> io::Result<Tray> {
        Tray::start(wake, |inbox| open(identity, icon, inbox, Some(timeout)))
    }

    /// [`Tray::new`] without waiting for the system: the tray is made on its own thread and
    /// this answers at once. Whether the icon was taken comes later: [`Tray::presence`] is
    /// [`Presence::Unknown`] until the system answered, then [`Presence::Shown`] or
    /// [`Presence::Hidden`], and `wake` is called when it changes. A tray that is hidden is
    /// still a tray: its thread tries again (see the module's doc), and the setters keep
    /// working on what will be shown. The error here is only one that is known at once (a
    /// thread that could not start; `Unsupported` on a system with no backend), never the
    /// system's answer.
    ///
    /// This is the call for a program whose window must not freeze: on Linux a starved
    /// desktop shell can take seconds to answer. On Windows and macOS it is [`Tray::new`] for
    /// now (on Windows a hung Explorer holds the caller there, which [`Tray::new_within`]
    /// bounds), and the presence is known when it returns.
    pub fn new_background(
        identity: &Identity,
        icon: &Image,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Tray> {
        #[cfg(target_os = "linux")]
        {
            let inbox = Inbox::with_presence(Box::new(wake), Presence::Unknown);
            Ok(Tray {
                backend: sni::Item::open(identity, icon, inbox.clone(), sni::Bus::Session, false)?,
                inbox,
            })
        }
        #[cfg(not(target_os = "linux"))]
        {
            Tray::new(identity, icon, wake)
        }
    }

    /// [`Tray::new`] with the icon as a Windows icon handle instead of pixels. The tray copies
    /// the handle (`CopyIcon`) before it returns, so the caller keeps its own and may destroy
    /// it at any time; the copy is destroyed by the tray. `timeout` is as in
    /// [`Tray::new_within`], `None` waiting without a limit as [`Tray::new`] does. A null
    /// handle is `InvalidInput`; a handle that is not an icon is the system's error.
    #[cfg(windows)]
    pub fn from_hicon(
        identity: &Identity,
        icon: HICON,
        wake: impl Fn() + Send + Sync + 'static,
        timeout: Option<Duration>,
    ) -> io::Result<Tray> {
        let picture = win::Picture::Handle(win::OwnedIcon::copy(icon)?);
        Tray::start(wake, |inbox| {
            win::Icon::open(identity, picture, inbox, timeout)
        })
    }

    fn start(
        wake: impl Fn() + Send + Sync + 'static,
        open: impl FnOnce(Arc<Inbox>) -> io::Result<Backend>,
    ) -> io::Result<Tray> {
        let inbox = Inbox::new(Box::new(wake));
        Ok(Tray {
            backend: open(inbox.clone())?,
            inbox,
        })
    }

    /// Changes the icon. On Linux the tray is told on the tray's thread and this returns at
    /// once; an error there is not reported (the next change tells again).
    pub fn set_icon(&mut self, icon: &Image) -> io::Result<()> {
        set_icon(&mut self.backend, icon)
    }

    /// On macOS, changes the icon to a template image: only the alpha of each pixel is read, and
    /// the system draws that shape in the colour of the menu bar. On Windows and Linux this does
    /// nothing and answers `Ok`, so the icon of [`Tray::new`] or [`Tray::set_icon`] stays and
    /// an application calls it without a `cfg`.
    ///
    /// `sizes` is one glyph at one or more sizes, in any order: black (or any colour) on
    /// transparency, the shape in the alpha. The menu bar shows it 18 points high, so 18 by 18
    /// and 36 by 36 pixels are used as they are, on screens of one and of two pixels a point;
    /// one of 36 by 36 alone does for both. Leave a pixel or two of transparency around the
    /// shape at the smaller size. A later [`Tray::set_icon`] puts a coloured icon back.
    ///
    /// On macOS `InvalidInput` when no picture of `sizes` has pixels (or `sizes` is empty), and
    /// an error off the main thread; the icon then stays as it was. To start with a template
    /// icon, call this right after [`Tray::new`]: nothing is drawn in between.
    pub fn set_template_icon(&mut self, sizes: &[Image]) -> io::Result<()> {
        #[cfg(target_os = "macos")]
        {
            self.backend.set_template_icon(sizes)
        }
        #[cfg(not(target_os = "macos"))]
        {
            _ = sizes;
            Ok(())
        }
    }

    /// Changes the icon to a Windows icon handle, copied as in [`Tray::from_hicon`] (the
    /// caller keeps its own).
    #[cfg(windows)]
    pub fn set_hicon(&mut self, icon: HICON) -> io::Result<()> {
        self.backend
            .set_picture(win::Picture::Handle(win::OwnedIcon::copy(icon)?))
    }

    /// Whether the system shows the icon now. It turns false when Explorer restarted and
    /// took neither the icon anew nor a change to it (the application's `wake` is called when
    /// it turns, either way), and true again when a later try worked: the next tooltip or
    /// icon the application sets, or the next restart of Explorer. An application may then
    /// offer its window another way, or drop the tray and make a new one. On Linux it turns
    /// false when the watcher goes away or a registration fails, and true when a later one
    /// works (see the module's doc); false while a [`Tray::new_background`] waits for its first
    /// answer. Always true on macOS. [`Tray::presence`] tells "not known yet" apart.
    pub fn is_shown(&self) -> bool {
        self.inbox.shown()
    }

    /// Whether the system shows the icon, as far as the tray knows: the last answer it had.
    /// [`Presence::Unknown`] only while a [`Tray::new_background`] waits for its first answer;
    /// a tray made with [`Tray::new`] starts [`Presence::Shown`]. `wake` is called each time
    /// it changes. Reading it waits for nothing.
    pub fn presence(&self) -> Presence {
        self.inbox.presence()
    }

    /// Changes the tooltip: what the icon says when the pointer rests on it ("mdplay — Song").
    /// On Linux it returns at once, as [`Tray::set_icon`] does.
    pub fn set_tooltip(&mut self, text: &str) -> io::Result<()> {
        set_tooltip(&mut self.backend, text)
    }

    /// Changes the menu the icon opens (a right click). An empty menu opens nothing. The items'
    /// `label` (with `&` for the access key), `hint`, `enabled`, `checked`, `checkable` and
    /// `separator_before` are shown; their `icon` is not. On Linux it returns at once, as
    /// [`Tray::set_icon`] does.
    pub fn set_menu(&mut self, items: &[Item<u32>]) -> io::Result<()> {
        set_menu(&mut self.backend, items)
    }

    /// What the person did since the last call, oldest first.
    pub fn events(&self) -> Vec<Event> {
        self.inbox.take()
    }
}

#[cfg(windows)]
fn open(
    identity: &Identity,
    icon: &Image,
    inbox: Arc<Inbox>,
    timeout: Option<Duration>,
) -> io::Result<Backend> {
    win::Icon::open(identity, win::Picture::Pixels(icon.clone()), inbox, timeout)
}
#[cfg(target_os = "linux")]
fn open(
    identity: &Identity,
    icon: &Image,
    inbox: Arc<Inbox>,
    timeout: Option<Duration>,
) -> io::Result<Backend> {
    // The bus calls carry their own limit.
    _ = timeout;
    sni::Item::open(identity, icon, inbox, sni::Bus::Session, true)
}
#[cfg(target_os = "macos")]
fn open(
    identity: &Identity,
    icon: &Image,
    inbox: Arc<Inbox>,
    timeout: Option<Duration>,
) -> io::Result<Backend> {
    // Nothing to wait for: the item is made in this call.
    _ = timeout;
    mac::Icon::open(identity, icon, inbox)
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn open(
    identity: &Identity,
    icon: &Image,
    inbox: Arc<Inbox>,
    timeout: Option<Duration>,
) -> io::Result<Backend> {
    _ = (identity, icon, inbox, timeout);
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "no tray icon on this system yet",
    ))
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn set_icon(backend: &mut Backend, icon: &Image) -> io::Result<()> {
    backend.set_icon(icon)
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn set_icon(backend: &mut Backend, icon: &Image) -> io::Result<()> {
    _ = (backend, icon);
    Ok(())
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn set_tooltip(backend: &mut Backend, text: &str) -> io::Result<()> {
    backend.set_tooltip(text)
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn set_tooltip(backend: &mut Backend, text: &str) -> io::Result<()> {
    _ = (backend, text);
    Ok(())
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn set_menu(backend: &mut Backend, items: &[Item<u32>]) -> io::Result<()> {
    backend.set_menu(&entries(items))
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn set_menu(backend: &mut Backend, items: &[Item<u32>]) -> io::Result<()> {
    _ = (backend, items);
    Ok(())
}

/// A row of the system's menu: an item, or the line between two.
#[derive(Clone, PartialEq, Eq, Debug)]
#[cfg_attr(
    not(any(windows, target_os = "linux", target_os = "macos")),
    allow(dead_code)
)]
pub(crate) enum Entry {
    Separator,
    Item {
        /// The application's id, which comes back in [`Event::Chosen`].
        id: u32,
        /// The label as the menu shows it, without the access mark.
        text: String,
        /// The access key's position in `text`, in chars.
        access: Option<usize>,
        hint: String,
        enabled: bool,
        /// `None` for an item that is not a toggle.
        checked: Option<bool>,
    },
}

/// The menu as the systems take it: the items in order with a separator wherever one asks for
/// one before it (never first, never two in a row).
#[cfg_attr(
    not(any(windows, target_os = "linux", target_os = "macos")),
    allow(dead_code)
)]
pub(crate) fn entries(items: &[Item<u32>]) -> Vec<Entry> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if item.separator_before && !matches!(out.last(), None | Some(Entry::Separator)) {
            out.push(Entry::Separator);
        }
        let parsed = menu::parse_access(&item.label);
        let access = parsed.key.map(|k| parsed.text[..k.start].chars().count());
        out.push(Entry::Item {
            id: item.id,
            text: parsed.text,
            access,
            hint: item.hint.clone(),
            enabled: item.enabled,
            checked: (item.checkable || item.checked).then_some(item.checked),
        });
    }
    out
}

/// `text` with `mark` before the access key and the mark itself doubled elsewhere: Windows's
/// `&` and dbusmenu's `_`.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
pub(crate) fn marked(text: &str, access: Option<usize>, mark: char) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    for (i, c) in text.chars().enumerate() {
        if access == Some(i) {
            out.push(mark);
        }
        if c == mark {
            out.push(mark);
        }
        out.push(c);
    }
    out
}

/// The tooltip cut to `max` UTF-16 units (Windows keeps 127), at a char's edge.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn tooltip_units(text: &str, max: usize) -> Vec<u16> {
    let mut out = Vec::with_capacity(max.min(text.len()));
    for c in text.chars() {
        let mut buf = [0u16; 2];
        let units = c.encode_utf16(&mut buf);
        if out.len() + units.len() > max {
            break;
        }
        out.extend_from_slice(units);
    }
    out
}

#[cfg(test)]
#[path = "tray_tests.rs"]
mod tests;
