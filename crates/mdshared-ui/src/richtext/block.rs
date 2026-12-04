//! One block of styled text, shaped once and asked questions: where a point lands in it, where
//! the caret stands, which rectangles a selection covers, how its lines stack, and how it is
//! drawn. The four parts (layout and geometry, drawing, movement, then the input method) of a rich-text
//! editing surface, the K-rich piece of the roadmap.
//!
//! The caller builds a [`BlockText`] each frame: the block's UTF-8 text, [`Span`]s over it
//! (weight, italic, underline, strike, a colour by [`Ink`] role or an explicit one, a highlight,
//! a size, mono, a link id) and [`InlineBox`]es (an image the caller draws, sized by the caller,
//! standing at a U+FFFC in the text). [`RichLayouts::layout`] shapes it through the window's own
//! [`Gfx`](crate::gfx::Gfx) fonts, so it uses the same fonts, in tests the same files, as every
//! other text, and keeps the result: the same block is shaped again only when its id, its
//! revision, its wrap width, its scale or its [`BlockStyle`] changes. The answer is a
//! [`RichBlock`], which is immutable and answers every question from that one layout.
//!
//! All offsets are UTF-8 byte offsets into the block's text, and all geometry is in logical
//! pixels from the block's own top left corner, which is where the caller draws it. A caret is a
//! [`Caret`]: an offset and the [`Affinity`] that says, where one offset stands at two places
//! (the end of a wrapped line and the start of the next, a change of writing direction), which
//! one is meant.
//!
//! Who owns what. The caller owns the document, the edits and the undo, the selection, the
//! blink, the images, the stacking of blocks and the movement from one block to the next, and
//! promises that an id and a revision together name one text with one set of spans. This module
//! owns the shaping, the cache and the geometry, and changes nothing it is given.
//!
//! Deliberately not here (later parts of the same piece, or never):
//!
//! - Spelling squiggles, the inline images and the blink: the drawing ([`draw_back`],
//!   [`draw_text`], [`draw_caret`]) is in three passes so the caller puts its images between the
//!   text and the caret.
//! - Moving from one block to the next, and the goal x between blocks. Movement inside a block is here ([`RichBlock::left`], [`right`](RichBlock::right),
//!   the word, line and grapheme steps); a step that leaves the block is a [`Step::Before`] or
//!   [`Step::After`] and the caller goes on in its neighbour.
//! - A direction per block: it comes from the text. Only the alignment is per block ([`Align`]).
//! - Font families by name: the interface family and the mono one ([`RunStyle::mono`]).
//! - The document model, HTML, the clipboard, spelling, and the scrolling of many blocks.
//! - Any type of `parley` in the interface.
//!
//! Tests shape with [`Gfx::with_fonts`](crate::gfx::Gfx::with_fonts) over the repository's own
//! test fonts, which are the same files on every system, and assert relations between the
//! answers (a hit test of a caret's own rectangle gives the caret back) and never a width.

mod cache;
mod compose;
mod draw;
mod geometry;
mod nav;
mod shape;

pub use cache::RichLayouts;
pub use compose::Composition;
pub use draw::{
    BlockColors, draw, draw_back, draw_box_selection, draw_caret, draw_composition, draw_text,
    draw_text_selected,
};
pub use geometry::{Affinity, Caret, Inside, LineMetrics, PlacedBox, RangeRect, RichBlock};
pub use nav::Step;

use crate::gfx::Rgb;
use std::hash::{Hash, Hasher};
use std::ops::Range;

/// The default size of a block's text, in logical px, for a [`BlockStyle`] given a size that is
/// not a positive number.
pub const DEFAULT_SIZE: f32 = 14.0;

/// The default line height of a block, as a multiple of the font size.
pub const DEFAULT_LINE_HEIGHT: f32 = 1.35;

/// Where each line of a block sits between the block's left and right edges, or is spread to
/// fill them. A line that is wider than the block, or a block with no wrap width, is aligned
/// within the widest line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Align {
    /// At the start of the text's direction: the left in left-to-right text, the right in
    /// right-to-left text.
    #[default]
    Start,
    /// Centred.
    Center,
    /// At the end of the text's direction.
    End,
    /// Spread to fill the width, except the last line of a paragraph, which is at the start.
    Justify,
}

/// A block's defaults and the colours its inks resolve to. Every [`Span`] may change the size,
/// the weight and the family for a stretch; the colours of [`Ink::Text`] and [`Ink::Link`] are
/// these, so a theme switch is a new `BlockStyle` and shapes the block again.
///
/// Built with [`new`](Self::new) and the builder methods; the struct may grow more settings.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct BlockStyle {
    size: f32,
    weight: f32,
    line_height: f32,
    mono: bool,
    align: Align,
    text: Rgb,
    link: Rgb,
}

impl BlockStyle {
    /// A block of `size` logical px in the interface family at regular weight, left aligned, with
    /// [`DEFAULT_LINE_HEIGHT`] lines, the colour `text` for [`Ink::Text`] and `link` for
    /// [`Ink::Link`]. A size that is not a positive finite number is [`DEFAULT_SIZE`].
    pub fn new(size: f32, text: Rgb, link: Rgb) -> Self {
        Self {
            size: if size.is_finite() && size > 0.0 {
                size
            } else {
                DEFAULT_SIZE
            },
            weight: 400.0,
            line_height: DEFAULT_LINE_HEIGHT,
            mono: false,
            align: Align::Start,
            text,
            link,
        }
    }

    /// The weight of the block's text, 1 to 1000 (400 is regular, 700 bold). Anything else is
    /// brought into that range, and NaN leaves it as it was.
    pub fn weight(mut self, weight: f32) -> Self {
        if !weight.is_nan() {
            self.weight = weight.clamp(1.0, 1000.0);
        }
        self
    }

    /// The height of a line as a multiple of the font size, from 1.0 to 3.0. Anything else is
    /// brought into that range, and NaN leaves it as it was.
    pub fn line_height(mut self, multiple: f32) -> Self {
        if !multiple.is_nan() {
            self.line_height = multiple.clamp(1.0, 3.0);
        }
        self
    }

    /// Sets the block's text in the fixed-width family instead of the interface one.
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }

    /// How the block's lines sit between its edges.
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    /// The block's size in logical px.
    pub fn get_size(&self) -> f32 {
        self.size
    }

    /// The block's alignment.
    pub fn get_align(&self) -> Align {
        self.align
    }

    /// What [`Ink::Text`] and [`Ink::Link`] resolve to, in that order.
    pub fn colours(&self) -> (Rgb, Rgb) {
        (self.text, self.link)
    }

    /// A number that is the same for equal styles: the cache's key part for the style.
    pub(crate) fn digest(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (
            self.size.to_bits(),
            self.weight.to_bits(),
            self.line_height.to_bits(),
            self.mono,
            self.align,
            self.text,
            self.link,
        )
            .hash(&mut h);
        h.finish()
    }
}

impl Default for BlockStyle {
    /// A block of [`DEFAULT_SIZE`] px with black text and blue links.
    fn default() -> Self {
        BlockStyle::new(DEFAULT_SIZE, [0, 0, 0], [0, 0, 238])
    }
}

/// Where a run's colour comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Ink {
    /// The block's text colour ([`BlockStyle::new`]'s `text`): follows the theme.
    #[default]
    Text,
    /// The block's link colour (`link`): follows the theme.
    Link,
    /// This colour, whatever the theme: pasted text and reopened drafts keep theirs. The caller
    /// may adjust it for contrast before it asks.
    Rgb(Rgb),
}

/// How one stretch of text differs from its block: built from [`RunStyle::default`], which is
/// the block's own style, with the builder methods. Fields are private and read with the
/// `get_*` and `is_*` methods, so more can be added.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct RunStyle {
    weight: Option<f32>,
    italic: bool,
    underline: bool,
    strike: bool,
    size: Option<f32>,
    mono: bool,
    ink: Ink,
    highlight: Option<Rgb>,
    link: Option<u32>,
}

impl RunStyle {
    /// The weight of this stretch, 1 to 1000; anything else is brought into that range and NaN
    /// is ignored.
    pub fn weight(mut self, weight: f32) -> Self {
        if !weight.is_nan() {
            self.weight = Some(weight.clamp(1.0, 1000.0));
        }
        self
    }

    /// Bold: weight 700.
    pub fn bold(self) -> Self {
        self.weight(700.0)
    }

    /// Italic.
    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }

    /// Underlined (drawn by the drawing part; it changes no geometry).
    pub fn underline(mut self) -> Self {
        self.underline = true;
        self
    }

    /// Struck through (drawn by the drawing part; it changes no geometry).
    pub fn strike(mut self) -> Self {
        self.strike = true;
        self
    }

    /// This stretch at `size` logical px instead of the block's. A size that is not a positive
    /// finite number is ignored.
    pub fn size(mut self, size: f32) -> Self {
        if size.is_finite() && size > 0.0 {
            self.size = Some(size);
        }
        self
    }

    /// This stretch in the fixed-width family.
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }

    /// The colour of this stretch, by role or explicit.
    pub fn ink(mut self, ink: Ink) -> Self {
        self.ink = ink;
        self
    }

    /// A background colour behind this stretch, whatever the theme (drawn by the drawing part).
    pub fn highlight(mut self, colour: Rgb) -> Self {
        self.highlight = Some(colour);
        self
    }

    /// Marks this stretch as a link the caller calls `id`: [`RichBlock::hit_exact`] reports it.
    /// The colour is [`ink`](Self::ink)'s, not changed by this.
    pub fn link(mut self, id: u32) -> Self {
        self.link = Some(id);
        self
    }

    /// The weight this stretch asks for, `None` for the block's.
    pub fn get_weight(&self) -> Option<f32> {
        self.weight
    }

    /// Whether this stretch is italic.
    pub fn is_italic(&self) -> bool {
        self.italic
    }

    /// Whether this stretch is underlined.
    pub fn is_underlined(&self) -> bool {
        self.underline
    }

    /// Whether this stretch is struck through.
    pub fn is_struck(&self) -> bool {
        self.strike
    }

    /// The size in logical px this stretch asks for, `None` for the block's.
    pub fn get_size(&self) -> Option<f32> {
        self.size
    }

    /// Whether this stretch is in the fixed-width family.
    pub fn is_mono(&self) -> bool {
        self.mono
    }

    /// Where this stretch's colour comes from.
    pub fn get_ink(&self) -> Ink {
        self.ink
    }

    /// The background colour of this stretch, if it has one.
    pub fn get_highlight(&self) -> Option<Rgb> {
        self.highlight
    }

    /// The link id of this stretch, if it is a link.
    pub fn get_link(&self) -> Option<u32> {
        self.link
    }
}

/// A styled stretch of a block's text.
///
/// `#[non_exhaustive]`: built with [`Span::new`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Span {
    /// The stretch's bytes in the block's text.
    pub range: Range<usize>,
    /// Its style.
    pub style: RunStyle,
}

impl Span {
    /// A span of `range` styled `style`.
    pub fn new(range: Range<usize>, style: RunStyle) -> Self {
        Self { range, style }
    }
}

/// An opaque sized object (an image) the caller draws, standing in the text at a U+FFFC.
///
/// `#[non_exhaustive]`: built with [`InlineBox::new`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct InlineBox {
    /// The caller's name for the box, given back by [`RichBlock::boxes`] and
    /// [`Inside::Box`].
    pub id: u64,
    /// The byte of the U+FFFC (three bytes long) the box stands at.
    pub at: usize,
    /// The box's width in logical px.
    pub width: f32,
    /// The box's height in logical px.
    pub height: f32,
    /// The distance from the box's top to the baseline of the text beside it; `None` stands the
    /// box's bottom edge on the baseline.
    pub baseline: Option<f32>,
}

impl InlineBox {
    /// A box named `id` of `width` by `height` logical px at the U+FFFC at byte `at`.
    pub fn new(id: u64, at: usize, width: f32, height: f32) -> Self {
        Self {
            id,
            at,
            width,
            height,
            baseline: None,
        }
    }

    /// The box's baseline, measured from its top.
    pub fn baseline(mut self, baseline: f32) -> Self {
        self.baseline = Some(baseline);
        self
    }
}

/// One block's text and style: what [`RichLayouts::layout`] shapes. Borrowed, so building one
/// each frame allocates nothing.
///
/// A span or box that is out of the text, does not start and end on character boundaries, is
/// empty, or overlaps an earlier one is ignored, so is a box whose `at` is not a U+FFFC or that
/// has no positive finite size, and a span's bad size is the block's. A `\n` in the text is a
/// hard line break.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct BlockText<'a> {
    text: &'a str,
    spans: &'a [Span],
    boxes: &'a [InlineBox],
    style: BlockStyle,
}

impl<'a> BlockText<'a> {
    /// A block of `text` in `style`, with no spans and no boxes.
    pub fn new(text: &'a str, style: BlockStyle) -> Self {
        Self {
            text,
            spans: &[],
            boxes: &[],
            style,
        }
    }

    /// The styled stretches, sorted by start and not overlapping; the gaps take the block's
    /// style.
    pub fn spans(mut self, spans: &'a [Span]) -> Self {
        self.spans = spans;
        self
    }

    /// The inline boxes, each at a U+FFFC of the text.
    pub fn boxes(mut self, boxes: &'a [InlineBox]) -> Self {
        self.boxes = boxes;
        self
    }

    /// The block's text.
    pub fn text(&self) -> &'a str {
        self.text
    }

    /// The block's style.
    pub fn style(&self) -> &BlockStyle {
        &self.style
    }
}

#[cfg(test)]
#[path = "block/bidi_tests.rs"]
mod bidi_tests;
#[cfg(test)]
#[path = "block/block_tests.rs"]
mod block_tests;
#[cfg(test)]
#[path = "block/box_tests.rs"]
mod box_tests;
#[cfg(test)]
#[path = "block/cache_tests.rs"]
mod cache_tests;
#[cfg(test)]
#[path = "block/compose_draw_tests.rs"]
mod compose_draw_tests;
#[cfg(test)]
#[path = "block/compose_specimen_tests.rs"]
mod compose_specimen_tests;
#[cfg(test)]
#[path = "block/compose_tests.rs"]
mod compose_tests;
#[cfg(test)]
#[path = "block/draw_specimen_tests.rs"]
mod draw_specimen_tests;
#[cfg(test)]
#[path = "block/draw_tests.rs"]
mod draw_tests;
#[cfg(test)]
#[path = "block/geometry_tests.rs"]
mod geometry_tests;
#[cfg(test)]
#[path = "block/hc_tests.rs"]
mod hc_tests;
#[cfg(test)]
#[path = "block/nav_tests.rs"]
mod nav_tests;
#[cfg(test)]
#[path = "block/support_tests.rs"]
mod support;
