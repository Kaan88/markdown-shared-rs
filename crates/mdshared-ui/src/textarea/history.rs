//! Undo and redo for a text area: each step is the edits one action made, with the caret and
//! selection before and after it. Typing in one place joins one step until the caret moves,
//! another kind of edit comes, or a word starts after a space; Backspace and Delete runs join the
//! same way. The history is bounded in steps and in bytes; the oldest steps go first.
//!
//! Every step has a [`StepId`] from the moment it starts, kept while the step grows by joining
//! and while it is undone and redone, and never given to another step of the same history. A
//! history can also report, for an application that keeps state of its own per step (the
//! formatting of an editor, say), what happens to the steps: one started, one stopped being
//! joinable, one undone or redone, one dropped and why ([`UndoEvent`]). The reports are off
//! until asked for and are read by the owner of the history, which is a text area or a field.

use std::collections::VecDeque;
use std::num::NonZeroU64;

/// The most steps kept for undo. The oldest go first.
pub const MAX_UNDO_STEPS: usize = 500;

/// The most bytes of removed and inserted text the history keeps, summed over its steps. A
/// single step larger than this (replacing a whole large text) is kept alone.
pub const MAX_UNDO_BYTES: usize = 32 << 20;

/// The name of one undo step. Ids only grow, start at 1 and are never given to another step of
/// the same history, not even after the history was emptied by `set_text` or `clear`. Two
/// histories (two text areas, two fields) count on their own, so an id belongs to the value that
/// gave it: a clone of a field continues the same count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StepId(NonZeroU64);

impl StepId {
    /// The number of the id, 1 or more. A later step has a larger number.
    pub fn get(self) -> u64 {
        self.0.get()
    }

    fn new(n: u64) -> Option<StepId> {
        NonZeroU64::new(n).map(StepId)
    }
}

/// Why a step left the history without being undone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DropReason {
    /// The oldest step went because there were more than [`MAX_UNDO_STEPS`].
    StepCap,
    /// The oldest step went because the steps held more than [`MAX_UNDO_BYTES`].
    ByteCap,
    /// A new edit emptied the redo steps.
    NewEdit,
    /// The history was emptied: `set_text`, `clear`, a field made secret, or undo turned off.
    Cleared,
}

/// Something that happened to the steps of a history, in the order it happened. Read with
/// `take_undo_events` once the reports are on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum UndoEvent {
    /// An edit started a new step.
    Started(StepId),
    /// The step that edits could still join stopped being joinable (the caret moved, another
    /// kind of edit came, or the application ended it) while it was still the last step.
    Sealed(StepId),
    /// The step was undone, by key, by menu or by a call.
    Undone(StepId),
    /// The step was redone, by key, by menu or by a call.
    Redone(StepId),
    /// The step is gone from the history, and cannot be undone or redone any more.
    Dropped(StepId, DropReason),
}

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
    /// Given by [`History::record`] when the step is pushed; `None` before.
    id: Option<StepId>,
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
            id: None,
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
    /// The last id given; the next step gets one more. Kept by [`clear`](Self::clear).
    next: u64,
    /// Whether events are queued in `pending`.
    reports: bool,
    pending: Vec<UndoEvent>,
}

impl History {
    /// Records a step that was just applied. It joins the last step when both are one edit of
    /// the same kind that continue each other (see the [module](self)); otherwise it is a step
    /// of its own. Redo is emptied either way.
    pub(crate) fn record(&mut self, step: Step, kind: Kind) {
        // The redo stack holds the newest id at its foot; the drops are reported oldest first.
        for gone in std::mem::take(&mut self.redo).into_iter().rev() {
            self.report_drop(gone.id, DropReason::NewEdit);
        }
        let was_open = self.open_id();
        let joined = !self.sealed && self.join(&step, kind);
        if !joined {
            if let Some(id) = was_open {
                self.emit(UndoEvent::Sealed(id));
            }
            self.next += 1;
            let id = StepId::new(self.next);
            self.bytes += step.bytes();
            self.undo.push_back(Step { kind, id, ..step });
            if let Some(id) = id {
                self.emit(UndoEvent::Started(id));
            }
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
        if let Some(id) = self.open_id() {
            self.emit(UndoEvent::Sealed(id));
        }
        self.sealed = true;
    }

    /// The id of the step the next typing, Backspace or Delete may still join: the last step
    /// when it is not sealed, is of one of those kinds and is one edit (the conditions of
    /// [`join`](Self::join)).
    pub(crate) fn open_id(&self) -> Option<StepId> {
        let last = self.undo.back()?;
        let joinable = matches!(last.kind, Kind::Typing | Kind::Back | Kind::Forward);
        if self.sealed || !joinable || last.edits.len() != 1 {
            return None;
        }
        last.id
    }

    /// The id of the step undo would take next.
    pub(crate) fn undo_head(&self) -> Option<StepId> {
        self.undo.back().and_then(|s| s.id)
    }

    /// The id of the step redo would take next.
    pub(crate) fn redo_head(&self) -> Option<StepId> {
        self.redo.last().and_then(|s| s.id)
    }

    /// Turns the queue of events on or off. Off empties it; on does not fill it with what
    /// happened before.
    pub(crate) fn set_reports(&mut self, on: bool) {
        self.reports = on;
        if !on {
            self.pending.clear();
        }
    }

    pub(crate) fn reports(&self) -> bool {
        self.reports
    }

    /// The queued events, oldest first; the queue is empty after.
    pub(crate) fn take_events(&mut self) -> Vec<UndoEvent> {
        std::mem::take(&mut self.pending)
    }

    fn emit(&mut self, event: UndoEvent) {
        if self.reports {
            self.pending.push(event);
        }
    }

    fn report_drop(&mut self, id: Option<StepId>, reason: DropReason) {
        if let Some(id) = id {
            self.emit(UndoEvent::Dropped(id, reason));
        }
    }

    /// The ids of the undo steps, oldest first, for the tests.
    #[cfg(test)]
    pub(crate) fn undo_ids(&self) -> Vec<u64> {
        self.undo
            .iter()
            .filter_map(|s| s.id)
            .map(StepId::get)
            .collect()
    }

    /// The ids of the redo steps, smallest first (the reverse of the order redo takes them),
    /// for the tests.
    #[cfg(test)]
    pub(crate) fn redo_ids(&self) -> Vec<u64> {
        self.redo
            .iter()
            .rev()
            .filter_map(|s| s.id)
            .map(StepId::get)
            .collect()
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
        if let Some(id) = step.id {
            self.emit(UndoEvent::Undone(id));
        }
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
        if let Some(id) = step.id {
            self.emit(UndoEvent::Redone(id));
        }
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

    /// Forgets everything (a new text was set). The count of ids and the reports go on, so no
    /// id is given twice; every step forgotten is reported dropped, the undo steps and then the
    /// redo steps, each oldest first.
    pub(crate) fn clear(&mut self) {
        let gone: Vec<Option<StepId>> = self
            .undo
            .drain(..)
            .map(|s| s.id)
            .chain(self.redo.drain(..).rev().map(|s| s.id))
            .collect();
        for id in gone {
            self.report_drop(id, DropReason::Cleared);
        }
        self.bytes = 0;
        self.sealed = false;
    }

    /// A field became secret. Erase the edit strings still held here before dropping the
    /// steps, with the same ids and reports as an ordinary clear.
    pub(crate) fn clear_wiping_text(&mut self) {
        use crate::platform::secret_memory::wipe_string;

        for step in self.undo.iter_mut().chain(&mut self.redo) {
            for edit in &mut step.edits {
                wipe_string(&mut edit.removed);
                wipe_string(&mut edit.inserted);
            }
        }
        self.clear();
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
            let reason = if self.undo.len() > MAX_UNDO_STEPS {
                DropReason::StepCap
            } else {
                DropReason::ByteCap
            };
            if let Some(old) = self.undo.pop_front() {
                self.bytes -= old.bytes();
                self.report_drop(old.id, reason);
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
            id: None,
        }
    }
}

#[cfg(test)]
#[path = "undo_history_tests.rs"]
mod undo_history_tests;
