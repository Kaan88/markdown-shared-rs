//! Tests for [`LongText`]: against the whole-layout path as the second way of computing the
//! same thing (pixels, lines, clicks and keys), the work counts, the anchoring and nonsense.

use super::super::*;
use crate::gfx::{Face, Gfx, Line, Painter, Rect, Wrap};
use crate::scrollarea::ScrollArea;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const SIZE: f32 = 13.0;

fn model(text: &str, wrap: Wrap) -> SelectableText {
    let mut m = SelectableText::new().with_wrap(wrap);
    m.set_text(text);
    m
}

/// `n` short lines, each its own number, none wider than 400 px.
fn short_lines(n: usize) -> String {
    (0..n)
        .map(|i| format!("line {i:05} of the body, with a few words\n"))
        .collect()
}

/// A body with paragraphs that wrap, empty lines, every kind of line break, accents and a long
/// word, over the limit.
fn mixed() -> String {
    let mut s = String::new();
    let mut i = 0;
    while s.len() <= WHOLE_TEXT_LIMIT + 2000 {
        s += &format!("{i} short\r\n");
        s += "a paragraph long enough to wrap at the width the tests use, with cafe\u{301} and \
              several words more so that it takes three lines or so\n";
        s += "\n";
        s += "C:\\Program_Files\\a_very_long_path_without_any_space_in_it\\that_goes_on.exe\r";
        s += "separated\u{2028}by the unicode\u{2029}separators\n\r\n";
        i += 1;
    }
    s += "the end\n";
    s
}

struct Rig {
    bmp: Bitmap,
    gfx: Gfx,
    scale: f32,
}

impl Rig {
    fn new(scale: f32) -> Rig {
        Rig {
            bmp: Bitmap::new((460.0 * scale) as u32, (320.0 * scale) as u32),
            gfx: Gfx::new(),
            scale,
        }
    }

    fn p(&mut self) -> Painter<'_> {
        Painter::new(&mut self.bmp, &mut self.gfx, self.scale)
    }
}

const VIEW: Rect = Rect {
    x: 10.0,
    y: 10.0,
    w: 400.0,
    h: 300.0,
};

/// One frame of a pane: the frame, then the text drawn into `VIEW` at its offset.
fn frame(r: &mut Rig, long: &mut LongText, m: &SelectableText, width: f32, top: f64) -> Frame {
    let mut p = r.p();
    p.fill(Rect::new(0.0, 0.0, 460.0, 320.0), LIGHT.page);
    let view_h = f64::from(VIEW.h);
    let f = long.frame(&mut p, &LIGHT, width, Face::Ui, SIZE, m, top, view_h);
    let clip = p.clip(VIEW);
    let area = Rect::new(VIEW.x, VIEW.y - f.top as f32, width, f.height as f32);
    long.draw(&mut p, &LIGHT, area, Face::Ui, SIZE, m, true);
    p.restore(clip);
    f
}

/// The old way: the whole text drawn, moved up by `top`.
fn old_frame(r: &mut Rig, m: &SelectableText, width: f32, top: f64) -> f32 {
    let mut p = r.p();
    p.fill(Rect::new(0.0, 0.0, 460.0, 320.0), LIGHT.page);
    let h = p.paragraph_height_wrapped(Face::Ui, SIZE, width, m.text(), m.wrap());
    let clip = p.clip(VIEW);
    let area = Rect::new(VIEW.x, VIEW.y - top as f32, width, h);
    draw(&mut p, &LIGHT, area, Face::Ui, SIZE, m, true);
    p.restore(clip);
    h
}

/// The lines around `y`.
fn near(r: &mut Rig, long: &mut LongText, m: &SelectableText, width: f32, y: f32) -> Vec<Line> {
    long.lines_at(&mut r.p(), &LIGHT, width, Face::Ui, SIZE, m, y)
}

#[test]
fn a_small_text_is_drawn_and_measured_exactly_as_before() {
    let text = "alpha beta gamma delta\n\nC:\\Program Files\\Mozilla Firefox\\uninstall\\a.exe\r\n\
                cafe\u{301} \u{1F600} \u{65E5}\u{672C}";
    for scale in [1.0, 1.5] {
        for wrap in [Wrap::Words, Wrap::Anywhere] {
            for pal in [&LIGHT, &DARK] {
                let mut m = model(text, wrap);
                m.select_all();
                let area = Rect::new(10.5, 10.25, 170.0, 200.0);
                let (mut old, mut new) = (Rig::new(scale), Rig::new(scale));
                let mut p = old.p();
                p.fill(Rect::new(0.0, 0.0, 460.0, 320.0), pal.page);
                draw(&mut p, pal, area, Face::Ui, SIZE, &m, true);
                let want_lines = lines(&mut p, pal, area.w, Face::Ui, SIZE, &m);
                let want_h = p.paragraph_height_wrapped(Face::Ui, SIZE, area.w, text, wrap);

                let mut long = LongText::new();
                let mut p = new.p();
                p.fill(Rect::new(0.0, 0.0, 460.0, 320.0), pal.page);
                let f = long.frame(&mut p, pal, area.w, Face::Ui, SIZE, &m, 0.0, 200.0);
                long.draw(&mut p, pal, area, Face::Ui, SIZE, &m, true);
                let got = long.lines_at(&mut p, pal, area.w, Face::Ui, SIZE, &m, 30.0);
                assert_eq!(got, want_lines);
                let got = long.lines_at_caret(&mut p, pal, area.w, Face::Ui, SIZE, &m);
                assert_eq!(got, want_lines);
                assert!((f.height - f64::from(want_h)).abs() < 1e-3);
                assert_eq!(f.top, 0.0);
                assert_eq!(long.paragraphs(), 0, "not split");
                assert!(old.bmp.pixels == new.bmp.pixels, "scale {scale}, {wrap:?}");
            }
        }
    }
}

#[test]
fn a_long_text_of_unwrapped_lines_draws_the_pixels_of_the_whole_layout() {
    let text = short_lines(600);
    assert!(text.len() > WHOLE_TEXT_LIMIT);
    for scale in [1.0, 1.5] {
        let mut m = model(&text, Wrap::Words);
        // A selection that starts above the later views and ends inside one, over line breaks.
        let (mut a, mut b) = (Rig::new(scale), Rig::new(scale));
        {
            let mut p = a.p();
            let all = lines(&mut p, &LIGHT, VIEW.w, Face::Ui, SIZE, &m);
            m.press(&all, 20.0, all[3].y + 2.0, Mods::default(), 1);
            m.drag(&all, 90.0, all[310].y + 2.0);
        }
        let mut long = LongText::new();
        let exact = long.exact_height(&mut b.p(), &LIGHT, VIEW.w, Face::Ui, SIZE, &m);
        let mut top = 0.0;
        for step in [0.0, 37.0, 5000.0, 5900.0, f64::MAX] {
            let h = old_frame(&mut a, &m, VIEW.w, 0.0);
            assert!((exact - f64::from(h)).abs() < 0.01, "{exact} against {h}");
            top = f64::min(step, exact - f64::from(VIEW.h));
            // Whole device px, so both are moved by the same amount.
            top = (top * f64::from(scale)).floor() / f64::from(scale);
            old_frame(&mut a, &m, VIEW.w, top);
            let f = frame(&mut b, &mut long, &m, VIEW.w, top);
            assert!((f.top - top).abs() < 0.01, "{} against {top}", f.top);
            let differ = a
                .bmp
                .pixels
                .iter()
                .zip(&b.bmp.pixels)
                .filter(|(a, b)| a != b)
                .count();
            assert_eq!(differ, 0, "scale {scale}, top {top}");
        }
        assert!(top > 1000.0);
    }
}

#[test]
fn drawn_through_a_scroll_area_it_is_the_same_pixels() {
    let text = mixed();
    for scale in [1.0, 1.5] {
        let mut m = model(&text, Wrap::Words);
        m.select_all();
        let mut long = LongText::new();
        let mut area = ScrollArea::new();
        area.set_view((400.0, 300.0));
        let (mut a, mut b) = (Rig::new(scale), Rig::new(scale));
        let first = frame(&mut a, &mut long, &m, VIEW.w, 0.0);
        let f = frame(&mut a, &mut long, &m, VIEW.w, (first.height / 3.0).floor());
        area.set_content((400.0, f.height));
        area.set_offset((0.0, f.top));
        let mut p = b.p();
        p.fill(Rect::new(0.0, 0.0, 460.0, 320.0), LIGHT.page);
        let saved = area.scrolled(&mut p, VIEW);
        let whole = Rect::new(0.0, 0.0, VIEW.w, f.height as f32);
        long.draw(&mut p, &LIGHT, whole, Face::Ui, SIZE, &m, true);
        saved.restore(&mut p);
        // `frame` rounds the two corners together and `scrolled` the offset on its own, so
        // the offset is compared as whole device px.
        let top = (f.top * f64::from(scale)).round() / f64::from(scale);
        let mut p = a.p();
        p.fill(Rect::new(0.0, 0.0, 460.0, 320.0), LIGHT.page);
        let clip = p.clip(VIEW);
        let moved = Rect::new(VIEW.x, VIEW.y - top as f32, VIEW.w, f.height as f32);
        long.draw(&mut p, &LIGHT, moved, Face::Ui, SIZE, &m, true);
        p.restore(clip);
        assert!(a.bmp.pixels == b.bmp.pixels, "scale {scale}");
        assert!(a.bmp.pixels.chunks(4).any(|px| px[0] < 100), "text shows");
    }
}

/// Every line of the text through [`LongText::lines_at`], in order.
fn all_lines(r: &mut Rig, long: &mut LongText, m: &SelectableText, width: f32) -> Vec<Line> {
    let height = long.exact_height(&mut r.p(), &LIGHT, width, Face::Ui, SIZE, m);
    let mut out: Vec<Line> = Vec::new();
    let mut y = 0.0;
    while y < height as f32 + 40.0 {
        for l in near(r, long, m, width, y) {
            // Past the end the empty last line comes up again and again.
            let after = |last: &Line| l.range.start >= last.range.end && l.range != last.range;
            if out.last().is_none_or(after) {
                out.push(l);
            }
        }
        y += 15.0;
    }
    out
}

#[test]
fn the_lines_of_the_paragraphs_are_the_lines_of_the_whole_layout() {
    let text = mixed();
    for scale in [1.0, 1.5] {
        for wrap in [Wrap::Words, Wrap::Anywhere] {
            let m = model(&text, wrap);
            let mut r = Rig::new(scale);
            let want = lines(&mut r.p(), &LIGHT, 260.0, Face::Ui, SIZE, &m);
            let mut long = LongText::new();
            let got = all_lines(&mut r, &mut long, &m, 260.0);
            assert_eq!(got.len(), want.len(), "scale {scale}, {wrap:?}");
            for (g, w) in got.iter().zip(&want) {
                assert_eq!(g.range, w.range);
                assert_eq!(g.stops, w.stops, "{:?}", g.range);
                assert_eq!(g.edges, w.edges, "{:?}", g.range);
                assert!(
                    (g.y - w.y).abs() * scale <= 1.01,
                    "scale {scale}: {:?} at {} for {}",
                    g.range,
                    g.y,
                    w.y
                );
                assert!((g.height - w.height).abs() * scale <= 1.01);
            }
            let h = long.exact_height(&mut r.p(), &LIGHT, 260.0, Face::Ui, SIZE, &m);
            let whole = r
                .p()
                .paragraph_height_wrapped(Face::Ui, SIZE, 260.0, &text, wrap);
            assert!((h - f64::from(whole)).abs() < 0.1, "{h} against {whole}");
        }
    }
}

fn lcg(state: &mut u64) -> usize {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    (*state >> 33) as usize
}

#[test]
fn clicks_drags_and_keys_on_a_few_paragraphs_do_what_they_do_on_the_whole() {
    let text = mixed();
    let width = 260.0;
    let mut r = Rig::new(1.0);
    let mut whole = model(&text, Wrap::Words);
    let all = lines(&mut r.p(), &LIGHT, width, Face::Ui, SIZE, &whole);
    let mut few = model(&text, Wrap::Words);
    let mut long = LongText::new();
    long.exact_height(&mut r.p(), &LIGHT, width, Face::Ui, SIZE, &few);
    let keys = [
        KeyName::Left,
        KeyName::Right,
        KeyName::Home,
        KeyName::End,
        KeyName::Up,
        KeyName::Down,
    ];
    let mut seed = 7;
    // The line the presses and keys have been around, so runs of keys cross paragraphs.
    for step in 0..2000 {
        let mods = Mods {
            shift: lcg(&mut seed).is_multiple_of(3),
            ..Mods::default()
        };
        if step % 25 == 0 {
            // At the middle of a line of the whole layout.
            let line = &all[lcg(&mut seed) % all.len()];
            let (x, y) = ((lcg(&mut seed) % 300) as f32, line.y + line.height / 2.0);
            let l = near(&mut r, &mut long, &few, width, y);
            let drag = step % 100 == 75;
            let clicks = if drag { 1 } else { 1 + (step / 25 % 3) as u8 };
            whole.press(&all, x, y, mods, clicks);
            few.press(&l, x, y, mods, clicks);
            if drag {
                let to = &all[lcg(&mut seed) % all.len()];
                let y = to.y + to.height / 2.0;
                let l = near(&mut r, &mut long, &few, width, y);
                whole.drag(&all, 40.0, y);
                few.drag(&l, 40.0, y);
            }
            whole.release();
            few.release();
        } else {
            // Down and Up more often than the rest, to walk across paragraphs.
            let pick = lcg(&mut seed) % 10;
            let key = &keys[if pick < 6 { pick } else { 4 + pick % 2 }];
            whole.set_lines(&all);
            few.set_lines(&long.lines_at_caret(&mut r.p(), &LIGHT, width, Face::Ui, SIZE, &few));
            whole.key(key, mods);
            few.key(key, mods);
        }
        assert_eq!(few.caret(), whole.caret(), "step {step}");
    }
}

#[test]
fn up_and_down_walk_every_line_of_a_long_text() {
    let text = short_lines(500);
    let mut m = model(&text, Wrap::Words);
    let mut long = LongText::new();
    let mut r = Rig::new(1.0);
    for (key, want) in (1..=60)
        .map(|i| (KeyName::Down, i))
        .chain((0..60).rev().map(|i| (KeyName::Up, i)))
    {
        m.set_lines(&long.lines_at_caret(&mut r.p(), &LIGHT, 400.0, Face::Ui, SIZE, &m));
        m.key(&key, Mods::default());
        assert_eq!(text[..m.caret().0].matches('\n').count(), want);
    }
}

/// A megabyte in 20,000 lines of 52 or 53 bytes, each narrower than the view.
fn megabyte() -> String {
    // The bytes that do not divide evenly go one each to the first lines.
    let longer = (1 << 20) - 20_000 * 52;
    (0..20_000)
        .map(|i| {
            let more = if i < longer { "." } else { "" };
            format!("{i:05} the quick brown fox jumps over the lazy dog.{more}\r\n")
        })
        .collect()
}

/// The most paragraphs a view of `VIEW.h` and its half-view margin below can hold, with one
/// partly shown at each end.
fn most_in_a_frame() -> usize {
    (VIEW.h * 1.5 / (1.45 * SIZE)) as usize + 3
}

#[test]
fn a_megabyte_shapes_only_what_the_view_and_its_margin_hold() {
    let text = megabyte();
    assert_eq!(text.len(), 1 << 20);
    let m = model(&text, Wrap::Words);
    let mut long = LongText::new();
    let mut r = Rig::new(1.0);
    let f = frame(&mut r, &mut long, &m, VIEW.w, 0.0);
    assert_eq!(long.paragraphs(), 20_000);
    let first = long.shaped_paragraphs();
    assert!(first <= most_in_a_frame(), "{first} paragraphs shaped");
    assert!(first >= 16, "the view holds that many: {first}");
    // The estimate is of the right size: 20,000 lines of 19 px.
    assert!(f.height > 300_000.0 && f.height < 500_000.0, "{}", f.height);
    // A second frame at the same place shapes nothing new.
    let again = frame(&mut r, &mut long, &m, VIEW.w, f.top);
    assert_eq!(again, f);
    assert_eq!(long.shaped_paragraphs(), first);
    // A thumb dragged far away shapes only where it lands.
    let far = frame(&mut r, &mut long, &m, VIEW.w, f.height / 2.0);
    let shaped = long.shaped_paragraphs();
    assert!(shaped <= first + 2 * most_in_a_frame(), "{shaped}");
    assert!((far.top - f.height / 2.0).abs() < 100.0);
}

fn ctrl() -> Mods {
    Mods {
        ctrl: true,
        ..Mods::default()
    }
}

#[test]
fn select_all_and_copy_take_the_whole_megabyte_and_shape_nothing() {
    let text = megabyte();
    let mut m = model(&text, Wrap::Words);
    let mut long = LongText::new();
    let mut r = Rig::new(1.0);
    frame(&mut r, &mut long, &m, VIEW.w, 0.0);
    let shaped = long.shaped_paragraphs();
    m.key(&KeyName::Char('a'), ctrl());
    let copied = m.key(&KeyName::Char('c'), ctrl());
    assert_eq!(copied, Some(Action::Copy(text)));
    frame(&mut r, &mut long, &m, VIEW.w, 0.0);
    assert_eq!(long.shaped_paragraphs(), shaped);
}

#[test]
fn a_drag_from_the_top_to_a_far_place_selects_everything_between() {
    let text = megabyte();
    let mut m = model(&text, Wrap::Words);
    let mut long = LongText::new();
    let mut r = Rig::new(1.0);
    let f = frame(&mut r, &mut long, &m, VIEW.w, 0.0);
    let l = near(&mut r, &mut long, &m, VIEW.w, 5.0);
    m.press(&l, 0.0, 5.0, Mods::default(), 1);
    let far = frame(&mut r, &mut long, &m, VIEW.w, f.height / 2.0);
    let y = far.top as f32 + 100.0;
    let l = near(&mut r, &mut long, &m, VIEW.w, y);
    m.drag(&l, 0.0, y);
    m.release();
    let to = m.selection().end;
    assert_eq!(m.selection().start, 0);
    // The start of a line near the middle of the text.
    assert!(to > text.len() / 3 && to < text.len() * 2 / 3, "{to}");
    assert_eq!(&text[to - 2..to], "\r\n");
    assert_eq!(m.selected_text(), &text[..to]);
    assert!(long.shaped_paragraphs() < 4 * most_in_a_frame());
    // The selection is highlighted where it is.
    let lit = r.bmp.pixels.clone();
    frame(&mut r, &mut long, &m, VIEW.w, far.top);
    let selected = r.bmp.pixels.clone();
    assert!(lit != selected);
    // Two and three clicks out there.
    let l = near(&mut r, &mut long, &m, VIEW.w, y);
    m.press(&l, 2.0, y, Mods::default(), 2);
    assert_eq!(m.selected_text().len(), 5, "the line's number");
    m.press(&l, 2.0, y, Mods::default(), 3);
    assert!(m.selected_text().ends_with("over the lazy dog."));
    assert_eq!(m.selection().start, to);
}

/// Where the caret's line is on screen, from the top of the view.
fn on_screen(r: &mut Rig, long: &mut LongText, m: &SelectableText, width: f32, f: Frame) -> f64 {
    let rect = long
        .caret_rect(&mut r.p(), &LIGHT, width, Face::Ui, SIZE, m)
        .unwrap();
    f64::from(rect.y) - f.top
}

/// A press near the top left of what `f` shows: the caret goes to a line there.
fn mark_top(r: &mut Rig, long: &mut LongText, m: &mut SelectableText, width: f32, f: Frame) {
    let y = f.top as f32 + 40.0;
    let l = near(r, long, m, width, y);
    m.press(&l, 0.0, y, Mods::default(), 1);
    m.release();
}

#[test]
fn a_wheel_into_unshaped_text_moves_what_is_seen_by_the_wheel_and_no_more() {
    // Paragraphs whose estimates are well off, so every correction shows.
    let text: String = (0..400)
        .map(|i| format!("{i} {}\nshort\n\n", "WWWW MMMM ".repeat(i % 13)))
        .collect();
    assert!(text.len() > WHOLE_TEXT_LIMIT);
    let mut m = model(&text, Wrap::Words);
    let mut long = LongText::new();
    let mut r = Rig::new(1.0);
    let mut area = ScrollArea::new();
    area.set_view((400.0, 300.0));
    let first = frame(&mut r, &mut long, &m, VIEW.w, 0.0);
    area.set_content((400.0, first.height));
    area.set_offset((0.0, first.height / 2.0));
    let mut f = frame(&mut r, &mut long, &m, VIEW.w, area.offset().1);
    mark_top(&mut r, &mut long, &mut m, VIEW.w, f);
    let mut seen = on_screen(&mut r, &mut long, &m, VIEW.w, f);
    let mut corrected = false;
    // Up into text never shaped, then down again.
    for delta in [-57.0; 8].into_iter().chain([57.0; 8]) {
        area.set_content((400.0, f.height));
        area.set_offset((0.0, f.top));
        assert!(area.scroll_by((0.0, delta)));
        let asked = area.offset().1;
        f = frame(&mut r, &mut long, &m, VIEW.w, asked);
        corrected |= (f.top - asked).abs() > 1.0;
        let now = on_screen(&mut r, &mut long, &m, VIEW.w, f);
        assert!(
            (now - (seen - delta)).abs() <= 1.01,
            "moved from {seen} to {now} for a wheel of {delta}"
        );
        seen = now;
        // The same offset again holds still.
        let again = frame(&mut r, &mut long, &m, VIEW.w, f.top);
        assert!((again.top - f.top).abs() < 0.01);
    }
    assert!(
        corrected,
        "the test asks something: the estimates moved the offset"
    );
}

#[test]
fn a_new_width_or_scale_forgets_the_heights_and_keeps_the_text_at_the_top() {
    let text = mixed();
    let mut m = model(&text, Wrap::Words);
    let mut long = LongText::new();
    let mut r = Rig::new(1.0);
    let first = frame(&mut r, &mut long, &m, VIEW.w, 0.0);
    let mut f = frame(&mut r, &mut long, &m, VIEW.w, first.height / 2.0);
    mark_top(&mut r, &mut long, &mut m, VIEW.w, f);
    // Scroll so that the caret's line is exactly at the top.
    let rect = long
        .caret_rect(&mut r.p(), &LIGHT, VIEW.w, Face::Ui, SIZE, &m)
        .unwrap();
    f = frame(&mut r, &mut long, &m, VIEW.w, f64::from(rect.y));
    assert!(on_screen(&mut r, &mut long, &m, VIEW.w, f).abs() <= 1.01);
    for (width, scale) in [(250.0, 1.0), (400.0, 1.0), (400.0, 1.5), (180.0, 2.0)] {
        r = Rig::new(scale);
        f = frame(&mut r, &mut long, &m, width, f.top);
        let shaped = long.shaped_paragraphs();
        assert!(shaped < long.paragraphs() / 2, "{shaped}: forgotten");
        // The view keeps its own byte at the top, which may lie inside the top line; the caret
        // is at the start of the line that was at the top. In the new layout the two can fall on
        // neighbouring lines, so the caret's line is the top line or the one just above or below
        // it, whichever font wraps where, and never further.
        let line = f64::from(
            long.caret_rect(&mut r.p(), &LIGHT, width, Face::Ui, SIZE, &m)
                .unwrap()
                .h,
        );
        let now = on_screen(&mut r, &mut long, &m, width, f);
        assert!(
            now.abs() <= line + 1.01,
            "width {width}, scale {scale}: {now} (a line is {line})"
        );
        // The kept byte is the start of the line that was at the top, and in the new layout that
        // line may begin before it: the top then moves up to the start of its line, and the
        // text at the top is the old byte's line, not the byte. So the next change starts from
        // the caret at the start of what is at the top now, whichever font wraps where.
        let y = f.top as f32 + 1.0;
        let l = near(&mut r, &mut long, &m, width, y);
        m.press(&l, 0.0, y, Mods::default(), 1);
        m.release();
    }
}

#[test]
fn the_ends_are_reached_and_something_above_the_text_scrolls_off() {
    let text = megabyte();
    let m = model(&text, Wrap::Words);
    let mut long = LongText::new();
    let mut r = Rig::new(1.0);
    // 80 px of a header above the text.
    let f = frame(&mut r, &mut long, &m, VIEW.w, -80.0);
    assert_eq!(f.top, -80.0);
    let f = frame(&mut r, &mut long, &m, VIEW.w, -23.0);
    assert!((f.top + 23.0).abs() < 0.01);
    let f = frame(&mut r, &mut long, &m, VIEW.w, 15.0);
    assert!((f.top - 15.0).abs() < 0.01);
    // The end of the content: the end of the text, whatever the estimates said.
    let f = frame(&mut r, &mut long, &m, VIEW.w, f.height - 300.0);
    assert!((f.height - 300.0 - f.top).abs() < 1.01, "{f:?}");
    let last = near(&mut r, &mut long, &m, VIEW.w, f32::MAX);
    assert_eq!(last.last().unwrap().range.end, text.len());
    // Far past it too, and back to the start.
    let f = frame(&mut r, &mut long, &m, VIEW.w, 1.0e12);
    assert!(f.top.is_finite() && f.top > 300_000.0);
    let f = frame(&mut r, &mut long, &m, VIEW.w, 0.0);
    assert_eq!(f.top, 0.0);
}

#[test]
fn a_caret_far_from_the_view_is_brought_into_it_by_two_reveals() {
    let text = megabyte();
    let mut m = model(&text, Wrap::Words);
    let mut long = LongText::new();
    let mut r = Rig::new(1.0);
    let mut area = ScrollArea::new();
    area.set_view((400.0, 300.0));
    let mut f = frame(&mut r, &mut long, &m, VIEW.w, 0.0);
    let middle = text.find("10000 the").unwrap();
    for to in ["end", "middle", "start"] {
        match to {
            "end" => {
                m.key(&KeyName::End, ctrl());
            }
            "middle" => {
                m.caret = middle;
                m.anchor = middle;
            }
            _ => {
                m.key(&KeyName::Home, ctrl());
            }
        }
        for _ in 0..2 {
            let rect = long
                .caret_rect(&mut r.p(), &LIGHT, VIEW.w, Face::Ui, SIZE, &m)
                .unwrap();
            area.set_content((400.0, f.height));
            area.set_offset((0.0, f.top));
            area.reveal((0.0, f64::from(rect.y)), (1.0, f64::from(rect.h)));
            f = frame(&mut r, &mut long, &m, VIEW.w, area.offset().1);
        }
        let y = on_screen(&mut r, &mut long, &m, VIEW.w, f);
        assert!((-1.0..300.0).contains(&y), "{to}: {y}");
    }
}

#[test]
fn one_enormous_paragraph_is_shaped_whole() {
    let text = "word ".repeat(20_000);
    let m = model(&text, Wrap::Words);
    let mut long = LongText::new();
    let mut r = Rig::new(1.0);
    let f = frame(&mut r, &mut long, &m, VIEW.w, 0.0);
    assert_eq!((long.paragraphs(), long.shaped_paragraphs()), (1, 1));
    let h = r
        .p()
        .paragraph_height_wrapped(Face::Ui, SIZE, VIEW.w, &text, Wrap::Words);
    assert!((f.height - f64::from(h)).abs() < 0.1);
}

#[test]
fn a_new_text_is_split_again_and_models_still_compare_by_what_they_hold() {
    let mut m = model(&short_lines(500), Wrap::Words);
    let mut long = LongText::new();
    let mut r = Rig::new(1.0);
    let f = frame(&mut r, &mut long, &m, VIEW.w, 0.0);
    frame(&mut r, &mut long, &m, VIEW.w, f.height / 2.0);
    assert_eq!(long.paragraphs(), 500);
    // The same length, other line breaks.
    m.set_text(&short_lines(500).replacen('\n', " ", 100));
    let g = frame(&mut r, &mut long, &m, VIEW.w, 0.0);
    assert_eq!(long.paragraphs(), 400);
    assert_eq!(g.top, 0.0);
    assert_eq!(model("same", Wrap::Words), model("same", Wrap::Words));
}

#[test]
fn every_line_break_ends_a_paragraph_and_a_last_one_starts_none() {
    let split = super::paragraphs;
    assert_eq!(split("ab"), [0]);
    assert_eq!(split("a\nb"), [0, 2]);
    assert_eq!(split("a\r\nb\rc\n"), [0, 3, 5]);
    assert_eq!(split("a\u{2028}b\u{2029}c"), [0, 4, 8]);
    assert_eq!(split("\n\n\n"), [0, 1, 2]);
}

#[test]
fn nonsense_in_nothing_out() {
    let long_text = short_lines(500);
    let mut r = Rig::new(1.0);
    for text in ["", "small", long_text.as_str()] {
        let m = model(text, Wrap::Words);
        let mut long = LongText::new();
        let mut p = r.p();
        for v in [f32::NAN, 0.0, -3.0, f32::INFINITY] {
            for (w, size) in [(v, SIZE), (400.0, v)] {
                let f = long.frame(&mut p, &LIGHT, w, Face::Ui, size, &m, 0.0, 300.0);
                assert_eq!(f, Frame::default());
                assert_eq!(
                    long.exact_height(&mut p, &LIGHT, w, Face::Ui, size, &m),
                    0.0
                );
                let l = long.lines_at(&mut p, &LIGHT, w, Face::Ui, size, &m, 0.0);
                assert!(l.is_empty());
                let l = long.lines_at_caret(&mut p, &LIGHT, w, Face::Ui, size, &m);
                assert!(l.is_empty());
                let c = long.caret_rect(&mut p, &LIGHT, w, Face::Ui, size, &m);
                assert_eq!(c, None);
                let area = Rect::new(0.0, 0.0, w, 300.0);
                long.draw(&mut p, &LIGHT, area, Face::Ui, size, &m, true);
            }
            let area = Rect::new(v, v, 400.0, v);
            long.draw(&mut p, &LIGHT, area, Face::Ui, SIZE, &m, true);
        }
        // Nonsense offsets and heights, and a pane of no height.
        for (top, view) in [
            (f64::NAN, 300.0),
            (f64::INFINITY, f64::NAN),
            (f64::NEG_INFINITY, -5.0),
            (50.0, 0.0),
            (-1.0e18, f64::INFINITY),
            (1.0e18, 300.0),
        ] {
            let f = long.frame(&mut p, &LIGHT, 400.0, Face::Ui, SIZE, &m, top, view);
            assert!(f.top.is_finite() && f.height.is_finite(), "{top} {view}");
        }
        for y in [f32::NAN, f32::NEG_INFINITY, f32::INFINITY] {
            long.lines_at(&mut p, &LIGHT, 400.0, Face::Ui, SIZE, &m, y);
        }
        // A very narrow pane: every cluster a line, and no panic.
        long.frame(&mut p, &LIGHT, 0.001, Face::Ui, SIZE, &m, 0.0, 100.0);
    }
    // The painter's own scale.
    for scale in [0.0, f32::NAN, -1.0] {
        let mut p = Painter::new(&mut r.bmp, &mut r.gfx, scale);
        let m = model(&long_text, Wrap::Words);
        let mut long = LongText::new();
        let f = long.frame(&mut p, &LIGHT, 400.0, Face::Ui, SIZE, &m, 0.0, 100.0);
        assert_eq!(f, Frame::default());
        long.draw(&mut p, &LIGHT, VIEW, Face::Ui, SIZE, &m, true);
    }
}

/// The times of an app's long mail body, before and after: a megabyte in 20,000 lines, in a
/// 700 by 800 pane. Run with
/// `cargo test --release -p mdshared-ui long_text_timings -- --ignored --nocapture`.
#[test]
#[ignore]
fn long_text_timings() {
    use std::time::Instant;
    let text = megabyte();
    for scale in [1.0, 1.5] {
        let (w, h) = (700.0, 800.0);
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let view = Rect::new(0.0, 0.0, w, h);
        let mut gfx = Gfx::new();
        // The fonts and the first glyphs are loaded before anything is timed.
        Painter::new(&mut bmp, &mut gfx, scale).paragraph(
            Face::Ui,
            SIZE,
            0.0,
            0.0,
            w,
            "00123456789 the quick brown fox jumps over the dog. x",
            LIGHT.text,
        );
        let old = |gfx: &mut Gfx, bmp: &mut Bitmap, m: &SelectableText| {
            let mut p = Painter::new(bmp, gfx, scale);
            p.fill(view, LIGHT.page);
            let height = p.paragraph_height_wrapped(Face::Ui, SIZE, w, m.text(), m.wrap());
            let area = Rect::new(0.0, 0.0, w, height);
            let clip = p.clip(view);
            draw(&mut p, &LIGHT, area, Face::Ui, SIZE, m, true);
            p.restore(clip);
        };
        let new = |gfx: &mut Gfx, bmp: &mut Bitmap, long: &mut LongText, m: &SelectableText| {
            let mut p = Painter::new(bmp, gfx, scale);
            p.fill(view, LIGHT.page);
            let f = long.frame(&mut p, &LIGHT, w, Face::Ui, SIZE, m, 0.0, f64::from(h));
            let clip = p.clip(view);
            let area = Rect::new(0.0, 0.0, w, f.height as f32);
            long.draw(&mut p, &LIGHT, area, Face::Ui, SIZE, m, true);
            p.restore(clip);
        };
        let steady = |f: &mut dyn FnMut()| {
            let t = Instant::now();
            for _ in 0..50 {
                f();
            }
            t.elapsed() / 50
        };

        let t = Instant::now();
        let m = model(&text, Wrap::Words);
        old(&mut gfx, &mut bmp, &m);
        let first = t.elapsed();
        let t = Instant::now();
        let m = model(&text, Wrap::Words);
        old(&mut gfx, &mut bmp, &m);
        let reopen = t.elapsed();
        let each = steady(&mut || old(&mut gfx, &mut bmp, &m));
        println!("scale {scale} before: first {first:?}, reopen {reopen:?}, steady {each:?}");

        let t = Instant::now();
        let m = model(&text, Wrap::Words);
        let mut long = LongText::new();
        new(&mut gfx, &mut bmp, &mut long, &m);
        let first = t.elapsed();
        let shaped = long.shaped_paragraphs();
        let t = Instant::now();
        let m = model(&text, Wrap::Words);
        let mut long = LongText::new();
        new(&mut gfx, &mut bmp, &mut long, &m);
        let reopen = t.elapsed();
        let each = steady(&mut || new(&mut gfx, &mut bmp, &mut long, &m));
        println!(
            "scale {scale} after: first {first:?}, reopen {reopen:?}, steady {each:?}, \
             {shaped} of {} paragraphs shaped",
            long.paragraphs()
        );
    }
}

/// The lines around the caret and its rectangle are placed by the paragraphs above them, the
/// one before the caret's included. That one, never shaped, was once measured only after the
/// caret's top was taken, so the first ask used an estimate and the second the measure.
#[test]
fn two_caret_queries_in_a_row_agree_though_the_paragraph_before_was_never_measured() {
    let text = mixed();
    let mut m = model(&text, Wrap::Words);
    let mut r = Rig::new(1.0);
    // The caret on a wrapping paragraph and on the paragraph after it, whose estimated height
    // is not its measured one, deep in the text, with nothing shaped before.
    let wraps: Vec<usize> = text
        .match_indices("a paragraph long enough")
        .map(|(i, _)| i)
        .collect();
    assert!(wraps.len() > 40);
    let mut checked = 0;
    for &w in wraps.iter().skip(20).step_by(7).take(4) {
        let after = w + text[w..].find('\n').unwrap() + 1;
        for at in [w + 5, after, after + 1] {
            m.caret = at;
            m.anchor = at;
            let mut long = LongText::new();
            let mut ask = |long: &mut LongText| {
                let mut p = r.p();
                let lines = long.lines_at_caret(&mut p, &LIGHT, VIEW.w, Face::Ui, SIZE, &m);
                let rect = long.caret_rect(&mut p, &LIGHT, VIEW.w, Face::Ui, SIZE, &m);
                let ys: Vec<(usize, usize, f32)> = lines
                    .iter()
                    .map(|l| (l.range.start, l.range.end, l.y))
                    .collect();
                (ys, rect)
            };
            let first = ask(&mut long);
            let second = ask(&mut long);
            assert!(!first.0.is_empty() && first.1.is_some());
            assert_eq!(first, second, "caret at {at}");
            checked += 1;
        }
    }
    assert_eq!(checked, 12);
}

/// A press is answered by the heights as they stood when the frame it came from was drawn, not
/// by the measure of the paragraph before, which [`LongText::lines_at`] takes only afterwards:
/// the line it gives at the pressed height is the one drawn there. That measure then moves the
/// paragraph's top, and the next frame at the same offset moves the offset by as much, so the
/// same place on the screen is the same line again.
#[test]
fn a_press_finds_the_line_drawn_there_though_the_paragraph_before_was_never_measured() {
    // Short paragraphs whose estimates are off, each before one taller than three views, so a
    // view deep inside a tall one leaves the short one before it unmeasured.
    let text: String = (0..80)
        .map(|i| {
            format!(
                "{i} {}\n{}\n",
                "WWWW MMMM ".repeat(i % 13),
                "word ".repeat(900)
            )
        })
        .collect();
    let m = model(&text, Wrap::Words);
    let mut r = Rig::new(1.0);
    let at = |lines: &[Line], y: f32| {
        lines
            .iter()
            .find(|l| l.y <= y && y < l.y + l.height)
            .cloned()
            .expect("a line at the pressed height")
    };
    let mut checked = 0;
    for part in [0.21, 0.33, 0.47, 0.58, 0.69, 0.83] {
        let mut long = LongText::new();
        let first = frame(&mut r, &mut long, &m, VIEW.w, 0.0);
        let f = frame(&mut r, &mut long, &m, VIEW.w, first.height * part);
        let y = f.top as f32 + 40.0;
        let (para, _) = long.find(f64::from(y));
        if para == 0 || !long.heights[para - 1].is_nan() {
            continue;
        }
        let drawn_top = long.para_y(para);
        let lines = near(&mut r, &mut long, &m, VIEW.w, y);
        let line = at(&lines, y);
        assert_eq!(long.para_of(line.range.start), para);
        // The lines of the pressed paragraph start where the frame drew it.
        let top = lines
            .iter()
            .find(|l| l.range.start == long.starts[para])
            .unwrap();
        assert!((f64::from(top.y) - drawn_top).abs() <= 0.51, "{part}");
        assert!(!long.heights[para - 1].is_nan(), "the press measured it");
        let moved = long.para_y(para) - drawn_top;
        // The same offset again: the text stays, the offset follows the measure.
        let on_screen = f64::from(line.y) - f.top;
        let g = frame(&mut r, &mut long, &m, VIEW.w, f.top);
        assert!((g.top - f.top - moved).abs() < 0.01, "{part}");
        let y2 = g.top as f32 + 40.0;
        let lines2 = near(&mut r, &mut long, &m, VIEW.w, y2);
        let line2 = at(&lines2, y2);
        assert_eq!(line2.range, line.range, "{part}");
        assert!(
            (f64::from(line2.y) - g.top - on_screen).abs() <= 1.01,
            "{part}"
        );
        checked += usize::from(moved.abs() > 1.0);
    }
    assert!(
        checked > 0,
        "the test asks something: a measure moved a top"
    );
}

#[test]
fn resizing_back_to_the_original_width_keeps_the_first_visible_paragraph_row() {
    let text = (0..30)
        .map(|i| format!("paragraph {i} {}\n", "words ".repeat(500)))
        .collect::<String>();
    let m = model(&text, Wrap::Words);
    let mut r = Rig::new(1.0);
    let mut long = LongText::new();
    let mut f = frame(&mut r, &mut long, &m, 400.0, 15000.0);
    let first = near(&mut r, &mut long, &m, 400.0, f.top as f32)[0]
        .range
        .start;
    let anchor = long.anchor.unwrap();
    for width in (100..200).rev().chain(100..=200) {
        let width = (width * 2) as f32;
        f = frame(&mut r, &mut long, &m, width, f.top);
        let kept = long.anchor.unwrap();
        assert_eq!((kept.byte, kept.into), (anchor.byte, anchor.into));
    }
    let last = near(&mut r, &mut long, &m, 400.0, f.top as f32)[0]
        .range
        .start;
    assert_eq!(last, first);
}
