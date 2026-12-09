//! A modal sheet: the dimming scrim behind it, the card's place, and the model that says what a
//! press or a key means while it is open.
//!
//! This is for a sheet drawn inside the window (Purge's "review a dropped target"), not a
//! system dialog and not the whole-window [`draw_backdrop`](super::draw_backdrop), which is black
//! and covers everything. The scrim is the page's own colour laid over the page at 80 % (light)
//! or 85 % (dark), over the rectangle the application gives it, with one corner radius.
//!
//! What each piece is:
//!
//! - [`draw_scrim`], [`draw_scrim_with`], [`scrim_alpha`] and [`scrim_presence_bounds`] draw and
//!   measure the scrim. `t` is a presence (0 gone, 1 there) from an
//!   [`Animator`](crate::anim::Animator), not an opacity: the application picks the motion
//!   ([`document::DIALOG`](crate::anim::document::DIALOG), or its own 120 ms).
//! - [`sheet_card`] places a card of the sheet's size in the middle of the scrim's area.
//! - [`Sheet`] is the model: a focus scope ([`flyout::open_scope`](crate::flyout::open_scope))
//!   and the meaning of presses, releases and keys. Its answers are [`SheetOutcome`]s, and none
//!   of them is for the page.
//!
//! The hosting contract is the command palette's: while a sheet is open the application forwards
//! keys, the pointer and the wheel to it instead of the page, and nothing reaches the page. A
//! press on the scrim is [`SheetOutcome::Scrim`] and the application closes the sheet or ignores
//! it (a sheet that holds a decision ignores it, so a stray click cannot drop the decision); there
//! is no policy flag. It acts on the press, not the release, as [`Flyout`](crate::flyout::Flyout)
//! and the settings window do.
//!
//! Drawing stays composed, not wrapped. Draw the scrim, then the card inside
//! [`pop`](crate::anim::pop), both at the same `t`:
//!
//! ```
//! # use mdshared_ui::{anim::pop, gfx::*, overlay::*, theme::LIGHT};
//! # let (mut bmp, mut gfx) = (mdshared_text::Bitmap::new(400, 300), Gfx::new());
//! # let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
//! # let (pal, t) = (&LIGHT, 0.5);
//! let area = Rect::new(0.0, 0.0, 400.0, 300.0);
//! let card = sheet_card(area, 320.0, 200.0);
//! draw_scrim(&mut p, pal, area, 12.0, t);
//! pop(&mut p, dialog_bounds(card), t, (0.0, DIALOG_RISE), |p| {
//!     let footer = draw_dialog_card_footer(p, pal, card, 8.0, Some(1.0), 56.0);
//!     // ... the sheet's text, its scrolling body above `footer.y`, its buttons
//! #   let _ = footer;
//! });
//! ```
//!
//! The area is the content the sheet dims (Purge's content card runs 12 px past the window on the
//! right and bottom, so its rectangle is the scrim's: the corners that are past the window are
//! cut square there and only the top left is round). For accessibility, name the card with
//! [`a11y::dialog`](crate::a11y) with `modal` true and hide the other top-level nodes with
//! `Node::set_hidden` until the menu and list nodes cover it.
//!
//! The focus: [`Sheet::open`] opens a scope on the focus and [`Sheet::close`] closes it, giving
//! the focus back to the widget that had it. Two sheets that use the same scope id are one scope
//! to the focus, so give each sheet of an application its own id. Only the innermost scope
//! closes: a sheet whose content has opened a menu of its own closes after the menu does.
//!
//! Deliberately not here: drawing the content (the card, its footer, text and buttons are the
//! application's, from `overlay` and `controls`); hiding the page from the accessibility tree;
//! several sheets at once (a second sheet is a second scope and a second model, and the
//! application decides which one gets the input); a policy for closing on a press of the scrim;
//! the animation (the application owns the animator).

use super::dialog_card;
use crate::focus::Focus;
use crate::gfx::{Painter, Rect};
use crate::keys::KeyName;
use crate::theme::Palette;

/// How much of the page colour the scrim lays over a light palette.
pub const SCRIM_LIGHT: f32 = 0.80;
/// How much of the page colour the scrim lays over a dark palette.
pub const SCRIM_DARK: f32 = 0.85;

/// How strongly the scrim dims for `pal` once it is fully there: [`SCRIM_DARK`] for a dark
/// palette (the dark high-contrast one too), else [`SCRIM_LIGHT`].
pub fn scrim_alpha(pal: &Palette) -> f32 {
    if pal.dark { SCRIM_DARK } else { SCRIM_LIGHT }
}

fn finite(r: Rect) -> bool {
    r.x.is_finite() && r.y.is_finite() && r.w.is_finite() && r.h.is_finite()
}

/// A rounded rectangle `area` of `colour` laid over what is there at `alpha`. A radius that is
/// not finite or is negative is 0, an alpha is held to 0 to 1 and a NaN draws nothing, and an
/// area that is not finite or has no size draws nothing.
///
/// To round only some corners, give an area that runs past the clip or the window on the other
/// sides: the corners that are outside are cut square there. That is how a content card that
/// runs past the window at its right and bottom is dimmed.
pub fn draw_scrim_with(
    p: &mut Painter,
    area: Rect,
    radius: f32,
    colour: crate::gfx::Rgb,
    alpha: f32,
) {
    if !finite(area) || area.w <= 0.0 || area.h <= 0.0 || alpha.is_nan() {
        return;
    }
    let radius = if radius.is_finite() && radius >= 0.0 {
        radius
    } else {
        0.0
    };
    let alpha = alpha.clamp(0.0, 1.0);
    if alpha > 0.0 {
        p.rbox_a(area, radius, colour, alpha);
    }
}

/// The scrim of a sheet that is `t` present: the page colour over `area`, at [`scrim_alpha`]
/// times `t`. A `t` that is NaN or at least 1 is 1 (as
/// [`draw_backdrop_presence`](super::draw_backdrop_presence)); one at or below 0 draws nothing.
/// At 1 it is [`draw_scrim_with`] with `pal.page` and `scrim_alpha(pal)`, pixel for pixel.
pub fn draw_scrim(p: &mut Painter, pal: &Palette, area: Rect, radius: f32, t: f32) {
    let t = if t.is_nan() || t >= 1.0 { 1.0 } else { t };
    if t > 0.0 {
        draw_scrim_with(p, area, radius, pal.page, scrim_alpha(pal) * t);
    }
}

/// Everything [`draw_scrim`] touches for `area` at any `t`: the area grown by 2 logical px, the
/// device pixel a rounded edge's antialiasing may reach at any scale down to 0.5. The rectangle
/// to mark as damaged while the scrim enters or leaves.
pub fn scrim_presence_bounds(area: Rect) -> Rect {
    area.inset(-2.0)
}

/// A `cw` by `ch` card in the middle of `area`, shrunk to fit as [`dialog_card`] shrinks it: the
/// card of a sheet over the part of the window the scrim covers. With `area` at the origin it is
/// `dialog_card(cw, ch, area.w, area.h)`. An area that is not finite gives an empty rectangle.
pub fn sheet_card(area: Rect, cw: f32, ch: f32) -> Rect {
    if !finite(area) {
        return Rect::default();
    }
    let c = dialog_card(cw, ch, area.w, area.h);
    Rect::new(c.x + area.x, c.y + area.y, c.w, c.h)
}

/// What a press, release or key meant to an open [`Sheet`]. No outcome is for the page. It is
/// `#[non_exhaustive]`, so match it with a last arm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SheetOutcome {
    /// The content's: a press on its buttons, Tab (to the focus), a hover, the wheel.
    Inside,
    /// A press on the scrim. The application closes the sheet or ignores the press.
    Scrim,
    /// Escape: the application closes the sheet and consumes the key.
    Close,
    /// Taken and nothing happens: a press outside the card and the scrim, a release that did not
    /// begin on the card, a point that is not a number.
    Consumed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    None,
    Card,
    Scrim,
}

/// A modal sheet's model: its focus scope, its area, its card and the press under way. It draws
/// nothing; see the module doc for the hosting contract and how to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sheet<K> {
    scope: K,
    area: Rect,
    card: Rect,
    held: Held,
}

/// Lets go of a press the window lost: [`cancel`](Self::cancel).
impl<K: Copy + Eq> crate::press::LetGo for Sheet<K> {
    fn let_go(&mut self) -> bool {
        self.cancel()
    }
}

impl<K: Copy + Eq> Sheet<K> {
    /// Opens the sheet: its focus scope `scope` is opened on `focus` with
    /// [`flyout::open_scope`](crate::flyout::open_scope), so Tab visits only widgets declared
    /// with `add_in(scope, ..)`, the focus moving to `first` (or the content's first widget) at
    /// the next `end_frame`. The widget that has the focus now gets it back on [`close`](Self::close).
    /// Its area and card are empty until [`place`](Self::place).
    pub fn open(focus: &mut Focus<K>, scope: K, first: Option<K>) -> Sheet<K> {
        crate::flyout::open_scope(focus, scope, first);
        Sheet {
            scope,
            area: Rect::default(),
            card: Rect::default(),
            held: Held::None,
        }
    }

    /// Closes the sheet's focus scope, returning the focus to where it was when the sheet opened
    /// ([`flyout::close_scope`](crate::flyout::close_scope)). It closes only the innermost scope:
    /// with a scope of the content's open inside, it does nothing and says false. It also drops
    /// a press under way.
    pub fn close(&mut self, focus: &mut Focus<K>) -> bool {
        self.held = Held::None;
        crate::flyout::close_scope(focus, self.scope)
    }

    /// The focus scope's id, as given to [`open`](Self::open).
    pub fn scope(&self) -> K {
        self.scope
    }

    /// Places the sheet: the scrim covers `area` and the card is `cw` by `ch` in its middle
    /// ([`sheet_card`]). Call it every frame, like [`Flyout::place_in`](crate::flyout::Flyout::place_in),
    /// so a resize needs no telling. An area that is not finite is empty.
    pub fn place(&mut self, area: Rect, cw: f32, ch: f32) {
        if finite(area) {
            self.area = area;
            self.card = sheet_card(area, cw, ch);
        } else {
            self.area = Rect::default();
            self.card = Rect::default();
        }
    }

    /// The scrim's area as last placed.
    pub fn area(&self) -> Rect {
        self.area
    }

    /// The card's rectangle as last placed.
    pub fn card(&self) -> Rect {
        self.card
    }

    /// A press of the pointer at `x`, `y`: [`Inside`](SheetOutcome::Inside) on the card (and the
    /// release will be the content's), [`Scrim`](SheetOutcome::Scrim) elsewhere in the area, and
    /// [`Consumed`](SheetOutcome::Consumed) outside the area (a rail, a title row) and for a point
    /// that is not a number. It changes only which press is held.
    /// Forward the matching [`release`](Self::release) even when the press was outside the card,
    /// or call [`cancel`](Self::cancel) on capture loss.
    pub fn press(&mut self, x: f32, y: f32) -> SheetOutcome {
        if !x.is_finite() || !y.is_finite() {
            self.held = Held::None;
            SheetOutcome::Consumed
        } else if self.card.contains(x, y) {
            self.held = Held::Card;
            SheetOutcome::Inside
        } else if self.area.contains(x, y) {
            self.held = Held::Scrim;
            SheetOutcome::Scrim
        } else {
            self.held = Held::Scrim;
            SheetOutcome::Consumed
        }
    }

    /// The release that ends a press: [`Inside`](SheetOutcome::Inside) only when the press
    /// began on the card, else [`Consumed`](SheetOutcome::Consumed). So the release of the click
    /// that opened the sheet (no press was seen), and a press dragged from the scrim onto the
    /// card, act on nothing. The held press is dropped either way.
    pub fn release(&mut self, x: f32, y: f32) -> SheetOutcome {
        let held = std::mem::replace(&mut self.held, Held::None);
        if held == Held::Card && x.is_finite() && y.is_finite() {
            SheetOutcome::Inside
        } else {
            SheetOutcome::Consumed
        }
    }

    /// A key: Escape is [`Close`](SheetOutcome::Close), every other key
    /// [`Inside`](SheetOutcome::Inside), the content's. Tab is the content's too: the focus scope
    /// keeps it inside the card.
    pub fn key(&self, key: &KeyName) -> SheetOutcome {
        match key {
            KeyName::Escape => SheetOutcome::Close,
            _ => SheetOutcome::Inside,
        }
    }

    /// A pointer move or a wheel turn at `x`, `y`: [`Inside`](SheetOutcome::Inside) on the card,
    /// or anywhere finite while a press that began on the card is held, else
    /// [`Consumed`](SheetOutcome::Consumed). This includes a wheel turn over the scrim while a
    /// card press is held. It changes nothing.
    pub fn hit(&self, x: f32, y: f32) -> SheetOutcome {
        if x.is_finite() && y.is_finite() && (self.held == Held::Card || self.card.contains(x, y)) {
            SheetOutcome::Inside
        } else {
            SheetOutcome::Consumed
        }
    }

    /// Drops a press under way with no change, wherever the pointer goes next: for when the
    /// window lost the pointer (`Focus(false)`, or the host's `Event::PressLost`), where a
    /// [`release`](Self::release) would act on what is under the pointer. Returns whether a press
    /// was held (draw again if the content shows a pressed look).
    ///
    /// One call lets go of every such widget: this is the widget's
    /// [`press::LetGo`](crate::press::LetGo), for the list an application gives
    /// [`press::let_go_all`](crate::press::let_go_all) on a lost press, a lost keyboard and a
    /// change of scale.
    pub fn cancel(&mut self) -> bool {
        std::mem::replace(&mut self.held, Held::None) != Held::None
    }
}

#[cfg(test)]
#[path = "sheet_tests.rs"]
mod tests;
