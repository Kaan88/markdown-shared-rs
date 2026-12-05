//! Passive pieces for lists and dashboards: badges, status chips, cards, dividers and round avatars. The
//! caller owns the values, the rectangles and what goes in a card. Deliberately not here:
//! actions, focus, fetching pictures or a layout that keeps track of children.

use super::{button, sane};
use crate::gfx::{Face, Painter, Rect, Rgb, mix};
use crate::infobar::{
    InfoFill, Severity, SeverityColors, severity_colors_in, severity_colors_with,
};
use crate::picture::Picture;
use crate::theme::Palette;
use crate::tokens::{ACCENT_CONTRAST, legible};
use mdshared_text::image::Image;
use std::borrow::Cow;

/// A short label or an exact count. A count of zero still draws; omit the badge to hide it.
#[derive(Clone, Copy, Debug)]
pub enum Badge<'a> {
    /// A status or category supplied in the application's words.
    Label(&'a str),
    /// A number shown with the toolkit's thousands separators.
    Count(u64),
}

impl<'a> Badge<'a> {
    fn text(self) -> Cow<'a, str> {
        match self {
            Self::Label(text) => Cow::Borrowed(text),
            Self::Count(n) => Cow::Owned(mdshared_app::fmt::count(n)),
        }
    }
}

/// How large a badge is drawn. The functions that take no size draw [`BadgeSize::Normal`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BadgeSize {
    /// The badge of a list row or a dashboard tile: [`BADGE_H`] high, with 11 px text.
    #[default]
    Normal,
    /// The badge on the corner of an icon ([`badge_corner`]): [`BADGE_SMALL_H`] high, with
    /// 10 px text and a tighter pill. A count above 99 is shown as "99+", since an exact count
    /// would be wider than the icon it sits on; a label is shown as given.
    Small,
}

impl BadgeSize {
    /// The logical height of a badge of this size: [`BADGE_H`] or [`BADGE_SMALL_H`].
    pub const fn height(self) -> f32 {
        match self {
            Self::Normal => BADGE_H,
            Self::Small => BADGE_SMALL_H,
        }
    }

    /// The text's size and the padding at each end of the pill.
    const fn text_and_pad(self) -> (f32, f32) {
        match self {
            Self::Normal => (BADGE_TEXT, BADGE_PAD),
            Self::Small => (10.0, 4.0),
        }
    }

    /// What `badge` says at this size.
    fn text<'a>(self, badge: Badge<'a>) -> Cow<'a, str> {
        match (self, badge) {
            (Self::Small, Badge::Count(n)) if n > 99 => Cow::Borrowed("99+"),
            _ => badge.text(),
        }
    }
}

/// The logical height of a badge at its natural size.
pub const BADGE_H: f32 = 22.0;
/// The logical height of a [`BadgeSize::Small`] badge.
pub const BADGE_SMALL_H: f32 = 14.0;
const BADGE_TEXT: f32 = 11.0;
const BADGE_PAD: f32 = 8.0;

/// Measures the badge in the font it draws in, including padding and a minimum round size.
pub fn badge_width(p: &mut Painter, badge: Badge<'_>) -> f32 {
    badge_width_sized(p, badge, BadgeSize::Normal)
}

/// [`badge_width`] for a badge of `size`: the width of what it says at that size (a small
/// count above 99 says "99+"), its padding, and never less than its height.
///
/// A small badge that says one character (a Unicode scalar value, such as a digit) is exactly
/// as wide as it is high, a circle, however wide the font draws it: the character takes the
/// room from the padding. The normal size has the minimum alone, so a font with wide digits
/// makes a one-digit normal badge a little wider than it is high.
pub fn badge_width_sized(p: &mut Painter, badge: Badge<'_>, size: BadgeSize) -> f32 {
    let said = size.text(badge);
    if size == BadgeSize::Small && said.chars().nth(1).is_none() {
        return size.height();
    }
    let (text, pad) = size.text_and_pad();
    (p.measure(Face::Semibold, text, &said) + 2.0 * pad)
        .ceil()
        .max(size.height())
}

/// Draws a pill containing `badge` in `r`: accent and on-accent ink when `emphasized`, otherwise
/// the field with a line and normal text. A short or narrow badge clips its text to its box.
pub fn draw_badge(p: &mut Painter, pal: &Palette, r: Rect, badge: Badge<'_>, emphasized: bool) {
    draw_badge_sized(p, pal, r, badge, emphasized, BadgeSize::Normal);
}

/// [`draw_badge`] for a badge of `size`, in `r` (as high as [`BadgeSize::height`] and as wide
/// as [`badge_width_sized`] at its natural size). The colours are the same at every size and
/// come from the palette alone, so a high-contrast palette gives a high-contrast badge. With
/// [`BadgeSize::Normal`] this is `draw_badge`, pixel for pixel. An invalid rectangle draws
/// nothing.
pub fn draw_badge_sized(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    badge: Badge<'_>,
    emphasized: bool,
    size: BadgeSize,
) {
    if !sane(r) {
        return;
    }
    let radius = r.h / 2.0;
    let ink = if emphasized {
        p.rbox(r, radius, pal.accent);
        pal.on_accent
    } else {
        p.frame(r, radius, pal.field, pal.line);
        pal.text
    };
    let clip = p.clip(r);
    let (text, _) = size.text_and_pad();
    p.text_center(Face::Semibold, text, r, &size.text(badge), ink);
    p.restore(clip);
}

/// The tone of a [`StatusBadge`]: what the chip says about the thing it labels. Info, success,
/// warning and error take the colours of the same [`Severity`] in an info bar; neutral is a
/// quiet fill and outline is the page with a frame. Not [`crate::propgrid::Tone`] and not
/// `menu::ChipTone`, which have other recipes. More tones may be added.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum StatusTone {
    /// A quiet chip: the hover fill, the line and the muted ink.
    Neutral,
    /// The page's own fill with a frame and the muted ink; nothing is being claimed.
    Outline,
    /// Information, in the accent.
    Info,
    /// Something worked or is safe.
    Success,
    /// Something needs attention.
    Warning,
    /// Something failed or is dangerous.
    Error,
}

/// A status chip: a short label in a pill, with a tone and optionally a glyph before the label.
/// Draw it with [`draw_status_badge`] in a rectangle [`STATUS_BADGE_H`] high and
/// [`status_badge_width`] wide. It is passive: there is no hit, focus or key model. For a
/// screen reader the caller gives the full label to [`crate::a11y::text`], and a tooltip if it
/// wants one, since a chip drawn in less than its width elides its label.
#[derive(Clone, Copy, Debug)]
pub struct StatusBadge<'a> {
    label: &'a str,
    glyph: Option<&'a str>,
    tone: StatusTone,
    info_fill: InfoFill,
}

impl<'a> StatusBadge<'a> {
    /// A chip that says `label` in `tone`, with no glyph.
    pub const fn new(label: &'a str, tone: StatusTone) -> Self {
        Self {
            label,
            glyph: None,
            tone,
            info_fill: InfoFill::Accent,
        }
    }

    /// The same chip with a glyph (a path from [`crate::glyph`], as [`Painter::icon`] takes it)
    /// before the label.
    pub const fn glyph(self, path: &'a str) -> Self {
        Self {
            glyph: Some(path),
            ..self
        }
    }

    /// Chooses the fill for this chip. `Fixed` uses the fixed Information blue for any tone;
    /// `Accent` keeps the tone's usual colours. With `Fixed`, the line mixes the fixed fill
    /// 45% towards the tone's original ink, and the ink is adjusted for legibility on that
    /// fill. Neutral and Outline have the same colours with `Fixed`, since both use the muted
    /// ink. High contrast keeps its own colours.
    pub const fn info_fill(self, fill: InfoFill) -> Self {
        Self {
            info_fill: fill,
            ..self
        }
    }

    /// The label, in full.
    pub const fn label(self) -> &'a str {
        self.label
    }

    /// The tone.
    pub const fn tone(self) -> StatusTone {
        self.tone
    }
}

/// The logical height of a [`StatusBadge`].
pub const STATUS_BADGE_H: f32 = 20.0;
const STATUS_TEXT: f32 = 11.5;
const STATUS_GLYPH: f32 = 12.0;
const STATUS_GAP: f32 = 4.0;
const STATUS_PAD: f32 = 8.0;

/// The colours of a status chip of `tone` on `pal`: `fill`, the one-pixel `line`, and `ink` for
/// the label and the glyph. Info, success, warning and error are
/// [`severity_colors_in`] of the same severity; neutral is the hover fill, the line and the
/// muted ink; outline is the page, the popup's line and the muted ink. The ink is then moved
/// towards black or white until it reads at 4.5:1 on the fill ([`legible`]), because an
/// application's accent or muted ink can fall short on a fill (the line is not recomputed). On
/// the toolkit's own light and dark palettes that changes nothing.
/// These are the default colours; a badge with [`InfoFill::Fixed`] uses a different fill and
/// line and may use a different ink, so this function does not describe that badge's colours.
///
/// Under high contrast (`high_contrast`, or one of the two high-contrast palettes, recognised
/// by identity) the fill is the page and the line and the ink are the text colour, with no
/// lift: the system's colours rule, and the tone is carried by the label and the glyph.
pub fn status_colors(pal: &Palette, tone: StatusTone, high_contrast: bool) -> SeverityColors {
    if button::high_contrast(pal, high_contrast) {
        return SeverityColors {
            ink: pal.text,
            fill: pal.page,
            line: pal.text,
        };
    }
    let SeverityColors { ink, fill, line } = status_tone_colors(pal, tone);
    SeverityColors {
        ink: legible(ink, fill, ACCENT_CONTRAST),
        fill,
        line,
    }
}

/// A tone's colours before its ink is adjusted for the fill.
fn status_tone_colors(pal: &Palette, tone: StatusTone) -> SeverityColors {
    let severity = |s| severity_colors_in(s, pal, false);
    match tone {
        StatusTone::Info => severity(Severity::Info),
        StatusTone::Success => severity(Severity::Success),
        StatusTone::Warning => severity(Severity::Warning),
        StatusTone::Error => severity(Severity::Error),
        StatusTone::Outline => SeverityColors {
            ink: pal.muted,
            fill: pal.page,
            line: pal.popup_line,
        },
        // Neutral, and any tone added later that this does not know.
        _ => SeverityColors {
            ink: pal.muted,
            fill: pal.hover,
            line: pal.line,
        },
    }
}

/// The width of a status chip: its padding, the glyph and the gap after it when there is a
/// glyph (and a label for the gap), and the label measured in the chip's font, rounded up and
/// never below [`STATUS_BADGE_H`]. This is the full width: a chip drawn in less elides its
/// label, and a caller can give the whole label to a screen reader. An empty label with a
/// glyph is 28 px wide, and with neither the chip is a 20 px circle.
pub fn status_badge_width(p: &mut Painter, badge: StatusBadge<'_>) -> f32 {
    let (lead, text) = status_group(p, badge);
    (2.0 * STATUS_PAD + lead + text).ceil().max(STATUS_BADGE_H)
}

/// The width of the glyph with its gap, and of the label, in a chip.
fn status_group(p: &mut Painter, badge: StatusBadge<'_>) -> (f32, f32) {
    let text = if badge.label.is_empty() {
        0.0
    } else {
        p.measure(Face::Ui, STATUS_TEXT, badge.label)
    };
    let text = if text.is_finite() { text.max(0.0) } else { 0.0 };
    let gap = if text > 0.0 { STATUS_GAP } else { 0.0 };
    let lead = if badge.glyph.is_some() {
        STATUS_GLYPH + gap
    } else {
        0.0
    };
    (lead, text)
}

/// Draws a status chip in `r` (as high as [`STATUS_BADGE_H`] and as wide as
/// [`status_badge_width`] at its natural size) in the colours of [`status_colors`], unless
/// [`StatusBadge::info_fill`] selects a fixed Information fill. The glyph
/// and the label sit centred between the padding at either end; when the box is narrower than
/// they are, the glyph stays whole and the label is cut short with an ellipsis, short of the
/// padding on the right. Nothing is drawn outside `r`. An invalid rectangle draws nothing.
pub fn draw_status_badge(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    badge: StatusBadge<'_>,
    high_contrast: bool,
) {
    if !sane(r) {
        return;
    }
    let SeverityColors { ink, fill, line } =
        if badge.info_fill == InfoFill::Fixed && !button::high_contrast(pal, high_contrast) {
            let original = status_tone_colors(pal, badge.tone).ink;
            let fill = severity_colors_with(Severity::Info, pal, false, InfoFill::Fixed).fill;
            SeverityColors {
                ink: legible(original, fill, ACCENT_CONTRAST),
                fill,
                line: mix(fill, original, 0.45),
            }
        } else {
            status_colors(pal, badge.tone, high_contrast)
        };
    p.frame(r, r.h / 2.0, fill, line);
    let (lead, text) = status_group(p, badge);
    let inner = Rect::new(
        r.x + STATUS_PAD,
        r.y,
        (r.w - 2.0 * STATUS_PAD).max(0.0),
        r.h,
    );
    let left = inner.x + ((inner.w - lead - text) / 2.0).max(0.0);
    let clip = p.clip(r);
    draw_status_parts(p, r, inner, left, lead, badge, ink);
    p.restore(clip);
}

/// The glyph and the label of a status chip, in `ink`, from `left`.
fn draw_status_parts(
    p: &mut Painter,
    r: Rect,
    inner: Rect,
    left: f32,
    lead: f32,
    badge: StatusBadge<'_>,
    ink: Rgb,
) {
    if let Some(glyph) = badge.glyph {
        p.icon(glyph, STATUS_GLYPH, left + STATUS_GLYPH / 2.0, r.cy(), ink);
    }
    if !badge.label.is_empty() {
        let x = left + lead;
        let room = (inner.right() - x).max(0.0);
        p.text(Face::Ui, STATUS_TEXT, x, r.cy(), badge.label, ink, room);
    }
}

/// Where a badge `width` wide and of `size` goes on the top right corner of `icon`, an icon's
/// rectangle: it overlaps the corner and stands out past the icon's top and right edges by
/// two fifths of its height (6 px for [`BadgeSize::Small`]). A wider badge grows to the left,
/// over the icon, so a rail's badge stays inside the rail. Draw it after the icon, with
/// [`draw_badge_sized`].
///
/// A width below the badge's height, or one that is NaN, infinite or negative, is the height:
/// a circle. An icon with a side that is not a number gives an empty rectangle, which draws
/// nothing.
pub fn badge_corner(icon: Rect, width: f32, size: BadgeSize) -> Rect {
    if ![icon.x, icon.y, icon.w, icon.h]
        .into_iter()
        .all(f32::is_finite)
    {
        return Rect::default();
    }
    let h = size.height();
    let w = if width.is_finite() { width.max(h) } else { h };
    let out = (h * 0.4).round();
    Rect::new(icon.x + icon.w.max(0.0) + out - w, icon.y - out, w, h)
}

/// The rectangle in which to lay out a dashboard tile's content: 12 logical pixels of padding
/// on each side, reduced to half of either side for a very small card. Invalid sizes give an
/// empty rectangle.
pub fn card_content(r: Rect) -> Rect {
    if !sane(r) {
        return Rect::default();
    }
    r.inset(12.0f32.min(r.w / 2.0).min(r.h / 2.0))
}

/// Draws a quiet, framed dashboard tile. Draw the content in [`card_content`] afterwards.
/// Under system high contrast (`high_contrast`), the border uses the palette's window line.
pub fn draw_card(p: &mut Painter, pal: &Palette, r: Rect, high_contrast: bool) {
    if sane(r) {
        let edge = if button::high_contrast(pal, high_contrast) {
            pal.line
        } else {
            pal.popup_line
        };
        p.frame(r, 8.0, pal.pane, edge);
    }
}

/// The direction in which a divider runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// Across the middle of the rectangle.
    Horizontal,
    /// Down the middle of the rectangle.
    Vertical,
}

/// Draws the palette's line through the middle of `r`, one device pixel thick in either
/// direction (unless the whole rectangle snaps to less than one pixel). An invalid rectangle
/// draws nothing.
pub fn draw_divider(p: &mut Painter, pal: &Palette, r: Rect, axis: Axis) {
    if !sane(r) {
        return;
    }
    let (x0, y0, x1, y1) = p.dev_rect(r);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    match axis {
        Axis::Horizontal => {
            let y = y0.midpoint(y1).min(y1 - 1);
            p.fill_dev(x0, y, x1, y + 1, pal.line, 1.0);
        }
        Axis::Vertical => {
            let x = x0.midpoint(x1).min(x1 - 1);
            p.fill_dev(x, y0, x + 1, y1, pal.line, 1.0);
        }
    }
}

/// What to show inside the round avatar.
pub enum Avatar<'a> {
    /// The initials the caller has chosen; an empty string draws the circle alone.
    Initials(&'a str),
    /// A square picture kept at its drawn size. Use [`avatar_picture`] to prepare a photo
    /// that is not square without stretching it.
    Picture(&'a mut Picture),
}

/// Centre-crops `image` to its shorter side and wraps it in a [`Picture`] for repeated draws.
/// Call this once when a photo changes, not on every frame. Missing or inconsistent pixels
/// return `None`, so the caller can show initials instead.
pub fn avatar_picture(image: Image) -> Option<Picture> {
    let (w, h) = (image.width as usize, image.height as usize);
    let side = w.min(h);
    if side == 0 || w.checked_mul(h)?.checked_mul(4)? != image.rgba.len() {
        return None;
    }
    if w == h {
        return Some(Picture::new(image));
    }
    let (x, y) = ((w - side) / 2, (h - side) / 2);
    let mut rgba = Vec::with_capacity(side * side * 4);
    for row in y..y + side {
        let start = (row * w + x) * 4;
        rgba.extend_from_slice(&image.rgba[start..start + side * 4]);
    }
    Image::new(side as u32, side as u32, rgba).map(Picture::new)
}

/// Draws a circle centred in `r` whose diameter is its shorter side. Initials use on-accent
/// ink over an accent circle; a picture is clipped to the same circle. No pixels are drawn if
/// the rectangle is invalid. The only state drawing may change is a picture's cached pixels.
pub fn draw_avatar(p: &mut Painter, pal: &Palette, r: Rect, avatar: Avatar<'_>) {
    if !sane(r) {
        return;
    }
    let d = r.w.min(r.h);
    let square = Rect::new(r.cx() - d / 2.0, r.cy() - d / 2.0, d, d);
    match avatar {
        Avatar::Initials(text) => {
            p.rbox(square, d / 2.0, pal.accent);
            let inside = square.inset(d * 0.15);
            let clip = p.clip(inside);
            p.text_center(
                Face::Semibold,
                (d * 0.38).min(40.0),
                inside,
                text,
                pal.on_accent,
            );
            p.restore(clip);
        }
        Avatar::Picture(picture) => picture.draw(p, square, d / 2.0, 1.0),
    }
}

/// How round an avatar's square is. See [`Radius::px`] for the numbers it gives.
///
/// The name is deliberate: `Corner` would be taken for [`crate::corners::Corners`] or
/// [`button::Corners`], which pick which corners of a box are round, not how round.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
#[non_exhaustive]
pub enum Radius {
    /// A circle: half the side.
    #[default]
    Round,
    /// This fraction of the side (`Share(0.23)` is a program tile's usual corner).
    Share(f32),
    /// This many logical px.
    Px(f32),
}

impl Radius {
    /// The corner radius in logical px for a square of `side`: half the side for
    /// [`Round`](Self::Round), `side * s` for [`Share`](Self::Share), the value itself for
    /// [`Px`](Self::Px). The result is kept between 0 and half the side, and a value that is
    /// not a finite number gives half the side, a circle. This is the rule of
    /// [`Picture::draw`] and [`Painter::image`], not the cover's. A side that is not a
    /// positive finite number gives 0.
    pub fn px(self, side: f32) -> f32 {
        if !(side.is_finite() && side > 0.0) {
            return 0.0;
        }
        let half = side / 2.0;
        let v = match self {
            Self::Round => half,
            Self::Share(s) => side * s,
            Self::Px(v) => v,
        };
        if v.is_finite() {
            v.clamp(0.0, half)
        } else {
            half
        }
    }
}

/// How [`draw_avatar_with`] draws an avatar: the corner, the colours and the high-contrast
/// switch. Built with [`new`](Self::new) (or `default()`) and the methods below, so a field
/// added later breaks no caller; the struct is `#[non_exhaustive]` and cannot be written as a
/// literal outside this crate. The default is a circle in the palette's accent with on-accent
/// ink.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct AvatarLook {
    /// The corner; the default is [`Radius::Round`].
    pub radius: Radius,
    /// The fill of an initials tile; `None` is the palette's accent.
    pub fill: Option<Rgb>,
    /// The ink of the initials; `None` is the palette's on-accent colour.
    pub ink: Option<Rgb>,
    /// The palette is a high-contrast one: see [`draw_avatar_with`].
    pub high_contrast: bool,
}

impl AvatarLook {
    /// The default look: a circle, the accent and its ink, no high contrast.
    pub fn new() -> Self {
        Self::default()
    }

    /// This look with the corner `radius`.
    pub fn radius(self, radius: Radius) -> Self {
        Self { radius, ..self }
    }

    /// This look with the initials tile filled in `fill` instead of the accent: a publisher's
    /// or a sender's own colour. The caller picks an ink that reads on it ([`ink`](Self::ink)).
    pub fn fill(self, fill: Rgb) -> Self {
        Self {
            fill: Some(fill),
            ..self
        }
    }

    /// This look with the initials in `ink` instead of the on-accent colour.
    pub fn ink(self, ink: Rgb) -> Self {
        Self {
            ink: Some(ink),
            ..self
        }
    }

    /// This look for a high-contrast palette (`high_contrast` true), for the system's own
    /// contrast theme; the toolkit's two high-contrast palettes are recognised without it.
    pub fn high_contrast(self, high_contrast: bool) -> Self {
        Self {
            high_contrast,
            ..self
        }
    }
}

/// [`draw_avatar`] with a corner and colours of the caller's choosing. The square is centred
/// in `r` with the shorter side as its side; a rectangle that is not valid draws nothing.
///
/// - [`Avatar::Picture`] is drawn with [`Picture::draw`] at `look.radius`, in every palette
///   and in high contrast alike. A [`Picture`] keeps one prepared size, so keep one per drawn
///   size (it is `Clone`).
/// - [`Avatar::Initials`] fills the square with `look.fill` (the accent by default) and draws
///   the text in `look.ink` (on-accent by default, never a fixed white), 46% of the side tall,
///   its ink centred in the square with [`Painter::text_ink_center`] and clipped to the square
///   inset by 10% of the side. Use [`initial`] to get one letter from a name. Empty text draws
///   the tile alone.
/// - With high contrast (`look.high_contrast`, or one of the toolkit's high-contrast
///   palettes), an initials tile is the page colour inside a one-device-pixel frame and the
///   text in the page's text colour; `fill` and `ink` are ignored.
///
/// For initials this is not [`draw_avatar`] with the default look: that one draws the text at
/// 38% of the side (at most 40 px) centred by its line box, which is why `draw_avatar` is left
/// as it is and does not call this. With a picture, and with the default look, the two draw
/// the same.
pub fn draw_avatar_with(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    avatar: Avatar<'_>,
    look: AvatarLook,
) {
    if !sane(r) {
        return;
    }
    let d = r.w.min(r.h);
    let square = Rect::new(r.cx() - d / 2.0, r.cy() - d / 2.0, d, d);
    let rad = look.radius.px(d);
    match avatar {
        Avatar::Initials(text) => {
            let ink = if button::high_contrast(pal, look.high_contrast) {
                p.frame(square, rad, pal.page, pal.text);
                pal.text
            } else {
                p.rbox(square, rad, look.fill.unwrap_or(pal.accent));
                look.ink.unwrap_or(pal.on_accent)
            };
            let inside = square.inset(d * 0.10);
            let clip = p.clip(inside);
            // Centred on the square, not on `inside`: the two have one centre, but rounding the
            // inset's edges to device pixels can move it by a pixel.
            p.text_ink_center(Face::Semibold, d * 0.46, square, text, ink);
            p.restore(clip);
        }
        Avatar::Picture(picture) => picture.draw(p, square, rad, 1.0),
    }
}

/// The letter that stands for `name` on an avatar: the first grapheme (what a reader sees as
/// one character, so a letter with its combining accent or a family emoji stays whole) whose
/// first character is a letter or a digit; failing that the first grapheme that is not blank;
/// failing that an empty string. It is upper-cased only when that leaves one character per
/// character, so `ǆ` becomes `Ǆ` and `e` with a combining accent keeps it, but `ß` stays `ß`
/// instead of becoming `SS`.
///
/// It allocates; compute it once per name, not on every frame.
pub fn initial(name: &str) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    let mut graphemes = name.graphemes(true);
    let first = graphemes
        .clone()
        .find(|g| g.chars().next().is_some_and(char::is_alphanumeric))
        .or_else(|| graphemes.find(|g| g.chars().next().is_some_and(|c| !c.is_whitespace())));
    let Some(g) = first else {
        return String::new();
    };
    let upper: String = g.chars().flat_map(char::to_uppercase).collect();
    if upper.chars().count() == g.chars().count() {
        upper
    } else {
        g.to_string()
    }
}

#[cfg(test)]
#[path = "avatar_tests.rs"]
mod avatar_tests;

#[cfg(test)]
#[path = "badge_tests.rs"]
mod badge_tests;

#[cfg(test)]
#[path = "status_badge_tests.rs"]
mod status_badge_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        controls::tests::{PALETTES, pixel},
        gfx::Gfx,
    };
    use mdshared_text::Bitmap;

    #[test]
    fn a_divider_drawn_at_a_shifted_origin_still_uses_one_device_pixel() {
        let mut bmp = Bitmap::new(10, 10);
        let pal = PALETTES[0];
        bmp.clear(pal.page);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.offset(0.0, 4.0);
        draw_divider(
            &mut p,
            &pal,
            Rect::new(1.0, -1.0, 8.0, 2.0),
            Axis::Horizontal,
        );
        assert_eq!(pixel(&bmp, 5, 4), pal.line);
        assert_eq!(pixel(&bmp, 5, 3), pal.page);
        assert_eq!(pixel(&bmp, 5, 5), pal.page);
    }

    #[test]
    fn dashboard_pieces_have_distinct_fills_one_pixel_lines_and_round_avatars() {
        let mut gfx = Gfx::new();
        let card = Rect::new(6.0, 6.0, 200.0, 106.0);
        assert_eq!(card_content(card), Rect::new(18.0, 18.0, 176.0, 82.0));
        assert_eq!(card_content(Rect::default()), Rect::default());
        let rows = [
            [255, 0, 0, 255],
            [32, 80, 144, 255],
            [32, 80, 144, 255],
            [255, 0, 0, 255],
        ];
        let mut picture = avatar_picture(
            Image::new(4, 2, rows.repeat(2).into_iter().flatten().collect()).unwrap(),
        )
        .unwrap();
        assert_eq!(picture.size(), (2, 2));
        let mut damaged = Image::new(1, 1, vec![0; 4]).unwrap();
        damaged.rgba.clear();
        assert!(avatar_picture(damaged).is_none());
        let mut square = avatar_picture(Image::new(1, 1, vec![0; 4]).unwrap()).unwrap();
        assert_eq!(square.size(), (1, 1));
        for pal in PALETTES {
            for scale in [1.0, 1.5] {
                let mut bmp = Bitmap::new(330, 180);
                bmp.clear(pal.page);
                let s = |logical: f32| (logical * scale).round() as usize;
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                let width = badge_width(&mut p, Badge::Count(12_345));
                assert!(width > badge_width(&mut p, Badge::Count(0)));
                assert_eq!(Badge::Count(12_345).text(), "12,345");
                draw_card(&mut p, &pal, card, true);
                draw_badge(
                    &mut p,
                    &pal,
                    Rect::new(20.0, 18.0, 68.0, BADGE_H),
                    Badge::Label("New"),
                    false,
                );
                draw_badge(
                    &mut p,
                    &pal,
                    Rect::new(100.0, 18.0, width, BADGE_H),
                    Badge::Count(12_345),
                    true,
                );
                draw_divider(
                    &mut p,
                    &pal,
                    Rect::new(20.0, 44.0, 160.0, 8.0),
                    Axis::Horizontal,
                );
                draw_divider(
                    &mut p,
                    &pal,
                    Rect::new(90.0, 56.0, 8.0, 44.0),
                    Axis::Vertical,
                );
                draw_avatar(
                    &mut p,
                    &pal,
                    Rect::new(20.0, 56.0, 64.0, 40.0),
                    Avatar::Initials("KT"),
                );
                draw_avatar(
                    &mut p,
                    &pal,
                    Rect::new(106.0, 56.0, 40.0, 40.0),
                    Avatar::Picture(&mut picture),
                );
                draw_avatar(&mut p, &pal, Rect::default(), Avatar::Picture(&mut square));
                assert_eq!(pixel(&bmp, s(106.0), s(6.0)), pal.line);
                assert_eq!(pixel(&bmp, s(192.0), s(82.0)), pal.pane);
                assert_eq!(pixel(&bmp, s(27.0), s(28.0)), pal.field);
                assert_eq!(pixel(&bmp, s(105.0), s(29.0)), pal.accent);
                assert_eq!(
                    (s(44.0)..s(52.0))
                        .filter(|&y| pixel(&bmp, s(160.0), y) == pal.line)
                        .count(),
                    1
                );
                assert_eq!(
                    (s(90.0)..s(98.0))
                        .filter(|&x| pixel(&bmp, x, s(84.0)) == pal.line)
                        .count(),
                    1
                );
                assert_eq!(pixel(&bmp, s(32.0), s(56.0)), pal.pane);
                assert_eq!(pixel(&bmp, s(52.0), s(60.0)), pal.accent);
                assert_eq!(pixel(&bmp, s(106.0), s(56.0)), pal.pane);
                assert_eq!(pixel(&bmp, s(126.0), s(76.0)), [32, 80, 144]);
            }
        }
    }
}
