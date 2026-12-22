//! One line of cells, and what joined its characters.
//!
//! A cell holds one `char` and stays small and copyable. The few characters that take more than
//! one (a letter with a combining mark, an emoji with a skin tone) keep the rest beside the
//! cells, by column, and every change of the cells goes through here so that the two agree.

use super::Cell;

/// One line of the grid or of the scrollback.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Line {
    pub(super) cells: Vec<Cell>,
    pub(super) wrapped: bool,
    /// What joined a character after it was written, by the column of its (first) cell: sorted,
    /// no column twice, none of a spacer, no text empty. Most lines have none.
    marks: Vec<(usize, String)>,
}

/// The most bytes that join one character. A family of four with skin tones takes 37.
const MAX_MARKS: usize = 64;

impl Line {
    pub(super) fn blank(cols: usize, fill: Cell) -> Line {
        Line {
            cells: vec![fill; cols],
            wrapped: false,
            marks: Vec::new(),
        }
    }

    /// The cells the line holds. A line of the grid holds one per column; a line of the
    /// scrollback has lost its trailing blank cells, and kept the width of the screen it was
    /// written on. [`cell`](Self::cell) reads either without caring.
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }

    pub fn len(&self) -> usize {
        self.cells.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    /// The cell in column `col`; a blank one past the end of what the line holds.
    pub fn cell(&self, col: usize) -> Cell {
        self.cells.get(col).copied().unwrap_or(Cell::BLANK)
    }

    /// Whether the line ended because the text reached the right edge and went on in the next
    /// line, not because the program ended it: the two are one line of text to whoever copies
    /// them.
    pub fn wrapped(&self) -> bool {
        self.wrapped
    }

    /// What joined the character of column `col` after it was written, in order: combining
    /// marks, a variation selector, a skin tone, the emoji after a zero-width joiner. The cell's
    /// [`ch`](Cell::ch) followed by this is what is drawn there and copied. Empty for most
    /// characters, for the second cell of a wide one and past the end of the line.
    pub fn marks(&self, col: usize) -> &str {
        match self.marks.binary_search_by_key(&col, |m| m.0) {
            Ok(i) => &self.marks[i].1,
            Err(_) => "",
        }
    }

    /// The line's characters with what joined them, without the trailing spaces.
    pub fn text(&self) -> String {
        let mut s = String::with_capacity(self.cells.len());
        self.push_text(0, self.cells.len(), &mut s);
        s.truncate(s.trim_end_matches(' ').len());
        s
    }

    /// Appends the characters whose first cell is in the columns `a..b`, with what joined them.
    pub(crate) fn push_text(&self, a: usize, b: usize, out: &mut String) {
        let b = b.min(self.cells.len());
        for col in a..b {
            let cell = &self.cells[col];
            if !cell.is_spacer() {
                out.push(cell.ch);
                if !self.marks.is_empty() {
                    out.push_str(self.marks(col));
                }
            }
        }
    }

    /// Joins `c` to the character of column `col`, which is not a spacer. Past the most a
    /// character keeps, it is dropped.
    pub(super) fn add_mark(&mut self, col: usize, c: char) {
        match self.marks.binary_search_by_key(&col, |m| m.0) {
            Ok(i) => {
                let text = &mut self.marks[i].1;
                if text.len() + c.len_utf8() <= MAX_MARKS {
                    text.push(c);
                }
            }
            Err(i) => self.marks.insert(i, (col, c.into())),
        }
    }

    /// Forgets what joined the characters of the columns `a..b`, which are written over.
    pub(super) fn drop_marks(&mut self, a: usize, b: usize) {
        if !self.marks.is_empty() {
            self.marks.retain(|m| !(a..b).contains(&m.0));
        }
    }

    /// Opens `n` cells of `blank` at `col`; the rest moves right and what passes the edge is
    /// lost.
    pub(super) fn insert(&mut self, col: usize, n: usize, blank: Cell) {
        let cols = self.cells.len();
        self.clean_edges(col, col, blank);
        self.cells[col..].rotate_right(n);
        self.cells[col..col + n].fill(blank);
        self.drop_marks(cols - n, cols);
        for m in self.marks.iter_mut().filter(|m| m.0 >= col) {
            m.0 += n;
        }
        // A wide character whose second cell was pushed off the edge goes with it.
        if self.cells[cols - 1].width == 2 {
            self.cells[cols - 1] = blank;
            self.drop_marks(cols - 1, cols);
        }
    }

    /// Takes the `n` cells at `col` out; the rest moves left and cells of `blank` come in at the
    /// edge.
    pub(super) fn delete(&mut self, col: usize, n: usize, blank: Cell) {
        let cols = self.cells.len();
        self.clean_edges(col, col + n, blank);
        self.cells[col..].rotate_left(n);
        self.cells[cols - n..].fill(blank);
        self.drop_marks(col, col + n);
        for m in self.marks.iter_mut().filter(|m| m.0 > col) {
            m.0 -= n;
        }
    }

    /// Makes the line ready to be kept in the scrollback. Trailing blanks are not worth keeping,
    /// except in a line that goes on in the next: there they are spaces of the text.
    pub(super) fn trim(&mut self) {
        let marked = self.marks.last().map_or(0, |m| m.0 + 1);
        while !self.wrapped && self.cells.len() > marked && self.cells.last() == Some(&Cell::BLANK)
        {
            self.cells.pop();
        }
        self.cells.shrink_to_fit();
        self.marks.shrink_to_fit();
    }

    /// Before the cells `a..b` are overwritten: a wide character that lies half inside them
    /// loses its other half too, so no half is left standing.
    pub(super) fn clean_edges(&mut self, a: usize, b: usize, blank: Cell) {
        if a > 0 && a < self.cells.len() && self.cells[a].is_spacer() {
            self.cells[a - 1] = blank;
            self.drop_marks(a - 1, a);
        }
        if b < self.cells.len() && self.cells[b].is_spacer() {
            self.cells[b] = blank;
        }
    }

    pub(super) fn erase(&mut self, a: usize, b: usize, blank: Cell) {
        let b = b.min(self.cells.len());
        if a >= b {
            return;
        }
        self.clean_edges(a, b, blank);
        self.cells[a..b].fill(blank);
        self.drop_marks(a, b);
        if b == self.cells.len() {
            self.wrapped = false;
        }
    }

    pub(super) fn resize(&mut self, cols: usize) {
        self.cells.resize(cols, Cell::BLANK);
        self.drop_marks(cols, usize::MAX);
        // A wide character cut in two by the new edge goes altogether.
        if let Some(last) = self.cells.last_mut()
            && last.width == 2
        {
            *last = Cell::BLANK;
            self.drop_marks(cols - 1, cols);
        }
    }
}
