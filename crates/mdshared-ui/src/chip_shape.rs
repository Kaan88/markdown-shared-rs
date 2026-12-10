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
//! and black over a light one, at the alpha the mockup's `--w06`, `--w10` and `--w16` give it;
//! the percentages are their names, not their values, which are the mockup's own bytes: dark
//! `0x0f`, `0x1a`, `0x29` of 255 (5.9%, 10.2%, 16.1%), light `0x0d`, `0x14`, `0x24` (5.1%, 7.8%,
//! 14.1%).
//!
//! | Shape | Option at rest | Option picked |
//! |---|---|---|
//! | Rectangles | fill wash 10%, edge 1 px wash 10%, corners 4 px | the accent filling the box, no edge, the on-accent ink, the semibold face |
//! | Pills | as Rectangles, but fill wash 6% and fully round corners | as Rectangles' picked |
//! | Soft pills | no fill, edge 1 px wash 16%, fully round corners | the accent at 24% over the ground, edge 1 px of the accent at 62%, the ink the accent (moved until it reads), the regular face |
//! | Segmented | one track behind them all: fill wash 10%, corners 7 px, 3 px of padding; the options themselves draw nothing | the ink the text colour, on a thumb that slides under the picked option: the popup colour, corners 4 px, a shadow `0 1px 3px` of the mockup's `--sh` and a 1 px inset top highlight of its `--hi`, which follows the thumb's rounded corners |
//!
//! **Only the washes, corners, paddings and the thumb are the mockup's.** The layout and the
//! widths are the selector's own ([`crate::segments::selector_rects`]: each option as wide as its
//! label in the semibold face plus 14 px a side), not the mockup's CSS boxes (a 28 px chip with
//! 12 px of padding and a 1 px border); the shapes are drawn inside the tiles the selector has
//! always given its options, so the hit rectangles do not move. The colours are the toolkit
//! palette's ([`Palette`]: its pane, popup, accent, on-accent ink, text and field), not the mockup's Ink
//! surfaces (`--base`, `--card`, `--row`, `--acc`, `--acct`).
//!
//! Each option's box ([`ChipShape::option_box`]) sits 3 px inside its own tile on the left and
//! right ([`chip_rect`]), so the group reads with the mockup's 6 px of gap between the chips;
//! Segmented has no gap (the mockup's `--cgap:0`): its options fill their tile, cut to the
//! inside of the track, 3 px in from it on every side ([`thumb_rect`]; the mockup's `--tpad`), so
//! the first and last options keep the padding at the track's ends, and so does an option whose
//! tile ends within 3 px of the end. The labels are centred in the box, at the selector's size,
//! laid out in and clipped to the style's [`ChipStyle::text_area`]: inside the box's edge and
//! clear of a pill's round ends, so no glyph lands on the edge.
//!
//! **Where the mockup is silent** a choice was made, and it is the same in light and dark:
//!
//! - **Hover and pressed** are washes, as the mockup's overlays are: wash 6% over the option's
//!   box when hovered and wash 10% more when held (its corners are the shape's), fading in and
//!   out in the animated drawing; over Segmented's track they lie under the thumb, so a hover
//!   never covers the thumb as it slides. The mockup's own washes are those of its
//!   press-feedback setting, which [`crate::press_feedback`] owns; these are the shapes' own
//!   steps. The palette's `hover` and `press` fills, which the standard selector uses, are not:
//!   they are the colour of a wash 10% box itself in both stock palettes (`#3A3A3A` on
//!   `#3C3C3C` dark, `#E2E2E2` on `#E0E0E0` light) and would not show on a Rectangles chip or a
//!   Segmented track. A picked option takes no hover or press in any shape, as the standard
//!   selector draws (the mockup washes a picked chip on hover; here the picked chip keeps its
//!   fill).
//! - **Focus** is the toolkit's ring ([`crate::focus::draw_ring`]'s 2 px of the accent, 1 px
//!   outside the box with a gap between, so it reaches 3 px out) around the option the
//!   keyboard is on — [`ChipState::focused`], one option at a time, as the underline look draws
//!   it. The gap is painted in the ground's colour (the pane, or Segmented's track), so the
//!   ring never touches a picked chip's fill: the accent reads against that ground at more than
//!   3:1 in both stock palettes on both sides of the ring, and a focused picked chip is not read
//!   as a slightly larger chip. The ring is painted last ([`paint_chip_ring`]), over the
//!   neighbours and the thumb. It reaches 3 px above and below the bar for Pills, Soft pills and
//!   Rectangles (their boxes are as tall as the bar): see [`ChipShape::bounds`].
//! - **Disabled** drops the hover, the press and the ring; the labels and counts fade to the
//!   least-faded ink that still reads at 4.5:1 (the count ink's measure, which
//!   [`crate::segments`] uses for its counts), and a Rectangles or Pills picked box quietens
//!   from the accent to the field and the accent mixed 40%, as [`crate::control_shape`] quiets
//!   its on tick box. A Soft pills and a Segmented picked option keep their fills (they are
//!   already quiet) with the quiet ink.
//! - **The soft picked ink** is the mockup's `--acct` in role: the palette's accent as a text
//!   colour. Where it does not read at 4.5:1 on the picked fill it moves toward black or white,
//!   whichever reads better, by just enough. (The mockup's own light `--acct` reads 6.83:1 on
//!   its soft chip; it is the toolkit's light accent, `#005FB8`, that reads 4.0:1 on the 24%
//!   wash over the pane, and so moves.)
//! - **Contrast is measured on what is painted.** The ground a label is read on is computed the
//!   way the painter blends a translucent fill (its alpha in 256ths, truncated), not with a
//!   rounded mix, so a 4.5:1 ink is 4.5:1 on the pixel. A Segmented option's label can sit on
//!   the track, on the thumb (which slides under it, or fades in and out), or on the track
//!   beside the thumb where its shadow falls (at most half the shadow's alpha there); its ink
//!   and its count's ink read at 4.5:1 on all three, whichever option is picked. The thumb is
//!   always as tall as the track's inside, also while a resized bar's thumb slides to its new
//!   place, so no label sits under its bottom edge, where the shadow is darker. The ground the
//!   inks are computed on is the palette's pane, the surface the toolkit's pages are made of;
//!   the shapes' fills are translucent, so an application that lays the group on something
//!   else asks [`ChipShape::style`] with its own ground and draws the group itself (below).
//!   The text colour then moves toward black or white until it reads there; a Segmented
//!   label also sits on the thumb, the palette's popup colour, so it needs a ground near the
//!   palette's own surfaces (on one far from them, black or white, whichever reads better on
//!   the worse of the two).
//! - **Weight 600** on a picked Rectangles or Pills label (the mockup sets it for those two
//!   only) is the toolkit's semibold UI face ([`crate::gfx::Face::Semibold`]), the face the
//!   standard selector's chosen option already uses; it is not drawn twice to fake it.
//!
//! **Under high contrast** every shape draws the standard look
//! ([`crate::control_shape::effective`]): a translucent wash does not give the edge that
//! setting asks for. The toolkit's two high-contrast palettes are recognised by themselves; a
//! palette made from the system's colours ([`crate::tokens::Tokens::from_system_colors`]) is
//! not, so the application says so with
//! [`SelectorLook::high_contrast`](crate::segments::SelectorLook), as a text box's
//! [`Look`](crate::controls::field::Look) does.
//!
//! **Motion.** The still drawings do not animate. In
//! [`crate::segments::draw_selector_animated_shaped`] the Segmented thumb slides to the option
//! that was picked, on the toolkit's [`crate::anim::fluent::MOVE`], the same motion the
//! standard accent fill slides by, and fades in or out where a choice is made from none or
//! taken away (the mockup moves the thumb with its motion setting and transitions a chip's
//! colour and border, not its fill, so the other shapes' picked fills change at once). Every
//! shape's hover and press fade in and out on [`crate::anim::fluent::FADE`], as the standard
//! drawing's hover does. At rest, and under reduced motion, the animated drawing is the still
//! one, pixel for pixel.
//!
//! **A group of the application's own** is drawn from the public parts alone, as
//! [`crate::segments::draw_selector_shaped`] draws it (a test holds the two equal): the tiles
//! from [`crate::segments::selector_rects`]; the track ([`ChipShape::track`],
//! [`paint_chip_track`]); every option's box ([`ChipShape::option_box`], [`ChipShape::style`],
//! [`paint_chip_box`], which paints the fill, the edge and the hover or press the state asks
//! for); the thumb under the picked option ([`ChipShape::thumb`], [`thumb_rect`],
//! [`paint_chip_thumb`]); every label, centred at 13 px in the style's
//! [`ChipStyle::text_area`] of its box and clipped to that, in the style's ink and face (a
//! count after it in the style's `count`); and last the focused
//! option's ring ([`paint_chip_ring`]), so that nothing drawn after it covers it.
//!
//! Deliberately not here: the selection, the pointer and the keys (the caller's, as the
//! selector's docs say); press-feedback washes ([`crate::press_feedback`] draws those, on the
//! standard look); and a look for the two-or-three-option switch
//! ([`crate::segments::draw_segments`]), which shares the selector's drawing but keeps its own
//! for now.

use crate::control_shape::{Edge, Paint, RADIUS, W, sane, stroke_along, wash};
use crate::cover::contrast;
use crate::gfx::{Painter, Path, Rect, Rgb, Shade, mix};
use crate::press_feedback::READABLE;
use crate::theme::Palette;

/// The shape of a single-choice group of chips. [`ChipShape::Standard`] (the default) is what
/// the selector drew before this existed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ChipShape {
    /// The selector's own drawing. A shaped selector with this draws the same pixels as the
    /// plain selector inside the bar and clips the drawing to the bar.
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

/// The drawing of one chip's box in its state, for [`paint_chip_box`] (the fill, the edge, the
/// hover and the press, inside the box) and [`paint_chip_ring`] (the gap and the ring, outside
/// it), and the inks of the label and its count.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChipStyle {
    /// The corner radius.
    pub radius: f32,
    /// The fill, under the edge, if the shape gives one.
    pub fill: Option<Paint>,
    /// The line just inside the box, if the shape gives one.
    pub edge: Option<Edge>,
    /// The hover wash over the box, when the option is hovered (its alpha follows a
    /// hover fade in the animated selector).
    pub hover: Option<Paint>,
    /// The press wash over the hover, when a press is held on the option.
    pub press: Option<Paint>,
    /// The ground-coloured line just outside the box that keeps the ring off it, when the
    /// option has the keyboard.
    pub gap: Option<Edge>,
    /// The focus ring, outside the gap, when the option has the keyboard.
    pub ring: Option<Edge>,
    /// The ink of the option's label.
    pub ink: Rgb,
    /// The ink of a count after the label: the label's, faded as the selector fades its counts,
    /// still reading at 4.5:1.
    pub count: Rgb,
    /// The colour the label sits on once the box, and any hover or press over it, are painted;
    /// for [`ChipShape::Segmented`], of the track, the thumb and the shadowed track beside it,
    /// the one the ink reads worst on.
    pub ground: Rgb,
    /// Whether the label is set in the semibold face (a picked Rectangles or Pills chip).
    pub semibold: bool,
}

impl ChipStyle {
    /// The part of the option's box `r` its label (and count) are laid out in and clipped to:
    /// inside the box's edge, and clear of a pill's round ends at the height of the text, so
    /// that no glyph lands on the edge (a picked Soft pill's is the accent at 62%, on which its
    /// ink reads at 2:1) or on the half-covered pixels where the box meets the surface. Where
    /// the shape has neither (a Segmented option, a picked Rectangles chip) it is `r`. The
    /// centre is the box's, so a label that fits is drawn where it would be in the box. A
    /// rectangle that is not finite or has no area answers itself; a box too narrow for any
    /// room answers one of no width at its centre.
    pub fn text_area(&self, r: Rect) -> Rect {
        if !sane(r) {
            return r;
        }
        let edge = self
            .edge
            .map_or(0.0, |e| if e.width > 0.0 { e.width } else { 0.0 })
            .min(r.w / 2.0)
            .min(r.h / 2.0);
        let rad = if self.radius > 0.0 {
            self.radius.min(r.w / 2.0).min(r.h / 2.0)
        } else {
            0.0
        };
        // Where the text's rows run into a rounded end: how far into the corner they reach
        // past its straight part, on the circle inside the edge.
        let inner = (rad - edge).max(0.0);
        let dy = (TEXT_HALF - (r.h / 2.0 - rad)).clamp(0.0, inner);
        let curve = if dy > 0.0 {
            rad - (inner * inner - dy * dy).max(0.0).sqrt()
        } else {
            edge
        };
        let side = curve.max(edge);
        // Half a pixel more past a boundary for its antialiasing: the clip rounds to the
        // nearest device pixel, which may take in the one the boundary half covers.
        let side = if side > 0.0 { side + 0.5 } else { 0.0 };
        let top = if edge > 0.0 { edge + 0.5 } else { 0.0 };
        let (x, w) = if r.w > 2.0 * side {
            (r.x + side, r.w - 2.0 * side)
        } else {
            (r.cx(), 0.0)
        };
        let (y, h) = if r.h > 2.0 * top {
            (r.y + top, r.h - 2.0 * top)
        } else {
            (r.cy(), 0.0)
        };
        Rect::new(x, y, w, h)
    }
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

/// The drawing of the thumb a [`ChipShape::Segmented`] group's picked option rides on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThumbStyle {
    /// The corner radius.
    pub radius: f32,
    /// The fill (the palette's popup colour).
    pub fill: Rgb,
    /// The shadow it casts (the mockup's `0 1px 3px` of `--sh`).
    pub shadow: Shade,
    /// The inset highlight along its top, 1 px, following the rounded corners (the mockup's
    /// `inset 0 1px 0` of `--hi`).
    pub highlight: Paint,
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

/// The width of the ground-coloured gap between a box and its focus ring.
const GAP: f32 = 1.0;

/// How far past an option's box the focus ring reaches: the gap and the ring.
const REACH: f32 = GAP + crate::focus::RING;

/// How far past what a shaped bar draws [`ChipShape::bounds`] reaches on every side: the
/// antialiased edge of a ring or a track end can fall between two device pixels, and
/// [`Painter::clip`] rounds each side of a rectangle to the nearest one, so a rectangle that
/// stopped at the edge could lose the pixel the edge half covers. One logical px is at least
/// half a device pixel at every scale from 0.5 up.
const EDGE_ROOM: f32 = 1.0;

/// Half the height of the rows a label's ink can take, centred on the box (13 px text with its
/// accents and descenders, in the interface faces the toolkit uses), for
/// [`ChipStyle::text_area`]: within it a label keeps clear of a pill's round ends.
const TEXT_HALF: f32 = 9.0;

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

    /// Everything a selector bar drawn in `bar` with this shape can touch: for Pills, Soft
    /// pills and Rectangles the bar and 3 px above and below it (a focused option's gap and
    /// ring; their boxes are as tall as the bar, and 3 px inside their tiles at the sides, so
    /// the ring stays inside the bar there); for Segmented the bar itself (every option's box
    /// keeps the track's 3 px at its ends, so a ring reaches them and no further, and the
    /// thumb's shadow is clipped to the bar). Both then reach 1 px further on every side for
    /// antialiasing. At a scale of 0.5 or higher, that allowance is at least half a device
    /// pixel, so the rectangle can be given directly to [`Painter::clip`], which rounds each
    /// side to the nearest device pixel, and to a redraw request. At smaller scales, round
    /// the rectangle outward to device pixels before clipping.
    /// [`Standard`](ChipShape::Standard) answers `bar` itself:
    /// [`crate::segments::draw_selector_shaped`] keeps the standard drawing inside it (the
    /// painter rounds the bar's frame as it rounds the clip). A bar under high contrast, which
    /// draws the standard look, is answered for its shape (larger than needed, never smaller).
    /// A rectangle that is not finite or has no area answers itself.
    ///
    /// An application that redraws only part of its window gives this rectangle, not `bar`, to
    /// its redraw request when a shaped bar changes (the focus moves, a choice is made, a frame
    /// of the thumb's slide), or a ring is cut off and stale pixels are left behind it.
    pub fn bounds(self, bar: Rect) -> Rect {
        if !sane(bar) || self.is_standard() {
            return bar;
        }
        let reach = match self {
            ChipShape::Pills | ChipShape::SoftPills | ChipShape::Rectangles => REACH,
            _ => 0.0,
        };
        let (x, y) = (EDGE_ROOM, reach + EDGE_ROOM);
        Rect::new(bar.x - x, bar.y - y, bar.w + 2.0 * x, bar.h + 2.0 * y)
    }

    /// The box of the option whose tile is `tile` in the bar `bar`: [`thumb_rect`] for
    /// [`Segmented`](ChipShape::Segmented) (the options fill the track, inside its padding),
    /// [`chip_rect`] for every other shape. The label is centred in it, in the part of it
    /// [`ChipStyle::text_area`] gives, and clipped to that.
    pub fn option_box(self, bar: Rect, tile: Rect) -> Rect {
        if self == ChipShape::Segmented {
            thumb_rect(bar, tile)
        } else {
            chip_rect(bar, tile)
        }
    }

    /// The drawing of one option's box for `picked`, in `state`, on the surface `ground` (the
    /// colour behind the group: the pane, a card, whatever the application has there), or
    /// `None` for [`Standard`](ChipShape::Standard) (the selector draws its own). The label's
    /// ink moves as the module doc tells until it reads at 4.5:1 on the colour it will sit on,
    /// whatever `ground` is: the text colour moves toward black or white by the least that
    /// reads there, as the soft picked ink does. A [`Segmented`](ChipShape::Segmented) label
    /// also sits on the thumb, the palette's popup colour, and so needs a `ground` near the
    /// palette's own surfaces: on one far from them (the palette's own text colour, say) no
    /// ink reads on both, and the ink is black or white, whichever reads better on the worse
    /// of the two.
    pub fn style(
        self,
        pal: &Palette,
        picked: bool,
        state: ChipState,
        ground: Rgb,
    ) -> Option<ChipStyle> {
        let on = |b: bool| if b { 1.0 } else { 0.0 };
        self.style_at(
            pal,
            picked,
            state,
            ground,
            on(state.hovered),
            on(state.hovered && state.pressed),
        )
    }

    /// [`style`](Self::style) with the hover and the press as amounts from 0 to 1 (the fades of
    /// the animated selector); `state.hovered` and `state.pressed` are not read.
    pub(crate) fn style_at(
        self,
        pal: &Palette,
        picked: bool,
        state: ChipState,
        ground: Rgb,
        hover: f32,
        press: f32,
    ) -> Option<ChipStyle> {
        if self.is_standard() {
            return None;
        }
        let live = !state.disabled;
        // A picked chip takes no hover or press, as the standard selector draws.
        let amount = |v: f32| {
            if live && !picked && v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        let (hover, press) = (amount(hover), amount(press));
        let used = state.focused && live;
        let (w06, w10, w16) = (wash(pal, W::W06), wash(pal, W::W10), wash(pal, W::W16));
        let pill = 999.0;
        let accent = Paint {
            color: pal.accent,
            alpha: 1.0,
        };
        let quiet_accent = Paint {
            color: mix(pal.field, pal.accent, 0.4),
            alpha: 1.0,
        };
        let line = |p: Paint| Edge {
            color: p.color,
            alpha: p.alpha,
            width: 1.0,
        };
        let filled = |rest: Paint| {
            Some(if picked && live {
                accent
            } else if picked {
                quiet_accent
            } else {
                rest
            })
        };
        let (radius, fill, edge) = match self {
            ChipShape::Standard => return None,
            ChipShape::Rectangles => (RADIUS, filled(w10), (!picked).then_some(line(w10))),
            ChipShape::Pills => (pill, filled(w06), (!picked).then_some(line(w10))),
            ChipShape::SoftPills => (
                pill,
                picked.then_some(Paint {
                    color: pal.accent,
                    alpha: 0.24,
                }),
                Some(if picked {
                    Edge {
                        color: pal.accent,
                        alpha: 0.62,
                        width: 1.0,
                    }
                } else {
                    line(w16)
                }),
            ),
            // The options of a track draw nothing themselves; the ink sits on the thumb.
            ChipShape::Segmented => (RADIUS, None, None),
        };
        let segmented = self == ChipShape::Segmented;
        // The hover and press are washes over the box (or, Segmented, over the track and
        // under the thumb), as the mockup's overlays are: the palette's own hover and press
        // fills are the colour of a wash 10% box and would not show on one.
        let hover_paint = Paint {
            alpha: w06.alpha * hover,
            ..w06
        };
        let press_paint = Paint {
            alpha: w10.alpha * press,
            ..w10
        };
        // The colour under the label, as the painter blends it: the ground under the group,
        // the track or the box's fill over it, the hover and press over that.
        let mut at = ground;
        if segmented {
            at = painted(at, w10);
        }
        let track = at;
        if let Some(f) = fill {
            at = painted(at, f);
        }
        at = painted(painted(at, hover_paint), press_paint);
        // A Segmented label may sit on the track (washed as above), on the thumb, or on the
        // track beside the thumb, where its shadow falls: at most half its alpha there (the
        // shadow is a blur of the thumb's box, half dark at its edge). The thumb is always as
        // tall as the track's inside (see `inside_track`), so no label sits under its bottom
        // edge, where the shadow, moved 1 px down, is darker.
        let grounds: Vec<Rgb> = if segmented {
            let shade = Paint {
                color: [0, 0, 0],
                alpha: SHADOW_A[usize::from(!pal.dark)] / 2.0,
            };
            vec![at, pal.popup, painted(at, shade)]
        } else {
            vec![at]
        };
        // The text colour, moved where the ground the caller gave makes it unreadable.
        let text = readable_on(pal.text, &grounds);
        let ink = if !live {
            ink_on(text, &grounds)
        } else if picked {
            match self {
                ChipShape::Rectangles | ChipShape::Pills => pal.on_accent,
                ChipShape::SoftPills => readable_on(pal.accent, &[at]),
                _ => text,
            }
        } else {
            text
        };
        let worst = grounds
            .iter()
            .copied()
            .min_by(|a, b| contrast(ink, *a).total_cmp(&contrast(ink, *b)))
            .unwrap_or(at);
        let keep = |p: Paint| (p.alpha > 0.0).then_some(p);
        Some(ChipStyle {
            radius,
            fill,
            edge,
            hover: keep(hover_paint),
            press: keep(press_paint),
            gap: used.then_some(Edge {
                color: if segmented { track } else { ground },
                alpha: 1.0,
                width: GAP,
            }),
            ring: used.then_some(Edge {
                color: pal.accent,
                alpha: 1.0,
                width: crate::focus::RING,
            }),
            ink,
            count: ink_on(ink, &grounds),
            ground: worst,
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

    /// The drawing of the thumb a [`ChipShape::Segmented`] group's picked option rides on, or
    /// `None` for every other shape.
    pub fn thumb(self, pal: &Palette) -> Option<ThumbStyle> {
        let k = usize::from(!pal.dark);
        (self == ChipShape::Segmented).then_some(ThumbStyle {
            radius: RADIUS,
            fill: pal.popup,
            shadow: Shade::new(0.0, 1.0, 3.0, SHADOW_A[k]),
            highlight: Paint {
                color: [255, 255, 255],
                alpha: HIGHLIGHT_A[k],
            },
        })
    }
}

/// The rectangle of one option's chip inside the group `r`: [`SIDE_PAD`] inside the option's
/// tile on the left and right (the gap between the chips), the tile's full height — the mockup's
/// chip is as tall as its row. The box of every shape but [`ChipShape::Segmented`], whose box is
/// [`thumb_rect`] ([`ChipShape::option_box`] picks).
pub fn chip_rect(r: Rect, tile: Rect) -> Rect {
    Rect::new(
        tile.x + SIDE_PAD,
        r.y,
        (tile.w - 2.0 * SIDE_PAD).max(0.0),
        r.h,
    )
}

/// The rectangle of the [`ChipShape::Segmented`] option whose tile is `tile`, in the group `r`,
/// which is also where the thumb sits under it when it is picked: the tile's columns cut to the
/// inside of the track, [`TRACK_PAD`] in from the group on every side. So the first option keeps
/// the padding on its left and the last one on its right, two options between them meet at
/// their tiles' edge, and an option whose tile ends within 3 px of the group's end (because the
/// last tile is left less than that) keeps the padding there too, its focus ring inside the
/// group. A tile wholly in the padding gives a box of no width. A tile with a non-finite
/// left or right edge gives an empty box. The tiles keep their original hit rectangles.
pub fn thumb_rect(r: Rect, tile: Rect) -> Rect {
    inside_track(r, tile)
}

/// `at`'s columns cut to the inside of the track `r` ([`TRACK_PAD`] in from each end), with the
/// inside's rows: where the thumb is drawn, whatever its slide has made of `at`. A bar that is
/// resized while the thumb slides sees it slide along and across, but never stand taller or
/// shorter than the track's inside, so no label sits under the thumb's bottom edge.
pub(crate) fn inside_track(r: Rect, at: Rect) -> Rect {
    let right = at.right();
    if !at.x.is_finite() || !right.is_finite() {
        return Rect::default();
    }
    let x0 = at.x.max(r.x + TRACK_PAD);
    let x1 = right.min(r.right() - TRACK_PAD);
    Rect::new(
        x0,
        r.y + TRACK_PAD,
        (x1 - x0).max(0.0),
        (r.h - 2.0 * TRACK_PAD).max(0.0),
    )
}

/// Paints one chip's box in `r` as `style` says: the fill, the edge, then the hover and the
/// press over them, all inside `r`. Draw the label after it, and the ring
/// ([`paint_chip_ring`]) after every option of the group. A rectangle that is not finite or has
/// no area draws nothing.
pub fn paint_chip_box(p: &mut Painter, r: Rect, style: &ChipStyle) {
    if !sane(r) {
        return;
    }
    if let Some(f) = style.fill
        && f.alpha > 0.0
    {
        p.rbox_a(r, style.radius, f.color, f.alpha);
    }
    if let Some(e) = style.edge {
        stroke_along(p, r, style.radius, e, false);
    }
    for paint in [style.hover, style.press].into_iter().flatten() {
        if paint.alpha > 0.0 {
            p.rbox_a(r, style.radius, paint.color, paint.alpha);
        }
    }
}

/// Paints the focus ring of the chip whose box is `r`, if `style` has one: the ground-coloured
/// gap just outside the box, then the ring outside the gap, together [`ChipShape::bounds`]'s
/// 3 px. Paint it after every option of the group (boxes, thumb and labels), so that no
/// neighbour covers it. A rectangle that is not finite or has no area draws nothing.
pub fn paint_chip_ring(p: &mut Painter, r: Rect, style: &ChipStyle) {
    if !sane(r) {
        return;
    }
    let mut out = 0.0;
    if let Some(gap) = style.gap {
        stroke_along(p, r, style.radius, gap, true);
        out = gap.width.max(0.0);
    }
    if let Some(ring) = style.ring {
        stroke_along(p, r.inset(-out), style.radius + out, ring, true);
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

/// Paints the [`ChipShape::Segmented`] thumb `style` in `r` ([`thumb_rect`]), shown by `there`
/// (0 to 1: at rest 1, fading in or out where a choice is made from none or taken away): its
/// shadow, its fill and its inset top highlight, which follows the rounded corners. The thumb
/// is first moved to whole device pixels, as the painter places a box, and the highlight is
/// cut from that same outline, so it lights no pixel the fill leaves bare. Everything is
/// clipped to `clip` (the group), so the shadow lands nowhere outside it. Paint it after the
/// options' boxes (their hover and press lie under it) and before the labels. A rectangle that
/// is not finite or has no area draws nothing.
pub fn paint_chip_thumb(p: &mut Painter, r: Rect, style: &ThumbStyle, there: f32, clip: Rect) {
    if !sane(r) || !sane(clip) {
        return;
    }
    let r = snapped(p, r);
    if !sane(r) {
        return;
    }
    let there = if there.is_finite() {
        there.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if there <= 0.0 {
        return;
    }
    let c = p.clip(clip);
    p.soft_shadow(r, style.radius, &[style.shadow], there);
    p.rbox_a(r, style.radius, style.fill, there);
    let hi = style.highlight;
    if hi.alpha > 0.0 {
        // `inset 0 1px 0`: inside the thumb's outline and outside the same outline 1 px lower.
        // The outline counter-clockwise inside the clockwise one cuts that hole (non-zero),
        // and the top half keeps the band along the top (the lower outline also pokes out at
        // the bottom).
        let below = Rect::new(r.x, r.y + 1.0, r.w, r.h);
        let outline = round_path(Path::new(), r, style.radius, false);
        let band = round_path(outline, below, style.radius, true);
        let top = p.clip(Rect::new(r.x, r.y, r.w, r.h / 2.0));
        p.fill_path(&band, hi.color, hi.alpha * there);
        p.restore(top);
    }
    p.restore(c);
}

/// `r` in logical px moved to the device pixels the painter fills for it
/// ([`Painter::dev_rect`]: each side rounded to the nearest one, the painter's offset taken
/// back out), so that a path drawn from it lies exactly on a box filled in `r`.
fn snapped(p: &Painter, r: Rect) -> Rect {
    let (x0, y0, x1, y1) = p.dev_rect(r);
    let (ox, oy) = p.origin();
    let k = p.px();
    Rect::new(
        (x0 - ox) as f32 * k,
        (y0 - oy) as f32 * k,
        (x1 - x0) as f32 * k,
        (y1 - y0) as f32 * k,
    )
}

/// `path` with the outline of `r`, its corners rounded by `radius` (clamped to half the shorter
/// side), added clockwise, or counter-clockwise when `ccw`.
fn round_path(path: Path, r: Rect, radius: f32, ccw: bool) -> Path {
    const KAPPA: f32 = 0.552_284_8;
    let (x0, y0, x1, y1) = (r.x, r.y, r.right(), r.bottom());
    let rad = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    let k = rad * KAPPA;
    if !ccw {
        return path
            .move_to(x0 + rad, y0)
            .line_to(x1 - rad, y0)
            .curve_to((x1 - rad + k, y0), (x1, y0 + rad - k), x1, y0 + rad)
            .line_to(x1, y1 - rad)
            .curve_to((x1, y1 - rad + k), (x1 - rad + k, y1), x1 - rad, y1)
            .line_to(x0 + rad, y1)
            .curve_to((x0 + rad - k, y1), (x0, y1 - rad + k), x0, y1 - rad)
            .line_to(x0, y0 + rad)
            .curve_to((x0, y0 + rad - k), (x0 + rad - k, y0), x0 + rad, y0)
            .close();
    }
    path.move_to(x0 + rad, y0)
        .curve_to((x0 + rad - k, y0), (x0, y0 + rad - k), x0, y0 + rad)
        .line_to(x0, y1 - rad)
        .curve_to((x0, y1 - rad + k), (x0 + rad - k, y1), x0 + rad, y1)
        .line_to(x1 - rad, y1)
        .curve_to((x1 - rad + k, y1), (x1, y1 - rad + k), x1, y1 - rad)
        .line_to(x1, y0 + rad)
        .curve_to((x1, y0 + rad - k), (x1 - rad + k, y0), x1 - rad, y0)
        .close()
}

/// `paint` laid over `under` as the painter lays a fill inside a shape: the alpha in 256ths,
/// truncated, and each channel truncated (`Painter::rbox_a`'s blend). An alpha of 1 or more is
/// the colour itself; 0, less, or not a number leaves `under`.
pub(crate) fn painted(under: Rgb, paint: Paint) -> Rgb {
    let a = paint.alpha;
    if a.is_nan() || a <= 0.0 {
        return under;
    }
    if a >= 1.0 {
        return paint.color;
    }
    let a = (a * 256.0) as u32;
    let ia = 256 - a;
    let ch = |i: usize| ((paint.color[i] as u32 * a + under[i] as u32 * ia) >> 8) as u8;
    [ch(0), ch(1), ch(2)]
}

/// The ink a count (or a disabled label) takes after `ink` on every one of `grounds`: `ink`
/// faded as [`crate::segments`] fades a count, toward the ground it reads worst on, and no
/// further than still reads at 4.5:1 there. On grounds that lie on one side of the ink (all
/// lighter, or all darker) that reads on every one of them; where it does not, `ink` itself.
fn ink_on(ink: Rgb, grounds: &[Rgb]) -> Rgb {
    let Some(worst) = grounds
        .iter()
        .copied()
        .min_by(|a, b| contrast(ink, *a).total_cmp(&contrast(ink, *b)))
    else {
        return ink;
    };
    let faded = crate::segments::count_ink(ink, worst);
    if grounds.iter().all(|&g| contrast(faded, g) >= READABLE) {
        faded
    } else {
        ink
    }
}

/// `ink` moved toward black or white, whichever reads better on the worst of `grounds`, by the
/// least that reads at [`READABLE`] on every one of them; `ink` when it reads on them already
/// (or there are none). Where even black or white does not read on all of them (grounds on
/// both sides of the middle), that black or white. The mockup's `--acct` is the accent as a
/// text colour; where the palette's accent does not read as one on a picked Soft pill's fill,
/// this is how it is moved, and so is the text colour on a ground the caller gives.
fn readable_on(ink: Rgb, grounds: &[Rgb]) -> Rgb {
    let worst = |c: Rgb| {
        grounds
            .iter()
            .map(|&g| contrast(c, g))
            .fold(f32::INFINITY, f32::min)
    };
    if worst(ink) >= SAFE {
        return ink;
    }
    let toward = if worst([0, 0, 0]) >= worst([255, 255, 255]) {
        [0, 0, 0]
    } else {
        [255, 255, 255]
    };
    if worst(toward) < SAFE {
        return toward;
    }
    // The least share that reads, found by halving; the share kept is always one that reads.
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if worst(mix(ink, toward, mid)) >= SAFE {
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
