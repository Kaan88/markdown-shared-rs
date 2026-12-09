//! Frosted menus: a menu whose fill shows what the window drew under it, blurred and tinted
//! with the menu's own fill colour, in place of the flat fill. The corners, the line round the
//! menu and its shadow are as ever, and so are the rows; only the fill differs, and the lit
//! row, which lets some of it through ([`LIT`]).
//!
//! It is a part of the look: `look.glass = Some(Glass::DEFAULT)` on the [`Look`] given to
//! [`Menu::with_look`], to a cascade or to a menu strip turns it on for every menu drawn in
//! that look. Off (`None`, as in [`Look::ROUNDED`] and [`Look::FLAT`]) a menu draws as it
//! always has, pixel for pixel, and nothing here runs. Under high contrast
//! ([`Menu::set_high_contrast`]) a menu stays opaque whatever its look says.
//!
//! This is not the system backdrop ([`crate::frost`]): that one shows the desktop behind the
//! window through the chrome; this one shows the window's own pixels through a menu.
//!
//! # Who owns what
//!
//! The menu keeps the blurred copy ([`crate::gfx::Blurred`]) of what is under it. It takes
//! the copy on the first draw after it opens, before its shadow, from the frame as the
//! application has drawn it so far, and lays the same copy down on every later frame: a frame
//! on which only the highlight moved costs a copy of the menu's pixels, no blur, and does not
//! read the frame at all. It takes a new copy by itself when the menu moved or grew beyond
//! what the copy holds ([`KEPT`] px round the menu, so the few px of an entrance are covered),
//! when the frame's size or scale changed, and when the palette's fill colour or the glass
//! did.
//!
//! What the menu cannot see is that the content under it changed while it stayed open: a list
//! scrolled, a counter moved, a picture loaded. **The application says so**, as it passes any
//! other event to the model: [`Menu::under_changed`] (or the cascade's or the strip's), before
//! the draw. The next draw then takes a new copy. An application whose content never stays
//! still may call it before every draw and pay for the blur on every frame; one that never
//! calls it shows the content as it was when the menu opened. No callback is held and no clock
//! is read.
//!
//! The application must have drawn what is under the menu before the menu's first draw, as it
//! does for an opaque menu's shadow. The same holds for every draw that takes a new copy: the
//! frame under the menu, and for three radii round it (the blur reads that far), must then
//! hold the content and not the menu a frame before drew there. An application that draws the
//! whole window on every frame does that anyway; one that repaints by damage marks the menu's
//! bounds ([`Menu::drawn_bounds`], grown by three radii) when it calls
//! [`Menu::under_changed`], so that the content there is drawn anew before the menu.
//!
//! A submenu takes its copy after its parent menus are
//! drawn, so it frosts the content and its parent as drawn; a cascade drops that copy when the
//! parent changes what it shows (its lit row, its scroll, its ticks).
//!
//! # The text on it
//!
//! A tint lets the content's colours through, and with them the text's contrast would depend
//! on what lies under the menu. So the tint asked for is a least: on each palette it is raised
//! to [`Glass::least_tint`], the strength at which the palette's `text` still stands
//! [`TEXT_CONTRAST`] to 1, and its `muted` (the shortcut texts and icons) [`HINT_CONTRAST`] to
//! 1, from the fill over the worst content there can be (white under a dark menu, black under
//! a light one). [`Glass::tint_on`] is the strength used. Over ordinary content, which is
//! near the palette's own page colour, the contrasts are close to the opaque menu's.
//!
//! Deliberately not here: the blur itself ([`crate::gfx::Blurred`]), a frosted card for other
//! popups (flyouts, dialogs, tooltips), noise over the tint, a tint in another colour than the
//! palette's `popup`, and watching the frame for changes.

use super::{Look, Menu, join};
use crate::cover::contrast;
use crate::gfx::{Blurred, Painter, Rect, Rgb, Shade, mix};
use crate::theme::Palette;
use std::hash::{Hash, Hasher};

/// How far round a frosted menu its blurred copy reaches, in logical px: a menu that moves
/// less than this (the [`MENU_DROP`](super::MENU_DROP) of an entrance) is served by the copy
/// it has.
pub const KEPT: f32 = 8.0;

/// The contrast the palette's `text` keeps from a frosted fill whatever is under the menu
/// (WCAG's least for body text, the toolkit's rule in [`crate::cover`]).
pub const TEXT_CONTRAST: f32 = 4.5;

/// The contrast the palette's `muted` (shortcut texts, icons) keeps from a frosted fill
/// whatever is under the menu: WCAG's least for large text and for the parts of a control.
pub const HINT_CONTRAST: f32 = 3.0;

/// How much of the palette's `hover` the lit row of a frosted menu is: the rest is the frosted
/// fill under it, so the highlight reads as part of the glass and not as a card laid on it.
pub(crate) const LIT: f32 = 0.62;

/// A frosted fill for a menu ([`Look::glass`]): the window's content under the menu, blurred
/// and tinted with the palette's `popup`. See the [module](self).
///
/// The struct is `non_exhaustive`: start from [`Glass::DEFAULT`] or [`Glass::new`] and change
/// fields. Values out of reason are made sane where the look is ([`Glass::sane`]).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Glass {
    /// The blur's standard deviation in logical px, what CSS writes as
    /// `backdrop-filter: blur(<radius>px)`; 0 does not blur. At most
    /// [`MAX_BLUR`](crate::gfx::MAX_BLUR).
    pub radius: f32,
    /// How much of the fill is the palette's `popup`, 0 to 1; the rest is the blurred content.
    /// It is a least: a palette whose text needs more gets more ([`Glass::tint_on`]).
    pub tint: f32,
}

impl Glass {
    /// A blur of 16 px under a tint of 0.72 (more on a palette that needs it,
    /// [`tint_on`](Self::tint_on)): the content's shapes are gone and its colours remain,
    /// about what a Windows 11 menu shows.
    pub const DEFAULT: Glass = Glass {
        radius: 16.0,
        tint: 0.72,
    };

    /// A glass of this blur and tint.
    pub const fn new(radius: f32, tint: f32) -> Glass {
        Glass { radius, tint }
    }

    /// This glass with a radius that is not finite or is outside 0..=[`MAX_BLUR`] taken from
    /// [`Glass::DEFAULT`], and the tint held to 0..=1 (the default's when it is not a number).
    ///
    /// [`MAX_BLUR`]: crate::gfx::MAX_BLUR
    pub fn sane(self) -> Glass {
        let d = Glass::DEFAULT;
        Glass {
            radius: if self.radius.is_finite()
                && (0.0..=crate::gfx::MAX_BLUR).contains(&self.radius)
            {
                self.radius
            } else {
                d.radius
            },
            tint: if self.tint.is_nan() {
                d.tint
            } else {
                self.tint.clamp(0.0, 1.0)
            },
        }
    }

    /// The content that is worst for reading `pal`'s text through a tint of its `popup`:
    /// white when the text is the lighter of the two, black when it is the darker.
    fn worst(pal: &Palette) -> Rgb {
        if crate::cover::luminance(pal.text) >= crate::cover::luminance(pal.popup) {
            [255; 3]
        } else {
            [0; 3]
        }
    }

    /// The fill of a frosted menu at tint `tint` where the worst content for `pal`'s text
    /// lies under it: the colour [`least_tint`](Self::least_tint) measures the text against.
    pub fn worst_fill(pal: &Palette, tint: f32) -> Rgb {
        mix(Glass::worst(pal), pal.popup, tint.clamp(0.0, 1.0))
    }

    /// The least tint at which `pal`'s `text` stands [`TEXT_CONTRAST`] to 1 and its `muted`
    /// [`HINT_CONTRAST`] to 1 from the frosted fill over any content: 0.70 on
    /// [`LIGHT`](crate::theme::LIGHT) and 0.82 on [`DARK`](crate::theme::DARK). It is found
    /// in steps of 1/256 and given two steps more, so that the rounding of a single pixel
    /// cannot bring it under. 1, the opaque fill, for a palette whose colours do not reach
    /// those contrasts on its own `popup`.
    pub fn least_tint(pal: &Palette) -> f32 {
        // The contrast only rises with the tint, so the first step that reaches it is the least.
        let (mut lo, mut hi) = (0u32, 256u32);
        while lo < hi {
            let mid = (lo + hi) / 2;
            let fill = Glass::worst_fill(pal, mid as f32 / 256.0);
            if contrast(pal.text, fill) >= TEXT_CONTRAST
                && contrast(pal.muted, fill) >= HINT_CONTRAST
            {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        if lo >= 256 {
            return 1.0;
        }
        (lo + 2).min(256) as f32 / 256.0
    }

    /// The tint a menu of this glass is drawn with on `pal`: its own, or
    /// [`least_tint`](Self::least_tint) when that is more.
    pub fn tint_on(&self, pal: &Palette) -> f32 {
        self.sane().tint.max(Glass::least_tint(pal))
    }
}

/// What a frosted menu keeps between draws.
#[derive(Clone, Debug, Default)]
pub(crate) struct Held {
    copy: Option<Box<Blurred>>,
    /// What the menus under this one showed when the copy was taken ([`Menu::glass_over`]).
    over: u64,
    /// How many copies were taken: a menu over this one frosts it as it was drawn then.
    taken: u32,
}

/// The smallest rectangle holding `a` and `b`.
fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect::new(
        x,
        y,
        a.right().max(b.right()) - x,
        a.bottom().max(b.bottom()) - y,
    )
}

impl<T: Clone> Menu<T> {
    /// The glass this menu is drawn with: its look's, and none under high contrast.
    pub fn glass(&self) -> Option<Glass> {
        self.look.glass.filter(|_| !self.high_contrast)
    }

    /// What is drawn under the menu changed since it was last drawn (it scrolled, new data
    /// came, a picture loaded): a frosted menu ([`Look::glass`]) takes a new blurred copy of
    /// it at its next draw. Call it before that draw, whenever the application draws its
    /// content anew while the menu is open; without it the menu goes on showing the content
    /// as it was. Nothing for a menu that is not frosted. See the [module](self).
    pub fn under_changed(&mut self) {
        self.glass.copy = None;
    }

    /// How many blurred copies the menu has taken since it was made: one for a menu that
    /// opened and stayed, one more for each [`under_changed`](Self::under_changed) or move
    /// that was followed by a draw. For a test or a counter of the work done; 0 for a menu
    /// that is not frosted.
    pub fn glass_taken(&self) -> u32 {
        self.glass.taken
    }

    /// Makes sure the menu holds a blurred copy of the frame under its rectangle (and under
    /// `also`, a tab joined to it), taking one from `p`'s frame as it is now when it holds
    /// none that serves. False, holding nothing, when the menu is not frosted. Call it with
    /// the menu placed and before anything of the menu is drawn: its shadow would be in the
    /// copy.
    pub(crate) fn hold_glass(&mut self, p: &Painter, pal: &Palette, also: Option<Rect>) -> bool {
        let Some(glass) = self.glass() else {
            self.glass.copy = None;
            return false;
        };
        let need = also.map_or(self.rect, |r| union(self.rect, r));
        let tint = glass.tint_on(pal);
        let held = self.glass.copy.as_ref();
        if !held.is_some_and(|b| b.serves(p, need, glass.radius, pal.popup, tint)) {
            let copy = p.blur_behind(need.inset(-KEPT), glass.radius, pal.popup, tint);
            self.glass.copy = Some(Box::new(copy));
            self.glass.taken = self.glass.taken.wrapping_add(1);
        }
        true
    }

    /// The copy the menu holds, when it is frosted and has been drawn or prepared.
    pub(crate) fn held_glass(&self) -> Option<&Blurred> {
        self.glass().and(self.glass.copy.as_deref())
    }

    /// Draws the card of a frosted menu where it was placed: the shadow of the look, then the
    /// blurred copy inside the menu's line. False, with nothing drawn, for a menu that is not
    /// frosted; the caller draws the opaque card then.
    pub(crate) fn draw_glass_card(&mut self, p: &mut Painter, pal: &Palette) -> bool {
        if !self.hold_glass(p, pal, None) {
            return false;
        }
        let (rect, look) = (self.rect, self.look);
        let Some(copy) = self.glass.copy.as_deref() else {
            return false;
        };
        if look.shadow {
            if look.soft_shadow {
                p.soft_shadow(rect, look.radius, &Shade::POPUP, look.soft_strength(pal));
            } else {
                p.shadow_with(rect, look.radius, pal.dark, look.shadow_strength);
            }
        }
        p.blurred_frame(copy, rect, look.radius, pal.popup_line);
        true
    }

    /// Fills `r`, a part of the menu's card, with the card's fill: the palette's `popup`, or
    /// the blurred copy of a frosted menu. For what must cover rows scrolled under it.
    pub(crate) fn fill_card(&self, p: &mut Painter, pal: &Palette, r: Rect) {
        match self.held_glass() {
            Some(copy) => p.blurred(copy, r, 0.0),
            None => p.fill(r, pal.popup),
        }
    }

    /// A number that changes when what this menu draws changes: where it stands, its lit row,
    /// its scroll, its rows' words and ticks, and `seed` (the same number of the menu under
    /// it). A submenu's copy is dropped when its parent's number changes.
    pub(crate) fn glass_shown(&self, seed: u64) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        seed.hash(&mut h);
        for v in [
            self.rect.x,
            self.rect.y,
            self.rect.w,
            self.rect.h,
            self.scroll,
        ] {
            v.to_bits().hash(&mut h);
        }
        (self.hover, self.access_visible).hash(&mut h);
        for item in &self.items {
            (&item.label, &item.hint, item.enabled, item.checked).hash(&mut h);
        }
        h.finish()
    }

    /// Says what the menus under this one show now ([`glass_shown`](Self::glass_shown)): the
    /// copy is dropped when that is not what they showed when it was taken.
    pub(crate) fn glass_over(&mut self, shown: u64) {
        if self.glass.over != shown {
            self.glass.over = shown;
            self.glass.copy = None;
        }
    }

    /// [`join_under`](super::join_under) for this menu, frosted or not: the shadow of the
    /// control at `tab`, drawn before the menu. A frosted menu first takes its blurred copy
    /// under itself and the tab together, so that the tab's shadow is not in it and the two
    /// are one surface. Call it with the menu placed ([`place_in`](Self::place_in)); it draws
    /// nothing and answers false when the menu does not join the tab ([`joins`](super::joins)).
    pub fn draw_join_under(&mut self, p: &mut Painter, pal: &Palette, tab: Rect) -> bool {
        if !join::joins(tab, self.rect) {
            return false;
        }
        self.hold_glass(p, pal, Some(tab));
        join::join_under(p, pal, &self.look, tab);
        true
    }

    /// [`join_over`](super::join_over) for this menu, frosted or not: the control at `tab`
    /// drawn as the menu's tab, after the menu. The tab of a frosted menu is filled from the
    /// menu's blurred copy, so tab and menu are one frosted surface with no seam; it needs
    /// [`draw_join_under`](Self::draw_join_under) to have been called before the menu was
    /// drawn, and is the opaque tab when it was not. False, with nothing drawn, when the menu
    /// does not join the tab.
    pub fn draw_join_over(&self, p: &mut Painter, pal: &Palette, tab: Rect) -> bool {
        let look: Look = self.look;
        let fill = match (self.glass(), self.glass.copy.as_deref()) {
            (Some(glass), Some(copy))
                if copy.serves(p, tab, glass.radius, pal.popup, glass.tint_on(pal)) =>
            {
                join::Fill::Glass(copy)
            }
            _ => join::Fill::Flat(pal.popup),
        };
        join::join_over_with(p, pal, &look, tab, self.rect, fill)
    }
}

#[cfg(test)]
#[path = "menu_glass_tests.rs"]
mod tests;
