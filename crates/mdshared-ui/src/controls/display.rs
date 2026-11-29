//! Passive pieces for lists and dashboards: badges, cards, dividers and round avatars. The
//! caller owns the values, the rectangles and what goes in a card. Deliberately not here:
//! actions, focus, fetching pictures or a layout that keeps track of children.

use super::{button, sane};
use crate::gfx::{Face, Painter, Rect};
use crate::picture::Picture;
use crate::theme::Palette;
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

/// The logical height of a badge at its natural size.
pub const BADGE_H: f32 = 22.0;
const BADGE_TEXT: f32 = 11.0;
const BADGE_PAD: f32 = 8.0;

/// Measures the badge in the font it draws in, including padding and a minimum round size.
pub fn badge_width(p: &mut Painter, badge: Badge<'_>) -> f32 {
    (p.measure(Face::Semibold, BADGE_TEXT, &badge.text()) + 2.0 * BADGE_PAD)
        .ceil()
        .max(BADGE_H)
}

/// Draws a pill containing `badge` in `r`: accent and on-accent ink when `emphasized`, otherwise
/// the field with a line and normal text. A short or narrow badge clips its text to its box.
pub fn draw_badge(p: &mut Painter, pal: &Palette, r: Rect, badge: Badge<'_>, emphasized: bool) {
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
    p.text_center(Face::Semibold, BADGE_TEXT, r, &badge.text(), ink);
    p.restore(clip);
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
