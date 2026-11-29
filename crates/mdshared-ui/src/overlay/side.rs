//! A bubble placed beside a rectangle: to its right or left, above or below it, centred on it
//! along the other axis. This is what a tooltip for an icon in a narrow rail wants, where the
//! usual place under the icon would cover the next icon.
//!
//! [`beside`] is the geometry alone, a function of rectangles and numbers, and
//! [`Bubble::tip_beside`] is a tooltip laid out and placed by it. The geometry is not new: it
//! is the one a submenu is placed by ([`submenu::beside`](crate::submenu::beside)), given a
//! top edge that centres the bubble where a submenu's lines its first row up with its item,
//! and used on its side for above and below. So the rules are a submenu's: the asked side
//! where the bubble fits, the opposite side where it does not, and the side with more room,
//! pushed inside the area over the anchor, where it fits on neither.
//!
//! The caller owns the anchor, the area and when the tip shows
//! ([`tooltip::Tooltip`](crate::tooltip::Tooltip)).
//!
//! Deliberately not here: a tail or arrow pointing at the anchor; a bubble aligned to an
//! edge of its anchor and not its centre (a menu is, [`submenu::around`](crate::submenu::around));
//! right-to-left, where a caller asks for [`Side::Left`] itself; and trying the two other
//! sides when neither the asked one nor its opposite has room.

use super::tip::{Laid, MARGIN, lay_out};
use super::{Bubble, WrappedTip};
use crate::gfx::{Painter, Rect};

/// The side of its anchor a bubble is placed on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Side {
    /// To the right of the anchor, centred on it from top to bottom. The default.
    #[default]
    Right,
    /// To the left of the anchor, centred on it from top to bottom.
    Left,
    /// Above the anchor, centred on it from left to right.
    Above,
    /// Below the anchor, centred on it from left to right.
    Below,
}

impl Side {
    /// The side across the anchor from this one: what a bubble flips to.
    pub fn opposite(self) -> Side {
        match self {
            Side::Right => Side::Left,
            Side::Left => Side::Right,
            Side::Above => Side::Below,
            Side::Below => Side::Above,
        }
    }
}

/// Where [`beside`] put a bubble.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beside {
    /// The bubble's rectangle, cut to the area's room when it was larger. Its edges are not
    /// rounded to whole pixels.
    pub rect: Rect,
    /// The side of the anchor it went to: the one asked for, or its opposite.
    pub side: Side,
}

/// A length as given, with NaN, infinities and negative lengths taken as none.
fn length(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

/// A bubble's size as given: NaN and negative sizes are none, and an infinite one stays, to be
/// cut to the area.
fn extent(v: f32) -> f32 {
    if v.is_nan() { 0.0 } else { v.max(0.0) }
}

/// Whether every side of `r` is a number.
fn finite(r: Rect) -> bool {
    [r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite())
}

/// `r` with its two axes exchanged: what is beside a rectangle here is above or below it there.
fn turned(r: Rect) -> Rect {
    Rect::new(r.y, r.x, r.h, r.w)
}

/// Places a bubble `size.0` wide and `size.1` high on `side` of `anchor`, `gap` px from it,
/// its centre level with the anchor's centre along the other axis, inside `area` less `margin`
/// px on every side. All in logical px.
///
/// Where the bubble would leave the area on the asked side it goes to the opposite side, and
/// [`Beside::side`] says so. Where it fits on neither, it goes to the side with more room and
/// is pushed inside the area, over the anchor. Along the other axis it is slid as far as it
/// takes to stay inside the area, so near an edge it is no longer centred. An anchor partly or
/// wholly outside the area still gets a bubble inside it. A bubble larger than the area's room
/// is cut to it.
///
/// A size that is NaN or negative is none, and an infinite one is the room. A gap or a margin
/// that is NaN, infinite or negative is none. An anchor's negative width or height is none: a
/// point. An anchor or an area with a side that is not a number, an area of a negative size
/// and an area with no room inside its margins give an empty rectangle at the origin, on the
/// side asked for.
pub fn beside(
    size: (f32, f32),
    anchor: Rect,
    area: Rect,
    side: Side,
    gap: f32,
    margin: f32,
) -> Beside {
    let nothing = Beside {
        rect: Rect::default(),
        side,
    };
    if !finite(anchor) || !finite(area) {
        return nothing;
    }
    let (gap, margin) = (length(gap), length(margin));
    let room = (area.w - 2.0 * margin, area.h - 2.0 * margin);
    if room.0 <= 0.0 || room.1 <= 0.0 || !room.0.is_finite() || !room.1.is_finite() {
        return nothing;
    }
    let anchor = Rect::new(anchor.x, anchor.y, anchor.w.max(0.0), anchor.h.max(0.0));
    let (w, h) = (extent(size.0).min(room.0), extent(size.1).min(room.1));
    // The submenu's geometry keeps its own margin inside the area it is given: give it the
    // area this one's margin leaves, grown by that much.
    let grow = crate::submenu::MARGIN - margin;
    let area = Rect::new(
        area.x - grow,
        area.y - grow,
        area.w + 2.0 * grow,
        area.h + 2.0 * grow,
    );
    let (rect, first) = match side {
        Side::Right | Side::Left => {
            let leftward = side == Side::Left;
            let top = anchor.cy() - h / 2.0;
            let placed = crate::submenu::beside_at(w, h, anchor, area, leftward, gap, top);
            (placed.rect, placed.left)
        }
        Side::Above | Side::Below => {
            // Above and below are left and right with the two axes exchanged.
            let upward = side == Side::Above;
            let top = anchor.cx() - w / 2.0;
            let placed =
                crate::submenu::beside_at(h, w, turned(anchor), turned(area), upward, gap, top);
            (turned(placed.rect), placed.left)
        }
    };
    let side = match (side, first) {
        (Side::Right | Side::Left, true) => Side::Left,
        (Side::Right | Side::Left, false) => Side::Right,
        (Side::Above | Side::Below, true) => Side::Above,
        (Side::Above | Side::Below, false) => Side::Below,
    };
    Beside { rect, side }
}

impl Bubble {
    /// A tooltip on `side` of `anchor`, `gap` px from it and centred on it along the other
    /// axis, inside `area` (the window, or the part of it a tip may cover): the tip of an icon
    /// in a narrow rail, to the right of the icon and level with it.
    ///
    /// The text is laid out as [`Self::tip_wrapped`] lays it out: one line where it fits in
    /// `max_width` (the frame's width, padding included) and in the area, wrapped at word
    /// boundaries otherwise. The frame stays 8 px inside the area. It is placed by [`beside`]:
    /// on the opposite side where it would leave the area on `side`, on the side with more
    /// room and over the anchor where it fits on neither, and slid along the other axis to
    /// stay inside. Its edges are at whole logical px. The tip that comes back draws, fades
    /// and reports its bounds as any [`WrappedTip`]; one line draws the pixels of
    /// [`Self::tip`]'s frame and text.
    ///
    /// A gap that is NaN, infinite or negative is none. A non-finite anchor or area, a
    /// non-finite or negative `max_width`, an area without room for a tip, and an area larger
    /// than the layout limit ([`MAX_LENGTH`](crate::layout::MAX_LENGTH)) or further from the
    /// origin than that, in logical or device pixels, give an empty tip.
    pub fn tip_beside(
        p: &mut Painter,
        text: &str,
        anchor: Rect,
        area: Rect,
        max_width: f32,
        side: Side,
        gap: f32,
    ) -> WrappedTip {
        let mut tip = WrappedTip::empty();
        let Some(laid) = lay_out(p, text, area, max_width, anchor) else {
            return tip;
        };
        let Laid {
            text,
            w,
            h,
            wrapped,
        } = laid;
        let w = w.ceil();
        let rect = beside((w, h), anchor, area, side, gap, MARGIN).rect;
        // Whole pixels, and the low edge wins where rounding would cost the margin.
        let x = rect
            .x
            .round()
            .min((area.right() - MARGIN - w).floor())
            .max((area.x + MARGIN).ceil());
        let y = rect
            .y
            .round()
            .min((area.bottom() - MARGIN - h).floor())
            .max((area.y + MARGIN).ceil());
        tip.bubble.rect = Rect::new(x, y, w, h);
        tip.bubble.text = text;
        tip.wrapped = wrapped;
        tip
    }
}

#[cfg(test)]
#[path = "side_tests.rs"]
mod tests;
