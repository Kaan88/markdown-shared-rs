//! Moving a caret in a shaped block: left and right by what is shown (a visual step across the
//! seams of left-to-right and right-to-left text), by word, to the ends of a line, up and down
//! at a goal x, and the logical steps an editor deletes by (grapheme, word).
//!
//! Every answer is a [`Step`]: a caret in this block, or the news that the move left the block
//! at its start or end, so the caller (which stacks the blocks) goes on in the neighbour block
//! and enters it with [`RichBlock::caret_on_line`]. The goal x of up and down is the caller's, as
//! in [`TextArea`](crate::textarea::TextArea): it keeps it while the arrow repeats.
//!
//! The visual walk. Each line has its stops, from [`Line::positions`]: the left edge of the first
//! cell and the right edge of every cell, one for each distinct x. Right visits them by growing
//! x. At the end of a line the walk goes on to the next line in reading order, which is the next
//! line down in a block whose text reads from the left and the previous one up in a block that
//! reads from the right (there, the visual right end of a line is where it starts). Where a
//! wrapped line ends and the next begins at one offset (the two sides of a wrap) the walk takes
//! one step for both, so an arrow press never seems to do nothing. Left is exactly the reverse.
//!
//! Deliberately not here: the movement into the next block, the goal x between blocks, the
//! selection, and any edit.

use super::geometry::{Affinity, Caret, RichBlock};
use crate::textfield::line::Stop;
use crate::textfield::{class, next_word, prev_word};
use std::ops::Range;
use unicode_segmentation::GraphemeCursor;

/// The object replacement character an inline box stands at.
const OBJECT: char = '\u{FFFC}';

/// The result of a movement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Step {
    /// The caret moved to (or stayed at) this place in the block.
    To(Caret),
    /// The move went past the start of the block: the caller goes to the block before it.
    Before,
    /// The move went past the end of the block: the caller goes to the block after it.
    After,
}

type Place = (usize, usize);

impl RichBlock {
    /// Whether the block's text reads from the right (its base direction, which the layout took
    /// from the text). The order of the lines in the arrow walk follows it, see
    /// [`left`](Self::left).
    pub fn base_rtl(&self) -> bool {
        self.layout.is_rtl()
    }

    /// The stops of line `k` left to right, each with its x, as carets that name the line they
    /// are on (the end of a wrapped line is upstream, nothing is after a line break). Never
    /// empty for a line of this block.
    pub(super) fn stops_of(&self, k: usize) -> Vec<(f32, Caret)> {
        let line = &self.lines[k];
        let last = k + 1 == self.lines.len();
        let mut out: Vec<(f32, Caret)> = self.cells[k]
            .positions(line.content_end)
            .into_iter()
            .map(|(x, stop)| {
                let offset = stop.byte.clamp(line.range.start, line.content_end);
                let affinity = if offset == line.range.end && !last {
                    Affinity::Upstream
                } else if stop.byte > line.content_end {
                    Affinity::Downstream
                } else {
                    Affinity::of(stop.affinity)
                };
                (x, Caret { offset, affinity })
            })
            .collect();
        if out.is_empty() {
            let at = Caret::at(line.content_end);
            let x = self.cells[k].x(Stop {
                byte: at.offset,
                affinity: parley::Affinity::Downstream,
            });
            out.push((x, at));
        }
        out
    }

    /// The line before `k` in the order the right arrow visits them.
    fn before(&self, k: usize) -> Option<usize> {
        if self.base_rtl() {
            (k + 1 < self.lines.len()).then_some(k + 1)
        } else {
            k.checked_sub(1)
        }
    }

    /// The line after `k` in the order the right arrow visits them.
    fn after(&self, k: usize) -> Option<usize> {
        if self.base_rtl() {
            k.checked_sub(1)
        } else {
            (k + 1 < self.lines.len()).then_some(k + 1)
        }
    }

    /// Whether the first stop of line `k` is the same offset as the last stop of the line before
    /// it in the walk: the two sides of a wrap, which the walk counts once, by leaving out this
    /// first one.
    fn first_is_shared(&self, k: usize) -> bool {
        let Some(p) = self.before(k) else {
            return false;
        };
        let (here, there) = (self.stops_of(k), self.stops_of(p));
        here.len() > 1 && here[0].1.offset == there[there.len() - 1].1.offset
    }

    /// Where `caret` is among the stops of its line: the line and the index of the nearest stop.
    /// The stop a walk leaves out (see [`first_is_shared`](Self::first_is_shared)) is the
    /// previous line's last.
    fn place(&self, caret: Caret) -> Option<Place> {
        if self.lines.is_empty() {
            return None;
        }
        let caret = Caret {
            offset: caret.offset.min(self.len),
            ..caret
        };
        let k = self.line_of_d(caret);
        let x = self.cells[k].x(self.stop(k, caret));
        let stops = self.stops_of(k);
        let i = nearest(&stops, x);
        if i == 0 && self.first_is_shared(k) {
            let p = self.before(k)?;
            return Some((p, self.stops_of(p).len() - 1));
        }
        Some((k, i))
    }

    fn at(&self, (k, i): Place) -> Caret {
        self.stops_of(k)[i].1
    }

    /// The next place in the walk, `forward` being the right arrow.
    fn walk(&self, (k, i): Place, forward: bool) -> Option<Place> {
        let len = self.stops_of(k).len();
        if forward {
            if i + 1 < len {
                return Some((k, i + 1));
            }
            let j = self.after(k)?;
            Some((j, usize::from(self.first_is_shared(j))))
        } else {
            if i == 0 {
                let p = self.before(k)?;
                return Some((p, self.stops_of(p).len() - 1));
            }
            if i == 1 && self.first_is_shared(k) {
                let p = self.before(k)?;
                return Some((p, self.stops_of(p).len() - 1));
            }
            Some((k, i - 1))
        }
    }

    fn arrow(&self, caret: Caret, forward: bool) -> Step {
        let off_end = |forward: bool| {
            if forward != self.base_rtl() {
                Step::After
            } else {
                Step::Before
            }
        };
        let Some(here) = self.place(caret) else {
            return off_end(forward);
        };
        match self.walk(here, forward) {
            Some(to) => Step::To(self.at(to)),
            None => off_end(forward),
        }
    }

    /// The caret one stop to the right of `caret`, as shown: by cluster, the same on either side
    /// of a change of writing direction. At the right end of a line it goes on to the next line
    /// in reading order, which is the line below in text that reads from the left and the line
    /// above in text that reads from the right ([`base_rtl`](Self::base_rtl)); past the last
    /// of them it gives [`Step::After`] in text that reads from the left and [`Step::Before`] in
    /// the other. The two sides of a wrap count as one stop. An inline box is one stop wide.
    pub fn right(&self, caret: Caret) -> Step {
        self.shown(self.arrow(self.disp(caret), true))
    }

    /// The caret one stop to the left of `caret`: exactly the reverse of
    /// [`right`](Self::right), and [`Step::Before`] where right gives [`Step::After`], and the
    /// other way round.
    pub fn left(&self, caret: Caret) -> Step {
        self.shown(self.arrow(self.disp(caret), false))
    }

    /// The downstream caret at the first logical offset of the visual line `caret` is on.
    /// In mixed-direction text this offset can sit inside the line's visual extent.
    pub fn line_start(&self, caret: Caret) -> Caret {
        self.model(self.end_of_line(self.disp(caret), false))
    }

    /// The last logical offset of the visual line `caret` is on, before any hard break. The
    /// caret is upstream at a soft wrap and downstream otherwise. In mixed-direction text
    /// this offset can sit inside the line's visual extent.
    pub fn line_end(&self, caret: Caret) -> Caret {
        self.model(self.end_of_line(self.disp(caret), true))
    }

    fn end_of_line(&self, caret: Caret, end: bool) -> Caret {
        if self.lines.is_empty() {
            return Caret::default();
        }
        let caret = Caret {
            offset: caret.offset.min(self.len),
            ..caret
        };
        let k = self.line_of_d(caret);
        let line = &self.lines[k];
        if !end {
            return Caret::at(line.range.start);
        }
        let wrapped = k + 1 < self.lines.len() && line.content_end == line.range.end;
        Caret {
            offset: line.content_end,
            affinity: if wrapped {
                Affinity::Upstream
            } else {
                Affinity::Downstream
            },
        }
    }

    /// The caret on line `line` whose x is nearest `x` (logical px from the block's left, the
    /// goal x of up and down). A line past the last is the last, and the block with no lines
    /// gives the start. A NaN `x` is 0. This is how the caller enters this block from a
    /// neighbour: `caret_on_line(0, goal_x)` from above, the last line from below.
    pub fn caret_on_line(&self, line: usize, x: f32) -> Caret {
        self.model(self.caret_on_line_d(line, x))
    }

    fn caret_on_line_d(&self, line: usize, x: f32) -> Caret {
        if self.lines.is_empty() {
            return Caret::default();
        }
        let k = line.min(self.lines.len() - 1);
        let x = if x.is_nan() { 0.0 } else { x.clamp(-1e9, 1e9) };
        let stops = self.stops_of(k);
        stops[nearest(&stops, x)].1
    }

    /// The caret one line above `caret`, at the stop nearest `goal_x`; [`Step::Before`] from the
    /// first line.
    pub fn line_up(&self, caret: Caret, goal_x: f32) -> Step {
        let caret = self.disp_for_caret(caret);
        let caret = Caret {
            offset: caret.offset.min(self.len),
            ..caret
        };
        match self.line_of_d(caret).checked_sub(1) {
            Some(k) if !self.lines.is_empty() => {
                Step::To(self.model(self.caret_on_line_d(k, goal_x)))
            }
            _ => Step::Before,
        }
    }

    /// The caret one line below `caret`, at the stop nearest `goal_x`; [`Step::After`] from the
    /// last line.
    pub fn line_down(&self, caret: Caret, goal_x: f32) -> Step {
        let caret = self.disp_for_caret(caret);
        let caret = Caret {
            offset: caret.offset.min(self.len),
            ..caret
        };
        let k = self.line_of_d(caret) + 1;
        if k < self.lines.len() {
            Step::To(self.model(self.caret_on_line_d(k, goal_x)))
        } else {
            Step::After
        }
    }

    /// `offset` clamped to the text and brought back to a character boundary.
    fn clamp(&self, offset: usize) -> usize {
        let mut at = offset.min(self.text.len());
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        at
    }

    /// The caret at `offset`, upstream where that is the end of a wrapped line and `ending` (a
    /// word's end belongs to the word), downstream otherwise.
    fn caret_for(&self, offset: usize, ending: bool) -> Caret {
        let wrap = self.lines.iter().enumerate().any(|(k, l)| {
            k + 1 < self.lines.len() && l.range.end == offset && l.content_end == offset
        });
        Caret {
            offset,
            affinity: if ending && wrap && offset > 0 {
                Affinity::Upstream
            } else {
                Affinity::Downstream
            },
        }
    }

    /// The start of the word before `offset`, by the rule of the text field and the text area
    /// (space, then a run of letters and digits or a run of anything else), logical and so the
    /// same whichever way the text reads. An inline box is a word of its own. [`Step::Before`]
    /// at the start of the text.
    pub fn word_before(&self, offset: usize) -> Step {
        let at = self.clamp(self.disp_off(offset));
        if at == 0 {
            return Step::Before;
        }
        let text = &*self.text;
        let spaces = text[..at].trim_end_matches(char::is_whitespace).len();
        let to = if text[..spaces].ends_with(OBJECT) {
            spaces - OBJECT.len_utf8()
        } else {
            let start = prev_word(text, at);
            // never into a box: the word begins after the last one it would run over
            text[start..spaces]
                .rfind(OBJECT)
                .map_or(start, |p| start + p + OBJECT.len_utf8())
        };
        self.shown(Step::To(self.caret_for(to, false)))
    }

    /// The end of the word after `offset`, by the same rule. [`Step::After`] at the end of the
    /// text.
    pub fn word_after(&self, offset: usize) -> Step {
        let at = self.clamp(self.disp_off(offset));
        if at >= self.text.len() {
            return Step::After;
        }
        let text = &*self.text;
        let from =
            at + (text.len() - at - text[at..].trim_start_matches(char::is_whitespace).len());
        let to = if text[from..].starts_with(OBJECT) {
            from + OBJECT.len_utf8()
        } else {
            let end = next_word(text, at);
            text[from..end].find(OBJECT).map_or(end, |p| from + p)
        };
        self.shown(Step::To(self.caret_for(to, true)))
    }

    /// The grapheme boundary before `offset`: what Backspace removes. 0 stays 0.
    pub fn grapheme_before(&self, offset: usize) -> usize {
        let at = self.clamp(self.disp_off(offset));
        self.model_off(self.grapheme_before_d(at))
    }

    fn grapheme_before_d(&self, at: usize) -> usize {
        if at == 0 {
            return 0;
        }
        let mut cur = GraphemeCursor::new(at, self.text.len(), true);
        match cur.prev_boundary(&self.text, 0) {
            Ok(Some(b)) => b,
            _ => self.clamp(at - 1),
        }
    }

    /// The grapheme boundary after `offset`: what Delete removes. The end of the text stays.
    pub fn grapheme_after(&self, offset: usize) -> usize {
        let at = self.clamp(self.disp_off(offset));
        self.model_off(self.grapheme_after_d(at))
    }

    fn grapheme_after_d(&self, at: usize) -> usize {
        if at >= self.text.len() {
            return self.text.len();
        }
        let mut cur = GraphemeCursor::new(at, self.text.len(), true);
        match cur.next_boundary(&self.text, 0) {
            Ok(Some(b)) => b,
            _ => self.text.len(),
        }
    }

    /// `offset` brought back to the grapheme boundary at or before it (and into the text), so an
    /// offset from outside never stands inside a character or a combined one.
    pub fn floor(&self, offset: usize) -> usize {
        let at = self.clamp(self.disp_off(offset));
        self.model_off(self.floor_d(at))
    }

    fn floor_d(&self, at: usize) -> usize {
        if at == 0 || at == self.text.len() {
            return at;
        }
        let mut cur = GraphemeCursor::new(at, self.text.len(), true);
        match cur.is_boundary(&self.text, 0) {
            Ok(true) => at,
            _ => match cur.prev_boundary(&self.text, 0) {
                Ok(Some(b)) => b,
                _ => at,
            },
        }
    }

    /// The word at `offset` for a double click: the run of characters of the same kind (letters
    /// and digits, space, anything else) around the character after it, or before it at the end
    /// of the text or of a line. An inline box is its own word. At a line break, or in an empty
    /// text, the empty range at `offset`.
    pub fn word_at(&self, offset: usize) -> Range<usize> {
        let at = self.clamp(self.disp_off(offset));
        let r = self.word_at_d(at);
        self.model_off(r.start)..self.model_off(r.end)
    }

    fn word_at_d(&self, at: usize) -> Range<usize> {
        let text = &*self.text;
        let kind = |c: char| (c == OBJECT, class(c));
        let Some(c) = text[at..]
            .chars()
            .next()
            .filter(|&c| c != '\n' && c != '\r')
            .or_else(|| {
                text[..at]
                    .chars()
                    .next_back()
                    .filter(|&c| c != '\n' && c != '\r')
            })
        else {
            return at..at;
        };
        let wanted = kind(c);
        // The character found is after `at` unless there is none (the end, or a break).
        let after = text[at..]
            .chars()
            .next()
            .is_some_and(|d| d != '\n' && d != '\r');
        let (mut start, mut end) = if after {
            (at, at + c.len_utf8())
        } else {
            (at - c.len_utf8(), at)
        };
        if wanted.0 {
            return start..end;
        }
        let same = |d: char| d != '\n' && d != '\r' && kind(d) == wanted;
        while let Some(d) = text[..start].chars().next_back().filter(|&d| same(d)) {
            start -= d.len_utf8();
        }
        while let Some(d) = text[end..].chars().next().filter(|&d| same(d)) {
            end += d.len_utf8();
        }
        start..end
    }
}

impl RichBlock {
    /// `step` with its caret in the document's offsets.
    fn shown(&self, step: Step) -> Step {
        match step {
            Step::To(c) => Step::To(self.model(c)),
            other => other,
        }
    }
}

/// The index of the stop nearest `x`; the left one of two equally near.
fn nearest(stops: &[(f32, Caret)], x: f32) -> usize {
    let mut best = 0;
    for (i, (sx, _)) in stops.iter().enumerate() {
        if (sx - x).abs() < (stops[best].0 - x).abs() {
            best = i;
        }
    }
    best
}
