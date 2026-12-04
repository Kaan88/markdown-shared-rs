//! The small opt-in knobs of the inline settings page that an application's own mock-up asked
//! for (K-set): how tall the rows are, where the headings start, the colours of the segmented
//! track and the drop-down, how wide the drop-down is, which choices are segments, how tall a
//! layout preview's label is, and a help line under an action row. Every one is off until it is
//! set, and a form that sets none draws and lays out exactly as it did before them.
//!
//! The ones that are plain numbers or colours are fields of [`Style`](super::Style)
//! ([`row_pad_y`](super::Style::row_pad_y), [`row_pad_y_help`](super::Style::row_pad_y_help),
//! [`heading_inset`](super::Style::heading_inset),
//! [`segment_track`](super::Style::segment_track),
//! [`dropdown_colours`](super::Style::dropdown_colours),
//! [`dropdown_width`](super::Style::dropdown_width),
//! [`layout_label_h`](super::Style::layout_label_h)); the ones that name a row are marks on the
//! form by the row's id, kept through [`Form::set_rows`] as [`Form::show_as_slider`] is:
//! [`Form::show_as_segments`] and [`Form::describe_action`]. The rows with several controls
//! at their right are in `settings/trailing.rs`.
//!
//! Why an action row's help is a mark and not [`Row::help`](super::Row::help): a
//! [`Row::Action`](super::Row::Action) has no field to hold it, and a new field would break every
//! application that matches the row without `..`. The existing `help` on an action row stays
//! ignored, as it has always been.
//!
//! Deliberately not here: a number for each size of every row (the pad is the knob, the
//! height follows from it and the control), colours that depend on the palette (the caller sets
//! the style again when its theme changes), and anything in the dialog's own geometry: the
//! paddings and the heading inset are the inline page's.

use super::{Form, INLINE_ROW_PAD_Y, Row};

/// A style number held to `lo..=hi`; `None` when it is not a finite number.
fn within(v: f32, lo: f32, hi: f32) -> Option<f32> {
    v.is_finite().then(|| v.clamp(lo, hi))
}

impl Form {
    /// Draws the choice row `id` as segments however many options it has and however wide they
    /// are, where it would be a drop-down past four options or 330 px (see
    /// [`is_segmented`](Self::is_segmented)). Kept by id through
    /// [`set_rows`](Self::set_rows). The segments are as wide as their words, so a row with many
    /// options runs left past the column: use it for a few short words. Returns whether the
    /// form has such a choice row now.
    pub fn show_as_segments(&mut self, id: u32) -> bool {
        // The mirror mark ([`Form::show_as_dropdown`]): the later call wins.
        self.marks.drop_dropdown(id);
        if !self.segmented.contains(&id) {
            self.segmented.push(id);
        }
        self.laid = false;
        self.rows
            .iter()
            .any(|r| matches!(r, Row::Choice { id: k, .. } if *k == id))
    }

    /// Gives the action row `id` a line of help under its label (the label and the line as a
    /// row with [`Row::help`](super::Row::help) has them, and the row as tall as such a row); an
    /// empty `text` takes it away. Kept by id through [`set_rows`](Self::set_rows). Returns
    /// whether the form has such an action row now.
    pub fn describe_action(&mut self, id: u32, text: impl Into<String>) -> bool {
        let text = text.into();
        self.action_help.retain(|(k, _)| *k != id);
        if !text.is_empty() {
            self.action_help.push((id, text));
        }
        self.laid = false;
        self.rows
            .iter()
            .any(|r| matches!(r, Row::Action { id: k, .. } if *k == id))
    }

    /// Whether choice row `i` was marked by [`show_as_segments`](Self::show_as_segments).
    pub(super) fn is_forced_segments(&self, i: usize) -> bool {
        match self.rows.get(i) {
            Some(Row::Choice { id, .. }) => self.segmented.contains(id),
            _ => false,
        }
    }

    /// Row `i`'s help line: a row's own, or for an action row the one
    /// [`describe_action`](Self::describe_action) gave it. A note has none and a disabled row
    /// has its reason (`settings/row_marks.rs`). Empty for none.
    pub(super) fn help_of(&self, i: usize) -> &str {
        if let Some((text, _)) = self.status_of(i) {
            return text;
        }
        if let Some(h) = self.marked_help(i) {
            return h;
        }
        match self.rows.get(i) {
            Some(Row::Action { id, .. }) => self
                .action_help
                .iter()
                .find(|(k, _)| k == id)
                .map_or("", |(_, t)| t.as_str()),
            Some(r) => r.help_text(),
            None => "",
        }
    }

    /// The room above and below an inline row's text and control: the style's, held to
    /// 0..=32, else the kit's [`INLINE_ROW_PAD_Y`].
    pub(super) fn row_pad(&self, help: bool) -> f32 {
        let set = if help {
            self.style.row_pad_y_help
        } else {
            self.style.row_pad_y
        };
        set.and_then(|v| within(v, 0.0, 32.0))
            .unwrap_or(INLINE_ROW_PAD_Y)
    }

    /// How far in from the column's edge the headings start: the style's, held to 0..=64.
    pub(super) fn heading_inset(&self) -> f32 {
        within(self.style.heading_inset, 0.0, 64.0).unwrap_or(0.0)
    }

    /// A drop-down field's width: the style's fixed one, held to 40..=600, else `fitted`.
    pub(super) fn dropdown_w(&self, fitted: f32) -> f32 {
        self.style
            .dropdown_width
            .and_then(|v| within(v, 40.0, 600.0))
            .unwrap_or(fitted)
    }

    /// The height of a layout preview's label line: the style's, held to 8..=48, else 16.
    pub(super) fn layout_label(&self) -> f32 {
        self.style
            .layout_label_h
            .and_then(|v| within(v, 8.0, 48.0))
            .unwrap_or(super::pickers::LAYOUT_LABEL)
    }
}
