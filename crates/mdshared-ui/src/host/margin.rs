//! The drop shadow and rounded corners of the host's window on Linux (feature `host-shadow`),
//! wired from [`crate::shadow`] the way its module doc lists the steps, so an application of the
//! host gets them by turning features on and writes no window code.
//!
//! **Two rectangles.** On the client routes of [`crate::shadow`] (feature `client-margin` with
//! the patched winit and softbuffer) the window's surface is larger than the window: a margin of
//! [`Inset::m`] device px on every side holds the shadow, and the window the person sees (the
//! CONTENT) is the rectangle inside it. Everything the host keeps stays in content coordinates:
//! the bitmap is the content's size, the damage, the pointer, the size the application is told,
//! the resize band, the input method's caret and the accessibility bounds are measured from the
//! content's top-left corner. Only three things cross over to the surface: the present (the
//! content is copied to `(m, m)` of a surface-sized buffer and the shadow painted around it),
//! the pointer winit reports (moved back by `m`) and the input method's area (moved out by `m`).
//! On every other route, and on Wayland when the window is maximized, tiled or fullscreen, `m` is
//! 0 and the two rectangles are one. The X11 client route keeps its margin always, so its
//! children never move: maximized, tiled or fullscreen it squares the corners, clears the margin
//! to transparent and takes input on the content only. winit's own events and window, which the
//! application can still reach (`App::raw`, `Cx::window`), stay in surface coordinates.
//!
//! **Native children on X11.** The GTK host's X11 children (`host::run_gtk`) are windows inside
//! the surface. The host hands their backend the margin, the content's size and the corner
//! radius before each frame's plan ([`HostShadow::clip`], `Children::set_surface`): a shown
//! child is configured `m` px further in, a parked one stays off the surface at `(-w, -h)`, and
//! each is cut with an X Shape bounding region to the content's rounded rectangle, so a child
//! reaching past the content draws on neither the shadow nor a cut corner. The native context
//! menu's anchor is moved by the margin the same way. The input method's area already is.
//!
//! **Which route.** The host's policy is [`host_mode`]: the environment's [`Mode`] (`MD_SHADOW`,
//! see [`Mode::from_env`]), changed for a window that manages native children, then handed to
//! [`shadow::Shadow::prepare_corners`](crate::shadow::Shadow::prepare_corners) and
//! `attach_corners` with the config's corners, which decide by
//! [`shadow::decide`](crate::shadow::decide). Such a window takes KWin's protocol alone on
//! Wayland, and on X11 the client margin when the window manager supports `_GTK_FRAME_EXTENTS`
//! and a compositor runs ([`X11Wm`], asked once). `route` (tests only) composes the same two
//! steps, so the route table can be tested without a display.
//! So without `client-margin` KDE on Wayland gets KWin's shadow with square corners, and with it
//! the margin, rounded. `MDSHARED_NO_SHADOW` turns every route off ([`crate::shadow`] reads it).
//!
//! Deliberately not here: the shadow without the feature `host-shadow` (the host then opens the
//! window exactly as before, on every system); a shadow on Windows or macOS, which the system
//! draws; a client margin around a window with native children on Wayland (where the children
//! are not embedded) or on an X11 desktop that cannot place or composite it; a backdrop off
//! Windows.

use crate::corners::Corners;
use crate::shadow::{Mode, X11Wm, takes_input};
#[cfg(test)]
use crate::shadow::{RouteKind, Session};

use super::Button;
use super::input::{Held, logical};

/// The mode the host hands [`crate::shadow`]: `env` (normally [`Mode::from_env`]), changed only
/// for a window that manages native children, whose children must land where the application
/// placed them.
///
/// `MD_SHADOW=none` stays `None`, and a window without native children takes `env`. With
/// native children:
///
/// * Not on X11, or not the GTK host (`x11` is `None`; Wayland embeds no children, and only
///   [`super::run_gtk`] offsets X11 children): KWin's protocol only, which draws outside the
///   window and leaves its coordinates alone.
/// * On X11 under `Auto`: the client margin (`Client`) when the window manager places windows
///   by `_GTK_FRAME_EXTENTS` and a compositor runs ([`X11Wm`]), since the host then offsets its
///   X11 children by the margin and clips them to the content; nothing when either is missing.
/// * On X11, forced: `Client` stays `Client`, and `Kwin` stays `Kwin`, which X11 does not have
///   (nothing).
#[cfg_attr(
    not(all(target_os = "linux", feature = "host-shadow")),
    allow(dead_code)
)]
pub(super) fn host_mode(env: Mode, native_children: bool, x11: Option<X11Wm>) -> Mode {
    match (env, native_children, x11) {
        (Mode::None, _, _) => Mode::None,
        (mode, false, _) => mode,
        (_, true, None) => Mode::Kwin,
        (Mode::Auto, true, Some(wm)) if wm.frame_extents && wm.composited => Mode::Client,
        (Mode::Auto, true, Some(_)) => Mode::None,
        (mode, true, Some(_)) => mode,
    }
}

/// The route the host's window takes, for tests and the docs: [`host_mode`], then
/// [`shadow::decide`](crate::shadow::decide) with `corners` (anything but square wants the client
/// margin, which can cut them). `client_built` is [`crate::shadow::CLIENT_ROUTE_BUILT`], `session`
/// and `kwin` what the display says, `x11` what its X11 window manager offers (read only on X11:
/// it is `None` for every other session, as the host's probe gives it).
#[cfg(test)]
pub(super) fn route(
    env: Mode,
    native_children: bool,
    corners: Corners,
    client_built: bool,
    session: Session,
    kwin: bool,
    x11: X11Wm,
) -> RouteKind {
    let x11 = (session == Session::X11).then_some(x11);
    crate::shadow::decide(
        host_mode(env, native_children, x11),
        client_built,
        session,
        kwin,
        corners != Corners::Square,
    )
}

/// What the X11 window manager offers the margin, for [`host_mode`]: asked only for a window
/// with native children in the GTK host (`gtk`, [`super::run_gtk`]), the only one whose X11
/// children the host offsets by the margin; `None` for the others and off X11, so a window
/// with native children outside the GTK host keeps KWin's route, as before the X11 margin.
#[cfg(all(target_os = "linux", feature = "host-shadow"))]
fn x11_wm(
    native_children: bool,
    gtk: bool,
    display: &impl winit::raw_window_handle::HasDisplayHandle,
) -> Option<X11Wm> {
    if !native_children || !gtk {
        return None;
    }
    crate::shadow::x11_wm(display)
}

/// The margin between the surface and the content, device px on every side (0: they are one).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Inset {
    pub(super) m: u32,
}

impl Inset {
    /// The content's size in a surface of `surface` device px. A surface of zero on either side
    /// stays zero (the host reads that as minimized); otherwise at least one px on each side.
    pub(super) fn content(self, surface: (u32, u32)) -> (u32, u32) {
        let side = |s: u32| {
            if s == 0 {
                0
            } else {
                s.saturating_sub(self.m.saturating_mul(2)).max(1)
            }
        };
        (side(surface.0), side(surface.1))
    }

    /// The surface's size for a content of `content` device px, saturating.
    pub(super) fn surface(self, content: (u32, u32)) -> (u32, u32) {
        let side = |c: u32| c.saturating_add(self.m.saturating_mul(2));
        (side(content.0), side(content.1))
    }

    /// The margin in logical px at `scale` (a scale that is not one counts as 1). Multiplied by
    /// the same scale and rounded it gives the device px back exactly.
    pub(super) fn logical(self, scale: f32) -> f32 {
        let s = super::input::clean_scale(f64::from(scale));
        (f64::from(self.m) / f64::from(s)) as f32
    }

    /// The content's rectangle on the desktop, physical screen px, for a surface whose top-left
    /// corner is at `surface_at` (winit's `inner_position`) and whose size is `surface`: moved in
    /// by the margin, its size [`Inset::content`]'s. Saturates at the edges of `i32`.
    pub(super) fn on_screen(
        self,
        surface_at: (i32, i32),
        surface: (u32, u32),
    ) -> mdshared_app::sister::Rect {
        let m = i32::try_from(self.m).unwrap_or(i32::MAX);
        let (w, h) = self.content(surface);
        mdshared_app::sister::Rect {
            x: surface_at.0.saturating_add(m),
            y: surface_at.1.saturating_add(m),
            w,
            h,
        }
    }

    /// A pointer position winit reports (surface device px) as content logical px: negative or
    /// past the content's size on the resize band outside it.
    pub(super) fn pointer(self, x: f64, y: f64, scale: f32) -> (f32, f32) {
        let m = f64::from(self.m);
        logical(x - m, y - m, scale)
    }

    /// A content device rectangle `(x0, y0, x1, y1)` in surface device px, saturating.
    pub(super) fn to_surface(self, r: (u32, u32, u32, u32)) -> (u32, u32, u32, u32) {
        let m = self.m;
        (
            r.0.saturating_add(m),
            r.1.saturating_add(m),
            r.2.saturating_add(m),
            r.3.saturating_add(m),
        )
    }

    /// Whether winit's pointer at surface device px `(x, y)` is on the window: the content grown
    /// by the resize band of `scale` ([`crate::shadow::RESIZE_BAND`]), or anywhere when there is
    /// no margin (a drag held outside the window still reports there). The compositor already
    /// sends nothing from the rest of the margin on Wayland, and the input shape does on X11;
    /// this is the same rule, for a pointer that is reported there anyway.
    pub(super) fn takes_input(self, x: f64, y: f64, surface: (u32, u32), scale: f32) -> bool {
        if self.m == 0 {
            return true;
        }
        let s = f64::from(super::input::clean_scale(f64::from(scale)));
        let band = (f64::from(crate::shadow::RESIZE_BAND) * s).ceil() as u32;
        takes_input(x, y, surface.0, surface.1, self.m, band)
    }
}

/// The presses the host dropped because the pointer was on the shadow's margin, past the resize
/// band, where the window is not: the application was never told of them, so their releases are
/// dropped too. One bit a button, so two buttons are kept apart.
///
/// A dropped press is kept until its release, even when the window loses the keyboard first:
/// on X11 and Wayland the pointer grab that began with the press can still deliver the release
/// after the focus has gone, and the application must not get a release it was never told the
/// press of. A dropped press whose release never comes must not eat the release of a later
/// press the application was told of, so a press that is not dropped forgets the dropped press
/// of its own button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Swallowed(Held);

impl Swallowed {
    /// Whether the host drops a press (`pressed`) or release of `button`, and the record kept
    /// for the release to come. `pointer_out` is whether the pointer is on the margin.
    ///
    /// A press on the margin is dropped and remembered. A press anywhere else is passed on (to
    /// the application, or taken by the host for a resize from the edge) and forgets a dropped
    /// press of the same button, whose release must then have been lost. A release is dropped
    /// exactly when its button's press was, wherever the pointer is now; that forgets it. Every
    /// other release is passed on, the margin included: a drag that began on the content ends
    /// there.
    pub(super) fn drops(&mut self, pointer_out: bool, pressed: bool, button: Button) -> bool {
        match (pressed, pointer_out) {
            (true, true) => {
                self.0.press(button);
                true
            }
            (true, false) => {
                self.0.release(button);
                false
            }
            (false, _) => {
                let dropped = self.0.has(button);
                self.0.release(button);
                dropped
            }
        }
    }
}

/// Copies the content device rectangle `r` (x0, y0, x1, y1) of `src` (BGRA bytes, rows of
/// `stride` px) into `dst` (`0xAARRGGBB`, rows of `dst_stride` px) at offset `(m, m)`. With
/// `opaque` every pixel's alpha is set to 0xFF, which an ARGB surface needs (a pixel the painter
/// left at alpha 0 would be a hole in the window). Rows or columns that fall outside either
/// buffer are cut off.
pub(super) fn copy_inset(
    src: &[u8],
    stride: usize,
    dst: &mut [u32],
    dst_stride: usize,
    m: usize,
    r: (usize, usize, usize, usize),
    opaque: bool,
) {
    let (x0, y0, x1, y1) = r;
    let src_rows = src.len() / (stride * 4).max(1);
    let dst_rows = dst.len() / dst_stride.max(1);
    let x1 = x1.min(stride).min(dst_stride.saturating_sub(m));
    let y1 = y1.min(src_rows).min(dst_rows.saturating_sub(m));
    if x0 >= x1 {
        return;
    }
    let alpha = if opaque { 0xFF00_0000 } else { 0 };
    for y in y0..y1 {
        let from = &src[(y * stride + x0) * 4..(y * stride + x1) * 4];
        let at = (y + m) * dst_stride + m;
        let to = &mut dst[at + x0..at + x1];
        for (d, px) in to.iter_mut().zip(from.as_chunks::<4>().0) {
            *d = u32::from_le_bytes(*px) | alpha;
        }
    }
}

/// Whether the route attached (its [`crate::shadow::Shadow::kind`], `None` for none) is a client
/// route, whose margin the first size was grown by: any other answer takes the growth back.
#[cfg(all(target_os = "linux", feature = "host-shadow"))]
fn keeps_growth(kind: Option<&str>) -> bool {
    matches!(kind, Some("client" | "client-x11"))
}

/// The shadow of the host's window: [`crate::shadow::Shadow`] with the feature `host-shadow` on
/// Linux, nothing anywhere else (every answer then is the plain window's: no margin, no alpha).
#[derive(Default)]
pub(super) struct HostShadow {
    #[cfg(all(target_os = "linux", feature = "host-shadow"))]
    shadow: Option<crate::shadow::Shadow>,
    /// The window was made transparent for a client route ([`HostShadow::prepare`]), whether or
    /// not a shadow was attached after: its content must still be written opaque.
    transparent: bool,
}

impl HostShadow {
    /// The window's attributes for the route the host will take (transparent and grown by the
    /// margin on the client routes, Wayland and X11 alike, so the content opens at
    /// `Config::size`); unchanged without the feature or off Linux.
    ///
    /// Only the first size is grown. A size the application restores later
    /// (`place::set` with what `window_state::capture` measured) is the surface's already and
    /// goes to the window unchanged, so a saved size round-trips without growing.
    #[cfg_attr(
        not(all(target_os = "linux", feature = "host-shadow")),
        allow(unused_variables)
    )]
    pub(super) fn prepare(
        attrs: winit::window::WindowAttributes,
        corners: Corners,
        native_children: bool,
        gtk: bool,
        el: &winit::event_loop::ActiveEventLoop,
    ) -> winit::window::WindowAttributes {
        #[cfg(all(target_os = "linux", feature = "host-shadow"))]
        {
            let mode = host_mode(
                Mode::from_env(),
                native_children,
                x11_wm(native_children, gtk, el),
            );
            let (mut attrs, route) = crate::shadow::Shadow::prepare_route(attrs, mode, corners, el);
            // `prepare_route` grows the Wayland window already; it leaves X11's alone, where
            // the window manager takes the whole X window for the surface.
            if route == crate::shadow::RouteKind::ClientX11 {
                attrs.inner_size = crate::shadow::grown_by_margin(attrs.inner_size);
            }
            attrs
        }
        #[cfg(not(all(target_os = "linux", feature = "host-shadow")))]
        attrs
    }

    /// Attaches the shadow to the window just made with [`HostShadow::prepare`]'s attributes and
    /// sets its minimum content size (`min`, logical px) by the route. Nothing without the
    /// feature or off Linux, or when no route works there.
    #[cfg_attr(
        not(all(target_os = "linux", feature = "host-shadow")),
        allow(unused_variables)
    )]
    ///
    /// `transparent` is whether the attributes the window was made with were transparent
    /// (`WindowAttributes::transparent` after `prepare`). `grown_from` is the content size
    /// (logical px) when `prepare` grew the window by the margin: if no client route is
    /// attached after all (the X11 connection or SHAPE failed, or the window manager answered
    /// otherwise the second time), the window is asked for that size again, so the content does
    /// not open larger than `Config::size` by the margin.
    pub(super) fn attach(
        window: &winit::window::Window,
        corners: Corners,
        native_children: bool,
        gtk: bool,
        min: (f32, f32),
        transparent: bool,
        grown_from: Option<(f32, f32)>,
    ) -> HostShadow {
        #[cfg(all(target_os = "linux", feature = "host-shadow"))]
        {
            let x11 = x11_wm(native_children, gtk, window);
            let mode = host_mode(Mode::from_env(), native_children, x11);
            let shadow = crate::shadow::Shadow::attach_corners(window, mode, corners);
            if let Some(s) = &shadow {
                s.set_min_content_size(
                    window,
                    winit::dpi::LogicalSize::new(f64::from(min.0), f64::from(min.1)),
                );
            }
            if let Some((w, h)) = grown_from
                && !keeps_growth(shadow.as_ref().map(|s| s.kind()))
            {
                _ = window
                    .request_inner_size(winit::dpi::LogicalSize::new(f64::from(w), f64::from(h)));
            }
            HostShadow {
                shadow,
                transparent,
            }
        }
        #[cfg(not(all(target_os = "linux", feature = "host-shadow")))]
        HostShadow::default()
    }

    /// Whether the content must be written with alpha 0xFF: an ARGB surface
    /// ([`HostShadow::wants_alpha`]), or a window made transparent for a client route that then
    /// got no shadow (its X11 window is ARGB all the same). False everywhere else, where the
    /// present is the old copy.
    pub(super) fn opaque_copy(&self) -> bool {
        self.wants_alpha() || self.transparent
    }

    /// The margin in force.
    pub(super) fn inset(&self) -> Inset {
        #[cfg(all(target_os = "linux", feature = "host-shadow"))]
        if let Some(s) = &self.shadow {
            return Inset { m: s.margin() };
        }
        Inset::default()
    }

    /// Whether the window is maximized, tiled or fullscreen as the client route can tell
    /// ([`crate::shadow::Shadow::tiled`]). False without one.
    pub(super) fn tiled(&self) -> bool {
        #[cfg(all(target_os = "linux", feature = "host-shadow"))]
        if let Some(s) = &self.shadow {
            return s.tiled();
        }
        false
    }

    /// The margin and the corner radius in force, device px, for placing and clipping the
    /// window's X11 children (`Children::set_surface`): a child's content position is moved by
    /// the margin, and the child is cut to the content's rectangle rounded by the radius. The
    /// radius is 0 while the corners are square (maximized, tiled, fullscreen, or asked so).
    /// `(0, 0)` without a client route.
    pub(super) fn clip(&self) -> (u32, u32) {
        #[cfg(all(target_os = "linux", feature = "host-shadow"))]
        if let Some(s) = &self.shadow {
            return (s.margin(), s.corner_radius());
        }
        (0, 0)
    }

    /// Which route, for the log: `"client"`, `"client-x11"`, `"kwin"`, or `""` for none.
    #[cfg_attr(
        not(all(target_os = "linux", feature = "host-shadow")),
        allow(dead_code)
    )]
    pub(super) fn kind(&self) -> &'static str {
        #[cfg(all(target_os = "linux", feature = "host-shadow"))]
        if let Some(s) = &self.shadow {
            return s.kind();
        }
        ""
    }

    /// Whether the window's buffer carries alpha (the client routes): the content is then
    /// written with alpha 0xFF, and the margin around it is the shadow.
    pub(super) fn wants_alpha(&self) -> bool {
        #[cfg(all(target_os = "linux", feature = "host-shadow"))]
        if let Some(s) = &self.shadow {
            return s.wants_alpha();
        }
        false
    }

    /// Brings the shadow in line with the window after a resize, a change of scale or of focus.
    /// True when what the window shows changed (the margin, the look): redraw everything.
    #[cfg_attr(
        not(all(target_os = "linux", feature = "host-shadow")),
        allow(unused_variables)
    )]
    pub(super) fn update(&mut self, window: &winit::window::Window, active: bool) -> bool {
        #[cfg(all(target_os = "linux", feature = "host-shadow"))]
        if let Some(s) = &mut self.shadow {
            return s.update(window, window.scale_factor(), active);
        }
        false
    }

    /// After the content was copied into a surface buffer (`surface` device px, softbuffer's
    /// `age`): paints the shadow into the margin when it may be stale, and cuts the rounded
    /// corners out of the content rectangles copied (`copied`, content device px; `None`: all of
    /// it). `content` is the host's bitmap. True when the margin was painted: the whole surface
    /// is then damaged.
    #[cfg_attr(
        not(all(target_os = "linux", feature = "host-shadow")),
        allow(unused_variables)
    )]
    pub(super) fn after_copy(
        &mut self,
        buffer: &mut [u32],
        surface: (u32, u32),
        age: u8,
        content: &[u8],
        copied: Option<&[(usize, usize, usize, usize)]>,
    ) -> bool {
        #[cfg(all(target_os = "linux", feature = "host-shadow"))]
        if let Some(s) = &mut self.shadow {
            let painted = s.paint_frame(buffer, surface.0, surface.1, age);
            s.paint_corners(buffer, surface.0, surface.1, content, copied);
            return painted;
        }
        false
    }
}

#[cfg(test)]
#[path = "margin_tests.rs"]
mod tests;
