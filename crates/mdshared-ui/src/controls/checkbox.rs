//! A labelled check box with unchecked, checked and mixed states. The caller owns its label,
//! enabled state and focus ID. Mixed is set by the caller (for example, some children are
//! checked); a click or Space then checks it. Deliberately not here: updating any children.

use super::{CHOICE_TEXT, ChoiceLook, LABEL_GAP, MARK_PAD, choice_width, mark, plain, sane};
use crate::focus::draw_ring;
use crate::gfx::{Face, Painter, Rect};
use crate::glyph;
use crate::keys::{KeyName, Mods};
use crate::theme::Palette;

/// The value of a check box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// No check mark.
    #[default]
    Unchecked,
    /// A check mark.
    Checked,
    /// A horizontal mark; useful when a set of related values do not all agree.
    Mixed,
}

impl State {
    /// The value after a click or Space: checked becomes unchecked; unchecked and mixed become
    /// checked. It is the one rule [`CheckBox`] runs, and the one a caller of the table header's
    /// tick or a group's tick runs for Space and for an assistive technology's Toggle or Click.
    pub fn toggled(self) -> State {
        match self {
            State::Checked => State::Unchecked,
            State::Mixed | State::Unchecked => State::Checked,
        }
    }
}

/// A check box's value and whether its primary button is held, with no saved layout.
#[derive(Clone, Copy, Debug, Default)]
pub struct CheckBox {
    state: State,
    held: bool,
}

/// Lets go of a press the window lost: [`cancel`](Self::cancel).
impl crate::press::LetGo for CheckBox {
    fn let_go(&mut self) -> bool {
        let held = self.held;
        self.cancel();
        held
    }
}

impl CheckBox {
    /// Starts in `state` without a press.
    pub fn new(state: State) -> Self {
        Self { state, held: false }
    }

    /// The value to draw and to use in the application.
    pub fn state(&self) -> State {
        self.state
    }

    /// Whether a primary press on the check box is still held, even if the pointer left it.
    pub fn is_held(&self) -> bool {
        self.held
    }

    /// Sets the value from the application, without simulating a click.
    pub fn set(&mut self, state: State) {
        self.state = state;
    }

    /// Holds a primary press on the given target, label included. Pass the measured [`rect`]
    /// to exclude unused width. The caller only passes presses to an enabled check box.
    pub fn press(&mut self, r: Rect, x: f32, y: f32) -> bool {
        self.held = sane(r) && r.contains(x, y);
        self.held
    }

    /// Lets go of a press. The value changes only if the release is still on this row.
    pub fn release(&mut self, r: Rect, x: f32, y: f32) -> bool {
        let hit = std::mem::take(&mut self.held) && sane(r) && r.contains(x, y);
        if hit {
            self.toggle();
        }
        hit
    }

    /// Lets go without changing the value, for a lost press or when the box becomes disabled.
    ///
    /// One call lets go of every such widget: this is the widget's
    /// [`press::LetGo`](crate::press::LetGo), for the list an application gives
    /// [`press::let_go_all`](crate::press::let_go_all) on a lost press, a lost keyboard and a
    /// change of scale.
    pub fn cancel(&mut self) {
        self.held = false;
    }

    /// Space changes the value of the focused, enabled box. The caller should omit repeats.
    /// Checked becomes unchecked; unchecked or mixed becomes checked.
    pub fn key(&mut self, key: &KeyName, mods: Mods) -> bool {
        if *key != KeyName::Space || !plain(mods) {
            return false;
        }
        self.toggle();
        true
    }

    fn toggle(&mut self) {
        self.state = self.state.toggled();
    }
}

/// The width of the box, label and small margins, measured using the painter's fonts.
/// An empty label only reserves room for the box and its margins.
pub fn width(p: &mut Painter, label: &str) -> f32 {
    choice_width(p, label)
}

/// Uses the left of `available` for the box and label, so empty space after the label does
/// not take clicks. Uses the supplied height and never exceeds the available width. Pass
/// the returned rectangle to drawing and pointer methods alike; invalid bounds give no hit.
pub fn rect(p: &mut Painter, available: Rect, label: &str) -> Rect {
    if sane(available) {
        Rect::new(
            available.x,
            available.y,
            available.w.min(width(p, label)),
            available.h,
        )
    } else {
        Rect::default()
    }
}

/// Draws a check box and its label in `r`. Checked and mixed share the accent fill while
/// enabled but have different marks. A short row clips its text, and an invalid row draws
/// nothing. Only the keyboard focus ring may extend outside the row.
pub fn draw(p: &mut Painter, pal: &Palette, r: Rect, label: &str, state: State, look: ChoiceLook) {
    draw_labelled(p, pal, r, label, look, |p, m| {
        draw_mark(p, pal, m, state, look)
    });
}

/// Draws the usual label and target with an opt-in tick box. Use the same input and layout
/// methods as for [`draw`]. The caller's pointer state supplies `TickStyle::pressed`.
/// A toolkit tick shape draws the old pixels.
#[allow(clippy::too_many_arguments)] // the usual control arguments, plus look and animation
pub fn draw_styled(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    label: &str,
    state: State,
    look: ChoiceLook,
    mut style: crate::check::TickStyle,
    anim: Option<(&mut crate::anim::Animator, crate::anim::Id)>,
) {
    use crate::check::{Tick, TickShape, draw_tick_styled};
    if style.shape == TickShape::Toolkit {
        return draw(p, pal, r, label, state, look);
    }
    style.pressed = look.hovered && look.pressed;
    style.high_contrast |= look.high_contrast;
    draw_labelled(p, pal, r, label, look, |p, m| {
        draw_tick_styled(
            p,
            pal,
            m,
            state,
            Tick {
                enabled: !look.disabled,
                ..Tick::default()
            },
            style,
            anim,
        );
    });
}

fn draw_labelled(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    label: &str,
    look: ChoiceLook,
    draw_mark: impl FnOnce(&mut Painter, Rect),
) {
    if !sane(r) {
        return;
    }
    if look.focused && !look.disabled {
        draw_ring(p, pal, r, 5.0);
    }
    let clip = p.clip(r);
    if look.hovered && !look.disabled {
        p.rbox(r, 5.0, look.fill(pal));
    }
    let m = mark(r);
    if sane(m) {
        draw_mark(p, m);
    }
    let x = m.right() + LABEL_GAP;
    p.text(
        Face::Ui,
        CHOICE_TEXT,
        x,
        r.cy(),
        label,
        look.ink(pal),
        (r.right() - x - MARK_PAD).max(0.0),
    );
    p.restore(clip);
}

fn draw_mark(p: &mut Painter, pal: &Palette, m: Rect, state: State, look: ChoiceLook) {
    let active = state != State::Unchecked && !look.disabled;
    let ink = if active { pal.on_accent } else { look.ink(pal) };
    p.frame(
        m,
        4.0,
        if active { pal.accent } else { look.fill(pal) },
        if active { pal.accent } else { look.edge(pal) },
    );
    match state {
        State::Unchecked => {}
        State::Checked => p.icon(glyph::CHECK, m.w * 0.72, m.cx(), m.cy(), ink),
        State::Mixed => p.rbox(crate::check::mixed_bar(m), 1.0, ink),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{focus::Focus, gfx::Gfx};

    #[test]
    fn a_label_click_or_space_resolves_mixed_but_an_outside_release_does_not() {
        let mut focus = Focus::new();
        focus.begin_frame();
        focus.add(1);
        focus.end_frame();
        assert!(focus.tab(false));
        assert_eq!(focus.focused(), Some(1));
        assert!(focus.ring_visible(1));

        let r = Rect::new(10.0, 10.0, 120.0, 24.0);
        let mut check = CheckBox::new(State::Mixed);
        assert!(!check.is_held());
        assert!(check.press(r, 100.0, r.cy()));
        assert!(check.is_held());
        assert!(!check.release(r, r.right(), r.cy()));
        assert!(!check.is_held());
        assert_eq!(check.state(), State::Mixed);
        assert!(check.press(r, 100.0, r.cy()));
        check.cancel();
        assert!(!check.is_held());
        assert!(!check.release(r, 100.0, r.cy()));
        assert!(check.press(r, 100.0, r.cy()));
        assert!(check.release(r, 100.0, r.cy()));
        assert_eq!(check.state(), State::Checked);
        assert!(check.key(&KeyName::Space, Mods::default()));
        assert_eq!(check.state(), State::Unchecked);
        check.set(State::Mixed);
        assert!(!check.key(&KeyName::Enter, Mods::default()));
        assert!(!check.key(
            &KeyName::Space,
            Mods {
                ctrl: true,
                ..Mods::default()
            }
        ));
        assert!(check.key(&KeyName::Space, Mods::default()));
        assert_eq!(check.state(), State::Checked);
        assert!(!check.press(r, f32::NAN, r.cy()));
    }

    #[test]
    fn a_measured_check_box_hits_its_label_but_not_the_unused_row() {
        let mut bmp = mdshared_text::Bitmap::new(220, 64);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.5);
        let available = Rect::new(8.0, 8.0, 130.0, 28.0);
        let label = "Inbox";
        let r = rect(&mut p, available, label);
        assert_eq!(r.w, width(&mut p, label));
        assert_eq!(
            r.w,
            width(&mut p, "") + LABEL_GAP + p.measure(Face::Ui, CHOICE_TEXT, label).ceil()
        );
        assert!(r.right() < available.right());
        assert_eq!(rect(&mut p, Rect::new(1.0, 1.0, 18.0, 23.0), label).w, 18.0);
        assert_eq!(
            rect(&mut p, Rect::new(f32::NAN, 1.0, 18.0, 23.0), label),
            Rect::default()
        );
        let mut b = CheckBox::default();
        assert!(b.press(r, mark(r).right() + LABEL_GAP + 1.0, r.cy()));
        assert!(!b.release(r, r.right() + 4.0, r.cy()));
        assert!(!b.press(r, r.right() + 4.0, r.cy()));
    }

    #[test]
    fn hover_press_and_focus_are_visible_at_both_scales_and_the_pressed_edge_reads() {
        use crate::controls::tests::{PALETTES, pixel};
        use crate::cover::contrast;
        use mdshared_text::Bitmap;

        let mut gfx = Gfx::new();
        let r = Rect::new(8.0, 8.0, 100.0, 28.0);
        for pal in PALETTES {
            for scale in [1.0, 1.5] {
                let mut render = |look| {
                    let mut bmp = Bitmap::new(180, 75);
                    bmp.clear(pal.page);
                    draw(
                        &mut Painter::new(&mut bmp, &mut gfx, scale),
                        &pal,
                        r,
                        "",
                        State::Unchecked,
                        look,
                    );
                    bmp
                };
                let base = ChoiceLook::default();
                let rest = render(base);
                let hover = render(ChoiceLook {
                    hovered: true,
                    ..base
                });
                let press = render(ChoiceLook {
                    hovered: true,
                    pressed: true,
                    ..base
                });
                let focus = render(ChoiceLook {
                    focused: true,
                    ..base
                });
                let x = |v: f32| (v * scale).round() as usize;
                let sample = |bmp: &Bitmap, px, py| pixel(bmp, x(px), x(py));
                assert_eq!(sample(&rest, 70.0, r.cy()), pal.page);
                assert_eq!(sample(&hover, 70.0, r.cy()), pal.hover);
                assert_eq!(sample(&press, 70.0, r.cy()), pal.press);
                assert_eq!(sample(&focus, 70.0, r.y - 2.0), pal.accent);
                let m = mark(r);
                assert!(
                    contrast(
                        sample(&press, m.cx(), m.y),
                        sample(&press, m.cx(), m.y + 3.0)
                    ) >= 3.0
                );
            }
        }
    }

    #[test]
    fn check_and_mixed_have_distinct_pixels_and_disabled_loses_its_accent() {
        use crate::controls::tests::{PALETTES, pixel};
        use mdshared_text::Bitmap;

        let mut gfx = Gfx::new();
        let r = Rect::new(8.0, 8.0, 100.0, 28.0);
        for pal in PALETTES {
            let mut render = |state, look| {
                let mut bmp = Bitmap::new(120, 44);
                bmp.clear(pal.page);
                draw(
                    &mut Painter::new(&mut bmp, &mut gfx, 1.0),
                    &pal,
                    r,
                    "All rows",
                    state,
                    look,
                );
                bmp
            };
            let unchecked = render(State::Unchecked, ChoiceLook::default());
            let checked = render(State::Checked, ChoiceLook::default());
            let mixed = render(State::Mixed, ChoiceLook::default());
            let disabled = render(
                State::Mixed,
                ChoiceLook {
                    disabled: true,
                    focused: true,
                    ..ChoiceLook::default()
                },
            );
            assert_eq!(pixel(&unchecked, 21, 16), pal.field);
            assert_eq!(pixel(&checked, 21, 16), pal.accent);
            assert_eq!(pixel(&mixed, 21, 21), pal.on_accent);
            assert_eq!(pixel(&disabled, 21, 21), pal.faint);
            assert_eq!(pixel(&disabled, 21, 16), pal.field);
            assert_ne!(checked.pixels, mixed.pixels);
            assert!((36..80).any(|x| (13..30).any(|y| pixel(&mixed, x, y) != pal.page)));
        }
    }
}

#[cfg(test)]
#[path = "checkbox_toggled_tests.rs"]
mod toggled_tests;
