//! The loop that draws the page for an editor: in mdview's process (`mdview --preview-server`,
//! [`serve_stdio`]) or on a thread of the editor's own ([`serve`]).

mod scroll_sync;
#[cfg(test)]
mod tests;

use scroll_sync::{Sync, knots};

use crate::wire::{self, BlockLines, Copied, Picture, Pointer, Request, Update};
use mdshared_md_core::model::Document;
use mdshared_md_render::{
    DARK, DecodedImage, DocumentRenderer, Gap, Hit, ImageHit, Jump, LIGHT, Options,
};
use std::io::{self, BufReader, BufWriter, Write};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

/// Where a followed line goes: this far below the pane's top (logical px), as mdview puts a
/// line it jumps to.
const MARGIN: f32 = 24.0;
/// Refining one viewport can move the row that the sync map chooses for the same line.
const ALIGN_PASSES: usize = 4;

/// A single press while pictures can open. A press on text has no image hit.
struct PicturePress {
    point: (f32, f32),
    hit: Option<ImageHit>,
}

/// The state of one preview: the document, the pane and where the page is.
pub struct Server {
    renderer: DocumentRenderer,
    doc: Option<Document>,
    options: Options,
    /// The pane in device pixels; nothing is drawn until it is known.
    size: Option<(u32, u32)>,
    /// The last requested geometry before clamping, including the exact scale bits.
    view_request: Option<(u32, u32, u32, bool)>,
    repeat_view: bool,
    /// The unchanged renderer frame has already been replayed for a retry.
    replayed_view: bool,
    /// The page row at the pane's top, device pixels.
    top: f32,
    /// The caret's place, to show again after the text changes.
    follow: Option<(u32, u32)>,
    /// The source's line count, for the page's end in the scroll map.
    lines: u32,
    /// The editor's last screen of scrolling, `(tail, end)` in [`Request::Align`]'s units:
    /// over it the page goes on to its own bottom.
    end: Option<(f32, f32)>,
    /// The selection, two offsets into `Document::text`, anchor first, as mdview keeps it.
    selection: Option<(u32, u32)>,
    /// A press in progress: the range a drag extends from, and whether the pointer moved.
    press: Option<((u32, u32), bool)>,
    /// The selection's rectangles as the editor last got them.
    shown: Vec<[f32; 4]>,
    /// The selection (or the layout under it) changed since the editor last got it.
    selection_dirty: bool,
    /// The editor asked for the selection's text.
    copy: bool,
    /// The text the page was parsed from, as the editor sent it: where a task box's mark is.
    source: String,
    /// A task box was clicked: its mark's byte offset in `source` and its new state.
    task: Option<(u32, bool)>,
    /// The next text is the editor's answer to a tick: the page stays where it is, since the
    /// caret did not move to the box (a moved caret still comes as its own `Follow`).
    keep_top: bool,
    /// The answer to the last `Hover`, until it is sent.
    pointer: Option<Pointer>,
    /// The answer to the last `BlockAt`, until it is sent.
    block: Option<Option<BlockLines>>,
    /// [`Request::Pictures`]'s `cap`, as the renderer was told it.
    list_cap: bool,
    /// The editor has sent the picture request and uses settled preview geometry.
    picture_geometry: bool,
    /// [`Request::Pictures`]'s `open`: a click on a picture answers it whole.
    open_pictures: bool,
    /// The press in progress, while its release would answer a click.
    picture_press: Option<PicturePress>,
    /// The full-size pixels and cap flag from the last click, shared until the batch is answered.
    picture: Option<(Rc<DecodedImage>, bool)>,
    /// Something changed since the last frame (or there has been none).
    dirty: bool,
    /// The editor's copy of the frame is gone: the next frame is sent whole.
    whole: bool,
}

impl Default for Server {
    fn default() -> Self {
        Self::new()
    }
}

impl Server {
    pub fn new() -> Server {
        Server {
            renderer: DocumentRenderer::new(),
            doc: None,
            options: Options::default(),
            size: None,
            view_request: None,
            repeat_view: false,
            replayed_view: false,
            top: 0.0,
            follow: None,
            lines: 1,
            end: None,
            selection: None,
            press: None,
            shown: Vec::new(),
            selection_dirty: false,
            copy: false,
            source: String::new(),
            task: None,
            keep_top: false,
            pointer: None,
            block: None,
            list_cap: false,
            picture_geometry: false,
            open_pictures: false,
            picture_press: None,
            picture: None,
            dirty: true,
            whole: true,
        }
    }

    /// Takes a request in. Nothing is drawn until [`frame`](Self::frame). False for
    /// [`Request::Quit`].
    pub fn apply(&mut self, req: Request) -> bool {
        self.apply_with_frame_limit(req, wire::MAX_FRAME_BYTES)
    }

    fn apply_with_frame_limit(&mut self, req: Request, frame_limit: usize) -> bool {
        match req {
            Request::Text { text, base_dir } => {
                let doc = mdshared_md_core::parse(&text);
                self.lines = text.bytes().filter(|&b| b == b'\n').count() as u32 + 1;
                if self.options.base_dir != base_dir {
                    self.options.base_dir = base_dir;
                }
                // A new text is laid out anew: the renderer's own check sees only the length.
                if self.size.is_some() {
                    self.renderer.layout(&doc, &self.options);
                }
                self.doc = Some(doc);
                self.source = text;
                // The offsets were into the old text.
                self.selection = None;
                self.press = None;
                self.picture_press = None;
                self.picture = None;
                self.selection_dirty = true;
                // A tick not answered yet was found in the old text, so its offset says nothing
                // of this one: it is dropped (the click does nothing), and this text is not the
                // editor's answer to it, so the page follows the caret as for any (audit 4, E7).
                if self.task.take().is_some() {
                    self.keep_top = false;
                }
                // The page shows the caret in the new text; it stays still while it does. After a
                // tick the reader is looking at the box, not the caret: the page stays.
                if std::mem::take(&mut self.keep_top) {
                    self.renderer.set_top(self.top);
                } else if let Some((line, column)) = self.follow {
                    self.go_to(line, column);
                }
            }
            Request::View {
                width,
                height,
                scale,
                dark,
            } => {
                let request = (width, height, scale.to_bits(), dark);
                self.repeat_view = self.view_request.replace(request) == Some(request);
                // No larger than a frame can carry: a few hundred thousand px a side asked for
                // tens of gigabytes (audit 4, E10).
                let width = width.min(wire::MAX_SIDE);
                let rows = frame_limit / (width.max(1) as usize * 4);
                let height = height.min(wire::MAX_SIDE).min(rows as u32);
                let scale = if scale.is_finite() && scale > 0.1 {
                    scale.min(8.0)
                } else {
                    1.0
                };
                let options = Options {
                    width: width as f32 / scale,
                    scale,
                    theme: if dark { DARK } else { LIGHT },
                    max_height: None,
                    base_dir: self.options.base_dir.clone(),
                };
                let new_size = Some((width.max(1), height.max(1)));
                if new_size != self.size || !same(&options, &self.options) {
                    self.whole = true;
                    self.size = new_size;
                    self.options = options;
                    if let Some(doc) = &self.doc {
                        self.renderer.layout(doc, &self.options);
                    }
                    self.selection_dirty = true;
                    if let Some((line, column)) = self.follow {
                        self.go_to(line, column);
                    }
                }
            }
            Request::Follow { line, column } => {
                self.follow = Some((line, column));
                self.go_to(line, column);
            }
            Request::Scroll { by } => {
                if by.is_finite() {
                    self.top = (self.top + by).max(0.0);
                }
            }
            Request::Align { line, tail, end } => {
                self.end = (tail.is_finite() && end.is_finite()).then_some((tail, end));
                self.align(line);
            }
            Request::Press { x, y, clicks } => self.pointer_press(x, y, clicks),
            Request::Drag { x, y } => {
                self.top = self.settle_query_view(self.top);
                // Moving across a picture can leave the text offset unchanged.
                if x.is_finite()
                    && y.is_finite()
                    && self
                        .picture_press
                        .as_ref()
                        .is_some_and(|press| (x, y) != press.point)
                {
                    self.picture_press = None;
                }
                if let Some(((a, b), _)) = self.press
                    && let Some((_, offset)) = self.offset_at(x, y)
                {
                    let selection = if offset < a {
                        (b, offset)
                    } else if offset > b {
                        (a, offset)
                    } else {
                        (a, b)
                    };
                    if let Some((_, moved)) = self.press.as_mut() {
                        *moved |= offset != a;
                    }
                    if self.selection != Some(selection) {
                        self.selection = Some(selection);
                        self.selection_dirty = true;
                    }
                }
            }
            Request::Hover { x, y } => {
                self.top = self.settle_query_view(self.top);
                self.pointer = Some(self.pointer_at(x, y));
            }
            Request::Release => {
                // A click that did not move clears the selection; a drag leaves it. A click on a
                // picture, while asked for, answers it whole.
                let pressed = self.picture_press.take();
                if let Some((_, false)) = self.press.take() {
                    if self.selection.take().is_some() {
                        self.selection_dirty = true;
                    }
                    if let Some(press) = pressed {
                        self.picture = press.hit.and_then(|hit| {
                            self.renderer
                                .image_pixels(hit.id)
                                .map(|image| (image, hit.capped))
                        });
                    }
                }
            }
            Request::SelectAll => {
                if let Some(doc) = &self.doc {
                    self.selection = Some((0, doc.text.len() as u32));
                    self.selection_dirty = true;
                }
            }
            Request::Unselect => {
                self.press = None;
                if self.selection.take().is_some() {
                    self.selection_dirty = true;
                }
            }
            Request::Copy => self.copy = true,
            Request::Gap { gap } => {
                let gap = gap.map(|(first_line, last_line, height)| Gap {
                    first_line,
                    last_line,
                    height: if height.is_finite() {
                        height.max(0.0)
                    } else {
                        0.0
                    },
                });
                let empty = Document::default();
                self.renderer
                    .set_gap(self.doc.as_ref().unwrap_or(&empty), gap);
                self.selection_dirty |= self.picture_geometry;
            }
            Request::BlockAt { x, y } => {
                self.top = self.settle_query_view(self.top);
                self.block = Some(self.block_at(x, y));
            }
            Request::BlockOfLine { line } => self.block = Some(self.block_of_line(line)),
            Request::Unfollow => self.follow = None,
            Request::Pictures { cap, open } => {
                self.picture_geometry = true;
                self.open_pictures = open;
                if !open {
                    self.picture_press = None;
                    self.picture = None;
                }
                if cap != self.list_cap {
                    self.list_cap = cap;
                    if self
                        .picture_press
                        .as_ref()
                        .is_some_and(|press| press.hit.is_some())
                    {
                        self.picture_press = None;
                    }
                    if let Some(doc) = &self.doc {
                        self.renderer.set_list_picture_cap_for_layout(doc, cap);
                    } else {
                        self.renderer.set_list_picture_cap(cap);
                    }
                    self.whole = true;
                    self.selection_dirty = true;
                    if let Some((line, column)) = self.follow {
                        self.go_to(line, column);
                    }
                }
            }
            Request::Quit => return false,
        }
        self.dirty = true;
        true
    }

    /// An opted-in preview settles the requested viewport even when the last batch drew elsewhere.
    fn settle_query_view(&mut self, top: f32) -> f32 {
        if let (true, Some(doc), Some(size)) = (self.picture_geometry, &self.doc, self.size) {
            self.renderer
                .measure_view_sized(doc, &self.options, top, size)
        } else {
            top
        }
    }

    /// Moves the page so that source line `line` shows, only when that line is not in view
    /// already, so a caret moving within the pane leaves the page still.
    fn go_to(&mut self, line: u32, column: u32) {
        let (Some(doc), Some((_, height))) = (&self.doc, self.size) else {
            return;
        };
        let Some(block) = doc.block_at_line(line) else {
            return;
        };
        let text = doc.blocks[block as usize].text;
        let target = if text.is_empty() {
            Jump::Block(block)
        } else {
            Jump::Text(doc.text_at_line(line, column).unwrap_or(text.start))
        };
        let margin = MARGIN * self.options.scale;
        let height = height as f32;
        let Some(top) = self
            .renderer
            .jump_to(doc, &self.options, target, margin, height)
        else {
            return;
        };
        // The line's row is `top + margin`: in view, with a margin, the page stays.
        let row = top + margin;
        if row >= self.top + margin && row <= self.top + height - 2.0 * margin {
            self.renderer.set_top(self.top);
            return;
        }
        self.top = top.round();
    }

    /// Puts source line `line` (fractional) at the pane's top, as the editor's top is; over the
    /// editor's last screen the page goes on to its bottom ([`Sync::row`]).
    fn align(&mut self, line: f32) {
        if !line.is_finite() {
            return;
        }
        self.top = self.settle_query_view(self.top);
        let Some(sync) = self.sync() else {
            return;
        };
        let mut target = sync.row(line).round();
        if self.picture_geometry {
            for _ in 0..ALIGN_PASSES {
                self.top = self.settle_query_view(target);
                let next = self.sync().map_or(self.top, |sync| sync.row(line).round());
                if next == self.top {
                    break;
                }
                target = next;
            }
        } else {
            self.top = target;
        }
        // If the map is still changing, keep the last measured viewport.
        self.renderer.set_top(self.top);
    }

    /// The source line at page row `top`: the inverse of [`align`](Self::align), so that the
    /// lead going from one side to the other moves neither.
    fn line_at(&self, top: f32) -> f32 {
        self.sync().map_or(1.0, |s| s.line(top))
    }

    fn sync(&self) -> Option<Sync> {
        let (doc, page) = (self.doc.as_ref()?, self.renderer.page_layout()?);
        let height = self.size.map_or(0.0, |(_, h)| h as f32);
        Some(Sync {
            knots: knots(doc, page.blocks(), self.lines),
            bottom: (page.total_height() - height).max(0.0),
            end: self.end,
        })
    }

    fn pointer_press(&mut self, x: f32, y: f32, clicks: u32) {
        self.top = self.settle_query_view(self.top);
        self.press = None;
        self.picture_press = None;
        let (anchor, image) = if clicks <= 1 {
            let single = self.hit_at(x, y);
            if let Some(flip) = single
                .and_then(|hit| hit.task)
                .and_then(|block| self.task_mark(block))
            {
                self.picture = None;
                self.task = Some(flip);
                self.keep_top = true;
                self.selection_dirty |= self.selection.take().is_some();
                return;
            }
            // An opted-in pane has already settled after a resize, so all outcomes use one hit.
            let hit = if self.picture_geometry {
                single
            } else {
                self.hit_at(x, y)
            };
            let Some(hit) = hit else {
                return;
            };
            ((hit.offset, hit.offset), hit.image)
        } else {
            // The renderer knows which text block owns a picture, even at a shared offset.
            let Some(anchor) = self.selection_anchor_at(x, y, clicks) else {
                return;
            };
            (anchor, None)
        };
        self.selection = Some(anchor);
        self.press = Some((anchor, clicks > 1));
        self.selection_dirty = true;
        if self.open_pictures && clicks <= 1 {
            self.picture_press = Some(PicturePress {
                point: (x, y),
                hit: image,
            });
        }
    }

    /// The initial selection at a pane point, with word and block expansion tied to the hit.
    fn selection_anchor_at(&mut self, x: f32, y: f32, clicks: u32) -> Option<(u32, u32)> {
        if !(x.is_finite() && y.is_finite()) {
            return None;
        }
        let doc = self.doc.as_ref()?;
        self.renderer
            .selection_anchor_at(doc, &self.options, x, y + self.top, clicks)
    }

    /// The hit under a pane point, in device pixels.
    fn hit_at(&mut self, x: f32, y: f32) -> Option<Hit> {
        if !(x.is_finite() && y.is_finite()) {
            return None;
        }
        self.renderer
            .hit_test(self.doc.as_ref()?, &self.options, x, y + self.top)
    }

    /// The text offset under a pane point, with its document.
    fn offset_at(&mut self, x: f32, y: f32) -> Option<(&Document, u32)> {
        let offset = self.hit_at(x, y)?.offset;
        Some((self.doc.as_ref()?, offset))
    }

    #[cfg(test)]
    fn task_at(&mut self, x: f32, y: f32) -> Option<(u32, bool)> {
        let block = self.hit_at(x, y)?.task?;
        self.task_mark(block)
    }

    /// The byte offset and new state of a task mark, when the source agrees with the layout.
    fn task_mark(&self, block: u32) -> Option<(u32, bool)> {
        let boxes = mdshared_md_core::tasks::document_boxes(self.doc.as_ref()?);
        let index = boxes.iter().position(|&(b, _)| b == block)?;
        let states: Vec<bool> = boxes.iter().map(|&(_, checked)| checked).collect();
        let (at, byte) =
            mdshared_md_core::tasks::toggle(self.source.as_bytes(), index, &states).ok()?;
        Some((at as u32, byte == b'x'))
    }

    /// The cursor for `x, y` (pane pixels). Task boxes and pictures that can open get a hand.
    fn pointer_at(&mut self, x: f32, y: f32) -> Pointer {
        let open = self.open_pictures;
        match self.hit_at(x, y) {
            Some(hit) if hit.task.is_some() => Pointer::Hand,
            Some(hit) if open && hit.image.is_some() => Pointer::Hand,
            Some(hit) if hit.on_text => Pointer::Text,
            _ => Pointer::Arrow,
        }
    }

    #[cfg(test)]
    fn picture_at(&mut self, x: f32, y: f32) -> Option<ImageHit> {
        self.hit_at(x, y)?.image
    }

    /// The picture the last click in the batch opened, for [`Update::picture`]. Its pixels
    /// are copied here if the renderer still holds them. New text or disabling picture
    /// opening discards the answer.
    pub fn take_picture(&mut self) -> Option<Picture> {
        let (image, capped) = self.picture.take()?;
        if !Picture::has_whole_pixels(image.width, image.height, image.rgba.len()) {
            return None;
        }
        let (width, height) = (image.width, image.height);
        let rgba = match Rc::try_unwrap(image) {
            Ok(image) => image.rgba,
            Err(image) => copy_pixels(&image.rgba)?,
        };
        Some(Picture {
            width,
            height,
            rgba,
            capped,
        })
    }

    /// The top-level block at pane point `x, y` and its source lines, from the layout: a point
    /// in the side margins goes to the block beside it, one below the last block to none.
    fn block_at(&mut self, x: f32, y: f32) -> Option<BlockLines> {
        if !(x.is_finite() && y.is_finite()) {
            return None;
        }
        let doc = self.doc.as_ref()?;
        let page = self.renderer.page_layout()?;
        let span = page.block_at(y + self.top)?;
        if y + self.top > span.y + span.height {
            return None;
        }
        let (first, next) = self.renderer.block_lines(doc, span.block)?;
        // The page's text column, as the renderer lays it out (`Pager::new`).
        let o = &self.options;
        let scale = o.scale.max(0.1);
        let width = o.width.max(120.0);
        let column = (width - 2.0 * o.theme.margin)
            .max(80.0)
            .min(o.theme.reading_width);
        let left = (width - column) / 2.0 * scale;
        let down = (y + self.top - span.y) / span.height.max(1.0);
        let across = (x - left) / (column * scale);
        Some(BlockLines {
            first,
            next,
            at: Some((down.clamp(0.0, 1.0), across.clamp(0.0, 1.0))),
        })
    }

    /// The top-level block that holds source line `line` (from 1): the last that starts on it
    /// or before.
    fn block_of_line(&self, line: u32) -> Option<BlockLines> {
        let doc = self.doc.as_ref()?;
        let page = self.renderer.page_layout()?;
        let span = page
            .blocks()
            .iter()
            .take_while(|s| {
                doc.blocks
                    .get(s.block as usize)
                    .is_some_and(|b| b.line <= line)
            })
            .last()?;
        let (first, next) = self.renderer.block_lines(doc, span.block)?;
        Some(BlockLines {
            first,
            next,
            at: None,
        })
    }

    /// The answer to the last [`Request::BlockAt`], for [`Update::block`].
    pub fn take_block(&mut self) -> Option<Option<BlockLines>> {
        self.block.take()
    }

    /// Where the room for the editor's box starts on the page, while there is one.
    pub fn gap_y(&self) -> Option<f32> {
        self.renderer.gap_y(self.doc.as_ref()?)
    }

    /// The answer to the last [`Request::Hover`], for [`Update::pointer`].
    pub fn take_pointer(&mut self) -> Option<Pointer> {
        self.pointer.take()
    }

    /// The task box clicked since the last answer, for [`Update::task`].
    pub fn take_task(&mut self) -> Option<(u32, bool)> {
        self.task.take()
    }

    /// The selected range, ordered, when it is not empty.
    fn selected(&self) -> Option<(u32, u32)> {
        let (a, b) = self.selection?;
        (a != b).then(|| (a.min(b), a.max(b)))
    }

    /// What an answer carries besides the frame: the selection's rectangles when they changed
    /// (`drew`: a frame was drawn, which can move the blocks under them), and the selected text
    /// when the editor asked for it.
    pub fn selection_answer(&mut self, drew: bool) -> (Option<Vec<[f32; 4]>>, Option<Copied>) {
        self.selection_update(drew, drew && self.picture_geometry)
    }

    fn take_copy(&mut self) -> Option<Copied> {
        std::mem::take(&mut self.copy).then(|| match (self.selected(), &self.doc) {
            (Some((from, to)), Some(doc)) => Copied {
                text: doc
                    .text
                    .get(from as usize..to as usize)
                    .unwrap_or_default()
                    .to_string(),
                html: mdshared_md_core::rich::selection_html(doc, from, to).unwrap_or_default(),
            },
            _ => Copied::default(),
        })
    }

    fn selection_update(
        &mut self,
        drew: bool,
        cached: bool,
    ) -> (Option<Vec<[f32; 4]>>, Option<Copied>) {
        let copied = self.take_copy();
        let look = self.selection_dirty || (drew && self.selected().is_some());
        self.selection_dirty = false;
        if !look {
            return (None, copied);
        }
        let rects: Vec<[f32; 4]> = match (self.selected(), &self.doc) {
            (Some((from, to)), Some(doc)) if self.size.is_some() => {
                let rects = if cached {
                    self.renderer.cached_selection_rects(doc, from, to)
                } else {
                    self.renderer.selection_rects(doc, &self.options, from, to)
                };
                rects.into_iter().map(|r| [r.x, r.y, r.w, r.h]).collect()
            }
            _ => Vec::new(),
        };
        if rects == self.shown {
            return (None, copied);
        }
        self.shown = rects.clone();
        (Some(rects), copied)
    }

    /// Draws what changed since the last frame. `None` when nothing did, or before the pane's
    /// size and a text are known. If a pixel copy fails, the next call tries a whole frame.
    pub fn frame(&mut self) -> Option<Update> {
        self.draw_frame().ok().flatten()
    }

    fn draw_frame(&mut self) -> Result<Option<Update>, FrameUnavailable> {
        if !self.dirty {
            return Ok(None);
        }
        let repeat_view = std::mem::take(&mut self.repeat_view);
        let started = Instant::now();
        if self.picture_geometry
            && self.selection_dirty
            && let (Some((from, to)), Some(_), Some(_)) = (self.selected(), &self.doc, self.size)
        {
            self.top = self.settle_query_view(self.top);
            self.renderer.set_top(self.top);
            if let Some(doc) = &self.doc {
                self.renderer
                    .measure_selection(doc, &self.options, from, to);
                self.top = self.renderer.top().unwrap_or(self.top).round();
            }
        }
        let (Some(doc), Some(size)) = (&self.doc, self.size) else {
            return Ok(None);
        };
        self.dirty = false;
        let frame = self
            .renderer
            .view_frame_sized(doc, &self.options, self.top, size);
        let (width, rows) = (frame.bitmap.width, frame.bitmap.height);
        let row = width as usize * 4;
        let frame_changed = frame.band != Some((0, 0)) || frame.shift != 0;
        if frame_changed {
            self.replayed_view = false;
        }
        // A repeated View can recover a failed display update. Offer one replay
        // of unchanged pixels even if an older editor keeps asking at idle.
        let replay = repeat_view && !self.replayed_view;
        let band = if self.whole || replay {
            None
        } else {
            frame.band
        }
        .map(|(first, count)| {
            let first = first.min(rows);
            (first, count.min(rows - first))
        });
        let pixels = match band {
            None => &frame.bitmap.pixels[..],
            Some((_, 0)) if frame.shift == 0 => {
                self.top = frame.top;
                return Ok(None);
            }
            Some((first, count)) => {
                &frame.bitmap.pixels[first as usize * row..(first + count) as usize * row]
            }
        };
        let top = frame.top;
        let shift = band.map_or(0, |_| frame.shift);
        self.top = top;
        let Some(pixels) = copy_pixels(pixels) else {
            // The renderer has advanced, but the receiver still has its previous frame.
            self.whole = true;
            self.dirty = true;
            return Err(FrameUnavailable);
        };
        self.whole = false;
        self.replayed_view |= replay && !frame_changed;
        let total = self
            .renderer
            .page_layout()
            .map_or(0.0, |page| page.total_height());
        let line = self.line_at(top);
        Ok(Some(Update {
            width,
            height: rows,
            top,
            total,
            shift,
            band,
            pixels,
            micros: started.elapsed().as_micros().min(u32::MAX as u128) as u32,
            answers: 0,
            line,
            selection: None,
            copied: None,
            task: None,
            pointer: None,
            gap_y: None,
            block: None,
            picture: None,
        }))
    }
}

struct FrameUnavailable;

fn copy_pixels(pixels: &[u8]) -> Option<Vec<u8>> {
    let mut copy = Vec::new();
    let bytes = pixels.len();
    #[cfg(test)]
    let bytes = if FAIL_PIXEL_COPY.get() {
        usize::MAX
    } else {
        bytes
    };
    copy.try_reserve_exact(bytes).ok()?;
    copy.extend_from_slice(pixels);
    Some(copy)
}

#[cfg(test)]
thread_local! {
    static FAIL_PIXEL_COPY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn same(a: &Options, b: &Options) -> bool {
    a.width == b.width
        && (a.scale - b.scale).abs() < 0.001
        && a.theme.key() == b.theme.key()
        && a.base_dir == b.base_dir
}

/// Runs a preview until `requests` ends or asks to quit: each turn takes every request that is
/// waiting, then draws once and hands the update to `send` (false from `send` ends it too).
pub fn serve(requests: Receiver<Request>, send: impl FnMut(Update) -> bool) {
    serve_with_frame_limit(requests, || wire::MAX_FRAME_BYTES, send);
}

fn serve_with_frame_limit(
    requests: Receiver<Request>,
    frame_limit: impl Fn() -> usize,
    mut send: impl FnMut(Update) -> bool,
) {
    let mut server = Server::new();
    while let Ok(first) = requests.recv() {
        if !server.apply_with_frame_limit(first, frame_limit()) {
            return;
        }
        let mut answers = 1;
        while let Ok(more) = requests.try_recv() {
            if !server.apply_with_frame_limit(more, frame_limit()) {
                return;
            }
            answers += 1;
        }
        // A failed publication replaces the display with an empty whole frame. An
        // acknowledgement would leave the previous document on screen while idle.
        let drawn = server.draw_frame();
        let (selection, copied) = match drawn {
            Err(FrameUnavailable) => {
                server.shown.clear();
                server.selection_dirty = true;
                (Some(Vec::new()), server.take_copy())
            }
            _ => server.selection_update(matches!(drawn, Ok(Some(_))), server.picture_geometry),
        };
        let update = Update {
            selection,
            copied,
            task: server.take_task(),
            pointer: server.take_pointer(),
            block: server.take_block(),
            gap_y: server.gap_y(),
            picture: server.take_picture(),
            ..match drawn {
                Ok(Some(update)) => Update { answers, ..update },
                Ok(None) => Update::ack(answers),
                Err(FrameUnavailable) => Update {
                    answers,
                    ..Update::default()
                },
            }
        };
        if !send(update) {
            return;
        }
    }
}

fn write_pipe_update(
    out: &mut impl Write,
    mut update: Update,
    full_frames: bool,
    last_line: &mut f32,
) -> io::Result<()> {
    let line = update.page_line();
    let limit = if full_frames {
        wire::MAX_MESSAGE
    } else {
        // Older editors sync from the line even after installing an empty frame.
        if line.is_none() && !update.is_ack() {
            update.line = *last_line;
        }
        wire::LEGACY_MAX_MESSAGE
    };
    wire::write_update_with_limit(out, &update, limit)?;
    if let Some(line) = line {
        *last_line = line;
    }
    Ok(())
}

/// `mdview --preview-server`: [`serve`] over standard input and output, after
/// [`MAGIC`](wire::MAGIC). Ends with the input. Returns the exit code.
pub fn serve_stdio() -> i32 {
    let mut out = BufWriter::with_capacity(1 << 20, io::stdout().lock());
    if out
        .write_all(wire::MAGIC)
        .and_then(|_| out.flush())
        .is_err()
    {
        return 1;
    }
    let (tx, rx) = mpsc::channel();
    let capability = Arc::new(AtomicBool::new(false));
    let reader_capability = Arc::clone(&capability);
    std::thread::spawn(move || {
        let mut input = BufReader::new(io::stdin().lock());
        while let Ok(Some(req)) = wire::read_request_with_capability(&mut input, || {
            reader_capability.store(true, Ordering::Relaxed);
        }) {
            if tx.send(req).is_err() {
                break;
            }
        }
    });
    let full_frames = || capability.load(Ordering::Relaxed);
    let mut last_line = 1.0;
    serve_with_frame_limit(
        rx,
        || {
            if full_frames() {
                wire::MAX_FRAME_BYTES
            } else {
                wire::LEGACY_FRAME_BYTES
            }
        },
        |update| write_pipe_update(&mut out, update, full_frames(), &mut last_line).is_ok(),
    );
    0
}
