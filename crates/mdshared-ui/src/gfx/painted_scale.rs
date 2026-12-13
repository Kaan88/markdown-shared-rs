//! The picture painter's separable filter. Weights are described by their endpoints
//! and evaluated as needed. A fixed-width strip holds one horizontal row plus its
//! vertical sum, so a large source never makes a large intermediate raster.

const TILE: usize = 128;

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
                for i in first..end {
                    let overlap = hi.min(i as f64 + 1.0) - lo.max(i as f64);
                    sample(i, (overlap / (hi - lo)).max(0.0) as f32);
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
}

pub(super) struct Scaled<'a> {
    pixels: &'a [[u8; 4]],
    source: (u32, u32),
    draw: (i32, i32),
    x: std::ops::Range<i32>,
    y: std::ops::Range<i32>,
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
        })
    }

    pub(super) fn visit(&self, mut emit: impl FnMut(usize, usize, &[[f32; 4]])) {
        let (sw, sh) = self.source;
        let (dx, dy) = self.draw;
        let x_ratio = f64::from(sw) / f64::from(dx);
        let y_ratio = f64::from(sh) / f64::from(dy);
        for start in self.x.clone().step_by(TILE) {
            let count = (self.x.end - start).min(TILE as i32) as usize;
            let cols: [Taps; TILE] =
                std::array::from_fn(|i| Taps::new(start + i.min(count - 1) as i32, x_ratio, sw));
            // Bilinear rows can share both source rows. Two buffers keep that pair alive.
            let mut cached = [None; 2];
            let mut across = [[[0.0; 4]; TILE]; 2];
            let mut sum = [[0.0; 4]; TILE];
            for (r, row) in self.y.clone().enumerate() {
                sum[..count].fill([0.0; 4]);
                Taps::new(row, y_ratio, sh).samples(|sy, wy| {
                    let slot = sy % 2;
                    if cached[slot] != Some(sy) {
                        cached[slot] = Some(sy);
                        let stride = sw as usize;
                        let line = &self.pixels[sy * stride..(sy + 1) * stride];
                        for (px, col) in across[slot][..count].iter_mut().zip(&cols) {
                            let mut sum = [0.0; 4];
                            col.samples(|sx, wx| {
                                let [r, g, b, a] = line[sx].map(f32::from);
                                let a = a / 255.0 * wx;
                                sum[0] += r * a;
                                sum[1] += g * a;
                                sum[2] += b * a;
                                sum[3] += a;
                            });
                            *px = sum;
                        }
                    }
                    for (px, across) in sum[..count].iter_mut().zip(&across[slot]) {
                        for (p, s) in px.iter_mut().zip(across) {
                            *p += s * wy;
                        }
                    }
                });
                emit((start - self.x.start) as usize, r, &sum[..count]);
            }
        }
    }
}
