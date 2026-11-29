//! Renaming an item in place: a text field laid over a row of a list or a cell of a grid,
//! which begins with the name's stem selected, commits on Enter, cancels on Escape or on a
//! press outside it, and refuses the names the system refuses.
//!
//! It is built from the toolkit's one editor: a [`TextField`] holds the text and a
//! [`FieldInput`] gives it the whole of a field's input (clicks, drags, double and triple
//! clicks, edge scrolling, the right-click edit menu, input methods). This module adds what a
//! rename is on top of that: what is selected first ([`stem`]), what ends it, and the check
//! of the name ([`check_name`], usable on its own).
//!
//! # Who owns what
//!
//! A [`Rename`] is one rename under way. The application makes one when the user asks to
//! rename (F2, a slow second click, a menu item), keeps it in an `Option` beside the list,
//! and drops it when the rename ends. While it exists it has the keyboard: the application
//! gives it every key and every pointer event before the list sees them, and acts on the
//! [`Outcome`]:
//!
//! * [`Outcome::Commit`]: the user asked for the name [`Rename::name`], and the system's
//!   rules allow it. The application renames the item and drops the `Rename`. When it has a
//!   reason of its own to refuse (the name is taken, the server said no), it calls
//!   [`Rename::refuse`] with the reason and keeps the `Rename`: the field stays open with
//!   the text as typed.
//! * [`Outcome::Cancel`]: drop the `Rename`; nothing is renamed. Enter with the name as it
//!   was is a cancel too, since there is nothing to rename.
//! * [`Outcome::Refused`]: the system's rules refuse the name. The field stays open and
//!   [`Rename::reason`] holds the reason in English; an application in another language
//!   words the [`Refusal`] itself and gives it to [`Rename::refuse`]. The reason goes away
//!   with the next edit.
//!
//! A press outside the field cancels, or commits when the application chose
//! [`Outside::Commit`]. Either way the press itself was not used: after dropping the
//! `Rename` the application may go on to handle it (select the row under it), as Explorer
//! does. Losing the window's focus ends a drag and closes the edit menu and does **not** end
//! the rename.
//!
//! # Where the field is
//!
//! Nothing here remembers a rectangle. Every call is given a [`Place`]: the field's frame
//! (the row's or cell's rectangle from [`Rows::rect`](crate::rows::Rows::rect) or
//! [`Grid::rect`](crate::grid::Grid::rect), or the part of it the name is drawn in), the
//! view it is clipped to (the list's area) and the painter's scale. Computed each frame, a
//! scrolled list moves the field with its row. A field scrolled out of the view stays open
//! and keeps the keyboard; it draws nothing there, and a press on the part of the window
//! where the hidden frame would be is a press outside.
//!
//! # Input methods
//!
//! In a window of [`crate::host`] (feature `host`), [`Rename::event`] takes every event and
//! routes the reduced key, text and preedit events as [`FieldInput::event`] does. The
//! application gives the caret rectangle [`draw`] returns to `Cx::set_ime_focus` while the
//! rename is open, and `None` (or the next editor's caret) when it ends. While an input
//! method is composing, Enter is left to it, and Escape drops the composition and not the
//! rename.
//!
//! Deliberately not here: the renaming itself and any look at the disk (a name already taken
//! is the application's check, through [`Rename::refuse`]); which item is being renamed (the
//! application's, beside the `Rename`); starting a rename from a slow second click (the
//! application's, with [`crate::clicks`]); moving to the next item with Tab (Tab comes back
//! [`Outcome::Unused`]); a path, or several names at once; and trimming or correcting the
//! name, which is committed exactly as typed.

use std::time::{Duration, Instant};

use crate::anim::{Animator, AsId};
use crate::cursor::Cursor;
use crate::gfx::{Face, Gfx, Painter, Rect};
use crate::keys::{KeyName, Mods};
use crate::textfield::{
    EditLabels, FieldArea, FieldColors, FieldHit, FieldInput, FieldOutcome, Preedit, TextField,
};
use crate::theme::Palette;

mod name;

pub use name::{MAX_NAME, Platform, Refusal, check_name, stem};

/// The size of the field's text unless [`Rename::text_size`] changes it, in logical px. The
/// same as a framed field's and a button's.
pub const TEXT: f32 = 13.0;

/// The room between the frame's left and right edges and the text, in logical px. A caller
/// whose row draws its label at `x` gives a frame that starts at `x - PAD`, and the name
/// does not move when the field opens.
pub const PAD: f32 = 6.0;

/// The corner radius of the frame, in logical px.
pub const RADIUS: f32 = 3.0;

/// The height of the reason's box drawn by [`draw_reason`], in logical px.
pub const REASON_H: f32 = 24.0;

/// The name of the host timer a [`Rename`] sets unless it is given one with
/// [`Rename::timer_name`].
pub const RENAME_TIMER: &str = "mdshared-ui.rename";

/// What a new rename field selects. Match it with a `_` arm: more may be added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Select {
    /// The name's [`stem`]: a file's name without its last extension.
    Stem,
    /// The whole name: a folder, a mail folder, a label, anything whose dots are not an
    /// extension's.
    All,
}

/// What a press outside the field does. Match it with a `_` arm: more may be added.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Outside {
    /// The rename is cancelled.
    #[default]
    Cancel,
    /// The name is committed as Enter commits it. A name the system refuses keeps the field
    /// open with its reason.
    Commit,
}

/// What an event did to a rename. Match it with a `_` arm: more may be added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Outcome {
    /// The event was not the field's (a move with nothing held, Tab, a function key, a
    /// shortcut): the application handles it as it would without the field.
    Unused,
    /// The field took the event and nothing it draws changed. Do not pass it on.
    Taken,
    /// The field took the event and its caret, selection, scroll, menu or reason changed:
    /// draw again.
    Redraw,
    /// The text changed: draw again. The reason of an earlier refusal is gone.
    Edited,
    /// The user committed [`Rename::name`] and the system's rules allow it: rename the item
    /// and drop the `Rename`, or call [`Rename::refuse`] and keep it.
    Commit,
    /// The user gave up, or committed the name unchanged: drop the `Rename`.
    Cancel,
    /// The user committed a name the system's rules refuse. The field stays open and
    /// [`Rename::reason`] says why: draw again.
    Refused(Refusal),
}

impl Outcome {
    /// Whether the field took the event, so the application does not pass it on. A
    /// [`Commit`](Outcome::Commit) or [`Cancel`](Outcome::Cancel) that came from a press
    /// outside the field is the one exception the application may make: the press can go on
    /// to the list once the `Rename` is dropped.
    pub fn taken(self) -> bool {
        self != Outcome::Unused
    }

    /// Whether the window needs drawing again: everything but
    /// [`Unused`](Outcome::Unused) and [`Taken`](Outcome::Taken).
    pub fn redraw(self) -> bool {
        !matches!(self, Outcome::Unused | Outcome::Taken)
    }

    /// Whether the rename is over and the application drops the `Rename`:
    /// [`Cancel`](Outcome::Cancel), or [`Commit`](Outcome::Commit) unless the application
    /// refuses the name itself.
    pub fn ended(self) -> bool {
        matches!(self, Outcome::Commit | Outcome::Cancel)
    }
}

/// Where a rename field is in this frame: see the [module](self).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    frame: Rect,
    view: Rect,
    scale: f32,
}

impl Place {
    /// `frame` is the field's box, usually a row's or a cell's rectangle; `view` is the area
    /// the list is drawn in, which clips the field; `scale` is the painter's. All in logical
    /// px, in the coordinates of the pointer events.
    pub fn new(frame: Rect, view: Rect, scale: f32) -> Place {
        Place { frame, view, scale }
    }

    /// A field that nothing clips: the view is the frame.
    pub fn unclipped(frame: Rect, scale: f32) -> Place {
        Place::new(frame, frame, scale)
    }

    /// The frame, as given.
    pub fn frame(&self) -> Rect {
        self.frame
    }

    /// The view, as given.
    pub fn view(&self) -> Rect {
        self.view
    }

    /// The scale, as given.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// The part of the frame inside the view, which is what shows and what takes presses.
    /// `None` when the field is scrolled out of the view, and for a frame or a view that is
    /// empty or not made of numbers.
    pub fn visible(&self) -> Option<Rect> {
        if !(sane(self.frame) && sane(self.view)) {
            return None;
        }
        let x = self.frame.x.max(self.view.x);
        let y = self.frame.y.max(self.view.y);
        let right = self.frame.right().min(self.view.right());
        let bottom = self.frame.bottom().min(self.view.bottom());
        (right > x && bottom > y).then(|| Rect::new(x, y, right - x, bottom - y))
    }

    /// Whether `at` is on the field: inside the frame and inside the view. Nothing contains a
    /// point that is not made of numbers.
    pub fn contains(&self, at: (f32, f32)) -> bool {
        at.0.is_finite()
            && at.1.is_finite()
            && self.visible().is_some_and(|r| r.contains(at.0, at.1))
    }
}

/// One rename under way: see the [module](self).
pub struct Rename {
    field: TextField,
    input: FieldInput,
    /// The name the field opened with, as the field holds it.
    original: String,
    platform: Platform,
    outside: Outside,
    size: f32,
    reason: Option<String>,
}

impl Rename {
    /// A field holding `name` with the part `select` asks for selected and the caret at its
    /// end, checked by the rules of the platform the program was built for, cancelled by a
    /// press outside. The field holds one line: a line break or a tab in `name` becomes a
    /// space and other control characters are dropped, as [`TextField::set_text`] does.
    pub fn new(name: &str, select: Select) -> Rename {
        let mut field = TextField::new();
        field.set_text(name);
        match select {
            Select::All => field.select_all(),
            Select::Stem => {
                let range = stem(field.text());
                field.select_range(range);
            }
        }
        Rename {
            original: field.text().to_owned(),
            field,
            input: FieldInput::new().timer_name(RENAME_TIMER),
            platform: Platform::HOST,
            outside: Outside::Cancel,
            size: TEXT,
            reason: None,
        }
    }

    /// The same rename checked by `platform`'s rules: for a name that will live on another
    /// system (a mail folder on a server, a file on a remote disk).
    pub fn platform(mut self, platform: Platform) -> Rename {
        self.platform = platform;
        self
    }

    /// The same rename with a press outside the field doing `outside`.
    pub fn outside(mut self, outside: Outside) -> Rename {
        self.outside = outside;
        self
    }

    /// The same rename with its text `size` logical px high, to match the row's label. A
    /// size that is not a positive number is ignored.
    pub fn text_size(mut self, size: f32) -> Rename {
        if size.is_finite() && size > 0.0 {
            self.size = size;
        }
        self
    }

    /// The same rename with its edit menu worded by `labels`.
    pub fn labels(mut self, labels: EditLabels) -> Rename {
        self.input.set_labels(labels);
        self
    }

    /// The same rename with its host timer called `name` instead of [`RENAME_TIMER`].
    pub fn timer_name(mut self, name: &'static str) -> Rename {
        self.input = self.input.timer_name(name);
        self
    }

    /// The same rename with this double-click time and distance instead of the system's, as
    /// [`FieldInput::timing`] takes them.
    pub fn timing(mut self, interval: Duration, slop: (f32, f32)) -> Rename {
        self.input = self.input.timing(interval, slop);
        self
    }

    /// The name as it is typed now.
    pub fn name(&self) -> &str {
        self.field.text()
    }

    /// The name the field opened with.
    pub fn original(&self) -> &str {
        &self.original
    }

    /// The field that holds the text, for its caret, selection and preedit.
    pub fn field(&self) -> &TextField {
        &self.field
    }

    /// The field, to change the text or the selection directly, or to ask for its caret's
    /// blink ([`TextField::blink_caret`]).
    pub fn field_mut(&mut self) -> &mut TextField {
        &mut self.field
    }

    /// The size of the text, in logical px.
    pub fn size(&self) -> f32 {
        self.size
    }

    /// Whether the right-click edit menu is open. Draw it last with
    /// [`draw_menu`](Self::draw_menu).
    pub fn menu_open(&self) -> bool {
        self.input.menu_open()
    }

    /// Whether the system's rules allow the name as it is typed now: [`check_name`] by the
    /// rename's platform. For a caller that shows the reason while the user types.
    pub fn check(&self) -> Result<(), Refusal> {
        check_name(self.field.text(), self.platform)
    }

    /// Why the last commit was refused, until the next edit; `None` when nothing was.
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    /// Refuses the name for the application's own `reason` (the name is taken), or words the
    /// system's refusal in the application's language. The field stays open, and the reason
    /// shows until the next edit.
    pub fn refuse(&mut self, reason: impl Into<String>) {
        self.reason = Some(reason.into());
    }

    /// Removes the reason; true when there was one (draw again).
    pub fn clear_reason(&mut self) -> bool {
        self.reason.take().is_some()
    }

    /// Where the text is drawn in `frame`: [`PAD`] in from its left and right edges.
    pub fn text_rect(&self, frame: Rect) -> Rect {
        Rect::new(
            frame.x + PAD,
            frame.y,
            (frame.w - 2.0 * PAD).max(0.0),
            frame.h,
        )
    }

    /// The frame and the text's geometry at `place`, as [`FieldInput`] takes them.
    pub fn area(&self, place: Place) -> FieldArea {
        FieldArea::new(
            place.frame,
            FieldHit {
                area: self.text_rect(place.frame),
                face: Face::Ui,
                size: self.size,
                scale: place.scale,
            },
        )
    }

    /// The area an event is routed with: the field's own, or one that contains nothing when
    /// the event is a press that is not on the visible field (so the input ends its drag
    /// and its run of clicks and takes nothing). An open menu is given the field's own area;
    /// it takes the press before the area is looked at.
    fn area_for_press(&self, place: Place, at: (f32, f32)) -> FieldArea {
        if self.input.menu_open() || place.contains(at) {
            self.area(place)
        } else {
            self.nowhere(place)
        }
    }

    /// What Enter does: [`Outcome::Cancel`] when the name is as it was,
    /// [`Outcome::Refused`] (with [`reason`](Self::reason) set) when the system's rules
    /// refuse it, else [`Outcome::Commit`]. Public for a caller that commits from elsewhere
    /// (a Tab that goes on to the next item, a button).
    pub fn submit(&mut self) -> Outcome {
        if self.field.text() == self.original {
            return Outcome::Cancel;
        }
        match self.check() {
            Ok(()) => Outcome::Commit,
            Err(refusal) => {
                self.reason = Some(refusal.message());
                Outcome::Refused(refusal)
            }
        }
    }

    /// A primary (left) press at `at`. On the field it places the caret or selects, as
    /// [`FieldInput::press`] does. In the open edit menu it chooses an item, and outside the
    /// menu it closes the menu and does nothing else. Outside the field it does what
    /// [`Outside`] says: [`Outcome::Cancel`], or [`submit`](Self::submit). A point that is
    /// not made of numbers is [`Outcome::Unused`].
    pub fn press(
        &mut self,
        gfx: &mut Gfx,
        place: Place,
        at: (f32, f32),
        mods: Mods,
        now: Instant,
    ) -> Outcome {
        if !finite(at) {
            return Outcome::Unused;
        }
        let area = self.area_for_press(place, at);
        let out = self.input.press(&mut self.field, gfx, area, at, mods, now);
        self.after_press(out)
    }

    /// A secondary (right) press at `at`: on the field it opens the edit menu, as
    /// [`FieldInput::secondary_press`] does; with the menu open and the press outside the
    /// field it closes the menu; otherwise outside the field it does what [`Outside`] says.
    pub fn secondary_press(
        &mut self,
        gfx: &mut Gfx,
        place: Place,
        at: (f32, f32),
        now: Instant,
    ) -> Outcome {
        if !finite(at) {
            return Outcome::Unused;
        }
        let area = if place.contains(at) {
            self.area(place)
        } else {
            self.nowhere(place)
        };
        let out = self
            .input
            .secondary_press(&mut self.field, gfx, area, at, now);
        self.after_press(out)
    }

    /// A press of any other button (middle, back, forward) at `at`: it closes an open menu;
    /// otherwise on the field it is taken and does nothing, and outside the field it does
    /// what [`Outside`] says.
    pub fn other_press(&mut self, place: Place, at: (f32, f32)) -> Outcome {
        if !finite(at) {
            return Outcome::Unused;
        }
        match self.input.other_press(at) {
            FieldOutcome::Unused if place.contains(at) => Outcome::Taken,
            out => self.after_press(out),
        }
    }

    /// The outcome of a press the input was given: its own when it took the press (the
    /// field or the menu), else the press was outside the field.
    fn after_press(&mut self, out: FieldOutcome) -> Outcome {
        if out.taken() {
            return self.map(out);
        }
        match self.outside {
            Outside::Cancel => Outcome::Cancel,
            Outside::Commit => self.submit(),
        }
    }

    /// The pointer moved to `at`: a held press extends the selection, an open menu lights
    /// its rows; with neither, [`Outcome::Unused`].
    pub fn pointer_move(
        &mut self,
        gfx: &mut Gfx,
        place: Place,
        at: (f32, f32),
        now: Instant,
    ) -> Outcome {
        let area = self.area(place);
        let out = self.input.pointer_move(&mut self.field, gfx, area, at, now);
        self.map(out)
    }

    /// The primary button went up at `at`: ends a held press, as [`FieldInput::release`]
    /// does.
    pub fn release(
        &mut self,
        gfx: &mut Gfx,
        place: Place,
        at: (f32, f32),
        now: Instant,
    ) -> Outcome {
        let area = self.area(place);
        let out = self.input.release(&mut self.field, gfx, area, at, now);
        self.map(out)
    }

    /// The wheel turned by `dy` with the pointer at `at`: an open edit menu takes it. With no
    /// menu it is [`Outcome::Unused`]: the application scrolls its list, and the field moves
    /// with its row.
    pub fn wheel(&mut self, at: (f32, f32), dy: f32) -> Outcome {
        let out = self.input.wheel(at, dy);
        self.map(out)
    }

    /// A key. An open edit menu takes every key. The editing keys edit the field. Enter is
    /// [`submit`](Self::submit) and Escape is [`Outcome::Cancel`], both without Ctrl or Alt;
    /// while an input method is composing, Enter is taken and does nothing, and Escape drops
    /// the composition from the field (the caller cancels the input method's own, as
    /// [`Rename::event`] does). Up, Down, Page Up and Page Down are taken and do nothing, so
    /// the list under the field does not move its cursor. Tab, the function keys and
    /// shortcuts come back [`Outcome::Unused`].
    ///
    /// A key held from before the field opened repeats: a caller that has the event's repeat
    /// flag does not pass a repeated Enter or Escape ([`Rename::event`] does not).
    pub fn key(
        &mut self,
        gfx: &mut Gfx,
        place: Place,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
    ) -> Outcome {
        let area = self.area(place);
        let out = self.input.key(&mut self.field, gfx, area, key, mods, typed);
        if out.taken() {
            return self.map(out);
        }
        self.own_key(key, mods)
    }

    /// The keys that are the rename's and not the field's.
    fn own_key(&mut self, key: &KeyName, mods: Mods) -> Outcome {
        if mods.ctrl || mods.alt || mods.control {
            return Outcome::Unused;
        }
        let composing = self.field.preedit().is_some();
        match key {
            KeyName::Enter if composing => Outcome::Taken,
            KeyName::Enter => self.submit(),
            KeyName::Escape if composing => {
                self.field.set_preedit(None);
                Outcome::Redraw
            }
            KeyName::Escape => Outcome::Cancel,
            KeyName::Up | KeyName::Down | KeyName::PageUp | KeyName::PageDown => Outcome::Taken,
            _ => Outcome::Unused,
        }
    }

    /// Text an input method committed.
    pub fn text(&mut self, text: &str) -> Outcome {
        let out = self.input.text(&mut self.field, text);
        self.map(out)
    }

    /// What an input method is composing.
    pub fn preedit(&mut self, preedit: Option<Preedit>) -> Outcome {
        let out = self.input.preedit(&mut self.field, preedit);
        self.map(out)
    }

    /// The window lost the keyboard or a held press ([`FieldInput::cancel`]): ends a drag and
    /// closes the edit menu. The rename stays open with its text and selection. True when a
    /// menu was closed (draw again).
    pub fn focus_lost(&mut self) -> bool {
        self.input.cancel()
    }

    /// When [`tick`](Self::tick) is due: the edge scroll of a drag, or the menu's delay.
    /// `None` while there is nothing to wait for.
    pub fn deadline(&self) -> Option<Instant> {
        self.input.deadline()
    }

    /// Does what was due at `now`, as [`FieldInput::tick`] does.
    pub fn tick(&mut self, gfx: &mut Gfx, place: Place, now: Instant) -> Outcome {
        let area = self.area(place);
        let out = self.input.tick(&mut self.field, gfx, area, now);
        self.map(out)
    }

    /// The cursor to show at `at`: the arrow while the menu is open, the I-beam over the
    /// visible field and anywhere during a drag, and `None` (the caller's choice) elsewhere.
    pub fn cursor_at(&self, place: Place, at: (f32, f32)) -> Option<Cursor> {
        if self.input.menu_open() {
            Some(Cursor::Default)
        } else if self.input.is_dragging() || place.contains(at) {
            Some(Cursor::Text)
        } else {
            None
        }
    }

    /// Places the open edit menu inside `window` and draws it. Call it last, after
    /// everything else in the window, as [`FieldInput::draw_menu`] asks.
    pub fn draw_menu(&mut self, p: &mut Painter, pal: &Palette, window: Rect) {
        self.input.draw_menu(p, pal, window);
    }

    /// A rectangle covering the open edit menu and its shadow, for a caller that draws only
    /// what changed ([`FieldInput::edit_menu_bounds`]).
    pub fn edit_menu_bounds(&self) -> Option<Rect> {
        self.input.edit_menu_bounds()
    }

    /// An area nothing is in.
    fn nowhere(&self, place: Place) -> FieldArea {
        FieldArea::text_only(FieldHit {
            area: Rect::default(),
            face: Face::Ui,
            size: self.size,
            scale: place.scale,
        })
    }

    fn map(&mut self, out: FieldOutcome) -> Outcome {
        match out {
            FieldOutcome::Unused => Outcome::Unused,
            FieldOutcome::Taken => Outcome::Taken,
            FieldOutcome::Edited => {
                self.reason = None;
                Outcome::Edited
            }
            // `Redraw`, `Focus` (the field has the keyboard already) and whatever is added.
            _ => Outcome::Redraw,
        }
    }
}

#[cfg(feature = "host")]
mod hosted {
    use super::*;
    use crate::host::{Button, Cx, Event};

    impl Rename {
        /// Routes one event of a [`crate::host`] window, as [`FieldInput::event`] does for a
        /// field that has the keyboard, with the rename's own endings on top: Enter, Escape
        /// and a press outside. It asks for a redraw itself and keeps its timer
        /// ([`RENAME_TIMER`]), whose coming the application passes to
        /// [`timer_fired`](Self::timer_fired).
        ///
        /// Give it every event before the application's own handling while the rename is
        /// open, and stop when the outcome is [`taken`](Outcome::taken). A lost focus, a
        /// lost press and a scale change come back [`Outcome::Unused`] and do not end the
        /// rename. A repeated Enter or Escape (a key held from before) is taken and does
        /// nothing. When Escape drops a composition, the input method's own is cancelled
        /// too (`Cx::cancel_ime_composition`).
        pub fn event<M: 'static>(
            &mut self,
            cx: &mut Cx<'_, M>,
            gfx: &mut Gfx,
            place: Place,
            event: &Event,
        ) -> Outcome {
            let composing = self.field.preedit().is_some();
            let (out, redraw) =
                self.route(gfx, place, cx.ime_managed(), cx.mods(), cx.now(), event);
            self.input.apply_timer(cx);
            if composing
                && self.field.preedit().is_none()
                && matches!(event, Event::Key(k) if k.name == Some(KeyName::Escape))
            {
                cx.cancel_ime_composition();
            }
            if redraw || out.redraw() {
                cx.request_redraw_all();
            }
            out
        }

        /// Passes on `App::timer_fired`: when `name` is the rename's timer, does what was
        /// due and returns [`Outcome::Redraw`] or [`Outcome::Taken`]; any other name is
        /// [`Outcome::Unused`].
        pub fn timer_fired<M: 'static>(
            &mut self,
            cx: &mut Cx<'_, M>,
            gfx: &mut Gfx,
            place: Place,
            name: &str,
        ) -> Outcome {
            let area = self.area(place);
            let out = self.input.timer_fired(cx, &mut self.field, gfx, area, name);
            self.map(out)
        }

        /// The host route without a window, with the caller's clock and modifiers and
        /// whether the host manages the input method. The flag asks for a redraw on an
        /// event that is otherwise unused (a menu closed by a lost focus).
        pub(crate) fn route(
            &mut self,
            gfx: &mut Gfx,
            place: Place,
            managed: bool,
            mods: Mods,
            now: Instant,
            event: &Event,
        ) -> (Outcome, bool) {
            let mut press = false;
            let area = match *event {
                Event::Press { x, y, button, .. } => {
                    if !finite((x, y)) {
                        return (Outcome::Unused, false);
                    }
                    press = true;
                    if button == Button::Left {
                        self.area_for_press(place, (x, y))
                    } else if place.contains((x, y)) {
                        self.area(place)
                    } else {
                        self.nowhere(place)
                    }
                }
                _ => self.area(place),
            };
            if let Event::Key(k) = event
                && k.repeat
                && !self.input.menu_open()
                && matches!(k.name, Some(KeyName::Enter | KeyName::Escape))
            {
                return (Outcome::Taken, false);
            }
            let (out, redraw) =
                self.input
                    .route_for(managed, &mut self.field, gfx, area, true, mods, now, event);
            if press {
                let on_field =
                    matches!(*event, Event::Press { x, y, .. } if place.contains((x, y)));
                let out = match out {
                    // A middle or side button on the field: nothing to do, and not the list's.
                    FieldOutcome::Unused if on_field => Outcome::Taken,
                    out => self.after_press(out),
                };
                return (out, redraw);
            }
            if !out.taken()
                && let Event::Key(k) = event
                && let Some(name) = &k.name
            {
                return (self.own_key(name, k.mods), redraw);
            }
            (self.map(out), redraw)
        }
    }
}

/// Draws the field at `place`: the frame in the palette's field colour with an accent edge
/// (the error ink while there is a [`reason`](Rename::reason)), the text with its selection,
/// and the caret when `caret_on`. Everything is clipped to the place's view, so a field
/// scrolled half out is cut and one scrolled out draws nothing. The selection shows whether
/// or not the window has the keyboard; pass `caret_on` false while it does not.
///
/// Returns the caret's rectangle (whether or not the blink shows it, and also while it is
/// outside the view) for `Cx::set_ime_focus`, or `None` when the frame or the view is not
/// made of numbers and nothing was drawn. The model's text is not changed; the field
/// scrolls sideways to keep its caret in view, as [`TextField::draw`] does.
pub fn draw(
    p: &mut Painter,
    pal: &Palette,
    place: Place,
    rename: &mut Rename,
    caret_on: bool,
) -> Option<Rect> {
    if !(sane(place.frame) && sane(place.view)) {
        return None;
    }
    let old = p.clip(place.view);
    let edge = if rename.reason.is_some() {
        error_ink(pal)
    } else {
        pal.accent
    };
    p.frame(place.frame, RADIUS, pal.field, edge);
    let colors = FieldColors {
        text: pal.text,
        placeholder: pal.muted,
        selection: pal.selection,
        caret: pal.text,
    };
    let area = rename.text_rect(place.frame);
    let size = rename.size;
    let caret = rename
        .field
        .draw_with_caret(p, area, Face::Ui, size, &colors, "", true, caret_on);
    p.restore(old);
    Some(caret)
}

/// [`draw`] with a caret that blinks at the system's rate: `caret_on` is
/// [`TextField::blink_caret`] of the same `anim`, `id` and `blink`, with `focused` the
/// window having the keyboard.
#[allow(clippy::too_many_arguments)] // drawing call: a place, the model and its blink
pub fn draw_blinking(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    blink: Option<Duration>,
    place: Place,
    rename: &mut Rename,
    focused: bool,
) -> Option<Rect> {
    let caret_on = rename.field.blink_caret(anim, id, blink, focused);
    draw(p, pal, place, rename, caret_on)
}

/// Draws the [`reason`](Rename::reason) in a small box under the field (above it when there
/// is no room under it in `window`), in the error ink, kept inside `window`. It is not
/// clipped to the place's view, since it lies over the rows next to the field: call it after
/// the list is drawn. Nothing is drawn, and `None` returned, when there is no reason or the
/// field is scrolled out of its view; otherwise the box's rectangle, for a caller that draws
/// only what changed.
pub fn draw_reason(
    p: &mut Painter,
    pal: &Palette,
    place: Place,
    rename: &Rename,
    window: Rect,
) -> Option<Rect> {
    let reason = rename.reason.as_deref()?;
    place.visible()?;
    if !sane(window) {
        return None;
    }
    let ink = error_ink(pal);
    let pad = 8.0;
    let room = (window.w - 2.0 * pad).max(0.0);
    let w = (p.measure(Face::Ui, 12.0, reason).min(room) + 2.0 * pad).min(window.w);
    let frame = place.frame;
    let x = frame.x.min(window.right() - w).max(window.x);
    let under = frame.bottom() + 2.0;
    let y = if under + REASON_H <= window.bottom() {
        under
    } else {
        (frame.y - 2.0 - REASON_H).max(window.y)
    };
    let r = Rect::new(x, y, w, REASON_H);
    p.frame(r, RADIUS, pal.popup, ink);
    p.text(
        Face::Ui,
        12.0,
        r.x + pad,
        r.cy(),
        reason,
        ink,
        w - 2.0 * pad,
    );
    Some(r)
}

/// The ink of a refused name's frame and reason, as a framed field's error has it.
fn error_ink(pal: &Palette) -> crate::gfx::Rgb {
    let hc = crate::controls::button::high_contrast(pal, false);
    crate::controls::field::error_ink(pal, hc)
}

fn finite(at: (f32, f32)) -> bool {
    at.0.is_finite() && at.1.is_finite()
}

/// Whether a rectangle can hold anything: every number finite and both sides positive.
fn sane(r: Rect) -> bool {
    [r.x, r.y, r.w, r.h, r.right(), r.bottom()]
        .into_iter()
        .all(f32::is_finite)
        && r.w > 0.0
        && r.h > 0.0
}

#[cfg(test)]
mod tests;

#[cfg(all(test, feature = "host"))]
mod host_tests;
