//! The X11 side of the client route: the window is the inner rectangle of a larger ARGB window.
//! `_GTK_FRAME_EXTENTS` tells the window manager the outer `margin` px of the window are an
//! invisible frame (Mutter, KWin and others place, tile and maximize by the inner rectangle), and
//! an input shape makes the pointer pass through the transparent margin except a resize band.
//! Done from a second connection to the X server by the window id from the raw handle, so no
//! winit change is needed. The window must have been created transparent (an ARGB visual).
//!
//! Also here: [`wm`], what the window manager offers the margin (asked once, before any window),
//! and [`Inner::tiled`], whether the window manager has tiled the window.

use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;
use x11rb::connection::Connection;
use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, PropMode, Rectangle};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

pub struct Inner {
    conn: RustConnection,
    window: u32,
    atom: u32,
    /// `_NET_WM_STATE`, `_NET_WM_STATE_MAXIMIZED_VERT`, `_NET_WM_STATE_MAXIMIZED_HORZ` and
    /// `_GTK_EDGE_CONSTRAINTS`, for [`Inner::tiled`].
    state: [u32; 4],
}

/// What the X server's window manager offers the client margin, for the window host's choice of
/// route ([`super::X11Wm`]): whether `_NET_SUPPORTED` on the root window lists
/// `_GTK_FRAME_EXTENTS` (the window manager places the window by its content), and whether the
/// screen's compositing manager selection `_NET_WM_CM_S<screen>` has an owner (the transparent
/// margin is composited, not black). Both false when the server cannot be reached. A connection
/// of its own and five round trips.
pub fn wm() -> super::X11Wm {
    let Ok((conn, screen)) = x11rb::connect(None) else {
        return super::X11Wm::default();
    };
    let root = conn.setup().roots[screen].root;
    let atom = |name: &[u8]| Some(conn.intern_atom(false, name).ok()?.reply().ok()?.atom);
    let frame_extents = (|| {
        let supported = atom(b"_NET_SUPPORTED")?;
        let extents = atom(b"_GTK_FRAME_EXTENTS")?;
        let reply = conn
            .get_property(false, root, supported, AtomEnum::ATOM, 0, 4096)
            .ok()?
            .reply()
            .ok()?;
        Some(reply.value32()?.any(|a| a == extents))
    })()
    .unwrap_or(false);
    let composited = atom(format!("_NET_WM_CM_S{screen}").as_bytes())
        .and_then(|cm| conn.get_selection_owner(cm).ok()?.reply().ok())
        .is_some_and(|r| r.owner != 0);
    super::X11Wm {
        frame_extents,
        composited,
    }
}

impl Inner {
    pub fn attach(window: &Window) -> Option<Inner> {
        let id = match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Xlib(h) => h.window as u32,
            RawWindowHandle::Xcb(h) => h.window.get(),
            _ => return None,
        };
        let (conn, _) = x11rb::connect(None).ok()?;
        let atom = conn
            .intern_atom(false, b"_GTK_FRAME_EXTENTS")
            .ok()?
            .reply()
            .ok()?
            .atom;
        let mut state = [0; 4];
        for (slot, name) in state.iter_mut().zip([
            &b"_NET_WM_STATE"[..],
            b"_NET_WM_STATE_MAXIMIZED_VERT",
            b"_NET_WM_STATE_MAXIMIZED_HORZ",
            b"_GTK_EDGE_CONSTRAINTS",
        ]) {
            *slot = conn.intern_atom(false, name).ok()?.reply().ok()?.atom;
        }
        // The shape extension is needed for the input shape; without it the margin takes clicks.
        let _ = conn.shape_query_version().ok()?.reply().ok()?;
        Some(Inner {
            conn,
            window: id,
            atom,
            state,
        })
    }

    /// Announces `margin` device px of invisible frame on every side and shapes the input to the
    /// content grown by `band`, for a window of `w` x `h` device px.
    pub fn set(&self, margin: u32, band: u32, w: u32, h: u32) {
        let m = margin;
        let _ = self.conn.change_property32(
            PropMode::REPLACE,
            self.window,
            self.atom,
            AtomEnum::CARDINAL,
            &[m, m, m, m],
        );
        self.shape(margin, band, w, h);
        let _ = self.conn.flush();
    }

    /// Whether the window manager has tiled the window ([`super::client::tiled`]), read from the
    /// window's `_NET_WM_STATE` and `_GTK_EDGE_CONSTRAINTS`. Two round trips; false when they
    /// fail.
    pub fn tiled(&self) -> bool {
        let [net, vert, horz, edges] = self.state;
        let read = |property, kind: AtomEnum, long| {
            self.conn
                .get_property(false, self.window, property, kind, 0, long)
                .ok()?
                .reply()
                .ok()
        };
        let states: Vec<u32> = read(net, AtomEnum::ATOM, 64)
            .and_then(|r| r.value32().map(Iterator::collect))
            .unwrap_or_default();
        let edges = read(edges, AtomEnum::CARDINAL, 1).and_then(|r| r.value32()?.next());
        super::client::tiled(&states, vert, horz, edges)
    }

    /// Re-applies the input shape for a new window size.
    pub fn shape(&self, margin: u32, band: u32, w: u32, h: u32) {
        let b = band.min(margin) as i32;
        let m = margin as i32;
        let rect = Rectangle {
            x: (m - b) as i16,
            y: (m - b) as i16,
            width: (w as i32 - 2 * (m - b)).max(1) as u16,
            height: (h as i32 - 2 * (m - b)).max(1) as u16,
        };
        let _ = self.conn.shape_rectangles(
            SO::SET,
            SK::INPUT,
            x11rb::protocol::xproto::ClipOrdering::UNSORTED,
            self.window,
            0,
            0,
            &[rect],
        );
        let _ = self.conn.flush();
    }
}
