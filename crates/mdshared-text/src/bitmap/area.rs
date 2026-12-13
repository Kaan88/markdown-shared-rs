//! Integer area sampling for the framebuffer. The caller supplies a validated source
//! and the clipped framebuffer owns the output. No table grows with the source.

use super::{Bitmap, visible_cells};

const TILE: usize = 128;

#[derive(Clone, Copy, Default)]
struct Footprint {
    first: usize,
    end: usize,
    first_weight: u64,
    last_weight: u64,
}

impl Footprint {
    fn new(cell: i32, draw: i32, source: u32) -> Self {
        let ratio = f64::from(source) / f64::from(draw);
        let lo = f64::from(cell) * ratio;
        let hi = (f64::from(cell + 1) * ratio).min(f64::from(source));
        let first = lo.floor() as usize;
        let end = hi.ceil() as usize;
        if end <= first {
            return Self::default();
        }
        let weight =
            |i: usize| ((hi.min(i as f64 + 1.0) - lo.max(i as f64)) * 256.0).round() as u64;
        Self {
            first,
            end,
            first_weight: weight(first),
            last_weight: if end - first > 1 { weight(end - 1) } else { 0 },
        }
    }

    fn total(self) -> u64 {
        self.first_weight
            + self.last_weight
            + (self.end - self.first).saturating_sub(2) as u64 * 256
    }

    fn samples(self) -> impl Iterator<Item = (usize, u64)> {
        (self.first..self.end).map(move |s| {
            let weight = if s == self.first {
                self.first_weight
            } else if s + 1 == self.end {
                self.last_weight
            } else {
                256
            };
            (s, weight)
        })
    }
}

fn vertical_first(source: (u32, u32), size: (i32, i32)) -> bool {
    u64::from(source.1) * size.0 as u64 > u64::from(source.0) * size.1 as u64
}

pub(super) fn draw(
    frame: &mut Bitmap,
    rgba: &[u8],
    source: (u32, u32),
    origin: (i32, i32),
    size: (i32, i32),
) {
    let (x0, x1) = visible_cells(origin.0, size.0, frame.width as i32);
    let (y0, y1) = visible_cells(origin.1, size.1, frame.height as i32);
    let frame_stride = frame.width as usize;
    let source_stride = source.0 as usize;
    let pixels = rgba.as_chunks::<4>().0;
    let dst = frame.pixels.as_chunks_mut::<4>().0;
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let sample = |x, y| pixels[y * source_stride + x];
    let mut blend = |x, y, sum: [u64; 4], weight| {
        let pixel = &mut dst[(origin.1 + y) as usize * frame_stride + (origin.0 + x) as usize];
        let scale = 1.0 / (255.0 * weight as f64);
        let inverse = 1.0 - (sum[3] as f64 * scale).min(1.0);
        for c in 0..3 {
            let value = sum[2 - c] as f64 * scale + f64::from(pixel[c]) * inverse;
            pixel[c] = (value + 0.5).min(255.0) as u8;
        }
    };
    // The more strongly reduced axis comes first. Integer sums commute without rounding
    // between passes, so changing the order does not change a byte of the result.
    if vertical_first(source, size) {
        passes(
            y0..y1,
            x0..x1,
            (source.1, source.0),
            (size.1, size.0),
            |y, x| sample(x, y),
            |y, x, sum, weight| blend(x, y, sum, weight),
        );
    } else {
        passes(x0..x1, y0..y1, source, size, sample, blend);
    }
}

fn passes(
    across: std::ops::Range<i32>,
    down: std::ops::Range<i32>,
    source: (u32, u32),
    size: (i32, i32),
    mut sample: impl FnMut(usize, usize) -> [u8; 4],
    mut output: impl FnMut(i32, i32, [u64; 4], u64),
) {
    for start in (across.start..across.end).step_by(TILE) {
        let count = (across.end - start).min(TILE as i32) as usize;
        let mut cols = [Footprint::default(); TILE];
        for (i, col) in cols[..count].iter_mut().enumerate() {
            *col = Footprint::new(start + i as i32, size.0, source.0);
        }
        let mut across_sum = [[0u64; 4]; TILE];
        let mut sum = [[0u64; 4]; TILE];
        let mut last_row = None;
        for row in down.clone() {
            sum[..count].fill([0; 4]);
            let rows = Footprint::new(row, size.1, source.1);
            for (sy, wy) in rows.samples().filter(|&(_, w)| w > 0) {
                // Consecutive destination rows share at most one source row. Keep that row
                // while writing all the rows it contributes to, even at extreme enlargement.
                if last_row != Some(sy) {
                    last_row = Some(sy);
                    for (result, col) in across_sum[..count].iter_mut().zip(&cols) {
                        let mut h = [0; 4];
                        for (sx, wx) in col.samples().filter(|&(_, w)| w > 0) {
                            let [r, g, b, a] = sample(sx, sy).map(u64::from);
                            let a = a * wx;
                            h[0] += r * a;
                            h[1] += g * a;
                            h[2] += b * a;
                            h[3] += a;
                        }
                        *result = h;
                    }
                }
                for (sum, across) in sum[..count].iter_mut().zip(&across_sum) {
                    for (s, h) in sum.iter_mut().zip(across) {
                        *s += h * wy;
                    }
                }
            }
            for (i, (&sum, col)) in sum[..count].iter().zip(&cols).enumerate() {
                let weight = col.total() * rows.total();
                if sum[3] != 0 && weight != 0 {
                    output(start + i as i32, row, sum, weight);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strongly_shrunk_axis_is_filtered_first() {
        assert!(vertical_first((2, 20_000), (5000, 1)));
        assert!(!vertical_first((20_000, 2), (1, 5000)));
    }

    #[test]
    fn enlarging_the_second_axis_reuses_the_first_pass() {
        let mut reads = 0;
        let mut cells = 0;
        passes(
            0..1,
            0..400,
            (1000, 2),
            (1, 400),
            |_, _| {
                reads += 1;
                [10, 20, 30, 255]
            },
            |_, _, _, _| cells += 1,
        );
        assert_eq!(reads, 2000);
        assert_eq!(cells, 400);
    }

    #[test]
    fn either_pass_order_matches_the_integer_box_filter_pixel_for_pixel() {
        for size in [(7, 37), (45, 8), (7, 9)] {
            matches_reference((37, 31), size, size, (0, 0));
        }
    }

    #[test]
    fn a_horizontal_first_draw_paints_the_partial_strip_after_clipping() {
        assert!(!vertical_first((291, 13), (135, 19)));
        matches_reference((291, 13), (135, 19), (131, 14), (-2, -1));
    }

    #[test]
    fn a_vertical_first_draw_paints_the_partial_strip_after_clipping() {
        assert!(vertical_first((13, 291), (19, 135)));
        matches_reference((13, 291), (19, 135), (14, 131), (-1, -2));
    }

    fn matches_reference(
        source: (u32, u32),
        (w, h): (u32, u32),
        (width, height): (u32, u32),
        (left, top): (i32, i32),
    ) {
        let rgba: Vec<u8> = (0..source.0 * source.1)
            .flat_map(|i| [i as u8, (i * 3) as u8, (i * 11) as u8, (i * 7) as u8])
            .collect();
        let colour = [223, 181, 131];
        let mut frame = Bitmap::new(width, height);
        frame.clear(colour);
        let mut expected = frame.clone();
        let weight = |cell: u32, size: u32, source: u32, i: u32| {
            let ratio = f64::from(source) / f64::from(size);
            let lo = f64::from(cell) * ratio;
            let hi = (f64::from(cell + 1) * ratio).min(f64::from(source));
            ((hi.min(f64::from(i) + 1.0) - lo.max(f64::from(i))) * 256.0).round() as u64
        };
        for y in 0..height {
            for x in 0..width {
                let cell_x = (x as i32 - left) as u32;
                let cell_y = (y as i32 - top) as u32;
                let (mut total, mut sum) = (0, [0; 4]);
                for sy in 0..source.1 {
                    for sx in 0..source.0 {
                        let weight =
                            weight(cell_x, w, source.0, sx) * weight(cell_y, h, source.1, sy);
                        total += weight;
                        let [r, g, b, a] =
                            rgba.as_chunks::<4>().0[(sy * source.0 + sx) as usize].map(u64::from);
                        for (sum, value) in sum.iter_mut().zip([b * a, g * a, r * a, a]) {
                            *sum += value * weight;
                        }
                    }
                }
                let scale = 1.0 / (255.0 * total as f64);
                let keep = 1.0 - (sum[3] as f64 * scale).min(1.0);
                let px = &mut expected.pixels.as_chunks_mut::<4>().0[(y * width + x) as usize];
                for (c, d) in px[..3].iter_mut().enumerate() {
                    *d = (sum[c] as f64 * scale + f64::from(*d) * keep + 0.5).min(255.0) as u8;
                }
            }
        }
        frame.image(
            &rgba,
            source.0,
            source.1,
            left as f32,
            top as f32,
            w as f32,
            h as f32,
        );
        assert_eq!(frame.pixels, expected.pixels, "{w} by {h}");
    }
}
