//! Drawing a text area: the visible paragraphs only, find marks behind the text, the
//! selection over them, the text, a preedit's underline, the caret; and the scrollbars.

use std::time::Duration;

use super::{Area, AreaColors, TextArea};
use crate::anim::{Animator, AsId};
use crate::gfx::{Painter, Rect};
use crate::theme::Palette;
use crate::tokens::HighlightPair;

impl TextArea {
    /// Draws the text in `area` (clipped to it): every match of the find query behind the text
    /// in [`AreaColors::found`] (the selected one in `found_current`), the selection when
    /// `focused` (also while an input method composes: it is what a commit replaces), the text, a preedit underlined at the caret, and the caret when `focused` and
    /// `caret_on`. The placeholder is drawn while the text is empty. Brings the caret into view
    /// first when an edit or a move asked for it. The painter's scale is used, whatever
    /// `area.scale` says.
    ///
    /// Returns the caret's rectangle (the input method's caret while composing) in the area's
    /// coordinates, whether or not the blink shows it: what a focused area gives
    /// [`Cx::set_ime_focus`](crate::host::Cx::set_ime_focus). `None` when the area cannot show
    /// text (a rectangle with no size, a size or scale that is not a positive number).
    ///
    /// The scrollbars are [`draw_bars`](Self::draw_bars)'s; the menu is
    /// [`draw_menu`](Self::draw_menu)'s, drawn last.
    pub fn draw(
        &mut self,
        p: &mut Painter,
        area: Area,
        colors: &AreaColors,
        focused: bool,
        caret_on: bool,
    ) -> Option<Rect> {
        self.draw_highlighted(p, area, colors, None, focused, caret_on)
    }

    /// Draws exactly as [`draw`](Self::draw) does, except that with `highlight` (from
    /// [`crate::tokens::highlight_pair`], `Some` under high contrast) the selection is drawn the
    /// Windows way: an opaque fill in `highlight.fill`, the selected glyphs in `highlight.text`,
    /// a selected line break as a sliver of the same fill, in place of `colors.selection` at 0.35
    /// alpha. A find mark under the selection is covered by it. With `None` it is `draw`, pixel
    /// for pixel.
    pub fn draw_highlighted(
        &mut self,
        p: &mut Painter,
        area: Area,
        colors: &AreaColors,
        highlight: Option<HighlightPair>,
        focused: bool,
        caret_on: bool,
    ) -> Option<Rect> {
        let area = Area {
            scale: p.scale,
            ..area
        };
        let geo = self.geo(area)?;
        self.settle(p.gfx, &geo);
        let old = p.clip(area.rect);
        let ox = geo.view.x - self.scroll.x;
        if self.is_empty() && self.preedit.is_none() && !self.placeholder.is_empty() {
            let wrap = geo.wrap;
            let layout = p.gfx.area_layout_lined(
                geo.face,
                geo.size,
                geo.scale,
                wrap,
                &self.placeholder,
                geo.line,
            );
            p.draw_layout_tinted(&layout, geo.view.x, geo.view.y, colors.placeholder);
        }
        let sel = self.selection();
        let composing = self.preedit.is_some();
        let current = self.find_status().current;
        let shown = self.visible(p.gfx, &geo);
        let marks = self.matches();
        for (para, s, top) in shown {
            let range = self.buf.para(para);
            // Find marks, behind everything.
            let first = marks.partition_point(|m| m.end <= range.start);
            for (i, m) in marks.iter().enumerate().skip(first) {
                if m.start > range.end {
                    break;
                }
                let colour = if Some(i) == current {
                    colors.found_current
                } else {
                    colors.found
                };
                let (a, b) = (s.display_from(m.start), s.display(m.end));
                for l in &s.lines {
                    l.cells.spans(a..b, |sp| {
                        p.fill(
                            Rect::new(ox + sp.start, top + l.y, sp.end - sp.start, l.h),
                            colour,
                        );
                    });
                }
            }
            // The selection, with a sliver for a selected line break. Under high contrast it is
            // laid over the text instead, opaque, with the glyphs drawn again in its ink.
            let mut covered = Vec::new();
            if focused && !sel.is_empty() {
                let (a, b) = (sel.start.max(range.start), sel.end.min(range.end));
                if a < b {
                    let (da, db) = (s.display_from(a), s.display(b));
                    for l in &s.lines {
                        l.cells.spans(da..db, |sp| {
                            let r = Rect::new(ox + sp.start, top + l.y, sp.end - sp.start, l.h);
                            if highlight.is_some() {
                                covered.push(r);
                            } else {
                                p.fill_a(r, colors.selection, 0.35);
                            }
                        });
                    }
                }
                if sel.start <= range.end && sel.end > range.end {
                    let l = &s.lines[s.lines.len() - 1];
                    let x = ox + l.cells.width.max(0.0);
                    let r = Rect::new(x, top + l.y, geo.size * 0.35, l.h);
                    if highlight.is_some() {
                        covered.push(r);
                    } else {
                        p.fill_a(r, colors.selection, 0.35);
                    }
                }
            }
            if let Some(layout) = &s.layout {
                p.draw_layout_tinted(layout, ox, top, colors.text);
                if let Some(hl) = highlight {
                    for r in covered {
                        p.fill(r, hl.fill);
                        let old = p.clip(r);
                        p.draw_layout_tinted(layout, ox, top, hl.text);
                        p.restore(old);
                    }
                }
            } else if let Some(hl) = highlight {
                for r in covered {
                    p.fill(r, hl.fill);
                }
            }
            // The preedit: underlined, its selected clause marked.
            if let (Some(pre), Some((at, len))) = (&self.preedit, s.pre_span()) {
                for l in &s.lines {
                    let line = (top + l.base + 2.0 / geo.scale).round_to(geo.scale);
                    l.cells.spans(at..at + len, |sp| {
                        p.fill(
                            Rect::new(ox + sp.start, line, sp.end - sp.start, p.px()),
                            colors.text,
                        );
                    });
                    if let Some((ca, cb)) = pre.cursor.filter(|c| c.0 < c.1) {
                        l.cells.spans(at + ca..at + cb, |sp| {
                            p.fill_a(
                                Rect::new(ox + sp.start, top + l.y, sp.end - sp.start, l.h),
                                colors.selection,
                                0.25,
                            );
                        });
                    }
                }
            }
        }
        let caret = self.caret_rect_in(p.gfx, &geo);
        if focused && caret_on && (!self.has_selection() || composing) {
            let shown = caret.bottom() > geo.view.y && caret.y < geo.view.bottom();
            if shown {
                p.fill(caret, colors.caret);
            }
        }
        p.restore(old);
        Some(caret)
    }

    /// [`draw`](Self::draw) with a caret that blinks at the system's rate:
    /// [`blink_caret`](Self::blink_caret) of the same `anim`, `id`, `blink` and `focused` gives
    /// its `caret_on`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_blinking(
        &mut self,
        p: &mut Painter,
        anim: &mut Animator,
        id: impl AsId,
        blink: Option<Duration>,
        area: Area,
        colors: &AreaColors,
        focused: bool,
    ) -> Option<Rect> {
        let caret_on = self.blink_caret(anim, id, blink, focused);
        self.draw(p, area, colors, focused, caret_on)
    }

    /// Draws the overlay scrollbars the text needs in `area` ([`crate::scroll`]'s, thin at
    /// rest and wider while `active`: the pointer is over the area, or a thumb is dragged).
    /// Nothing when the text fits.
    pub fn draw_bars(&mut self, p: &mut Painter, pal: &Palette, area: Area, active: bool) {
        let area = Area {
            scale: p.scale,
            ..area
        };
        let Some(geo) = self.geo(area) else {
            return;
        };
        let (down, across) = self.bars_in(p.gfx, &geo, area);
        let active = active || self.pointer.is_held();
        if let Some((track, thumb)) = down {
            crate::scroll::draw_scrollbar(p, pal, track, thumb, active);
        }
        if let Some((track, thumb)) = across {
            crate::scroll::draw_hscrollbar(p, pal, track, thumb, active);
        }
    }

    /// The scrollbars' tracks and thumbs in `area`, the vertical first, each `None` when the
    /// text fits that way: for a caller that draws them its own way or hit-tests them.
    #[allow(clippy::type_complexity)]
    pub fn bars(
        &mut self,
        gfx: &mut crate::gfx::Gfx,
        area: Area,
    ) -> (Option<(Rect, Rect)>, Option<(Rect, Rect)>) {
        match self.geo(area) {
            Some(geo) => {
                self.settle(gfx, &geo);
                self.bars_in(gfx, &geo, area)
            }
            None => (None, None),
        }
    }
}

trait RoundTo {
    fn round_to(self, scale: f32) -> f32;
}

impl RoundTo for f32 {
    /// To the nearest device pixel.
    fn round_to(self, scale: f32) -> f32 {
        (self * scale).round() / scale
    }
}
