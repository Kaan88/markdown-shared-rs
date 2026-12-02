//! Undo and redo for a text area: each step is the edits one action made, with the caret and
//! selection before and after it. Typing in one place joins one step until the caret moves,
//! another kind of edit comes, or a word starts after a space; Backspace and Delete runs join the
//! same way. The history is bounded in steps and in bytes; the oldest steps go first.

use std::collections::VecDeque;

/// The most steps kept for undo. The oldest go first.
pub const MAX_UNDO_STEPS: usize = 500;

/// The most bytes of removed and inserted text the history keeps, summed over its steps. A
/// single step larger than this (replacing a whole large text) is kept alone.
pub const MAX_UNDO_BYTES: usize = 32 << 20;

/// One replacement: at byte `at` of the text as it was before it, `removed` was taken out and
/// `inserted` put in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Edit {
    pub at: usize,
    pub removed: String,
    pub inserted: String,
}

impl Edit {
    fn bytes(&self) -> usize {
        self.removed.len() + self.inserted.len()
    }
}

/// What made a step, for joining steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Typed text (or committed input-method text).
    Typing,
    /// Backspace, one cluster or one word at a time.
    Back,
    /// Delete, the same forwards.
    Forward,
    /// Anything that is a step of its own: paste, cut, Enter, replace, a menu item.
    Other,
}

/// One undoable step: its edits, sorted by `at`, not overlapping, each `at` in the text as it
/// was before the step; and the caret and anchor before and after it.
#[derive(Clone, Debug)]
pub(crate) struct Step {
    pub edits: Vec<Edit>,
    pub before: (usize, usize),
    pub after: (usize, usize),
    kind: Kind,
}

impl Step {
    fn bytes(&self) -> usize {
        self.edits.iter().map(Edit::bytes).sum()
    }

    /// The step that undoes this one: each edit swapped, at its place in the text after this
    /// step, and the carets the other way round.
    pub(crate) fn inverse(&self) -> Step {
        let mut shift: isize = 0;
        let edits = self
            .edits
            .iter()
            .map(|e| {
                let at = (e.at as isize + shift) as usize;
                shift += e.inserted.len() as isize - e.removed.len() as isize;
                Edit {
                    at,
                    removed: e.inserted.clone(),
                    inserted: e.removed.clone(),
                }
            })
            .collect();
        Step {
            edits,
            before: self.after,
            after: self.before,
            kind: Kind::Other,
        }
    }
}

/// The undo and redo stacks.
#[derive(Clone, Debug, Default)]
pub(crate) struct History {
    undo: VecDeque<Step>,
    redo: Vec<Step>,
    bytes: usize,
    /// The last step may not be joined: the caret moved, or it was undone or redone.
    sealed: bool,
}

impl History {
    /// Records a step that was just applied. It joins the last step when both are one edit of
    /// the same kind that continue each other (see the [module](self)); otherwise it is a step
    /// of its own. Redo is emptied either way.
    pub(crate) fn record(&mut self, step: Step, kind: Kind) {
        self.redo.clear();
        let joined = !self.sealed && self.join(&step, kind);
        if !joined {
            self.bytes += step.bytes();
            self.undo.push_back(Step { kind, ..step });
        }
        self.sealed = false;
        self.trim();
    }

    fn join(&mut self, step: &Step, kind: Kind) -> bool {
        let Some(last) = self.undo.back_mut() else {
            return false;
        };
        if last.kind != kind
            || kind == Kind::Other
            || last.edits.len() != 1
            || step.edits.len() != 1
        {
            return false;
        }
        let (prev, next) = (&mut last.edits[0], &step.edits[0]);
        let joined = match kind {
            Kind::Typing => {
                let end = prev.at + prev.inserted.len();
                // A word typed after a space starts a step, so undo takes a word at a time.
                let new_word = prev.inserted.ends_with(char::is_whitespace)
                    && !next.inserted.starts_with(char::is_whitespace);
                if next.at != end || !next.removed.is_empty() || new_word {
                    return false;
                }
                prev.inserted.push_str(&next.inserted);
                true
            }
            Kind::Back => {
                if !prev.inserted.is_empty()
                    || !next.inserted.is_empty()
                    || next.at + next.removed.len() != prev.at
                {
                    return false;
                }
                prev.removed.insert_str(0, &next.removed);
                prev.at = next.at;
                true
            }
            Kind::Forward => {
                if !prev.inserted.is_empty() || !next.inserted.is_empty() || next.at != prev.at {
                    return false;
                }
                prev.removed.push_str(&next.removed);
                true
            }
            Kind::Other => false,
        };
        if joined {
            last.after = step.after;
            self.bytes += step.bytes();
        }
        joined
    }

    /// Ends the run being joined: the next edit is a step of its own.
    pub(crate) fn seal(&mut self) {
        self.sealed = true;
    }

    /// Takes the last step to undo; the caller applies its inverse and gives it to
    /// [`undone`](Self::undone).
    pub(crate) fn take_undo(&mut self) -> Option<Step> {
        let step = self.undo.pop_back()?;
        self.bytes -= step.bytes();
        self.sealed = true;
        Some(step)
    }

    /// A step that was undone: it can be redone.
    pub(crate) fn undone(&mut self, step: Step) {
        self.redo.push(step);
    }

    /// Takes the last undone step to redo; the caller applies it and gives it to
    /// [`redone`](Self::redone).
    pub(crate) fn take_redo(&mut self) -> Option<Step> {
        self.sealed = true;
        self.redo.pop()
    }

    /// A step that was redone: it can be undone again, and is not joined.
    pub(crate) fn redone(&mut self, step: Step) {
        self.bytes += step.bytes();
        let kind = step.kind;
        self.undo.push_back(Step { kind, ..step });
        self.sealed = true;
        self.trim();
    }

    pub(crate) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub(crate) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Forgets everything (a new text was set).
    pub(crate) fn clear(&mut self) {
        *self = History::default();
    }

    /// The anchor and caret after the last step, or `None` with nothing to undo.
    pub(crate) fn last_after(&self) -> Option<(usize, usize)> {
        self.undo.back().map(|s| s.after)
    }

    pub(crate) fn steps(&self) -> usize {
        self.undo.len()
    }

    fn trim(&mut self) {
        while self.undo.len() > MAX_UNDO_STEPS
            || (self.bytes > MAX_UNDO_BYTES && self.undo.len() > 1)
        {
            if let Some(old) = self.undo.pop_front() {
                self.bytes -= old.bytes();
            }
        }
    }
}

impl Step {
    /// A step of several edits (sorted, not overlapping).
    pub(crate) fn many(edits: Vec<Edit>, before: (usize, usize), after: (usize, usize)) -> Step {
        Step {
            edits,
            before,
            after,
            kind: Kind::Other,
        }
    }
}
