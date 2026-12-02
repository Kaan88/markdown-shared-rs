//! The options of where a [`Cascade`](super::Cascade)'s root menu goes, and the geometry
//! behind them: [`around_by`], [`around`](super::around) with the two choices a caller may
//! make, which side of the anchor the menu hangs from and what it does at the bottom edge.
//!
//! Deliberately not here: any change to [`around`](super::around) itself (it is
//! `around_by(.., RootAlign::Left, RootFit::Flip)` and gives what it always gave), and any
//! choice for a submenu (a submenu keeps [`beside`](super::beside): to the right first, or to
//! the left when the menu before it went to the left, flipped, and slid up to stay inside).

use super::{Placement, fits, push_in, room, size};
use crate::gfx::Rect;

/// Which edge of its anchor a cascade's root menu lines up with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum RootAlign {
    /// Left edges level, the menu to the right of the anchor's left edge; flipped to the left
    /// where it would not fit. What [`around`](super::around) does.
    #[default]
    Left,
    /// Right edges level, the menu to the left of the anchor's right edge (a button at the
    /// window's right); where it would not fit there it goes to the right, left edges level.
    /// The menu then counts as opened to the left, so its submenus open leftward first.
    Right,
}

/// What a cascade's root menu does where it would cross the bottom of the area.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum RootFit {
    /// Go above the anchor, its bottom edge at the anchor's top. What
    /// [`around`](super::around) does.
    #[default]
    Flip,
    /// Stay at the anchor's bottom and slide up just far enough to end inside the area, never
    /// above the area's top: a context menu opened at the pointer, which then stays under it.
    /// For an anchor with height the menu may cover it.
    Slide,
}

/// [`around`](super::around) with the choices of [`RootAlign`] and [`RootFit`]. With
/// `RootAlign::Left` and `RootFit::Flip` it is `around`, value for value. The left and right
/// order is mirrored for `RootAlign::Right`; `Placement::left` is true when the menu's right
/// edge is the anchor's. Where the menu fits on neither side, or is taller than the area, the
/// fallbacks of `around` apply on that axis. NaN and negative sizes are none.
pub fn around_by(
    w: f32,
    h: f32,
    anchor: Rect,
    area: Rect,
    align: RootAlign,
    fit: RootFit,
) -> Placement {
    let room = room(area);
    let w = size(w).min(room.w);
    let h = size(h);
    let shown = h.min(room.h);
    let (lo, hi) = (room.x, room.right());
    let (right, left) = (anchor.x, anchor.right() - w);
    let order = match align {
        RootAlign::Left => [(right, false), (left, true)],
        RootAlign::Right => [(left, true), (right, false)],
    };
    let (x, went_left) = order
        .into_iter()
        .find(|&(x, _)| fits(x, w, lo, hi))
        .unwrap_or_else(|| {
            let more_left = anchor.right() - lo > hi - anchor.x;
            let x = if more_left { left } else { right };
            (push_in(x, w, lo, hi), more_left)
        });
    let (lo, hi) = (room.y, room.bottom());
    let (below, above) = (anchor.bottom(), anchor.y - h);
    let (y, went_up) = if fits(below, h, lo, hi) {
        (below, false)
    } else if fit == RootFit::Slide {
        (push_in(below, shown, lo, hi), false)
    } else if fits(above, h, lo, hi) {
        (above, true)
    } else {
        let more_above = anchor.y - lo > hi - anchor.bottom();
        let y = if more_above { above } else { below };
        (push_in(y, shown, lo, hi), more_above)
    };
    Placement {
        rect: Rect::new(x, y, w, shown),
        left: went_left,
        above: went_up,
    }
}
