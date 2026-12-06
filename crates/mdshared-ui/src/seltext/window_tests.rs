//! TK-27 regression tests. Each test exercises the public entry points, including the timing
//! test, which can be run with request_line_release_timings -- --ignored --nocapture.

use super::*;
use crate::anim::{Animator, Clock, ManualClock};
use crate::gfx::{Gfx, layout_lines};
use crate::scroll::SmoothScroll;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;
use std::cell::RefCell;
use unicode_segmentation::UnicodeSegmentation;

const CAP: usize = 4096;
const REQUEST_CAP: usize = 2_097_152;
const SIZE: f32 = 13.0;
const WIDTH: f32 = 700.0;
const VIEW: f64 = 800.0;

#[derive(Default)]
pub(crate) struct Work {
    pub lookups: Vec<usize>,
    pub misses: Vec<usize>,
    pub windows: Vec<Range<usize>>,
    pub indexed: usize,
    pub visits: usize,
    pub measurements: usize,
    pub stops: usize,
    pub edge_table: usize,
    pub logical_scan: usize,
}

thread_local! {
    static WORK: RefCell<Option<Work>> = const { RefCell::new(None) };
}

pub(crate) fn record(f: impl FnOnce(&mut Work)) {
    WORK.with_borrow_mut(|slot| {
        if let Some(work) = slot {
            f(work);
        }
    });
}

pub(crate) fn lookup(bytes: usize) {
    record(|work| work.lookups.push(bytes));
}

pub(crate) fn miss(bytes: usize) {
    record(|work| work.misses.push(bytes));
}

fn start() {
    WORK.with_borrow_mut(|slot| *slot = Some(Work::default()));
}

fn take() -> Work {
    WORK.with_borrow_mut(|slot| slot.take().unwrap())
}

fn model(text: &str) -> SelectableText {
    let mut model = SelectableText::new().with_windowed_wrap();
    model.set_text(text);
    model
}

fn request(n: usize, rich: bool, seed: usize) -> String {
    let mut s = if rich {
        format!(r#"{{"id":{seed},"items":["#)
    } else {
        format!(r#"{{"id":{seed},"token":""#)
    };
    let end = if rich { r#"""]}"# } else { r#""}"# };
    for i in 0.. {
        if rich {
            let part = format!(r#"{{"key":{i},"value":"entry {seed}:{i}\\n"}}, "#);
            if s.len() + part.len() + end.len() > n {
                break;
            }
            s += &part;
        } else {
            let part = format!("{:016x}{:016x}", i ^ seed, i * 13 + seed);
            if s.len() + part.len() + end.len() > n {
                break;
            }
            s += &part;
        }
    }
    let start = s.len();
    s.extend(std::iter::repeat_n(
        if rich { ' ' } else { 'x' },
        n - start - end.len(),
    ));
    s + end
}

struct Rig {
    bitmap: Bitmap,
    gfx: Gfx,
    scale: f32,
    width: f32,
    face: Face,
    size: f32,
}

impl Rig {
    fn new(scale: f32) -> Self {
        Self {
            bitmap: Bitmap::new((WIDTH * scale) as u32, (VIEW as f32 * scale) as u32),
            gfx: Gfx::new(),
            scale,
            width: WIDTH,
            face: Face::Mono,
            size: SIZE,
        }
    }

    fn paint(&mut self) -> Painter<'_> {
        Painter::new(&mut self.bitmap, &mut self.gfx, self.scale)
    }

    fn frame(&mut self, long: &mut LongText, m: &SelectableText, top: f64, view: f64) -> Frame {
        let (width, face, size) = (self.width, self.face, self.size);
        long.frame(&mut self.paint(), &LIGHT, width, face, size, m, top, view)
    }

    fn draw(
        &mut self,
        long: &mut LongText,
        m: &SelectableText,
        f: Frame,
        pal: &Palette,
        focused: bool,
    ) {
        let (width, face, size) = (self.width, self.face, self.size);
        let mut p = self.paint();
        p.fill(Rect::new(0.0, 0.0, WIDTH, VIEW as f32), pal.page);
        long.draw(
            &mut p,
            pal,
            Rect::new(0.0, -f.top as f32, width, f.height as f32),
            face,
            size,
            m,
            focused,
        );
    }

    fn draw_clipped(&mut self, long: &mut LongText, m: &SelectableText, f: Frame, height: f32) {
        let (width, face, size) = (self.width, self.face, self.size);
        let mut p = self.paint();
        let clip = p.clip(Rect::new(0.0, 0.0, width, height));
        long.draw(
            &mut p,
            &LIGHT,
            Rect::new(0.0, -f.top as f32, width, f.height as f32),
            face,
            size,
            m,
            true,
        );
        p.restore(clip);
    }

    fn near(&mut self, long: &mut LongText, m: &SelectableText, y: f32) -> Vec<Line> {
        let (width, face, size) = (self.width, self.face, self.size);
        long.lines_at(&mut self.paint(), &LIGHT, width, face, size, m, y)
    }

    fn caret(&mut self, long: &mut LongText, m: &SelectableText) -> Rect {
        let (width, face, size) = (self.width, self.face, self.size);
        long.caret_rect(&mut self.paint(), &LIGHT, width, face, size, m)
            .unwrap()
    }

    fn key(&mut self, long: &mut LongText, m: &mut SelectableText, key: KeyName, mods: Mods) {
        let (width, face, size) = (self.width, self.face, self.size);
        let lines = long.lines_at_caret(&mut self.paint(), &LIGHT, width, face, size, m);
        m.set_lines(&lines);
        m.key(&key, mods);
    }

    fn exact(&mut self, long: &mut LongText, m: &SelectableText) -> f64 {
        let (width, face, size) = (self.width, self.face, self.size);
        long.exact_height(&mut self.paint(), &LIGHT, width, face, size, m)
    }
}

fn ctrl() -> Mods {
    Mods {
        ctrl: true,
        ..Mods::default()
    }
}

fn shift() -> Mods {
    Mods {
        shift: true,
        ..Mods::default()
    }
}

/// A small, exhaustive reference: list all candidate grapheme ends for each logical line,
/// then look back through that list to choose each window. The production index must do its
/// work in one pass and cannot keep the complete list.
fn reference(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut graphemes = Vec::new();
    for (at, grapheme) in text.grapheme_indices(true) {
        let end = at + grapheme.len();
        graphemes.push(at..end);
        if !grapheme.chars().any(is_break) && end < text.len() {
            continue;
        }
        if content_end(text, start..end) - start > WHOLE_TEXT_LIMIT {
            let mut from = start;
            while from < end {
                let last = graphemes
                    .iter()
                    .rfind(|g| g.start >= from && g.end <= from + CAP);
                if let Some(last) = last {
                    let cut = graphemes.iter().rev().find(|g| {
                        g.end <= last.end
                            && g.end > from
                            && g.end + 256 >= from + CAP
                            && text.as_bytes().get(g.end - 1).is_some_and(|b| {
                                b.is_ascii_whitespace() || matches!(b, b',' | b']' | b'}')
                            })
                    });
                    let mut to = if last.end == end {
                        end
                    } else {
                        cut.unwrap_or(last).end
                    };
                    if to < end
                        && content_end(text, to..end) == to
                        && let Some(prior) = graphemes.iter().find(|g| g.end == to)
                        && prior.start > from
                    {
                        to = prior.start;
                    }
                    out.push(from..to);
                    from = to;
                } else {
                    let giant = graphemes.iter().find(|g| g.start == from).unwrap();
                    while from < giant.end {
                        let mut to = (from + CAP).min(giant.end);
                        while !text.is_char_boundary(to) {
                            to -= 1;
                        }
                        out.push(from..to);
                        from = to;
                    }
                }
            }
        } else {
            out.push(start..end);
        }
        start = end;
        graphemes.clear();
    }
    out
}

fn exhausted(r: &mut Rig, text: &str) -> Work {
    start();
    r.exact(&mut LongText::new(), &model(text));
    take()
}

fn bounded(work: &Work) {
    assert!(!work.lookups.is_empty());
    let largest = *work.lookups.iter().max().unwrap();
    assert!(
        largest <= CAP,
        "submitted {largest} bytes to the layout cache"
    );
    assert!(work.misses.iter().all(|&n| n <= CAP));
}

fn distinct(work: &Work) -> Vec<Range<usize>> {
    let mut windows = work.windows.clone();
    windows.sort_by_key(|range| range.start);
    windows.dedup();
    windows
}

fn frame_bound(work: &Work) {
    bounded(work);
    let windows = distinct(work);
    let bytes: usize = windows.iter().map(Range::len).sum();
    assert!(!windows.is_empty() && bytes <= 32 * 1024, "{bytes} bytes");
    assert_eq!(work.stops, 0);
}

fn eager(r: &mut Rig, text: &str) -> (Vec<Line>, f64) {
    let mut out = Vec::new();
    let mut y = 0.0_f64;
    let scale = f64::from(r.scale);
    for range in reference(text) {
        let piece = &text[range.clone()];
        let layout = r.gfx.block_layout(
            r.face,
            r.scale * r.size,
            [0; 3],
            (r.width * r.scale).max(1.0),
            piece,
            Wrap::Anywhere,
        );
        let mut rows = layout_lines(&layout, piece, r.scale);
        if range.end < text.len()
            && rows.len() > 1
            && rows.last().unwrap().range.start == piece.len()
        {
            rows.pop();
        }
        let height: f64 = layout
            .lines()
            .take(rows.len())
            .map(|row| f64::from(row.metrics().line_height))
            .sum();
        for row in &mut rows {
            row.range = row.range.start + range.start..row.range.end + range.start;
            row.y += (y.round() / scale) as f32;
        }
        out.extend(rows);
        y += height;
    }
    (out, y / scale)
}

fn legacy(r: &mut Rig, pal: &Palette, area: Rect, m: &SelectableText, focused: bool) {
    let (face, size, scale) = (r.face, r.size, r.scale);
    let mut p = r.paint();
    if m.text.len() <= WHOLE_TEXT_LIMIT {
        draw(&mut p, pal, area, face, size, m, focused);
        return;
    }
    let clip = p.clip(area);
    let mut start = 0;
    let mut y = 0.0_f64;
    let breaks = m.text.grapheme_indices(true).filter_map(|(at, g)| {
        (g.chars().any(is_break) && at + g.len() < m.text.len()).then_some(at + g.len())
    });
    for end in breaks.chain([m.text.len()]) {
        let piece = &m.text[start..end];
        let layout = p.gfx.block_layout(
            face,
            size * p.scale,
            [0; 3],
            area.w * p.scale,
            piece,
            m.wrap,
        );
        let top = ((area.y * p.scale).round() + y.round() as f32) / p.scale;
        if top > VIEW as f32 + 1.0 {
            break;
        }
        let left = (area.x * p.scale).round();
        let mut rows = layout_lines(&layout, piece, p.scale);
        if end < m.text.len() && rows.len() > 1 && rows.last().unwrap().range.start == piece.len() {
            rows.pop();
        }
        if focused && m.selection().start < end && m.selection().end > start {
            for row in &mut rows {
                row.range = row.range.start + start..row.range.end + start;
            }
            highlight(&mut p, pal, (left, top * scale), &rows, face, size, m);
        }
        p.draw_layout_tinted(&layout, left / scale, top, pal.text);
        y += layout
            .lines()
            .take(rows.len())
            .map(|row| f64::from(row.metrics().line_height))
            .sum::<f64>();
        start = end;
    }
    p.restore(clip);
}

#[test]
fn only_an_opted_in_oversized_line_uses_windows_and_legacy_pixels_match() {
    for n in [WHOLE_TEXT_LIMIT - 1, WHOLE_TEXT_LIMIT, WHOLE_TEXT_LIMIT + 1] {
        let text = "x".repeat(n);
        for (opted, wrap) in [
            (false, Wrap::Words),
            (false, Wrap::Anywhere),
            (true, Wrap::Words),
            (true, Wrap::Anywhere),
        ] {
            let mut m = SelectableText::new();
            m.set_text(&text);
            if opted {
                m = m.with_windowed_wrap();
            }
            m.set_wrap(wrap);
            let mut r = Rig::new(1.0);
            start();
            r.frame(&mut LongText::new(), &m, 0.0, VIEW);
            let work = take();
            if opted && wrap == Wrap::Anywhere && n > WHOLE_TEXT_LIMIT {
                bounded(&work);
            } else {
                assert!(work.lookups.contains(&n));
            }
        }
    }
    let ordinary = format!("{}\n", "x".repeat(CAP + 34)).repeat(4);
    start();
    Rig::new(1.0).frame(&mut LongText::new(), &model(&ordinary), 0.0, VIEW);
    let work = take();
    assert!(work.windows.is_empty() && work.lookups.contains(&(CAP + 35)));
    let texts = [
        "short café\nnext".to_owned(),
        "longer lines with several words to wrap\r\n".repeat(420),
        "unbroken".repeat(2200),
    ];
    for scale in [1.0, 1.5] {
        for text in &texts {
            let mut m = SelectableText::new().with_wrap(Wrap::Anywhere);
            m.set_text(text);
            m.select_all();
            let (mut old, mut new) = (Rig::new(scale), Rig::new(scale));
            let mut long = LongText::new();
            let area = Rect::new(8.25, 13.5, 350.0, 100_000.0);
            for pal in [&LIGHT, &DARK] {
                for focused in [false, true] {
                    old.paint()
                        .fill(Rect::new(0.0, 0.0, WIDTH, VIEW as f32), pal.page);
                    new.paint()
                        .fill(Rect::new(0.0, 0.0, WIDTH, VIEW as f32), pal.page);
                    legacy(&mut old, pal, area, &m, focused);
                    long.draw(&mut new.paint(), pal, area, Face::Mono, SIZE, &m, focused);
                    assert_eq!(old.bitmap.pixels, new.bitmap.pixels);
                }
            }
        }
    }
}

#[test]
fn window_ranges_partition_the_source_and_bound_every_break_search() {
    let mut text = String::new();
    let mut seed = 92_u32;
    for kind in [
        "𐐀",
        "e\u{301}",
        "🇹🇷",
        "👩\u{200d}🔧",
        "\r\n",
        "\r",
        "\n",
        "\u{2028}",
        "\u{2029}",
    ] {
        text += &"x".repeat(CAP * 4);
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        text += &"x".repeat(CAP - 22 - (seed % 70) as usize);
        text += ",]";
        text += &"y".repeat(17 + (seed % 70) as usize);
        text += kind;
        text += &"z".repeat(43);
        text += "\n";
    }
    text += &"k".repeat(CAP * 5);
    text += "\r\n";
    let work = exhausted(&mut Rig::new(1.0), &text);
    bounded(&work);
    assert_eq!(distinct(&work), reference(&text));
    assert_eq!(work.indexed, 1);
    assert_eq!(work.visits, text.len());
}

#[test]
fn a_cold_seek_shapes_only_the_destination_and_its_view_margin() {
    for rich in [false, true] {
        let text = request(REQUEST_CAP, rich, 3);
        let m = model(&text);
        let mut long = LongText::new();
        let mut rig = Rig::new(1.0);
        let mut height = 0.0;
        for part in [0.0, 0.50, 1.0] {
            start();
            let f = rig.frame(
                &mut long,
                &m,
                (height * part - VIEW * f64::from(part == 1.0)).max(0.0),
                VIEW,
            );
            rig.draw(&mut long, &m, f, &LIGHT, true);
            let work = take();
            frame_bound(&work);
            let windows = distinct(&work);
            assert_eq!(windows[0].start == 0, part == 0.0);
            if part == 1.0 {
                assert_eq!(windows.last().unwrap().end, text.len());
            }
            height = f.height;
        }
        let mut m = m;
        m.caret = text.len() / 4;
        start();
        let rect = rig.caret(&mut long, &m);
        let work = take();
        bounded(&work);
        assert!(rect.y > 0.0 && work.stops <= CAP * 2);
        assert!(
            distinct(&work)
                .iter()
                .all(|w| w.start.abs_diff(m.caret) <= CAP * 2)
        );
    }
}

#[test]
fn wheeling_up_from_the_end_keeps_travelling_after_a_window_height_correction() {
    let m = model(&request(64 * 1024, false, 7));
    let mut rig = Rig::new(1.0);
    let mut long = LongText::new();
    let mut anim = Animator::new();
    let mut scroll = SmoothScroll::new();
    let clock = ManualClock::new();
    let view = 180.0;
    let id = "request";
    let estimate = rig.frame(&mut long, &m, 0.0, 0.0);

    scroll.jump_to(estimate.height - view, estimate.height, view);
    anim.begin_frame(clock.now());
    let asked = scroll.offset_f64(&mut anim, id, estimate.height, view);
    let mut layout = rig.frame(&mut long, &m, asked, view);
    scroll.jump_to(layout.top, layout.height, view);
    anim.end_frame();
    clock.advance_ms(16);
    anim.begin_frame(clock.now());
    assert_eq!(
        scroll.offset_f64(&mut anim, id, layout.height, view),
        layout.top
    );
    anim.end_frame();

    let notches = 8;
    let step = -120.0;
    let mut expected = layout.top + f64::from(notches) * step;
    for _ in 0..notches {
        assert!(scroll.scroll_by(step, layout.height, view));
    }

    let mut saw_correction = false;
    for _ in 0..60 {
        clock.advance_ms(16);
        anim.begin_frame(clock.now());
        let asked = scroll.offset_f64(&mut anim, id, layout.height, view);
        layout = rig.frame(&mut long, &m, asked, view);
        let delta = layout.top - asked;
        if delta.abs() > 1e-8 {
            expected += delta;
            saw_correction |= delta.abs() > 1.0 && !scroll.at_rest(&anim, id);
            scroll.shift_by(&mut anim, id, delta);
        }
        if anim.end_frame().is_none() {
            break;
        }
    }
    assert!(
        saw_correction,
        "a window above the view must be measured during the glide"
    );
    assert!(scroll.at_rest(&anim, id));
    assert!(
        (layout.top - expected).abs() < 1e-8,
        "{} vs {expected}",
        layout.top
    );
}

#[test]
fn painting_and_hits_use_the_same_source_rows_after_a_height_correction() {
    let text = "q".repeat(CAP * 8);
    let mut m = model(&text);
    let mut r = Rig::new(1.5);
    let (rows, _) = eager(&mut r, &text);
    let seam = rows
        .iter()
        .position(|row| row.range.start == CAP * 4)
        .unwrap();
    m.caret = CAP * 4 + 2;
    m.anchor = CAP * 4 - 2;
    let mut long = LongText::new();
    r.exact(&mut long, &m);
    let rect = r.caret(&mut long, &m);
    let f = r.frame(&mut long, &m, f64::from(rect.y) - 28.0, 55.0);
    r.draw(&mut long, &m, f, &LIGHT, true);
    let painted = r.bitmap.pixels.clone();
    r.draw(&mut long, &m, f, &LIGHT, false);
    for want in &rows[seam - 1..=seam] {
        let y = want.y + 1.0;
        let got = r.near(&mut long, &m, y);
        let row = got.iter().find(|row| y < row.y + row.height).unwrap();
        assert_eq!(row, want);
        let x0 = x_of(want, &text, m.anchor.max(want.range.start));
        let x1 = x_of(want, &text, m.caret.min(want.range.end));
        let (left, right) = (
            (x0 * r.scale).round() as usize,
            (x1 * r.scale).round() as usize,
        );
        let canvas_y = ((want.y - f.top as f32) * r.scale).round() as usize + 1;
        let row_pixel = canvas_y * r.bitmap.width as usize;
        assert!(left < right);
        for x in 0..(right + 2).min(r.bitmap.width as usize) {
            let i = (row_pixel + x) * 4;
            assert_eq!(
                painted[i..i + 4] != r.bitmap.pixels[i..i + 4],
                (left..right).contains(&x)
            );
        }
    }

    // A narrow clip deep inside one window leaves the previous window at its estimate.
    let mut cold = LongText::new();
    let estimate = r.frame(&mut cold, &m, 0.0, 0.0);
    start();
    let f = r.frame(&mut cold, &m, estimate.height / 2.0 + 190.0, 20.0);
    r.draw_clipped(&mut cold, &m, f, 20.0);
    let windows = distinct(&take());
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0], CAP * 4..CAP * 5);
    let y = f.top as f32 + 2.0;
    let got = r.near(&mut cold, &m, y);
    let row = got.iter().find(|row| y < row.y + row.height).unwrap();
    let drawn_byte = row.range.start;
    let x = row.stops[0];
    m.press(&got, x, y, Mods::default(), 1);
    assert_eq!(m.caret, drawn_byte);
    let g = r.frame(&mut cold, &m, f.top, 20.0);
    assert!((g.top - f.top).abs() > 1.0);
    r.draw_clipped(&mut cold, &m, g, 20.0);
    let corrected_y = g.top as f32 + 2.0;
    let got = r.near(&mut cold, &m, corrected_y);
    m.press(&got, x, corrected_y, Mods::default(), 1);
    assert_eq!(m.caret, drawn_byte);
}

#[test]
fn keys_keep_both_sides_of_a_window_seam_reachable() {
    let text = "c".repeat(CAP * 6);
    let mut m = model(&text);
    let mut r = Rig::new(1.0);
    let (rows, _) = eager(&mut r, &text);
    let mut long = LongText::new();
    for seam in [CAP, CAP * 3] {
        let previous = rows.iter().find(|l| l.range.end == seam).unwrap();
        let next = rows.iter().find(|l| l.range.start == seam).unwrap();
        m.caret = seam - 1;
        m.anchor = m.caret;
        m.upstream = false;
        start();
        r.key(&mut long, &mut m, KeyName::End, shift());
        let work = take();
        assert_eq!(m.caret(), (seam, seam - 1));
        assert_eq!(work.logical_scan, 0);
        assert!(m.upstream);
        assert_eq!(r.caret(&mut long, &m).x, *previous.stops.last().unwrap());
        r.key(&mut long, &mut m, KeyName::Down, shift());
        assert!((seam..=next.range.end).contains(&m.caret));
        let x = m.goal_x;
        r.key(&mut long, &mut m, KeyName::Up, shift());
        assert_eq!(m.goal_x, x);
        assert_eq!(m.anchor, seam - 1);
        r.key(&mut long, &mut m, KeyName::Home, Mods::default());
        assert_eq!(m.caret, previous.range.start);
        m.caret = seam - 1;
        m.anchor = m.caret;
        r.key(&mut long, &mut m, KeyName::Right, Mods::default());
        assert_eq!(m.caret(), (seam, seam));
        assert!(!m.upstream);
        assert_eq!(r.caret(&mut long, &m).x, next.stops[0]);
        r.key(&mut long, &mut m, KeyName::Left, shift());
        assert_eq!(m.caret(), (seam - 1, seam));
    }
    r.key(&mut long, &mut m, KeyName::Home, ctrl());
    assert_eq!(m.caret(), (0, 0));
    r.key(
        &mut long,
        &mut m,
        KeyName::End,
        Mods {
            shift: true,
            ..ctrl()
        },
    );
    assert_eq!(m.caret(), (text.len(), 0));
}

#[test]
fn a_selection_crosses_unseen_windows_and_copies_the_original_bytes() {
    let text = request(REQUEST_CAP, false, 42);
    let mut m = model(&text);
    let mut r = Rig::new(1.0);
    let mut long = LongText::new();
    // Query only the selection endpoints.
    start();
    let a = r.near(&mut long, &m, 0.0);
    let b = r.near(&mut long, &m, f32::INFINITY);
    for (from, to) in [(&a, &b), (&b, &a)] {
        let y = from[0].y;
        m.press(from, 0.0, y, Mods::default(), 1);
        let anchor = m.caret;
        let y = to[0].y;
        m.drag(to, 0.0, y);
        let expected = anchor.min(to[0].range.start)..anchor.max(to[0].range.start);
        assert_eq!(m.selection(), expected);
        assert_eq!(m.selected_text(), &text[expected]);
        m.release();
        m.press(to, 1.0, y, shift(), 1);
        assert_eq!(m.anchor, anchor);
    }
    let word = text.find(r#""token":""#).unwrap() + r#""token":""#.len();
    let y = b
        .iter()
        .rev()
        .find(|row| row.range.start < text.len() - 2)
        .unwrap()
        .y
        + 1.0;
    m.press(&b, 0.0, y, Mods::default(), 2);
    assert_eq!(m.selection(), word..text.len() - 2);
    let work = take();
    assert_eq!(
        work.edge_table, 0,
        "double-click used a dense request-sized edge table"
    );
    bounded(&work);
    assert!(
        distinct(&work)
            .iter()
            .all(|w| w.start < CAP * 2 || w.end > text.len() - CAP * 2)
    );
    m.press(&b, 8.0, y, Mods::default(), 3);
    assert_eq!(m.selection(), 0..text.len());
    m.key(&KeyName::Char('a'), ctrl());
    assert_eq!(m.key(&KeyName::Char('c'), ctrl()), Some(Action::Copy(text)));
}

#[test]
fn a_token_with_no_breaks_and_one_oversized_grapheme_both_make_progress() {
    let token = request(REQUEST_CAP, false, 8);
    let mut r = Rig::new(1.0);
    r.width = 1.0;
    start();
    let g = r.frame(&mut LongText::new(), &model(&token), 0.0, 10.0);
    bounded(&take());
    assert!(g.height.is_finite());
    let prefix = "prefix ".repeat(1100);
    let giant = format!("a{}", "\u{301}".repeat(CAP + 41));
    let end = prefix.len() + giant.len();
    let text = format!("{prefix}{giant} suffix \u{0301}{}", "z".repeat(CAP));
    let work = exhausted(&mut r, &text);
    bounded(&work);
    assert_eq!(distinct(&work), reference(&text));
    let mut m = model(&text);
    let mut long = LongText::new();
    m.caret = prefix.len();
    m.anchor = m.caret;
    r.key(&mut long, &mut m, KeyName::Right, shift());
    assert_eq!(m.caret(), (end, prefix.len()));
    assert_eq!(m.selected_text(), giant);
    assert!(r.caret(&mut long, &m).y.is_finite());
    r.key(&mut long, &mut m, KeyName::Left, shift());
    assert_eq!(m.caret(), (prefix.len(), prefix.len()));
    assert_eq!(m.key(&KeyName::Char('c'), ctrl()), None);
}

fn bidi_text() -> String {
    let first = "אבג12مرحبا\u{200f}!";
    format!(
        "{}{first}abc אבג 12 مرحبا!\u{200e} [def] {}\u{200f}שלום abc {}",
        "x".repeat(CAP - first.len()),
        "z".repeat(CAP - 70),
        "q".repeat(CAP * 3)
    )
}

/// Independent visual intervals from the positioned clusters of a window, in device px.
fn intervals(
    layout: &parley::Layout<crate::gfx::Brush>,
    selected: Range<usize>,
) -> Vec<(f32, f32)> {
    let row = layout.get(0).unwrap();
    let mut out: Vec<(f32, f32)> = Vec::new();
    for item in row.items() {
        if let parley::PositionedLayoutItem::GlyphRun(run) = item {
            let mut x = run.offset();
            for cluster in run.run().visual_clusters() {
                let next = x + cluster.advance();
                let bytes = cluster.text_range();
                if next > x && selected.start < bytes.end && selected.end > bytes.start {
                    if let Some(last) = out.last_mut().filter(|last| last.1 == x) {
                        last.1 = next;
                    } else {
                        out.push((x, next));
                    }
                }
                x = next;
            }
        }
    }
    out
}

#[test]
fn a_mixed_direction_selection_paints_only_its_visual_clusters() {
    let text = bidi_text();
    let mut m = model(&text);
    let mut r = Rig::new(1.0);
    let range = reference(&text)[1].clone();
    let layout = r.gfx.block_layout(
        Face::Mono,
        SIZE,
        [0; 3],
        WIDTH,
        &text[range.clone()],
        Wrap::Anywhere,
    );
    let (selected, spans) = (0.."abc אבג 12 مرحبا".len())
        .filter(|&end| text.is_char_boundary(range.start + end))
        .map(|end| (end, intervals(&layout, 0..end)))
        .find(|(_, spans)| spans.len() > 1 && spans[1].0 - spans[0].1 > 3.0)
        .unwrap();
    m.anchor = range.start;
    m.caret = range.start + selected;
    let mut long = LongText::new();
    let y = r.caret(&mut long, &m).y;
    let f = r.frame(&mut long, &m, f64::from(y), VIEW);
    r.draw(&mut long, &m, f, &LIGHT, true);
    let screen_y = (r.caret(&mut long, &m).y - f.top as f32).round().max(0.0) as usize;
    let painted = r.bitmap.pixels.clone();
    r.draw(&mut long, &m, f, &LIGHT, false);
    for x in 0..(spans.last().unwrap().1.ceil() as usize + 2) {
        let inside = spans
            .iter()
            .any(|&(a, b)| a.round() <= x as f32 && (x as f32) < b.round());
        let i = (screen_y * WIDTH as usize + x) * 4;
        assert_eq!(
            painted[i..i + 4] != r.bitmap.pixels[i..i + 4],
            inside,
            "x={x}, spans={spans:?}"
        );
    }
    let y = r.caret(&mut long, &m).y;
    let segment = layout.get(0).unwrap();
    let mid = (spans[1].0 + spans[1].1) / 2.0;
    let (cluster, side) =
        parley::Cluster::from_point(&layout, mid, segment.metrics().baseline).unwrap();
    let expected = match (cluster.is_rtl(), side) {
        (false, parley::ClusterSide::Left) | (true, parley::ClusterSide::Right) => {
            cluster.text_range().start
        }
        _ => cluster.text_range().end,
    };
    let got = r.near(&mut long, &m, y + 1.0);
    m.press(&got, mid, y + 1.0, Mods::default(), 1);
    assert_eq!(m.caret, range.start + expected);
    r.key(&mut long, &mut m, KeyName::Right, shift());
    assert!(m.caret > m.anchor);
    assert_eq!(
        m.key(&KeyName::Char('c'), ctrl()),
        Some(Action::Copy(text[m.selection()].to_owned()))
    );
}

#[test]
fn resize_scale_and_equal_length_replacement_invalidate_the_right_state() {
    let text = request(REQUEST_CAP, true, 41);
    let mut m = model(&text);
    let mut r = Rig::new(1.0);
    let mut long = LongText::new();
    let f = r.frame(&mut long, &m, 0.0, VIEW);
    let mut f = r.frame(&mut long, &m, f.height * 0.6, VIEW);
    r.draw(&mut long, &m, f, &LIGHT, false);
    let row = r.near(&mut long, &m, f.top as f32 + 1.0);
    m.anchor = row[0].range.start;
    m.caret = m.anchor + CAP * 2;
    for (width, scale, face, size) in [
        (525.0, 1.0, Face::Mono, SIZE),
        (525.0, 1.5, Face::Mono, SIZE),
        (525.0, 1.5, Face::Ui, SIZE),
        (525.0, 1.5, Face::Ui, 16.0),
    ] {
        let row_before = r.near(&mut long, &m, f.top as f32 + 1.0);
        let byte = row_before
            .iter()
            .find(|l| f.top as f32 + 1.0 < l.y + l.height)
            .unwrap()
            .range
            .start;
        (r.width, r.scale, r.face, r.size) = (width, scale, face, size);
        if scale == 1.5 {
            r.bitmap = Bitmap::new((WIDTH * scale) as u32, (VIEW as f32 * scale) as u32);
        }
        start();
        f = r.frame(&mut long, &m, f.top, VIEW);
        let work = take();
        frame_bound(&work);
        assert_eq!(work.indexed, 0);
        r.draw(&mut long, &m, f, &LIGHT, false);
        let row_after = r.near(&mut long, &m, f.top as f32 + 1.0);
        assert!(
            row_after.iter().any(|row| row.range.contains(&byte)),
            "anchor {byte}, width {width}, scale {scale}, face {face:?}, size {size}, rows {:?}",
            row_after
                .iter()
                .map(|r| r.range.clone())
                .collect::<Vec<_>>()
        );
        assert_eq!(m.selection().len(), CAP * 2);
    }
    start();
    r.gfx = Gfx::new();
    f = r.frame(&mut long, &m, f.top, VIEW);
    assert!(take().measurements > 0);
    start();
    r.draw(&mut long, &m, f, &DARK, false);
    assert_eq!(take().measurements, 0);
    m.set_wrap(Wrap::Words);
    let g = r.frame(&mut long, &m, f.top, VIEW);
    assert_eq!(long.shaped_paragraphs(), 1);
    m.set_wrap(Wrap::Anywhere);
    start();
    r.frame(&mut long, &m, g.top, VIEW);
    assert_eq!(take().indexed, 0);
    let replacement = "x".repeat(text.len());
    m.set_text(&replacement);
    start();
    r.frame(&mut long, &m, 0.0, VIEW);
    let work = take();
    assert_eq!(work.indexed, 1);
    assert_eq!(distinct(&work)[0], 0..CAP);
    assert_eq!(m.caret(), (0, 0));
}

#[test]
fn exact_height_matches_the_sum_of_windows_and_only_explicit_measurement_visits_them_all() {
    let text = format!("{}\r\n\none\r\r\nlast\u{2029}", "a".repeat(CAP * 9 + 43));
    let mut r = Rig::new(1.5);
    let m = model(&text);
    let mut long = LongText::new();
    let f = r.frame(&mut long, &m, 0.0, VIEW);
    assert_eq!((long.paragraphs(), long.shaped_paragraphs()), (5, 0));
    start();
    let h = r.exact(&mut long, &m);
    bounded(&take());
    assert_eq!(long.shaped_paragraphs(), 5);
    let (rows, want) = eager(&mut r, &text);
    assert!((h - want).abs() < 0.001);
    assert_eq!(
        rows.iter()
            .filter(|row| row.range == (text.len()..text.len()))
            .count(),
        1
    );
    assert_eq!(
        r.near(&mut long, &m, f32::INFINITY).last().unwrap().range,
        text.len()..text.len()
    );
    for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        for (width, size, scale) in [(bad, SIZE, 1.0), (WIDTH, bad, 1.0), (WIDTH, SIZE, bad)] {
            (r.width, r.size, r.scale) = (width, size, scale);
            assert_eq!(r.frame(&mut long, &m, f.top, VIEW), Frame::default());
            assert_eq!(r.exact(&mut long, &m), 0.0);
            assert!(r.near(&mut long, &m, 0.0).is_empty());
        }
    }
    (r.width, r.size, r.scale) = (WIDTH, SIZE, 1.5);
    for top in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, f64::MAX] {
        let zero = r.frame(&mut long, &m, top, 0.0);
        assert!(zero.top.is_finite() && zero.height.is_finite());
    }
    assert_eq!(r.frame(&mut long, &model(""), 0.0, VIEW), Frame::default());
    assert_eq!(long.paragraphs(), 0);

    // A full window occupied by one grapheme has no room for CRLF. The real break
    // still ends that visual row and the caret moves straight to the following row.
    let ending = format!("{}é{}", "x".repeat(CAP * 5), "\u{301}".repeat(CAP / 2 - 1));
    for suffix in ["", "last"] {
        let mut m = model(&format!("{ending}\r\n{suffix}"));
        m.caret = ending.len();
        m.anchor = m.caret;
        let r0 = r.caret(&mut long, &m);
        r.key(&mut long, &mut m, KeyName::Right, Mods::default());
        let r1 = r.caret(&mut long, &m);
        assert_eq!(m.caret, ending.len() + 2);
        assert!((r1.y - r0.y - r0.h).abs() <= 1.0 / r.scale);
    }
}

#[path = "window_timing_tests.rs"]
mod timing;

#[path = "window_review_tests.rs"]
mod review;

#[test]
fn resizing_back_to_the_original_width_keeps_the_first_visible_row() {
    let text = request(300 * 1024, false, 7);
    let m = model(&text);
    let mut r = Rig::new(1.0);
    let mut long = LongText::new();
    let mut f = r.frame(&mut long, &m, 15000.0, VIEW);
    let first = r.near(&mut long, &m, f.top as f32)[0].range.start;
    for width in (250..350).rev().chain(250..=350) {
        r.width = (width * 2) as f32;
        f = r.frame(&mut long, &m, f.top, VIEW);
    }
    let last = r.near(&mut long, &m, f.top as f32)[0].range.start;
    assert_eq!(last, first);
}

#[test]
fn a_wheel_move_after_the_end_is_clamped_by_resize_is_not_swallowed() {
    let text = request(300 * 1024, false, 7);
    let m = model(&text);
    for widen in [true, false] {
        let mut r = Rig::new(1.0);
        let mut long = LongText::new();
        let end = r.frame(&mut long, &m, f64::MAX, 400.0);
        if widen {
            r.width = 1000.0;
        }
        let view = if widen { 400.0 } else { 800.0 };
        let resized = r.frame(&mut long, &m, end.top, view);
        let moved = r.frame(&mut long, &m, resized.top - 40.0, view);
        assert!(
            (moved.height - view - moved.top - 40.0).abs() < 1.0,
            "widen {widen}: end {}, moved {}, max {}",
            resized.top,
            moved.top,
            moved.height - view
        );
    }
}
