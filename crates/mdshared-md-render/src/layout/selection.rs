//! Selection geometry: one page rectangle per selected line, from the cached caret geometry.

use super::hit::LineGeom;
use super::{DocumentRenderer, Options, Rect};
use mdshared_md_core::model::Document;
use parley::Cluster;
use std::ops::Range;

impl DocumentRenderer {
    /// The page rectangles a selection between two document offsets paints. Multi-line ranges give
    /// one rect per line, and blocks that are not currently painted are laid out for the test. The
    /// selected pixels are the caller's to draw, so the frame delta stays about the document only.
    pub fn selection_rects(
        &mut self,
        doc: &Document,
        options: &Options,
        from: u32,
        to: u32,
    ) -> Vec<Rect> {
        self.measure_selection(doc, options, from, to);
        self.cached_selection_rects(doc, from, to)
    }

    /// Measures the blocks touched by the selection. Do this before drawing a frame when its
    /// page positions and the selection need to agree. The caller can read the rectangles
    /// afterwards with [`cached_selection_rects`](Self::cached_selection_rects).
    pub fn measure_selection(&mut self, doc: &Document, options: &Options, from: u32, to: u32) {
        if from == to {
            return;
        }
        let (start, end) = (from.min(to), from.max(to));
        self.ensure_layout(doc, options);
        self.correct_pending(doc);
        let Some(page) = self.page.as_ref() else {
            return;
        };
        let touched: Vec<usize> = selected_blocks(doc, page, start, end)
            .filter(|&index| doc.blocks[page.spans[index].block as usize].text.end > start)
            .collect();
        for index in touched {
            if !self.ready(index) {
                self.measure(doc, index, true, true);
            }
        }
        self.correct_pending(doc);
    }

    /// Reads selection rectangles from the current layout without changing page positions.
    /// Pass the same document used to make the layout. Blocks that have no cached caret
    /// geometry give no rectangles until measured with [`measure_selection`](Self::measure_selection).
    pub fn cached_selection_rects(&self, doc: &Document, from: u32, to: u32) -> Vec<Rect> {
        let (start, end) = (from.min(to), from.max(to));
        let Some(page) = self
            .page
            .as_ref()
            .filter(|page| start < end && page.shape == (doc.text.len(), doc.blocks.len()))
        else {
            return Vec::new();
        };
        let mut rects = Vec::new();
        for span in &page.spans[selected_blocks(doc, page, start, end)] {
            let text = doc.blocks[span.block as usize].text;
            if text.end <= start || text.start >= end {
                continue;
            }
            let Some(cached) = self.cache.get(&span.block) else {
                continue;
            };
            for line in &cached.lines {
                let first = start.max(line.doc_start);
                let last = end.min(line.doc_end);
                if first >= last {
                    continue;
                }
                let x0 = x_at(line, first);
                let x1 = x_at(line, last);
                if x1 - x0 > 0.25 {
                    rects.push(Rect {
                        x: x0,
                        y: span.y - cached.phase + line.top,
                        w: x1 - x0,
                        h: line.bottom - line.top,
                    });
                }
            }
        }
        rects
    }
}

/// Top-level blocks are in text order, so the selection touches one run of blocks.
fn selected_blocks(doc: &Document, page: &super::PageLayout, start: u32, end: u32) -> Range<usize> {
    let text = |span: &super::BlockBox| doc.blocks[span.block as usize].text;
    let first = page.spans.partition_point(|span| text(span).end <= start);
    let count = page.spans[first..]
        .iter()
        .take_while(|span| text(span).start < end)
        .count();
    first..first + count
}

/// The page x of a document offset on a line, from the line's own layout.
fn x_at(line: &LineGeom, offset: u32) -> f32 {
    if offset <= line.doc_start {
        return line.x0;
    }
    if offset >= line.doc_end {
        return line.x1;
    }
    let Some(at) = line.source.inline_at(offset) else {
        return line.x0;
    };
    if at >= line.end {
        return line.x1;
    }
    let Some(cluster) = Cluster::from_byte_index(&line.layout, at) else {
        return line.x0;
    };
    line.x + line.shift + cluster.visual_offset().unwrap_or(0.0)
}
