//! Hit testing: the per-line caret geometry ([`LineGeom`]) kept with each cached block, and
//! [`DocumentRenderer::hit_test`], which turns a page point into a document offset, a link, a
//! footnote reference or a `<details>` summary.

use super::inline::Inline;
use super::{Code, DocumentRenderer, Hit, ImageHit, Options, Source};
use crate::text::Brush;
use mdshared_md_core::model::{BlockKind, Document, NONE, SpanKind};
use parley::{Cluster, ClusterSide, Layout};
use std::rc::Rc;

/// One laid-out line: where it sits, what text it covers and the layout that owns it, so a click
/// can be resolved back to a document offset without keeping a caret table per glyph.
#[derive(Clone)]
pub(super) struct LineGeom {
    pub(super) top: f32,
    pub(super) bottom: f32,
    /// The layout this line belongs to, and where its origin sits in page coordinates.
    pub(super) layout: Rc<Layout<Brush>>,
    pub(super) source: Rc<Inline>,
    pub(super) x: f32,
    pub(super) y: f32,
    /// How far in from the layout's left edge the line starts: not zero beside a float at the
    /// left. Cluster offsets are measured from there.
    pub(super) shift: f32,
    /// The line's inline byte range.
    pub(super) end: usize,
    /// The line's x range: start and end of the text, in page coordinates.
    pub(super) x0: f32,
    pub(super) x1: f32,
    /// The document offsets the line covers.
    pub(super) doc_start: u32,
    pub(super) doc_end: u32,
}

impl LineGeom {
    pub(super) fn shift(&mut self, dy: f32) {
        self.top += dy;
        self.bottom += dy;
        self.y += dy;
    }
}

/// Where a rendered formula or diagram sits, relative to its block like the lines, so a point
/// inside the picture can be told from one beside it.
#[derive(Clone, Copy)]
pub(super) struct SourceBox {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) w: f32,
    pub(super) h: f32,
    pub(super) source: Source,
}

impl Code {
    pub(super) fn shift(&mut self, dy: f32) {
        self.rect.y += dy;
    }
}

impl SourceBox {
    pub(super) fn shift(&mut self, dy: f32) {
        self.y += dy;
    }
}

/// Where a task-list box is drawn, relative to its block like the lines, and the block whose
/// text it starts.
#[derive(Clone, Copy)]
pub(super) struct TaskBox {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) w: f32,
    pub(super) h: f32,
    pub(super) block: u32,
}

impl TaskBox {
    pub(super) fn shift(&mut self, dy: f32) {
        self.y += dy;
    }
}

/// Where a floated image is drawn, relative to its block like the lines. It can reach below the
/// block, over the rows of the blocks beside it.
#[derive(Clone, Copy)]
pub(super) struct FloatBox {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) w: f32,
    pub(super) h: f32,
    /// The leaf block the image was written in, and its offset in `Document::text`.
    pub(super) block: u32,
    pub(super) at: u32,
    /// The store id of a drawn image. A reserved box still has a location and link.
    pub(super) id: Option<u32>,
    /// The link around this image's own span. Two floated images written one after the other
    /// are at the same offset of `Document::text` (an image has no text of its own), so the
    /// offset cannot tell their links apart: each box keeps its own.
    pub(super) link: Option<u32>,
}

/// Where an inline picture is drawn, relative to its block like the lines, with its store id
/// and whether the list-picture cap drew it smaller, so a click can name the picture and say
/// it opens whole. A picture whose pixels are not here yet (a reserved box) is not recorded.
#[derive(Clone, Copy)]
pub(super) struct ImageHitBox {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) w: f32,
    pub(super) h: f32,
    pub(super) id: u32,
    pub(super) capped: bool,
    /// The picture's offset and owning block, and the link around its image span.
    pub(super) at: u32,
    pub(super) block: u32,
    pub(super) link: Option<u32>,
}

impl ImageHitBox {
    pub(super) fn shift(&mut self, dy: f32) {
        self.y += dy;
    }

    /// Matches the bitmap's independently rounded origin and size. The block's paint
    /// origin is added before snapping the page row, as in the frame's paint list.
    fn contains(&self, x: f32, y: f32, origin: f32) -> bool {
        let column = x - self.x.round();
        let row = y - (self.y + origin).round();
        (0.0..self.w.round().max(1.0)).contains(&column)
            && (0.0..self.h.round().max(1.0)).contains(&row)
    }
}

impl FloatBox {
    pub(super) fn shift(&mut self, dy: f32) {
        self.y += dy;
    }
}

/// The text position of a picture, independent of the nearest caret used in its public hit.
struct PictureText {
    at: u32,
    block: u32,
}

impl DocumentRenderer {
    /// What is at page position `x, y`: the document offset, plus a link or footnote reference when
    /// the point is over one. Lays out the one block that was hit if the frame has not painted it
    /// yet, so this works before or after [`view_frame`](Self::view_frame) for that row.
    pub fn hit_test(&mut self, doc: &Document, options: &Options, x: f32, y: f32) -> Option<Hit> {
        self.hit_with_picture_text(doc, options, x, y)
            .map(|(hit, _)| hit)
    }

    /// The initial selection range for a press in page device pixels. A single click uses the
    /// hit's caret, a double click selects a word, and three or more select the block's text.
    /// On a picture, the word or block comes from the block that owns the image span. A
    /// picture-only block gives an empty selection even when the following block uses its offset.
    pub fn selection_anchor_at(
        &mut self,
        doc: &Document,
        options: &Options,
        x: f32,
        y: f32,
        clicks: u32,
    ) -> Option<(u32, u32)> {
        let (hit, picture) = self.hit_with_picture_text(doc, options, x, y)?;
        let (offset, block) = match picture {
            Some(picture) if clicks > 1 => (picture.at, Some(picture.block)),
            _ => (hit.offset, None),
        };
        Some(mdshared_md_core::select::click_range(
            doc, offset, clicks, block,
        ))
    }

    /// A hit and, for a picture, the text position of its image span.
    fn hit_with_picture_text(
        &mut self,
        doc: &Document,
        options: &Options,
        x: f32,
        y: f32,
    ) -> Option<(Hit, Option<PictureText>)> {
        self.ensure_layout(doc, options);
        self.correct_pending(doc);
        let index = self.page.as_ref()?.index_at(y)?;
        if !self.ready(index) {
            self.measure(doc, index, true, true);
            self.correct_pending(doc);
        }
        if let Some(hit) = self.float_hit(doc, index, x, y) {
            return Some(hit);
        }
        let span = self.page.as_ref()?.spans[index];
        let cached = self.cache.get(&span.block)?;
        let top = span.y - cached.phase;
        let local = y - top;
        let source = cached
            .sources
            .iter()
            .find(|b| x >= b.x && x <= b.x + b.w && local >= b.y && local <= b.y + b.h)
            .map(|b| b.source);
        let picture = cached.images.iter().rev().find(|b| b.contains(x, y, top));
        // The code box under the point, in page coordinates.
        let code = cached
            .codes
            .iter()
            .find(|c| {
                let r = c.rect;
                x >= r.x && x <= r.x + r.w && local >= r.y && local <= r.y + r.h
            })
            .map(|c| {
                let mut code = *c;
                code.rect.y += top;
                code
            });
        // A little slack around the box, which is a small target.
        let scale = options.layout_scale();
        let slack = 3.0 * scale;
        let task = cached
            .tasks
            .iter()
            .find(|t| {
                x >= t.x - slack
                    && x <= t.x + t.w + slack
                    && local >= t.y - slack
                    && local <= t.y + t.h + slack
            })
            .map(|t| t.block);
        // The nearest line by height; among lines side by side, as the cells of a table row
        // are, the one the point is in or nearest to.
        let beside = |line: &LineGeom| (line.x0 - x).max(x - line.x1).max(0.0);
        let line = cached.lines.iter().min_by(|a, b| {
            distance(a, local)
                .total_cmp(&distance(b, local))
                .then_with(|| beside(a).total_cmp(&beside(b)))
                .then_with(|| a.top.total_cmp(&b.top))
        });
        // Keep the text offset for selection where there is a line. A picture on its own
        // supplies an offset the same way a display formula or a diagram does.
        let offset = match (line, source, picture) {
            (Some(line), _, _) => offset_at(line, x, local),
            (None, Some(source), _) => source.start,
            (None, None, Some(picture)) => picture.at,
            // A task item with no text is only its box.
            (None, None, None) => doc.blocks.get(task? as usize)?.text.start,
        };
        let on_text = line.is_some_and(|line| {
            let slack = 2.0 * scale;
            distance(line, local) == 0.0 && x >= line.x0 - slack && x <= line.x1 + slack
        });
        let inner = doc.block_at(offset);
        let picture_block = picture.map(|picture| picture.block);
        let mut hit = Hit {
            block: span.block,
            offset,
            link: picture.and_then(|b| b.link),
            footnote: None,
            details: picture_block
                .or(inner)
                .and_then(|block| summary_owner(doc, block)),
            task,
            source,
            image: picture.map(|b| ImageHit {
                id: b.id,
                capped: b.capped,
            }),
            code,
            on_text,
        };
        if let Some(inner) = inner {
            let spans = if on_text {
                doc.blocks[inner as usize].spans.usize()
            } else {
                0..0
            };
            for i in spans {
                let span = &doc.spans[i];
                match span.kind {
                    SpanKind::Link(link)
                        if picture.is_none() && span.start <= offset && offset < span.end =>
                    {
                        hit.link = Some(link);
                    }
                    SpanKind::FootnoteRef(note) if span.start == offset => {
                        hit.footnote = Some(note);
                    }
                    _ => {}
                }
            }
        }
        Some((
            hit,
            picture.map(|picture| PictureText {
                at: picture.at,
                block: picture.block,
            }),
        ))
    }
}

impl DocumentRenderer {
    /// A point on a floated image: the image's own block and position, and the link it sits in.
    /// The image can hang over the rows of the blocks after its own, so the blocks whose floats
    /// are open at block `index` are asked as well as that block.
    fn float_hit(
        &mut self,
        doc: &Document,
        index: usize,
        x: f32,
        y: f32,
    ) -> Option<(Hit, Option<PictureText>)> {
        let mut owners = self.floats.owners(index);
        owners.push(index);
        for &owner in &owners {
            if !self.ready(owner) {
                self.measure(doc, owner, true, true);
            }
        }
        self.correct_pending(doc);
        let page = self.page.as_ref()?;
        for owner in owners {
            let span = *page.spans.get(owner)?;
            let Some(cached) = self.cache.get(&span.block) else {
                continue;
            };
            let local = y - (span.y - cached.phase);
            let found = cached
                .floats
                .iter()
                .find(|b| x >= b.x && x <= b.x + b.w && local >= b.y && local <= b.y + b.h);
            if let Some(found) = found {
                let hit = Hit {
                    block: span.block,
                    offset: found.at,
                    link: found.link,
                    footnote: None,
                    details: None,
                    task: None,
                    source: None,
                    image: found.id.map(|id| ImageHit { id, capped: false }),
                    code: None,
                    on_text: false,
                };
                return Some((
                    hit,
                    Some(PictureText {
                        at: found.at,
                        block: found.block,
                    }),
                ));
            }
        }
        None
    }
}

/// The disclosure whose summary contains this block. Its body does not act as a summary.
fn summary_owner(doc: &Document, mut block: u32) -> Option<u32> {
    while let Some(current) = doc.blocks.get(block as usize) {
        let parent = current.parent;
        if parent == NONE || matches!(current.kind, BlockKind::Details { .. }) {
            break;
        }
        if matches!(current.kind, BlockKind::Summary)
            && matches!(
                doc.blocks.get(parent as usize)?.kind,
                BlockKind::Details { .. }
            )
        {
            return Some(parent);
        }
        block = parent;
    }
    None
}

#[cfg(test)]
#[test]
fn a_reserved_float_preserves_its_position_without_offering_a_picture() {
    let doc = mdshared_md_core::parse(
        "<img src=\"https://example.invalid/shot.png\" width=\"180\" height=\"120\" align=\"left\">\n\nBeside the picture.",
    );
    let options = Options::default();
    let mut renderer = DocumentRenderer::new();
    renderer.view_frame_sized(&doc, &options, 0.0, (780, 400));
    let span = renderer.page_layout().unwrap().blocks()[0];
    let float = renderer.cache[&span.block].floats[0];
    let top = span.y - renderer.cache[&span.block].phase;
    let hit = renderer
        .hit_test(&doc, &options, float.x + 2.0, top + float.y + 2.0)
        .unwrap();
    assert_eq!(hit.offset, float.at);
    assert!(hit.image.is_none());
}

/// Vertical distance from `y` to a line, zero inside it.
pub(super) fn distance(line: &LineGeom, y: f32) -> f32 {
    if y < line.top {
        line.top - y
    } else if y > line.bottom {
        y - line.bottom
    } else {
        0.0
    }
}

/// The document offset under a point on a line, using the line's own layout for the search.
fn offset_at(line: &LineGeom, x: f32, y: f32) -> u32 {
    let px = (x - line.x).max(0.0);
    let py = y - line.y;
    let Some((cluster, side)) = Cluster::from_point(&line.layout, px, py) else {
        return line.doc_start;
    };
    let range = cluster.text_range();
    let at = if side == ClusterSide::Right {
        range.end
    } else {
        range.start
    };
    line.source.doc_at(at).unwrap_or(line.doc_start)
}
