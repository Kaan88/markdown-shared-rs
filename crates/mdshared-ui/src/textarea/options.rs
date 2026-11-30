//! The options of a text area, set by builder methods when it is made or by setters later:
//! wrapping, the tab width and the Tab key, the placeholder, read-only, the maximum length, the
//! menu's words and look, the host timer's name and the double-click timing.

use std::borrow::Cow;
use std::time::Duration;

use super::{TabKey, TextArea};
use crate::menu::Look;
use crate::textfield::EditLabels;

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
        self.labels = labels;
        self
    }

    /// The same area with its menu's Undo and Redo worded `undo` and `redo`.
    pub fn undo_labels(
        mut self,
        undo: impl Into<Cow<'static, str>>,
        redo: impl Into<Cow<'static, str>>,
    ) -> TextArea {
        self.undo_words = (undo.into(), redo.into());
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
