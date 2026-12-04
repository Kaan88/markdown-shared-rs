//! Horizontal geometry from one Parley line. The field keeps logical byte offsets; the
//! side of a bidi run boundary determines which visual caret is shown there.

use super::{TextField, class};
use crate::gfx::Brush;
use parley::{Affinity, InlineBoxKind, Layout, PositionedLayoutItem};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

struct Cell {
    bytes: Range<usize>,
    span: Range<f32>,
    rtl: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stop {
    pub byte: usize,
    pub affinity: Affinity,
}

impl Cell {
    fn edge(&self, left: bool) -> Stop {
        if left != self.rtl {
            Stop {
                byte: self.bytes.start,
                affinity: Affinity::Downstream,
            }
        } else {
            Stop {
                byte: self.bytes.end,
                affinity: Affinity::Upstream,
            }
        }
    }
}

pub(crate) struct Line {
    cells: Vec<Cell>,
    pub width: f32,
}

impl Line {
    pub(crate) fn new(layout: &Layout<Brush>, scale: f32) -> Self {
        match layout.get(0) {
            Some(line) => Self::of(&line, scale),
            None => Self {
                cells: Vec::new(),
                width: 0.0,
            },
        }
    }

    /// The cells of one line of a layout, which may be any line of a wrapped one: what
    /// [`crate::textarea`] hit-tests each visual line with. Byte ranges are the layout's.
    pub(crate) fn of(line: &parley::Line<'_, Brush>, scale: f32) -> Self {
        let mut cells = Vec::new();
        let metrics = line.metrics();
        let mut x = metrics.offset + metrics.inline_min_coord;
        for run in line.runs() {
            let mut at = x;
            for cluster in run.visual_clusters() {
                let end = at + cluster.advance();
                cells.push(Cell {
                    bytes: cluster.text_range(),
                    span: at / scale..end / scale,
                    rtl: cluster.is_rtl(),
                });
                at = end;
            }
            x += run.advance();
        }
        let width = x / scale;
        Self { cells, width }
    }

    /// A line with no cells whose caret stands at `x` (in the same logical px as the cells):
    /// the line of a block with no text, or the empty line after a final line break.
    pub(crate) fn blank(x: f32) -> Self {
        Self {
            cells: Vec::new(),
            width: x,
        }
    }

    /// The cells of one line of a layout that may hold inline boxes, which [`Line::of`] leaves
    /// out of the walk and so puts every later cell at the wrong x.
    ///
    /// The layout was shaped from a text in which each box sits at a three-byte placeholder
    /// that shapes to nothing, and the box's parley id is its index in `placeholders`, the
    /// placeholders' byte ranges. A box becomes one atomic cell over its placeholder's bytes,
    /// as wide as the box; the placeholder's own zero-width cluster is left out, so no stop
    /// falls between the box and its bytes. A box uses the direction of its placeholder's run,
    /// even when wrapping moves the placeholder to another line. If there is no run for the
    /// placeholder, the box uses the layout's base direction. Everything else is as [`Line::of`].
    pub(crate) fn of_items(
        line: &parley::Line<'_, Brush>,
        scale: f32,
        placeholders: &[Range<usize>],
        layout: &Layout<Brush>,
    ) -> Self {
        let metrics = line.metrics();
        let mut x = metrics.offset + metrics.inline_min_coord;
        let mut boxes = line.items().filter_map(|item| match item {
            PositionedLayoutItem::InlineBox(b) => Some(b),
            PositionedLayoutItem::GlyphRun(_) => None,
        });
        let mut runs = line.runs().peekable();
        let mut cells = Vec::new();
        for i in 0..line.len() {
            if runs.peek().is_some_and(|run| run.index() == i) {
                let Some(run) = runs.next() else { break };
                let mut at = x;
                for cluster in run.visual_clusters() {
                    let bytes = cluster.text_range();
                    let end = at + cluster.advance();
                    let hidden = placeholders
                        .iter()
                        .any(|p| p.start <= bytes.start && bytes.end <= p.end);
                    if !hidden {
                        cells.push(Cell {
                            bytes,
                            span: at / scale..end / scale,
                            rtl: cluster.is_rtl(),
                        });
                    }
                    at = end;
                }
                x += run.advance();
            } else if let Some(b) = boxes.next() {
                let w = if b.kind == InlineBoxKind::InFlow {
                    b.width
                } else {
                    0.0
                };
                if let Some(p) = usize::try_from(b.id).ok().and_then(|k| placeholders.get(k)) {
                    let contains_placeholder =
                        |run: &parley::Run<'_, Brush>| run.text_range().contains(&p.start);
                    let rtl = line
                        .runs()
                        .find(contains_placeholder)
                        .or_else(|| {
                            layout
                                .lines()
                                .flat_map(|line| line.runs())
                                .find(contains_placeholder)
                        })
                        .map_or(layout.is_rtl(), |run| run.is_rtl());
                    cells.push(Cell {
                        bytes: p.clone(),
                        span: x / scale..(x + w) / scale,
                        rtl,
                    });
                }
                x += w;
            }
        }
        Self {
            cells,
            width: x / scale,
        }
    }

    /// The bytes of the cell that has a glyph or a box under `x`, or `None` when `x` is left of
    /// the first cell, right of the last, or on a cell with no width (a line break).
    pub(crate) fn cell_exact(&self, x: f32) -> Option<Range<usize>> {
        self.cells
            .iter()
            .find(|cell| cell.span.start <= x && x < cell.span.end)
            .map(|cell| cell.bytes.clone())
    }

    /// Every stop of the line and its x, both edges of every cell, for tests that check each
    /// against the answers of hit testing.
    #[cfg(test)]
    pub(crate) fn stops(&self) -> Vec<(Stop, f32)> {
        let mut out = Vec::new();
        for cell in &self.cells {
            out.push((cell.edge(true), cell.span.start));
            out.push((cell.edge(false), cell.span.end));
        }
        out
    }

    fn cell_at(&self, x: f32) -> Option<&Cell> {
        let i = self.cells.partition_point(|cell| cell.span.end <= x);
        self.cells.get(i).or_else(|| self.cells.last())
    }

    pub(crate) fn hit(&self, x: f32) -> Stop {
        self.cell_at(x).map_or(
            Stop {
                byte: 0,
                affinity: Affinity::Downstream,
            },
            |cell| cell.edge(x <= f32::midpoint(cell.span.start, cell.span.end)),
        )
    }

    pub(crate) fn x(&self, stop: Stop) -> f32 {
        let mut alternate = None;
        for cell in &self.cells {
            for (edge, x) in [
                (cell.edge(true), cell.span.start),
                (cell.edge(false), cell.span.end),
            ] {
                if edge == stop {
                    return x;
                }
                if edge.byte == stop.byte {
                    alternate = Some(x);
                }
            }
            // Legacy keyboard and low-level APIs can still leave a caret inside a cluster.
            if cell.bytes.start < stop.byte && stop.byte < cell.bytes.end {
                return if cell.rtl {
                    cell.span.end
                } else {
                    cell.span.start
                };
            }
        }
        alternate.unwrap_or(self.width)
    }

    /// The places a caret can stand on the line, left to right by x, one for each distinct x:
    /// the left edge of the first cell and the right edge of every cell. If adjoining edges
    /// have different offsets at the same x, the next cell's left edge can supply a missing
    /// offset when the earlier offset has another edge. Cells that start at or after `limit`
    /// (a line break) are left out. What the arrow keys visit.
    pub(crate) fn positions(&self, limit: usize) -> Vec<(f32, Stop)> {
        const SAME_X: f32 = 0.005;
        let mut out: Vec<(f32, Stop)> = Vec::new();
        let mut alternatives = Vec::new();
        let mut suppressed = HashSet::new();
        for cell in self.cells.iter().filter(|c| c.bytes.start < limit) {
            let left = cell.edge(true);
            if let Some(&(x, stop)) = out.last() {
                if left.byte != stop.byte && (x - cell.span.start).abs() <= SAME_X {
                    alternatives.push((out.len() - 1, left));
                }
            } else {
                out.push((cell.span.start, left));
            }
            let right = cell.edge(false);
            if out
                .last()
                .is_none_or(|(x, _)| (cell.span.end - x).abs() > SAME_X)
            {
                out.push((cell.span.end, right));
            } else {
                suppressed.insert(right.byte);
            }
        }
        if !alternatives.is_empty() {
            // Count the offsets visited by the walk. An offset with a suppressed edge can
            // also make room for an unvisited offset at a seam.
            let mut counts = HashMap::<usize, usize>::new();
            for (_, stop) in &out {
                *counts.entry(stop.byte).or_default() += 1;
            }
            for (index, alternative) in alternatives {
                let stop = &mut out[index].1;
                if counts
                    .get(&alternative.byte)
                    .is_none_or(|&count| count == 0)
                    && let Some(count) = counts
                        .get_mut(&stop.byte)
                        .filter(|count| **count > 1 || suppressed.contains(&stop.byte))
                {
                    *count -= 1;
                    counts.insert(alternative.byte, 1);
                    *stop = alternative;
                }
            }
        }
        out
    }

    pub(crate) fn edges(&self) -> impl DoubleEndedIterator<Item = f32> + '_ {
        self.cells
            .iter()
            .map(|cell| cell.span.start)
            .chain(std::iter::once(self.width))
    }

    pub(crate) fn word_at(&self, text: &str, x: f32) -> Range<usize> {
        let Some(hit) = self.cell_at(x) else {
            return 0..0;
        };
        let kind = class(text[hit.bytes.clone()].chars().next().unwrap_or(' '));
        let mut logical: Vec<_> = self.cells.iter().map(|cell| &cell.bytes).collect();
        logical.sort_unstable_by_key(|range| range.start);
        let i = logical.partition_point(|range| range.start < hit.bytes.start);
        let same = |range: &&Range<usize>| {
            class(text[(*range).clone()].chars().next().unwrap_or(' ')) == kind
        };
        let start = logical[..i]
            .iter()
            .rev()
            .take_while(|r| same(r))
            .last()
            .map_or(hit.bytes.start, |r| r.start);
        let end = logical[i + 1..]
            .iter()
            .take_while(|r| same(r))
            .last()
            .map_or(hit.bytes.end, |r| r.end);
        start..end
    }

    /// Calls back once for each contiguous visual part of the logical selection.
    pub(crate) fn spans(&self, bytes: Range<usize>, mut visit: impl FnMut(Range<f32>)) {
        let mut span: Option<Range<f32>> = None;
        for cell in &self.cells {
            if cell.span.start >= cell.span.end {
                continue;
            }
            if cell.bytes.start < bytes.end && cell.bytes.end > bytes.start {
                match &mut span {
                    Some(s) => s.end = cell.span.end,
                    None => span = Some(cell.span.clone()),
                }
            } else if let Some(s) = span.take() {
                visit(s);
            }
        }
        if let Some(s) = span {
            visit(s);
        }
    }
}

impl TextField {
    pub(super) fn shaped_stop(&self, byte: usize) -> Stop {
        Stop {
            byte: if self.masks() {
                self.masked(byte)
            } else {
                byte
            },
            affinity: self.affinity.unwrap_or(Affinity::Downstream),
        }
    }

    pub(super) fn move_to_stop(&mut self, stop: Stop, extend: bool) {
        let from = (self.anchor, self.caret);
        self.restart = true;
        self.caret = if self.masks() {
            self.text
                .char_indices()
                .nth(stop.byte / super::MASK.len_utf8())
                .map_or(self.text.len(), |(byte, _)| byte)
        } else {
            stop.byte
        };
        self.affinity = Some(stop.affinity);
        if !extend {
            self.anchor = self.caret;
        }
        self.seal_if_moved(from);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_direction_lines_keep_their_original_visual_stops() {
        for rtl in [false, true] {
            // Include a zero-width cell at a visual edge and another between advancing cells.
            let spans = [0.0..0.0, 0.0..8.0, 8.0..8.0, 8.0..16.0];
            let cells = spans
                .into_iter()
                .enumerate()
                .map(|(i, span)| {
                    let start = if rtl { 3 - i } else { i };
                    Cell {
                        bytes: start..start + 1,
                        span,
                        rtl,
                    }
                })
                .collect();
            let line = Line { cells, width: 16.0 };
            for limit in 0..=4 {
                let mut expected: Vec<_> = line
                    .cells
                    .iter()
                    .filter(|cell| cell.bytes.start < limit)
                    .enumerate()
                    .flat_map(|(i, cell)| {
                        (i == 0)
                            .then(|| (cell.span.start, cell.edge(true)))
                            .into_iter()
                            .chain(std::iter::once((cell.span.end, cell.edge(false))))
                    })
                    .collect();
                expected.dedup_by(|later, earlier| later.0 == earlier.0);
                assert_eq!(line.positions(limit), expected, "RTL {rtl}, limit {limit}");
            }
        }
    }
}
