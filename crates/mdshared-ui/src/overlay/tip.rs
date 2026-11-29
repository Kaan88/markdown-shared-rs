//! The tooltip's shared frame and its wrapped layout. The application supplies the anchor and
//! draws the placed tip when it needs it. The wait and pointer rules live in `crate::tooltip`.

use super::{Bubble, Kind};
use crate::anim::pop;
use crate::gfx::{Face, Painter, Rect, Wrap};
use crate::layout::MAX_LENGTH;
use crate::theme::Palette;

const TIP_PAD_X: f32 = 9.0;
const TIP_PAD_Y: f32 = 7.0;
const TIP_H: f32 = 26.0;
pub(super) const MARGIN: f32 = 8.0;
const GAP: f32 = 6.0;

/// A tip's text laid out, not yet placed.
pub(super) struct Laid {
    /// The text as it is drawn: cut to 16 KiB, its odd line breaks made newlines.
    pub text: String,
    /// The frame's width before it is rounded up to a whole pixel.
    pub w: f32,
    /// The frame's height, a whole number.
    pub h: f32,
    /// Whether the text is drawn as a paragraph and not as [`Bubble::tip`]'s one line.
    pub wrapped: bool,
}

/// Lays `text` out for a tip inside `area`, its frame at most `max_width` wide and [`MARGIN`]
/// inside the area on every side. `None` when no tip can be drawn: a painter without a real
/// scale, an area that is not of numbers, is larger than the layout limit in logical or device
/// pixels or lies further from the origin than that, a width limit or an anchor that is not a
/// number, or an area with no room for a tip.
pub(super) fn lay_out(
    p: &mut Painter,
    text: &str,
    area: Rect,
    max_width: f32,
    anchor: Rect,
) -> Option<Laid> {
    // The painter snaps to signed device coordinates and needs space beyond the frame
    // for its shadow. A huge window must not produce saturated coordinates.
    let max_extent = MAX_LENGTH.min(MAX_LENGTH / p.scale);
    if !p.scale.is_finite()
        || p.scale <= 0.0
        || !(0.0..=max_extent).contains(&area.w)
        || !(0.0..=max_extent).contains(&area.h)
        || !(-max_extent..=max_extent).contains(&area.x)
        || !(-max_extent..=max_extent).contains(&area.y)
        || !max_width.is_finite()
        || ![anchor.x, anchor.y, anchor.w, anchor.h]
            .into_iter()
            .all(f32::is_finite)
    {
        return None;
    }
    let room_w = (area.w - 2.0 * MARGIN).min(max_width).floor();
    let room_h = (area.h - 2.0 * MARGIN).floor();
    if room_w <= 2.0 * TIP_PAD_X || room_h <= 2.0 * TIP_PAD_Y {
        return None;
    }

    // Keep even a string of alternating emoji and plain text well below the shaper's
    // 16-bit style index limit. The shaper treats these three controls as visible rather
    // than as mandatory breaks, so give it newlines for those breaks in a tooltip.
    let text =
        text[..text.floor_char_boundary(16 * 1024)].replace(['\u{b}', '\u{c}', '\u{85}'], "\n");
    let natural_w = p.measure(Face::Ui, 12.0, &text) + 2.0 * TIP_PAD_X;
    let w = natural_w.min(room_w);
    let column = w.ceil() - 2.0 * TIP_PAD_X;
    let (text_h, line_count) =
        p.paragraph_metrics_wrapped(Face::Ui, 12.0, column, &text, Wrap::Anywhere);
    // A single cluster can still be wider than the entire column. Use the clipped
    // paragraph drawing rather than the one-line elision in that case.
    let wrapped = line_count > 1 || natural_w > room_w;
    let h = if wrapped {
        (text_h + 2.0 * TIP_PAD_Y).ceil()
    } else {
        TIP_H
    }
    .min(room_h);
    Some(Laid {
        text,
        w,
        h,
        wrapped,
    })
}

pub(super) fn draw_tip_frame(p: &mut Painter, pal: &Palette, rect: Rect) {
    p.shadow_under_frame(rect, 5.0, pal.dark, 1.0);
    p.frame(rect, 5.0, pal.popup, pal.popup_line);
}

impl Bubble {
    /// A tooltip whose frame is at most `max_width` logical px wide, including padding, and
    /// fits inside the window with an 8 px margin. It starts 6 px below `anchor`, flips above
    /// it if it cannot fit below, and slides inside the window if neither side has enough room.
    /// Text wraps at word boundaries; a word too wide for a line of its own can break between
    /// shaped clusters (a letter and its combining marks, for example, stay together). Vertical
    /// tab, form feed and the Unicode next-line control are treated as newlines.
    ///
    /// A single line uses the same drawing and placement as [`Self::tip`] wherever that tip
    /// already respects the margin. In a short window the text is clipped inside the frame.
    /// A non-finite anchor, non-finite or negative `max_width`, or a window without room for
    /// the tip gives an empty tip. So does a window larger than the layout limit
    /// ([`MAX_LENGTH`]) in logical or device pixels. For a very long string only the first
    /// 16 KiB, rounded down to a UTF-8 character boundary, are laid out.
    pub fn tip_wrapped(
        p: &mut Painter,
        text: &str,
        anchor: Rect,
        win_w: f32,
        win_h: f32,
        max_width: f32,
    ) -> WrappedTip {
        let area = Rect::new(0.0, 0.0, win_w, win_h);
        let Some(laid) = lay_out(p, text, area, max_width, anchor) else {
            return WrappedTip::empty();
        };
        let Laid {
            text,
            w,
            h,
            wrapped,
        } = laid;
        let mut tip = WrappedTip::empty();
        tip.wrapped = wrapped;

        // Use the unrounded width to centre a single line exactly as `tip` does. Clamp the
        // rounded position against the actual frame width so rounding cannot lose the margin.
        let x = (anchor.cx() - w / 2.0)
            .round()
            .max(MARGIN)
            .min((win_w - MARGIN - w.ceil()).floor());
        let below = (anchor.bottom() + GAP).round();
        let last_y = (win_h - MARGIN - h).floor();
        let y = if below <= last_y {
            below
        } else {
            (anchor.y - h - GAP).round()
        }
        .max(MARGIN)
        .min(last_y);
        tip.bubble.rect = Rect::new(x, y, w.ceil(), h);
        tip.bubble.text = text;
        tip
    }
}

/// A laid-out tooltip from [`Bubble::tip_wrapped`]. Its frame and fade are those of a
/// [`Bubble`]; it keeps its own line layout choice so existing bubbles still draw as before.
pub struct WrappedTip {
    pub(super) bubble: Bubble,
    pub(super) wrapped: bool,
}

impl WrappedTip {
    /// The tip that draws nothing: what unusable geometry gives.
    pub(super) fn empty() -> WrappedTip {
        WrappedTip {
            bubble: Bubble {
                kind: Kind::Tip,
                rect: Rect::default(),
                text: String::new(),
            },
            wrapped: false,
        }
    }

    /// The tooltip's frame in logical pixels, not including its shadow.
    pub fn rect(&self) -> Rect {
        self.bubble.rect
    }

    /// Everything the tooltip draws, including its shadow; empty when there is no room to draw.
    pub fn bounds(&self) -> Rect {
        if self.rect().w == 0.0 {
            self.rect()
        } else {
            self.bubble.bounds()
        }
    }

    /// Everything [`Self::draw_presence`] can touch, including the extra room for device pixels.
    pub fn presence_bounds(&self) -> Rect {
        if self.rect().w == 0.0 {
            self.rect()
        } else {
            self.bubble.presence_bounds()
        }
    }

    /// Draws the tooltip with the usual frame and shadow. The paragraph can draw over the
    /// padding, so a letter that extends past the start of its line is visible, but its ink
    /// cannot reach the frame's one-device-pixel border.
    pub fn draw(&self, p: &mut Painter, pal: &Palette) {
        let r = self.rect();
        if r.w == 0.0 {
            return;
        }
        if !self.wrapped && r.h == TIP_H {
            return self.bubble.draw(p, pal);
        }
        draw_tip_frame(p, pal, r);
        let old = p.clip(r.inset(p.px()));
        p.paragraph_wrapped(
            Face::Ui,
            12.0,
            r.x + TIP_PAD_X,
            r.y + TIP_PAD_Y,
            r.w - 2.0 * TIP_PAD_X,
            &self.bubble.text,
            pal.text,
            Wrap::Anywhere,
        );
        p.restore(old);
    }

    /// Fades the tooltip and shadow together in place, like [`Bubble::draw_presence`]: at
    /// 0 draws nothing, and at 1 draws exactly the same pixels as [`Self::draw`].
    pub fn draw_presence(&self, p: &mut Painter, pal: &Palette, t: f32) {
        if self.rect().w > 0.0 {
            pop(p, self.bounds(), t, (0.0, 0.0), |p| self.draw(p, pal));
        }
    }
}

#[cfg(test)]
#[path = "tip_tests.rs"]
mod tests;
