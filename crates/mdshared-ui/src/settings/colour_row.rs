//! Text rows shown as colours ([`Form::show_as_colour`]): a [`Row::Text`] whose id the form was
//! given, holding a six-digit hex (`#1a2b3c` or `1A2B3C`), is drawn as a swatch of its colour
//! before a narrower text field, and a click on the swatch opens a colour picker
//! ([`colour_picker`]) in a popover anchored to the row. Nothing else about the row changes: it
//! is built with [`Row::text`], its value comes and goes as [`Value::Text`], the field takes
//! typing as every text row's does (the swatch follows it), and every change is an
//! [`Outcome::Changed`] with the text. A form never told of a colour draws and answers as it
//! always has.
//!
//! The marks are ids, kept by the form: they outlast [`Form::set_rows`], so a row rebuilt with
//! the same id is still a colour, and an id with no text row marks nothing until one comes. An
//! open picker closes at `set_rows` (its row may now be another), with no report.
//!
//! The popover: placed as a [`flyout`](crate::flyout) is, under the row's control (above it
//! when there is no room below, inside the window always), drawn over everything else in the
//! form with the flyout's card and shadow. While it is open it takes the keys and the pointer
//! (the row's own field shows no caret, and [`Form::cursor_at`] asks for no shape):
//! the square, the hue strip and the hex field are the picker's (see [`colour_picker`] for
//! which key does what). Every colour picked is put into the row's text at once, in the form
//! the text had when the picker opened (`#` or not, capitals or not), and reported as
//! [`Outcome::Changed`]: by a press, by [`Form::pointer`] during a drag (with
//! [`Form::pointer_move`], whose answer is a `bool`, the drag's change is reported by
//! [`Form::release`]), by a key at once. Enter, or F4 and Alt+Down on the row, open it from the
//! keyboard; Enter accepts and closes; Escape, a press anywhere outside the card (the swatch
//! too) cancels: the row's text goes back to what it was when the picker opened, exactly, and
//! when that differs from the last text reported, it is reported. The wheel does nothing while
//! it is open, so the row it hangs from stays where it is.
//!
//! A row marked with [`Form::show_as_colour_with_confirmation`] instead stages changes in
//! the picker. Apply, Enter or a press outside saves them; Cancel and Escape discard them.
//! The outside press is consumed, just as it is for an open dropdown, and saves only a colour
//! other than the one the picker opened on, so dismissing an untouched picker leaves the row
//! as it was even when its text is not a colour. [`Form::picker_focus`] says which stop of the
//! picker's Tab order has the keyboard, and [`Form::take_colour_applied`] whether the picker
//! that just closed was applied (Apply, Enter, Space on Apply) rather than dismissed, which
//! the outcome alone cannot say when the colour applied is the row's already.
//!
//! No timer and no clock: the picker moves only on events, and an idle form with the picker
//! open does nothing. The square and the strip are kept as bitmaps between frames (see
//! [`colour_picker::Cache`]).
//!
//! Deliberately not here:
//! - other kinds of row as colours (a choice of named colours is a choice row);
//! - a colour row in the paged form ([`pages`](super::pages)), which draws such a row as its
//!   text field: the marks are this form's;
//! - motion: the popover appears and goes at once in [`Form::draw_animated`] too, and its
//!   markers jump; the rest of the form moves as it does there;
//! - checking the text: a row whose text is not a colour shows an empty swatch with a slash, and
//!   its picker opens on a mid grey.

use super::{Drag, Form, Outcome, Row, Value};
use crate::colour_picker::{
    self, Cache, Confirmation, ConfirmationLayout, ConfirmationLook, Layout, Look, Part, Picker,
    PickerFocus, parse_hex,
};
use crate::cursor::Cursor;
use crate::flyout::Flyout;
use crate::gfx::{Gfx, Painter, Rect, Rgb, mix};
use crate::keys::{KeyName, Mods};
use crate::menu::Item;
use crate::textfield::{ContextAction, FieldArea, Pointer};
use crate::theme::Palette as Colors;
use std::time::Instant;

/// The swatch's width, logical px; it is as high as the control.
pub(super) const SWATCH_W: f32 = 28.0;
/// The room between the swatch and the text field.
pub(super) const SWATCH_GAP: f32 = 6.0;
/// The colour a picker opens on when its row's text is not a colour.
const FALLBACK: Rgb = [128, 128, 128];

/// The colour rows of a form: the marks, the open picker, the swatch pressed and the one under
/// the pointer.
#[derive(Default)]
pub(super) struct Colours {
    ids: Vec<u32>,
    confirmed: Vec<u32>,
    open: Option<Open>,
    pressed: Option<usize>,
    hover: Option<usize>,
    cache: Cache,
    /// The id of the row whose picker an explicit apply closed, until it is taken.
    applied: Option<u32>,
}

/// An open picker.
struct Open {
    row: usize,
    picker: Picker,
    flyout: Flyout,
    confirms: bool,
    /// The row's text when the picker opened: what a cancel puts back.
    original: String,
    /// The text last reported in an [`Outcome::Changed`] (or set by the application).
    reported: String,
    /// The keyboard was used since it opened: the part with the focus is ringed.
    ring: bool,
    /// A press in the hex field is selecting text.
    text_drag: bool,
    /// The hex field's clicks counted by the pointer route (`pointer_press`), with the scale
    /// they were counted at; `None` on the old route. With `text_drag`, that route's drag.
    hex_pointer: Option<(f32, Pointer)>,
}

/// What the pointer route (`pointer_press`) brings to a press, for the hex field's shaped text.
pub(super) struct Shaped<'a> {
    pub(super) now: Instant,
    pub(super) gfx: &'a mut Gfx,
    pub(super) scale: f32,
}

/// The hex field's pointer for `scale`, made again when the scale changed.
fn hex_pointer(slot: &mut Option<(f32, Pointer)>, scale: f32) -> &mut Pointer {
    if !matches!(slot, Some((s, _)) if *s == scale) {
        *slot = Some((scale, Pointer::system(scale)));
    }
    &mut slot.as_mut().unwrap().1
}

impl Open {
    fn confirmation(&self) -> Option<ConfirmationLayout> {
        self.confirms.then(|| ConfirmationLayout::new(&self.flyout))
    }

    fn layout(&self) -> Layout {
        match self.confirmation() {
            Some(confirmation) => confirmation.picker,
            None => Layout::new(self.flyout.content_rect()),
        }
    }
}

impl Form {
    /// Draws the text row `id` as a colour (see the [module](self)) from the next layout on:
    /// a swatch, then the hex in a narrower field, and a picker behind the swatch. Its value
    /// stays a [`Value::Text`]. The mark is kept by id through [`set_rows`](Self::set_rows),
    /// and marks a text row of that id added later. Returns whether the form has such a text
    /// row now (a secret one is never shown as a colour); another kind of row with that id is
    /// drawn as it was.
    pub fn show_as_colour(&mut self, id: u32) -> bool {
        if !self.colours.ids.contains(&id) {
            self.colours.ids.push(id);
        }
        self.rows
            .iter()
            .any(|r| matches!(r, Row::Text { id: k, secret: false, .. } if *k == id))
    }

    /// Marks a text row as a colour like [`Self::show_as_colour`], but its next picker stages
    /// edits until Apply, Enter or a press outside the popover. Only a changed value reports
    /// [`Outcome::Changed`]. Escape and Cancel leave the row untouched. The mark survives
    /// [`Self::set_rows`] and the return value says whether an eligible text row exists now.
    pub fn show_as_colour_with_confirmation(&mut self, id: u32) -> bool {
        if !self.colours.confirmed.contains(&id) {
            self.colours.confirmed.push(id);
        }
        self.show_as_colour(id)
    }

    /// The colour in the text row `id`: its text read as six hex digits with or without `#`
    /// ([`colour_picker::parse_hex`]). `None` when there is no text row of that id or its text
    /// is not such a colour. Any text row is read, shown as a colour or not.
    pub fn colour(&self, id: u32) -> Option<Rgb> {
        self.rows.iter().find_map(|r| match r {
            Row::Text { id: k, value, .. } if *k == id => parse_hex(value),
            _ => None,
        })
    }

    /// The id of the row whose picker is open, if one is.
    pub fn colour_open(&self) -> Option<u32> {
        let o = self.colours.open.as_ref()?;
        self.rows.get(o.row).and_then(Row::id)
    }

    /// The id of the colour row whose picker was closed by an explicit apply, once: reading it
    /// clears it, so read it after each event that closes a picker
    /// ([`colour_open`](Self::colour_open) going to `None`). An explicit apply is, on a row
    /// marked with [`show_as_colour_with_confirmation`](Self::show_as_colour_with_confirmation),
    /// the Apply button, Enter, or Space with Apply focused; on a row marked with
    /// [`show_as_colour`](Self::show_as_colour), Enter. It is reported even when the colour
    /// applied is the row's colour already, when the event's own answer is
    /// [`Outcome::Redraw`] (a changed colour is still also [`Outcome::Changed`], as before).
    /// A dismissal gives `None`: Escape, Cancel, and a press outside the card (which still
    /// saves a colour picked on a confirming row, as [`Outcome::Changed`], but is the user
    /// leaving rather than choosing). Opening a picker forgets an answer not taken;
    /// [`set_rows`](Self::set_rows) does not, so the application may rebuild its rows on the
    /// change before it asks.
    pub fn take_colour_applied(&mut self) -> Option<u32> {
        self.colours.applied.take()
    }

    /// The index of the row whose picker is open, if one is.
    pub(super) fn colour_open_row(&self) -> Option<usize> {
        self.colours.open.as_ref().map(|o| o.row)
    }

    /// Which stop of the open picker's Tab order has the keyboard (see [`PickerFocus`]), or
    /// `None` when no picker is open. Read it after each event instead of mirroring the Tab
    /// order: a picker closed by an outside press, Enter, Escape, a button or
    /// [`set_rows`](Self::set_rows) gives `None`, and every picker opens on
    /// [`PickerFocus::Square`]. A picker without confirmation is only ever on Square, Hue or
    /// Hex.
    ///
    /// The hex caret: while a picker is open the row's own field shows no caret, so the only
    /// caret in the form is the hex field's, and it shows only while this is
    /// `Some(PickerFocus::Hex)`. Schedule its blink then and only then (an idle form with the
    /// picker on another stop needs no frame): ask [`Animator::blink`](crate::anim::Animator::blink)
    /// with [`platform::caret_blink_time`](crate::platform::caret_blink_time) for both halves,
    /// pass its answer as `caret_on` to [`draw`](Self::draw), and
    /// [`forget`](crate::anim::Animator::forget) the blink after a key so the caret is solid
    /// while the user types. On `Apply` or `Cancel`, Space activates that button; Enter applies
    /// from any stop.
    pub fn picker_focus(&self) -> Option<PickerFocus> {
        self.colours.open.as_ref().map(|o| o.picker.picker_focus())
    }

    /// The open picker's card as last placed, or an empty rectangle.
    pub fn picker_rect(&self) -> Rect {
        self.colours
            .open
            .as_ref()
            .map_or(Rect::default(), |o| o.flyout.rect())
    }

    /// The parts of the open picker as last placed (the square, the strip, the swatches and
    /// the hex field), or `None`.
    pub fn picker_layout(&self) -> Option<Layout> {
        self.colours.open.as_ref().map(Open::layout)
    }

    /// The open picker's controls, including Apply and Cancel, or `None` if no picker with
    /// confirmation is open.
    pub fn picker_confirmation_layout(&self) -> Option<ConfirmationLayout> {
        self.colours.open.as_ref()?.confirmation()
    }

    /// The swatch of colour row `i`: the left end of its [`control_rect`](Self::control_rect).
    /// Empty for a row that is not shown as a colour.
    pub fn swatch_rect(&self, i: usize) -> Rect {
        if !self.is_colour(i) {
            return Rect::default();
        }
        let c = self.control_rect(i);
        Rect::new(c.x, c.y, SWATCH_W.min(c.w), c.h)
    }

    /// Whether row `i` is a text row shown as a colour.
    pub(super) fn is_colour(&self, i: usize) -> bool {
        !self.colours.ids.is_empty()
            && !self.is_plain(i)
            && matches!(self.rows.get(i), Some(Row::Text { id, secret: false, .. }) if self.colours.ids.contains(id))
            && !self.protects_row_value(i)
    }

    /// The text field of colour row `i`, after its swatch; `None` for any other row.
    pub(super) fn colour_field(&self, i: usize) -> Option<Rect> {
        if !self.is_colour(i) {
            return None;
        }
        let c = self.control_rect(i);
        let d = SWATCH_W + SWATCH_GAP;
        Some(Rect::new(c.x + d, c.y, (c.w - d).max(0.0), c.h))
    }

    /// Closes the picker with no report and forgets the swatch pressed: the rows were replaced.
    pub(super) fn close_colour(&mut self) {
        self.colours.open = None;
        self.colours.pressed = None;
        self.colours.hover = None;
    }

    /// Opens the picker of colour row `i`; `ring` when the keyboard opened it.
    fn open_colour(&mut self, i: usize, ring: bool) {
        let Some(Row::Text { id, value, .. }) = self.rows.get(i) else {
            return;
        };
        let text = value.clone();
        let confirms = self.colours.confirmed.contains(id);
        let anchor = self.control_rect(i);
        self.menu = None;
        self.drag = Drag::None;
        self.focus = Some(i);
        self.colours.applied = None;
        self.colours.open = Some(Open {
            row: i,
            picker: Picker::from_text(&text, FALLBACK),
            flyout: if confirms {
                colour_picker::confirmation_flyout(anchor)
            } else {
                colour_picker::flyout(anchor)
            },
            confirms,
            original: text.clone(),
            reported: text,
            ring,
            text_drag: false,
            hex_pointer: None,
        });
        self.place_colour();
    }

    /// Places the open picker by its row, inside the window of the last layout.
    fn place_colour(&mut self) {
        let Some(row) = self.colours.open.as_ref().map(|o| o.row) else {
            return;
        };
        let anchor = self.control_rect(row);
        let window = self.window;
        if let Some(o) = &mut self.colours.open {
            o.flyout.set_anchor(anchor);
            o.flyout.place_in(window);
        }
    }

    /// Puts `text` into row `i` and its field; nothing when it is already there.
    fn put_colour_text(&mut self, i: usize, text: &str) {
        if let Some(Row::Text { value, .. }) = self.rows.get_mut(i)
            && value != text
        {
            text.clone_into(value);
            self.fields[i].set_text(text);
        }
    }

    /// The picker's colour put into its row.
    fn picked(&mut self) {
        if let Some(o) = &self.colours.open {
            let (row, hex) = (o.row, o.picker.hex());
            self.put_colour_text(row, &hex);
        }
    }

    /// [`Outcome::Changed`] when the open row's text differs from the text last reported,
    /// which it then is; [`Outcome::Redraw`] otherwise.
    fn colour_report(&mut self) -> Outcome {
        let Some(o) = &mut self.colours.open else {
            return Outcome::Redraw;
        };
        match self.rows.get(o.row) {
            Some(Row::Text { id, value, .. }) if *value != o.reported => {
                o.reported.clone_from(value);
                Outcome::Changed {
                    id: *id,
                    value: Value::Text(value.clone()),
                }
            }
            _ => Outcome::Redraw,
        }
    }

    /// Closes the open picker: `accept` keeps the colour (reporting a change not yet
    /// reported), otherwise the row's text goes back to what it was when it opened.
    fn close_colour_picker(&mut self, accept: bool) -> Outcome {
        let Some(o) = self.colours.open.take() else {
            return Outcome::None;
        };
        if !accept {
            self.put_colour_text(o.row, &o.original);
        }
        match self.rows.get(o.row) {
            Some(Row::Text { id, value, .. }) if *value != o.reported => Outcome::Changed {
                id: *id,
                value: Value::Text(value.clone()),
            },
            _ => Outcome::Redraw,
        }
    }

    /// What the picker's answer means to the form.
    fn colour_outcome(&mut self, o: colour_picker::Outcome) -> Outcome {
        match o {
            colour_picker::Outcome::Colour => {
                self.picked();
                self.colour_report()
            }
            colour_picker::Outcome::Accept => {
                self.colours.applied = self.colour_open();
                self.close_colour_picker(true)
            }
            colour_picker::Outcome::Cancel => self.close_colour_picker(false),
            colour_picker::Outcome::Redraw => Outcome::Redraw,
            colour_picker::Outcome::None => Outcome::None,
            colour_picker::Outcome::Unused => Outcome::Unused,
        }
    }

    /// What a confirming picker's answer means to the form. `outside` when the answer came
    /// from a press outside the card: that applies only a colour that differs from the one the
    /// picker opened on (the grey fallback for a row whose text is not a colour), so an
    /// untouched picker dismissed by a click elsewhere changes nothing. An explicit Apply
    /// (button, Enter, Space) still writes the colour into a row whose text is not it.
    fn finish_colour_confirmation(&mut self, answer: Confirmation, outside: bool) -> Outcome {
        if answer == Confirmation::Open {
            return Outcome::Redraw;
        }
        let id = self.colour_open();
        let Some(o) = self.colours.open.take() else {
            return Outcome::None;
        };
        let explicit = matches!(answer, Confirmation::Applied(_)) && o.picker.applied_explicitly();
        self.colours.applied = id.filter(|_| explicit);
        if let Confirmation::Applied(rgb) = answer
            && !(outside && rgb == o.picker.opened())
            && let Some(Row::Text { id, value, .. }) = self.rows.get(o.row)
            && parse_hex(value) != Some(rgb)
        {
            let id = *id;
            let value = o.picker.form().format(rgb);
            self.put_colour_text(o.row, &value);
            return Outcome::Changed {
                id,
                value: Value::Text(value),
            };
        }
        Outcome::Redraw
    }

    /// A key, before the form's own: all of them while a picker is open; Enter, F4 and
    /// Alt+Down on a colour row open its picker. `None` leaves the key to the form.
    pub(super) fn colour_key(
        &mut self,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
    ) -> Option<Outcome> {
        if let Some(o) = &mut self.colours.open {
            o.ring = true;
            if o.confirms {
                let answer = o.picker.key_with_confirmation(key, mods, typed);
                return Some(self.finish_colour_confirmation(answer, false));
            }
            let answer = o.picker.key(key, mods, typed);
            return Some(self.colour_outcome(answer));
        }
        let f = self.focus?;
        let opens = match key {
            KeyName::Enter | KeyName::F(4) => !mods.ctrl && !mods.alt,
            KeyName::Down => mods.alt && !mods.ctrl,
            _ => false,
        };
        if !opens || !self.is_colour(f) {
            return None;
        }
        self.focus_visible = true;
        self.open_colour(f, true);
        Some(Outcome::Redraw)
    }

    /// A press, before the form's own: an open picker consumes it, including outside presses.
    /// A press on a closed colour row's swatch waits for release. `None` leaves it to the form.
    /// In the hex field, `shaped` (the pointer route) places the caret by the shaped text,
    /// counts the clicks itself and takes a press in the field's padding; without it, the old
    /// click-only route, kept as it was: its callers see no change.
    #[allow(deprecated)]
    pub(super) fn colour_press(
        &mut self,
        x: f32,
        y: f32,
        mods: Mods,
        clicks: u8,
        shaped: Option<Shaped<'_>>,
    ) -> Option<Outcome> {
        self.colours.pressed = None;
        if let Some(o) = &mut self.colours.open {
            o.ring = false;
            // A selection whose release was lost does not outlive the press.
            o.text_drag = false;
            let (answer, layout) = if let Some(confirmation) = o.confirmation() {
                // The card is the placed flyout: the only press that closes is outside it.
                let outside = !o.flyout.rect().contains(x, y);
                let answer = o.picker.press_with_confirmation(&confirmation, x, y);
                if answer != Confirmation::Open {
                    return Some(self.finish_colour_confirmation(answer, outside));
                }
                (colour_picker::Outcome::Redraw, confirmation.picker)
            } else {
                if !o.flyout.contains(x, y) {
                    return Some(self.close_colour_picker(false));
                }
                let layout = o.layout();
                (o.picker.press(&layout, x, y), layout)
            };
            let hex = layout.hex;
            if hex.w > 0.0
                && hex.h > 0.0
                && o.picker.confirmation_focus().is_none()
                && o.picker.focus() == Part::Hex
                && hex.contains(x, y)
            {
                if let Some(s) = shaped {
                    let area = colour_picker::hex_field_area(&layout, s.scale);
                    let pointer = hex_pointer(&mut o.hex_pointer, s.scale);
                    o.text_drag = pointer.press_in_frame(
                        o.picker.field_mut(),
                        s.gfx,
                        area,
                        (x, y),
                        mods,
                        s.now,
                    );
                } else {
                    let rel = x - (hex.x + 10.0);
                    let stops = self.colours.cache.hex_stops().to_vec();
                    let field = o.picker.field_mut();
                    if clicks >= 2 {
                        field.select_word_at(rel, &stops);
                    } else {
                        field.press(rel, &stops, mods.shift);
                        o.text_drag = true;
                    }
                }
            }
            return Some(match self.colour_outcome(answer) {
                Outcome::None => Outcome::Redraw,
                done => done,
            });
        }
        // An open dropdown takes the press first, as it does over any row: its menu may cover a
        // swatch, and a press anywhere else closes it.
        if self.colours.ids.is_empty()
            || self.menu.is_some()
            || !self.card.contains(x, y)
            || !self.body.contains(x, y)
        {
            return None;
        }
        let i = (0..self.rows.len()).find(|&i| {
            self.is_colour(i) && !self.is_off(i) && self.swatch_rect(i).contains(x, y)
        })?;
        self.colours.pressed = Some(i);
        self.focus = Some(i);
        Some(Outcome::Redraw)
    }

    /// The button went up, before the form's own: a part of the picker is let go (with the
    /// change not yet reported); a swatch pressed opens its picker if the pointer is still on
    /// it. `None` leaves it to the form.
    pub(super) fn colour_release(&mut self, x: f32, y: f32) -> Option<Outcome> {
        if let Some(o) = &mut self.colours.open {
            o.text_drag = false;
            if let Some((_, pointer)) = &mut o.hex_pointer {
                // A pointer-route drag ended by the old release: the clicks still count.
                pointer.release();
            }
            if let Some(confirmation) = o.confirmation() {
                let answer = o.picker.release_with_confirmation(&confirmation, x, y);
                return Some(self.finish_colour_confirmation(answer, false));
            }
            if o.picker.release() {
                return Some(self.colour_report());
            }
            return Some(Outcome::None);
        }
        let i = self.colours.pressed.take()?;
        if self.is_colour(i) && self.swatch_rect(i).contains(x, y) {
            self.open_colour(i, false);
            return Some(Outcome::Redraw);
        }
        Some(Outcome::None)
    }

    /// [`Form::cancel`]'s part for the colour rows: a press on a closed row's swatch opens
    /// nothing, a part of an open picker held is let go where the drag left it (its change
    /// reported, as a release would), a selection in the hex field stops, and a pressed Apply
    /// or Cancel answers nothing. `None` when no colour press was under way.
    pub(super) fn colour_cancel(&mut self) -> Option<Outcome> {
        let swatch = self.colours.pressed.take().is_some();
        let Some(o) = &mut self.colours.open else {
            return swatch.then_some(Outcome::Redraw);
        };
        let text = std::mem::take(&mut o.text_drag);
        o.hex_pointer = None;
        let part = o.picker.held().is_some();
        let button = o.picker.let_go();
        if part {
            return Some(self.colour_report());
        }
        (swatch || text || button).then_some(Outcome::Redraw)
    }

    /// The pointer moved with a picker open: a part held follows it (its colour put into the
    /// row, not reported), a selection in the hex field grows. Some(whether to redraw), or
    /// `None` with no picker open.
    // The old click-only field route, kept as it was until this widget moves to `FieldInput`
    // (roadmap L15); its callers see no change.
    #[allow(deprecated)]
    pub(super) fn colour_move(&mut self, x: f32, y: f32) -> Option<bool> {
        let o = self.colours.open.as_mut()?;
        if o.text_drag {
            let rel = x - (o.layout().hex.x + 10.0);
            let field = o.picker.field_mut();
            let before = field.caret();
            field.drag(rel, self.colours.cache.hex_stops());
            return Some(field.caret() != before);
        }
        if let Some(confirmation) = o.confirmation() {
            return Some(o.picker.pointer_with_confirmation(&confirmation, x, y));
        }
        let layout = o.layout();
        let answer = o.picker.drag(&layout, x, y);
        if answer == colour_picker::Outcome::Colour {
            self.picked();
        }
        Some(answer != colour_picker::Outcome::None)
    }

    /// [`Form::pointer`] with a picker open: a drag's change reported at once. `None` with no
    /// picker open.
    pub(super) fn colour_pointer(&mut self, x: f32, y: f32) -> Option<Outcome> {
        let moved = self.colour_move(x, y)?;
        if self.colours.open.as_ref().is_some_and(|o| o.confirms) {
            return Some(if moved {
                Outcome::Redraw
            } else {
                Outcome::None
            });
        }
        Some(match self.colour_report() {
            Outcome::Redraw if !moved => Outcome::None,
            o => o,
        })
    }

    // ---- the hex field on the pointer route ----------------------------------------------
    //
    // The shared text editing (`text_edit_methods!`) asks these first, so an open picker's hex
    // field takes `pointer_press` and the rest as a text row does. Each is `None` when it is
    // not the hex field's, and the form goes on as before.

    /// The open picker's hex field as last drawn at `scale`.
    fn hex_area(o: &Open, scale: f32) -> FieldArea {
        colour_picker::hex_field_area(&o.layout(), scale)
    }

    /// `pointer_press` with a picker open: the whole press is the picker's (as
    /// [`press`](Form::press) gives it), the hex field's part by the shaped text.
    pub(super) fn popup_text_press(
        &mut self,
        at: (f32, f32),
        mods: Mods,
        clicks: u8,
        now: Instant,
        gfx: &mut Gfx,
        scale: f32,
    ) -> Option<Outcome> {
        self.colours.open.as_ref()?;
        // What `press` does before the picker sees it, but the hex field's clicks still count.
        self.text_pointer = Default::default();
        self.drag = Drag::None;
        self.pressed = None;
        self.menu_pressed = None;
        self.focus_visible = false;
        let shaped = Shaped { now, gfx, scale };
        self.colour_press(at.0, at.1, mods, clicks, Some(shaped))
    }

    /// A move during a hex field drag begun by `pointer_press`: the selection follows.
    pub(super) fn popup_text_motion(
        &mut self,
        at: (f32, f32),
        now: Instant,
        gfx: &mut Gfx,
    ) -> Option<Outcome> {
        let o = self.colours.open.as_mut().filter(|o| o.text_drag)?;
        let scale = o.hex_pointer.as_ref()?.0;
        let area = Self::hex_area(o, scale);
        let (_, pointer) = o.hex_pointer.as_mut()?;
        let moved = pointer.pointer_move(o.picker.field_mut(), gfx, area.text(), at, now);
        Some(if moved {
            Outcome::Redraw
        } else {
            Outcome::None
        })
    }

    /// The release of such a drag, at its own position.
    pub(super) fn popup_text_release(
        &mut self,
        at: (f32, f32),
        now: Instant,
        gfx: &mut Gfx,
    ) -> Option<Outcome> {
        let moved = self.popup_text_motion(at, now, gfx)?;
        if let Some(o) = &mut self.colours.open {
            o.text_drag = false;
            if let Some((_, pointer)) = &mut o.hex_pointer {
                pointer.release();
            }
        }
        Some(moved)
    }

    /// When such a drag, resting past an end of the field, next scrolls it.
    pub(super) fn popup_text_deadline(&self) -> Option<Instant> {
        let o = self.colours.open.as_ref().filter(|o| o.text_drag)?;
        o.hex_pointer.as_ref()?.1.deadline()
    }

    /// Scrolls such a drag at its deadline. `Some(whether to redraw)`.
    pub(super) fn popup_text_tick(&mut self, now: Instant, gfx: &mut Gfx) -> Option<bool> {
        let o = self.colours.open.as_mut().filter(|o| o.text_drag)?;
        let scale = o.hex_pointer.as_ref()?.0;
        let area = Self::hex_area(o, scale);
        let (_, pointer) = o.hex_pointer.as_mut()?;
        Some(pointer.tick(o.picker.field_mut(), gfx, area.text(), now))
    }

    /// `cancel_text_pointer`: the hex field's drag ends, the selection kept, and the next
    /// click there is a first one.
    pub(super) fn popup_text_cancel(&mut self) {
        if let Some(o) = &mut self.colours.open
            && o.hex_pointer.take().is_some()
        {
            o.text_drag = false;
        }
    }

    /// Whether a hex field drag begun by `pointer_press` is held.
    pub(super) fn popup_text_held(&self) -> bool {
        self.colours
            .open
            .as_ref()
            .is_some_and(|o| o.text_drag && o.hex_pointer.is_some())
    }

    /// With a picker open: the I-beam over the hex field (its padding too) and anywhere during
    /// its drag, and no shape elsewhere, as before.
    pub(super) fn popup_text_cursor(&self, x: f32, y: f32) -> Option<Cursor> {
        let o = self.colours.open.as_ref()?;
        (self.popup_text_held() || Self::hex_area(o, 1.0).contains((x, y))).then_some(Cursor::Text)
    }

    /// The hex field's edit menu: for a press at `at` on the field, or for `None` when the
    /// field has the keyboard. The field takes the keyboard, caret and selection kept.
    pub(super) fn popup_text_menu(
        &mut self,
        at: Option<(f32, f32)>,
    ) -> Option<Vec<Item<ContextAction>>> {
        let o = self.colours.open.as_mut()?;
        let on_field = match at {
            Some(at) => Self::hex_area(o, 1.0).contains(at),
            None => o.picker.focus() == Part::Hex && o.picker.confirmation_focus().is_none(),
        };
        if !on_field {
            return None;
        }
        o.ring = false;
        Some(o.picker.hex_context_menu())
    }

    /// An item of the hex field's menu, when the field has the keyboard: a colour typed so
    /// is put into the row and reported as typing it is, or staged in a confirming picker.
    pub(super) fn popup_text_action(&mut self, action: ContextAction) -> Option<Outcome> {
        let o = self.colours.open.as_mut()?;
        if o.picker.focus() != Part::Hex || o.picker.confirmation_focus().is_some() {
            return None;
        }
        let answer = o.picker.apply_hex_action(action);
        if o.confirms {
            return Some(match answer {
                colour_picker::Outcome::None => Outcome::None,
                _ => Outcome::Redraw,
            });
        }
        Some(self.colour_outcome(answer))
    }

    /// The swatch under the pointer, for its hover; true when that changed.
    pub(super) fn colour_hover(&mut self, x: f32, y: f32) -> bool {
        if self.colours.ids.is_empty() {
            return false;
        }
        let over = (self.card.contains(x, y) && self.body.contains(x, y))
            .then(|| {
                (0..self.rows.len()).find(|&i| {
                    self.is_colour(i) && !self.is_off(i) && self.swatch_rect(i).contains(x, y)
                })
            })
            .flatten();
        std::mem::replace(&mut self.colours.hover, over) != over
    }

    /// The application set the value of row `i`: an open picker on it follows a colour, and
    /// takes the text as reported.
    pub(super) fn colour_value_set(&mut self, i: usize) {
        if self.protects_row_value(i) {
            return;
        }
        let Some(Row::Text { value, .. }) = self.rows.get(i) else {
            return;
        };
        let text = value.clone();
        if let Some(o) = self.colours.open.as_mut().filter(|o| o.row == i) {
            if let Some(rgb) = parse_hex(&text) {
                o.picker.set_rgb(rgb);
            }
            o.reported = text;
        }
    }

    /// Draws colour row `i`'s swatch and returns its text field, or `None` for any other row.
    pub(super) fn draw_swatch(&self, p: &mut Painter, pal: &Colors, i: usize) -> Option<Rect> {
        let field = self.colour_field(i)?;
        let sw = self.swatch_rect(i);
        let open = self.colours.open.as_ref().is_some_and(|o| o.row == i);
        let hot = self.colours.hover == Some(i) || self.colours.pressed == Some(i);
        let edge = if open {
            pal.accent
        } else if hot {
            mix(pal.line, pal.text, 0.35)
        } else {
            pal.line
        };
        let colour = match self.rows.get(i) {
            Some(Row::Text { value, .. }) => parse_hex(value),
            _ => None,
        };
        match colour {
            Some(c) => {
                p.frame(sw, 6.0, edge, edge);
                p.rbox(sw.inset(1.0), 5.0, c);
            }
            None => {
                // Not a colour: an empty swatch with a slash through it.
                p.frame(sw, 6.0, pal.field, edge);
                let path = crate::gfx::Path::new()
                    .move_to(sw.x + 7.0, sw.bottom() - 7.0)
                    .line_to(sw.right() - 7.0, sw.y + 7.0);
                p.stroke_path(&path, 1.5, pal.muted, 1.0);
            }
        }
        Some(field)
    }

    /// Draws the open picker over everything, placed by its row.
    pub(super) fn draw_colour_picker(&mut self, p: &mut Painter, pal: &Colors, caret_on: bool) {
        if self.colours.open.is_none() {
            return;
        }
        self.place_colour();
        let high_contrast = self.high_contrast;
        let Colours { open, cache, .. } = &mut self.colours;
        let Some(o) = open else {
            return;
        };
        let look = Look {
            ring: o.ring,
            caret_on,
        };
        if let Some(layout) = o.confirmation() {
            colour_picker::draw_picker_with_confirmation(
                p,
                pal,
                &layout,
                &mut o.picker,
                cache,
                ConfirmationLook {
                    picker: look,
                    high_contrast,
                },
            );
        } else {
            let layout = o.layout();
            colour_picker::draw_picker(
                p,
                pal,
                o.flyout.rect(),
                &layout,
                &mut o.picker,
                cache,
                look,
            );
        }
    }
}
