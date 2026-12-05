//! The ignored TK-27 timing matrix and specimens.

use super::*;
use std::time::{Duration, Instant};

fn report(name: &str, samples: &mut [Duration]) {
    samples.sort_unstable();
    let at = |p: usize| samples[(samples.len() * p).div_ceil(100) - 1].as_secs_f64() * 1000.0;
    println!(
        "{name}: p50={:.3} ms p95={:.3} ms (n={})",
        at(50),
        at(95),
        samples.len()
    );
}

#[test]
#[ignore]
fn request_line_release_timings() {
    for scale in [1.0, 1.5] {
        let mut rig = Rig::new(scale);
        let mut p = rig.paint();
        p.paragraph(
            Face::Mono,
            SIZE,
            0.0,
            0.0,
            WIDTH,
            "0123456789 abcdefghijklm {} [] : ,",
            LIGHT.text,
        );
        for bytes in [64 * 1024, 1024 * 1024, REQUEST_CAP] {
            for rich in [false, true] {
                let mut samples: [Vec<Duration>; 6] = Default::default();
                for i in 0..20 {
                    let text = request(bytes, rich, 100 + i);
                    rig.gfx.release_caches();
                    let t = Instant::now();
                    let mut m = model(&text);
                    let mut long = LongText::new();
                    // A zero-height request below the text box initializes the source and heights.
                    rig.frame(&mut long, &m, -1.0, 0.0);
                    samples[0].push(t.elapsed());
                    let mut height = 0.0_f64;
                    let mut f = Frame::default();
                    for (k, part) in [0.0, 0.5, 1.0].into_iter().enumerate() {
                        start();
                        let t = Instant::now();
                        f = rig.frame(
                            &mut long,
                            &m,
                            (height * part - VIEW * f64::from(part == 1.0)).max(0.0),
                            VIEW,
                        );
                        rig.draw(&mut long, &m, f, &LIGHT, true);
                        samples[k + 1].push(t.elapsed());
                        frame_bound(&take());
                        height = f.height;
                    }
                    let seam = reference(&text[..WHOLE_TEXT_LIMIT + CAP])[2].end;
                    m.caret = seam;
                    m.anchor = seam;
                    m.upstream = true;
                    start();
                    let t = Instant::now();
                    rig.key(&mut long, &mut m, KeyName::Down, shift());
                    samples[4].push(t.elapsed());
                    bounded(&take());
                    assert!(m.caret > seam && m.caret <= seam + CAP);
                    m.clear_selection();
                    for _ in 0..50 {
                        let t = Instant::now();
                        f = rig.frame(&mut long, &m, f.top, VIEW);
                        rig.draw(&mut long, &m, f, &LIGHT, true);
                        samples[5].push(t.elapsed());
                    }
                }
                println!("scale {scale} bytes {bytes} punctuation {rich}");
                for (name, samples) in [
                    "copy and index",
                    "first paint",
                    "cold 50%",
                    "cold end",
                    "Shift+Down",
                    "redraw",
                ]
                .into_iter()
                .zip(&mut samples)
                {
                    report(name, samples);
                }
            }
        }
    }
    specimen();
}

fn specimen() {
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(
        || std::path::PathBuf::from("target"),
        std::path::PathBuf::from,
    );
    let target = target.join("specimen");
    std::fs::create_dir_all(&target).unwrap();
    for scale in [1.0, 1.5] {
        for (pal, name) in [(&LIGHT, "light"), (&DARK, "dark")] {
            let mut r = Rig::new(scale);
            let mut m = model(&bidi_text());
            m.anchor = CAP;
            m.caret = CAP + "abc אבג".len();
            let mut long = LongText::new();
            let y = r.caret(&mut long, &m).y;
            let f = r.frame(&mut long, &m, (f64::from(y) - 92.0).max(0.0), 300.0);
            r.draw(&mut long, &m, f, pal, true);
            r.bitmap
                .write_png(&target.join(format!("tk27-seam-bidi-{name}-{scale}.png")))
                .unwrap();

            let giant = format!("a{}", "\u{301}".repeat(CAP + 41));
            let text = format!(
                "{}OPEN {giant} CLOSE{}",
                "x".repeat(CAP),
                "z".repeat(CAP * 3)
            );
            let mut m = model(&text);
            m.anchor = CAP + "OPEN ".len();
            m.caret = m.anchor + giant.len();
            let y = r.caret(&mut long, &m).y;
            let f = r.frame(&mut long, &m, (f64::from(y) - 92.0).max(0.0), 300.0);
            r.draw(&mut long, &m, f, pal, true);
            r.bitmap
                .write_png(&target.join(format!("tk27-giant-grapheme-{name}-{scale}.png")))
                .unwrap();
        }
    }
}
