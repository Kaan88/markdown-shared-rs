//! Metrics and per-tab style overrides for [`super`].

use crate::gfx::{Rect, Rgb};
use crate::tokens::Sizes;

/// Height of the title row and of the command bar under it, logical px.
pub const TITLE_H: f32 = 40.0;
pub const BAR_H: f32 = 44.0;

pub const WIN_BTN_W: f32 = 46.0;
pub const TAB_MIN: f32 = 90.0;
pub const TAB_MAX: f32 = 220.0;
/// Tabs squeeze below `TAB_MIN` only when nothing else fits; under this they would be unusable.
pub const TAB_FLOOR: f32 = 36.0;
/// Where the tabs start, after the logo.
pub const TABS_X: f32 = 50.0;
/// macOS: the window keeps the system's title bar, transparent and under the title row
/// ([`crate::window::identify`]), so the system draws the close, minimise and zoom buttons at the
/// row's left, resizes the window, and gives it its shadow and corners. The application draws no
/// window buttons, no logo and no resize band of its own there, and starts the tabs at
/// [`TABS_LEFT`].
pub const NATIVE_FRAME: bool = cfg!(target_os = "macos");
/// Where the tabs start: after the logo, or on macOS after the system's three buttons.
pub const TABS_LEFT: f32 = if NATIVE_FRAME { 80.0 } else { TABS_X };
/// The new-tab button after the last tab, and the drag area kept free beside it.
pub const NEW_TAB_W: f32 = 34.0;
pub const DRAG_MIN: f32 = 56.0;

const DEFAULT_WIN_BTN_ICON: f32 = 10.0;
const DEFAULT_NEW_TAB_BTN: f32 = 30.0;
const DEFAULT_TAB_TOP_INSET: f32 = 6.0;
const DEFAULT_TAB_RADIUS: f32 = 8.0;
const DEFAULT_TAB_HOVER_RADIUS: f32 = 6.0;
const DEFAULT_CLOSE_RADIUS: f32 = 4.0;
const DEFAULT_NEW_TAB_RADIUS: f32 = 6.0;
const DEFAULT_TAB_TEXT_SIZE: f32 = 12.5;
const DEFAULT_TAB_ICON_SIZE: f32 = 13.0;
const DEFAULT_TAB_CLOSE_SIZE: f32 = 20.0;

fn positive(v: f32, fallback: f32) -> f32 {
    if v.is_finite() && v > 0.0 {
        v
    } else {
        fallback
    }
}

fn non_neg(v: f32, fallback: f32) -> f32 {
    if v.is_finite() && v >= 0.0 {
        v
    } else {
        fallback
    }
}

/// Sizes and corner radii for the title row, command bar, caption buttons and tab strip, in
/// logical pixels.
///
/// [`Metrics::DEFAULT`] (and [`Default::default`]) holds the toolkit's built-in constants
/// ([`TITLE_H`], [`BAR_H`], [`WIN_BTN_W`], [`TAB_MIN`], [`TAB_MAX`], [`TAB_FLOOR`], [`TABS_X`],
/// [`TABS_LEFT`], [`NEW_TAB_W`], [`DRAG_MIN`], and the default radii and icon sizes). Non-finite
/// or out-of-range values passed to the builders are ignored and keep the previous value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub(super) title_h: f32,
    pub(super) bar_h: f32,
    pub(super) win_btn_w: f32,
    pub(super) win_btn_icon: f32,
    pub(super) tab_min: f32,
    pub(super) tab_max: f32,
    pub(super) tab_floor: f32,
    pub(super) tabs_x: f32,
    pub(super) tabs_left: f32,
    pub(super) new_tab_w: f32,
    pub(super) new_tab_btn: f32,
    pub(super) drag_min: f32,
    pub(super) tab_top_inset: f32,
    pub(super) tab_radius: f32,
    pub(super) tab_hover_radius: f32,
    pub(super) close_radius: f32,
    pub(super) new_tab_radius: f32,
    pub(super) tab_text_size: f32,
    pub(super) tab_icon_size: f32,
    pub(super) tab_close_size: f32,
}

impl Metrics {
    /// The toolkit's built-in chrome sizes and radii.
    pub const DEFAULT: Metrics = Metrics {
        title_h: TITLE_H,
        bar_h: BAR_H,
        win_btn_w: WIN_BTN_W,
        win_btn_icon: DEFAULT_WIN_BTN_ICON,
        tab_min: TAB_MIN,
        tab_max: TAB_MAX,
        tab_floor: TAB_FLOOR,
        tabs_x: TABS_X,
        tabs_left: TABS_LEFT,
        new_tab_w: NEW_TAB_W,
        new_tab_btn: DEFAULT_NEW_TAB_BTN,
        drag_min: DRAG_MIN,
        tab_top_inset: DEFAULT_TAB_TOP_INSET,
        tab_radius: DEFAULT_TAB_RADIUS,
        tab_hover_radius: DEFAULT_TAB_HOVER_RADIUS,
        close_radius: DEFAULT_CLOSE_RADIUS,
        new_tab_radius: DEFAULT_NEW_TAB_RADIUS,
        tab_text_size: DEFAULT_TAB_TEXT_SIZE,
        tab_icon_size: DEFAULT_TAB_ICON_SIZE,
        tab_close_size: DEFAULT_TAB_CLOSE_SIZE,
    };

    /// Starts from [`Metrics::DEFAULT`].
    pub const fn new() -> Metrics {
        Metrics::DEFAULT
    }

    /// Builds chrome metrics from a [`crate::tokens::Sizes`], taking `tab_radius` from
    /// `sizes.radius_popup` and keeping chrome-only fields (`title_h`, `bar_h`, `win_btn_w`,
    /// `tab_min`, `tab_max`, `tab_floor`, `tabs_x`, `tabs_left`, `new_tab_w`, `drag_min`, etc.)
    /// at [`Metrics::DEFAULT`].
    ///
    /// `Metrics::from_sizes(&Sizes::DEFAULT)` equals [`Metrics::DEFAULT`].
    pub fn from_sizes(sizes: &Sizes) -> Metrics {
        Metrics::DEFAULT.with_sizes(sizes)
    }

    /// Applies the shared popup corner radius (`sizes.radius_popup`) to `tab_radius`, leaving
    /// chrome-only fields unchanged.
    pub fn with_sizes(self, sizes: &Sizes) -> Self {
        self.with_tab_radius(sizes.radius_popup)
    }

    /// Sets the title row height (must be finite and positive).
    pub fn with_title_h(mut self, title_h: f32) -> Self {
        self.title_h = positive(title_h, self.title_h);
        self
    }

    /// Sets the command bar height (must be finite and non-negative).
    pub fn with_bar_h(mut self, bar_h: f32) -> Self {
        self.bar_h = non_neg(bar_h, self.bar_h);
        self
    }

    /// Sets the width of each window caption button (must be finite and positive).
    pub fn with_win_btn_w(mut self, win_btn_w: f32) -> Self {
        self.win_btn_w = positive(win_btn_w, self.win_btn_w);
        self
    }

    /// Sets the icon size drawn inside a window caption button (must be finite and positive).
    pub fn with_win_btn_icon(mut self, win_btn_icon: f32) -> Self {
        self.win_btn_icon = positive(win_btn_icon, self.win_btn_icon);
        self
    }

    /// Sets the preferred minimum width of a tab (must be finite and positive).
    pub fn with_tab_min(mut self, tab_min: f32) -> Self {
        self.tab_min = positive(tab_min, self.tab_min);
        self
    }

    /// Sets the maximum width of a tab (must be finite and positive).
    pub fn with_tab_max(mut self, tab_max: f32) -> Self {
        self.tab_max = positive(tab_max, self.tab_max);
        self
    }

    /// Sets the crowded floor width of a tab (must be finite and positive).
    pub fn with_tab_floor(mut self, tab_floor: f32) -> Self {
        self.tab_floor = positive(tab_floor, self.tab_floor);
        self
    }

    /// Sets where the tab strip starts on non-macOS frames (must be finite and non-negative).
    pub fn with_tabs_x(mut self, tabs_x: f32) -> Self {
        self.tabs_x = non_neg(tabs_x, self.tabs_x);
        self
    }

    /// Sets where the tab strip starts for the current platform (must be finite and non-negative).
    pub fn with_tabs_left(mut self, tabs_left: f32) -> Self {
        self.tabs_left = non_neg(tabs_left, self.tabs_left);
        self
    }

    /// Sets the slot width reserved for the new-tab button (must be finite and non-negative).
    pub fn with_new_tab_w(mut self, new_tab_w: f32) -> Self {
        self.new_tab_w = non_neg(new_tab_w, self.new_tab_w);
        self
    }

    /// Sets the square size of the new-tab button hit box (must be finite and positive).
    pub fn with_new_tab_btn(mut self, new_tab_btn: f32) -> Self {
        self.new_tab_btn = positive(new_tab_btn, self.new_tab_btn);
        self
    }

    /// Sets the minimum empty drag area kept beside the tabs (must be finite and non-negative).
    pub fn with_drag_min(mut self, drag_min: f32) -> Self {
        self.drag_min = non_neg(drag_min, self.drag_min);
        self
    }

    /// Sets the inset from the top of the title row to the top of a tab (must be finite and
    /// non-negative).
    pub fn with_tab_top_inset(mut self, tab_top_inset: f32) -> Self {
        self.tab_top_inset = non_neg(tab_top_inset, self.tab_top_inset);
        self
    }

    /// Sets the corner radius of an active tab and its outward join curves (must be finite and
    /// non-negative).
    pub fn with_tab_radius(mut self, tab_radius: f32) -> Self {
        self.tab_radius = non_neg(tab_radius, self.tab_radius);
        self
    }

    /// Sets the corner radius of a hovered or dragged inactive tab (must be finite and
    /// non-negative).
    pub fn with_tab_hover_radius(mut self, tab_hover_radius: f32) -> Self {
        self.tab_hover_radius = non_neg(tab_hover_radius, self.tab_hover_radius);
        self
    }

    /// Sets the corner radius of a tab's close-button hover pill (must be finite and
    /// non-negative).
    pub fn with_close_radius(mut self, close_radius: f32) -> Self {
        self.close_radius = non_neg(close_radius, self.close_radius);
        self
    }

    /// Sets the corner radius of the new-tab button hover fill (must be finite and non-negative).
    pub fn with_new_tab_radius(mut self, new_tab_radius: f32) -> Self {
        self.new_tab_radius = non_neg(new_tab_radius, self.new_tab_radius);
        self
    }

    /// Sets the font size of tab labels (must be finite and positive).
    pub fn with_tab_text_size(mut self, tab_text_size: f32) -> Self {
        self.tab_text_size = positive(tab_text_size, self.tab_text_size);
        self
    }

    /// Sets the icon size drawn inside a tab (must be finite and positive).
    pub fn with_tab_icon_size(mut self, tab_icon_size: f32) -> Self {
        self.tab_icon_size = positive(tab_icon_size, self.tab_icon_size);
        self
    }

    /// Sets the square size of a tab's close button (must be finite and positive).
    pub fn with_tab_close_size(mut self, tab_close_size: f32) -> Self {
        self.tab_close_size = positive(tab_close_size, self.tab_close_size);
        self
    }

    /// Title row height.
    pub const fn title_h(&self) -> f32 {
        self.title_h
    }

    /// Command bar height.
    pub const fn bar_h(&self) -> f32 {
        self.bar_h
    }

    /// Caption button width.
    pub const fn win_btn_w(&self) -> f32 {
        self.win_btn_w
    }

    /// Caption button icon size.
    pub const fn win_btn_icon(&self) -> f32 {
        self.win_btn_icon
    }

    /// Preferred minimum tab width.
    pub const fn tab_min(&self) -> f32 {
        self.tab_min
    }

    /// Maximum tab width.
    pub const fn tab_max(&self) -> f32 {
        self.tab_max
    }

    /// Crowded floor tab width.
    pub const fn tab_floor(&self) -> f32 {
        self.tab_floor
    }

    /// Tab strip left edge on non-macOS frames.
    pub const fn tabs_x(&self) -> f32 {
        self.tabs_x
    }

    /// Tab strip left edge for the current platform.
    pub const fn tabs_left(&self) -> f32 {
        self.tabs_left
    }

    /// Slot width reserved for the new-tab button.
    pub const fn new_tab_w(&self) -> f32 {
        self.new_tab_w
    }

    /// Square size of the new-tab button hit box.
    pub const fn new_tab_btn(&self) -> f32 {
        self.new_tab_btn
    }

    /// Minimum empty drag width kept beside the tabs.
    pub const fn drag_min(&self) -> f32 {
        self.drag_min
    }

    /// Inset from the top of the title row to the top of a tab.
    pub const fn tab_top_inset(&self) -> f32 {
        self.tab_top_inset
    }

    /// Active tab corner and join-curve radius.
    pub const fn tab_radius(&self) -> f32 {
        self.tab_radius
    }

    /// Hovered or dragged inactive tab corner radius.
    pub const fn tab_hover_radius(&self) -> f32 {
        self.tab_hover_radius
    }

    /// Tab close button corner radius.
    pub const fn close_radius(&self) -> f32 {
        self.close_radius
    }

    /// New-tab button corner radius.
    pub const fn new_tab_radius(&self) -> f32 {
        self.new_tab_radius
    }

    /// Tab label font size.
    pub const fn tab_text_size(&self) -> f32 {
        self.tab_text_size
    }

    /// Tab icon size.
    pub const fn tab_icon_size(&self) -> f32 {
        self.tab_icon_size
    }

    /// Tab close button square size.
    pub const fn tab_close_size(&self) -> f32 {
        self.tab_close_size
    }

    /// The title row's rectangle for a window `width` logical px wide.
    pub fn title_rect(&self, width: f32) -> Rect {
        let w = if width.is_finite() {
            width.max(0.0)
        } else {
            0.0
        };
        Rect::new(0.0, 0.0, w, self.title_h)
    }

    /// The command bar's rectangle directly below the title row for a window `width` logical px
    /// wide.
    pub fn bar_rect(&self, width: f32) -> Rect {
        let w = if width.is_finite() {
            width.max(0.0)
        } else {
            0.0
        };
        Rect::new(0.0, self.title_h, w, self.bar_h)
    }
}

impl Default for Metrics {
    fn default() -> Metrics {
        Metrics::DEFAULT
    }
}

impl From<&Sizes> for Metrics {
    fn from(sizes: &Sizes) -> Metrics {
        Metrics::from_sizes(sizes)
    }
}

impl From<Sizes> for Metrics {
    fn from(sizes: Sizes) -> Metrics {
        Metrics::from_sizes(&sizes)
    }
}

/// Per-tab placement and look overrides for [`super::tab_rects_with`], [`super::draw_tab_with`]
/// and [`super::draw_tab_animated_with`] (roadmap CS5).
///
/// [`TabStyle::DEFAULT`] (and [`Default::default`]) matches [`super::draw_tab`]: placed at
/// `y = 0.0`, using [`crate::glyph::DOC`], showing a close or pin button when active, hovered or
/// pinned, and filling the active tab with `pal.bar` over `pal.title`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabStyle<'a> {
    pub(super) y: f32,
    pub(super) icon: Option<&'a str>,
    pub(super) icon_color: Option<Rgb>,
    pub(super) closable: bool,
    pub(super) active_fill: Option<Rgb>,
    pub(super) row_fill: Option<Rgb>,
}

impl<'a> TabStyle<'a> {
    /// The default tab placement and look, matching [`super::draw_tab`].
    pub const DEFAULT: TabStyle<'static> = TabStyle {
        y: 0.0,
        icon: None,
        icon_color: None,
        closable: true,
        active_fill: None,
        row_fill: None,
    };

    /// Starts from [`TabStyle::DEFAULT`].
    pub const fn new() -> TabStyle<'static> {
        TabStyle::DEFAULT
    }

    /// Places the top of the tab's row at `y` logical px instead of `0.0`. Non-finite values are
    /// ignored.
    pub fn with_y(mut self, y: f32) -> Self {
        if y.is_finite() {
            self.y = y;
        }
        self
    }

    /// Draws `glyph` as the tab's icon instead of [`crate::glyph::DOC`] when the tab is not
    /// missing.
    pub fn with_icon(mut self, glyph: &'a str) -> Self {
        self.icon = Some(glyph);
        self
    }

    /// Tints the tab's icon with `color` when the tab is not missing, instead of `pal.accent`
    /// (active) or `pal.muted` (inactive).
    pub fn with_icon_color(mut self, color: Rgb) -> Self {
        self.icon_color = Some(color);
        self
    }

    /// Controls whether the tab can show a close (or pin) button. When `false`, no close or pin
    /// button is drawn, [`super::TabDrawn::close`] is `None`, and the label uses the freed width.
    pub fn with_closable(mut self, closable: bool) -> Self {
        self.closable = closable;
        self
    }

    /// Fills the active tab and its outward bottom corners with `fill` instead of `pal.bar`.
    pub fn with_active_fill(mut self, fill: Rgb) -> Self {
        self.active_fill = Some(fill);
        self
    }

    /// Paints the outward corner cutouts beside an active tab with `fill`. Without it nothing is
    /// drawn there and the row shows as it is, whatever its colour, so a tab strip on another
    /// background does not need this. The paint is opaque: over frosted chrome or a hovered
    /// neighbour it shows as a small square beside the tab.
    pub fn with_row_fill(mut self, fill: Rgb) -> Self {
        self.row_fill = Some(fill);
        self
    }

    /// Top of the tab's row, in logical px.
    pub const fn y(&self) -> f32 {
        self.y
    }

    /// Chosen icon glyph, if any.
    pub const fn icon(&self) -> Option<&'a str> {
        self.icon
    }

    /// Chosen icon tint, if any.
    pub const fn icon_color(&self) -> Option<Rgb> {
        self.icon_color
    }

    /// Whether the tab may show a close or pin button.
    pub const fn closable(&self) -> bool {
        self.closable
    }

    /// Override fill for an active tab, if any.
    pub const fn active_fill(&self) -> Option<Rgb> {
        self.active_fill
    }

    /// Override row background fill for an active tab's outward corners, if any.
    pub const fn row_fill(&self) -> Option<Rgb> {
        self.row_fill
    }
}

impl Default for TabStyle<'_> {
    fn default() -> Self {
        TabStyle::DEFAULT
    }
}
