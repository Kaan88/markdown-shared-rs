//! Moving the caret by keys: clusters, words, visual lines with a goal x, the ends of a visual
//! line and of the text, and pages.

use parley::Affinity;

use super::TextArea;
use super::layout::Geo;
use crate::gfx::Gfx;

/// A caret movement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Nav {
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    LineStart,
    LineEnd,
    TextStart,
    TextEnd,
    PageUp,
    PageDown,
}

impl TextArea {
    /// Moves the caret, extending the selection when `extend`. True when the caret, the
    /// selection or the view changed.
    pub(super) fn nav(&mut self, gfx: &mut Gfx, geo: &Geo, nav: Nav, extend: bool) -> bool {
        let before = (self.caret, self.anchor, self.affinity, self.scroll);
        self.preedit = None;
        let sel = self.selection();
        let collapse = !extend && !sel.is_empty();
        let goal = self.goal;
        let (to, affinity, keep_goal) = match nav {
            Nav::Left if collapse => (sel.start, Affinity::Downstream, false),
            Nav::Right if collapse => (sel.end, Affinity::Downstream, false),
            Nav::Left => (
                self.buf.prev_grapheme(self.caret),
                Affinity::Downstream,
                false,
            ),
            Nav::Right => (
                self.buf.next_grapheme(self.caret),
                Affinity::Downstream,
                false,
            ),
            Nav::WordLeft => (self.buf.prev_word(self.caret), Affinity::Downstream, false),
            Nav::WordRight => (self.buf.next_word(self.caret), Affinity::Downstream, false),
            Nav::TextStart => (0, Affinity::Downstream, false),
            Nav::TextEnd => (self.buf.len(), Affinity::Downstream, false),
            Nav::LineStart | Nav::LineEnd => {
                let (para, k, ..) = self.caret_place(gfx, geo);
                let s = self.shape(gfx, geo, para, false);
                let line = &s.lines[k];
                if nav == Nav::LineStart {
                    (s.model(line.range.start), Affinity::Downstream, false)
                } else {
                    let wrapped = k + 1 < s.lines.len();
                    let affinity = if wrapped {
                        Affinity::Upstream
                    } else {
                        Affinity::Downstream
                    };
                    (s.model(line.range.end), affinity, false)
                }
            }
            Nav::Up | Nav::Down => {
                let (para, k, x, ..) = self.caret_place(gfx, geo);
                let goal = goal.unwrap_or(x);
                let (to, affinity) = self.vertical(gfx, geo, para, k, goal, nav == Nav::Down);
                self.goal = Some(goal);
                (to, affinity, true)
            }
            Nav::PageUp | Nav::PageDown => {
                let down = nav == Nav::PageDown;
                let (para, _, x, ly, lh, _) = self.caret_place(gfx, geo);
                let goal = goal.unwrap_or(x);
                let page = (geo.view.h - geo.pitch()).max(geo.pitch());
                let page = if down { page } else { -page };
                let (p2, dy2) = self.walk(gfx, geo, para, ly + lh / 2.0 + page);
                let s = self.shape(gfx, geo, p2, false);
                let k = s.line_at(dy2);
                let (to, affinity) = s.hit(k, goal);
                self.scroll_y(gfx, geo, page);
                self.goal = Some(goal);
                (to, affinity, true)
            }
        };
        self.caret = self.buf.floor(to);
        self.affinity = affinity;
        if !extend {
            self.anchor = self.caret;
        }
        if !keep_goal {
            self.goal = None;
        }
        self.restart = true;
        self.history.seal();
        self.reveal_caret(gfx, geo);
        before != (self.caret, self.anchor, self.affinity, self.scroll)
    }

    /// The byte a line up or down from line `k` of paragraph `para` lands on at `goal`: past
    /// the first line the start of the text, past the last its end.
    fn vertical(
        &mut self,
        gfx: &mut Gfx,
        geo: &Geo,
        para: usize,
        k: usize,
        goal: f32,
        down: bool,
    ) -> (usize, Affinity) {
        let s = self.shape(gfx, geo, para, false);
        let (para, k) = if down {
            if k + 1 < s.lines.len() {
                (para, k + 1)
            } else if para + 1 < self.buf.paras() {
                (para + 1, 0)
            } else {
                return (self.buf.len(), Affinity::Downstream);
            }
        } else if k > 0 {
            (para, k - 1)
        } else if para > 0 {
            let n = self.shape(gfx, geo, para - 1, false).lines.len();
            (para - 1, n - 1)
        } else {
            return (0, Affinity::Downstream);
        };
        self.shape(gfx, geo, para, false).hit(k, goal)
    }
}
