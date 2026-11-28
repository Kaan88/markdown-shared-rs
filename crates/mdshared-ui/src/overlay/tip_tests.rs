use super::*;
use crate::gfx::Gfx;
use crate::overlay::draw_dialog_button;
use crate::theme::{DARK, LIGHT};
use mdshared_text::{Bitmap, fixed_fonts};

const W: f32 = 520.0;
const H: f32 = 400.0;
const ANCHOR: Rect = Rect::new(220.0, 120.0, 80.0, 32.0);
const TEXT: &str = "Copies the selected files into your library and leaves the originals where \
                   they are. You can review the destination and the name of each new file before \
                   anything is written.";

fn image(pal: &Palette, scale: f32, paint: impl FnOnce(&mut Painter<'_>)) -> Bitmap {
    let mut bmp = Bitmap::new((W * scale) as u32, (H * scale) as u32);
    bmp.clear(pal.page);
    paint(&mut Painter::new(&mut bmp, &mut Gfx::new(), scale));
    bmp
}

fn measure<T>(f: impl FnOnce(&mut Painter<'_>) -> T) -> T {
    f(&mut Painter::new(
        &mut Bitmap::new(1, 1),
        &mut Gfx::new(),
        1.0,
    ))
}

fn tip(p: &mut Painter<'_>, text: &str, anchor: Rect) -> WrappedTip {
    Bubble::tip_wrapped(p, text, anchor, W, H, 340.0)
}

#[test]
fn one_line_draws_the_same_pixels_as_the_old_tip() {
    let text = "Saved to the library.";
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            for anchor in [ANCHOR, Rect::new(200.3, 370.2, 83.4, 24.0)] {
                let old = image(pal, scale, |p| {
                    Bubble::tip(p, text, anchor, W, H).draw(p, pal)
                });
                let new = image(pal, scale, |p| tip(p, text, anchor).draw(p, pal));
                assert!(
                    old.pixels == new.pixels,
                    "{anchor:?}, {scale}, dark {}",
                    pal.dark
                );
            }
        }
    }
}

#[test]
fn long_text_wraps_within_the_requested_width() {
    measure(|p| {
        let bubble = tip(p, TEXT, ANCHOR);
        assert_eq!(bubble.rect().w, 340.0);
        assert!(bubble.rect().h > 26.0);
        let fractional_limit = Bubble::tip_wrapped(p, TEXT, ANCHOR, W, H, 200.5);
        assert!(fractional_limit.rect().w <= 200.5);
        assert!(fractional_limit.rect().h > bubble.rect().h);
    });
}

/// Renders independently chosen lines using the old tooltip frame.
fn explicit_lines(p: &mut Painter<'_>, rect: Rect, text: &str) {
    Bubble {
        kind: Kind::Tip,
        rect,
        text: String::new(),
    }
    .draw(p, &LIGHT);
    p.paragraph(
        Face::Ui,
        12.0,
        rect.x + 9.0,
        rect.y + 7.0,
        rect.w - 18.0,
        text,
        LIGHT.text,
    );
}

#[test]
fn a_word_that_fits_an_empty_line_is_moved_there_whole() {
    // There is room for a few letters of the next word, but not the whole word.
    let text = "orchard another harvest";
    let lines = "orchard\nanother\nharvest";
    let (limit, rect) = measure(|p| {
        let column = ["orchard a", "another h", "harvest"]
            .into_iter()
            .map(|prefix| p.measure(Face::Ui, 12.0, prefix))
            .fold(0.0, f32::max)
            .ceil()
            + 1.0;
        let limit = column + 18.0;
        let rect = Bubble::tip_wrapped(p, text, ANCHOR, W, H, limit).rect();
        assert_eq!(
            rect.h,
            (p.paragraph_height(Face::Ui, 12.0, column, lines) + 14.0).ceil()
        );
        (limit, rect)
    });
    let actual = image(&LIGHT, 1.0, |p| {
        Bubble::tip_wrapped(p, text, ANCHOR, W, H, limit).draw(p, &LIGHT);
    });
    let expected = image(&LIGHT, 1.0, |p| explicit_lines(p, rect, lines));
    assert!(
        actual.pixels == expected.pixels,
        "the next word was not moved whole"
    );
}

#[test]
fn an_overwide_word_breaks_between_unicode_characters_without_losing_any() {
    let chunk = "é".repeat(12);
    let last = "é".repeat(5);
    let word = format!("{chunk}{chunk}{last}");
    let lines = format!("{chunk}\n{chunk}\n{last}");
    let limit = measure(|p| p.measure(Face::Ui, 12.0, &chunk).ceil() + 19.0);
    let bubble = measure(|p| Bubble::tip_wrapped(p, &word, ANCHOR, W, H, limit));
    let actual = image(&LIGHT, 1.0, |p| bubble.draw(p, &LIGHT));
    let expected = image(&LIGHT, 1.0, |p| {
        let rect = bubble.rect();
        assert_eq!(
            rect.h,
            (p.paragraph_height(Face::Ui, 12.0, rect.w - 18.0, &lines) + 14.0).ceil()
        );
        explicit_lines(p, rect, &lines);
    });
    assert!(
        actual.pixels == expected.pixels,
        "the chunks did not draw in full"
    );
}

#[test]
fn the_tip_sits_below_its_anchor_with_an_eight_pixel_side_margin_in_a_520_pixel_window() {
    measure(|p| {
        let left = Rect::new(8.0, 120.0, 80.0, 32.0);
        let right = Rect::new(432.0, 120.0, 80.0, 32.0);
        let left_tip = tip(p, TEXT, left).rect();
        let right_tip = tip(p, TEXT, right).rect();
        let wide = Bubble::tip_wrapped(p, TEXT, right, W, H, 600.0).rect();
        assert_eq!(left_tip.x, 8.0);
        assert_eq!(right_tip.right(), W - 8.0);
        assert_eq!(wide.w, W - 16.0);
        assert_eq!(wide.right(), W - 8.0);
        for rect in [left_tip, right_tip, wide] {
            assert_eq!(rect.y, right.bottom() + 6.0);
        }
    });
}

#[test]
fn the_tip_flips_above_when_it_would_use_the_bottom_margin() {
    measure(|p| {
        let below = tip(p, TEXT, ANCHOR).rect();
        // The frame could fit below if it used four of the last eight pixels.
        let bottom = Rect::new(432.0, H - 4.0 - below.h - 6.0 - 32.0, 80.0, 32.0);
        let above = tip(p, TEXT, bottom).rect();
        assert_eq!(above.bottom(), bottom.y - 6.0);
        assert_eq!(above.right(), W - 8.0);
    });
}

#[test]
fn hard_line_breaks_are_kept_even_when_all_the_words_would_fit_on_one_line() {
    measure(|p| {
        for text in ["one\r\ntwo", "one\ntwo", "one\u{2028}two", "one\u{2029}two"] {
            assert!(tip(p, text, ANCHOR).rect().h > 26.0, "{text:?}");
        }
    });
}

fn assert_draws_like_a_newline(control: char) {
    let text = format!("Save{control}Close");
    let draw = |text| image(&LIGHT, 1.0, |p| tip(p, text, ANCHOR).draw(p, &LIGHT));
    let rect = measure(|p| tip(p, &text, ANCHOR).rect());
    assert!(
        rect.h > 26.0,
        "{control:?} must make room for a second line"
    );
    assert!(
        draw(&text).pixels == draw("Save\nClose").pixels,
        "{control:?}"
    );
}

#[test]
fn a_vertical_tab_is_drawn_as_a_hard_line_break() {
    assert_draws_like_a_newline('\u{b}');
}

#[test]
fn a_form_feed_is_drawn_as_a_hard_line_break() {
    assert_draws_like_a_newline('\u{c}');
}

#[test]
fn a_next_line_control_is_drawn_as_a_hard_line_break() {
    assert_draws_like_a_newline('\u{85}');
}

#[test]
fn the_first_ink_column_of_a_j_at_the_start_of_a_line_is_drawn() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/tip-overhang.ttf");
    let fonts = fixed_fonts(&[&path]).unwrap();
    let mut gfx = Gfx::with_fonts(&fonts);
    let text = "Copy\njust this";
    let mut actual = Bitmap::new(W as u32, H as u32);
    actual.clear(LIGHT.page);
    let rect = {
        let mut p = Painter::new(&mut actual, &mut gfx, 1.0);
        let bubble = tip(&mut p, text, ANCHOR);
        bubble.draw(&mut p, &LIGHT);
        bubble.rect()
    };
    let mut render = |paint: &dyn Fn(&mut Painter<'_>)| {
        let mut bmp = Bitmap::new(W as u32, H as u32);
        bmp.clear(LIGHT.page);
        paint(&mut Painter::new(&mut bmp, &mut gfx, 1.0));
        bmp
    };
    let frame = render(&|p| draw_tip_frame(p, &LIGHT, rect));
    let expected = render(&|p| explicit_lines(p, rect, text));
    let bg = frame.pixels.as_chunks::<4>().0;
    let full = expected.pixels.as_chunks::<4>().0;
    let rendered = actual.pixels.as_chunks::<4>().0;
    let rows = rect.cy() as usize..(rect.bottom() - 1.0) as usize;
    let pixel = |x, y| y * expected.width as usize + x;
    let first_x = (rect.x as usize + 1..(rect.x + 9.0) as usize)
        .find(|&x| rows.clone().any(|y| full[pixel(x, y)] != bg[pixel(x, y)]))
        .expect("the test font's j has ink left of the text column");
    for y in rows {
        let i = pixel(first_x, y);
        assert_eq!(rendered[i], full[i], "first column of ink at {first_x},{y}");
    }
}

fn assert_empty_tip(p: &mut Painter<'_>, bubble: &WrappedTip) {
    assert_eq!(bubble.rect(), Rect::default());
    assert_eq!(bubble.bounds(), Rect::default());
    assert_eq!(bubble.presence_bounds(), Rect::default());
    bubble.draw(p, &LIGHT);
    bubble.draw_presence(p, &LIGHT, 0.5);
}

#[test]
fn a_non_finite_or_negative_width_limit_draws_nothing_and_has_empty_bounds() {
    let bare = image(&LIGHT, 1.0, |_| {});
    for limit in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -340.0] {
        let actual = image(&LIGHT, 1.0, |p| {
            let bubble = Bubble::tip_wrapped(p, TEXT, ANCHOR, W, H, limit);
            assert_empty_tip(p, &bubble);
        });
        assert!(actual.pixels == bare.pixels, "limit {limit}");
    }
}

#[test]
fn a_non_finite_anchor_draws_nothing_and_has_empty_bounds() {
    let bare = image(&LIGHT, 1.0, |_| {});
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        for anchor in [
            Rect { x: bad, ..ANCHOR },
            Rect { y: bad, ..ANCHOR },
            Rect { w: bad, ..ANCHOR },
            Rect { h: bad, ..ANCHOR },
        ] {
            let actual = image(&LIGHT, 1.0, |p| {
                let bubble = tip(p, TEXT, anchor);
                assert_empty_tip(p, &bubble);
            });
            assert!(actual.pixels == bare.pixels, "anchor {anchor:?}");
        }
    }
}

#[test]
fn huge_windows_in_logical_or_device_pixels_draw_no_tip_and_have_empty_bounds() {
    for (w, h, scale) in [
        (f32::MAX, H, 1.0),
        (W, f32::MAX, 1.0),
        (500_000_000.0, H, 4.0),
        (W, 500_000_000.0, 4.0),
    ] {
        let bare = image(&LIGHT, scale, |_| {});
        let actual = image(&LIGHT, scale, |p| {
            let bubble = Bubble::tip_wrapped(p, TEXT, ANCHOR, w, h, 340.0);
            assert_empty_tip(p, &bubble);
        });
        assert!(actual.pixels == bare.pixels, "window {w} x {h} at {scale}");
    }
}

#[test]
fn a_tall_tooltip_stays_inside_the_top_and_bottom_margins() {
    let area_h = 60.0;
    let bubble = measure(|p| Bubble::tip_wrapped(p, TEXT, ANCHOR, W, area_h, 180.0));
    assert_eq!(bubble.rect().y, 8.0);
    assert_eq!(bubble.rect().bottom(), area_h - 8.0);
    let bmp = image(&LIGHT, 1.0, |p| bubble.draw(p, &LIGHT));
    // Check that the paragraph doesn't paint over the bottom border or into the shadow below.
    let frame = image(&LIGHT, 1.0, |p| draw_tip_frame(p, &LIGHT, bubble.rect()));
    let last_row = ((bubble.rect().bottom() - 1.0) as u32 * bmp.width * 4) as usize;
    assert!(bmp.pixels[last_row..] == frame.pixels[last_row..]);
}

#[test]
fn frame_text_and_shadow_fade_in_place_with_legacy_tip_damage_bounds() {
    let scale = 1.5;
    let bubble = measure(|p| tip(p, TEXT, ANCHOR));
    let legacy = Bubble {
        kind: Kind::Tip,
        rect: bubble.rect(),
        text: String::new(),
    };
    assert_eq!(bubble.bounds(), legacy.bounds());
    assert_eq!(bubble.presence_bounds(), legacy.presence_bounds());
    let draw = |t| image(&DARK, scale, |p| bubble.draw_presence(p, &DARK, t));
    let plain = image(&DARK, scale, |p| bubble.draw(p, &DARK));
    let bare = image(&DARK, scale, |_| {});
    let half = draw(0.5);
    assert!(draw(0.0).pixels == bare.pixels);
    assert!(draw(1.0).pixels == plain.pixels);
    assert!(half.pixels != plain.pixels && half.pixels != bare.pixels);
    for (i, ((under, full), faded)) in bare
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(plain.pixels.as_chunks::<4>().0)
        .zip(half.pixels.as_chunks::<4>().0)
        .enumerate()
    {
        if faded != under || full != under {
            let x = (i % plain.width as usize) as f32 / scale;
            let y = (i / plain.width as usize) as f32 / scale;
            assert!(bubble.presence_bounds().contains(x, y), "{x}, {y}");
            for channel in 0..3 {
                let sum = u16::from(under[channel]) + u16::from(full[channel]);
                assert!(sum.abs_diff(2 * u16::from(faded[channel])) <= 2, "{x}, {y}");
            }
        }
    }
}

#[test]
fn unusable_geometry_draws_nothing_and_unusual_text_can_be_laid_out() {
    let bare = image(&LIGHT, 1.0, |_| {});
    let unshown = image(&LIGHT, 1.0, |p| {
        for (w, h, limit) in [(0.0, H, 340.0), (W, f32::NAN, 340.0), (W, H, 12.0)] {
            let bubble = Bubble::tip_wrapped(p, TEXT, ANCHOR, w, h, limit);
            assert_eq!(bubble.presence_bounds(), Rect::default());
            bubble.draw_presence(p, &LIGHT, 0.5);
        }
    });
    assert!(bare.pixels == unshown.pixels);
    image(&LIGHT, 1.0, |p| {
        let long = format!("{}👩‍💻", "a".repeat(16 * 1024 - 1));
        for text in ["", "\0\t\u{0301}\u{200d} 👩‍💻 אב", &long] {
            let bubble = Bubble::tip_wrapped(p, text, ANCHOR, W, H, 20.0);
            assert!(bubble.bubble.text.len() <= 16 * 1024);
            bubble.draw_presence(p, &LIGHT, 0.5);
        }
    });
}

#[test]
#[ignore = "writes a picture to look at"]
fn wrapped_tip_specimen() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    let hard_break = "A line can end before the column is full.\u{c}just like this.";
    for (pal, theme) in [(&LIGHT, "light"), (&DARK, "dark")] {
        for (scale, suffix) in [(1.0, ""), (1.5, "-150")] {
            let picture = image(pal, scale, |p| {
                let upper = Rect::new(24.0, 36.0, 110.0, 32.0);
                let lower = Rect::new(386.0, 354.0, 110.0, 32.0);
                for (anchor, label, text) in [
                    (upper, "Copies (below)", TEXT),
                    (lower, "Hard break (above)", hard_break),
                ] {
                    draw_dialog_button(p, pal, anchor, label, false, true, false);
                    tip(p, text, anchor).draw(p, pal);
                }
            });
            picture
                .write_png(&out.join(format!("wrapped-tip-{theme}{suffix}.png")))
                .unwrap();
        }
    }
}
