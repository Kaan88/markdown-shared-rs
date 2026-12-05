//! The options of a text area, set by builder methods when it is made or by setters later:
//! wrapping, the tab width and the Tab key, the placeholder, read-only, the maximum length, the
//! menu's words and look, the host timer's name and the double-click timing.

use std::borrow::Cow;
use std::time::Duration;

use super::{TabKey, TextArea};
use crate::menu::Look;
use crate::textfield::EditLabels;

/// How tall the caret is, as a multiple of the size, when only an anchor was asked for, and in
/// an area with a line height of the caller's: what a single-line field draws.
pub(super) const CARET_TEXT_HEIGHT: f32 = 1.25;

/// The least and the most a caret height set by [`TextArea::caret_height`] can be, as a
/// multiple of the size. A caret is never taller than its line box either.
pub(super) const CARET_RANGE: (f32, f32) = (0.5, 2.0);

/// Where a caret that is shorter than its line stands on the line, set by
/// [`TextArea::caret_anchor`]. The default is [`CaretAnchor::Centred`].
///
/// "The text's bottom" is the lowest point the font's letters reach on that line, the baseline
/// plus the font's descent, which the shaper reports for each line. It is neither the bottom
/// of the line box (the line height adds space above and below the text) nor the baseline.
/// An empty line has no letters, so its text bottom is guessed the way its baseline is: a
/// quarter of the size below a baseline at three quarters of the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum CaretAnchor {
    /// The middle of the caret is the middle of the line box (what a taller line height has
    /// drawn since K-caret).
    #[default]
    Centred,
    /// The caret's bottom edge is the text's bottom, so it stands on the line's descent and
    /// rises above the letters by its height less the text's height (an email composer's
    /// caret: 1.15 times the size standing on the text). It is kept inside the line box.
    TextBottom,
}

impl TextArea {
    /// The same area wrapping its lines at the view's width (`true`, the default) or not, with
    /// a horizontal scroll ([`set_wrap`](Self::set_wrap)).
    pub fn wrap(mut self, on: bool) -> TextArea {
        self.set_wrap(on);
        self
    }

    /// Wraps the lines or stops wrapping them. The text at the top of the view stays there.
    pub fn set_wrap(&mut self, on: bool) {
        self.wrap = on;
        self.scroll.x = 0.0;
    }

    pub fn wraps(&self) -> bool {
        self.wrap
    }

    /// The same area with tabs `columns` wide (1 to 16; anything else is held to that).
    pub fn tab_width(mut self, columns: usize) -> TextArea {
        self.tab_width = columns.clamp(1, 16);
        self
    }

    /// The same area with lines `multiple` times the size tall (the default is 1.45). A
    /// `multiple` outside 1.0 to 3.0 is held to that, and one that is not a number gives the
    /// default. Opt-in: an area that never calls this draws as it always did.
    pub fn line_height(mut self, multiple: f32) -> TextArea {
        self.set_line_height(multiple);
        self
    }

    /// Sets the line height, as [`line_height`](Self::line_height) does. The heights kept are
    /// forgotten at the next call that knows the geometry, and the view keeps the text that is
    /// at its top.
    pub fn set_line_height(&mut self, multiple: f32) {
        self.line = if multiple.is_finite() {
            multiple.clamp(super::layout::LINE_RANGE.0, super::layout::LINE_RANGE.1)
        } else {
            super::layout::LINE
        };
    }

    /// The line height as a multiple of the size.
    pub fn line_height_multiple(&self) -> f32 {
        self.line
    }

    /// The same area with a caret `factor` times the size tall (held to 0.5 to 2.0, and never
    /// taller than its line box), placed by [`caret_anchor`](Self::caret_anchor), centred
    /// unless that was set. A `factor` that is not a finite number is ignored. Opt-in: an
    /// area that never calls this or `caret_anchor` keeps its caret exactly as it was (see
    /// [`caret_rect`](Self::caret_rect)). The drawn caret, `caret_rect`, the input method's
    /// place and scrolling all use the same rectangle.
    pub fn caret_height(mut self, factor: f32) -> TextArea {
        self.set_caret_height(Some(factor));
        self
    }

    /// Sets the caret height as [`caret_height`](Self::caret_height) does; `None` goes back to
    /// the caret the area had without it. A `Some` that is not a finite number changes
    /// nothing.
    pub fn set_caret_height(&mut self, factor: Option<f32>) {
        match factor {
            None => self.caret_factor = None,
            Some(f) if f.is_finite() => {
                self.caret_factor = Some(f.clamp(CARET_RANGE.0, CARET_RANGE.1));
            }
            Some(_) => {}
        }
    }

    /// The caret height factor set, or `None` for the area's own caret.
    pub fn caret_height_factor(&self) -> Option<f32> {
        self.caret_factor
    }

    /// The same area with its caret placed by `anchor` ([`CaretAnchor`]). Without a
    /// [`caret_height`](Self::caret_height) the caret is 1.25 times the size tall.
    pub fn caret_anchor(mut self, anchor: CaretAnchor) -> TextArea {
        self.caret_anchor = anchor;
        self
    }

    /// Sets where the caret stands, as [`caret_anchor`](Self::caret_anchor) does.
    pub fn set_caret_anchor(&mut self, anchor: CaretAnchor) {
        self.caret_anchor = anchor;
    }

    /// Where the caret stands on its line.
    pub fn caret_anchoring(&self) -> CaretAnchor {
        self.caret_anchor
    }

    /// The same area with Tab doing `key` ([`TabKey`]; the default inserts a tab).
    pub fn tab_key(mut self, key: TabKey) -> TextArea {
        self.tab_key = key;
        self
    }

    /// Sets what Tab does.
    pub fn set_tab_key(&mut self, key: TabKey) {
        self.tab_key = key;
    }

    /// The same area showing `text` while it is empty.
    pub fn placeholder(mut self, text: &str) -> TextArea {
        self.placeholder = text.to_owned();
        self
    }

    /// Sets the text shown while the area is empty.
    pub fn set_placeholder(&mut self, text: &str) {
        self.placeholder = text.to_owned();
    }

    /// The same area read-only ([`set_read_only`](Self::set_read_only)).
    pub fn read_only(mut self, on: bool) -> TextArea {
        self.set_read_only(on);
        self
    }

    /// Makes the area read-only: it still moves, selects, copies, scrolls and finds, and refuses
    /// typing, deleting, cutting, pasting, undo, redo and replace.
    pub fn set_read_only(&mut self, on: bool) {
        self.read_only = on;
        if on {
            self.preedit = None;
        }
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// The same area holding at most `chars` chars ([`set_max_chars`](Self::set_max_chars)).
    pub fn max_chars(mut self, chars: usize) -> TextArea {
        self.max_chars = Some(chars);
        self
    }

    /// Holds the text to at most `chars` chars (`None`: no limit). Typing and pasting past it
    /// are cut to fit, on a cluster boundary, and what fits replaces the selection; when nothing
    /// of them fits, nothing changes and the selection stays. A text already longer stays as it
    /// is, and only gets shorter. [`replace`](Self::replace) and [`replace_all`](Self::replace_all) refuse a
    /// replacement that does not fit rather than cut it. [`set_text`](Self::set_text) and
    /// [`replace_range`](Self::replace_range) are not cut.
    pub fn set_max_chars(&mut self, chars: Option<usize>) {
        self.max_chars = chars;
    }

    /// The same area with its menu worded by `labels` (Cut, Copy, Paste, Select all).
    pub fn labels(mut self, labels: EditLabels) -> TextArea {
        self.labels = Some(labels);
        self
    }

    /// The same area with its menu's Undo and Redo worded `undo` and `redo`.
    pub fn undo_labels(
        mut self,
        undo: impl Into<Cow<'static, str>>,
        redo: impl Into<Cow<'static, str>>,
    ) -> TextArea {
        self.undo_words = Some((undo.into(), redo.into()));
        self
    }

    /// The same area with its menu drawn in `look`.
    pub fn menu_look(mut self, look: Look) -> TextArea {
        self.look = Some(look);
        self
    }

    /// The same area with its host timer called `name`. Give each area in a window its own.
    pub fn timer_name(mut self, name: &'static str) -> TextArea {
        self.timer = name;
        self
    }

    /// The name of the host timer this area sets.
    pub fn timer(&self) -> &'static str {
        self.timer
    }

    /// The same area with this double-click time and distance (logical px each way) instead of
    /// the system's.
    pub fn timing(mut self, interval: Duration, slop: (f32, f32)) -> TextArea {
        self.pointer.set_timing(interval, slop);
        self
    }
}
