//! A breadcrumb path bar: clickable path segments with per-segment dropdown menus, middle
//! collapsing or horizontal scrolling when narrow, optional Up and Star (favourite) buttons,
//! inline text editing with asynchronous completions, an optional extra action row, and a
//! status/error message line under the field (roadmap L6).
//!
//! The bar is built to serve both local file managers (such as `mdfile`) and remote/multi-pane
//! browsers (such as `Inbound` over SFTP, WebDAV and S3):
//!
//! - **Generic segments.** The caller supplies `(label, key)` segments ([`Segment<K>`]) and a
//!   [`Separator`] style (`Chevron`, `Slash`, `Backslash` or `Arrow`). Nothing in [`PathBar`]
//!   assumes a local filesystem or Windows drive letters. Local callers may optionally build
//!   segments with [`segments_from_path`] and [`edit_text_from_path`], which normalize Windows
//!   verbatim prefixes via [`mdshared_app::paths`].
//! - **Per-segment hit rectangles.** [`Layout::visible_segments`], [`Layout::segment_rect`] and
//!   [`Layout::segment_at`] expose every visible segment's rectangle so a caller can also use
//!   each segment as a drag-and-drop target (with [`DrawLook::drop_target`] for the highlight).
//! - **Asynchronous chevron menus.** Clicking a segment's chevron (or pressing Down / Alt+Down
//!   on a focused segment) opens the menu immediately in a loading state and emits
//!   [`Event::ChevronOpened`]. When items arrive, [`PathBar::set_menu_items`] (or
//!   [`PathBar::set_menu_failed`]) fills the open menu; stale replies for another key are ignored.
//! - **Collapse or scroll.** [`Overflow::CollapseMiddle`] (the default) folds middle segments
//!   into a `"…"` menu button ([`Event::OverflowOpened`]); [`Overflow::Scroll`] keeps all
//!   segments at full width in a horizontally scrollable strip.
//! - **Space reporting.** [`Layout::used_rect`], [`Layout::remaining_rect`] and
//!   [`PathBar::preferred_width`] report how much room the bar uses inside its given rectangle so
//!   a caller can place an adjacent control (such as an inline filter box) beside it.
//! - **Inline editing and async completions.** Clicking the empty space after the segments, or
//!   calling [`PathBar::begin_edit`] (e.g. on Ctrl+L / Alt+D / F4), switches the bar to a
//!   [`TextField`] with the whole path selected and emits [`Event::EditBegan`]. Typing is never
//!   blocked; every change emits [`Event::TextChanged`]. The caller supplies completions later
//!   with [`PathBar::set_completions`] (guarded against stale text) or
//!   [`PathBar::replace_completions`], plus an optional [`ExtraRow`] (e.g. `"Search for '…'"`)
//!   and an error/info message line under the field ([`PathBar::set_error`],
//!   [`PathBar::set_message`]). Tab accepts a completion into the field, Up/Down walk the list,
//!   Enter emits [`Event::Submitted`] (or [`Event::ExtraRowActivated`]), and Escape or a click
//!   outside restores breadcrumbs and emits [`Event::Cancelled`].
//! - **Optional Up and Star.** Both are off by default ([`PathBar::with_up`],
//!   [`PathBar::with_star`]). Star left-click toggles and emits [`Event::StarToggled`]; Star
//!   right-click (or Shift+F10 / Menu key) emits [`Event::StarMenuRequested`], leaving the
//!   caller to anchor a flyout or menu to [`Layout::star_rect`].
//!
//! # Who owns what
//!
//! The model ([`PathBar`]) owns the segments, focus/hover/press state, scroll offset, open popup
//! menu, and the inline [`TextField`] + [`FieldInput`]. It never stores a layout rectangle, never
//! reads a clock, and never touches the filesystem. The caller computes a fresh [`Layout`] from
//! the current rectangle, feeds pointer/wheel/key events in, acts on [`Outcome::Event`], draws
//! the bar with [`draw_pathbar`] (or [`draw_pathbar_blinking`]), and draws any open popup last
//! with [`draw_pathbar_popup`]. With feature `a11y`, [`PathBar::a11y`] builds the AccessKit
//! nodes for the bar, its segments, chevrons, optional buttons, edit field and open popup.
//!
//! Deliberately not here: parsing or validating path strings (the caller handles
//! [`Event::Submitted`]), reading directories or remote servers, opening the Star right-click
//! flyout (the caller owns its favourites flyout), window-level Tab order (`focus::Focus`),
//! tooltips (`tooltip::Tooltip`), and drag-and-drop initiation (`dnd`).

use std::path::{Component, Path, PathBuf};
use std::time::Instant;

use crate::controls::field;
use crate::cursor::Cursor;
use crate::gfx::{Face, Gfx, Painter, Rect};
use crate::keys::{KeyName, Mods};
use crate::menu::{self, Around, Item, Menu};
use crate::press::{Armed, LetGo};
use crate::textfield::{FieldArea, FieldHit, FieldInput, FieldOutcome, Preedit, TextField};
use crate::tokens::Sizes;

#[cfg(feature = "a11y")]
mod a11y;
mod draw;
mod layout;

#[cfg(feature = "a11y")]
pub use a11y::{A11yTarget, PathBarNodes};
pub use draw::{DrawLook, draw_pathbar, draw_pathbar_blinking, draw_pathbar_popup};
pub use layout::{Hit, Layout, SegmentLayout};

use layout::{LayoutParams, ScrollAnchor, compute_layout, has_chevron, preferred_width};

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

/// Horizontal scroll step per mouse wheel notch in [`Overflow::Scroll`] mode, in logical px.
const WHEEL_STEP: f32 = 48.0;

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
    /// Keep every segment at its full width inside a horizontally scrollable strip.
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
/// `"Search for 'notes'"`).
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
pub enum FocusTarget {
    /// The optional Up button.
    Up,
    /// The `"…"` overflow button.
    Overflow,
    /// Breadcrumb segment at `usize` (index into [`PathBar::segments`]).
    Segment(usize),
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
    /// The chevron menu for segment `K` opened in a pending state. Populate it asynchronously
    /// with [`PathBar::set_menu_items`] or [`PathBar::set_menu_failed`].
    ChevronOpened(K),
    /// An item `M` was chosen from segment `K`'s chevron menu.
    MenuItemChosen(K, M),
    /// The bar switched from breadcrumbs into inline edit mode.
    EditBegan,
    /// The edit field's text changed. The app may request completions for this text and pass
    /// them back with [`PathBar::set_completions`].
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
    /// The user right-clicked the optional Star button (or pressed Shift+F10 / Menu on it).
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PressTarget {
    Up,
    Segment(usize),
    Star,
}

#[derive(Clone)]
pub(crate) enum ChevronChoice<M> {
    Item(M),
    Placeholder,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CompletionChoice {
    Suggestion(usize),
    Extra,
}

pub(crate) enum OpenPopup<K, M> {
    Chevron {
        key: K,
        segment_index: usize,
        pending: bool,
        menu: Menu<ChevronChoice<M>>,
    },
    Overflow {
        menu: Menu<usize>,
    },
    Completions {
        menu: Menu<CompletionChoice>,
    },
}

/// Breadcrumb path bar model. See the [module](self) documentation.
pub struct PathBar<K = String, M = String> {
    segments: Vec<Segment<K>>,
    /// Path text used when entering edit mode; when `None`, segment labels are joined.
    edit_text: Option<String>,
    separator: Separator,
    trailing_chevron: bool,
    overflow: Overflow,
    show_up: bool,
    up_enabled: bool,
    show_star: bool,
    starred: bool,
    editing: bool,
    field: TextField,
    field_input: FieldInput,
    placeholder: String,
    message: Option<(String, MessageTone)>,
    completions: Vec<Completion>,
    extra_row: Option<ExtraRow>,
    pub(crate) popup: Option<OpenPopup<K, M>>,
    /// Row index a primary press went down on inside an open popup menu (released on same row
    /// activates it, matching `ComboBox`).
    popup_pressed: Option<usize>,
    hover: Hit,
    armed: Armed<PressTarget>,
    focused_item: Option<FocusTarget>,
    scroll_anchor: ScrollAnchor,
    labels: Labels,
    menu_look: menu::Look,
    high_contrast: bool,
}

impl<K: Clone + PartialEq, M: Clone> Default for PathBar<K, M> {
    fn default() -> PathBar<K, M> {
        PathBar::new()
    }
}

/// Lets go of any held press and closes open popups without cancelling edit mode:
/// [`PathBar::cancel`].
impl<K: Clone + PartialEq, M: Clone> LetGo for PathBar<K, M> {
    fn let_go(&mut self) -> bool {
        self.cancel()
    }
}

impl<K: Clone + PartialEq, M: Clone> PathBar<K, M> {
    /// An empty path bar with [`Separator::Chevron`], [`Overflow::CollapseMiddle`], and both the
    /// Up button and Star toggle turned off.
    pub fn new() -> PathBar<K, M> {
        PathBar {
            segments: Vec::new(),
            edit_text: None,
            separator: Separator::Chevron,
            trailing_chevron: true,
            overflow: Overflow::CollapseMiddle,
            show_up: false,
            up_enabled: true,
            show_star: false,
            starred: false,
            editing: false,
            field: TextField::new(),
            field_input: FieldInput::new(),
            placeholder: String::new(),
            message: None,
            completions: Vec::new(),
            extra_row: None,
            popup: None,
            popup_pressed: None,
            hover: Hit::Outside,
            armed: Armed::new(),
            focused_item: None,
            scroll_anchor: ScrollAnchor::End,
            labels: Labels::english(),
            menu_look: menu::Look::ROUNDED,
            high_contrast: false,
        }
    }

    // ---- builders & configuration ---------------------------------------------------------------

    /// Sets the initial breadcrumb segments.
    pub fn with_segments(mut self, segments: impl IntoIterator<Item = Segment<K>>) -> Self {
        self.segments = segments.into_iter().collect();
        self
    }

    /// Sets the path string pre-filled and selected when entering edit mode.
    pub fn with_edit_text(mut self, text: impl Into<String>) -> Self {
        self.edit_text = Some(text.into());
        self
    }

    /// Sets how segments are separated (default [`Separator::Chevron`]).
    pub fn with_separator(mut self, separator: Separator) -> Self {
        self.separator = separator;
        self
    }

    /// Changes the separator style; closes any open chevron menu.
    pub fn set_separator(&mut self, separator: Separator) {
        if self.separator != separator {
            self.separator = separator;
            if matches!(self.popup, Some(OpenPopup::Chevron { .. })) {
                self.popup = None;
                self.popup_pressed = None;
            }
        }
    }

    /// Current separator style.
    pub fn separator(&self) -> Separator {
        self.separator
    }

    /// Whether the final segment also carries a clickable chevron when [`Separator::Chevron`] is
    /// active (default `true`, so users can open subfolders of the current folder).
    pub fn with_trailing_chevron(mut self, on: bool) -> Self {
        self.trailing_chevron = on;
        self
    }

    /// Sets [`Self::with_trailing_chevron`] on an existing bar.
    pub fn set_trailing_chevron(&mut self, on: bool) {
        self.trailing_chevron = on;
    }

    /// Sets how narrow widths are handled (default [`Overflow::CollapseMiddle`]).
    pub fn with_overflow(mut self, overflow: Overflow) -> Self {
        self.overflow = overflow;
        self
    }

    /// Changes the overflow mode; closes any open overflow menu and resets scroll.
    pub fn set_overflow(&mut self, overflow: Overflow) {
        if self.overflow != overflow {
            self.overflow = overflow;
            self.scroll_anchor = ScrollAnchor::End;
            if matches!(self.popup, Some(OpenPopup::Overflow { .. })) {
                self.popup = None;
                self.popup_pressed = None;
            }
        }
    }

    /// Current overflow mode.
    pub fn overflow(&self) -> Overflow {
        self.overflow
    }

    /// Shows or hides the optional Up button at the left of the bar (default `false`).
    pub fn with_up(mut self, on: bool) -> Self {
        self.show_up = on;
        self
    }

    /// Shows or hides the optional Up button.
    pub fn set_up(&mut self, on: bool) {
        self.show_up = on;
        if !on && self.focused_item == Some(FocusTarget::Up) {
            self.focused_item = None;
        }
    }

    /// Whether the optional Up button is shown.
    pub fn has_up(&self) -> bool {
        self.show_up
    }

    /// Enables or disables the optional Up button (e.g. disabled when at the root).
    pub fn set_up_enabled(&mut self, enabled: bool) {
        self.up_enabled = enabled;
        if !enabled && self.armed.is(&PressTarget::Up) {
            self.armed.cancel();
        }
    }

    /// Whether the optional Up button is enabled.
    pub fn up_enabled(&self) -> bool {
        self.up_enabled
    }

    /// Shows or hides the optional Star (favourite) toggle at the right (default `false`).
    pub fn with_star(mut self, on: bool) -> Self {
        self.show_star = on;
        self
    }

    /// Shows or hides the optional Star button.
    pub fn set_star(&mut self, on: bool) {
        self.show_star = on;
        if !on && self.focused_item == Some(FocusTarget::Star) {
            self.focused_item = None;
        }
    }

    /// Whether the optional Star button is shown.
    pub fn has_star(&self) -> bool {
        self.show_star
    }

    /// Sets the initial starred state of the optional Star button (default `false`).
    pub fn with_starred(mut self, starred: bool) -> Self {
        self.starred = starred;
        self
    }

    /// Updates the starred state of the optional Star button.
    pub fn set_starred(&mut self, starred: bool) {
        self.starred = starred;
    }

    /// Whether the optional Star button is currently starred.
    pub fn is_starred(&self) -> bool {
        self.starred
    }

    /// Placeholder drawn when the inline edit field is empty.
    pub fn with_placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = text.into();
        self
    }

    /// Updates the placeholder drawn when the inline edit field is empty.
    pub fn set_placeholder(&mut self, text: impl Into<String>) {
        self.placeholder = text.into();
    }

    /// The edit field placeholder.
    pub fn placeholder(&self) -> &str {
        &self.placeholder
    }

    /// Sets localised labels for buttons, placeholders and screen readers.
    pub fn with_labels(mut self, labels: Labels) -> Self {
        self.labels = labels;
        self
    }

    /// Replaces the localised labels.
    pub fn set_labels(&mut self, labels: Labels) {
        self.labels = labels;
    }

    /// Current localised labels.
    pub fn labels(&self) -> &Labels {
        &self.labels
    }

    /// Sets the [`menu::Look`] used for chevron, overflow and completion menus.
    pub fn with_menu_look(mut self, look: menu::Look) -> Self {
        self.menu_look = look.sane();
        self
    }

    /// Updates the [`menu::Look`] of future and currently open menus.
    pub fn set_menu_look(&mut self, look: menu::Look) {
        let sane = look.sane();
        self.menu_look = sane;
        if let Some(mut m) = self.open_menu_mut() {
            m.set_look(sane);
        }
    }

    /// Turns high-contrast highlighting on or off for open menus.
    pub fn set_high_contrast(&mut self, on: bool) {
        self.high_contrast = on;
        if let Some(mut m) = self.open_menu_mut() {
            m.set_high_contrast(on);
        }
    }

    // ---- segments & path state ------------------------------------------------------------------

    /// The current breadcrumb segments.
    pub fn segments(&self) -> &[Segment<K>] {
        &self.segments
    }

    /// Replaces the breadcrumb segments, leaves edit mode, closes open popups, clears any message
    /// or completions, and scrolls to the trailing end in [`Overflow::Scroll`] mode.
    pub fn set_segments(&mut self, segments: impl IntoIterator<Item = Segment<K>>) {
        self.segments = segments.into_iter().collect();
        self.editing = false;
        self.popup = None;
        self.popup_pressed = None;
        self.completions.clear();
        self.extra_row = None;
        self.message = None;
        self.armed.cancel();
        self.field_input.cancel();
        self.scroll_anchor = ScrollAnchor::End;
        if let Some(FocusTarget::Segment(i)) = self.focused_item
            && i >= self.segments.len()
        {
            self.focused_item = None;
        }
    }

    /// Convenience for [`Self::set_segments`] + [`Self::set_edit_text`] in one call.
    pub fn set_path(
        &mut self,
        segments: impl IntoIterator<Item = Segment<K>>,
        edit_text: impl Into<String>,
    ) {
        self.set_segments(segments);
        self.edit_text = Some(edit_text.into());
    }

    /// Sets the path string pre-filled when the bar enters edit mode.
    pub fn set_edit_text(&mut self, text: impl Into<String>) {
        self.edit_text = Some(text.into());
    }

    /// The explicit edit text set via [`Self::set_edit_text`] or [`Self::set_path`], if any.
    pub fn edit_text(&self) -> Option<&str> {
        self.edit_text.as_deref()
    }

    /// The text currently in the inline edit field while editing, or the default edit string
    /// otherwise.
    pub fn text(&self) -> &str {
        if self.editing {
            self.field.text()
        } else {
            self.edit_text.as_deref().unwrap_or("")
        }
    }

    /// Builds the string pre-filled into the field when entering edit mode: `edit_text` when set,
    /// otherwise the segment labels joined with a separator string.
    fn default_edit_string(&self) -> String {
        if let Some(text) = &self.edit_text {
            return text.clone();
        }
        let sep = match self.separator {
            Separator::Backslash => "\\",
            Separator::Chevron | Separator::Slash | Separator::Arrow => "/",
        };
        let mut out = String::new();
        for (i, seg) in self.segments.iter().enumerate() {
            if i > 0 && !out.ends_with(sep) && !seg.label.starts_with(sep) {
                out.push_str(sep);
            }
            out.push_str(&seg.label);
        }
        out
    }

    // ---- edit mode, completions & message -------------------------------------------------------

    /// Whether the bar is currently showing the inline text field.
    pub fn is_editing(&self) -> bool {
        self.editing
    }

    /// Switches into inline edit mode with the current path text selected whole, emitting
    /// [`Event::EditBegan`]. If already editing, selects all text and returns [`Outcome::Redraw`].
    pub fn begin_edit(&mut self) -> Outcome<K, M> {
        let initial = self.default_edit_string();
        self.begin_edit_with(&initial)
    }

    /// Switches into inline edit mode pre-filled with `initial` selected whole.
    pub fn begin_edit_with(&mut self, initial: &str) -> Outcome<K, M> {
        let was_editing = self.editing;
        self.editing = true;
        self.popup = None;
        self.popup_pressed = None;
        self.armed.cancel();
        self.completions.clear();
        self.message = None;
        self.field.set_text(initial);
        self.field.select_all();
        if was_editing {
            Outcome::Redraw
        } else {
            Outcome::Event(Event::EditBegan)
        }
    }

    /// Leaves edit mode quietly (for example after the app navigated to a submitted path).
    /// Returns `true` if the bar was editing or had a message/popup open.
    pub fn end_edit(&mut self) -> bool {
        let changed = self.editing || self.popup.is_some() || self.message.is_some();
        self.editing = false;
        self.popup = None;
        self.popup_pressed = None;
        self.completions.clear();
        self.extra_row = None;
        self.message = None;
        self.field_input.cancel();
        changed
    }

    /// Leaves edit mode and emits [`Event::Cancelled`], or [`Outcome::Unused`] when not editing.
    pub fn cancel_edit(&mut self) -> Outcome<K, M> {
        if !self.editing {
            return Outcome::Unused;
        }
        self.end_edit();
        Outcome::Event(Event::Cancelled)
    }

    /// Supplies asynchronous completion suggestions for `for_text`.
    ///
    /// Returns `false` and ignores the suggestions if the bar is no longer editing or the user has
    /// already typed past `for_text`. Typing is never blocked.
    pub fn set_completions(&mut self, for_text: &str, items: Vec<Completion>) -> bool {
        if !self.editing || self.field.text() != for_text {
            return false;
        }
        self.replace_completions(items)
    }

    /// Replaces the completion suggestions unconditionally while in edit mode (for callers that
    /// already check their own request token). Returns `false` when not editing.
    pub fn replace_completions(&mut self, items: Vec<Completion>) -> bool {
        if !self.editing {
            return false;
        }
        self.completions = items;
        self.rebuild_completion_menu();
        true
    }

    /// Current completion suggestions.
    pub fn completions(&self) -> &[Completion] {
        &self.completions
    }

    /// Sets or clears the explicit extra row shown at the bottom of the completion popup
    /// (for example `"Search for '…'"`). Updates the open popup immediately while editing.
    pub fn set_extra_row(&mut self, row: Option<ExtraRow>) {
        self.extra_row = row;
        if self.editing {
            self.rebuild_completion_menu();
        }
    }

    /// The configured extra row, if any.
    pub fn extra_row(&self) -> Option<&ExtraRow> {
        self.extra_row.as_ref()
    }

    /// Sets a message line shown under the field (e.g. `"No such folder"`). Cleared automatically
    /// on the next edit or when leaving edit mode.
    pub fn set_message(&mut self, text: impl Into<String>, tone: MessageTone) {
        let text = text.into();
        if text.is_empty() {
            self.message = None;
        } else {
            self.message = Some((text, tone));
        }
    }

    /// Shorthand for [`Self::set_message`] with [`MessageTone::Error`].
    pub fn set_error(&mut self, text: impl Into<String>) {
        self.set_message(text, MessageTone::Error);
    }

    /// Clears the message line under the field.
    pub fn clear_message(&mut self) {
        self.message = None;
    }

    /// The current message line and its tone, if any.
    pub fn message(&self) -> Option<(&str, MessageTone)> {
        self.message.as_ref().map(|(s, t)| (s.as_str(), *t))
    }

    /// The underlying single-line [`TextField`].
    pub fn field(&self) -> &TextField {
        &self.field
    }

    /// Mutable access to the underlying [`TextField`].
    pub fn field_mut(&mut self) -> &mut TextField {
        &mut self.field
    }

    /// The underlying [`FieldInput`] (handles mouse selection, drag and right-click edit menu).
    pub fn field_input(&self) -> &FieldInput {
        &self.field_input
    }

    /// Mutable access to the underlying [`FieldInput`].
    pub fn field_input_mut(&mut self) -> &mut FieldInput {
        &mut self.field_input
    }

    /// The [`FieldArea`] of the inline edit field for `layout` and `scale`.
    pub fn field_area(&self, layout: &Layout, scale: f32) -> FieldArea {
        let frame = if layout::sane(layout.field_rect) {
            layout.field_rect
        } else {
            Rect::default()
        };
        FieldArea::new(
            frame,
            FieldHit {
                area: layout.text_rect,
                face: Face::Ui,
                size: TEXT,
                scale,
            },
        )
    }

    // ---- async chevron menus & popup queries ----------------------------------------------------

    /// Populates an open chevron menu for `key` with `items`.
    ///
    /// Returns `false` if no chevron menu for `key` is currently open (protecting against stale
    /// asynchronous responses from an earlier chevron). An empty `items` list displays a disabled
    /// `"No items"` row ([`Labels::empty`]).
    pub fn set_menu_items(&mut self, key: &K, items: Vec<Item<M>>) -> bool {
        let Some(OpenPopup::Chevron {
            key: open_key,
            pending,
            menu,
            ..
        }) = &mut self.popup
        else {
            return false;
        };
        if open_key != key {
            return false;
        }
        let around = menu.around;
        let mapped: Vec<Item<ChevronChoice<M>>> = if items.is_empty() {
            vec![Item::new(ChevronChoice::Placeholder, self.labels.empty.clone()).enabled(false)]
        } else {
            items
                .into_iter()
                .map(|it| map_item(it, ChevronChoice::Item))
                .collect()
        };
        let mut next = Menu::new(mapped, 0.0, 0.0, false).with_look(self.menu_look);
        next.set_high_contrast(self.high_contrast);
        if let Some(a) = around {
            next.set_around(a);
        }
        *menu = next;
        *pending = false;
        self.popup_pressed = None;
        true
    }

    /// Replaces a pending (or open) chevron menu for `key` with a disabled error message row.
    /// Returns `false` if no chevron menu for `key` is currently open.
    pub fn set_menu_failed(&mut self, key: &K, message: impl Into<String>) -> bool {
        let Some(OpenPopup::Chevron {
            key: open_key,
            pending,
            menu,
            ..
        }) = &mut self.popup
        else {
            return false;
        };
        if open_key != key {
            return false;
        }
        let around = menu.around;
        let msg = message.into();
        let label = if msg.is_empty() {
            self.labels.empty.clone()
        } else {
            msg
        };
        let mut next = Menu::new(
            vec![Item::new(ChevronChoice::Placeholder, label).enabled(false)],
            0.0,
            0.0,
            false,
        )
        .with_look(self.menu_look);
        next.set_high_contrast(self.high_contrast);
        if let Some(a) = around {
            next.set_around(a);
        }
        *menu = next;
        *pending = false;
        self.popup_pressed = None;
        true
    }

    /// Whether any popup (chevron menu, overflow menu, completion list or edit menu) is open.
    pub fn is_popup_open(&self) -> bool {
        self.popup.is_some() || self.field_input.menu_open()
    }

    /// Whether a chevron menu is open and still waiting for [`Self::set_menu_items`].
    pub fn is_menu_pending(&self) -> bool {
        matches!(self.popup, Some(OpenPopup::Chevron { pending: true, .. }))
    }

    /// The key of the segment whose chevron menu is currently open, if any.
    pub fn open_chevron_key(&self) -> Option<&K> {
        match &self.popup {
            Some(OpenPopup::Chevron { key, .. }) => Some(key),
            _ => None,
        }
    }

    /// The index of the segment whose chevron menu is currently open, if any.
    pub fn open_chevron_index(&self) -> Option<usize> {
        match &self.popup {
            Some(OpenPopup::Chevron { segment_index, .. }) => Some(*segment_index),
            _ => None,
        }
    }

    /// Whether the `"…"` overflow menu is currently open.
    pub fn is_overflow_open(&self) -> bool {
        matches!(self.popup, Some(OpenPopup::Overflow { .. }))
    }

    /// Whether the completion dropdown is currently open.
    pub fn is_completion_open(&self) -> bool {
        matches!(self.popup, Some(OpenPopup::Completions { .. }))
    }

    /// Closes any open chevron, overflow or completion popup. Returns `true` if one was open.
    pub fn close_popup(&mut self) -> bool {
        self.popup_pressed = None;
        self.popup.take().is_some()
    }

    // ---- layout (pure) --------------------------------------------------------------------------

    /// Pure layout using a caller-provided text measurement closure `(index, label, is_last) -> width`.
    /// Usable in headless tests without a [`Painter`].
    pub fn layout_with(&self, area: Rect, measure: impl FnMut(usize, &str, bool) -> f32) -> Layout {
        compute_layout(
            LayoutParams {
                area,
                separator: self.separator,
                trailing_chevron: self.trailing_chevron,
                overflow: self.overflow,
                show_up: self.show_up,
                show_star: self.show_star,
                editing: self.editing,
                has_message: self.message.is_some(),
                scroll_anchor: self.scroll_anchor,
            },
            &self.segments,
            measure,
        )
    }

    /// Computes the [`Layout`] for `area` by measuring segment labels with `p` at [`TEXT`] size
    /// (`Face::Semibold` for the final segment, `Face::Ui` for ancestors).
    pub fn layout(&self, p: &mut Painter, area: Rect) -> Layout {
        self.layout_with(area, |_, label, is_last| {
            let face = if is_last { Face::Semibold } else { Face::Ui };
            p.measure(face, TEXT, label)
        })
    }

    /// Pure unconstrained width using a measurement closure.
    pub fn preferred_width_with(&self, measure: impl FnMut(usize, &str, bool) -> f32) -> f32 {
        preferred_width(
            &self.segments,
            self.separator,
            self.trailing_chevron,
            self.show_up,
            self.show_star,
            measure,
        )
    }

    /// Unconstrained width needed to display all controls and segments without collapsing or
    /// scrolling, measured with `p`.
    pub fn preferred_width(&self, p: &mut Painter) -> f32 {
        self.preferred_width_with(|_, label, is_last| {
            let face = if is_last { Face::Semibold } else { Face::Ui };
            p.measure(face, TEXT, label)
        })
    }

    // ---- focus, hover, cursor -------------------------------------------------------------------

    /// Which breadcrumb control currently holds internal keyboard focus, if any.
    pub fn focused_item(&self) -> Option<FocusTarget> {
        self.focused_item
    }

    /// Sets the internally focused breadcrumb control (e.g. when Tab enters the bar).
    pub fn set_focused_item(&mut self, target: Option<FocusTarget>) {
        self.focused_item = target;
    }

    /// What part of the bar the pointer was last reported over.
    pub fn hover(&self) -> Hit {
        self.hover
    }

    /// The pointer cursor to show at `(x, y)` for `layout`.
    pub fn cursor_at(&self, layout: &Layout, x: f32, y: f32) -> Cursor {
        if !(x.is_finite() && y.is_finite()) {
            return Cursor::Default;
        }
        if self.popup_contains(x, y) || self.field_input.menu_open() {
            return Cursor::Default;
        }
        match layout.hit(x, y) {
            Hit::Up if self.up_enabled => Cursor::Hand,
            Hit::Overflow | Hit::Segment(_) | Hit::Chevron(_) | Hit::Star => Cursor::Hand,
            Hit::Empty | Hit::Field => Cursor::Text,
            Hit::Outside | Hit::Up | Hit::Popup => Cursor::Default,
        }
    }

    /// Drops any held press and closes open popups and field edit menus without cancelling edit
    /// mode (the model's [`LetGo`] implementation, for `PressLost`, `Focus(false)` and `Scale`).
    pub fn cancel(&mut self) -> bool {
        let a = self.armed.cancel();
        let b = self.close_popup();
        let c = self.field_input.let_go();
        a || b || c
    }

    /// Clears hover state when the pointer leaves the window. Returns `true` if hover changed.
    pub fn pointer_leave(&mut self) -> bool {
        let mut changed = self.hover != Hit::Outside;
        self.hover = Hit::Outside;
        if let Some(mut m) = self.open_menu_mut() {
            changed |= m.pointer(f32::NAN, f32::NAN);
        }
        changed
    }

    // ---- pointer, wheel & key input -------------------------------------------------------------

    /// Updates hover state and open-menu pointer tracking for `(x, y)`.
    pub fn pointer_move(&mut self, layout: &Layout, x: f32, y: f32) -> Outcome<K, M> {
        if !(x.is_finite() && y.is_finite()) {
            return Outcome::Unused;
        }
        if let Some(mut m) = self.open_menu_mut() {
            let r = m.route_pointer(x, y);
            if r.over {
                let hover_changed = self.hover != Hit::Popup;
                self.hover = Hit::Popup;
                return if r.changed || hover_changed {
                    Outcome::Redraw
                } else {
                    Outcome::Taken
                };
            }
            // In edit mode, let hover still update on the bar when pointer is off the completion
            // popup; for modal chevron/overflow menus, consume moves while open (per `popup`).
            if !matches!(self.popup, Some(OpenPopup::Completions { .. })) {
                let hover_changed = self.hover != Hit::Outside;
                self.hover = Hit::Outside;
                return if r.changed || hover_changed {
                    Outcome::Redraw
                } else {
                    Outcome::Taken
                };
            }
            if r.changed {
                self.hover = layout.hit(x, y);
                return Outcome::Redraw;
            }
        }
        let next = layout.hit(x, y);
        if next != self.hover {
            self.hover = next;
            Outcome::Redraw
        } else if next != Hit::Outside {
            Outcome::Taken
        } else {
            Outcome::Unused
        }
    }

    /// Handles a primary mouse button press at `(x, y)` (headless-safe; no `Gfx` needed).
    ///
    /// For full shaped text-selection, double/triple clicks and drag scrolling in edit mode,
    /// call [`Self::edit_press`] instead.
    pub fn press(&mut self, layout: &Layout, x: f32, y: f32) -> Outcome<K, M> {
        if !(x.is_finite() && y.is_finite()) {
            return Outcome::Unused;
        }
        // 1. Open popup gets first refusal.
        if let Some(outcome) = self.press_open_popup(layout, x, y) {
            return outcome;
        }
        // 2. Edit mode: press inside field stays editing; press on Star arms Star; press outside
        //    restores breadcrumbs.
        if self.editing {
            return match layout.hit(x, y) {
                Hit::Field => Outcome::Taken,
                Hit::Star => {
                    self.armed.press(PressTarget::Star);
                    Outcome::Redraw
                }
                Hit::Up if self.up_enabled => {
                    self.end_edit();
                    self.armed.press(PressTarget::Up);
                    Outcome::Event(Event::Cancelled)
                }
                _ => self.cancel_edit(),
            };
        }
        // 3. Breadcrumb mode.
        match layout.hit(x, y) {
            Hit::Outside | Hit::Popup => Outcome::Unused,
            Hit::Up => {
                if self.up_enabled {
                    self.armed.press(PressTarget::Up);
                    self.focused_item = Some(FocusTarget::Up);
                    Outcome::Redraw
                } else {
                    Outcome::Taken
                }
            }
            Hit::Star => {
                self.armed.press(PressTarget::Star);
                self.focused_item = Some(FocusTarget::Star);
                Outcome::Redraw
            }
            Hit::Segment(i) => {
                self.armed.press(PressTarget::Segment(i));
                self.focused_item = Some(FocusTarget::Segment(i));
                Outcome::Redraw
            }
            Hit::Chevron(i) => {
                self.armed.cancel();
                self.focused_item = Some(FocusTarget::Segment(i));
                self.open_chevron(layout, i)
            }
            Hit::Overflow => {
                self.armed.cancel();
                self.focused_item = Some(FocusTarget::Overflow);
                self.open_overflow(layout)
            }
            Hit::Empty => {
                self.armed.cancel();
                self.begin_edit()
            }
            Hit::Field => Outcome::Taken,
        }
    }

    /// Handles a primary mouse button release at `(x, y)`.
    pub fn release(&mut self, layout: &Layout, x: f32, y: f32) -> Outcome<K, M> {
        if !(x.is_finite() && y.is_finite()) {
            self.popup_pressed = None;
            return if self.armed.cancel() {
                Outcome::Redraw
            } else {
                Outcome::Unused
            };
        }
        if let Some(pressed_row) = self.popup_pressed.take() {
            let over_same = self
                .open_menu_mut()
                .and_then(|m| m.row_at(x, y))
                .is_some_and(|r| r == pressed_row);
            if over_same {
                return self.activate_popup_row(pressed_row);
            }
            return Outcome::Redraw;
        }
        if !self.armed.is_armed() {
            return Outcome::Unused;
        }
        let over = match layout.hit(x, y) {
            Hit::Up if self.up_enabled => Some(PressTarget::Up),
            Hit::Segment(i) => Some(PressTarget::Segment(i)),
            Hit::Star => Some(PressTarget::Star),
            _ => None,
        };
        match self.armed.release(over.as_ref()) {
            Some(PressTarget::Up) => Outcome::Event(Event::UpPressed),
            Some(PressTarget::Segment(i)) => self
                .segments
                .get(i)
                .map(|s| Outcome::Event(Event::SegmentActivated(s.key.clone())))
                .unwrap_or(Outcome::Redraw),
            Some(PressTarget::Star) => {
                self.starred = !self.starred;
                Outcome::Event(Event::StarToggled)
            }
            None => Outcome::Redraw,
        }
    }

    /// Handles a secondary (right) mouse button press at `(x, y)` (headless-safe).
    ///
    /// On the optional Star button this emits [`Event::StarMenuRequested`]. For the text field's
    /// Cut/Copy/Paste context menu in edit mode, call [`Self::edit_secondary_press`].
    pub fn secondary_press(&mut self, layout: &Layout, x: f32, y: f32) -> Outcome<K, M> {
        if !(x.is_finite() && y.is_finite()) {
            return Outcome::Unused;
        }
        if self.popup.is_some() && !matches!(self.popup, Some(OpenPopup::Completions { .. })) {
            self.close_popup();
            return Outcome::Redraw;
        }
        if layout.hit(x, y) == Hit::Star {
            self.armed.cancel();
            self.focused_item = Some(FocusTarget::Star);
            return Outcome::Event(Event::StarMenuRequested);
        }
        Outcome::Unused
    }

    /// Handles a mouse wheel turn `(dx, dy)` at `(x, y)`: scrolls an open popup menu first, or
    /// scrolls the breadcrumb strip horizontally when [`Overflow::Scroll`] is active.
    pub fn wheel(&mut self, layout: &Layout, x: f32, y: f32, dx: f32, dy: f32) -> Outcome<K, M> {
        if !(x.is_finite() && y.is_finite() && dx.is_finite() && dy.is_finite()) {
            return Outcome::Unused;
        }
        if let Some(mut m) = self.open_menu_mut() {
            let r = m.route_wheel(x, y, dy);
            if r.over {
                return if r.changed {
                    Outcome::Redraw
                } else {
                    Outcome::Taken
                };
            }
        }
        if !self.editing
            && self.overflow == Overflow::Scroll
            && layout.max_scroll > 0.0
            && layout.strip_rect.contains(x, y)
        {
            // Horizontal wheel `dx` or vertical wheel `dy` both pan the horizontal strip.
            let delta = if dx.abs() > dy.abs() { -dx } else { -dy };
            let next = (layout.scroll + delta * WHEEL_STEP).clamp(0.0, layout.max_scroll);
            if (next - layout.scroll).abs() > 0.01 {
                self.scroll_anchor = ScrollAnchor::Offset(next);
                return Outcome::Redraw;
            }
            return Outcome::Taken;
        }
        Outcome::Unused
    }

    /// Handles a key press while the path bar (or its edit field / open popup) has the keyboard.
    ///
    /// - **In edit mode:** typing never blocks; `Tab` accepts a completion (emitting
    ///   [`Event::TextChanged`]); `Up`/`Down` walk the completion list (including an [`ExtraRow`]);
    ///   `Enter` submits the highlighted completion, activates the extra row, or submits the typed
    ///   text; `Escape` restores breadcrumbs ([`Event::Cancelled`]).
    /// - **With a chevron or overflow menu open:** `Up`/`Down`/`Home`/`End` move the highlight;
    ///   `Enter`/`Space` choose; `Escape` closes the menu; `Left`/`Right` close and move to the
    ///   neighbouring segment.
    /// - **In breadcrumb mode:** `Left`/`Right`/`Home`/`End` move focus between visible controls;
    ///   `Enter`/`Space` activate; `Down`/`Alt+Down` open the focused segment's chevron menu (or
    ///   the `"…"` overflow menu); `Shift+F10` / Menu key on Star emits
    ///   [`Event::StarMenuRequested`].
    pub fn key(
        &mut self,
        layout: &Layout,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        clipboard: bool,
    ) -> Outcome<K, M> {
        if self.editing {
            return self.key_editing(key, mods, typed, clipboard);
        }
        if self.popup.is_some() {
            return self.key_breadcrumb_popup(layout, key, mods);
        }
        self.key_breadcrumbs(layout, key, mods)
    }

    /// Applies an input-method preedit update while in edit mode.
    pub fn preedit(&mut self, preedit: Option<Preedit>) -> Outcome<K, M> {
        if !self.editing {
            return Outcome::Unused;
        }
        let o = self.field_input.preedit(&mut self.field, preedit);
        if o.redraw() {
            Outcome::Redraw
        } else if o.taken() {
            Outcome::Taken
        } else {
            Outcome::Unused
        }
    }

    /// Commits text from an input method while in edit mode.
    pub fn commit_text(&mut self, text: &str) -> Outcome<K, M> {
        if !self.editing {
            return Outcome::Unused;
        }
        let o = self.field_input.text(&mut self.field, text);
        self.map_field_outcome(o)
    }

    /// Handles a key press with shaped field context (`&mut Gfx`, `scale`), routing Shift+F10 and
    /// open right-click edit-menu keys to [`FieldInput`] while editing and delegating all other
    /// keys to [`Self::key`].
    #[allow(clippy::too_many_arguments)]
    pub fn edit_key(
        &mut self,
        layout: &Layout,
        gfx: &mut Gfx,
        scale: f32,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        clipboard: bool,
    ) -> Outcome<K, M> {
        if self.editing {
            let shift_f10 =
                *key == KeyName::F(10) && mods.shift && !mods.ctrl && !mods.control && !mods.alt;
            if self.field_input.menu_open() || shift_f10 {
                let area = self.field_area(layout, scale);
                let o = self
                    .field_input
                    .key(&mut self.field, gfx, area, key, mods, typed);
                return self.map_field_outcome(o);
            }
        }
        self.key(layout, key, mods, typed, clipboard)
    }

    // ---- shaped FieldInput routes for real apps -------------------------------------------------

    /// Primary press with shaped text hit-testing (`&mut Gfx`, `scale`, `now`) for edit mode.
    /// In breadcrumb mode or on popups/Star/outside, behaves identically to [`Self::press`].
    pub fn edit_press(
        &mut self,
        layout: &Layout,
        gfx: &mut Gfx,
        scale: f32,
        at: (f32, f32),
        mods: Mods,
        now: Instant,
    ) -> Outcome<K, M> {
        if !(at.0.is_finite() && at.1.is_finite()) {
            return Outcome::Unused;
        }
        // Field's right-click edit menu takes absolute priority when open.
        if self.editing && self.field_input.menu_open() {
            let area = self.field_area(layout, scale);
            let o = self
                .field_input
                .press(&mut self.field, gfx, area, at, mods, now);
            return self.map_field_outcome(o);
        }
        if !self.editing {
            return self.press(layout, at.0, at.1);
        }
        if let Some(outcome) = self.press_open_popup(layout, at.0, at.1) {
            return outcome;
        }
        match layout.hit(at.0, at.1) {
            Hit::Field => {
                let area = self.field_area(layout, scale);
                let o = self
                    .field_input
                    .press(&mut self.field, gfx, area, at, mods, now);
                self.map_field_outcome(o)
            }
            Hit::Star => {
                self.armed.press(PressTarget::Star);
                Outcome::Redraw
            }
            Hit::Up if self.up_enabled => {
                self.end_edit();
                self.armed.press(PressTarget::Up);
                Outcome::Event(Event::Cancelled)
            }
            _ => self.cancel_edit(),
        }
    }

    /// Pointer move with shaped drag selection and edge scrolling for edit mode.
    pub fn edit_move(
        &mut self,
        layout: &Layout,
        gfx: &mut Gfx,
        scale: f32,
        at: (f32, f32),
        now: Instant,
    ) -> Outcome<K, M> {
        if self.editing && (self.field_input.menu_open() || self.field_input.is_dragging()) {
            let area = self.field_area(layout, scale);
            let o = self
                .field_input
                .pointer_move(&mut self.field, gfx, area, at, now);
            return self.map_field_outcome(o);
        }
        self.pointer_move(layout, at.0, at.1)
    }

    /// Primary release paired with [`Self::edit_press`].
    pub fn edit_release(
        &mut self,
        layout: &Layout,
        gfx: &mut Gfx,
        scale: f32,
        at: (f32, f32),
        now: Instant,
    ) -> Outcome<K, M> {
        if self.editing && self.field_input.is_dragging() {
            let area = self.field_area(layout, scale);
            let o = self
                .field_input
                .release(&mut self.field, gfx, area, at, now);
            return self.map_field_outcome(o);
        }
        self.release(layout, at.0, at.1)
    }

    /// Secondary (right) press with the text field's Cut/Copy/Paste edit menu in edit mode.
    pub fn edit_secondary_press(
        &mut self,
        layout: &Layout,
        gfx: &mut Gfx,
        scale: f32,
        at: (f32, f32),
        now: Instant,
    ) -> Outcome<K, M> {
        if self.editing && layout.hit(at.0, at.1) == Hit::Field {
            let area = self.field_area(layout, scale);
            let o = self
                .field_input
                .secondary_press(&mut self.field, gfx, area, at, now);
            return self.map_field_outcome(o);
        }
        self.secondary_press(layout, at.0, at.1)
    }

    /// Next timer deadline needed by the inline edit field (edge scrolling during a drag, or
    /// submenu delay in the edit menu). `None` when idle.
    pub fn deadline(&self) -> Option<Instant> {
        self.editing.then(|| self.field_input.deadline()).flatten()
    }

    /// Advances the inline edit field's timer at `now`.
    pub fn tick(
        &mut self,
        layout: &Layout,
        gfx: &mut Gfx,
        scale: f32,
        now: Instant,
    ) -> Outcome<K, M> {
        if !self.editing {
            return Outcome::Unused;
        }
        let area = self.field_area(layout, scale);
        let o = self.field_input.tick(&mut self.field, gfx, area, now);
        self.map_field_outcome(o)
    }

    // ---- internal helpers -----------------------------------------------------------------------

    fn map_field_outcome(&mut self, o: FieldOutcome) -> Outcome<K, M> {
        match o {
            FieldOutcome::Edited => self.on_text_edited(),
            FieldOutcome::Redraw | FieldOutcome::Focus => Outcome::Redraw,
            FieldOutcome::Taken => Outcome::Taken,
            FieldOutcome::Unused => Outcome::Unused,
        }
    }

    fn on_text_edited(&mut self) -> Outcome<K, M> {
        self.message = None;
        if let Some(OpenPopup::Completions { menu }) = &mut self.popup {
            menu.hover = None;
        }
        Outcome::Event(Event::TextChanged(self.field.text().to_string()))
    }

    fn key_editing(
        &mut self,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        clipboard: bool,
    ) -> Outcome<K, M> {
        // If a right-click edit menu is open, Escape closes it without leaving edit mode
        // (for full keyboard navigation inside the edit menu, call `edit_key`).
        if self.field_input.menu_open() {
            if *key == KeyName::Escape {
                self.field_input.close_menu();
                return Outcome::Redraw;
            }
            return Outcome::Taken;
        }
        let plain = !mods.ctrl && !mods.alt && !mods.control && !mods.shift;
        match key {
            KeyName::Escape if plain => self.cancel_edit(),
            KeyName::Tab if plain && !self.completions.is_empty() => {
                // Accept highlighted completion, or the first completion if none (or extra row) is
                // highlighted. Keeps edit mode active so the user can keep typing.
                let idx = match &self.popup {
                    Some(OpenPopup::Completions { menu }) => menu
                        .hover
                        .and_then(|r| menu.items.get(r))
                        .and_then(|it| match it.id {
                            CompletionChoice::Suggestion(i) => Some(i),
                            CompletionChoice::Extra => None,
                        })
                        .unwrap_or(0),
                    _ => 0,
                };
                if let Some(c) = self.completions.get(idx) {
                    let val = c.value.clone();
                    self.field.set_text(&val);
                    return self.on_text_edited();
                }
                Outcome::Taken
            }
            KeyName::Down if plain => {
                if let Some(OpenPopup::Completions { menu }) = &mut self.popup {
                    let n = menu.items.len();
                    if n > 0 {
                        let next = match menu.hover {
                            None => 0,
                            Some(k) => (k + 1).min(n - 1),
                        };
                        return if menu.hover != Some(next) && menu.highlight(next) {
                            Outcome::Redraw
                        } else {
                            Outcome::Taken
                        };
                    }
                }
                Outcome::Taken
            }
            KeyName::Up if plain => {
                if let Some(OpenPopup::Completions { menu }) = &mut self.popup {
                    let n = menu.items.len();
                    if n > 0 {
                        let next = match menu.hover {
                            None => n - 1,
                            Some(k) => k.saturating_sub(1),
                        };
                        return if menu.hover != Some(next) && menu.highlight(next) {
                            Outcome::Redraw
                        } else {
                            Outcome::Taken
                        };
                    }
                }
                Outcome::Taken
            }
            KeyName::Enter if plain => {
                if let Some(OpenPopup::Completions { menu }) = &self.popup
                    && let Some(row) = menu.hover
                    && let Some(choice) = menu.items.get(row).map(|it| it.id)
                {
                    return self.commit_completion_choice(choice);
                }
                self.close_popup();
                Outcome::Event(Event::Submitted(self.field.text().to_string()))
            }
            _ => match self.field.handle_key(key, mods, typed, clipboard) {
                Some(true) => self.on_text_edited(),
                Some(false) => Outcome::Redraw,
                None => Outcome::Unused,
            },
        }
    }

    fn key_breadcrumb_popup(
        &mut self,
        layout: &Layout,
        key: &KeyName,
        mods: Mods,
    ) -> Outcome<K, M> {
        let plain = !mods.ctrl && !mods.alt && !mods.control && !mods.shift;
        match key {
            KeyName::Escape if plain => {
                self.close_popup();
                Outcome::Redraw
            }
            KeyName::Down if plain => {
                let changed = self.step_open_menu(true);
                if changed {
                    Outcome::Redraw
                } else {
                    Outcome::Taken
                }
            }
            KeyName::Up if plain => {
                let changed = self.step_open_menu(false);
                if changed {
                    Outcome::Redraw
                } else {
                    Outcome::Taken
                }
            }
            KeyName::Home if plain => {
                let changed = self.jump_open_menu(true);
                if changed {
                    Outcome::Redraw
                } else {
                    Outcome::Taken
                }
            }
            KeyName::End if plain => {
                let changed = self.jump_open_menu(false);
                if changed {
                    Outcome::Redraw
                } else {
                    Outcome::Taken
                }
            }
            KeyName::Enter | KeyName::Space if plain => {
                let row = self.open_menu_hover();
                match row {
                    Some(r) => self.activate_popup_row(r),
                    None => Outcome::Taken,
                }
            }
            KeyName::Left | KeyName::Right if plain => {
                self.close_popup();
                self.move_focus_horizontal(layout, *key == KeyName::Right)
            }
            _ => Outcome::Taken,
        }
    }

    fn key_breadcrumbs(&mut self, layout: &Layout, key: &KeyName, mods: Mods) -> Outcome<K, M> {
        let plain = !mods.ctrl && !mods.alt && !mods.control && !mods.shift;
        let alt_down = mods.alt && !mods.ctrl && !mods.control && *key == KeyName::Down;

        let shift_f10 =
            *key == KeyName::F(10) && mods.shift && !mods.ctrl && !mods.control && !mods.alt;
        if shift_f10 && self.focused_item == Some(FocusTarget::Star) {
            return Outcome::Event(Event::StarMenuRequested);
        }

        match key {
            KeyName::Left | KeyName::Right if plain => {
                self.move_focus_horizontal(layout, *key == KeyName::Right)
            }
            KeyName::Home if plain => {
                let order = self.focus_order(layout);
                if let Some(&first) = order.first() {
                    self.set_focus_and_reveal(first, layout)
                } else {
                    Outcome::Taken
                }
            }
            KeyName::End if plain => {
                let order = self.focus_order(layout);
                if let Some(&last) = order.last() {
                    self.set_focus_and_reveal(last, layout)
                } else {
                    Outcome::Taken
                }
            }
            KeyName::Enter | KeyName::Space if plain => match self.focused_item {
                Some(FocusTarget::Up) if self.up_enabled => Outcome::Event(Event::UpPressed),
                Some(FocusTarget::Overflow) => self.open_overflow(layout),
                Some(FocusTarget::Segment(i)) => self
                    .segments
                    .get(i)
                    .map(|s| Outcome::Event(Event::SegmentActivated(s.key.clone())))
                    .unwrap_or(Outcome::Taken),
                Some(FocusTarget::Star) => {
                    self.starred = !self.starred;
                    Outcome::Event(Event::StarToggled)
                }
                _ => Outcome::Unused,
            },
            KeyName::Down if plain || alt_down => match self.focused_item {
                Some(FocusTarget::Segment(i))
                    if has_chevron(
                        self.separator,
                        self.trailing_chevron,
                        i,
                        self.segments.len(),
                    ) =>
                {
                    self.open_chevron(layout, i)
                }
                Some(FocusTarget::Overflow) => self.open_overflow(layout),
                _ => Outcome::Unused,
            },
            _ => Outcome::Unused,
        }
    }

    fn focus_order(&self, layout: &Layout) -> Vec<FocusTarget> {
        let mut order = Vec::new();
        if self.show_up && self.up_enabled && layout.up_rect.is_some() {
            order.push(FocusTarget::Up);
        }
        match self.overflow {
            Overflow::Scroll => {
                for i in 0..self.segments.len() {
                    order.push(FocusTarget::Segment(i));
                }
            }
            Overflow::CollapseMiddle => {
                let mut overflow_inserted = false;
                let ov_start = layout.hidden.start;
                for seg in &layout.visible {
                    if !overflow_inserted && layout.overflow_rect.is_some() && seg.index >= ov_start
                    {
                        order.push(FocusTarget::Overflow);
                        overflow_inserted = true;
                    }
                    order.push(FocusTarget::Segment(seg.index));
                }
                if !overflow_inserted && layout.overflow_rect.is_some() {
                    order.push(FocusTarget::Overflow);
                }
            }
        }
        if self.show_star && layout.star_rect.is_some() {
            order.push(FocusTarget::Star);
        }
        order
    }

    fn move_focus_horizontal(&mut self, layout: &Layout, forward: bool) -> Outcome<K, M> {
        let order = self.focus_order(layout);
        if order.is_empty() {
            return Outcome::Unused;
        }
        let next = match self
            .focused_item
            .and_then(|f| order.iter().position(|x| *x == f))
        {
            Some(pos) => {
                if forward {
                    order[(pos + 1).min(order.len() - 1)]
                } else {
                    order[pos.saturating_sub(1)]
                }
            }
            None => {
                if forward {
                    order[0]
                } else {
                    order[order.len() - 1]
                }
            }
        };
        self.set_focus_and_reveal(next, layout)
    }

    fn set_focus_and_reveal(&mut self, target: FocusTarget, layout: &Layout) -> Outcome<K, M> {
        let changed = self.focused_item != Some(target);
        self.focused_item = Some(target);
        if self.overflow == Overflow::Scroll
            && let FocusTarget::Segment(index) = target
        {
            self.scroll_anchor = ScrollAnchor::Reveal {
                base: layout.scroll,
                index,
            };
            return Outcome::Redraw;
        }
        if changed {
            Outcome::Redraw
        } else {
            Outcome::Taken
        }
    }

    fn press_open_popup(&mut self, layout: &Layout, x: f32, y: f32) -> Option<Outcome<K, M>> {
        let popup_kind = match self.popup.as_ref()? {
            OpenPopup::Chevron { segment_index, .. } => (0u8, *segment_index),
            OpenPopup::Overflow { .. } => (1u8, 0),
            OpenPopup::Completions { .. } => (2u8, 0),
        };
        let in_popup = self.popup_contains(x, y);
        if in_popup {
            let row = self.open_menu_mut().and_then(|m| m.row_at(x, y));
            self.popup_pressed = row;
            return Some(Outcome::Redraw);
        }
        // Outside the popup.
        match popup_kind {
            (0, open_idx) => {
                // Chevron menu open: clicking same chevron toggles it closed; clicking another
                // chevron or overflow switches menus; clicking anywhere else closes it.
                match layout.hit(x, y) {
                    Hit::Chevron(i) if i == open_idx => {
                        self.close_popup();
                        Some(Outcome::Redraw)
                    }
                    Hit::Chevron(i) => {
                        self.close_popup();
                        Some(self.open_chevron(layout, i))
                    }
                    Hit::Overflow => {
                        self.close_popup();
                        Some(self.open_overflow(layout))
                    }
                    _ => {
                        self.close_popup();
                        Some(Outcome::Redraw)
                    }
                }
            }
            (1, _) => match layout.hit(x, y) {
                Hit::Overflow => {
                    self.close_popup();
                    Some(Outcome::Redraw)
                }
                Hit::Chevron(i) => {
                    self.close_popup();
                    Some(self.open_chevron(layout, i))
                }
                _ => {
                    self.close_popup();
                    Some(Outcome::Redraw)
                }
            },
            _ => {
                // Completions popup: a press outside the popup is handled by the edit-mode
                // press logic (stay editing inside field, cancel edit outside).
                None
            }
        }
    }

    fn open_chevron(&mut self, layout: &Layout, index: usize) -> Outcome<K, M> {
        let Some(seg) = self.segments.get(index) else {
            return Outcome::Unused;
        };
        let key = seg.key.clone();
        let anchor = layout
            .chevron_rect(index)
            .or_else(|| layout.segment_rect(index))
            .unwrap_or(layout.box_rect);
        let items =
            vec![Item::new(ChevronChoice::Placeholder, self.labels.loading.clone()).enabled(false)];
        let mut menu = Menu::new(items, anchor.x, anchor.bottom(), false)
            .around(anchor)
            .with_look(self.menu_look);
        menu.set_high_contrast(self.high_contrast);
        self.popup_pressed = None;
        self.popup = Some(OpenPopup::Chevron {
            key: key.clone(),
            segment_index: index,
            pending: true,
            menu,
        });
        Outcome::Event(Event::ChevronOpened(key))
    }

    fn open_overflow(&mut self, layout: &Layout) -> Outcome<K, M> {
        let hidden = layout.hidden_segments();
        if hidden.is_empty() {
            return Outcome::Taken;
        }
        let anchor = layout.overflow_rect.unwrap_or(layout.box_rect);
        let items: Vec<Item<usize>> = hidden
            .filter_map(|i| {
                let seg = self.segments.get(i)?;
                let mut item = Item::new(i, seg.label.clone());
                if let Some(icon) = seg.icon {
                    item = item.icon(icon);
                }
                Some(item)
            })
            .collect();
        let mut menu = Menu::new(items, anchor.x, anchor.bottom(), false)
            .around(anchor)
            .with_look(self.menu_look);
        menu.set_high_contrast(self.high_contrast);
        self.popup_pressed = None;
        self.popup = Some(OpenPopup::Overflow { menu });
        Outcome::Event(Event::OverflowOpened)
    }

    fn rebuild_completion_menu(&mut self) {
        if self.completions.is_empty() && self.extra_row.is_none() {
            if matches!(self.popup, Some(OpenPopup::Completions { .. })) {
                self.popup = None;
                self.popup_pressed = None;
            }
            return;
        }
        let mut items: Vec<Item<CompletionChoice>> =
            Vec::with_capacity(self.completions.len() + usize::from(self.extra_row.is_some()));
        for (i, c) in self.completions.iter().enumerate() {
            let mut item = Item::new(CompletionChoice::Suggestion(i), c.label.clone());
            item.hint = c.detail.clone();
            if !c.icon.is_empty() {
                item = item.icon(c.icon);
            }
            items.push(item);
        }
        if let Some(extra) = &self.extra_row {
            let mut item = Item::new(CompletionChoice::Extra, extra.label.clone());
            item.hint = extra.hint.clone();
            if !extra.icon.is_empty() {
                item = item.icon(extra.icon);
            }
            if !self.completions.is_empty() {
                item = item.sep();
            }
            items.push(item);
        }
        let mut menu = Menu::new(items, 0.0, 0.0, false).with_look(self.menu_look);
        menu.set_high_contrast(self.high_contrast);
        self.popup_pressed = None;
        self.popup = Some(OpenPopup::Completions { menu });
    }

    fn commit_completion_choice(&mut self, choice: CompletionChoice) -> Outcome<K, M> {
        self.close_popup();
        match choice {
            CompletionChoice::Suggestion(i) => {
                if let Some(c) = self.completions.get(i) {
                    let val = c.value.clone();
                    self.field.set_text(&val);
                    return Outcome::Event(Event::Submitted(val));
                }
                Outcome::Redraw
            }
            CompletionChoice::Extra => {
                let payload = self
                    .extra_row
                    .as_ref()
                    .filter(|e| !e.value.is_empty())
                    .map(|e| e.value.clone())
                    .unwrap_or_else(|| self.field.text().to_string());
                Outcome::Event(Event::ExtraRowActivated(payload))
            }
        }
    }

    fn activate_popup_row(&mut self, row: usize) -> Outcome<K, M> {
        let popup = self.popup.take();
        self.popup_pressed = None;
        match popup {
            Some(OpenPopup::Chevron {
                key,
                segment_index,
                pending,
                menu,
            }) => {
                let item = menu.items.get(row).filter(|it| it.enabled);
                match item.map(|it| &it.id) {
                    Some(ChevronChoice::Item(id)) => {
                        Outcome::Event(Event::MenuItemChosen(key, id.clone()))
                    }
                    _ => {
                        // Disabled/placeholder row: keep menu open.
                        self.popup = Some(OpenPopup::Chevron {
                            key,
                            segment_index,
                            pending,
                            menu,
                        });
                        Outcome::Taken
                    }
                }
            }
            Some(OpenPopup::Overflow { menu }) => {
                if let Some(item) = menu.items.get(row).filter(|it| it.enabled)
                    && let Some(seg) = self.segments.get(item.id)
                {
                    return Outcome::Event(Event::SegmentActivated(seg.key.clone()));
                }
                Outcome::Redraw
            }
            Some(OpenPopup::Completions { menu }) => {
                if let Some(item) = menu.items.get(row).filter(|it| it.enabled) {
                    let choice = item.id;
                    return self.commit_completion_choice(choice);
                }
                Outcome::Redraw
            }
            None => Outcome::Unused,
        }
    }

    fn popup_contains(&self, x: f32, y: f32) -> bool {
        match &self.popup {
            Some(OpenPopup::Chevron { menu, .. }) => menu.contains(x, y),
            Some(OpenPopup::Overflow { menu }) => menu.contains(x, y),
            Some(OpenPopup::Completions { menu }) => menu.contains(x, y),
            None => false,
        }
    }

    fn open_menu_hover(&self) -> Option<usize> {
        match &self.popup {
            Some(OpenPopup::Chevron { menu, .. }) => menu.hover,
            Some(OpenPopup::Overflow { menu }) => menu.hover,
            Some(OpenPopup::Completions { menu }) => menu.hover,
            None => None,
        }
    }

    fn step_open_menu(&mut self, forward: bool) -> bool {
        let before = self.open_menu_hover();
        match &mut self.popup {
            Some(OpenPopup::Chevron { menu, .. }) => menu.step(forward),
            Some(OpenPopup::Overflow { menu }) => menu.step(forward),
            Some(OpenPopup::Completions { menu }) => menu.step(forward),
            None => return false,
        }
        self.open_menu_hover() != before
    }

    fn jump_open_menu(&mut self, first: bool) -> bool {
        let before = self.open_menu_hover();
        let target = match &self.popup {
            Some(OpenPopup::Chevron { menu, .. }) => find_enabled(&menu.items, first),
            Some(OpenPopup::Overflow { menu }) => find_enabled(&menu.items, first),
            Some(OpenPopup::Completions { menu }) => find_enabled(&menu.items, first),
            None => None,
        };
        if let Some(idx) = target {
            match &mut self.popup {
                Some(OpenPopup::Chevron { menu, .. }) => {
                    menu.highlight(idx);
                }
                Some(OpenPopup::Overflow { menu }) => {
                    menu.highlight(idx);
                }
                Some(OpenPopup::Completions { menu }) => {
                    menu.highlight(idx);
                }
                None => {}
            }
        }
        self.open_menu_hover() != before
    }

    /// Re-anchors any open popup to the current `layout` so resizes and moves never leave a popup
    /// stranded. Called automatically by [`draw_pathbar_popup`].
    pub(crate) fn sync_popup_anchor(&mut self, layout: &Layout) {
        match &mut self.popup {
            Some(OpenPopup::Chevron {
                segment_index,
                menu,
                ..
            }) => {
                let anchor = layout
                    .chevron_rect(*segment_index)
                    .or_else(|| layout.segment_rect(*segment_index))
                    .unwrap_or(layout.box_rect);
                if layout::sane(anchor) {
                    menu.set_around(Around::Below(anchor));
                }
            }
            Some(OpenPopup::Overflow { menu }) => {
                let anchor = layout.overflow_rect.unwrap_or(layout.box_rect);
                if layout::sane(anchor) {
                    menu.set_around(Around::Below(anchor));
                }
            }
            Some(OpenPopup::Completions { menu }) if layout::sane(layout.field_rect) => {
                menu.set_around(Around::Clear(layout.completion_anchor()));
                menu.set_min_width(layout.field_rect.w);
            }
            Some(OpenPopup::Completions { .. }) | None => {}
        }
    }

    fn open_menu_mut(&mut self) -> Option<MenuRefMut<'_, M>> {
        match &mut self.popup {
            Some(OpenPopup::Chevron { menu, .. }) => Some(MenuRefMut::Chevron(menu)),
            Some(OpenPopup::Overflow { menu }) => Some(MenuRefMut::Overflow(menu)),
            Some(OpenPopup::Completions { menu }) => Some(MenuRefMut::Completions(menu)),
            None => None,
        }
    }

    pub(crate) fn shows_pressed_up(&self) -> bool {
        self.armed.is(&PressTarget::Up) && self.hover == Hit::Up && self.up_enabled
    }

    pub(crate) fn shows_pressed_star(&self) -> bool {
        self.armed.is(&PressTarget::Star) && self.hover == Hit::Star
    }

    pub(crate) fn shows_pressed_segment(&self, index: usize) -> bool {
        self.armed.is(&PressTarget::Segment(index)) && self.hover == Hit::Segment(index)
    }
}

/// Internal uniform wrapper over the three typed [`Menu`] variants so routing stays one path.
enum MenuRefMut<'a, M> {
    Chevron(&'a mut Menu<ChevronChoice<M>>),
    Overflow(&'a mut Menu<usize>),
    Completions(&'a mut Menu<CompletionChoice>),
}

impl<M: Clone> MenuRefMut<'_, M> {
    fn set_look(&mut self, look: menu::Look) {
        match self {
            MenuRefMut::Chevron(m) => m.set_look(look),
            MenuRefMut::Overflow(m) => m.set_look(look),
            MenuRefMut::Completions(m) => m.set_look(look),
        }
    }

    fn set_high_contrast(&mut self, on: bool) {
        match self {
            MenuRefMut::Chevron(m) => m.set_high_contrast(on),
            MenuRefMut::Overflow(m) => m.set_high_contrast(on),
            MenuRefMut::Completions(m) => m.set_high_contrast(on),
        }
    }

    fn pointer(&mut self, x: f32, y: f32) -> bool {
        match self {
            MenuRefMut::Chevron(m) => m.pointer(x, y),
            MenuRefMut::Overflow(m) => m.pointer(x, y),
            MenuRefMut::Completions(m) => m.pointer(x, y),
        }
    }

    fn route_pointer(&mut self, x: f32, y: f32) -> crate::popup::PointerOutcome {
        match self {
            MenuRefMut::Chevron(m) => m.route_pointer(x, y),
            MenuRefMut::Overflow(m) => m.route_pointer(x, y),
            MenuRefMut::Completions(m) => m.route_pointer(x, y),
        }
    }

    fn route_wheel(&mut self, x: f32, y: f32, dy: f32) -> crate::popup::PointerOutcome {
        match self {
            MenuRefMut::Chevron(m) => m.route_wheel(x, y, dy),
            MenuRefMut::Overflow(m) => m.route_wheel(x, y, dy),
            MenuRefMut::Completions(m) => m.route_wheel(x, y, dy),
        }
    }

    fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        fn hit_in<T: Clone>(m: &Menu<T>, x: f32, y: f32) -> Option<usize> {
            if !m.contains(x, y) {
                return None;
            }
            (0..m.items.len()).find(|&i| m.items[i].enabled && m.row_rect(i).contains(x, y))
        }
        match self {
            MenuRefMut::Chevron(m) => hit_in(m, x, y),
            MenuRefMut::Overflow(m) => hit_in(m, x, y),
            MenuRefMut::Completions(m) => hit_in(m, x, y),
        }
    }
}

fn find_enabled<T>(items: &[Item<T>], first: bool) -> Option<usize> {
    if first {
        items.iter().position(|it| it.enabled)
    } else {
        items.iter().rposition(|it| it.enabled)
    }
}

fn map_item<A, B>(item: Item<A>, f: impl FnOnce(A) -> B) -> Item<B> {
    Item {
        id: f(item.id),
        label: item.label,
        hint: item.hint,
        icon: item.icon,
        enabled: item.enabled,
        checked: item.checked,
        checkable: item.checkable,
        separator_before: item.separator_before,
    }
}

// ---- optional local filesystem path helpers (mdshared_app::paths) -------------------------------

/// Splits a local filesystem `path` into progressive `(label, PathBuf)` segments for a local file
/// manager, stripping a Windows verbatim prefix (`\\?\...`) through
/// [`mdshared_app::paths::strip_verbatim`] when representable.
///
/// [`PathBar`] itself never calls this helper and makes no filesystem assumptions; callers
/// browsing remote protocols (SFTP, WebDAV, S3) construct `Vec<Segment<K>>` directly.
pub fn segments_from_path(path: &Path) -> Vec<Segment<PathBuf>> {
    let cleaned: PathBuf;
    let target = if let Some(s) = path.to_str()
        && let Some(plain) = mdshared_app::paths::strip_verbatim(s)
    {
        cleaned = PathBuf::from(plain);
        cleaned.as_path()
    } else {
        path
    };

    let mut out = Vec::new();
    let mut acc = PathBuf::new();
    let mut pending_prefix: Option<String> = None;

    for comp in target.components() {
        match comp {
            Component::Prefix(p) => {
                acc.push(p.as_os_str());
                pending_prefix = Some(p.as_os_str().to_string_lossy().into_owned());
            }
            Component::RootDir => {
                acc.push(comp.as_os_str());
                let label = match pending_prefix.take() {
                    Some(pref) => format!("{pref}{}", comp.as_os_str().to_string_lossy()),
                    None => comp.as_os_str().to_string_lossy().into_owned(),
                };
                out.push(Segment::new(label, acc.clone()));
            }
            Component::CurDir => {
                if let Some(pref) = pending_prefix.take() {
                    out.push(Segment::new(pref, acc.clone()));
                }
                acc.push(comp.as_os_str());
                out.push(Segment::new(".", acc.clone()));
            }
            Component::ParentDir => {
                if let Some(pref) = pending_prefix.take() {
                    out.push(Segment::new(pref, acc.clone()));
                }
                acc.push(comp.as_os_str());
                out.push(Segment::new("..", acc.clone()));
            }
            Component::Normal(name) => {
                if let Some(pref) = pending_prefix.take() {
                    out.push(Segment::new(pref, acc.clone()));
                }
                acc.push(name);
                out.push(Segment::new(
                    name.to_string_lossy().into_owned(),
                    acc.clone(),
                ));
            }
        }
    }
    if let Some(pref) = pending_prefix.take() {
        out.push(Segment::new(pref, acc));
    }
    out
}

/// Formats a local filesystem `path` for the inline edit field, stripping any Windows verbatim
/// prefix through [`mdshared_app::paths::strip_verbatim`] when representable.
pub fn edit_text_from_path(path: &Path) -> String {
    if let Some(s) = path.to_str()
        && let Some(plain) = mdshared_app::paths::strip_verbatim(s)
    {
        return plain;
    }
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests;
