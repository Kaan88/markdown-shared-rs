//! Place borrowed X11 children of the GTK host. The application owns its web engine and
//! may own its own X window or use the container below. Deliberately outside this backend
//! are GTK widget layout, browser policy, XEmbed, and native Wayland subsurfaces.
//!
//! Placements are in the host's content coordinates. Under the client-drawn shadow the content
//! lies a margin in from the window's surface ([`SurfaceFrame`]): a shown child is moved by it
//! and cut with an X Shape region to the content's rounded rectangle ([`child_clip`]).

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
use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ClipOrdering, ConfigureWindowAux, ConnectionExt,
    CreateWindowAux, EventMask, InputFocus, MapState, Rectangle, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::xcb_ffi::XCBConnection;
use x11rb::{COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, CURRENT_TIME};

use super::Piece;
use crate::child_window::{Capabilities, CaptureSource, DeviceBounds, Error, Placement, SetBounds};

mod errors;
mod keyboard;

pub(crate) use errors::keep_gtk_errors_from_winit;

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

/// Where the host's content lies in its window's surface, device px: the shadow's margin `m` on
/// every side (0 without a client-drawn shadow), the content's size, and the radius its corners
/// are cut to (0: square). The host sets it before each frame's plan
/// (`Children::set_surface`). The default, all zero, is a window whose content is its surface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SurfaceFrame {
    pub(crate) m: u32,
    pub(crate) content: (u32, u32),
    pub(crate) radius: u32,
}

pub(crate) struct Server {
    key_filter: OnceCell<keyboard::Filter>,
    // The raw key filter must leave input to a tracking popup, even when X11
    // delivers the grabbed key to a registered GTK descendant under the pointer.
    pub(crate) popup_menu: gtk::glib::WeakRef<gtk::Menu>,
    connection: RustConnection,
    /// The screen of `connection` the host's window is on, for the root visual.
    screen: usize,
    gdk: gtk::gdk::Display,
    parent: Window,
    watched: RefCell<HashMap<Window, Weak<Cell<bool>>>>,
    wake_focus: Box<dyn Fn()>,
    /// Where the content lies in the parent's surface, as of the last frame.
    surface: Cell<SurfaceFrame>,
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
            screen,
            gdk,
            parent,
            watched: RefCell::new(HashMap::new()),
            wake_focus: Box::new(wake_focus),
            surface: Cell::new(SurfaceFrame::default()),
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

    /// Records where the content lies in the parent's surface. True when it changed: the
    /// children must then be placed again.
    pub(crate) fn set_surface(&self, frame: SurfaceFrame) -> bool {
        self.surface.replace(frame) != frame
    }

    /// Where the content lies in the parent's surface, as of the last frame.
    pub(crate) fn surface(&self) -> SurfaceFrame {
        self.surface.get()
    }

    /// A new, hidden container directly inside the host's window. Under a 32-bit (ARGB)
    /// parent, which the client-drawn shadow gives the window, the container takes the
    /// screen's own visual and depth instead of the parent's, with the default colormap and an
    /// opaque white background: a web view inside it then draws opaque pixels, not ones a
    /// compositor would blend with what is behind the window.
    pub(crate) fn container(self: &Rc<Self>) -> Result<X11ChildContainer, Error> {
        let window = self
            .connection
            .generate_id()
            .map_err(|_| Error::InvalidWindow)?;
        let depth = self
            .connection
            .get_geometry(self.parent)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .map_or(0, |g| g.depth);
        let screen = &self.connection.setup().roots[self.screen];
        let (depth, visual, aux) = container_visual(
            depth,
            screen.root_depth,
            screen.root_visual,
            screen.default_colormap,
            screen.white_pixel,
        );
        self.connection
            .create_window(
                depth,
                window,
                self.parent,
                0,
                0,
                1,
                1,
                0,
                WindowClass::INPUT_OUTPUT,
                visual,
                &aux,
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
        // The placement is in the content's coordinates; the window is the surface's child.
        let frame = server.surface();
        let place = |bounds, parked| {
            let Some(geometry) = geometry(surface_bounds(bounds, parked, frame.m)) else {
                return false;
            };
            if parked {
                self.focus_parent();
            }
            if !c
                .configure_window(self.window, &geometry)
                .is_ok_and(|cookie| cookie.check().is_ok())
            {
                return false;
            }
            self.clip(c, bounds, parked, frame);
            adapter.is_none_or(|adapter| {
                adapter.set_device_bounds(DeviceBounds {
                    x: 0,
                    y: 0,
                    ..bounds
                })
            }) && self.is_attached()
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

    /// Cuts the child placed at `bounds` (content device px) to the content's rounded rectangle
    /// with an X Shape bounding region ([`child_clip`]), or takes the cut away when it is not
    /// needed. A window whose content is its surface and square ([`SurfaceFrame`] with no
    /// margin and no radius) is left exactly as before: unshaped, clipped by its parent alone.
    /// A parked child is unshaped. A server without the Shape extension leaves it unshaped too.
    /// Any bounding shape of the window's own is replaced while it is managed, and removed when
    /// it is dropped.
    fn clip(&self, c: &RustConnection, bounds: DeviceBounds, parked: bool, frame: SurfaceFrame) {
        if frame.m == 0 && frame.radius == 0 {
            return;
        }
        let rects = (!parked)
            .then(|| child_clip(bounds, frame.content, frame.radius))
            .flatten();
        let rects = rects.map(|rects| {
            rects
                .into_iter()
                .map(|b| Rectangle {
                    x: b.x,
                    y: b.y,
                    width: b.width,
                    height: b.height,
                })
                .collect::<Vec<_>>()
        });
        let _ = match rects {
            Some(rects) => c
                .shape_rectangles(
                    SO::SET,
                    SK::BOUNDING,
                    ClipOrdering::YX_BANDED,
                    self.window,
                    0,
                    0,
                    &rects,
                )
                .map(|cookie| cookie.check()),
            None => c
                .shape_mask(SO::SET, SK::BOUNDING, self.window, 0, 0, x11rb::NONE)
                .map(|cookie| cookie.check()),
        };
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
        // A registered window outlives its registration: take away the cut `clip` gave it, so
        // the application gets back an unshaped window in surface coordinates.
        let frame = server.surface();
        if frame.m != 0 || frame.radius != 0 {
            let _ = server
                .connection
                .shape_mask(SO::SET, SK::BOUNDING, self.window, 0, 0, x11rb::NONE)
                .map(|cookie| cookie.check());
        }
        let _ = server
            .connection
            .change_window_attributes(
                self.window,
                &ChangeWindowAttributesAux::new().event_mask(EventMask::NO_EVENT),
            )
            .map(|cookie| cookie.check());
    }
}

/// The depth, the visual and the attributes of a new container under a parent of
/// `parent_depth` bits. Under a 32-bit (ARGB) parent on a screen whose own depth is not 32: the
/// screen's `root_depth` and `root_visual`, the screen's default `colormap`, a border pixel of 0
/// and the opaque `background` (X refuses a window whose visual differs from its parent's
/// without a colormap and a border pixel of its own). Otherwise the parent's depth and visual,
/// with no attributes, as before.
fn container_visual(
    parent_depth: u8,
    root_depth: u8,
    root_visual: u32,
    colormap: u32,
    background: u32,
) -> (u8, u32, CreateWindowAux) {
    if parent_depth == 32 && root_depth != 32 {
        let aux = CreateWindowAux::new()
            .background_pixel(background)
            .border_pixel(0)
            .colormap(colormap);
        (root_depth, root_visual, aux)
    } else {
        (
            COPY_DEPTH_FROM_PARENT,
            COPY_FROM_PARENT,
            CreateWindowAux::new(),
        )
    }
}

/// A placement's bounds (content device px) as the child window's geometry in its parent, the
/// window's surface: a shown child moved `m` px right and down, past the shadow's margin; a
/// parked one left at its own place (`(-w, -h)`), which lies off the surface already.
fn surface_bounds(bounds: DeviceBounds, parked: bool, m: u32) -> DeviceBounds {
    if parked {
        return bounds;
    }
    let m = i32::try_from(m).unwrap_or(i32::MAX);
    DeviceBounds {
        x: bounds.x.saturating_add(m),
        y: bounds.y.saturating_add(m),
        ..bounds
    }
}

/// One rectangle of a child's shape, in the child's own device px: an X `Rectangle` that can be
/// compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Band {
    x: i16,
    y: i16,
    width: u16,
    height: u16,
}

/// The part of a child at `bounds` (content device px) that lies inside the content, a
/// `content.0` x `content.1` rectangle whose corners are rounded by `radius` device px (the
/// pixels the shadow's corner mask covers by half or more, [`crate::corners::mask`]), as
/// rectangles in the child's own coordinates, in YX-banded order (rows top to bottom, one
/// rectangle a band) for an X Shape region. `None` when the child lies wholly inside, so it
/// needs no cut; an empty list when nothing of it does. A child of zero or negative size, or a
/// child too large for the X protocol's 16-bit sizes, gives `None`: X refuses its geometry
/// first. The radius is at most half the content's shorter side.
fn child_clip(bounds: DeviceBounds, content: (u32, u32), radius: u32) -> Option<Vec<Band>> {
    if bounds.width <= 0 || bounds.height <= 0 {
        return None;
    }
    let (x0, y0) = (i64::from(bounds.x), i64::from(bounds.y));
    let (x1, y1) = (x0 + i64::from(bounds.width), y0 + i64::from(bounds.height));
    let (cw, ch) = (i64::from(content.0), i64::from(content.1));
    let r = i64::from(radius).min(cw / 2).min(ch / 2);
    let mask = crate::corners::mask(r as u32);
    // How many pixels a row `v` of a corner square (0 at the content's edge) leaves out.
    let cut = |v: i64| {
        (0..r)
            .take_while(|&u| mask[(v * r + u) as usize] < 128)
            .count() as i64
    };
    // The content's span on row `y`: the corner squares' rows are shortened on both sides.
    let span = |y: i64| {
        let v = if y < r {
            y
        } else if y >= ch - r {
            ch - 1 - y
        } else {
            return (0, cw);
        };
        let c = cut(v);
        (c, cw - c)
    };
    let inside_rows = x0 >= 0 && y0 >= 0 && x1 <= cw && y1 <= ch;
    // Wholly inside, and clear of the corner squares' cut pixels.
    if inside_rows && (y0..y1).all(|y| span(y).0 <= x0 && x1 <= span(y).1) {
        return None;
    }
    let mut rects: Vec<Band> = Vec::new();
    let mut last: Option<(i64, i64)> = None;
    for y in y0.max(0)..y1.min(ch) {
        let (a, b) = span(y);
        let (a, b) = (a.max(x0), b.min(x1));
        if a >= b {
            last = None;
            continue;
        }
        if last == Some((a, b))
            && let Some(band) = rects.last_mut()
        {
            band.height = band.height.checked_add(1)?;
            continue;
        }
        last = Some((a, b));
        rects.push(Band {
            x: i16::try_from(a - x0).ok()?,
            y: i16::try_from(y - y0).ok()?,
            width: u16::try_from(b - a).ok()?,
            height: 1,
        });
    }
    Some(rects)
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

    fn at(x: i32, y: i32, width: i32, height: i32) -> DeviceBounds {
        DeviceBounds {
            x,
            y,
            width,
            height,
        }
    }

    /// Whether content pixel `(x, y)` is in the rounded content, the plain way: inside the
    /// rectangle, and in a corner square only where the corner mask covers it by half or more.
    fn in_content(x: i64, y: i64, (cw, ch): (u32, u32), r: u32) -> bool {
        let (cw, ch) = (i64::from(cw), i64::from(ch));
        if x < 0 || y < 0 || x >= cw || y >= ch {
            return false;
        }
        let r = i64::from(r).min(cw / 2).min(ch / 2);
        let u = if x < r { x } else { (cw - 1 - x).min(r) };
        let v = if y < r { y } else { (ch - 1 - y).min(r) };
        if u >= r || v >= r {
            return true;
        }
        crate::corners::mask(r as u32)[(v * r + u) as usize] >= 128
    }

    /// The shape's pixels as a set, from its rectangles, checking the YX-banded order.
    fn covered(rects: &[Band], b: DeviceBounds) -> Vec<bool> {
        let mut set = vec![false; (b.width * b.height) as usize];
        let mut below = 0;
        for r in rects {
            assert!(i32::from(r.y) >= below, "bands go down and do not overlap");
            below = i32::from(r.y) + i32::from(r.height);
            assert!(r.width > 0 && r.height > 0);
            for y in r.y..r.y + r.height as i16 {
                for x in r.x..r.x + r.width as i16 {
                    let i = (i32::from(y) * b.width + i32::from(x)) as usize;
                    assert!(!set[i], "no pixel twice");
                    set[i] = true;
                }
            }
        }
        set
    }

    fn check_against_the_plain_way(b: DeviceBounds, content: (u32, u32), r: u32) {
        let got = child_clip(b, content, r);
        let want: Vec<bool> = (0..b.height)
            .flat_map(|y| {
                (0..b.width)
                    .map(move |x| in_content(i64::from(b.x + x), i64::from(b.y + y), content, r))
            })
            .collect();
        match got {
            None => assert!(want.iter().all(|&p| p), "{b:?} {content:?} {r}: not cut"),
            Some(rects) => {
                assert!(
                    want.iter().any(|&p| !p),
                    "{b:?} {content:?} {r}: cut for nothing"
                );
                assert_eq!(covered(&rects, b), want, "{b:?} {content:?} {r}");
            }
        }
    }

    #[test]
    fn a_child_inside_the_content_needs_no_cut() {
        let content = (600, 400);
        assert_eq!(child_clip(at(10, 10, 200, 100), content, 8), None);
        // Touching the edges away from the corners.
        assert_eq!(child_clip(at(0, 20, 600, 360), content, 8), None);
        // The whole content, square.
        assert_eq!(child_clip(at(0, 0, 600, 400), content, 0), None);
        // Nonsense sizes: nothing to cut (X refuses the geometry before).
        assert_eq!(child_clip(at(0, 0, 0, 10), content, 8), None);
        assert_eq!(child_clip(at(0, 0, 10, -1), content, 8), None);
    }

    #[test]
    fn each_corner_follows_the_radius() {
        let content = (600, 400);
        // A radius of 1 covers the corner pixel by more than half: nothing is cut.
        assert_eq!(child_clip(at(0, 0, 6, 6), content, 1), None);
        for r in [2, 4, 8, 12, 48] {
            let side = r as i32 + 5;
            for (x, y) in [
                (0, 0),
                (600 - side, 0),
                (0, 400 - side),
                (600 - side, 400 - side),
            ] {
                let b = at(x, y, side, side);
                let rects = child_clip(b, content, r).expect("a corner is cut");
                let set = covered(&rects, b);
                // The content's corner pixel is cut, the pixel `r` in along both edges is not.
                let corner = (
                    if x == 0 { 0 } else { side - 1 },
                    if y == 0 { 0 } else { side - 1 },
                );
                assert!(!set[(corner.1 * side + corner.0) as usize], "{r} {x},{y}");
                let inner = (
                    if x == 0 {
                        r as i32
                    } else {
                        side - 1 - r as i32
                    },
                    if y == 0 {
                        r as i32
                    } else {
                        side - 1 - r as i32
                    },
                );
                assert!(set[(inner.1 * side + inner.0) as usize], "{r} {x},{y}");
                check_against_the_plain_way(b, content, r);
            }
        }
        // The whole content: four corners cut, mirror images.
        check_against_the_plain_way(at(0, 0, 60, 40), (60, 40), 8);
    }

    #[test]
    fn a_child_partly_outside_the_content_is_cut_to_it() {
        let content = (300, 200);
        // Past the right edge, square corners: one rectangle, the part inside.
        let rects = child_clip(at(250, 50, 100, 40), content, 0).unwrap();
        assert_eq!(
            rects,
            [Band {
                x: 0,
                y: 0,
                width: 50,
                height: 40
            }]
        );
        // Above and left of the content.
        let rects = child_clip(at(-20, -10, 50, 30), content, 0).unwrap();
        assert_eq!(
            rects,
            [Band {
                x: 20,
                y: 10,
                width: 30,
                height: 20
            }]
        );
        // Wholly outside: nothing of it shows.
        assert_eq!(
            child_clip(at(400, 10, 20, 20), content, 8),
            Some(Vec::new())
        );
        assert_eq!(
            child_clip(at(-30, 10, 20, 20), content, 8),
            Some(Vec::new())
        );
        for b in [
            at(250, 150, 100, 100),
            at(-5, -5, 40, 40),
            at(-50, -50, 400, 300),
            at(100, 190, 20, 40),
        ] {
            for r in [0, 3, 8, 200] {
                check_against_the_plain_way(b, content, r);
            }
        }
    }

    #[test]
    fn a_square_window_cuts_only_what_leaves_the_content() {
        // Radius 0: no corner is cut; a child reaching a corner is whole.
        assert_eq!(child_clip(at(0, 0, 30, 30), (300, 200), 0), None);
        assert_eq!(child_clip(at(270, 170, 30, 30), (300, 200), 0), None);
        // An empty content (a window not yet laid out) hides the child.
        assert_eq!(child_clip(at(0, 0, 30, 30), (0, 0), 0), Some(Vec::new()));
    }

    #[test]
    fn a_shown_child_moves_by_the_margin_and_a_parked_one_does_not() {
        let b = at(24, 70, 270, 192);
        assert_eq!(surface_bounds(b, false, 36), at(60, 106, 270, 192));
        assert_eq!(surface_bounds(b, false, 0), b);
        let parked = at(-270, -192, 270, 192);
        assert_eq!(surface_bounds(parked, true, 36), parked);
        // Saturating, never wrapping: X then refuses the geometry.
        assert_eq!(
            surface_bounds(at(i32::MAX - 1, 0, 5, 5), false, 36).x,
            i32::MAX
        );
        assert_eq!(surface_bounds(b, false, u32::MAX).y, i32::MAX);
    }

    #[test]
    fn a_container_under_an_argb_parent_takes_the_screens_visual() {
        let (depth, visual, aux) = container_visual(32, 24, 0x21, 0x20, 0xffffff);
        assert_eq!((depth, visual), (24, 0x21));
        assert_eq!(aux.colormap, Some(0x20));
        assert_eq!(aux.border_pixel, Some(0));
        assert_eq!(aux.background_pixel, Some(0xffffff));
        // Under an opaque parent, or on a 32-bit screen: the parent's, as before.
        for (parent, root) in [(24, 24), (32, 32), (0, 24)] {
            let (depth, visual, aux) = container_visual(parent, root, 0x21, 0x20, 0xffffff);
            assert_eq!((depth, visual), (COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT));
            assert_eq!(
                (aux.colormap, aux.border_pixel, aux.background_pixel),
                (None, None, None)
            );
        }
    }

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
