//! A breadcrumb path bar: clickable path segments with per-segment dropdown menus, middle
//! collapsing or horizontal scrolling when narrow, optional Up and Star (favourite) buttons,
//! inline text editing with asynchronous completions, an optional extra action row, and a
//! status/error message line under the field (roadmap L6).
//!
//! Built to serve both local file managers (such as `mdfile`) and remote/multi-pane browsers
//! (such as `Inbound` over SFTP, WebDAV and S3):
//!
//! - **Generic segments.** The caller supplies `(label, key)` segments ([`Segment<K>`]) and a
//!   [`Separator`] style (`Chevron`, `Slash`, `Backslash` or `Arrow`). Nothing in [`PathBar`]
//!   assumes a local filesystem or Windows drive letters. Local callers may optionally build
//!   segments with [`segments_from_path`] and [`edit_text_from_path`], which normalize Windows
//!   verbatim prefixes via [`mdshared_app::paths`].
//! - **Per-segment hit rectangles.** [`Layout::visible_segments`], [`Layout::segment_rect`] and
//!   [`Layout::segment_at`] expose every visible segment's rectangle (empty in edit mode) so a
//!   caller can also use each segment as a drag-and-drop target (with [`DrawLook::drop_target`]).
//! - **Generation-tracked async menus.** Clicking a segment's chevron (or pressing Down /
//!   Alt+Down on a focused segment) opens the menu in a loading state and emits
//!   [`Event::ChevronOpened`] carrying a [`RequestId`]. [`PathBar::set_menu_items`] and
//!   [`PathBar::set_menu_failed`] take the current [`Layout`] and that [`RequestId`], reconciling
//!   first so replies for vanished anchors, stale requests, or duplicates are always rejected.
//! - **Frame lifecycle.** Each frame:
//!   ```ignore
//!   // 1. Lay out and reconcile focus/popups against the current rectangle.
//!   let layout = bar.layout_mut(&mut painter, bar_rect);
//!   // 2. Deliver any async worker replies against `layout`.
//!   bar.set_menu_items(&layout, req, items);
//!   // 3. Draw the bar, then draw any open popup last.
//!   draw_pathbar(&mut painter, pal, &layout, &mut bar, look, caret_on);
//!   draw_pathbar_popup(&mut painter, pal, &layout, &mut bar, window_rect);
//!   ```
//!   (Callers holding only `&PathBar` may use [`PathBar::layout`] / [`PathBar::layout_with`] and
//!   call [`PathBar::reconcile`] explicitly; input methods and `set_menu_*` also reconcile.)
//! - **Collapse or scroll.** [`Overflow::CollapseMiddle`] (default) folds middle segments into a
//!   `"…"` menu button ([`Event::OverflowOpened`]), falling back to an overflow-only button
//!   listing every segment when very narrow; [`Overflow::Scroll`] keeps all segments at full width
//!   in a horizontally scrollable strip with explicit leading/trailing overflow indicators.
//! - **Space reporting.** By default the bar fills its given rectangle (`remaining_rect` is empty;
//!   call [`PathBar::preferred_width`] first to measure-then-layout). With
//!   [`PathBar::with_fit_content`] enabled, the bar constrains its painted frame (including Up and
//!   Star) to its content width in breadcrumb mode and returns the genuinely unused adjacent area
//!   as [`Layout::remaining_rect`], guaranteed never to overlap any bar control.
//! - **Inline editing and async completions.** Clicking the empty space after the segments, or
//!   calling [`PathBar::begin_edit`], switches the bar to a [`TextField`] with the whole path
//!   selected and emits [`Event::EditBegan`] (calling `begin_edit` again while already editing
//!   selects the current draft without replacing it). Every edit invalidates stale completions and
//!   allocates a fresh [`PathBar::completion_request`] token for [`PathBar::set_completions`].
//!   IME preedits are preserved across Enter/Escape (first Escape cancels composition, second
//!   cancels edit mode).
//! - **Optional Up and Star.** Both are off by default ([`PathBar::with_up`],
//!   [`PathBar::with_star`]). Star left-click toggles ([`Event::StarToggled`]); Star right-click,
//!   Shift+F10 or [`PathBar::menu_key`] emits [`Event::StarMenuRequested`].
//!
//! Deliberately not here: parsing or validating path strings (the caller handles
//! [`Event::Submitted`]), reading directories or remote servers, opening the Star right-click
//! flyout, window-level Tab order (`focus::Focus`), tooltips (`tooltip::Tooltip`), and
//! drag-and-drop initiation (`dnd`).

use crate::controls::field;
use crate::tokens::Sizes;

#[cfg(feature = "a11y")]
mod a11y;
mod activate;
mod draw;
mod input;
mod layout;
mod model;
mod popup;
mod scroll_layout;

#[cfg(feature = "a11y")]
pub use a11y::{A11yTarget, PathBarNodes};
pub use draw::{DrawLook, draw_pathbar, draw_pathbar_blinking, draw_pathbar_popup};
pub use layout::{Hit, Layout, SegmentLayout};
pub use model::{PathBar, edit_text_from_path, segments_from_path};

/// Default height of the path bar, in logical px (matches [`crate::controls::field::HEIGHT`]).
pub const HEIGHT: f32 = field::HEIGHT;
/// Preferred height of a breadcrumb segment pill inside the bar, in logical px.
pub const SEGMENT_H: f32 = 24.0;
/// Horizontal padding on each side of a segment's label, in logical px.
pub const SEGMENT_PAD: f32 = 8.0;
/// Size of an optional leading glyph inside a segment, in logical px.
pub const SEGMENT_ICON: f32 = 14.0;
/// Gap between a segment's leading icon and its label, in logical px.
pub const ICON_GAP: f32 = 5.0;
/// Minimum width of a segment button (also used as the floor when eliding), in logical px.
pub const MIN_SEGMENT_W: f32 = 22.0;
/// Width of a clickable chevron separator button, in logical px.
pub const CHEVRON_W: f32 = 18.0;
/// Width of a passive separator (`Slash`, `Backslash`, `Arrow`) or the separator after `"…"`.
pub const SEPARATOR_W: f32 = 14.0;
/// Width of the `"…"` overflow button, in logical px.
pub const OVERFLOW_W: f32 = 24.0;
/// Width of each leading/trailing overflow indicator button in [`Overflow::Scroll`] mode.
pub const SCROLL_BTN_W: f32 = 18.0;
/// Width of the optional Up button at the left of the bar, in logical px.
pub const UP_W: f32 = 28.0;
/// Width of the optional Star button at the right of the bar frame, in logical px.
pub const STAR_W: f32 = 28.0;
/// Gap between the optional Up button and the path bar frame, in logical px.
pub const BUTTON_GAP: f32 = 4.0;
/// Horizontal padding inside the left and right edges of the breadcrumb strip, in logical px.
pub const BAR_PAD: f32 = 4.0;
/// Gap between the bar and a popup menu or completion list, in logical px.
pub const MENU_GAP: f32 = crate::combo::MENU_GAP;
/// Height of the message band under the field, in logical px.
pub const MESSAGE_H: f32 = field::ERROR_H;
/// Text size of the message line under the field, in logical px.
pub const MESSAGE_TEXT: f32 = field::ERROR_TEXT;
/// Default text size for segments and the edit field, in logical px.
pub const TEXT: f32 = Sizes::DEFAULT.text;
/// Corner radius of the outer bar frame, in logical px.
pub const RADIUS: f32 = Sizes::DEFAULT.radius;
/// Corner radius of inner segment, chevron and overflow pills, in logical px.
pub const SEGMENT_RADIUS: f32 = 3.5;

/// Opaque, monotonically increasing generation token for asynchronous chevron menus and
/// completion requests. Prevents late or duplicate worker responses from overwriting newer state.
///
/// Each [`PathBar`] allocates its own `RequestId` sequence starting at `1`; multi-pane
/// applications (such as `Inbound`) should correlate asynchronous worker replies by
/// `(pane_id, RequestId)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RequestId(pub(crate) u64);

impl RequestId {
    /// Raw numeric identifier, useful for logging or correlating worker jobs.
    pub fn raw(self) -> u64 {
        self.0
    }
}

/// One breadcrumb segment: a display label and an opaque caller key `K`.
///
/// Build with [`Segment::new`] (or `Segment::from((label, key))`). `PathBar` never parses or
/// interprets `key`; it returns it verbatim in [`Event::SegmentActivated`],
/// [`Event::ChevronOpened`] and [`Event::MenuItemChosen`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Segment<K> {
    /// Text shown on the segment button.
    pub label: String,
    /// Opaque caller key identifying this location (e.g. `PathBuf`, remote URI, bucket prefix).
    pub key: K,
    /// Optional leading icon from [`crate::glyph`] (e.g. `glyph::DRIVE` or `glyph::GLOBE`).
    pub icon: Option<&'static str>,
    /// Optional accessible name when different from `label`.
    pub spoken: Option<String>,
}

impl<K> Segment<K> {
    /// A segment with `label` and opaque `key`, no icon and no separate spoken name.
    pub fn new(label: impl Into<String>, key: K) -> Segment<K> {
        Segment {
            label: label.into(),
            key,
            icon: None,
            spoken: None,
        }
    }

    /// Adds a leading glyph from [`crate::glyph`]. An empty string clears the icon.
    pub fn with_icon(mut self, glyph: &'static str) -> Self {
        self.icon = (!glyph.is_empty()).then_some(glyph);
        self
    }

    /// Sets the name announced by a screen reader when it differs from `label`.
    pub fn with_spoken(mut self, spoken: impl Into<String>) -> Self {
        let s = spoken.into();
        self.spoken = (!s.is_empty()).then_some(s);
        self
    }

    /// The name a screen reader speaks for this segment (`spoken`, falling back to `label`).
    pub fn spoken_name(&self) -> &str {
        self.spoken.as_deref().unwrap_or(&self.label)
    }
}

impl<S: Into<String>, K> From<(S, K)> for Segment<K> {
    fn from((label, key): (S, K)) -> Segment<K> {
        Segment::new(label, key)
    }
}

/// How consecutive segments are separated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Separator {
    /// A clickable chevron button (`>` / `v` while open) that emits [`Event::ChevronOpened`]
    /// and displays an asynchronously populated menu of child/sibling locations.
    #[default]
    Chevron,
    /// A passive forward slash (`/`) between segments.
    Slash,
    /// A passive backslash (`\`) between segments.
    Backslash,
    /// A passive right-pointing chevron (`>`) between segments with no menu button.
    Arrow,
}

/// How [`PathBar`] handles segments wider than its available width.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Overflow {
    /// Collapse middle segments into a clickable `"…"` button that opens a menu of the hidden
    /// segments, keeping the root and trailing segments visible when space allows.
    #[default]
    CollapseMiddle,
    /// Keep every segment at its full width inside a horizontally scrollable strip with explicit
    /// leading/trailing overflow indicators.
    Scroll,
}

/// One completion suggestion shown in the dropdown while editing.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Completion {
    /// Label displayed in the completion list.
    pub label: String,
    /// Text placed in the edit field when accepted with Tab or submitted with Enter/click.
    /// Defaults to `label` when built with [`Completion::new`].
    pub value: String,
    /// Optional muted detail shown at the right edge of the row.
    pub detail: String,
    /// Optional icon from [`crate::glyph`].
    pub icon: &'static str,
}

impl Completion {
    /// A completion whose display label and accepted value are both `label`.
    pub fn new(label: impl Into<String>) -> Completion {
        let label = label.into();
        let value = label.clone();
        Completion {
            label,
            value,
            detail: String::new(),
            icon: "",
        }
    }

    /// Sets a distinct value placed in the field when this completion is accepted.
    pub fn with_value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }

    /// Sets the muted secondary text shown at the right of the row.
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    /// Sets a leading icon from [`crate::glyph`].
    pub fn with_icon(mut self, icon: &'static str) -> Self {
        self.icon = icon;
        self
    }
}

/// One explicit extra action row shown at the bottom of the completion popup (for example
/// `"Search for 'notes'"`). Cleared automatically on the next text change so stale queries are
/// never shown or activated.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ExtraRow {
    /// Label drawn on the row.
    pub label: String,
    /// Payload emitted in [`Event::ExtraRowActivated`]. When empty, the current edit text is
    /// emitted instead.
    pub value: String,
    /// Optional icon from [`crate::glyph`] (such as [`crate::glyph::SEARCH`]).
    pub icon: &'static str,
    /// Optional muted hint shown at the right of the row.
    pub hint: String,
}

impl ExtraRow {
    /// An extra row showing `label`. Choosing it emits [`Event::ExtraRowActivated`] with the
    /// field's current text unless [`Self::with_value`] overrides it.
    pub fn new(label: impl Into<String>) -> ExtraRow {
        ExtraRow {
            label: label.into(),
            value: String::new(),
            icon: "",
            hint: String::new(),
        }
    }

    /// Sets the payload carried by [`Event::ExtraRowActivated`].
    pub fn with_value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }

    /// Sets a leading icon from [`crate::glyph`].
    pub fn with_icon(mut self, icon: &'static str) -> Self {
        self.icon = icon;
        self
    }

    /// Sets a muted hint shown at the right of the row.
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }
}

/// Visual tone of the message line drawn under the edit field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum MessageTone {
    /// An error (e.g. `"No such folder"`): danger border and error ink with a warning icon.
    #[default]
    Error,
    /// Informational note: muted ink with an info icon, normal border.
    Info,
}

/// Localisable words for buttons, placeholders and accessible names.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Labels {
    /// Accessible name of the optional Up button.
    pub up: String,
    /// Accessible name of the optional Star button when not starred.
    pub star: String,
    /// Accessible name of the optional Star button when starred.
    pub starred: String,
    /// Accessible name of the `"…"` overflow button.
    pub overflow: String,
    /// Suffix used for a segment's chevron button accessible name (e.g. `"Projects: subfolders"`).
    pub chevron: String,
    /// Accessible name of the inline edit text field.
    pub field: String,
    /// Disabled placeholder row shown in a chevron menu while items are loading.
    pub loading: String,
    /// Disabled placeholder row shown in a chevron menu when the app supplies an empty list.
    pub empty: String,
    /// Accessible name of the leading scroll button in [`Overflow::Scroll`] mode.
    pub scroll_left: String,
    /// Accessible name of the trailing scroll button in [`Overflow::Scroll`] mode.
    pub scroll_right: String,
}

impl Labels {
    /// Default English labels.
    pub fn english() -> Labels {
        Labels {
            up: "Up".into(),
            star: "Add to favourites".into(),
            starred: "Remove from favourites".into(),
            overflow: "Hidden path segments".into(),
            chevron: "subfolders".into(),
            field: "Path".into(),
            loading: "Loading…".into(),
            empty: "No items".into(),
            scroll_left: "Scroll path left".into(),
            scroll_right: "Scroll path right".into(),
        }
    }
}

impl Default for Labels {
    fn default() -> Labels {
        Labels::english()
    }
}

/// Which control inside the breadcrumb bar holds keyboard focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FocusTarget {
    /// The optional Up button.
    Up,
    /// The leading scroll button in [`Overflow::Scroll`] mode.
    ScrollLeft,
    /// The `"…"` overflow button.
    Overflow,
    /// Breadcrumb segment at `usize` (index into [`PathBar::segments`]).
    Segment(usize),
    /// The trailing scroll button in [`Overflow::Scroll`] mode.
    ScrollRight,
    /// The optional Star toggle button.
    Star,
}

/// Application-level events emitted by [`PathBar`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event<K, M = String> {
    /// A breadcrumb segment was activated (clicked, Enter/Space, or chosen from the `"…"`
    /// overflow menu).
    SegmentActivated(K),
    /// The chevron menu for segment `K` opened in a pending state with generation token
    /// [`RequestId`]. Populate it asynchronously with [`PathBar::set_menu_items`] or
    /// [`PathBar::set_menu_failed`] passing this token.
    ChevronOpened(K, RequestId),
    /// An item `M` was chosen from segment `K`'s chevron menu.
    MenuItemChosen(K, M),
    /// The bar switched from breadcrumbs into inline edit mode.
    EditBegan,
    /// The edit field's text changed. Stale completions and any query-dependent extra row have
    /// been cleared; pass [`PathBar::completion_request`] to [`PathBar::set_completions`] when
    /// asynchronous suggestions arrive.
    TextChanged(String),
    /// The user submitted the edit field text (Enter, or picking a completion with Enter/click).
    /// The bar remains in edit mode so the caller can either navigate (calling
    /// [`PathBar::set_segments`] or [`PathBar::end_edit`]) or report a problem with
    /// [`PathBar::set_error`].
    Submitted(String),
    /// Edit mode ended without submitting (Escape or a click outside the field).
    Cancelled,
    /// The optional Up button was activated.
    UpPressed,
    /// The optional Star button was toggled. [`PathBar::is_starred`] already holds the new state.
    StarToggled,
    /// The user right-clicked the optional Star button (or pressed Shift+F10 / Menu key on it).
    /// Anchor the favourites flyout or menu to [`Layout::star_rect`].
    StarMenuRequested,
    /// The `"…"` overflow menu opened with the collapsed middle segments.
    OverflowOpened,
    /// The explicit [`ExtraRow`] at the bottom of the completion popup was activated.
    ExtraRowActivated(String),
}

/// What an input call did to a [`PathBar`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Outcome<K, M = String> {
    /// Not handled by the path bar; pass the event on to the rest of the window.
    Unused,
    /// Handled by the path bar; nothing visible changed.
    Taken,
    /// Handled by the path bar; redraw the bar (and popup if open).
    Redraw,
    /// Handled by the path bar; redraw and handle the application [`Event`].
    Event(Event<K, M>),
}

impl<K, M> Outcome<K, M> {
    /// Whether the path bar consumed the event.
    pub fn taken(&self) -> bool {
        !matches!(self, Outcome::Unused)
    }

    /// Whether the caller should redraw after this call.
    pub fn redraw(&self) -> bool {
        matches!(self, Outcome::Redraw | Outcome::Event(_))
    }

    /// Extracts the emitted [`Event`], if any.
    pub fn event(self) -> Option<Event<K, M>> {
        match self {
            Outcome::Event(e) => Some(e),
            _ => None,
        }
    }

    /// Borrows the emitted [`Event`], if any.
    pub fn as_event(&self) -> Option<&Event<K, M>> {
        match self {
            Outcome::Event(e) => Some(e),
            _ => None,
        }
    }
}

#[cfg(test)]
mod draw_tests;
#[cfg(test)]
mod input_tests;
#[cfg(test)]
mod layout_tests;
#[cfg(test)]
mod popup_tests;
