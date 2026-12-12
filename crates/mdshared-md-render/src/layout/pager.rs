//! The layout walk: [`Pager`] carries the cursor, the paint list and the caret geometry through
//! the block tree, dispatches each block kind, builds parley layouts from [`Inline`] runs and
//! emits their glyphs, chips, decorations and inline images.

use super::floats::{Float, band};
use super::hit::{FloatBox, ImageHitBox, LineGeom, SourceBox, TaskBox};
use super::inline::{ImageBox, Inline, RubyNote, Style, enclosing_link};
use super::media::ImageUse;
use super::paint::Paint;
use super::store::{Found, ImageStore};
use super::{BlockBox, Code, Gap, Options, Source, SourceKind};
use crate::text::Brush;
use crate::theme::{Color, Theme};
use mdshared_md_core::model::{Align, BlockKind, Dir, Document, ImageAlign, Length, NONE};
use parley::{
    Alignment, AlignmentOptions, Cluster, FontContext, FontFamily, FontStyle, FontWeight,
    InlineBox, InlineBoxKind, Layout, LayoutContext, LineHeight, OverflowWrap,
    PositionedLayoutItem, StyleProperty, TextWrapMode, VerticalAlign,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

pub(super) struct Txt {
    pub(super) size: f32,
    pub(super) line_height: f32,
    pub(super) weight: f32,
    pub(super) mono: bool,
    pub(super) color: Color,
    pub(super) max: Option<f32>,
}

/// Where the text being laid out starts on the page (`x`, `y`) and its nominal line height, so
/// each line can be broken against the floats open in its rows: shorter beside a floated image,
/// the full width under it. Device px.
#[derive(Clone, Copy)]
pub(super) struct Wrap {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) line: f32,
}

pub(super) struct Pager<'a, 'b> {
    pub(super) doc: &'a Document,
    pub(super) theme: Theme,
    pub(super) scale: f32,
    pub(super) width: f32,
    pub(super) left: f32,
    pub(super) max_y: f32,
    pub(super) y: f32,
    pub(super) paints: Vec<Paint>,
    pub(super) blocks: Vec<BlockBox>,
    /// Caret geometry for the block being laid out, in page coordinates until it moves into the
    /// cache, where it is stored relative to that block's top like the paints.
    pub(super) hits: Vec<LineGeom>,
    /// The pictures drawn inline in the block being laid out, kept like `hits`.
    pub(super) image_hits: Vec<ImageHitBox>,
    /// The formulas and diagrams of the block being laid out, kept like `hits`.
    pub(super) sources: Vec<SourceBox>,
    pub(super) tasks: Vec<TaskBox>,
    /// The code boxes of the block being laid out, kept like `hits`.
    pub(super) codes: Vec<Code>,
    pub(super) float_boxes: Vec<FloatBox>,
    /// Whether to keep hit geometry; a measuring pass does not need it.
    pub(super) record: bool,
    /// The measured y of each footnote entry, built by the height pass.
    pub(super) notes: Vec<(u32, f32)>,
    pub(super) fonts: &'b mut FontContext,
    pub(super) layouts: &'b mut LayoutContext<Brush>,
    pub(super) base_dir: Option<PathBuf>,
    /// Every raster the document draws, owned by the `DocumentRenderer` so it outlives layouts.
    pub(super) store: &'b mut ImageStore,
    /// Whether this pass may decode images and run engine jobs for what the store lacks.
    pub(super) allow: bool,
    /// Set when something this pass needed was not loaded (because `allow` was off), so what was
    /// laid out is a stand-in.
    pub(super) provisional: bool,
    /// Store ids the pass looked up, so an arrival can find the blocks that use it.
    pub(super) used: Vec<u32>,
    /// Membership in `used`, without scanning the ids in document order.
    pub(super) used_ids: HashSet<ImageUse>,
    /// Document ranges of formulas and diagrams the engine could not draw, whose source the page
    /// shows instead. Find needs them: it skips source that a picture stands for.
    pub(super) undrawn: Vec<(u32, u32)>,
    /// Set around one `text_layout` call: the text's lines are broken against the open floats.
    pub(super) wrap: Option<Wrap>,
    /// The floated images the layout has not passed yet, in page rows (`floats.rs`).
    pub(super) floats: Vec<Float>,
    /// The first of `floats` that the container being laid out opened itself.
    pub(super) float_base: usize,
    /// Text may break inside a word that is wider than its line, as a table cell's must when
    /// its column is narrower than the word.
    pub(super) break_words: bool,
    /// `<details>` open overrides from the shell; empty means use the document.
    pub(super) details: &'b HashMap<u32, bool>,
    /// The blocks an editor is showing as source, and the top-level block that takes the gap's
    /// height (the others in it take none). See [`Gap`].
    pub(super) gap: Option<(Gap, Option<u32>)>,
    /// Whether the shell turned the list-picture cap on; the renderer's
    /// [`set_list_picture_cap`](super::DocumentRenderer::set_list_picture_cap) copies it into
    /// every pager it makes. Off by default, which draws every page as before.
    pub(super) list_pictures: bool,
    /// A picture outside the painted band does not need to load its pixels again.
    pub(super) viewport_images_only: bool,
    /// Set around the one `text_layout` call of a paragraph or tight text in a list item when
    /// `list_pictures` is on: the cap, in device px, its inline pictures draw at. Cleared right
    /// after, so no other text layout sees it. `None` otherwise.
    pub(super) list_cap: Option<f32>,
}

/// The underline size given to a broken wiki-link's run. Nothing else sets one, so a run that
/// has a size is one to underline with dashes; the value itself is not used.
const DASHED_UNDERLINE: f32 = 1.0;
/// The same for an `<abbr title>`'s run, which is underlined with dots.
const DOTTED_UNDERLINE: f32 = 2.0;
/// Marks an inline box that reserves space for an image without pixels.
const RESERVED: u64 = 1 << 32;
/// Marks a zero-width box that only makes its line taller, to leave room for a ruby annotation.
const SPACER: u64 = 1 << 33;
/// Marks an inline image the list-picture cap drew smaller than it would otherwise be drawn
/// (see [`DocumentRenderer::set_list_picture_cap`]), so a click on it can say it opens whole.
/// The paint's store id is the low 32 bits, so the marks ride above them.
const CAPPED: u64 = 1 << 34;
/// Above the store id and flags, the box's index in `Inline::boxes`. It fits in the remaining
/// 29 bits under the Markdown input size limit and follows the box through bidi reordering.
const BOX_INDEX_SHIFT: u32 = 35;
/// The longest ruby base (in characters) that is kept on one line.
const RUBY_WHOLE_MAX: usize = 40;
/// The most stretches of text with a style of their own in one layout: see `build_layout`.
const MAX_STYLE_STRETCHES: usize = 65_000;

fn brush(c: Color) -> Brush {
    [c[0], c[1], c[2], 255]
}

impl<'a, 'b> Pager<'a, 'b> {
    #[allow(clippy::too_many_arguments)] // the renderer's parts a pass borrows, no natural grouping
    pub(super) fn new(
        doc: &'a Document,
        options: &Options,
        fonts: &'b mut FontContext,
        layouts: &'b mut LayoutContext<Brush>,
        record: bool,
        store: &'b mut ImageStore,
        details: &'b HashMap<u32, bool>,
        gap: Option<Gap>,
    ) -> Self {
        let (logical_width, scale) = super::frame::layout_size(options);
        let content = (logical_width - 2.0 * options.theme.margin)
            .max(80.0)
            .min(options.theme.reading_width);
        let left = (logical_width - content) / 2.0 * scale;
        Pager {
            doc,
            theme: options.theme,
            scale,
            width: (logical_width * scale).round(),
            left: left.round(),
            max_y: f32::MAX,
            y: 0.0,
            paints: Vec::new(),
            blocks: Vec::new(),
            hits: Vec::new(),
            image_hits: Vec::new(),
            sources: Vec::new(),
            tasks: Vec::new(),
            codes: Vec::new(),
            float_boxes: Vec::new(),
            record,
            notes: Vec::new(),
            fonts,
            layouts,
            base_dir: options.base_dir.clone(),
            store,
            allow: true,
            provisional: false,
            used: Vec::new(),
            used_ids: HashSet::new(),
            undrawn: Vec::new(),
            wrap: None,
            floats: Vec::new(),
            float_base: 0,
            break_words: false,
            details,
            gap: gap.map(|g| (g, g.lead(doc))),
            list_pictures: false,
            viewport_images_only: false,
            list_cap: None,
        }
    }

    /// Whether a `<details>` shows its body: the shell's toggle if there is one, else the source.
    pub(super) fn details_open(&self, block: u32) -> bool {
        self.details
            .get(&block)
            .copied()
            .unwrap_or_else(|| self.doc.details_open_as_written(block))
    }

    pub(super) fn px(&self, logical: f32) -> f32 {
        (logical * self.scale).round()
    }

    pub(super) fn hair(&self) -> f32 {
        self.scale.round().max(1.0)
    }

    pub(super) fn content_width(&self) -> f32 {
        self.width - 2.0 * self.left
    }

    pub(super) fn page(&mut self) {
        self.y = self.px(36.0);
        let content = self.content_width();
        self.blocks(NONE, self.left, content, self.theme.text, 0);
        if self.y < self.max_y {
            self.footnotes();
        }
    }

    pub(super) fn blocks(
        &mut self,
        parent: u32,
        left: f32,
        width: f32,
        color: Color,
        depth: usize,
    ) {
        let children: Vec<u32> = self.doc.children(parent).collect();
        // A container keeps the floats that start in it: it grows to hold them.
        let bounds = parent != NONE && self.bounds_floats(parent);
        let (mark, base) = (self.floats.len(), self.float_base);
        if bounds {
            self.float_base = mark;
        }
        let last = children.last().copied();
        for b in children {
            if self.y > self.max_y {
                break;
            }
            let y0 = self.y;
            self.block(b, left, width, color, depth);
            if depth == 0 {
                // Top-level blocks hand their open floats on exactly as the block-by-block
                // layout does (`relayout.rs`), and the last one holds what is still open.
                if Some(b) == last {
                    self.end_floats(0);
                } else if !self.floats.is_empty() {
                    let open = self.floats_out();
                    self.floats_in(&open);
                }
                self.blocks.push(BlockBox {
                    block: b,
                    y: y0,
                    height: self.y - y0,
                });
            }
        }
        if bounds {
            self.end_floats(mark);
            self.float_base = base;
        }
    }

    pub(super) fn block(&mut self, b: u32, left: f32, width: f32, color: Color, depth: usize) {
        if depth == 0
            && let Some((gap, lead)) = self.gap
            && gap.covers(self.doc, b)
        {
            // Shown by the editor as source: room for it in the first block, nothing drawn.
            if lead == Some(b) {
                self.y += gap.height.max(0.0);
            }
            return;
        }
        if !self.floats.is_empty()
            && !self.doc.clears.is_empty()
            && let Some(side) = self.doc.clear_of(b)
        {
            self.clear_side(side);
        }
        let kind = self.doc.blocks[b as usize].kind;
        match kind {
            BlockKind::Paragraph { align } => self.paragraph(b, left, width, color, align),
            BlockKind::Plain => self.plain(b, left, width, color),
            BlockKind::Heading { level, align, .. } => {
                self.heading(b, left, width, level, align);
            }
            BlockKind::BlockQuote => {
                let (left, width) = self.beside(left, width);
                self.quote(b, left, width, None, color, depth);
            }
            BlockKind::Alert(alert) => {
                let (left, width) = self.beside(left, width);
                self.quote(b, left, width, Some(alert), color, depth);
            }
            BlockKind::List { start } => self.list(b, left, width, color, depth, start),
            BlockKind::ListItem { .. } => self.blocks(b, left, width, color, depth + 1),
            BlockKind::CodeBlock { lang } => {
                let label = if self.doc.str(lang).is_empty() {
                    None
                } else {
                    Some(self.doc.str(lang).to_string())
                };
                let (left, width) = self.beside(left, width);
                self.code_block(b, left, width, label, None);
            }
            BlockKind::Diagram { lang, .. } => {
                // A picture as wide as it can be: below any float, not squeezed beside it.
                self.clear_floats(left, width);
                let label = if self.doc.str(lang).is_empty() {
                    "diagram".to_string()
                } else {
                    self.doc.str(lang).to_string()
                };
                if !self.diagram_block(b, left, width) {
                    let why = self.fallback_reason(b);
                    self.code_block(b, left, width, Some(label), Some(why));
                }
            }
            BlockKind::Math { .. } => {
                self.clear_floats(left, width);
                if !self.math_block(b, left, width) {
                    let why = self.fallback_reason(b);
                    self.code_block(b, left, width, Some("math".to_string()), Some(why));
                }
            }
            BlockKind::ThematicBreak => {
                // Beside a float the rule spans what the float leaves, as on GitHub.
                let rows = self.px(8.0) + self.hair();
                if self.beside_rows(left, width, rows).1 < self.px(40.0).min(width) {
                    self.clear_floats(left, width);
                }
                let (left, width) = self.beside_rows(left, width, rows);
                self.y += self.px(8.0);
                let h = self.hair();
                // `<hr width>`: narrower than the column, at the left unless `align` says so.
                let attrs = self.doc.attrs_of(b);
                let full = width;
                let width = match attrs.and_then(|a| a.width) {
                    Some(Length::Px(px)) => self.px(px as f32).min(full),
                    Some(Length::Percent(p)) => (full * f32::from(p) / 100.0).min(full),
                    None => full,
                }
                .round();
                let left = match attrs.map(|a| a.align) {
                    Some(Align::Center) => left + ((full - width) / 2.0).round(),
                    Some(Align::Right) => left + full - width,
                    _ => left,
                };
                self.paints.push(Paint::Rect {
                    x: left,
                    y: self.y,
                    w: width,
                    h,
                    radius: 0.0,
                    color: self.theme.border,
                });
                self.y += h + self.px(16.0);
            }
            // A table keeps its width: it stands beside a float when it fits there, else it
            // starts below (`table` decides).
            BlockKind::Table => self.table(b, left, width),
            BlockKind::TableRow { .. } | BlockKind::TableCell { .. } => {
                // Only reached outside a table, which the model's shape promise rules out.
                self.blocks(b, left, width, color, depth + 1);
            }
            BlockKind::Details { .. } => {
                let (left, width) = self.beside(left, width);
                self.details(b, left, width, color, depth);
            }
            BlockKind::Summary => {}
            BlockKind::FootnoteDefinition { .. } => {
                // Moved to the end list; never drawn in flow.
            }
            BlockKind::Div { .. } | BlockKind::DefTerm => {
                self.blocks(b, left, width, color, depth + 1);
            }
            BlockKind::DefDesc => self.definition(b, left, width, color, depth),
            BlockKind::Figure { .. } => {
                let margin = self.figure_margin(width);
                self.blocks(b, left + margin, width - 2.0 * margin, color, depth + 1);
                self.y += self.px(12.0);
            }
            BlockKind::FigCaption => {
                let muted = self.theme.muted;
                self.blocks(b, left, width, muted, depth + 1);
            }
        }
    }

    pub(super) fn text_layout(&mut self, inline: &Inline, txt: &Txt) -> Layout<Brush> {
        if inline.notes.is_empty() {
            return self.build_layout(inline, txt, &[]);
        }
        // Ruby: lay the text out as it would be, then give each base a zero-width box above its
        // baseline that is tall enough for the annotation, so the line grows upward by exactly that.
        let plain = self.build_layout(inline, txt, &[]);
        let mut spacers = Vec::new();
        for note in &inline.notes {
            let Some(line) = plain
                .lines()
                .find(|line| line.text_range().contains(&note.base.start))
            else {
                continue;
            };
            let metrics = line.metrics();
            let band = self
                .note_layout(note, txt.size, txt.color)
                .1
                .height()
                .round()
                + self.px(1.0);
            spacers.push((
                note.base.start,
                metrics.baseline - metrics.block_min_coord + band,
            ));
        }
        self.build_layout(inline, txt, &spacers)
    }

    /// A ruby annotation as its own small layout, half the size of the text it annotates.
    fn note_layout(&mut self, note: &RubyNote, size: f32, color: Color) -> (Inline, Layout<Brush>) {
        let mut inline = Inline::default();
        inline.push_doc(&note.text, Style::default(), note.doc);
        let txt = Txt {
            size: size * 0.5,
            line_height: 1.2,
            weight: 400.0,
            mono: false,
            color,
            max: None,
        };
        let layout = self.build_layout(&inline, &txt, &[]);
        (inline, layout)
    }

    /// `spacers` are (text offset, height above the baseline) for boxes that draw nothing.
    fn build_layout(
        &mut self,
        inline: &Inline,
        txt: &Txt,
        spacers: &[(usize, f32)],
    ) -> Layout<Brush> {
        let boxes: Vec<(u32, f32, f32, Option<f32>)> = inline
            .boxes
            .iter()
            .map(|image| self.box_size(image, txt))
            .collect();
        let mut builder = self
            .layouts
            .ranged_builder(self.fonts, &inline.text, self.scale, true);
        let family = if txt.mono {
            self.theme.mono
        } else {
            self.theme.sans
        };
        builder.push_default(StyleProperty::FontFamily(FontFamily::from(family)));
        builder.push_default(StyleProperty::FontSize(txt.size));
        builder.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(
            txt.line_height,
        )));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(txt.weight)));
        builder.push_default(StyleProperty::Brush(brush(txt.color)));
        if self.break_words {
            builder.push_default(StyleProperty::OverflowWrap(OverflowWrap::Anywhere));
        }
        // parley keeps one entry for each stretch of text with a style of its own and panics past
        // 65,535 of them ("too many styles"). A range pushed adds at most two stretches (one
        // when it starts where the last one ended, as the tokens of a code block do), so they
        // are counted and the pushes stop at [`MAX_STYLE_STRETCHES`]: what comes after in a
        // paragraph with that many styled runs is drawn in the paragraph's own style.
        let (mut stretches, mut styled_to) = (1usize, 0usize);
        for (range, style) in &inline.runs {
            let range = range.clone();
            // A run that starts where the last one ended adds one stretch, any other two.
            let cost = if range.start == styled_to { 1 } else { 2 };
            if stretches + cost > MAX_STYLE_STRETCHES {
                break;
            }
            stretches += cost;
            styled_to = range.end;
            if style.bold {
                builder.push(StyleProperty::FontWeight(FontWeight::BOLD), range.clone());
            }
            if style.italic {
                builder.push(StyleProperty::FontStyle(FontStyle::Italic), range.clone());
            }
            if style.strike {
                builder.push(StyleProperty::Strikethrough(true), range.clone());
            }
            if style.underline || style.link {
                builder.push(StyleProperty::Underline(true), range.clone());
            }
            if style.abbr {
                builder.push(StyleProperty::Underline(true), range.clone());
                builder.push(
                    StyleProperty::UnderlineSize(Some(DOTTED_UNDERLINE)),
                    range.clone(),
                );
            }
            if style.link || style.accent {
                builder.push(
                    StyleProperty::Brush(brush(self.theme.accent)),
                    range.clone(),
                );
            }
            if style.muted || style.broken {
                builder.push(StyleProperty::Brush(brush(self.theme.muted)), range.clone());
            }
            if style.broken {
                // No size of its own is ever asked for elsewhere, so this one marks the run for
                // the dashed underline drawn below.
                builder.push(
                    StyleProperty::UnderlineSize(Some(DASHED_UNDERLINE)),
                    range.clone(),
                );
            }
            if let Some(color) = style.color {
                builder.push(StyleProperty::Brush(brush(color)), range.clone());
            }
            if style.sub || style.sup || style.mark {
                // Last, so it keeps whichever colour the run ended up with.
                let color = style.color.unwrap_or(if style.broken {
                    self.theme.muted
                } else if style.link || style.accent {
                    self.theme.accent
                } else if style.muted {
                    self.theme.muted
                } else {
                    txt.color
                });
                let mut shifted = brush(color);
                shifted[3] = if style.sup {
                    crate::text::RAISED
                } else if style.sub {
                    crate::text::LOWERED
                } else {
                    crate::text::MARKED
                };
                builder.push(StyleProperty::Brush(shifted), range.clone());
            }
            if style.code || style.kbd || style.math {
                builder.push(
                    StyleProperty::FontFamily(FontFamily::from(self.theme.mono)),
                    range.clone(),
                );
                builder.push(
                    StyleProperty::FontSize(txt.size * style.size_factor()),
                    range.clone(),
                );
            } else if style.small || style.sub || style.sup || style.caption {
                builder.push(
                    StyleProperty::FontSize(txt.size * style.size_factor()),
                    range.clone(),
                );
            }
        }
        // A ruby base is kept whole, as a browser keeps it: no line break falls inside it, so its
        // annotation sits over one line. parley reads the mode of the atom before a break, so the
        // last character is left out and a break after the base stays possible. A base too long
        // to hold on one line stays breakable.
        for note in &inline.notes {
            let base = &inline.text[note.base.clone()];
            let Some((last, _)) = base.char_indices().next_back() else {
                continue;
            };
            if last > 0
                && base.chars().count() <= RUBY_WHOLE_MAX
                && stretches + 2 <= MAX_STYLE_STRETCHES
            {
                stretches += 2;
                builder.push(
                    StyleProperty::TextWrapMode(TextWrapMode::NoWrap),
                    note.base.start..note.base.start + last,
                );
            }
        }
        // Last, so it wins over a code run's family: emoji sequences that need the colour font.
        mdshared_text::push_emoji_runs_up_to(
            &mut builder,
            &inline.text,
            family,
            (MAX_STYLE_STRETCHES - stretches) / 2,
        );
        for (index, (image, &(id, mut width, mut height, mut baseline))) in
            inline.boxes.iter().zip(&boxes).enumerate()
        {
            // The list-picture cap: in a list item, with the shell's opt-in, a picture draws at
            // the smaller of its item's text width (`txt.max`) and the cap. A formula's box is
            // excluded: it is a probe `box_size` resizes, and a formula is not a picture to
            // open whole.
            let cap = if image.math.is_none() {
                self.list_cap
            } else {
                None
            };
            let limit = cap.map_or(txt.max, |cap| Some(txt.max.map_or(cap, |max| max.min(cap))));
            let natural = width;
            if let Some(max) = limit
                && width > max
            {
                let shrink = max / width;
                height *= shrink;
                baseline = baseline.map(|b| b * shrink);
                width = max;
            }
            // The cap, not merely the column, is what drew it smaller: a click may then say it
            // opens whole. Equal to the cap or the column, it is unchanged and says nothing.
            let capped =
                cap.is_some_and(|cap| cap < natural && !txt.max.is_some_and(|max| cap >= max));
            if baseline.is_none() {
                // `align` on an image: `middle` centres it on the lowercase letters, `top` hangs
                // it from the top of the text. Anything else sits on the baseline.
                let em = txt.size * self.scale;
                baseline = match image.align {
                    ImageAlign::Middle => Some(height / 2.0 + em * 0.27),
                    ImageAlign::Top => Some((em * 0.8).min(height)),
                    _ => None,
                };
            }
            builder.push_inline_box(InlineBox {
                id: u64::from(id)
                    | if image.reserved { RESERVED } else { 0 }
                    | if capped { CAPPED } else { 0 }
                    | (index as u64) << BOX_INDEX_SHIFT,
                kind: InlineBoxKind::InFlow,
                index: image.at,
                width,
                height,
                baseline,
                vertical_align: VerticalAlign::BASELINE,
            });
        }
        for &(index, height) in spacers {
            builder.push_inline_box(InlineBox {
                id: SPACER,
                kind: InlineBoxKind::InFlow,
                index,
                width: 0.0,
                height,
                baseline: None,
                vertical_align: VerticalAlign::BASELINE,
            });
        }
        let mut layout = builder.build(&inline.text);
        match (self.wrap, txt.max) {
            (Some(wrap), Some(full)) => {
                let mut breaker = layout.break_lines();
                loop {
                    let y = wrap.y + breaker.committed_y() as f32;
                    let (lo, hi) = band(&self.floats, wrap.x, wrap.x + full, y, y + wrap.line);
                    let (max, x) = ((hi - lo).max(1.0), lo - wrap.x);
                    let state = breaker.state_mut();
                    state.set_layout_max_advance(max);
                    state.set_line_max_advance(max);
                    state.set_line_x(x);
                    if breaker.break_next().is_none() {
                        break;
                    }
                }
                breaker.finish();
            }
            _ => layout.break_all_lines(txt.max),
        }
        layout.align(Alignment::Start, AlignmentOptions::default());
        layout
    }

    /// An inline box's store id and size. A math box resolves the raster for this text's size
    /// and colour here.
    fn box_size(&mut self, image: &ImageBox, txt: &Txt) -> (u32, f32, f32, Option<f32>) {
        let (mut width, mut height, mut baseline) = (image.width, image.height, image.baseline);
        let mut id = image.id;
        if let Some((start, end)) = image.math {
            // The probe in `push_atom` is body size in the text colour. A heading, table cell,
            // footnote or muted quote asks for another size or colour, which is another key:
            // the store renders it once and every later layout finds it.
            let target = (txt.size * 2.0 * self.scale).clamp(8.0, 512.0);
            let source = self
                .doc
                .text
                .get(start as usize..end as usize)
                .unwrap_or("");
            let (key, found) = self
                .store
                .math(source, target, txt.color, false, self.allow);
            self.note(key, &found, true);
            id = key;
            match found {
                Found::Ready(math, _) => {
                    width = math.width as f32 / 2.0;
                    height = math.height as f32 / 2.0;
                    baseline = Some(math.baseline as f32 / 2.0);
                }
                // Not rendered yet in this pass: the probe, scaled, stands in.
                Found::Unknown => {
                    let probe = self.theme.body_size * 2.0 * self.scale;
                    let ratio = target / probe;
                    width *= ratio;
                    height *= ratio;
                    baseline = baseline.map(|b| b * ratio);
                }
                _ => {
                    width = 0.0;
                    height = 0.0;
                    baseline = None;
                }
            }
        }
        (id, width, height, baseline)
    }

    /// Why a formula or diagram block shows its source: the parser's reason, or that drawing it
    /// failed (TeX or Mermaid the engine rejects, or no engine).
    fn fallback_reason(&self, b: u32) -> String {
        match self.doc.blocks[b as usize].kind {
            BlockKind::Diagram {
                oversize: Some(why),
                ..
            }
            | BlockKind::Math {
                oversize: Some(why),
            } => why.to_string(),
            _ => "Could not be drawn".to_string(),
        }
    }

    /// The `dir` of the nearest HTML block around `block` that states one.
    pub(super) fn inherited_dir(&self, block: u32) -> Option<Dir> {
        if self.doc.block_attrs.is_empty() {
            return None;
        }
        let mut b = block;
        loop {
            if let Some(dir) = self.doc.attrs_of(b).and_then(|a| a.dir)
                && dir != Dir::Auto
            {
                return Some(dir);
            }
            let parent = self.doc.blocks[b as usize].parent;
            if parent == NONE {
                return None;
            }
            b = parent;
        }
    }

    /// Gives text inside a `dir` block that direction as its base, by the Unicode mark that
    /// states it, so punctuation and mixed runs are ordered as the block says and not as the
    /// first letter happens to.
    pub(super) fn mark_dir(&self, inline: &mut Inline, block: u32) {
        if inline.text.trim().is_empty() {
            return;
        }
        match self.inherited_dir(block) {
            Some(Dir::Rtl) => inline.prepend("\u{200F}"),
            Some(Dir::Ltr) => inline.prepend("\u{200E}"),
            _ => {}
        }
    }

    /// Lines of text with no `align` start at the side their `dir` names. Without a `dir` each
    /// paragraph follows its own first strong character, which is what the layout did already.
    pub(super) fn apply_dir(&self, layout: &mut Layout<Brush>, block: u32, align: Align) {
        if align != Align::None {
            return;
        }
        match self.inherited_dir(block) {
            Some(Dir::Rtl) => layout.align(Alignment::Right, AlignmentOptions::default()),
            Some(Dir::Ltr) => layout.align(Alignment::Left, AlignmentOptions::default()),
            _ => {}
        }
    }

    /// The `align` of the nearest `<figure>`, `<div>` or `<center>` a block sits in that sets
    /// one, which its text and images follow.
    pub(super) fn inherited_align(&self, block: u32) -> Align {
        let mut b = block;
        loop {
            let block = &self.doc.blocks[b as usize];
            if let BlockKind::Figure { align } | BlockKind::Div { align } = block.kind
                && align != Align::None
            {
                return align;
            }
            if block.parent == NONE {
                return Align::None;
            }
            b = block.parent;
        }
    }

    pub(super) fn aligned_x(
        &self,
        left: f32,
        width: f32,
        layout: &Layout<Brush>,
        align: Align,
    ) -> f32 {
        match align {
            Align::Center => left + ((width - layout.width()) / 2.0).round(),
            Align::Right => left + (width - layout.width()).round(),
            _ => left,
        }
    }

    /// Pushes the chips, the glyphs and the decorations for one laid-out inline block, in that order.
    pub(super) fn emit(
        &mut self,
        inline: &Inline,
        layout: Layout<Brush>,
        x: f32,
        y: f32,
        base_size: f32,
    ) {
        if y >= self.max_y {
            return;
        }
        let layout = Rc::new(layout);
        // Only document text is hittable; a list marker or a language label is drawn but has no
        // document offsets to select.
        let track = self.record && !inline.origins.is_empty();
        let source = track.then(|| Rc::new(inline.clone()));
        let mut images = Vec::new();
        for line in layout.lines() {
            if y + line.metrics().block_min_coord >= self.max_y {
                break;
            }
            for item in line.items() {
                if let PositionedLayoutItem::InlineBox(inline_box) = item {
                    if inline_box.id & SPACER != 0 {
                        continue;
                    }
                    let image = inline
                        .boxes
                        .get((inline_box.id >> BOX_INDEX_SHIFT) as usize);
                    if self.record
                        && let Some(ImageBox {
                            math: Some((start, end)),
                            ..
                        }) = image
                        && inline_box.width > 0.0
                    {
                        self.sources.push(SourceBox {
                            x: x + inline_box.x,
                            y: y + inline_box.y,
                            w: inline_box.width,
                            h: inline_box.height,
                            source: Source {
                                kind: SourceKind::Formula,
                                start: *start,
                                end: *end,
                            },
                        });
                    }
                    if self.record
                        && let Some(picture) = image
                        && picture.math.is_none()
                        && !picture.reserved
                        && inline_box.width > 0.0
                    {
                        self.image_hits.push(ImageHitBox {
                            x: x + inline_box.x,
                            y: y + inline_box.y,
                            w: inline_box.width,
                            h: inline_box.height,
                            id: inline_box.id as u32,
                            capped: inline_box.id & CAPPED != 0,
                            at: picture.doc,
                            block: picture.block,
                            link: enclosing_link(self.doc, picture.span_parent),
                        });
                    }
                    if inline_box.id & RESERVED != 0 {
                        // A declared size with no pixels yet: the reserved box, tinted.
                        images.push(Paint::Rect {
                            x: x + inline_box.x,
                            y: y + inline_box.y,
                            w: inline_box.width,
                            h: inline_box.height,
                            radius: self.px(3.0),
                            color: self.theme.code_bg,
                        });
                        continue;
                    }
                    images.push(Paint::Image {
                        index: inline_box.id as u32,
                        x: x + inline_box.x,
                        y: y + inline_box.y,
                        w: inline_box.width,
                        h: inline_box.height,
                    });
                }
            }
        }
        let mut chips = Vec::new();
        let mut decos = Vec::new();
        let mut lines = Vec::new();
        for line in layout.lines() {
            let metrics = line.metrics();
            if y + metrics.block_min_coord >= self.max_y {
                break;
            }
            let line_height = metrics.line_height.max(1.0);
            let baseline = y + metrics.baseline;
            let top = baseline - line_height * 0.82;
            let bottom = baseline + line_height * 0.18;
            if let Some(source) = &source
                && let Some(doc_start) = inline.doc_at(line.text_range().start)
            {
                lines.push(LineGeom {
                    top,
                    bottom,
                    layout: layout.clone(),
                    source: source.clone(),
                    x,
                    y,
                    end: line.text_range().end,
                    shift: metrics.inline_min_coord,
                    x0: x + metrics.inline_min_coord + metrics.offset,
                    x1: x + metrics.inline_min_coord + metrics.offset + metrics.advance,
                    doc_start,
                    doc_end: inline.doc_at(line.text_range().end).unwrap_or(doc_start),
                });
            }
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                    continue;
                };
                let run = glyph_run.run();
                // A line-scoped run reports the whole line's range from 	ext_range, so the run's
                // own start is its first cluster's text range.
                let run_start = run.clusters().next().map_or(0, |c| c.text_range().start);
                let style = inline.style_at(run_start);
                let dev = base_size * style.size_factor() * self.scale;
                let (gx, baseline, advance) = (
                    x + glyph_run.offset(),
                    y + glyph_run.baseline(),
                    glyph_run.advance(),
                );
                if style.code || style.kbd || style.math {
                    let pad = self.px(3.0);
                    chips.push(Paint::Rect {
                        x: gx - pad,
                        y: (baseline - dev * 0.92).round(),
                        w: advance + 2.0 * pad,
                        h: (dev * 1.24).round().max(1.0),
                        radius: self.px(3.0),
                        color: self.theme.code_bg,
                    });
                }
                // Decorations come from the glyph run's own style: one shaped run holds several
                // of them when only a decoration changes, so the run's first cluster cannot say.
                let run_style = glyph_run.style();
                let color = run_style.brush;
                if color[3] == crate::text::MARKED {
                    chips.push(Paint::Rect {
                        x: gx - self.px(1.0),
                        y: (baseline - dev * 0.98).round(),
                        w: advance + self.px(2.0),
                        h: (dev * 1.3).round().max(1.0),
                        radius: self.px(2.0),
                        color: self.theme.mark(),
                    });
                }
                let baseline = baseline + crate::text::baseline_shift(color, dev);
                let color = [color[0], color[1], color[2]];
                let thickness = (dev * 0.065).round().max(1.0);
                let size = run_style.underline.as_ref().and_then(|u| u.size);
                if size == Some(DOTTED_UNDERLINE) {
                    // Dots as wide as the line is thick, on a grid of the page.
                    let period = (thickness * 2.0).max(2.0);
                    let mut x = (gx / period).floor() * period;
                    while x < gx + advance {
                        if x >= gx {
                            decos.push(Paint::Rect {
                                x,
                                y: (baseline + dev * 0.13).round(),
                                w: thickness,
                                h: thickness,
                                radius: 0.0,
                                color,
                            });
                        }
                        x += period;
                    }
                } else if size.is_some() {
                    // Dashes on a grid of the page, so neighbouring runs of one link line up.
                    let (dash, period) =
                        (self.px(3.0).round().max(2.0), self.px(5.0).round().max(3.0));
                    let mut x = (gx / period).floor() * period;
                    while x < gx + advance {
                        let (from, to) = (x.max(gx), (x + dash).min(gx + advance));
                        if to > from {
                            decos.push(Paint::Rect {
                                x: from,
                                y: (baseline + dev * 0.13).round(),
                                w: to - from,
                                h: thickness,
                                radius: 0.0,
                                color,
                            });
                        }
                        x += period;
                    }
                } else if run_style.underline.is_some() {
                    decos.push(Paint::Rect {
                        x: gx,
                        y: (baseline + dev * 0.13).round(),
                        w: advance,
                        h: thickness,
                        radius: 0.0,
                        color,
                    });
                }
                if run_style.strikethrough.is_some() {
                    decos.push(Paint::Rect {
                        x: gx,
                        y: (baseline - dev * 0.3).round(),
                        w: advance,
                        h: thickness,
                        radius: 0.0,
                        color,
                    });
                }
            }
        }
        if track {
            self.hits.extend(lines);
        }
        self.paints.extend(images);
        self.paints.extend(chips);
        // Each annotation sits centred over its base, in the band the line was made taller by. It
        // keeps the colour of the text it annotates.
        let mut notes = Vec::new();
        for note in &inline.notes {
            let Some(first) = Cluster::from_byte_index(&layout, note.base.start) else {
                continue;
            };
            let metrics = *first.line().metrics();
            // A line beside a float at the left starts `inline_min_coord` in, which the
            // cluster offsets leave out.
            let shift = metrics.inline_min_coord;
            let start = shift + first.visual_offset().unwrap_or(0.0);
            let last = inline.text[..note.base.end]
                .char_indices()
                .next_back()
                .and_then(|(at, _)| Cluster::from_byte_index(&layout, at))
                .filter(|c| c.path().line_index() == first.path().line_index());
            // A base that wraps is centred over its part on the first line.
            let end = last.map_or(shift + metrics.offset + metrics.advance, |c| {
                c.visual_offset().map_or(start, |offset| shift + offset) + c.advance()
            });
            let brush = first.style().brush;
            notes.push((
                note.clone(),
                (start + end) / 2.0,
                metrics.block_min_coord,
                [brush[0], brush[1], brush[2]],
            ));
        }
        self.paints.push(Paint::Text { layout, x, y });
        self.paints.extend(decos);
        for (note, centre, top, color) in notes {
            let (note_inline, note_layout) = self.note_layout(&note, base_size, color);
            let width = note_layout.width();
            let nx = (x + centre - width / 2.0).min(self.width - width).max(x);
            self.emit(&note_inline, note_layout, nx, y + top, base_size * 0.5);
        }
    }
}
