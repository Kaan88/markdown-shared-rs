//! A short label in a pill, such as a recipient or a tag. Only the optional remove button
//! takes pointer and keyboard input. The caller owns the collection and removes the chip when
//! this model says so; the model does not choose where focus goes after removal.

use super::{ChoiceLook, button, plain, sane};
use crate::gfx::{Face, Painter, Rect};
use crate::glyph;
use crate::keys::{KeyName, Mods};
use crate::press_feedback::{Feel, Part, PressFeedback};
use crate::theme::Palette;

/// The logical height of a chip at its natural size.
pub const HEIGHT: f32 = 28.0;
const PAD: f32 = 10.0;
const REMOVE: f32 = 24.0;
const REMOVE_INSET: f32 = 2.0;
/// The width a remove button adds to a chip, for pieces that lay chips out themselves.
pub(crate) const REMOVE_W: f32 = REMOVE + REMOVE_INSET;
const TEXT: f32 = 13.0;

/// A label and an optional remove button, with no stored rectangle.
#[derive(Clone, Debug)]
pub struct Chip {
    label: String,
    removable: bool,
    held: bool,
}

/// Lets go of a press the window lost: [`cancel`](Self::cancel).
impl crate::press::LetGo for Chip {
    fn let_go(&mut self) -> bool {
        let held = self.held;
        self.cancel();
        held
    }
}

impl Chip {
    /// A chip with `label` and no remove button. An empty label is allowed.
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            removable: false,
            held: false,
        }
    }

    /// Adds a remove button. The body of the chip remains passive.
    pub fn removable(mut self) -> Self {
        self.removable = true;
        self
    }

    /// The chip's label, also useful for naming its remove button in the application.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The width of the label, padding and (if present) its remove button in logical pixels.
    pub fn width(&self, p: &mut Painter) -> f32 {
        (p.measure(Face::Ui, TEXT, self.label()) + 2.0 * PAD).ceil()
            + if self.removable {
                REMOVE + REMOVE_INSET
            } else {
                0.0
            }
    }

    /// The remove button inside `r`, at the right of the chip, or `None` for a plain chip or
    /// one too small to show the button. Register only an enabled, visible remove button in
    /// `Focus`. The rectangle is shared by drawing and hits.
    pub fn remove_rect(&self, r: Rect) -> Option<Rect> {
        (self.removable && sane(r) && r.w >= REMOVE + PAD && r.h >= 12.0).then(|| {
            let h = (r.h - 4.0).min(20.0);
            Rect::new(
                r.right() - REMOVE - REMOVE_INSET,
                r.cy() - h / 2.0,
                REMOVE,
                h,
            )
        })
    }

    /// Holds a primary press on the enabled remove button. Presses on the label do nothing.
    pub fn press(&mut self, r: Rect, x: f32, y: f32) -> bool {
        self.held = self
            .remove_rect(r)
            .is_some_and(|remove| remove.contains(x, y));
        self.held
    }

    /// Answers `true` to request removal only after a held press is released over the button.
    pub fn release(&mut self, r: Rect, x: f32, y: f32) -> bool {
        std::mem::take(&mut self.held)
            && self
                .remove_rect(r)
                .is_some_and(|remove| remove.contains(x, y))
    }

    /// Whether a press on the remove button is held, for pieces that draw chips themselves.
    pub(crate) fn held(&self) -> bool {
        self.held
    }

    /// Drops a held press without removing the chip, for example after the window loses focus.
    ///
    /// One call lets go of every such widget: this is the widget's
    /// [`press::LetGo`](crate::press::LetGo), for the list an application gives
    /// [`press::let_go_all`](crate::press::let_go_all) on a lost press, a lost keyboard and a
    /// change of scale.
    pub fn cancel(&mut self) {
        self.held = false;
    }

    /// Enter, Space, Delete or Backspace requests removal from the enabled, focused remove
    /// button, without Control or Alt. The caller omits repeats and handles the actual removal.
    pub fn key(&self, key: &KeyName, mods: Mods) -> bool {
        self.removable
            && plain(mods)
            && matches!(
                key,
                KeyName::Enter | KeyName::Space | KeyName::Delete | KeyName::Backspace
            )
    }
}

/// Draws the label and the optional remove button without changing the chip. `look.hovered`
/// and `look.focused` describe the remove button, not the body. The model supplies the held
/// state. A chip elides its label before the button and draws nothing in an invalid rectangle.
pub fn draw(p: &mut Painter, pal: &Palette, r: Rect, chip: &Chip, look: ChoiceLook) {
    draw_in(p, pal, r, r, chip, look);
}

/// [`draw`] with the pill (`body`) and the place its content is laid out in (`layout`) apart:
/// the label, the remove button and the clip follow `layout`, the pill's frame follows `body`.
/// With the two equal it is [`draw`].
fn draw_in(
    p: &mut Painter,
    pal: &Palette,
    body: Rect,
    layout: Rect,
    chip: &Chip,
    look: ChoiceLook,
) {
    let r = layout;
    if !sane(r) || !sane(body) {
        return;
    }
    let remove = chip.remove_rect(r);
    let radius = body.h / 2.0;
    let edge = if button::high_contrast(pal, look.high_contrast) {
        pal.line
    } else {
        pal.popup_line
    };
    p.frame(body, radius, pal.field, edge);
    let clip = p.clip(r);
    let right = remove.map_or(r.right(), |remove| remove.x);
    p.text(
        Face::Ui,
        TEXT,
        r.x + PAD,
        r.cy(),
        chip.label(),
        look.ink(pal),
        (right - r.x - 2.0 * PAD).max(0.0),
    );
    if let Some(remove) = remove {
        if look.hovered && !look.disabled {
            p.rbox(
                remove,
                remove.h / 2.0,
                ChoiceLook {
                    pressed: chip.held,
                    ..look
                }
                .fill(pal),
            );
        }
        // Keep the ring inside the remove target, away from the curved outer pill edge.
        if look.focused && !look.disabled {
            let ring = remove.inset(2.0);
            p.outline(ring, ring.h / 2.0, pal.accent);
        }
        p.icon(glyph::CLOSE, 12.0, remove.cx(), remove.cy(), look.ink(pal));
    }
    p.restore(clip);
}

/// [`draw`] with a press feedback ([`PressFeedback`]) for the chip's body: `feel` is the body's
/// hover and press (`look` still describes the remove button, as for [`draw`]).
///
/// With [`PressFeedback::Standard`] it is [`draw`], pixel for pixel, and `feel` is not read.
/// With another kind the pill is the rectangle [`PressFeedback::begin`] answers for it (moved
/// and scaled, shadow first) and the wash is laid over it; the content is not re-laid out: the
/// label and the remove button keep the size and places they have in `r` (so a chip that
/// shows its remove button at rest shows it pressed, and the label is cut as it is at rest) and
/// move with the pill. The remove button's hit rectangle, from `r`, does not move, which is
/// 1 px for a lift. The wash is cut where it would take the label under 4.5:1. A rectangle with
/// a side that is not positive or not finite draws nothing.
#[allow(clippy::too_many_arguments)] // the arguments of `draw`, the kind of feedback and its state
pub fn draw_feedback(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    chip: &Chip,
    look: ChoiceLook,
    feedback: PressFeedback,
    feel: Feel,
) {
    if feedback.is_standard() || look.disabled || !sane(r) {
        return draw(p, pal, r, chip, look);
    }
    let radius = r.h / 2.0;
    let moved = feedback.begin(p, pal, r, radius, Part::Chip, false, feel);
    draw_in(p, pal, moved, PressFeedback::layout(r, moved), chip, look);
    feedback.finish_reading(
        p,
        pal,
        moved,
        moved.h / 2.0,
        Part::Chip,
        false,
        feel,
        &[(pal.field, look.ink(pal))],
        true,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        controls::tests::{PALETTES, pixel},
        focus::Focus,
        gfx::Gfx,
    };
    use mdshared_text::Bitmap;

    const R: Rect = Rect::new(8.0, 8.0, 120.0, HEIGHT);

    #[test]
    fn only_the_remove_button_is_a_pointer_and_keyboard_target() {
        let mut chip = Chip::new("alex@example.test").removable();
        let r = chip.remove_rect(R).unwrap();
        assert!(!chip.press(R, 28.0, r.cy()));
        assert!(!chip.release(R, r.cx(), r.cy()));
        assert!(chip.press(R, r.cx(), r.cy()));
        assert!(!chip.release(R, r.right(), r.cy()));
        assert!(chip.press(R, r.cx(), r.cy()));
        chip.cancel();
        assert!(!chip.release(R, r.cx(), r.cy()));
        assert!(chip.press(R, r.cx(), r.cy()));
        assert!(chip.release(R, r.cx(), r.cy()));
        assert!(!chip.release(R, r.cx(), r.cy()));
        let mut focus = Focus::new();
        focus.begin_frame();
        focus.add("remove");
        focus.end_frame();
        assert!(focus.tab(false));
        assert!(focus.ring_visible("remove"));
        for key in [
            KeyName::Enter,
            KeyName::Space,
            KeyName::Delete,
            KeyName::Backspace,
        ] {
            assert!(chip.key(&key, Mods::default()));
        }
        assert!(!chip.key(&KeyName::Tab, Mods::default()));
        assert!(!chip.key(
            &KeyName::Delete,
            Mods {
                ctrl: true,
                ..Mods::default()
            }
        ));
        assert!(!Chip::new(chip.label()).key(&KeyName::Space, Mods::default()));
        assert!(
            chip.remove_rect(Rect::new(0.0, 0.0, 16.0, HEIGHT))
                .is_none()
        );
    }

    #[test]
    fn removal_drawing_keeps_the_label_clear_and_only_the_button_lights_up() {
        let mut gfx = Gfx::new();
        let plain = Chip::new("Alex");
        let mut chip = plain.clone().removable();
        let r = chip.remove_rect(R).unwrap();
        for pal in PALETTES {
            let mut render = |chip: &Chip, look| {
                let mut bmp = Bitmap::new(144, 46);
                bmp.clear(pal.page);
                draw(
                    &mut Painter::new(&mut bmp, &mut gfx, 1.0),
                    &pal,
                    R,
                    chip,
                    look,
                );
                bmp
            };
            let rest = render(&chip, ChoiceLook::default());
            let no_button = render(&plain, ChoiceLook::default());
            assert_eq!(pixel(&rest, 50, 12), pal.field);
            assert_eq!(pixel(&rest, 124, 22), pal.field);
            assert!(
                (96..122).any(|x| (14..31).any(|y| pixel(&rest, x, y) != pixel(&no_button, x, y)))
            );
            assert!((19..49).any(|x| (14..31).any(|y| pixel(&rest, x, y) != pal.field)));
            chip.press(R, r.cx(), r.cy());
            let held = render(
                &chip,
                ChoiceLook {
                    hovered: true,
                    ..ChoiceLook::default()
                },
            );
            assert_eq!(pixel(&held, 105, 17), pal.press);
            assert_eq!(pixel(&held, 50, 12), pal.field);
        }
        let mut bmp = Bitmap::new(1, 1);
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        let natural = Rect::new(0.0, 0.0, chip.width(&mut p), HEIGHT);
        let available = chip.remove_rect(natural).unwrap().x - 2.0 * PAD;
        assert!(available >= p.measure(Face::Ui, TEXT, chip.label()));
        assert_eq!(
            chip.width(&mut p) - plain.width(&mut p),
            REMOVE + REMOVE_INSET
        );
    }

    #[test]
    fn the_remove_focus_ring_stays_whole_inside_the_pill_at_both_scales() {
        let mut gfx = Gfx::new();
        let chip = Chip::new("Alex").removable();
        let ring = chip.remove_rect(R).unwrap().inset(2.0);
        for pal in PALETTES {
            for scale in [1.0, 1.5] {
                let mut render = |focused| {
                    let mut bmp = Bitmap::new(220, 80);
                    bmp.clear(pal.page);
                    draw(
                        &mut Painter::new(&mut bmp, &mut gfx, scale),
                        &pal,
                        R,
                        &chip,
                        ChoiceLook {
                            focused,
                            hovered: true,
                            ..ChoiceLook::default()
                        },
                    );
                    bmp
                };
                let rest = render(false);
                let focused = render(true);
                let s = |v: f32| (v * scale).round() as usize;
                let x = s(ring.cx());
                let y = s(ring.cy());
                for (x, y) in [
                    (x, s(ring.y)),
                    (x, s(ring.bottom()) - 1),
                    (s(ring.x), y),
                    (s(ring.right()) - 1, y),
                ] {
                    let c = pixel(&focused, x, y);
                    // A cardinal point may land half a pixel off-centre on the arc.
                    assert!(
                        c.into_iter()
                            .zip(pal.accent)
                            .all(|(a, b)| a.abs_diff(b) <= 8)
                    );
                    assert_ne!(c, pixel(&rest, x, y));
                }
                for py in 0..rest.height as usize {
                    for px in 0..rest.width as usize {
                        if !(s(ring.x)..s(ring.right())).contains(&px)
                            || !(s(ring.y)..s(ring.bottom())).contains(&py)
                        {
                            assert_eq!(pixel(&focused, px, py), pixel(&rest, px, py));
                        }
                    }
                }
            }
        }
    }
}
