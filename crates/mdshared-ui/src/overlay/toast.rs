//! A toast with more than text (Barbican's ask K-d): a leading glyph, an action link (Undo), a
//! countdown ("8 s") and a close button, and a stack of such toasts at the bottom centre of a
//! page that rise and fade in and out on [`crate::anim::Stack`].
//!
//! The caller owns the events and the time: it asks [`RichToast::hit`] what a press is on and
//! acts on it, keeps the countdown's number itself (and gives a new one with
//! [`Toast::countdown`]), and gives the stack its times to leave. The plain [`Bubble::toast`] is
//! unchanged.
//!
//! Deliberately not here: a spinner in place of the glyph (draw `slider::draw_spinner_at` over
//! [`RichToast::glyph_rect`]), pausing a toast's time under the pointer (the caller's
//! [`Stack::keep`](crate::anim::Stack::keep)), wrapping a long text (it is cut with an ellipsis),
//! and keyboard focus on the action (a toast takes no focus, as in Windows).

use super::{Bubble, TOAST_H, TOAST_RISE};
use crate::anim::{Animator, AsId, Stack, pop, pop_bounds};
use crate::gfx::{Face, Painter, Rect, mix};
use crate::theme::Palette;

/// The room at a rich toast's sides, in logical px.
pub const TOAST_PAD: f32 = 18.0;
/// The gap between a rich toast's parts, in logical px.
pub const TOAST_GAP: f32 = 14.0;
/// The gap between two toasts of [`toast_stack`], in logical px.
pub const STACK_GAP: f32 = 8.0;
/// How many toasts [`toast_stack`] shows at once; [`toast_stack_new`] makes a stack of that.
pub const STACK_MAX: usize = 3;
/// The close button's square, in logical px.
const CLOSE: f32 = 24.0;
/// The room the toast keeps from the page's bottom, as [`Bubble::toast`].
const BOTTOM: f32 = 28.0;

/// What a rich toast says: the model, with no place. Built with [`Toast::new`] and the
/// builders, or all at once with [`Bubble::toast_with`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Toast {
    glyph: Option<&'static str>,
    text: String,
    action: Option<String>,
    countdown: Option<u32>,
    closable: bool,
}

impl Toast {
    /// A toast that says `text`, with nothing else.
    pub fn new(text: impl Into<String>) -> Toast {
        Toast {
            text: text.into(),
            ..Toast::default()
        }
    }
    /// The same toast with a glyph from [`crate::glyph`] before the text, in the muted colour.
    pub fn glyph(mut self, glyph: &'static str) -> Toast {
        self.glyph = (!glyph.is_empty()).then_some(glyph);
        self
    }
    /// The same toast with an action link after the text (semibold, in the accent).
    pub fn action(mut self, label: impl Into<String>) -> Toast {
        let label = label.into();
        self.action = (!label.is_empty()).then_some(label);
        self
    }
    /// The same toast showing `secs` seconds left ("8 s"), muted, after the action; `None` for
    /// none.
    pub fn countdown(mut self, secs: Option<u32>) -> Toast {
        self.countdown = secs;
        self
    }
    /// The same toast with a close button at its right.
    pub fn closable(mut self, on: bool) -> Toast {
        self.closable = on;
        self
    }
    /// The text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The toast placed with its bottom edge at `bottom`, centred on `cx`, at most `max_w`
    /// wide: the text is cut first when it does not fit. A width that is not finite is taken
    /// as zero, which leaves the least toast.
    pub fn place(&self, p: &mut Painter, cx: f32, bottom: f32, max_w: f32) -> RichToast {
        let max_w = if max_w.is_finite() {
            max_w.max(0.0)
        } else {
            0.0
        };
        let (cx, bottom) = (finite(cx), finite(bottom));
        let glyph_w = if self.glyph.is_some() {
            16.0 + TOAST_GAP
        } else {
            0.0
        };
        let action_w = self.action.as_deref().map_or(0.0, |a| {
            p.measure(Face::Semibold, 13.0, a).ceil() + TOAST_GAP
        });
        let count = self.countdown.map(|s| format!("{s} s"));
        let count_w = count
            .as_deref()
            .map_or(0.0, |c| p.measure(Face::Ui, 12.0, c).ceil() + TOAST_GAP);
        let close_w = if self.closable { CLOSE + 8.0 } else { 0.0 };
        let fixed = 2.0 * TOAST_PAD + glyph_w + action_w + count_w + close_w;
        let text_w = p
            .measure(Face::Ui, 13.0, &self.text)
            .ceil()
            .min((max_w - fixed).max(0.0));
        let w = (fixed + text_w).max(80.0).min(max_w.max(80.0)).round();
        let rect = Rect::new(
            (cx - w / 2.0).round(),
            (bottom - TOAST_H).round(),
            w,
            TOAST_H,
        );
        let mut x = rect.x + TOAST_PAD;
        let cy = rect.cy();
        let glyph = self.glyph.map(|_| {
            let r = Rect::new(x, cy - 8.0, 16.0, 16.0);
            x += glyph_w;
            r
        });
        let text = Rect::new(x, rect.y, text_w, TOAST_H);
        x += text_w + if text_w > 0.0 { TOAST_GAP } else { 0.0 };
        let action = self.action.as_ref().map(|_| {
            let r = Rect::new(x - 4.0, cy - 12.0, action_w - TOAST_GAP + 8.0, 24.0);
            x += action_w;
            r
        });
        let countdown = count.map(|c| {
            let r = Rect::new(x, rect.y, count_w - TOAST_GAP, TOAST_H);
            x += count_w;
            (r, c)
        });
        let close = self.closable.then(|| {
            Rect::new(
                rect.right() - TOAST_PAD + 8.0 - CLOSE,
                cy - CLOSE / 2.0,
                CLOSE,
                CLOSE,
            )
        });
        RichToast {
            toast: self.clone(),
            rect,
            glyph,
            text,
            action,
            countdown,
            close,
        }
    }
}

fn finite(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

/// What a press on a rich toast is on ([`RichToast::hit`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum ToastHit {
    /// The action link.
    Action,
    /// The close button.
    Close,
    /// The rest of the toast: taken, nothing to do.
    Body,
}

/// A rich toast placed: where it is and where each of its parts is, for drawing and hits.
#[derive(Clone, Debug, PartialEq)]
pub struct RichToast {
    toast: Toast,
    /// The toast's card.
    pub rect: Rect,
    glyph: Option<Rect>,
    text: Rect,
    /// The action link's hit rectangle, when there is one.
    pub action: Option<Rect>,
    countdown: Option<(Rect, String)>,
    /// The close button's square, when there is one.
    pub close: Option<Rect>,
}

impl RichToast {
    /// What the point `x`, `y` is on: the action, the close button, the rest of the card, or
    /// `None` off it (and for a point that is not a number).
    pub fn hit(&self, x: f32, y: f32) -> Option<ToastHit> {
        if !self.rect.contains(x, y) {
            return None;
        }
        if self.close.is_some_and(|r| r.contains(x, y)) {
            Some(ToastHit::Close)
        } else if self.action.is_some_and(|r| r.contains(x, y)) {
            Some(ToastHit::Action)
        } else {
            Some(ToastHit::Body)
        }
    }

    /// Where the glyph is drawn, for a spinner drawn in its place.
    pub fn glyph_rect(&self) -> Option<Rect> {
        self.glyph
    }

    /// What drawing it touches, its shadow included (a plain toast's bounds).
    pub fn bounds(&self) -> Rect {
        self.bubble().bounds()
    }

    /// Everything [`draw_presence`](Self::draw_presence) touches at any `t`.
    pub fn presence_bounds(&self) -> Rect {
        pop_bounds(self.bounds(), (0.0, TOAST_RISE))
    }

    fn bubble(&self) -> Bubble {
        Bubble {
            kind: super::Kind::Toast,
            rect: self.rect,
            text: String::new(),
        }
    }

    /// Draws the toast: the plain toast's card and shadow, the glyph in `muted`, the text, the
    /// action in the accent (semibold, underlined while `hover` is [`ToastHit::Action`]), the
    /// countdown in `muted` and the close cross, on a hover square while `hover` is
    /// [`ToastHit::Close`].
    pub fn draw(&self, p: &mut Painter, pal: &Palette, hover: Option<ToastHit>) {
        let r = self.rect;
        if !(r.w > 0.0 && r.x.is_finite() && r.y.is_finite()) {
            return;
        }
        self.bubble().draw(p, pal);
        let cy = r.cy();
        if let (Some(g), Some(glyph)) = (self.glyph, self.toast.glyph) {
            p.icon(glyph, 16.0, g.cx(), g.cy(), pal.muted);
        }
        p.text(
            Face::Ui,
            13.0,
            self.text.x,
            cy,
            &self.toast.text,
            pal.text,
            self.text.w,
        );
        if let (Some(a), Some(label)) = (self.action, &self.toast.action) {
            let w = p.text(Face::Semibold, 13.0, a.x + 4.0, cy, label, pal.accent, a.w);
            if hover == Some(ToastHit::Action) {
                p.fill(Rect::new(a.x + 4.0, cy + 8.0, w, 1.0), pal.accent);
            }
        }
        if let Some((c, text)) = &self.countdown {
            p.text(Face::Ui, 12.0, c.x, cy, text, pal.muted, c.w + 1.0);
        }
        if let Some(c) = self.close {
            if hover == Some(ToastHit::Close) {
                p.rbox(c, 4.0, mix(pal.popup, pal.text, 0.10));
            }
            p.icon(crate::glyph::CLOSE, 10.0, c.cx(), c.cy(), pal.muted);
        }
    }

    /// [`draw`](Self::draw) as it enters or leaves: `t` from 0 (gone) to 1 (there), fading and
    /// rising [`TOAST_RISE`] px into place, as [`Bubble::draw_presence`] draws a plain toast. At
    /// 1 it is `draw`, pixel for pixel; at 0 nothing.
    pub fn draw_presence(&self, p: &mut Painter, pal: &Palette, t: f32, hover: Option<ToastHit>) {
        pop(p, self.bounds(), t, (0.0, TOAST_RISE), |p| {
            self.draw(p, pal, hover)
        });
    }
}

impl Bubble {
    /// A rich toast centred near the bottom of `page`, where [`Bubble::toast`] puts a plain
    /// one: `glyph` (a path from [`crate::glyph`], `None` for none) before `text`, an `action`
    /// link, a `countdown` in seconds and a close button when `closable`. The returned toast
    /// carries the hit rectangles ([`RichToast::action`], [`RichToast::close`],
    /// [`RichToast::hit`]).
    pub fn toast_with(
        p: &mut Painter,
        page: Rect,
        glyph: Option<&'static str>,
        text: &str,
        action: Option<&str>,
        countdown: Option<u32>,
        closable: bool,
    ) -> RichToast {
        let mut t = Toast::new(text).countdown(countdown).closable(closable);
        if let Some(g) = glyph {
            t = t.glyph(g);
        }
        if let Some(a) = action {
            t = t.action(a);
        }
        t.place(p, page.cx(), page.bottom() - BOTTOM, page.w - 32.0)
    }
}

/// A [`Stack`] for [`toast_stack`]: at most [`STACK_MAX`] shown, entering and leaving by the
/// stack's own motions ([`crate::anim::fluent`]'s enter and exit).
pub fn toast_stack_new() -> Stack<Toast> {
    Stack::new().with_max(STACK_MAX)
}

/// Lays out and draws the toasts of `stack` at the bottom centre of `page`, the newest at the
/// bottom where a single toast stands, [`STACK_GAP`] px apart; each rises [`TOAST_RISE`] px and
/// fades as it comes and goes, and the ones above move down when one below has gone
/// ([`Stack::frame`]). `id` names the stack in `anim`. `hover` is the toast key and part under
/// the pointer. Returns each drawn toast's key and its placed toast, for hits; a toast on its
/// way in or out is in the list too, so check [`RichToast::hit`] only against the toasts the
/// caller considers there. The loop waits for `anim`'s end of frame and for
/// [`Stack::deadline`].
#[allow(clippy::too_many_arguments)] // drawing call: the stack, its name and the hover
pub fn toast_stack(
    p: &mut Painter,
    pal: &Palette,
    page: Rect,
    stack: &mut Stack<Toast>,
    anim: &mut Animator,
    id: impl AsId,
    hover: Option<(u64, ToastHit)>,
) -> Vec<(u64, RichToast)> {
    let mut out = Vec::new();
    for shown in stack.frame(anim, id, |_| TOAST_H, STACK_GAP) {
        let placed = shown.item.place(
            p,
            page.cx(),
            page.bottom() - BOTTOM - shown.lift,
            page.w - 32.0,
        );
        let h = hover.filter(|(k, _)| *k == shown.key).map(|(_, h)| h);
        placed.draw_presence(p, pal, shown.t, h);
        out.push((shown.key, placed));
    }
    out
}

#[cfg(test)]
#[path = "toast_tests.rs"]
mod tests;
