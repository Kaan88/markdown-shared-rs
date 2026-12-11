//! Four opt-in marks on the rows of the settings [`Form`], for a page that shows a setting
//! that cannot be changed now, a line of plain information, or a value to read: a note
//! ([`Form::show_as_note`]), a disabled row with its reason ([`Form::set_disabled`]), a
//! read-only value ([`Form::show_as_value`]) and a choice forced to be a drop-down
//! ([`Form::show_as_dropdown`]). They are marks on the form by the row's id, kept through
//! [`Form::set_rows`] as [`Form::show_as_segments`] is, and each says whether the form has a
//! matching row now. A form that sets none of them lays out, draws, hit-tests and walks the
//! keyboard exactly as it did before them.
//!
//! What each does to a row:
//! - **A note** is one muted line of the row's label, with no control and no help line. The row is
//!   not a keyboard stop, the pointer does nothing on it, and it reports nothing. It is as tall
//!   as the line and its padding, so it is shorter than a row with a control. Any row with an id
//!   can be a note, and a note wins over every other mark on the row.
//! - **A paragraph** ([`Form::show_as_paragraph`]) is a note whose words wrap onto as many lines
//!   as its column needs, the row as tall as they are (inline only: in the dialog form it is a
//!   note). No line is drawn above it or inside it, so it reads as part of the row before it: the
//!   longer explanation, or what pressing that row's button will do.
//! - **A disabled row** is drawn as the paged dialog draws a disabled
//!   [`Item`](super::pages::Item): its label faint, its control faded, and its reason in the place
//!   of the help line, muted, so the row is as tall as a row with help. It is skipped by Tab and
//!   the arrows, and presses, drags and keys do nothing on it (the wheel scrolls the page over it, as
//!   over any row). The application
//!   can still set its value ([`Form::set_value`]) and see the new value drawn.
//! - **A value row** is a text, number or choice row drawn as its label at the left and its value
//!   as plain muted text at the right, ending where a control would end: the text itself, the
//!   number with its unit, or the chosen option's words. It has no field and no button, it is
//!   not a keyboard stop, and the pointer does nothing on it. It is as tall as a row with a
//!   control, so a row that changes between a field and a value does not make the page jump.
//!   A secret text row is refused: its dots would say nothing, and its text must not be drawn.
//! - **A forced drop-down** is a choice row drawn as the drop-down even when it has four or fewer
//!   short options, where it would be segments. It is the mirror of
//!   [`Form::show_as_segments`]: a row given both marks takes the later call.
//!
//! All four work in the dialog form too, since they only change what a row is, not where it
//! stands. A row of a picture kind ([`Form::show_as_theme_cards`] and the rest) that is a note
//! or a value is the plain line instead of its pictures.
//!
//! Deliberately not here: a way to disable a whole group at once (mark each row), a value row
//! that opens an editor when clicked (that is a button), and a reason that wraps over several
//! lines (it is one line, cut where the column ends, like any help line: a paragraph under the
//! row is the way to say more).

use super::{Form, Row, TOGGLE_H, number_text};
use crate::gfx::{Face, Painter, Rect};
use crate::theme::Palette as Colors;

/// The ids the four marks were given, and each disabled row's reason; the notes that are
/// paragraphs, and their lines as last laid out.
#[derive(Default)]
pub(super) struct Marks {
    notes: Vec<u32>,
    values: Vec<u32>,
    dropdowns: Vec<u32>,
    disabled: Vec<(u32, String)>,
    paragraphs: Vec<u32>,
    lines: Vec<(u32, Vec<String>)>,
}

impl Marks {
    /// Takes the forced drop-down mark off `id` ([`Form::show_as_segments`] came after it).
    pub(super) fn drop_dropdown(&mut self, id: u32) {
        self.dropdowns.retain(|k| *k != id);
    }
}

/// The side room of a plain row's text, as a control has it.
const SIDE: f32 = 14.0;

/// A paragraph's line, and the room above its first line and below its last.
pub(super) const PARAGRAPH_LINE: f32 = 18.0;
const PARAGRAPH_PAD: f32 = 8.0;
const PARAGRAPH_PAD_COMPACT: f32 = 6.0;

impl Form {
    /// Draws the row `id` as a note: one muted line of its label, with no control. The row is not
    /// a keyboard stop, ignores the pointer and reports nothing, and its help line is not
    /// drawn. Any kind of row with an id can be a note, for an empty state ("Nothing to
    /// recover"). Kept by id through [`set_rows`](Self::set_rows). A row given
    /// [`show_as_value`](Self::show_as_value) as well takes the later call. Returns whether the
    /// form has a row with that id now.
    pub fn show_as_note(&mut self, id: u32) -> bool {
        self.marks.values.retain(|k| *k != id);
        if !self.marks.notes.contains(&id) {
            self.marks.notes.push(id);
        }
        self.marks_changed();
        self.rows.iter().any(|r| r.id() == Some(id))
    }

    /// Draws the text, number or choice row `id` read-only: its label at the left and its value
    /// as plain muted text at the right, ending where a control's right edge is (the text, the
    /// number with its unit, or the chosen option's words). It is not a field or a button, not a
    /// keyboard stop, and the pointer does nothing on it; the application still changes the
    /// value with [`set_value`](Self::set_value). A secret text row is refused: nothing is
    /// marked and the answer is false. Kept by id through [`set_rows`](Self::set_rows). A row
    /// given [`show_as_note`](Self::show_as_note) as well takes the later call. Returns whether
    /// the form has such a row now: false for an id it lacks, a toggle, an action and a secret
    /// text row.
    pub fn show_as_value(&mut self, id: u32) -> bool {
        let secret = self.rows.iter().enumerate().any(|(i, r)| {
            matches!(r, Row::Text { id: k, secret, .. } if *k == id && (*secret || self.protects_row_value(i)))
        });
        if secret {
            return false;
        }
        self.marks.notes.retain(|k| *k != id);
        self.marks.paragraphs.retain(|k| *k != id);
        if !self.marks.values.contains(&id) {
            self.marks.values.push(id);
        }
        self.marks_changed();
        self.rows.iter().any(|r| {
            matches!(
                r,
                Row::Text { id: k, .. } | Row::Number { id: k, .. } | Row::Choice { id: k, .. }
                    if *k == id
            )
        })
    }

    /// Draws the row `id` as a paragraph: a note ([`show_as_note`](Self::show_as_note)) whose
    /// words wrap onto as many lines as its column needs, the row as tall as they are. A `\n` in
    /// the label starts a new line; a word wider than the column (a long path) is broken after a
    /// backslash or a slash where it has one. It reads as part of the row above it: no line is
    /// drawn between them, as none is inside it. Inline only: in the dialog form it is a note,
    /// one line. Kept by id through [`set_rows`](Self::set_rows); a later
    /// [`show_as_value`](Self::show_as_value) takes it back. Returns whether the form has a row
    /// with that id now.
    pub fn show_as_paragraph(&mut self, id: u32) -> bool {
        let there = self.show_as_note(id);
        if !self.marks.paragraphs.contains(&id) {
            self.marks.paragraphs.push(id);
        }
        self.marks_changed();
        there
    }

    /// The lines paragraph `id` was wrapped into at the last layout ([`show_as_paragraph`]):
    /// `None` before one, for a row that is no paragraph, and in the dialog form.
    ///
    /// [`show_as_paragraph`]: Self::show_as_paragraph
    pub fn paragraph_lines(&self, id: u32) -> Option<&[String]> {
        self.marks
            .lines
            .iter()
            .find(|(k, _)| *k == id)
            .map(|(_, l)| l.as_slice())
    }

    /// Draws the choice row `id` as the drop-down however few and short its options are, where
    /// it would be segments (see [`is_segmented`](Self::is_segmented)). It is the mirror of
    /// [`show_as_segments`](Self::show_as_segments), and a row given both takes the later call.
    /// A row drawn as pictures ([`show_as_theme_cards`](Self::show_as_theme_cards) and the
    /// rest) stays pictures. Kept by id through [`set_rows`](Self::set_rows). Returns whether
    /// the form has such a choice row now.
    pub fn show_as_dropdown(&mut self, id: u32) -> bool {
        self.segmented.retain(|k| *k != id);
        if !self.marks.dropdowns.contains(&id) {
            self.marks.dropdowns.push(id);
        }
        self.marks_changed();
        self.rows
            .iter()
            .any(|r| matches!(r, Row::Choice { id: k, .. } if *k == id))
    }

    /// Disables the row `id` with a reason, or enables it again. With `Some(reason)` the row is
    /// drawn faint, with the reason in the place of its help line; it is skipped by Tab and the
    /// arrow keys, and presses, drags and keys do nothing on it; an open drop-down or colour
    /// picker on it is closed. [`set_value`](Self::set_value) still works on it and the new
    /// value shows. `None`, or a reason that is empty, enables the row again; it then has the
    /// help it had. A press held on the row when it is disabled is let go by its own release,
    /// which reports whatever it changed before the row was disabled: a slider's thumb or a
    /// number's drag in hand stops moving the value and, for Escape, puts nothing back. Kept by id through [`set_rows`](Self::set_rows).
    /// Returns whether the form has a row with that id now.
    pub fn set_disabled(&mut self, id: u32, reason: Option<String>) -> bool {
        self.marks.disabled.retain(|(k, _)| *k != id);
        if let Some(reason) = reason.filter(|r| !r.is_empty()) {
            self.marks.disabled.push((id, reason));
        }
        self.marks_changed();
        self.rows.iter().any(|r| r.id() == Some(id))
    }

    /// The reason the row `id` was disabled with ([`set_disabled`](Self::set_disabled)), or
    /// `None` when it is enabled or there is no such row.
    pub fn disabled_reason(&self, id: u32) -> Option<&str> {
        if !self.rows.iter().any(|r| r.id() == Some(id)) {
            return None;
        }
        self.marks
            .disabled
            .iter()
            .find(|(k, _)| *k == id)
            .map(|(_, r)| r.as_str())
    }

    /// What a change of a mark makes of the rest: the layout is stale, and the keyboard, an open
    /// drop-down and an open colour picker leave a row that has stopped being a control.
    fn marks_changed(&mut self) {
        self.laid = false;
        self.drop_inert_focus();
        if matches!(&self.menu, Some((r, _)) if self.is_inert(*r)) {
            self.menu = None;
        }
        if self.colour_open_row().is_some_and(|r| self.is_inert(r)) {
            self.close_colour();
        }
    }

    /// Takes the keyboard off a row that is not a control. Called wherever the marks or the rows
    /// change and before a key is handled, so an application that marks the focused row sees
    /// the next Tab start from the top.
    pub(super) fn drop_inert_focus(&mut self) {
        if let Some(f) = self.focus
            && f < self.rows.len()
            && self.is_inert(f)
        {
            self.focus = None;
            self.slot_focus = None;
        }
    }

    fn id_in(&self, i: usize, list: &[u32]) -> bool {
        self.rows
            .get(i)
            .and_then(Row::id)
            .is_some_and(|id| list.contains(&id))
    }

    /// Whether row `i` is a note.
    pub(super) fn is_note(&self, i: usize) -> bool {
        self.id_in(i, &self.marks.notes)
    }

    /// Whether row `i` is a paragraph (inline): a note on several lines.
    pub(super) fn is_paragraph(&self, i: usize) -> bool {
        self.inline.is_some()
            && !self.marks.paragraphs.is_empty()
            && self.is_note(i)
            && self.id_in(i, &self.marks.paragraphs)
    }

    /// The height of paragraph row `i` as last wrapped.
    pub(super) fn paragraph_height(&self, i: usize, compact: bool) -> f32 {
        let n = self
            .rows
            .get(i)
            .and_then(Row::id)
            .and_then(|id| self.paragraph_lines(id))
            .map_or(1, |l| l.len().max(1));
        let pad = if compact {
            PARAGRAPH_PAD_COMPACT
        } else {
            PARAGRAPH_PAD
        };
        2.0 * pad + n as f32 * PARAGRAPH_LINE
    }

    /// Wraps each paragraph's label to `column_w`, the width of the column its rows stand in.
    pub(super) fn wrap_paragraphs(&mut self, p: &mut Painter, column_w: f32) {
        self.marks.lines.clear();
        if self.marks.paragraphs.is_empty() {
            return;
        }
        for i in 0..self.rows.len() {
            if !self.is_paragraph(i) {
                continue;
            }
            let Some(id) = self.rows[i].id() else {
                continue;
            };
            // the row stands 1 px inside its column's card; its text from the label's place
            // to the side room at its right
            let indent = if self.is_child(i) {
                super::inline::INLINE_CHILD_INDENT
            } else {
                super::inline::INLINE_ROW_PAD_X
            };
            let room = (column_w - 2.0 - indent - SIDE).max(40.0);
            let lines = wrap(p, room, self.rows[i].label());
            self.marks.lines.push((id, lines));
        }
    }

    /// Whether row `i` is drawn as a read-only value: marked, a text (not secret), number or
    /// choice row, and not a note.
    pub(super) fn is_value(&self, i: usize) -> bool {
        matches!(
            self.rows.get(i),
            Some(Row::Text { secret: false, .. } | Row::Number { .. } | Row::Choice { .. })
        ) && self.id_in(i, &self.marks.values)
            && !self.is_note(i)
            && !self.protects_row_value(i)
    }

    /// Whether row `i` is a note or a value: a line with no control.
    pub(super) fn is_plain(&self, i: usize) -> bool {
        (!self.marks.notes.is_empty() || !self.marks.values.is_empty())
            && (self.is_note(i) || self.is_value(i))
    }

    /// Whether row `i` was disabled by [`set_disabled`](Self::set_disabled).
    pub(super) fn is_off(&self, i: usize) -> bool {
        !self.marks.disabled.is_empty()
            && self
                .rows
                .get(i)
                .and_then(Row::id)
                .is_some_and(|id| self.marks.disabled.iter().any(|(k, _)| *k == id))
    }

    /// Whether row `i` is no control: a note, a value or a disabled row. The keyboard does not
    /// stop on it and the pointer does not find it.
    pub(super) fn is_inert(&self, i: usize) -> bool {
        !self.row_on_page(i) || self.is_plain(i) || self.is_off(i)
    }

    /// Whether choice row `i` was marked by [`show_as_dropdown`](Self::show_as_dropdown).
    pub(super) fn is_forced_dropdown(&self, i: usize) -> bool {
        !self.marks.dropdowns.is_empty()
            && matches!(self.rows.get(i), Some(Row::Choice { .. }))
            && self.id_in(i, &self.marks.dropdowns)
    }

    /// The help line a mark gives row `i` in place of its own: empty for a note, the reason
    /// for a disabled row. `None` when no mark speaks for it.
    pub(super) fn marked_help(&self, i: usize) -> Option<&str> {
        if self.is_note(i) {
            return Some("");
        }
        let id = self.rows.get(i)?.id()?;
        self.marks
            .disabled
            .iter()
            .find(|(k, _)| *k == id)
            .map(|(_, r)| r.as_str())
    }

    /// Draws a note or a value row's text inside `row`, in its own row of the card.
    pub(super) fn draw_plain_row(&self, p: &mut Painter, pal: &Colors, i: usize, row: Rect) {
        let inline = self.inline.is_some();
        let x = if inline {
            self.inline_label_x(i, row)
        } else {
            row.x + 12.0
        };
        let right = row.right() - SIDE;
        if self.is_paragraph(i) {
            let id = self.rows[i].id();
            let lines = id
                .and_then(|id| self.paragraph_lines(id))
                .unwrap_or_default();
            let pad = (row.h - lines.len() as f32 * PARAGRAPH_LINE).max(0.0) / 2.0;
            for (k, line) in lines.iter().enumerate() {
                let cy = row.y + pad + (k as f32 + 0.5) * PARAGRAPH_LINE;
                p.text(
                    Face::Ui,
                    13.0,
                    x,
                    cy,
                    line,
                    pal.muted,
                    (right - x).max(40.0),
                );
            }
            return;
        }
        if self.is_note(i) {
            p.text(
                Face::Ui,
                13.0,
                x,
                row.cy(),
                self.rows[i].label(),
                pal.muted,
                (right - x).max(40.0),
            );
            return;
        }
        let off = self.is_off(i);
        let shown = match &self.rows[i] {
            Row::Text { value, .. } => value.clone(),
            Row::Number { value, unit, .. } => number_text(*value, unit),
            Row::Choice { options, value, .. } => options.get(*value).cloned().unwrap_or_default(),
            _ => String::new(),
        };
        // The value keeps its words and the label gives way, down to 40 px.
        let room = (right - x - 52.0).max(0.0);
        let vw = if shown.is_empty() {
            0.0
        } else {
            p.measure(Face::Ui, 13.0, &shown).ceil().min(room)
        };
        let help = self.help_of(i);
        let cy = row.cy() - if help.is_empty() { 0.0 } else { 7.5 };
        let label_w = (right - vw - 12.0 - x).max(40.0);
        p.text(
            Face::Ui,
            13.5,
            x,
            cy,
            self.rows[i].label(),
            if off { pal.faint } else { pal.text },
            label_w,
        );
        if !help.is_empty() {
            p.text(
                Face::Ui,
                11.5,
                x,
                row.cy() + 9.0,
                help,
                self.help_ink(pal, i),
                label_w,
            );
        }
        if vw > 0.0 {
            p.text(
                Face::Ui,
                13.0,
                right - vw,
                row.cy(),
                &shown,
                if off { pal.faint } else { pal.muted },
                vw + 1.0,
            );
        }
    }

    /// Fades the control of row `i` when the row is disabled, as the paged dialog fades a
    /// disabled switch: the row's own ground over it at 55 %.
    pub(super) fn fade_disabled(&self, p: &mut Painter, pal: &Colors, i: usize) {
        if !self.is_off(i) {
            return;
        }
        let ground = if self.inline.is_some() {
            self.card_colour(pal)
        } else {
            pal.popup
        };
        let c = self.control_rect(i);
        if c.w <= 0.0 || c.h <= 0.0 {
            return;
        }
        if self.is_checkbox(i) {
            // The box has its own disabled look; a fade on top would fade it twice.
            return;
        }
        let radius = if matches!(self.rows[i], Row::Toggle { .. }) {
            TOGGLE_H / 2.0
        } else {
            6.0
        };
        p.rbox_a(c.inset(-1.0), radius + 1.0, ground, 0.55);
    }
}

/// `text` as lines at most `room` wide at the note's size: words kept whole where they fit, a
/// `\n` starting a new line, and a word wider than a line broken after its last backslash or
/// slash that fits, else at the last character that fits.
pub(super) fn wrap(p: &mut Painter, room: f32, text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for hard in text.split('\n') {
        let first = lines.len();
        for word in hard.split_whitespace() {
            if lines.len() > first {
                let last = lines.last_mut().expect("a line");
                let joined = format!("{last} {word}");
                if p.measure(Face::Ui, 13.0, &joined) <= room {
                    *last = joined;
                    continue;
                }
            }
            let mut rest = word;
            while p.measure(Face::Ui, 13.0, rest) > room {
                let fits = rest
                    .char_indices()
                    .map(|(at, c)| at + c.len_utf8())
                    .take_while(|&end| p.measure(Face::Ui, 13.0, &rest[..end]) <= room)
                    .last()
                    .unwrap_or_else(|| rest.chars().next().map_or(rest.len(), char::len_utf8));
                let cut = rest[..fits]
                    .rfind(['\\', '/'])
                    .map(|at| at + 1)
                    .filter(|&at| at > 0)
                    .unwrap_or(fits);
                lines.push(rest[..cut].to_string());
                rest = &rest[cut..];
            }
            if !rest.is_empty() {
                lines.push(rest.to_string());
            }
        }
        if lines.len() == first {
            lines.push(String::new());
        }
    }
    lines
}
