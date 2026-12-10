//! The shape of a single-choice group of chips: how the options of a selector bar are drawn,
//! as a choice an application makes once and the whole group follows. Four shapes plus the
//! default ([`ChipShape`]): pills, soft pills, a segmented track with a thumb, and rectangles,
//! beside [`ChipShape::Standard`], which is what the selector has always drawn and is the
//! default. In the design mockup this was made from (its CSS, read for the exact numbers:
//! `theme-page.html`, the rules `.mix[data-chip=...]`) a "chip" is one option of such a group —
//! "Recommended | Size | Risk", one of them picked — so this is the look of the selector bar's
//! options ([`crate::segments::draw_selector_shaped`]), not of the removable tag
//! [`crate::controls::chip`], which is a different control.
//!
//! The values are the mockup's, at its default rounding (`r4`, whose `--rchip` is 4 px, the
//! toolkit's [`RADIUS`]) and its default washes, which [`crate::control_shape`] already has and
//! which are reused here. The table is the whole of it. A "wash" is white over a dark palette
//! and black over a light one, at the alpha the mockup's `--w06`, `--w10` and `--w16` give it.
//!
//! | Shape | Option at rest | Option picked |
//! |---|---|---|
//! | Rectangles | fill wash 10%, edge 1 px wash 10%, corners 4 px | the accent filling the box, no edge, the on-accent ink, the semibold face |
//! | Pills | as Rectangles, but fill wash 6% and fully round corners | as Rectangles' picked |
//! | Soft pills | no fill, edge 1 px wash 16%, fully round corners | the accent at 24% over the ground, edge 1 px of the accent at 62%, the ink the accent (moved until it reads), the regular face |
//! | Segmented | one track behind them all: fill wash 10%, corners 7 px, 3 px of padding; the options themselves draw nothing | the ink the text colour, on a thumb that slides under the picked option: the popup colour, corners 4 px, a shadow `0 1px 3px` of the mockup's `--sh` and a 1 px top highlight of its `--hi` |
//!
//! The options sit 3 px inside their own tile on each side, so the group reads with the
//! mockup's 6 px of gap between the chips; Segmented has no gap (the mockup's `--cgap:0`) and
//! its options fill their tile, the thumb riding 3 px inside the track on every side. The
//! labels are drawn where the selector has always drawn them (in the middle of each tile, the
//! size unchanged); only what is behind and around them changes.
//!
//! **Where the mockup is silent** a choice was made, and it is the same in light and dark:
//!
//! - **Hover and pressed** are the palette's `hover` and `press` fills over the option's own
//!   box (its corners are the shape's). The mockup's hover and press are the washes of its
//!   press-feedback setting, which [`crate::press_feedback`] owns; here, drawn without it, a
//!   hovered or held option takes the palette's own two fills, as the standard selector draws.
//!   A picked option takes no hover or press fill in any shape, as the standard selector draws
//!   (the mockup washes a picked chip on hover, and its Segmented option with the text colour;
//!   here the picked chip keeps its fill).
//! - **Focus** is the toolkit's ring ([`crate::focus::draw_ring`]'s 2 px of the accent, drawn
//!   just outside the option's own box by [`paint_chip_box`]) around the option the keyboard is
//!   on — [`ChipState::focused`], one option at a time, as the underline look draws it. The
//!   accent reads against the ground at more than 3:1 in both stock palettes, and the ring
//!   stays on the ground between the options, never over a picked chip's accent fill, so a
//!   focused picked option still shows where it is.
//! - **Disabled** drops the hover, the press and the ring; the labels and counts fade to the
//!   least-faded ink that still reads at 4.5:1 (the count ink's measure, which
//!   [`crate::segments`] uses for its counts), and a Rectangles or Pills picked box quietens
//!   from the accent to the field and the accent mixed 40%, as [`crate::control_shape`] quiets
//!   its on tick box. A Soft pills and a Segmented picked option keep their fills (they are
//!   already quiet) with the quiet ink.
//! - **The soft picked ink** is the mockup's `--acct`: the palette's accent as a text colour.
//!   Where it does not read at 4.5:1 on the picked fill (the light palette's deep blue on the
//!   24% wash over the pane reads 4.0:1), it moves toward black or white, whichever reads
//!   better, by just enough. The ground the inks are computed on is the palette's pane, the
//!   surface the toolkit's pages are made of; the shapes' fills are translucent, so an
//!   application that lays the group on something far from the pane asks [`ChipShape::style`]
//!   with its own ground and draws the boxes itself.
//! - **Weight 600** on a picked Rectangles or Pills label (the mockup sets it for those two
//!   only) is the toolkit's semibold UI face ([`crate::gfx::Face::Semibold`]), the face the
//!   standard selector's chosen option already uses; it is not drawn twice to fake it.
//!
//! **Under a high-contrast palette** every shape draws the standard look
//! ([`crate::control_shape::effective`]): a translucent wash does not give the edge that
//! setting asks for. An application whose own notion of high contrast is more than the
//! palette's gets the same by drawing [`ChipShape::Standard`].
//!
//! **Motion.** The still drawings do not animate. In
//! [`crate::segments::draw_selector_animated_shaped`] the Segmented thumb slides to the option
//! that was picked, on the toolkit's [`crate::anim::fluent::MOVE`], the same motion the
//! standard accent fill slides by (the mockup moves the thumb with its motion setting and
//! transitions a chip's colour and border, not its fill, so the other shapes change at once);
//! the hover fills fade as the standard drawing's do. At rest, and under reduced motion, the
//! animated drawing is the still one, pixel for pixel.
//!
//! This module also gives the numbers ([`ChipShape::style`], [`ChipShape::track`]) and the
//! painters ([`paint_chip_box`], [`paint_chip_track`]), and [`thumb_rect`], for a chip group of
//! the application's own: draw the track, the thumb if [`thumb_rect`] names one, then every
//! option's box by [`paint_chip_box`], then the labels on the tiles (a count after its label as
//! [`crate::segments`] does).
//!
//! Deliberately not here: the labels and counts (the selector draws those as it always did, in
//! the shape's ink); the selection, the pointer and the keys (the caller's, as the selector's
//! docs say); press-feedback washes ([`crate::press_feedback`] draws those, on the standard
//! look); and a look for the two-or-three-option switch ([`crate::segments::draw_segments`]),
//! which shares the selector's drawing but keeps its own for now.

use crate::control_shape::{Edge, Paint, RADIUS, W, sane, stroke_along, wash};
use crate::cover::contrast;
use crate::gfx::{Painter, Rect, Rgb, Shade, mix};
use crate::press_feedback::READABLE;
use crate::theme::Palette;

/// The shape of a single-choice group of chips. [`ChipShape::Standard`] (the default) is what
/// the selector drew before this existed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ChipShape {
    /// The selector's own drawing: what it has always drawn. A shaped selector with this is the
    /// plain one, pixel for pixel.
    #[default]
    Standard,
    /// Fully round chips on a faint fill (wash 6%) with a 1 px wash 10% edge; picked, the
    /// accent, the on-accent ink and the semibold face.
    Pills,
    /// Fully round chips with no fill and a 1 px wash 16% edge; picked, the accent at 24%, its
    /// edge at 62%, and the accent as the ink.
    SoftPills,
    /// One track (wash 10%, corners 7 px, 3 px of padding) behind options that draw nothing
    /// themselves; picked, the text colour on a thumb of the popup colour that slides.
    Segmented,
    /// Corners of 4 px, a wash 10% fill and a 1 px wash 10% edge; picked, the accent, the
    /// on-accent ink and the semibold face.
    Rectangles,
}

/// What the pointer, the keyboard and the value are doing with **one option** of the group just
/// now, for the shape. The group's own view of these is indices
/// ([`crate::segments::draw_selector_shaped`] takes `Option<usize>`); this is the option's own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChipState {
    /// The pointer is over the option. Ignored when disabled.
    pub hovered: bool,
    /// A press is held on the option (counted only while it is hovered, as
    /// [`crate::press_feedback`] counts a press). Ignored when disabled.
    pub pressed: bool,
    /// The keyboard is on the option: it wears the focus ring. Ignored when disabled.
    pub focused: bool,
    /// The group cannot be used.
    pub disabled: bool,
}

/// The drawing of one chip's box. The ring lies just outside the box all round (a focus ring);
/// the fill and the edge lie inside it. The `ink` and `ground` are the label's: the ink the
/// shape wants on this option, and the colour it will sit on once the box, and a hover or press
/// wash over it, are drawn (a count fades toward it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChipStyle {
    /// The corner radius.
    pub radius: f32,
    /// The fill, under the edge, if the shape gives one.
    pub fill: Option<Paint>,
    /// The line just inside the box, if the shape gives one.
    pub edge: Option<Edge>,
    /// The line outside the box (a focus ring), when the option has the keyboard.
    pub ring: Option<Edge>,
    /// The ink of the option's label.
    pub ink: Rgb,
    /// The colour the label sits on once the box and any hover or press wash are drawn.
    pub ground: Rgb,
    /// Whether the label is set in the semibold face (a picked Rectangles or Pills chip).
    pub semibold: bool,
}

/// The drawing of the one track a [`ChipShape::Segmented`] group sits in, behind all of its
/// options.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackStyle {
    /// The corner radius.
    pub radius: f32,
    /// The fill.
    pub fill: Paint,
}

/// The mockup's `--sh`, the thumb shadow's black at its alpha: dark, then light.
const SHADOW_A: [f32; 2] = [0x73 as f32 / 255.0, 0x29 as f32 / 255.0];

/// The mockup's `--hi`, the thumb's top highlight (white) at its alpha: dark, then light.
const HIGHLIGHT_A: [f32; 2] = [0x14 as f32 / 255.0, 0xb3 as f32 / 255.0];

/// How far an option sits inside its own tile on each side, so two neighbouring chips read with
/// the mockup's 6 px of gap (`--cgap`) between them.
pub const SIDE_PAD: f32 = 3.0;

/// How far the Segmented track's options sit inside it, on every side (the mockup's `--tpad`),
/// and how far the thumb rides inside the track.
pub const TRACK_PAD: f32 = 3.0;

/// A contrast aimed at a little over [`READABLE`], so that a pixel that is a level off where
/// the painter rounds still reads at 4.5:1.
const SAFE: f32 = READABLE + 0.05;

impl ChipShape {
    /// Every shape, [`Standard`](ChipShape::Standard) first, in the order a page lists them.
    pub const ALL: [ChipShape; 5] = [
        ChipShape::Standard,
        ChipShape::Pills,
        ChipShape::SoftPills,
        ChipShape::Segmented,
        ChipShape::Rectangles,
    ];

    /// The word saved for it: "standard", "pills", "soft", "segmented", "rectangles".
    pub fn name(self) -> &'static str {
        match self {
            ChipShape::Standard => "standard",
            ChipShape::Pills => "pills",
            ChipShape::SoftPills => "soft",
            ChipShape::Segmented => "segmented",
            ChipShape::Rectangles => "rectangles",
        }
    }

    /// What a preferences page calls it.
    pub fn label(self) -> &'static str {
        match self {
            ChipShape::Standard => "Standard",
            ChipShape::Pills => "Pills",
            ChipShape::SoftPills => "Soft pills",
            ChipShape::Segmented => "Segmented",
            ChipShape::Rectangles => "Rectangles",
        }
    }

    /// The shape `name` names, in any case and with white space round it; `None` for other text.
    pub fn from_name(name: &str) -> Option<ChipShape> {
        let name = name.trim();
        ChipShape::ALL
            .into_iter()
            .find(|s| s.name().eq_ignore_ascii_case(name))
    }

    /// Whether this is [`ChipShape::Standard`], the selector's own drawing.
    pub fn is_standard(self) -> bool {
        self == ChipShape::Standard
    }

    /// The drawing of one option's box for `picked`, in `state`, on the surface `ground` (the
    /// colour behind the group: the pane, a card, whatever the application has there), or
    /// `None` for [`Standard`](ChipShape::Standard) (the selector draws its own). The label's
    /// ink moves as the module doc tells until it reads at 4.5:1 on the colour it will sit on.
    pub fn style(
        self,
        pal: &Palette,
        picked: bool,
        state: ChipState,
        ground: Rgb,
    ) -> Option<ChipStyle> {
        if self.is_standard() {
            return None;
        }
        let live = !state.disabled;
        // A picked chip takes no hover or press wash, as the standard selector draws.
        let hot = state.hovered && live && !picked;
        let held = hot && state.pressed;
        let used = state.focused && live;
        let (w06, w10, w16) = (wash(pal, W::W06), wash(pal, W::W10), wash(pal, W::W16));
        let pill = 999.0;
        let quiet_accent = Paint {
            color: mix(pal.field, pal.accent, 0.4),
            alpha: 1.0,
        };
        let (radius, fill, edge) = match self {
            ChipShape::Standard => return None,
            ChipShape::Rectangles => (
                RADIUS,
                Some(if picked && live {
                    Paint {
                        color: pal.accent,
                        alpha: 1.0,
                    }
                } else if picked {
                    quiet_accent
                } else {
                    w10
                }),
                (!picked).then_some(Edge {
                    color: w10.color,
                    alpha: w10.alpha,
                    width: 1.0,
                }),
            ),
            ChipShape::Pills => (
                pill,
                Some(if picked && live {
                    Paint {
                        color: pal.accent,
                        alpha: 1.0,
                    }
                } else if picked {
                    quiet_accent
                } else {
                    w06
                }),
                (!picked).then_some(Edge {
                    color: w10.color,
                    alpha: w10.alpha,
                    width: 1.0,
                }),
            ),
            ChipShape::SoftPills => (
                pill,
                picked.then_some(Paint {
                    color: pal.accent,
                    alpha: 0.24,
                }),
                Some(Edge {
                    color: if picked { pal.accent } else { w16.color },
                    alpha: if picked { 0.62 } else { w16.alpha },
                    width: 1.0,
                }),
            ),
            // The options of a track draw nothing themselves; the ink sits on the thumb.
            ChipShape::Segmented => (RADIUS, None, None),
        };
        // The colour the label sits on: the ground under the group, the box's fill over it,
        // a hover or press wash over that; a Segmented option sits on the track's wash, and a
        // picked one on the thumb.
        let mut at = ground;
        if self == ChipShape::Segmented {
            if picked {
                at = pal.popup;
            } else {
                at = mix(at, w10.color, w10.alpha);
            }
        }
        if let Some(f) = fill {
            at = mix(at, f.color, f.alpha);
        }
        if held {
            at = pal.press;
        } else if hot {
            at = pal.hover;
        }
        let ink = if !live {
            crate::segments::count_ink(pal.text, at)
        } else if picked {
            match self {
                ChipShape::Rectangles | ChipShape::Pills => pal.on_accent,
                ChipShape::SoftPills => readable(pal.accent, at),
                _ => pal.text,
            }
        } else {
            pal.text
        };
        Some(ChipStyle {
            radius,
            fill,
            edge,
            ring: used.then_some(Edge {
                color: pal.accent,
                alpha: 1.0,
                width: crate::focus::RING,
            }),
            ink,
            ground: at,
            semibold: picked && live && matches!(self, ChipShape::Rectangles | ChipShape::Pills),
        })
    }

    /// The drawing of the one track a [`ChipShape::Segmented`] group sits in, or `None` for
    /// every other shape (their options sit straight on the application's surface).
    pub fn track(self, pal: &Palette) -> Option<TrackStyle> {
        match self {
            ChipShape::Segmented => {
                let fill = wash(pal, W::W10);
                Some(TrackStyle {
                    radius: RADIUS + TRACK_PAD,
                    fill,
                })
            }
            _ => None,
        }
    }
}

/// The rectangle of one option's chip inside the group `r`: [`SIDE_PAD`] inside the option's
/// tile on the left and right (the gap between the chips), the tile's full height — the mockup's
/// chip is as tall as its row. For [`ChipShape::Segmented`] this is also where the option's
/// hover fill goes; the thumb sits inside it by [`TRACK_PAD`] on the top and bottom:
/// [`thumb_rect`].
pub fn chip_rect(r: Rect, tile: Rect) -> Rect {
    Rect::new(
        tile.x + SIDE_PAD,
        r.y,
        (tile.w - 2.0 * SIDE_PAD).max(0.0),
        r.h,
    )
}

/// The rectangle of the [`ChipShape::Segmented`] thumb under the option whose tile is `tile`, in
/// the group `r`: the tile's full width, [`TRACK_PAD`] inside the group on the top and bottom.
pub fn thumb_rect(r: Rect, tile: Rect) -> Rect {
    Rect::new(
        tile.x,
        r.y + TRACK_PAD,
        tile.w,
        (r.h - 2.0 * TRACK_PAD).max(0.0),
    )
}

/// Paints one chip's box in `r` as `style` says: the ring outside, then the fill and the edge
/// inside. Nothing is drawn inside `r` that the label is not to cover, so draw the label after.
/// A rectangle that is not finite or has no area draws nothing.
pub fn paint_chip_box(p: &mut Painter, r: Rect, style: &ChipStyle) {
    if !sane(r) {
        return;
    }
    if let Some(ring) = style.ring {
        stroke_along(p, r, style.radius, ring, true);
    }
    if let Some(f) = style.fill
        && f.alpha > 0.0
    {
        p.rbox_a(r, style.radius, f.color, f.alpha);
    }
    if let Some(e) = style.edge {
        stroke_along(p, r, style.radius, e, false);
    }
}

/// Paints the track of a [`ChipShape::Segmented`] group in `r`. A rectangle that is not finite
/// or has no area draws nothing.
pub fn paint_chip_track(p: &mut Painter, r: Rect, track: &TrackStyle) {
    if !sane(r) {
        return;
    }
    p.rbox_a(r, track.radius, track.fill.color, track.fill.alpha);
}

/// Paints the [`ChipShape::Segmented`] thumb of the palette in `r` ([`thumb_rect`]), shown by
/// `there` (0 to 1: at rest 1, fading out where a choice was taken away): the mockup's shadow
/// `0 1px 3px` of `--sh`, the popup fill, and the 1 px top highlight of `--hi`. The shadow is
/// clipped to `clip`, so nothing lands outside the group.
pub(crate) fn paint_thumb(p: &mut Painter, r: Rect, pal: &Palette, there: f32, clip: Rect) {
    if !sane(r) {
        return;
    }
    let c = p.clip(clip);
    p.soft_shadow(
        r,
        RADIUS,
        &[Shade::new(0.0, 1.0, 3.0, SHADOW_A[usize::from(!pal.dark)])],
        there,
    );
    p.rbox_a(r, RADIUS, pal.popup, there);
    p.rbox_a(
        Rect::new(r.x, r.y, r.w, 1.0),
        0.5,
        [255, 255, 255],
        HIGHLIGHT_A[usize::from(!pal.dark)] * there,
    );
    p.restore(c);
}

/// `ink` moved by the least toward black or white, whichever reads better, that reads at
/// [`READABLE`] on `ground`; `ink` when it reads there already. The mockup's `--acct` is the
/// accent as a text colour; where the palette's accent does not read as one on a picked Soft
/// pill's fill, this is how it is moved.
fn readable(ink: Rgb, ground: Rgb) -> Rgb {
    if contrast(ink, ground) >= SAFE {
        return ink;
    }
    let toward = if contrast([0, 0, 0], ground) >= contrast([255, 255, 255], ground) {
        [0, 0, 0]
    } else {
        [255, 255, 255]
    };
    // Contrast rises as the ink moves toward black or white, so the least such move is the
    // smallest share that reads: found by halving.
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if contrast(mix(ink, toward, mid), ground) >= SAFE {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    mix(ink, toward, hi)
}

/// The shape a shaped bar draws: `shape`, or the standard one under high contrast (`flag` is
/// the caller's own word for it; the toolkit's two high-contrast palettes are recognised by
/// themselves, as [`crate::control_shape::effective`] does for the controls).
pub(crate) fn effective(shape: ChipShape, pal: &Palette, flag: bool) -> ChipShape {
    if crate::controls::button::high_contrast(pal, flag) {
        ChipShape::Standard
    } else {
        shape
    }
}

#[cfg(test)]
#[path = "chip_shape_tests.rs"]
mod tests;
