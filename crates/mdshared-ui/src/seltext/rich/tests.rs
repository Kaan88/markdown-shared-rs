//! Tests for [`RichView`]: selection, copy, links, controls, keys, wheel and scrollers. No test
//! reads a glyph's width: every x comes from the stops of the test's own layout
//! ([`richtext::lines`](crate::richtext::lines)) and every y from the lines' tops and heights or
//! from the rectangles the test gave the pieces.

use super::*;
use crate::gfx::Brush;
use crate::richtext::parley::{
    Alignment, AlignmentOptions, FontFamily, Layout, LayoutContext, StyleProperty,
};

/// A clock for tests that do not look at time.
pub(super) fn now() -> Instant {
    Instant::now()
}

/// The instant `ms` milliseconds after a fixed start, for the tests that move a clock by hand.
pub(super) fn t(ms: u64) -> Instant {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *START.get_or_init(Instant::now) + std::time::Duration::from_millis(ms)
}

const FAMILY: &str = "Segoe UI, Noto Sans, DejaVu Sans, sans-serif";
const INK: Brush = [30, 30, 30, 255];

/// One paragraph: its text and layout, shaped for `scale`.
pub(super) struct Para {
    pub text: String,
    pub layout: Layout<Brush>,
    pub scale: f32,
    pub w: f32,
}

impl Para {
    /// `text` at 15 logical px, wrapped at `wrap` logical px when given.
    pub fn new(text: &str, wrap: Option<f32>, scale: f32) -> Para {
        Para::styled(text, wrap, scale, |_| {})
    }

    /// [`Para::new`] with what `add` pushes to the builder (an underline, a colour).
    pub fn styled(
        text: &str,
        wrap: Option<f32>,
        scale: f32,
        add: impl FnOnce(&mut crate::richtext::parley::RangedBuilder<'_, Brush>),
    ) -> Para {
        let mut fonts = mdshared_text::shared_fonts();
        let mut cx = LayoutContext::<Brush>::new();
        let mut b = cx.ranged_builder(&mut fonts, text, 1.0, true);
        b.push_default(StyleProperty::FontFamily(FontFamily::from(FAMILY)));
        b.push_default(StyleProperty::FontSize(15.0 * scale));
        b.push_default(StyleProperty::Brush(INK));
        add(&mut b);
        let mut layout = b.build(text);
        layout.break_all_lines(wrap.map(|w| w * scale));
        layout.align(Alignment::Start, AlignmentOptions::default());
        let w = wrap.unwrap_or(layout.width() / scale + 4.0);
        Para {
            text: text.to_string(),
            layout,
            scale,
            w,
        }
    }

    pub fn height(&self) -> f32 {
        self.layout.height() / self.scale
    }

    pub fn lines(&self) -> Vec<Line> {
        crate::richtext::lines(&self.layout, &self.text, self.scale)
    }

    /// The piece, its top left at `(x, y)`.
    pub fn piece(&self, key: u64, x: f32, y: f32) -> Piece<'_> {
        Piece::text(
            key,
            Rect::new(x, y, self.w, self.height()),
            &self.layout,
            &self.text,
        )
    }

    /// Where the stop of byte `at` is, in the paragraph's own coordinates: the x of the stop and
    /// the middle of its line.
    pub fn at(&self, at: usize) -> (f32, f32) {
        let lines = self.lines();
        let line = lines
            .iter()
            .find(|l| l.range.start <= at && at < l.range.end)
            .or(lines.last())
            .expect("a line");
        let index = self.text[line.range.start..at.min(line.range.end)]
            .chars()
            .count();
        (line.stops[index], line.y + line.height / 2.0)
    }

    /// The middle of the char that starts at `at`, in the paragraph's own coordinates.
    pub fn mid(&self, at: usize) -> (f32, f32) {
        let next = at + self.text[at..].chars().next().expect("a char").len_utf8();
        let (a, y) = self.at(at);
        let (b, _) = self.at(next);
        // A char that ends its line has its end stop on that line.
        let b = if b > a { b } else { a + 4.0 };
        ((a + b) / 2.0, y)
    }
}

pub(super) fn shift() -> Mods {
    Mods {
        shift: true,
        ..Mods::default()
    }
}

pub(super) fn ctrl() -> Mods {
    Mods {
        ctrl: true,
        ..Mods::default()
    }
}

/// A press, a drag and a release as a user's: from `a` to `b`.
pub(super) fn drag(v: &mut RichView, flow: &Flow, a: (f32, f32), b: (f32, f32)) -> Outcome {
    let _ = v.press(flow, a.0, a.1, Mods::default(), 1, now());
    let _ = v.pointer_move(flow, (a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0, now());
    let _ = v.pointer_move(flow, b.0, b.1, now());
    v.release(flow, b.0, b.1)
}

pub(super) fn at(p: &Para, origin: (f32, f32), byte: usize) -> (f32, f32) {
    let (x, y) = p.at(byte);
    (origin.0 + x, origin.1 + y)
}

pub(super) fn mid(p: &Para, origin: (f32, f32), byte: usize) -> (f32, f32) {
    let (x, y) = p.mid(byte);
    (origin.0 + x, origin.1 + y)
}

pub(super) const SCALES: [f32; 2] = [1.0, 1.5];

#[test]
fn a_single_click_places_the_caret_at_the_nearest_stop_of_the_piece_under_the_point() {
    for scale in SCALES {
        let a = Para::new("first paragraph", None, scale);
        let b = Para::new("second paragraph", None, scale);
        let pieces = [a.piece(1, 10.0, 5.0), b.piece(2, 10.0, 40.0)];
        let flow = Flow::new(scale, &pieces);
        let mut v = RichView::new();
        // Just right of the stop of byte 3 in the second piece, then Shift+click at byte 9.
        let (x, y) = at(&b, (10.0, 40.0), 3);
        assert!(
            v.press(&flow, x + 0.3, y, Mods::default(), 1, now())
                .taken()
        );
        assert!(!v.has_selection());
        v.release(&flow, x + 0.3, y);
        let (x9, y9) = at(&b, (10.0, 40.0), 9);
        v.press(&flow, x9 - 0.3, y9, shift(), 1, now());
        v.release(&flow, x9 - 0.3, y9);
        assert_eq!(v.selection(&flow), Some(((2, 3), (2, 9))), "scale {scale}");
        assert_eq!(v.selected_text(&flow), "ond pa");
    }
}

#[test]
fn double_click_selects_the_word_and_triple_the_logical_line() {
    for scale in SCALES {
        let a = Para::new("alpha beta gamma\ndelta epsilon", Some(300.0), scale);
        let pieces = [a.piece(7, 0.0, 0.0)];
        let flow = Flow::new(scale, &pieces);
        let mut v = RichView::new();
        let (x, y) = mid(&a, (0.0, 0.0), 8);
        v.press(&flow, x, y, Mods::default(), 2, now());
        v.release(&flow, x, y);
        assert_eq!(v.selected_text(&flow), "beta");
        assert_eq!(v.selection(&flow), Some(((7, 6), (7, 10))));
        v.press(&flow, x, y, Mods::default(), 3, now());
        v.release(&flow, x, y);
        assert_eq!(v.selected_text(&flow), "alpha beta gamma");
        // The second logical line, through the same path.
        let (x, y) = mid(&a, (0.0, 0.0), 20);
        v.press(&flow, x, y, Mods::default(), 3, now());
        assert_eq!(v.selected_text(&flow), "delta epsilon");
        // Shift+click after two clicks keeps the word selected and extends from its far edge.
        let (x, y) = mid(&a, (0.0, 0.0), 8);
        v.press(&flow, x, y, Mods::default(), 2, now());
        let (x2, y2) = at(&a, (0.0, 0.0), 16);
        v.press(&flow, x2, y2, shift(), 1, now());
        assert_eq!(v.selected_text(&flow), "beta gamma");
    }
}

#[test]
fn a_drag_from_one_piece_to_a_later_one_selects_across_them_in_slice_order() {
    for scale in SCALES {
        let (a, b, c) = (
            Para::new("one two", None, scale),
            Para::new("middle piece", None, scale),
            Para::new("three four", None, scale),
        );
        let pieces = [
            a.piece(30, 0.0, 0.0),
            b.piece(10, 0.0, 30.0),
            c.piece(20, 0.0, 60.0),
        ];
        let flow = Flow::new(scale, &pieces);
        let mut v = RichView::new();
        drag(&mut v, &flow, at(&a, (0.0, 0.0), 4), at(&c, (0.0, 60.0), 5));
        // Ordered by place in the slice, not by key (30 > 10 > 20 here).
        assert_eq!(v.selection(&flow), Some(((30, 4), (20, 5))));
        assert_eq!(v.selected_text(&flow), "two\nmiddle piece\nthree");
        // The same drag upwards gives the same selection.
        let mut up = RichView::new();
        drag(
            &mut up,
            &flow,
            at(&c, (0.0, 60.0), 5),
            at(&a, (0.0, 0.0), 4),
        );
        assert_eq!(up.selection(&flow), v.selection(&flow));
        assert_eq!(up.selected_text(&flow), v.selected_text(&flow));
    }
}

#[test]
fn copy_joins_selected_pieces_with_newlines() {
    // mdmail's case: the end of one paragraph, an empty line, the start of the next.
    let (a, blank, c) = (
        Para::new("one two", None, 1.0),
        Para::new("", None, 1.0),
        Para::new("three", None, 1.0),
    );
    let pieces = [
        a.piece(1, 0.0, 0.0),
        Piece::text(2, Rect::new(0.0, 25.0, 100.0, 10.0), &blank.layout, ""),
        c.piece(3, 0.0, 40.0),
    ];
    let flow = Flow::new(1.0, &pieces);
    let mut v = RichView::new();
    drag(&mut v, &flow, at(&a, (0.0, 0.0), 4), at(&c, (0.0, 40.0), 2));
    assert_eq!(v.selected_text(&flow), "two\n\nth");
    assert_eq!(
        v.key(&flow, &KeyName::Char('c'), ctrl()),
        Outcome::Copy("two\n\nth".to_string())
    );
    // Nothing selected: nothing to copy.
    v.clear_selection();
    assert_eq!(v.key(&flow, &KeyName::Char('c'), ctrl()), Outcome::Unused);
    // Alt refuses it.
    drag(&mut v, &flow, at(&a, (0.0, 0.0), 0), at(&a, (0.0, 0.0), 3));
    let alt = Mods {
        alt: true,
        ctrl: true,
        ..Mods::default()
    };
    assert_eq!(v.key(&flow, &KeyName::Char('c'), alt), Outcome::Unused);
    assert_eq!(
        v.key(&flow, &KeyName::Char('c'), ctrl()),
        Outcome::Copy("one".to_string())
    );
}

#[test]
fn a_drag_between_side_by_side_cells_picks_the_cell_under_the_pointer() {
    for scale in SCALES {
        // A row of three cells on one line, as a table puts them.
        let cells = [
            Para::new("left cell", None, scale),
            Para::new("middle cell", None, scale),
            Para::new("right cell", None, scale),
        ];
        let xs = [0.0, 120.0, 240.0];
        let pieces: Vec<Piece> = cells
            .iter()
            .enumerate()
            .map(|(i, c)| c.piece(i as u64 + 1, xs[i], 0.0))
            .collect();
        let flow = Flow::new(scale, &pieces);
        let mut v = RichView::new();
        // From inside the left cell into the right one: the middle cell is whole between them.
        drag(
            &mut v,
            &flow,
            at(&cells[0], (xs[0], 0.0), 5),
            at(&cells[2], (xs[2], 0.0), 5),
        );
        assert_eq!(v.selection(&flow), Some(((1, 5), (3, 5))));
        assert_eq!(v.selected_text(&flow), "cell\nmiddle cell\nright");
        // From the middle cell back into the left: the left cell's end, not the right cell's.
        let mut w = RichView::new();
        drag(
            &mut w,
            &flow,
            at(&cells[1], (xs[1], 0.0), 3),
            at(&cells[0], (xs[0], 0.0), 2),
        );
        assert_eq!(w.selection(&flow), Some(((1, 2), (2, 3))));
    }
}

#[test]
fn a_drag_past_the_last_line_lands_on_the_nearest_piece() {
    let (a, b) = (
        Para::new("top piece", None, 1.0),
        Para::new("bottom piece", None, 1.0),
    );
    let pieces = [a.piece(1, 0.0, 0.0), b.piece(2, 0.0, 30.0)];
    let flow = Flow::new(1.0, &pieces);
    let mut v = RichView::new();
    // Far below everything and far to the right: the end of the last piece.
    drag(&mut v, &flow, at(&a, (0.0, 0.0), 4), (900.0, 900.0));
    assert_eq!(v.selection(&flow), Some(((1, 4), (2, b.text.len()))));
    // Above everything and to the left: the start of the first piece.
    let mut u = RichView::new();
    drag(&mut u, &flow, at(&b, (0.0, 30.0), 3), (-50.0, -40.0));
    assert_eq!(u.selection(&flow), Some(((1, 0), (2, 3))));
    // In the gap between the two, nearer the lower: the lower.
    let mut w = RichView::new();
    let gap = a.height() + (30.0 - a.height()) * 0.8;
    drag(&mut w, &flow, at(&a, (0.0, 0.0), 2), (5.0, gap));
    assert_eq!(w.selection(&flow).map(|s| s.1.0), Some(2));
}

#[test]
fn selection_survives_a_piece_whose_text_only_grew() {
    let short = Para::new("streaming repl", None, 1.0);
    let long = Para::new("streaming reply that goes on and on", None, 1.0);
    let mut v = RichView::new();
    {
        let pieces = [short.piece(5, 0.0, 0.0)];
        let flow = Flow::new(1.0, &pieces);
        drag(
            &mut v,
            &flow,
            at(&short, (0.0, 0.0), 2),
            at(&short, (0.0, 0.0), 9),
        );
        assert_eq!(v.selected_text(&flow), "reaming");
    }
    let pieces = [long.piece(5, 0.0, 0.0)];
    let flow = Flow::new(1.0, &pieces);
    assert_eq!(v.selection(&flow), Some(((5, 2), (5, 9))));
    assert_eq!(v.selected_text(&flow), "reaming");
}

#[test]
fn selection_is_dropped_when_a_piece_key_disappears() {
    let (a, b) = (Para::new("one", None, 1.0), Para::new("two", None, 1.0));
    let mut v = RichView::new();
    let both = [a.piece(1, 0.0, 0.0), b.piece(2, 0.0, 30.0)];
    let flow = Flow::new(1.0, &both);
    drag(&mut v, &flow, at(&a, (0.0, 0.0), 1), at(&b, (0.0, 30.0), 2));
    assert!(v.selection(&flow).is_some());
    let only_a = [a.piece(1, 0.0, 0.0)];
    let flow = Flow::new(1.0, &only_a);
    assert_eq!(v.selection(&flow), None);
    assert_eq!(v.selected_text(&flow), "");
    // The next event cleans the model up, and the selection does not come back with the piece.
    v.pointer_move(&flow, 1.0, 1.0, now());
    assert!(!v.has_selection());
    let flow = Flow::new(1.0, &both);
    assert_eq!(v.selection(&flow), None);
}

#[test]
fn a_shrunk_piece_clamps_its_end_to_a_char_boundary() {
    let long = Para::new("abcdef", None, 1.0);
    let mut v = RichView::new();
    {
        let pieces = [long.piece(1, 0.0, 0.0)];
        let flow = Flow::new(1.0, &pieces);
        drag(
            &mut v,
            &flow,
            at(&long, (0.0, 0.0), 0),
            at(&long, (0.0, 0.0), 3),
        );
    }
    // Byte 3 is now inside the two-byte char that starts at 2.
    let changed = Para::new("ab\u{e9}f", None, 1.0);
    let pieces = [changed.piece(1, 0.0, 0.0)];
    let flow = Flow::new(1.0, &pieces);
    assert_eq!(v.selection(&flow), Some(((1, 0), (1, 2))));
    assert_eq!(v.selected_text(&flow), "ab");
    // Shorter than the end: held to the end of the text.
    let tiny = Para::new("a", None, 1.0);
    let pieces = [tiny.piece(1, 0.0, 0.0)];
    let flow = Flow::new(1.0, &pieces);
    assert_eq!(v.selection(&flow), Some(((1, 0), (1, 1))));
    assert_eq!(v.selected_text(&flow), "a");
}

/// A paragraph with a link over `range`, plus the spans for it.
fn linked(text: &str, wrap: Option<f32>, range: Range<usize>) -> (Para, Vec<Span>) {
    (Para::new(text, wrap, 1.0), vec![Span::new(range, 77)])
}

#[test]
fn release_on_a_link_after_a_plain_click_activates_it() {
    let (a, spans) = linked("see the docs page now", None, 8..17);
    let pieces = [a.piece(4, 0.0, 0.0).links(&spans)];
    let flow = Flow::new(1.0, &pieces);
    let mut v = RichView::new();
    let (x, y) = mid(&a, (0.0, 0.0), 10);
    assert!(v.press(&flow, x, y, Mods::default(), 1, now()).taken());
    assert_eq!(
        v.focused(),
        Some(Target::Link { piece: 4, id: 77 }),
        "a press focuses the target"
    );
    assert_eq!(
        v.release(&flow, x, y),
        Outcome::Activated(Target::Link { piece: 4, id: 77 })
    );
    // A press and a release in plain text is no activation.
    let (x, y) = mid(&a, (0.0, 0.0), 1);
    v.press(&flow, x, y, Mods::default(), 1, now());
    assert_eq!(v.release(&flow, x, y), Outcome::Taken);
}

#[test]
fn release_after_a_drag_that_selected_or_with_shift_or_after_a_double_click_does_not_activate() {
    let (a, spans) = linked("see the docs page now", None, 8..17);
    let pieces = [a.piece(4, 0.0, 0.0).links(&spans)];
    let flow = Flow::new(1.0, &pieces);
    let link = (mid(&a, (0.0, 0.0), 9), mid(&a, (0.0, 0.0), 14));
    let mut v = RichView::new();
    // A drag that starts on the link and selects along it.
    v.press(&flow, link.0.0, link.0.1, Mods::default(), 1, now());
    v.pointer_move(&flow, link.1.0, link.1.1, now());
    assert!(v.has_selection());
    assert!(!matches!(
        v.release(&flow, link.1.0, link.1.1),
        Outcome::Activated(_)
    ));
    // With Shift: an extension, not a click.
    let mut v = RichView::new();
    v.press(&flow, link.0.0, link.0.1, shift(), 1, now());
    assert!(!matches!(
        v.release(&flow, link.0.0, link.0.1),
        Outcome::Activated(_)
    ));
    // The second click of a double click selects the word.
    let mut v = RichView::new();
    v.press(&flow, link.0.0, link.0.1, Mods::default(), 2, now());
    assert!(!matches!(
        v.release(&flow, link.0.0, link.0.1),
        Outcome::Activated(_)
    ));
    assert!(v.has_selection());
}

#[test]
fn release_off_the_armed_link_does_not_activate() {
    let (a, spans) = linked("see the docs page now", None, 8..17);
    let pieces = [a.piece(4, 0.0, 0.0).links(&spans)];
    let flow = Flow::new(1.0, &pieces);
    let mut v = RichView::new();
    let (x, y) = mid(&a, (0.0, 0.0), 10);
    v.press(&flow, x, y, Mods::default(), 1, now());
    // Out of the link to plain text and released there: no activation, and the arm is gone.
    let (x2, y2) = mid(&a, (0.0, 0.0), 1);
    v.pointer_move(&flow, x2, y2, now());
    assert!(!matches!(v.release(&flow, x2, y2), Outcome::Activated(_)));
    // Out and back in again: the arm dropped when the pointer left, so it does not return.
    v.press(&flow, x, y, Mods::default(), 1, now());
    v.pointer_move(&flow, x2, y2, now());
    v.pointer_move(&flow, x, y, now());
    assert!(!matches!(v.release(&flow, x, y), Outcome::Activated(_)));
}

#[test]
fn a_wrapped_link_is_hit_on_every_fragment() {
    for scale in SCALES {
        let text = "start of a sentence with a long link that has to wrap onto lines";
        let range = 20..text.len();
        let a = Para::new(text, Some(110.0), scale);
        let spans = [Span::new(range.clone(), 5)];
        let pieces = [a.piece(1, 8.0, 8.0).links(&spans)];
        let flow = Flow::new(scale, &pieces);
        let v = RichView::new();
        let targets = v.targets(&flow);
        assert_eq!(targets.len(), 1);
        assert!(
            targets[0].rects.len() >= 2,
            "the link wraps: {:?}",
            targets[0].rects
        );
        for r in &targets[0].rects {
            let mut v = RichView::new();
            let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            v.press(&flow, x, y, Mods::default(), 1, now());
            assert_eq!(
                v.release(&flow, x, y),
                Outcome::Activated(Target::Link { piece: 1, id: 5 }),
                "scale {scale}, fragment {r:?}"
            );
            assert_eq!(v.cursor_at(&flow, x, y), Some(Cursor::Hand));
        }
        // The text before the link is no link.
        let (x, y) = mid(&a, (8.0, 8.0), 2);
        assert_eq!(v.cursor_at(&flow, x, y), Some(Cursor::Text));
    }
}

#[test]
fn press_on_a_control_keeps_the_selection_and_starts_no_drag() {
    let a = Para::new("some selected text", None, 1.0);
    let pieces = [
        a.piece(1, 0.0, 0.0),
        Piece::control(9, Rect::new(0.0, 40.0, 60.0, 24.0)),
    ];
    let flow = Flow::new(1.0, &pieces);
    let mut v = RichView::new();
    drag(&mut v, &flow, at(&a, (0.0, 0.0), 0), at(&a, (0.0, 0.0), 4));
    let selected = v.selection(&flow);
    assert!(selected.is_some());
    assert!(
        v.press(&flow, 10.0, 50.0, Mods::default(), 1, now())
            .taken()
    );
    // A move after the press extends nothing: there is no drag.
    v.pointer_move(&flow, at(&a, (0.0, 0.0), 12).0, 5.0, now());
    assert_eq!(v.selection(&flow), selected);
    assert_eq!(
        v.release(&flow, 10.0, 50.0),
        Outcome::Activated(Target::Control { piece: 9 })
    );
    assert_eq!(v.selection(&flow), selected);
    assert_eq!(v.focused(), Some(Target::Control { piece: 9 }));
    // Released outside the control: nothing is activated.
    v.press(&flow, 10.0, 50.0, Mods::default(), 1, now());
    assert!(!matches!(
        v.release(&flow, 200.0, 50.0),
        Outcome::Activated(_)
    ));
    assert_eq!(v.cursor_at(&flow, 10.0, 50.0), Some(Cursor::Default));
}

#[test]
fn a_disabled_control_is_never_armed() {
    let pieces = [Piece::control(9, Rect::new(0.0, 0.0, 60.0, 24.0)).enabled(false)];
    let flow = Flow::new(1.0, &pieces);
    let mut v = RichView::new();
    assert!(
        v.press(&flow, 10.0, 10.0, Mods::default(), 1, now())
            .taken()
    );
    assert_eq!(v.focused(), None);
    assert!(!matches!(
        v.release(&flow, 10.0, 10.0),
        Outcome::Activated(_)
    ));
    assert!(v.targets(&flow).is_empty());
    v.set_focused(Some(Target::Control { piece: 9 }));
    assert_eq!(
        v.key(&flow, &KeyName::Enter, Mods::default()),
        Outcome::Unused
    );
}

#[test]
fn cancel_drops_the_arm_and_the_drag_and_keeps_the_selection() {
    let (a, spans) = linked("see the docs page now", None, 8..17);
    let pieces = [a.piece(4, 0.0, 0.0).links(&spans)];
    let flow = Flow::new(1.0, &pieces);
    let mut v = RichView::new();
    // A drag still held when the window loses the keyboard.
    let _ = v.press(
        &flow,
        at(&a, (0.0, 0.0), 0).0,
        5.0,
        Mods::default(),
        1,
        now(),
    );
    v.pointer_move(&flow, at(&a, (0.0, 0.0), 5).0, 5.0, now());
    let selected = v.selection(&flow);
    assert!(selected.is_some());
    assert!(v.cancel());
    assert!(!v.cancel(), "nothing left to drop");
    // The move that would have extended the drag, and the release that never came, do nothing.
    v.pointer_move(&flow, at(&a, (0.0, 0.0), 12).0, 5.0, now());
    assert_eq!(v.selection(&flow), selected);
    // An armed link: cancelled, the release that does come activates nothing.
    let (x, y) = mid(&a, (0.0, 0.0), 10);
    v.press(&flow, x, y, Mods::default(), 1, now());
    assert!(v.cancel());
    assert!(!matches!(v.release(&flow, x, y), Outcome::Activated(_)));
}

#[test]
fn enter_and_space_activate_the_focused_target_and_alt_is_refused() {
    let (a, spans) = linked("see the docs page now", None, 8..17);
    let pieces = [
        a.piece(4, 0.0, 0.0).links(&spans),
        Piece::control(9, Rect::new(0.0, 40.0, 60.0, 24.0)),
    ];
    let flow = Flow::new(1.0, &pieces);
    let mut v = RichView::new();
    assert_eq!(
        v.key(&flow, &KeyName::Enter, Mods::default()),
        Outcome::Unused
    );
    let link = Target::Link { piece: 4, id: 77 };
    v.set_focused(Some(link));
    for key in [KeyName::Enter, KeyName::Space] {
        assert_eq!(
            v.key(&flow, &key, Mods::default()),
            Outcome::Activated(link)
        );
        assert_eq!(v.key(&flow, &key, shift()), Outcome::Activated(link));
        assert_eq!(v.key(&flow, &key, ctrl()), Outcome::Unused);
        let alt = Mods {
            alt: true,
            ..Mods::default()
        };
        assert_eq!(v.key(&flow, &key, alt), Outcome::Unused);
    }
    v.set_focused(Some(Target::Control { piece: 9 }));
    assert_eq!(
        v.key(&flow, &KeyName::Enter, Mods::default()),
        Outcome::Activated(Target::Control { piece: 9 })
    );
    // The arrow keys are the caller's: it scrolls its log with them.
    for key in [KeyName::Left, KeyName::Right, KeyName::Up, KeyName::Down] {
        assert_eq!(v.key(&flow, &key, Mods::default()), Outcome::Unused);
    }
    // A target that is not in the flow cannot be activated.
    v.set_focused(Some(Target::Control { piece: 1000 }));
    assert_eq!(
        v.key(&flow, &KeyName::Enter, Mods::default()),
        Outcome::Unused
    );
}

#[test]
fn cursor_is_hand_on_a_link_arrow_on_a_control_and_text_on_text() {
    let (a, spans) = linked("see the docs page now", None, 8..17);
    let pieces = [
        a.piece(4, 0.0, 0.0).links(&spans),
        Piece::control(9, Rect::new(0.0, 40.0, 60.0, 24.0)),
    ];
    let flow = Flow::new(1.0, &pieces);
    let v = RichView::new();
    let (x, y) = mid(&a, (0.0, 0.0), 10);
    assert_eq!(v.cursor_at(&flow, x, y), Some(Cursor::Hand));
    let (x, y) = mid(&a, (0.0, 0.0), 1);
    assert_eq!(v.cursor_at(&flow, x, y), Some(Cursor::Text));
    assert_eq!(v.cursor_at(&flow, 10.0, 50.0), Some(Cursor::Default));
    assert_eq!(v.cursor_at(&flow, 300.0, 300.0), None);
}

#[test]
fn hover_follows_the_pointer_over_links_and_controls() {
    let (a, spans) = linked("see the docs page now", None, 8..17);
    let pieces = [
        a.piece(4, 0.0, 0.0).links(&spans),
        Piece::control(9, Rect::new(0.0, 40.0, 60.0, 24.0)),
    ];
    let flow = Flow::new(1.0, &pieces);
    let mut v = RichView::new();
    let (x, y) = mid(&a, (0.0, 0.0), 10);
    assert_eq!(v.pointer_move(&flow, x, y, now()), Outcome::Redraw);
    assert_eq!(v.hovered(), Some(Target::Link { piece: 4, id: 77 }));
    assert_eq!(v.pointer_move(&flow, x + 0.1, y, now()), Outcome::Unused);
    assert_eq!(v.pointer_move(&flow, 10.0, 50.0, now()), Outcome::Redraw);
    assert_eq!(v.hovered(), Some(Target::Control { piece: 9 }));
    assert!(v.leave());
    assert!(!v.leave());
}

#[test]
fn a_press_on_no_piece_drops_the_selection() {
    let a = Para::new("some text", None, 1.0);
    let pieces = [a.piece(1, 0.0, 0.0)];
    let flow = Flow::new(1.0, &pieces);
    let mut v = RichView::new();
    assert_eq!(
        v.press(&flow, 500.0, 500.0, Mods::default(), 1, now()),
        Outcome::Unused
    );
    drag(&mut v, &flow, at(&a, (0.0, 0.0), 1), at(&a, (0.0, 0.0), 5));
    assert!(v.has_selection());
    assert_eq!(
        v.press(&flow, 500.0, 500.0, Mods::default(), 1, now()),
        Outcome::Redraw
    );
    assert!(!v.has_selection());
}

#[test]
fn context_menu_items_copy_what_is_selected() {
    let a = Para::new("some text", None, 1.0);
    let pieces = [a.piece(1, 0.0, 0.0)];
    let flow = Flow::new(1.0, &pieces);
    let mut v = RichView::new();
    let items = v.context_menu_items(&flow);
    assert!(!items[0].enabled && items[1].enabled);
    drag(&mut v, &flow, at(&a, (0.0, 0.0), 0), at(&a, (0.0, 0.0), 4));
    let items = v.context_menu_items(&flow);
    assert!(items[0].enabled);
    assert_eq!(items[0].id, super::super::Action::Copy("some".to_string()));
    assert_eq!(items[1].id, super::super::Action::SelectAll);
}

#[test]
#[allow(clippy::reversed_empty_ranges)] // a reversed span is the case under test
fn nonsense_input_gives_unused_and_never_panics() {
    let a = Para::new("some text with a link", None, 1.0);
    let spans = [
        Span::new(10..14, 1),
        Span::new(14..10, 2),
        Span::new(5..5, 3),
        Span::new(18..400, 4),
    ];
    let e = Para::new("", None, 1.0);
    let accent = Para::new("caf\u{e9} x", None, 1.0);
    let off_boundary = [Span::new(0..4, 5)];
    let nan_rect = Rect::new(f32::NAN, 0.0, 10.0, f32::INFINITY);
    let pieces = [
        a.piece(1, 0.0, 0.0).links(&spans),
        Piece::text(2, Rect::new(0.0, 30.0, 50.0, 20.0), &e.layout, ""),
        accent.piece(3, 0.0, 60.0).links(&off_boundary),
        Piece::control(4, nan_rect),
        Piece::control(5, Rect::new(0.0, 90.0, 0.0, 0.0)),
        a.piece(6, 0.0, 120.0).in_scroller(404),
    ];
    let scrollers = [
        Scroller::across(1, Rect::new(f32::NAN, 0.0, 10.0, 10.0), f32::NAN),
        Scroller::down(2, Rect::new(0.0, 0.0, 0.0, 0.0), -5.0),
    ];
    let mut v = RichView::new();
    let nonsense = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0e30, 1.0e30];
    for scale in [0.0, -1.0, f32::NAN, f32::INFINITY, 1.0] {
        let flow = Flow::new(scale, &pieces).scrollers(&scrollers);
        for &x in &nonsense {
            for &y in &nonsense {
                v.press(&flow, x, y, Mods::default(), 1, now());
                v.pointer_move(&flow, x, y, now());
                v.release(&flow, x, y);
                v.wheel(&flow, x, y, x, y, true);
                assert_eq!(v.cursor_at(&flow, x, y), None);
            }
        }
        let _ = v.targets(&flow);
        let _ = v.selected_text(&flow);
        let _ = v.selection(&flow);
        let _ = v.context_menu_items(&flow);
        v.key(&flow, &KeyName::Char('a'), ctrl());
        v.key(&flow, &KeyName::Char('c'), ctrl());
    }
    // An empty flow and an empty text.
    let flow = Flow::new(1.0, &[]);
    let mut w = RichView::new();
    assert_eq!(
        w.press(&flow, 1.0, 1.0, Mods::default(), 1, now()),
        Outcome::Unused
    );
    assert_eq!(w.pointer_move(&flow, 1.0, 1.0, now()), Outcome::Unused);
    assert_eq!(w.release(&flow, 1.0, 1.0), Outcome::Unused);
    assert!(w.targets(&flow).is_empty());
    assert_eq!(w.selected_text(&flow), "");
    assert_eq!(w.key(&flow, &KeyName::Char('a'), ctrl()), Outcome::Unused);
    let empty = [Piece::text(
        1,
        Rect::new(0.0, 0.0, 50.0, 20.0),
        &e.layout,
        "",
    )];
    let flow = Flow::new(1.0, &empty);
    for clicks in [1, 2, 3, 9] {
        w.press(&flow, 5.0, 5.0, Mods::default(), clicks, now());
        w.release(&flow, 5.0, 5.0);
    }
    assert_eq!(w.selected_text(&flow), "");
    // Scrollers that fit or are nonsense take nothing from the wheel.
    let flow = Flow::new(1.0, &empty).scrollers(&scrollers);
    assert_eq!(w.wheel(&flow, 1.0, 1.0, 3.0, 4.0, false).rest, (3.0, 4.0));
    // set_offset with a number that is not one changes nothing.
    w.set_offset(5, f32::NAN);
    assert_eq!(w.offset(5), 0.0);
    w.set_offset(5, -4.0);
    assert_eq!(w.offset(5), 0.0);
}

#[test]
fn link_jitter_under_four_logical_pixels_still_activates() {
    for scale in SCALES {
        let p = Para::new("a linked phrase", None, scale);
        let spans = [Span::new(2..8, 4)];
        let pieces = [p.piece(1, 0.0, 0.0).links(&spans)];
        let flow = Flow::new(scale, &pieces);
        let mut v = RichView::new();
        let (before, y) = p.at(3);
        let (edge, _) = p.at(4);
        let x = (before + edge) / 2.0 - 1.0;
        v.press(&flow, x, y, Mods::default(), 1, now());
        v.pointer_move(&flow, x + 3.0, y, now());
        assert_eq!(
            v.release(&flow, x + 3.0, y),
            Outcome::Activated(Target::Link { piece: 1, id: 4 })
        );
        v.press(&flow, x, y, Mods::default(), 1, now());
        v.pointer_move(&flow, x + 5.0, y, now());
        v.pointer_move(&flow, x, y, now());
        assert!(!matches!(v.release(&flow, x, y), Outcome::Activated(_)));
    }
}

#[test]
fn dragging_a_multiple_click_extends_whole_units_and_handles_release() {
    let p = Para::new("alpha beta gamma\ndelta epsilon", Some(300.0), 1.0);
    let pieces = [p.piece(7, 0.0, 0.0)];
    let flow = Flow::new(1.0, &pieces);
    let mut v = RichView::new();
    let a = p.mid(7);
    let b = p.mid(13);
    v.press(&flow, a.0, a.1, Mods::default(), 2, now());
    v.pointer_move(&flow, b.0, b.1, now());
    assert_eq!(v.selected_text(&flow), "beta gamma");
    assert!(v.release(&flow, b.0, b.1).taken());
    let before = p.mid(2);
    v.press(&flow, a.0, a.1, Mods::default(), 2, now());
    v.pointer_move(&flow, before.0, before.1, now());
    assert_eq!(v.selected_text(&flow), "alpha beta");
    assert!(v.release(&flow, before.0, before.1).taken());
    let b = p.mid(20);
    v.press(&flow, a.0, a.1, Mods::default(), 3, now());
    v.pointer_move(&flow, b.0, b.1, now());
    assert_eq!(v.selected_text(&flow), "alpha beta gamma\ndelta epsilon");
    assert!(v.release(&flow, b.0, b.1).taken());
}

#[test]
fn review_followup_a_link_moved_after_press_does_not_activate() {
    let p = Para::new("a linked phrase", None, 1.0);
    let spans = [Span::new(2..8, 4)];
    let initial = [p.piece(1, 0.0, 0.0).links(&spans)];
    let moved = [p.piece(1, 100.0, 0.0).links(&spans)];
    let mut view = RichView::new();
    let (x, y) = p.mid(4);
    view.press(&Flow::new(1.0, &initial), x, y, Mods::default(), 1, now());
    assert!(!matches!(
        view.release(&Flow::new(1.0, &moved), x, y),
        Outcome::Activated(_)
    ));
}
