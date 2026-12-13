//! The picture painter's separable filter. Weights are described by their endpoints
//! and evaluated as needed. The first pass works in strips along the cheaper axis.

const TILE: usize = 128;

#[derive(Clone, Copy, PartialEq)]
enum Taps {
    Area {
        first: usize,
        end: usize,
        lo: f64,
        hi: f64,
    },
    Neighbours {
        first: usize,
        last_weight: f32,
    },
}

impl Taps {
    fn new(cell: i32, ratio: f64, len: u32) -> Self {
        if ratio > 1.0 {
            let lo = f64::from(cell) * ratio;
            let hi = (f64::from(cell + 1) * ratio).min(f64::from(len));
            let first = (lo.floor() as usize).min(len as usize - 1);
            let end = hi.ceil() as usize;
            if end > first {
                return Self::Area { first, end, lo, hi };
            }
            return Self::Neighbours {
                first,
                last_weight: 0.0,
            };
        }
        let at = ((f64::from(cell) + 0.5) * ratio - 0.5).clamp(0.0, f64::from(len) - 1.0);
        let first = at.floor() as usize;
        let last_weight = if first + 1 < len as usize {
            (at - first as f64) as f32
        } else {
            0.0
        };
        Self::Neighbours { first, last_weight }
    }

    fn samples(&self, mut sample: impl FnMut(usize, f32)) {
        match *self {
            Self::Area { first, end, lo, hi } => {
                let edge = |i| {
                    let overlap = hi.min(i as f64 + 1.0) - lo.max(i as f64);
                    (overlap / (hi - lo)).max(0.0) as f32
                };
                sample(first, edge(first));
                if end > first + 1 {
                    let whole = (1.0 / (hi - lo)) as f32;
                    for i in first + 1..end - 1 {
                        sample(i, whole);
                    }
                    sample(end - 1, edge(end - 1));
                }
            }
            Self::Neighbours { first, last_weight } => {
                sample(first, 1.0 - last_weight);
                if last_weight > 0.0 {
                    sample(first + 1, last_weight);
                }
            }
        }
    }

    fn span(self) -> std::ops::Range<usize> {
        match self {
            Self::Area { first, end, .. } => first..end,
            Self::Neighbours { first, last_weight } => {
                first..first + 1 + usize::from(last_weight > 0.0)
            }
        }
    }
}

fn add_pixel(sum: &mut [f32; 4], pixel: [u8; 4], weight: f32) {
    let [r, g, b, a] = pixel.map(f32::from);
    let a = a / 255.0 * weight;
    sum[0] += r * a;
    sum[1] += g * a;
    sum[2] += b * a;
    sum[3] += a;
}

#[derive(Clone, Copy, Default)]
struct Column {
    exact: [f32; 4],
    sum: [f64; 4],
    error: [f64; 4],
}

impl Column {
    fn sample(rows: Taps, mut pixel: impl FnMut(usize) -> [u8; 4]) -> Self {
        let mut col = Self::default();
        rows.samples(|y, weight| {
            let [r, g, b, a] = pixel(y).map(f32::from);
            let alpha = a / 255.0;
            for (channel, value) in [r, g, b, 1.0].into_iter().enumerate() {
                col.exact[channel] += (value * alpha) * weight;
                col.sum[channel] += f64::from(value) * f64::from(alpha) * f64::from(weight);
                col.error[channel] += col.sum[channel];
            }
        });
        // The old order rounds up to four times to form a row contribution. In
        // the vertical sum each addition rounds by at most half an ulp of its
        // prefix. The sum of the prefixes also interpolates between columns.
        let unit = f64::from(f32::EPSILON) / 2.0;
        let growth = 1.0 - (rows.span().len() as f64 + 6.0) * unit;
        for (error, sum) in col.error.iter_mut().zip(col.sum) {
            *error = (*error + 6.0 * sum) * unit / growth.max(unit);
        }
        col
    }
}

pub(super) struct Bounds {
    low: [f32; 4],
    high: [f32; 4],
    exact: std::cell::Cell<Option<[f32; 4]>>,
}

impl Bounds {
    fn mix(first: Column, last: Column, f: f32) -> ([f32; 4], Self) {
        let (wx0, wx1) = (f64::from(1.0 - f), f64::from(f));
        let mut mean = [0.0; 4];
        let mut low = [0.0; 4];
        let mut high = [0.0; 4];
        for i in 0..4 {
            let sum = first.sum[i] * wx0 + last.sum[i] * wx1;
            let error = first.error[i] * wx0 + last.error[i] * wx1;
            mean[i] = sum as f32;
            low[i] = (sum - error).max(0.0) as f32;
            high[i] = (sum + error) as f32;
        }
        (
            mean,
            Self {
                low,
                high,
                exact: std::cell::Cell::new(None),
            },
        )
    }
}

pub(super) struct Scaled<'a> {
    pixels: &'a [[u8; 4]],
    source: (u32, u32),
    draw: (i32, i32),
    x: std::ops::Range<i32>,
    y: std::ops::Range<i32>,
    exact_reads: std::cell::Cell<u64>,
}

impl<'a> Scaled<'a> {
    pub(super) fn take(
        rgba: &'a [u8],
        source: (u32, u32),
        (x0, y0, x1, y1): (i32, i32, i32, i32),
        (vx0, vy0, vx1, vy1): (i32, i32, i32, i32),
    ) -> Option<Self> {
        let (width, height) = source;
        let len = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        let pixels = rgba.get(..len)?.as_chunks::<4>().0;
        let dw = x1.checked_sub(x0)?;
        let dh = y1.checked_sub(y0)?;
        if width == 0 || height == 0 || dw <= 0 || dh <= 0 || vx1 <= vx0 || vy1 <= vy0 {
            return None;
        }
        Some(Self {
            pixels,
            source,
            draw: (dw, dh),
            x: vx0 - x0..vx1 - x0,
            y: vy0 - y0..vy1 - y0,
            exact_reads: std::cell::Cell::new(0),
        })
    }

    pub(super) fn visit(&self, emit: impl FnMut(usize, usize, &[[f32; 4]], Option<&Bounds>)) {
        let stride = self.source.0 as usize;
        self.visit_with(|x, y| self.pixels[y * stride + x], emit);
    }

    /// The transposed sum can move across a byte's rounding boundary. Compare the
    /// byte conversion at both ends of its roundoff interval. Only a pixel whose
    /// bytes might change needs the original evaluation order.
    pub(super) fn rounded(
        &self,
        x: usize,
        y: usize,
        pixel: [f32; 4],
        bounds: Option<&Bounds>,
        bytes: impl Fn([f32; 4]) -> [u8; 4],
    ) -> [u8; 4] {
        let Some(bounds) = bounds else {
            return bytes(pixel);
        };
        let [lr, lg, lb, la] = bounds.low;
        let [hr, hg, hb, ha] = bounds.high;
        // RGB increases with premultiplied colour and decreases with alpha.
        // Dividing by alpha to recover straight colour is discontinuous at zero.
        if la > 0.0 || ha == 0.0 {
            let low = bytes([lr, lg, lb, ha]);
            if low == bytes([hr, hg, hb, la]) {
                return low;
            }
        }
        if let Some(pixel) = bounds.exact.get() {
            return bytes(pixel);
        }
        let (sw, sh) = self.source;
        let (dx, dy) = self.draw;
        let Taps::Neighbours { first, last_weight } =
            Taps::new(self.x.start + x as i32, f64::from(sw) / f64::from(dx), sw)
        else {
            unreachable!("interpolated columns")
        };
        let rows = Taps::new(self.y.start + y as i32, f64::from(sh) / f64::from(dy), sh);
        let pixel = self.exact_neighbours(rows, first, last_weight);
        bounds.exact.set(Some(pixel));
        bytes(pixel)
    }

    fn exact_neighbours(&self, rows: Taps, sx: usize, last_weight: f32) -> [f32; 4] {
        self.exact_reads.set(
            self.exact_reads
                .get()
                .saturating_add(2 * rows.span().len() as u64),
        );
        let stride = self.source.0 as usize;
        let mut sum = [0.0; 4];
        rows.samples(|sy, wy| {
            let at = sy * stride + sx;
            let mut line = [0.0; 4];
            add_pixel(&mut line, self.pixels[at], 1.0 - last_weight);
            add_pixel(&mut line, self.pixels[at + 1], last_weight);
            for (sum, line) in sum.iter_mut().zip(line) {
                *sum += line * wy;
            }
        });
        sum
    }

    fn visit_with(
        &self,
        sample: impl FnMut(usize, usize) -> [u8; 4],
        mut emit: impl FnMut(usize, usize, &[[f32; 4]], Option<&Bounds>),
    ) {
        self.exact_reads.set(0);
        let (sw, sh) = self.source;
        let (dx, dy) = self.draw;
        let x_ratio = f64::from(sw) / f64::from(dx);
        let y_ratio = f64::from(sh) / f64::from(dy);
        let x = |col| Taps::new(col, x_ratio, sw);
        let y = |row| Taps::new(row, y_ratio, sh);
        let left = x(self.x.start);
        let right = x(self.x.end - 1);
        let source_columns = right.span().end - left.span().start;
        let source_rows = y(self.y.end - 1).span().end - y(self.y.start).span().start;
        // A shrinking footprint can share one source row with its neighbour.
        let across_first = self.x.len() as u64 * source_rows as u64;
        let down_first = (2 * source_columns as u64)
            .saturating_mul(source_rows as u64 + self.y.len() as u64 - 1);
        if left == right {
            // Filter one column with the normal source-row cache, then broadcast.
            horizontal_pass(
                self.x.start..self.x.start + 1,
                self.y.clone(),
                x,
                y,
                sample,
                |_, r, pixels| {
                    let repeated = [pixels[0]; TILE];
                    for start in (0..self.x.len()).step_by(TILE) {
                        emit(
                            start,
                            r,
                            &repeated[..(self.x.len() - start).min(TILE)],
                            None,
                        );
                    }
                },
            );
        } else if x_ratio < 1.0 && y_ratio > 1.0 && down_first < across_first {
            // When columns multiply but rows shrink, filter each participating source
            // column once per strip of destination rows before mixing neighbours.
            vertical_pass(
                self.x.clone(),
                self.y.clone(),
                x,
                y,
                sample,
                emit,
                &self.exact_reads,
            );
        } else {
            horizontal_pass(
                self.x.clone(),
                self.y.clone(),
                x,
                y,
                sample,
                |x, y, strip| emit(x, y, strip, None),
            );
        }
    }
}

fn vertical_pass(
    x: std::ops::Range<i32>,
    y: std::ops::Range<i32>,
    horizontal: impl Fn(i32) -> Taps,
    vertical: impl Fn(i32) -> Taps,
    mut sample: impl FnMut(usize, usize) -> [u8; 4],
    mut emit: impl FnMut(usize, usize, &[[f32; 4]], Option<&Bounds>),
    exact_reads: &std::cell::Cell<u64>,
) {
    for start in y.clone().step_by(TILE) {
        let count = (y.end - start).min(TILE as i32) as usize;
        let rows: [Taps; TILE] = std::array::from_fn(|i| vertical(start + i.min(count - 1) as i32));
        let mut cached = [None; 2];
        let mut columns = [[Column::default(); TILE]; 2];
        let mut estimates: [([f32; 4], Option<Bounds>); TILE] =
            std::array::from_fn(|_| ([0.0; 4], None));
        let mut last = None;
        let mut first_reads = 0u64;
        let exact_start = exact_reads.get();
        let mut original_columns = 0u64;
        let source_rows = (rows[count - 1].span().end - rows[0].span().start) as u64;
        for (col, dest_x) in x.clone().enumerate() {
            let taps = horizontal(dest_x);
            original_columns += taps.span().len() as u64;
            if last != Some(taps) {
                last = Some(taps);
                let Taps::Neighbours { first, last_weight } = taps else {
                    unreachable!("enlargement")
                };
                for source_x in taps.span() {
                    let slot = source_x % 2;
                    if cached[slot] != Some(source_x) {
                        cached[slot] = Some(source_x);
                        for (out, rows) in
                            columns[slot][..count].iter_mut().zip(rows.iter().copied())
                        {
                            first_reads += rows.span().len() as u64;
                            *out = Column::sample(rows, |y| sample(source_x, y));
                        }
                    }
                }
                for (i, out) in estimates[..count].iter_mut().enumerate() {
                    let left = columns[first % 2][i];
                    *out = if last_weight == 0.0 {
                        (left.exact, None)
                    } else {
                        let right = columns[(first + 1) % 2][i];
                        let (pixel, bounds) = Bounds::mix(left, right, last_weight);
                        (pixel, Some(bounds))
                    };
                }
            }
            for (i, (pixel, bounds)) in estimates[..count].iter().enumerate() {
                emit(
                    col,
                    (start - y.start) as usize + i,
                    std::slice::from_ref(pixel),
                    bounds.as_ref(),
                );
            }
            // Compare both kinds of reads after each tile. The double-precision
            // first pass also tracks roundoff, so charge it twice. Finish the
            // unpainted rectangles in the original order when this stops paying.
            if ((col + 1).is_multiple_of(TILE) || dest_x + 1 == x.end)
                && first_reads
                    .saturating_mul(2)
                    .saturating_add(exact_reads.get() - exact_start)
                    >= original_columns.saturating_mul(source_rows)
            {
                let next_col = dest_x + 1;
                let next_row = start + count as i32;
                horizontal_pass(
                    next_col..x.end,
                    start..next_row,
                    &horizontal,
                    &vertical,
                    &mut sample,
                    |col, row, pixels| {
                        emit(
                            (next_col - x.start) as usize + col,
                            (start - y.start) as usize + row,
                            pixels,
                            None,
                        )
                    },
                );
                horizontal_pass(
                    x.clone(),
                    next_row..y.end,
                    horizontal,
                    vertical,
                    sample,
                    |col, row, pixels| emit(col, (next_row - y.start) as usize + row, pixels, None),
                );
                return;
            }
        }
    }
}

fn horizontal_pass(
    across: std::ops::Range<i32>,
    down: std::ops::Range<i32>,
    first: impl Fn(i32) -> Taps,
    second: impl Fn(i32) -> Taps,
    mut sample: impl FnMut(usize, usize) -> [u8; 4],
    mut emit: impl FnMut(usize, usize, &[[f32; 4]]),
) {
    for start in across.clone().step_by(TILE) {
        let count = (across.end - start).min(TILE as i32) as usize;
        let cols: [Taps; TILE] = std::array::from_fn(|i| first(start + i.min(count - 1) as i32));
        // Neighbouring footprints share one or both source lines. Two buffers hold the pair.
        let mut cached = [None; 2];
        let mut lines = [[[0.0; 4]; TILE]; 2];
        let mut sum = [[0.0; 4]; TILE];
        for (r, row) in down.clone().enumerate() {
            let footprint = second(row);
            sum[..count].fill([0.0; 4]);
            footprint.samples(|sy, wy| {
                let slot = sy % 2;
                if cached[slot] != Some(sy) {
                    cached[slot] = Some(sy);
                    for (px, &col) in lines[slot][..count].iter_mut().zip(&cols) {
                        let mut filtered = [0.0; 4];
                        col.samples(|sx, wx| add_pixel(&mut filtered, sample(sx, sy), wx));
                        *px = filtered;
                    }
                }
                for (px, line) in sum[..count].iter_mut().zip(&lines[slot]) {
                    for (p, s) in px.iter_mut().zip(line) {
                        *p += s * wy;
                    }
                }
            });
            emit((start - across.start) as usize, r, &sum[..count]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(width: u32, height: u32) -> Vec<u8> {
        let mut seed = 149u32;
        (0..width * height * 4)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 24) as u8
            })
            .collect()
    }

    fn straight([r, g, b, a]: [f32; 4]) -> [u8; 4] {
        let channel = |v: f32| if a > 0.0 { (v / a).round() as u8 } else { 0 };
        [
            channel(r),
            channel(g),
            channel(b),
            (a.min(1.0) * 255.0).round() as u8,
        ]
    }

    fn horizontal_first(scaled: &Scaled<'_>, x: i32, y: i32) -> [u8; 4] {
        let (sw, sh) = scaled.source;
        let cols = Taps::new(x, f64::from(sw) / f64::from(scaled.draw.0), sw);
        let rows = Taps::new(y, f64::from(sh) / f64::from(scaled.draw.1), sh);
        let mut sum = [0.0; 4];
        rows.samples(|sy, wy| {
            let mut line = [0.0; 4];
            cols.samples(|sx, wx| add_pixel(&mut line, scaled.pixels[sy * sw as usize + sx], wx));
            for (sum, line) in sum.iter_mut().zip(line) {
                *sum += line * wy;
            }
        });
        straight(sum)
    }

    #[test]
    fn a_stretched_column_reads_the_source_once_across_all_strips() {
        let rgba = pixels(1, 4000);
        let image = Scaled::take(&rgba, (1, 4000), (0, 0, 4500, 1), (0, 0, 4500, 1)).unwrap();
        let mut reads = 0;
        let mut drawn = 0;
        let expected = horizontal_first(&image, 0, 0);
        image.visit_with(
            |_, y| {
                reads += 1;
                image.pixels[y]
            },
            |_, _, strip, _| {
                drawn += strip.len();
                assert!(strip.iter().all(|&pixel| straight(pixel) == expected));
            },
        );
        assert_eq!((reads, drawn), (4000, 4500));
    }

    #[test]
    fn one_visible_column_reuses_the_horizontal_row_when_enlarging_vertically() {
        let rgba = pixels(4000, 1);
        let image = Scaled::take(&rgba, (4000, 1), (0, 0, 1, 4500), (0, 0, 1, 4500)).unwrap();
        let expected = horizontal_first(&image, 0, 0);
        let mut reads = 0;
        let mut drawn = 0;
        image.visit_with(
            |x, _| {
                reads += 1;
                image.pixels[x]
            },
            |_, _, strip, bounds| {
                assert!(bounds.is_none());
                assert_eq!(straight(strip[0]), expected);
                drawn += strip.len();
            },
        );
        assert_eq!((reads, image.exact_reads.get(), drawn), (4000, 0, 4500));
    }

    #[test]
    fn a_tile_that_costs_as_much_as_horizontal_filtering_ends_speculation() {
        let rgba = [1, 2, 3, 255].repeat(2048);
        let image = Scaled::take(&rgba, (2, 1024), (0, 0, 1026, 2), (300, 0, 700, 2)).unwrap();
        let alpha_is_opaque = |pixel: [f32; 4]| [0, 0, 0, u8::from(pixel[3] >= 1.0)];
        let mut reads = 0;
        let (mut speculative, mut original) = (0, 0);
        image.visit_with(
            |x, y| {
                reads += 1;
                image.pixels[y * 2 + x]
            },
            |x, y, strip, bounds| {
                if bounds.is_some() {
                    speculative += strip.len();
                } else {
                    original += strip.len();
                }
                for (i, &pixel) in strip.iter().enumerate() {
                    assert_eq!(
                        image.rounded(x + i, y, pixel, bounds, alpha_is_opaque),
                        [0, 0, 0, 1]
                    );
                }
            },
        );
        assert_eq!((speculative, original), (128 * 2, 272 * 2));
        assert_eq!(image.exact_reads.get(), 128 * 1024 * 2);
        assert_eq!(reads, (2 + 272 * 2) * 1024);
    }

    #[test]
    fn a_straight_colour_interval_crossing_zero_alpha_uses_the_exact_sum() {
        let rgba = [255, 0, 0, 1, 0, 0, 0, 0];
        let image = Scaled::take(&rgba, (2, 1), (0, 0, 4, 1), (0, 0, 4, 1)).unwrap();
        let bounds = Bounds {
            low: [0.0; 4],
            high: [1.0, 0.0, 0.0, 0.0019],
            exact: std::cell::Cell::new(None),
        };
        let expected = horizontal_first(&image, 2, 0);
        assert_eq!(expected, [255, 0, 0, 0]);
        assert_eq!(
            image.rounded(2, 0, [0.0; 4], Some(&bounds), straight),
            expected
        );
        assert_eq!(image.exact_reads.get(), 2);
    }

    #[test]
    fn shrinking_rows_first_reuses_columns_and_matches_the_horizontal_first_bytes() {
        let (sw, sh) = (3, 1537);
        let rgba = pixels(sw, sh);
        let image = Scaled::take(&rgba, (sw, sh), (0, 0, 311, 5), (13, 1, 297, 4)).unwrap();
        let mut reads = 0;
        let mut drawn = 0;
        image.visit_with(
            |x, y| {
                reads += 1;
                image.pixels[y * sw as usize + x]
            },
            |x, y, strip, transposed| {
                for (i, &pixel) in strip.iter().enumerate() {
                    let expected = horizontal_first(&image, (x + i) as i32 + 13, y as i32 + 1);
                    assert_eq!(
                        image.rounded(x + i, y, pixel, transposed, straight),
                        expected,
                        "{x}, {y}"
                    );
                    drawn += 1;
                }
            },
        );
        assert_eq!(drawn, 284 * 3);
        assert!(reads <= (sw * sh) as usize);
    }

    #[test]
    fn pixels_near_a_rounding_boundary_use_the_original_float_sum() {
        let rgba = pixels(3, 4000);
        let image = Scaled::take(&rgba, (3, 4000), (0, 0, 4500, 1), (0, 0, 4500, 1)).unwrap();
        let mut differs_without_correction = false;
        image.visit(|x, y, strip, transposed| {
            for (i, &pixel) in strip.iter().enumerate() {
                let expected = horizontal_first(&image, (x + i) as i32, y as i32);
                differs_without_correction |= straight(pixel) != expected;
                assert_eq!(
                    image.rounded(x + i, y, pixel, transposed, straight),
                    expected
                );
            }
        });
        assert!(differs_without_correction);
        assert!(image.exact_reads.get() > 0);
    }
}
