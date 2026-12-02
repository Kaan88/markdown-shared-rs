//! A tooltip with a keyboard shortcut after its label ("Archive  E"): the toolkit's tooltip
//! bubble, one line, the label in the tooltip text colour and the shortcut after a gap in the
//! muted colour.
//!
//! The application owns the label, the shortcut text ("E", "Shift+U", "Del") and the timing
//! ([`crate::tooltip`]). This module does not parse or translate a shortcut and does not read
//! the keymap. It draws the shortcut as plain greyed text, not as keycaps: a tooltip is a
//! glance at a few characters, and a row of cap frames inside a 26 px bubble is heavier than
//! the label it follows. [`draw_keycaps`](super::draw_keycaps) stays the choice for a dialog's
//! shortcut list, where there is room for them.
//!
//! Deliberately not here: wrapping (a tip with a shortcut is one line; use
//! [`Bubble::tip_wrapped`] for a paragraph) and placement beside an anchor.

use super::{Bubble, Kind};
use crate::anim::pop;
use crate::gfx::{Face, Painter, Rect};
use crate::layout::MAX_LENGTH;
use crate::theme::Palette;

/// The distance between the end of the label and the start of the shortcut, in logical px.
const GAP: f32 = 12.0;
/// The tooltip's horizontal padding, as [`Bubble::tip`] draws it.
const PAD: f32 = 9.0;

/// A tooltip with a shortcut, placed but not yet drawn: what [`Bubble::tip_shortcut`] returns.
///
/// It is its own type, not a [`Bubble`], because `Bubble`'s fields are public and its
/// [`Kind`](super::Kind) is an exhaustive enum: a second text in either would break an
/// application that builds or matches them. A `ShortcutTip` holds an ordinary tip [`Bubble`]
/// (its card, shadow, padding and label) and the shortcut beside it, and draws the bubble with
/// the bubble's own code, so the two cannot drift apart.
pub struct ShortcutTip {
    bubble: Bubble,
    /// The shortcut as drawn: cut with an ellipsis only when the window is narrower than it.
    shortcut: String,
    /// Where the shortcut starts, from the left edge of the frame, in logical px.
    shortcut_x: f32,
}

impl Bubble {
    /// A tooltip of `label` followed by `shortcut`, under `anchor` (above it when there is no
    /// room) in a `win_w` x `win_h` window. It is placed exactly as [`Self::tip`] places a
    /// tip of its width: centred on the anchor, 6 px away, 8 px inside the window's sides, and
    /// the same 26 px tall. The frame is as wide as the label, a 12 px gap and the shortcut,
    /// plus the tip's padding.
    ///
    /// An empty `shortcut` gives [`Self::tip`] with `label`, drawn pixel for pixel the same.
    /// When the text is wider than the window allows, the label is cut with an ellipsis and the
    /// shortcut stays whole and ends at the frame's right padding; only a shortcut wider than
    /// the whole frame is cut itself, and one whose ellipsis does not fit either (a window barely
    /// wider than the padding) is left out; what is drawn stays inside the frame. An anchor that is not a finite number within the layout limit
    /// ([`MAX_LENGTH`], in logical and device pixels), and a window narrower than the padding,
    /// shorter than the tip or larger than that limit, give an empty tip that draws nothing and
    /// whose bounds are the empty rectangle. Nothing panics.
    pub fn tip_shortcut(
        p: &mut Painter,
        label: &str,
        shortcut: &str,
        anchor: Rect,
        win_w: f32,
        win_h: f32,
    ) -> ShortcutTip {
        let limit = MAX_LENGTH.min(MAX_LENGTH / p.scale);
        let sane = p.scale.is_finite()
            && p.scale > 0.0
            && (2.0 * PAD..=limit).contains(&win_w)
            && (26.0..=limit).contains(&win_h)
            && [anchor.x, anchor.y, anchor.w, anchor.h]
                .into_iter()
                .all(|v| v.abs() <= limit);
        if !sane {
            return ShortcutTip::empty();
        }
        if shortcut.is_empty() {
            return ShortcutTip {
                bubble: Bubble::tip(p, label, anchor, win_w, win_h),
                shortcut: String::new(),
                shortcut_x: 0.0,
            };
        }
        let label_w = p.measure(Face::Ui, 12.0, label);
        let sc_w = p.measure(Face::Ui, 12.0, shortcut);
        let gap = if label.is_empty() { 0.0 } else { GAP };
        // Whole px first, so the centring and the window's margins use the width drawn.
        let w = (label_w + gap + sc_w + 2.0 * PAD).min(win_w - 16.0).ceil();
        let h = 26.0;
        let x = (anchor.cx() - w / 2.0).clamp(8.0, (win_w - w - 8.0).max(8.0));
        let mut y = anchor.bottom() + 6.0;
        if y + h > win_h - 4.0 {
            y = anchor.y - h - 6.0;
        }
        let rect = Rect::new(x.round(), y.round(), w, h);

        // Everything inside the padding is the label, the gap and the shortcut. The shortcut
        // keeps its width and the label gives way.
        let inner = (rect.w - 2.0 * PAD).max(0.0);
        let mut shortcut = p.elide(Face::Ui, 12.0, shortcut, inner);
        let mut sc_w = p.measure(Face::Ui, 12.0, &shortcut);
        if sc_w > inner {
            // Not even its ellipsis fits (a window barely wider than the padding): no run at
            // all, rather than one drawn out of the frame.
            shortcut.clear();
            sc_w = 0.0;
        }
        let room = inner - sc_w - gap;
        let (label, shortcut_x) = if label_w <= room {
            (label.to_string(), PAD + label_w + gap)
        } else if room > 0.0 {
            (p.elide(Face::Ui, 12.0, label, room), rect.w - PAD - sc_w)
        } else {
            (String::new(), rect.w - PAD - sc_w)
        };
        ShortcutTip {
            bubble: Bubble {
                kind: Kind::Tip,
                rect,
                text: label,
            },
            shortcut,
            shortcut_x,
        }
    }
}

impl ShortcutTip {
    /// The tip that draws nothing: what unusable geometry gives.
    fn empty() -> ShortcutTip {
        ShortcutTip {
            bubble: Bubble {
                kind: Kind::Tip,
                rect: Rect::default(),
                text: String::new(),
            },
            shortcut: String::new(),
            shortcut_x: 0.0,
        }
    }

    /// The tooltip's frame in logical pixels, not including its shadow.
    pub fn rect(&self) -> Rect {
        self.bubble.rect
    }

    /// The label as it is drawn: the label given, or cut with an ellipsis to make room.
    pub fn label(&self) -> &str {
        &self.bubble.text
    }

    /// The shortcut as it is drawn: the one given, empty when it was.
    pub fn shortcut(&self) -> &str {
        &self.shortcut
    }

    /// Everything [`Self::draw`] touches, shadow included.
    pub fn bounds(&self) -> Rect {
        if self.bubble.rect.w == 0.0 {
            return self.bubble.rect;
        }
        self.bubble.bounds()
    }

    /// Everything [`Self::draw_presence`] can touch at any `t`, with the room for device pixels.
    pub fn presence_bounds(&self) -> Rect {
        if self.bubble.rect.w == 0.0 {
            return self.bubble.rect;
        }
        self.bubble.presence_bounds()
    }

    /// Draws the tooltip: the usual frame and shadow and the label in the text colour, then
    /// the shortcut in the muted colour, on the label's line.
    pub fn draw(&self, p: &mut Painter, pal: &Palette) {
        if self.bubble.rect.w == 0.0 {
            return;
        }
        self.bubble.draw(p, pal);
        if self.shortcut.is_empty() {
            return;
        }
        let r = self.bubble.rect;
        // Inside the frame whatever the run's own measure says.
        let clip = p.clip(r);
        p.text(
            Face::Ui,
            12.0,
            r.x + self.shortcut_x,
            r.cy(),
            &self.shortcut,
            pal.muted,
            (r.w - self.shortcut_x).max(0.0),
        );
        p.restore(clip);
    }

    /// Fades the whole tooltip in place, as [`Bubble::draw_presence`] fades a tip: at 1 it is
    /// [`Self::draw`] pixel for pixel, at 0 it draws nothing, and the shortcut fades with the
    /// label and the card.
    pub fn draw_presence(&self, p: &mut Painter, pal: &Palette, t: f32) {
        if self.bubble.rect.w > 0.0 {
            pop(p, self.bounds(), t, (0.0, 0.0), |p| self.draw(p, pal));
        }
    }
}

#[cfg(test)]
#[path = "shortcut_tests.rs"]
mod tests;
