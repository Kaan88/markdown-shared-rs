//! Text measurements shared by painting and input. No pixels are drawn.

use super::{Brush, Face, Gfx, PARAGRAPH_LINE, Painter, Rgb, Wrap};
use parley::Layout;
use std::rc::Rc;

impl Gfx {
    pub(crate) fn field_layout(
        &mut self,
        face: Face,
        size: f32,
        text: &str,
        scale: f32,
        ink: Rgb,
        secret: bool,
    ) -> Rc<Layout<Brush>> {
        if secret {
            return self.shape_layout(
                face,
                size * scale,
                ink,
                0.0,
                text,
                Wrap::Words,
                PARAGRAPH_LINE,
                parley::BaseDirection::Auto,
                true,
            );
        }
        self.layout(face, size * scale, ink, 0.0, text)
    }
    /// The layout of one paragraph of [`crate::textarea`]: shaped at `size * scale` device px
    /// with the paragraph line height (`line` times the size, 1.45 unless the area sets another, the same for every line, so a
    /// paragraph of `n` visual lines is `n` lines tall), broken at `wrap` logical px, words that
    /// do not fit broken between clusters ([`Wrap::Anywhere`]); `None` never breaks. Black
    /// brush: the caller draws it in its colour with [`Painter::draw_layout_tinted`]. It shares
    /// the cache of every other label, so a paragraph drawn twice is shaped once.
    pub(crate) fn area_layout_lined(
        &mut self,
        face: Face,
        size: f32,
        scale: f32,
        wrap: Option<f32>,
        text: &str,
        line: f32,
    ) -> Rc<Layout<Brush>> {
        // A very wide column gives the paragraph line height with no break: `layout_wrapped`
        // sets that height only for a wrapped layout.
        let width = match wrap {
            Some(w) => (w * scale).max(1.0),
            None => 1.0e9,
        };
        self.layout_lined(
            face,
            size * scale,
            [0; 3],
            width,
            text,
            Wrap::Anywhere,
            line,
            parley::BaseDirection::Auto,
        )
    }

    /// The layout [`Painter::paragraph_wrapped`] draws: `size` and `width` in device px, in
    /// the cache every other label shares. For a caller that needs the layout itself.
    pub(crate) fn block_layout(
        &mut self,
        face: Face,
        size: f32,
        ink: Rgb,
        width: f32,
        text: &str,
        wrap: Wrap,
    ) -> Rc<Layout<Brush>> {
        self.layout_wrapped(face, size, ink, width, text, wrap)
    }

    /// A neutral wrapped slice with the enclosing paragraph's base direction.
    pub(crate) fn window_layout(
        &mut self,
        face: Face,
        size: f32,
        width: f32,
        text: &str,
        direction: parley::BaseDirection,
    ) -> Rc<Layout<Brush>> {
        self.layout_lined(
            face,
            size,
            [0; 3],
            width,
            text,
            Wrap::Anywhere,
            super::PARAGRAPH_LINE,
            direction,
        )
    }

    pub(crate) fn measure_at(&mut self, face: Face, size: f32, text: &str, scale: f32) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        self.layout(face, size * scale, [0, 0, 0], 0.0, text)
            .width()
            / scale
    }

    pub(crate) fn caret_stops_at(
        &mut self,
        face: Face,
        size: f32,
        text: &str,
        scale: f32,
    ) -> Vec<f32> {
        self.caret_stops_impl(face, size, text, scale, false)
    }

    fn caret_stops_impl(
        &mut self,
        face: Face,
        size: f32,
        text: &str,
        scale: f32,
        protected: bool,
    ) -> Vec<f32> {
        if text.is_empty() {
            return vec![0.0];
        }
        let layout = self.field_layout(face, size, text, scale, [0; 3], protected);
        // Runs arrive in visual order. Record their edges by byte, then return them in the
        // character order the field uses. At a bidi boundary prefer the following cluster.
        let mut xs = vec![0.0; text.len() + 1];
        for line in layout.lines() {
            let metrics = line.metrics();
            let mut x = metrics.offset + metrics.inline_min_coord;
            for run in line.runs() {
                let mut left = x;
                for cluster in run.visual_clusters() {
                    let bytes = cluster.text_range();
                    let right = left + cluster.advance();
                    let (start, end) = if run.is_rtl() {
                        (right, left)
                    } else {
                        (left, right)
                    };
                    if bytes.end == text.len() {
                        xs[bytes.end] = end / scale;
                    }
                    // A combining mark or a joined emoji has no caret edge of its own.
                    xs[bytes].fill(start / scale);
                    left = right;
                }
                x += run.advance();
            }
        }
        text.char_indices()
            .map(|(b, _)| xs[b])
            .chain([xs[text.len()]])
            .collect()
    }
}

impl Painter<'_> {
    pub(crate) fn protected_caret_stops(&mut self, face: Face, size: f32, text: &str) -> Vec<f32> {
        self.gfx
            .caret_stops_impl(face, size, text, self.scale, true)
    }

    /// The height and line count of a paragraph, without building the per-line caret stops.
    pub(crate) fn paragraph_metrics_wrapped(
        &mut self,
        face: Face,
        size: f32,
        w: f32,
        text: &str,
        wrap: Wrap,
    ) -> (f32, usize) {
        if text.is_empty() {
            return (0.0, 0);
        }
        // The same width as `paragraph_wrapped`, so measurement agrees with drawing.
        let width = (w * self.scale).max(1.0);
        let layout = self
            .gfx
            .layout_wrapped(face, size * self.scale, [0, 0, 0], width, text, wrap);
        (layout.height() / self.scale, layout.len())
    }

    pub(crate) fn field_layout(
        &mut self,
        face: Face,
        size: f32,
        text: &str,
        ink: Rgb,
        secret: bool,
    ) -> (Rc<Layout<Brush>>, f32) {
        (
            self.gfx
                .field_layout(face, size, text, self.scale, ink, secret),
            self.scale,
        )
    }

    /// Draws a layout from [`Gfx::area_layout_lined`] with its top left at `(x, y)` logical px, every
    /// glyph in `rgb`, honouring the clip and the offset.
    pub(crate) fn draw_layout_tinted(&mut self, layout: &Layout<Brush>, x: f32, y: f32, rgb: Rgb) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        let dx = (x * self.scale).round() + self.origin.0 as f32;
        let dy = (y * self.scale).round() + self.origin.1 as f32;
        self.gfx
            .engine
            .draw_layout_clipped_tinted(self.bmp, layout, dx, dy, self.clip, rgb);
    }

    /// The clip in force, `(left, top, right, bottom)` in device px of the bitmap: for a
    /// caller that draws only what can show.
    pub(crate) fn clip_dev(&self) -> (i32, i32, i32, i32) {
        self.clip
    }

    /// [`paint_field_layout`](Self::paint_field_layout) with every glyph in `rgb`.
    pub(crate) fn paint_field_layout_tinted(
        &mut self,
        layout: &Layout<Brush>,
        x: f32,
        cy: f32,
        rgb: Rgb,
    ) {
        let y = (cy * self.scale - layout.height() / 2.0).round();
        let dx = (x * self.scale).round() + self.origin.0 as f32;
        let dy = y + self.origin.1 as f32;
        self.gfx
            .engine
            .draw_layout_clipped_tinted(self.bmp, layout, dx, dy, self.clip, rgb);
    }

    pub(crate) fn paint_field_layout(&mut self, layout: &Layout<Brush>, x: f32, cy: f32) {
        let y = (cy * self.scale - layout.height() / 2.0).round();
        self.draw_layout(layout, (x * self.scale).round(), y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caret_stops_for_a_paste_use_one_layout_including_cluster_interiors() {
        let mut gfx = Gfx::new();
        let text = "a\u{301}b".repeat(512);
        let stops = gfx.caret_stops_at(Face::Ui, 14.0, &text, 1.5);
        assert_eq!(gfx.cached_layouts(), 1);
        assert_eq!(stops.len(), text.chars().count() + 1);
        assert_eq!(stops[0], 0.0);
        assert_eq!(stops[0], stops[1]); // No independent edge for the combining accent.
        assert!(stops[2] > stops[1]);
        let width = gfx.measure_at(Face::Ui, 14.0, &text, 1.5);
        assert!((stops.last().unwrap() - width).abs() < 0.1);
        let rtl = gfx.caret_stops_at(Face::Ui, 14.0, "אב", 1.5);
        assert!(rtl[0] > rtl[1] && rtl[1] > rtl[2]);
        assert_eq!(gfx.caret_stops_at(Face::Ui, 14.0, "", 1.5), [0.0]);
    }
}
