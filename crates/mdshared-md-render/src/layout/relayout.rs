//! Measuring blocks and correcting the layout in place.
//!
//! The renderer keeps an anchor for the viewport: a block and the offset of the viewport's top
//! from that block's top. A correction to a block above the anchor moves the anchor block, and
//! the viewport with it, so what is on screen stays where it was; a correction to the anchor block
//! or below it leaves the top alone. `top()` reads the anchored top back for the shell.
//!
//! A kept frame survives a correction above it when the shift is a whole number of rows (only
//! its `top` moves); any other correction that reaches what it shows marks it stale, and the next
//! frame is drawn whole with `band = None` rather than with a shift that would be wrong.

use super::floats::{Float, FloatBook};
use super::page::{Measure, top_level};
use super::pager::Pager;
use super::paint::CachedBlock;
use super::prose::in_list_item;
use super::store::Slot;
use super::{DocumentRenderer, Options, PageLayout};
use crate::image::DecodedImage;
use mdshared_md_core::model::{BlockKind, Document, NONE, SpanKind};
use std::collections::BTreeSet;
use std::rc::Rc;

/// Where the viewport is: a block (`index`; the footnote list is the index after the last block)
/// and the offset of the viewport's top from that block's top, which may be negative (a jump
/// leaves a margin above its target).
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Anchor {
    pub(super) index: usize,
    pub(super) offset: f32,
}

#[derive(Default)]
pub(super) struct ViewState {
    pub(super) anchor: Anchor,
    /// The viewport height of the last frame or jump, for clamping `top()`.
    pub(super) height: f32,
    /// The kept frame's first and last block index, while it still shows the layout.
    pub(super) span: Option<(usize, usize)>,
    /// Corrections above the kept frame since it was drawn, device px.
    pub(super) shift: f32,
    /// A correction reached what the kept frame shows; the next frame is drawn whole.
    pub(super) stale: bool,
    /// Page rows where an animated image changed frame since the kept frame was drawn.
    pub(super) repaint: Option<(f32, f32)>,
    /// Blocks invalidated by details, floats or image arrivals, in page order.
    pub(super) pending: BTreeSet<usize>,
    /// Top-level blocks with list pictures, found once per layout when a cap changes in place.
    /// These keep their previous heights as estimates until something actually measures them.
    pub(super) cap_blocks: Option<Vec<usize>>,
    /// Refinement's two cursors: the next index to look at from the anchor down, and from the
    /// top of the page. Each only moves forward, so a whole refinement looks at each block once.
    pub(super) ahead: usize,
    pub(super) behind: usize,
}

/// Something to bring into view with [`DocumentRenderer::jump_to`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Jump {
    /// A block, nested or not: its top-level block goes to the top of the viewport.
    Block(u32),
    /// A footnote entry, by the number the text shows.
    Footnote(u32),
    /// An offset into `Document::text`: the line holding it goes to the top (a find match).
    Text(u32),
}

/// What the shell decided about a remote image, for [`DocumentRenderer::set_remote`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteState {
    /// Being fetched: the placeholder (or a reserved box) until it arrives.
    Pending,
    /// Not permitted: the placeholder stays.
    Blocked,
}

impl DocumentRenderer {
    /// Changes the list-picture cap while retaining the current layout. Pass the same unchanged
    /// document used to build that layout. After replacing or editing a document, call
    /// [`layout`](Self::layout) first, even when its length and block count are unchanged.
    ///
    /// Affected blocks keep their previous heights as estimates until they are measured again.
    /// Use [`measure_view_sized`](Self::measure_view_sized) to settle a viewport before querying it.
    /// With no matching layout, this acts like [`set_list_picture_cap`](Self::set_list_picture_cap).
    pub fn set_list_picture_cap_for_layout(&mut self, doc: &Document, on: bool) {
        if self.list_pictures == on {
            return;
        }
        let Some(page) = self
            .page
            .as_ref()
            .filter(|page| page.shape == (doc.text.len(), doc.blocks.len()))
        else {
            self.set_list_picture_cap(on);
            return;
        };
        self.list_pictures = on;
        if doc.images.is_empty() {
            return;
        }
        let candidates = self.view.cap_blocks.get_or_insert_with(|| {
            page.spans
                .iter()
                .enumerate()
                .filter(|(_, span)| has_list_picture(doc, span.block))
                .map(|(index, _)| index)
                .collect()
        });
        let affected: Vec<_> = candidates
            .iter()
            .copied()
            .filter(|&index| page.measure_at(index) != Measure::Estimated)
            .collect();
        if !affected.is_empty() {
            self.view.ahead = 0;
            self.view.behind = 0;
        }
        for index in affected {
            self.mark_unmeasured(index);
        }
    }

    /// Lays out every block now, loading every image, formula and diagram: the eager form of
    /// [`layout`](Self::layout), for tests and one-shot renders.
    pub fn layout_exact(&mut self, doc: &Document, options: &Options) -> &PageLayout {
        self.start_layout(doc, options);
        let count = self.page.as_ref().map_or(0, PageLayout::len);
        for index in 0..=count {
            // Only the block being measured is protected from eviction.
            self.store.begin_frame();
            self.measure(doc, index, true, false);
            // Place the next block now, so it is measured at its own top; the settle below adds
            // the same heights in the same order.
            if let Some(page) = self.page.as_mut() {
                let y = page.y_at(index) + page.height_at(index);
                match page.spans.get_mut(index + 1) {
                    Some(span) => span.y = y,
                    None if index < count => page.foot.y = y,
                    None => {}
                }
            }
        }
        self.settle();
        self.page.as_ref().expect("laid out")
    }

    /// A fresh layout with every height still zero and nothing measured.
    pub(super) fn start_layout(&mut self, doc: &Document, options: &Options) {
        self.drop_layout();
        let spans = doc
            .children(NONE)
            .map(|block| super::BlockBox {
                block,
                y: 0.0,
                height: 0.0,
            })
            .collect();
        self.floats = FloatBook::new(doc, doc.children(NONE));
        let mut page = PageLayout::new(doc, options, spans);
        if !doc.footnotes.iter().any(|f| f.number > 0 && f.defined) {
            let count = page.len();
            page.set(count, 0.0, Measure::Exact);
        }
        self.page = Some(page);
        self.options = Some(options.clone());
    }

    /// Forgets the layout and everything drawn from it. The image store stays.
    pub(super) fn drop_layout(&mut self) {
        self.page = None;
        self.options = None;
        self.cache.clear();
        self.frame = None;
        self.uses.clear();
        self.floats = FloatBook::default();
        if !self.undrawn.is_empty() {
            self.undrawn.clear();
            self.undrawn_changes += 1;
        }
        self.view = ViewState::default();
    }

    /// Lays out again if there is no layout or it was made for other options.
    pub(super) fn ensure_layout(&mut self, doc: &Document, options: &Options) {
        let fresh = self
            .options
            .as_ref()
            .is_some_and(|known| known.same_layout(options))
            && self
                .page
                .as_ref()
                .is_some_and(|page| page.shape == (doc.text.len(), doc.blocks.len()));
        if !fresh {
            self.layout(doc, options);
        }
    }

    /// Lays out block `index` (the footnote list for `len()`) at its current top and records its
    /// height. `allow` lets the pass decode and run engine jobs; `keep` caches the paints and caret
    /// geometry for frames and hit tests, relative to the whole row above the top (see
    /// [`CachedBlock`]). True when the height changed.
    ///
    /// A block beside a floated image needs the floats the block before it left open, so the
    /// blocks that decide that are measured first if they have not been (`floats_before`).
    pub(super) fn measure(
        &mut self,
        doc: &Document,
        index: usize,
        allow: bool,
        keep: bool,
    ) -> bool {
        let open = self.floats_before(doc, index);
        self.measure_with(doc, index, open.as_deref().unwrap_or(&[]), allow, keep)
    }

    /// The floats open at the top of block `index`: what the block before it leaves.
    ///
    /// With no block before it that holds a floated image there are none, and nothing is looked
    /// up. Otherwise the nearest measured block before it knows; the unmeasured blocks between
    /// them pass floats on only by being laid out, so when that block left some open they are
    /// measured in order until the floats are closed. When nothing back to the last block with a
    /// floated image is measured, the walk starts at that block, whose own top is found the same
    /// way. Every layout order walks the same blocks from the same starting state, so the answer
    /// is the same in every order.
    fn floats_before(&mut self, doc: &Document, index: usize) -> Option<Rc<[Float]>> {
        if self.floats.none_before(index) {
            return None;
        }
        let page = self.page.as_ref()?;
        if index >= page.len() {
            // The last block holds whatever is still open, so the footnote list starts clear.
            return None;
        }
        // Back to where the state is known: a measured block, or the start of the first run.
        let mut from = index;
        let mut open = None;
        while let Some(starter) = self.floats.starter_before(from) {
            let known = (starter..from)
                .rev()
                .find(|&k| page.measure_at(k) != Measure::Estimated);
            if let Some(known) = known {
                open = self.floats.out(known);
                from = known + 1;
                break;
            }
            from = starter;
        }
        // Forward from there. Where nothing is open, nothing changes until the next block that
        // can start a float, so the blocks between stay as they are.
        let mut at = from;
        while at < index {
            if open.is_none() && !self.floats.is_starter(at) {
                at = self.floats.starter_from(at).map_or(index, |s| s.min(index));
                continue;
            }
            self.measure_with(doc, at, open.as_deref().unwrap_or(&[]), true, false);
            open = self.floats.out(at);
            at += 1;
        }
        open
    }

    /// Lays out block `index` below a block that left `open` and records its height and the
    /// floats it leaves open in turn. When those change, the next block is measured again.
    fn measure_with(
        &mut self,
        doc: &Document,
        index: usize,
        open: &[Float],
        allow: bool,
        keep: bool,
    ) -> bool {
        let (Some(page), Some(options)) = (self.page.as_ref(), self.options.as_ref()) else {
            return false;
        };
        let block = page.spans.get(index).map(|span| span.block);
        let last = index + 1 == page.len();
        // A block of a floated run is laid out with everything it draws: a stand-in for an
        // image would make the blocks after it guesses too.
        let allow = allow || !open.is_empty() || self.floats.is_starter(index);
        let top = page.y_at(index);
        let base = top.floor();
        let bounded = self.list_pictures
            || self
                .view
                .cap_blocks
                .as_ref()
                .is_some_and(|blocks| blocks.binary_search(&index).is_ok());
        self.store.bound_measurement(bounded);
        let mut pager = Pager::new(
            doc,
            options,
            &mut self.fonts,
            &mut self.layouts,
            keep,
            &mut self.store,
            &self.details,
            self.gap,
        );
        pager.list_pictures = self.list_pictures;
        pager.allow = allow;
        pager.max_y = f32::MAX;
        pager.y = top;
        pager.floats_in(open);
        match block {
            Some(block) => {
                let (left, width, color) = (pager.left, pager.content_width(), pager.theme.text);
                pager.block(block, left, width, color, 0);
                if last {
                    pager.end_floats(0);
                }
            }
            None => pager.footnotes(),
        }
        let mut left_open = pager.floats_out();
        for float in &mut left_open {
            if float.owner == u32::MAX {
                float.owner = index as u32;
            }
        }
        let height = pager.y - top;
        let measure = if pager.provisional {
            Measure::Provisional
        } else {
            Measure::Exact
        };
        let used = std::mem::take(&mut pager.used);
        let undrawn = std::mem::take(&mut pager.undrawn);
        let notes = std::mem::take(&mut pager.notes);
        let mut paints = std::mem::take(&mut pager.paints);
        let mut lines = std::mem::take(&mut pager.hits);
        let mut sources = std::mem::take(&mut pager.sources);
        let mut images = std::mem::take(&mut pager.image_hits);
        let mut tasks = std::mem::take(&mut pager.tasks);
        let mut codes = std::mem::take(&mut pager.codes);
        let mut floats = std::mem::take(&mut pager.float_boxes);
        drop(pager);
        self.store.bound_measurement(false);
        match block {
            Some(block) if keep => {
                paints.iter_mut().for_each(|paint| paint.shift(-base));
                lines.iter_mut().for_each(|line| line.shift(-base));
                sources.iter_mut().for_each(|source| source.shift(-base));
                images.iter_mut().for_each(|image| image.shift(-base));
                tasks.iter_mut().for_each(|task| task.shift(-base));
                codes.iter_mut().for_each(|code| code.shift(-base));
                floats.iter_mut().for_each(|float| float.shift(-base));
                let phase = top - base;
                self.cache.insert(
                    block,
                    CachedBlock {
                        paints,
                        lines,
                        sources,
                        images,
                        tasks,
                        codes,
                        floats,
                        phase,
                    },
                );
            }
            Some(_) => {}
            None => {
                if let Some(page) = self.page.as_mut() {
                    page.foot.notes = notes.into_iter().map(|(n, y)| (n, y - top)).collect();
                }
            }
        }
        for range in undrawn {
            if let Err(at) = self.undrawn.binary_search(&range) {
                self.undrawn.insert(at, range);
                self.undrawn_changes += 1;
            }
        }
        for id in used {
            self.uses.entry(id).or_default().insert(index as u32);
        }
        let changed = self.correct(index, height, measure);
        if block.is_some() && self.floats.set_out(index, left_open) && !last {
            // The next block was laid out beside other floats, or beside none.
            self.invalidate(index + 1);
        }
        changed
    }

    /// Records a block's new height, noting what that does to the kept frame.
    pub(super) fn correct(&mut self, index: usize, height: f32, measure: Measure) -> bool {
        let Some(page) = self.page.as_mut() else {
            return false;
        };
        let old = page.height_at(index);
        let changed = page.set(index, height, measure);
        if changed && let Some((first, last)) = self.view.span {
            if index < first {
                self.view.shift += height - old;
            } else if index <= last {
                self.view.stale = true;
            }
        }
        changed
    }

    /// Queues a block whose changed layout must be applied before the next query or frame.
    pub(super) fn invalidate(&mut self, index: usize) {
        self.mark_unmeasured(index);
        self.view.pending.insert(index);
    }

    /// Drops cached paints and keeps the old height until this block is measured again.
    fn mark_unmeasured(&mut self, index: usize) {
        let Some(page) = self.page.as_mut() else {
            return;
        };
        if let Some(span) = page.spans.get(index) {
            self.cache.remove(&span.block);
        }
        let height = page.height_at(index);
        page.set(index, height, Measure::Estimated);
        // The kept frame shows the block, or a floated image of it that hangs into the frame.
        if let Some((first, last)) = self.view.span
            && ((first..=last).contains(&index)
                || (index < first && self.floats.owners(first).binary_search(&index).is_ok()))
        {
            self.view.stale = true;
        }
    }

    /// Measures the blocks invalidated since the last call and rebuilds positions. A block whose
    /// open floats changed invalidates the one after it, so this goes on until nothing is left.
    pub(super) fn correct_pending(&mut self, doc: &Document) {
        while let Some(index) = self.view.pending.pop_first() {
            let estimated = self
                .page
                .as_ref()
                .is_some_and(|page| page.measure_at(index) == Measure::Estimated);
            if estimated {
                self.measure(doc, index, true, true);
            }
        }
        self.settle();
    }

    /// Rebuilds positions after a batch of corrections and carries the kept frame along: a whole
    /// row shift above it moves its `top`, anything else makes it stale.
    pub(super) fn settle(&mut self) -> bool {
        let Some(page) = self.page.as_mut() else {
            return false;
        };
        let moved = page.settle();
        if self.view.shift != 0.0 {
            let shift = self.view.shift;
            self.view.shift = 0.0;
            match self.frame.as_mut() {
                Some(frame) if !self.view.stale && shift.fract() == 0.0 => frame.top += shift,
                _ => self.view.stale = true,
            }
        }
        if self.view.stale {
            self.view.span = None;
        }
        moved
    }

    /// Whether block `index` can be drawn as it is: measured with everything loaded and, for a
    /// top-level block, its paints cached.
    pub(super) fn ready(&self, index: usize) -> bool {
        let Some(page) = self.page.as_ref() else {
            return true;
        };
        page.measure_at(index) == Measure::Exact
            && page.spans.get(index).is_none_or(|span| {
                self.cache
                    .get(&span.block)
                    .is_some_and(|cached| cached.fits(span.y))
            })
    }

    /// The anchored viewport top, unclamped.
    fn anchor_top(&self) -> f32 {
        let anchor = self.view.anchor;
        self.page
            .as_ref()
            .map_or(0.0, |page| page.y_at(anchor.index) + anchor.offset)
    }

    /// The viewport top in the current coordinates: where the anchor is now, clamped to the page.
    /// A shell reads this after any call that may have corrected the layout and adopts it as its
    /// scroll offset. `None` before a layout.
    pub fn top(&self) -> Option<f32> {
        let page = self.page.as_ref()?;
        let max = (page.total_height - self.view.height).max(0.0);
        Some(self.anchor_top().clamp(0.0, max))
    }

    /// Moves the viewport's anchor to page row `top` in the current coordinates: the shell
    /// scrolled. [`view_frame`](Self::view_frame) does this itself.
    pub fn set_top(&mut self, top: f32) {
        let Some(page) = self.page.as_ref() else {
            return;
        };
        let count = page.len();
        let index = if page.foot.height > 0.0 && top >= page.foot.y {
            count
        } else {
            page.index_at(top).unwrap_or(count)
        };
        self.view.anchor = Anchor {
            index,
            offset: top - page.y_at(index),
        };
    }

    /// Measures every block the viewport of `height` rows at the anchor shows, keeping the anchor,
    /// until nothing on screen is left to measure. Returns the clamped top.
    pub(super) fn settle_view(&mut self, doc: &Document, height: f32) -> f32 {
        loop {
            self.correct_pending(doc);
            let Some(page) = self.page.as_ref() else {
                return 0.0;
            };
            let max = (page.total_height - height).max(0.0);
            let top = self.anchor_top().clamp(0.0, max);
            let bottom = top + height;
            let count = page.len();
            let mut index = page.first_below(top);
            // The blocks whose floated images hang into the viewport from above are drawn too.
            let mut need: Vec<usize> = self
                .floats
                .owners(index)
                .into_iter()
                .filter(|&owner| !self.ready(owner))
                .collect();
            while index <= count && page.y_at(index) < bottom {
                if !self.ready(index) {
                    need.push(index);
                }
                index += 1;
            }
            if need.is_empty() {
                return top;
            }
            for index in need {
                self.measure(doc, index, true, true);
            }
        }
    }

    /// Brings a block or a footnote entry to `margin` device px below the top of a viewport of
    /// `height` rows, measuring what that viewport shows first so the target lands exactly even
    /// while heights elsewhere are estimates. Returns the new top, which the next
    /// [`view_frame`](Self::view_frame) should be given; `None` when the target is not on the page.
    pub fn jump_to(
        &mut self,
        doc: &Document,
        options: &Options,
        target: Jump,
        margin: f32,
        height: f32,
    ) -> Option<f32> {
        self.ensure_layout(doc, options);
        self.store.begin_frame();
        self.correct_pending(doc);
        let anchor = match target {
            Jump::Block(block) => {
                let top = top_level(doc, block)?;
                let index = self.page.as_ref()?.index_of(top)?;
                Anchor {
                    index,
                    offset: -margin,
                }
            }
            Jump::Text(offset) => {
                let top = top_level(doc, doc.block_at(offset)?)?;
                let index = self.page.as_ref()?.index_of(top)?;
                if !self.ready(index) {
                    self.measure(doc, index, true, true);
                    self.correct_pending(doc);
                }
                let span = self.page.as_ref()?.spans[index];
                let cached = self.cache.get(&span.block)?;
                // The line holding the offset, or the first one after it.
                let line = cached
                    .lines
                    .iter()
                    .filter(|line| line.doc_end > offset)
                    .min_by(|a, b| a.top.total_cmp(&b.top))
                    .or(cached.lines.first());
                let line_top = line.map_or(0.0, |line| line.top - cached.phase);
                Anchor {
                    index,
                    offset: line_top - margin,
                }
            }
            Jump::Footnote(number) => {
                let count = self.page.as_ref()?.len();
                if !self.ready(count) {
                    self.measure(doc, count, true, true);
                }
                self.correct_pending(doc);
                let page = self.page.as_ref()?;
                let (_, y) = page.foot.notes.iter().find(|(n, _)| *n == number)?;
                Anchor {
                    index: count,
                    offset: y - margin,
                }
            }
        };
        self.view.anchor = anchor;
        self.view.height = height.max(1.0);
        let top = self.settle_view(doc, height.max(1.0));
        Some(top)
    }

    /// Opens or closes a `<details>`. Only the top-level block holding it is measured again, by the
    /// next frame, jump, hit test or selection; its cached paints go, everything else stays.
    pub fn set_details(&mut self, doc: &Document, block: u32, open: bool) {
        if self.details.insert(block, open) == Some(open) {
            return;
        }
        let index = top_level(doc, block).and_then(|top| self.page.as_ref()?.index_of(top));
        if let Some(index) = index {
            self.invalidate(index);
        }
    }

    /// Delivers a remote image the shell fetched (`None`: the fetch failed), by the URL the
    /// document wrote. Blocks that use it are measured again by the next call that has the
    /// document (see [`set_details`](Self::set_details)). True
    /// when the current layout uses it, so the shell knows to draw again.
    pub fn image_arrived(&mut self, url: &str, image: Option<DecodedImage>) -> bool {
        let slot = match image {
            Some(image) => Slot::Ready(Rc::new(image)),
            None => Slot::Failed,
        };
        let (id, changed) = self.store.set_remote(url.trim(), slot, 1.0);
        changed && self.reflow_users(id)
    }

    /// Delivers the bytes a shell fetched for a remote image (`None`: the fetch failed). Raster
    /// formats are decoded as they are; an SVG is rasterized at the device `scale`, so a badge is
    /// as sharp as the text around it. A shell that changes scale delivers its SVGs again. True
    /// when the current layout uses the image.
    pub fn remote_arrived(&mut self, url: &str, bytes: Option<&[u8]>, scale: f32) -> bool {
        let (image, density) = match bytes {
            Some(bytes) if crate::image::looks_like_svg(bytes) => {
                self.store.count_engine_job();
                (crate::engine::render_svg_at(bytes, scale), scale)
            }
            Some(bytes) => (crate::image::decode(bytes), 1.0),
            None => (None, 1.0),
        };
        let slot = match image {
            Some(image) => Slot::Ready(Rc::new(image)),
            None => Slot::Failed,
        };
        let (id, changed) = self.store.set_remote(url.trim(), slot, density);
        if changed && let Some(bytes) = bytes {
            self.store.offer(id, std::borrow::Cow::Borrowed(bytes));
        }
        changed && self.reflow_users(id)
    }

    /// Records that a remote image is being fetched or will not be. A block whose image had a
    /// declared size keeps its box either way. True when the current layout uses it.
    pub fn set_remote(&mut self, url: &str, state: RemoteState) -> bool {
        let slot = match state {
            RemoteState::Pending => Slot::Pending,
            RemoteState::Blocked => Slot::Blocked,
        };
        let (id, changed) = self.store.set_remote(url.trim(), slot, 1.0);
        changed && self.reflow_users(id)
    }

    /// Remote image URLs that laid-out blocks met and nobody has decided about yet (each once),
    /// for the shell to fetch, or to block with [`set_remote`](Self::set_remote). An image evicted
    /// from the store comes back here, since the renderer cannot fetch it again itself.
    pub fn take_remote_requests(&mut self) -> Vec<String> {
        self.store.take_remote()
    }

    /// Invalidates every block that used store id `id`.
    fn reflow_users(&mut self, id: u32) -> bool {
        let users = self.uses.remove(&id).unwrap_or_default();
        for &index in &users {
            self.invalidate(index as usize);
        }
        !users.is_empty()
    }
}

/// Whether any paragraph or tight list text in this top-level block can draw a capped picture.
fn has_list_picture(doc: &Document, top: u32) -> bool {
    let Some(root) = doc.blocks.get(top as usize) else {
        return false;
    };
    let Some(blocks) = doc.blocks.get(top as usize..root.end as usize) else {
        return false;
    };
    blocks.iter().enumerate().any(|(offset, block)| {
        matches!(block.kind, BlockKind::Paragraph { .. } | BlockKind::Plain)
            && doc.spans.get(block.spans.usize()).is_some_and(|spans| {
                spans
                    .iter()
                    .any(|span| matches!(span.kind, SpanKind::Image(_)))
            })
            && in_list_item(doc, top + offset as u32)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdshared_text::image::{Image, encode_png};
    use std::fmt::Write;

    #[test]
    fn picture_users_and_pending_blocks_are_sets_and_cap_candidates_are_reused() {
        let doc = mdshared_md_core::parse(
            "- ![a](https://example.invalid/shot.png) ![b](https://example.invalid/shot.png)\n\nBetween.\n\n- ![c](https://example.invalid/shot.png)\n",
        );
        let mut renderer = DocumentRenderer::new();
        renderer.layout_exact(&doc, &Options::default());
        let users = renderer.uses.values().next().unwrap();
        assert_eq!(users, &std::collections::HashSet::from([0, 2]));
        renderer.invalidate(2);
        renderer.invalidate(2);
        assert_eq!(renderer.view.pending, BTreeSet::from([2]));

        renderer.set_list_picture_cap_for_layout(&doc, true);
        let blocks = renderer.view.cap_blocks.as_mut().unwrap();
        assert_eq!(blocks, &[0, 2]);
        // Reserve extra space so rebuilding the index cannot accidentally have the same capacity.
        blocks.reserve(64);
        let capacity = blocks.capacity();
        renderer.set_list_picture_cap_for_layout(&doc, false);
        assert_eq!(
            renderer.view.cap_blocks.as_ref().unwrap().capacity(),
            capacity
        );
    }

    #[test]
    fn a_single_long_list_releases_offscreen_pixels_during_a_cap_change() {
        let dir = std::env::temp_dir().join(format!("cap-long-list-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bytes = 500 * 180 * 4;
        let picture = encode_png(&Image::new(500, 180, vec![255; bytes]).unwrap());
        let mut text = String::new();
        for i in 0..8 {
            std::fs::write(dir.join(format!("shot{i}.png")), &picture).unwrap();
            writeln!(text, "- ![picture](shot{i}.png)").unwrap();
        }
        let doc = mdshared_md_core::parse(&text);
        let options = Options {
            width: 900.0,
            base_dir: Some(dir.clone()),
            ..Options::default()
        };
        let mut renderer = DocumentRenderer::new();
        let budget = (bytes * 2) as u64;
        renderer.store = super::super::store::ImageStore::new(budget);
        assert_eq!(renderer.layout_exact(&doc, &options).blocks().len(), 1);
        assert!(renderer.image_stats().bytes > budget);

        renderer.set_list_picture_cap_for_layout(&doc, true);
        let pixels = renderer
            .view_frame_sized(&doc, &options, 0.0, (900, 120))
            .bitmap
            .pixels
            .clone();
        let after = renderer.image_stats();
        assert!(after.bytes <= budget, "{after:?}");

        let mut fresh = DocumentRenderer::new();
        fresh.set_list_picture_cap(true);
        assert_eq!(
            fresh
                .view_frame_sized(&doc, &options, 0.0, (900, 120))
                .bitmap
                .pixels,
            pixels
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn toggling_the_cap_leaves_other_picture_blocks_unmeasured_and_out_of_the_store() {
        let dir = std::env::temp_dir().join(format!("cap-lazy-reload-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bytes = 500 * 180 * 4;
        let picture = encode_png(&Image::new(500, 180, vec![255; bytes]).unwrap());
        let mut text = String::new();
        for i in 0..8 {
            std::fs::write(dir.join(format!("shot{i}.png")), &picture).unwrap();
            writeln!(text, "- ![picture](shot{i}.png)\n\nBetween pictures.\n").unwrap();
        }
        let doc = mdshared_md_core::parse(&text);
        let options = Options {
            width: 900.0,
            base_dir: Some(dir.clone()),
            ..Options::default()
        };
        let mut renderer = DocumentRenderer::new();
        renderer.store = super::super::store::ImageStore::new((bytes * 2) as u64);
        renderer.layout_exact(&doc, &options);
        let before = renderer.image_stats();
        assert_eq!(before.decodes, 8);
        renderer.set_list_picture_cap_for_layout(&doc, true);
        renderer.view_frame_sized(&doc, &options, 0.0, (900, 120));

        let after = renderer.image_stats();
        assert_eq!(after.decodes - before.decodes, 1, "{before:?}, {after:?}");
        assert!(after.bytes <= (bytes * 2) as u64);
        assert_eq!(renderer.page_layout().unwrap().estimated_blocks(), 7);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
