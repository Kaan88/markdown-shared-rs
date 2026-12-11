//! The shape of a text box, a drop-down, a tick box and a switch: how their box is drawn, as a
//! choice an application makes once and every one of these controls follows. Four kinds
//! ([`ControlShape`]): outlined, soft filled, Windows stock, and [`ControlShape::Standard`], which
//! is what the controls have always drawn and is the default.
//!
//! The values are the ones of the design mockup this was made from (its CSS, read for the exact
//! numbers: `theme-page.html`, the rules `.mix[data-field=...]`), and the tables below are the
//! whole of it. A "wash" is white over a dark palette and black over a light one, at the alpha
//! the mockup's `--w06`, `--w10`, `--w16`, `--w30` and `--w55` give it (dark: 6, 10, 16, 30 and
//! 55%; light: 5, 8, 14, 28 and 50%). The corners are 4 px (the mockup's `--rc` and `--rx` of
//! its "4 / 8" corner choice).
//!
//! | Kind | Text box and drop-down | Tick box | Switch |
//! |---|---|---|---|
//! | Outlined | fill: the page 55% and the pane 45% (dark) or the pane and the title bar 45% (light), so a little darker than what it sits on; edge 1 px wash 16%, hover wash 30%; in use the edge is the accent and a 3 px ring of the accent at 32% lies outside | off: no fill, edge 1.5 px in the muted ink; on: accent fill, no edge | track wash 16% (accent when on), a 16 px white knob 2 px from the ends with a soft shadow `0 1px 3px` at 40% |
//! | Soft filled | fill wash 10%, hover 16%, no edge; in use a 2 px ring of the accent, solid, outside | off: fill wash 16%, no edge; on: accent fill | as Outlined |
//! | Windows stock | fill wash 6% (a drop-down's hover 10%); edge 1 px wash 10%; a text box's bottom edge wash 55% (in use 2 px of the accent) | off: no fill, edge 1 px wash 55%; on: accent fill | no track when off, edge 1 px wash 55%, a 12 px knob in the muted ink 4 px from the ends; on: accent track, the knob in `on_accent` |
//!
//! **Where the mockup is silent** a choice was made, and it is the same in light and dark. The
//! mockup is drawn for a person with a pointer, so it has no hover for a tick box or a switch:
//! they look the same at rest and hovered. A tick box and a switch in use get 2 px of the
//! accent, solid, in every shape (the mockup is silent there, and the outlined halo alone, the
//! text box's ring, measures under 3:1 against the pane in both palettes, about 2.1:1 dark and
//! 1.6:1 light). A Windows stock
//! drop-down in use gets the text box's accent bottom edge (the mockup shows nothing there, and a
//! keyboard focus that cannot be seen is not acceptable). Disabled drops hover and use; an
//! outlined box's edge becomes wash 10%, a soft one's fill wash 6%, a stock one's bottom edge is
//! gone. A disabled off tick box is the one fallback: [`ControlShape::tick_style`] answers `None`
//! and the control draws its plain box (the field with the line for its edge). A disabled on box
//! is painted in the standard's colours (the field and the accent mixed 40%, its tick faint),
//! the standard's pixels; a disabled switch is the shape's own, washed with the popup colour as
//! the standard one is. The light
//! outlined fill is a choice too: the mockup's light surfaces are lighter than its fields, the
//! toolkit's are not.
//!
//! **An application chooses once**: each control has a `*_shaped` drawing function beside its
//! plain one (for example [`crate::controls::field::draw_shaped`], [`crate::dropdown::draw_dropdown_shaped`],
//! [`crate::check::draw_tick_shaped`], [`crate::toggle::draw_toggle_shaped`]), which with
//! [`ControlShape::Standard`] uses the plain look. For a drawable rectangle, a shaped drop-down,
//! tick box or switch with `Standard` calls the plain drawing. The plain and shaped text field
//! routes both use `field::draw_with_caret_shaped`, with `Standard` on the plain route.
//! The plain `number::draw` calls `number::draw_shaped` with `Standard`. The field and number
//! tests also check that drawing against frozen pixel hashes. Under a high-contrast palette
//! the controls use the standard look to give the edges that setting asks for.
//!
//! This module also gives the numbers ([`ControlShape::box_style`], [`ControlShape::tick_style`],
//! [`ControlShape::switch_style`]), the rectangle a shaped drawing can reach past its control's
//! own ([`ControlShape::bounds`], for an application that redraws part of its window), and the
//! three painters ([`paint_box`], [`paint_tick_box`],
//! [`paint_switch`]), for a control of the application's own.
//!
//! Deliberately not here: the text, the arrow, the tick mark and the caret (each control draws
//! those as it always did, in the colours it always used); motion (the shaped drawings change at
//! once, but for the switch's slide); the labelled check box, the radio button and the settings
//! form's own rows (they draw their boxes themselves and were not given a shape).

use crate::focus::rounded_rect;
use crate::gfx::{Painter, Rect, Rgb, Shade, mix, soft_bounds};
use crate::theme::Palette;

/// How a text box, a drop-down, a tick box and a switch are shaped.
/// [`ControlShape::Standard`] (the default) is what each control drew before this existed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ControlShape {
    /// Each control's own drawing: what it has always drawn. A `*_shaped` function with this is
    /// the plain `draw`, pixel for pixel.
    #[default]
    Standard,
    /// A 1 px outline on a darker fill; in use the accent outline and a 3 px ring of the accent
    /// at 32%. A tick box with an outline, a switch with a filled track and a white knob.
    Outlined,
    /// A filled box with no outline; in use a 2 px ring of the accent.
    SoftFilled,
    /// The Windows 11 stock look: a faint fill, a 1 px edge, a stronger bottom edge on a text
    /// box that turns to 2 px of the accent in use.
    WindowsStock,
}

/// What a control is doing just now, for the shape: the pointer over it, the keyboard on it (or
/// a drop-down's menu open: "in use"), and whether it can be used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ControlState {
    /// The pointer is over it. Counts for a text box and a drop-down only; ignored when disabled.
    pub hovered: bool,
    /// In use: the keyboard is on it, or a drop-down's menu is open. Ignored when disabled.
    pub focused: bool,
    /// It cannot be used.
    pub disabled: bool,
}

/// Which box [`ControlShape::box_style`] is for: the two differ in the Windows stock look (a text
/// box has the stronger bottom edge, a drop-down a hover fill).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BoxPart {
    /// A text box (or a number box).
    Field,
    /// A drop-down's closed box.
    Dropdown,
}

/// A flat colour at an alpha from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    /// The colour.
    pub color: Rgb,
    /// How opaque it is.
    pub alpha: f32,
}

/// A line along a box: its colour, alpha and width in logical px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    /// The colour.
    pub color: Rgb,
    /// How opaque it is.
    pub alpha: f32,
    /// How wide, in logical px.
    pub width: f32,
}

/// The corners of the shaped controls, in logical px.
pub const RADIUS: f32 = 4.0;

/// The drawing of a text box's or a drop-down's box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxStyle {
    /// The corner radius.
    pub radius: f32,
    /// The fill, under the edge.
    pub fill: Paint,
    /// The line just inside the box all round (except where `underline` is).
    pub edge: Option<Edge>,
    /// The line along the bottom, which follows the corners up; it replaces `edge` there.
    pub underline: Option<Edge>,
    /// The line outside the box all round (a focus ring).
    pub ring: Option<Edge>,
}

/// The drawing of a tick box's box (not its tick).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TickStyle {
    /// The corner radius.
    pub radius: f32,
    /// The fill, if any.
    pub fill: Option<Paint>,
    /// The line just inside the box.
    pub edge: Option<Edge>,
    /// The line outside the box (a focus ring).
    pub ring: Option<Edge>,
    /// The colour of the tick mark on an on box.
    pub mark: Rgb,
}

/// The drawing of a switch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwitchStyle {
    /// The track when off, if it has a fill.
    pub off_track: Option<Paint>,
    /// The track when on.
    pub on_track: Rgb,
    /// The line just inside the track when off; it fades as the switch turns on.
    pub edge: Option<Edge>,
    /// How far the knob is from the ends of the track, and from its top and bottom: the knob is
    /// the track's height (its width, if that is shorter) less twice this.
    pub inset: f32,
    /// The knob's colour when off.
    pub knob_off: Rgb,
    /// The knob's colour when on.
    pub knob_on: Rgb,
    /// The knob's shadow, if it has one.
    pub shadow: Option<Shade>,
    /// The line outside the track (a focus ring).
    pub ring: Option<Edge>,
}

// The mockup's washes, `--w06` to `--w55`, as alphas: dark, then light.
const DARK_W: [f32; 5] = [
    15.0 / 255.0,
    26.0 / 255.0,
    41.0 / 255.0,
    77.0 / 255.0,
    140.0 / 255.0,
];
const LIGHT_W: [f32; 5] = [
    13.0 / 255.0,
    20.0 / 255.0,
    36.0 / 255.0,
    71.0 / 255.0,
    128.0 / 255.0,
];

/// The mockup's wash steps, by the number in their name.
#[derive(Clone, Copy)]
pub(crate) enum W {
    W06,
    W10,
    W16,
    W30,
    W55,
}

pub(crate) fn wash(pal: &Palette, step: W) -> Paint {
    let a = if pal.dark { DARK_W } else { LIGHT_W };
    Paint {
        color: if pal.dark { [255, 255, 255] } else { [0, 0, 0] },
        alpha: a[step as usize],
    }
}

fn edge(paint: Paint, width: f32) -> Edge {
    Edge {
        color: paint.color,
        alpha: paint.alpha,
        width,
    }
}

fn solid(color: Rgb, width: f32) -> Edge {
    Edge {
        color,
        alpha: 1.0,
        width,
    }
}

impl ControlShape {
    /// Every kind, [`Standard`](ControlShape::Standard) first, in the order a page lists them
    /// (the mockup lists Outlined, Soft filled, Windows stock).
    pub const ALL: [ControlShape; 4] = [
        ControlShape::Standard,
        ControlShape::Outlined,
        ControlShape::SoftFilled,
        ControlShape::WindowsStock,
    ];

    /// The word saved for it: "standard", "outlined", "soft", "windows".
    pub fn name(self) -> &'static str {
        match self {
            ControlShape::Standard => "standard",
            ControlShape::Outlined => "outlined",
            ControlShape::SoftFilled => "soft",
            ControlShape::WindowsStock => "windows",
        }
    }

    /// What a preferences page calls it.
    pub fn label(self) -> &'static str {
        match self {
            ControlShape::Standard => "Standard",
            ControlShape::Outlined => "Outlined",
            ControlShape::SoftFilled => "Soft filled",
            ControlShape::WindowsStock => "Windows stock",
        }
    }

    /// The kind `name` names, in any case and with white space round it; `None` for other text.
    pub fn from_name(name: &str) -> Option<ControlShape> {
        let name = name.trim();
        ControlShape::ALL
            .into_iter()
            .find(|k| k.name().eq_ignore_ascii_case(name))
    }

    /// Whether this is [`ControlShape::Standard`], the controls' own drawing.
    pub fn is_standard(self) -> bool {
        self == ControlShape::Standard
    }

    /// Everything a control drawn with this shape in `r` can touch outside `r`: 3 px all round,
    /// and, outlined and soft filled, the shadow of a switch's knob (`0 1px 3px` at 40%), which
    /// reaches 4 px past the track's sides and 5 px past its bottom (it is drawn 1 px down, so
    /// 3 px past its top) and so sets the margin there. At very small scales the shadow is
    /// clipped to its logical damage area rounded out to device pixels. The 3 px hold the rings
    /// the shapes draw in use (3 px for an outlined box, 2 px for a tick box or a switch) and the
    /// standard look a shaped function draws under a high-contrast palette (this takes no
    /// palette): its focus ring lies 3 px out, a disabled switch's wash 1 px, and in a
    /// rectangle narrower than 22 px or shorter than 14 px the standard switch's knob (up to
    /// 14 px, 4 px from the ends) lies past `r`, which the answer then holds too. The rest of a
    /// shaped drawing stays inside `r` (fills, edges, underlines, a switch's disabled wash 1 px
    /// out); a shaped switch's knob stays inside `r` however narrow the switch.
    ///
    /// [`Standard`](ControlShape::Standard) answers `r`: the standard controls keep their own,
    /// documented margins (a standard switch's ring lies 3 px outside `r`, its disabled wash
    /// 1 px). A rectangle that is not finite or has no area answers itself.
    ///
    /// This is the shape's part only. An application that redraws only part of its window joins
    /// it with the control's own damage (a text box's or a number box's error band under the
    /// box: [`FramedField::damage_rect`](crate::controls::field::FramedField::damage_rect),
    /// [`NumberField::damage_rect`](crate::controls::number::NumberField::damage_rect)). Keep
    /// the whole joined area, including the error band, for the next frame. Redraw both the
    /// previous and current damage areas when the drawing changes to erase pixels left by
    /// moving, resizing or changing the control's shape.
    pub fn bounds(self, r: Rect) -> Rect {
        if self.is_standard() || !sane(r) {
            return r;
        }
        // The standard switch's knob too: in a rectangle narrower or shorter than it, the
        // standard look a high-contrast palette draws puts it past `r`.
        let ring = join(r.inset(-3.0), crate::toggle::knob_reach(r));
        match self {
            ControlShape::Outlined | ControlShape::SoftFilled => {
                // The knob's whole travel, as `paint_switch` places it: the shadow of the travel
                // is the most any frame's knob shadow can cover.
                let travel = join(knob(r, KNOB_INSET, 0.0), knob(r, KNOB_INSET, 1.0));
                join(ring, soft_bounds(travel, &[KNOB_SHADOW]))
            }
            _ => ring,
        }
    }

    /// The ring a tick box or a switch in use gets, in every shape: 2 px of the accent, solid.
    /// (The mockup is silent for these two; the outlined halo, which is the text box's ring,
    /// measures under 3:1 against the pane in both palettes, so they take the solid ring the
    /// other shapes have.)
    fn focus_ring(self, pal: &Palette) -> Edge {
        solid(pal.accent, 2.0)
    }

    /// The drawing of a text box's or a drop-down's box in `state`, or `None` for
    /// [`Standard`](ControlShape::Standard) (the control draws its own). Hover and use are
    /// ignored while `state.disabled`.
    pub fn box_style(self, pal: &Palette, part: BoxPart, state: ControlState) -> Option<BoxStyle> {
        let live = !state.disabled;
        let (hot, used) = (state.hovered && live, state.focused && live);
        let (w06, w10, w16, w30, w55) = (
            wash(pal, W::W06),
            wash(pal, W::W10),
            wash(pal, W::W16),
            wash(pal, W::W30),
            wash(pal, W::W55),
        );
        let accent = pal.accent;
        Some(match self {
            ControlShape::Standard => return None,
            ControlShape::Outlined => BoxStyle {
                radius: RADIUS,
                fill: Paint {
                    color: if pal.dark {
                        mix(pal.page, pal.pane, 0.45)
                    } else {
                        mix(pal.pane, pal.title, 0.45)
                    },
                    alpha: 1.0,
                },
                edge: Some(if !live {
                    edge(w10, 1.0)
                } else if used {
                    solid(accent, 1.0)
                } else if hot {
                    edge(w30, 1.0)
                } else {
                    edge(w16, 1.0)
                }),
                underline: None,
                ring: used.then_some(Edge {
                    color: accent,
                    alpha: 0.32,
                    width: 3.0,
                }),
            },
            ControlShape::SoftFilled => BoxStyle {
                radius: RADIUS,
                fill: if !live {
                    w06
                } else if hot {
                    w16
                } else {
                    w10
                },
                edge: None,
                underline: None,
                ring: used.then_some(solid(accent, 2.0)),
            },
            ControlShape::WindowsStock => BoxStyle {
                radius: RADIUS,
                fill: if hot && part == BoxPart::Dropdown {
                    w10
                } else {
                    w06
                },
                edge: Some(edge(w10, 1.0)),
                underline: if !live {
                    None
                } else if used {
                    Some(solid(accent, 2.0))
                } else if part == BoxPart::Field {
                    Some(edge(w55, 1.0))
                } else {
                    None
                },
                ring: None,
            },
        })
    }

    /// The drawing of a tick box's box for the value `on` in `state`, or `None` for
    /// [`Standard`](ControlShape::Standard) and for a disabled off box, which every shape draws
    /// as the standard one is (the field with the line for its edge), so the control falls back
    /// to its plain drawing. Only `state.focused` and `state.disabled` count: the mockup has no
    /// hover for a tick box.
    pub fn tick_style(self, pal: &Palette, on: bool, state: ControlState) -> Option<TickStyle> {
        let live = !state.disabled;
        let used = state.focused && live;
        let ring = used.then_some(self.focus_ring(pal));
        let (w16, w55) = (wash(pal, W::W16), wash(pal, W::W55));
        let (fill, line) = match self {
            ControlShape::Standard => return None,
            _ if on => (
                Some(Paint {
                    color: if live {
                        pal.accent
                    } else {
                        mix(pal.field, pal.accent, 0.4)
                    },
                    alpha: 1.0,
                }),
                None,
            ),
            // The standard's own quiet off box; `None` sends the control to its plain drawing.
            _ if !live => return None,
            ControlShape::Outlined => (None, Some(solid(pal.muted, 1.5))),
            ControlShape::SoftFilled => (Some(w16), None),
            ControlShape::WindowsStock => (None, Some(edge(w55, 1.0))),
        };
        Some(TickStyle {
            radius: RADIUS,
            fill,
            edge: line,
            ring,
            mark: if live { pal.on_accent } else { pal.faint },
        })
    }

    /// The drawing of a switch in `state`, or `None` for [`Standard`](ControlShape::Standard).
    /// Only `state.focused` and `state.disabled` count (the ring); the mockup has no hover or
    /// press look for a switch. A disabled switch is washed by [`crate::toggle::draw_toggle_shaped`].
    pub fn switch_style(self, pal: &Palette, state: ControlState) -> Option<SwitchStyle> {
        let used = state.focused && !state.disabled;
        let ring = used.then_some(self.focus_ring(pal));
        match self {
            ControlShape::Standard => None,
            ControlShape::Outlined | ControlShape::SoftFilled => Some(SwitchStyle {
                off_track: Some(wash(pal, W::W16)),
                on_track: pal.accent,
                edge: None,
                inset: KNOB_INSET,
                knob_off: [255, 255, 255],
                knob_on: [255, 255, 255],
                shadow: Some(KNOB_SHADOW),
                ring,
            }),
            ControlShape::WindowsStock => Some(SwitchStyle {
                off_track: None,
                on_track: pal.accent,
                edge: Some(edge(wash(pal, W::W55), 1.0)),
                inset: 4.0,
                knob_off: pal.muted,
                knob_on: pal.on_accent,
                shadow: None,
                ring,
            }),
        }
    }
}

/// A rectangle that can be drawn: finite, with both sides positive.
pub(crate) fn sane(r: Rect) -> bool {
    [r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) && r.w > 0.0 && r.h > 0.0
}

/// The smallest rectangle holding `a` and `b`.
fn join(a: Rect, b: Rect) -> Rect {
    let (x0, y0) = (a.x.min(b.x), a.y.min(b.y));
    let (x1, y1) = (a.right().max(b.right()), a.bottom().max(b.bottom()));
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// The outlined and soft switches' knob inset, the mockup's 2 px.
const KNOB_INSET: f32 = 2.0;

/// The outlined and soft switches' knob shadow, the mockup's `0 1px 3px` at 40%.
const KNOB_SHADOW: Shade = Shade::new(0.0, 1.0, 3.0, 0.40);

/// The knob of a switch in `r`, `inset` from the track's ends, top and bottom, `t` of the way
/// from off (0) to on (1): a circle whose diameter is the shorter side of `r` less twice the
/// inset (never below 0), so it stays inside `r` however narrow. [`paint_switch`] paints it here
/// and [`ControlShape::bounds`] reserves its shadow from here.
fn knob(r: Rect, inset: f32, t: f32) -> Rect {
    let d = (r.w.min(r.h) - 2.0 * inset).max(0.0);
    let (from, to) = (r.x + inset, r.right() - inset - d);
    Rect::new(from + (to - from) * t, r.cy() - d / 2.0, d, d)
}

/// `e` as a line just inside `r` (a ring when `outside`: just outside), along the rounded
/// corners of `radius`.
pub(crate) fn stroke_along(p: &mut Painter, r: Rect, radius: f32, e: Edge, outside: bool) {
    if !(e.width > 0.0 && e.alpha > 0.0) {
        return;
    }
    let half = e.width / 2.0;
    let (rect, rad) = if outside {
        (r.inset(-half), radius + half)
    } else {
        (r.inset(half), (radius - half).max(0.0))
    };
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    p.stroke_path(&rounded_rect(rect, rad), e.width, e.color, e.alpha);
}

/// Paints a text box's or a drop-down's box in `r` as `style` says: the ring outside, then the
/// fill, the edge and the underline inside. Nothing is drawn inside `r` that the text or icons
/// are not to cover, so draw them after. A rectangle that is not finite or has no area draws
/// nothing.
pub fn paint_box(p: &mut Painter, r: Rect, style: &BoxStyle) {
    if !sane(r) {
        return;
    }
    if let Some(ring) = style.ring {
        stroke_along(p, r, style.radius, ring, true);
    }
    if style.fill.alpha > 0.0 {
        p.rbox_a(r, style.radius, style.fill.color, style.fill.alpha);
    }
    let under = style
        .underline
        .map(|u| u.width.min(r.h / 2.0))
        .unwrap_or(0.0);
    if let Some(e) = style.edge {
        let clip = p.clip(Rect::new(r.x, r.y, r.w, r.h - under));
        stroke_along(p, r, style.radius, e, false);
        p.restore(clip);
    }
    if let Some(u) = style.underline {
        let clip = p.clip(Rect::new(r.x, r.bottom() - under, r.w, under));
        stroke_along(p, r, style.radius, u, false);
        p.restore(clip);
    }
}

/// Paints a tick box's box in `r` as `style` says (the tick mark is the caller's, over it). A
/// rectangle that is not finite or has no area draws nothing.
pub fn paint_tick_box(p: &mut Painter, r: Rect, style: &TickStyle) {
    if !sane(r) {
        return;
    }
    if let Some(ring) = style.ring {
        stroke_along(p, r, style.radius, ring, true);
    }
    if let Some(f) = style.fill {
        p.rbox_a(r, style.radius, f.color, f.alpha);
    }
    if let Some(e) = style.edge {
        stroke_along(p, r, style.radius, e, false);
    }
}

/// Paints a switch in `r` as `style` says, the knob `t` of the way from off (0) to on (1). A
/// number that is not finite is 0. The knob's diameter is the shorter side of `r` less twice
/// `style.inset`, so a switch narrower than it is tall keeps its knob inside. The ring is
/// painted last, over the knob's shadow. A rectangle that is not finite or has no area draws
/// nothing.
pub fn paint_switch(p: &mut Painter, r: Rect, style: &SwitchStyle, t: f32) {
    if !sane(r) {
        return;
    }
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let radius = r.h / 2.0;
    if let Some(off) = style.off_track {
        p.rbox_a(r, radius, off.color, off.alpha);
    }
    if t > 0.0 {
        p.rbox_a(r, radius, style.on_track, t);
    }
    if let Some(e) = style.edge {
        stroke_along(
            p,
            r,
            radius,
            Edge {
                alpha: e.alpha * (1.0 - t),
                ..e
            },
            false,
        );
    }
    let knob = knob(r, style.inset, t);
    let d = knob.w;
    if let Some(shade) = style.shadow {
        let layers = [shade];
        // The rasteriser floors the blur's deviation at half a device pixel. When that can
        // exceed the logical blur, use the same outward rounding as a damage redraw.
        let clip = (shade.blur * p.scale < 1.0).then(|| {
            let b = soft_bounds(knob, &layers);
            let (dx, dy) = p.origin();
            p.clip_to_dev(
                ((b.x * p.scale).floor() as i32).saturating_add(dx),
                ((b.y * p.scale).floor() as i32).saturating_add(dy),
                ((b.right() * p.scale).ceil() as i32).saturating_add(dx),
                ((b.bottom() * p.scale).ceil() as i32).saturating_add(dy),
            )
        });
        p.soft_shadow(knob, d / 2.0, &layers, 1.0);
        if let Some(clip) = clip {
            p.restore(clip);
        }
    }
    p.rbox(knob, d / 2.0, mix(style.knob_off, style.knob_on, t));
    if let Some(ring) = style.ring {
        stroke_along(p, r, radius, ring, true);
    }
}

/// The shape a shaped control draws: `shape`, or the standard one under high contrast (`flag` is
/// the caller's own word for it; the toolkit's two high-contrast palettes are recognised by
/// themselves, as [`crate::controls::button::high_contrast`] does).
pub(crate) fn effective(shape: ControlShape, pal: &Palette, flag: bool) -> ControlShape {
    if crate::controls::button::high_contrast(pal, flag) {
        ControlShape::Standard
    } else {
        shape
    }
}

#[cfg(test)]
#[path = "control_shape_tests.rs"]
mod tests;
