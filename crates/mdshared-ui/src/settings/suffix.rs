//! A Show/Hide word and a button on a settings text row ([`Form::show_with_suffix`]): the
//! row of an API key, where the key can be shown for a moment and a "Test connection" button
//! sits after the box. The row stays an ordinary [`Row::Text`](super::Row::Text), secret or
//! not, with a mark by its id ([`FieldSuffix`]), as [`Form::show_with_controls`] marks an
//! action row.
//!
//! - **The Show/Hide word** ([`Slot::ShowSecret`], [`FieldSuffix::show_secret`]) sits inside
//!   the right end of the box, a subtle button 6 px shorter than the box and 3 px in from its
//!   edges. It says "Show" while the dots are drawn and "Hide" while the text is, and is as wide
//!   as the wider of the two words, so the box does not change when the word does. The text
//!   stops 6 px before it. It is drawn only on a **secret** row: on any other row there is
//!   nothing to show, and the part is neither drawn nor a Tab stop until the row is secret.
//! - **The button** ([`Slot::Button`], [`FieldSuffix::button`]) sits after the box, as wide as
//!   its word, with its right edge where an unmarked row's box would end. The box gives up the
//!   room (the button's width and [`TRAILING_GAP`](super::TRAILING_GAP)) at its right, so
//!   [`Form::control_rect`] is still the text box, [`TEXT_W`](super::TEXT_W) wide, and nothing
//!   the application draws against it moves.
//!
//! **Showing is view state.** Pressing the Show word, or [`Form::set_secret_shown`] (for a
//! shortcut such as Ctrl+Shift+U, or to hide the key again when the page changes), only draws
//! the text instead of the dots: the row's value, the caret and the selection are unchanged,
//! and the press is [`Outcome::Redraw`]. [`Form::is_secret_shown`] reads it. The form keeps it
//! by the row's id through [`Form::set_rows`], so a row rebuilt with new text stays shown. A
//! shown key is still a secret: **Copy and Cut stay refused, undo stays off and no undo step
//! is recorded, its debug print is still redacted, and an application's accessibility node for
//! it stays a password field** ([`crate::a11y::text_input`] with `secret` true). There is no
//! opt-in for copying a shown key.
//!
//! **Keyboard.** Tab goes field, Show/Hide, the button, then the next row; Shift+Tab goes back.
//! Enter and Space on the Show word or the button act as a click does. While one of them has the
//! keyboard the field has not: typed characters do nothing ([`Outcome::Unused`]), Up and Down
//! leave the row, there is no caret, [`Form::focused_text_id`] is `None`, and the edit menu and
//! an input method's composition are refused. A click in the text, [`Form::focus_row`] or
//! [`Form::context_menu`] on the field puts the keyboard back in it.
//!
//! **What comes back.** Pressing the button is [`Outcome::Action`] with the row's id, and
//! [`Form::take_control_press`] then gives slot [`Slot::Button`]. Pressing the Show word is
//! [`Outcome::Redraw`], and nothing is reported for the application to take. A press on the
//! Show word leaves the keyboard in the field, so that typing goes on after a click.
//!
//! A disabled or plain row has no suffix (the parts are not hit and not stops; the button is
//! faded with the box), and neither has a row shown as a colour or a combo box.
//!
//! Nothing here moves a form that has no mark: it lays out, draws and takes keys as it did.
//!
//! Deliberately not here: more than one button, an icon, a pill, a menu, a Show word on a row
//! that is not secret, a way to copy a shown key, a mark for [`pages`](super::pages) forms or
//! for [`FramedField`](crate::controls::field::FramedField), and the application's own meaning
//! of a press (the Test result stays in the application's help line).

use super::{Drag, Form, Look, Outcome, Row, Slot, TRAILING_GAP, Target};
use crate::controls::button;
use crate::gfx::{Painter, Rect};
use crate::keys::KeyName;
use crate::theme::Palette as Colors;

/// The room between the box's edge and the Show word, on its top, right and bottom.
const INSET: f32 = 3.0;
/// The room between the end of the text and the Show word.
const TEXT_GAP: f32 = 6.0;

/// The parts added to a settings text row by [`Form::show_with_suffix`]. A part not given is
/// not drawn and its place stays empty.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct FieldSuffix {
    button: Option<String>,
    show_secret: Option<(String, String)>,
}

impl FieldSuffix {
    /// No parts.
    pub fn new() -> FieldSuffix {
        FieldSuffix::default()
    }

    /// A button after the box with `text`; an empty word takes it away.
    pub fn button(mut self, text: impl Into<String>) -> FieldSuffix {
        let text = text.into();
        self.button = (!text.is_empty()).then_some(text);
        self
    }

    /// A word inside the box's right end that shows or hides a secret row's text: `show` while
    /// it is hidden, `hide` while it is shown. If either word is empty there is no part.
    pub fn show_secret(mut self, show: impl Into<String>, hide: impl Into<String>) -> FieldSuffix {
        let (show, hide) = (show.into(), hide.into());
        self.show_secret = (!show.is_empty() && !hide.is_empty()).then_some((show, hide));
        self
    }

    /// The button's word, if there is a button.
    pub fn button_text(&self) -> Option<&str> {
        self.button.as_deref()
    }

    /// The Show word and the Hide word, if there is a Show/Hide part.
    pub fn show_secret_words(&self) -> Option<(&str, &str)> {
        self.show_secret
            .as_ref()
            .map(|(s, h)| (s.as_str(), h.as_str()))
    }
}

/// The marks of the form's text rows and which secrets are shown, both by id. One field of the
/// form, so the form gains one name for all of it.
#[derive(Default)]
pub(super) struct Suffixes {
    marks: Vec<(u32, FieldSuffix)>,
    shown: Vec<u32>,
}

impl Suffixes {
    /// Applies the shown state to a field the form has just built for row `id`.
    pub(super) fn apply(&self, id: u32, field: &mut crate::textfield::TextField) {
        field.set_secret_shown(self.shown.contains(&id));
    }
}

/// Where the parts of a marked row are, empty for one it lacks.
#[derive(Clone, Copy, Default)]
struct Parts {
    field: Rect,
    show: Rect,
    button: Rect,
}

impl Form {
    /// Marks the text row `id` with `suffix` (see the [module](self)); kept by id through
    /// [`set_rows`](Self::set_rows), replaced by a second call for the same id, and taken away
    /// by [`FieldSuffix::default`]. Returns whether the form has a text row with that id now.
    pub fn show_with_suffix(&mut self, id: u32, suffix: FieldSuffix) -> bool {
        self.suffix.marks.retain(|(k, _)| *k != id);
        if suffix != FieldSuffix::default() {
            self.suffix.marks.push((id, suffix));
        }
        self.laid = false;
        self.rows
            .iter()
            .any(|r| matches!(r, Row::Text { id: k, .. } if *k == id))
    }

    /// Whether the secret text row `id` is drawn as text now: true only for a secret text row
    /// that was shown by the Show word or [`set_secret_shown`](Self::set_secret_shown).
    pub fn is_secret_shown(&self, id: u32) -> bool {
        self.secret_row_of(id)
            .is_some_and(|i| self.fields[i].secret_shown())
    }

    /// Shows or hides the text of the secret row `id`, as the Show word does, for a shortcut or
    /// to hide a key when the page changes. It works on a row with no Show word. False when
    /// there is no secret text row with that id (nothing changed). The value, caret and
    /// selection are untouched; Copy, Cut and undo stay refused whichever way it is set.
    pub fn set_secret_shown(&mut self, id: u32, on: bool) -> bool {
        let Some(i) = self.secret_row_of(id) else {
            return false;
        };
        self.suffix.shown.retain(|k| *k != id);
        if on {
            self.suffix.shown.push(id);
        }
        self.fields[i].set_secret_shown(on);
        true
    }

    /// The id of the text row whose box has the keyboard, else `None`: not a row that is not a
    /// text row, not a text row whose Show word or button has the keyboard, not the Close
    /// button. For a caret blink, the edit menu's anchor and an input method.
    pub fn focused_text_id(&self) -> Option<u32> {
        self.focused_text().and_then(|i| self.rows[i].id())
    }

    fn secret_row_of(&self, id: u32) -> Option<usize> {
        self.rows
            .iter()
            .position(|r| matches!(r, Row::Text { id: k, secret: true, .. } if *k == id))
    }

    /// The mark of text row `i` when it counts: a text row that is not a note, a value, a
    /// colour or a combo box.
    pub(super) fn suffix_of(&self, i: usize) -> Option<&FieldSuffix> {
        if self.suffix.marks.is_empty() {
            return None;
        }
        let Some(Row::Text { id, .. }) = self.rows.get(i) else {
            return None;
        };
        if self.is_plain(i) || self.is_colour(i) || self.is_combo(i) {
            return None;
        }
        self.suffix
            .marks
            .iter()
            .find(|(k, _)| k == id)
            .map(|(_, s)| s)
    }

    /// Whether row `i` shows a Show/Hide word: the part is given and the row is secret.
    fn has_show(&self, i: usize) -> bool {
        matches!(self.rows.get(i), Some(Row::Text { secret: true, .. }))
            && self.suffix_of(i).is_some_and(|s| s.show_secret.is_some())
    }

    /// The widths of row `i`'s parts: the button's and the Show word's, measured with `p`.
    pub(super) fn look_suffix(&self, p: &mut Painter, i: usize) -> Look {
        let Some(s) = self.suffix_of(i) else {
            return Look::None;
        };
        let button = s.button.as_deref().map_or(0.0, |t| {
            button::width(p, t, button::Kind::Secondary).max(0.0)
        });
        let toggle = match (&s.show_secret, self.has_show(i)) {
            (Some((show, hide)), true) => button::width(p, show, button::Kind::Subtle)
                .max(button::width(p, hide, button::Kind::Subtle))
                .max(0.0),
            _ => 0.0,
        };
        if button <= 0.0 && toggle <= 0.0 {
            return Look::None;
        }
        Look::Suffix(button, toggle)
    }

    /// The room the button takes from the right of row `i`'s box, with the gap before it; 0
    /// for a row with no button.
    pub(super) fn suffix_room(&self, i: usize) -> f32 {
        match self.looks.get(i) {
            Some(Look::Suffix(button, _)) if *button > 0.0 => button.round() + TRAILING_GAP,
            _ => 0.0,
        }
    }

    /// Where the parts of row `i` are, as last laid out and scrolled.
    fn suffix_parts(&self, i: usize) -> Parts {
        let Some(Look::Suffix(button_w, toggle_w)) = self.looks.get(i) else {
            return Parts::default();
        };
        if self.suffix_of(i).is_none() || !self.geometry_ready() {
            return Parts::default();
        }
        let c = self.control_rect(i);
        let row = self.row_rect(i);
        // The style's height on an inline page (K-set), else 28.
        let control_h = self.control_h();
        let show = if *toggle_w > 0.0 && self.has_show(i) {
            let w = toggle_w.round();
            Rect::new(
                c.right() - INSET - w,
                c.y + INSET,
                w,
                (control_h - 2.0 * INSET).max(0.0),
            )
        } else {
            Rect::default()
        };
        let button = if *button_w > 0.0 {
            let w = button_w.round();
            Rect::new(row.right() - 14.0 - w, c.y, w, control_h)
        } else {
            Rect::default()
        };
        Parts {
            field: c,
            show,
            button,
        }
    }

    /// Where `slot` of text row `i` is, empty for a part the row lacks.
    pub(super) fn suffix_rect(&self, i: usize, slot: Slot) -> Rect {
        let s = self.suffix_parts(i);
        match slot {
            Slot::Field => s.field,
            Slot::ShowSecret => s.show,
            Slot::Button => s.button,
            _ => Rect::default(),
        }
    }

    /// The width of the text area of row `i` inside the box, `plain` when no Show word is
    /// drawn (it ends before the word then).
    pub(super) fn suffix_text_w(&self, i: usize, c: Rect, plain: f32) -> f32 {
        let show = self.suffix_parts(i).show;
        if show.w > 0.0 {
            (show.x - TEXT_GAP - (c.x + 10.0)).max(0.0)
        } else {
            plain
        }
    }

    /// The parts of text row `i` the keyboard stops on, left to right: the field, then the Show
    /// word, then the button. Empty for a row with no part to stop on, which is not marked at
    /// all as far as the keyboard goes.
    pub(super) fn suffix_slots(&self, i: usize) -> Vec<Slot> {
        if self.is_inert(i) {
            return Vec::new();
        }
        let Some(s) = self.suffix_of(i) else {
            return Vec::new();
        };
        let mut v = Vec::new();
        if self.has_show(i) {
            v.push(Slot::ShowSecret);
        }
        if s.button.is_some() {
            v.push(Slot::Button);
        }
        if !v.is_empty() {
            v.insert(0, Slot::Field);
        }
        v
    }

    /// What `(x, y)` is on in text row `i`: a part, the box or the row. The parts come first,
    /// the Show word being inside the box.
    pub(super) fn text_target(&self, i: usize, x: f32, y: f32) -> Target {
        let s = self.suffix_parts(i);
        for (slot, r) in [(Slot::ShowSecret, s.show), (Slot::Button, s.button)] {
            if r.w > 0.0 && r.contains(x, y) {
                return Target::Control(i, slot);
            }
        }
        if self.control_rect(i).contains(x, y) {
            Target::Text(i)
        } else {
            Target::Row(i)
        }
    }

    /// Whether the keyboard, in row `i`, is in the box rather than on one of its parts.
    pub(super) fn field_has_keyboard(&self, i: usize) -> bool {
        matches!(self.slot_at_focus(i), None | Some(Slot::Field))
    }

    /// Flips what the Show word shows for text row `i`.
    pub(super) fn toggle_reveal(&mut self, i: usize) -> Outcome {
        match self.rows.get(i).and_then(Row::id) {
            Some(id) => {
                let on = !self.is_secret_shown(id);
                self.set_secret_shown(id, on);
                Outcome::Redraw
            }
            None => Outcome::None,
        }
    }

    /// A key while the keyboard is on the Show word or the button of text row `f`; `None` when
    /// it is in the box (the box takes the key).
    pub(super) fn suffix_key(&mut self, f: usize, key: &KeyName) -> Option<Outcome> {
        let slot = match self.slot_at_focus(f)? {
            slot @ (Slot::ShowSecret | Slot::Button) => slot,
            _ => return None,
        };
        Some(match key {
            KeyName::Enter | KeyName::Space => self.activate_slot(f, slot, true),
            KeyName::Up | KeyName::Down => {
                self.move_focus(*key == KeyName::Down);
                Outcome::Redraw
            }
            _ => Outcome::Unused,
        })
    }

    /// Draws the parts of text row `i`; `ring_on` shows the keyboard's ring on the one it is on.
    /// The Show word and the button are drawn over what the box drew.
    pub(super) fn draw_suffix(&self, p: &mut Painter, pal: &Colors, i: usize, ring_on: bool) {
        let Some(s) = self.suffix_of(i) else {
            return;
        };
        let parts = self.suffix_parts(i);
        let on = if ring_on { self.slot_at_focus(i) } else { None };
        // A selection drag does not light what it passes over.
        let calm = !matches!(self.drag, Drag::Text(_)) && !self.text_pointer.held;
        let hot = |slot| calm && self.hover == Some(Target::Control(i, slot));
        let held = |slot| hot(slot) && self.pressed == Some(Target::Control(i, slot));
        let look = |slot| button::Look {
            hovered: hot(slot),
            pressed: held(slot),
            focused: on == Some(slot),
            ..button::Look::default()
        };
        if let Some((show, hide)) = s.show_secret_words().filter(|_| parts.show.w > 0.0) {
            let word = if self.is_secret_shown(self.rows[i].id().unwrap_or(0)) {
                hide
            } else {
                show
            };
            button::draw(
                p,
                pal,
                parts.show,
                word,
                button::Kind::Subtle,
                look(Slot::ShowSecret),
            );
        }
        if let Some(text) = s.button_text().filter(|_| parts.button.w > 0.0) {
            button::draw(
                p,
                pal,
                parts.button,
                text,
                button::Kind::Secondary,
                look(Slot::Button),
            );
            if self.is_off(i) {
                // The box is faded by the row; the button is outside it.
                let ground = if self.inline.is_some() {
                    self.card_colour(pal)
                } else {
                    pal.popup
                };
                p.rbox_a(parts.button.inset(-1.0), 7.0, ground, 0.55);
            }
        }
    }
}
