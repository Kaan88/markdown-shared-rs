//! The paint list a layout pass produces, the per-block cache entry that keeps it between frames,
//! and the raster step that draws a paint list into a bitmap.

use super::Code;
use super::hit::{FloatBox, ImageHitBox, LineGeom, SourceBox, TaskBox};
use super::pager::Pager;
use super::{Rendered, Slice};
use crate::bitmap::Bitmap;
use crate::text::{Brush, TextEngine};
use crate::theme::Color;
use parley::Layout;
use std::rc::Rc;

#[derive(Clone)]
pub(super) enum Paint {
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        color: Color,
    },
    Line {
        a: (f32, f32),
        b: (f32, f32),
        thickness: f32,
        color: Color,
    },
    Text {
        layout: Rc<Layout<Brush>>,
        x: f32,
        y: f32,
    },
    Image {
        index: u32,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    },
}

impl Paint {
    pub(super) fn shift(&mut self, dy: f32) {
        match self {
            Paint::Rect { y, .. } => *y += dy,
            Paint::Line { a, b, .. } => {
                a.1 += dy;
                b.1 += dy;
            }
            Paint::Text { y, .. } => *y += dy,
            Paint::Image { y, .. } => *y += dy,
        }
    }
}

/// Everything a top-level block keeps for later frames: what to paint and where its text is,
/// relative to the whole row above the block's top.
///
/// Layout rounds rules, chips and underlines to whole rows of the page, so paints made for a top
/// at one fraction of a row are only right at that fraction: shifted by a fractional amount they
/// would straddle two rows and blur. `phase` is that fraction; the paints are reused while the
/// block's top keeps it, and the block is measured again when a correction above changes it.
#[derive(Clone, Default)]
pub(super) struct CachedBlock {
    pub(super) paints: Vec<Paint>,
    pub(super) lines: Vec<LineGeom>,
    /// The formulas and diagrams drawn in the block.
    pub(super) sources: Vec<SourceBox>,
    /// The pictures drawn inline in the block, with their store ids.
    pub(super) images: Vec<ImageHitBox>,
    /// The task-list boxes drawn in the block.
    pub(super) tasks: Vec<TaskBox>,
    /// The code boxes drawn in the block.
    pub(super) codes: Vec<Code>,
    /// The floated images the block draws.
    pub(super) floats: Vec<FloatBox>,
    pub(super) phase: f32,
}

impl CachedBlock {
    /// Whether the paints fit a block whose top is at `y`.
    pub(super) fn fits(&self, y: f32) -> bool {
        (y - y.floor()).to_bits() == self.phase.to_bits()
    }
}

/// Copies an opaque image the size of its box to `(left, top)`: an animation frame the worker
/// already scaled, so putting it up is a row copy and not a filter.
fn copy_opaque(frame: &mut Bitmap, image: &crate::image::DecodedImage, left: i32, top: i32) {
    let (Ok(width), Ok(height)) = (i32::try_from(image.width), i32::try_from(image.height)) else {
        return;
    };
    let (c0, c1) = (
        left.saturating_neg().max(0),
        (frame.width as i32).saturating_sub(left).min(width),
    );
    let (r0, r1) = (
        top.saturating_neg().max(0),
        (frame.height as i32).saturating_sub(top).min(height),
    );
    let source_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|area| area.checked_mul(4));
    if c0 >= c1 || r0 >= r1 || source_len.is_none_or(|len| image.rgba.len() < len) {
        return;
    }
    let count = (c1 - c0) as usize * 4;
    for row in r0..r1 {
        let from = (row as usize * width as usize + c0 as usize) * 4;
        let to = ((top + row) as usize * frame.width as usize + (left + c0) as usize) * 4;
        let (Some(source), Some(target)) = (
            image.rgba.get(from..from + count),
            frame.pixels.get_mut(to..to + count),
        ) else {
            return;
        };
        // RGBA to the bitmap's BGRA.
        for (out, pixel) in target
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(source.as_chunks::<4>().0)
        {
            out[0] = pixel[2];
            out[1] = pixel[1];
            out[2] = pixel[0];
            out[3] = 255;
        }
    }
}

impl<'a, 'b> Pager<'a, 'b> {
    pub(super) fn finish(mut self, engine: &mut TextEngine) -> Rendered {
        let content_height = self.y + self.px(24.0);
        let (width, height) = super::frame::raster_size(
            self.width as u32,
            content_height.min(self.max_y).ceil() as u32,
        );
        let mut frame = Bitmap::new(width, height);
        frame.clear(self.theme.bg);
        let stats = self.draw(&mut frame, 0.0, engine);
        Rendered {
            bitmap: frame,
            content_height,
            blocks: self.blocks,
            stats,
        }
    }

    pub(super) fn finish_slice(
        mut self,
        top: f32,
        height: f32,
        total_height: f32,
        engine: &mut TextEngine,
    ) -> Slice {
        let (width, rows) = super::frame::raster_size(self.width as u32, height.ceil() as u32);
        let mut frame = Bitmap::new(width, rows);
        frame.clear(self.theme.bg);
        let stats = self.draw(&mut frame, top, engine);
        Slice {
            bitmap: frame,
            top,
            total_height,
            stats,
        }
    }

    pub(super) fn draw(
        &mut self,
        frame: &mut Bitmap,
        shift: f32,
        engine: &mut TextEngine,
    ) -> crate::text::CacheStats {
        for paint in self.paints.drain(..) {
            match paint {
                Paint::Rect {
                    x,
                    y,
                    w,
                    h,
                    radius,
                    color,
                } => frame.rrect(x, y - shift, w, h, radius, color),
                Paint::Line {
                    a,
                    b,
                    thickness,
                    color,
                } => frame.line((a.0, a.1 - shift), (b.0, b.1 - shift), thickness, color),
                Paint::Text { layout, x, y } => engine.draw_layout(frame, &layout, x, y - shift),
                Paint::Image { index, x, y, w, h } => {
                    let row = y.round() - shift;
                    if self.viewport_images_only
                        && (row >= frame.height as f32 || row + h.ceil() <= 0.0)
                    {
                        continue;
                    }
                    if let Some((image, fitted)) = self.store.pixels_at(index, w, h) {
                        // Snapped to a page row before the shift: the bitmap rounds half away
                        // from zero, so an image whose top sits on a half row above a band's
                        // first row would otherwise land a row off from the whole-page draw.
                        let y = row;
                        if fitted {
                            copy_opaque(frame, &image, x.round() as i32, y.round() as i32);
                            continue;
                        }
                        frame.image(&image.rgba, image.width, image.height, x, y, w, h);
                    }
                }
            }
        }
        engine.stats
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::DecodedImage;

    #[test]
    fn a_fitted_animation_at_the_smallest_integer_coordinate_is_clipped() {
        let mut frame = Bitmap::new(2, 2);
        let image = DecodedImage {
            width: 1,
            height: 1,
            baseline: 1,
            rgba: vec![255; 4],
        };
        copy_opaque(&mut frame, &image, i32::MIN, 0);
        copy_opaque(&mut frame, &image, 0, i32::MIN);
        assert_eq!(frame.pixels, vec![0; 16]);
    }

    #[test]
    fn a_fitted_frame_with_more_claimed_pixels_than_bytes_is_skipped() {
        let mut frame = Bitmap::new(2, 2);
        let image = DecodedImage {
            width: 1 << 30,
            height: 1,
            baseline: 1,
            rgba: vec![255; 4],
        };
        copy_opaque(&mut frame, &image, 0, 0);
        assert_eq!(frame.pixels, vec![0; 16]);
    }
}
