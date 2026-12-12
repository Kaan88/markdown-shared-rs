//! A framed single-line text field, built on [`crate::textfield::TextField`]: the box, an
//! optional leading icon, a clear button while there is text, and an error state with a message
//! under the box. It owns the text, the caret and the selection through the field; the caller
//! owns the keyboard and the focus, as it does for the field itself.
//!
//! The caller passes every key to [`FramedField::key`] while the field has the focus: the editing
//! keys go to the [`TextField`], and Escape may clear the whole text when the caller has turned
//! that on ([`FramedField::set_escape_clears`]). It passes presses inside the box to
//! [`FramedField::press`] and the matching button-up to [`FramedField::release`], which is what
//! empties the field when the pointer is still on the clear button; a press dragged off the
//! button and let go anywhere else clears nothing. It keeps the focus on the field in either
//! case: nothing here moves the focus, so clearing a field never hands the keyboard away.
//!
//! For shaped pointer selection and an edit menu, keep a [`crate::textfield::FieldInput`] beside
//! the field. Give it [`FramedField::input_area`] and `field_mut()`. Give an open edit menu
//! first refusal; otherwise a primary press that hits the clear button belongs to the frame,
//! not to text input. With `host`, `FramedField::input_event` does this routing for you, and
//! `FramedField::on_event` and `on_timer` do it with the window's own `Gfx` (`Cx::gfx`), so the
//! application keeps no second one.
//!
//! Escape is **off** by default because it already means "close" in this toolkit's dialogs,
//! dropdowns, colour picker and command palette; a search field that wants Windows' clear-on-
//! Escape turns it on and an empty field's Escape still reaches the caller.
//!
//! # The error band
//!
//! [`FramedField::height`] is [`HEIGHT`] while there is no message and [`HEIGHT`] + [`ERROR_H`]
//! while there is one, and the message is drawn **outside** the box, in that band under it. A
//! caller that lays out the rows below the field should therefore either use `field.height()`
//! every frame (the rows below move when the message comes and goes, as WinUI's do) or always
//! reserve `HEIGHT + ERROR_H` whether or not there is a message (nothing moves; the band is
//! empty until an error fills it). Drawing with a rectangle shorter than `HEIGHT` still works;
//! the message is not cut to `r`.
//!
//! # Input methods
//!
//! Clearing drops a preedit the input method was composing over the text (the field keeps none,
//! and its caret and selection move to the start). This model never talks to the window system,
//! so it cannot tell the input method; the application that sees [`Outcome::Cleared`] or a clear
//! on release should reset its own composition (winit's IME state) the way it does when it
//! cancels a composition.
//!
//! # The caret's blink
//!
//! The field keeps no time. [`draw_blinking`] draws with an
//! [`Animator`]'s blink. None of it needs the window host's `Cx`: an
//! `Animator` is an ordinary value, and [`TextField::blink_caret`] turns it into the `caret_on`
//! that [`draw`] takes, so drawing code can be handed that `bool` by its caller. With an
//! animator of your own:
//!
//! ```
//! use std::time::{Duration, Instant};
//! use mdshared_ui::anim::Animator;
//! use mdshared_ui::controls::field::FramedField;
//!
//! let mut field = FramedField::new();
//! let mut anim = Animator::new();
//! // Read these two from the system, and again when the window gets the keyboard:
//! // `platform::motion_reduced()` and `platform::caret_blink_time()`, which is `None` when
//! // the system says the caret does not blink.
//! anim.set_system_reduced(false);
//! let blink = Some(Duration::from_millis(530));
//!
//! // One frame, at a time the caller read. `focused`: the field and its window have the keyboard.
//! let now = Instant::now();
//! anim.begin_frame(now);
//! let caret_on = field.field_mut().blink_caret(&mut anim, "email", blink, true);
//! // ... controls::field::draw(p, pal, r, &mut field, look, caret_on) ...
//! let next = anim.end_frame();
//!
//! assert!(caret_on, "a blink starts with the caret shown");
//! // Wait until `next` (`ControlFlow::WaitUntil`), then draw again as above: the caret has
//! // turned over. `None` means there is nothing to wake for.
//! assert_eq!(next, Some(now + Duration::from_millis(530)));
//! ```
//!
//! * The deadline is [`end_frame`](crate::anim::Animator::end_frame)'s, so there is one after
//!   each frame drawn this way. Redraw after an edit, as ever, and take the new deadline.
//! * Typing, deleting, moving the caret (by key or pointer) and changing the selection start
//!   the blink again with the caret shown, at the next frame.
//! * Ask in every frame the animator begins, as long as the field has the keyboard (or call
//!   [`keep`](crate::anim::Animator::keep) for its name): a name a frame does not ask for is
//!   forgotten, and the blink then starts again.
//! * No deadline, and no caret, while the field is not focused or shows a selection; no
//!   deadline and a steady caret when `blink` is `None` or motion is reduced.
//! * In a window of `host` (feature `host`), use the window's animator (`Cx::anim`) in
//!   `App::draw`: the host sets it up and wakes at its deadline, so nothing is waited for by
//!   hand. Take the `bool` there and hand it to whatever draws the field.
//!
//! Deliberately not here: a clock or a timer for the blink (above), the clipboard's contents
//! (the field reads it when `clipboard` is true, as it always has), an input method's preedit
//! (the field has it), the label or name above the box (the caller's), and the accessible nodes,
//! which the caller builds with [`crate::a11y::text_input`] and [`crate::a11y::button`]. The
//! opt-in underline edge ([`FramedField::with_underline_edge`]) has no hover edge and no
//! animated underline: the frame is the same at rest and under the pointer, and the focus
//! underline appears at once, as the default focus edge does.

use crate::anim::{Animator, AsId};
use crate::gfx::{Face, Painter, Rect, Rgb, mix};
use crate::glyph;
use crate::infobar::DARK_ERROR_INK;
use crate::keys::{KeyName, Mods};
use crate::textfield::{FieldArea, FieldColors, FieldHit, TextField};
use crate::theme::Palette;
use std::time::Duration;

/// The height of the box, in logical px. The error message adds [`ERROR_H`] under it.
pub const HEIGHT: f32 = 32.0;

/// The band an error message takes under the box, in logical px. [`FramedField::height`] adds it
/// only when there is a message, so a caller can lay out the rows below either way.
pub const ERROR_H: f32 = 18.0;

/// The room a leading icon takes at the left of the box, in logical px.
pub const ICON_W: f32 = 30.0;

/// The side of the clear button's square, in logical px. It is [`CLEAR_PAD`] from the right
/// edge, vertically centred.
pub const CLEAR: f32 = 22.0;

/// The room between the clear button and the box's right edge, in logical px.
pub const CLEAR_PAD: f32 = 4.0;

/// The room left of the text, and right of it when the field has no icon, in logical px. The
/// clear button's room is reserved whether or not it shows, so the text does not shift when the
/// first character is typed.
pub const PAD: f32 = 10.0;

/// The corner radius of the frame, in logical px.
pub const RADIUS: f32 = 5.0;

/// The height of a field with round ends ([`FramedField::with_round_ends`]), in logical px.
pub const PILL_HEIGHT: f32 = 40.0;

/// How far a field with round ends draws its icon, clear button and text in from the ends,
/// in logical px, so they sit inside the curve.
pub const PILL_INSET: f32 = 8.0;

/// The size of the text, in logical px. The same as a button's label.
pub const TEXT: f32 = 13.0;

/// The size of the error message, in logical px.
pub const ERROR_TEXT: f32 = 12.0;

/// What a press inside the box hit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    /// The point is off the box (the error message's band is not the box).
    Outside,
    /// The text area: route the press to [`crate::textfield::FieldInput`].
    Text,
    /// The clear button: it is held, and the text is still there. Pass the button-up to
    /// [`FramedField::release`]; one that lands on the button empties the text, and one anywhere
    /// else does nothing. Draw the button pressed while it is held.
    Clear,
}

/// What a key did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    /// Not this field's key (Enter, Tab, Up, Down, a shortcut, or Escape with nothing to clear):
    /// the caller's.
    Unused,
    /// An editing key; `true` when the text changed, `false` when only the caret or the selection
    /// moved.
    Used(bool),
    /// Escape cleared the text ([`FramedField::set_escape_clears`]).
    Cleared,
}

/// A framed text field: the [`TextField`] that holds the text, an optional leading icon, a
/// placeholder and an error message. The icon is a path from [`crate::glyph`].
#[derive(Clone, Default)]
pub struct FramedField {
    field: TextField,
    icon: Option<&'static str>,
    /// The face the text is drawn and measured in; `None` is [`Face::Ui`].
    face: Option<Face>,
    placeholder: String,
    error: Option<String>,
    escape_clears: bool,
    /// A press that began on the clear button is held; its release decides.
    clear_held: bool,
    /// The opt-in underline edge: see [`FramedField::with_underline_edge`].
    underline_edge: bool,
    /// The opt-in quiet edge: see [`FramedField::with_quiet_edge`].
    quiet_edge: bool,
    /// The opt-in pill shape: see [`FramedField::with_round_ends`].
    round_ends: bool,
    /// The opt-in room kept at the right: see [`FramedField::with_trailing_room`].
    trailing_room: f32,
}

/// Lets go of a press the window lost: [`cancel_press`](Self::cancel_press).
impl crate::press::LetGo for FramedField {
    fn let_go(&mut self) -> bool {
        self.cancel_press()
    }
}

impl FramedField {
    /// An empty field with no icon, no placeholder, no error, and Escape left to the caller.
    pub fn new() -> FramedField {
        FramedField::default()
    }

    /// The same field with `icon` (a path from [`crate::glyph`]) before the text.
    pub fn with_icon(mut self, icon: &'static str) -> FramedField {
        self.icon = Some(icon);
        self
    }

    /// The same field with its text and placeholder drawn in `face` (for a Subject line,
    /// [`Face::Semibold`]) instead of [`Face::Ui`]. The size does not change, so the field's
    /// height does not either. Opt-in: a field that never calls this draws as it always did.
    pub fn with_face(mut self, face: Face) -> FramedField {
        self.face = Some(face);
        self
    }

    /// The face the text is drawn in: [`Face::Ui`] unless [`with_face`](Self::with_face) said
    /// otherwise.
    pub fn face(&self) -> Face {
        self.face.unwrap_or(Face::Ui)
    }

    /// The same field with `text` drawn, in the placeholder colour, while the text is empty.
    pub fn with_placeholder(mut self, text: impl Into<String>) -> FramedField {
        self.placeholder = text.into();
        self
    }

    /// The same field drawn with the underline edge (the Fluent text-box pattern), off by
    /// default so a field that does not ask draws as it always did.
    ///
    /// At rest the frame is the palette's `line` all round, and the 3:1 contrast that WCAG 1.4.11
    /// asks of a control's edge is carried by a 1 px line along the bottom in the mix of the line
    /// and the text that the default frame uses all round. Focused, the sides and top stay the
    /// `line` and only the bottom turns the accent: the frame's device pixel and 2 logical px
    /// inside it,
    /// as deep as the bottom line the default look drew before focus G. An error, a disabled field and a
    /// high-contrast palette draw exactly as without it.
    pub fn with_underline_edge(mut self) -> FramedField {
        self.underline_edge = true;
        self
    }

    /// Turns the underline edge of [`FramedField::with_underline_edge`] on or off.
    pub fn set_underline_edge(&mut self, on: bool) {
        self.underline_edge = on;
    }

    /// Whether the field is drawn with the underline edge.
    pub fn underline_edge(&self) -> bool {
        self.underline_edge
    }

    /// The same field with a quiet resting edge: the palette's `line` itself, where the default
    /// is a mix of the line and the text that is kept at 3:1 against the field. Off by default,
    /// so a field that does not ask draws as it always did.
    ///
    /// Only the edge at rest changes: a focused field, an error, a disabled field and a
    /// high-contrast palette draw as they do without it. With
    /// [`with_underline_edge`](Self::with_underline_edge) the bottom line at rest is the
    /// `line` too. The quieter edge is below the 3:1 that WCAG 1.4.11 asks of a control's edge;
    /// it is for a field whose place the page already shows (a search box in a list's header).
    pub fn with_quiet_edge(mut self) -> FramedField {
        self.quiet_edge = true;
        self
    }

    /// The same field as a pill: the ends are half circles ([`PILL_HEIGHT`] tall, so a 20 px
    /// radius), the icon, the text and the clear button sit [`PILL_INSET`] in from them, and
    /// [`height`](Self::height) answers [`PILL_HEIGHT`]. Off by default, so a field that does not
    /// ask draws as it always did.
    ///
    /// The frame, the focus glow and the clear button's hover fill follow the curve; the error
    /// state and the high-contrast edge are as without it. The underline edge
    /// ([`with_underline_edge`](Self::with_underline_edge)) is ignored by a pill: the whole
    /// frame is drawn. The caller still passes the rectangle: a rectangle of another height gets
    /// half that height for its radius.
    pub fn with_round_ends(mut self) -> FramedField {
        self.round_ends = true;
        self
    }

    /// Turns the pill of [`FramedField::with_round_ends`] on or off.
    pub fn set_round_ends(&mut self, on: bool) {
        self.round_ends = on;
    }

    /// Whether the field is drawn with round ends.
    pub fn round_ends(&self) -> bool {
        self.round_ends
    }

    /// The same field with `room` logical px kept free at the right end, for something the
    /// caller draws there (the keycaps of a shortcut such as Ctrl K). The text stops short of the
    /// room and the clear button sits left of it; [`trailing_rect`](Self::trailing_rect) says
    /// where it is. The room is also kept while the field has text. Nothing is drawn in it here.
    /// A value that is not a number or is negative is 0, which is the default.
    pub fn with_trailing_room(mut self, room: f32) -> FramedField {
        self.set_trailing_room(room);
        self
    }

    /// Sets the room of [`FramedField::with_trailing_room`].
    pub fn set_trailing_room(&mut self, room: f32) {
        self.trailing_room = if room.is_finite() && room > 0.0 {
            room
        } else {
            0.0
        };
    }

    /// The room kept free at the right end, in logical px; 0 by default.
    pub fn trailing_room(&self) -> f32 {
        self.trailing_room
    }

    /// The room [`with_trailing_room`](Self::with_trailing_room) keeps, inside `r`: as high as
    /// `r`, the room wide and as far in from the right edge as the clear button is. `None` when
    /// there is no room. The caller draws its keycaps in it.
    pub fn trailing_rect(&self, r: Rect) -> Option<Rect> {
        (self.trailing_room > 0.0).then(|| {
            let right = r.right() - self.end_pad(r);
            Rect::new(
                (right - self.trailing_room).max(r.x),
                r.y,
                self.trailing_room.min(r.w),
                r.h,
            )
        })
    }

    /// The room between the clear button and the right edge: [`CLEAR_PAD`], and in a pill the
    /// distance that centres the button in the curve.
    fn end_pad(&self, r: Rect) -> f32 {
        if self.round_ends {
            ((r.h - CLEAR) / 2.0).max(CLEAR_PAD)
        } else {
            CLEAR_PAD
        }
    }

    /// The corner radius of the frame in `r`.
    fn radius(&self, r: Rect) -> f32 {
        if self.round_ends {
            (r.h / 2.0).min(r.w / 2.0)
        } else {
            RADIUS
        }
    }

    /// Turns on undo and redo in the field's [`TextField`] ([`TextField::set_undo`]): Ctrl+Z
    /// undoes and Ctrl+Y or Ctrl+Shift+Z redo, through [`FramedField::key`] as
    /// [`Outcome::Used`]. Off by default, when those keys stay [`Outcome::Unused`]. The same as
    /// `field_mut().set_undo(true)`.
    pub fn with_undo(mut self) -> FramedField {
        self.field.set_undo(true);
        self
    }

    /// Turns on the undo reports of the field's [`TextField`] ([`TextField::set_undo_reports`]);
    /// the field's `take_undo_events` then lists what happens to its steps. Off by default. The
    /// same as `field_mut().set_undo_reports(true)`. It does not turn undo on: see
    /// [`FramedField::with_undo`].
    pub fn with_undo_reports(mut self) -> FramedField {
        self.field.set_undo_reports(true);
        self
    }

    /// Turns the quiet edge of [`FramedField::with_quiet_edge`] on or off.
    pub fn set_quiet_edge(&mut self, on: bool) {
        self.quiet_edge = on;
    }

    /// Whether the field is drawn with the quiet edge.
    pub fn quiet_edge(&self) -> bool {
        self.quiet_edge
    }

    /// The text the field holds.
    pub fn text(&self) -> &str {
        self.field.text()
    }

    /// The field the text is kept in, for its caret, selection, preedit and secret flag.
    pub fn field(&self) -> &TextField {
        &self.field
    }

    /// The field, to change the text, the caret or the secret flag directly.
    pub fn field_mut(&mut self) -> &mut TextField {
        &mut self.field
    }

    /// Whether there is no text (so there is no clear button and the placeholder shows).
    pub fn is_empty(&self) -> bool {
        self.field.is_empty()
    }

    /// Empties the text, as the clear button does, and drops a preedit with it (see the module's
    /// note on input methods). `true` when there was text. A held clear button is let go.
    pub fn clear(&mut self) -> bool {
        let had = !self.field.is_empty();
        self.clear_held = false;
        self.field.clear();
        had
    }

    /// Whether a press began on the clear button and has not been let go: draw the button
    /// pressed, and pass the button-up to [`FramedField::release`].
    pub fn clear_held(&self) -> bool {
        self.clear_held
    }

    /// The icon before the text, if any.
    pub fn icon(&self) -> Option<&'static str> {
        self.icon
    }

    /// The placeholder drawn while the field is empty.
    pub fn placeholder(&self) -> &str {
        &self.placeholder
    }

    /// Sets the placeholder drawn while the field is empty.
    pub fn set_placeholder(&mut self, text: impl Into<String>) {
        self.placeholder = text.into();
    }

    /// The error message shown under the box, if any.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Sets the error message shown under the box. An error turns the frame the danger colour and
    /// draws the message under it, in the band [`FramedField::height`] makes room for.
    pub fn set_error(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
    }

    /// Removes the error message, and the band under the box with it.
    pub fn clear_error(&mut self) {
        self.error = None;
    }

    /// Whether Escape clears the text; off by default (see the module doc).
    pub fn escape_clears(&self) -> bool {
        self.escape_clears
    }

    /// Turns Escape into "clear this field" (and leaves it to the caller when the field is
    /// already empty). Off by default because Escape closes dialogs and popups in this toolkit.
    pub fn set_escape_clears(&mut self, on: bool) {
        self.escape_clears = on;
    }

    /// The height the field wants: [`HEIGHT`] ([`PILL_HEIGHT`] with round ends), plus [`ERROR_H`] when there is an error message.
    /// See the module's note on the error band for how to lay out around it.
    pub fn height(&self) -> f32 {
        let base = if self.round_ends { PILL_HEIGHT } else { HEIGHT };
        base + if self.error.is_some() { ERROR_H } else { 0.0 }
    }

    /// Where the leading icon is drawn: [`ICON_W`] wide at the left of `r`, or `None` when the
    /// field has no icon.
    pub fn icon_rect(&self, r: Rect) -> Option<Rect> {
        let inset = if self.round_ends { PILL_INSET } else { 0.0 };
        self.icon
            .map(|_| Rect::new(r.x + inset, r.y, ICON_W.min(r.w), r.h))
    }

    /// Where the text is drawn: beside the icon (or at [`PAD`] from the left) and short of the
    /// clear button's reserved room at the right. The same rectangle whether or not there is
    /// text, so the text does not shift when the clear button appears or goes.
    pub fn text_rect(&self, r: Rect) -> Rect {
        let inset = if self.round_ends { PILL_INSET } else { 0.0 };
        let left = inset + if self.icon.is_some() { ICON_W } else { PAD };
        let right = PAD + CLEAR + self.end_pad(r) + self.trailing_room;
        Rect::new(r.x + left, r.y, (r.w - left - right).max(0.0), r.h)
    }

    /// The frame and shaped text geometry for [`crate::textfield::FieldInput`], with `scale`
    /// from the painter. A press on the leading icon or in the padding can place the caret.
    /// The caller gives an open edit menu first refusal and intercepts a primary press on the
    /// clear button before sending other presses to text input.
    pub fn input_area(&self, r: Rect, scale: f32) -> FieldArea {
        let r = if super::sane(r) { r } else { Rect::default() };
        FieldArea::new(
            r,
            FieldHit {
                area: self.text_rect(r),
                face: self.face(),
                size: TEXT,
                scale,
            },
        )
    }

    #[cfg(any(test, feature = "host"))]
    fn primary_input_area(&mut self, r: Rect, scale: f32, at: (f32, f32)) -> FieldArea {
        if self.press(r, at.0, at.1) == Hit::Clear {
            // Send an outside press to text input, so it also stops any drag or click count.
            self.input_area(Rect::default(), scale)
        } else {
            self.input_area(r, scale)
        }
    }

    /// The clear button's square, or `None` while the field is empty (it is not drawn then). The
    /// caller still leaves it out of its hits while the field is drawn disabled.
    pub fn clear_rect(&self, r: Rect) -> Option<Rect> {
        (!self.field.is_empty()).then(|| {
            Rect::new(
                r.right() - self.end_pad(r) - self.trailing_room - CLEAR,
                r.cy() - CLEAR / 2.0,
                CLEAR,
                CLEAR,
            )
        })
    }

    /// The band the error message is drawn in, under `r`, or `None` when there is no message.
    pub fn error_rect(&self, r: Rect) -> Option<Rect> {
        self.error
            .as_ref()
            .map(|_| Rect::new(r.x, r.bottom(), r.w, ERROR_H))
    }

    /// Everything [`draw`] can paint for a field in `r`: the box, and the error band under it
    /// while there is a message ([`error_rect`](Self::error_rect)). `None` when `r` cannot be
    /// drawn (a side that is not a positive number), since `draw` paints nothing then. The
    /// rectangle to redraw after a change to the field alone.
    pub fn damage_rect(&self, r: Rect) -> Option<Rect> {
        if !sane(r) {
            return None;
        }
        let band = if self.error.is_some() { ERROR_H } else { 0.0 };
        Some(Rect::new(r.x, r.y, r.w, r.h + band))
    }

    /// A press at `x`, `y` inside the box: on the clear button it is held and answers
    /// [`Hit::Clear`] (the text is still there until [`FramedField::release`]); elsewhere inside
    /// the box it answers [`Hit::Text`], and the caller routes the press to
    /// [`crate::textfield::FieldInput::press`] with [`Self::input_area`]. Off the box it answers
    /// [`Hit::Outside`] and changes nothing. The caller keeps
    /// the focus on the field for all three.
    pub fn press(&mut self, r: Rect, x: f32, y: f32) -> Hit {
        self.clear_held = false;
        if !r.contains(x, y) {
            return Hit::Outside;
        }
        if let Some(c) = self.clear_rect(r)
            && c.contains(x, y)
        {
            self.clear_held = true;
            return Hit::Clear;
        }
        Hit::Text
    }

    /// The button-up after [`FramedField::press`]: when the press began on the clear button and
    /// this point is still on it, the text is emptied and `true` is answered. A release anywhere
    /// else, including off the button after a drag, clears nothing and answers `false`.
    pub fn release(&mut self, r: Rect, x: f32, y: f32) -> bool {
        let over = self.clear_held && self.clear_rect(r).is_some_and(|c| c.contains(x, y));
        self.clear_held = false;
        if over {
            self.field.clear();
        }
        over
    }

    /// Lets go of the clear button without clearing, for example after a lost window focus.
    /// Returns whether a press had been held so the caller knows if it needs to redraw.
    ///
    /// One call lets go of every such widget: this is the widget's
    /// [`press::LetGo`](crate::press::LetGo), for the list an application gives
    /// [`press::let_go_all`](crate::press::let_go_all) on a lost press, a lost keyboard and a
    /// change of scale.
    pub fn cancel_press(&mut self) -> bool {
        std::mem::take(&mut self.clear_held)
    }

    /// A key press; `typed` is the text the key event produced. Editing keys go to the
    /// [`TextField`] (`clipboard` lets Ctrl+C, Ctrl+X and Ctrl+V read and write the clipboard, as
    /// the field does). Escape clears the text when [`FramedField::set_escape_clears`] is on and
    /// there is text; with an empty field it is [`Outcome::Unused`], so the caller's own Escape
    /// still works. `repeat` is the event's repeat flag: a held Escape clears once, and every
    /// repeat is ignored (holding Backspace keeps deleting, since that is the field's own key).
    /// Everything the field does not take is [`Outcome::Unused`].
    pub fn key(
        &mut self,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        clipboard: bool,
        repeat: bool,
    ) -> Outcome {
        if self.escape_clears
            && !repeat
            && !mods.ctrl
            && !mods.alt
            && !mods.control
            && *key == KeyName::Escape
        {
            return if self.clear() {
                Outcome::Cleared
            } else {
                Outcome::Unused
            };
        }
        match self.field.handle_key(key, mods, typed, clipboard) {
            Some(changed) => Outcome::Used(changed),
            None => Outcome::Unused,
        }
    }
}

#[cfg(feature = "host")]
impl FramedField {
    /// Routes a host event through the framed field and its companion text input. The edit
    /// menu gets events before the clear button. A clear press requests focus on the text
    /// field, and releasing over it changes the text without handing away that focus.
    ///
    /// Call for each event while the field is enabled, stopping when it takes the event.
    /// Give it `Focus(false)` or `PressLost` to drop a hold. `focused` is the field's
    /// own keyboard focus, not merely whether the window has focus. Pass the input's named
    /// timer to [`crate::textfield::FieldInput::timer_fired`] with [`Self::input_area`],
    /// and draw its edit menu after the other controls. After a clear, reset the window's IME
    /// composition if it was composing text; this model only drops its own preedit.
    pub fn input_event<M: 'static>(
        &mut self,
        cx: &mut crate::host::Cx<'_, M>,
        input: &mut crate::textfield::FieldInput,
        gfx: &mut crate::gfx::Gfx,
        r: Rect,
        focused: bool,
        event: &crate::host::Event,
    ) -> crate::textfield::FieldOutcome {
        let (outcome, redraw) = self.route(
            input,
            gfx,
            r,
            cx.scale(),
            focused,
            cx.mods(),
            cx.now(),
            event,
        );
        input.apply_timer(cx);
        if redraw || outcome.redraw() {
            cx.request_redraw_all();
        }
        outcome
    }

    /// [`input_event`](Self::input_event) measured with the window's own
    /// [`Gfx`](crate::gfx::Gfx) ([`Cx::gfx`](crate::host::Cx::gfx)), so the application keeps
    /// no second one and the text is hit where it was drawn, and drawn again only where it
    /// changed. The same routing and timer as `input_event`.
    ///
    /// **What it redraws.** Not the whole window, as `input_event` does, but only what the field
    /// draws: the box `r` with the error band under it ([`damage_rect`](Self::damage_rect)),
    /// plus the open edit menu where it was before the event and where it is after, so a menu
    /// that closed or moved is cleared from its old place. A keystroke or a caret move at 4K
    /// repaints a field, not a screen. The one exception is a menu that has just opened: it is
    /// placed when [`FieldInput::draw_menu`](crate::textfield::FieldInput::draw_menu) draws it,
    /// in the area the application gives there, so until then nobody knows where it will be
    /// and the whole window is asked for, once per opening.
    ///
    /// What the application changes in answer (a list filtered on
    /// [`Edited`](crate::textfield::FieldOutcome::Edited), another control losing the focus on
    /// [`Focus`](crate::textfield::FieldOutcome::Focus)) is the application's to redraw.
    ///
    /// **Before the first draw.** A field that has the keyboard but has not been drawn yet (a
    /// sign-in dialog that has just opened, and a user already typing) must still be given its
    /// events: pass [`Rect::default`] for `r`, and do not skip the field because no draw has
    /// recorded its rectangle. Keys, typing, committed text, paste and Escape are applied as
    /// they are to a drawn field and are there when it draws; a change asks for the whole window
    /// to be drawn, since there is no rectangle to ask for. Pointer events find nothing to hit
    /// and come back [`FieldOutcome::Unused`](crate::textfield::FieldOutcome::Unused). With the
    /// host's input method ([`Cx::set_ime_focus`](crate::host::Cx::set_ime_focus)), give the
    /// caret's place again once the first draw has made it known.
    ///
    /// Outside an event (during [`App::draw`](crate::host::App::draw), where the host lends no
    /// `Gfx`) it does nothing and answers
    /// [`FieldOutcome::Unused`](crate::textfield::FieldOutcome::Unused).
    pub fn on_event<M: 'static>(
        &mut self,
        cx: &mut crate::host::Cx<'_, M>,
        input: &mut crate::textfield::FieldInput,
        r: Rect,
        focused: bool,
        event: &crate::host::Event,
    ) -> crate::textfield::FieldOutcome {
        let (scale, mods, now) = (cx.scale(), cx.mods(), cx.now());
        let Some(gfx) = cx.gfx() else {
            return crate::textfield::FieldOutcome::Unused;
        };
        let before = input.edit_menu_bounds();
        let (outcome, redraw) = self.route(input, gfx, r, scale, focused, mods, now, event);
        input.apply_timer(cx);
        self.damage(input, r, before, redraw || outcome.redraw())
            .ask(cx);
        outcome
    }

    /// Passes on [`App::timer_fired`](crate::host::App::timer_fired) to the companion input
    /// with this field's [`input_area`](Self::input_area) in `r`, measured with the window's
    /// own `Gfx`, and redraws only what [`on_event`](Self::on_event) would. The timer is the
    /// input's ([`FieldInput::timer_name`](crate::textfield::FieldInput::timer_name)).
    /// [`FieldOutcome::Unused`](crate::textfield::FieldOutcome::Unused) for any other timer's
    /// name, and during a draw.
    pub fn on_timer<M: 'static>(
        &mut self,
        cx: &mut crate::host::Cx<'_, M>,
        input: &mut crate::textfield::FieldInput,
        r: Rect,
        name: &str,
    ) -> crate::textfield::FieldOutcome {
        let (scale, now) = (cx.scale(), cx.now());
        let Some(gfx) = cx.gfx() else {
            return crate::textfield::FieldOutcome::Unused;
        };
        let before = input.edit_menu_bounds();
        let area = self.input_area(r, scale);
        let outcome = input.fire_named(&mut self.field, gfx, area, name, now);
        if outcome.taken() {
            input.apply_timer(cx);
        }
        self.damage(input, r, before, outcome.redraw()).ask(cx);
        outcome
    }

    /// The host route without a window, with the caller's clock, scale and modifiers. The
    /// extra redraw flag covers a dropped hold or closed menu on an otherwise unused event.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn route(
        &mut self,
        input: &mut crate::textfield::FieldInput,
        gfx: &mut crate::gfx::Gfx,
        r: Rect,
        scale: f32,
        focused: bool,
        mods: Mods,
        now: std::time::Instant,
        event: &crate::host::Event,
    ) -> (crate::textfield::FieldOutcome, bool) {
        use crate::host::{Button, Event};
        use crate::textfield::FieldOutcome;

        let mut redraw = matches!(event, Event::Press { button, .. } if *button != Button::Left)
            && self.cancel_press();
        let area = match *event {
            Event::Press {
                x,
                y,
                button: Button::Left,
                ..
            } if !input.menu_open() => self.primary_input_area(r, scale, (x, y)),
            _ => self.input_area(r, scale),
        };
        let (outcome, text_redraw) =
            input.route(&mut self.field, gfx, area, focused, mods, now, event);
        redraw |= text_redraw;
        redraw |= input.menu_open() && self.cancel_press();
        if outcome.taken() {
            return (outcome, redraw);
        }
        let outcome = match event {
            Event::Press {
                button: Button::Left,
                ..
            } if self.clear_held => FieldOutcome::Focus,
            Event::Release {
                x,
                y,
                button: Button::Left,
            } if self.clear_held => {
                if self.release(r, *x, *y) {
                    FieldOutcome::Edited
                } else {
                    FieldOutcome::Redraw
                }
            }
            Event::Key(k) if focused && k.name == Some(KeyName::Escape) => {
                if self.key(&KeyName::Escape, k.mods, None, false, k.repeat) == Outcome::Cleared {
                    FieldOutcome::Edited
                } else {
                    FieldOutcome::Unused
                }
            }
            Event::Focus(false) | Event::PressLost { .. } | Event::Scale(_) => {
                redraw |= self.cancel_press();
                FieldOutcome::Unused
            }
            _ => FieldOutcome::Unused,
        };
        (outcome, redraw)
    }

    /// What [`on_event`](Self::on_event) asks to be drawn again after an event that may have
    /// changed the field (`changed`), given the edit menu's bounds before it (`before`,
    /// [`FieldInput::edit_menu_bounds`](crate::textfield::FieldInput::edit_menu_bounds)).
    /// A menu that opened, closed or moved counts as a change even when `changed` is false.
    pub(crate) fn damage(
        &self,
        input: &crate::textfield::FieldInput,
        r: Rect,
        before: Option<Rect>,
        changed: bool,
    ) -> Damage {
        let after = input.edit_menu_bounds();
        if input.menu_open() && after.is_none() {
            // Opened and not placed yet: it is placed where the application draws it.
            return Damage::All;
        }
        if !changed && before == after {
            return Damage::Nothing;
        }
        if changed && self.damage_rect(r).is_none() {
            // The field changed and nobody has said where it is (not drawn yet).
            return Damage::All;
        }
        Damage::Rects([self.damage_rect(r), before, after])
    }
}

/// What a hosted framed field asks the host to draw again.
#[cfg(feature = "host")]
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Damage {
    /// Nothing it draws changed.
    Nothing,
    /// These rectangles: the field's, and the edit menu's before and after the event.
    Rects([Option<Rect>; 3]),
    /// The whole window (an edit menu not placed yet, or a field that changed and has no
    /// rectangle to ask for).
    All,
}

#[cfg(feature = "host")]
impl Damage {
    pub(crate) fn ask<M: 'static>(self, cx: &mut crate::host::Cx<'_, M>) {
        match self {
            Damage::Nothing => {}
            Damage::Rects(rects) => {
                for r in rects.into_iter().flatten() {
                    cx.request_redraw(r);
                }
            }
            Damage::All => cx.request_redraw_all(),
        }
    }
}

/// How a framed field is drawn just now, from the caller's own state.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Look {
    /// The keyboard is on it: the frame turns the accent colour and a 2 px inner glow of it
    /// follows the rounded corners (a thicker line along the bottom edge only, with [`FramedField::with_underline_edge`]). A disabled
    /// field shows nothing of it.
    pub focused: bool,
    /// It cannot be used: the frame is the palette's line, the text and icon are faint, and the
    /// clear button is not drawn.
    pub disabled: bool,
    /// The pointer is over the clear button, or it is held: it takes the hover fill and the
    /// text colour.
    pub hovered_clear: bool,
    /// A press on the clear button is held: the deeper fill. See [`FramedField::clear_held`].
    pub pressed_clear: bool,
    /// The palette is a high-contrast one (the host's `Cx::high_contrast`, or
    /// [`crate::platform::system_high_contrast`]), so the resting edge is the palette's `line`
    /// itself rather than a mix of it and the text, as [`crate::infobar`] takes the system's
    /// colours under high contrast. The toolkit's two high-contrast palettes are recognised by
    /// identity without it.
    pub high_contrast: bool,
}

/// A field frame for editable text, a drop-down, or another input that shares their look.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum FrameStyle {
    /// Use the widget's existing frame.
    #[default]
    Toolkit,
    /// A darkened well, an outline and a 3 px accent halo at 32% while focused.
    /// The number is the logical corner radius.
    Outlined(f32),
    /// A filled face with no resting outline, a hover outline and a 2 px accent ring
    /// while focused. The number is the logical corner radius.
    SoftFilled(f32),
}

/// The state of a field's frame, separate from the contents and any trailing buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameState {
    /// The pointer is over the field, or its choices are open.
    pub hovered: bool,
    /// The field has focus.
    pub focused: bool,
    /// The field cannot be used. Its frame has neither hover nor focus feedback.
    pub disabled: bool,
    /// The palette comes from a system high-contrast theme.
    pub high_contrast: bool,
}

/// Draws just the face and frame. The caller draws the contents and uses the same `r` for
/// hits. The focused ring can extend up to 3 logical pixels outside `r`. An invalid
/// rectangle draws nothing. A negative or non-finite radius is square.
pub fn draw_frame(p: &mut Painter, pal: &Palette, r: Rect, style: FrameStyle, state: FrameState) {
    paint_frame(p, pal, r, style, state, None);
}

fn paint_frame(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    style: FrameStyle,
    state: FrameState,
    error: Option<Rgb>,
) {
    if !sane(r) {
        return;
    }
    let radius = match style {
        FrameStyle::Toolkit => RADIUS,
        FrameStyle::Outlined(radius) | FrameStyle::SoftFilled(radius) => radius,
    };
    let radius = if radius.is_finite() {
        radius.clamp(0.0, r.w.min(r.h) / 2.0)
    } else {
        0.0
    };
    let hc = super::button::high_contrast(pal, state.high_contrast);
    let active = state.focused && !state.disabled;
    let accent = error.unwrap_or(pal.accent);
    let soft = matches!(style, FrameStyle::SoftFilled(_)) && !hc;
    let fill = if soft && !state.disabled {
        if active {
            mix(pal.hover, pal.accent, 0.08)
        } else {
            pal.hover
        }
    } else {
        pal.field
    };
    let line = if hc || state.disabled {
        pal.line
    } else {
        let t = if state.hovered && style != FrameStyle::Toolkit {
            0.46
        } else {
            0.30
        };
        crate::tokens::legible(mix(pal.line, pal.text, t), fill, 3.0)
    };
    if style == FrameStyle::Toolkit {
        p.frame(r, radius, fill, if active { accent } else { line });
        if active {
            focus_glow_round(p, r, radius, accent, hc);
        }
        return;
    }
    if active {
        let (width, alpha) = if hc || soft { (2.0, 1.0) } else { (3.0, 0.32) };
        let ring = r.inset(-width / 2.0);
        p.stroke_path(
            &crate::focus::rounded_rect(ring, radius + width / 2.0),
            width,
            accent,
            alpha,
        );
    }
    if soft && !state.disabled && ((!state.hovered && error.is_none()) || active) {
        p.rbox(r, radius, fill);
    } else {
        let edge = if state.disabled {
            line
        } else if active {
            accent
        } else {
            error.unwrap_or(line)
        };
        p.frame(r, radius, fill, edge);
    }
}

/// The ink an error's message, glyph and frame are drawn in: `danger`, except on a dark palette
/// that is not high contrast, where [`DARK_ERROR_INK`] is used as [`crate::infobar`] does
/// (the palette's `danger` is the close button's hover fill and reads at less than 3:1 on a
/// dark surface).
pub(crate) fn error_ink(pal: &Palette, high_contrast: bool) -> Rgb {
    if pal.dark && !high_contrast {
        DARK_ERROR_INK
    } else {
        pal.danger
    }
}

/// The focus mark of a framed box: a 2 px glow just inside the frame, in `edge` at a quarter of
/// its strength, following the rounded corners. The caller draws the frame first (a focused box
/// has the accent, or the error ink, for its 1 px edge) and calls this over it. Nothing is
/// painted outside `r`. A box 4 px or less either way gets none. With `high_contrast` the 2 px
/// are solid (full strength) so the mark is as strong as the old bottom bar was.
pub(crate) fn focus_glow(p: &mut Painter, r: Rect, edge: Rgb, high_contrast: bool) {
    focus_glow_round(p, r, RADIUS, edge, high_contrast);
}

/// [`focus_glow`] for a box whose corners have `radius` (the settings rows and the colour
/// picker's hex field use 6 px).
pub(crate) fn focus_glow_round(
    p: &mut Painter,
    r: Rect,
    radius: f32,
    edge: Rgb,
    high_contrast: bool,
) {
    let c = r.inset(GLOW);
    if !(c.w > 0.0 && c.h > 0.0) {
        return;
    }
    p.stroke_path(
        &crate::focus::rounded_rect(c, (radius - GLOW).max(0.0)),
        GLOW,
        edge,
        if high_contrast { 1.0 } else { GLOW_ALPHA },
    );
}

/// How wide the focus glow is, in logical pixels.
const GLOW: f32 = 2.0;
/// The glow's strength against the box's own colour.
const GLOW_ALPHA: f32 = 0.25;

/// Draws the field's box in `r`, its icon, its text (or placeholder), the clear button while
/// there is text, and the error message under the box in the band [`FramedField::height`] makes
/// room for. `caret_on` is [`TextField::draw`]'s: the caret is drawn only when the field is
/// focused and `caret_on`. It changes nothing in the field's text, but the field scrolls to keep
/// its caret in view, as [`TextField::draw`] does.
///
/// The frame is the palette's `field` with an edge mixed from the line and the text, kept at
/// 3:1 against the field (the line itself under high contrast). Focused, the edge is the accent
/// with a 2 px inner glow of it at about a quarter strength, following the rounded corners
/// (nothing along the bottom, nothing outside `r`);
/// with an error, both are [`error_ink`] (an error shows whatever the focus). The text is the
/// placeholder colour while empty. Nothing is drawn outside `r` except the error message under
/// it. A field built [`FramedField::with_underline_edge`] draws its edge as that method says.
pub fn draw(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    field: &mut FramedField,
    look: Look,
    caret_on: bool,
) {
    draw_with_caret(p, pal, r, field, look, caret_on);
}

/// Draws the usual field contents on an opt-in [`FrameStyle`]. `hovered` is for the entire
/// field, independently of its clear button. [`FrameStyle::Toolkit`] draws the usual pixels.
/// Include `r.inset(-3.0)` in damage when a styled field changes focus.
#[allow(clippy::too_many_arguments)] // the usual draw arguments, plus the new frame and its hover
pub fn draw_styled(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    field: &mut FramedField,
    look: Look,
    caret_on: bool,
    style: FrameStyle,
    hovered: bool,
) {
    draw_field(p, pal, r, field, look, caret_on, (style, hovered));
}

/// Draws the frame and reports the text caret at the horizontal scroll used to draw it.
pub(crate) fn draw_with_caret(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    field: &mut FramedField,
    look: Look,
    caret_on: bool,
) -> Option<Rect> {
    draw_field(
        p,
        pal,
        r,
        field,
        look,
        caret_on,
        (FrameStyle::Toolkit, false),
    )
}

fn draw_field(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    field: &mut FramedField,
    look: Look,
    caret_on: bool,
    (style, hovered): (FrameStyle, bool),
) -> Option<Rect> {
    if !sane(r) {
        return None;
    }
    let hc = crate::controls::button::high_contrast(pal, look.high_contrast);
    let error = field.error.is_some();
    let ink = error_ink(pal, hc);
    let quiet = if field.quiet_edge {
        pal.line
    } else {
        crate::tokens::legible(mix(pal.line, pal.text, 0.3), pal.field, 3.0)
    };
    let radius = field.radius(r);
    if style != FrameStyle::Toolkit {
        paint_frame(
            p,
            pal,
            r,
            style,
            FrameState {
                hovered,
                focused: look.focused,
                disabled: look.disabled,
                high_contrast: hc,
            },
            error.then_some(ink),
        );
    } else if field.underline_edge && !field.round_ends && !look.disabled && !error && !hc {
        // The underline edge: a calm `line` frame, the contrast carried by the bottom alone.
        p.frame(r, RADIUS, pal.field, pal.line);
        let corner = RADIUS.min(r.w / 2.0);
        let deep = if look.focused { 2.0 + p.px() } else { p.px() };
        let deep = deep.min((r.h / 2.0).max(0.0));
        p.fill(
            Rect::new(
                r.x + corner,
                (r.bottom() - deep).max(r.y),
                (r.w - 2.0 * corner).max(0.0),
                deep,
            ),
            if look.focused { pal.accent } else { quiet },
        );
    } else {
        let edge = if look.disabled {
            pal.line
        } else if error {
            ink
        } else if look.focused {
            pal.accent
        } else if hc {
            pal.line
        } else {
            quiet
        };
        p.frame(r, radius, pal.field, edge);
        if look.focused && !look.disabled {
            focus_glow_round(p, r, radius, edge, hc);
        }
    }
    if let Some(icon) = field.icon
        && let Some(ir) = field.icon_rect(r)
    {
        let ink = if look.disabled { pal.faint } else { pal.muted };
        p.icon(icon, 16.0, ir.cx(), ir.cy(), ink);
    }
    if let Some(c) = field.clear_rect(r)
        && !look.disabled
    {
        let round = if field.round_ends { CLEAR / 2.0 } else { 4.0 };
        if look.pressed_clear {
            p.rbox(c, round, pal.press);
        } else if look.hovered_clear {
            p.rbox(c, round, pal.hover);
        }
        let ink = if look.hovered_clear || look.pressed_clear {
            pal.text
        } else {
            pal.muted
        };
        p.icon(glyph::CLOSE, 10.0, c.cx(), c.cy(), ink);
    }
    let colors = FieldColors {
        text: if look.disabled { pal.faint } else { pal.text },
        placeholder: if look.disabled { pal.faint } else { pal.muted },
        selection: pal.selection,
        caret: if look.disabled { pal.faint } else { pal.text },
    };
    let area = field.text_rect(r);
    let focused = look.focused && !look.disabled;
    let face = field.face();
    let FramedField {
        field: tf,
        placeholder,
        ..
    } = &mut *field;
    let caret = tf.draw_with_caret(p, area, face, TEXT, &colors, placeholder, focused, caret_on);
    if let Some(message) = field.error.as_deref() {
        let cy = r.bottom() + ERROR_H / 2.0;
        p.icon(glyph::WARN, 12.0, r.x + 7.0, cy, ink);
        p.text(
            Face::Ui,
            ERROR_TEXT,
            r.x + 17.0,
            cy,
            message,
            ink,
            (r.w - 17.0).max(0.0),
        );
    }
    Some(caret)
}

/// [`draw`] with a caret that blinks at the system's rate: `caret_on` is
/// [`TextField::blink_caret`] of the same `anim`, `id`, `blink` and `focused`. Draws exactly what
/// [`draw`] draws with that `caret_on`, and the loop waits for
/// [`Animator::end_frame`](crate::anim::Animator::end_frame), which wakes it only while the field
/// is focused and its caret blinks.
#[allow(clippy::too_many_arguments)] // drawing call: a rectangle, the model and its style
pub fn draw_blinking(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    blink: Option<Duration>,
    r: Rect,
    field: &mut FramedField,
    look: Look,
) {
    let caret_on = field
        .field
        .blink_caret(anim, id, blink, look.focused && !look.disabled);
    draw(p, pal, r, field, look, caret_on);
}

/// Whether a rectangle can be drawn at all: every number finite and both sides positive.
fn sane(r: Rect) -> bool {
    [r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) && r.w > 0.0 && r.h > 0.0
}

#[cfg(test)]
#[path = "field_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "field_undo_tests.rs"]
mod undo_tests;

#[cfg(all(test, feature = "host"))]
#[path = "field_host_tests.rs"]
mod host;
