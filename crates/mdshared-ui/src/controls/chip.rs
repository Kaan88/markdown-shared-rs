//! A short label in a pill, such as a recipient or a tag. Only the optional remove button
//! takes pointer and keyboard input. The caller owns the collection and removes the chip when
//! this model says so; the model does not choose where focus goes after removal.

use super::{ChoiceLook, button, plain, sane};
use crate::gfx::{Face, Painter, Rect, Rgb, mix};
use crate::glyph;
use crate::keys::{KeyName, Mods};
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
    if !sane(r) {
        return;
    }
    let remove = chip.remove_rect(r);
    let radius = r.h / 2.0;
    let edge = if button::high_contrast(pal, look.high_contrast) {
        pal.line
    } else {
        pal.popup_line
    };
    p.frame(r, radius, pal.field, edge);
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

/// The corner of a selectable chip, whose selection and input are owned by the caller.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Shape {
    /// Fully round ends.
    #[default]
    Pill,
    /// A 10 logical pixel radius, held to half the chip's shorter side.
    SoftPill,
    /// A rectangle with the specified logical radius, or square at zero.
    Rectangle(f32),
}

/// Appearance of a selectable chip. This is independent of the passive or removable [`Chip`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChoiceStyle {
    /// The shape of the chip.
    pub shape: Shape,
    /// Whether the chip is selected.
    pub selected: bool,
    /// The frame's finish.
    pub finish: super::surface::Finish,
    /// The caller's sampled press pose. `None` uses the palette's pointer state colours.
    pub feedback: Option<super::surface::Pose>,
}

/// Draws a selectable chip with an accent face and semibold label when selected. A chip at
/// rest has a quiet outlined face. A disabled selected chip keeps its accent face with
/// a dimmed label in regular palettes and the system selection ink in high contrast.
/// The caller owns the value, input, focus and damage.
/// Measure with [`Chip::width`] for a passive label, or reserve room for the semibold label
/// using [`Painter::measure`] plus 20 logical pixels. An invalid rectangle draws nothing.
pub fn draw_choice(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    label: &str,
    look: ChoiceLook,
    style: ChoiceStyle,
) {
    if !sane(r) {
        return;
    }
    let (posed, face, ink) = choice_surface(p, pal, r, look, style, true, None);
    let scale = style
        .feedback
        .filter(|_| !look.disabled && !button::high_contrast(pal, look.high_contrast))
        .map_or(1.0, super::surface::Pose::scale);
    let clip = p.clip(posed);
    p.text_center(face, TEXT * scale, posed.inset(PAD * scale), label, ink);
    p.restore(clip);
}

pub(crate) fn choice_surface(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    look: ChoiceLook,
    style: ChoiceStyle,
    quiet_face: bool,
    face_clip: Option<Rect>,
) -> (Rect, Face, Rgb) {
    use super::surface::{Depth, Finish, Surface};
    let hc = button::high_contrast(pal, look.high_contrast);
    let selected = style.selected;
    let hover_fill = look.hovered && style.feedback.is_none() && !look.disabled;
    let (fill, edge, ink, face) = if selected {
        let ink = if look.disabled && !hc {
            mix(pal.on_accent, pal.accent, 0.6)
        } else {
            pal.on_accent
        };
        (Some(pal.accent), None, ink, Face::Semibold)
    } else if !(quiet_face || hover_fill) {
        (None, None, look.ink(pal), Face::Ui)
    } else {
        let fill = if look.disabled || hc || hover_fill {
            look.fill(pal)
        } else {
            mix(pal.page, pal.text, 0.06)
        };
        let edge = if hc {
            pal.line
        } else {
            mix(fill, pal.text, 0.10)
        };
        (
            Some(fill),
            quiet_face.then_some(edge),
            look.ink(pal),
            Face::Ui,
        )
    };
    let radius = match style.shape {
        Shape::Pill => r.h / 2.0,
        Shape::SoftPill => 10.0,
        Shape::Rectangle(radius) => radius,
    };
    let pose = style
        .feedback
        .filter(|_| !hc && !look.disabled)
        .unwrap_or_default();
    let posed = Surface {
        radius,
        fill,
        edge,
        depth: if selected {
            Depth::Selected
        } else {
            Depth::Control
        },
        finish: if hc || look.disabled {
            Finish::Flat
        } else {
            style.finish
        },
    }
    .draw_with_face_clip(p, pal, r, pose, face_clip);
    if look.focused && !look.disabled {
        let clip = face_clip.map(|clip| p.clip(clip));
        crate::focus::draw_ring(p, pal, r, radius);
        if let Some(clip) = clip {
            p.restore(clip);
        }
    }
    (posed, face, ink)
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
