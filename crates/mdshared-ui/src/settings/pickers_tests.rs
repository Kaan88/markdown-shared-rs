//! Choice rows drawn as pictures on the inline page (theme cards, layout previews, swatches),
//! an action button's icon, an inline slider's value, and the two style fields added with them
//! (`Style::on_pill`, K-seg, and `Style::card_fill`).
//!
//! The sheet: `cargo test -p mdshared-ui settings_pickers_sheet -- --ignored`, then open
//! target/specimen/settings-pickers.png and settings-pickers-150.png.

use super::{
    Form, LayoutPreview, Outcome, PICKER_GAP, Row, SWATCH, SWATCH_GAP, Style, THEME_CARD_H,
    THEME_CARD_W, ThemeCard, ThemePreview, Value,
};
use crate::gfx::{Gfx, Painter, Rect, Rgb};
use crate::glyph;
use crate::keys::{KeyName, Mods};
use crate::theme::{DARK, LIGHT, Palette};
use mdshared_text::Bitmap;

const THEMES: u32 = 1;
const LAYOUT: u32 = 2;
const ACCENT: u32 = 3;
const RADIUS: u32 = 4;
const PLAY: u32 = 5;
const DENSITY: u32 = 6;

const SWATCHES: [Rgb; 4] = [[0, 95, 184], [15, 123, 95], [122, 63, 191], [196, 43, 28]];

fn rows() -> Vec<Row> {
    vec![
        Row::header("Theme"),
        Row::choice(
            THEMES,
            "Theme",
            &["System", "Light", "Dark", "Warm", "Cool"],
            0,
        ),
        Row::header("Layout"),
        Row::choice(LAYOUT, "Layout", &["Right", "List only"], 0),
        Row::choice(DENSITY, "Density", &["Compact", "Regular"], 1),
        Row::header("Colour"),
        Row::choice(ACCENT, "Accent", &["Blue", "Green", "Violet", "Red"], 0),
        Row::number(RADIUS, "Corner radius", 8, 0, 16).unit("px"),
        Row::action(PLAY, "Sound", "Play a sound"),
    ]
}

fn cards() -> Vec<ThemeCard> {
    let l = ThemePreview::of(&LIGHT);
    let d = ThemePreview::of(&DARK);
    vec![
        ThemeCard::split("System", l, d),
        ThemeCard::new("Light", l),
        ThemeCard::new("Dark", d),
        ThemeCard::new("Warm", l),
        ThemeCard::new("Cool", l),
    ]
}

fn layouts() -> Vec<LayoutPreview> {
    vec![
        LayoutPreview::new("Reading pane on the right", &[2.0, 3.0, 5.0], Some(1)),
        LayoutPreview::new("List only", &[2.2, 7.8], Some(1)),
    ]
}

fn marked(mut f: Form) -> Form {
    assert!(f.show_as_theme_cards(THEMES, cards()));
    assert!(f.show_as_layouts(LAYOUT, layouts()));
    assert!(f.show_as_swatches(ACCENT, SWATCHES.to_vec()));
    assert!(f.show_as_slider(RADIUS));
    assert!(f.button_icon(PLAY, glyph::PLAY));
    f
}

fn page(column: f32) -> Form {
    marked(Form::new("", rows()).inline(column))
}

const PAGE: Rect = Rect {
    x: 10.0,
    y: 10.0,
    w: 900.0,
    h: 900.0,
};

fn drawn(f: &mut Form, pal: &Palette, ground: Rgb, scale: f32, page: Rect) -> Bitmap {
    let (w, h) = (
        ((page.right() + 10.0) * scale) as u32,
        ((page.bottom() + 10.0) * scale) as u32,
    );
    let mut bmp = Bitmap::new(w, h);
    bmp.clear(ground);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        f.draw(&mut p, pal, page, false);
    }
    bmp
}

fn pixel(b: &Bitmap, x: f32, y: f32, scale: f32) -> Rgb {
    let (x, y) = ((x * scale) as usize, (y * scale) as usize);
    let i = (y * b.width as usize + x) * 4;
    [b.pixels[i + 2], b.pixels[i + 1], b.pixels[i]]
}

fn row_of(f: &Form, id: u32) -> usize {
    f.rows().iter().position(|r| r.id() == Some(id)).unwrap()
}

fn click(f: &mut Form, r: Rect) -> Outcome {
    f.press(r.cx(), r.cy(), Mods::default(), 1);
    f.release(r.cx(), r.cy())
}

#[test]
fn a_dialog_draws_marked_rows_as_it_always_has() {
    for pal in [&LIGHT, &DARK] {
        let mut plain = Form::new("T", rows()).single_page();
        let mut with = marked(Form::new("T", rows()).single_page());
        // The slider and the icon are the dialog's too: compare without them.
        let mut plain2 = Form::new("T", rows()).single_page();
        plain2.show_as_slider(RADIUS);
        plain2.button_icon(PLAY, glyph::PLAY);
        let win = Rect::new(0.0, 0.0, 800.0, 700.0);
        let a = drawn(&mut plain2, pal, [0; 3], 1.0, win);
        let b = drawn(&mut with, pal, [0; 3], 1.0, win);
        assert!(a.pixels == b.pixels);
        let c = drawn(&mut plain, pal, [0; 3], 1.0, win);
        assert!(c.pixels != b.pixels, "the icon and the slider show");
        assert_eq!(with.option_rect(row_of(&with, THEMES), 0), Rect::default());
    }
}

#[test]
fn theme_cards_are_their_size_in_lines_that_fit_the_column_and_stand_outside_the_card() {
    let mut f = page(820.0);
    drawn(&mut f, &LIGHT, [0; 3], 1.0, PAGE);
    let i = row_of(&f, THEMES);
    let row = f.rect_of_row(i);
    assert_eq!(row.h, THEME_CARD_H);
    for k in 0..5 {
        let r = f.option_rect(i, k);
        assert_eq!((r.w, r.h), (THEME_CARD_W, THEME_CARD_H));
        assert_eq!(r.x, PAGE.x + k as f32 * (THEME_CARD_W + PICKER_GAP));
        assert_eq!(r.y, row.y);
    }
    assert_eq!(f.option_rect(i, 5), Rect::default());
    // The Theme group has no card of its own: its only row stands on the page.
    assert_eq!(f.group_rect(0), Rect::default());
    // A column for three a line: two lines.
    let mut f = page(3.0 * THEME_CARD_W + 2.0 * PICKER_GAP + 5.0);
    drawn(&mut f, &LIGHT, [0; 3], 1.0, PAGE);
    assert_eq!(f.rect_of_row(i).h, 2.0 * THEME_CARD_H + PICKER_GAP);
    let r = f.option_rect(i, 3);
    assert_eq!(
        (r.x, r.y),
        (PAGE.x, f.rect_of_row(i).y + THEME_CARD_H + PICKER_GAP)
    );
}

#[test]
fn a_click_or_a_key_on_a_picture_chooses_its_option() {
    let mut f = page(820.0);
    drawn(&mut f, &LIGHT, [0; 3], 1.0, PAGE);
    let (t, l, a) = (row_of(&f, THEMES), row_of(&f, LAYOUT), row_of(&f, ACCENT));
    let changed = |id, k| Outcome::Changed {
        id,
        value: Value::Choice(k),
    };
    assert_eq!(
        {
            let r = f.option_rect(t, 3);
            click(&mut f, r)
        },
        changed(THEMES, 3)
    );
    assert_eq!(
        {
            let r = f.option_rect(l, 1);
            click(&mut f, r)
        },
        changed(LAYOUT, 1)
    );
    assert_eq!(
        {
            let r = f.option_rect(a, 2);
            click(&mut f, r)
        },
        changed(ACCENT, 2)
    );
    // Between two swatches: nothing.
    let gap = f.option_rect(a, 0);
    let (x, y) = (gap.right() + SWATCH_GAP / 2.0, gap.cy());
    f.press(x, y, Mods::default(), 1);
    assert_eq!(f.release(x, y), Outcome::None);
    // The keys: Right, End, Enter round.
    f.focus_row(ACCENT);
    assert_eq!(
        f.key(&KeyName::Right, Mods::default(), None),
        changed(ACCENT, 3)
    );
    assert_eq!(
        f.key(&KeyName::Enter, Mods::default(), None),
        changed(ACCENT, 0)
    );
    f.focus_row(THEMES);
    assert_eq!(
        f.key(&KeyName::End, Mods::default(), None),
        changed(THEMES, 4)
    );
    assert_eq!(f.value(THEMES), Some(Value::Choice(4)));
}

#[test]
fn layout_previews_share_the_row_and_swatches_sit_at_the_right() {
    let mut f = page(820.0);
    drawn(&mut f, &LIGHT, [0; 3], 1.0, PAGE);
    let l = row_of(&f, LAYOUT);
    let row = f.rect_of_row(l);
    assert_eq!(row.h, 12.0 + 60.0 + 6.0 + 16.0 + 12.0);
    let (a, b) = (f.option_rect(l, 0), f.option_rect(l, 1));
    assert_eq!(a.w, b.w);
    assert_eq!(a.x, row.x + 14.0);
    assert_eq!(b.right(), row.right() - 14.0);
    assert_eq!(b.x - a.right(), PICKER_GAP);
    let s = row_of(&f, ACCENT);
    let row = f.rect_of_row(s);
    let last = f.option_rect(s, 3);
    assert_eq!(last.right(), row.right() - 14.0);
    assert_eq!((last.w, last.h), (SWATCH, SWATCH));
    assert_eq!(f.option_rect(s, 0).x, last.x - 3.0 * (SWATCH + SWATCH_GAP));
}

#[test]
fn the_pictures_draw_in_their_colours() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            let mut f = page(820.0);
            f.set_value(ACCENT, Value::Choice(1));
            let bmp = drawn(&mut f, pal, [7, 99, 7], scale, PAGE);
            let s = row_of(&f, ACCENT);
            // A swatch not chosen: its colour at its middle; the chosen one ticked in white.
            let r = f.option_rect(s, 2);
            assert_eq!(pixel(&bmp, r.cx(), r.y + 4.0, scale), SWATCHES[2]);
            let on = f.option_rect(s, 1);
            assert_eq!(pixel(&bmp, on.x + 3.0, on.cy(), scale), SWATCHES[1]);
            // The ring around the chosen one is the text colour.
            let ring = pixel(&bmp, on.cx(), on.y - 3.0, scale);
            assert!(
                (0..3).all(|c| ring[c].abs_diff(pal.text[c]) <= 2),
                "{ring:?}"
            );
            // The chosen theme card's edge is the accent; another's the line.
            let t = row_of(&f, THEMES);
            let c0 = f.option_rect(t, 0);
            assert_eq!(pixel(&bmp, c0.x + 0.5, c0.cy(), scale), pal.accent);
            let c1 = f.option_rect(t, 1);
            assert_eq!(pixel(&bmp, c1.x + 0.2, c1.cy(), scale), pal.line);
            // Between two theme cards: the page.
            assert_eq!(
                pixel(&bmp, c0.right() + PICKER_GAP / 2.0, c0.cy(), scale),
                [7, 99, 7]
            );
        }
    }
}

#[test]
fn an_inline_slider_shows_its_value_after_the_track_and_still_moves() {
    let mut f = page(820.0);
    drawn(&mut f, &LIGHT, [0; 3], 1.0, PAGE);
    let i = row_of(&f, RADIUS);
    let c = f.control_rect(i);
    let track = f.slider_rect(i);
    assert_eq!(c.w, 260.0);
    assert_eq!(track.x, c.x);
    assert_eq!(track.right(), c.right() - 48.0);
    f.press(track.right() - 1.0, track.cy(), Mods::default(), 1);
    assert_eq!(f.value(RADIUS), Some(Value::Number(16)));
    f.release(track.right() - 1.0, track.cy());
}

#[test]
fn a_buttons_icon_widens_it_and_it_still_acts() {
    let mut plain = Form::new("", rows()).inline(820.0);
    let mut f = page(820.0);
    drawn(&mut plain, &LIGHT, [0; 3], 1.0, PAGE);
    drawn(&mut f, &LIGHT, [0; 3], 1.0, PAGE);
    let i = row_of(&f, PLAY);
    assert_eq!(f.control_rect(i).w, plain.control_rect(i).w + 20.0);
    assert_eq!(
        {
            let r = f.control_rect(i);
            click(&mut f, r)
        },
        Outcome::Action(PLAY)
    );
    assert!(f.button_icon(PLAY, ""));
    drawn(&mut f, &LIGHT, [0; 3], 1.0, PAGE);
    assert_eq!(f.control_rect(i).w, plain.control_rect(i).w);
    assert!(!f.button_icon(99, glyph::PLAY));
}

#[test]
fn marks_on_rows_of_other_kinds_or_with_too_few_pictures_draw_what_there_is() {
    let mut f = Form::new("", rows()).inline(820.0);
    assert!(!f.show_as_swatches(PLAY, vec![[1, 2, 3]]));
    assert!(f.show_as_swatches(ACCENT, vec![[1, 2, 3]]));
    assert!(f.show_as_theme_cards(THEMES, vec![]));
    assert!(f.show_as_layouts(
        LAYOUT,
        vec![LayoutPreview::new("x", &[f32::NAN, -1.0], Some(9))]
    ));
    let bmp = drawn(&mut f, &DARK, [0; 3], 1.0, PAGE);
    assert!(!bmp.pixels.is_empty());
    let a = row_of(&f, ACCENT);
    assert_ne!(f.option_rect(a, 0), Rect::default());
    assert_eq!(f.option_rect(a, 1), Rect::default());
    let t = row_of(&f, THEMES);
    assert_eq!(f.option_rect(t, 0), Rect::default());
    // The keys reach only the pictures drawn: one swatch, so End and Enter stay on it.
    f.focus_row(ACCENT);
    assert_eq!(f.key(&KeyName::End, Mods::default(), None), Outcome::None);
    assert_eq!(f.key(&KeyName::Right, Mods::default(), None), Outcome::None);
    assert_eq!(f.key(&KeyName::Enter, Mods::default(), None), Outcome::None);
    assert_eq!(f.value(ACCENT), Some(Value::Choice(0)));
    // No theme cards: the row is its segments or dropdown again, with its label's height.
    assert!(f.rect_of_row(t).h < THEME_CARD_H);
    f.set_rows(rows());
    drawn(&mut f, &DARK, [0; 3], 1.0, PAGE);
    assert_ne!(
        f.option_rect(a, 0),
        Rect::default(),
        "kept through set_rows"
    );
}

#[test]
fn the_on_pill_style_draws_the_chosen_neutral_segment_in_the_on_colour() {
    for pal in [&LIGHT, &DARK] {
        let mut s = Style::CLASSIC;
        s.neutral_segments = true;
        let mut old = Form::new("", rows()).inline(820.0).style(s);
        s.on_pill = true;
        let mut f = Form::new("", rows()).inline(820.0).style(s);
        let a = drawn(&mut old, pal, [0; 3], 1.0, PAGE);
        let b = drawn(&mut f, pal, [0; 3], 1.0, PAGE);
        let i = row_of(&f, DENSITY);
        let seg = f.segment_rect(i, 1);
        assert_eq!(pixel(&b, seg.x + 3.0, seg.cy(), 1.0), pal.on);
        assert_ne!(pixel(&a, seg.x + 3.0, seg.cy(), 1.0), pal.on);
        // The other segment is untouched.
        let other = f.segment_rect(i, 0);
        assert_eq!(
            pixel(&a, other.x + 3.0, other.cy(), 1.0),
            pixel(&b, other.x + 3.0, other.cy(), 1.0)
        );
    }
}

#[test]
fn the_card_fill_style_fills_the_cards_and_none_is_the_kits() {
    let mut s = Style::CLASSIC;
    s.card_fill = Some([1, 2, 3]);
    let mut f = Form::new("", rows()).inline(820.0).style(s);
    let bmp = drawn(&mut f, &DARK, [0; 3], 1.0, PAGE);
    let card = f.group_rect(1);
    let row = f.rect_of_row(row_of(&f, DENSITY));
    assert_eq!(pixel(&bmp, card.x + 400.0, row.y + 3.0, 1.0), [1, 2, 3]);
    let mut k = Form::new("", rows()).inline(820.0);
    let bmp = drawn(&mut k, &DARK, [0; 3], 1.0, PAGE);
    assert_eq!(pixel(&bmp, card.x + 400.0, row.y + 3.0, 1.0), DARK.bar);
}

/// The sheet a person looks at: the appearance page of the mockups (theme cards, a layout
/// preview, a density row, swatches under a parent, a slider, a button with an icon), focused
/// on the swatches, light and dark, at two scales.
#[test]
#[ignore]
fn settings_pickers_sheet() {
    for (scale, file) in [
        (1.0, "settings-pickers.png"),
        (1.5, "settings-pickers-150.png"),
    ] {
        let (w, h) = (1760.0, 700.0);
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (half, pal) in [&LIGHT, &DARK].into_iter().enumerate() {
            let area = Rect::new(half as f32 * w / 2.0, 0.0, w / 2.0, h);
            p.fill(area, pal.popup);
            let page = Rect::new(area.x + 24.0, 24.0, area.w - 36.0, h - 48.0);
            let mut s = Style::CLASSIC;
            s.neutral_segments = true;
            s.on_pill = true;
            let mut f = page_form().style(s);
            f.layout(&mut p, page);
            f.focus_row(ACCENT);
            f.key(&KeyName::Tab, Mods::default(), None);
            f.draw(&mut p, pal, page, true);
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
        std::fs::create_dir_all(&out).unwrap();
        bmp.write_png(&out.join(file)).unwrap();
    }
}

fn page_form() -> Form {
    let mut f = page(820.0);
    f.describe_group("Colour", "Accent and shape");
    f
}
