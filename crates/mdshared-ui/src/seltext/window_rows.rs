//! Row geometry from a window's positioned clusters. The window supplies the source offset
//! and the painter supplies the origin. This module owns neither selection nor layouts.

use super::{Line, Painter, Palette, Rect, x_of};
use crate::gfx::{Brush, layout_line};
use std::ops::Range;

#[derive(Clone, Debug)]
pub(super) struct Cluster {
    pub source: Range<usize>,
    pub left: f32,
    pub right: f32,
    pub rtl: bool,
}

#[derive(Clone, Debug)]
pub(super) struct HitRow {
    pub source: Range<usize>,
    pub y: f32,
    pub clusters: Vec<Cluster>,
}

impl HitRow {
    pub fn matches(&self, line: &Line) -> bool {
        self.source == line.range && self.y == line.y
    }

    pub fn cluster_at(&self, x: f32) -> Option<&Cluster> {
        let x = if x.is_nan() { 0.0 } else { x };
        let mut clusters = self
            .clusters
            .iter()
            .filter(|cluster| cluster.right > cluster.left);
        let mut last = clusters.next()?;
        if x <= last.left {
            return Some(last);
        }
        for cluster in clusters {
            // An exact shared edge belongs to the cluster to its right.
            if x < last.right {
                return Some(last);
            }
            last = cluster;
        }
        Some(last)
    }
}

impl Cluster {
    pub fn edge_at(&self, x: f32) -> usize {
        let x = if x.is_nan() { 0.0 } else { x };
        let start = x <= self.left.midpoint(self.right);
        if start != self.rtl {
            self.source.start
        } else {
            self.source.end
        }
    }
}

/// Visits each positioned cluster in visual order with coordinates in logical pixels.
pub(super) fn clusters(
    row: &parley::Line<'_, Brush>,
    start: usize,
    scale: f32,
    mut visit: impl FnMut(Cluster),
) {
    let mut seen = None;
    for item in row.items() {
        let parley::PositionedLayoutItem::GlyphRun(run) = item else {
            continue;
        };
        if seen == Some(run.run().index()) {
            continue;
        }
        seen = Some(run.run().index());
        let mut left = run.offset();
        for cluster in run.run().visual_clusters() {
            let right = left + cluster.advance();
            let range = cluster.text_range();
            visit(Cluster {
                source: start + range.start..start + range.end,
                left: left / scale,
                right: right / scale,
                rtl: run.run().is_rtl(),
            });
            left = right;
        }
    }
}

pub(super) fn highlight(
    p: &mut Painter,
    pal: &Palette,
    row: &parley::Line<'_, Brush>,
    start: usize,
    origin: (f32, f32),
    selected: &Range<usize>,
    exception: bool,
) {
    let scale = p.scale;
    let mut fill = |span| fill_band(p, pal, row, origin, span);
    let mut span: Option<Range<f32>> = None;
    let mut fallback = None;
    clusters(row, start, scale, |cluster| {
        if cluster.source.start >= selected.end || cluster.source.end <= selected.start {
            return;
        }
        if cluster.right <= cluster.left {
            fallback.get_or_insert(cluster.left);
            return;
        }
        if let Some(current) = &mut span
            && cluster.left <= current.end
        {
            current.end = current.end.max(cluster.right);
        } else if let Some(previous) = span.replace(cluster.left..cluster.right) {
            fill(previous);
        }
    });
    if let Some(span) = span {
        fill(span);
    } else if exception {
        // Continuation marks can all have zero advance; keep their selection visible.
        let x = fallback.unwrap_or(0.0);
        fill(x..x + 1.0 / scale);
    }
}

/// Marks a selected real line break that has no visible cluster of its own.
pub(super) fn highlight_break(
    p: &mut Painter,
    pal: &Palette,
    row: parley::Line<'_, Brush>,
    text: &str,
    byte: usize,
    origin: (f32, f32),
    width: f32,
) {
    if let Some(line) = layout_line(row, text, p.scale) {
        let x = x_of(&line, text, byte);
        fill_band(p, pal, &row, origin, x..x + width);
    }
}

fn fill_band(
    p: &mut Painter,
    pal: &Palette,
    row: &parley::Line<'_, Brush>,
    origin: (f32, f32),
    span: Range<f32>,
) {
    let metrics = row.metrics();
    p.fill_a(
        Rect::new(
            origin.0 + span.start,
            origin.1 + metrics.block_min_coord / p.scale,
            span.end - span.start,
            (metrics.block_max_coord - metrics.block_min_coord) / p.scale,
        ),
        pal.selection,
        0.35,
    );
}
