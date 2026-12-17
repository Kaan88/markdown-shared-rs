//! The K-set size knobs of the inline page ([`super::kset`]): [`Style::control_h`],
//! [`Style::switch_size`], [`Style::row_min_h`], [`Style::label_face`] and [`Style::text_w`].
//! Each is off in [`Style::CLASSIC`], and a form that leaves them off (or sets the default as a
//! value) has the rectangles and the pixels it had before them; a dialog ignores them. The pin
//! of the pixels before the knobs is `kset_tests`' first test, which still passes.

use super::{FieldSuffix, Form, LayoutPreview, Look, Row, RowControls, Slot, Style, Target};
use crate::gfx::{Face, Gfx, Painter, Rect, Rgb};
use crate::theme::{DARK, LIGHT, Palette};
use mdshared_text::Bitmap;

const GROUND: Rgb = [128; 3];
const PAGE: Rect = Rect {
    x: 10.0,
    y: 10.0,
    w: 620.0,
    h: 900.0,
};

/// Every kind of row with a control the knobs touch, in a column of 560, laid out.
fn page(style: Style) -> Form {
    let mut f = Form::new(
        "",
        vec![
            Row::header("Group"),
            Row::toggle(1, "Wrap long lines", true),
            Row::choice(2, "Mode", &["Aa", "Bb", "Cc"], 0),
            Row::choice(3, "Theme", &["Aa", "Bb", "Cc", "Dd", "Ee", "Ff"], 0),
            Row::number(4, "Size", 14, 8, 32).unit("px"),
            Row::text(5, "Name", "Alex"),
            Row::action(6, "Reset", "Reset"),
            Row::text(7, "Server", "mail.example"),
            Row::action(8, "alex@example.com", ""),
            Row::toggle(9, "Helped", false).help("A line under the label"),
        ],
    )
    .inline(560.0)
    .style(style);
    f.show_with_suffix(7, FieldSuffix::new().button("Test"));
    f.show_with_controls(8, RowControls::new().button("Edit").more(&["Remove"]));
    lay(&mut f);
    f
}

fn lay(f: &mut Form) {
    f.layout(
        &mut Painter::new(&mut Bitmap::new(8, 8), &mut Gfx::new(), 1.0),
        PAGE,
    );
}

fn shot(f: &mut Form, pal: &Palette) -> Bitmap {
    let mut bmp = Bitmap::new(640, 920);
    bmp.clear(GROUND);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        f.draw(&mut p, pal, PAGE, false);
    }
    bmp
}

fn px(b: &Bitmap, x: f32, y: f32) -> Rgb {
    let i = (y as usize * b.width as usize + x as usize) * 4;
    [b.pixels[i + 2], b.pixels[i + 1], b.pixels[i]]
}

fn row_of(f: &Form, id: u32) -> usize {
    f.rows().iter().position(|r| r.id() == Some(id)).unwrap()
}

fn ctrl(f: &Form, id: u32) -> Rect {
    f.control_rect(row_of(f, id))
}

fn h(f: &Form, id: u32) -> f32 {
    f.rect_of_row(row_of(f, id)).h
}

fn with(f: impl FnOnce(&mut Style)) -> Style {
    let mut s = Style::CLASSIC;
    f(&mut s);
    s
}

/// Every size knob set away from its default.
fn all_set() -> Style {
    with(|s| {
        s.control_h = Some(34.0);
        s.switch_size = Some((48.0, 24.0));
        s.row_min_h = Some(60.0);
        s.label_face = Some((Face::Semibold, 16.0));
        s.text_w = Some(320.0);
    })
}

/// A control `w` by `h` at the right of row `id`, centred on it, as `control_rect` has always
/// placed one: the second way of computing the rectangles.
fn placed(f: &Form, id: u32, w: f32, h: f32, room: f32) -> Rect {
    let r = f.rect_of_row(row_of(f, id));
    let right = r.right() - 14.0 - room;
    Rect::new(
        (right - w).round(),
        (r.cy() - h / 2.0).round(),
        w.round(),
        h,
    )
}

// ---- off ----------------------------------------------------------------------------------------

#[test]
fn the_classic_style_has_every_size_knob_off() {
    let c = Style::CLASSIC;
    assert_eq!(
        (c.control_h, c.switch_size, c.row_min_h),
        (None, None, None)
    );
    assert_eq!((c.label_face, c.text_w), (None, None));
    assert_eq!(Style::default(), c);
}

#[test]
fn with_no_size_knob_the_controls_and_rows_are_where_they_were() {
    let f = page(Style::CLASSIC);
    // The switch is 40 by 20, a drop-down, a text box and a button 28 high, the box 230 wide.
    assert_eq!(ctrl(&f, 1), placed(&f, 1, 40.0, 20.0, 0.0));
    let dropdown = ctrl(&f, 3);
    assert!(!f.is_segmented(row_of(&f, 3)));
    assert_eq!(dropdown, placed(&f, 3, dropdown.w, 28.0, 0.0));
    assert_eq!(ctrl(&f, 5), placed(&f, 5, 230.0, 28.0, 0.0));
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let button = (p.measure(Face::Ui, 13.0, "Reset") + 32.0).ceil().max(80.0);
    assert_eq!(ctrl(&f, 6), placed(&f, 6, button, 28.0, 0.0));
    // 2 * 9 and the switch (20), 2 * 9 and a control (28), two lines of help (34).
    assert_eq!(h(&f, 1), 38.0);
    for id in [2, 3, 4, 5, 6, 7, 8] {
        assert_eq!(h(&f, id), 46.0, "row {id}");
    }
    assert_eq!(h(&f, 9), 52.0);
    // The trailing buttons and the suffix's button are 28 high too.
    let i = row_of(&f, 8);
    assert_eq!(f.slot_rect(i, Slot::Button).h, 28.0);
    assert_eq!(f.slot_rect(i, Slot::More).h, 28.0);
    assert_eq!(f.slot_rect(row_of(&f, 7), Slot::Button).h, 28.0);
    // The label is measured in the 13.5 px UI face.
    let Look::Trailing(label_w, ..) = f.looks[i] else {
        panic!("not a row of trailing controls");
    };
    assert_eq!(
        label_w,
        p.measure(Face::Ui, 13.5, "alex@example.com").ceil()
    );
}

#[test]
fn the_defaults_given_as_values_are_the_same_rectangles_and_pixels() {
    let defaults = with(|s| {
        s.control_h = Some(28.0);
        s.switch_size = Some((40.0, 20.0));
        s.row_min_h = Some(0.0);
        s.label_face = Some((Face::Ui, 13.5));
        s.text_w = Some(230.0);
    });
    for pal in [&LIGHT, &DARK] {
        let (mut a, mut b) = (page(Style::CLASSIC), page(defaults));
        for i in 0..a.rows().len() {
            assert_eq!(a.rect_of_row(i), b.rect_of_row(i), "row {i}");
            assert_eq!(a.control_rect(i), b.control_rect(i), "control {i}");
        }
        assert!(shot(&mut a, pal).pixels == shot(&mut b, pal).pixels);
    }
}

#[test]
fn a_dialog_ignores_the_size_knobs() {
    let rows = || {
        vec![
            Row::header("Group"),
            Row::toggle(1, "Wrap", true),
            Row::choice(2, "Theme", &["Aa", "Bb", "Cc", "Dd", "Ee", "Ff"], 0),
            Row::text(3, "Name", "Alex"),
            Row::action(4, "Reset", "Reset"),
            Row::toggle(5, "Helped", false).help("A line"),
        ]
    };
    for pal in [&LIGHT, &DARK] {
        let mut a = Form::new("Settings", rows());
        let mut b = Form::new("Settings", rows()).style(all_set());
        lay(&mut a);
        lay(&mut b);
        for i in 0..a.rows().len() {
            assert_eq!(a.rect_of_row(i), b.rect_of_row(i), "row {i}");
            assert_eq!(a.control_rect(i), b.control_rect(i), "control {i}");
        }
        assert!(shot(&mut a, pal).pixels == shot(&mut b, pal).pixels);
    }
}

// ---- the control's height -----------------------------------------------------------------------

#[test]
fn the_control_height_sizes_every_control_but_the_switch_and_the_rows_follow() {
    let f = page(with(|s| s.control_h = Some(32.0)));
    let dropdown = ctrl(&f, 3);
    assert_eq!(dropdown, placed(&f, 3, dropdown.w, 32.0, 0.0));
    let segments = ctrl(&f, 2);
    assert!(f.is_segmented(row_of(&f, 2)));
    assert_eq!(segments, placed(&f, 2, segments.w, 32.0, 0.0));
    assert_eq!(
        f.segment_rect(row_of(&f, 2), 0).h,
        28.0,
        "inside the track's 2 px"
    );
    let stepper = ctrl(&f, 4);
    assert_eq!(stepper.h, 32.0);
    let (minus, value, plus) = f.stepper_parts(row_of(&f, 4));
    assert_eq!((minus.h, value.h, plus.h), (32.0, 32.0, 32.0));
    assert_eq!(ctrl(&f, 5), placed(&f, 5, 230.0, 32.0, 0.0));
    assert_eq!(ctrl(&f, 6).h, 32.0);
    // The suffix's button and the box beside it.
    let i = row_of(&f, 7);
    let button = f.slot_rect(i, Slot::Button);
    assert_eq!((button.h, button.y), (32.0, f.control_rect(i).y));
    assert_eq!(f.control_rect(i).h, 32.0);
    // The trailing button and the overflow button, centred on the row.
    let i = row_of(&f, 8);
    let r = f.rect_of_row(i);
    for slot in [Slot::Button, Slot::More] {
        let s = f.slot_rect(i, slot);
        assert_eq!((s.h, s.y), (32.0, (r.cy() - 16.0).round()), "{slot:?}");
    }
    assert_eq!(f.control_rect(i).h, 32.0);
    // The switch keeps its 20; rows with a 32 px control are 2 * 9 + 32.
    assert_eq!(ctrl(&f, 1), placed(&f, 1, 40.0, 20.0, 0.0));
    assert_eq!(h(&f, 1), 38.0);
    for id in [2, 3, 4, 5, 6, 7, 8] {
        assert_eq!(h(&f, id), 50.0, "row {id}");
    }
    assert_eq!(
        h(&f, 9),
        52.0,
        "two lines of help are still taller than the switch"
    );
}

#[test]
fn a_control_height_that_is_nonsense_is_held_or_is_the_default() {
    for (set, want) in [
        (f32::NAN, 28.0),
        (f32::INFINITY, 28.0),
        (5.0, 20.0),
        (99.0, 48.0),
    ] {
        let f = page(with(|s| s.control_h = Some(set)));
        assert_eq!(ctrl(&f, 5).h, want, "{set}");
    }
}

// ---- the switch's size --------------------------------------------------------------------------

#[test]
fn the_switch_size_sizes_the_switch_its_row_and_its_hit() {
    let f = page(with(|s| s.switch_size = Some((48.0, 24.0))));
    let c = ctrl(&f, 1);
    assert_eq!(c, placed(&f, 1, 48.0, 24.0, 0.0));
    assert_eq!(h(&f, 1), 42.0, "2 * 9 and 24");
    assert_eq!(h(&f, 9), 52.0, "the help's two lines are taller");
    // A press in the new left end, outside the 40 px switch, is a press on the switch.
    let i = row_of(&f, 1);
    assert_eq!(f.target_at(c.x + 2.0, c.cy()), Some(Target::Toggle(i)));
    assert_eq!(f.target_at(c.x - 2.0, c.cy()), Some(Target::Row(i)));
}

#[test]
fn a_larger_switch_has_a_larger_knob_further_in() {
    let mut f = page(with(|s| s.switch_size = Some((48.0, 24.0))));
    let b = shot(&mut f, &LIGHT);
    let c = ctrl(&f, 1);
    // The knob is 12 * 1.2 across with 4 * 1.2 of room: from right - 19.2 to right - 4.8. At
    // 18 px in it is the knob; a 12 px knob would end 16 px in.
    assert_eq!(px(&b, c.right() - 18.0, c.cy()), LIGHT.on_accent);
    assert_eq!(px(&b, c.right() - 12.0, c.cy()), LIGHT.on_accent);
    assert_eq!(px(&b, c.right() - 22.0, c.cy()), LIGHT.accent);
}

#[test]
fn a_switch_size_leaves_a_check_box_alone_and_nonsense_is_the_default() {
    let mut f = Form::new("", vec![Row::header("G"), Row::toggle(1, "Box", true)])
        .inline(560.0)
        .style(with(|s| s.switch_size = Some((60.0, 30.0))));
    f.show_as_checkbox(1);
    lay(&mut f);
    let mut g = Form::new("", vec![Row::header("G"), Row::toggle(1, "Box", true)]).inline(560.0);
    g.show_as_checkbox(1);
    lay(&mut g);
    assert_eq!(ctrl(&f, 1), ctrl(&g, 1));
    assert_eq!(h(&f, 1), h(&g, 1));
    // A side that is not a number is its default; the others are held.
    let f = page(with(|s| s.switch_size = Some((f32::NAN, 100.0))));
    assert_eq!((ctrl(&f, 1).w, ctrl(&f, 1).h), (40.0, 32.0));
    let f = page(with(|s| s.switch_size = Some((1.0, f32::NEG_INFINITY))));
    assert_eq!((ctrl(&f, 1).w, ctrl(&f, 1).h), (24.0, 20.0));
}

#[test]
fn the_switch_drawn_in_motion_at_rest_is_the_switch_drawn_still() {
    let style = with(|s| s.switch_size = Some((48.0, 24.0)));
    let mut a = page(style);
    let still = shot(&mut a, &LIGHT);
    let mut b = page(style);
    let mut bmp = Bitmap::new(640, 920);
    bmp.clear(GROUND);
    let mut gfx = Gfx::new();
    let mut anim = crate::anim::Animator::new();
    anim.begin_frame(std::time::Instant::now());
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        b.draw_animated(&mut p, &LIGHT, PAGE, false, &mut anim, "form");
    }
    assert!(bmp.pixels == still.pixels);
}

// ---- the least row height -----------------------------------------------------------------------

#[test]
fn the_least_row_height_holds_up_rows_with_a_control_only() {
    let rows = || {
        vec![
            Row::header("Group"),
            Row::toggle(1, "Wrap", true),
            Row::choice(2, "Theme", &["Aa", "Bb", "Cc", "Dd", "Ee", "Ff"], 0),
            Row::text(3, "Name", "Alex"),
            Row::number(4, "Size", 14, 8, 32),
            Row::action(5, "Reset", "Reset"),
            Row::toggle(6, "Helped", false).help("A line under the label"),
            Row::text(7, "Nothing here", ""),
            Row::text(8, "Version", "1.0"),
            Row::action(9, "Primary only", ""),
            Row::choice(10, "Layout", &["One", "Two"], 0),
            Row::header("Second"),
        ]
    };
    let build = |style: Style| {
        let mut f = Form::new("", rows()).inline(560.0).style(style);
        f.show_as_note(7);
        f.show_as_value(8);
        f.show_with_controls(9, RowControls::new().pill("Primary"));
        f.show_as_layouts(
            10,
            vec![
                LayoutPreview::new("One", &[1.0, 2.0], Some(0)),
                LayoutPreview::new("Two", &[1.0, 1.0], None),
            ],
        );
        lay(&mut f);
        f
    };
    let (classic, f) = (
        build(Style::CLASSIC),
        build(with(|s| s.row_min_h = Some(56.0))),
    );
    for id in [1, 2, 3, 4, 5, 6] {
        assert_eq!(h(&f, id), 56.0, "row {id}, help or not");
    }
    // A note, a value, a row of a pill alone, a picture and the headings keep their heights.
    for id in [7, 8, 9, 10] {
        assert_eq!(h(&f, id), h(&classic, id), "row {id}");
    }
    for i in [0, f.rows().len() - 1] {
        assert_eq!(f.rect_of_row(i).h, classic.rect_of_row(i).h, "heading {i}");
    }
    // A row taller than the least keeps its height; the controls stay centred.
    let f = build(with(|s| s.row_min_h = Some(40.0)));
    assert_eq!(h(&f, 1), 40.0);
    assert_eq!(h(&f, 2), 46.0);
    assert_eq!(h(&f, 6), 52.0);
    let f = build(with(|s| s.row_min_h = Some(56.0)));
    assert_eq!(ctrl(&f, 1), placed(&f, 1, 40.0, 20.0, 0.0));
}

#[test]
fn a_least_row_height_that_is_nonsense_is_none_or_is_held() {
    for bad in [f32::NAN, f32::INFINITY, -10.0] {
        let f = page(with(|s| s.row_min_h = Some(bad)));
        assert_eq!((h(&f, 1), h(&f, 5)), (38.0, 46.0), "{bad}");
    }
    let f = page(with(|s| s.row_min_h = Some(500.0)));
    assert_eq!((h(&f, 1), h(&f, 5)), (96.0, 96.0));
}

// ---- the label's face ---------------------------------------------------------------------------

/// The left-most and right-most columns of ink in the label's part of row `id`: what is not the
/// card's fill between the label's start and 4 px before the control.
fn label_ink(f: &Form, b: &Bitmap, pal: &Palette, id: u32) -> (usize, usize) {
    let i = row_of(f, id);
    let r = f.rect_of_row(i);
    let card = f.card_colour(pal);
    let from = f.inline_label_x(i, r) as usize - 2;
    let to = (f.control_rect(i).x - 4.0) as usize;
    let ink: Vec<usize> = (from..to)
        .filter(|&x| {
            (r.y as usize + 2..r.bottom() as usize - 2).any(|y| px(b, x as f32, y as f32) != card)
        })
        .collect();
    (ink[0], *ink.last().unwrap())
}

#[test]
fn the_label_face_draws_and_measures_the_label() {
    let set = with(|s| s.label_face = Some((Face::Semibold, 18.0)));
    let mut a = page(Style::CLASSIC);
    let mut b = page(set);
    let (pa, pb) = (shot(&mut a, &LIGHT), shot(&mut b, &LIGHT));
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    // The label's ink is as wide as the face measures it.
    for (f, pix, face, size) in [(&a, &pa, Face::Ui, 13.5), (&b, &pb, Face::Semibold, 18.0)] {
        let (l, r) = label_ink(f, pix, &LIGHT, 6);
        let want = p.measure(face, size, "Reset");
        let got = (r + 1 - l) as f32;
        assert!(
            (got - want).abs() <= 2.5,
            "{face:?} {size}: {got} against {want}"
        );
    }
    // The controls do not move.
    for i in 0..a.rows().len() {
        assert_eq!(a.control_rect(i), b.control_rect(i), "control {i}");
    }
    // A row of trailing controls measures its label in the face.
    let Look::Trailing(label_w, ..) = b.looks[row_of(&b, 8)] else {
        panic!("not a row of trailing controls");
    };
    assert_eq!(
        label_w,
        p.measure(Face::Semibold, 18.0, "alex@example.com").ceil()
    );
}

#[test]
fn a_long_label_in_a_larger_face_is_cut_short_before_the_control() {
    let long = "A label far too long to fit beside its control in a column of this width at all";
    let mut f = Form::new("", vec![Row::header("G"), Row::toggle(1, long, true)])
        .inline(400.0)
        .style(with(|s| s.label_face = Some((Face::Ui, 20.0))));
    lay(&mut f);
    let b = shot(&mut f, &LIGHT);
    let (_, right) = label_ink(&f, &b, &LIGHT, 1);
    // The label ends 12 px before the switch, as at 13.5 px.
    assert!(right as f32 <= ctrl(&f, 1).x - 12.0, "{right}");
}

#[test]
fn a_label_size_that_is_nonsense_is_the_default_or_is_held() {
    let f = page(with(|s| s.label_face = Some((Face::Semibold, f32::NAN))));
    assert_eq!(f.label_font(), (Face::Semibold, 13.5));
    let f = page(with(|s| s.label_face = Some((Face::Ui, 100.0))));
    assert_eq!(f.label_font(), (Face::Ui, 24.0));
    let f = page(with(|s| s.label_face = Some((Face::Ui, 1.0))));
    assert_eq!(f.label_font(), (Face::Ui, 8.0));
}

// ---- the text box's width -----------------------------------------------------------------------

#[test]
fn the_text_width_sizes_a_text_box_and_keeps_the_narrow_page_rule() {
    let f = page(with(|s| s.text_w = Some(300.0)));
    assert_eq!(ctrl(&f, 5), placed(&f, 5, 300.0, 28.0, 0.0));
    // A box with a suffix's button is as wide, left of the button.
    let i = row_of(&f, 7);
    let room = f.slot_rect(i, Slot::Button).w + super::TRAILING_GAP;
    assert_eq!(ctrl(&f, 7), placed(&f, 7, 300.0, 28.0, room));
    // With categories the box is at most 46 % of the row: 0.46 * 558 is 256.68.
    let narrow = |style: Style| {
        let mut f = Form::new("", vec![Row::header("G"), Row::text(1, "Name", "")])
            .inline(560.0)
            .category_pages()
            .style(style);
        lay(&mut f);
        ctrl(&f, 1).w
    };
    assert_eq!(narrow(with(|s| s.text_w = Some(300.0))), 257.0);
    assert_eq!(narrow(with(|s| s.text_w = Some(200.0))), 200.0);
    assert_eq!(narrow(Style::CLASSIC), 230.0);
}

#[test]
fn a_text_width_that_is_nonsense_is_the_default_or_is_held() {
    for (set, want) in [
        (f32::NAN, 230.0),
        (f32::NEG_INFINITY, 230.0),
        (10.0, 64.0),
        (1000.0, 600.0),
    ] {
        let f = Form::new("", vec![Row::header("G"), Row::text(1, "Name", "")])
            .inline(900.0)
            .style(with(|s| s.text_w = Some(set)));
        let mut f = f;
        f.layout(
            &mut Painter::new(&mut Bitmap::new(8, 8), &mut Gfx::new(), 1.0),
            Rect::new(0.0, 0.0, 900.0, 400.0),
        );
        assert_eq!(ctrl(&f, 1).w, want, "{set}");
    }
}

// ---- all at once --------------------------------------------------------------------------------

#[test]
fn a_page_with_every_size_knob_lays_out_inside_its_column_and_draws() {
    for pal in [&LIGHT, &DARK] {
        let mut f = page(all_set());
        let b = shot(&mut f, pal);
        let col = f.column_rect();
        for i in 0..f.rows().len() {
            let r = f.rect_of_row(i);
            assert!(r.x >= col.x && r.right() <= col.right() + 0.5, "{i}: {r:?}");
            let c = f.control_rect(i);
            if c.w > 0.0 {
                assert!(
                    c.y >= r.y && c.bottom() <= r.bottom(),
                    "{i}: {c:?} in {r:?}"
                );
            }
        }
        assert_eq!(h(&f, 1), 60.0);
        assert_eq!(ctrl(&f, 1).h, 24.0);
        assert_eq!(ctrl(&f, 5).w, 320.0);
        assert_eq!(ctrl(&f, 6).h, 34.0);
        let g = f.group_rect(0);
        assert_ne!(px(&b, g.x + 20.0, g.y + 3.0), GROUND);
    }
}
