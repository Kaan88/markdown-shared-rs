//! A number field: a framed text field with an up and a down step button at its right, holding
//! a value between a least and a greatest, moved in steps, with whole numbers or a fixed number
//! of decimals (the spin box of Windows, WinUI's `NumberBox` with its inline buttons).
//!
//! The model holds the value, the range, the step and the text being typed. The text is free
//! while the person types; it becomes the value only when it is *committed*: on Enter
//! ([`NumberField::key`]) and when the field loses the keyboard ([`NumberField::commit`], which
//! the caller calls on blur). Text that does not read as a number is put back to the value
//! ([`Outcome::Reverted`]); a number outside the range is clamped to it and rounded to the
//! field's decimals. Escape puts the text back without committing it. Up and Down step by one
//! step, PageUp and PageDown by a page ([`NumberField::page_steps`], ten steps by default), the
//! mouse wheel by a step a notch ([`NumberField::wheel`]), and a press on a step button by one
//! step ([`NumberField::press`]). A step starts from the typed text when it reads as a number,
//! so typing 7 and pressing Up gives 8, and lands on the step's grid (`least + n × step`): a
//! field with step 5 at 7 goes up to 10 and down to 5.
//!
//! The caller owns the keyboard, the focus, the pointer and the hover, as it does for
//! [`crate::controls::field::FramedField`]. For shaped pointer selection and an edit menu keep a
//! [`crate::textfield::FieldInput`] beside the field and give it [`NumberField::input_area`] and
//! [`NumberField::field_mut`], after a press that [`NumberField::press`] answered
//! [`Hit::Text`]. Give the wheel to the field only while it has the keyboard, as WinUI does, so
//! a page scrolled under the pointer does not change the value.
//!
//! The error state is the caller's to set ([`NumberField::set_error`]): a value in range that
//! the application still refuses. It turns the frame the danger ink and puts a message under the
//! box, in the band [`NumberField::height`] makes room for, as the framed field does.
//!
//! ```text
//! match number.key(&key, mods, typed, true, repeat) {
//!     number::Outcome::Changed(v) => apply(v),
//!     number::Outcome::Unused => { /* Tab and the rest: the caller's */ }
//!     _ => {}
//! }
//! // When the focus leaves the field:
//! if let number::Outcome::Changed(v) = number.commit() { apply(v) }
//! ```
//!
//! Deliberately not here: repeating a step while a button is held (that needs a clock; the
//! caller can call [`NumberField::step_by`] on its own timer), dragging the value with the
//! pointer (`settings::Form::make_draggable` does that for a settings row), expressions
//! (`1+2`), a unit suffix, locale digit grouping (a comma is read as the decimal point only when
//! there is no full stop), a logarithmic scale (`slider` has one), motion, and the accessible
//! node (the caller builds it from `value()` and the range). Not seen by a person.

use crate::anim::{Animator, AsId};
use crate::control_shape::{BoxPart, ControlShape, ControlState, Edge, effective, paint_box};
use crate::controls::field::{ERROR_H, ERROR_TEXT, PAD, RADIUS, TEXT, error_ink};
use crate::gfx::{Face, Painter, Rect, mix};
use crate::glyph;
use crate::keys::{KeyName, Mods};
use crate::slider::Step;
use crate::textfield::{FieldArea, FieldColors, FieldHit, TextField};
use crate::theme::Palette;
use std::time::Duration;

pub use crate::controls::field::HEIGHT;

/// The width of the column the two step buttons share at the right of the box, in logical px.
pub const BUTTONS_W: f32 = 24.0;

/// The most decimals a field shows and keeps.
pub const MAX_DECIMALS: u8 = 6;

/// What a press hit.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Hit {
    /// Off the box (the error band is not the box).
    #[default]
    Outside,
    /// The text: route the press to [`crate::textfield::FieldInput`].
    Text,
    /// The up button (the top half of the button column).
    Up,
    /// The down button (the bottom half).
    Down,
}

/// What a key, a wheel turn, a press or a commit did.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Outcome {
    /// Not this field's: Tab, a shortcut, Escape with nothing to put back, a wheel of no turn.
    Unused,
    /// An editing key; `true` when the text changed. The value is unchanged until a commit.
    Edited(bool),
    /// The value changed to this, and the text shows it.
    Changed(f64),
    /// The text did not read as a number, or Escape was pressed: it shows the value again.
    Reverted,
    /// Taken, but the value is the same (Enter on the value's own text, a step at a limit).
    Same,
}

/// A number field's value, range, step and text. See the module doc.
#[derive(Clone)]
pub struct NumberField {
    field: TextField,
    min: f64,
    max: f64,
    step: f64,
    page: u32,
    decimals: u8,
    value: f64,
    /// The value `new` was given, for `decimals` to round afresh; dropped by any later change.
    asked: Option<f64>,
    error: Option<String>,
    held: Hit,
}

impl std::fmt::Debug for NumberField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NumberField")
            .field("text", &self.field.text())
            .field("min", &self.min)
            .field("max", &self.max)
            .field("step", &self.step)
            .field("decimals", &self.decimals)
            .field("value", &self.value)
            .field("error", &self.error)
            .finish()
    }
}

/// Lets go of a press the window lost: [`cancel_press`](Self::cancel_press).
impl crate::press::LetGo for NumberField {
    fn let_go(&mut self) -> bool {
        self.cancel_press()
    }
}

impl NumberField {
    /// A field from `min` to `max` stepped by `step`, showing `value`. Nonsense is made sane: a
    /// least of NaN is 0, an infinite end is the greatest finite number of its sign (a field
    /// with no upper limit is `new(0.0, f64::INFINITY, ..)`), a greatest of NaN is the least,
    /// the two are swapped when the greatest is the smaller, a step that is not a positive
    /// finite number is 1 and one finer than [`MAX_DECIMALS`] allow is `10^-MAX_DECIMALS`, and
    /// a value that is not finite is the least. The decimals shown are as many as the step and
    /// the least need (0 for whole numbers, 2 for a step of 0.25), so every step can be shown;
    /// [`NumberField::decimals`] may add more. The value is clamped and rounded to them.
    pub fn new(min: f64, max: f64, step: f64, value: f64) -> NumberField {
        let wide = |v: f64| {
            if v.is_infinite() {
                f64::MAX.copysign(v)
            } else {
                v
            }
        };
        let min = if min.is_nan() { 0.0 } else { wide(min) };
        let max = if max.is_nan() { min } else { wide(max) };
        let (min, max) = if max < min { (max, min) } else { (min, max) };
        let finest = 10f64.powi(-(MAX_DECIMALS as i32));
        let step = if step.is_finite() && step > 0.0 {
            step.max(finest)
        } else {
            1.0
        };
        let mut f = NumberField {
            field: TextField::new(),
            min,
            max,
            step,
            page: 10,
            decimals: decimals_of(step).max(decimals_of(min)),
            value: min,
            asked: None,
            error: None,
            held: Hit::Outside,
        };
        let value = if value.is_finite() { value } else { min };
        f.asked = Some(value);
        f.value = f.fit(value);
        f.show();
        f
    }

    /// The same field showing `n` decimals (at most [`MAX_DECIMALS`], and never fewer than the
    /// step and the least need, so a step always shows). The value given to
    /// [`NumberField::new`] is rounded to them afresh, so `new(0, 100, 1, 37.5).decimals(1)`
    /// shows 37.5.
    pub fn decimals(mut self, n: u8) -> NumberField {
        self.decimals = n
            .min(MAX_DECIMALS)
            .max(decimals_of(self.step).max(decimals_of(self.min)));
        self.value = self.fit(self.asked.unwrap_or(self.value));
        self.show();
        self
    }

    /// The same field with PageUp and PageDown moving `n` steps (at least 1; 10 by default).
    pub fn page_steps(mut self, n: u32) -> NumberField {
        self.page = n.max(1);
        self
    }

    /// The committed value.
    pub fn value(&self) -> f64 {
        self.value
    }

    /// The least value.
    pub fn min(&self) -> f64 {
        self.min
    }

    /// The greatest value.
    pub fn max(&self) -> f64 {
        self.max
    }

    /// The step.
    pub fn step(&self) -> f64 {
        self.step
    }

    /// The decimals shown and kept.
    pub fn decimal_places(&self) -> u8 {
        self.decimals
    }

    /// Sets the value from the application's side, clamped and rounded, and shows it (any typed
    /// text is dropped). `false`, and nothing changed, for a value that is not finite.
    pub fn set_value(&mut self, value: f64) -> bool {
        if !value.is_finite() {
            return false;
        }
        self.value = self.fit(value);
        self.asked = None;
        self.show();
        true
    }

    /// The text in the box: the value's, or what is being typed.
    pub fn text(&self) -> &str {
        self.field.text()
    }

    /// The value's own text, as the field shows it after a commit: `decimals` places, a full
    /// stop for the point, no grouping, and no minus before a zero.
    pub fn format(&self, value: f64) -> String {
        let v = round_to(value, self.decimals);
        let v = if v == 0.0 { 0.0 } else { v };
        format!("{:.*}", self.decimals as usize, v)
    }

    /// What `text` would commit to: the number it reads as, clamped to the range and rounded to
    /// the decimals, or `None` when it does not read as a finite number. Spaces around it are
    /// ignored; a leading `+` and the minus sign `−` are read; a comma is the decimal point when
    /// there is no full stop.
    pub fn parse(&self, text: &str) -> Option<f64> {
        parse_number(text).map(|v| self.fit(v))
    }

    /// Whether the text shows the value (nothing typed waits for a commit).
    pub fn is_committed(&self) -> bool {
        self.field.text() == self.format(self.value)
    }

    /// The field the text is kept in, for its caret, selection and preedit.
    pub fn field(&self) -> &TextField {
        &self.field
    }

    /// The field, for [`crate::textfield::FieldInput`]. Edits through it are typed text: they
    /// become the value at the next commit.
    pub fn field_mut(&mut self) -> &mut TextField {
        &mut self.field
    }

    /// The error message under the box, if any.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Sets the error message: the frame turns the danger ink and the message is drawn under it.
    pub fn set_error(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
    }

    /// Removes the error message and its band.
    pub fn clear_error(&mut self) {
        self.error = None;
    }

    /// The height the field wants: [`HEIGHT`], plus [`ERROR_H`] while there is an error.
    pub fn height(&self) -> f32 {
        HEIGHT + if self.error.is_some() { ERROR_H } else { 0.0 }
    }

    /// Commits the typed text, as Enter and a lost focus do: text that reads as a number
    /// becomes the value, clamped and rounded, and is shown in the value's own form
    /// ([`Outcome::Changed`], or [`Outcome::Same`] when the value did not change); text that
    /// does not is put back ([`Outcome::Reverted`]). Text that already shows the value gives
    /// [`Outcome::Same`] and keeps the caret where it is.
    pub fn commit(&mut self) -> Outcome {
        if self.is_committed() {
            return Outcome::Same;
        }
        match self.parse(self.field.text()) {
            Some(v) => self.land(v),
            None => {
                self.show();
                Outcome::Reverted
            }
        }
    }

    /// Puts the value's text back, dropping what was typed. [`Outcome::Reverted`] when there was
    /// something to drop, [`Outcome::Same`] otherwise.
    pub fn revert(&mut self) -> Outcome {
        if self.is_committed() {
            return Outcome::Same;
        }
        self.show();
        Outcome::Reverted
    }

    /// Moves the value: [`Step::Less`] and [`Step::More`] by a step, [`Step::PageLess`] and
    /// [`Step::PageMore`] by a page, [`Step::Min`] and [`Step::Max`] to the ends. It starts from
    /// the typed text when that reads as a number (else from the value), lands on the step's
    /// grid, stops at the ends, and shows the result. [`Outcome::Changed`] or, at a limit,
    /// [`Outcome::Same`] (typed text is still replaced by the value's).
    pub fn step_by(&mut self, step: Step) -> Outcome {
        let from = self.parse(self.field.text()).unwrap_or(self.value);
        let to = match step {
            Step::Less => self.grid(from, -1),
            Step::More => self.grid(from, 1),
            Step::PageLess => self.grid(from, -(self.page as i64)),
            Step::PageMore => self.grid(from, self.page as i64),
            Step::Min => self.min,
            Step::Max => self.max,
        };
        self.land(to)
    }

    /// A turn of the mouse wheel of `notches` (positive away from the person: up, more). At
    /// least one step in the direction turned, as a snapping slider moves. [`Outcome::Unused`]
    /// for no turn or a number that is not finite.
    pub fn wheel(&mut self, notches: f32) -> Outcome {
        if !notches.is_finite() || notches == 0.0 {
            return Outcome::Unused;
        }
        let n = (notches.abs().ceil() as i64).max(1) * if notches > 0.0 { 1 } else { -1 };
        let from = self.parse(self.field.text()).unwrap_or(self.value);
        let to = self.grid(from, n);
        self.land(to)
    }

    /// A key while the field has the keyboard; `typed` is the text the key event produced and
    /// `clipboard` lets Ctrl+C, X and V use the clipboard. Up and Down step, PageUp and
    /// PageDown step a page (with no Ctrl, Alt or the Mac's Control: those are the caller's);
    /// Enter commits typed text and, with nothing typed (or held), is [`Outcome::Unused`] so a
    /// dialog's default button still fires; Escape reverts typed text and is [`Outcome::Unused`] when there is none,
    /// so a dialog's Escape still works; the editing keys go to the text. `repeat` is the
    /// event's repeat flag: a held arrow keeps stepping, a held Enter or Escape does not act.
    /// Everything else (Tab, shortcuts) is [`Outcome::Unused`].
    pub fn key(
        &mut self,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        clipboard: bool,
        repeat: bool,
    ) -> Outcome {
        let plain = !mods.ctrl && !mods.alt && !mods.control;
        if plain {
            match key {
                KeyName::Up => return self.step_by(Step::More),
                KeyName::Down => return self.step_by(Step::Less),
                KeyName::PageUp => return self.step_by(Step::PageMore),
                KeyName::PageDown => return self.step_by(Step::PageLess),
                KeyName::Enter if !mods.shift => {
                    return if repeat || self.is_committed() {
                        Outcome::Unused
                    } else {
                        self.commit()
                    };
                }
                KeyName::Escape if !mods.shift => {
                    return if repeat || self.is_committed() {
                        Outcome::Unused
                    } else {
                        self.revert()
                    };
                }
                _ => {}
            }
        }
        match key {
            KeyName::Up | KeyName::Down | KeyName::PageUp | KeyName::PageDown => Outcome::Unused,
            KeyName::Enter | KeyName::Escape | KeyName::Tab => Outcome::Unused,
            _ => match self.field.handle_key(key, mods, typed, clipboard) {
                Some(changed) => Outcome::Edited(changed),
                None => Outcome::Unused,
            },
        }
    }

    /// Where the text is drawn: [`PAD`] in from the left, short of the button column.
    pub fn text_rect(&self, r: Rect) -> Rect {
        let right = BUTTONS_W + 4.0;
        Rect::new(r.x + PAD, r.y, (r.w - PAD - right).max(0.0), r.h)
    }

    /// The column the two buttons share: [`BUTTONS_W`] wide at the right of `r` (narrower when
    /// `r` is), the full height of the box.
    pub fn buttons_rect(&self, r: Rect) -> Rect {
        let w = BUTTONS_W.min(r.w.max(0.0));
        Rect::new(r.right() - w, r.y, w, r.h.max(0.0))
    }

    /// The up button: the top half of the button column.
    pub fn up_rect(&self, r: Rect) -> Rect {
        let c = self.buttons_rect(r);
        Rect::new(c.x, c.y, c.w, c.h / 2.0)
    }

    /// The down button: the bottom half of the button column.
    pub fn down_rect(&self, r: Rect) -> Rect {
        let c = self.buttons_rect(r);
        Rect::new(c.x, c.y + c.h / 2.0, c.w, c.h - c.h / 2.0)
    }

    /// What a point in `r` is over, changing nothing: for the hover the caller passes to
    /// [`Look::hovered`].
    pub fn hit(&self, r: Rect, x: f32, y: f32) -> Hit {
        if !super::sane(r) || !r.contains(x, y) {
            Hit::Outside
        } else if self.up_rect(r).contains(x, y) {
            Hit::Up
        } else if self.down_rect(r).contains(x, y) {
            Hit::Down
        } else {
            Hit::Text
        }
    }

    /// A primary press at `x`, `y`. On a step button it steps at once (the outcome is
    /// [`NumberField::step_by`]'s) and the button is held until [`NumberField::release`]; on
    /// the text it answers [`Hit::Text`] and [`Outcome::Unused`], and the caller routes the
    /// press to [`crate::textfield::FieldInput`]; off the box, [`Hit::Outside`] and
    /// [`Outcome::Unused`]. The caller does not send presses while the field is disabled.
    pub fn press(&mut self, r: Rect, x: f32, y: f32) -> (Hit, Outcome) {
        let hit = self.hit(r, x, y);
        self.held = Hit::Outside;
        let outcome = match hit {
            Hit::Up => self.step_by(Step::More),
            Hit::Down => self.step_by(Step::Less),
            _ => Outcome::Unused,
        };
        if matches!(hit, Hit::Up | Hit::Down) {
            self.held = hit;
        }
        (hit, outcome)
    }

    /// The button held by a press, [`Hit::Up`] or [`Hit::Down`], or [`Hit::Outside`] when none.
    pub fn held(&self) -> Hit {
        self.held
    }

    /// The button-up: lets go of a held button. `true` when one was held (redraw it).
    pub fn release(&mut self) -> bool {
        std::mem::take(&mut self.held) != Hit::Outside
    }

    /// Lets go of a held button for a press the window lost; the step already made stays.
    ///
    /// One call lets go of every such widget: this is the widget's
    /// [`press::LetGo`](crate::press::LetGo), for the list an application gives
    /// [`press::let_go_all`](crate::press::let_go_all) on a lost press, a lost keyboard and a
    /// change of scale.
    pub fn cancel_press(&mut self) -> bool {
        self.release()
    }

    /// The frame and shaped text geometry for [`crate::textfield::FieldInput`], with `scale`
    /// from the painter. The button column is left out, so a press there is not a text press.
    pub fn input_area(&self, r: Rect, scale: f32) -> FieldArea {
        let r = if super::sane(r) { r } else { Rect::default() };
        let frame = Rect::new(r.x, r.y, (r.w - BUTTONS_W).max(0.0), r.h);
        FieldArea::new(
            frame,
            FieldHit {
                area: self.text_rect(r),
                face: Face::Ui,
                size: TEXT,
                scale,
            },
        )
    }

    /// Everything [`draw`] can paint for a field in `r`: the box and the error band. `None`
    /// when `r` cannot be drawn.
    pub fn damage_rect(&self, r: Rect) -> Option<Rect> {
        if !super::sane(r) {
            return None;
        }
        let band = if self.error.is_some() { ERROR_H } else { 0.0 };
        Some(Rect::new(r.x, r.y, r.w, r.h + band))
    }

    /// Clamps to the range and rounds to the decimals. Rounding can step past an end that is
    /// not on the decimals' grid, so the ends are clamped again.
    fn fit(&self, v: f64) -> f64 {
        let v = round_to(v.clamp(self.min, self.max), self.decimals);
        let v = v.clamp(self.min, self.max);
        if v == 0.0 { 0.0 } else { v }
    }

    /// `n` steps from `from` along the grid `min + k × step`; from a point off the grid the
    /// first step goes to the nearest grid point in that direction.
    fn grid(&self, from: f64, n: i64) -> f64 {
        let k = (from - self.min) / self.step;
        // Past 2^52 steps from the least, `min + k × step` cannot hold `from`: step from it.
        if !k.is_finite() || k.abs() > 4.5e15 {
            return from + n as f64 * self.step;
        }
        // On the grid but for float noise (which grows with k): judged in shown values.
        let near = k.round();
        let base = if self.fit(self.min + near * self.step) == self.fit(from) {
            near
        } else if n > 0 {
            k.floor()
        } else {
            k.ceil()
        };
        self.min + (base + n as f64) * self.step
    }

    fn land(&mut self, v: f64) -> Outcome {
        let v = self.fit(v);
        self.asked = None;
        let changed = v != self.value;
        self.value = v;
        self.show();
        if changed {
            Outcome::Changed(v)
        } else {
            Outcome::Same
        }
    }

    fn show(&mut self) {
        let text = self.format(self.value);
        if self.field.text() != text {
            self.field.set_text(&text);
        }
    }
}

/// The decimals a step needs to be shown exactly, at most [`MAX_DECIMALS`].
fn decimals_of(step: f64) -> u8 {
    let step = step.abs();
    if step == 0.0 {
        return 0;
    }
    (0..MAX_DECIMALS)
        .find(|&d| {
            let s = step * 10f64.powi(d as i32);
            s.round() >= 1.0 && (s - s.round()).abs() < 1e-6 * s
        })
        .unwrap_or(MAX_DECIMALS)
}

fn round_to(v: f64, decimals: u8) -> f64 {
    let m = 10f64.powi(decimals as i32);
    let r = (v * m).round() / m;
    if r.is_finite() { r } else { v }
}

fn parse_number(text: &str) -> Option<f64> {
    let t = text.trim().replace('\u{2212}', "-");
    let t = if t.contains('.') {
        t
    } else {
        t.replacen(',', ".", 1)
    };
    let t = match t.strip_prefix('+') {
        Some(rest) if rest.starts_with(['+', '-']) => return None,
        Some(rest) => rest,
        None => &t,
    };
    // Rust also reads "inf", "NaN" and "infinity"; a number field does not.
    if t.is_empty() || t.chars().any(|c| c.is_alphabetic() && c != 'e' && c != 'E') {
        return None;
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// How a number field is drawn just now, from the caller's own state.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Look {
    /// The keyboard is on it: the accent edge and the 2 px inner glow, as the framed
    /// field draws them. Not drawn while disabled.
    pub focused: bool,
    /// It cannot be used: the frame is the line, the text and both buttons faint.
    pub disabled: bool,
    /// What the pointer is over ([`NumberField::hit`]); a button under it takes the hover fill.
    pub hovered: Hit,
    /// The palette is a high-contrast one, as [`crate::controls::field::Look::high_contrast`].
    pub high_contrast: bool,
}

/// Draws the field in `r`: the frame as [`crate::controls::field::draw`] draws it (the accent
/// edge and inner glow when focused, the error ink with an error, the line when disabled), the
/// text, the button column behind a divider with an up and a down chevron (hovered: the hover
/// fill; held: the press fill; at the end it moves towards: faint), and the error message under
/// the box. `caret_on` as for the framed field. Changes nothing but the text's scroll.
pub fn draw(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    field: &mut NumberField,
    look: Look,
    caret_on: bool,
) {
    draw_shaped(p, pal, r, field, look, caret_on, ControlShape::Standard);
}

/// [`draw`] in a [`ControlShape`]: the box (fill, edge, ring) is the shape's, in the shape's
/// state (the pointer over any part of the box is "hovered", `look.focused` is "in use"; an
/// error shows in the error ink as the edge, as [`crate::controls::field::draw_shaped`] does).
/// The divider, the buttons, the text and the error message are drawn as [`draw`] draws them,
/// and the inner glow of a focused standard box is the shape's own ring. Standard is [`draw`],
/// pixel for pixel; under high contrast every shape draws as Standard does. A number box has no
/// bottom edge of its own: the Windows stock kind draws the text box's.
pub fn draw_shaped(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    field: &mut NumberField,
    look: Look,
    caret_on: bool,
    shape: ControlShape,
) {
    if !super::sane(r) {
        return;
    }
    let hc = crate::controls::button::high_contrast(pal, look.high_contrast);
    let ink = error_ink(pal, hc);
    let error = field.error.is_some();
    let edge = if look.disabled {
        pal.line
    } else if error {
        ink
    } else if look.focused {
        pal.accent
    } else if hc {
        pal.line
    } else {
        crate::tokens::legible(mix(pal.line, pal.text, 0.3), pal.field, 3.0)
    };
    let boxed = effective(shape, pal, look.high_contrast).box_style(
        pal,
        BoxPart::Field,
        ControlState {
            hovered: look.hovered != Hit::Outside,
            focused: look.focused,
            disabled: look.disabled,
        },
    );
    if let Some(mut style) = boxed {
        if error && !look.disabled {
            style.edge = Some(Edge {
                color: ink,
                alpha: 1.0,
                width: style.edge.map_or(1.0, |e| e.width),
            });
            style.underline = style.underline.map(|e| Edge {
                color: ink,
                alpha: 1.0,
                ..e
            });
            style.ring = style.ring.map(|e| Edge { color: ink, ..e });
        }
        paint_box(p, r, &style);
    } else {
        p.frame(r, RADIUS, pal.field, edge);
    }
    let col = field.buttons_rect(r);
    // The divider between the text and the buttons, inside the frame's edge.
    let inset = 5.0f32.min(r.h / 2.0);
    p.fill(
        Rect::new(col.x, r.y + inset, p.px(), (r.h - 2.0 * inset).max(0.0)),
        if hc {
            pal.line
        } else {
            mix(pal.line, pal.field, 0.2)
        },
    );
    for (hit, b, icon, at_end) in [
        (
            Hit::Up,
            field.up_rect(r),
            glyph::UP,
            field.value >= field.max,
        ),
        (
            Hit::Down,
            field.down_rect(r),
            glyph::DOWN,
            field.value <= field.min,
        ),
    ] {
        let live = !look.disabled && !at_end;
        let fill_rect = Rect::new(
            b.x + 3.0,
            b.y + 3.0,
            (b.w - 6.0).max(0.0),
            (b.h - 4.0).max(0.0),
        );
        let fill_rect = if hit == Hit::Down {
            Rect::new(fill_rect.x, b.y + 1.0, fill_rect.w, fill_rect.h)
        } else {
            fill_rect
        };
        if live && field.held == hit {
            p.rbox(fill_rect, 3.0, pal.press);
        } else if live && look.hovered == hit {
            p.rbox(fill_rect, 3.0, pal.hover);
        }
        let c = if !live {
            pal.faint
        } else if look.hovered == hit || field.held == hit {
            pal.text
        } else {
            pal.muted
        };
        p.icon(icon, 12.0, b.cx(), b.cy(), c);
    }
    if look.focused && !look.disabled && boxed.is_none() {
        crate::controls::field::focus_glow(p, r, edge, hc);
    }
    let colors = FieldColors {
        text: if look.disabled { pal.faint } else { pal.text },
        placeholder: if look.disabled { pal.faint } else { pal.muted },
        selection: pal.selection,
        caret: if look.disabled { pal.faint } else { pal.text },
    };
    let area = field.text_rect(r);
    let focused = look.focused && !look.disabled;
    field
        .field
        .draw(p, area, Face::Ui, TEXT, &colors, "", focused, caret_on);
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
}

/// [`draw`] with a caret that blinks at the system's rate, as
/// [`crate::controls::field::draw_blinking`] does for the framed field.
#[allow(clippy::too_many_arguments)] // drawing call: a rectangle, the model and its style
pub fn draw_blinking(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    blink: Option<Duration>,
    r: Rect,
    field: &mut NumberField,
    look: Look,
) {
    let caret_on = field
        .field
        .blink_caret(anim, id, blink, look.focused && !look.disabled);
    draw(p, pal, r, field, look, caret_on);
}

#[cfg(test)]
#[path = "number_tests.rs"]
mod tests;
