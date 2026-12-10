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
//! read the frame at all (a submenu reads the strip of its parents beside it, see below). It
//! takes a new copy by itself when the menu moved or grew beyond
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
//! The copy is the `Menu` value's: a menu that is cloned, or kept and shown again later in
//! the same place, lays down the copy it took. Call [`Menu::under_changed`] when a kept menu
//! is shown again.
//!
//! A submenu takes its copy after its parent menus are drawn, so it frosts the content and
//! its parents as drawn. Before a cascade draws a submenu it reads what the menus under it
//! have just drawn where the submenu's blur would read it, and the submenu takes a new copy
//! when those pixels are not the ones its copy was taken over: whatever a parent draws
//! differently, the submenu follows. While a whole cascade enters, drawn a few px off its
//! place on each frame, that is a copy a frame for an open submenu. Under a clip that leaves
//! out part of what would be read the frame there may be an earlier frame's, so the copy is
//! kept. A caller that draws the levels itself, menu by menu, has none of this and calls
//! `under_changed` on the submenu.
//!
//! # The text on it
//!
//! A tint lets the content's colours through, and with them the text's contrast would depend
//! on what lies under the menu. So the tint asked for is a least: on each palette it is raised
//! to [`Glass::least_tint`], the strength at which the palette's `text` still stands
//! [`TEXT_CONTRAST`] to 1, and its `muted` (a submenu's arrow, a second line, a heading)
//! [`HINT_CONTRAST`] to 1, from the fill over any content, each measured over white and over
//! black. [`Glass::tint_on`] is the strength used. The shortcut texts, which an opaque menu
//! writes in `faint`, are written on glass in an ink that keeps [`HINT_CONTRAST`] too
//! ([`Glass::held_ink`]); the tint is not raised for them, and a greyed row keeps `faint`.
//! Not held: the tick's `accent`, icons in their own colours, greyed rows. A palette that
//! cannot reach the floor on its own `popup` gets the opaque fill and is no more readable for
//! it. Over ordinary content, which is near the palette's own page colour, the contrasts are
//! close to the opaque menu's.
//!
//! Deliberately not here: the blur itself ([`crate::gfx::Blurred`]), a frosted card for other
//! popups (flyouts, dialogs, tooltips), noise over the tint, a tint in another colour than the
//! palette's `popup`, and watching the frame for changes.

use super::{Look, Menu, join};
use crate::gfx::{Blurred, Painter, Rect, Rgb, Shade, Spread, mix, tinted_high, tinted_low};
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

/// How much of the palette's `hover` the lit row of a frosted menu is, whatever the tint: the
/// rest is the frosted fill under it, so the highlight reads as part of the glass and not as
/// a card laid on it.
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
    /// How much of the fill is the palette's `popup`, 0 to 1, at least; the rest is the
    /// blurred content. The menu raises it as far as the content it measured under it needs
    /// for its text to read, and no further (see the [module](self)).
    pub tint: f32,
    /// What the tint is raised for: the content measured under the menu, or any content.
    floor: Floor,
}

/// What a glass raises its tint for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Floor {
    /// The content under the menu, measured in each blurred copy when it is taken.
    Measured,
    /// Any content at all, as if pure white or pure black lay under the menu
    /// ([`Glass::any_content`]).
    AnyContent,
}

impl Glass {
    /// A blur of 16 px under a tint of at least 0.40, raised over content that needs more
    /// for the text to read: the content's shapes are gone and its colours remain, about
    /// what a Windows 11 menu shows.
    pub const DEFAULT: Glass = Glass {
        radius: 16.0,
        tint: 0.40,
        floor: Floor::Measured,
    };

    /// A glass of this blur and least tint, raised for the content under the menu as
    /// [`DEFAULT`](Self::DEFAULT)'s is.
    pub const fn new(radius: f32, tint: f32) -> Glass {
        Glass {
            radius,
            tint,
            floor: Floor::Measured,
        }
    }

    /// This glass with its tint held for any content: raised to what the text needs over pure
    /// white and over pure black whatever lies under the menu, so the tint is
    /// [`tint_on`](Self::tint_on) on every copy and does not follow the content (0.69 on
    /// [`LIGHT`](crate::theme::LIGHT) and 0.81 on [`DARK`](crate::theme::DARK) with the
    /// default). For an application that wants the menu to look the same over everything; the
    /// menu then reads as almost opaque over ordinary content. Nothing is measured.
    pub const fn any_content(self) -> Glass {
        Glass {
            floor: Floor::AnyContent,
            ..self
        }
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
            floor: self.floor,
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
    /// lies under it. The quiet inks may have their worst at the other end
    /// ([`fill_range`](Self::fill_range)).
    pub fn worst_fill(pal: &Palette, tint: f32) -> Rgb {
        mix(Glass::worst(pal), pal.popup, tint.clamp(0.0, 1.0))
    }

    /// The two ends of what the fill of a frosted menu can be at tint `tint`: over white
    /// content and over black. Every fill lies between them, channel by channel, so an ink
    /// that keeps a contrast from both keeps it from all (an ink between the two does not
    /// keep it, and is not measured as if it did).
    pub fn fill_range(pal: &Palette, tint: f32) -> [Rgb; 2] {
        let tint = tint.clamp(0.0, 1.0);
        [[255u8; 3], [0u8; 3]].map(|end| mix(end, pal.popup, tint))
    }

    /// The least tint at which `pal`'s `text` stands [`TEXT_CONTRAST`] to 1 and its `muted`
    /// [`HINT_CONTRAST`] to 1 from the frosted fill over any content, white or black, each ink
    /// measured against both, and `text` [`TEXT_CONTRAST`] to 1 on the lit row too: the tint
    /// of a glass held for [any content](Self::any_content), and the most a measured one
    /// needs. 0.69 on [`LIGHT`](crate::theme::LIGHT) and 0.81 on
    /// [`DARK`](crate::theme::DARK). It is found in steps of 1/256, each fill worked out as
    /// the copy's pixels are, rounding included.
    ///
    /// 1, the opaque fill, for a palette whose colours do not reach those contrasts on its
    /// own `popup`. That does not make such a palette readable: it only adds nothing to what
    /// its opaque menu already lacks.
    pub fn least_tint(pal: &Palette) -> f32 {
        let fit = Fit::new(
            pal,
            &[
                (pal.text, TEXT_CONTRAST, false),
                (pal.muted, HINT_CONTRAST, false),
                (pal.text, TEXT_CONTRAST, true),
            ],
        );
        fit.least(&Spread::any(), 0, 256) as f32 / 256.0
    }

    /// The tint a menu of this glass is drawn with on `pal` over the worst content: its own,
    /// or [`least_tint`](Self::least_tint) when that is more. A glass held for
    /// [any content](Self::any_content) is drawn with it over everything; a measured glass
    /// (the default) never needs more, and over ordinary content much less
    /// ([`Menu::glass_tint`] says what it took).
    pub fn tint_on(&self, pal: &Palette) -> f32 {
        self.sane().tint.max(Glass::least_tint(pal))
    }

    /// `ink`, one of `pal`'s quiet inks, as a frosted menu of this glass draws it on `pal`:
    /// moved toward `text`, a sixteenth of the way at a time, until it stands
    /// [`HINT_CONTRAST`] to 1 from the fill over any content at [`tint_on`](Self::tint_on);
    /// `ink` itself when it already does, `text` when nothing less does. The tint is not
    /// raised for it there; a measured glass holds the ink it gives over the content measured.
    pub fn held_ink(&self, pal: &Palette, ink: Rgb) -> Rgb {
        let s = strength(self.tint_on(pal));
        (0..16)
            .map(|k| mix(ink, pal.text, k as f32 / 16.0))
            .find(|c| Fit::new(pal, &[(*c, HINT_CONTRAST, false)]).holds(&Spread::any(), s))
            .unwrap_or(pal.text)
    }
}

/// A tint, 0 to 1, in the 256ths the copy is mixed in.
fn strength(tint: f32) -> u32 {
    (tint.clamp(0.0, 1.0) * 256.0).round() as u32
}

/// The luminance of `c` ([`crate::cover::luminance`], the same number to the last bit), from a
/// table made once.
fn lum(c: Rgb) -> f32 {
    static TABLE: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| std::array::from_fn(|v| crate::cover::linear(v as u8)));
    0.2126 * t[c[0] as usize] + 0.7152 * t[c[1] as usize] + 0.0722 * t[c[2] as usize]
}

/// The lit row's colour over `fill`: `hover` at [`LIT`], blended as the painter blends it.
fn lit_over(fill: Rgb, hover: Rgb) -> Rgb {
    let a = (LIT * 256.0) as u32;
    std::array::from_fn(|k| ((hover[k] as u32 * a + fill[k] as u32 * (256 - a)) >> 8) as u8)
}

/// One ink a frosted fill keeps readable.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Guard {
    /// The ink's luminance.
    lum: f32,
    /// The contrast it keeps.
    need: f32,
    /// Whether it is written on the lit row, the highlight over the fill, and not on the fill.
    lit: bool,
    /// Whether it is darker than its ground at full tint. Its worst is then where the
    /// content is darkest, and it keeps its contrast only while the ground stays lighter
    /// than it; a light ink the other way round.
    dark: bool,
}

impl Guard {
    /// Whether the ink reads on a ground of luminance `ground`, on its own side of it.
    fn keeps(&self, ground: f32) -> bool {
        // The ratio as `cover::contrast` works it out, to the last bit.
        if self.dark {
            ground > self.lum && (ground + 0.05) / (self.lum + 0.05) >= self.need
        } else {
            ground < self.lum && (self.lum + 0.05) / (ground + 0.05) >= self.need
        }
    }
}

/// The inks a frosted fill keeps readable on a palette, and the search for the least tint
/// that keeps them over a measured content ([`Spread`]).
#[derive(Clone, Debug, PartialEq)]
struct Fit {
    popup: Rgb,
    hover: Rgb,
    guards: Vec<Guard>,
}

impl Fit {
    /// The fit for `inks`: each a colour, the contrast it keeps, and whether it is written on
    /// the lit row.
    fn new(pal: &Palette, inks: &[(Rgb, f32, bool)]) -> Fit {
        let ground = |lit: bool| {
            lum(if lit {
                lit_over(pal.popup, pal.hover)
            } else {
                pal.popup
            })
        };
        let guards = inks
            .iter()
            .map(|&(ink, need, lit)| Guard {
                lum: lum(ink),
                need,
                lit,
                dark: lum(ink) < ground(lit),
            })
            .collect();
        Fit {
            popup: pal.popup,
            hover: pal.hover,
            guards,
        }
    }

    /// Whether every ink keeps its contrast from every pixel of a copy of `spread` tinted at
    /// `s` 256ths: the dark inks over the darkest the copy can be, the light ones over the
    /// lightest, on the fill and on the lit row.
    fn holds(&self, spread: &Spread, s: u32) -> bool {
        let side = |dark: bool, corners: &[[u16; 3]]| {
            let guards: Vec<&Guard> = self.guards.iter().filter(|g| g.dark == dark).collect();
            if guards.is_empty() {
                return true;
            }
            let lit = guards.iter().any(|g| g.lit);
            corners.iter().all(|u| {
                let fill: Rgb = std::array::from_fn(|k| {
                    if dark {
                        tinted_low(u[k], self.popup[k], s)
                    } else {
                        tinted_high(u[k], self.popup[k], s)
                    }
                });
                let on_fill = lum(fill);
                let on_lit = if lit {
                    lum(lit_over(fill, self.hover))
                } else {
                    on_fill
                };
                guards
                    .iter()
                    .all(|g| g.keeps(if g.lit { on_lit } else { on_fill }))
            })
        };
        side(true, &spread.low) && side(false, &spread.high)
    }

    /// The least strength in 256ths, from `from` up to `to`, at which every ink holds over
    /// `spread`: `from` when it holds there, and 256 (the opaque fill) when not even `to`
    /// does. A search by halves whose upper end always holds, so the answer is one that was
    /// tried and held.
    fn least(&self, spread: &Spread, from: u32, to: u32) -> u32 {
        let (from, to) = (from.min(256), to.clamp(from.min(256), 256));
        if self.holds(spread, from) {
            return from;
        }
        let mut hi = if to < 256 && self.holds(spread, to) {
            to
        } else {
            256
        };
        let mut lo = from + 1;
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.holds(spread, mid) {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        hi
    }
}

/// What a frosted menu worked out for its glass on a palette, kept until either changes.
#[derive(Clone, Debug)]
struct Fitted {
    /// The glass and the palette's colours it was worked out for: `popup`, `text`, `muted`,
    /// `faint`, `hover`.
    key: (Glass, [Rgb; 5]),
    /// The ink of the shortcut texts ([`Glass::held_ink`] of `faint`).
    hint: Rgb,
    /// The inks the tint keeps readable: `text` on the fill and on the lit row, `muted`,
    /// the shortcut ink.
    fit: Fit,
    /// The tint asked for, and the one over any content ([`Glass::tint_on`]).
    least: f32,
    most: f32,
}

impl Fitted {
    fn new(glass: Glass, pal: &Palette) -> Fitted {
        let hint = glass.held_ink(pal, pal.faint);
        Fitted {
            key: (
                glass,
                [pal.popup, pal.text, pal.muted, pal.faint, pal.hover],
            ),
            hint,
            fit: Fit::new(
                pal,
                &[
                    (pal.text, TEXT_CONTRAST, false),
                    (pal.muted, HINT_CONTRAST, false),
                    (hint, HINT_CONTRAST, false),
                    (pal.text, TEXT_CONTRAST, true),
                ],
            ),
            least: glass.sane().tint,
            most: glass.tint_on(pal),
        }
    }

    /// The tint for a copy whose content measured `spread`: the least asked for when that
    /// keeps every ink, else the least that does, never more than the tint over any content.
    fn tint(&self, spread: &Spread) -> f32 {
        let (from, to) = (strength(self.least), strength(self.most));
        match self.fit.least(spread, from, to) {
            s if s == from => self.least,
            s if s == to => self.most,
            s => s as f32 / 256.0,
        }
    }
}

/// What a frosted menu keeps between draws.
#[derive(Clone, Debug, Default)]
pub(crate) struct Held {
    copy: Option<Box<Blurred>>,
    /// What the menus under this one had drawn when the copy was taken
    /// ([`Menu::glass_over`]).
    over: u64,
    /// What the glass needs on the palette of the last draw.
    fitted: Option<Box<Fitted>>,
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
            self.glass.fitted = None;
            return false;
        };
        let key = (
            glass,
            [pal.popup, pal.text, pal.muted, pal.faint, pal.hover],
        );
        if self.glass.fitted.as_ref().is_none_or(|f| f.key != key) {
            // Other inks or another glass: the tint is worked out again, over a new copy.
            self.glass.fitted = Some(Box::new(Fitted::new(glass, pal)));
            self.glass.copy = None;
        }
        let need = also.map_or(self.rect, |r| union(self.rect, r));
        let held = self.glass.copy.as_ref();
        if !held.is_some_and(|b| b.serves(p, need, glass.radius, pal.popup, b.strength())) {
            let Some(fitted) = self.glass.fitted.as_deref() else {
                return false;
            };
            let r = need.inset(-KEPT);
            let copy = match glass.floor {
                Floor::AnyContent => p.blur_behind(r, glass.radius, pal.popup, fitted.most),
                Floor::Measured => {
                    p.blur_behind_fit(r, glass.radius, pal.popup, |spread| fitted.tint(spread))
                }
            };
            self.glass.copy = Some(Box::new(copy));
            self.glass.taken = self.glass.taken.wrapping_add(1);
        }
        true
    }

    /// The tint this frosted menu is drawn with, 0 to 1: the least that keeps its text, its
    /// `muted` and its shortcut texts readable over the content it measured under it when it
    /// took its blurred copy, and never less than its glass's `tint` (see the
    /// [module](self)). It changes only when the menu takes a new copy, never between. `None`
    /// for a menu that is not frosted or holds no copy yet.
    pub fn glass_tint(&self) -> Option<f32> {
        self.held_glass().map(Blurred::strength)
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

    /// The ink of an enabled row's shortcut text: the palette's `faint`, made strong enough
    /// to read on a frosted menu ([`Glass::held_ink`]). `faint` itself on an opaque menu.
    pub(crate) fn hint_ink(&self, pal: &Palette) -> Rgb {
        self.glass.fitted.as_ref().map_or(pal.faint, |f| f.hint)
    }

    /// Tells this frosted submenu what the menus under it have drawn near it, now that they
    /// are drawn and before it is: its copy is dropped when that is not what they had drawn
    /// when the copy was taken. `ancestors` are their rectangles and how many copies each has
    /// taken; `also` is one more thing drawn under it (the tab of a joined root).
    ///
    /// What they drew is read from the frame, where this menu's blur would read it (its
    /// rectangle and three radii round it, inside each ancestor's rectangle), so nothing an
    /// ancestor draws is left out: icons, a filter's text, a picker's rows, a row fading.
    /// Under a clip that leaves out a part of that, the frame there may be an earlier frame's
    /// (an application repainting by damage), so the copy is kept as it is.
    pub(crate) fn glass_over(
        &mut self,
        p: &Painter,
        ancestors: impl Iterator<Item = (Rect, u32)>,
        also: Option<Rect>,
    ) {
        let Some(glass) = self.glass() else {
            return;
        };
        let near = self.rect.inset(-(3.0 * glass.radius + KEPT + 1.0));
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let mut whole = true;
        let mut feed = |r: Rect, h: &mut std::collections::hash_map::DefaultHasher| {
            let (x, y) = (r.x.max(near.x), r.y.max(near.y));
            let (w, bottom) = (
                r.right().min(near.right()) - x,
                r.bottom().min(near.bottom()),
            );
            if w > 0.0 && bottom > y {
                whole &= p.hash_frame(Rect::new(x, y, w, bottom - y), h);
            }
        };
        for (rect, taken) in ancestors {
            taken.hash(&mut h);
            feed(rect, &mut h);
        }
        if let Some(r) = also {
            feed(r, &mut h);
        }
        let seen = h.finish();
        if whole && self.glass.over != seen {
            self.glass.over = seen;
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
                if copy.serves(p, tab, glass.radius, pal.popup, copy.strength()) =>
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

#[cfg(test)]
#[path = "menu_glass_more_tests.rs"]
mod more_tests;

#[cfg(test)]
#[path = "menu_glass_adaptive_tests.rs"]
mod adaptive_tests;
