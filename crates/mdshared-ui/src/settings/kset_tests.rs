//! The K-set knobs ([`super::kset`]): each is off until it is set, and a form that sets none is
//! the form it was. The first test is the pin: a page with every kind of picture and no text in
//! it (so what it draws is shapes alone, the same on every system) hashed on the commit before
//! the knobs existed.
//!
//! The sheet: `cargo test -p mdshared-ui settings_kset_sheet -- --ignored`, then open
//! target/specimen/settings-kset-{light,dark}-{100,150}.png.

use super::{Form, LayoutPreview, Row, Style, ThemeCard, ThemePreview, Value};
use crate::controls::field::{FramedField, Look as FieldLook, draw as draw_field};
use crate::gfx::{Gfx, Painter, Rect, Rgb, mix};
use crate::keys::{KeyName, Mods};
use crate::theme::{DARK, LIGHT, Palette};
use mdshared_text::Bitmap;

const GROUND: Rgb = [128; 3];
const PAGE: Rect = Rect {
    x: 10.0,
    y: 10.0,
    w: 620.0,
    h: 680.0,
};

/// A page with no text in it (every label, option and value empty).
fn bare_page() -> Form {
    let mut f = Form::new(
        "",
        vec![
            Row::header(""),
            Row::toggle(1, "", true),
            Row::choice(2, "", &["", "", ""], 1),
            Row::choice(3, "", &["", "", "", "", "", ""], 0),
            Row::text(4, "", ""),
            Row::action(5, "", ""),
            Row::header(""),
            Row::choice(6, "", &["", ""], 0),
            Row::choice(7, "", &["", "", ""], 1),
            Row::choice(8, "", &["", ""], 1),
        ],
    )
    .inline(600.0);
    f.show_as_layouts(
        6,
        vec![
            LayoutPreview::new("", &[1.0, 2.0], Some(0)),
            LayoutPreview::new("", &[1.0, 1.0, 1.0], None),
        ],
    );
    f.show_as_swatches(7, vec![[200, 30, 30], [30, 200, 30], [30, 30, 200]]);
    f.show_as_theme_cards(
        8,
        vec![
            ThemeCard::new("", ThemePreview::of(&LIGHT)),
            ThemeCard::new("", ThemePreview::of(&DARK)),
        ],
    );
    f
}

fn lay(f: &mut Form) {
    f.layout(
        &mut Painter::new(&mut Bitmap::new(8, 8), &mut Gfx::new(), 1.0),
        PAGE,
    );
}

fn shot(f: &mut Form, pal: &Palette, scale: f32) -> Bitmap {
    let (w, h) = ((640.0 * scale) as u32, (700.0 * scale) as u32);
    let mut bmp = Bitmap::new(w, h);
    bmp.clear(GROUND);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        f.draw(&mut p, pal, PAGE, false);
    }
    bmp
}

fn fnv(bmp: &Bitmap) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for b in &bmp.pixels {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn px(b: &Bitmap, x: f32, y: f32) -> Rgb {
    let i = (y as usize * b.width as usize + x as usize) * 4;
    [b.pixels[i + 2], b.pixels[i + 1], b.pixels[i]]
}

/// A heading, plain rows, a segmented choice, a drop-down, a row with help and an action row, in
/// a column of 560.
fn page(style: Style) -> Form {
    let mut f = Form::new(
        "",
        vec![
            Row::header("Group"),
            Row::toggle(1, "Toggle", true),
            Row::number(2, "Size", 14, 8, 32).unit("px"),
            Row::choice(3, "Mode", &["Aa", "Bb", "Cc"], 0),
            Row::choice(4, "Theme", &["Aa", "Bb", "Cc", "Dd", "Ee", "Ff"], 0),
            Row::toggle(5, "Helped", false).help("A line under the label"),
            Row::action(6, "Reset", "Reset"),
            Row::choice(7, "Wide", &["One", "Two", "Three", "Four", "Five"], 1),
        ],
    )
    .inline(560.0)
    .style(style);
    lay(&mut f);
    f
}

fn row_of(f: &Form, id: u32) -> usize {
    f.rows().iter().position(|r| r.id() == Some(id)).unwrap()
}

fn h(f: &Form, id: u32) -> f32 {
    f.rect_of_row(row_of(f, id)).h
}

fn with(f: impl FnOnce(&mut Style)) -> Style {
    let mut s = Style::CLASSIC;
    f(&mut s);
    s
}

// ---- the pin ------------------------------------------------------------------------------------

#[test]
fn a_form_that_sets_no_knob_draws_the_pixels_it_drew_before_them() {
    // Hashed on c0eb97d, the commit before the knobs: light and dark, at 1 and 1.5.
    let pinned = [
        (&LIGHT, 1.0, 0x2bd0_040b_67a7_c141),
        (&LIGHT, 1.5, 0xa024_1d3b_b61f_9c7f),
        (&DARK, 1.0, 0x9624_383e_fa4c_9077),
        (&DARK, 1.5, 0x2c11_991a_e0b3_279a),
    ];
    for (pal, scale, hash) in pinned {
        let got = fnv(&shot(&mut bare_page(), pal, scale));
        assert_eq!(got, hash, "dark {} at {scale}: {got:#x}", pal.dark);
        // Given the classic style by name, the same.
        let mut f = bare_page();
        f.set_style(Style::CLASSIC);
        assert_eq!(fnv(&shot(&mut f, pal, scale)), hash);
    }
}

#[test]
fn the_classic_style_has_every_knob_off() {
    let c = Style::CLASSIC;
    assert_eq!(
        (
            c.row_pad_y,
            c.row_pad_y_help,
            c.heading_inset,
            c.segment_track
        ),
        (None, None, 0.0, None)
    );
    assert_eq!(
        (c.dropdown_colours, c.dropdown_width, c.layout_label_h),
        (None, None, None)
    );
    assert_eq!(Style::default(), c);
}

#[test]
fn rows_are_as_tall_as_they_were_with_no_knob_set() {
    let f = page(Style::CLASSIC);
    // 2 * 9 of padding and the control (28); the toggle (20, but a row is 34 at least); a help
    // line's two lines (34).
    assert_eq!(h(&f, 2), 46.0);
    assert_eq!(h(&f, 1), 38.0);
    assert_eq!(h(&f, 5), 52.0);
    assert_eq!(h(&f, 6), 46.0);
    // The dropdown fits its words; a choice of five options is one.
    assert!(!f.is_segmented(row_of(&f, 7)));
    assert!(f.is_segmented(row_of(&f, 3)));
    let w = f.control_rect(row_of(&f, 4)).w;
    assert!((130.0..=280.0).contains(&w) && w != 200.0, "{w}");
}

// ---- row paddings -------------------------------------------------------------------------------

#[test]
fn the_pad_of_a_plain_row_sets_its_height_from_the_control() {
    let f = page(with(|s| s.row_pad_y = Some(5.5)));
    assert_eq!(h(&f, 2), 39.0, "11 and the 28 px stepper");
    assert_eq!(h(&f, 3), 39.0);
    assert_eq!(h(&f, 6), 39.0, "an action row too");
    // A row is never less than the dialog's 34, so the toggle's is.
    assert_eq!(h(&f, 1), 34.0);
    // The row with help is not the plain row's: its own knob.
    assert_eq!(h(&f, 5), 52.0);
    // The rows stack with no gap.
    let (a, b) = (f.rect_of_row(row_of(&f, 2)), f.rect_of_row(row_of(&f, 3)));
    assert_eq!(a.bottom(), b.y);
}

#[test]
fn the_pad_of_a_row_with_help_makes_it_54_or_55() {
    assert_eq!(h(&page(with(|s| s.row_pad_y_help = Some(10.0))), 5), 54.0);
    let f = page(with(|s| s.row_pad_y_help = Some(10.5)));
    assert_eq!(h(&f, 5), 55.0);
    assert_eq!(h(&f, 2), 46.0, "a plain row keeps its own pad");
    // An action row with a line of help is a row with help.
    let mut f = page(with(|s| s.row_pad_y_help = Some(10.0)));
    f.describe_action(6, "Puts everything back");
    lay(&mut f);
    assert_eq!(h(&f, 6), 54.0);
}

#[test]
fn a_pad_that_is_nonsense_is_held_or_is_the_default() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let f = page(with(|s| {
            s.row_pad_y = Some(bad);
            s.row_pad_y_help = Some(bad);
        }));
        assert_eq!((h(&f, 2), h(&f, 5)), (46.0, 52.0), "{bad}");
    }
    let f = page(with(|s| {
        s.row_pad_y = Some(-4.0);
        s.row_pad_y_help = Some(1000.0);
    }));
    assert_eq!(h(&f, 2), 34.0, "no pad: the least a row is");
    assert_eq!(h(&f, 5), 98.0, "held to 32 px");
}

#[test]
fn a_form_with_other_pads_still_lays_out_and_scrolls() {
    let mut f = page(with(|s| s.row_pad_y = Some(5.5)));
    let first = f.rect_of_row(1).y;
    f.layout(
        &mut Painter::new(&mut Bitmap::new(8, 8), &mut Gfx::new(), 1.0),
        Rect::new(10.0, 10.0, 620.0, 100.0),
    );
    assert!(f.wheel(100.0, 50.0, 40.0));
    assert_eq!(f.rect_of_row(1).y, first - 40.0);
}

// ---- the heading's inset ------------------------------------------------------------------------

/// The left-most x of anything but the ground in `r`.
fn left_ink(b: &Bitmap, r: Rect) -> usize {
    (r.x as usize..(r.right() as usize))
        .find(|&x| (r.y as usize..r.bottom() as usize).any(|y| px(b, x as f32, y as f32) != GROUND))
        .unwrap()
}

#[test]
fn a_heading_starts_its_inset_in_from_the_columns_edge() {
    for pal in [&LIGHT, &DARK] {
        let mut a = page(Style::CLASSIC);
        a.describe_group("Group", "Its description");
        let mut b = page(with(|s| s.heading_inset = 12.0));
        b.describe_group("Group", "Its description");
        let (ba, bb) = (shot(&mut a, pal, 1.0), shot(&mut b, pal, 1.0));
        let r = a.rect_of_row(0);
        // The heading line, and the description under it.
        let top = Rect::new(r.x, r.y, r.w, 19.0);
        let desc = Rect::new(r.x, r.y + 19.0, r.w, 18.0);
        assert_eq!(left_ink(&bb, top), left_ink(&ba, top) + 12);
        assert_eq!(left_ink(&bb, desc), left_ink(&ba, desc) + 12);
        // The rows and their card do not move.
        assert_eq!(a.rect_of_row(1), b.rect_of_row(1));
        assert_eq!(a.group_rect(0), b.group_rect(0));
    }
    // Held, and nonsense is none.
    for (set, shift) in [(-5.0, 0), (f32::NAN, 0), (500.0, 64)] {
        let mut a = page(Style::CLASSIC);
        let mut b = page(with(|s| s.heading_inset = set));
        let (ba, bb) = (shot(&mut a, &LIGHT, 1.0), shot(&mut b, &LIGHT, 1.0));
        let r = a.rect_of_row(0);
        let top = Rect::new(r.x, r.y, r.w, 19.0);
        assert_eq!(left_ink(&bb, top), left_ink(&ba, top) + shift, "{set}");
    }
}

// ---- the segmented track ------------------------------------------------------------------------

#[test]
fn a_segment_track_is_drawn_in_the_colours_given() {
    for pal in [&LIGHT, &DARK] {
        let neutral = with(|s| s.neutral_segments = true);
        let (fill, edge) = if pal.dark {
            ([44, 44, 44], [66, 66, 66])
        } else {
            ([252, 252, 252], [213, 213, 213])
        };
        let mut plain = page(neutral);
        let mut set = page(with(|s| {
            s.neutral_segments = true;
            s.segment_track = Some((fill, edge));
        }));
        let (a, b) = (shot(&mut plain, pal, 1.0), shot(&mut set, pal, 1.0));
        let c = set.control_rect(row_of(&set, 3));
        // The edge is the control's first column and the track's fill the one after it, left of
        // the first segment (which starts 2 px in).
        assert_eq!(px(&b, c.x, c.cy()), edge, "dark {}", pal.dark);
        assert_eq!(px(&b, c.x + 1.0, c.cy()), fill);
        assert_ne!(
            px(&a, c.x + 1.0, c.cy()),
            fill,
            "the default is a shade of the card"
        );
        // Nothing else moves.
        assert_eq!(px(&a, 5.0, 5.0), px(&b, 5.0, 5.0));
        assert_eq!(plain.rect_of_row(3), set.rect_of_row(3));
    }
}

#[test]
fn a_segment_track_without_neutral_segments_changes_nothing() {
    let mut a = page(Style::CLASSIC);
    let mut b = page(with(|s| s.segment_track = Some(([1, 2, 3], [4, 5, 6]))));
    assert_eq!(
        fnv(&shot(&mut a, &LIGHT, 1.0)),
        fnv(&shot(&mut b, &LIGHT, 1.0))
    );
}

// ---- the drop-down ------------------------------------------------------------------------------

#[test]
fn a_dropdown_is_drawn_in_the_colours_given_and_mixed_when_hot() {
    for pal in [&LIGHT, &DARK] {
        let (fill, edge) = ([252, 252, 252], [213, 213, 213]);
        let mut set = page(with(|s| s.dropdown_colours = Some((fill, edge))));
        let b = shot(&mut set, pal, 1.0);
        let c = set.control_rect(row_of(&set, 4));
        assert_eq!(px(&b, c.x, c.cy()), edge);
        assert_eq!(px(&b, c.x + 1.0, c.cy()), fill);
        let mut plain = page(Style::CLASSIC);
        let a = shot(&mut plain, pal, 1.0);
        assert_eq!(
            px(&a, c.x, c.cy()),
            pal.line,
            "the default is the palette's"
        );
        // The pointer over it: both mixed towards the text, as the default's are.
        assert!(set.pointer_move(c.cx(), c.cy()));
        let hot = shot(&mut set, pal, 1.0);
        assert_eq!(px(&hot, c.x + 1.0, c.cy()), mix(fill, pal.text, 0.05));
        assert_eq!(px(&hot, c.x, c.cy()), mix(edge, pal.text, 0.18));
    }
}

#[test]
fn a_dropdown_has_the_fixed_width_asked_for_held_to_what_fits() {
    let width = |set: Option<f32>| {
        let f = page(with(|s| s.dropdown_width = set));
        f.control_rect(row_of(&f, 4))
    };
    let fitted = width(None);
    let fixed = width(Some(200.0));
    assert_eq!(fixed.w, 200.0);
    assert_eq!(fixed.right(), fitted.right(), "it stays at the row's right");
    assert_eq!(width(Some(5.0)).w, 40.0);
    assert_eq!(width(Some(9999.0)).w, 600.0);
    assert_eq!(width(Some(f32::NAN)).w, fitted.w);
    assert_eq!(width(Some(f32::INFINITY)).w, fitted.w);
    // A choice drawn as segments is not a dropdown and keeps its widths.
    let f = page(with(|s| s.dropdown_width = Some(200.0)));
    let g = page(Style::CLASSIC);
    assert_eq!(f.control_rect(row_of(&f, 3)), g.control_rect(row_of(&g, 3)));
    // Its click still opens the menu.
    let mut f = page(with(|s| s.dropdown_width = Some(200.0)));
    let c = f.control_rect(row_of(&f, 4));
    f.press(c.cx(), c.cy(), Mods::default(), 1);
    f.release(c.cx(), c.cy());
    assert!(f.popup_open());
}

// ---- segments forced ----------------------------------------------------------------------------

#[test]
fn a_choice_can_be_forced_to_segments_past_four_options() {
    let mut f = page(Style::CLASSIC);
    let i = row_of(&f, 7);
    assert!(!f.is_segmented(i), "five options are a drop-down");
    assert!(f.show_as_segments(7));
    assert!(!f.show_as_segments(99), "no such row, but the mark is kept");
    lay(&mut f);
    assert!(f.is_segmented(i));
    for k in 0..5 {
        assert!(f.segment_rect(i, k).w >= 54.0, "{k}");
    }
    // A click on a segment chooses it, as on any segmented row.
    let s = f.segment_rect(i, 3);
    f.press(s.cx(), s.cy(), Mods::default(), 1);
    let o = f.release(s.cx(), s.cy());
    assert_eq!(
        o,
        super::Outcome::Changed {
            id: 7,
            value: Value::Choice(3)
        }
    );
    // Kept through new rows, and the other choices do not follow.
    let rows = f.rows().to_vec();
    f.set_rows(rows);
    lay(&mut f);
    assert!(f.is_segmented(i) && !f.is_segmented(row_of(&f, 4)));
    // Marking a row that is not a choice draws nothing new.
    assert!(!f.show_as_segments(1));
}

// ---- the layout preview's label -----------------------------------------------------------------

#[test]
fn a_layout_previews_label_has_the_height_asked_for() {
    let layouts = |set: Option<f32>| {
        let mut f = Form::new(
            "",
            vec![Row::header("Layout"), Row::choice(1, "", &["A", "B"], 0)],
        )
        .inline(500.0)
        .style(with(|s| s.layout_label_h = set));
        f.show_as_layouts(
            1,
            vec![
                LayoutPreview::new("A", &[1.0, 2.0], None),
                LayoutPreview::new("B", &[1.0, 1.0], Some(1)),
            ],
        );
        lay(&mut f);
        f
    };
    // 12 above and below, the picture (60), 6 and the label.
    assert_eq!(layouts(None).rect_of_row(1).h, 106.0);
    assert_eq!(layouts(Some(17.0)).rect_of_row(1).h, 107.0);
    assert_eq!(layouts(Some(2.0)).rect_of_row(1).h, 98.0, "held to 8");
    assert_eq!(layouts(Some(500.0)).rect_of_row(1).h, 138.0, "held to 48");
    assert_eq!(layouts(Some(f32::NAN)).rect_of_row(1).h, 106.0);
    // The option's rectangle holds the taller label.
    let f = layouts(Some(17.0));
    assert_eq!(f.option_rect(1, 0).h, 60.0 + 6.0 + 17.0);
}

// ---- action rows' help --------------------------------------------------------------------------

#[test]
fn an_action_row_can_have_a_help_line_under_its_label() {
    let mut f = page(Style::CLASSIC);
    let plain = h(&f, 6);
    assert!(f.describe_action(6, "Puts every setting back"));
    lay(&mut f);
    assert_eq!((plain, h(&f, 6)), (46.0, 52.0));
    // It is drawn: the page differs from the page without it, in the row's lower half.
    let mut g = page(Style::CLASSIC);
    let with_help = shot(&mut f, &LIGHT, 1.0);
    let r = f.rect_of_row(row_of(&f, 6));
    let line = Rect::new(r.x + 14.0, r.cy() + 2.0, 200.0, 14.0);
    let ink = (line.x as usize..line.right() as usize)
        .flat_map(|x| (line.y as usize..line.bottom() as usize).map(move |y| (x, y)))
        .filter(|&(x, y)| px(&with_help, x as f32, y as f32) != px(&with_help, line.x, line.y))
        .count();
    assert!(ink > 20, "{ink}");
    // Taking it away is the old row.
    assert!(f.describe_action(6, ""));
    assert_eq!(
        fnv(&shot(&mut f, &LIGHT, 1.0)),
        fnv(&shot(&mut g, &LIGHT, 1.0))
    );
    // `Row::help` on an action row is still ignored, as it has always been.
    let mut ignored = Form::new(
        "",
        vec![Row::header("A"), Row::action(1, "Go", "Go").help("ignored")],
    )
    .inline(400.0);
    lay(&mut ignored);
    assert_eq!(ignored.rect_of_row(1).h, 46.0);
    // No such action row: false.
    assert!(!f.describe_action(1, "no"));
    assert!(!f.describe_action(99, "no"));
}

#[test]
fn an_action_rows_help_is_kept_through_new_rows_and_taller_in_the_dialog_too() {
    let mut f = Form::new(
        "T",
        vec![
            Row::header("A"),
            Row::action(1, "Go", "Go"),
            Row::toggle(2, "x", false),
        ],
    );
    f.describe_action(1, "Help");
    let rows = f.rows().to_vec();
    f.set_rows(rows);
    f.layout(
        &mut Painter::new(&mut Bitmap::new(8, 8), &mut Gfx::new(), 1.0),
        Rect::new(0.0, 0.0, 900.0, 700.0),
    );
    assert_eq!(f.rect_of_row(1).h, 40.0, "the dialog's help row");
    assert_eq!(f.rect_of_row(2).h, 34.0);
}

// ---- the quiet field edge -----------------------------------------------------------------------

fn field_shot(pal: &Palette, field: &mut FramedField, look: FieldLook) -> Bitmap {
    let mut bmp = Bitmap::new(220, 60);
    bmp.clear(pal.page);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        draw_field(
            &mut p,
            pal,
            Rect::new(10.0, 10.0, 200.0, 32.0),
            field,
            look,
            false,
        );
    }
    bmp
}

#[test]
fn a_field_with_a_quiet_edge_rests_in_the_palettes_line() {
    for pal in [&LIGHT, &DARK] {
        let mut plain = FramedField::new();
        let mut quiet = FramedField::new().with_quiet_edge();
        assert!(quiet.quiet_edge() && !plain.quiet_edge());
        let look = FieldLook::default();
        let (a, b) = (
            field_shot(pal, &mut plain, look),
            field_shot(pal, &mut quiet, look),
        );
        // The middle of the left edge and of the top edge.
        assert_eq!(px(&b, 10.0, 26.0), pal.line, "dark {}", pal.dark);
        assert_eq!(px(&b, 60.0, 10.0), pal.line);
        assert_ne!(px(&a, 10.0, 26.0), pal.line, "the default is a firmer edge");
        // Only the edge: the inside is the same.
        assert_eq!(px(&a, 60.0, 26.0), px(&b, 60.0, 26.0));
        // Focused, disabled and high contrast draw as without it.
        for look in [
            FieldLook {
                focused: true,
                ..look
            },
            FieldLook {
                disabled: true,
                ..look
            },
            FieldLook {
                high_contrast: true,
                ..look
            },
        ] {
            let mut q = FramedField::new().with_quiet_edge();
            let mut d = FramedField::new();
            assert_eq!(
                field_shot(pal, &mut q, look).pixels,
                field_shot(pal, &mut d, look).pixels
            );
        }
        // Turned off again it is the default.
        quiet.set_quiet_edge(false);
        assert_eq!(
            field_shot(pal, &mut quiet, look).pixels,
            field_shot(pal, &mut plain, look).pixels
        );
    }
}

#[test]
fn a_quiet_edge_with_the_underline_edge_has_a_quiet_bottom() {
    let mut f = FramedField::new().with_underline_edge().with_quiet_edge();
    let b = field_shot(&LIGHT, &mut f, FieldLook::default());
    assert_eq!(px(&b, 60.0, 41.0), LIGHT.line, "the bottom line");
    let mut d = FramedField::new().with_underline_edge();
    let a = field_shot(&LIGHT, &mut d, FieldLook::default());
    assert_ne!(px(&a, 60.0, 41.0), LIGHT.line);
}

// ---- a page with every knob, for a person to look at --------------------------------------------

/// The knobs on one page, for the sheet and for a smoke test.
fn knobbed(dark: bool) -> Form {
    let (track, drop) = if dark {
        (([44, 44, 44], [66, 66, 66]), ([36, 36, 36], [66, 66, 66]))
    } else {
        (
            ([252, 252, 252], [213, 213, 213]),
            ([252, 252, 252], [213, 213, 213]),
        )
    };
    let style = with(|s| {
        s.neutral_segments = true;
        s.row_pad_y = Some(5.5);
        s.row_pad_y_help = Some(10.0);
        s.heading_inset = 4.0;
        s.segment_track = Some(track);
        s.dropdown_colours = Some(drop);
        s.dropdown_width = Some(200.0);
        s.layout_label_h = Some(17.0);
    });
    let mut f = Form::new(
        "",
        vec![
            Row::header("Appearance"),
            Row::choice(1, "Density", &["Compact", "Regular", "Roomy"], 1)
                .help("Spacing across the window"),
            Row::choice(2, "List style", &["Cards", "Rows"], 0),
            Row::choice(
                3,
                "Toolbar",
                &["Top", "Bottom", "Left", "Right", "Hidden"],
                0,
            ),
            Row::choice(
                4,
                "Sort by",
                &["Date", "Sender", "Size", "Subject", "Flag"],
                0,
            ),
            Row::header("Your addresses"),
            Row::action(10, "alex@example.com", ""),
            Row::action(11, "alex@work.example", ""),
            Row::action(12, "sales@work.example", ""),
            Row::action(13, "Add an address", ""),
            Row::action(14, "Reset", "Reset"),
        ],
    )
    .inline(560.0)
    .style(style);
    f.describe_group("Your addresses", "Where your mail is sent from");
    f.show_as_layouts(
        2,
        vec![
            LayoutPreview::new("Cards", &[1.0, 2.0], Some(1)),
            LayoutPreview::new("Rows", &[1.0, 3.0], None),
        ],
    );
    f.show_as_segments(3);
    f.describe_action(10, "Sends as Alex Example");
    f.describe_action(11, "Reads from the work account");
    f.describe_action(12, "A shared address");
    f.describe_action(14, "Puts the page back");
    f.show_with_controls(
        10,
        super::RowControls::new()
            .pill("Primary")
            .button("Edit")
            .more(&["Make primary", "Remove"]),
    );
    f.show_with_controls(
        11,
        super::RowControls::new()
            .button("Edit")
            .more(&["Make primary", "Remove"]),
    );
    f.show_with_controls(12, super::RowControls::new().button("Edit"));
    f.show_with_controls(13, super::RowControls::new().more(&["Import", "Scan"]));
    f
}

#[test]
fn a_page_with_every_knob_lays_out_inside_its_rectangle_and_draws_in_both_themes() {
    for pal in [&LIGHT, &DARK] {
        let mut f = knobbed(pal.dark);
        let b = shot(&mut f, pal, 1.0);
        let col = f.column_rect();
        for i in 0..f.rows().len() {
            let r = f.rect_of_row(i);
            assert!(r.x >= col.x && r.right() <= col.right() + 0.5, "{i}: {r:?}");
        }
        // Not blank: the card drew.
        let g = f.group_rect(0);
        assert_ne!(px(&b, g.x + 20.0, g.y + 3.0), GROUND);
    }
}

/// The sheet a person looks at: the page with every knob, light and dark, at 1 and 1.5, the
/// first address's menu open and the keyboard on the second's button.
#[test]
#[ignore]
fn settings_kset_sheet() {
    for (scale, tag) in [(1.0, "100"), (1.5, "150")] {
        for pal in [&LIGHT, &DARK] {
            let (w, h) = (640.0, 820.0);
            let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            bmp.clear(pal.page);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            let page = Rect::new(24.0, 16.0, w - 48.0, h - 32.0);
            let mut f = knobbed(pal.dark);
            f.layout(&mut p, page);
            // The keyboard on the second address's button, then the first one's menu.
            f.focus_row(11);
            f.key(&KeyName::Tab, Mods::default(), None);
            f.key(&KeyName::Tab, Mods::default(), None);
            f.open_more(10);
            f.draw(&mut p, pal, page, true);
            let theme = if pal.dark { "dark" } else { "light" };
            let out =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
            std::fs::create_dir_all(&out).unwrap();
            bmp.write_png(&out.join(format!("settings-kset-{theme}-{tag}.png")))
                .unwrap();
        }
    }
}
