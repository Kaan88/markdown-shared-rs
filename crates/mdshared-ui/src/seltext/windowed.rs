//! Bounded layouts for the opted-in long text path. The source index and height estimates
//! outlive a frame. The painter owns all shaped layouts, and the caller owns scrolling.

use super::{Anchor, Frame, Key, LINE};
use crate::gfx::{Brush, Painter, Rect, layout_line};
use crate::seltext::window_heights::Heights;
use crate::seltext::window_index::Index;
use crate::seltext::window_rows::{self, HitRow};
use crate::seltext::{Line, Palette, SelectableText, content_end, selection_space};
use crate::textarea::estimated_lines;
use parley::Layout;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub(super) struct Windowed {
    key: Option<(Key, u64)>,
    index: Arc<Index>,
    heights: Heights,
    measured: Vec<bool>,
    pending: Vec<usize>,
    complete: usize,
    drawn: Drawn,
}

#[derive(Clone, Debug, Default)]
struct Drawn {
    clip: Range<f64>,
    origins: Vec<(usize, f64)>,
}

struct Shaped {
    layout: Rc<Layout<Brush>>,
    range: Range<usize>,
    first: usize,
    rows: usize,
    window: usize,
    y: f32,
}

impl Shaped {
    fn row(&self, i: usize) -> parley::Line<'_, Brush> {
        self.layout.get(self.first + i).unwrap()
    }

    fn locate(&self, before: impl Fn(&parley::Line<'_, Brush>) -> bool) -> usize {
        let mut low = 0;
        let mut high = self.rows;
        while low < high {
            let mid = low + (high - low) / 2;
            if before(&self.row(mid)) {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        low.min(self.rows - 1)
    }

    fn at_byte(&self, byte: usize, upstream: bool) -> usize {
        self.locate(|line| {
            let end = self.range.start + line.text_range().end;
            end < byte || (end == byte && !upstream)
        })
    }

    fn at_y(&self, y: f64) -> usize {
        self.locate(|line| f64::from(line.metrics().block_max_coord - self.y) <= y)
    }

    fn row_top(&self, i: usize) -> f64 {
        f64::from(self.row(i).metrics().block_min_coord - self.y)
    }
}

impl Windowed {
    pub fn same_source(&self, key: Key) -> bool {
        self.key.is_some_and(|(old, _)| old.stamp == key.stamp)
    }

    pub fn sync(&mut self, key: Key, p: &Painter, model: &SelectableText, index: Arc<Index>) {
        let context = p.gfx.context_id();
        if self.key == Some((key, context)) {
            return;
        }
        self.key = Some((key, context));
        self.index = index;
        self.heights = Heights::new(self.index.windows.iter().map(|w| {
            let lines = if w.terminator_only {
                f32::from(w.range.end == model.text().len())
            } else {
                estimated_lines(w.range.len(), key.size, key.width)
            };
            f64::from(lines) * f64::from(LINE) * f64::from(key.size) * f64::from(key.scale)
        }));
        self.measured = vec![false; self.index.windows.len()];
        self.pending = self
            .index
            .paragraphs
            .iter()
            .map(|p| p.windows.len())
            .collect();
        self.complete = 0;
        self.drawn = Drawn::default();
        model.save_hit_rows(Vec::new());
    }

    pub fn paragraphs(&self) -> usize {
        self.index.paragraphs.len()
    }

    pub fn complete(&self) -> usize {
        self.complete
    }

    fn key(&self) -> Key {
        self.key.expect("sync comes first").0
    }

    fn layout(&mut self, p: &mut Painter, model: &SelectableText, i: usize) -> Shaped {
        let key = self.key();
        let window = &self.index.windows[i];
        let range = window.range.clone();
        #[cfg(test)]
        crate::seltext::window_tests::record(|work| work.windows.push(range.clone()));
        let layout = p.gfx.window_layout(
            key.face,
            key.size * key.scale,
            (key.width * key.scale).max(1.0),
            &model.text()[range.clone()],
            self.index.paragraphs[window.paragraph].direction,
        );
        let mut rows = layout.len();
        if range.end < model.text().len()
            && rows > 1
            && layout
                .get(rows - 1)
                .is_some_and(|line| line.text_range().start >= range.len())
        {
            rows -= 1;
        }
        let first = if window.terminator_only && (range.end < model.text().len() || rows > 1) {
            1
        } else {
            0
        };
        rows -= first;
        let y = if first > 0 && rows > 0 {
            layout.get(first).unwrap().metrics().block_min_coord
        } else {
            0.0
        };
        if !self.measured[i] {
            #[cfg(test)]
            crate::seltext::window_tests::record(|work| work.measurements += 1);
            let height = layout
                .lines()
                .skip(first)
                .take(rows)
                .map(|l| f64::from(l.metrics().line_height))
                .sum();
            self.heights.set(i, height);
            self.measured[i] = true;
            let left = &mut self.pending[window.paragraph];
            *left -= 1;
            self.complete += usize::from(*left == 0);
        }
        Shaped {
            layout,
            range,
            first,
            rows,
            window: i,
            y,
        }
    }

    fn height(&mut self, p: &mut Painter, model: &SelectableText, i: usize) -> f64 {
        if !self.measured[i] {
            self.layout(p, model, i);
        }
        self.heights.height(i)
    }

    pub fn exact_height(&mut self, p: &mut Painter, model: &SelectableText) -> f64 {
        for i in 0..self.index.windows.len() {
            self.height(p, model, i);
        }
        self.heights.total() / f64::from(p.scale)
    }

    fn place(&mut self, p: &mut Painter, model: &SelectableText, a: Anchor) -> (usize, f64) {
        let i = self.index.window_at(a.byte);
        let piece = self.layout(p, model, i);
        let row = piece.at_byte(a.byte, false);
        let line = piece.row(row);
        let inset = a.into * f64::from(p.scale);
        let inset = inset.min(f64::from(line.metrics().line_height));
        (i, piece.row_top(row) + inset)
    }

    fn walk(
        &mut self,
        p: &mut Painter,
        model: &SelectableText,
        mut i: usize,
        mut dy: f64,
    ) -> (usize, f64) {
        while dy < 0.0 && i > 0 {
            i -= 1;
            dy += self.height(p, model, i);
        }
        while i + 1 < self.index.windows.len() {
            let h = self.height(p, model, i);
            if dy < h {
                break;
            }
            dy -= h;
            i += 1;
        }
        (i, dy)
    }

    pub fn frame(
        &mut self,
        p: &mut Painter,
        model: &SelectableText,
        top: f64,
        view: f64,
        last: Option<Frame>,
        anchor: &mut Option<Anchor>,
    ) -> Frame {
        let scale = f64::from(p.scale);
        // A pane with no visible text can initialize the index without shaping a window.
        if view == 0.0 {
            return Frame {
                top: top.min(self.heights.total() / scale),
                height: self.heights.total() / scale,
            };
        }
        let view = (view * scale).min(f64::MAX);
        let want = (top * scale).clamp(-f64::MAX, f64::MAX);
        let tail = self.index.windows.len() - 1;
        let total = last.map_or_else(|| self.heights.total(), |f| f.height * scale);
        let moved = last.map(|f| (top - f.top) * scale);
        let bottom = want > 0.0 && want + view >= total - 0.5;
        let still = moved.is_some_and(|d| d.abs() < 0.01);
        let (i, dy) = match *anchor {
            Some(a) if still => self.place(p, model, a),
            _ if want <= 0.0 => (0, want),
            _ if bottom => {
                let h = self.height(p, model, tail);
                self.walk(p, model, tail, h - view)
            }
            Some(a) if moved.is_some_and(|d| d.abs() <= 2.0 * view) => {
                let (i, dy) = self.place(p, model, a);
                self.walk(p, model, i, dy + moved.unwrap_or(0.0))
            }
            _ => {
                // Find the destination in the estimates first. A tall estimate corrected to a
                // short window must not send the seek onward through unrelated windows.
                let (i, dy) = self.heights.find(want);
                let h = self.height(p, model, i);
                (i, dy.clamp(0.0, (h - 1.0).max(0.0)))
            }
        };
        let margin = view / 2.0;
        let mut below = -dy;
        let mut j = i;
        while j <= tail && below < view + margin {
            below += self.height(p, model, j);
            j += 1;
        }
        let reach = margin + (view - below).max(0.0);
        let mut above = dy;
        let mut j = i;
        while j > 0 && above < reach {
            j -= 1;
            above += self.height(p, model, j);
        }
        let height = self.heights.total() / scale;
        let origin = self.heights.top(i).round();
        let unclamped_top = (origin + dy) / scale;
        let top = if bottom {
            unclamped_top.min((height - view / scale).max(0.0))
        } else {
            unclamped_top
        };
        let dy = top * scale - origin;
        if !still || anchor.is_none() || top < unclamped_top {
            let shaped = self.layout(p, model, i);
            let row = shaped.at_y(dy);
            let line_top = shaped.row_top(row);
            *anchor = Some(Anchor {
                byte: shaped.range.start + shaped.row(row).text_range().start,
                into: (dy - line_top) / scale,
            });
        }
        Frame { top, height }
    }

    /// The origins the last draw used outrank newly corrected estimates for a pointer hit.
    fn drawn_at(&self, y: f64) -> Option<(usize, f64)> {
        if !self.drawn.clip.contains(&y) {
            return None;
        }
        let i = self.drawn.origins.partition_point(|(_, top)| *top <= y);
        self.drawn.origins.get(i.saturating_sub(1)).copied()
    }

    pub fn lines_at(&mut self, p: &mut Painter, model: &SelectableText, y: f32) -> Vec<Line> {
        let y = if y.is_nan() {
            0.0
        } else {
            f64::from(y) * f64::from(p.scale)
        };
        let (i, top) = self.drawn_at(y).unwrap_or_else(|| {
            let (i, _) = self.heights.find(y);
            (i, self.heights.top(i).round())
        });
        let here = self.layout(p, model, i);
        let row = here.at_y(y - top);
        self.around(p, model, here, row, Some(top))
    }

    pub fn lines_at_caret(&mut self, p: &mut Painter, model: &SelectableText) -> Vec<Line> {
        let mut i = self.index.window_at(model.caret);
        if model.upstream && i > 0 && self.index.windows[i].range.start == model.caret {
            i -= 1;
        }
        let here = self.layout(p, model, i);
        let row = here.at_byte(model.caret, model.upstream);
        self.around(p, model, here, row, None)
    }

    fn around(
        &mut self,
        p: &mut Painter,
        model: &SelectableText,
        here: Shaped,
        row: usize,
        drawn_top: Option<f64>,
    ) -> Vec<Line> {
        let i = here.window;
        let before = (0..i).rev().find_map(|neighbor| {
            let piece = self.layout(p, model, neighbor);
            (piece.rows > 0).then_some(piece)
        });
        let mut after = Vec::new();
        let mut rows = here.rows;
        for neighbor in i + 1..self.index.windows.len() {
            let piece = self.layout(p, model, neighbor);
            rows += piece.rows;
            if piece.rows > 0 {
                after.push(piece);
            }
            if rows >= row + 3 {
                break;
            }
        }
        let actual_top = self.heights.top(i);
        let top = drawn_top.unwrap_or_else(|| actual_top.round());
        let adjustment = top - actual_top.round();
        let mut lines = Vec::with_capacity(4);
        let mut hits = Vec::with_capacity(4);
        let mut push = |piece: &Shaped, n: usize| {
            let row = piece.row(n);
            let text = &model.text()[piece.range.clone()];
            let Some(mut line) = layout_line(row, text, p.scale) else {
                return;
            };
            #[cfg(test)]
            crate::seltext::window_tests::record(|work| work.stops += line.stops.len());
            let origin = if piece.window == i {
                top
            } else {
                self.heights.top(piece.window).round() + adjustment
            };
            line.y += (origin / f64::from(p.scale)) as f32;
            line.y -= piece.y / p.scale;
            line.range = line.range.start + piece.range.start..line.range.end + piece.range.start;
            if n + 1 == piece.rows
                && let Some(next) = self.index.windows.get(piece.window + 1)
                && next.terminator_only
            {
                let chars = model.text()[next.range.clone()].chars().count();
                line.range.end = next.range.end;
                let x = *line.stops.last().unwrap();
                line.stops.extend(std::iter::repeat_n(x, chars));
                line.edges.extend((1..=chars).map(|index| index == chars));
            }
            if let Some(exception) = self
                .index
                .interior(line.range.start)
                .or_else(|| self.index.interior(line.range.end))
            {
                let bytes = model.text()[line.range.clone()]
                    .char_indices()
                    .map(|(byte, _)| byte + line.range.start)
                    .chain([line.range.end]);
                for (edge, byte) in line.edges.iter_mut().zip(bytes) {
                    *edge &= byte <= exception.start || byte >= exception.end;
                }
            }
            let mut clusters = Vec::new();
            window_rows::clusters(&row, piece.range.start, p.scale, |cluster| {
                clusters.push(cluster)
            });
            hits.push(HitRow {
                source: line.range.clone(),
                y: line.y,
                clusters,
            });
            lines.push(line);
        };
        if row > 0 {
            push(&here, row - 1);
        } else if let Some(before) = &before {
            push(before, before.rows - 1);
        }
        push(&here, row);
        // A successor after the next row lets the model recognize that row's soft end.
        for (piece, next) in (row + 1..here.rows)
            .map(|next| (&here, next))
            .chain(
                after
                    .iter()
                    .flat_map(|piece| (0..piece.rows).map(move |next| (piece, next))),
            )
            .take(2)
        {
            push(piece, next);
        }
        model.save_hit_rows(hits);
        lines
    }

    pub fn draw(
        &mut self,
        p: &mut Painter,
        pal: &Palette,
        area: Rect,
        model: &SelectableText,
        focused: bool,
    ) {
        let old = p.clip(area);
        let corner = ((area.x * p.scale).round(), (area.y * p.scale).round());
        let (_, clip_top, _, clip_bottom) = p.clip_dev();
        let origin = f64::from(corner.1) + f64::from(p.origin().1);
        let y0 = f64::from(clip_top) - origin;
        let y1 = f64::from(clip_bottom) - origin;
        self.drawn.clip = y0..y1;
        self.drawn.origins.clear();
        if y0 < y1 {
            let (mut i, _) = self.heights.find(y0);
            let selection = model.selection();
            let mut space = None;
            while i < self.index.windows.len() {
                let top = self.heights.top(i).round();
                if top >= y1 {
                    break;
                }
                let shaped = self.layout(p, model, i);
                if self.index.windows[i].terminator_only {
                    if shaped.rows > 0 {
                        self.drawn.origins.push((i, top));
                    }
                    i += 1;
                    continue;
                }
                let corner = (corner.0 / p.scale, (corner.1 + top as f32) / p.scale);
                let folded_end = self
                    .index
                    .windows
                    .get(i + 1)
                    .filter(|next| next.terminator_only)
                    .map(|next| next.range.end);
                if focused
                    && selection.start < folded_end.unwrap_or(shaped.range.end)
                    && selection.end > shaped.range.start
                {
                    let first = shaped.at_y(y0 - top);
                    for (n, row) in shaped
                        .layout
                        .lines()
                        .take(shaped.rows)
                        .enumerate()
                        .skip(first)
                    {
                        if top + f64::from(row.metrics().block_min_coord) >= y1 {
                            break;
                        }
                        let range = row.text_range();
                        let start = shaped.range.start + range.start;
                        let end = shaped.range.start + range.end;
                        let selected = selection.start < end && start < selection.end;
                        let blank = selected && content_end(model.text(), start..end) == start;
                        let folded = n + 1 == shaped.rows
                            && folded_end.is_some_and(|break_end| {
                                selection.start < break_end && shaped.range.end < selection.end
                            });
                        if selected && !blank {
                            let exception = self.index.interior(start).is_some()
                                || self.index.interior(end).is_some();
                            window_rows::highlight(
                                p,
                                pal,
                                &row,
                                shaped.range.start,
                                corner,
                                &selection,
                                exception,
                            );
                        }
                        if blank || folded {
                            let key = self.key();
                            let width = *space
                                .get_or_insert_with(|| selection_space(p, key.face, key.size));
                            let byte = if folded {
                                range.end
                            } else {
                                selection.start.max(start) - shaped.range.start
                            };
                            window_rows::highlight_break(
                                p,
                                pal,
                                row,
                                &model.text()[shaped.range.clone()],
                                byte,
                                corner,
                                width,
                            );
                        }
                    }
                }
                p.draw_layout_tinted(&shaped.layout, corner.0, corner.1, pal.text);
                self.drawn.origins.push((i, top));
                i += 1;
            }
        }
        p.restore(old);
    }
}
