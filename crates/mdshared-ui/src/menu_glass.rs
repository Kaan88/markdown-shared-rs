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
//! The menu raises the requested tint until its enabled labels, shortcut text and secondary
//! text keep [`TEXT_CONTRAST`], and its muted icons, submenu arrows and accent marks keep
//! [`HINT_CONTRAST`]. Danger labels and icons are fitted with their actual error ink. Each goal
//! is capped at the role's contrast against the opaque `popup`. The same goals apply through
//! the row highlight, including during fades. A current row gets one highlight, and two
//! contrasting strokes mark the selected row when the highlight barely changes its fill.
//! Use [`Glass::with_pointer_hover_fill_only`] to leave just the fill for pointer hover.
//! Shortcut and secondary text can move toward `text` ([`Glass::held_ink`]). Shortcut pills
//! are fitted against their own solid fill. Disabled text and caller-supplied colors keep their
//! own inks. Large captures and a glass held for any content use the any-content tint.
//!
//! Deliberately not here: the blur itself ([`crate::gfx::Blurred`]), a frosted card for other
//! popups (flyouts, dialogs, tooltips), noise over the tint, a tint in another colour than the
//! palette's `popup`, and watching the frame for changes.

use super::{Look, Menu, join, kmail};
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

/// The contrast goal for muted icons, submenu arrows and accent marks on a frosted row.
/// It is WCAG's minimum for non-text controls.
pub const HINT_CONTRAST: f32 = 3.0;

/// The maximum share of the palette's `hover` blended over a frosted row. A custom palette
/// can need a smaller share to keep the ink's contrast through the highlight.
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
    pointer_hover_fill_only: bool,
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
        pointer_hover_fill_only: false,
    };

    /// A glass of this blur and least tint, raised for the content under the menu as
    /// [`DEFAULT`](Self::DEFAULT)'s is.
    pub const fn new(radius: f32, tint: f32) -> Glass {
        Glass {
            radius,
            tint,
            floor: Floor::Measured,
            pointer_hover_fill_only: false,
        }
    }

    /// This glass with its tint held for any content. Every copy uses
    /// [`tint_on`](Self::tint_on), which covers both white and black without measuring the
    /// capture. Use this for a consistent tint as the content changes.
    pub const fn any_content(self) -> Glass {
        Glass {
            floor: Floor::AnyContent,
            ..self
        }
    }

    /// Use the usual fading fill alone for a row highlighted by the pointer.
    /// By default a faint fill also gets a black and white mark. Keyboard
    /// highlights keep that mark when their fill needs it. Opaque and
    /// high-contrast menus keep their own highlights.
    pub const fn with_pointer_hover_fill_only(self) -> Self {
        Self {
            pointer_hover_fill_only: true,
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
            ..self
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

    /// The least tint that keeps the standard row inks readable over any content, on both
    /// the plain and lit row. The goal for each ink is capped at its contrast on `pal.popup`.
    /// It is found in steps of 1/256 using the copy's rounding rules, and can reach 1 if
    /// only the opaque fill holds the required contrasts over every backdrop. A menu with
    /// enabled danger rows also fits its error ink and can need a stronger tint.
    pub fn least_tint(pal: &Palette) -> f32 {
        Glass::new(0.0, 0.0).tint_on(pal)
    }

    /// The tint a menu of this glass is drawn with on `pal` over the worst content: its own,
    /// or [`least_tint`](Self::least_tint) when that is more. A glass held for
    /// [any content](Self::any_content) is drawn with it over everything; a measured glass
    /// (the default) can use less over ordinary content. A menu with enabled danger rows
    /// also fits its error ink. [`Menu::glass_tint`] says what it took.
    pub fn tint_on(&self, pal: &Palette) -> f32 {
        Fitted::new(*self, pal, None).most
    }

    /// `ink` for enabled secondary or shortcut text, moved toward `text` a sixteenth at a time
    /// until it keeps [`TEXT_CONTRAST`] on plain and lit rows at [`tint_on`](Self::tint_on).
    /// The original ink is returned if it already holds. If no step meets the text goal,
    /// a fallback keeps the original ink's capped contrast, using `text` when it can meet
    /// that goal and keeping the original ink otherwise.
    pub fn held_ink(&self, pal: &Palette, ink: Rgb) -> Rgb {
        let fitted = Fitted::new(*self, pal, None);
        if ink == pal.faint {
            fitted.hint
        } else if ink == pal.muted {
            fitted.detail
        } else {
            fitted.fit.held_text(ink, pal.text, strength(fitted.most)).0
        }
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

/// The lit row's colour over `fill`, blended in the painter's 256ths.
fn lit_over(fill: Rgb, hover: Rgb, a: u32) -> Rgb {
    std::array::from_fn(|k| ((hover[k] as u32 * a + fill[k] as u32 * (256 - a)) >> 8) as u8)
}

/// The adverse channel bounds for an ink from the plain fill through the lit row. Each
/// channel moves monotonically with highlight strength, including fades and rounded edges.
fn row_ground(fill: Rgb, hover: Rgb, alpha: u32, dark: bool) -> f32 {
    let lit = lit_over(fill, hover, alpha);
    lum(std::array::from_fn(|k| {
        if dark {
            fill[k].min(lit[k])
        } else {
            fill[k].max(lit[k])
        }
    }))
}

/// One ink a frosted fill keeps readable.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Guard {
    /// The ink's luminance.
    lum: f32,
    /// The contrast it keeps.
    need: f32,
    /// Whether it is darker than its ground at full tint. Its worst is then where the
    /// content is darkest, and it keeps its contrast only while the ground stays lighter
    /// than it; a light ink the other way round.
    dark: bool,
}

impl Guard {
    /// The contrast goal, capped at what the palette gives on its opaque popup fill.
    fn on_popup(ink: Rgb, goal: f32, popup: Rgb) -> Self {
        let (lum, ground) = (lum(ink), lum(popup));
        let opaque = (lum.max(ground) + 0.05) / (lum.min(ground) + 0.05);
        Self {
            lum,
            need: goal.min(opaque),
            dark: lum < ground,
        }
    }

    /// Whether the ink reads on a ground of luminance `ground`, on its own side of it.
    fn keeps(&self, ground: f32) -> bool {
        // The ratio as `cover::contrast` works it out, to the last bit.
        self.need <= 1.0
            || if self.dark {
                (ground + 0.05) / (self.lum + 0.05) >= self.need
            } else {
                (self.lum + 0.05) / (ground + 0.05) >= self.need
            }
    }
}

/// The inks a frosted fill keeps readable on a palette, and the search for the least tint
/// that keeps them over a measured content ([`Spread`]).
#[derive(Clone, Debug, PartialEq)]
struct Fit {
    popup: Rgb,
    hover: Rgb,
    lit_alpha: u32,
    guards: Vec<Guard>,
}

impl Fit {
    /// The usual inks and, if drawn, the danger label and icon's shared ink.
    fn new(pal: &Palette, danger: Option<Rgb>) -> Fit {
        let mut guards = vec![
            Guard::on_popup(pal.text, TEXT_CONTRAST, pal.popup),
            Guard::on_popup(pal.muted, HINT_CONTRAST, pal.popup),
            Guard::on_popup(pal.accent, HINT_CONTRAST, pal.popup),
        ];
        if let Some(ink) = danger {
            // The label's goal also covers its icon's lower goal for the same ink.
            guards.push(Guard::on_popup(ink, TEXT_CONTRAST, pal.popup));
        }
        let mut fit = Fit {
            popup: pal.popup,
            hover: pal.hover,
            lit_alpha: (LIT * 256.0) as u32,
            guards,
        };
        fit.limit_highlight();
        fit
    }

    /// A custom hover that weakens an ink over the opaque popup gets a lighter touch.
    fn limit_highlight(&mut self) {
        self.lit_alpha = (0..=self.lit_alpha)
            .rev()
            .find(|&a| {
                self.guards
                    .iter()
                    .all(|g| g.keeps(row_ground(self.popup, self.hover, a, g.dark)))
            })
            .unwrap_or(0);
    }

    /// The closest sixteenth toward `text` that meets the text goal on both rows at the
    /// any-content tint. A fallback keeps the original ink's capped goal, even when it
    /// can use the label's colour. It may need a stronger tint than the usual inks.
    fn held_text(&self, original: Rgb, text: Rgb, s: u32) -> (Rgb, Guard) {
        let spread = Spread::any();
        for step in 0..16 {
            let ink = mix(original, text, step as f32 / 16.0);
            let guard = Guard::on_popup(ink, TEXT_CONTRAST, self.popup);
            if guard.need == TEXT_CONTRAST && self.holds_inks(&spread, s, &[guard]) {
                return (ink, guard);
            }
        }
        let original_guard = Guard::on_popup(original, TEXT_CONTRAST, self.popup);
        let substitute = Guard::on_popup(text, TEXT_CONTRAST, self.popup);
        if substitute.need >= original_guard.need {
            (
                text,
                Guard {
                    need: original_guard.need,
                    ..substitute
                },
            )
        } else {
            (original, original_guard)
        }
    }

    /// Whether every ink keeps its contrast from every pixel of a copy of `spread` tinted at
    /// `s` 256ths: the dark inks over the darkest the copy can be, the light ones over the
    /// lightest, on the fill and on the lit row.
    fn holds(&self, spread: &Spread, s: u32) -> bool {
        self.holds_inks(spread, s, &self.guards)
    }

    fn holds_inks(&self, spread: &Spread, s: u32, inks: &[Guard]) -> bool {
        let side = |dark: bool, corners: &[[u16; 3]]| {
            let guards = || inks.iter().filter(|g| g.dark == dark);
            if guards().next().is_none() {
                return true;
            }
            corners.iter().all(|u| {
                let fill: Rgb = std::array::from_fn(|k| {
                    if dark {
                        tinted_low(u[k], self.popup[k], s)
                    } else {
                        tinted_high(u[k], self.popup[k], s)
                    }
                });
                let ground = row_ground(fill, self.hover, self.lit_alpha, dark);
                guards().all(|g| g.keeps(ground))
            })
        };
        side(true, &spread.low) && side(false, &spread.high)
    }

    /// The least strength in 256ths, from `from` up to `to`, at which every ink holds over
    /// `spread`. The upper end holds by construction, including at full tint where the
    /// protected inks keep at least their capped contrast on the palette's popup.
    fn least(&self, spread: &Spread, from: u32, to: u32) -> u32 {
        let (from, to) = (from.min(256), to.clamp(from.min(256), 256));
        if self.holds(spread, from) {
            return from;
        }
        let mut hi = to;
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
    /// `faint`, `hover`, `accent`, and the danger ink when a row uses it. The dark flag
    /// selects the shortcut pill's fill.
    key: (Glass, [Rgb; 6], Option<Rgb>, bool),
    /// The ink of the shortcut texts ([`Glass::held_ink`] of `faint`).
    hint: Rgb,
    /// The ink of secondary text, starting with `muted`.
    detail: Rgb,
    /// The shortcut ink for a pill's own opaque fill.
    pill_hint: Rgb,
    /// The inks the tint keeps readable on the fill and on the lit row.
    fit: Fit,
    /// The tint asked for, and the one over any content ([`Glass::tint_on`]).
    least: f32,
    most: f32,
}

impl Fitted {
    fn key(
        glass: Glass,
        pal: &Palette,
        danger: Option<Rgb>,
    ) -> (Glass, [Rgb; 6], Option<Rgb>, bool) {
        (
            glass,
            [
                pal.popup, pal.text, pal.muted, pal.faint, pal.hover, pal.accent,
            ],
            danger,
            pal.dark,
        )
    }

    fn new(glass: Glass, pal: &Palette, danger: Option<Rgb>) -> Fitted {
        let mut fit = Fit::new(pal, danger);
        let least = glass.sane().tint;
        let spread = Spread::any();
        let base = strength(least).max(fit.least(&spread, 0, 256));
        let (hint, hint_guard) = fit.held_text(pal.faint, pal.text, base);
        let (detail, detail_guard) = fit.held_text(pal.muted, pal.text, base);
        fit.guards.extend([hint_guard, detail_guard]);
        fit.limit_highlight();
        let most = least.max(fit.least(&spread, 0, 256) as f32 / 256.0);
        Fitted {
            key: Self::key(glass, pal, danger),
            hint,
            detail,
            pill_hint: fit_pill_text(pal),
            fit,
            least,
            most,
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

/// A shortcut pill already has an opaque fill. Keep its original contrast and move its
/// enabled text toward the label ink when that improves it toward the text goal.
fn fit_pill_text(pal: &Palette) -> Rgb {
    let fill = kmail::hint_pill_fill(pal);
    let contrast = |ink| crate::cover::contrast(ink, fill);
    let mut best = pal.muted;
    let mut best_contrast = contrast(best);
    if best_contrast < TEXT_CONTRAST {
        for step in 1..=16 {
            let ink = mix(pal.muted, pal.text, step as f32 / 16.0);
            let actual = contrast(ink);
            if actual >= TEXT_CONTRAST {
                return ink;
            }
            if actual > best_contrast {
                best = ink;
                best_contrast = actual;
            }
        }
    }
    best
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

/// Marks the selected row with two contrasting strokes. A one-device-pixel row gets
/// whichever of black or white contrasts more with its fill.
fn draw_row_cue(p: &mut Painter, row: Rect, fill: Rgb) {
    let (x0, y0, x1, y1) = p.dev_rect(row);
    let (w, h) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
    if w <= 0 || h <= 0 {
        return;
    }
    let margin = ((6.0 * p.scale).round() as i32).clamp(0, w / 4);
    let (left, right) = (x0 + margin, x1 - margin);
    let y = y1 - h.min(3);
    let old = p.clip_to_dev(x0, y0, x1, y1);
    let (black, white) = ([0; 3], [255; 3]);
    if h >= 2 {
        p.fill_dev(left, y, right, y + 1, black, 1.0);
        p.fill_dev(left, y + 1, right, y + 2, white, 1.0);
    } else {
        let contrast = crate::cover::contrast;
        let ink = if contrast(fill, white) >= contrast(fill, black) {
            white
        } else {
            black
        };
        p.fill_dev(left, y, right, y + 1, ink, 1.0);
    }
    p.restore(old);
}

impl<T: Clone> Menu<T> {
    /// The glass this menu is drawn with: its look's, and none under high contrast.
    pub fn glass(&self) -> Option<Glass> {
        self.look.glass.filter(|_| !self.high_contrast)
    }

    /// Whether the current highlight uses the fill-only pointer style. Include
    /// this with the highlighted row when deciding whether a menu needs repainting.
    pub fn pointer_hover_fill_only(&self) -> bool {
        self.hover.is_some()
            && self.hover == self.pointer_hover
            && self
                .glass()
                .is_some_and(|glass| glass.pointer_hover_fill_only)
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
        let danger = self
            .rich
            .iter()
            .zip(&self.items)
            .any(|(rich, item)| rich.danger && item.enabled)
            .then(|| crate::controls::field::error_ink(pal, false));
        let key = Fitted::key(glass, pal, danger);
        if self.glass.fitted.as_ref().is_none_or(|f| f.key != key) {
            // Other inks or another glass: the tint is worked out again, over a new copy.
            self.glass.fitted = Some(Box::new(Fitted::new(glass, pal, danger)));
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
                    p.blur_behind_fit(r, glass.radius, pal.popup, fitted.most, |spread| {
                        fitted.tint(spread)
                    })
                }
            };
            self.glass.copy = Some(Box::new(copy));
            self.glass.taken = self.glass.taken.wrapping_add(1);
        }
        true
    }

    /// The tint of the menu's current blurred copy, from 0 to 1. It is fitted to the copy's
    /// content when measured, and uses [`Glass::tint_on`] when measurement is skipped.
    /// It is at least the glass's requested tint and changes only when a copy is taken.
    /// `None` for a menu without glass or without a copy yet.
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

    /// The ink of enabled secondary text, including section headings.
    pub(crate) fn detail_ink(&self, pal: &Palette) -> Rgb {
        self.glass.fitted.as_ref().map_or(pal.muted, |f| f.detail)
    }

    /// The ink of an enabled shortcut on a pill, which has a fill of its own.
    pub(super) fn pill_hint_ink(&self, pal: &Palette) -> Rgb {
        self.glass
            .fitted
            .as_ref()
            .map_or(pal.muted, |f| f.pill_hint)
    }

    /// How much of the palette's hover colour is drawn over the menu fill.
    pub(crate) fn lit_alpha(&self) -> f32 {
        self.glass
            .fitted
            .as_ref()
            .map_or(1.0, |f| f.fit.lit_alpha as f32 / 256.0)
    }

    /// Marks a selected row if its rounded highlight blend changes the fill at the row's
    /// centre by less than 1.10:1. A current row already has that highlight before selection.
    /// The kept copy supplies the unlit pixel even when damage clips the centre out of this draw.
    pub(super) fn draw_glass_row_cue(
        &self,
        p: &mut Painter,
        row: Rect,
        hover: Rgb,
        alpha: f32,
        already_lit: bool,
    ) {
        if self.pointer_hover_fill_only() {
            return;
        }
        let Some(copy) = self.held_glass() else {
            return;
        };
        let (x0, y0, x1, y1) = p.dev_rect(row);
        let (bx0, by0, bx1, by1) = copy.dev_rect();
        let (x0, y0, x1, y1) = (x0.max(bx0), y0.max(by0), x1.min(bx1), y1.min(by1));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let Some(fill) = copy.color_dev(x0.midpoint(x1), y0.midpoint(y1)) else {
            return;
        };
        let lit = lit_over(fill, hover, (alpha * 256.0) as u32);
        if already_lit || crate::cover::contrast(fill, lit) < 1.10 {
            draw_row_cue(p, row, lit);
        }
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

#[cfg(test)]
#[path = "menu_glass_row_tests.rs"]
mod row_tests;
