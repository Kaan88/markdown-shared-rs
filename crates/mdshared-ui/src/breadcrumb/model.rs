//! Core [`PathBar`] state, configuration builders, layout entry points, focus/popup
//! reconciliation, and optional local filesystem path helpers.

use std::path::{Component, Path, PathBuf};

use crate::cursor::Cursor;
use crate::gfx::{Face, Painter, Rect};
use crate::menu;
use crate::press::{Armed, LetGo};
use crate::textfield::{FieldArea, FieldHit, FieldInput, TextField};
use crate::tokens::Sizes;

use super::layout::{
    Hit, Layout, LayoutParams, ScrollAnchor, compute_layout, preferred_width, sane,
};
use super::popup::OpenPopup;
use super::{
    Completion, Event, ExtraRow, FocusTarget, Labels, MessageTone, Outcome, Overflow, RADIUS,
    RequestId, Segment, Separator, TEXT,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PressTarget {
    Up,
    ScrollLeft,
    ScrollRight,
    Segment(usize),
    Star,
}

/// Breadcrumb path bar model. See the [module](super) documentation.
pub struct PathBar<K = String, M = String> {
    pub(crate) segments: Vec<Segment<K>>,
    /// Path text used when entering edit mode; when `None`, segment labels are joined.
    pub(crate) edit_text: Option<String>,
    pub(crate) separator: Separator,
    pub(crate) trailing_chevron: bool,
    pub(crate) overflow: Overflow,
    pub(crate) show_up: bool,
    pub(crate) up_enabled: bool,
    pub(crate) show_star: bool,
    pub(crate) starred: bool,
    pub(crate) fit_content: bool,
    pub(crate) editing: bool,
    pub(crate) field: TextField,
    pub(crate) field_input: FieldInput,
    pub(crate) placeholder: String,
    pub(crate) message: Option<(String, MessageTone)>,
    pub(crate) completions: Vec<Completion>,
    /// The `(RequestId, text)` pair that `self.completions` were populated for (H1 / H2 / M2).
    pub(crate) completions_for: Option<(RequestId, String)>,
    /// The active completion request `(RequestId, query_text)` (H1 / M2).
    pub(crate) completion_request: Option<(RequestId, String)>,
    pub(crate) completion_pending: bool,
    /// Set only when `reconcile` suspends an open completion popup because `field_rect` collapsed
    /// to empty, so widening reopens it while explicit dismissal (`close_popup`, `cancel`, Enter
    /// submit, text change, end of edit) stays closed.
    pub(crate) completions_suspended: bool,
    pub(crate) extra_row: Option<ExtraRow>,
    pub(crate) popup: Option<OpenPopup<K, M>>,
    /// Row index a primary press went down on inside an open popup menu.
    pub(crate) popup_pressed: Option<usize>,
    pub(crate) hover: Hit,
    pub(crate) armed: Armed<PressTarget>,
    pub(crate) focused_item: Option<FocusTarget>,
    pub(crate) scroll_anchor: ScrollAnchor,
    pub(crate) labels: Labels,
    pub(crate) sizes: Sizes,
    pub(crate) menu_look: menu::Look,
    pub(crate) high_contrast: bool,
    pub(crate) next_request: u64,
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
    /// An empty path bar with [`Separator::Chevron`], [`Overflow::CollapseMiddle`], `fit_content`
    /// off, and both the Up button and Star toggle turned off.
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
            fit_content: false,
            editing: false,
            field: TextField::new(),
            field_input: FieldInput::new(),
            placeholder: String::new(),
            message: None,
            completions: Vec::new(),
            completions_for: None,
            completion_request: None,
            completion_pending: false,
            completions_suspended: false,
            extra_row: None,
            popup: None,
            popup_pressed: None,
            hover: Hit::Outside,
            armed: Armed::new(),
            focused_item: None,
            scroll_anchor: ScrollAnchor::End,
            labels: Labels::english(),
            sizes: Sizes::DEFAULT,
            menu_look: menu::Look::ROUNDED,
            high_contrast: false,
            next_request: 1,
        }
    }

    pub(crate) fn alloc_request(&mut self) -> RequestId {
        let id = RequestId(self.next_request);
        self.next_request = self.next_request.saturating_add(1).max(1);
        id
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

    /// Constrains the bar's painted frame (including Up and Star) in breadcrumb mode to its
    /// content width so [`Layout::remaining_rect`] returns the genuinely unused space to the
    /// right (for placing an adjacent inline control such as a filter box). Off by default: the
    /// bar fills its given rectangle.
    pub fn with_fit_content(mut self, on: bool) -> Self {
        self.fit_content = on;
        self
    }

    /// Sets [`Self::with_fit_content`] on an existing bar.
    pub fn set_fit_content(&mut self, on: bool) {
        self.fit_content = on;
    }

    /// Whether [`Self::with_fit_content`] is enabled.
    pub fn fit_content(&self) -> bool {
        self.fit_content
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

    /// Sets the token [`Sizes`] used consistently by measurement, [`Self::field_area`] and
    /// drawing (L2). Defaults to [`Sizes::DEFAULT`].
    pub fn with_sizes(mut self, sizes: Sizes) -> Self {
        self.sizes = sizes;
        self
    }

    /// Updates the token [`Sizes`] used for measurement, hit-testing and drawing.
    pub fn set_sizes(&mut self, sizes: Sizes) {
        self.sizes = sizes;
    }

    /// Current token [`Sizes`].
    pub fn sizes(&self) -> Sizes {
        self.sizes
    }

    /// The effective sanitized text size used across measurement, [`Self::field_area`] and
    /// drawing.
    pub fn text_size(&self) -> f32 {
        let v = self.sizes.text;
        if v.is_finite() && (6.0..=48.0).contains(&v) {
            v
        } else {
            TEXT
        }
    }

    /// Effective sanitized frame corner radius.
    pub(crate) fn frame_radius(&self) -> f32 {
        let v = self.sizes.radius;
        if v.is_finite() && (0.0..=32.0).contains(&v) {
            v
        } else {
            RADIUS
        }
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
        self.completions_for = None;
        self.completion_request = None;
        self.completion_pending = false;
        self.completions_suspended = false;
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
    pub(crate) fn default_edit_string(&self) -> String {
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

    // ---- edit mode state & accessors ------------------------------------------------------------

    /// Whether the bar is currently showing the inline text field.
    pub fn is_editing(&self) -> bool {
        self.editing
    }

    /// Switches into inline edit mode with the current path text selected whole, emitting
    /// [`Event::EditBegan`]. If already editing, selects all of the current draft text without
    /// replacing it and returns [`Outcome::Redraw`] (M3).
    pub fn begin_edit(&mut self) -> Outcome<K, M> {
        if self.editing {
            self.field.select_all();
            return Outcome::Redraw;
        }
        let initial = self.default_edit_string();
        self.begin_edit_with(&initial)
    }

    /// Switches into inline edit mode pre-filled with `initial` selected whole. Always replaces
    /// the field's text with `initial`.
    pub fn begin_edit_with(&mut self, initial: &str) -> Outcome<K, M> {
        let was_editing = self.editing;
        self.editing = true;
        self.popup = None;
        self.popup_pressed = None;
        self.armed.cancel();
        self.completions.clear();
        self.completions_for = None;
        self.completions_suspended = false;
        self.extra_row = None;
        self.message = None;
        self.field.set_text(initial);
        self.field.select_all();
        let req = self.alloc_request();
        self.completion_request = Some((req, self.field.text().to_string()));
        self.completion_pending = true;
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
        self.completions_for = None;
        self.completion_request = None;
        self.completion_pending = false;
        self.completions_suspended = false;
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

    /// Replaces the inline edit field's text while in edit mode, clears any message, invalidates
    /// stale completions and extra row, allocates a fresh [`Self::completion_request`], and emits
    /// [`Event::TextChanged`] (H1; also the supported route for `a11y::Request::SetValue`).
    /// Returns [`Outcome::Unused`] when not editing.
    pub fn set_field_text(&mut self, text: &str) -> Outcome<K, M> {
        if !self.editing {
            return Outcome::Unused;
        }
        self.field.set_text(text);
        self.message = None;
        self.invalidate_completions();
        Outcome::Event(Event::TextChanged(self.field.text().to_string()))
    }

    /// The underlying single-line [`TextField`].
    pub fn field(&self) -> &TextField {
        &self.field
    }

    /// Mutable access to the underlying [`TextField`] for selection, styling, and caret
    /// operations only (L2).
    ///
    /// Completion generation tracking is guaranteed **only** for text changes made through
    /// [`PathBar`] ([`Self::set_field_text`] and keyboard/pointer/IME input). Do not mutate the
    /// text string directly via `field_mut()`.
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

    /// The [`FieldArea`] of the inline edit field for `layout` and `scale`, using the bar's
    /// single effective [`Self::text_size`] (L2).
    pub fn field_area(&self, layout: &Layout, scale: f32) -> FieldArea {
        let frame = if sane(layout.field_rect) {
            layout.field_rect
        } else {
            Rect::default()
        };
        FieldArea::new(
            frame,
            FieldHit {
                area: layout.text_rect,
                face: Face::Ui,
                size: self.text_size(),
                scale,
            },
        )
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
                fit_content: self.fit_content,
                editing: self.editing,
                has_message: self.message.is_some(),
                scroll_anchor: self.scroll_anchor,
            },
            &self.segments,
            measure,
        )
    }

    /// Computes the [`Layout`] for `area` by measuring segment labels with `p` at
    /// [`Self::text_size`] (`Face::Semibold` for the final segment, `Face::Ui` for ancestors).
    ///
    /// Prefer [`Self::layout_mut`] when you have `&mut PathBar` so focus and open popups are
    /// reconciled immediately against the new geometry (M1).
    pub fn layout(&self, p: &mut Painter, area: Rect) -> Layout {
        let size = self.text_size();
        self.layout_with(area, |_, label, is_last| {
            let face = if is_last { Face::Semibold } else { Face::Ui };
            p.measure(face, size, label)
        })
    }

    /// Combined [`Self::layout_with`] + [`Self::reconcile`] (M1): computes the layout for `area`
    /// and immediately reconciles focus and open popups against it.
    pub fn layout_with_mut(
        &mut self,
        area: Rect,
        measure: impl FnMut(usize, &str, bool) -> f32,
    ) -> Layout {
        let layout = self.layout_with(area, measure);
        self.reconcile(&layout);
        layout
    }

    /// Combined [`Self::layout`] + [`Self::reconcile`] (M1): the recommended per-frame entry point
    /// when `&mut PathBar` is available, guaranteeing stale focus and vanished popups are cleaned
    /// up before drawing or handling async worker replies.
    pub fn layout_mut(&mut self, p: &mut Painter, area: Rect) -> Layout {
        let layout = self.layout(p, area);
        self.reconcile(&layout);
        layout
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
    /// scrolling, measured with `p` at [`Self::text_size`].
    pub fn preferred_width(&self, p: &mut Painter) -> f32 {
        let size = self.text_size();
        self.preferred_width_with(|_, label, is_last| {
            let face = if is_last { Face::Semibold } else { Face::Ui };
            p.measure(face, size, label)
        })
    }

    // ---- focus, hover, cursor & reconciliation --------------------------------------------------

    /// Which breadcrumb control currently holds internal keyboard focus, if any.
    pub fn focused_item(&self) -> Option<FocusTarget> {
        self.focused_item
    }

    /// Sets the internally focused breadcrumb control (e.g. when Tab enters the bar).
    pub fn set_focused_item(&mut self, target: Option<FocusTarget>) {
        self.focused_item = target;
    }

    /// Reconciles `focused_item` and open popups against `layout` (M4, M6):
    ///
    /// - A focused segment that collapsed into `"…"` moves focus to [`FocusTarget::Overflow`].
    /// - In [`Overflow::Scroll`], a focused segment that panned out of view moves focus to the
    ///   nearest visible segment, and a focused scroll button that disappeared at an end moves
    ///   focus to the adjacent visible segment.
    /// - A chevron popup whose anchor disappeared, or an overflow popup whose anchor disappeared
    ///   or whose collapsed range changed (M1), is closed (clearing any pending row press and
    ///   rejecting late async replies).
    ///
    /// Call this after [`Self::layout`] / [`Self::layout_with`] whenever the bar's width or
    /// scroll changes and before processing async worker replies. Input entry points also call
    /// it; drawing functions never mutate semantic state (M6). Returns `true` if state changed.
    pub fn reconcile(&mut self, layout: &Layout) -> bool {
        let mut changed = false;
        if !self.editing
            && let Some(cur) = self.focused_item
        {
            let next = self.effective_focus(layout);
            if next != Some(cur) {
                self.focused_item = next;
                changed = true;
            }
        }
        let suspend_completions = matches!(self.popup, Some(OpenPopup::Completions { .. }))
            && self.editing
            && !sane(layout.field_rect);
        let close_popup = match &self.popup {
            Some(OpenPopup::Chevron { segment_index, .. }) => {
                self.editing || layout.chevron_rect(*segment_index).is_none()
            }
            Some(OpenPopup::Overflow { hidden, .. }) => {
                self.editing
                    || layout.overflow_rect.is_none()
                    || layout.hidden_segments() != *hidden
            }
            Some(OpenPopup::Completions { .. }) => !self.editing || !sane(layout.field_rect),
            None => false,
        };
        if close_popup {
            self.close_popup();
            if suspend_completions {
                self.completions_suspended = true;
            }
            changed = true;
        }
        // Only reopen a completion popup that was suspended by a collapsed field_rect (never
        // after explicit close_popup, cancel, Enter submit, or text change).
        if self.completions_suspended && sane(layout.field_rect) {
            self.completions_suspended = false;
            if self.editing
                && self.popup.is_none()
                && !self.field_input.menu_open()
                && (self.has_fresh_completions() || self.extra_row.is_some())
            {
                self.rebuild_completion_menu();
                changed |= self.popup.is_some();
            }
        }
        changed
    }

    /// The effective focus target for `layout` without mutating `self` (used by `draw`, `a11y`
    /// and `reconcile` so keyboard activation, focus ring and `a11y` focus always agree on one
    /// visible control, H2 / M3).
    pub(crate) fn effective_focus(&self, layout: &Layout) -> Option<FocusTarget> {
        if self.editing {
            return None;
        }
        let cur = self.focused_item?;
        match cur {
            FocusTarget::Up if self.show_up && self.up_enabled && layout.up_rect.is_some() => {
                Some(FocusTarget::Up)
            }
            FocusTarget::ScrollLeft => {
                if layout.scroll_left_rect.is_some() {
                    Some(FocusTarget::ScrollLeft)
                } else {
                    layout
                        .visible
                        .first()
                        .map(|s| FocusTarget::Segment(s.index))
                        .or_else(|| self.focus_order(layout).first().copied())
                }
            }
            FocusTarget::ScrollRight => {
                if layout.scroll_right_rect.is_some() {
                    Some(FocusTarget::ScrollRight)
                } else {
                    layout
                        .visible
                        .last()
                        .map(|s| FocusTarget::Segment(s.index))
                        .or_else(|| self.focus_order(layout).last().copied())
                }
            }
            FocusTarget::Star if self.show_star && layout.star_rect.is_some() => {
                Some(FocusTarget::Star)
            }
            FocusTarget::Overflow if layout.overflow_rect.is_some() => Some(FocusTarget::Overflow),
            FocusTarget::Segment(i) => {
                if layout.segment_rect(i).is_some() {
                    Some(FocusTarget::Segment(i))
                } else if layout.overflow_rect.is_some() {
                    Some(FocusTarget::Overflow)
                } else if let Some(nearest) = layout
                    .visible
                    .iter()
                    .min_by_key(|s| s.index.abs_diff(i))
                    .map(|s| FocusTarget::Segment(s.index))
                {
                    Some(nearest)
                } else {
                    self.focus_order(layout).first().copied()
                }
            }
            _ => self.focus_order(layout).first().copied(),
        }
    }

    /// Visual left-to-right focus order for `layout`, matching `draw` and `a11y` (H2 / M3 / L3).
    pub(crate) fn focus_order(&self, layout: &Layout) -> Vec<FocusTarget> {
        let mut order = Vec::new();
        if self.show_up && self.up_enabled && layout.up_rect.is_some() {
            order.push(FocusTarget::Up);
        }
        if layout.scroll_left_rect.is_some() {
            order.push(FocusTarget::ScrollLeft);
        }
        let mut overflow_inserted = false;
        let ov_start = layout.hidden.start;
        for seg in &layout.visible {
            if !overflow_inserted && layout.overflow_rect.is_some() && seg.index >= ov_start {
                order.push(FocusTarget::Overflow);
                overflow_inserted = true;
            }
            order.push(FocusTarget::Segment(seg.index));
        }
        if !overflow_inserted && layout.overflow_rect.is_some() {
            order.push(FocusTarget::Overflow);
        }
        if layout.scroll_right_rect.is_some() {
            order.push(FocusTarget::ScrollRight);
        }
        if self.show_star && layout.star_rect.is_some() {
            order.push(FocusTarget::Star);
        }
        order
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
            Hit::Overflow
            | Hit::ScrollLeft
            | Hit::ScrollRight
            | Hit::Segment(_)
            | Hit::Chevron(_)
            | Hit::Star => Cursor::Hand,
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

    pub(crate) fn shows_pressed_up(&self) -> bool {
        self.armed.is(&PressTarget::Up) && self.hover == Hit::Up && self.up_enabled
    }

    pub(crate) fn shows_pressed_scroll_left(&self) -> bool {
        self.armed.is(&PressTarget::ScrollLeft) && self.hover == Hit::ScrollLeft
    }

    pub(crate) fn shows_pressed_scroll_right(&self) -> bool {
        self.armed.is(&PressTarget::ScrollRight) && self.hover == Hit::ScrollRight
    }

    pub(crate) fn shows_pressed_star(&self) -> bool {
        self.armed.is(&PressTarget::Star) && self.hover == Hit::Star
    }

    pub(crate) fn shows_pressed_segment(&self, index: usize) -> bool {
        self.armed.is(&PressTarget::Segment(index)) && self.hover == Hit::Segment(index)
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
