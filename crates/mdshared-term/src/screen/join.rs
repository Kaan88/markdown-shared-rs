//! Characters that join the one before them: combining marks, variation selectors, skin tones and
//! emoji behind a zero-width joiner. Which ones do is [`crate::width`]'s to say; this finds the
//! character they join and keeps the grid right when it grows to two cells.

use super::{Cell, Screen};
use crate::width::{ZWJ, is_kept, joined};

impl Screen {
    /// The column of the character just before the cursor, on the cursor's row: the one written
    /// last, when the cursor has not moved. `None` at the start of a row.
    pub(super) fn before_cursor(&self) -> Option<usize> {
        // In the last column the cursor stays on the character it wrote.
        let on_it = self.pending || self.stuck == Some((self.row, self.col));
        let col = if on_it {
            self.col
        } else {
            self.col.checked_sub(1)?
        };
        let spacer = self.grid[self.row].cell(col).is_spacer();
        Some(col - usize::from(spacer && col > 0))
    }

    /// Joins `c` to the character before the cursor if it belongs there. `alone` says that it takes
    /// no cell by itself. `true` when nothing is left to print: it joined, or it takes no room and
    /// has nothing to join.
    pub(super) fn join(&mut self, c: char, alone: bool) -> bool {
        let Some(col) = self.before_cursor() else {
            return alone;
        };
        let line = &self.grid[self.row];
        let (cell, marks) = (line.cell(col), line.marks(col));
        let mut cluster = String::with_capacity(4 + marks.len());
        cluster.push(cell.ch);
        cluster.push_str(marks);
        let Some(width) = joined(&cluster, cell.width, c) else {
            return false;
        };
        if alone && !is_kept(&cluster, c) {
            return true;
        }
        self.joiner = c == ZWJ;
        self.grid[self.row].add_mark(col, c);
        self.dirty[self.row] = true;
        if width == 2 && cell.width == 1 {
            self.widen(col);
        }
        true
    }

    /// The character of one cell at `col` takes the next cell too, if the cursor is right behind
    /// it; in the last column, or once the cursor has gone elsewhere, it stays as it is.
    fn widen(&mut self, col: usize) {
        if self.pending || self.col != col + 1 {
            return;
        }
        if self.modes.insert {
            self.insert_blanks(1);
        }
        let blank = self.blank();
        let line = &mut self.grid[self.row];
        line.clean_edges(col + 1, col + 2, blank);
        line.drop_marks(col + 1, col + 2);
        line.cells[col].width = 2;
        line.cells[col + 1] = Cell {
            ch: ' ',
            width: 0,
            ..line.cells[col]
        };
        self.advance(col + 2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::width::str_width;
    use crate::{Point, Selection, SelectionKind};

    fn fed(cols: usize, rows: usize, text: &str) -> Screen {
        let mut s = Screen::new(cols, rows, 20);
        s.feed(text.as_bytes());
        s
    }

    fn at(s: &Screen) -> (usize, usize) {
        (s.cursor().row, s.cursor().col)
    }

    /// Marks stand on characters inside the line only, and no half of a wide one is left.
    fn check(s: &Screen) {
        for n in s.first_line()..s.end_line() {
            let line = s.line_at(n).unwrap();
            for col in 0..line.len() + 3 {
                let (cell, marks) = (line.cell(col), line.marks(col));
                assert!(marks.is_empty() || (!cell.is_spacer() && col < line.len()));
                assert!(marks.len() <= 64);
                assert_eq!(cell.width == 2, line.cell(col + 1).is_spacer(), "{col}");
            }
        }
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)] // one range of rows is what is expected
    fn a_mark_stays_with_the_character_before_it_and_takes_no_cell() {
        let s = fed(10, 1, "e\u{301}x\u{323}\u{302}漢\u{e0100}z");
        assert_eq!(s.row_text(0), "e\u{301}x\u{323}\u{302}漢\u{e0100}z");
        let line = s.line(0).unwrap();
        assert_eq!((s.cell(0, 0).ch, line.marks(0)), ('e', "\u{301}"));
        assert_eq!(line.marks(1), "\u{323}\u{302}");
        assert_eq!(
            (line.marks(2), line.marks(3), line.marks(4)),
            ("\u{e0100}", "", "")
        );
        assert_eq!((line.marks(9), line.marks(usize::MAX)), ("", ""));
        assert_eq!(at(&s), (0, 5));
        check(&s);
        // With nothing before it on the row, a mark is dropped.
        let s = fed(10, 2, "\u{301}a\r\n\u{301}b");
        assert_eq!((s.row_text(0), s.row_text(1)), ("a".into(), "b".into()));
        // One cut off by the end of a feed still finds its character.
        let mut s = fed(10, 1, "e");
        assert_eq!(s.take_dirty(), [0..1]);
        s.feed("\u{301}".as_bytes());
        assert_eq!(s.row_text(0), "e\u{301}");
        assert_eq!(s.take_dirty(), [0..1]);
    }

    #[test]
    fn a_mark_after_the_last_column_joins_there_and_does_not_wrap() {
        let mut s = fed(3, 2, "abe\u{301}");
        assert_eq!((s.row_text(0).as_str(), at(&s)), ("abe\u{301}", (0, 2)));
        s.feed(b"c");
        assert_eq!((s.row_text(1).as_str(), at(&s)), ("c", (1, 1)));
        // A wide character at the edge, and the same without autowrap.
        assert_eq!(fed(3, 2, "a漢\u{e0100}").row_text(0), "a漢\u{e0100}");
        let s = fed(3, 2, "\x1b[?7labe\u{301}");
        assert_eq!((s.row_text(0).as_str(), at(&s)), ("abe\u{301}", (0, 2)));
        // A cursor put on the last column stands behind the one before, also when the one on
        // it was written last.
        let s = fed(3, 2, "ab\x1b[1;3H\u{301}");
        assert_eq!(s.row_text(0), "ab\u{301}");
        for wrap in ["\x1b[?7h", "\x1b[?7l"] {
            for back in ["\r\x1b[1;4H", "\x1b[1;4H", "\x1b[A", "\x08\x1b[C"] {
                let s = fed(4, 1, &format!("{wrap}wxyz{back}\u{301}"));
                assert_eq!(s.row_text(0), "wxy\u{301}z", "{wrap:?} {back:?}");
            }
        }
        // Switching autowrap does not move it.
        for modes in ["\x1b[?7l", "\x1b[?7l\x1b[?7h"] {
            assert_eq!(
                fed(4, 1, &format!("wxyz{modes}\u{301}")).row_text(0),
                "wxyz\u{301}"
            );
        }
    }

    #[test]
    fn a_mark_finds_its_character_after_a_resize() {
        for (from, to, text) in [
            (3, 6, "abc"),
            (6, 3, "abc"),
            (3, 6, "a漢"),
            (6, 3, "a漢"),
            (6, 5, "abc"),
        ] {
            let mut s = fed(from, 1, text);
            s.resize(to, 1);
            s.feed("\u{301}".as_bytes());
            assert_eq!(s.row_text(0), format!("{text}\u{301}"), "{from} to {to}");
            check(&s);
        }
        // Once the cursor has moved, it stands where it stands.
        let mut s = fed(3, 1, "abc");
        s.resize(6, 1);
        s.feed("\x1b[1;3H\u{301}".as_bytes());
        assert_eq!(s.row_text(0), "ab\u{301}c");
    }

    #[test]
    fn an_emoji_sequence_is_one_character_of_two_cells() {
        for text in [
            "\u{1f44d}\u{1f3fd}",
            "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
            "\u{2764}\u{fe0f}",
            "\u{2764}\u{fe0f}\u{200d}\u{1f525}",
            "1\u{fe0f}\u{20e3}",
            "\u{1f3f4}\u{e0067}\u{e0062}\u{e007f}",
            "\u{1f937}\u{200d}\u{2642}\u{fe0f}",
            "\u{1f937}\u{200d}\u{2642}",
            "\u{1f3f3}\u{fe0f}\u{200d}\u{26a7}\u{fe0f}",
            "\u{1f3f3}\u{200d}\u{26a7}",
        ] {
            let s = fed(8, 1, &format!("{text}|"));
            assert_eq!(s.row_text(0), format!("{text}|"));
            assert_eq!((s.cell(0, 0).width, at(&s)), (2, (0, 3)), "{text:?}");
            check(&s);
        }
        // Letters with a joiner between them (Sinhala `sri`, Hindi `kssa`) take a cell each, also
        // when the second one goes to the next line.
        for (first, second) in [
            ("\u{dc1}\u{dca}\u{200d}", "\u{dbb}"),
            ("\u{915}\u{94d}\u{200d}", "\u{937}"),
        ] {
            let s = fed(8, 1, &format!("{first}{second}|"));
            assert_eq!(
                (s.row_text(0), at(&s)),
                (format!("{first}{second}|"), (0, 3))
            );
            let s = fed(3, 2, &format!("ab{first}{second}"));
            assert_eq!(s.row_text(0), format!("ab{first}"));
            assert_eq!((s.row_text(1).as_str(), at(&s)), (second, (1, 1)));
            check(&s);
        }
        // A skin tone on what is no emoji, and an emoji after a letter and a joiner, are
        // characters of their own.
        assert_eq!(at(&fed(8, 1, "a\u{1f3fd}")), (0, 3));
        assert_eq!(at(&fed(8, 1, "a\u{200d}\u{1f467}")), (0, 3));
    }

    #[test]
    fn a_character_that_grows_takes_the_next_cell_and_leaves_no_half() {
        // Over plain text, over a wide character's first cell, and in insert mode.
        for (seq, want) in [
            ("abcd\r\u{2764}\u{fe0f}", "\u{2764}\u{fe0f}cd"),
            ("a漢d\r\u{2764}\u{fe0f}", "\u{2764}\u{fe0f} d"),
            ("abcd\r\x1b[4h\u{2764}\u{fe0f}", "\u{2764}\u{fe0f}abcd"),
            ("ae\u{301}\r\u{2764}\u{fe0f}", "\u{2764}\u{fe0f}"),
        ] {
            let s = fed(8, 1, seq);
            assert_eq!((s.row_text(0).as_str(), at(&s)), (want, (0, 2)), "{seq:?}");
            check(&s);
        }
        // Up to the edge the cursor waits there; in the last column there is no room to grow.
        let mut s = fed(3, 2, "a\u{2764}\u{fe0f}");
        assert_eq!((s.cell(0, 1).width, at(&s)), (2, (0, 2)));
        s.feed(b"b");
        assert_eq!((s.row_text(1).as_str(), at(&s)), ("b", (1, 1)));
        let s = fed(3, 2, "ab\u{2764}\u{fe0f}");
        assert_eq!((s.cell(0, 2).width, at(&s)), (1, (0, 2)));
        check(&s);
    }

    #[test]
    fn marks_go_with_their_character_when_it_is_moved_and_away_when_it_is_overwritten() {
        let e = "e\u{301}";
        for (seq, want) in [
            (format!("ab{e}d\rx"), format!("xb{e}d")),
            (format!("ab{e}d\x1b[1;3Hx"), "abxd".into()),
            (format!("ab{e}d\x1b[1;3H\x1b[X"), "ab d".into()),
            (format!("ab{e}d\x1b[1;1H\x1b[2@"), format!("  ab{e}d")),
            (format!("ab{e}d\x1b[1;1H\x1b[6@"), "      ab".into()),
            (format!("ab{e}d\x1b[1;1H\x1b[P"), format!("b{e}d")),
            (format!("ab{e}d\x1b[1;3H\x1b[P"), "abd".into()),
            (format!("ab{e}d\x1b[1;1H\x1b[2K"), String::new()),
            ("漢\u{e0100}b\x1b[1;2Hx".into(), " xb".into()),
        ] {
            let s = fed(8, 1, &seq);
            assert_eq!(s.row_text(0), want, "{seq:?}");
            check(&s);
        }
        // Into the scrollback, over a blank too, and through a narrower screen.
        let mut s = fed(6, 1, &format!("{e}a \u{301}\r\nb\r\nc"));
        assert_eq!(
            s.scrollback_line(0).unwrap().text(),
            format!("{e}a \u{301}")
        );
        s = fed(6, 1, &format!("abcd{e}"));
        s.resize(4, 1);
        s.resize(6, 1);
        assert_eq!(s.row_text(0), "abcd");
        check(&s);
    }

    #[test]
    fn a_selection_copies_the_marks_and_drops_when_they_change() {
        let mut s = fed(10, 2, "ae\u{301}b \u{1f44d}\u{1f3fd}");
        let line = s.screen_start();
        let sel = Selection::start(&s, Point::new(line, 1), SelectionKind::Stream, 2);
        assert_eq!(sel.text(&s), "ae\u{301}b");
        let thumb = Selection::start(&s, Point::new(line, 5), SelectionKind::Stream, 2);
        assert_eq!(thumb.text(&s), "\u{1f44d}\u{1f3fd}");
        s.feed(b"\x1b[1;3H\xcc\xa3");
        assert_eq!(s.row_text(0), "ae\u{301}\u{323}b \u{1f44d}\u{1f3fd}");
        assert!(!sel.is_intact(&s) && thumb.is_intact(&s));
    }

    #[test]
    fn what_hides_in_text_is_dropped_and_a_character_keeps_a_bounded_number_of_marks() {
        let s = fed(
            10,
            1,
            "a\u{202e}b\u{200b}c\u{e0041}\u{e0042}d\u{fe0f}\u{fe01}\u{fe02}",
        );
        assert_eq!(s.row_text(0), "abcd\u{fe0f}");
        let s = fed(10, 1, &format!("a{}b", "\u{301}".repeat(10_000)));
        assert_eq!(s.line(0).unwrap().marks(0).len(), 64);
        assert_eq!(at(&s), (0, 2));
        // The screen and `str_width` start the next character at the same place.
        for unit in [
            "\u{200d}\u{1f469}",
            "\u{301}\u{200d}\u{1f467}",
            "\u{1f469}\u{200d}",
        ] {
            let text = format!("\u{1f469}{}", unit.repeat(50));
            assert_eq!(at(&fed(300, 1, &text)), (0, str_width(&text)), "{unit:?}");
        }
    }

    /// The screen joins one character at a time; `str_width` counts the whole string. On rows
    /// wide enough, any mixture must end in the same column and give its text back.
    #[test]
    fn any_mixture_takes_the_cells_str_width_says_and_reads_back() {
        let pieces = [
            "a",
            " ",
            "漢",
            "é",
            "e\u{301}",
            "\u{1f44d}\u{1f3fd}",
            "\u{1f3fd}",
            "\u{2764}\u{fe0f}",
            "\u{2764}",
            "\u{200d}",
            "\u{1f468}\u{200d}\u{1f469}",
            "\u{1f1f9}\u{1f1f7}",
            "\u{1100}\u{1161}",
            "\u{995}\u{9bf}",
            "\u{644}\u{627}",
            "7\u{fe0f}\u{20e3}",
            "\u{2642}",
            "\u{fe0f}",
            "\u{1f937}\u{200d}\u{2642}\u{fe0f}",
            "\u{200e}",
            "\u{1f469}\u{200d}\u{1f469}\u{200d}\u{1f467}\u{200d}\u{1f466}\u{200d}",
        ];
        let mut seed = 0x2545_f491u32;
        for round in 0..4000 {
            let mut text = String::from("x");
            for _ in 0..1 + round % 12 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                text.push_str(pieces[(seed >> 16) as usize % pieces.len()]);
            }
            let s = fed(200, 1, &text);
            assert_eq!(at(&s), (0, str_width(&text)), "{}", text.escape_unicode());
            // The text comes back but for what is dropped: a selector after a selector, direction
            // marks, and what is past the most a character keeps.
            let rest = |s: &str| {
                s.replace(['\u{fe0f}', '\u{200e}'], "")
                    .trim_end()
                    .to_string()
            };
            if text.split([' ', 'a', '漢']).all(|run| run.len() < 64) {
                assert_eq!(rest(&s.row_text(0)), rest(&text));
            }
            check(&s);
        }
    }
}
