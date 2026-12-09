//! A drop shadow behind an undecorated window.
//!
//! On Windows `with_undecorated_shadow(true)` does it. On Linux a window without server-side
//! decorations gets no shadow, so it looks pasted onto what is behind it. [`Shadow::attach`] is the
//! one entry point and picks a route (the policy is [`decide`]: KWin's protocol wherever the
//! compositor has it, the client margin only where it is missing):
//!
//! 1. **client** (Wayland, any compositor; feature `client-margin`): the window is the inner
//!    rectangle of a larger transparent surface and the app paints the shadow into the margin
//!    ([`Shadow::paint`]). Needs the patched winit and softbuffer, see `docs/LINUX.md`.
//! 2. **kwin** (Wayland on KDE): KWin's `org_kde_kwin_shadow_manager`: eight small tiles handed to
//!    the compositor, which draws them outside the window. Nothing for the app to paint.
//! 3. **x11** (X11 and Xwayland; feature `client-margin`): the same margin, announced with
//!    `_GTK_FRAME_EXTENTS`; the compositor treats it as an invisible frame.
//! 4. nothing: `attach` returns `None` and the window is as it was.
//!
//! The client routes make the surface bigger than the window by [`Shadow::margin`] on every side
//! while the window is in a normal state; maximized, fullscreen or tiled the margin is 0 and the
//! surface is the window on Wayland, while on X11 the margin stays and is cleared to transparent
//! (tiling read from `_NET_WM_STATE` and `_GTK_EDGE_CONSTRAINTS`). The app's checklist (transparent window, buffer sizes, where to call
//! [`Shadow::paint`], pointer mapping, minimum size) is in `docs/LINUX.md`.
//!
//! Where the apps call it:
//!
//! 1. `Shadow::prepare(attributes, mode)` on the window attributes (turns on transparency when a
//!    client route may be used), then `Shadow::attach_mode(&window, mode)` (or `attach`) once after
//!    `create_window`; keep the `Option` for the window's life.
//! 2. `shadow.update(&window, scale, active)` on `Resized`, `ScaleFactorChanged` and `Focused`;
//!    it returns `true` when the margin or look changed (redraw then).
//! 3. In the redraw: allocate the buffer at `window.inner_size()` (the SURFACE), render the content
//!    at [`Shadow::content_size`], copy it to [`Shadow::content_origin`], and call
//!    [`Shadow::paint_frame`] with the buffer's age.
//!
//! On other systems `Shadow` is an empty stub whose `attach` returns `None`, so the call sites
//! need no `cfg`.

#[cfg(target_os = "linux")]
use winit::window::Window;
use winit::window::WindowAttributes;

use crate::corners::Corners;

/// Where the shadow reaches beyond the window, in logical px, and how it is shaped.
pub const EXTENT: f64 = 36.0;
/// Standard deviation of the blur, in logical px (a blur radius of about 24).
pub const SIGMA: f64 = 12.0;
/// How far the shadow is shifted down, in logical px.
pub const DROP: f64 = 6.0;
/// The darkest the shadow gets right at the window edge's own blur centre, active window.
pub const PEAK_ACTIVE: f64 = 0.35;
/// The same for a window that is not focused.
pub const PEAK_INACTIVE: f64 = 0.20;

/// The eight tiles as premultiplied ARGB8888 (little-endian: bytes B, G, R, A; the shadow is
/// black, so only A is non-zero). `m` is the tile depth in device px.
#[derive(Debug, Clone, PartialEq)]
pub struct Tiles {
    /// Device px the shadow reaches beyond the window.
    pub m: u32,
    /// `top`, `top_right`, `right`, `bottom_right`, `bottom`, `bottom_left`, `left`, `top_left`,
    /// the protocol's order; with their `(width, height)`.
    pub tiles: [(u32, u32, Vec<u8>); 8],
}

fn erf(x: f64) -> f64 {
    // Abramowitz and Stegun 7.1.26, error below 1.5e-7: far below one 8-bit alpha step.
    let t = 1.0 / (1.0 + 0.327_591_1 * x.abs());
    let y = 1.0
        - (((((1.061_405_429 * t - 1.453_152_027) * t) + 1.421_413_741) * t - 0.284_496_736) * t
            + 0.254_829_592)
            * t
            * (-x * x).exp();
    y.copysign(x)
}

/// Coverage of a half-plane whose edge is `d` px outward of the point, blurred by `sigma`:
/// 1 well inside, 0.5 on the edge, 0 well outside.
fn coverage(d: f64, sigma: f64) -> f64 {
    0.5 * (1.0 - erf(d / (sigma * std::f64::consts::SQRT_2)))
}

/// The tile depth in device px, the blur's sigma and the drop, for a scale factor.
fn metrics(scale: f64) -> (u32, f64, f64) {
    let scale = if scale.is_finite() {
        scale.clamp(1.0, 8.0)
    } else {
        1.0
    };
    ((EXTENT * scale).ceil() as u32, SIGMA * scale, DROP * scale)
}

/// The shadow's darkest alpha for a focus state, times the toolkit's one shadow scale
/// ([`crate::gfx::set_shadow_scale`]; 1, which changes nothing, unless it was set).
fn peak(active: bool) -> f64 {
    let peak = if active { PEAK_ACTIVE } else { PEAK_INACTIVE };
    peak * f64::from(crate::gfx::shadow_scale())
}

/// Renders the eight tiles for a window scale factor. The shadow is the window's rectangle shifted
/// down by [`DROP`] and blurred, so each tile is the product of one horizontal and one vertical
/// half-plane coverage; the part under the window is never seen, so the tiles stop at its edge.
pub fn render(scale: f64, active: bool) -> Tiles {
    let (m, sigma, drop) = metrics(scale);
    let peak = peak(active);
    // `h`/`v`: -1 = tile on the left/top of the window, +1 = right/bottom, 0 = spans the side.
    let tile = |h: i32, v: i32| {
        let (w, hgt) = (if h == 0 { 1 } else { m }, if v == 0 { 1 } else { m });
        let mut data = Vec::with_capacity((w * hgt * 4) as usize);
        for y in 0..hgt {
            for x in 0..w {
                // Distance outward of the window edge, at the pixel's centre.
                let out = |i: u32, side: i32| {
                    if side < 0 {
                        m as f64 - (i as f64 + 0.5)
                    } else {
                        i as f64 + 0.5
                    }
                };
                let ah = if h == 0 {
                    1.0
                } else {
                    coverage(out(x, h), sigma)
                };
                let av = match v {
                    0 => 1.0,
                    // The shadow's top edge is `drop` inside the window's, its bottom `drop` outside.
                    -1 => coverage(out(y, v) + drop, sigma),
                    _ => coverage(out(y, v) - drop, sigma),
                };
                let a = (ah * av * peak * 255.0).round().clamp(0.0, 255.0) as u8;
                data.extend_from_slice(&[0, 0, 0, a]);
            }
        }
        (w, hgt, data)
    };
    Tiles {
        m,
        tiles: [
            tile(0, -1),
            tile(1, -1),
            tile(1, 0),
            tile(1, 1),
            tile(0, 1),
            tile(-1, 1),
            tile(-1, 0),
            tile(-1, -1),
        ],
    }
}

mod client;
/// The pre-rendered look of a client-drawn window: the shadow margin and the rounded corners, as
/// pure pixel code with no window behind it (what [`Shadow`] paints with, and what a screenshot
/// uses to show the window's shape).
pub use client::Painter as Frame;
pub use client::takes_input;

#[cfg(target_os = "linux")]
mod wl;
#[cfg(all(target_os = "linux", feature = "client-margin"))]
mod x11;

/// The kind of display the window lives on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Session {
    Wayland,
    X11,
    Other,
}

/// The route chosen for a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteKind {
    Kwin,
    ClientWayland,
    ClientX11,
    None,
}

/// The routing policy, pure so it can be tested as a table. `client_built`: the crate has the
/// `client-margin` feature; `kwin`: the compositor offers KWin's shadow protocol.
///
/// `Auto`: on Wayland KWin's protocol wherever it exists (KDE: the proven path, the window is
/// created as without a shadow: not transparent, no margin), the client margin only where it is
/// missing (GNOME, sway, other compositors) and the feature is built; on X11 nothing, because
/// the window manager may not honour the margin or composite it. (The window host asks the X11
/// window manager for a `host::run_gtk` window with native children and forces the client route when it can;
/// see `host::margin`.)
/// With `round` (rounded corners wanted) and the client route built, `Auto` takes the client margin
/// on KDE as well, because the corners need an alpha channel. The other modes force their route
/// wherever it can work.
pub fn decide(
    mode: Mode,
    client_built: bool,
    session: Session,
    kwin: bool,
    round: bool,
) -> RouteKind {
    match (mode, session) {
        (Mode::None, _) | (_, Session::Other) => RouteKind::None,
        (Mode::Kwin, Session::Wayland) if kwin => RouteKind::Kwin,
        (Mode::Kwin, _) => RouteKind::None,
        (Mode::Client, Session::Wayland) if client_built => RouteKind::ClientWayland,
        (Mode::Client, Session::X11) if client_built => RouteKind::ClientX11,
        (Mode::Client, _) => RouteKind::None,
        // Rounded corners need transparent pixels, which KWin's route does not give (the window is
        // opaque there): with rounding wanted and the client route built, KDE uses the margin too.
        (Mode::Auto, Session::Wayland) if kwin && !(round && client_built) => RouteKind::Kwin,
        (Mode::Auto, Session::Wayland) if client_built => RouteKind::ClientWayland,
        (Mode::Auto, _) => RouteKind::None,
    }
}

/// The session and the KWin answer for a display, probed once per process (the answer is cached
/// for `attach`; the probe is one registry round trip, measured at start-up in `docs/LINUX.md`).
#[cfg(target_os = "linux")]
fn probe(display: &impl winit::raw_window_handle::HasDisplayHandle) -> (Session, bool) {
    use std::sync::OnceLock;
    use winit::raw_window_handle::RawDisplayHandle;
    static CACHE: OnceLock<(Session, bool)> = OnceLock::new();
    *CACHE.get_or_init(|| match display.display_handle().map(|h| h.as_raw()) {
        Ok(RawDisplayHandle::Wayland(d)) => (
            Session::Wayland,
            wl::kwin_shadow_available(d.display.as_ptr().cast()),
        ),
        Ok(RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_)) => (Session::X11, false),
        _ => (Session::Other, false),
    })
}

/// What an X11 window manager offers the client margin: `frame_extents`, it lists
/// `_GTK_FRAME_EXTENTS` in `_NET_SUPPORTED` (it places, maximizes and tiles the window by the
/// content inside the margin); `composited`, a compositing manager owns the screen's
/// `_NET_WM_CM_S<n>` selection (without one the transparent margin shows black). The window host
/// takes the client margin for a `host::run_gtk` window with native children on X11 only when both are true.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(
    not(all(target_os = "linux", feature = "host-shadow")),
    allow(dead_code)
)]
pub(crate) struct X11Wm {
    pub(crate) frame_extents: bool,
    pub(crate) composited: bool,
}

/// What the X11 window manager of `display` offers the margin ([`X11Wm`]), or `None` when the
/// display is not X11 (Wayland, or nothing). Asked once per process and cached, like
/// [`probe`]. Without the feature `client-margin`, which alone can draw the margin, nothing is
/// asked and both answers are false.
#[cfg(target_os = "linux")]
#[cfg_attr(not(feature = "host-shadow"), allow(dead_code))]
pub(crate) fn x11_wm(display: &impl winit::raw_window_handle::HasDisplayHandle) -> Option<X11Wm> {
    if probe(display).0 != Session::X11 {
        return None;
    }
    #[cfg(feature = "client-margin")]
    {
        use std::sync::OnceLock;
        static CACHE: OnceLock<X11Wm> = OnceLock::new();
        Some(*CACHE.get_or_init(x11::wm))
    }
    #[cfg(not(feature = "client-margin"))]
    Some(X11Wm::default())
}

/// Logical px outside the content that still take pointer input on the client route (the winit
/// patch's input region), so an edge resize can start just outside the visible window.
pub const RESIZE_BAND: u32 = 6;

/// Which route [`Shadow::attach_mode`] may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// KWin's protocol where the compositor offers it, else the client margin on Wayland (feature
    /// `client-margin`), else nothing; nothing on X11. See [`decide`].
    #[default]
    Auto,
    /// Only the client-drawn margin (Wayland or X11).
    Client,
    /// Only KWin's shadow protocol.
    Kwin,
    /// No shadow.
    None,
}

impl Mode {
    /// `MD_SHADOW=client|kwin|none|auto` (anything else: auto).
    pub fn from_env() -> Mode {
        match std::env::var("MD_SHADOW").as_deref() {
            Ok("client") => Mode::Client,
            Ok("kwin") => Mode::Kwin,
            Ok("none") => Mode::None,
            _ => Mode::Auto,
        }
    }
}

/// Whether this build can use the client-drawn margin (feature `client-margin`, which the apps turn
/// on together with the patched winit and softbuffer).
pub const CLIENT_ROUTE_BUILT: bool = cfg!(all(target_os = "linux", feature = "client-margin"));

/// The shadow of one window. Dropping it removes the KWin shadow; the client margin stays with the
/// window (keep the `Shadow` for the window's life).
#[cfg(target_os = "linux")]
pub struct Shadow {
    route: Route,
    scale: f64,
    active: bool,
    /// The margin in force, device px (client routes; 0 when maximized, tiled, fullscreen).
    margin: u32,
    painter: Option<client::Painter>,
    gate: client::Gate,
    /// The corner rounding asked for (applies on the client routes only).
    corners: Corners,
    /// X11 client route: the window is maximized, tiled or fullscreen, so its corners are square,
    /// its margin is cleared rather than shaded and its input is the content only (on Wayland
    /// the margin is 0 then, which says the same).
    flat: bool,
}

#[cfg(target_os = "linux")]
enum Route {
    Kwin(wl::Inner),
    #[cfg(feature = "client-margin")]
    ClientWayland,
    #[cfg(feature = "client-margin")]
    ClientX11(Box<x11::Inner>),
}

/// The resize band in device px.
/// A first window size asked for as the CONTENT's, grown to the surface's: a logical size gets
/// the margin ([`EXTENT`] logical px) added on every side; a physical size or none is returned
/// as it is. The margin in device px is `ceil(EXTENT * scale)`, so at scales where `EXTENT *
/// scale` is whole (1, 1.25, 1.5, 1.75, 2) the content comes out at exactly the size asked for.
#[cfg(target_os = "linux")]
#[cfg_attr(not(feature = "host-shadow"), allow(dead_code))]
pub(crate) fn grown_by_margin(size: Option<winit::dpi::Size>) -> Option<winit::dpi::Size> {
    match size {
        Some(winit::dpi::Size::Logical(l)) => Some(winit::dpi::Size::Logical(
            winit::dpi::LogicalSize::new(l.width + 2.0 * EXTENT, l.height + 2.0 * EXTENT),
        )),
        other => other,
    }
}

#[cfg(target_os = "linux")]
fn band(scale: f64) -> u32 {
    (RESIZE_BAND as f64 * scale).ceil() as u32
}

#[cfg(target_os = "linux")]
impl Shadow {
    /// Window attributes for a window that will get a shadow under `mode`: when a client route may
    /// be used the window is transparent (the margin shows through) and a logical `with_inner_size`
    /// (the CONTENT size the app wants) is grown by the margin, because on the client route the
    /// initial size is a surface size. On X11 it is not grown here (the window host grows it
    /// itself; the content of a window made with these attributes is `2 * EXTENT` smaller than
    /// asked). Min/max sizes stay content sizes.
    /// Otherwise unchanged.
    pub fn prepare(
        attributes: WindowAttributes,
        mode: Mode,
        event_loop: &winit::event_loop::ActiveEventLoop,
    ) -> WindowAttributes {
        Shadow::prepare_corners(attributes, mode, Corners::Square, event_loop)
    }

    /// [`Shadow::prepare`] for a window that will have `corners`: when they are rounded the client
    /// margin is used on KDE too (see [`decide`]), because the corners need an alpha channel.
    pub fn prepare_corners(
        attributes: WindowAttributes,
        mode: Mode,
        corners: Corners,
        event_loop: &winit::event_loop::ActiveEventLoop,
    ) -> WindowAttributes {
        Shadow::prepare_route(attributes, mode, corners, event_loop).0
    }

    /// [`Shadow::prepare_corners`], and the route it prepared for, so the window host can grow
    /// the first size on X11 too (`host::margin`).
    pub(crate) fn prepare_route(
        mut attributes: WindowAttributes,
        mode: Mode,
        corners: Corners,
        event_loop: &winit::event_loop::ActiveEventLoop,
    ) -> (WindowAttributes, RouteKind) {
        let mode = if std::env::var_os("MDSHARED_NO_SHADOW").is_some() {
            Mode::None
        } else {
            mode
        };
        let (session, kwin) = probe(event_loop);
        let round = corners != Corners::Square;
        let route = decide(mode, CLIENT_ROUTE_BUILT, session, kwin, round);
        let attributes = match route {
            RouteKind::ClientWayland => {
                attributes.inner_size = grown_by_margin(attributes.inner_size);
                attributes.with_transparent(true)
            }
            // X11: not grown here, as this function always did (the window host grows it,
            // see `host::margin`): the window manager takes the X window as the surface, so
            // the content is 2 * EXTENT smaller than the size asked for.
            RouteKind::ClientX11 => attributes.with_transparent(true),
            RouteKind::Kwin | RouteKind::None => attributes,
        };
        (attributes, route)
    }

    /// Attaches a shadow to `window` by the best route, `None` if there is none (no compositor
    /// support, `MDSHARED_NO_SHADOW` set, or any failure on the way). `MD_SHADOW` picks a route.
    pub fn attach(window: &Window) -> Option<Shadow> {
        Shadow::attach_mode(window, Mode::from_env())
    }

    /// [`Shadow::attach`] restricted to one route.
    pub fn attach_mode(window: &Window, mode: Mode) -> Option<Shadow> {
        Shadow::attach_corners(window, mode, Corners::Square)
    }

    /// [`Shadow::attach_mode`] for a window made with [`Shadow::prepare_corners`] and the same
    /// `corners`.
    pub fn attach_corners(window: &Window, mode: Mode, corners: Corners) -> Option<Shadow> {
        if std::env::var_os("MDSHARED_NO_SHADOW").is_some() {
            return None;
        }
        let (session, kwin) = probe(window);
        let scale = window.scale_factor();
        let round = corners != Corners::Square;
        match decide(mode, CLIENT_ROUTE_BUILT, session, kwin, round) {
            RouteKind::Kwin => {
                let inner = wl::Inner::attach(window, scale, true)?;
                Some(Shadow {
                    route: Route::Kwin(inner),
                    scale,
                    active: true,
                    margin: 0,
                    painter: None,
                    gate: client::Gate::default(),
                    corners,
                    flat: false,
                })
            }
            #[cfg(feature = "client-margin")]
            RouteKind::ClientWayland | RouteKind::ClientX11 => {
                Shadow::attach_client(window, scale, corners)
            }
            _ => None,
        }
    }

    #[cfg(feature = "client-margin")]
    fn attach_client(window: &Window, scale: f64, corners: Corners) -> Option<Shadow> {
        use winit::platform::wayland::WindowExtWayland;
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let route = match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Wayland(_) => {
                window.set_content_margin(EXTENT as u32);
                Route::ClientWayland
            }
            RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_) => {
                let inner = x11::Inner::attach(window)?;
                let size = window.inner_size();
                inner.set(
                    (EXTENT * scale).ceil() as u32,
                    band(scale),
                    size.width,
                    size.height,
                );
                Route::ClientX11(Box::new(inner))
            }
            _ => return None,
        };
        let mut s = Shadow {
            route,
            scale,
            active: true,
            margin: 0,
            painter: Some(client::Painter::with_radius(scale, true, corners.px(scale))),
            gate: client::Gate::default(),
            corners,
            flat: false,
        };
        s.margin = s.margin_now(window);
        Some(s)
    }

    /// The margin in force, device px, read from the window.
    #[cfg_attr(not(feature = "client-margin"), allow(unused_variables))]
    fn margin_now(&self, window: &Window) -> u32 {
        match self.route {
            #[cfg(feature = "client-margin")]
            Route::ClientWayland => {
                use winit::platform::wayland::WindowExtWayland;
                match window.content_margin_now() {
                    0 => 0,
                    l => self
                        .painter
                        .as_ref()
                        .map_or(0, |p| p.m.min((l as f64 * self.scale).ceil() as u32)),
                }
            }
            // X11: the extents are announced once and the window manager keeps the margin even
            // maximized (the frame is the inner rectangle, the margin lies off screen).
            #[cfg(feature = "client-margin")]
            Route::ClientX11(_) => self.painter.as_ref().map_or(0, |p| p.m),
            Route::Kwin(_) => 0,
        }
    }

    /// Brings the shadow in line with the window; call on `Resized`, `ScaleFactorChanged` and
    /// `Focused` (cheap when nothing changed). Re-renders the tiles for a new scale or focus and
    /// re-reads the margin in force (it is 0 while maximized, fullscreen or tiled). Returns `true`
    /// when something the app draws changed: the margin, the scale, or the focus look. Redraw then.
    pub fn update(&mut self, window: &Window, scale: f64, active: bool) -> bool {
        let look = (scale - self.scale).abs() >= 1e-6 || active != self.active;
        if look {
            self.scale = scale;
            self.active = active;
            match &mut self.route {
                Route::Kwin(w) => w.set(scale, active),
                #[cfg(feature = "client-margin")]
                Route::ClientWayland | Route::ClientX11(_) => {
                    self.painter = Some(client::Painter::with_radius(
                        scale,
                        active,
                        self.corners.px(scale),
                    ))
                }
            }
            self.gate.invalidate();
        }
        let margin = self.margin_now(window);
        // X11 keeps its margin when maximized, tiled or fullscreen (the child windows of a host
        // stay where they are), so the window and its window manager say whether it is flat:
        // square corners, a margin cleared to transparent, and no resize band.
        #[cfg(feature = "client-margin")]
        let flat = match &self.route {
            Route::ClientX11(x) => {
                window.is_maximized() || window.fullscreen().is_some() || x.tiled()
            }
            _ => false,
        };
        #[cfg(not(feature = "client-margin"))]
        let flat = false;
        #[cfg(feature = "client-margin")]
        if let Route::ClientX11(x) = &self.route {
            // The extents and the input shape follow the window's size and scale; while flat
            // the input is the content only.
            let size = window.inner_size();
            let band = if flat { 0 } else { band(scale) };
            x.set(margin, band, size.width, size.height);
        }
        let moved = margin != self.margin || flat != self.flat;
        self.margin = margin;
        self.flat = flat;
        if moved {
            self.gate.invalidate();
        }
        // The KWin route draws nothing in the app: nothing for it to redraw.
        look && self.painter.is_some() || moved
    }

    /// Renders the shadow again with the current [`crate::gfx::shadow_scale`], after the
    /// application changed it. Returns `true` when the app must redraw the whole window (the
    /// client routes); the KWin route hands its compositor the new tiles and has nothing to
    /// redraw. A window without a shadow drawn by the toolkit (Windows has the system's, which
    /// has no scale) does nothing.
    pub fn restyle(&mut self) -> bool {
        match &mut self.route {
            Route::Kwin(w) => {
                w.set(self.scale, self.active);
                false
            }
            #[cfg(feature = "client-margin")]
            Route::ClientWayland | Route::ClientX11(_) => {
                self.painter = Some(client::Painter::with_radius(
                    self.scale,
                    self.active,
                    self.corners.px(self.scale),
                ));
                self.gate.invalidate();
                true
            }
        }
    }

    /// Which route this is, for logging: `"client"`, `"client-x11"` or `"kwin"`.
    pub fn kind(&self) -> &'static str {
        match self.route {
            Route::Kwin(_) => "kwin",
            #[cfg(feature = "client-margin")]
            Route::ClientWayland => "client",
            #[cfg(feature = "client-margin")]
            Route::ClientX11(_) => "client-x11",
        }
    }

    /// Takes a new corner setting. Returns `true` when the app must redraw the whole window (the
    /// client routes); on the KWin route the window is opaque and stays square, so there is
    /// nothing to draw (the setting then applies at the next start, where the client margin is
    /// chosen for rounded corners, see [`decide`]).
    pub fn set_corners(&mut self, corners: Corners) -> bool {
        if corners == self.corners {
            return false;
        }
        self.corners = corners;
        if self.painter.is_none() {
            return false;
        }
        self.painter = Some(client::Painter::with_radius(
            self.scale,
            self.active,
            corners.px(self.scale),
        ));
        self.gate.invalidate();
        true
    }

    /// Whether the window's corners are drawn rounded right now: a client route, a radius above 0,
    /// and not maximized, tiled or fullscreen.
    pub fn rounds(&self) -> bool {
        self.margin > 0 && !self.flat && self.painter.as_ref().is_some_and(|p| p.radius() > 0)
    }

    /// Bytes of tile memory kept (the client route) or handed to the compositor (KWin).
    pub fn bytes(&self) -> usize {
        match &self.route {
            Route::Kwin(w) => w.bytes(),
            #[cfg(feature = "client-margin")]
            Route::ClientWayland | Route::ClientX11(_) => {
                self.painter.as_ref().map_or(0, |p| p.bytes())
            }
        }
    }

    /// Whether the app must give the window an alpha channel: the client routes. With the patched
    /// softbuffer: `surface.set_premultiplied_alpha(shadow.wants_alpha())`; the content must then
    /// be written with alpha `0xFF`.
    pub fn wants_alpha(&self) -> bool {
        !matches!(self.route, Route::Kwin(_))
    }

    /// Sets the window's minimum CONTENT size, in logical px, by what the route needs: on
    /// Wayland the patched winit already counts min/max sizes as content, on X11 the window
    /// manager sees the whole window so the margin is added; the other routes pass it through.
    pub fn set_min_content_size(&self, window: &Window, size: winit::dpi::LogicalSize<f64>) {
        #[cfg(feature = "client-margin")]
        if matches!(self.route, Route::ClientX11(_)) {
            window.set_min_inner_size(Some(winit::dpi::LogicalSize::new(
                size.width + 2.0 * EXTENT,
                size.height + 2.0 * EXTENT,
            )));
            return;
        }
        window.set_min_inner_size(Some(size));
    }

    /// The margin in force, in device px: the shadow's reach on every side while the window is in
    /// a normal state, 0 when maximized, fullscreen or tiled (the surface is the window then) and
    /// on the KWin route. As of the last [`Shadow::update`].
    pub fn margin(&self) -> u32 {
        self.margin
    }

    /// Whether the window manager holds the window to a size of its own, as this route can tell:
    /// maximized, tiled (snapped to a screen edge or a quarter) or fullscreen. On Wayland's client
    /// route that is a margin of 0; on X11's, the window's `_NET_WM_STATE` and
    /// `_GTK_EDGE_CONSTRAINTS` as of the last [`Shadow::update`] (see [`client::tiled`]). False
    /// on the KWin route, which cannot tell.
    pub fn tiled(&self) -> bool {
        match &self.route {
            Route::Kwin(_) => false,
            #[cfg(feature = "client-margin")]
            Route::ClientWayland => self.margin == 0,
            #[cfg(feature = "client-margin")]
            Route::ClientX11(_) => self.flat,
        }
    }

    /// Where the content rectangle starts in the surface buffer, device px: `(margin, margin)`.
    pub fn content_origin(&self) -> (u32, u32) {
        (self.margin, self.margin)
    }

    /// The content size inside a surface of `surface_w` x `surface_h` device px (never 0).
    pub fn content_size(&self, surface_w: u32, surface_h: u32) -> (u32, u32) {
        let m2 = self.margin * 2;
        (
            surface_w.saturating_sub(m2).max(1),
            surface_h.saturating_sub(m2).max(1),
        )
    }

    /// The surface size for a content of `content_w` x `content_h` device px.
    pub fn surface_size(&self, content_w: u32, content_h: u32) -> (u32, u32) {
        (content_w + self.margin * 2, content_h + self.margin * 2)
    }

    /// A pointer position in surface coordinates (what `CursorMoved` reports) as content
    /// coordinates. It is negative or past the content size in the margin's resize band.
    pub fn to_content(&self, x: f64, y: f64) -> (f64, f64) {
        (x - self.margin as f64, y - self.margin as f64)
    }

    /// The inverse of [`Shadow::to_content`].
    pub fn to_surface(&self, x: f64, y: f64) -> (f64, f64) {
        (x + self.margin as f64, y + self.margin as f64)
    }

    /// Whether a pointer at surface position `(x, y)` lands on the window (the content grown by
    /// the resize band) or goes through to what is behind it. What the winit patch sets as the
    /// input region, here for the app's own hit-testing and for tests.
    pub fn takes_input(&self, x: f64, y: f64, surface_w: u32, surface_h: u32) -> bool {
        client::takes_input(x, y, surface_w, surface_h, self.margin, band(self.scale))
    }

    /// Fills the margin of a surface buffer (`surface_w` x `surface_h` device px, stride
    /// `surface_w`) with the shadow, premultiplied ARGB over transparent, and leaves the content
    /// rectangle untouched. Does nothing when no margin is in force or on the KWin route. About
    /// 1.4 MB of writes at 3440x1440 scale 1 (well under a millisecond); prefer
    /// [`Shadow::paint_frame`], which skips it when the margin is already there.
    pub fn paint(&self, pixels: &mut [u32], surface_w: u32, surface_h: u32) {
        if let Some(p) = &self.painter {
            p.paint(pixels, surface_w, surface_h, self.margin);
        }
    }

    /// [`Shadow::paint`] only when the buffer's margin may be stale: `age` is softbuffer's
    /// `Buffer::age()` (0: undefined contents). softbuffer's Wayland backend swaps two buffers
    /// and resizes each lazily, so after any change of size, margin, scale or focus both buffers
    /// are repainted once (two frames); otherwise a frame touches no margin pixel. Returns whether
    /// it painted. With damage-limited presents (`present_with_damage`) the margin needs no
    /// damage rectangle on a normal frame; on the repainted frames damage the whole surface.
    ///
    /// On the X11 route, while the window is maximized, tiled or fullscreen, the margin is
    /// cleared to transparent ([`client::clear_margin`]) instead of painted: it stays there on
    /// X11, over a neighbouring tile or the next monitor, where a shadow does not belong.
    pub fn paint_frame(
        &mut self,
        pixels: &mut [u32],
        surface_w: u32,
        surface_h: u32,
        age: u8,
    ) -> bool {
        if self.painter.is_none() {
            return false;
        }
        if !self.gate.needed((surface_w, surface_h), age) {
            return false;
        }
        if self.flat {
            client::clear_margin(pixels, surface_w, surface_h, self.margin);
        } else {
            self.paint(pixels, surface_w, surface_h);
        }
        true
    }

    /// The corner radius the content is cut to right now, device px: the painter's radius while
    /// [`Shadow::rounds`], else 0.
    #[cfg_attr(not(feature = "host-shadow"), allow(dead_code))]
    pub(crate) fn corner_radius(&self) -> u32 {
        match &self.painter {
            Some(p) if self.rounds() => p.radius(),
            _ => 0,
        }
    }

    /// Cuts the four rounded corners out of the content that was just copied into a surface
    /// buffer, so they are transparent with the shadow beneath, anti-aliased. Call it after
    /// the content rows are in the buffer. `content` is the app's bitmap (BGRA bytes, opaque,
    /// `surface_w - 2 * margin` px wide): the corner pixels are rebuilt from it, so a corner that
    /// was not copied again this frame keeps its cut. `damage` is the content rectangles copied
    /// this frame (`x0, y0, x1, y1`), or `None` when the whole content was copied; only the corner
    /// squares they touch are redone. Does nothing when [`Shadow::rounds`] is false. Costs
    /// `4 * radius^2` pixels at most.
    pub fn paint_corners(
        &self,
        pixels: &mut [u32],
        surface_w: u32,
        surface_h: u32,
        content: &[u8],
        damage: Option<&[(usize, usize, usize, usize)]>,
    ) {
        if !self.rounds() {
            return;
        }
        if let Some(p) = &self.painter {
            p.paint_corners(pixels, surface_w, surface_h, self.margin, content, damage);
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub struct Shadow;

#[cfg(not(target_os = "linux"))]
impl Shadow {
    /// No-op off Linux (Windows has `with_undecorated_shadow`).
    pub fn prepare(
        attributes: WindowAttributes,
        _mode: Mode,
        _event_loop: &winit::event_loop::ActiveEventLoop,
    ) -> WindowAttributes {
        attributes
    }
    pub fn prepare_corners(
        attributes: WindowAttributes,
        _mode: Mode,
        _corners: Corners,
        _event_loop: &winit::event_loop::ActiveEventLoop,
    ) -> WindowAttributes {
        attributes
    }
    pub fn attach(_window: &winit::window::Window) -> Option<Shadow> {
        None
    }
    pub fn attach_corners(
        _window: &winit::window::Window,
        _mode: Mode,
        _corners: Corners,
    ) -> Option<Shadow> {
        None
    }
    pub fn set_corners(&mut self, _corners: Corners) -> bool {
        false
    }
    pub fn rounds(&self) -> bool {
        false
    }
    pub fn paint_corners(
        &self,
        _pixels: &mut [u32],
        _w: u32,
        _h: u32,
        _content: &[u8],
        _damage: Option<&[(usize, usize, usize, usize)]>,
    ) {
    }
    pub fn attach_mode(_window: &winit::window::Window, _mode: Mode) -> Option<Shadow> {
        None
    }
    pub fn update(&mut self, _window: &winit::window::Window, _scale: f64, _active: bool) -> bool {
        false
    }
    pub fn restyle(&mut self) -> bool {
        false
    }
    pub fn kind(&self) -> &'static str {
        ""
    }
    pub fn bytes(&self) -> usize {
        0
    }
    pub fn wants_alpha(&self) -> bool {
        false
    }
    pub fn set_min_content_size(
        &self,
        window: &winit::window::Window,
        size: winit::dpi::LogicalSize<f64>,
    ) {
        window.set_min_inner_size(Some(size));
    }
    pub fn margin(&self) -> u32 {
        0
    }
    pub fn tiled(&self) -> bool {
        false
    }
    pub fn content_origin(&self) -> (u32, u32) {
        (0, 0)
    }
    pub fn content_size(&self, w: u32, h: u32) -> (u32, u32) {
        (w, h)
    }
    pub fn surface_size(&self, w: u32, h: u32) -> (u32, u32) {
        (w, h)
    }
    pub fn to_content(&self, x: f64, y: f64) -> (f64, f64) {
        (x, y)
    }
    pub fn to_surface(&self, x: f64, y: f64) -> (f64, f64) {
        (x, y)
    }
    pub fn takes_input(&self, _x: f64, _y: f64, _w: u32, _h: u32) -> bool {
        true
    }
    pub fn paint(&self, _pixels: &mut [u32], _w: u32, _h: u32) {}
    pub fn paint_frame(&mut self, _pixels: &mut [u32], _w: u32, _h: u32, _age: u8) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Wayland's client route: a margin of 0 is a window the compositor holds (maximized,
    /// tiled, fullscreen); a margin in force is a floating window.
    #[cfg(all(target_os = "linux", feature = "client-margin"))]
    #[test]
    fn tiled_on_wayland_is_a_margin_of_zero() {
        let shadow = |margin| Shadow {
            route: Route::ClientWayland,
            scale: 1.0,
            active: true,
            margin,
            painter: None,
            gate: client::Gate::default(),
            corners: Corners::default(),
            flat: false,
        };
        assert!(shadow(0).tiled());
        assert!(!shadow(36).tiled());
    }

    #[test]
    fn routing_table() {
        use Mode::*;
        use RouteKind as R;
        use Session::*;
        // (mode, client built, session, kwin) -> route
        let t = |m, b, s, k| decide(m, b, s, k, false);
        for built in [false, true] {
            // KDE Wayland: Auto and Kwin use KWin's protocol, windows untouched.
            assert_eq!(t(Auto, built, Wayland, true), R::Kwin);
            assert_eq!(t(Kwin, built, Wayland, true), R::Kwin);
            // Without the protocol, Kwin has nothing.
            assert_eq!(t(Kwin, built, Wayland, false), R::None);
            // Never on X11 or elsewhere through KWin; Auto gives nothing on X11.
            assert_eq!(t(Auto, built, X11, false), R::None);
            assert_eq!(t(Kwin, built, X11, false), R::None);
            assert_eq!(t(Auto, built, Other, false), R::None);
            assert_eq!(t(Client, built, Other, false), R::None);
            // None is none.
            for s in [Wayland, X11, Other] {
                for k in [false, true] {
                    assert_eq!(t(None, built, s, k), R::None);
                }
            }
        }
        // Feature off: no client route at all.
        assert_eq!(t(Auto, false, Wayland, false), R::None);
        assert_eq!(t(Client, false, Wayland, true), R::None);
        assert_eq!(t(Client, false, X11, false), R::None);
        // Feature on: the client margin where KWin's protocol is missing (GNOME, sway) ...
        assert_eq!(t(Auto, true, Wayland, false), R::ClientWayland);
        // ... forced on KDE only on request ...
        assert_eq!(t(Client, true, Wayland, true), R::ClientWayland);
        assert_eq!(t(Client, true, Wayland, false), R::ClientWayland);
        // ... and on X11 only on request.
        assert_eq!(t(Client, true, X11, false), R::ClientX11);
    }

    #[test]
    fn rounded_corners_take_the_margin_on_kde_too() {
        use Mode::*;
        use RouteKind as R;
        use Session::*;
        // Rounding wanted and the client route built: KDE leaves KWin's opaque window for the
        // margin; everything else is as without rounding.
        assert_eq!(decide(Auto, true, Wayland, true, true), R::ClientWayland);
        assert_eq!(decide(Auto, true, Wayland, false, true), R::ClientWayland);
        // Not built: KWin's route stays, the corners stay square.
        assert_eq!(decide(Auto, false, Wayland, true, true), R::Kwin);
        assert_eq!(decide(Auto, false, Wayland, false, true), R::None);
        // Square: KDE keeps KWin's protocol.
        assert_eq!(decide(Auto, true, Wayland, true, false), R::Kwin);
        // X11 and other sessions: no margin by default, so square.
        assert_eq!(decide(Auto, true, X11, false, true), R::None);
        assert_eq!(decide(Auto, true, Other, false, true), R::None);
        // The forced modes are not changed by the setting.
        assert_eq!(decide(Kwin, true, Wayland, true, true), R::Kwin);
        assert_eq!(decide(Client, true, X11, false, true), R::ClientX11);
        assert_eq!(decide(None, true, Wayland, true, true), R::None);
    }

    fn alpha(t: &(u32, u32, Vec<u8>), x: u32, y: u32) -> u8 {
        t.2[((y * t.0 + x) * 4 + 3) as usize]
    }

    #[test]
    fn sizes_and_premultiplied_black() {
        let t = render(1.0, true);
        assert_eq!(t.m, 36);
        let dims: Vec<_> = t.tiles.iter().map(|t| (t.0, t.1)).collect();
        assert_eq!(
            dims,
            [
                (1, 36),
                (36, 36),
                (36, 1),
                (36, 36),
                (1, 36),
                (36, 36),
                (36, 1),
                (36, 36)
            ]
        );
        for (w, h, d) in &t.tiles {
            assert_eq!(d.len() as u32, w * h * 4);
            assert!(d.chunks(4).all(|p| p[..3] == [0, 0, 0]));
        }
    }

    #[test]
    fn fades_outward_and_drops_down() {
        let t = render(1.0, true);
        let top = &t.tiles[0];
        let bottom = &t.tiles[4];
        // Top tile: row 35 touches the window, row 0 is the far edge.
        assert!(alpha(top, 0, 35) > alpha(top, 0, 18));
        assert!(alpha(top, 0, 18) > alpha(top, 0, 0));
        assert!(alpha(top, 0, 0) <= 1, "far edge is invisible");
        // Bottom tile: row 0 touches the window.
        assert!(alpha(bottom, 0, 0) > alpha(bottom, 0, 18));
        assert!(alpha(bottom, 0, 35) <= 1);
        // Shifted down: more shadow below than above at the same distance.
        assert!(alpha(bottom, 0, 0) > alpha(top, 0, 35));
        // The corner is never darker than either edge beside it.
        let c = &t.tiles[3];
        assert!(alpha(c, 0, 0) <= alpha(bottom, 0, 0));
        assert!(alpha(c, 0, 0) <= alpha(&t.tiles[2], 0, 0));
    }

    #[test]
    fn inactive_is_lighter_and_scale_grows() {
        let (a, i) = (render(1.0, true), render(1.0, false));
        assert!(alpha(&a.tiles[4], 0, 0) > alpha(&i.tiles[4], 0, 0));
        assert_eq!(render(2.0, true).m, 72);
        assert_eq!(render(1.25, true).m, 45);
        assert_eq!(render(f64::NAN, true).m, 36);
    }

    #[test]
    fn the_tiles_darken_by_the_shadow_scale_and_are_unchanged_at_one() {
        let alpha = |t: &Tiles| -> Vec<u8> {
            t.tiles
                .iter()
                .flat_map(|(_, _, d)| d.chunks(4).map(|p| p[3]))
                .collect()
        };
        crate::gfx::set_shadow_scale(1.0);
        let full = alpha(&render(1.0, true));
        assert!(full.iter().any(|&a| a > 30), "the shadow shows at one");
        crate::gfx::set_shadow_scale(0.5);
        let half = alpha(&render(1.0, true));
        assert!(
            half.iter().zip(&full).all(|(h, f)| h.abs_diff(f / 2) <= 1),
            "half as dark at 0.5"
        );
        crate::gfx::set_shadow_scale(0.0);
        assert!(
            alpha(&render(1.0, false)).iter().all(|&a| a == 0),
            "none at zero"
        );
        crate::gfx::set_shadow_scale(1.0);
    }
}
