//! Place borrowed X11 children of the GTK host. The application owns its web engine and
//! may own its own X window or use the container below. Deliberately outside this backend
//! are GTK widget layout, browser policy, XEmbed, and native Wayland subsurfaces.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::ffi::{c_ulong, c_void};
use std::os::fd::{AsRawFd, RawFd};
use std::ptr::NonNull;
use std::rc::{Rc, Weak};
use std::time::SystemTime;

use gtk::prelude::*;
use mdshared_text::image::Image;
use winit::raw_window_handle::{
    HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
    WindowHandle, XlibWindowHandle,
};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ConfigureWindowAux, ConnectionExt, CreateWindowAux,
    EventMask, InputFocus, MapState, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::xcb_ffi::XCBConnection;
use x11rb::{COPY_DEPTH_FROM_PARENT, CURRENT_TIME};

use super::Piece;
use crate::child_window::{Capabilities, CaptureSource, DeviceBounds, Error, Placement, SetBounds};

mod keyboard;

pub(super) const CAPABILITIES: Capabilities = Capabilities {
    embedding: true,
    parking: true,
    synchronous_capture: false,
    reveal: false,
    move_cover: false,
};

unsafe extern "C" {
    fn gdk_x11_display_get_xdisplay(display: *mut gtk::gdk::ffi::GdkDisplay) -> *mut c_void;
    fn gdk_x11_window_get_xid(window: *mut gtk::gdk::ffi::GdkWindow) -> c_ulong;
    fn gdk_x11_window_foreign_new_for_display(
        display: *mut gtk::gdk::ffi::GdkDisplay,
        window: c_ulong,
    ) -> *mut gtk::gdk::ffi::GdkWindow;
}

pub(crate) struct Server {
    key_filter: OnceCell<keyboard::Filter>,
    // The raw key filter must leave input to a tracking popup, even when X11
    // delivers the grabbed key to a registered GTK descendant under the pointer.
    pub(crate) popup_menu: gtk::glib::WeakRef<gtk::Menu>,
    connection: RustConnection,
    gdk: gtk::gdk::Display,
    parent: Window,
    watched: RefCell<HashMap<Window, Weak<Cell<bool>>>>,
    wake_focus: Box<dyn Fn()>,
}

impl Server {
    pub(crate) fn new(
        window: &(impl HasWindowHandle + HasDisplayHandle),
        wake_focus: impl Fn() + 'static,
    ) -> Result<Rc<Self>, Error> {
        let parent = xid(window
            .window_handle()
            .map_err(|_| Error::Unsupported)?
            .as_raw())
        .ok_or(Error::Unsupported)?;
        if !gtk::is_initialized_main_thread() {
            return Err(Error::Unsupported);
        }
        let gdk = gtk::gdk::Display::default()
            .filter(|d| d.type_().name() == "GdkX11Display")
            .ok_or(Error::Unsupported)?;
        let bridge = x11_dl::xlib_xcb::Xlib_xcb::open().map_err(|_| Error::Unsupported)?;
        let xcb = |display: NonNull<c_void>| {
            // SAFETY: Each caller supplies a live Xlib Display borrowed for this check.
            NonNull::new(unsafe { (bridge.XGetXCBConnection)(display.as_ptr().cast()) })
                .map(NonNull::cast)
        };
        let winit = window.display_handle().map_err(|_| Error::Unsupported)?;
        let host = match winit.as_raw() {
            RawDisplayHandle::Xlib(d) => d.display.and_then(xcb),
            RawDisplayHandle::Xcb(d) => d.connection,
            _ => None,
        }
        .ok_or(Error::Unsupported)?;
        // SAFETY: The GDK object is a live GdkX11Display and stays borrowed throughout.
        let gdk_xlib = NonNull::new(unsafe { gdk_x11_display_get_xdisplay(gdk.as_ptr()) })
            .ok_or(Error::Unsupported)?;
        let gtk = xcb(gdk_xlib).ok_or(Error::Unsupported)?;
        // SAFETY: The winit and GDK handles remain live. These wrappers borrow their
        // connections for checked requests only; they never consume either event queue.
        let (host, gtk) = unsafe {
            (
                XCBConnection::from_raw_xcb_connection(host.as_ptr(), false),
                XCBConnection::from_raw_xcb_connection(gtk.as_ptr(), false),
            )
        };
        let (host, gtk) = (
            host.map_err(|_| Error::Unsupported)?,
            gtk.map_err(|_| Error::Unsupported)?,
        );
        let (connection, screen) =
            x11rb::connect(Some(gdk.name().as_str())).map_err(|_| Error::Unsupported)?;
        let root = connection.setup().roots[screen].root;
        if !same_server(&connection, root, [&host, &gtk]) || tree(&connection, parent).is_none() {
            return Err(Error::Unsupported);
        }
        let server = Rc::new(Self {
            key_filter: OnceCell::new(),
            popup_menu: Default::default(),
            connection,
            gdk,
            parent,
            watched: RefCell::new(HashMap::new()),
            wake_focus: Box::new(wake_focus),
        });
        server
            .key_filter
            .get_or_init(|| keyboard::Filter::new(&server, gdk_xlib.cast()));
        Ok(server)
    }

    pub(crate) fn gdk_parent(&self) -> Option<gtk::gdk::Window> {
        // SAFETY: Server::new checked the host XID and this GdkX11Display are on
        // the same server. GDK gives us an owned wrapper, or null on failure.
        let parent: Option<gtk::gdk::Window> = unsafe {
            gtk::glib::translate::from_glib_full(gdk_x11_window_foreign_new_for_display(
                self.gdk.as_ptr(),
                self.parent.into(),
            ))
        };
        let parent = parent?;
        // GDK caches foreign wrappers by XID. Keep its geometry and lifetime in
        // sync when winit resizes or destroys the native window between menus.
        parent.set_events(parent.events() | gtk::gdk::EventMask::STRUCTURE_MASK);
        Some(parent)
    }

    pub(crate) fn fd(&self) -> RawFd {
        self.connection.stream().as_raw_fd()
    }

    /// Read both the socket and events already queued by a reply or checked request.
    /// True asks the host to reconcile focus or remove stale registrations before it sleeps.
    pub(crate) fn drain(&self) -> bool {
        let mut changed = false;
        loop {
            let event = match self.connection.poll_for_event() {
                Ok(Some(event)) => event,
                Ok(None) => break,
                Err(_) => {
                    for live in self.watched.borrow().values().filter_map(Weak::upgrade) {
                        changed |= live.replace(false);
                    }
                    break;
                }
            };
            let window = match event {
                Event::FocusIn(_) | Event::FocusOut(_) => {
                    changed = true;
                    continue;
                }
                Event::DestroyNotify(event) => event.window,
                Event::ReparentNotify(event) if event.parent != self.parent => event.window,
                _ => continue,
            };
            if let Some(live) = self.watched.borrow().get(&window).and_then(Weak::upgrade) {
                changed |= live.replace(false);
            }
        }
        changed
    }

    // GTK may call the container or key filter while GLib waits for the host's fd.
    // Requests from those callbacks can consume the socket readiness themselves.
    fn wake_after_gtk_requests(&self, focus_changed: bool) {
        if self.drain() || focus_changed {
            (self.wake_focus)();
        }
    }

    pub(crate) fn container(self: &Rc<Self>) -> Result<X11ChildContainer, Error> {
        let window = self
            .connection
            .generate_id()
            .map_err(|_| Error::InvalidWindow)?;
        self.connection
            .create_window(
                COPY_DEPTH_FROM_PARENT,
                window,
                self.parent,
                0,
                0,
                1,
                1,
                0,
                WindowClass::INPUT_OUTPUT,
                0,
                &CreateWindowAux::new(),
            )
            .map_err(|_| Error::InvalidWindow)?
            .check()
            .map_err(|_| Error::InvalidWindow)?;
        Ok(X11ChildContainer {
            server: self.clone(),
            window,
        })
    }

    /// The actual host window or its direct branch containing keyboard focus.
    pub(crate) fn focused_branch(&self) -> Option<Window> {
        self.branch_under(self.parent, self.focused_window()?)
    }

    fn focused_window(&self) -> Option<Window> {
        Some(self.connection.get_input_focus().ok()?.reply().ok()?.focus)
    }

    /// Keyboard focus for a host with no registered children. With the X11
    /// PointerRoot policy (common without a window manager) the keyboard follows
    /// the pointer. Walk the visible window tree so an overlapping window counts.
    pub(crate) fn host_has_focus(&self) -> Option<bool> {
        let focus = self.focused_window()?;
        if focus != u32::from(InputFocus::POINTER_ROOT) {
            return Some(self.branch_under(self.parent, focus).is_some());
        }
        let mut at = tree(&self.connection, self.parent)?.root;
        for _ in 0..256 {
            if at == self.parent {
                return Some(true);
            }
            let next = self.connection.query_pointer(at).ok()?.reply().ok()?.child;
            if next == 0 {
                return Some(false);
            }
            at = next;
        }
        None
    }

    fn branch_under(&self, root: Window, mut window: Window) -> Option<Window> {
        // A live X tree has no cycles, but another client can reparent between replies.
        for _ in 0..256 {
            if window == root {
                return Some(root);
            }
            if window <= 1 {
                return None;
            }
            let next = tree(&self.connection, window)?.parent;
            if next == root {
                return Some(window);
            }
            window = next;
        }
        None
    }

    fn focus(&self, window: Window, timestamp: u32) -> bool {
        self.connection
            .set_input_focus(InputFocus::PARENT, window, timestamp)
            .is_ok_and(|cookie| cookie.check().is_ok())
    }

    fn restore_parent_focus(&self, branch: Window) -> bool {
        let restored =
            self.focused_branch() == Some(branch) && self.focus(self.parent, CURRENT_TIME);
        self.wake_after_gtk_requests(restored);
        restored
    }
}

// Display names can alias or be reused. A temporary X window and its marker must be
// readable on all three actual connections before an XID is shared with GDK.
fn same_server(connection: &RustConnection, root: Window, others: [&XCBConnection; 2]) -> bool {
    let Ok(probe) = connection.generate_id() else {
        return false;
    };
    let Ok(cookie) = connection.create_window(
        COPY_DEPTH_FROM_PARENT,
        probe,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        0,
        &CreateWindowAux::new(),
    ) else {
        return false;
    };
    if cookie.check().is_err() {
        return false;
    }
    let marker = format!(
        "mdshared-ui:{}:{probe}:{:?}",
        std::process::id(),
        SystemTime::now()
    );
    let matches = connection
        .change_property8(
            x11rb::protocol::xproto::PropMode::REPLACE,
            probe,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            marker.as_bytes(),
        )
        .is_ok_and(|cookie| cookie.check().is_ok())
        && others.into_iter().all(|other| {
            other
                .get_property(false, probe, AtomEnum::WM_NAME, AtomEnum::STRING, 0, 64)
                .ok()
                .and_then(|cookie| cookie.reply().ok())
                .is_some_and(|reply| reply.value == marker.as_bytes())
        });
    let _ = connection
        .destroy_window(probe)
        .map(|cookie| cookie.check());
    matches
}

fn xid(raw: RawWindowHandle) -> Option<Window> {
    match raw {
        RawWindowHandle::Xlib(handle) => Window::try_from(handle.window).ok().filter(|&x| x != 0),
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        _ => None,
    }
}

fn tree(
    connection: &RustConnection,
    window: Window,
) -> Option<x11rb::protocol::xproto::QueryTreeReply> {
    connection.query_tree(window).ok()?.reply().ok()
}

/// An application-owned, initially hidden X11 window directly inside the host. Its
/// borrowed Xlib handle can be passed to wry's `build_as_child` on the GTK thread.
/// Drop the engine and unregister the container before dropping this owner.
pub struct X11ChildContainer {
    server: Rc<Server>,
    window: Window,
}

impl X11ChildContainer {
    /// Gives X keyboard focus to a GDK window inside this container, for example the
    /// window of wry's private GTK toplevel. Call from a GTK button press with its
    /// event timestamp. Returns false if the target is outside the container, cannot
    /// be focused, or belongs to another display, or if the host lacks native focus.
    pub fn focus_gtk_window(&self, window: &gtk::gdk::Window, timestamp: u32) -> bool {
        if window.display() != self.server.gdk || window.is_destroyed() {
            return false;
        }
        // SAFETY: The live window is borrowed from the verified GdkX11Display.
        let raw = unsafe { gdk_x11_window_get_xid(window.as_ptr()) };
        let Ok(target) = Window::try_from(raw) else {
            return false;
        };
        let focused = self.server.focused_branch().is_some()
            && tree(&self.server.connection, self.window)
                .is_some_and(|t| t.parent == self.server.parent)
            && self.server.branch_under(self.window, target).is_some()
            && self.server.focus(target, timestamp)
            && self.server.focused_window() == Some(target);
        self.server.wake_after_gtk_requests(focused);
        focused
    }
}

impl HasWindowHandle for X11ChildContainer {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let raw = XlibWindowHandle::new(self.window.into()).into();
        // SAFETY: This owner keeps the X11 connection and its window alive. As with
        // winit's handle, callers must not destroy the window or its parent behind it.
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

impl Drop for X11ChildContainer {
    fn drop(&mut self) {
        self.server.restore_parent_focus(self.window);
        let _ = self
            .server
            .connection
            .destroy_window(self.window)
            .map(|cookie| cookie.check());
        self.server.wake_after_gtk_requests(false);
    }
}

pub(crate) struct NativeChild {
    server: Option<Rc<Server>>,
    window: Window,
    live: Rc<Cell<bool>>,
}

#[cfg(test)]
impl std::fmt::Debug for NativeChild {
    fn fmt(&self, fmt: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        fmt.debug_struct("NativeChild")
            .field("window", &self.window)
            .field("live", &self.live.get())
            .finish_non_exhaustive()
    }
}

impl PartialEq for NativeChild {
    fn eq(&self, other: &Self) -> bool {
        self.window == other.window
    }
}

impl NativeChild {
    #[cfg(test)]
    pub(crate) fn fake(id: isize) -> Self {
        Self {
            server: None,
            window: id as Window,
            live: Rc::new(Cell::new(true)),
        }
    }

    pub(crate) fn from_handle(server: &Rc<Server>, raw: RawWindowHandle) -> Result<Self, Error> {
        if !matches!(raw, RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)) {
            return Err(Error::Unsupported);
        }
        server.drain();
        let window = xid(raw).ok_or(Error::InvalidWindow)?;
        if server
            .watched
            .borrow()
            .get(&window)
            .and_then(Weak::upgrade)
            .is_some_and(|live| live.get())
        {
            return Err(Error::AlreadyRegistered);
        }
        let c = &server.connection;
        let attributes = c
            .get_window_attributes(window)
            .ok()
            .and_then(|cookie| cookie.reply().ok());
        if !attributes.is_some_and(|a| a.class == WindowClass::INPUT_OUTPUT)
            || !tree(c, window).is_some_and(|t| t.parent == server.parent)
        {
            return Err(Error::InvalidWindow);
        }
        c.change_window_attributes(
            window,
            &ChangeWindowAttributesAux::new()
                .event_mask(EventMask::FOCUS_CHANGE | EventMask::STRUCTURE_NOTIFY),
        )
        .map_err(|_| Error::InvalidWindow)?
        .check()
        .map_err(|_| Error::InvalidWindow)?;
        let live = Rc::new(Cell::new(true));
        server
            .watched
            .borrow_mut()
            .insert(window, Rc::downgrade(&live));
        let child = Self {
            server: Some(server.clone()),
            window,
            live,
        };
        child
            .is_attached()
            .then_some(child)
            .ok_or(Error::InvalidWindow)
    }

    pub(crate) fn new(
        _: &impl HasWindowHandle,
        _: RawWindowHandle,
        _: bool,
    ) -> Result<Self, Error> {
        Err(Error::Unsupported)
    }

    pub(crate) fn is_attached(&self) -> bool {
        if let Some(server) = &self.server {
            server.drain();
            if self.live.get()
                && !tree(&server.connection, self.window).is_some_and(|t| t.parent == server.parent)
            {
                self.live.set(false);
            }
            server.drain();
        }
        self.live.get()
    }

    pub(crate) fn is_live(&self) -> bool {
        self.live.get()
    }

    pub(crate) fn contains_branch(&self, branch: Window) -> bool {
        self.window == branch && self.live.get()
    }

    pub(crate) fn apply(
        &self,
        placement: Placement,
        was_visible: bool,
        adapter: Option<&dyn SetBounds>,
        _: bool,
    ) -> bool {
        let Some(server) = self.server.as_ref().filter(|_| self.is_attached()) else {
            return false;
        };
        let c = &server.connection;
        let place = |bounds, parked| {
            let Some(geometry) = geometry(bounds) else {
                return false;
            };
            if parked {
                self.focus_parent();
            }
            c.configure_window(self.window, &geometry)
                .is_ok_and(|cookie| cookie.check().is_ok())
                && adapter.is_none_or(|adapter| {
                    adapter.set_device_bounds(DeviceBounds {
                        x: 0,
                        y: 0,
                        ..bounds
                    })
                })
                && self.is_attached()
                && (was_visible
                    || c.map_window(self.window)
                        .is_ok_and(|cookie| cookie.check().is_ok()))
        };
        let placed = match placement {
            Placement::Hidden => false,
            Placement::Parked(bounds) => place(bounds, true),
            Placement::Shown(bounds) => place(bounds, false),
        };
        if !placed && self.is_attached() {
            self.focus_parent();
            let hidden = c
                .unmap_window(self.window)
                .is_ok_and(|cookie| cookie.check().is_ok());
            if let Some(adapter) = adapter {
                adapter.set_visible(false);
            }
            return hidden && placement == Placement::Hidden;
        }
        if placed
            && !was_visible
            && let Some(adapter) = adapter
        {
            adapter.set_visible(true);
        }
        placed
    }

    pub(crate) fn focus_parent(&self) -> bool {
        let Some(server) = self.server.as_ref().filter(|_| self.is_attached()) else {
            return false;
        };
        server.restore_parent_focus(self.window)
    }

    pub(crate) fn has_focus(&self) -> bool {
        self.server
            .as_ref()
            .is_some_and(|s| self.is_attached() && s.focused_branch() == Some(self.window))
    }

    pub(crate) fn is_visible(&self) -> bool {
        self.server
            .as_ref()
            .filter(|_| self.is_attached())
            .is_some_and(|s| {
                s.connection
                    .get_window_attributes(self.window)
                    .ok()
                    .and_then(|cookie| cookie.reply().ok())
                    .is_some_and(|a| a.map_state == MapState::VIEWABLE)
            })
    }

    pub(crate) fn capture(&self, _: DeviceBounds, _: CaptureSource) -> Result<Image, Error> {
        Err(Error::Unsupported)
    }

    pub(crate) fn reveal(&self, _: &[&Self], _: &[Piece]) -> Option<bool> {
        None
    }
}

impl Drop for NativeChild {
    fn drop(&mut self) {
        let Some(server) = &self.server else { return };
        if self.live.get() {
            server.restore_parent_focus(self.window);
        }
        server.watched.borrow_mut().remove(&self.window);
        let _ = server
            .connection
            .change_window_attributes(
                self.window,
                &ChangeWindowAttributesAux::new().event_mask(EventMask::NO_EVENT),
            )
            .map(|cookie| cookie.check());
    }
}

fn geometry(bounds: DeviceBounds) -> Option<ConfigureWindowAux> {
    let x = i16::try_from(bounds.x).ok()?;
    let y = i16::try_from(bounds.y).ok()?;
    let width = u16::try_from(bounds.width).ok()?;
    let height = u16::try_from(bounds.height).ok()?;
    (width != 0 && height != 0).then(|| {
        ConfigureWindowAux::new()
            .x(i32::from(x))
            .y(i32::from(y))
            .width(u32::from(width))
            .height(u32::from(height))
            .border_width(0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x_protocol_rejects_zero_size_and_does_not_truncate_coordinates_or_sizes() {
        let valid = DeviceBounds {
            x: -32768,
            y: 32767,
            width: 65535,
            height: 1,
        };
        let request = geometry(valid).unwrap();
        assert_eq!(
            (request.x, request.y, request.width, request.height),
            (Some(-32768), Some(32767), Some(65535), Some(1))
        );
        for invalid in [
            DeviceBounds { x: -32769, ..valid },
            DeviceBounds { y: 32768, ..valid },
            DeviceBounds {
                width: 65536,
                ..valid
            },
            DeviceBounds { height: 0, ..valid },
            DeviceBounds { width: -1, ..valid },
        ] {
            assert!(geometry(invalid).is_none());
        }
    }
}
