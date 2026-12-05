//! Source byte ranges for windowed selectable text. The index is independent of fonts and
//! geometry. It does not measure, reshape, or replace the source.

use super::{WHOLE_TEXT_LIMIT, content_end, is_break, kind};
use icu_properties::{CodePointMapData, props::BidiClass};
use parley::BaseDirection;
use std::ops::Range;
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

pub(super) const CAP: usize = 4096;
const PREFER: usize = 256;

#[derive(Clone, Debug)]
pub(super) struct Window {
    pub range: Range<usize>,
    pub paragraph: usize,
    /// A real terminator that could not fit beside even the last complete grapheme. It
    /// belongs to that grapheme's visual row, with only a final empty row of its own.
    pub terminator_only: bool,
}

#[derive(Debug)]
pub(super) struct Paragraph {
    pub content: Range<usize>,
    pub windows: Range<usize>,
    pub direction: BaseDirection,
}

/// Follows Parley's first-strong rule using the same Unicode data. A directional isolate
/// carries its own direction, so characters within it do not decide the paragraph's direction.
#[derive(Default)]
struct FirstStrong {
    direction: Option<BaseDirection>,
    isolates: usize,
}

impl FirstStrong {
    fn observe(&mut self, grapheme: &str) {
        if self.direction.is_some() {
            return;
        }
        let bidi = CodePointMapData::<BidiClass>::new();
        for ch in grapheme.chars() {
            match bidi.get(ch) {
                BidiClass::LeftToRightIsolate
                | BidiClass::RightToLeftIsolate
                | BidiClass::FirstStrongIsolate => self.isolates += 1,
                BidiClass::PopDirectionalIsolate => self.isolates = self.isolates.saturating_sub(1),
                BidiClass::LeftToRight if self.isolates == 0 => {
                    self.direction = Some(BaseDirection::Ltr);
                    break;
                }
                BidiClass::RightToLeft | BidiClass::ArabicLetter if self.isolates == 0 => {
                    self.direction = Some(BaseDirection::Rtl);
                    break;
                }
                _ => {}
            }
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Index {
    pub windows: Vec<Window>,
    pub paragraphs: Vec<Paragraph>,
    pub oversized: Vec<Range<usize>>,
    pub split: bool,
}

impl Index {
    pub fn new(text: &str) -> Self {
        #[cfg(test)]
        let mut visits = 0;
        let mut index = Self::default();
        let mut paragraph_start = 0;
        let mut first_window = 0;
        let mut first_exception = 0;
        let mut start = 0;
        let mut preferred = 0;
        let mut previous = 0;
        let mut first_strong = FirstStrong::default();
        for (at, grapheme) in text.grapheme_indices(true) {
            let end = at + grapheme.len();
            #[cfg(test)]
            {
                visits += grapheme.len();
            }
            let breaks = grapheme.chars().next().is_some_and(is_break);
            first_strong.observe(grapheme);
            if grapheme.len() > CAP {
                if start < at {
                    index.push(start..at);
                }
                index.oversized.push(at..end);
                start = at;
                while start < end {
                    let mut cut = start.saturating_add(CAP).min(end);
                    while !text.is_char_boundary(cut) {
                        cut -= 1;
                    }
                    index.push(start..cut);
                    start = cut;
                }
                previous = start;
                preferred = start;
            } else if breaks && start == at && paragraph_start < at {
                // A terminator immediately after a fragmented grapheme belongs with its last
                // scalar. Leave room for the entire terminator, including both bytes of CRLF.
                let last = &mut index
                    .windows
                    .last_mut()
                    .expect("fragment before break")
                    .range;
                if end - last.start <= CAP {
                    last.end = end;
                    start = end;
                } else {
                    let scalar = text[last.clone()].char_indices().next_back().unwrap().0;
                    start = last.start + scalar;
                    last.end = start;
                }
            } else {
                if end - start > CAP {
                    let mut cut = if preferred > start && start + CAP - preferred <= PREFER {
                        preferred
                    } else {
                        at
                    };
                    if breaks && cut == at && previous > start {
                        // Keep the break on a row with source text when the cap falls just
                        // before it. A break-only slice would give the seam an extra row.
                        cut = previous;
                    }
                    index.push(start..cut);
                    start = cut;
                    preferred = cut;
                    if end - start > CAP {
                        // A single large grapheme may still not fit after the preferred cut.
                        index.push(start..at);
                        start = at;
                    }
                }
                if grapheme
                    .as_bytes()
                    .last()
                    .is_some_and(|b| b.is_ascii_whitespace() || matches!(b, b',' | b']' | b'}'))
                {
                    preferred = end;
                }
                previous = at;
            }
            if breaks || end == text.len() {
                let content = paragraph_start..if breaks { at } else { end };
                let mut direction = BaseDirection::Auto;
                if content.len() <= WHOLE_TEXT_LIMIT {
                    index.windows.truncate(first_window);
                    index.oversized.truncate(first_exception);
                    index.push(paragraph_start..end);
                } else {
                    direction = first_strong.direction.unwrap_or(BaseDirection::Ltr);
                    index.split = true;
                    if start < end {
                        index.push(start..end);
                        if breaks && start == at {
                            index.windows.last_mut().unwrap().terminator_only = true;
                        }
                    }
                }
                index.paragraphs.push(Paragraph {
                    content,
                    windows: first_window..index.windows.len(),
                    direction,
                });
                first_strong = FirstStrong::default();
                paragraph_start = end;
                first_window = index.windows.len();
                first_exception = index.oversized.len();
                start = end;
                preferred = end;
                previous = end;
            }
        }
        #[cfg(test)]
        super::window_tests::record(|work| {
            work.indexed += 1;
            work.visits += visits;
        });
        index
    }

    fn push(&mut self, range: Range<usize>) {
        self.windows.push(Window {
            range,
            paragraph: self.paragraphs.len(),
            terminator_only: false,
        });
    }

    pub fn window_at(&self, byte: usize) -> usize {
        let i = self
            .windows
            .partition_point(|w| w.range.start <= byte)
            .saturating_sub(1);
        i - usize::from(self.windows[i].terminator_only && byte < self.windows[i].range.end)
    }

    pub fn logical_line(&self, text: &str, at: usize) -> Range<usize> {
        let window = &self.windows[self.window_at(at)];
        if at == text.len() && content_end(text, window.range.clone()) < at {
            return at..at;
        }
        self.paragraphs[window.paragraph].content.clone()
    }

    /// Finds an exceptional grapheme including either endpoint.
    pub fn exception_at(&self, byte: usize) -> Option<&Range<usize>> {
        let i = self.oversized.partition_point(|range| range.end < byte);
        self.oversized.get(i).filter(|range| range.start <= byte)
    }

    /// Finds an exceptional grapheme whose interior contains the offset.
    pub fn interior(&self, byte: usize) -> Option<&Range<usize>> {
        self.exception_at(byte)
            .filter(|range| range.start < byte && byte < range.end)
    }

    pub fn snap(&self, byte: usize, forward: bool) -> usize {
        self.interior(byte)
            .map_or(byte, |range| if forward { range.end } else { range.start })
    }

    pub fn nearest_edge(&self, byte: usize) -> usize {
        self.interior(byte).map_or(byte, |range| {
            if byte - range.start <= range.end - byte {
                range.start
            } else {
                range.end
            }
        })
    }

    pub fn step(&self, byte: usize, forward: bool) -> Option<usize> {
        if forward {
            let i = self.oversized.partition_point(|range| range.end <= byte);
            let range = self.oversized.get(i)?;
            (range.start <= byte).then_some(range.end)
        } else {
            let range = self.exception_at(byte)?;
            (byte > range.start).then_some(range.start)
        }
    }

    /// The adjacent source graphemes whose first char has the class of the hit. Starting
    /// the scan at the hit lets an ordinary word on a giant line cost only its own length.
    pub fn word_at(&self, text: &str, at: usize) -> Range<usize> {
        let at = self.snap(at, false);
        let mut cursor = GraphemeCursor::new(at, text.len(), true);
        let from = if cursor.is_boundary(text, 0).unwrap_or(true) {
            at
        } else {
            cursor.prev_boundary(text, 0).ok().flatten().unwrap_or(at)
        };
        let Some(class) = text[from..].chars().next().and_then(kind) else {
            return from..from;
        };
        let same = |g: &str| g.chars().next().and_then(kind) == Some(class);
        let before: usize = text[..from]
            .graphemes(true)
            .rev()
            .take_while(|g| same(g))
            .map(str::len)
            .sum();
        let after: usize = text[from..]
            .graphemes(true)
            .take_while(|g| same(g))
            .map(str::len)
            .sum();
        from - before..from + after
    }
}
