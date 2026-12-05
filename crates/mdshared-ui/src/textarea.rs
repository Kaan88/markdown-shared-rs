//! A multi-line plain text area: a mail body, notes, a signature, a multi-line setting, a
//! prompt. It owns the text, the caret and the selection, undo and redo, the scroll, a find
//! model, its pointer (click, drag, double and triple click, the scrollbars) and its right-click
//! edit menu; the application owns the focus, the frame around it, the find bar and the timer
//! loop, and passes events in.
//!
//! # The pieces it shares
//!
//! It is built on the single-line field's engine, not beside it: a visual line is hit-tested and
//! its caret placed by [`crate::textfield`]'s shaped line (the same clusters and bidi sides),
//! Ctrl+arrows and Ctrl+Backspace use the field's word rule, the edit menu is worded by
//! [`EditLabels`] and reads and writes the clipboard through the field's calls, a preedit is a
//! [`Preedit`], clicks are counted by [`crate::clicks`], popups use [`crate::menu`] and
//! [`crate::submenu`], and the scrollbars are [`crate::scroll`]'s overlay bars. Paragraphs are
//! shaped by the painter's own [`Gfx`](crate::gfx::Gfx) (parley), in its layout cache.
//!
//! # Text, paragraphs and visual lines
//!
//! The text is UTF-8 with `\n` line breaks: [`TextArea::set_text`], typing and pasting turn
//! `\r\n`, `\r`, U+2028, U+2029 and U+0085 into `\n` and drop control characters other than the
//! tab. A *paragraph* is the text between two `\n`; a *visual line* is one line of a paragraph as
//! it is drawn, wrapped at the view's width ([`TextArea::wrap`], on by default; a word longer than
//! the view is broken between two clusters) or not wrapped, with a horizontal scroll. A tab is
//! drawn as spaces to the next multiple of [`TextArea::tab_width`] columns, counted in chars
//! from the paragraph's start: exact in [`Face::Mono`](crate::gfx::Face::Mono), close in a
//! proportional face.
//!
//! # Large texts
//!
//! A megabyte (twenty thousand paragraphs) types, scrolls and finds without a stall. The model
//! keeps an index of where each paragraph starts, updated by each edit; it shapes only the
//! paragraphs it draws or walks over (a screen or two), and keeps each one's measured height,
//! keyed by the width, face, size and scale. Paragraphs never shaped count with an estimate, so
//! the scrollbar's thumb may move a little as the text is first scrolled through. The scroll is
//! kept as the byte at the top of the view and how far into its line, not as a pixel offset, so
//! when the width changes (or an estimate is replaced by a measurement) the same text stays at
//! the top. One paragraph is shaped whole: a single paragraph of hundreds of kilobytes with no
//! line break costs its shaping on every edit.
//!
//! # Keys
//!
//! [`TextArea::key`] takes the keys of the area that has the keyboard:
//!
//! * Left and Right step one grapheme cluster (an accent with its letter, a joined emoji, a
//!   flag), in the text's order, and over a line break; with Ctrl one word, by
//!   [`crate::textfield`]'s rule, a line break being a step of its own. With a selection and no
//!   Shift they drop it at its start or end.
//! * Up and Down move a visual line, keeping the x they started from (the goal) across short
//!   lines; on the first line Up goes to the start and on the last Down to the end. Ctrl+Up and
//!   Ctrl+Down scroll a line and leave the caret.
//! * Home and End go to the ends of the visual line; with Ctrl to the ends of the text.
//! * Page Up and Page Down move the caret and the view by the view's height.
//! * Shift with any of them extends the selection. Ctrl+A selects everything.
//! * Backspace and Delete remove one cluster (never half of one), or with Ctrl a word, or the
//!   selection. Enter inserts a line break. Typed text replaces the selection.
//! * Tab follows [`TabKey`]: by default it **inserts a tab character**; [`TabKey::Spaces`]
//!   inserts spaces to the next tab stop, and [`TabKey::MoveFocus`] leaves Tab to the caller,
//!   which moves the focus. Shift+Tab and Ctrl+Tab are always the caller's.
//! * Ctrl+C, Ctrl+X and Ctrl+V copy, cut and paste plain text; a paste is read up to
//!   [`MAX_PASTE_BYTES`] and cleaned as above. Ctrl+Z undoes, Ctrl+Y and Ctrl+Shift+Z redo.
//! * Shift+F10 opens the stock edit menu at the caret or the configured menu 16 logical pixels
//!   from the area's top and left edges. With `host`, the Menu key follows the same rule.
//! * Ctrl+F is answered [`Outcome::Find`]: the application opens its find bar, with
//!   [`TextArea::find_seed`] as the query if it likes. F3 and Shift+F3 go to the next and
//!   previous match of the query set with [`TextArea::set_find`] (and are the caller's when there
//!   is none). Escape is always the caller's: it closes the application's find bar (calling
//!   [`TextArea::clear_find`]) or its dialog.
//! * While an input method composes (a preedit is shown), Enter and Escape belong to it: they
//!   are taken and do nothing here.
//!
//! "Ctrl" above is [`Mods::ctrl`](crate::keys::Mods), the primary modifier, with the Windows and
//! Linux meanings. On a Mac the keys first go through [`crate::keys::text_key`], as the field's
//! do: Option+Left, Right, Backspace and Delete go by word, Command+Left and Right to the visual
//! line's ends, Command+Up and Down to the text's ends, and Control+A and Control+E to the
//! line's ends. So a Mac has no key that scrolls a line and leaves the caret.
//!
//! A read-only area moves, selects, copies and finds, and refuses every edit.
//!
//! # Context menus
//!
//! An application can register [`ContextMenu`] with [`TextArea::set_context_menu`] for later
//! openings. Sections can go on both sides of the six built-in edit commands. A section can
//! contain commands and parents with one level of children. Application commands, including
//! built-ins delegated with [`ContextMenu::report_edit`], return [`Outcome::AppMenu`].
//! Configured menus choose on primary release, Enter, Space or a label's access key. Use
//! [`TextArea::hit_test`] to look up the word under a right press before passing it in.
//! [`TextArea::open_context_menu_at`] opens or replaces the popup when the caller supplies
//! the point and selection.
//!
//! # Undo
//!
//! Each action is one step: typing in one place is one step until the caret moves, a line break
//! or another kind of edit comes, or a word starts after a space; runs of Backspace or of Delete
//! are joined the same way. Paste, cut, replace and replace all are one step each. The history is
//! bounded ([`MAX_UNDO_STEPS`], [`MAX_UNDO_BYTES`]); [`TextArea::set_text`] empties it.
//!
//! # Find
//!
//! The find model is here; the bar is the application's to draw, with its own field and
//! buttons, as every other bar in this toolkit is laid out by the application (a mail
//! composer puts it in its header, a settings page under the area). [`TextArea::set_find`]
//! takes the query and [`FindOptions`] (match case, whole word), finds every match and keeps them
//! up to date as the text changes; [`TextArea::find_next`] and [`TextArea::find_previous`]
//! select the next or previous match from the caret, wrapping at the ends, and
//! [`TextArea::find_status`] gives "3 of 17". Every match is drawn with
//! [`AreaColors::found`] behind it and the selected one with [`AreaColors::found_current`].
//! [`TextArea::replace`] and [`TextArea::replace_all`] are one undo step each. A query never
//! spans a line break: it is cut at its first one.
//!
//! # Input methods
//!
//! [`TextArea::set_preedit`] shows what an input method composes, drawn inline at the caret and
//! underlined, the input method's clause marked; [`TextArea::draw`] returns the caret's rectangle
//! (the input method's caret while composing; a selection stays marked, as what a commit
//! replaces) for [`Cx::set_ime_focus`](crate::host::Cx::set_ime_focus).
//! A commit ([`TextArea::commit_ime`]) inserts as typing does (an empty one leaves the text and
//! the selection alone); the hosted route drops the preedit
//! on [`Event::ImeDisabled`](crate::host::Event::ImeDisabled), when the area loses the keyboard,
//! and when the menu opens.
//!
//! # In a window of the host
//!
//! With the `host` feature, [`TextArea::on_event`] takes every event of the window, measured
//! with the window's own `Gfx`, and asks for only the area and the edit menu to be drawn again
//! (local damage), as [`FramedField::on_event`](crate::controls::FramedField::on_event) does;
//! [`TextArea::on_timer`] takes the named timer of a drag's edge scroll and the menu's submenu
//! delay. [`TextArea::route`] is the same routing with a caller's `Gfx`, clock and modifiers and
//! no window. Without the host, the plain calls ([`TextArea::press`], [`TextArea::key`], ...)
//! are the whole interface.
//!
//! # Accessibility
//!
//! [`crate::a11y::text_area`] (feature `a11y`) is the area's node: a multi-line text input whose
//! value is the text, as [`crate::a11y::text_input`] is a field's. The text ranges a screen
//! reader walks by line and word, and the caret's place in them, are left for roadmap K12.
//!
//! Deliberately not here: rich text (styles, links, pictures), a spelling checker's squiggles
//! (the caller has [`Painter::wavy_underline`](crate::gfx::Painter::wavy_underline) over
//! [`TextArea::range_rects`]), line numbers, syntax colours, bidi-aware visual caret movement
//! (Left and Right go in the text's order), overwrite mode, drag and drop of the selection,
//! a find that spans line breaks or uses patterns, and the frame, focus ring and find bar,
//! which are the application's.

use std::borrow::Cow;
use std::ops::Range;
use std::time::Duration;

use parley::Affinity;

use crate::anim::{Animator, AsId};
use crate::gfx::{Face, Rect, Rgb};
use crate::keys::KeyName;
use crate::menu::Look;
use crate::textfield::{EditLabels, Preedit};
use crate::theme::Palette;

mod buffer;
mod context;
mod draw;
mod edit;
mod find;
pub(crate) mod history;
mod hit_clip;
#[cfg(feature = "host")]
mod hosted;
mod input;
mod layout;
pub(crate) use layout::estimated_lines;
mod nav;
mod options;
mod pointer;
mod view;

use context::Popup;
pub use context::{ContextMenu, ContextSection};
pub use find::{FindOptions, FindStatus};
pub use history::{DropReason, MAX_UNDO_BYTES, MAX_UNDO_STEPS, StepId, UndoEvent};
pub use hit_clip::InputArea;
pub use options::CaretAnchor;

use buffer::Buffer;
use find::Finder;
use history::History;
use layout::{Measure, Scroll};
use pointer::PointerState;

/// The timer name a text area uses in a window of [`crate::host`] unless it is given one with
/// [`TextArea::timer_name`].
pub const TEXTAREA_TIMER: &str = "mdshared-ui.textarea";

/// The most bytes a paste reads from the clipboard. A longer clipboard text is not pasted at
/// all, as a field's paste refuses one past its own limit.
pub const MAX_PASTE_BYTES: usize = 4 << 20;

/// The tab width a new area has, in columns.
pub const DEFAULT_TAB_WIDTH: usize = 4;

/// The room kept free at the right of the text (and under it when lines do not wrap) for the
/// overlay scrollbar, logical px.
pub const GUTTER: f32 = 8.0;

/// What the Tab key does in a text area. The default is [`TabKey::Insert`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum TabKey {
    /// Insert a tab character.
    #[default]
    Insert,
    /// Insert spaces up to the next tab stop.
    Spaces,
    /// Leave Tab to the caller ([`Outcome::Unused`]), which moves the focus: a settings form,
    /// a dialog's prompt.
    MoveFocus,
}

/// Where an area is and how its text is drawn: the rectangle it is drawn in (the text and its
/// scrollbars, inside whatever frame the caller draws), the face, the size and the painter's
/// scale. Logical px. Give the same to every call between two draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub rect: Rect,
    pub face: Face,
    pub size: f32,
    pub scale: f32,
}

impl Area {
    pub fn new(rect: Rect, face: Face, size: f32, scale: f32) -> Area {
        Area {
            rect,
            face,
            size,
            scale,
        }
    }

    /// Whether the area can show text: a rectangle of finite, positive size (at least a gutter
    /// wide and tall), a positive size and a positive scale. Every call given an area that cannot
    /// does nothing to the view and answers no place.
    pub fn valid(&self) -> bool {
        let r = self.rect;
        [
            r.x,
            r.y,
            r.w,
            r.h,
            r.right(),
            r.bottom(),
            self.size * self.scale,
        ]
        .into_iter()
        .all(f32::is_finite)
            && r.w > GUTTER
            && r.h > 0.0
            && self.size > 0.0
            && self.scale > 0.0
    }
}

/// The colours an area is drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AreaColors {
    pub text: Rgb,
    pub placeholder: Rgb,
    /// Drawn at 0.35 alpha over the text's background, as a field's selection is.
    pub selection: Rgb,
    pub caret: Rgb,
    /// Behind every match of the find query.
    pub found: Rgb,
    /// Behind the match that is selected.
    pub found_current: Rgb,
}

impl AreaColors {
    /// The palette's text, muted, selection, text (the caret), find mark and current find mark.
    pub fn from_palette(pal: &Palette) -> AreaColors {
        AreaColors {
            text: pal.text,
            placeholder: pal.muted,
            selection: pal.selection,
            caret: pal.text,
            found: pal.find_mark,
            found_current: pal.find_current,
        }
    }
}

/// What an event did to an area. Match it with a `_` arm: more may be added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Outcome {
    /// Not the area's: a press elsewhere, a key it does not use (Escape, Shift+Tab, a
    /// shortcut, Tab with [`TabKey::MoveFocus`]). The caller handles it.
    Unused,
    /// Taken, and nothing drawn changed. Do not pass it on.
    Taken,
    /// Taken; the caret, selection, scroll or menu changed: draw again.
    Redraw,
    /// A press landed on the area: give it the keyboard, and draw again.
    Focus,
    /// The text changed: draw again, and act on the new text.
    Edited,
    /// Ctrl+F: the caller opens its find bar (seeded with [`TextArea::find_seed`] if it likes).
    Find,
    /// The context menu closed after choosing the application command with this id.
    AppMenu(u32),
}

impl Outcome {
    /// Whether the area took the event, so the caller does not pass it on.
    pub fn taken(self) -> bool {
        self != Outcome::Unused
    }

    /// Whether the area needs drawing again.
    pub fn redraw(self) -> bool {
        matches!(
            self,
            Outcome::Redraw
                | Outcome::Focus
                | Outcome::Edited
                | Outcome::Find
                | Outcome::AppMenu(_)
        )
    }
}

/// An item of the area's edit menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
}

/// A multi-line plain text area: see the [module](self).
pub struct TextArea {
    buf: Buffer,
    /// The caret and the other end of the selection, byte offsets on grapheme boundaries.
    caret: usize,
    anchor: usize,
    /// At a soft wrap, which of the two lines the caret is drawn on: `Upstream` is the end of
    /// the earlier one.
    affinity: Affinity,
    /// The x Up and Down keep, logical px from the text's left edge.
    goal: Option<f32>,
    preedit: Option<Preedit>,
    wrap: bool,
    tab_width: usize,
    tab_key: TabKey,
    /// The line height as a multiple of the size; 1.45 unless set.
    line: f32,
    /// The caret's height as a multiple of the size, when set; and where it stands.
    caret_factor: Option<f32>,
    caret_anchor: CaretAnchor,
    placeholder: String,
    read_only: bool,
    max_chars: Option<usize>,
    labels: Option<EditLabels>,
    undo_words: Option<(Cow<'static, str>, Cow<'static, str>)>,
    look: Option<Look>,
    timer: &'static str,
    history: History,
    finder: Finder,
    scroll: Scroll,
    /// The caret is to be brought into view at the next call that knows the geometry.
    reveal: bool,
    measure: Measure,
    pointer: PointerState,
    context_menu: Option<ContextMenu>,
    menu: Option<Popup>,
    /// The key that chose from a configured menu, held until the next fresh key-down.
    menu_choice_key: Option<KeyName>,
    /// A host timer was set and not yet cancelled or fired.
    #[cfg_attr(not(feature = "host"), allow(dead_code))]
    armed: bool,
    /// Set by every call that edits, moves the caret or changes the selection; taken by
    /// [`TextArea::blink_caret`].
    restart: bool,
}

impl Default for TextArea {
    fn default() -> TextArea {
        TextArea::new()
    }
}

impl TextArea {
    /// An empty, editable area that wraps, with tabs four columns wide, Tab inserting a tab,
    /// no placeholder, no maximum length, the English menu and [`TEXTAREA_TIMER`].
    pub fn new() -> TextArea {
        TextArea {
            buf: Buffer::default(),
            caret: 0,
            anchor: 0,
            affinity: Affinity::Downstream,
            goal: None,
            preedit: None,
            wrap: true,
            tab_width: DEFAULT_TAB_WIDTH,
            tab_key: TabKey::Insert,
            line: layout::LINE,
            caret_factor: None,
            caret_anchor: CaretAnchor::Centred,
            placeholder: String::new(),
            read_only: false,
            max_chars: None,
            labels: None,
            undo_words: None,
            look: None,
            timer: TEXTAREA_TIMER,
            history: History::default(),
            finder: Finder::default(),
            scroll: Scroll::default(),
            reveal: false,
            measure: Measure::default(),
            pointer: PointerState::default(),
            context_menu: None,
            menu: None,
            menu_choice_key: None,
            armed: false,
            restart: true,
        }
    }

    /// An area holding `text` ([`set_text`](Self::set_text)).
    pub fn with_text(text: &str) -> TextArea {
        let mut a = TextArea::new();
        a.set_text(text);
        a
    }

    /// The text, with `\n` line breaks.
    pub fn text(&self) -> &str {
        self.buf.text()
    }

    /// The number of chars in the text, kept as it changes (not counted again).
    pub fn char_count(&self) -> usize {
        self.buf.chars()
    }

    pub fn is_empty(&self) -> bool {
        self.buf.len() == 0
    }

    /// The number of paragraphs (one more than the number of line breaks).
    pub fn paragraphs(&self) -> usize {
        self.buf.paras()
    }

    /// Replaces the text (cleaned: see the [module](self)), caret at the start, nothing
    /// selected, the view at the top, the history and the preedit emptied. The find query stays,
    /// and its matches are found again. A held press ends, as it does after any change of the
    /// text: its drag was measured in the text that was there. The edit menu closes: its items
    /// were enabled for that text. A caller that redraws by parts takes
    /// [`edit_menu_bounds`](Self::edit_menu_bounds) first.
    pub fn set_text(&mut self, text: &str) {
        self.buf.set(buffer::clean(text));
        self.caret = 0;
        self.anchor = 0;
        self.affinity = Affinity::Downstream;
        self.goal = None;
        self.preedit = None;
        self.history.clear();
        self.pointer.cancel();
        self.menu = None;
        self.scroll = Scroll::default();
        self.measure.reset(self.buf.paras());
        self.finder.rescan(self.buf.text());
        self.restart = true;
    }

    /// The caret and the selection's other end, byte offsets.
    pub fn caret(&self) -> (usize, usize) {
        (self.caret, self.anchor)
    }

    pub fn has_selection(&self) -> bool {
        self.caret != self.anchor
    }

    /// The selected bytes, start first.
    pub fn selection(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    pub fn selected_text(&self) -> &str {
        &self.buf.text()[self.selection()]
    }

    /// Selects everything, the caret at the end.
    pub fn select_all(&mut self) {
        self.set_selection(0, self.buf.len());
    }

    /// Selects the bytes `range`, the caret at its end, and brings the caret into view at the
    /// next draw. Each end is brought into the text and back to a cluster boundary; a range that
    /// ends before it starts selects nothing at its start.
    pub fn select_range(&mut self, range: Range<usize>) {
        let start = self.buf.grapheme_floor(range.start);
        let end = self.buf.grapheme_floor(range.end).max(start);
        self.set_selection(start, end);
        self.reveal = true;
    }

    /// Places the caret at byte `at` (as [`select_range`](Self::select_range) with an empty
    /// range).
    pub fn set_caret(&mut self, at: usize) {
        self.select_range(at..at);
    }

    pub(crate) fn set_selection(&mut self, anchor: usize, caret: usize) {
        self.anchor = anchor;
        self.caret = caret;
        self.affinity = Affinity::Downstream;
        self.goal = None;
        self.restart = true;
        self.history.seal();
    }

    /// What an input method is composing, if anything.
    pub fn preedit(&self) -> Option<&Preedit> {
        self.preedit.as_ref()
    }

    /// Shows or clears what an input method is composing (a read-only area shows nothing).
    /// Invalid cursor offsets are dropped and an empty composition clears it. True when what is
    /// shown changed.
    pub fn set_preedit(&mut self, preedit: Option<Preedit>) -> bool {
        let preedit = preedit
            .and_then(|p| Preedit::new(p.text, p.cursor))
            .filter(|_| !self.read_only);
        let changed = self.preedit != preedit;
        self.restart |= changed;
        if changed {
            self.measure.forget_composed();
        }
        self.preedit = preedit;
        changed
    }

    /// Ends a composition with `text`: the preedit goes, and the text is inserted as typed text
    /// is. An empty commit, or one of only control characters, ends the composition and leaves
    /// the text and the selection alone. True when the text changed; a preedit can disappear
    /// even when this returns false.
    pub fn commit_ime(&mut self, text: &str) -> bool {
        self.preedit = None;
        self.type_text(text)
    }

    /// Whether there is a step to undo (false in a read-only area).
    pub fn can_undo(&self) -> bool {
        !self.read_only && self.history.can_undo()
    }

    /// Whether there is an undone step to redo (false in a read-only area).
    pub fn can_redo(&self) -> bool {
        !self.read_only && self.history.can_redo()
    }

    /// How many steps there are to undo.
    pub fn undo_steps(&self) -> usize {
        self.history.steps()
    }

    /// The same area with its undo reports on ([`set_undo_reports`](Self::set_undo_reports)).
    pub fn undo_reports(mut self, on: bool) -> TextArea {
        self.set_undo_reports(on);
        self
    }

    /// Turns the reports of what happens to undo steps on or off. Off by default. Ids are given
    /// and the heads answer either way; the reports only fill a queue that
    /// [`take_undo_events`](Self::take_undo_events) empties. Turning them off empties the
    /// queue; turning them on does not bring back what happened before.
    ///
    /// The queue is not bounded: while the reports are on, drain it after every call into the
    /// area, including `set_text`, which reports every step dropped.
    pub fn set_undo_reports(&mut self, on: bool) {
        self.history.set_reports(on);
    }

    /// Whether undo reports are on ([`set_undo_reports`](Self::set_undo_reports)).
    pub fn reports_undo(&self) -> bool {
        self.history.reports()
    }

    /// The undo events since the last call, in the order they happened, each reported once:
    /// [`UndoEvent::Started`] when an edit begins a step (a joined edit keeps its step's id),
    /// [`UndoEvent::Sealed`] once when a typing, Backspace or Delete run that could still be
    /// joined stops being joinable while it is the last step, [`UndoEvent::Undone`] and
    /// [`UndoEvent::Redone`] for every undo and redo (Ctrl+Z, Ctrl+Y, the menu or a call), and
    /// [`UndoEvent::Dropped`] with the [`DropReason`] for a step that left the history.
    /// Empty while the reports are off.
    ///
    /// Undoing the run still open reports `Undone` only, never `Sealed`. In this area a press,
    /// a key that moves the caret and `set_selection` seal; opening the edit menu by keyboard
    /// and [`cancel`](Self::cancel) do not, so the application calls
    /// [`end_undo_step`](Self::end_undo_step) itself after those and on losing focus.
    pub fn take_undo_events(&mut self) -> Vec<UndoEvent> {
        self.history.take_events()
    }

    /// The step [`undo`](Self::undo) would revert next, or `None` when [`can_undo`](Self::can_undo)
    /// is false (a read-only area included).
    pub fn undo_head(&self) -> Option<StepId> {
        self.can_undo().then(|| self.history.undo_head()).flatten()
    }

    /// The step [`redo`](Self::redo) would redo next, or `None` when
    /// [`can_redo`](Self::can_redo) is false.
    pub fn redo_head(&self) -> Option<StepId> {
        self.can_redo().then(|| self.history.redo_head()).flatten()
    }

    /// The step the next typing, Backspace or Delete may still join, if there is one: the last
    /// step when it is a run of typing, of Backspace or of Delete of one edit that nothing has
    /// ended. A paste, Enter, a replace, a menu item or [`insert`](Self::insert) is never open.
    /// `None` in a read-only area.
    pub fn open_undo_step(&self) -> Option<StepId> {
        if self.read_only {
            return None;
        }
        self.history.open_id()
    }

    /// Ends the run that edits could join, as moving the caret does: the next typing starts a
    /// step of its own. Returns the id of the run it closed, or `None` when none was open (then
    /// nothing is reported). The way to end a run after what does not end it by itself: the
    /// keyboard menu, a lost focus. It records nothing and changes no text. It does not look at
    /// read-only: [`open_undo_step`](Self::open_undo_step) hides a run in a read-only area, but
    /// this still closes it, returns its id and reports `Sealed`, so the run is not left open
    /// when the area is made editable again.
    pub fn end_undo_step(&mut self) -> Option<StepId> {
        let open = self.history.open_id();
        self.history.seal();
        open
    }

    /// The text to seed a find bar's query with on Ctrl+F: the selection when it is on one
    /// line, else nothing.
    pub fn find_seed(&self) -> Option<&str> {
        let s = self.selected_text();
        (!s.is_empty() && !s.contains('\n')).then_some(s)
    }

    /// Whether the caret is drawn now, for a caret that blinks at the system's rate: the
    /// `caret_on` of [`draw`](Self::draw). As
    /// [`TextField::blink_caret`](crate::textfield::TextField::blink_caret): false while the area
    /// is not `focused` and while a selection is shown (and then nothing is asked of `anim`,
    /// so there is no deadline); steadily true when `blink` is `None`; otherwise the blink named
    /// `id` of `anim`, started again, on, after every edit and caret move.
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
        if !focused || (self.has_selection() && self.preedit.is_none()) {
            return false;
        }
        match blink {
            Some(half) => anim.blink(id, half, half),
            None => true,
        }
    }
}

#[cfg(test)]
#[path = "textarea/buffer_tests.rs"]
mod buffer_tests;
#[cfg(test)]
#[path = "textarea/caret_tests.rs"]
mod caret_tests;
#[cfg(test)]
#[path = "textarea/context_tests.rs"]
mod context_tests;
#[cfg(test)]
#[path = "textarea/draw_tests.rs"]
mod draw_tests;
#[cfg(test)]
#[path = "textarea/edit_tests.rs"]
mod edit_tests;
#[cfg(test)]
#[path = "textarea/find_tests.rs"]
mod find_tests;
#[cfg(test)]
#[path = "textarea/fuzz_tests.rs"]
mod fuzz_tests;
#[cfg(test)]
#[path = "textarea/hc_tests.rs"]
mod hc_tests;
#[cfg(test)]
#[path = "textarea/hit_clip_tests.rs"]
mod hit_clip_tests;
#[cfg(all(test, feature = "host"))]
#[path = "textarea/undo_host_tests.rs"]
mod host;
#[cfg(all(test, feature = "host"))]
#[path = "textarea/hosted_tests.rs"]
mod hosted_tests;
#[cfg(test)]
#[path = "textarea/line_height_tests.rs"]
mod line_height_tests;
#[cfg(test)]
#[path = "textarea/nav_tests.rs"]
mod nav_tests;
#[cfg(test)]
#[path = "textarea/perf_tests.rs"]
mod perf_tests;
#[cfg(test)]
#[path = "textarea/pointer_tests.rs"]
mod pointer_tests;
#[cfg(test)]
#[path = "textarea/ranges_tests.rs"]
mod ranges_tests;
#[cfg(test)]
#[path = "textarea/test_util.rs"]
mod test_util;
#[cfg(test)]
#[path = "textarea/undo_steps_tests.rs"]
mod undo_steps_tests;
