//! Changing the text: inserting, deleting, replacing, undo and redo. Every change goes through
//! [`TextArea::apply`], which keeps the paragraph index, the measured heights, the find matches
//! and the scroll's place in step with the text, and records the step for undo.

use parley::Affinity;

use super::TextArea;
use super::buffer::{self, Buffer};
use super::history::{Edit, Kind, Step};

impl TextArea {
    /// Inserts `text` at the caret, replacing the selection, as a paste does: cleaned (see the
    /// [module](super)), cut to the maximum length, one undo step of its own. True when the text
    /// changed; false in a read-only area, for text that cleans to nothing with no selection, and
    /// when none of it fits.
    ///
    /// Under a maximum length, text that fits in part replaces the selection with what fits.
    /// Text of which nothing fits (not even its first cluster) changes nothing: the selection
    /// stays, it is not deleted.
    ///
    /// This is the explicit call: with a selection, an empty `text` (or one that cleans to
    /// nothing) still replaces it, so the selection is deleted as one undo step. Typed and
    /// committed text does not: an input method's empty commit leaves the selection alone
    /// ([`commit_ime`](Self::commit_ime)).
    pub fn insert(&mut self, text: &str) -> bool {
        self.insert_as(&buffer::clean(text), Kind::Other)
    }

    /// Typed text: as [`insert`](Self::insert), but joined to the typing before it for undo
    /// (a line break is a step of its own). Text that cleans to nothing does nothing, and a
    /// selection stays.
    pub(super) fn type_text(&mut self, text: &str) -> bool {
        let clean = buffer::clean(text);
        if clean.is_empty() {
            return false;
        }
        let kind = if clean.contains('\n') {
            Kind::Other
        } else {
            Kind::Typing
        };
        self.insert_as(&clean, kind)
    }

    fn insert_as(&mut self, clean: &str, kind: Kind) -> bool {
        if self.read_only || (clean.is_empty() && !self.has_selection()) {
            return false;
        }
        let range = self.selection();
        let text = match self.max_chars {
            Some(max) => {
                let selected = self.buf.text()[range.clone()].chars().count();
                let room = max.saturating_sub(self.buf.chars() - selected);
                buffer::fit(clean, room)
            }
            None => clean,
        };
        // Nothing to put in and nothing selected, or none of the text fits.
        if text.is_empty() && (range.is_empty() || !clean.is_empty()) {
            return false;
        }
        let edit = Edit {
            at: range.start,
            removed: self.buf.text()[range.clone()].to_owned(),
            inserted: text.to_owned(),
        };
        let end = range.start + text.len();
        self.apply(vec![edit], (end, end), kind)
    }

    /// Replaces the bytes `range` with `text` (cleaned), as one undo step, the caret after the
    /// new text. Each end is brought to a cluster boundary in the text; a reversed range is
    /// empty at its start. The maximum length does not cut it. True when the text changed;
    /// false in a read-only area.
    pub fn replace_range(&mut self, range: std::ops::Range<usize>, text: &str) -> bool {
        if self.read_only {
            return false;
        }
        let a = self.buf.grapheme_floor(range.start);
        let b = self.buf.grapheme_floor(range.end).max(a);
        let clean = buffer::clean(text);
        if self.buf.text()[a..b] == clean {
            return false;
        }
        let end = a + clean.len();
        let edit = Edit {
            at: a,
            removed: self.buf.text()[a..b].to_owned(),
            inserted: clean,
        };
        self.apply(vec![edit], (end, end), Kind::Other)
    }

    /// Deletes the selection (Cut's second half). True when the text changed.
    pub fn delete_selection(&mut self) -> bool {
        if self.read_only || !self.has_selection() {
            return false;
        }
        let r = self.selection();
        let edit = Edit {
            at: r.start,
            removed: self.buf.text()[r.clone()].to_owned(),
            inserted: String::new(),
        };
        self.apply(vec![edit], (r.start, r.start), Kind::Other)
    }

    /// Backspace (`forward` false) or Delete (`forward` true): the selection if there is one,
    /// else one grapheme cluster, or with `word` one word ([`crate::textfield`]'s rule; a line
    /// break is a word of its own). True when the text changed.
    pub fn erase(&mut self, forward: bool, word: bool) -> bool {
        if self.read_only {
            return false;
        }
        if self.has_selection() {
            return self.delete_selection();
        }
        let at = self.caret;
        let to = match (forward, word) {
            (false, false) => self.buf.prev_grapheme(at),
            (false, true) => self.buf.prev_word(at),
            (true, false) => self.buf.next_grapheme(at),
            (true, true) => self.buf.next_word(at),
        };
        if to == at {
            return false;
        }
        let (a, b) = (to.min(at), to.max(at));
        let edit = Edit {
            at: a,
            removed: self.buf.text()[a..b].to_owned(),
            inserted: String::new(),
        };
        let kind = if forward { Kind::Forward } else { Kind::Back };
        self.apply(vec![edit], (a, a), kind)
    }

    /// Undoes the last step: its text, caret and selection come back. True when there was one
    /// (never in a read-only area).
    pub fn undo(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        let Some(step) = self.history.take_undo() else {
            return false;
        };
        let back = step.inverse();
        self.apply_edits(&back.edits);
        self.place(back.after);
        self.history.undone(step);
        true
    }

    /// Redoes the last undone step. True when there was one (never in a read-only area).
    pub fn redo(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        let Some(step) = self.history.take_redo() else {
            return false;
        };
        self.apply_edits(&step.edits);
        self.place(step.after);
        self.history.redone(step);
        true
    }

    /// Applies `edits` (sorted, not overlapping, in the text as it is), puts the anchor and caret
    /// at `after`, and records one step of `kind`. True when it was applied.
    pub(super) fn apply(&mut self, edits: Vec<Edit>, after: (usize, usize), kind: Kind) -> bool {
        if self.read_only || edits.is_empty() {
            return false;
        }
        let before = (self.anchor, self.caret);
        self.apply_edits(&edits);
        self.place(after);
        self.history.record(Step::many(edits, before, after), kind);
        true
    }

    /// Puts the anchor and the caret at `(anchor, caret)` after a change of the text, and asks
    /// for the caret to be shown.
    fn place(&mut self, (anchor, caret): (usize, usize)) {
        self.anchor = self.buf.floor(anchor);
        self.caret = self.buf.floor(caret);
        self.affinity = Affinity::Downstream;
        self.goal = None;
        self.preedit = None;
        self.reveal = true;
        self.restart = true;
    }

    /// The text changes, with everything kept in step with it; no history. A held press ends:
    /// what it holds (the word of a double press) is bytes of the text before the change.
    pub(super) fn apply_edits(&mut self, edits: &[Edit]) {
        self.pointer.cancel();
        if let [e] = edits {
            let (a, b) = (e.at, e.at + e.removed.len());
            let (p0, p1) = (self.buf.para_of(a), self.buf.para_of(b));
            let lo = self.buf.para(p0).start;
            let old_hi = self.buf.para(p1).end;
            self.buf.replace(a..b, &e.inserted);
            let q1 = self.buf.para_of(a + e.inserted.len());
            self.measure.splice(p0..p1 + 1, q1 + 1 - p0);
            let delta = e.inserted.len() as isize - e.removed.len() as isize;
            let new_hi = self.buf.para(q1).end;
            self.finder
                .edited(self.buf.text(), lo, old_hi, new_hi, delta);
            self.scroll.top = moved(self.scroll.top, a, b, e.inserted.len());
            return;
        }
        let text = rebuild(&self.buf, edits);
        let mut top = self.scroll.top;
        let mut shift: isize = 0;
        for e in edits {
            let at = (e.at as isize + shift) as usize;
            top = moved(top, at, at + e.removed.len(), e.inserted.len());
            shift += e.inserted.len() as isize - e.removed.len() as isize;
        }
        self.buf.set(text);
        self.measure.reset(self.buf.paras());
        self.finder.rescan(self.buf.text());
        self.scroll.top = top;
    }
}

/// Where byte `pos` is after the bytes `a..b` became `n` bytes: unchanged before, moved after,
/// and the start of the edit inside it.
fn moved(pos: usize, a: usize, b: usize, n: usize) -> usize {
    if pos <= a {
        pos
    } else if pos >= b {
        pos - (b - a) + n
    } else {
        a
    }
}

/// The text with all of `edits` made in one pass: linear in the text, however many edits.
fn rebuild(buf: &Buffer, edits: &[Edit]) -> String {
    let text = buf.text();
    let grow: isize = edits
        .iter()
        .map(|e| e.inserted.len() as isize - e.removed.len() as isize)
        .sum();
    let mut out = String::with_capacity((text.len() as isize + grow).max(0) as usize);
    let mut last = 0;
    for e in edits {
        let at = e.at.clamp(last, text.len());
        out.push_str(&text[last..at]);
        out.push_str(&e.inserted);
        last = (at + e.removed.len()).min(text.len());
    }
    out.push_str(&text[last..]);
    out
}
