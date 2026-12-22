//! Frameless-window helpers that are pure functions of a pointer position and the window size.

use winit::window::ResizeDirection;

/// How close to the window edge a press resizes, in logical px. The window has no frame outside
/// its pixels to grab, so the band has to be wide enough to hit without aiming.
pub const EDGE: f32 = 8.0;
/// How far along an edge from a corner a press still resizes diagonally.
pub const CORNER: f32 = 20.0;

/// How wide the in-client resize band is on each side of a restored window, in logical px.
///
/// A side with `0.0` has no in-client band: an edge press inside the client area goes to the
/// content (a scrollbar, a button), while a pointer strictly outside the client area (`x < 0`,
/// `x >= w`, `y < 0`, `y >= h`) still hits that edge so an outer shadow margin keeps working.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResizeBand {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    /// How far along an active edge from a corner a press resizes diagonally.
    pub corner: f32,
}

impl ResizeBand {
    /// The full in-client band on every side ([`EDGE`], [`CORNER`]), matching [`edge_at`].
    pub const ALL: ResizeBand = ResizeBand {
        left: EDGE,
        right: EDGE,
        top: EDGE,
        bottom: EDGE,
        corner: CORNER,
    };

    /// Only the top edge inside the client area: for Windows when the invisible system sizing
    /// frame handles the left, right and bottom edges outside the visible window, leaving the top
    /// flush.
    pub const TOP_ONLY: ResizeBand = ResizeBand {
        left: 0.0,
        right: 0.0,
        top: EDGE,
        bottom: 0.0,
        corner: CORNER,
    };

    /// No in-client band on any side: for routes that already have an outer resize margin on all
    /// four sides (Linux `client-margin`), where points outside `[0, w) x [0, h)` still hit their
    /// edge.
    pub const OUTSIDE_ONLY: ResizeBand = ResizeBand {
        left: 0.0,
        right: 0.0,
        top: 0.0,
        bottom: 0.0,
        corner: CORNER,
    };

    /// The resize direction for a pointer at logical `(x, y)` in a `w` x `h` window under this
    /// band, or `None` when it is not on any edge or when any input is unusable (`w <= 0`,
    /// `h <= 0`, or non-finite). Non-finite or negative band widths count as `0.0`.
    pub fn edge_at(self, x: f32, y: f32, w: f32, h: f32) -> Option<ResizeDirection> {
        if !(x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0)
        {
            return None;
        }
        let clean = |v: f32| if v.is_finite() && v > 0.0 { v } else { 0.0 };
        let (bl, br, bt, bb, c) = (
            clean(self.left),
            clean(self.right),
            clean(self.top),
            clean(self.bottom),
            clean(self.corner),
        );
        let (on_l, on_r, on_t, on_b) = (x < bl, x >= w - br, y < bt, y >= h - bb);
        if !(on_l || on_r || on_t || on_b) {
            return None;
        }
        // On an active edge: being within `corner` of a perpendicular edge turns the resize
        // diagonal.
        let (near_l, near_r, near_t, near_b) = (x < c, x >= w - c, y < c, y >= h - c);
        let l = on_l || (near_l && (on_t || on_b));
        let r = on_r || (near_r && (on_t || on_b));
        let t = on_t || (near_t && (on_l || on_r));
        let b = on_b || (near_b && (on_l || on_r));
        Some(match (l, r, t, b) {
            (true, _, true, _) => ResizeDirection::NorthWest,
            (_, true, true, _) => ResizeDirection::NorthEast,
            (true, _, _, true) => ResizeDirection::SouthWest,
            (_, true, _, true) => ResizeDirection::SouthEast,
            (true, ..) => ResizeDirection::West,
            (_, true, ..) => ResizeDirection::East,
            (_, _, true, _) => ResizeDirection::North,
            (_, _, _, true) => ResizeDirection::South,
            _ => return None,
        })
    }
}

/// The resize direction for a pointer at logical `(x, y)` in a `w` x `h` window, or `None` when it
/// is not on the resize band. The caller returns `None` itself for maximized windows.
pub fn edge_at(x: f32, y: f32, w: f32, h: f32) -> Option<ResizeDirection> {
    if !(x < EDGE || x >= w - EDGE || y < EDGE || y >= h - EDGE) {
        return None;
    }
    // On an edge: the corner band along it turns the resize diagonal.
    let (l, r, t, b) = (x < CORNER, x >= w - CORNER, y < CORNER, y >= h - CORNER);
    let (l, r) = (l && (x < EDGE || t || b), r && (x >= w - EDGE || t || b));
    let (t, b) = (t && (y < EDGE || l || r), b && (y >= h - EDGE || l || r));
    Some(match (l, r, t, b) {
        (true, _, true, _) => ResizeDirection::NorthWest,
        (_, true, true, _) => ResizeDirection::NorthEast,
        (true, _, _, true) => ResizeDirection::SouthWest,
        (_, true, _, true) => ResizeDirection::SouthEast,
        (true, ..) => ResizeDirection::West,
        (_, true, ..) => ResizeDirection::East,
        (_, _, true, _) => ResizeDirection::North,
        (_, _, _, true) => ResizeDirection::South,
        _ => return None,
    })
}

/// Enables the invisible system sizing frame outside the left, right and bottom edges of an
/// undecorated restored window on Windows (`WM_NCCALCSIZE`), keeping the top flush and the
/// visible client rectangle at the same position and size.
///
/// With this enabled, Windows draws the left, right and bottom sizing borders transparent (with
/// the DWM shadow and rounded corners) and answers `WM_NCHITTEST` there as `HTLEFT`, `HTRIGHT`,
/// `HTBOTTOM` and the corners, so the caller can use [`ResizeBand::TOP_ONLY`] instead of stealing
/// the inner 8 px of scrollbars at the right and bottom edges. Maximized windows keep their
/// existing full work-area client rectangle with no outer band.
///
/// Returns `true` when the outer frame is active on `window`, and `false` off Windows or when the
/// handle is not a window of this thread. The window host calls this automatically.
pub fn enable_outer_resize(window: &winit::window::Window) -> bool {
    crate::snap::enable_outer_resize(window)
}

/// Whether [`enable_outer_resize`] is active on `window`. Always `false` off Windows.
pub fn has_outer_resize(window: &winit::window::Window) -> bool {
    crate::snap::has_outer_resize(window)
}

/// Gives the window the application's identity on Linux: the Wayland app id and the X11 `WM_CLASS`
/// (both `name`, which the desktop entry's `StartupWMClass` repeats, so the launcher's icon and
/// grouping match), and from `icon_png` the X11 window icon (`_NET_WM_ICON`; Wayland takes its icon
/// from the desktop entry). Call it on the attributes before `create_window`. On Windows and on
/// other systems the attributes come back unchanged. A PNG that does not decode is ignored.
#[cfg(target_os = "linux")]
pub fn identify(
    attrs: winit::window::WindowAttributes,
    name: &str,
    icon_png: Option<&[u8]>,
) -> winit::window::WindowAttributes {
    use winit::platform::wayland::WindowAttributesExtWayland;
    use winit::platform::x11::WindowAttributesExtX11;
    let mut attrs = WindowAttributesExtWayland::with_name(attrs, name, name);
    attrs = WindowAttributesExtX11::with_name(attrs, name, name);
    let icon = icon_png
        .and_then(mdshared_text::decode_png_rgba)
        .and_then(|(rgba, w, h)| winit::window::Icon::from_rgba(rgba, w, h).ok());
    attrs.with_window_icon(icon)
}

/// macOS: the window keeps the system's frame with the title bar made transparent and drawn over
/// the content (the title row is ours, under the system's close, minimise and zoom buttons at its
/// left; see `chrome::NATIVE_FRAME`), and no title text. The name and icon come from the bundle.
#[cfg(target_os = "macos")]
pub fn identify(
    attrs: winit::window::WindowAttributes,
    _name: &str,
    _icon_png: Option<&[u8]>,
) -> winit::window::WindowAttributes {
    use winit::platform::macos::WindowAttributesExtMacOS;
    attrs
        .with_decorations(true)
        .with_titlebar_transparent(true)
        .with_title_hidden(true)
        .with_fullsize_content_view(true)
}

/// See the Linux version: here the attributes are returned as they are.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn identify(
    attrs: winit::window::WindowAttributes,
    _name: &str,
    _icon_png: Option<&[u8]>,
) -> winit::window::WindowAttributes {
    attrs
}

/// What a window needs once it exists. macOS: input methods are on, so a dead key (Option+E,
/// then E) and the accent menu of a held key reach the text as `Ime::Commit`. Elsewhere nothing
/// yet: there they have not been tried.
pub fn created(window: &winit::window::Window) {
    #[cfg(target_os = "macos")]
    window.set_ime_allowed(true);
    #[cfg(not(target_os = "macos"))]
    let _ = window;
}

/// What a double click on the title row does: maximize (zoom on a Mac) or restore, minimise, or
/// nothing. macOS has the setting (Desktop & Dock, "Double-click a window's title bar to");
/// elsewhere it is always maximize.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleDoubleClick {
    Maximize,
    Minimize,
    Nothing,
}

impl TitleDoubleClick {
    /// The system's choice, from the global `AppleActionOnDoubleClick` on macOS ("Maximize",
    /// "Minimize", "None"; unset is Maximize, the default).
    pub fn system() -> TitleDoubleClick {
        #[cfg(target_os = "macos")]
        {
            use objc2_foundation::{NSString, NSUserDefaults};
            let value = NSUserDefaults::standardUserDefaults()
                .stringForKey(&NSString::from_str("AppleActionOnDoubleClick"))
                .map(|v| v.to_string());
            Self::from_setting(value.as_deref())
        }
        #[cfg(not(target_os = "macos"))]
        TitleDoubleClick::Maximize
    }

    /// The action a value of `AppleActionOnDoubleClick` names.
    pub fn from_setting(value: Option<&str>) -> TitleDoubleClick {
        match value {
            Some(v) if v.eq_ignore_ascii_case("minimize") => TitleDoubleClick::Minimize,
            Some(v) if v.eq_ignore_ascii_case("none") => TitleDoubleClick::Nothing,
            _ => TitleDoubleClick::Maximize,
        }
    }
}

/// Does what a double click on the title row does ([`TitleDoubleClick::system`]).
pub fn title_double_click(window: &winit::window::Window) {
    match TitleDoubleClick::system() {
        TitleDoubleClick::Maximize => window.set_maximized(!window.is_maximized()),
        TitleDoubleClick::Minimize => window.set_minimized(true),
        TitleDoubleClick::Nothing => {}
    }
}

/// macOS: the dot in the window's close button that says a document has unsaved changes (and
/// makes the system ask before the window closes with a gesture of its own). Nothing elsewhere.
pub fn set_edited(window: &winit::window::Window, edited: bool) {
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::WindowExtMacOS;
        window.set_document_edited(edited);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (window, edited);
}

/// A trackpad pinch turned into zoom steps: winit gives the pinch in small deltas (+0.01 is 1 %
/// larger), which add up until they make a step of [`PinchZoom::STEP`] either way. A pinch that
/// ends drops what was left over.
#[derive(Clone, Copy, Debug, Default)]
pub struct PinchZoom {
    sum: f64,
}

impl PinchZoom {
    /// The pinch that makes one zoom step.
    pub const STEP: f64 = 0.08;

    /// Adds a pinch delta; the whole zoom steps it completes, positive to zoom in.
    pub fn add(&mut self, delta: f64) -> i32 {
        if !delta.is_finite() {
            return 0;
        }
        self.sum += delta;
        let steps = (self.sum / Self::STEP).trunc();
        self.sum -= steps * Self::STEP;
        steps as i32
    }

    /// The pinch ended or was cancelled.
    pub fn end(&mut self) {
        self.sum = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pinch_makes_whole_steps_and_keeps_the_rest() {
        let mut p = PinchZoom::default();
        assert_eq!(p.add(0.05), 0);
        assert_eq!(p.add(0.05), 1, "0.10 is one step and 0.02 left");
        assert_eq!(p.add(0.15), 2);
        assert_eq!(p.add(-0.2), -2);
        p.end();
        assert_eq!(p.add(-0.07), 0);
        assert_eq!(p.add(f64::NAN), 0);
    }

    #[test]
    fn the_title_double_click_setting() {
        use TitleDoubleClick::*;
        assert_eq!(TitleDoubleClick::from_setting(None), Maximize);
        assert_eq!(TitleDoubleClick::from_setting(Some("Maximize")), Maximize);
        assert_eq!(TitleDoubleClick::from_setting(Some("Minimize")), Minimize);
        assert_eq!(TitleDoubleClick::from_setting(Some("None")), Nothing);
        assert_eq!(TitleDoubleClick::from_setting(Some("bogus")), Maximize);
    }

    #[test]
    fn bands() {
        let (w, h) = (800.0, 600.0);
        assert_eq!(edge_at(400.0, 300.0, w, h), None);
        assert_eq!(edge_at(2.0, 300.0, w, h), Some(ResizeDirection::West));
        assert_eq!(edge_at(798.0, 300.0, w, h), Some(ResizeDirection::East));
        assert_eq!(edge_at(400.0, 1.0, w, h), Some(ResizeDirection::North));
        assert_eq!(edge_at(400.0, 599.0, w, h), Some(ResizeDirection::South));
        assert_eq!(edge_at(2.0, 2.0, w, h), Some(ResizeDirection::NorthWest));
        assert_eq!(edge_at(15.0, 2.0, w, h), Some(ResizeDirection::NorthWest));
        assert_eq!(
            edge_at(795.0, 595.0, w, h),
            Some(ResizeDirection::SouthEast)
        );
        assert_eq!(edge_at(25.0, 2.0, w, h), Some(ResizeDirection::North));
        assert_eq!(edge_at(12.0, 300.0, w, h), None);
    }

    #[test]
    fn resize_band_all_matches_edge_at_across_the_whole_window() {
        let (w, h) = (800.0, 600.0);
        let xs = [
            -5.0, 0.0, 2.0, 7.9, 8.0, 15.0, 19.9, 20.0, 400.0, 779.9, 780.0, 791.9, 792.0, 798.0,
            799.9, 800.0, 805.0,
        ];
        let ys = [
            -5.0, 0.0, 2.0, 7.9, 8.0, 15.0, 19.9, 20.0, 300.0, 579.9, 580.0, 591.9, 592.0, 598.0,
            599.9, 600.0, 605.0,
        ];
        for x in xs {
            for y in ys {
                assert_eq!(
                    ResizeBand::ALL.edge_at(x, y, w, h),
                    edge_at(x, y, w, h),
                    "at ({x}, {y})"
                );
            }
        }
    }

    #[test]
    fn resize_band_top_only_leaves_left_right_and_bottom_to_content() {
        let (w, h) = (800.0, 600.0);
        let b = ResizeBand::TOP_ONLY;
        // Right-edge scrollbar, bottom-edge scrollbar, left edge, and bottom corners stay client.
        assert_eq!(b.edge_at(799.0, 300.0, w, h), None);
        assert_eq!(b.edge_at(795.0, 300.0, w, h), None);
        assert_eq!(b.edge_at(400.0, 599.0, w, h), None);
        assert_eq!(b.edge_at(799.0, 599.0, w, h), None);
        assert_eq!(b.edge_at(0.0, 300.0, w, h), None);
        assert_eq!(b.edge_at(0.0, 599.0, w, h), None);
        // Right edge below the top band (e.g. a close button) is not stolen.
        assert_eq!(b.edge_at(799.0, 12.0, w, h), None);
        // Top edge and its two corners still resize.
        assert_eq!(b.edge_at(400.0, 3.0, w, h), Some(ResizeDirection::North));
        assert_eq!(b.edge_at(10.0, 3.0, w, h), Some(ResizeDirection::NorthWest));
        assert_eq!(
            b.edge_at(790.0, 3.0, w, h),
            Some(ResizeDirection::NorthEast)
        );
        assert_eq!(b.edge_at(400.0, 8.0, w, h), None);
    }

    #[test]
    fn resize_band_outside_only_leaves_the_whole_client_area_to_content() {
        let (w, h) = (800.0, 600.0);
        let b = ResizeBand::OUTSIDE_ONLY;
        // Every point inside the content rectangle goes to content.
        for (x, y) in [
            (0.0, 0.0),
            (799.9, 0.0),
            (0.0, 599.9),
            (799.9, 599.9),
            (799.0, 300.0),
            (400.0, 599.0),
            (400.0, 1.0),
        ] {
            assert_eq!(b.edge_at(x, y, w, h), None, "inside at ({x}, {y})");
        }
        // Points on the outer margin still hit their edges and corners.
        assert_eq!(b.edge_at(-3.0, 300.0, w, h), Some(ResizeDirection::West));
        assert_eq!(b.edge_at(803.0, 300.0, w, h), Some(ResizeDirection::East));
        assert_eq!(b.edge_at(400.0, -3.0, w, h), Some(ResizeDirection::North));
        assert_eq!(b.edge_at(400.0, 603.0, w, h), Some(ResizeDirection::South));
        assert_eq!(
            b.edge_at(-3.0, -3.0, w, h),
            Some(ResizeDirection::NorthWest)
        );
        assert_eq!(
            b.edge_at(803.0, 10.0, w, h),
            Some(ResizeDirection::NorthEast)
        );
        assert_eq!(
            b.edge_at(10.0, 603.0, w, h),
            Some(ResizeDirection::SouthWest)
        );
        assert_eq!(
            b.edge_at(803.0, 603.0, w, h),
            Some(ResizeDirection::SouthEast)
        );
    }

    #[test]
    fn resize_band_rejects_nonsense_without_panicking() {
        let b = ResizeBand::ALL;
        assert_eq!(b.edge_at(f32::NAN, 1.0, 800.0, 600.0), None);
        assert_eq!(b.edge_at(1.0, f32::INFINITY, 800.0, 600.0), None);
        assert_eq!(b.edge_at(1.0, 1.0, 0.0, 600.0), None);
        assert_eq!(b.edge_at(1.0, 1.0, 800.0, -10.0), None);
        assert_eq!(b.edge_at(1.0, 1.0, f32::NAN, 600.0), None);
        let messy = ResizeBand {
            left: f32::NAN,
            right: -5.0,
            top: f32::INFINITY,
            bottom: 0.0,
            corner: f32::NAN,
        };
        assert_eq!(messy.edge_at(1.0, 1.0, 800.0, 600.0), None);
        assert_eq!(
            messy.edge_at(-1.0, 300.0, 800.0, 600.0),
            Some(ResizeDirection::West)
        );
    }
}
