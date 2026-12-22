//! Check boxes, row codes and status lines on settings rows ([`Form::show_as_checkbox`],
//! [`Form::set_row_code`], [`Form::set_status`]): the look of mdmail's AI settings page, where a
//! model row has its id in the code font and a check box, and a "Test connection" row says
//! "Connected." under its label. All four marks are by row id, all off by default, and kept
//! through [`Form::set_rows`] as every row mark is. There is no new row kind, no new value and
//! no new tone type: the rows stay [`Row::Toggle`] and the value stays [`Value::Bool`](super::Value).
//!
//! - **A check box** ([`Form::show_as_checkbox`]) draws a toggle row's control as the toolkit's
//!   own check box ([`crate::controls::checkbox::draw`], 18 px, with its hover, press, focus and
//!   disabled looks, empty label), right where the switch's right edge was. [`Form::control_rect`]
//!   of such a row is that 18 by 18 box (a switch's is 40 by 20), and the row is as tall as a
//!   switch row. A press anywhere on the row, not only on the box, flips it, as an HTML label
//!   does. Enter and Space flip it, as they do every control row of the form; **Left and Right do
//!   nothing** (a switch takes them as off and on), and that differs from
//!   [`CheckBox::key`](crate::controls::checkbox::CheckBox::key), which takes Space only. The
//!   box has no motion: [`Form::draw_animated`] draws it as [`Form::draw`] does, on every frame.
//!   A disabled row is drawn in the box's own disabled look, without the fade a disabled switch
//!   gets. [`Form::show_as_switch`] takes the mark off again.
//! - **A row code** ([`Form::set_row_code`]) is a short text in the code font (Mono 11.5, the
//!   muted ink) on the label's line, ending 12 px before the control. It takes its room from the
//!   label, never from the help line, and leaves the label at least 40 px: the code is cut at
//!   the column if it would not fit. An empty text takes it off. Toggle rows only.
//! - **A status line** ([`Form::set_status`]) is a text in the row's help slot, under the label,
//!   with a tone ([`ChipTone`](crate::menu::ChipTone)): the muted ink for Neutral, the
//!   information bar's ink for the others ([`infobar::severity_colors_in`]). It works on any row
//!   with an id, so a text row that carries a [`FieldSuffix`](super::FieldSuffix) (an API key's
//!   Show word and Test button) can say "Connected." under its label: the suffix's parts are
//!   centred on the box and move with it, so a taller row changes none of their sizes or hits.
//!   The help slot's order is: a note's none, then a disabled row's reason (when it has one),
//!   then the status, then [`Form::describe_action`]'s line or the row's own help. A status
//!   makes a row as tall as a row with help is. The text is drawn as given, in one line, cut at
//!   the column: **the application redacts a secret before it passes the text.**
//!
//! A note wins over every mark. A form with none of the marks lays out, draws, hits and takes
//! keys as before; every check below short-circuits on an empty list.
//!
//! Deliberately not here: a new row kind, a mixed state, a glyph in the status, a reserved status
//! line, motion for the box, the same marks on the [`pages`](super::pages) form, and getters (the
//! application holds what it set).

use super::{Form, Row, Target};
use crate::controls::ChoiceLook;
use crate::controls::checkbox::{self, State};
use crate::gfx::{Face, Painter, Rect, Rgb};
use crate::infobar::{Severity, severity_colors_in};
use crate::menu::ChipTone;
use crate::theme::Palette as Colors;

/// The check box's side, which is also its row's control height.
const SIDE: f32 = crate::controls::MARK_SIDE;
/// The room between a row code and the control.
const CODE_GAP: f32 = 12.0;
/// The share of the row a code may take at most.
const CODE_SHARE: f32 = 0.43;
/// The label's least width, as in a row with a pill.
const LABEL_MIN: f32 = 40.0;

/// The marks: the ids drawn as check boxes, the codes and the statuses. One field of the form.
#[derive(Default)]
pub(super) struct Checks {
    boxes: Vec<u32>,
    code: Vec<(u32, String)>,
    status: Vec<(u32, String, ChipTone)>,
}

impl Form {
    /// Draws the toggle row `id` as a check box (see the [module](self)); kept by id through
    /// [`set_rows`](Self::set_rows). Returns whether the form has such a toggle row now.
    pub fn show_as_checkbox(&mut self, id: u32) -> bool {
        if !self.checks.boxes.contains(&id) {
            self.checks.boxes.push(id);
        }
        self.laid = false;
        self.has_toggle(id)
    }

    /// Takes the check box mark off the toggle row `id`: it is a switch again. Returns whether
    /// the form has such a toggle row now.
    pub fn show_as_switch(&mut self, id: u32) -> bool {
        self.checks.boxes.retain(|k| *k != id);
        self.laid = false;
        self.has_toggle(id)
    }

    /// Puts `text` in the code font on the label's line of the toggle row `id`, just before its
    /// control; an empty text takes it off. Kept by id through [`set_rows`](Self::set_rows).
    /// Returns whether `id` is a toggle row now: for any other row it returns false and
    /// changes nothing but the removal of an empty text.
    pub fn set_row_code(&mut self, id: u32, text: impl Into<String>) -> bool {
        let text = text.into();
        self.checks.code.retain(|(k, _)| *k != id);
        self.laid = false;
        let toggle = self.has_toggle(id);
        if toggle && !text.is_empty() {
            self.checks.code.push((id, text));
        }
        toggle
    }

    /// Puts a status line in the help slot of the row `id`, in the tone's ink; `None` (or an
    /// empty text) takes it off. Kept by id through [`set_rows`](Self::set_rows). The row is as
    /// tall as a row with help while it has one. Returns whether the form has a row with that
    /// id now (a header has none); for a row it lacks nothing is kept.
    pub fn set_status(&mut self, id: u32, status: Option<(String, ChipTone)>) -> bool {
        self.checks.status.retain(|(k, ..)| *k != id);
        self.laid = false;
        let there = self.rows.iter().any(|r| r.id() == Some(id));
        if there
            && let Some((text, tone)) = status
            && !text.is_empty()
        {
            self.checks.status.push((id, text, tone));
        }
        there
    }

    fn has_toggle(&self, id: u32) -> bool {
        self.rows
            .iter()
            .any(|r| matches!(r, Row::Toggle { id: k, .. } if *k == id))
    }

    /// Whether row `i` is a toggle row drawn as a check box.
    pub(super) fn is_checkbox(&self, i: usize) -> bool {
        !self.checks.boxes.is_empty()
            && matches!(self.rows.get(i), Some(Row::Toggle { id, .. }) if self.checks.boxes.contains(id))
    }

    /// The width and height of a toggle row's control: a check box's, or the switch's
    /// ([`Style::switch_size`](super::Style::switch_size) on an inline page, else 40 by 20).
    pub(super) fn toggle_size(&self, i: usize) -> (f32, f32) {
        if self.is_checkbox(i) {
            (SIDE, SIDE)
        } else {
            self.switch_wh()
        }
    }

    /// The code text of toggle row `i`, if it has one.
    fn code_of(&self, i: usize) -> Option<&str> {
        if self.checks.code.is_empty() || self.is_note(i) {
            return None;
        }
        let Some(Row::Toggle { id, .. }) = self.rows.get(i) else {
            return None;
        };
        self.checks
            .code
            .iter()
            .find(|(k, _)| k == id)
            .map(|(_, t)| t.as_str())
    }

    /// The status row `i` shows: not on a note, and not under a disabled row's reason.
    pub(super) fn status_of(&self, i: usize) -> Option<(&str, ChipTone)> {
        if self.checks.status.is_empty() || self.is_note(i) {
            return None;
        }
        let id = self.rows.get(i)?.id()?;
        if self.marked_help(i).is_some_and(|h| !h.is_empty()) {
            return None;
        }
        self.checks
            .status
            .iter()
            .find(|(k, ..)| *k == id)
            .map(|(_, t, tone)| (t.as_str(), *tone))
    }

    /// The ink of row `i`'s help line: the status's tone when the status is the line shown,
    /// else the muted ink.
    pub(super) fn help_ink(&self, pal: &Colors, i: usize) -> Rgb {
        let severity = match self.status_of(i) {
            None | Some((_, ChipTone::Neutral)) => return pal.muted,
            Some((_, ChipTone::Info)) => Severity::Info,
            Some((_, ChipTone::Success)) => Severity::Success,
            Some((_, ChipTone::Warning)) => Severity::Warning,
            Some((_, ChipTone::Error)) => Severity::Error,
        };
        severity_colors_in(severity, pal, false).ink
    }

    /// The room a toggle row's code takes from its label, with the gap, and the code's width:
    /// `(0, 0)` for a row with none.
    pub(super) fn code_room(
        &self,
        p: &mut Painter,
        i: usize,
        row: Rect,
        label_x: f32,
    ) -> (f32, f32) {
        let Some(code) = self.code_of(i) else {
            return (0.0, 0.0);
        };
        let ctrl = self.control_rect(i);
        let free = ctrl.x - CODE_GAP - label_x - LABEL_MIN - CODE_GAP;
        let w = p
            .measure(Face::Mono, 11.5, code)
            .ceil()
            .min(CODE_SHARE * row.w)
            .min(free)
            .max(0.0);
        if w > 0.0 {
            (w, w + CODE_GAP)
        } else {
            (0.0, 0.0)
        }
    }

    /// Draws toggle row `i`'s code ending 12 px before its control, on the label's line `cy`.
    pub(super) fn draw_code(&self, p: &mut Painter, pal: &Colors, i: usize, cy: f32, w: f32) {
        if let Some(code) = self.code_of(i)
            && w > 0.0
        {
            let ctrl = self.control_rect(i);
            p.text(
                Face::Mono,
                11.5,
                ctrl.x - CODE_GAP - w,
                cy,
                code,
                pal.muted,
                w + 1.0,
            );
        }
    }

    /// Draws toggle row `i`'s check box in the choice looks of the row's state.
    pub(super) fn draw_checkbox(&self, p: &mut Painter, pal: &Colors, i: usize, ring_on: bool) {
        let Row::Toggle { value, .. } = &self.rows[i] else {
            return;
        };
        let look = ChoiceLook {
            hovered: self.hover == Some(Target::Toggle(i)),
            pressed: self.pressed == Some(Target::Toggle(i)),
            focused: ring_on,
            disabled: self.is_off(i),
            high_contrast: false,
        };
        let state = if *value {
            State::Checked
        } else {
            State::Unchecked
        };
        let pad = crate::controls::MARK_PAD;
        checkbox::draw(p, pal, self.control_rect(i).inset(-pad), "", state, look);
    }
}
