//! Drawing, by pixels; the anchored scroll; wrapping mixed scripts and long words.
//!
//! The sheet a person looks at: `cargo test -p mdshared-ui textarea_sheet -- --ignored`, then
//! open `target/specimen/textarea.png` and `textarea-150.png`.

use super::test_util::{Rig, gfx};
use super::*;
use crate::gfx::{Face, Gfx, Painter, Rect, Rgb};
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const W: u32 = 420;
const H: u32 = 320;

/// The area the drawing tests draw in, inset from the bitmap so its clip can be seen.
fn inset() -> Area {
    Area::new(Rect::new(10.0, 10.0, 400.0, 300.0), Face::Mono, 14.0, 1.0)
}

fn pixel(bmp: &Bitmap, x: usize, y: usize) -> Rgb {
    let at = (y * bmp.width as usize + x) * 4;
    [bmp.pixels[at + 2], bmp.pixels[at + 1], bmp.pixels[at]]
}

/// Draws `a` on the page colour and returns the bitmap and the caret rectangle.
fn render(
    a: &mut TextArea,
    gfx: &mut Gfx,
    pal: &crate::theme::Palette,
    focused: bool,
    caret_on: bool,
) -> (Bitmap, Option<Rect>) {
    let mut bmp = Bitmap::new(W, H);
    bmp.clear(pal.page);
    let caret = {
        let mut p = Painter::new(&mut bmp, gfx, 1.0);
        a.draw(
            &mut p,
            inset(),
            &AreaColors::from_palette(pal),
            focused,
            caret_on,
        )
    };
    (bmp, caret)
}

fn count(bmp: &Bitmap, r: Rect, c: Rgb) -> usize {
    let mut n = 0;
    for y in r.y.max(0.0) as usize..(r.bottom() as usize).min(H as usize) {
        for x in r.x.max(0.0) as usize..(r.right() as usize).min(W as usize) {
            if pixel(bmp, x, y) == c {
                n += 1;
            }
        }
    }
    n
}

fn outside_untouched(bmp: &Bitmap, page: Rgb) -> bool {
    let r = inset().rect;
    (0..H as usize).all(|y| {
        (0..W as usize).all(|x| {
            let inside = (x as f32) >= r.x
                && (x as f32) < r.right()
                && (y as f32) >= r.y
                && (y as f32) < r.bottom();
            inside || pixel(bmp, x, y) == page
        })
    })
}

#[test]
fn the_text_is_drawn_inside_the_area_only_in_both_palettes() {
    for pal in [&LIGHT, &DARK] {
        let text = "x".repeat(2000) + "\n" + &"long line ".repeat(300);
        let mut a = TextArea::with_text(&text);
        let mut g = gfx();
        let (bmp, caret) = render(&mut a, &mut g, pal, true, true);
        assert!(outside_untouched(&bmp, pal.page));
        let inside = inset().rect;
        assert!(
            count(&bmp, inside, pal.page) < (inside.w * inside.h) as usize,
            "ink"
        );
        let caret = caret.expect("a caret");
        assert_eq!((caret.x, caret.y), (10.0, 10.0));
        assert_eq!(
            pixel(&bmp, 10, 15),
            pal.caret_ink(),
            "the caret at the start"
        );
    }
}

trait CaretInk {
    fn caret_ink(&self) -> Rgb;
}

impl CaretInk for crate::theme::Palette {
    fn caret_ink(&self) -> Rgb {
        AreaColors::from_palette(self).caret
    }
}

#[test]
fn the_caret_shows_only_when_focused_and_on_and_the_selection_only_when_focused() {
    let mut a = TextArea::with_text("hello world");
    let mut g = gfx();
    let (on, _) = render(&mut a, &mut g, &LIGHT, true, true);
    let (off, _) = render(&mut a, &mut g, &LIGHT, true, false);
    let (blur, _) = render(&mut a, &mut g, &LIGHT, false, true);
    assert_eq!(pixel(&on, 10, 15), LIGHT.text);
    assert_ne!(pixel(&off, 10, 15), LIGHT.text);
    assert_eq!(off.pixels, blur.pixels);
    a.select_all();
    let (sel, _) = render(&mut a, &mut g, &LIGHT, true, true);
    let (unfocused, _) = render(&mut a, &mut g, &LIGHT, false, true);
    assert_eq!(
        unfocused.pixels, blur.pixels,
        "no selection drawn without focus"
    );
    let band = Rect::new(12.0, 12.0, 40.0, 14.0);
    assert!(
        count(&sel, band, LIGHT.page) < count(&unfocused, band, LIGHT.page),
        "the selection fills behind the text"
    );
}

#[test]
fn the_placeholder_is_drawn_only_while_the_text_is_empty() {
    let mut a = TextArea::new().placeholder("Write your message");
    let mut g = gfx();
    let (empty, _) = render(&mut a, &mut g, &LIGHT, false, false);
    let line = Rect::new(10.0, 10.0, 200.0, 20.0);
    assert!(count(&empty, line, LIGHT.page) < (200 * 20) as usize);
    a.insert(" ");
    let (spaced, _) = render(&mut a, &mut g, &LIGHT, false, false);
    assert_eq!(count(&spaced, line, LIGHT.page), (200 * 20) as usize);
}

#[test]
fn every_match_is_marked_and_the_selected_one_in_its_own_colour() {
    let mut a = TextArea::with_text("cat dog cat");
    a.set_find("cat", FindOptions::default());
    let mut g = gfx();
    let (marked, _) = render(&mut a, &mut g, &LIGHT, false, false);
    let line = Rect::new(10.0, 10.0, 390.0, 20.0);
    let found = count(&marked, line, LIGHT.find_mark);
    assert!(found > 20, "{found}");
    assert_eq!(count(&marked, line, LIGHT.find_current), 0);
    a.find_next();
    let (current, _) = render(&mut a, &mut g, &LIGHT, false, false);
    let now_found = count(&current, line, LIGHT.find_mark);
    let now_current = count(&current, line, LIGHT.find_current);
    assert!(
        now_current > 10 && now_found < found,
        "{now_found} {now_current}"
    );
    a.clear_find();
    let (clear, _) = render(&mut a, &mut g, &LIGHT, false, false);
    assert_eq!(count(&clear, line, LIGHT.find_mark), 0);
}

#[test]
fn a_preedit_is_drawn_inline_and_the_caret_follows_the_input_methods_caret() {
    let mut a = TextArea::with_text("ab");
    a.set_caret(1);
    let mut g = gfx();
    let (plain, plain_caret) = render(&mut a, &mut g, &LIGHT, true, true);
    a.set_preedit(crate::textfield::Preedit::new("かな".into(), Some((3, 3))));
    let (composing, caret) = render(&mut a, &mut g, &LIGHT, true, true);
    assert_ne!(plain.pixels, composing.pixels);
    let (plain_caret, caret) = (plain_caret.unwrap(), caret.unwrap());
    assert!(
        caret.x > plain_caret.x,
        "after the first char of the preedit"
    );
    a.set_preedit(crate::textfield::Preedit::new("かな".into(), None));
    let end = render(&mut a, &mut g, &LIGHT, true, true).1.unwrap();
    assert!(end.x > caret.x, "at its end with no cursor");
    assert_eq!(a.text(), "ab", "a composition is not text yet");
}

#[test]
fn an_area_that_cannot_show_text_draws_nothing() {
    let mut g = gfx();
    let mut a = TextArea::with_text("text");
    for area in [
        Area::new(Rect::new(10.0, 10.0, 0.0, 300.0), Face::Ui, 14.0, 1.0),
        Area::new(Rect::new(10.0, 10.0, 400.0, f32::NAN), Face::Ui, 14.0, 1.0),
        Area::new(Rect::new(10.0, 10.0, 400.0, 300.0), Face::Ui, f32::NAN, 1.0),
        Area::new(Rect::new(10.0, 10.0, 400.0, 300.0), Face::Ui, -3.0, 1.0),
    ] {
        let mut bmp = Bitmap::new(W, H);
        bmp.clear(LIGHT.page);
        let mut p = Painter::new(&mut bmp, &mut g, 1.0);
        assert_eq!(
            a.draw(&mut p, area, &AreaColors::from_palette(&LIGHT), true, true),
            None
        );
        a.draw_bars(&mut p, &LIGHT, area, true);
        assert!(
            bmp.pixels
                .chunks(4)
                .all(|c| [c[2], c[1], c[0]] == LIGHT.page)
        );
        assert!(a.range_rects(&mut g, area, 0..4).is_empty());
        assert_eq!(a.bars(&mut g, area), (None, None));
    }
}

#[test]
fn the_text_at_the_top_stays_there_when_the_width_changes() {
    let text: String = (0..300)
        .map(|i| format!("paragraph {i} with enough words to wrap in a narrow view\n"))
        .collect();
    let mut r = Rig::new(&text);
    for _ in 0..40 {
        r.a.wheel(&mut r.gfx, r.area, (5.0, 5.0), (0.0, -50.0));
    }
    let top = r.a.range_rects(&mut r.gfx, r.area, 0..text.len());
    assert!(!top.is_empty());
    let at = r.press((1.0, 1.0), Default::default());
    assert_eq!(at, Outcome::Focus);
    let byte = r.caret();
    let para = r.a.text()[..byte].matches('\n').count();
    assert!(para > 20, "scrolled well down: paragraph {para}");
    for w in [180.0, 120.0, 400.0, 260.0] {
        r.area = super::test_util::sized(w, 300.0);
        let first = r.a.range_rects(&mut r.gfx, r.area, byte..byte + 1);
        let rect = first.first().copied().expect("the byte is still in view");
        assert!(
            rect.y < 30.0,
            "at width {w} the byte is on the top line: {rect:?}"
        );
    }
}

#[test]
fn wrapped_lines_of_mixed_scripts_and_long_words_stay_inside_the_view() {
    let text = "Latin words and العربية النص بين الكلمات and 日本語のテキストはスペースなしで続きます \
                and a long path C:\\Program\\Files\\Some\\Very\\Long\\Directory\\Name\\That\\Never\\Breaks \
                and emoji 😀👨\u{200d}👩\u{200d}👧🇹🇷 and combining e\u{301}e\u{301}e\u{301}.";
    let mut a = TextArea::with_text(text);
    let mut g = gfx();
    for w in [90.0, 150.0, 260.0] {
        let area = Area::new(Rect::new(0.0, 0.0, w, 2000.0), Face::Ui, 14.0, 1.0);
        let rects = a.range_rects(&mut g, area, 0..text.len());
        assert!(rects.len() > 3);
        // A line's trailing space hangs past the edge, as a wrapped paragraph's does.
        let space = 6.0;
        for r in &rects {
            assert!(r.right() <= w - GUTTER + space, "at width {w}: {r:?}");
        }
        // Every byte is somewhere: a caret placed on every cluster boundary is in the area.
        let mut at = 0;
        while at < text.len() {
            a.set_caret(at);
            let c = a.caret_rect(&mut g, area).unwrap();
            assert!(
                c.x >= 0.0 && c.x <= w - GUTTER + space,
                "byte {at} at width {w}: {c:?}"
            );
            at = a.caret().0.max(at) + text[at..].chars().next().unwrap().len_utf8();
            at = text.floor_char_boundary(at);
        }
    }
}

#[test]
fn the_scrollbars_are_drawn_only_when_the_text_does_not_fit() {
    let mut g = gfx();
    let mut short = TextArea::with_text("short");
    let mut bmp = Bitmap::new(W, H);
    bmp.clear(LIGHT.page);
    {
        let mut p = Painter::new(&mut bmp, &mut g, 1.0);
        short.draw_bars(&mut p, &LIGHT, inset(), false);
    }
    assert!(
        bmp.pixels
            .chunks(4)
            .all(|c| [c[2], c[1], c[0]] == LIGHT.page)
    );
    let mut long = TextArea::with_text(&"line\n".repeat(200));
    {
        let mut p = Painter::new(&mut bmp, &mut g, 1.0);
        long.draw_bars(&mut p, &LIGHT, inset(), true);
    }
    let bar = Rect::new(395.0, 10.0, 15.0, 300.0);
    assert!(count(&bmp, bar, LIGHT.page) < (15 * 300) as usize);
}

/// The sheet a person looks at: a message with a selection, find marks and a caret, light above
/// and dark below, at scale 1 and 1.5.
#[test]
#[ignore]
fn textarea_sheet() {
    let text = "Dear Ada,\n\nThanks for the notes on the parser. I read them twice and found \
                the part about cats and the cat flap the most useful.\n\tIndented with a tab, \
                日本語のテキスト, café, 😀.\n\n— Grace";
    let (w, h) = (420.0, 360.0);
    for (scale, file) in [(1.0, "textarea.png"), (1.5, "textarea-150.png")] {
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut g = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut g, scale);
        for (half, pal) in [&LIGHT, &DARK].into_iter().enumerate() {
            let oy = half as f32 * (h / 2.0);
            p.fill(Rect::new(0.0, oy, w, h / 2.0), pal.page);
            let r = Rect::new(14.0, oy + 14.0, w - 28.0, h / 2.0 - 28.0);
            p.rbox(r.inset(-6.0), 5.0, pal.field);
            let mut a = TextArea::with_text(text);
            a.set_find("cat", FindOptions::default());
            a.find_next();
            a.find_next();
            let area = Area::new(r, Face::Ui, 13.0, scale);
            a.draw(&mut p, area, &AreaColors::from_palette(pal), true, true);
            a.draw_bars(&mut p, pal, area, false);
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
        std::fs::create_dir_all(&out).unwrap();
        bmp.write_png(&out.join(file)).unwrap();
    }
}

#[test]
fn the_selection_stays_marked_while_an_input_method_composes_and_not_over_the_preedit() {
    let mut g = gfx();
    let mut a = TextArea::with_text("abcdef");
    a.set_caret(1);
    let one = a.caret_rect(&mut g, inset()).unwrap().x;
    let cell = one - inset().rect.x;
    // The pixels of the chars `from..to` of the line as drawn.
    let cells = |bmp: &Bitmap, from: f32, to: f32| -> Vec<Rgb> {
        let x0 = (10.0 + from * cell) as usize + 1;
        let x1 = (10.0 + to * cell) as usize - 1;
        (12..24)
            .flat_map(|y| (x0..x1).map(move |x| pixel(bmp, x, y)))
            .collect()
    };
    let pre = crate::textfield::Preedit::new("XY".into(), None);
    // (anchor, caret, where the selected chars are drawn, where the preedit is)
    for (anchor, caret, selected, composed) in [(1, 3, 1.0, 3.0), (3, 1, 3.0, 1.0)] {
        a.set_caret(caret);
        a.set_preedit(pre.clone());
        let (plain, _) = render(&mut a, &mut g, &LIGHT, true, false);
        a.set_selection(anchor, caret);
        let (marked, _) = render(&mut a, &mut g, &LIGHT, true, false);
        assert_ne!(
            cells(&plain, selected, selected + 2.0),
            cells(&marked, selected, selected + 2.0),
            "caret {caret}: the selection is marked"
        );
        assert_eq!(
            cells(&plain, composed, composed + 2.0),
            cells(&marked, composed, composed + 2.0),
            "caret {caret}: the preedit is not"
        );
        a.set_preedit(None);
    }
}

#[test]
fn a_paragraph_loses_the_height_of_a_preedit_that_goes_without_an_edit() {
    type Drop = fn(&mut Rig);
    let drops: [(&str, Drop); 6] = [
        ("cancelled", |r| {
            r.a.set_preedit(None);
        }),
        ("empty commit", |r| {
            r.a.commit_ime("");
        }),
        ("read-only", |r| r.a.set_read_only(true)),
        ("pressed elsewhere", |r| {
            r.press((5.0, 290.0), Default::default());
        }),
        ("caret moved", |r| {
            let end = r.a.text().len();
            r.a.set_caret(end);
            r.a.set_preedit(None);
        }),
        ("edit elsewhere", |r| {
            let end = r.a.text().len();
            r.a.replace_range(end..end, "!");
        }),
    ];
    for (name, drop) in drops {
        let mut r = Rig::new("ab\ncd");
        let height = |r: &mut Rig| {
            let geo = r.a.geo(r.area).unwrap();
            r.a.total_height(&geo)
        };
        r.a.caret_rect(&mut r.gfx, r.area);
        let plain = height(&mut r);
        r.a.set_preedit(crate::textfield::Preedit::new("w ".repeat(100), None));
        r.a.caret_rect(&mut r.gfx, r.area);
        assert!(height(&mut r) > plain, "{name}: the preedit wraps");
        drop(&mut r);
        // Within a pixel: a forgotten paragraph counts by its estimate until it is shaped.
        assert!((height(&mut r) - plain).abs() < 1.0, "{name}");
    }
    // A preedit that moves with the caret leaves no height behind either.
    let mut r = Rig::new("ab\ncd");
    let geo = r.a.geo(r.area).unwrap();
    r.a.set_preedit(crate::textfield::Preedit::new("w ".repeat(100), None));
    r.a.caret_rect(&mut r.gfx, r.area);
    let one = r.a.total_height(&geo);
    r.a.set_caret(5);
    r.a.caret_rect(&mut r.gfx, r.area);
    let geo = r.a.geo(r.area).unwrap();
    assert!((r.a.total_height(&geo) - one).abs() < 1.0);
}
