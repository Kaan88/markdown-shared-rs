//! A megabyte of text: only what shows is shaped, and the timings of a keystroke, a scroll and
//! a find. The timings are printed by an ignored test, run in release:
//! `cargo test --release -p mdshared-ui --lib textarea::perf_tests -- --ignored --nocapture`.

use std::time::Instant;

use super::test_util::{Rig, ctrl, none};
use super::*;
use crate::gfx::Painter;
use crate::keys::KeyName;
use crate::theme::LIGHT;
use mdshared_text::Bitmap;

/// About a megabyte in twenty thousand paragraphs of words.
fn megabyte() -> String {
    let words = [
        "lorem",
        "ipsum",
        "dolor",
        "sit",
        "amet",
        "consectetur",
        "adipiscing",
        "elit",
        "sed",
        "do",
        "eiusmod",
        "tempor",
        "incididunt",
        "ut",
        "labore",
        "et",
        "dolore",
        "magna",
    ];
    let mut s = String::with_capacity(1 << 20);
    let mut i = 0usize;
    for line in 0..20_000 {
        let mut len = 0;
        while len < 52 {
            let w = words[(i * 7 + line) % words.len()];
            s.push_str(w);
            s.push(' ');
            len += w.len() + 1;
            i += 1;
        }
        s.push('\n');
    }
    s
}

fn draw(r: &mut Rig, bmp: &mut Bitmap) {
    let mut p = Painter::new(bmp, &mut r.gfx, 1.0);
    r.a.draw(
        &mut p,
        r.area,
        &AreaColors::from_palette(&LIGHT),
        true,
        true,
    );
    r.a.draw_bars(&mut p, &LIGHT, r.area, false);
}

#[test]
fn only_the_paragraphs_that_show_are_shaped_in_a_megabyte() {
    let text = megabyte();
    assert!(text.len() > 1_000_000);
    let mut r = Rig::new(&text);
    let mut bmp = Bitmap::new(400, 300);
    draw(&mut r, &mut bmp);
    let shown = r.gfx.cached_layouts();
    assert!(shown < 40, "{shown} paragraphs shaped for one screen");
    r.typed("x");
    draw(&mut r, &mut bmp);
    let typed = r.gfx.cached_layouts() - shown;
    assert!(typed <= 2, "a keystroke shaped {typed} paragraphs");
    r.key(KeyName::End, ctrl());
    draw(&mut r, &mut bmp);
    let jumped = r.gfx.cached_layouts();
    assert!(jumped < 120, "Ctrl+End shaped {jumped} paragraphs in all");
    let before = r.gfx.cached_layouts();
    let status = r.a.set_find("dolor", FindOptions::default());
    assert!(status.total > 10_000);
    assert_eq!(r.gfx.cached_layouts(), before, "finding shapes nothing");
}

/// The numbers for the record. Release build only; it asserts no time, it prints them.
#[test]
#[ignore]
fn megabyte_timings() {
    let text = megabyte();
    let mut r = Rig::new(&text);
    let mut bmp = Bitmap::new(800, 600);
    r.area = super::test_util::sized(800.0, 600.0);
    let t = Instant::now();
    draw(&mut r, &mut bmp);
    let first = t.elapsed();
    r.a.set_caret(text.len() / 2);
    draw(&mut r, &mut bmp);
    let n = 200;
    let t = Instant::now();
    for _ in 0..n {
        r.typed("x");
        draw(&mut r, &mut bmp);
    }
    let keystroke = t.elapsed() / n;
    let t = Instant::now();
    for _ in 0..n {
        r.key(KeyName::Backspace, none());
        draw(&mut r, &mut bmp);
    }
    let backspace = t.elapsed() / n;
    let t = Instant::now();
    for _ in 0..50 {
        r.key(KeyName::PageDown, none());
        draw(&mut r, &mut bmp);
    }
    let page = t.elapsed() / 50;
    let t = Instant::now();
    for _ in 0..50 {
        r.a.wheel(&mut r.gfx, r.area, (10.0, 10.0), (0.0, -120.0));
        draw(&mut r, &mut bmp);
    }
    let wheel = t.elapsed() / 50;
    r.key(KeyName::Home, ctrl());
    draw(&mut r, &mut bmp);
    let (track, thumb) = r.a.bars(&mut r.gfx, r.area).0.expect("a vertical bar");
    let grab = (thumb.x + thumb.w / 2.0, thumb.y + 2.0);
    r.press(grab, none());
    let t = Instant::now();
    for k in 1..=50 {
        let y = grab.1 + (track.h - thumb.h) * k as f32 / 50.0;
        r.drag((grab.0, y));
        draw(&mut r, &mut bmp);
    }
    let thumb_drag = t.elapsed() / 50;
    r.release((grab.0, track.bottom()));
    let t = Instant::now();
    r.key(KeyName::End, ctrl());
    draw(&mut r, &mut bmp);
    let jump = t.elapsed();
    let t = Instant::now();
    let found = r.a.set_find("dolor", FindOptions::default());
    let find = t.elapsed();
    let t = Instant::now();
    let blind = r.a.set_find(
        "DoLoR",
        FindOptions {
            match_case: true,
            whole_word: false,
        },
    );
    let case = t.elapsed();
    let t = Instant::now();
    r.a.set_find("çay", FindOptions::default());
    let folded = t.elapsed();
    r.a.set_find("dolor", FindOptions::default());
    let t = Instant::now();
    r.a.set_caret(text.len() / 3);
    r.typed("dolor ");
    draw(&mut r, &mut bmp);
    let typed_with_find = t.elapsed();
    let t = Instant::now();
    let replaced = r.a.replace_all("DOLOR");
    let replace_all = t.elapsed();
    let t = Instant::now();
    r.a.undo();
    let undo_all = t.elapsed();
    println!(
        "text: {} bytes, {} paragraphs",
        text.len(),
        r.a.paragraphs()
    );
    println!("first draw: {first:?}");
    println!("keystroke + draw (mid text): {keystroke:?}");
    println!("backspace + draw: {backspace:?}");
    println!("page down + draw: {page:?}");
    println!("wheel + draw: {wheel:?}");
    println!("thumb drag step + draw: {thumb_drag:?}");
    println!("ctrl+end + draw: {jump:?}");
    println!("find, case-blind, {} matches: {find:?}", found.total);
    println!("find, match case, {} matches: {case:?}", blind.total);
    println!("find, non-ASCII query: {folded:?}");
    println!("keystroke with find active + draw: {typed_with_find:?}");
    println!("replace all ({replaced}): {replace_all:?}; its undo: {undo_all:?}");
}
