//! Confirmation for popup pickers. The caller owns placement, events and the saved colour;
//! this layer handles the buttons and tells the caller whether to close.

use super::{CONTENT_H, CONTENT_W, GAP, Layout, Look, Outcome, Part, Picker, ROW_H, focus_ring};
use crate::flyout::Flyout;
use crate::gfx::{Painter, Rect, Rgb};
use crate::keys::{KeyName, Mods};
use crate::overlay::draw_dialog_button;
use crate::popup::PointerOutcome;
use crate::theme::Palette;

/// A flyout sized for the picker and its confirmation buttons. Place it and pass it to
/// [`ConfirmationLayout::new`] before handling input or drawing.
pub fn confirmation_flyout(anchor: Rect) -> Flyout {
    let mut flyout = super::flyout(anchor);
    flyout.set_content_size((CONTENT_W, CONTENT_H + GAP + ROW_H));
    flyout
}

/// The two buttons in the confirmation row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Apply,
    Cancel,
}

/// The stop of a picker's Tab order that has the keyboard: one of its three parts, or one of
/// the confirmation buttons. [`Picker::picker_focus`] gives it for a picker, and
/// [`Form::picker_focus`](crate::settings::Form::picker_focus) for a settings form's open one.
///
/// With confirmation, Tab goes Square, Hue, Hex, Apply, Cancel and back to Square (Shift+Tab
/// the other way); without it, Square, Hue, Hex. A picker made with [`Picker::new`] starts on
/// Square. It is the one answer an application needs to mirror nothing: while it is `Hex`
/// the hex field shows a caret (so a blink is worth a frame), and on `Apply` or `Cancel`
/// Space activates that button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerFocus {
    /// The saturation and brightness square.
    Square,
    /// The hue strip.
    Hue,
    /// The hex field: its caret is the one that blinks.
    Hex,
    /// The Apply button (with confirmation only).
    Apply,
    /// The Cancel button (with confirmation only).
    Cancel,
}

/// Whether a popup event closes the picker. The caller closes on either terminal result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirmation {
    /// Close and keep this colour.
    Applied(Rgb),
    /// Close without saving. The picker itself has gone back to its opening colour.
    Cancelled,
    /// Keep the popup open. Its preview or focus may have changed.
    Open,
}

/// The card and its controls in logical pixels. Recompute after placing or moving the flyout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConfirmationLayout {
    card: Rect,
    /// The square, hue strip, swatches and hex field.
    pub picker: Layout,
    /// The Apply button.
    pub apply: Rect,
    /// The Cancel button.
    pub cancel: Rect,
}

impl ConfirmationLayout {
    /// Lays out the picker inside a placed flyout. In a short window the picker shrinks
    /// vertically first, leaving room for the buttons. An empty flyout has no button hits.
    pub fn new(flyout: &Flyout) -> Self {
        let card = flyout.rect();
        let content = flyout.content_rect();
        let h = content.h.clamp(0.0, CONTENT_H + GAP + ROW_H);
        let w = content.w.clamp(0.0, CONTENT_W);
        let row_h = h.min(ROW_H);
        let base_h = (h - row_h - GAP).max(0.0);
        let mut picker = Layout::new(content);
        // Keep the hex field and hue strip full height when only the square needs to shrink.
        let lost = CONTENT_H - base_h;
        let square_lost = lost.min(picker.square.h);
        picker.square.h -= square_lost;
        for r in [
            &mut picker.hue,
            &mut picker.old,
            &mut picker.new,
            &mut picker.hex,
        ] {
            r.y -= square_lost;
        }
        if lost > square_lost {
            let scale = base_h / (CONTENT_H - square_lost);
            for r in [
                &mut picker.hue,
                &mut picker.old,
                &mut picker.new,
                &mut picker.hex,
            ] {
                r.y = content.y + (r.y - content.y) * scale;
                r.h *= scale;
            }
        }
        let gap = 8.0_f32.min(w / 3.0);
        let button_w = 84.0_f32.min((w - gap) / 2.0);
        let y = content.y + h - row_h;
        let cancel = Rect::new(content.x + w - button_w, y, button_w, row_h);
        let apply = Rect::new(cancel.x - gap - button_w, y, button_w, row_h);
        Self {
            card,
            picker,
            apply,
            cancel,
        }
    }

    fn button_at(&self, x: f32, y: f32) -> Option<Button> {
        [(Button::Apply, self.apply), (Button::Cancel, self.cancel)]
            .into_iter()
            .find(|(_, r)| r.w > 0.0 && r.h > 0.0 && r.contains(x, y))
            .map(|(button, _)| button)
    }
}

/// Lets go of a press the window lost: [`let_go`](Self::let_go).
impl crate::press::LetGo for Picker {
    fn let_go(&mut self) -> bool {
        Picker::let_go(self)
    }
}

impl Picker {
    /// The button with keyboard focus, if any. Otherwise [`Picker::focus`] gives the part
    /// with focus.
    pub fn confirmation_focus(&self) -> Option<Button> {
        self.button_focus
    }

    /// The stop of the Tab order with the keyboard: the focused confirmation button if there
    /// is one ([`Picker::confirmation_focus`]), otherwise the part with focus
    /// ([`Picker::focus`]). A picker without confirmation is only ever on a part.
    pub fn picker_focus(&self) -> PickerFocus {
        match (self.button_focus, self.focus) {
            (Some(Button::Apply), _) => PickerFocus::Apply,
            (Some(Button::Cancel), _) => PickerFocus::Cancel,
            (None, Part::Square) => PickerFocus::Square,
            (None, Part::Hue) => PickerFocus::Hue,
            (None, Part::Hex) => PickerFocus::Hex,
        }
    }

    /// Whether the last [`Confirmation::Applied`] this picker answered was an explicit apply:
    /// the Apply button (pressed and released on it), Enter, or Space with Apply focused. False
    /// when it came from a press outside the card, which applies too but is the user leaving
    /// the popup rather than choosing; false after [`Confirmation::Cancelled`] and before any
    /// answer. `Applied` carries the colour whether or not it differs from the one the picker
    /// opened on, so an explicit apply of the same colour is still told apart from a
    /// dismissal by this. Read it right after the answer: the next answer replaces it.
    pub fn applied_explicitly(&self) -> bool {
        self.explicit
    }

    fn finish_confirmation(&mut self, button: Button) -> Confirmation {
        self.release();
        self.button_held = None;
        self.button_hover = None;
        self.button_focus = None;
        self.explicit = button == Button::Apply;
        match button {
            Button::Apply => {
                self.show_hex();
                Confirmation::Applied(self.rgb())
            }
            Button::Cancel => {
                self.cancel();
                Confirmation::Cancelled
            }
        }
    }

    /// Sends a press to the popup. Outside the placed card it applies at once, including on
    /// the anchor when the anchor is outside the card. A button instead waits for release.
    /// Non-finite coordinates and an unplaced card never apply a colour.
    pub fn press_with_confirmation(
        &mut self,
        layout: &ConfirmationLayout,
        x: f32,
        y: f32,
    ) -> Confirmation {
        self.release();
        self.button_held = None;
        if !x.is_finite() || !y.is_finite() || !(layout.card.w > 0.0 && layout.card.h > 0.0) {
            return Confirmation::Open;
        }
        if !layout.card.contains(x, y) {
            let answer = self.finish_confirmation(Button::Apply);
            self.explicit = false;
            return answer;
        }
        self.button_hover = layout.button_at(x, y);
        if let Some(button) = self.button_hover {
            self.set_focus(Part::Square);
            self.button_focus = Some(button);
            self.button_held = Some(button);
        } else if layout.picker.hex.bottom() > layout.picker.square.y {
            let l = &layout.picker;
            if self.press(l, x, y) != Outcome::None || self.held().is_some() {
                self.button_focus = None;
            }
        }
        Confirmation::Open
    }

    /// Moves the pointer, updating the button hover or dragging a held colour control.
    /// Returns whether the popup needs to be redrawn. Hex selection is still the caller's
    /// job, using the field and the caret stops from [`super::Cache`].
    pub fn pointer_with_confirmation(
        &mut self,
        layout: &ConfirmationLayout,
        x: f32,
        y: f32,
    ) -> bool {
        let hover = layout.button_at(x, y);
        let redraw = std::mem::replace(&mut self.button_hover, hover) != hover;
        self.drag(&layout.picker, x, y) != Outcome::None || redraw
    }

    /// [`pointer_with_confirmation`](Picker::pointer_with_confirmation), also saying whether
    /// the move is the popup's: on the card, or part of a press that began on it (a colour
    /// control or a button still held, wherever the pointer has gone). See
    /// [`popup`](crate::popup) for the routing rule. A point that is not a number changes
    /// nothing and is over nothing.
    pub fn route_pointer_with_confirmation(
        &mut self,
        layout: &ConfirmationLayout,
        x: f32,
        y: f32,
    ) -> PointerOutcome {
        if !x.is_finite() || !y.is_finite() {
            return PointerOutcome::default();
        }
        let changed = self.pointer_with_confirmation(layout, x, y);
        let over =
            layout.card.contains(x, y) || self.held().is_some() || self.button_held.is_some();
        PointerOutcome::new(over, changed)
    }

    /// Drops a press under way with no answer, for when the window lost the pointer (where a
    /// release would act on what is under it): a held part of the square or the strip is let
    /// go with its colour where the drag left it, as [`release`](Picker::release) does, and a
    /// pressed Apply or Cancel button neither applies nor cancels. The popup stays open, and
    /// the colour is not put back (that is [`cancel`](Picker::cancel)). True when there was a
    /// press. Works with or without the confirmation buttons.
    ///
    /// One call lets go of every such widget: this is the widget's
    /// [`press::LetGo`](crate::press::LetGo), for the list an application gives
    /// [`press::let_go_all`](crate::press::let_go_all) on a lost press, a lost keyboard and a
    /// change of scale.
    pub fn let_go(&mut self) -> bool {
        let part = self.release();
        let button = self.button_held.take().is_some();
        part || button
    }

    /// Ends a drag or activates a button if the press and release were both on that button.
    /// Releasing outside, even after a drag, does not close the popup.
    pub fn release_with_confirmation(
        &mut self,
        layout: &ConfirmationLayout,
        x: f32,
        y: f32,
    ) -> Confirmation {
        self.release();
        self.button_hover = layout.button_at(x, y);
        if let Some(button) = self.button_held.take()
            && self.button_hover == Some(button)
        {
            return self.finish_confirmation(button);
        }
        Confirmation::Open
    }

    /// Handles a key in the popup. Enter applies and Escape cancels from any part. Tab cycles
    /// through square, hue, hex, Apply and Cancel (Shift reverses it); Space activates the
    /// focused button. Other keys go to the focused colour control, if any.
    pub fn key_with_confirmation(
        &mut self,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
    ) -> Confirmation {
        match key {
            KeyName::Enter => return self.finish_confirmation(Button::Apply),
            KeyName::Escape => return self.finish_confirmation(Button::Cancel),
            KeyName::Tab => match (self.button_focus, self.focus(), mods.shift) {
                (None, Part::Hex, false) | (Some(Button::Cancel), _, true) => {
                    self.set_focus(Part::Square);
                    self.button_focus = Some(Button::Apply);
                }
                (None, Part::Square, true) | (Some(Button::Apply), _, false) => {
                    self.button_focus = Some(Button::Cancel);
                }
                (Some(Button::Apply), _, true) => {
                    self.button_focus = None;
                    self.set_focus(Part::Hex);
                }
                (Some(Button::Cancel), _, false) => {
                    self.button_focus = None;
                    self.set_focus(Part::Square);
                }
                (None, _, back) => self.tab(back),
            },
            _ => {
                if let Some(button) = self.button_focus {
                    if *key == KeyName::Space && !mods.ctrl && !mods.alt {
                        return self.finish_confirmation(button);
                    }
                } else {
                    self.key(key, mods, typed);
                }
            }
        }
        Confirmation::Open
    }
}

/// How the confirmation popup is drawn.
#[derive(Clone, Copy, Debug, Default)]
pub struct ConfirmationLook {
    /// The keyboard focus ring and the caret's blink phase.
    pub picker: Look,
    /// Keep the buttons' system contrast colours instead of blending hover and press fills.
    pub high_contrast: bool,
}

/// Draws the picker with Apply and Cancel beneath it, with the same palette and button pieces
/// as the toolkit's dialogs. Button drawing is clipped to the card and to each button.
pub fn draw_picker_with_confirmation(
    p: &mut Painter,
    pal: &Palette,
    layout: &ConfirmationLayout,
    picker: &mut Picker,
    cache: &mut super::Cache,
    look: ConfirmationLook,
) {
    let card = layout.card;
    super::draw_picker_contrast(
        p,
        pal,
        card,
        &layout.picker,
        picker,
        cache,
        Look {
            ring: look.picker.ring && picker.button_focus.is_none(),
            caret_on: look.picker.caret_on,
        },
        look.high_contrast,
    );
    let clip = p.clip(card.inset(1.0));
    for (button, r, label, primary) in [
        (Button::Apply, layout.apply, "Apply", true),
        (Button::Cancel, layout.cancel, "Cancel", false),
    ] {
        if !(r.w > 0.0 && r.h > 0.0) {
            continue;
        }
        if look.picker.ring && picker.button_focus == Some(button) {
            focus_ring(p, pal, r, 5.0);
        }
        let clip = p.clip(r);
        draw_dialog_button(
            p,
            pal,
            r,
            label,
            primary,
            !look.high_contrast && picker.button_hover == Some(button),
            picker.button_held == Some(button),
        );
        p.restore(clip);
    }
    p.restore(clip);
}

#[cfg(test)]
mod tests;
