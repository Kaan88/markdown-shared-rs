//! A form's footer ([`RowControls::footer`]): Cancel then the primary commit at the row's right,
//! both Tab stops, what is reported, stacking and cutting when there is no room, and that it is
//! opt-in (a row with a button keeps its place and look).

use super::{Form, Outcome, Row, RowControls, Slot, TRAILING_GAP};
use crate::gfx::{Gfx, Painter, Rect, Rgb};
use crate::keys::{KeyName, Mods};
use crate::theme::{DARK, LIGHT, Palette};
use mdshared_text::Bitmap;

const NONE: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: false,
    control: false,
};
const SHIFT: Mods = Mods {
    ctrl: false,
    shift: true,
    alt: false,
    control: false,
};
const NAME: u32 = 1;
const FOOTER: u32 = 2;
const EDIT: u32 = 3;
const LONE: u32 = 4;

fn form(column: f32) -> Form {
    let mut f = Form::new(
        "",
        vec![
            Row::header("New folder"),
            Row::action(EDIT, "Projects", ""),
            Row::action(FOOTER, "", ""),
            Row::action(LONE, "", ""),
        ],
    )
    .inline(column);
    f.show_with_controls(EDIT, RowControls::new().button("Edit").more(&["Delete"]));
    f.show_with_controls(FOOTER, RowControls::footer("Cancel", "Create"));
    f.show_with_controls(LONE, RowControls::footer("", "Save"));
    let _ = NAME;
    f
}

fn draw(f: &mut Form, gfx: &mut Gfx, pal: &Palette, page: Rect) -> Bitmap {
    let mut bmp = Bitmap::new((page.right() + 10.0) as u32, (page.bottom() + 10.0) as u32);
    bmp.clear(pal.page);
    f.draw(&mut Painter::new(&mut bmp, gfx, 1.0), pal, page, false);
    bmp
}

fn row_of(f: &Form, id: u32) -> usize {
    f.rows().iter().position(|r| r.id() == Some(id)).unwrap()
}

fn px(b: &Bitmap, x: f32, y: f32) -> Rgb {
    let i = (y as usize * b.width as usize + x as usize) * 4;
    [b.pixels[i + 2], b.pixels[i + 1], b.pixels[i]]
}

#[test]
fn a_footer_puts_cancel_then_the_primary_commit_at_the_rows_right() {
    let mut gfx = Gfx::new();
    let mut f = form(560.0);
    let page = Rect::new(10.0, 10.0, 620.0, 400.0);
    let bmp = draw(&mut f, &mut gfx, &LIGHT, page);
    let i = row_of(&f, FOOTER);
    let row = f.rect_of_row(i);
    let (cancel, commit) = (f.slot_rect(i, Slot::Cancel), f.slot_rect(i, Slot::Button));
    assert!(cancel.w > 30.0 && commit.w > 30.0, "{cancel:?} {commit:?}");
    // the commit at the row's padding (no overflow slot held), Cancel just before it
    assert_eq!(commit.right(), row.right() - 14.0);
    assert_eq!(cancel.right(), commit.x - TRAILING_GAP);
    assert_eq!(cancel.cy(), commit.cy());
    assert!(f.footer_fits(FOOTER));
    // a footer has no pill and no overflow button
    assert_eq!(f.slot_rect(i, Slot::Pill), Rect::default());
    assert_eq!(f.slot_rect(i, Slot::More), Rect::default());
    // the commit is the primary (accent) button, Cancel the secondary one
    let accent =
        |r: Rect| (0..3).all(|c| px(&bmp, r.x + 4.0, r.cy())[c].abs_diff(LIGHT.accent[c]) <= 24);
    assert!(accent(commit), "the commit is filled with the accent");
    assert!(!accent(cancel), "Cancel is not");
    // a lone commit sits at the same right edge
    let lone = f.slot_rect(row_of(&f, LONE), Slot::Button);
    assert_eq!(lone.right(), commit.right());
    assert_eq!(f.slot_rect(row_of(&f, LONE), Slot::Cancel), Rect::default());
}

#[test]
fn the_footers_buttons_are_tab_stops_cancel_first_and_report_their_slot() {
    let mut gfx = Gfx::new();
    let mut f = form(560.0);
    draw(&mut f, &mut gfx, &DARK, Rect::new(10.0, 10.0, 620.0, 400.0));
    assert!(f.focus_row(FOOTER));
    assert_eq!(f.focus_slot(), Some((FOOTER, Slot::Cancel)));
    // the first key shows the keyboard's ring where it is; the next ones move it
    f.key(&KeyName::Tab, NONE, None);
    assert_eq!(f.focus_slot(), Some((FOOTER, Slot::Cancel)));
    f.key(&KeyName::Tab, NONE, None);
    assert_eq!(f.focus_slot(), Some((FOOTER, Slot::Button)));
    f.key(&KeyName::Tab, SHIFT, None);
    assert_eq!(f.focus_slot(), Some((FOOTER, Slot::Cancel)));
    assert_eq!(f.key(&KeyName::Enter, NONE, None), Outcome::Action(FOOTER));
    assert_eq!(f.take_control_press().map(|p| p.slot), Some(Slot::Cancel));
    // the pointer: a click on the commit reports it
    let commit = f.slot_rect(row_of(&f, FOOTER), Slot::Button);
    f.press(commit.cx(), commit.cy(), NONE, 1);
    assert_eq!(f.release(commit.cx(), commit.cy()), Outcome::Action(FOOTER));
    assert_eq!(f.take_control_press().map(|p| p.slot), Some(Slot::Button));
}

#[test]
fn a_footer_too_wide_for_its_row_stacks_or_says_it_does_not_fit() {
    let mut gfx = Gfx::new();
    // a narrow column: the two do not fit side by side in a plain (short) row
    let mut f = Form::new("", vec![Row::action(FOOTER, "", "")]).inline(150.0);
    f.show_with_controls(
        FOOTER,
        RowControls::footer("Cancel", "Create masked address"),
    );
    draw(
        &mut f,
        &mut gfx,
        &LIGHT,
        Rect::new(10.0, 10.0, 150.0, 300.0),
    );
    let row = f.rect_of_row(0);
    let (cancel, commit) = (f.slot_rect(0, Slot::Cancel), f.slot_rect(0, Slot::Button));
    assert!(
        !f.footer_fits(FOOTER),
        "cut to one line: the application may shorten the caption"
    );
    assert!(
        cancel.right() <= commit.x && commit.right() <= row.right() - 14.0 + 0.5,
        "{cancel:?} {commit:?} in {row:?}"
    );
    assert!(cancel.x >= row.x, "never outside the row");
    // a taller row (a help line under the label) stacks them whole, commit above Cancel
    let mut f = Form::new("", vec![Row::action(FOOTER, "", "")]).inline(190.0);
    f.describe_action(FOOTER, "Mail sent to this new address will be delivered to your account, and a long line of help makes the row tall.");
    f.show_with_controls(FOOTER, RowControls::footer("Cancel", "Create address"));
    draw(
        &mut f,
        &mut gfx,
        &LIGHT,
        Rect::new(10.0, 10.0, 190.0, 300.0),
    );
    let row = f.rect_of_row(0);
    let (cancel, commit) = (f.slot_rect(0, Slot::Cancel), f.slot_rect(0, Slot::Button));
    if row.h >= 2.0 * commit.h + 14.0 {
        assert!(f.footer_fits(FOOTER));
        assert!(
            cancel.y >= commit.bottom(),
            "stacked: {commit:?} over {cancel:?}"
        );
        assert_eq!(cancel.right(), commit.right());
    } else {
        assert!(!f.footer_fits(FOOTER));
    }
}

#[test]
fn a_footer_is_opt_in_a_row_with_a_button_keeps_its_place_and_look() {
    let mut gfx = Gfx::new();
    let mut f = form(560.0);
    let bmp = draw(
        &mut f,
        &mut gfx,
        &LIGHT,
        Rect::new(10.0, 10.0, 620.0, 400.0),
    );
    let i = row_of(&f, EDIT);
    let (edit, more) = (f.slot_rect(i, Slot::Button), f.slot_rect(i, Slot::More));
    assert_eq!(
        edit.right(),
        more.x - TRAILING_GAP,
        "the overflow slot is held as before"
    );
    assert_eq!(f.slot_rect(i, Slot::Cancel), Rect::default());
    let accent =
        (0..3).all(|c| px(&bmp, edit.x + 4.0, edit.cy())[c].abs_diff(LIGHT.accent[c]) <= 24);
    assert!(!accent, "an ordinary row's button stays secondary");
    assert!(!RowControls::new().button("Edit").is_footer());
    assert!(RowControls::footer("Cancel", "Save").is_footer());
    assert_eq!(
        RowControls::footer("Cancel", ""),
        RowControls::default(),
        "no commit, no footer"
    );
    assert!(f.footer_fits(EDIT), "not a footer: nothing to cut");
}
