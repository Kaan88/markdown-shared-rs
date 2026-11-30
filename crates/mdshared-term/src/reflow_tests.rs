//! The tests of reflow on resize: the screen's size changes and the lines are compared as text.
//!
//! The helpers are the ones `screen_tests` uses, so that a line here means what it means there.

use crate::screen::*;
use crate::screen_tests::{at, check, fed, grid};

/// One line's content as text: the cells the line holds text in, with the spacers of wide
/// characters left out.
fn content(line: &Line) -> String {
    text_of(&line.cells()[..line.text_len()])
}

/// Every line the screen keeps, the scrollback first, with each run of soft-wrapped lines joined
/// again: the lines of text the screen holds, and the empty ones after them dropped.
fn logical(s: &Screen) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut joined = false;
    for n in s.first_line()..s.end_line() {
        let line = s.line_at(n).expect("every kept line is there");
        if joined {
            out.last_mut()
                .expect("a line to join")
                .push_str(&content(line));
        } else {
            out.push(content(line));
        }
        joined = line.wrapped();
    }
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    // A line of text ends where its last character is: the blank cells after it on the screen
    // are not something a resize can keep or lose.
    for line in &mut out {
        let kept = line.trim_end_matches(' ').len();
        line.truncate(kept);
    }
    out
}

/// Every line a screen keeps, as text: what the two sides of a comparison must agree on.
fn kept(s: &Screen) -> Vec<String> {
    (s.first_line()..s.end_line())
        .map(|n| s.line_at(n).expect("every kept line is there").text())
        .collect()
}

/// The characters of these cells, with the spacers of wide characters left out.
fn text_of(cells: &[Cell]) -> String {
    cells
        .iter()
        .filter(|cell| !cell.is_spacer())
        .map(|cell| cell.ch)
        .collect()
}

/// Asserts that two screens hold the same thing: the same lines with the same wrapped flags,
/// the same history, the same cursor and the same modes.
fn assert_same(a: &Screen, b: &Screen) {
    assert_eq!((a.cols(), a.rows()), (b.cols(), b.rows()), "size");
    assert_eq!(grid(a), grid(b), "the grid");
    for r in 0..a.rows() {
        let (one, two) = (a.line(r).unwrap(), b.line(r).unwrap());
        assert_eq!(one.wrapped(), two.wrapped(), "row {r} wrapped");
    }
    assert_eq!(kept(a), kept(b), "the kept lines");
    assert_eq!(a.scrollback_len(), b.scrollback_len(), "the scrollback");
    assert_eq!(a.first_line(), b.first_line(), "the first line");
    assert_eq!(a.cursor(), b.cursor(), "the cursor");
    assert_eq!(a.modes(), b.modes(), "the modes");
}

#[test]
fn narrowing_and_widening_again_gives_back_the_same_lines() {
    let mut s = fed(20, 4, "a long line that goes past the edge\r\nshort");
    let before = grid(&s);
    let at_before = at(&s);
    assert_eq!(before, "a long line that goe\ns past the edge\nshort\n");

    // The line is wrapped again rather than cut, and what did not fit the screen is history.
    s.resize_reflow(7, 4);
    assert_eq!(grid(&s), "at goes\n past t\nhe edge\nshort");
    assert_eq!(s.scrollback_len(), 2);
    assert_eq!(at(&s), (3, 5));
    check(&s);

    // Wider again: the two rows join back into the one line they were, and the rows the
    // history held come back onto the screen.
    s.resize_reflow(20, 4);
    assert_eq!(grid(&s), before);
    assert_eq!(s.scrollback_len(), 0);
    assert_eq!(at(&s), at_before);
    check(&s);
}

#[test]
fn a_character_inserted_at_the_start_of_a_wrapped_row_survives_a_reflow() {
    // The row that goes on in the next one has an empty cell at its end, for the wide character
    // that did not fit; inserting a cell at its start moves that empty cell off the row, and the
    // row's text grows by one. A reflow that went on believing the row had an empty cell at its
    // end dropped the "c" of "abc漢".
    let mut s = fed(4, 3, "abc漢");
    assert_eq!(grid(&s), "abc\n漢\n");
    s.feed(b"\x1b[1;1H\x1b[@");
    assert_eq!(s.row_text(0), " abc");
    s.resize_reflow(10, 3);
    assert_eq!(s.row_text(0), " abc漢");
    assert_eq!(logical(&s), [" abc漢"]);
    check(&s);
}

#[test]
fn inserting_at_the_start_of_a_row_does_not_split_a_wide_character() {
    // The same insert with a wide character in the row: it moves one cell right, whole, and the
    // reflow joins the line with both its cells intact.
    let mut s = fed(4, 3, "a漢字");
    assert_eq!(grid(&s), "a漢\n字\n");
    s.feed(b"\x1b[1;1H\x1b[@");
    assert_eq!((s.cell(0, 2).ch, s.cell(0, 3).is_spacer()), ('漢', true));
    s.resize_reflow(10, 3);
    assert_eq!(s.row_text(0), " a漢字");
    assert_eq!(
        (s.cell(0, 2).ch, s.cell(0, 3).is_spacer()),
        ('漢', true),
        "the character is still two cells wide"
    );
    assert_eq!(logical(&s), [" a漢字"]);
    check(&s);
}

#[test]
fn a_narrowing_behind_the_alternate_screen_keeps_the_whole_line() {
    // The main screen is cut to three columns while the alternate one is shown; the cells it
    // loses are the empty end of a row, not text, so widening again brings the line back whole.
    let mut s = fed(4, 3, "abc漢");
    s.feed(b"\x1b[?1049h");
    s.resize_reflow(3, 3);
    s.feed(b"\x1b[?1049l");
    s.resize_reflow(10, 3);
    assert_eq!(s.row_text(0), "abc漢");
    assert_eq!(logical(&s), ["abc漢"]);
    check(&s);
}

#[test]
fn a_widening_behind_the_alternate_screen_does_not_grow_spaces() {
    // The other way: a row cut to four columns, padded to eight behind the alternate screen, and
    // joined again at ten. The padding is not text, so no space appears in the line.
    let mut s = fed(4, 3, "abcdefgh");
    s.feed(b"\x1b[?1049h");
    s.resize_reflow(8, 3);
    s.feed(b"\x1b[?1049l");
    s.resize_reflow(10, 3);
    assert_eq!(s.row_text(0), "abcdefgh");
    assert_eq!(logical(&s), ["abcdefgh"]);
    check(&s);
}

#[test]
fn the_cursor_stays_on_the_same_character_of_the_same_line() {
    let mut s = Screen::new(20, 6, 100);
    s.feed(b"abcdefghijklmnopqrst\r\nxyz");
    // Put the cursor on the 'k' of the line that fills the row exactly; the line below it is
    // another line of text, since a hard break ends this one.
    s.feed(b"\x1b[1;11H");
    assert_eq!((at(&s), s.cell(0, 10).ch), ((0, 10), 'k'));

    s.resize_reflow(7, 6);
    let c = s.cursor();
    assert_eq!(s.cell(c.row, c.col).ch, 'k', "on the same character");
    assert_eq!((c.row, c.col), (1, 3), "three columns into the row below");
    assert_eq!(grid(&s), "abcdefg\nhijklmn\nopqrst\nxyz\n\n");

    // Back to the width it was: the letter is under the cursor again, where it was.
    s.resize_reflow(20, 6);
    assert_eq!(at(&s), (0, 10));
    assert_eq!(s.cell(0, 10).ch, 'k');
    check(&s);
}

#[test]
fn a_hard_break_stays_where_it_is() {
    // A soft wrap joins when the screen widens; the hard break under it does not.
    let mut s = fed(4, 5, "one\r\ntwo\r\nthree");
    assert_eq!(grid(&s), "one\ntwo\nthre\ne\n");
    assert_eq!(logical(&s), ["one", "two", "three"]);
    s.resize_reflow(10, 5);
    assert_eq!(grid(&s), "one\ntwo\nthree\n\n");
    assert_eq!(logical(&s), ["one", "two", "three"]);

    // A line filled to its last column and ended by a hard break does not join the next one
    // either, however the width changes.
    let mut s = fed(6, 3, "abcdef\r\ngh");
    assert_eq!(grid(&s), "abcdef\ngh\n");
    s.resize_reflow(12, 3);
    assert_eq!(grid(&s), "abcdef\ngh\n");
    assert_eq!(logical(&s), ["abcdef", "gh"]);
    s.resize_reflow(3, 3);
    assert_eq!(grid(&s), "abc\ndef\ngh");
    assert_eq!(s.scrollback_len(), 0);
    assert_eq!(logical(&s), ["abcdef", "gh"]);
    check(&s);
}

#[test]
fn a_wide_character_at_the_edge_is_padded_off_and_never_cut() {
    let mut s = fed(6, 3, "abcd漢\r\nxyz");
    assert_eq!(grid(&s), "abcd漢\nxyz\n");
    s.resize_reflow(5, 3);
    // It does not fit in the last column: that one stays empty and it goes in the row below.
    assert_eq!(grid(&s), "abcd\n漢\nxyz");
    assert_eq!(logical(&s), ["abcd漢", "xyz"]);
    assert_eq!(
        s.scrollback_len(),
        0,
        "the whole text still fits the screen"
    );
    check(&s);
    // Wider again: the pad is not a space of the text, so the character comes back up.
    s.resize_reflow(6, 3);
    assert_eq!(grid(&s), "abcd漢\nxyz\n");
    assert_eq!(logical(&s), ["abcd漢", "xyz"]);
    assert!(s.line(0).unwrap().cell(5).is_spacer());
    check(&s);
}

#[test]
fn the_scrollback_is_reflowed_and_the_ring_keeps_its_limit() {
    // The history is joined and wrapped again like the screen is, so no line is wider than
    // the screen it is on now.
    let mut s = Screen::new(20, 2, 8);
    s.feed(b"first line that is long\r\nsecond\r\nthird\r\nfourth");
    assert_eq!(s.scrollback_len(), 3);
    let before = logical(&s);
    s.resize_reflow(10, 2);
    assert_eq!(logical(&s), before);
    for i in 0..s.scrollback_len() {
        let line = s.scrollback_line(i).unwrap();
        assert!(line.len() <= 10, "line {i} is {} wide", line.len());
    }
    assert!(s.scrollback_len() <= 8);
    check(&s);

    // The ring keeps its limit: a history the new wrapping makes longer loses its oldest lines
    // instead of growing, and the lines on the screen do not move.
    let mut s = Screen::new(20, 2, 2);
    s.feed(b"aaaa bbbb cccc dddd\r\neeee\r\nffff");
    assert_eq!((grid(&s), s.scrollback_len()), ("eeee\nffff".into(), 1));
    s.resize_reflow(5, 2);
    assert_eq!((grid(&s), s.scrollback_len()), ("eeee\nffff".into(), 2));
    assert_eq!(s.first_line(), 2);
    assert_eq!(
        s.scrollback_line(1).map(Line::text).as_deref(),
        Some("dddd")
    );
    assert_eq!(
        kept(&s),
        ["cccc", "dddd", "eeee", "ffff"],
        "the two oldest rows of the long line are gone, and no other line is"
    );
    check(&s);
}

#[test]
fn the_alternate_screen_is_cut_and_the_main_screen_behind_it_is_reflowed() {
    let text = "main line that is long\r\nsecond\x1b[?1049h\
        the alternate screen text is long enough to wrap\r\nand more";
    let mut s = fed(20, 4, text);
    let mut plain = fed(20, 4, text);
    assert!(s.modes().alt_screen);
    s.resize_reflow(8, 4);
    plain.resize(8, 4);
    // The alternate screen's own picture is cut, as `resize` cuts it: the same rows.
    assert_eq!(grid(&s), grid(&plain));
    // The main screen behind it is joined and wrapped again, so leaving it gives it back whole.
    s.feed(b"\x1b[?1049l");
    plain.feed(b"\x1b[?1049l");
    assert_eq!(
        grid(&plain),
        "main lin\nng\nsecond\n",
        "the plain call cut it"
    );
    assert_eq!(logical(&s), ["main line that is long", "second"]);
    assert_eq!(
        grid(&s),
        "main lin\ne that i\ns long\nsecond",
        "the line is joined onto the rows it grew, not cut"
    );
    check(&s);
}

#[test]
fn the_saved_cursor_follows_its_text_through_a_reflow() {
    // ESC 7 keeps a place and ESC 8 goes back to it: after a re-wrap the place is on the same
    // character, not on the same row.
    let mut s = fed(20, 4, "line one\r\nline two\r\nprompt$ \x1b7");
    s.resize_reflow(6, 4);
    s.feed(b"\x1b8");
    let c = s.cursor();
    assert_eq!(s.row_text(c.row), "$");
    assert_eq!(c.col, 2);
}

#[test]
fn the_main_screen_behind_the_alternate_one_is_reflowed_with_its_saved_cursor() {
    let mut s = fed(20, 4, "line one\r\nline two\r\nprompt$ \x1b[?1049h");
    s.resize_reflow(6, 4);
    s.feed(b"\x1b[?1049l");
    let c = s.cursor();
    assert_eq!(s.row_text(c.row), "$");
    assert_eq!(c.col, 2);
    assert_eq!(logical(&s), ["line one", "line two", "prompt$"]);
    check(&s);
}

#[test]
fn a_change_of_height_alone_keeps_the_lines_and_cuts_nothing() {
    // The height goes through the same path as the width, so what is under the cursor stays.
    let mut s = fed(12, 4, "one\r\ntwo that is long\r\nthree");
    s.feed(b"\x1b[1;1H");
    s.resize_reflow(12, 6);
    assert_eq!(grid(&s), "one\ntwo that is\nlong\nthree\n\n");
    assert_eq!(s.scrollback_len(), 0);
    assert_eq!(s.cursor().row, 0);
    check(&s);
    // Shrinking with nothing under the cursor is still what `resize` gave.
    let mut a = fed(12, 4, "one\r\ntwo\r\nthree");
    let mut b = a.clone();
    a.resize_reflow(12, 2);
    b.resize(12, 2);
    assert_same(&a, &b);
}

#[test]
fn the_text_below_the_cursor_is_kept_and_the_overflow_goes_into_the_scrollback() {
    // Six full lines on six rows, the cursor at the top: narrowing makes every line four rows
    // long, and not one of them may be lost below the screen.
    let mut s = Screen::new(20, 6, 1000);
    let lines = [
        "aaaaaaaaaaaaaaaaaaaa",
        "bbbbbbbbbbbbbbbbbbbb",
        "cccccccccccccccccccc",
        "dddddddddddddddddddd",
        "eeeeeeeeeeeeeeeeeeee",
        "ffffffffffffffffffff",
    ];
    for line in lines {
        s.feed(line.as_bytes());
        s.feed(b"\r\n");
    }
    s.feed(b"\x1b[1;1H");
    let before = logical(&s);
    assert_eq!(before, lines);
    s.resize_reflow(5, 6);
    assert_eq!(logical(&s), before, "every line of text is still there");
    assert_eq!(
        s.line(s.rows() - 1).map(Line::text).as_deref(),
        Some("fffff"),
        "the bottom of the text is on the screen"
    );
    assert!(s.scrollback_len() > 0, "what did not fit is history");
    check(&s);
}

#[test]
fn an_anchor_line_is_reported_where_its_text_went() {
    let mut s = Screen::new(20, 3, 100);
    s.feed(b"one two\r\nsix ten\r\nnine\r\nfour");
    s.feed(b"\x1b[2;1H");
    let anchor = s.screen_start();
    let was = s.line_at(anchor).expect("the screen's top line").text();
    let now = s
        .resize_reflow_anchored(6, 3, Some(anchor))
        .expect("the line is still kept");
    let there = s.line_at(now).expect("the line the anchor named");
    assert!(
        was.starts_with(&there.text()),
        "the anchor's text: {was:?} at {now} is {:?}",
        there.text()
    );
}

#[test]
fn an_anchor_line_the_ring_dropped_is_not_reported() {
    let mut s = Screen::new(20, 3, 2);
    s.feed(b"aaaa bbbb cccc\r\ndddd\r\neeee\r\nffff\r\ngggg\r\nhhhh");
    assert!(s.first_line() > 0, "the ring has dropped something");
    let gone = s.first_line() - 1;
    assert_eq!(
        s.resize_reflow_anchored(6, 3, Some(gone)),
        None,
        "a line the scrollback dropped has no place to point at"
    );
}

/// Every line of text the screen keeps, exactly as it holds it: the cells a line says are text,
/// with the spacers of wide characters left out, the soft-wrapped rows joined and the empty
/// rows after the last line dropped. Read from the screen alone, so that a test can compare it
/// with the text it wrote itself.
fn exact(s: &Screen) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut joined = false;
    for n in s.first_line()..s.end_line() {
        let line = s.line_at(n).expect("every kept line is there");
        let text = text_of(&line.cells()[..line.text_len()]);
        if joined {
            out.last_mut().expect("a line to join").push_str(&text);
        } else {
            out.push(text);
        }
        joined = line.wrapped();
    }
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    out
}

/// Asserts that the lines the screen keeps are the end of the lines the test wrote: the ring may
/// have dropped whole rows from the front, which cuts the first one, and nothing else may have
/// changed, character for character and space for space.
fn assert_kept(model: &[String], screen: &Screen, round: usize) {
    let kept = exact(screen);
    if kept.is_empty() {
        return;
    }
    let mut tail: Vec<&String> = model.iter().collect();
    while tail.last().is_some_and(|line| line.is_empty()) {
        tail.pop();
    }
    assert!(
        kept.len() <= tail.len(),
        "round {round}: {} lines kept of {} written: {kept:?}",
        kept.len(),
        tail.len()
    );
    let start = tail.len() - kept.len();
    for (i, (line, want)) in kept.iter().zip(tail[start..].iter()).enumerate() {
        // A line that ends keeps no trailing blanks: the history has always dropped them, and
        // the screen says where a line's text ends. Everything else is compared as written,
        // the spaces inside it included.
        let want = want.trim_end_matches(' ');
        let line = line.trim_end_matches(' ');
        if i == 0 {
            assert!(
                want.ends_with(&line),
                "round {round}: the first kept line {line:?} is not the end of {want:?}"
            );
        } else {
            assert_eq!(line, want, "round {round}: line {}", start + i);
        }
    }
}

#[test]
fn the_text_the_test_wrote_survives_a_random_sequence_of_resizes() {
    // The model is the lines the test writes; the screen's reflow must give them back, whatever
    // it does with the rows in between. Nothing here reads the screen to decide what to expect.
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for round in 0..600 {
        let cols = 3 + (next() % 18) as usize;
        let rows = 2 + (next() % 4) as usize;
        // Every fourth round the history is roomy enough to come all the way back, so that the
        // exact return to the first width is checked often; the others keep the ring small.
        let limit = if round % 4 == 0 { 4000 } else { 20 };
        let mut s = Screen::new(cols, rows, limit);
        let mut model: Vec<String> = Vec::new();
        let count = 1 + (next() % 5) as usize;
        for i in 0..count {
            let mut line = String::new();
            for _ in 0..(next() % 24) {
                line.push(match next() % 10 {
                    0 => '漢',
                    1 | 2 => ' ',
                    _ => (b'a' + (next() % 26) as u8) as char,
                });
            }
            let red = next() % 4 == 0;
            if red {
                s.feed(b"\x1b[41m");
            }
            s.feed(line.as_bytes());
            if red {
                s.feed(b"\x1b[0m");
            }
            if i + 1 < count {
                s.feed(b"\r\n");
            }
            model.push(line);
        }
        // Put the cursor in the middle of the content now and then, and enter the alternate
        // screen: neither writes a character.
        if next() % 2 == 0 {
            let row = 1 + (next() % rows as u64) as usize;
            let col = 1 + (next() % cols as u64) as usize;
            s.feed(format!("\x1b[{row};{col}H").as_bytes());
            // A saved place, for `ESC 8` to come back to after the resize.
            s.feed(b"\x1b7");
        }
        let alt = next() % 3 == 0;
        if alt {
            s.feed(b"\x1b[?1049h");
        }
        // The character under the cursor, before the resize, when the cursor is on the last row
        // of the content: that row is always on the screen afterwards, so the character there
        // can be compared. On a row above it the cursor may be the one a reflow has to clamp,
        // which `the_cursor_clamp_puts_the_cursor_at_the_top_and_its_line_in_the_history` says
        // what it does.
        let under = {
            let c = s.cursor();
            let last = (0..s.rows())
                .rev()
                .find(|r| s.line(*r).is_some_and(|line| line.text_len() > 0));
            let cell = (c.row < s.rows() && c.col < cols).then(|| s.cell(c.row, c.col));
            // The cursor is on a character only when the cell is a written one that is not a
            // blank and not the second half of a wide character: a place in the padding has no
            // character to keep, and the text checks above cover it.
            let in_text = s.line(c.row).is_some_and(|line| c.col < line.text_len());
            let on_last = last == Some(c.row)
                && in_text
                && !s.pending()
                && cell.is_some_and(|cell| cell.ch != ' ' && !cell.is_spacer());
            on_last.then(|| cell.expect("a cell").ch)
        };
        // The width changes and the height does not: a change of height alone is `resize`'s,
        // which drops the rows below the cursor, and has its own test.
        let mut width = cols;
        for _ in 0..(1 + next() % 3) {
            width = 2 + (next() % 20) as usize;
            s.resize_reflow(width, rows);
            check(&s);
        }
        if alt {
            s.feed(b"\x1b[?1049l");
        }
        check(&s);
        assert_kept(&model, &s, round);
        // The cursor is on the same character it was on, wherever the wrapping put it. Only
        // while the whole text fits the screen is that certain: a taller text puts the cursor
        // on a row it cannot keep, which the test of the clamp says what it does.
        if let (Some(ch), 0) = (under, s.scrollback_len()) {
            let c = s.cursor();
            assert_eq!(
                s.cell(c.row, c.col).ch,
                ch,
                "round {round}: the character under the cursor at ({}, {})",
                c.row,
                c.col
            );
        }
        // And back to where it started: every line the ring still holds reads as it was
        // written, spaces and wide characters and all.
        if s.first_line() == 0 {
            s.resize_reflow(cols, rows);
            check(&s);
            if s.first_line() == 0 {
                let mut want: Vec<String> = model
                    .iter()
                    .map(|line| line.trim_end_matches(' ').to_string())
                    .collect();
                while want.last().is_some_and(|line| line.is_empty()) {
                    want.pop();
                }
                let mut kept: Vec<String> = exact(&s)
                    .iter()
                    .map(|line| line.trim_end_matches(' ').to_string())
                    .collect();
                while kept.last().is_some_and(|line| line.is_empty()) {
                    kept.pop();
                }
                assert_eq!(
                    kept, want,
                    "round {round}: after {width} columns, back at {cols}"
                );
            }
        }
    }
}

#[test]
fn ich_irm_ech_and_cursor_moves_keep_the_text_through_resizes() {
    // The operations the review named, one after another with a resize after each, asserting
    // the exact text every time.
    let mut s = Screen::new(8, 4, 100);
    s.feed(b"abcdefgh");
    assert_eq!(s.row_text(0), "abcdefgh");
    // ICH in the middle of a full row: two cells open, and the last two fall off it.
    s.feed(b"\x1b[1;3H\x1b[2@");
    assert_eq!(s.row_text(0), "ab  cdef");
    s.resize_reflow(5, 4);
    assert_eq!(logical(&s), ["ab  cdef"]);
    // DCH at the start of the row, which is the first row of a wrapped line: a hole in the
    // line of text, which still goes on in the row below.
    s.feed(b"\x1b[1;1H\x1b[2P");
    assert_eq!(logical(&s), ["  cdef"]);
    s.resize_reflow(8, 4);
    assert_eq!(logical(&s), ["  cdef"]);
    // IRM: a character written at the start of the row pushes the rest of the row right, and
    // the cell that falls off its end is gone from the text.
    s.feed(b"\x1b[4h\x1b[1;1HXY\x1b[4l");
    assert_eq!(s.row_text(0), "XY  cdef");
    s.resize_reflow(3, 4);
    assert_eq!(logical(&s), ["XY  cdef"]);
    // ECH erases to the end of the first row: the row's text ends there, and the rows below it
    // are lines of text of their own now.
    s.feed(b"\x1b[1;2H\x1b[2X");
    assert_eq!(logical(&s), ["X", " cdef"]);
    s.resize_reflow(6, 4);
    assert_eq!(logical(&s), ["X", " cdef"]);
    // A cursor move and EL: the rest of the row goes with the text that was on it.
    s.feed(b"\x1b[1;2H\x1b[K");
    assert_eq!(logical(&s), ["X", " cdef"]);
    s.resize_reflow(10, 4);
    assert_eq!(logical(&s), ["X", " cdef"]);
    check(&s);
}

#[test]
fn a_coloured_fill_stays_in_the_scrollback_with_no_resize() {
    // A line the program filled to the edge in a colour, scrolled into the history: the fill is
    // something on the screen and stays there, whatever a later resize of the width does.
    let mut s = Screen::new(10, 3, 100);
    let blue = Cell {
        bg: Color::Indexed(4),
        ..Cell::BLANK
    };
    for _ in 0..4 {
        s.feed(b"\x1b[44mhi\x1b[K\x1b[0m\r\n");
    }
    let line = s.scrollback_line(0).expect("a line of history");
    assert_eq!(line.len(), 10, "the whole row, not just the two characters");
    assert_eq!(line.cell(2), blue);
    assert_eq!(line.cell(9), blue);
    assert_eq!(line.text(), "hi", "the text is what was written, as before");
}

#[test]
fn the_anchor_is_the_number_the_line_had_when_the_ring_overflowed() {
    // The ring drops a line while the re-wrap runs, so the numbers after it move by one: the
    // answer must be the anchor's own number, and the caller must not clamp its own.
    let mut s = Screen::new(10, 2, 1);
    s.feed(b"aaaaaaaaaa\r\nbbbb\r\ncccc");
    let anchor = s.scrollback_len() as u64 + 1; // the line "bbbb", under the first one
    let before = s.line_at(anchor).expect("the anchor's line").text();
    let now = s
        .resize_reflow_anchored(5, 2, Some(anchor))
        .expect("the line is still kept");
    assert_eq!(
        s.line_at(now).map(|line| line.text()).as_deref(),
        Some(before.as_str())
    );
}

#[test]
fn an_anchor_line_the_ring_lets_go_is_not_reported() {
    // A narrow width wraps the history so long that the ring drops the anchor's line itself.
    let mut s = Screen::new(20, 2, 1);
    s.feed(b"aaaaaaaaaa\r\nzzzz\r\ncccc\r\ndddd");
    let anchor = s.screen_start() - 1;
    assert!(s.line_at(anchor).is_some());
    assert_eq!(
        s.resize_reflow_anchored(3, 2, Some(anchor)),
        None,
        "the line is not in the history any more"
    );
}

#[test]
fn a_cut_row_is_no_longer_one_line_of_text() {
    // `resize` cuts the cells and leaves the row where it was: it is not joined to the row
    // below it again by a later reflow, which would put back what the cut took.
    let mut s = fed(20, 4, "abcdefghijklmnopqrstuvwxyz");
    assert_eq!(logical(&s), ["abcdefghijklmnopqrstuvwxyz"]);
    s.resize(10, 4);
    assert_eq!(
        grid(&s),
        "abcdefghij\nuvwxyz\n\n",
        "the cut took the rest of the row, as it always did"
    );
    s.resize_reflow(15, 4);
    assert_eq!(
        logical(&s),
        ["abcdefghij", "uvwxyz"],
        "the two rows are not spliced back into one line"
    );
    check(&s);
}

#[test]
fn a_cleared_screen_keeps_its_prompt_on_the_top_row() {
    // Ctrl-L clears the screen and puts the prompt on its first row. The rows the clear blanked
    // are above it, and a narrower screen must not pull the history back onto them.
    let mut s = Screen::new(10, 4, 100);
    s.feed(b"one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix");
    assert!(s.scrollback_len() > 0);
    s.feed(b"\x1b[2J\x1b[H$ ");
    let history = s.scrollback_len();
    s.resize_reflow(6, 4);
    assert_eq!(s.row_text(0), "$", "the prompt is on the top row still");
    assert_eq!(s.cursor().row, 0);
    assert_eq!(
        s.scrollback_len(),
        history,
        "the blank rows are not content, and no old line comes back"
    );
    assert_eq!(s.row_text(1), "", "and nothing was pulled in under it");
    check(&s);
}

#[test]
fn a_height_change_keeps_the_rows_below_the_cursor() {
    // Nothing is cut when only the height changes: the rows below the cursor are kept, and what
    // does not fit the shorter screen is history.
    let mut s = fed(10, 5, "one\r\ntwo\r\nthree\r\nfour");
    s.feed(b"\x1b[2;1H");
    let before = logical(&s);
    s.resize_reflow(10, 3);
    assert_eq!(logical(&s), before, "no line of text is lost");
    assert_eq!(
        s.row_text(0),
        "two",
        "the cursor's row, and the rows below it"
    );
    assert_eq!(s.row_text(2), "four");
    assert_eq!(s.scrollback_line(0).map(Line::text).as_deref(), Some("one"));
    assert_eq!(s.cursor().row, 0);
    check(&s);
}

#[test]
fn a_delete_in_a_wrapped_row_leaves_it_one_line_of_text() {
    // A readline editing a long command line: a delete in the first row leaves a hole in the
    // line of text, and the row still goes on in the next one.
    let mut s = fed(10, 4, "abcdefghijklmnop");
    assert_eq!(grid(&s), "abcdefghij\nklmnop\n\n");
    s.feed(b"\x1b[1;1H\x1b[2P");
    assert!(s.line(0).expect("the first row").wrapped());
    s.resize_reflow(40, 4);
    assert_eq!(logical(&s), ["cdefghijklmnop"]);
    check(&s);
}

#[test]
fn mode_1047_without_a_saved_place_keeps_the_main_screens_own_cursor() {
    // Mode 1047 saves nothing. The cursor the main screen comes back to is the one it had when
    // the alternate screen was entered, not the alternate screen's and not an older ESC 7.
    let mut s = fed(12, 4, "\x1b7one\r\ntwo\r\nthree\x1b[2;3H");
    assert_eq!(at(&s), (1, 2));
    s.feed(b"\x1b[?1047halt");
    s.feed(b"\x1b[?1047l");
    assert_eq!(at(&s), (1, 2), "the row and column it left");
    assert_eq!(s.line(1).expect("row two").text(), "two");
}

#[test]
fn decaln_fills_the_rows_with_text() {
    // DECALN is a screen test pattern: every cell of every row is a character, so a reflow must
    // not treat the rows as padding and join them.
    let mut s = Screen::new(4, 3, 10);
    s.feed(b"\x1b#8");
    assert_eq!(grid(&s), "EEEE\nEEEE\nEEEE");
    s.resize_reflow(3, 3);
    // Each row of the pattern is a hard row of its own: wrapping one of them makes two rows and
    // leaves the next pattern row where it was, so the lines of text are still four wide.
    assert_eq!(logical(&s), ["EEEE", "EEEE", "EEEE"]);
    assert_eq!(
        s.scrollback_len(),
        3,
        "the top half of each row, in history"
    );
    for r in 0..3 {
        assert!(!s.row_text(r).is_empty(), "row {r} is filled, not blank");
        assert!(s.row_text(r).chars().all(|c| c == 'E'), "row {r}");
    }
    check(&s);
}

#[test]
fn the_cursor_clamp_puts_the_cursor_at_the_top_and_its_line_in_the_history() {
    // The honest description of what a reflow does when the text below the cursor is taller than
    // the screen: the text is kept, the cursor's row is the top one, and the program's next
    // writes land somewhere else. A caller that cares must keep the text under the cursor short
    // or re-wrap at a height that fits it.
    let mut s = Screen::new(20, 3, 100);
    s.feed(b"aaaaaaaaaaaaaaaaaaaa\r\nbbbbbbbbbbbbbbbbbbbb\r\ncccccccccccccccccccc\r\ndddddd");
    s.feed(b"\x1b[1;1H");
    s.resize_reflow(5, 3);
    assert_eq!(s.cursor().row, 0, "the top row, as documented");
    assert_eq!(
        logical(&s)[0],
        "aaaaaaaaaaaaaaaaaaaa",
        "the cursor's own line is in the history, where the program's writes no longer land"
    );
    assert_eq!(
        s.row_text(0),
        "ccccc",
        "the row under the cursor is the bottom of the content, not the cursor's line"
    );
}

#[test]
fn every_edit_the_test_makes_leaves_the_line_it_expects() {
    // One random edit on a fresh line each round, with the model edited by plain list
    // operations: the screen must hold exactly the line the test computed, at the width it was
    // written at, after a reflow to a narrow one, and back. `SGR` and EL come with a colour, so
    // a coloured pad is in the stream too.
    let mut seed = 0x1234_5678_9abc_def1u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for round in 0..400 {
        let cols = 20 + (next() % 8) as usize;
        let rows = 3;
        let mut s = Screen::new(cols, rows, 100);
        // A line with room to spare at the right, so no edit splits it across rows.
        let len = cols - 8 + (next() % 5) as usize;
        let mut model: Vec<char> = (0..len)
            .map(|_| match next() % 8 {
                0 | 1 => ' ',
                _ => (b'a' + (next() % 26) as u8) as char,
            })
            .collect();
        s.feed(model.iter().collect::<String>().as_bytes());
        let at = next() % (model.len() + 1) as u64;
        let at = at as usize;
        s.feed(format!("\x1b[1;{}H", at + 1).as_bytes());
        let n = (1 + next() % 3) as usize;
        let what = match next() % 7 {
            0 => {
                // ICH: the cells that open are blank, not written, so the text after them moves
                // right and the cell that falls off the end is gone.
                s.feed(format!("\x1b[{}@", n).as_bytes());
                if at < model.len() {
                    for _ in 0..n {
                        model.insert(at, ' ');
                    }
                    model.truncate(cols);
                }
                "ICH"
            }
            1 => {
                // DCH: the cells go and the tail comes left.
                s.feed(format!("\x1b[{}P", n).as_bytes());
                let end = (at + n).min(model.len());
                model.drain(at..end);
                "DCH"
            }
            2 => {
                // ECH: blanks over the cells, and the tail of the text with them when it reaches
                // the end of it; inside the text the blanks are text, because they were written
                // over something.
                s.feed(format!("\x1b[{}X", n).as_bytes());
                let old = model.len();
                let end = (at + n).min(old);
                for slot in &mut model[at..end] {
                    *slot = ' ';
                }
                if end >= old {
                    model.truncate(at);
                }
                "ECH"
            }
            3 | 4 => {
                // EL, sometimes in a colour: the rest of the row goes, and its pad with it.
                if next() % 2 == 0 {
                    s.feed(b"\x1b[44m");
                }
                s.feed(b"\x1b[K");
                s.feed(b"\x1b[0m");
                model.truncate(at);
                "EL"
            }
            5 => {
                // The insert mode: a character pushes the rest of the row right.
                let ch = (b'a' + (next() % 26) as u8) as char;
                s.feed(b"\x1b[4h");
                s.feed(&[ch as u8]);
                s.feed(b"\x1b[4l");
                // The character is written, so it is text even at the end of the line; what it
                // pushes off the right is gone.
                if at <= model.len() && at < cols {
                    model.insert(at, ch);
                    model.truncate(cols);
                }
                "IRM"
            }
            _ => {
                // A plain write over the text.
                let ch = (b'A' + (next() % 26) as u8) as char;
                if at < model.len() {
                    s.feed(&[ch as u8]);
                    model[at] = ch;
                }
                "write"
            }
        };
        let want: String = model.iter().collect();
        // An empty line of text is no line at all to `exact`, which drops the empty ones.
        let want_lines: Vec<String> = if want.is_empty() {
            Vec::new()
        } else {
            vec![want.clone()]
        };
        assert_eq!(
            exact(&s),
            want_lines,
            "round {round}: {what} of {n} at column {at} of {} columns",
            cols
        );
        // Narrower, so the line wraps, and back: the same line of text.
        let narrow = 6 + (next() % 8) as usize;
        s.resize_reflow(narrow, rows);
        check(&s);
        assert_eq!(
            exact(&s),
            want_lines,
            "round {round}: {what} at {narrow} columns"
        );
        s.resize_reflow(cols, rows);
        check(&s);
        assert_eq!(
            exact(&s),
            want_lines,
            "round {round}: {what}, and back at {cols}"
        );
    }
}
