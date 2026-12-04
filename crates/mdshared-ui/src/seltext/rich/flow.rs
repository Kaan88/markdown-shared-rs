//! What a [`RichView`](super::RichView) is given each frame: the pieces of one row, the links in
//! them, and the scrollers some of them sit in; and the geometry that follows from those and
//! from the scrollers' offsets (where a piece is on screen, what part of it shows, where a link
//! went).
//!
//! Nothing here is kept between frames. A [`Flow`] borrows its pieces, which borrow the caller's
//! layouts and text, so the view's model stores only keys and byte offsets and the caller's
//! text may change from one frame to the next.

use super::super::fits;
use crate::controls::button;
use crate::gfx::{Brush, Line, Rect};
use crate::richtext::parley::{Affinity, Cursor, Layout, Selection};
use std::ops::Range;

/// The height of the bar a scroller that scrolls across keeps below its text, and the width of
/// the one a scroller that scrolls down keeps at its right: the thickness of
/// [`hscrollbar`](crate::scroll::hscrollbar)'s track.
pub const BAR_BAND: f32 = 12.0;

/// A link: the bytes of a piece's text that go to one place, named by the caller's `id`.
///
/// A span that is empty, reversed, past the end of the text or off a char boundary is no link:
/// it has no place on screen and is not a [target](super::Target).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Span {
    /// The bytes of the piece's text the link covers.
    pub range: Range<usize>,
    /// What the caller calls this link; given back in [`Target::Link`](super::Target::Link).
    pub id: u64,
}

impl Span {
    /// A link over `range`, called `id`.
    pub fn new(range: Range<usize>, id: u64) -> Span {
        Span { range, id }
    }
}

/// What a piece is.
#[derive(Clone)]
enum Body<'a> {
    /// Text shaped by the caller at device size (`size * scale`), as
    /// [`Painter::rich_text`](crate::gfx::Painter::rich_text) expects.
    Text {
        layout: &'a Layout<Brush>,
        text: &'a str,
    },
    /// A rectangle the caller draws, a button or an image.
    Control,
}

/// One piece of a row: a paragraph, a line of a code block, a cell of a table or a control, with
/// the rectangle it occupies and the key the model knows it by.
///
/// A piece's `key` is the caller's name for it and must stay the same for the same piece from
/// frame to frame, so that a selection follows it when the text around it changes; two pieces of
/// one flow should not share a key (the first wins). The order of the pieces in the
/// [`Flow`] is the reading order: it decides what a selection from one piece to another covers
/// and in what order a copy joins them.
///
/// The `rect` is in the flow's coordinates, or, for a piece that is [`in_scroller`](Self::in_scroller),
/// in the content coordinates of that scroller: measured from the scroller's own top left corner,
/// before its offset is taken off. A text piece's layout is drawn at the rect's top left; the
/// rect's size is what a click on the piece lands in, so it should cover the layout.
#[derive(Clone)]
#[non_exhaustive]
pub struct Piece<'a> {
    pub(super) key: u64,
    pub(super) rect: Rect,
    body: Body<'a>,
    pub(super) spans: &'a [Span],
    pub(super) scroller: Option<u64>,
    pub(super) enabled: bool,
    pub(super) button: Option<(&'a str, button::Kind)>,
}

impl std::fmt::Debug for Piece<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("Piece");
        d.field("key", &self.key).field("rect", &self.rect);
        match &self.body {
            Body::Text { text, .. } => d.field("text_len", &text.len()),
            Body::Control => d.field("control", &true),
        };
        d.field("scroller", &self.scroller).finish()
    }
}

impl<'a> Piece<'a> {
    /// A piece of text: `layout` shaped from `text` at device size, drawn with its top left at
    /// `rect`'s. The layout and the text are the caller's, borrowed for the frame.
    pub fn text(key: u64, rect: Rect, layout: &'a Layout<Brush>, text: &'a str) -> Piece<'a> {
        Piece {
            key,
            rect,
            body: Body::Text { layout, text },
            spans: &[],
            scroller: None,
            enabled: true,
            button: None,
        }
    }

    /// A control in `rect`: it has no text, takes a press and a release as one click and is a
    /// [target](super::Target) for the keyboard while it is [enabled](Self::enabled). For a
    /// button in the middle of a run of text, give [`inline_boxes`](crate::richtext::inline_boxes)'s
    /// rectangle for it, moved to where the text is drawn.
    pub fn control(key: u64, rect: Rect) -> Piece<'a> {
        Piece {
            key,
            rect,
            body: Body::Control,
            spans: &[],
            scroller: None,
            enabled: true,
            button: None,
        }
    }

    /// The links in this piece's text, as byte ranges. They may overlap neither each other nor
    /// the end of the text; one that does not fit is no link.
    pub fn links(mut self, spans: &'a [Span]) -> Piece<'a> {
        self.spans = spans;
        self
    }

    /// Puts the piece in the scroller called `id`: its rectangle is then in that scroller's
    /// content coordinates, and it shows only through the scroller's window. A piece whose
    /// scroller is not in the flow is not placed anywhere: it takes no press and draws nothing.
    pub fn in_scroller(mut self, id: u64) -> Piece<'a> {
        self.scroller = Some(id);
        self
    }

    /// Whether a control can be used. A disabled control takes no press, is no
    /// [target](super::Target) and is not activated; the default is enabled. A text piece
    /// ignores it.
    pub fn enabled(mut self, enabled: bool) -> Piece<'a> {
        self.enabled = enabled;
        self
    }

    /// Makes a control a push button the view draws, with `label` and of `kind`, through
    /// [`button::draw`](crate::controls::button::draw). Without it the caller paints the control.
    pub fn button(mut self, label: &'a str, kind: button::Kind) -> Piece<'a> {
        self.button = Some((label, kind));
        self
    }

    /// The key this piece is known by.
    pub fn key(&self) -> u64 {
        self.key
    }

    /// Whether this is a text piece.
    pub(super) fn is_text(&self) -> bool {
        matches!(self.body, Body::Text { .. })
    }

    /// The layout and the text of a text piece.
    pub(super) fn text_of(&self) -> Option<(&'a Layout<Brush>, &'a str)> {
        match self.body {
            Body::Text { layout, text } => Some((layout, text)),
            Body::Control => None,
        }
    }

    /// The text of a text piece, the empty string for a control.
    pub(super) fn str(&self) -> &'a str {
        self.text_of().map_or("", |(_, t)| t)
    }

    /// The lines of a text piece, in logical px from its top left, as
    /// [`richtext::lines`](crate::richtext::lines) reads them, with those that do not fit the
    /// text left out.
    pub(super) fn lines(&self, scale: f32) -> Vec<Line> {
        let Some((layout, text)) = self.text_of() else {
            return Vec::new();
        };
        let mut lines = crate::richtext::lines(layout, text, scale);
        lines.retain(|l| fits(l, text));
        lines
    }

    /// The spans that are links on this piece's text, in the order of their first byte.
    pub(super) fn valid_spans(&self) -> Vec<&'a Span> {
        let text = self.str();
        let mut spans: Vec<&Span> = self
            .spans
            .iter()
            .filter(|s| {
                s.range.start < s.range.end
                    && s.range.end <= text.len()
                    && text.is_char_boundary(s.range.start)
                    && text.is_char_boundary(s.range.end)
            })
            .collect();
        spans.sort_by_key(|s| s.range.start);
        spans
    }

    /// The rectangles `range` of a text piece covers in the layout's own space, in logical px
    /// from the layout's top left: one per line the bytes run over, which is where a link that
    /// wraps is hit.
    pub(super) fn fragments(&self, range: &Range<usize>, scale: f32) -> Vec<Rect> {
        let Some((layout, text)) = self.text_of() else {
            return Vec::new();
        };
        if !scale.is_finite()
            || scale <= 0.0
            || range.start >= range.end
            || range.end > text.len()
            || !text.is_char_boundary(range.start)
            || !text.is_char_boundary(range.end)
        {
            return Vec::new();
        }
        let selection = Selection::new(
            Cursor::from_byte_index(layout, range.start, Affinity::Downstream),
            Cursor::from_byte_index(layout, range.end, Affinity::Upstream),
        );
        let mut out = Vec::new();
        selection.geometry_with(layout, |b, _| {
            let r = Rect::new(
                b.x0 as f32 / scale,
                b.y0 as f32 / scale,
                (b.x1 - b.x0) as f32 / scale,
                (b.y1 - b.y0) as f32 / scale,
            );
            if r.w > 0.0 && r.h > 0.0 && r.w.is_finite() && r.h.is_finite() {
                out.push(r);
            }
        });
        out
    }
}

/// Which way a scroller scrolls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Axis {
    /// Sideways: a code block or a table wider than the row. Its bar is along the bottom.
    Across,
    /// Up and down: a block of details capped in height. Its bar is at the right.
    Down,
}

/// A window onto pieces that are larger than it, with a bar when they overflow.
///
/// The `rect` is the whole window in the flow's coordinates, bar included; `extent` is how long
/// the content is along the axis, in the same px. The content's coordinates start at the
/// rect's top left. When the content is longer than the window, the window's text area is the
/// rect less the [bar band](Self::bar_band) (the bottom of an across scroller, the right of a
/// down scroller), and the bar is drawn in the band.
///
/// How far it is scrolled is the [`RichView`](super::RichView)'s, by the scroller's `id`.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Scroller {
    pub(super) id: u64,
    pub(super) rect: Rect,
    pub(super) extent: f32,
    pub(super) axis: Axis,
    pub(super) band: f32,
}

impl Scroller {
    /// A scroller that scrolls sideways: `extent` is the width of its content.
    pub fn across(id: u64, rect: Rect, extent: f32) -> Scroller {
        Scroller {
            id,
            rect,
            extent,
            axis: Axis::Across,
            band: BAR_BAND,
        }
    }

    /// A scroller that scrolls up and down: `extent` is the height of its content.
    pub fn down(id: u64, rect: Rect, extent: f32) -> Scroller {
        Scroller {
            id,
            rect,
            extent,
            axis: Axis::Down,
            band: BAR_BAND,
        }
    }

    /// The space the text gives up for the bar while the content overflows, `px` (a length that
    /// is not a positive number is none). The default is [`BAR_BAND`]. The bar itself is 12 px
    /// thick against the far edge of the rect whatever the band.
    pub fn bar_band(mut self, px: f32) -> Scroller {
        self.band = if px.is_finite() { px.max(0.0) } else { 0.0 };
        self
    }

    /// The scroller's name.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The window, bar included.
    pub fn rect(&self) -> Rect {
        self.rect
    }

    /// Which way it scrolls.
    pub fn axis(&self) -> Axis {
        self.axis
    }

    /// The window's length along the axis.
    pub(super) fn span(&self) -> f32 {
        match self.axis {
            Axis::Across => self.rect.w,
            Axis::Down => self.rect.h,
        }
    }

    /// Whether the content is longer than the window (by more than half a px, as the bars say).
    pub fn overflows(&self) -> bool {
        self.extent.is_finite() && self.extent > self.span() + 0.5
    }

    /// The farthest the content can be scrolled: how much longer it is than the window, nothing
    /// when it fits.
    pub fn max_offset(&self) -> f32 {
        if self.overflows() {
            self.extent - self.span()
        } else {
            0.0
        }
    }

    /// The part of the rect the text shows in: the rect, less the bar band while the content
    /// overflows.
    pub fn view(&self) -> Rect {
        if !self.overflows() {
            return self.rect;
        }
        match self.axis {
            Axis::Across => Rect::new(
                self.rect.x,
                self.rect.y,
                self.rect.w,
                (self.rect.h - self.band).max(0.0),
            ),
            Axis::Down => Rect::new(
                self.rect.x,
                self.rect.y,
                (self.rect.w - self.band).max(0.0),
                self.rect.h,
            ),
        }
    }
}

/// Everything a view is shown in one frame: the pieces of the row in reading order, and the
/// scrollers they may sit in. It is made for the frame and borrows the caller's pieces.
///
/// `scale` is the painter's scale, which the layouts were shaped for: a layout is in device px
/// and the flow in logical px, so the view divides by it. A scale that is not a positive number
/// makes the flow empty: nothing is hit and nothing is drawn.
#[derive(Clone, Copy, Debug)]
pub struct Flow<'a> {
    pub(super) scale: f32,
    pub(super) pieces: &'a [Piece<'a>],
    pub(super) scrollers: &'a [Scroller],
}

impl<'a> Flow<'a> {
    /// A flow of `pieces` at `scale`, with no scroller.
    pub fn new(scale: f32, pieces: &'a [Piece<'a>]) -> Flow<'a> {
        Flow {
            scale,
            pieces,
            scrollers: &[],
        }
    }

    /// The scrollers the pieces may sit in.
    pub fn scrollers(mut self, scrollers: &'a [Scroller]) -> Flow<'a> {
        self.scrollers = scrollers;
        self
    }

    /// Whether the flow can be read at all.
    pub(super) fn usable(&self) -> bool {
        self.scale.is_finite() && self.scale > 0.0
    }

    pub(super) fn scroller(&self, id: u64) -> Option<&'a Scroller> {
        self.scrollers.iter().find(|s| s.id == id)
    }

    /// The index of the piece called `key`.
    pub(super) fn index_of(&self, key: u64) -> Option<usize> {
        self.pieces.iter().position(|p| p.key == key)
    }
}

/// Where a piece is on screen at the scrollers' offsets, and what part of it shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Placed {
    /// The top left corner of the piece's rect, in flow coordinates.
    pub origin: (f32, f32),
    /// The part of the piece that shows: its rect cut to its scroller's window. `None` when
    /// none of it shows.
    pub visible: Option<Rect>,
}

/// A flow with the offsets of its scrollers, for the questions that need both.
#[derive(Clone, Copy)]
pub(super) struct Geo<'v, 'a> {
    pub flow: &'v Flow<'a>,
    pub offsets: &'v [(u64, f32)],
}

/// The overlap of two rectangles, if it has an area.
pub(super) fn overlap(a: Rect, b: Rect) -> Option<Rect> {
    let (x0, y0) = (a.x.max(b.x), a.y.max(b.y));
    let (x1, y1) = (a.right().min(b.right()), a.bottom().min(b.bottom()));
    (x1 > x0 && y1 > y0).then(|| Rect::new(x0, y0, x1 - x0, y1 - y0))
}

/// The smallest rectangle holding every one of `rects`.
pub(super) fn union(rects: &[Rect]) -> Option<Rect> {
    let first = *rects.first()?;
    Some(rects[1..].iter().fold(first, |u, r| {
        let (x0, y0) = (u.x.min(r.x), u.y.min(r.y));
        let (x1, y1) = (u.right().max(r.right()), u.bottom().max(r.bottom()));
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    }))
}

impl<'v, 'a> Geo<'v, 'a> {
    /// How far the scroller `id` is scrolled, held to what its content allows.
    pub fn offset(&self, sc: &Scroller) -> f32 {
        let stored = self
            .offsets
            .iter()
            .find(|(id, _)| *id == sc.id)
            .map_or(0.0, |(_, o)| *o);
        stored.clamp(0.0, sc.max_offset())
    }

    /// Where piece `i` is. `None` when the piece is in a scroller the flow does not have, or
    /// its rect is not made of numbers.
    pub fn placed(&self, i: usize) -> Option<Placed> {
        let piece = self.flow.pieces.get(i)?;
        let r = piece.rect;
        if ![r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) {
            return None;
        }
        let Some(id) = piece.scroller else {
            return Some(Placed {
                origin: (r.x, r.y),
                visible: (r.w > 0.0 && r.h > 0.0).then_some(r),
            });
        };
        let sc = self.flow.scroller(id)?;
        let off = self.offset(sc);
        let origin = match sc.axis {
            Axis::Across => (sc.rect.x + r.x - off, sc.rect.y + r.y),
            Axis::Down => (sc.rect.x + r.x, sc.rect.y + r.y - off),
        };
        let at = Rect::new(origin.0, origin.1, r.w, r.h);
        Some(Placed {
            origin,
            visible: overlap(at, sc.view()),
        })
    }

    /// The first piece that shows at `(x, y)`, text or control.
    pub fn piece_at(&self, x: f32, y: f32) -> Option<usize> {
        (0..self.flow.pieces.len()).find(|&i| {
            self.placed(i)
                .and_then(|p| p.visible)
                .is_some_and(|v| v.contains(x, y))
        })
    }

    /// The scroller whose window, bar included, holds `(x, y)`.
    pub fn scroller_at(&self, x: f32, y: f32) -> Option<&'a Scroller> {
        self.flow.scrollers.iter().find(|s| s.rect.contains(x, y))
    }

    /// The rectangles of a link of piece `i`, on screen and cut to the window.
    pub fn link_rects(&self, i: usize, range: &Range<usize>) -> Vec<Rect> {
        let (Some(piece), Some(placed)) = (self.flow.pieces.get(i), self.placed(i)) else {
            return Vec::new();
        };
        let Some(visible) = placed.visible else {
            return Vec::new();
        };
        piece
            .fragments(range, self.flow.scale)
            .into_iter()
            .filter_map(|f| {
                overlap(
                    Rect::new(placed.origin.0 + f.x, placed.origin.1 + f.y, f.w, f.h),
                    visible,
                )
            })
            .collect()
    }

    /// The rectangles of a link of piece `i` where they are, cut to nothing: for a link that is
    /// scrolled out of its window.
    pub fn link_rects_uncut(&self, i: usize, range: &Range<usize>) -> Vec<Rect> {
        let (Some(piece), Some(placed)) = (self.flow.pieces.get(i), self.placed(i)) else {
            return Vec::new();
        };
        piece
            .fragments(range, self.flow.scale)
            .into_iter()
            .map(|f| Rect::new(placed.origin.0 + f.x, placed.origin.1 + f.y, f.w, f.h))
            .collect()
    }
}
