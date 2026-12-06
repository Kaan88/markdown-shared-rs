//! A single-line text field for the hand-drawn UI. It owns the text, the caret, the selection and
//! the horizontal scroll; the app feeds it keys, pasted text and mouse positions, and draws it with
//! a [`Painter`]. [`FieldInput`] is all of one field's input for an application: the mouse
//! (through [`Pointer`]), the right-click menu it opens and draws, the keys, and the one
//! deadline; start there. [`Pointer`] alone adds mouse editing, and
//! [`TextField::context_menu`] supplies the items for a popup the application owns, for a
//! caller that wires those pieces itself. No windowing code lives here.
//!
//! Undo and redo are opt in ([`TextField::set_undo`]), with the history of
//! [`crate::textarea::TextArea`]; a field that did not ask leaves Ctrl+Z and Ctrl+Y to the
//! application. The right-click menu of [`TextField::context_menu`] has no Undo item:
//! [`ContextAction`] is a closed enum that applications match on, so adding to it would break
//! them. [`TextField::edit_menu`] is the same menu with Undo and Redo rows, in the text area's
//! [`MenuAction`](crate::textarea::MenuAction); [`FieldInput::undo_rows`] opens it.
//!
//! # The caret's blink
//!
//! [`TextField::draw`] is told whether the caret is on (`caret_on`) and keeps no time. For a
//! caret that blinks at the system's rate, [`TextField::blink_caret`] gives that `caret_on`, and
//! [`TextField::draw_blinking`] is `draw` with it. Both read the blink from an
//! [`Animator`] the caller owns, through [`Animator::blink`], and are given the half-period the
//! caller read from [`platform::caret_blink_time`](crate::platform::caret_blink_time).
//!
//! Why the animator, and not an `Instant` passed in: the animator already has a blink that asks
//! for a frame only at the moments it changes, stands still with reduced motion, does not jump
//! after a stall, and folds its deadline into the one deadline of the window
//! ([`Animator::end_frame`]) with everything else in flight. A clock in the field would be a
//! second copy of all that, and the loop would have two deadlines to merge. So the field keeps
//! no time at all; it keeps one private flag, set by every call that types, deletes, moves the
//! caret or changes the selection, and `blink_caret` turns that flag into
//! [`Animator::forget`], so the next asking starts the blink again, on.
//!
//! The rules, as Windows has them:
//!
//! * Typing, moving the caret and focusing start the blink again with the caret shown.
//! * While the field is not focused there is no caret, nothing is asked of the animator, and so
//!   no deadline: the window sleeps.
//! * While a selection is shown the caret is hidden, steadily, and there is no deadline either.
//! * When the system's blink time is `None` (blinking switched off, `GetCaretBlinkTime` giving
//!   `INFINITE`) the caret is steadily shown and there is no deadline. With reduced motion the
//!   animator gives the same.
//!
//! The deadline is the animator's: the loop that called [`Animator::begin_frame`] takes
//! [`Animator::end_frame`] and waits until it (`ControlFlow::WaitUntil`), and it is the moment
//! the caret next turns on or off.
//!
//! Deliberately not here: reading the system's blink time (the caller passes it in, so a test
//! can), a blink that stops after a while with no typing (the caller can stop asking), a caret
//! wider than one pixel, and a fade between on and off.

use crate::anim::{Animator, AsId};
use crate::gfx::{Face, Painter, Rect, Rgb};
use crate::keys::{KeyName, Mods};
use crate::platform::secret_memory::{EditBuffer, replace_in_place, wipe_spare, wipe_string};
pub use crate::textarea::history::{DropReason, StepId, UndoEvent};
use crate::textarea::history::{Edit, History, Kind, Step};
use std::time::Duration;

pub(crate) mod context;
mod diagnostic;
mod draw;
mod input;
pub(crate) mod line;
mod pointer;
mod select;

#[cfg(test)]
pub(crate) use context::paste_fixture;
pub use context::{ContextAction, EditLabels, MAX_PASTE_BYTES};
pub use input::{FieldArea, FieldInput, FieldOutcome, INPUT_TIMER};
pub use pointer::{FieldHit, Pointer};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EditKey {
    Left,
    Right,
    Home,
    End,
    Backspace,
    Delete,
}

/// Colours the field is drawn with.
pub struct FieldColors {
    pub text: Rgb,
    pub placeholder: Rgb,
    /// Drawn at about 0.35 alpha behind the text.
    pub selection: Rgb,
    pub caret: Rgb,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    Space,
    Word,
    Other,
}

pub(crate) fn class(c: char) -> Class {
    if c.is_whitespace() {
        Class::Space
    } else if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else {
        Class::Other
    }
}

#[derive(Default, Clone)]
pub struct TextField {
    text: String,
    /// Byte offset of the caret (always on a char boundary).
    caret: usize,
    /// Byte offset of the other end of the selection; equal to `caret` when nothing is selected.
    anchor: usize,
    /// Which visual side of a bidi boundary the pointer chose.
    affinity: Option<parley::Affinity>,
    /// Horizontal scroll in logical px.
    scroll: f32,
    /// What an input method is composing, drawn at the caret until it is committed or dropped.
    preedit: Option<Preedit>,
    /// A secret (an API key): drawn as dots, never copied or cut.
    secret: bool,
    /// Keep wiping adopted allocations even if the caller turns secret mode off.
    wipe_storage: bool,
    /// Counts changes to the text during protected edits so menus can tell an identical
    /// paste from a new value without copying the text before the edit.
    protected_edits: u64,
    /// A secret drawn as it is, for a moment (a Show button): the text is shown and the
    /// selection and the caret follow it, but nothing that would let the value leave the field
    /// (copy, cut, undo, a debug print) is allowed. Kept by the settings form, not by callers.
    shown: bool,
    /// Set by every call that edits, moves the caret or changes the selection; taken by
    /// [`TextField::blink_caret`], which starts the blink again. Nothing draws by it.
    restart: bool,
    /// Undo and redo are on ([`TextField::set_undo`]).
    undo_on: bool,
    /// The steps to undo and redo, empty while undo is off.
    history: History,
}

#[cfg(test)]
thread_local! {
    /// How many times this thread copied removed text for an undo step, for the test that
    /// counts them.
    static REMOVED_COPIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What a secret field draws for each char.
const MASK: char = '•';

/// The text an input method is composing (winit's `Ime::Preedit`): drawn underlined where it will
/// go, not yet part of the text. `cursor` is the input method's caret or selected clause in it,
/// byte offsets.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Preedit {
    pub text: String,
    pub cursor: Option<(usize, usize)>,
}

impl Preedit {
    /// The composition winit reports, or `None` for the empty one that ends it.
    pub fn new(text: String, cursor: Option<(usize, usize)>) -> Option<Preedit> {
        let ok = |i: usize| i <= text.len() && text.is_char_boundary(i);
        let cursor = cursor.filter(|&(a, b)| a <= b && ok(a) && ok(b));
        (!text.is_empty()).then_some(Preedit { text, cursor })
    }

    /// Where the input method's caret is in the text, a byte offset (its end when it has none).
    pub fn caret(&self) -> usize {
        self.cursor.map_or(self.text.len(), |c| c.1)
    }
}

impl Drop for TextField {
    fn drop(&mut self) {
        if self.wipe_storage {
            wipe_string(&mut self.text);
            self.replace_preedit(None);
            self.clear_history();
        }
    }
}

impl TextField {
    pub fn new() -> TextField {
        TextField::default()
    }

    /// The owner's raw value, including in a secret field. Do not log or export it blindly.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Caret and selection anchor, byte offsets, for knowing when a redraw is due.
    pub fn caret(&self) -> (usize, usize) {
        (self.caret, self.anchor)
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Makes the field a secret one: its text is drawn as dots and cannot be copied or cut.
    /// The field overwrites its released text and preedit storage, and erases any history
    /// still held when secret mode starts. Enable secret mode before supplying a credential
    /// so every edit is protected. Turning secret mode off restores ordinary display and
    /// export and undo. Storage continues to be wiped until [`Self::clear`] or until
    /// [`Self::set_text`] replaces the value with different text. An empty field releases
    /// protection when secret mode ends. The caller owns copies it makes or supplies.
    pub fn set_secret(&mut self, on: bool) {
        if on && !self.secret {
            self.wipe_storage = true;
            let end = self.text.capacity();
            wipe_spare(&mut self.text, end);
            if let Some(pre) = &mut self.preedit {
                let end = pre.text.capacity();
                wipe_spare(&mut pre.text, end);
            }
            self.clear_history();
        }
        self.secret = on;
        if !on {
            self.shown = false;
            if self.text.is_empty() && self.preedit.is_none() {
                self.wipe_storage = false;
            }
        }
        self.affinity = None;
    }

    pub fn is_secret(&self) -> bool {
        self.secret
    }

    /// Shows or hides a secret's text without making it any less secret: a shown secret still
    /// refuses Copy and Cut, keeps no history and redacts its debug print. `pub(crate)` on
    /// purpose: a public method would give every field that holds a secret a Show button.
    pub(crate) fn set_secret_shown(&mut self, on: bool) {
        if self.shown != on {
            self.shown = on;
            self.affinity = None;
        }
    }

    /// Whether a secret is shown now ([`set_secret_shown`](Self::set_secret_shown)).
    pub(crate) fn secret_shown(&self) -> bool {
        self.shown
    }

    /// Whether the text is drawn as dots: a secret that is not shown. Where a secret only
    /// HIDES its text this is the test; where the value must not LEAVE the field, `secret` is.
    fn masks(&self) -> bool {
        self.secret && !self.shown
    }

    pub(crate) fn shows_protected_text(&self) -> bool {
        self.wipe_storage && !self.masks()
    }

    /// Whether the field still holds text that needs the secret storage rules.
    pub(crate) fn protects_storage(&self) -> bool {
        self.wipe_storage
    }

    fn protected_edit_count(&self) -> Option<u64> {
        self.wipe_storage.then_some(self.protected_edits)
    }

    fn undo_active(&self) -> bool {
        self.undo_on && !self.secret
    }

    fn clear_history(&mut self) {
        if self.wipe_storage {
            self.history.clear_wiping_text();
        } else {
            self.history.clear();
        }
    }

    /// Turns undo and redo on or off. Off by default, so a field that did not ask keeps passing
    /// Ctrl+Z and Ctrl+Y on to the application ([`TextField::handle_key`] answers `None`).
    ///
    /// On, the field keeps the history [`crate::textarea::TextArea`] keeps, joined the same way:
    /// typing in one place is one step until the caret moves or a word starts after a space;
    /// a run of Backspace or of Delete is one step; paste, cut and deleting a selection are a
    /// step each. [`TextField::handle_key`] then takes Ctrl+Z (undo), Ctrl+Y and Ctrl+Shift+Z
    /// (redo). [`TextField::set_text`] and [`TextField::clear`] forget the history, as the text
    /// area's `set_text` does. While secret storage is active, the field records nothing.
    /// Turning undo off forgets the history.
    pub fn set_undo(&mut self, on: bool) {
        self.undo_on = on;
        if !on {
            self.clear_history();
        }
    }

    /// Whether undo and redo are on ([`TextField::set_undo`]).
    pub fn has_undo(&self) -> bool {
        self.undo_on
    }

    /// Whether there is a step to undo: false while undo is off, the field is secret, or
    /// nothing was recorded.
    pub fn can_undo(&self) -> bool {
        self.undo_active() && self.history.can_undo()
    }

    /// Whether there is an undone step to redo: false while undo is off or the field is secret.
    pub fn can_redo(&self) -> bool {
        self.undo_active() && self.history.can_redo()
    }

    /// Turns the reports of what happens to undo steps on or off. Off by default. Ids are given
    /// and the heads answer either way; the reports only fill a queue that
    /// [`take_undo_events`](Self::take_undo_events) empties. Turning them off empties the queue;
    /// turning them on does not bring back what happened before. Drain the queue after every
    /// call into the field, including `set_text`, `clear`, `set_secret` and `set_undo`, which
    /// report the steps they drop ([`DropReason::Cleared`]); it is not bounded.
    ///
    /// The ids belong to the value: a clone continues the same count and copies the queue.
    pub fn set_undo_reports(&mut self, on: bool) {
        self.history.set_reports(on);
    }

    /// Whether undo reports are on ([`set_undo_reports`](Self::set_undo_reports)).
    pub fn reports_undo(&self) -> bool {
        self.history.reports()
    }

    /// The undo events since the last call, in the order they happened, each reported once; see
    /// [`crate::textarea::TextArea::take_undo_events`] for what each means. Empty while the
    /// reports are off. Here a run is sealed only by an actual move of the caret or the
    /// selection (and the check of the next edit), where the text area seals on every press;
    /// so `Sealed` comes at different moments in the two. Call
    /// [`end_undo_step`](Self::end_undo_step) after a menu opened by key and on lost focus.
    pub fn take_undo_events(&mut self) -> Vec<UndoEvent> {
        self.history.take_events()
    }

    /// The step [`undo`](Self::undo) would revert next, or `None` when
    /// [`can_undo`](Self::can_undo) is false (undo off or a secret field included).
    pub fn undo_head(&self) -> Option<StepId> {
        self.can_undo().then(|| self.history.undo_head()).flatten()
    }

    /// The step [`redo`](Self::redo) would redo next, or `None` when
    /// [`can_redo`](Self::can_redo) is false.
    pub fn redo_head(&self) -> Option<StepId> {
        self.can_redo().then(|| self.history.redo_head()).flatten()
    }

    /// The step the next typing, Backspace or Delete may still join, if there is one (see
    /// [`crate::textarea::TextArea::open_undo_step`]). `None` while undo is off or the field is
    /// secret.
    pub fn open_undo_step(&self) -> Option<StepId> {
        if !self.undo_active() {
            return None;
        }
        if self.history.last_after() == Some((self.anchor, self.caret)) {
            self.history.open_id()
        } else {
            None
        }
    }

    /// Ends the run that edits could join: the next typing starts a step of its own. Returns the
    /// id of the run it closed, or `None` when none was open. Records nothing.
    pub fn end_undo_step(&mut self) -> Option<StepId> {
        let open = self.history.open_id();
        self.history.seal();
        open
    }

    /// Undoes the last step: its text comes back and the caret and selection are as before it.
    /// True when there was a step (never while undo is off or the field is secret: a secret
    /// field neither records nor replays, so nothing changes unseen behind its dots).
    pub fn undo(&mut self) -> bool {
        if !self.undo_active() {
            return false;
        }
        let Some(step) = self.history.take_undo() else {
            return false;
        };
        let back = step.inverse();
        self.apply_edits(&back.edits, back.after);
        self.history.undone(step);
        true
    }

    /// Redoes the last undone step. True when there was one (never while undo is off or the
    /// field is secret).
    pub fn redo(&mut self) -> bool {
        if !self.undo_active() {
            return false;
        }
        let Some(step) = self.history.take_redo() else {
            return false;
        };
        self.apply_edits(&step.edits, step.after);
        self.history.redone(step);
        true
    }

    /// Applies `edits` (sorted, each at its place in the text as the ones before it left it)
    /// and puts the anchor and caret at `place`, held to char boundaries of the new text.
    fn apply_edits(&mut self, edits: &[Edit], (anchor, caret): (usize, usize)) {
        for e in edits {
            let end = e.at + e.removed.len();
            if end <= self.text.len()
                && self.text.is_char_boundary(e.at)
                && self.text.is_char_boundary(end)
            {
                self.replace_range(e.at, end, &e.inserted);
            }
        }
        let floor = |i: usize| {
            let mut i = i.min(self.text.len());
            while !self.text.is_char_boundary(i) {
                i -= 1;
            }
            i
        };
        (self.anchor, self.caret) = (floor(anchor), floor(caret));
        self.restart = true;
        self.affinity = None;
        self.replace_preedit(None);
    }

    /// Ends the typing step being joined when the caret or the anchor is not where it was at
    /// `from`: moving away and back is still a move, so what is typed after it is a step of
    /// its own.
    fn seal_if_moved(&mut self, from: (usize, usize)) {
        if (self.anchor, self.caret) != from {
            self.history.seal();
        }
    }

    /// A copy of `text[a..b]` for an undo step, or nothing while no step is recorded (undo off,
    /// or the field secret): the text a secret field removes is not kept anywhere.
    fn removed_text(&self, a: usize, b: usize) -> String {
        if !self.undo_active() {
            return String::new();
        }
        #[cfg(test)]
        REMOVED_COPIES.with(|n| n.set(n.get() + 1));
        self.text[a..b].to_owned()
    }

    /// Records one replacement just made: at byte `at`, `removed` went and `inserted` came,
    /// with the anchor and caret `before` it. A step starts afresh when the caret was moved
    /// since the last one. Nothing while undo is off or the field is secret.
    fn record(
        &mut self,
        before: (usize, usize),
        at: usize,
        removed: String,
        inserted: &str,
        kind: Kind,
    ) {
        if !self.undo_active() {
            return;
        }
        if self.history.last_after() != Some(before) {
            self.history.seal();
        }
        let edit = Edit {
            at,
            removed,
            inserted: inserted.to_owned(),
        };
        let step = Step::many(vec![edit], before, (self.anchor, self.caret));
        self.history.record(step, kind);
    }

    /// The text as it is drawn: the text itself, or one dot per char for a secret. Caret stops
    /// are measured on this.
    pub fn display(&self) -> std::borrow::Cow<'_, str> {
        if self.masks() {
            std::iter::repeat_n(MASK, self.text.chars().count())
                .collect::<String>()
                .into()
        } else {
            self.text.as_str().into()
        }
    }

    /// Sets or clears what an input method is composing. Invalid cursor offsets are discarded;
    /// an empty composition clears the preedit. Returns true if the validated state changed.
    pub fn set_preedit(&mut self, preedit: Option<Preedit>) -> bool {
        let preedit = preedit.and_then(|mut pre| {
            if pre.text.is_empty() && self.wipe_storage {
                wipe_string(&mut pre.text);
            }
            Preedit::new(pre.text, pre.cursor)
        });
        let changed = self.preedit != preedit;
        self.restart |= changed;
        self.replace_preedit(preedit);
        changed
    }

    fn replace_preedit(&mut self, preedit: Option<Preedit>) {
        if self.wipe_storage
            && let Some(pre) = &mut self.preedit
        {
            wipe_string(&mut pre.text);
        }
        self.preedit = preedit;
    }

    pub fn preedit(&self) -> Option<&Preedit> {
        self.preedit.as_ref()
    }

    /// Clears the preedit and inserts committed input-method text, replacing the selection.
    /// Like [`Self::insert`], it makes the text a single line and drops control characters.
    /// An empty or control-only commit leaves the text and selection alone. Returns true
    /// when text was inserted; a preedit can disappear even when this returns false.
    pub fn commit_ime(&mut self, text: &str) -> bool {
        let clean = EditBuffer::new(clean(text), self.wipe_storage);
        if clean.text.is_empty() {
            self.set_preedit(None);
            return false;
        }
        self.insert_clean(&clean.text, Kind::Typing)
    }

    /// Replaces the text, caret at the end, no selection.
    pub fn set_text(&mut self, text: &str) {
        self.restart = true;
        self.affinity = None;
        let clean = clean(text);
        let release_protection = self.wipe_storage && !self.secret && clean != self.text;
        self.replace_text(clean);
        self.caret = self.text.len();
        self.anchor = self.caret;
        self.scroll = 0.0;
        self.replace_preedit(None);
        self.clear_history();
        if release_protection {
            self.wipe_storage = false;
        }
    }

    /// Replaces the whole text as one undoable step and keeps the history, which
    /// [`TextField::set_text`] forgets: the commit of a combo box's suggestion. The caret is
    /// at the end with no selection. The step is its own: it neither joins the typing before
    /// it nor the typing after it (it is recorded as another kind of edit, so even an empty
    /// field does not merge it with a typing run). When `text` is what the field holds there
    /// is no step, only the caret at the end. `true` when the text changed. With undo off or
    /// in a secret field the text is replaced and nothing is recorded.
    pub(crate) fn replace_as_step(&mut self, text: &str) -> bool {
        let clean = EditBuffer::new(clean(text), self.wipe_storage);
        self.scroll = 0.0;
        if clean.text == self.text {
            self.restart = true;
            self.affinity = None;
            self.replace_preedit(None);
            self.caret = self.text.len();
            self.anchor = self.caret;
            return false;
        }
        self.history.seal();
        let before = (self.anchor, self.caret);
        let removed = self.removed_text(0, self.text.len());
        self.restart = true;
        self.affinity = None;
        self.replace_preedit(None);
        self.caret = clean.text.len();
        self.anchor = self.caret;
        if self.secret {
            self.replace_text(clean.into_text());
        } else {
            self.replace_text(clean.text.clone());
            self.record(before, 0, removed, &clean.text, Kind::Other);
        }
        self.history.seal();
        true
    }

    pub fn clear(&mut self) {
        self.restart = true;
        self.affinity = None;
        self.replace_preedit(None);
        if self.wipe_storage {
            wipe_string(&mut self.text);
        } else {
            self.text.clear();
        }
        self.caret = 0;
        self.anchor = 0;
        self.scroll = 0.0;
        self.clear_history();
        self.wipe_storage = self.secret;
    }

    pub fn select_all(&mut self) {
        let from = (self.anchor, self.caret);
        self.restart = true;
        self.affinity = None;
        self.anchor = 0;
        self.caret = self.text.len();
        self.seal_if_moved(from);
    }

    pub fn has_selection(&self) -> bool {
        self.caret != self.anchor
    }

    fn sel_range(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }

    /// Raw owner access to the selected bytes, including in a secret field. Use
    /// [`Self::selection_for_export`] for clipboard, drag payloads or other exports.
    pub fn selected_text(&self) -> &str {
        let (a, b) = self.sel_range();
        &self.text[a..b]
    }

    /// The selected text for export, or `None` when there is no selection or the field is secret.
    pub fn selection_for_export(&self) -> Option<&str> {
        (!self.secret && self.has_selection()).then(|| self.selected_text())
    }

    /// Inserts typed or pasted text at the caret, replacing the selection. Control characters are
    /// dropped; newlines and tabs become spaces. Returns true if the text changed.
    pub fn insert(&mut self, text: &str) -> bool {
        self.insert_filtered(text, Kind::Typing, true)
    }

    fn insert_filtered(&mut self, text: &str, kind: Kind, unicode_breaks: bool) -> bool {
        let clean = EditBuffer::new(clean_with(text, unicode_breaks), self.wipe_storage);
        self.insert_clean(&clean.text, kind)
    }

    fn replace_text(&mut self, text: String) {
        if self.wipe_storage {
            wipe_string(&mut self.text);
        }
        self.text = text;
    }

    fn replace_range(&mut self, a: usize, b: usize, inserted: &str) {
        if !self.wipe_storage {
            self.text.replace_range(a..b, inserted);
            return;
        }

        if &self.text[a..b] != inserted {
            self.protected_edits = self.protected_edits.wrapping_add(1);
        }

        let old_len = self.text.len();
        let kept = old_len - (b - a);
        let new_len = kept.checked_add(inserted.len()).expect("text is too long");
        if new_len > self.text.capacity() {
            // Grow a separate buffer. Reserving on the old String could free it before
            // it can be wiped. Copy only the bytes that survive the edit.
            let doubled = self
                .text
                .capacity()
                .saturating_mul(2)
                .min(isize::MAX as usize);
            let capacity = new_len.max(doubled);
            let mut next = String::with_capacity(capacity);
            next.push_str(&self.text[..a]);
            next.push_str(inserted);
            next.push_str(&self.text[b..]);
            self.replace_text(next);
        } else {
            replace_in_place(&mut self.text, a, b, inserted);
        }
    }

    fn insert_clean(&mut self, clean: &str, kind: Kind) -> bool {
        self.restart = true;
        self.affinity = None;
        self.replace_preedit(None);
        if clean.is_empty() && !self.has_selection() {
            return false;
        }
        let before = (self.anchor, self.caret);
        let (a, b) = self.sel_range();
        let removed = self.removed_text(a, b);
        self.replace_range(a, b, clean);
        self.caret = a + clean.len();
        self.anchor = self.caret;
        // Text typed over a selection is a step of its own, as in the text area.
        let kind = if a == b { kind } else { Kind::Other };
        self.record(before, a, removed, clean, kind);
        true
    }

    /// Deletes the selection (for Cut). Returns true if the text changed.
    pub fn delete_selection(&mut self) -> bool {
        if !self.has_selection() {
            return false;
        }
        self.restart = true;
        self.affinity = None;
        let before = (self.anchor, self.caret);
        let (a, b) = self.sel_range();
        let removed = self.removed_text(a, b);
        self.replace_range(a, b, "");
        self.caret = a;
        self.anchor = a;
        self.record(before, a, removed, "", Kind::Other);
        true
    }

    fn prev_char(&self, i: usize) -> usize {
        self.text[..i]
            .char_indices()
            .next_back()
            .map_or(0, |(p, _)| p)
    }

    fn next_char(&self, i: usize) -> usize {
        self.text[i..]
            .chars()
            .next()
            .map_or(i, |c| i + c.len_utf8())
    }

    /// The start of the word before `i`: skip whitespace, then one run of the same class.
    fn prev_word(&self, i: usize) -> usize {
        prev_word(&self.text, i)
    }

    /// The end of the word after `i`: skip whitespace, then one run of the same class.
    fn next_word(&self, i: usize) -> usize {
        next_word(&self.text, i)
    }

    /// Caret movement and deletion. `word` is Ctrl held (move/delete by word), `extend` is Shift
    /// held (extend the selection; ignored for Backspace/Delete). Left/Right without Shift collapse
    /// a selection to its start/end. Returns true if the TEXT changed.
    pub fn key(&mut self, key: EditKey, word: bool, extend: bool) -> bool {
        self.restart = true;
        self.affinity = None;
        match key {
            EditKey::Left | EditKey::Right | EditKey::Home | EditKey::End => {
                let from = (self.anchor, self.caret);
                let (a, b) = self.sel_range();
                let to = match key {
                    EditKey::Left if !extend && a != b => a,
                    EditKey::Right if !extend && a != b => b,
                    EditKey::Left if word => self.prev_word(self.caret),
                    EditKey::Left => self.prev_char(self.caret),
                    EditKey::Right if word => self.next_word(self.caret),
                    EditKey::Right => self.next_char(self.caret),
                    EditKey::Home => 0,
                    _ => self.text.len(),
                };
                self.caret = to;
                if !extend {
                    self.anchor = to;
                }
                self.seal_if_moved(from);
                false
            }
            EditKey::Backspace | EditKey::Delete => {
                if self.has_selection() {
                    return self.delete_selection();
                }
                let to = match (key, word) {
                    (EditKey::Backspace, true) => self.prev_word(self.caret),
                    (EditKey::Backspace, false) => self.prev_char(self.caret),
                    (_, true) => self.next_word(self.caret),
                    _ => self.next_char(self.caret),
                };
                if to == self.caret {
                    return false;
                }
                let before = (self.anchor, self.caret);
                let (a, b) = (to.min(self.caret), to.max(self.caret));
                let removed = self.removed_text(a, b);
                self.replace_range(a, b, "");
                self.caret = a;
                self.anchor = a;
                let kind = if key == EditKey::Backspace {
                    Kind::Back
                } else {
                    Kind::Forward
                };
                self.record(before, a, removed, "", kind);
                true
            }
        }
    }

    /// The editing keys every single-line box shares: caret movement, word movement (Ctrl),
    /// selection (Shift), deletion, Ctrl+A/C/X/V when `clipboard` is on, and typed text. `typed`
    /// is the text the key event produced. `None` when the key is not an editing key (the caller
    /// treats it as its own: Enter, Escape, Up, Down, Tab, a shortcut); otherwise whether the
    /// TEXT changed. Paste takes the first line if it fits [`MAX_PASTE_BYTES`],
    /// and a line that cleans to nothing can replace a selection. The clipboard is never read
    /// when `clipboard` is false. Secret fields refuse Copy and Cut.
    pub fn handle_key(
        &mut self,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        clipboard: bool,
    ) -> Option<bool> {
        self.handle_key_with(key, mods, typed, clipboard, &mut context::SystemClipboard)
    }

    fn handle_key_with(
        &mut self,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        clipboard: bool,
        source: &mut impl context::Clipboard,
    ) -> Option<bool> {
        let (key, mods) = crate::keys::text_key(key.clone(), mods);
        let key = &key;
        let (word, extend) = (mods.ctrl, mods.shift);
        Some(match key {
            KeyName::Left => self.key(EditKey::Left, word, extend),
            KeyName::Right => self.key(EditKey::Right, word, extend),
            KeyName::Home => self.key(EditKey::Home, false, extend),
            KeyName::End => self.key(EditKey::End, false, extend),
            KeyName::Backspace => self.key(EditKey::Backspace, word, false),
            KeyName::Delete => self.key(EditKey::Delete, word, false),
            KeyName::Char('a') if mods.ctrl && !mods.alt => {
                self.select_all();
                false
            }
            KeyName::Char('c') if mods.ctrl && !mods.alt => {
                if clipboard {
                    self.apply_with(ContextAction::Copy, source);
                }
                false
            }
            KeyName::Char('x') if mods.ctrl && !mods.alt => {
                clipboard && self.apply_with(ContextAction::Cut, source)
            }
            KeyName::Char('v') if mods.ctrl && !mods.alt => {
                clipboard && self.paste_first_line(source)
            }
            KeyName::Char('z') if self.undo_on && mods.ctrl && !mods.alt && mods.shift => {
                self.redo()
            }
            KeyName::Char('z') if self.undo_on && mods.ctrl && !mods.alt => self.undo(),
            KeyName::Char('y') if self.undo_on && mods.ctrl && !mods.alt && !mods.shift => {
                self.redo()
            }
            KeyName::Enter
            | KeyName::Escape
            | KeyName::Tab
            | KeyName::Up
            | KeyName::Down
            | KeyName::PageUp
            | KeyName::PageDown
            | KeyName::F(_) => return None,
            _ => {
                // A shortcut, or text (see `keys::types_text`: AltGr on Windows, Option on a Mac).
                let t = typed.filter(|t| !t.chars().any(char::is_control))?;
                if !crate::keys::types_text(mods) {
                    return None;
                }
                self.insert(t)
            }
        })
    }

    /// Byte offset of the char boundary nearest to `x` (text-relative, scroll already applied).
    fn offset_at(&self, x: f32, stops: &[f32]) -> usize {
        let n = self.text.chars().count() + 1;
        let stops = &stops[..stops.len().min(n)];
        let mut best = 0;
        let mut best_d = f32::INFINITY;
        for (i, &s) in stops.iter().enumerate() {
            let d = (s - x).abs();
            if d < best_d {
                best_d = d;
                best = i;
            }
        }
        self.text
            .char_indices()
            .nth(best)
            .map_or(self.text.len(), |(p, _)| p)
    }

    /// Mouse press at `x` logical px from the left edge of the text area (before scroll; the field
    /// adds its own scroll). `stops` is `Painter::caret_stops` for the current text. `extend` is
    /// Shift.
    ///
    /// This is only the caret: no drag, no double or triple click, no edge scrolling, no menu.
    /// An application wiring a field's mouse should use [`FieldInput`], which does all of it.
    #[deprecated(
        note = "only the caret: use `textfield::FieldInput` (or `textfield::Pointer`), which also gives the drag, the double and triple click, edge scrolling and the edit menu"
    )]
    pub fn press(&mut self, x: f32, stops: &[f32], extend: bool) {
        self.restart = true;
        self.affinity = None;
        let from = (self.anchor, self.caret);
        let at = self.offset_at(x + self.scroll, stops);
        self.caret = at;
        if !extend {
            self.anchor = at;
        }
        self.seal_if_moved(from);
    }

    /// Mouse drag to `x`: extends the selection from the press anchor. [`FieldInput`] calls the
    /// shaped equivalent for every move while the button is held; prefer it in an application.
    #[deprecated(
        note = "only the caret: use `textfield::FieldInput` (or `textfield::Pointer`), which also gives the drag, the double and triple click, edge scrolling and the edit menu"
    )]
    pub fn drag(&mut self, x: f32, stops: &[f32]) {
        self.restart = true;
        self.affinity = None;
        let from = (self.anchor, self.caret);
        self.caret = self.offset_at(x + self.scroll, stops);
        self.seal_if_moved(from);
    }

    /// Double click: selects the word (or the run of spaces) at `x`. [`FieldInput`] counts the
    /// clicks itself and does this, and the triple click; prefer it in an application.
    #[deprecated(
        note = "only the caret: use `textfield::FieldInput` (or `textfield::Pointer`), which also gives the drag, the double and triple click, edge scrolling and the edit menu"
    )]
    pub fn select_word_at(&mut self, x: f32, stops: &[f32]) {
        if self.text.is_empty() {
            return;
        }
        // A secret's words are not shown, so a double click takes all of it.
        if self.masks() {
            self.select_all();
            return;
        }
        let x = x + self.scroll;
        let count = self.text.chars().count();
        let stops = &stops[..stops.len().min(count + 1)];
        // The char whose span holds x.
        let mut idx = 0;
        for (i, &s) in stops.iter().enumerate().take(count) {
            if s <= x {
                idx = i;
            }
        }
        let (start, c) = self.text.char_indices().nth(idx).unwrap();
        let k = class(c);
        let mut a = start;
        for (p, ch) in self.text[..start].char_indices().rev() {
            if class(ch) != k {
                break;
            }
            a = p;
        }
        let mut b = start;
        for ch in self.text[start..].chars() {
            if class(ch) != k {
                break;
            }
            b += ch.len_utf8();
        }
        let from = (self.anchor, self.caret);
        self.restart = true;
        self.affinity = None;
        self.anchor = a;
        self.caret = b;
        self.seal_if_moved(from);
    }

    /// Whether the caret is drawn now, for a caret that blinks at the system's rate: the
    /// `caret_on` that [`draw`](Self::draw) (or a caller that draws its own field, as the
    /// command palette does) is given. It is read from the blink named `id` of `anim`, which the
    /// caller owns and has begun a frame on; `blink` is the half-period, on and off alike, from
    /// [`platform::caret_blink_time`](crate::platform::caret_blink_time).
    ///
    /// It is false while the field is not `focused`, and false while a selection is shown (the
    /// caret is hidden over a selection, as on Windows); in both cases the animator is not
    /// asked, so it forgets the blink at the end of the frame and gives no deadline for it. It
    /// is true, steadily and with no deadline, when `blink` is `None` (blinking switched off) or
    /// zero, and with reduced motion. Otherwise it asks [`Animator::blink`], whose deadline at
    /// [`end_frame`](Animator::end_frame) is the moment the caret next turns on or off.
    ///
    /// The blink starts again, on, the first time it is asked for after the field was typed
    /// in, its caret moved or its selection changed (any of the calls that edit or move), and
    /// after a frame in which the field was not focused: so the caret is solid while the user
    /// types and the moment focus arrives.
    ///
    /// `focused` means the field has the keyboard in a window that has it too: a caller passes
    /// false while its window is in the background (the host's `Event::Focus(false)`), or an
    /// inactive window keeps waking twice a second to blink a caret nobody types into.
    pub fn blink_caret(
        &mut self,
        anim: &mut Animator,
        id: impl AsId,
        blink: Option<Duration>,
        focused: bool,
    ) -> bool {
        let id = id.as_id();
        if std::mem::take(&mut self.restart) {
            anim.forget(id);
        }
        if !focused {
            // Not asked, so forgotten at the end of this frame; focus starts it on.
            return false;
        }
        if self.selection_shown() {
            // Asked for again once the selection goes; that move set the restart flag.
            return false;
        }
        match blink {
            Some(half) => anim.blink(id, half, half),
            None => true,
        }
    }

    /// [`draw`](Self::draw) with a caret that blinks at the system's rate: `caret_on` is
    /// [`blink_caret`](Self::blink_caret) of the same `anim`, `id`, `blink` and `focused`. Draws
    /// exactly what `draw` draws with that `caret_on`, and the loop waits for
    /// [`Animator::end_frame`], which wakes it only while the field is focused and its caret
    /// blinks.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_blinking(
        &mut self,
        p: &mut Painter,
        anim: &mut Animator,
        id: impl AsId,
        blink: Option<Duration>,
        area: Rect,
        face: Face,
        size: f32,
        colors: &FieldColors,
        placeholder: &str,
        focused: bool,
    ) {
        let caret_on = self.blink_caret(anim, id, blink, focused);
        self.draw(p, area, face, size, colors, placeholder, focused, caret_on);
    }

    /// Whether `draw` would show a selection of a focused field: there is one, and no input
    /// method is composing over it.
    fn selection_shown(&self) -> bool {
        let composing = self.preedit.is_some() && !self.masks();
        self.has_selection() && !composing
    }
}

impl TextField {
    /// Where byte offset `at` of the text falls in the dots a secret draws.
    fn masked(&self, at: usize) -> usize {
        self.text[..at].chars().count() * MASK.len_utf8()
    }
}

/// The start of the word before byte `i` of `text`: skip whitespace, then one run of the same
/// [`class`]. The word rule of Ctrl+Left and Ctrl+Backspace, shared with
/// [`crate::textarea`]. `i` must be a char boundary of `text`.
pub(crate) fn prev_word(text: &str, i: usize) -> usize {
    let mut pos = i;
    let mut chars = text[..i].char_indices().rev().peekable();
    while let Some(&(p, c)) = chars.peek() {
        if class(c) != Class::Space {
            break;
        }
        pos = p;
        chars.next();
    }
    let Some(&(_, first)) = chars.peek() else {
        return pos;
    };
    let k = class(first);
    for (p, c) in chars {
        if class(c) != k {
            break;
        }
        pos = p;
    }
    pos
}

/// The end of the word after byte `i` of `text`: skip whitespace, then one run of the same
/// [`class`]. The word rule of Ctrl+Right and Ctrl+Delete, shared with [`crate::textarea`].
pub(crate) fn next_word(text: &str, i: usize) -> usize {
    let mut pos = i;
    let mut chars = text[i..].chars().peekable();
    while let Some(&c) = chars.peek() {
        if class(c) != Class::Space {
            break;
        }
        pos += c.len_utf8();
        chars.next();
    }
    let Some(&first) = chars.peek() else {
        return pos;
    };
    let k = class(first);
    for c in chars {
        if class(c) != k {
            break;
        }
        pos += c.len_utf8();
    }
    pos
}

/// Drops control characters; newlines and tabs become spaces.
fn clean(text: &str) -> String {
    clean_with(text, true)
}

/// The legacy secret paste leaves Unicode line and paragraph separators as written.
fn clean_with(text: &str, unicode_breaks: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                chars.next_if_eq(&'\n');
                out.push(' ');
            }
            '\n' | '\t' => out.push(' '),
            '\u{2028}' | '\u{2029}' if unicode_breaks => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
// The tests of the deprecated click-only methods themselves.
#[allow(deprecated)]
#[path = "textfield_tests.rs"]
mod blink_tests;

#[cfg(test)]
#[path = "textfield/hc_tests.rs"]
mod hc_tests;

#[cfg(test)]
#[path = "textfield/undo_tests.rs"]
mod undo_tests;

#[cfg(test)]
#[path = "textfield/shown_secret_tests.rs"]
mod shown_secret_tests;

#[cfg(test)]
#[path = "textfield/secret_wipe_tests.rs"]
mod secret_wipe_tests;

#[cfg(test)]
#[path = "textfield/undo_step_ids_tests.rs"]
mod undo_step_ids_tests;

#[cfg(test)]
#[allow(deprecated)] // These test the click-only methods as well.
mod tests {
    use super::*;

    #[test]
    fn a_composition_shows_until_it_is_committed() {
        assert_eq!(Preedit::new(String::new(), None), None);
        // A cursor off a character boundary is dropped, not trusted.
        let p = Preedit::new("çay".into(), Some((0, 1))).unwrap();
        assert_eq!(p.cursor, None);
        assert_eq!(p.caret(), 4);
        let mut f = field("ab");
        assert!(f.set_preedit(Preedit::new("か".into(), Some((3, 3)))));
        assert!(!f.set_preedit(Preedit::new("か".into(), Some((3, 3)))));
        assert_eq!(f.text(), "ab", "a composition is not text yet");
        f.insert("家");
        assert_eq!(f.text(), "ab家");
        assert_eq!(f.preedit(), None);
        f.set_preedit(Preedit::new("x".into(), None));
        f.clear();
        assert_eq!(f.preedit(), None);
    }

    fn field(s: &str) -> TextField {
        let mut f = TextField::new();
        f.set_text(s);
        f
    }

    /// 10 px per char.
    fn stops(s: &str) -> Vec<f32> {
        (0..=s.chars().count()).map(|i| i as f32 * 10.0).collect()
    }

    fn at(f: &mut TextField, caret: usize) {
        f.caret = caret;
        f.anchor = caret;
    }

    #[test]
    fn a_secret_draws_one_dot_per_char_and_selects_whole() {
        let mut f = field("sk-ğü");
        assert_eq!(f.display(), "sk-ğü");
        f.set_secret(true);
        assert_eq!(f.display(), "•••••");
        assert_eq!(f.text(), "sk-ğü");
        // The caret after "sk-ğ" (5 bytes) is after the fourth dot.
        at(&mut f, 5);
        assert_eq!(f.masked(f.caret), 4 * MASK.len_utf8());
        f.select_word_at(1.0, &stops("•••••"));
        assert_eq!(f.caret(), (f.text().len(), 0));
        assert_eq!(f.selection_for_export(), None);
    }

    #[test]
    fn insert_and_replace_selection() {
        let mut f = TextField::new();
        assert!(f.insert("hello world"));
        assert_eq!(f.text(), "hello world");
        f.select_all();
        assert_eq!(f.selected_text(), "hello world");
        assert!(f.insert("x"));
        assert_eq!(f.text(), "x");
        assert!(!f.has_selection());
        at(&mut f, 0);
        f.insert("ab");
        assert_eq!(f.text(), "abx");
        assert_eq!(f.caret, 2);
        assert!(!f.insert(""));
    }

    #[test]
    fn control_characters_filtered() {
        let mut f = TextField::new();
        f.insert("a\tb\nc\r\nd\u{0}e\u{7f}\u{1b}f");
        assert_eq!(f.text(), "a b c def");
        assert!(!f.insert("\u{0}\u{1}"));
        f.set_text("x\ny");
        assert_eq!(f.text(), "x y");
    }

    #[test]
    fn backspace_delete_at_ends() {
        let mut f = field("ab");
        assert!(!f.key(EditKey::Delete, false, false));
        assert!(f.key(EditKey::Backspace, false, false));
        assert_eq!(f.text(), "a");
        at(&mut f, 0);
        assert!(!f.key(EditKey::Backspace, false, false));
        assert!(f.key(EditKey::Delete, false, false));
        assert_eq!(f.text(), "");
        assert!(!f.key(EditKey::Delete, true, false));
        assert!(!f.key(EditKey::Backspace, true, false));
        assert!(!f.delete_selection());
    }

    #[test]
    fn backspace_deletes_selection() {
        let mut f = field("hello");
        f.key(EditKey::Left, false, true);
        f.key(EditKey::Left, false, true);
        assert!(f.key(EditKey::Backspace, false, false));
        assert_eq!(f.text(), "hel");
        f.select_all();
        assert!(f.key(EditKey::Delete, true, true));
        assert!(f.is_empty());
    }

    #[test]
    fn word_movement() {
        let mut f = field("foo  bar_1 .. baz");
        f.key(EditKey::Left, true, false);
        assert_eq!(f.caret, 14);
        f.key(EditKey::Left, true, false);
        assert_eq!(f.caret, 11);
        f.key(EditKey::Left, true, false);
        assert_eq!(f.caret, 5);
        f.key(EditKey::Left, true, false);
        assert_eq!(f.caret, 0);
        f.key(EditKey::Left, true, false);
        assert_eq!(f.caret, 0);
        f.key(EditKey::Right, true, false);
        assert_eq!(f.caret, 3);
        f.key(EditKey::Right, true, false);
        assert_eq!(f.caret, 10);
        f.key(EditKey::Right, true, false);
        assert_eq!(f.caret, 13);
        f.key(EditKey::Right, true, false);
        assert_eq!(f.caret, 17);
        f.key(EditKey::Right, true, false);
        assert_eq!(f.caret, 17);
    }

    #[test]
    fn word_delete() {
        let mut f = field("one two  three");
        assert!(f.key(EditKey::Backspace, true, false));
        assert_eq!(f.text(), "one two  ");
        assert!(f.key(EditKey::Backspace, true, false));
        assert_eq!(f.text(), "one ");
        at(&mut f, 0);
        assert!(f.key(EditKey::Delete, true, false));
        assert_eq!(f.text(), " ");
        let mut g = field("a  b");
        at(&mut g, 1);
        g.key(EditKey::Delete, true, false);
        assert_eq!(g.text(), "a");
    }

    #[test]
    fn shift_extend_then_collapse() {
        let mut f = field("abcdef");
        at(&mut f, 3);
        f.key(EditKey::Right, false, true);
        f.key(EditKey::Right, false, true);
        assert_eq!(f.selected_text(), "de");
        f.key(EditKey::Right, false, false);
        assert!(!f.has_selection());
        assert_eq!(f.caret, 5);
        f.key(EditKey::Left, false, true);
        f.key(EditKey::Left, false, true);
        assert_eq!(f.selected_text(), "de");
        f.key(EditKey::Left, false, false);
        assert_eq!(f.caret, 3);
        assert!(!f.has_selection());
        f.key(EditKey::End, false, true);
        assert_eq!(f.selected_text(), "def");
        f.key(EditKey::Home, false, true);
        assert_eq!(f.selected_text(), "abc");
        f.key(EditKey::Home, false, false);
        assert!(!f.has_selection());
        assert_eq!(f.caret, 0);
    }

    #[test]
    fn select_word() {
        let s = "foo bar  baz";
        let mut f = field(s);
        let st = stops(s);
        f.select_word_at(45.0, &st);
        assert_eq!(f.selected_text(), "bar");
        f.select_word_at(2.0, &st);
        assert_eq!(f.selected_text(), "foo");
        f.select_word_at(75.0, &st);
        assert_eq!(f.selected_text(), "  ");
        f.select_word_at(500.0, &st);
        assert_eq!(f.selected_text(), "baz");
        f.select_word_at(-50.0, &st);
        assert_eq!(f.selected_text(), "foo");
        TextField::new().select_word_at(5.0, &[0.0]);
    }

    #[test]
    fn multibyte_safety() {
        let s = "İı çay 日本語 😀x";
        let mut f = field(s);
        let st = stops(s);
        for _ in 0..30 {
            f.key(EditKey::Left, false, false);
            assert!(s.is_char_boundary(f.caret));
        }
        assert_eq!(f.caret, 0);
        for _ in 0..30 {
            f.key(EditKey::Right, true, true);
            assert!(s.is_char_boundary(f.caret));
            let _ = f.selected_text();
        }
        for i in 0..=s.chars().count() * 10 + 20 {
            f.press(i as f32, &st, false);
            assert!(s.is_char_boundary(f.caret));
            f.select_word_at(i as f32, &st);
            let _ = f.selected_text();
        }
        f.select_all();
        f.insert("😀");
        f.key(EditKey::Backspace, false, false);
        assert!(f.is_empty());
        let mut g = field("a😀b");
        at(&mut g, 1);
        g.key(EditKey::Delete, false, false);
        assert_eq!(g.text(), "ab");
        g.set_text("日本語");
        g.key(EditKey::Backspace, true, false);
        assert!(g.is_empty());
    }

    #[test]
    fn press_and_drag() {
        let s = "abcdef";
        let mut f = field(s);
        let st = stops(s);
        f.press(24.0, &st, false);
        assert_eq!(f.caret, 2);
        assert!(!f.has_selection());
        f.drag(41.0, &st);
        assert_eq!(f.selected_text(), "cd");
        f.drag(-100.0, &st);
        assert_eq!(f.selected_text(), "ab");
        f.drag(1000.0, &st);
        assert_eq!(f.selected_text(), "cdef");
        f.press(0.0, &st, false);
        f.press(36.0, &st, true);
        assert_eq!(f.selected_text(), "abcd");
        // Mismatched or empty stops do not panic.
        f.press(5.0, &[], false);
        f.drag(5.0, &[0.0]);
        let mut e = TextField::new();
        e.press(10.0, &[0.0], false);
        e.drag(10.0, &[0.0]);
        assert_eq!(e.caret, 0);
    }

    #[test]
    fn scroll_is_added_to_x() {
        let s = "abcdef";
        let mut f = field(s);
        f.scroll = 20.0;
        f.press(0.0, &stops(s), false);
        assert_eq!(f.caret, 2);
    }

    #[test]
    fn handle_key_edits_and_declines() {
        let none = Mods::default();
        let ctrl = Mods {
            ctrl: true,
            ..Mods::default()
        };
        let shift = Mods {
            shift: true,
            ..Mods::default()
        };
        let mut f = TextField::new();
        assert_eq!(
            f.handle_key(&KeyName::Char('a'), none, Some("a"), false),
            Some(true)
        );
        assert_eq!(
            f.handle_key(&KeyName::Char('b'), none, Some("b"), false),
            Some(true)
        );
        assert_eq!(f.text(), "ab");
        assert_eq!(
            f.handle_key(&KeyName::Left, shift, None, false),
            Some(false)
        );
        assert_eq!(f.selected_text(), "b");
        assert_eq!(
            f.handle_key(&KeyName::Backspace, none, None, false),
            Some(true)
        );
        assert_eq!(f.text(), "a");
        assert_eq!(
            f.handle_key(&KeyName::Char('a'), ctrl, Some("a"), false),
            Some(false)
        );
        assert!(f.has_selection());
        // Ctrl+letters are shortcuts, not text; Enter and Escape are the caller's.
        assert_eq!(
            f.handle_key(&KeyName::Char('k'), ctrl, Some("k"), false),
            None
        );
        assert_eq!(f.handle_key(&KeyName::Enter, none, Some("\r"), false), None);
        assert_eq!(f.handle_key(&KeyName::Escape, none, None, false), None);
        assert_eq!(f.handle_key(&KeyName::Down, none, None, false), None);
        // A key with no text and no meaning is not an editing key.
        assert_eq!(f.handle_key(&KeyName::Char('z'), none, None, false), None);
    }
}
