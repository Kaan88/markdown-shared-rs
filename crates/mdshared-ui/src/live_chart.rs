//! A scrolling line for regularly sampled values such as transfer rates and meter readings.
//! The caller owns the samples (including any leaving the left edge), axes, colours and clock.
//! Draw one line per series. Missing measurements break the line; zero is a real value.
//! Deliberately not here: polling, units, labels, automatic ranges or a window timer.
//!
//! See the `live_chart` example for a frame halfway between two samples.
use crate::gfx::{Painter, Path, Rect, Rgb};
use std::time::{Duration, Instant};

const FRAME: Duration = Duration::from_millis(16);

/// One linear movement measured in sample intervals. Keep it until the last frame
/// has actually been painted, then drop it so an idle chart asks for no frames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scroll {
    from: f64,
    start: Instant,
    duration: Duration,
}

impl Scroll {
    /// Move the newest point from `from` intervals beyond the right edge to the edge.
    /// Add the previous offset to a new movement for an early reading. Invalid or
    /// nonpositive distances and zero or unrepresentable durations give no movement.
    pub fn new(start: Instant, duration: Duration, from: f64) -> Option<Self> {
        start.checked_add(duration)?;
        (from.is_finite() && from > 0. && !duration.is_zero()).then_some(Self {
            start,
            duration,
            from,
        })
    }

    /// Remaining distance in sample intervals. Before the start it is the whole
    /// distance; at the deadline or with reduced motion it is exactly zero.
    pub fn offset(self, now: Instant, reduced_motion: bool) -> f64 {
        if reduced_motion {
            return 0.;
        }
        let elapsed = now.saturating_duration_since(self.start);
        let remaining = self.duration.saturating_sub(elapsed);
        self.from * (remaining.as_secs_f64() / self.duration.as_secs_f64())
    }

    /// Next deadline, anchored to the start so unrelated repaints cannot postpone it.
    /// Pass the distance between adjacent samples in device pixels. Small movements
    /// need only a few steps. Zero means layout is pending: use the normal 16 ms
    /// cadence until measured. Negative or nonfinite spacing and reduced motion need no timer.
    /// At or past the deadline return now until the caller paints the settled frame.
    pub fn next_frame(
        self,
        now: Instant,
        device_spacing: f64,
        reduced_motion: bool,
    ) -> Option<Instant> {
        if reduced_motion || !device_spacing.is_finite() || device_spacing < 0. {
            return None;
        }
        let end = self.start + self.duration;
        if now >= end {
            return Some(now);
        }
        let frames = (device_spacing * self.from / 1.25).ceil().max(1.);
        let step = if device_spacing == 0.
            || frames >= self.duration.as_secs_f64() / FRAME.as_secs_f64()
        {
            FRAME
        } else {
            self.duration.div_f64(frames).max(FRAME)
        };
        let elapsed = now.saturating_duration_since(self.start);
        let rem = elapsed.as_nanos() % step.as_nanos();
        let until =
            step - Duration::new((rem / 1_000_000_000) as u64, (rem % 1_000_000_000) as u32);
        let base = now.max(self.start);
        if end - base <= until || end - base - until < FRAME {
            Some(end)
        } else {
            Some(base + until)
        }
    }
}

/// Geometry of a right-aligned time series. Give the same plot to each line
/// and to the pointer readout, so they move together.
#[derive(Clone, Copy, Debug)]
pub struct Plot {
    /// The logical rectangle from minimum to maximum.
    pub area: Rect,
    /// Number of intervals across the plot. Zero puts a single point at the right.
    pub intervals: usize,
    /// Remaining movement in intervals, normally from [Scroll::offset].
    pub offset: f64,
    /// The value at the bottom edge.
    pub min: f64,
    /// The value at the top edge. Must be greater than the minimum.
    pub max: f64,
}

impl Plot {
    /// Position in logical pixels of a value `age` samples before the newest.
    /// Values outside the range stop at the nearest edge. Missing samples and
    /// invalid ranges give no point. The x position can be outside the plot.
    pub fn point(self, age: usize, value: f64) -> Option<(f32, f32)> {
        let r = self.area;
        let range = self.max - self.min;
        if (self.intervals == 0 && age > 0)
            || !r.right().is_finite()
            || !r.bottom().is_finite()
            || !value.is_finite()
            || !range.is_finite()
            || range <= 0.
            || !self.offset.is_finite()
            || self.offset < 0.
            || !(r.w > 0. && r.h > 0.)
        {
            return None;
        }
        let x = if self.intervals == 0 {
            r.right()
        } else {
            r.x + r.w
                * ((self.intervals as f64 - age as f64 + self.offset) / self.intervals as f64)
                    as f32
        };
        let y = r.bottom() - r.h * ((value.clamp(self.min, self.max) - self.min) / range) as f32;
        (x.is_finite() && y.is_finite()).then_some((x, y))
    }
}

/// Draw oldest to newest in logical pixels, clipped to `bounds` (leave room
/// around the plot for the stroke). Nonfinite values are gaps, a lone sample
/// is a dot. Empty or invalid geometry and widths outside (0, 256] draw nothing.
/// Pass a colour from the application's palette. Dense lines use a bounded
/// coverage mask; small or unusually expensive paths use the painter directly.
pub fn draw_line(
    p: &mut Painter<'_>,
    bounds: Rect,
    plot: Plot,
    values: &[f64],
    width: f32,
    ink: Rgb,
) {
    let s = p.scale;
    let (ox, oy) = p.origin();
    let safe = |n: f32| n.is_finite() && (n * s).abs() < 16_777_216.;
    if !(s > 0. && width > 0. && width <= 256. && bounds.w > 0. && bounds.h > 0.)
        || ox.unsigned_abs() > 1 << 29
        || oy.unsigned_abs() > 1 << 29
        || ![
            bounds.x,
            bounds.y,
            bounds.right(),
            bounds.bottom(),
            width,
            5.,
        ]
        .into_iter()
        .all(safe)
    {
        return;
    }
    // With no time span only the newest measurement is meaningful.
    let values = if plot.intervals == 0 {
        &values[values.len().saturating_sub(1)..]
    } else {
        values
    };
    let clip = p.clip(bounds);
    let (l, t, r, b) = p.clip_dev();
    if l >= r || t >= b {
        p.restore(clip);
        return;
    }
    // Retain the point just outside the left edge for the crossing segment,
    // and a neighbour to distinguish a lone reading from a clipped run.
    let pad = width.max(5.) + 1. / s;
    let oldest = ((plot.area.right() - bounds.x + pad) as f64 / plot.area.w as f64
        * plot.intervals as f64
        + plot.offset)
        .ceil() as usize;
    let values = &values[values.len().saturating_sub(oldest.saturating_add(3))..];
    let mut lines = Vec::new();
    let mut previous = None;
    let points = |i: usize| {
        let v = *values.get(i)?;
        plot.point(values.len() - 1 - i, v)
            .filter(|&(x, y)| safe(x) && safe(y))
    };
    let mut next = points(0);
    for (i, &v) in values.iter().enumerate() {
        let current = next;
        next = points(i + 1);
        let Some((x, y)) = current else {
            previous = None;
            continue;
        };
        if previous.is_none() && next.is_none() {
            p.rbox(Rect::new(x - 2.5, y - 2.5, 5., 5.), 2.5, ink);
        }
        if previous.is_some() && next.is_some() {
            let bounded = |value: f64| value.clamp(plot.min, plot.max);
            if bounded(v) - bounded(values[i - 1]) == bounded(values[i + 1]) - bounded(v) {
                continue;
            }
        }
        if let Some((px, py)) = previous {
            lines.push((px, py, x, y));
        }
        previous = Some((x, y));
    }
    if !lines.is_empty() && !stroke(p, bounds, &lines, width, ink) {
        let mut path = Path::new();
        let mut last = None;
        for (x, y, x2, y2) in lines {
            if last != Some((x, y)) {
                path = path.move_to(x, y);
            }
            path = path.line_to(x2, y2);
            last = Some((x2, y2));
        }
        p.stroke_path(&path, width, ink, 1.);
    }
    p.restore(clip);
}
fn stroke(
    p: &mut Painter<'_>,
    bounds: Rect,
    lines: &[(f32, f32, f32, f32)],
    width: f32,
    ink: Rgb,
) -> bool {
    if lines.len() < 64 || width * p.scale < 1. {
        return false;
    }
    let (left, top, right, bottom) = p.dev_rect(bounds);
    let (l, t, r, b) = p.clip_dev();
    let (l, t, r, b) = (left.max(l), top.max(t), right.min(r), bottom.min(b));
    if l >= r || t >= b {
        return true;
    }
    let w = (r - l) as usize;
    let size = w.saturating_mul((b - t) as usize);
    // Choose one backend for the entire plot, even across separate damage draws.
    // Budget before allocating or computing distances. Only the dirty pixels
    // need a mask; a small clip must not change the stroke at its boundary.
    let s = p.scale;
    let (ox, oy) = p.origin();
    let radius = width * s * 0.5 + 0.5;
    let mut budget = 2_000_000usize;
    for &(x, y, x2, y2) in lines {
        let dx = (x2 - x).abs() * s;
        let dy = (y2 - y).abs() * s;
        let rows = (dy + 2. * radius + 2.).ceil() as usize;
        let span = if dy > 0. {
            dx.min(2. * radius * dx / dy)
        } else {
            dx
        };
        let cols = (span + 2. * radius + 2.).ceil() as usize;
        let cost = rows.saturating_mul(cols);
        if cost > budget {
            return false;
        }
        budget -= cost;
    }
    // Process the same mask in strips for very large charts.
    if w > 4_194_304 {
        return false;
    }
    let strip = (4_194_304 / w).min((b - t) as usize);
    let mut mask = vec![0u8; size.min(w * strip)];
    for first in (t..b).step_by(strip) {
        let end = b.min(first.saturating_add(strip as i32));
        let mask = &mut mask[..w * (end - first) as usize];
        if first != t {
            mask.fill(0);
        }
        for &(x, y, x2, y2) in lines {
            let ax = x * s + ox as f32;
            let ay = y * s + oy as f32;
            let bx = x2 * s + ox as f32;
            let by = y2 * s + oy as f32;
            if ax.min(bx) - radius >= r as f32 || ax.max(bx) + radius <= l as f32 {
                continue;
            }
            let dx = bx - ax;
            let dy = by - ay;
            let inv = 1. / (dx * dx + dy * dy).max(f32::EPSILON);
            let y0 = first.max((ay.min(by) - radius).floor() as i32);
            let y1 = end.min((ay.max(by) + radius).ceil() as i32);
            for row in y0..y1 {
                let ry = row as f32 + 0.5 - ay;
                // Only this part of the segment lies within a radius of the row.
                let (a, b) = if dy.abs() > radius {
                    let mid = ry / dy;
                    let pad = radius / dy.abs();
                    (
                        ax + dx * (mid - pad).clamp(0., 1.),
                        ax + dx * (mid + pad).clamp(0., 1.),
                    )
                } else {
                    (ax, bx)
                };
                let x0 = l.max((a.min(b) - radius).floor() as i32);
                let x1 = r.min((a.max(b) + radius).ceil() as i32);
                for col in x0..x1 {
                    let rx = col as f32 + 0.5 - ax;
                    let u = ((rx * dx + ry * dy) * inv).clamp(0., 1.);
                    let (vx, vy) = (rx - u * dx, ry - u * dy);
                    let coverage = ((radius - (vx * vx + vy * vy).sqrt()) * 255. + 0.5) as u8;
                    let i = (row - first) as usize * w + (col - l) as usize;
                    mask[i] = mask[i].max(coverage);
                }
            }
        }
        p.blend_mask(l, first, w, mask, ink, 1.);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        anim::{Clock, ManualClock},
        gfx::Gfx,
        theme::{DARK, LIGHT},
    };
    use mdshared_text::Bitmap;

    #[test]
    fn deadlines_do_not_drift_and_reduced_motion_needs_no_timer() {
        let c = ManualClock::new();
        let start = c.now();
        let second = Duration::from_secs(1);
        for distance in [0., -1., f64::NAN, f64::INFINITY] {
            assert!(Scroll::new(start, second, distance).is_none());
        }
        assert!(Scroll::new(start, Duration::ZERO, 1.).is_none());
        let m = Scroll::new(start, second, 1.).unwrap();
        assert_eq!(m.next_frame(start, 0.5, false), Some(start + second));
        assert_eq!(m.next_frame(start, f64::NAN, false), None);
        assert_eq!(m.next_frame(start, 10., true), None);
        assert_eq!(m.offset(start, true), 0.);
        assert_eq!(m.next_frame(start, 0., false), Some(start + FRAME));
        c.advance_ms(15);
        assert_eq!(
            m.next_frame(c.now(), 100., false),
            Some(start + Duration::from_millis(16))
        );
        c.advance_ms(235);
        assert_eq!(m.offset(c.now(), false), 0.75);
        assert_eq!(m.next_frame(c.now(), 2., false), Some(start + second / 2));
        c.advance_ms(750);
        assert_eq!(m.offset(c.now(), false), 0.);
        assert_eq!(m.next_frame(c.now(), 2., false), Some(c.now()));
    }

    #[test]
    fn a_gap_keeps_its_time_and_the_adjacent_readings_stay_visible() {
        let area = Rect::new(5., 5., 80., 40.);
        let plot = Plot {
            area,
            intervals: 4,
            min: -2.,
            max: 2.,
            offset: 0.,
        };
        assert_eq!(plot.point(2, 0.), Some((45., 25.)));
        assert_eq!(plot.point(0, 3.), Some((85., 5.)));
        assert!(plot.point(1, f64::INFINITY).is_none());
        assert!(Plot { min: 2., ..plot }.point(1, 0.).is_none());
        let mut image = Bitmap::new(100, 50);
        let mut gfx = Gfx::new();
        let before = image.pixels.clone();
        let mut p = Painter::new(&mut image, &mut gfx, 1.);
        for bad in [
            Rect::default(),
            Rect::new(f32::NAN, 0., 50., 50.),
            Rect::new(0., 0., f32::INFINITY, 50.),
        ] {
            draw_line(&mut p, bad, plot, &[0., 1.], 2., LIGHT.accent);
        }
        draw_line(&mut p, area, plot, &[], 2., LIGHT.accent);
        draw_line(&mut p, area, plot, &[1., 2.], f32::NAN, LIGHT.accent);
        assert_eq!(image.pixels, before);
        draw_line(
            &mut Painter::new(&mut image, &mut gfx, 1.),
            area,
            plot,
            &[0., 0., f64::NAN, 0., f64::NAN],
            2.,
            DARK.accent,
        );
        for (x, seen) in [(15, true), (45, false), (65, true)] {
            let i = (25 * 100 + x) * 4;
            assert_eq!(image.pixels[i..i + 3] != before[i..i + 3], seen);
        }
    }

    #[test]
    fn zero_span_and_overflow_reject_nonexistent_points() {
        let plot = Plot {
            area: Rect::new(0., 0., 32., 32.),
            min: 0.,
            max: 1.,
            offset: 0.,
            intervals: 0,
        };
        assert!(plot.point(1, 0.).is_none());
        assert!(
            Plot {
                area: Rect::new(f32::MAX, 0., f32::MAX, 32.),
                intervals: 1,
                ..plot
            }
            .point(1, 1.)
            .is_none()
        );
    }

    #[test]
    fn dense_lines_keep_frost_and_hairlines_use_the_painter() {
        let mut image = Bitmap::new(100, 50);
        for pixel in image.pixels.as_chunks_mut::<4>().0 {
            pixel[3] = crate::frost::MARK;
        }
        let area = Rect::new(0., 0., 100., 50.);
        let lines: Vec<_> = (0..90)
            .map(|i| (i as f32, 20.5, i as f32 + 1., 20.5))
            .collect();
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut image, &mut gfx, 1.);
        assert!(stroke(&mut p, area, &lines, 2., LIGHT.accent));
        assert!(
            image
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|px| px[3] == crate::frost::MARK)
        );
        assert!(!stroke(
            &mut Painter::new(&mut image, &mut gfx, 1.),
            area,
            &lines,
            0.1,
            LIGHT.accent
        ));
    }

    #[test]
    fn the_dense_fallback_never_leaves_a_partial_stroke() {
        let mut img = Bitmap::new(240, 120);
        let mut gfx = Gfx::new();
        let area = Rect::new(0., 0., 240., 120.);
        let before = img.pixels.clone();
        let mut segments = vec![(1., 1., 2., 2.)];
        segments.extend([(0., 0., 239., 119.); 3000]);
        assert!(!stroke(
            &mut Painter::new(&mut img, &mut gfx, 1.),
            area,
            &segments,
            2.,
            LIGHT.accent
        ));
        assert!(img.pixels == before);
    }

    /// cargo test -p mdshared-ui live_chart_sheet -- --ignored
    #[test]
    #[ignore]
    fn live_chart_sheet() {
        let out = std::path::Path::new("target/specimen");
        std::fs::create_dir_all(out).unwrap();
        for scale in [1., 1.5] {
            let mut image = Bitmap::new((600. * scale) as u32, (240. * scale) as u32);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut image, &mut gfx, scale);
            for (y, pal) in [(0., LIGHT), (120., DARK)] {
                p.fill(Rect::new(0., y, 600., 120.), pal.pane);
                let area = Rect::new(10., y + 10., 580., 100.);
                let values: Vec<_> = (0..902)
                    .map(|i| {
                        if (400..440).contains(&i) {
                            f64::NAN
                        } else {
                            (i % 24) as f64
                        }
                    })
                    .collect();
                draw_line(
                    &mut p,
                    area,
                    Plot {
                        area,
                        intervals: 900,
                        min: -1.,
                        max: 24.,
                        offset: 0.5,
                    },
                    &values,
                    2.,
                    pal.accent,
                );
            }
            image
                .write_png(&out.join(format!("live-chart-{scale}.png")))
                .unwrap();
        }
    }

    #[test]
    fn dense_ink_tracks_reference_and_respects_damage_and_gaps() {
        let bounds = Rect::new(2., 3., 600., 109.);
        for scale in [1., 1.5, 2.] {
            for width in [1.6, 2.] {
                let mut path = Path::new();
                let mut segments = vec![];
                let mut last = None;
                for i in 0..900 {
                    if (390..460).contains(&i) {
                        last = None;
                        continue;
                    }
                    let x = 2. + i as f32 * 0.667;
                    let y = 8. + (i % 24) as f32 * 4.;
                    if let Some((a, b)) = last {
                        segments.push((a, b, x, y));
                        path = path.line_to(x, y);
                    } else {
                        path = path.move_to(x, y);
                    }
                    last = Some((x, y));
                }
                let paint = |fast: bool, split: bool| {
                    let mut img = Bitmap::new((610. * scale) as u32, (120. * scale) as u32);
                    let mut gfx = Gfx::new();
                    for area in if split {
                        vec![
                            Rect::new(0., 0., 197., 120.),
                            Rect::new(197., 0., 413., 120.),
                        ]
                    } else {
                        vec![bounds]
                    } {
                        let mut p = Painter::new(&mut img, &mut gfx, scale);
                        p.clip(bounds);
                        p.clip(area);
                        if fast {
                            assert!(stroke(&mut p, bounds, &segments, width, [255; 3]));
                        } else {
                            p.stroke_path(&path, width, [255; 3], 1.);
                        }
                    }
                    img.pixels
                };
                let old = paint(false, false);
                let new = paint(true, false);
                assert!(new == paint(true, true));
                let mut delta = 0u64;
                let mut ink = 0u64;
                for (&a, &b) in old.iter().zip(&new).step_by(4) {
                    delta += a.abs_diff(b) as u64;
                    ink += a as u64;
                }
                println!(
                    "scale {scale}, width {width}: {:.2}% relative ink error",
                    100. * delta as f64 / ink as f64
                );
                assert!(delta * 100 < ink * 4);
                let stride = (610. * scale) as usize;
                assert!(
                    new.chunks_exact(stride * 4)
                        .all(|row| row[(280. * scale) as usize * 4] == 0)
                );
            }
        }
    }
}
