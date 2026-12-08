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
//! 0 and the two rectangles are one (the forced X11 client route keeps its margin when maximized,
//! off screen, and only squares the corners). winit's own events and window, which the
//! application can still reach (`App::raw`, `Cx::window`), stay in surface coordinates.
//!
//! **Which route.** The host's policy is [`host_mode`]: the environment's [`Mode`] (`MD_SHADOW`,
//! see [`Mode::from_env`]), turned to KWin's protocol alone when the window manages native
//! children (a child window placed in content coordinates would land `m` px off on a margin),
//! handed to [`shadow::Shadow::prepare_corners`](crate::shadow::Shadow::prepare_corners) and
//! `attach_corners` with the config's corners, which decide by
//! [`shadow::decide`](crate::shadow::decide). `route` (tests only) composes the same two steps,
//! so the route table can be tested without a display.
//! So without `client-margin` KDE on Wayland gets KWin's shadow with square corners, and with it
//! the margin, rounded. `MDSHARED_NO_SHADOW` turns every route off ([`crate::shadow`] reads it).
//!
//! Deliberately not here: the shadow without the feature `host-shadow` (the host then opens the
//! window exactly as before, on every system); a shadow on Windows or macOS, which the system
//! draws; a client margin around a window with native children (above); a backdrop off Windows.

use crate::corners::Corners;
use crate::shadow::{Mode, takes_input};
#[cfg(test)]
use crate::shadow::{RouteKind, Session};

use super::Button;
use super::input::{Held, logical};

/// The mode the host hands [`crate::shadow`]: `env` (normally [`Mode::from_env`]), except that a
/// window managing native children may only use KWin's protocol, which draws outside the window
/// and leaves its coordinates alone. `None` stays `None`.
#[cfg_attr(
    not(all(target_os = "linux", feature = "host-shadow")),
    allow(dead_code)
)]
pub(super) fn host_mode(env: Mode, native_children: bool) -> Mode {
    match (env, native_children) {
        (Mode::None, _) => Mode::None,
        (_, true) => Mode::Kwin,
        (mode, false) => mode,
    }
}

/// The route the host's window takes, for tests and the docs: [`host_mode`], then
/// [`shadow::decide`](crate::shadow::decide) with `corners` (anything but square wants the client
/// margin, which can cut them). `client_built` is [`crate::shadow::CLIENT_ROUTE_BUILT`], `session`
/// and `kwin` what the display says.
#[cfg(test)]
pub(super) fn route(
    env: Mode,
    native_children: bool,
    corners: Corners,
    client_built: bool,
    session: Session,
    kwin: bool,
) -> RouteKind {
    crate::shadow::decide(
        host_mode(env, native_children),
        client_built,
        session,
        kwin,
        corners != Corners::Square,
    )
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
    /// margin on the client route); unchanged without the feature or off Linux.
    #[cfg_attr(
        not(all(target_os = "linux", feature = "host-shadow")),
        allow(unused_variables)
    )]
    pub(super) fn prepare(
        attrs: winit::window::WindowAttributes,
        corners: Corners,
        native_children: bool,
        el: &winit::event_loop::ActiveEventLoop,
    ) -> winit::window::WindowAttributes {
        #[cfg(all(target_os = "linux", feature = "host-shadow"))]
        {
            let mode = host_mode(Mode::from_env(), native_children);
            crate::shadow::Shadow::prepare_corners(attrs, mode, corners, el)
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
    /// (`WindowAttributes::transparent` after `prepare`).
    pub(super) fn attach(
        window: &winit::window::Window,
        corners: Corners,
        native_children: bool,
        min: (f32, f32),
        transparent: bool,
    ) -> HostShadow {
        #[cfg(all(target_os = "linux", feature = "host-shadow"))]
        {
            let mode = host_mode(Mode::from_env(), native_children);
            let shadow = crate::shadow::Shadow::attach_corners(window, mode, corners);
            if let Some(s) = &shadow {
                s.set_min_content_size(
                    window,
                    winit::dpi::LogicalSize::new(f64::from(min.0), f64::from(min.1)),
                );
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
