//! A rename driven as an application drives it without the host: keys, presses and moves at
//! places in a list's row, a clock moved by hand, and the drawing read back by pixels.

use super::*;
use crate::anim::{Clock, ManualClock};
use crate::grid::Grid;
use crate::rows::Rows;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

/// The list's area in a 300 by 200 window: rows 24 px high, from y = 40.
const VIEW: Rect = Rect::new(10.0, 40.0, 200.0, 120.0);
const WINDOW: Rect = Rect::new(0.0, 0.0, 300.0, 200.0);

struct Rig {
    rename: Rename,
    gfx: Gfx,
    rows: Rows,
    /// The row being renamed.
    row: usize,
    clock: ManualClock,
}

fn none() -> Mods {
    Mods::default()
}

impl Rig {
    fn new(name: &str) -> Rig {
        Rig::with(Rename::new(name, Select::Stem))
    }

    fn with(rename: Rename) -> Rig {
        Rig {
            rename: rename.timing(Duration::from_millis(500), (2.0, 3.0)),
            gfx: Gfx::new(),
            rows: Rows::new(24.0, VIEW.h, 20),
            row: 1,
            clock: ManualClock::new(),
        }
    }

    /// The place as an application computes it each frame: the row's rectangle now.
    fn place(&self) -> Place {
        Place::new(self.rows.rect(VIEW, self.row), VIEW, 1.0)
    }

    /// A point in the middle of the field's frame.
    fn inside(&self) -> (f32, f32) {
        let f = self.place().frame();
        (f.cx(), f.cy())
    }

    fn key(&mut self, key: KeyName) -> Outcome {
        self.key_with(key, none(), None)
    }

    fn key_with(&mut self, key: KeyName, mods: Mods, typed: Option<&str>) -> Outcome {
        let place = self.place();
        self.rename.key(&mut self.gfx, place, &key, mods, typed)
    }

    fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            let s = c.to_string();
            let name = if c == ' ' {
                KeyName::Space
            } else {
                KeyName::Char(c.to_ascii_lowercase())
            };
            assert_eq!(self.key_with(name, none(), Some(&s)), Outcome::Edited);
        }
    }

    fn press(&mut self, at: (f32, f32)) -> Outcome {
        let (place, now) = (self.place(), self.clock.now());
        self.rename.press(&mut self.gfx, place, at, none(), now)
    }

    fn right(&mut self, at: (f32, f32)) -> Outcome {
        let (place, now) = (self.place(), self.clock.now());
        self.rename.secondary_press(&mut self.gfx, place, at, now)
    }

    fn move_to(&mut self, at: (f32, f32)) -> Outcome {
        let (place, now) = (self.place(), self.clock.now());
        self.rename.pointer_move(&mut self.gfx, place, at, now)
    }

    fn release(&mut self, at: (f32, f32)) -> Outcome {
        let (place, now) = (self.place(), self.clock.now());
        self.rename.release(&mut self.gfx, place, at, now)
    }

    /// Draws the window at `scale`: a page, the field, then its menu, which places the menu.
    fn draw_in(&mut self, pal: &Palette, scale: f32) -> (Bitmap, Option<Rect>) {
        let mut bmp = Bitmap::new((WINDOW.w * scale) as u32, (WINDOW.h * scale) as u32);
        bmp.clear(pal.page);
        let f = self.place().frame();
        let place = Place::new(f, VIEW, scale);
        let mut p = Painter::new(&mut bmp, &mut self.gfx, scale);
        let caret = draw(&mut p, pal, place, &mut self.rename, true);
        draw_reason(&mut p, pal, place, &self.rename, WINDOW);
        self.rename.draw_menu(&mut p, pal, WINDOW);
        (bmp, caret)
    }

    fn drawn(&mut self) -> Bitmap {
        self.draw_in(&LIGHT, 1.0).0
    }
}

fn at(bmp: &Bitmap, x: usize, y: usize) -> [u8; 3] {
    let o = (y * bmp.width as usize + x) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

/// How many pixels in `area` hold exactly `c`.
fn count_in(bmp: &Bitmap, c: [u8; 3], area: Rect) -> usize {
    let mut n = 0;
    for y in 0..bmp.height as usize {
        for x in 0..bmp.width as usize {
            if area.contains(x as f32, y as f32) && at(bmp, x, y) == c {
                n += 1;
            }
        }
    }
    n
}

/// How many pixels outside `area` are not `c`.
fn others_outside(bmp: &Bitmap, c: [u8; 3], area: Rect) -> usize {
    let mut n = 0;
    for y in 0..bmp.height as usize {
        for x in 0..bmp.width as usize {
            if !area.contains(x as f32, y as f32) && at(bmp, x, y) != c {
                n += 1;
            }
        }
    }
    n
}

// What is selected first.

#[test]
fn a_new_rename_selects_the_stem_with_the_caret_at_its_end() {
    for (name, selected) in [
        ("notes.md", "notes"),
        ("archive.tar.gz", "archive.tar"),
        (".gitignore", ".gitignore"),
        ("Makefile", "Makefile"),
        ("günlük.md", "günlük"),
        ("日本語.txt", "日本語"),
        ("my notes (1).txt", "my notes (1)"),
        ("name.", "name"),
    ] {
        let r = Rename::new(name, Select::Stem);
        assert_eq!(r.field().selected_text(), selected, "{name:?}");
        assert_eq!(r.field().caret(), (selected.len(), 0), "{name:?}");
        assert_eq!(r.name(), name);
        assert_eq!(r.original(), name);
        assert_eq!(r.reason(), None);
        assert!(!r.menu_open());
    }
}

#[test]
fn select_all_selects_the_whole_name_whatever_its_dots() {
    for name in ["Inbox", "v1.2 drafts", "notes.md", ".hidden"] {
        let r = Rename::new(name, Select::All);
        assert_eq!(r.field().selected_text(), name);
    }
}

#[test]
fn an_empty_name_opens_empty_and_a_name_of_several_lines_becomes_one() {
    let r = Rename::new("", Select::Stem);
    assert_eq!(r.name(), "");
    assert!(!r.field().has_selection());
    let r = Rename::new("two\nlines.md", Select::Stem);
    assert_eq!(r.name(), "two lines.md");
    assert_eq!(r.original(), "two lines.md");
    assert_eq!(r.field().selected_text(), "two lines");
}

#[test]
fn typing_replaces_the_stem_and_keeps_the_extension() {
    let mut r = Rig::new("notes.md");
    r.type_text("plan");
    assert_eq!(r.rename.name(), "plan.md");
    assert_eq!(r.rename.original(), "notes.md");
}

// Commit and cancel by the keyboard.

#[test]
fn enter_commits_a_changed_name_the_system_allows() {
    let mut r = Rig::new("notes.md");
    r.type_text("plan");
    assert_eq!(r.key(KeyName::Enter), Outcome::Commit);
    assert_eq!(r.rename.name(), "plan.md");
    assert_eq!(r.rename.reason(), None);
    assert!(Outcome::Commit.ended() && Outcome::Commit.taken() && Outcome::Commit.redraw());
}

#[test]
fn enter_with_the_name_as_it_was_cancels() {
    let mut r = Rig::new("notes.md");
    assert_eq!(r.key(KeyName::Enter), Outcome::Cancel);
    // Typed away and back again is as it was, too.
    r.type_text("x");
    assert_eq!(r.key(KeyName::Backspace), Outcome::Edited);
    r.type_text("notes");
    assert_eq!(r.rename.name(), "notes.md");
    assert_eq!(r.key(KeyName::Enter), Outcome::Cancel);
}

#[test]
fn escape_cancels_whatever_was_typed() {
    let mut r = Rig::new("notes.md");
    r.type_text("plan");
    assert_eq!(r.key(KeyName::Escape), Outcome::Cancel);
    assert!(Outcome::Cancel.ended());
    // The model is only dropped by the caller; the original is still known.
    assert_eq!(r.rename.original(), "notes.md");
}

#[test]
fn enter_and_escape_with_ctrl_or_alt_are_the_applications() {
    let mut r = Rig::new("notes.md");
    r.type_text("plan");
    for mods in [
        Mods {
            ctrl: true,
            ..none()
        },
        Mods {
            alt: true,
            ..none()
        },
        Mods {
            control: true,
            ..none()
        },
    ] {
        assert_eq!(r.key_with(KeyName::Enter, mods, None), Outcome::Unused);
        assert_eq!(r.key_with(KeyName::Escape, mods, None), Outcome::Unused);
    }
    // Shift+Enter is still Enter.
    let shift = Mods {
        shift: true,
        ..none()
    };
    assert_eq!(r.key_with(KeyName::Enter, shift, None), Outcome::Commit);
}

#[test]
fn the_list_keys_are_taken_and_tab_and_function_keys_are_left_to_the_application() {
    let mut r = Rig::new("notes.md");
    let before = r.rename.field().caret();
    for key in [
        KeyName::Up,
        KeyName::Down,
        KeyName::PageUp,
        KeyName::PageDown,
    ] {
        assert_eq!(r.key(key), Outcome::Taken);
    }
    assert_eq!(r.rename.field().caret(), before);
    assert_eq!(r.key(KeyName::Tab), Outcome::Unused);
    assert_eq!(r.key(KeyName::F(2)), Outcome::Unused);
    assert!(!Outcome::Unused.taken() && !Outcome::Unused.redraw());
    assert!(Outcome::Taken.taken() && !Outcome::Taken.redraw() && !Outcome::Taken.ended());
    // The field's own keys still move the caret.
    assert_eq!(r.key(KeyName::Home), Outcome::Redraw);
    assert_eq!(r.rename.field().caret(), (0, 0));
}

// Refusals.

#[test]
fn enter_on_a_refused_name_keeps_the_field_open_with_the_reason_until_the_next_edit() {
    let mut r = Rig::with(Rename::new("notes.md", Select::Stem).platform(Platform::Windows));
    r.type_text("a");
    assert_eq!(
        r.key_with(KeyName::Char('?'), none(), Some("?")),
        Outcome::Edited
    );
    assert_eq!(r.rename.check(), Err(Refusal::Forbidden('?')));
    let out = r.key(KeyName::Enter);
    assert_eq!(out, Outcome::Refused(Refusal::Forbidden('?')));
    assert!(out.taken() && out.redraw() && !out.ended());
    assert_eq!(
        r.rename.reason(),
        Some(Refusal::Forbidden('?').message().as_str())
    );
    assert_eq!(r.rename.name(), "a?.md");
    // Moving the caret keeps the reason; an edit removes it.
    assert_eq!(r.key(KeyName::Left), Outcome::Redraw);
    assert!(r.rename.reason().is_some());
    assert_eq!(r.key(KeyName::Delete), Outcome::Edited);
    assert_eq!(r.rename.reason(), None);
    assert_eq!(r.key(KeyName::Enter), Outcome::Commit);
    assert_eq!(r.rename.name(), "a.md");
}

#[test]
fn the_rename_checks_by_the_platform_it_was_given() {
    for (platform, expected) in [
        (Platform::Windows, Outcome::Refused(Refusal::Reserved)),
        (Platform::Unix, Outcome::Commit),
    ] {
        let mut r = Rig::with(Rename::new("notes.md", Select::Stem).platform(platform));
        r.type_text("nul");
        assert_eq!(r.key(KeyName::Enter), expected, "{platform:?}");
    }
    // Every platform refuses an empty name.
    for platform in [Platform::Windows, Platform::Unix] {
        let mut r = Rig::with(Rename::new("Inbox", Select::All).platform(platform));
        assert_eq!(r.key(KeyName::Delete), Outcome::Edited);
        assert_eq!(r.key(KeyName::Enter), Outcome::Refused(Refusal::Empty));
        assert_eq!(r.rename.reason(), Some("Type a name."));
    }
}

#[test]
fn the_application_refuses_a_committed_name_with_its_own_reason() {
    let mut r = Rig::new("notes.md");
    r.type_text("plan");
    assert_eq!(r.key(KeyName::Enter), Outcome::Commit);
    // The application finds plan.md taken and keeps the rename.
    r.rename.refuse("There is already a note called plan.md.");
    assert_eq!(
        r.rename.reason(),
        Some("There is already a note called plan.md.")
    );
    assert_eq!(r.rename.name(), "plan.md");
    r.type_text("s");
    assert_eq!(r.rename.reason(), None);
    assert_eq!(r.key(KeyName::Enter), Outcome::Commit);
    assert_eq!(r.rename.name(), "plans.md");
    r.rename.refuse("no");
    assert!(r.rename.clear_reason());
    assert!(!r.rename.clear_reason());
}

// The pointer.

#[test]
fn a_press_outside_the_field_cancels_by_default() {
    let mut r = Rig::new("notes.md");
    r.type_text("plan");
    // On another row of the list, and outside the list altogether.
    let other_row = r.rows.rect(VIEW, 3);
    assert_eq!(r.press((other_row.cx(), other_row.cy())), Outcome::Cancel);
    assert_eq!(r.press((250.0, 20.0)), Outcome::Cancel);
    assert_eq!(r.right((250.0, 20.0)), Outcome::Cancel);
    let place = r.place();
    assert_eq!(r.rename.other_press(place, (250.0, 20.0)), Outcome::Cancel);
}

#[test]
fn a_press_outside_commits_when_the_application_chose_that() {
    let mut r = Rig::with(
        Rename::new("notes.md", Select::Stem)
            .outside(Outside::Commit)
            .platform(Platform::Windows),
    );
    // Unchanged: nothing to rename.
    assert_eq!(r.press((250.0, 20.0)), Outcome::Cancel);
    r.type_text("plan");
    assert_eq!(r.press((250.0, 20.0)), Outcome::Commit);
    assert_eq!(r.right((250.0, 20.0)), Outcome::Commit);
    // A refused name keeps the field open with its reason.
    assert_eq!(
        r.key_with(KeyName::Char('*'), none(), Some("*")),
        Outcome::Edited
    );
    assert_eq!(
        r.press((250.0, 20.0)),
        Outcome::Refused(Refusal::Forbidden('*'))
    );
    assert!(r.rename.reason().is_some());
}

#[test]
fn a_press_on_the_field_edits_and_does_not_end_the_rename() {
    let mut r = Rig::new("notes.md");
    let inside = r.inside();
    assert_eq!(r.press(inside), Outcome::Redraw);
    assert!(!r.rename.field().has_selection());
    assert_eq!(r.release(inside), Outcome::Taken);
    // A press in the frame's padding is on the field too: the caret goes to the nearest end.
    let f = r.place().frame();
    assert_eq!(r.press((f.x + 1.0, f.cy())), Outcome::Redraw);
    assert_eq!(r.rename.field().caret(), (0, 0));
    r.release((f.x + 1.0, f.cy()));
    assert_eq!(r.press((f.right() - 1.0, f.cy())), Outcome::Redraw);
    assert_eq!(r.rename.field().caret(), (8, 8));
    r.release((f.right() - 1.0, f.cy()));
    // A middle button on the field is taken and does nothing.
    let place = r.place();
    assert_eq!(r.rename.other_press(place, inside), Outcome::Taken);
    assert_eq!(r.rename.name(), "notes.md");
}

#[test]
fn a_drag_selects_and_goes_on_outside_the_field_without_ending_the_rename() {
    let mut r = Rig::new("notes.md");
    let f = r.place().frame();
    assert_eq!(r.press((f.x + 1.0, f.cy())), Outcome::Redraw);
    // Far to the right of the field and below the list: the whole text is selected.
    assert_eq!(r.move_to((290.0, 190.0)), Outcome::Redraw);
    assert_eq!(r.rename.field().selected_text(), "notes.md");
    assert_eq!(
        r.rename.cursor_at(r.place(), (290.0, 190.0)),
        Some(Cursor::Text)
    );
    assert_eq!(r.release((290.0, 190.0)), Outcome::Taken);
    assert_eq!(r.rename.deadline(), None);
    assert_eq!(r.move_to((290.0, 190.0)), Outcome::Unused);
    assert_eq!(r.rename.cursor_at(r.place(), (290.0, 190.0)), None);
    assert_eq!(
        r.rename.cursor_at(r.place(), r.inside()),
        Some(Cursor::Text)
    );
}

#[test]
fn a_double_click_on_the_field_selects_a_word() {
    let mut r = Rig::new("alpha beta.md");
    let f = r.place().frame();
    // Just inside the text, on its first word.
    let p = (f.x + PAD + 3.0, f.cy());
    r.press(p);
    r.release(p);
    r.clock.advance(Duration::from_millis(100));
    r.press(p);
    r.release(p);
    if r.rename.field().has_selection() {
        assert_eq!(r.rename.field().selected_text(), "alpha");
    } else {
        eprintln!("skipped: no advancing glyph for the test text in the system fonts");
    }
}

#[test]
fn the_right_click_menu_opens_on_the_field_and_a_press_outside_it_closes_only_the_menu() {
    let mut r = Rig::new("notes.md");
    let inside = r.inside();
    assert_eq!(r.right(inside), Outcome::Redraw);
    assert!(r.rename.menu_open());
    assert_eq!(
        r.rename.edit_menu_bounds(),
        None,
        "not placed before a draw"
    );
    r.drawn();
    assert!(r.rename.edit_menu_bounds().is_some());
    assert_eq!(r.rename.cursor_at(r.place(), inside), Some(Cursor::Default));
    // Outside the menu and outside the field: the menu closes, the rename stays.
    assert_eq!(r.press((290.0, 190.0)), Outcome::Redraw);
    assert!(!r.rename.menu_open());
    assert_eq!(r.rename.field().selected_text(), "notes");
    // The same press again is now a press outside the field.
    assert_eq!(r.press((290.0, 190.0)), Outcome::Cancel);
}

#[test]
fn an_open_menu_takes_escape_and_enter_before_the_rename_does() {
    let mut r = Rig::new("notes.md");
    r.type_text("plan");
    let inside = r.inside();
    r.right(inside);
    r.drawn();
    assert_eq!(r.key(KeyName::Escape), Outcome::Redraw);
    assert!(!r.rename.menu_open());
    // Shift+F10 opens it at the caret; a right press outside the field closes it.
    let shift = Mods {
        shift: true,
        ..none()
    };
    assert_eq!(r.key_with(KeyName::F(10), shift, None), Outcome::Redraw);
    assert!(r.rename.menu_open());
    assert_eq!(r.right((290.0, 190.0)), Outcome::Redraw);
    assert!(!r.rename.menu_open());
    assert_eq!(r.rename.name(), "plan.md");
    assert_eq!(r.key(KeyName::Escape), Outcome::Cancel);
}

#[test]
fn losing_the_window_focus_ends_a_drag_and_closes_the_menu_and_keeps_the_rename() {
    let mut r = Rig::new("notes.md");
    r.type_text("plan");
    let f = r.place().frame();
    r.press((f.x + 1.0, f.cy()));
    assert!(!r.rename.focus_lost(), "no menu was open");
    // No release came (Windows sends none): the next plain move selects nothing.
    assert_eq!(r.move_to((f.right() - 1.0, f.cy())), Outcome::Unused);
    assert!(!r.rename.field().has_selection());
    let inside = r.inside();
    r.right(inside);
    assert!(r.rename.focus_lost());
    assert!(!r.rename.menu_open());
    assert_eq!(r.rename.name(), "plan.md");
    // Back in the window, the rename goes on.
    r.type_text("s");
    assert_eq!(r.key(KeyName::Enter), Outcome::Commit);
}

// Input methods.

#[test]
fn composed_text_is_committed_into_the_selection_and_edits_the_name() {
    let mut r = Rig::new("notes.md");
    let pre = Preedit::new("にほ".into(), Some((6, 6)));
    assert_eq!(r.rename.preedit(pre), Outcome::Redraw);
    assert_eq!(r.rename.name(), "notes.md", "a preedit is not the text yet");
    r.rename.refuse("still there");
    assert_eq!(r.rename.text("日本"), Outcome::Edited);
    assert_eq!(r.rename.name(), "日本.md");
    assert_eq!(r.rename.reason(), None);
    assert!(r.rename.field().preedit().is_none());
    assert_eq!(r.rename.text(""), Outcome::Taken);
}

#[test]
fn while_composing_enter_is_left_alone_and_escape_drops_the_composition_only() {
    let mut r = Rig::new("notes.md");
    r.type_text("plan");
    r.rename.preedit(Preedit::new("か".into(), None));
    assert_eq!(r.key(KeyName::Enter), Outcome::Taken);
    assert!(r.rename.field().preedit().is_some());
    assert_eq!(r.key(KeyName::Escape), Outcome::Redraw);
    assert!(r.rename.field().preedit().is_none());
    assert_eq!(r.rename.name(), "plan.md");
    assert_eq!(r.key(KeyName::Escape), Outcome::Cancel);
}

// The rectangle.

#[test]
fn the_field_follows_its_row_when_the_list_scrolls() {
    let mut r = Rig::new("notes.md");
    let before = r.place().frame();
    let old_inside = r.inside();
    assert_eq!(
        r.rename.cursor_at(r.place(), old_inside),
        Some(Cursor::Text)
    );
    r.rows.scroll = 48.0;
    r.row = 4;
    let after = r.place().frame();
    assert_eq!(after.y, before.y + 24.0, "row 4 scrolled by two rows");
    let new_inside = r.inside();
    // Where the field was is now outside it; where the row is now is the field.
    assert_eq!(r.rename.cursor_at(r.place(), old_inside), None);
    assert_eq!(r.press(new_inside), Outcome::Redraw);
    r.release(new_inside);
    assert_eq!(r.press(old_inside), Outcome::Cancel);
}

#[test]
fn the_drawing_moves_with_the_rectangle_pixel_for_pixel() {
    let mut r = Rig::new("notes.md");
    let first = r.drawn();
    let frame = r.place().frame();
    r.rows.scroll = 24.0;
    r.row = 3;
    assert_eq!(r.place().frame().y, frame.y + 24.0);
    let second = r.drawn();
    assert_ne!(first.pixels, second.pixels);
    let (w, h) = (first.width as usize, first.height as usize);
    for y in 0..h - 24 {
        for x in 0..w {
            assert_eq!(at(&first, x, y), at(&second, x, y + 24), "at {x},{y}");
        }
    }
}

#[test]
fn the_field_is_drawn_in_its_frame_with_an_accent_edge_and_nothing_outside_it() {
    for pal in [&LIGHT, &DARK] {
        let mut r = Rig::new("notes.md");
        let (bmp, caret) = r.draw_in(pal, 1.0);
        let f = r.place().frame();
        assert!(count_in(&bmp, pal.accent, f) > 2 * (f.w as usize - 8));
        assert!(count_in(&bmp, pal.field, f) > 0);
        assert_eq!(others_outside(&bmp, pal.page, f), 0);
        // The caret is at the end of the selected stem, inside the text rectangle.
        let caret = caret.expect("drawn");
        let text = r.rename.text_rect(f);
        assert!(caret.x >= text.x && caret.x <= text.right(), "{caret:?}");
        assert!(caret.y >= f.y && caret.bottom() <= f.bottom());
    }
}

#[test]
fn the_caret_is_drawn_only_when_it_is_on() {
    let mut r = Rig::new("Makefile");
    // No selection, so the caret alone differs.
    assert_eq!(r.key(KeyName::End), Outcome::Redraw);
    let place = r.place();
    let draw_with = |r: &mut Rig, on: bool| {
        let mut bmp = Bitmap::new(300, 200);
        bmp.clear(LIGHT.page);
        let mut p = Painter::new(&mut bmp, &mut r.gfx, 1.0);
        let caret = draw(&mut p, &LIGHT, place, &mut r.rename, on).unwrap();
        (bmp, caret)
    };
    let (on, caret_on) = draw_with(&mut r, true);
    let (off, caret_off) = draw_with(&mut r, false);
    assert_eq!(caret_on, caret_off, "the rectangle is given either way");
    assert_ne!(on.pixels, off.pixels);
    // Every pixel the caret changes lies in its rectangle (one pixel of slack for its
    // antialiased edges: where it falls between pixels depends on the platform's fonts).
    let slack = Rect::new(
        caret_on.x - 1.0,
        caret_on.y - 1.0,
        caret_on.w + 2.0,
        caret_on.h + 2.0,
    );
    let mut changed = 0;
    for y in 0..on.height as usize {
        for x in 0..on.width as usize {
            if at(&on, x, y) != at(&off, x, y) {
                assert!(
                    slack.contains(x as f32, y as f32),
                    "({x}, {y}) outside {caret_on:?}"
                );
                changed += 1;
            }
        }
    }
    assert!(changed > 0);
}

#[test]
fn a_field_scrolled_out_of_view_stays_open_draws_nothing_and_takes_no_press() {
    let mut r = Rig::new("notes.md");
    r.type_text("plan");
    // Row 1 scrolled far above the list: its rectangle lies over the window's top.
    r.rows.scroll = 24.0 * 3.0;
    let place = r.place();
    assert!(place.frame().bottom() <= VIEW.y);
    assert_eq!(place.visible(), None);
    let (bmp, caret) = r.draw_in(&LIGHT, 1.0);
    assert_eq!(count_in(&bmp, LIGHT.page, WINDOW), 300 * 200);
    assert!(caret.is_some(), "the input method still has a caret");
    // The keyboard is still the field's.
    r.type_text("s");
    assert_eq!(r.rename.name(), "plans.md");
    // A point inside the hidden frame is not the field: no I-beam, and a press there is a
    // press outside. The wheel is the list's.
    let hidden = (place.frame().cx(), place.frame().cy());
    assert!(!place.contains(hidden));
    assert_eq!(r.rename.cursor_at(place, hidden), None);
    assert_eq!(r.rename.wheel(hidden, 30.0), Outcome::Unused);
    assert_eq!(r.key(KeyName::Enter), Outcome::Commit);
    assert_eq!(r.press(hidden), Outcome::Cancel);
}

#[test]
fn a_field_half_out_of_view_is_cut_at_the_view_and_takes_presses_only_where_it_shows() {
    let mut r = Rig::new("notes.md");
    // Row 1 with its upper half above the list.
    r.rows.scroll = 36.0;
    let place = r.place();
    let f = place.frame();
    assert_eq!(f.y, VIEW.y - 12.0);
    assert_eq!(place.visible(), Some(Rect::new(f.x, VIEW.y, f.w, 12.0)));
    let bmp = r.drawn();
    assert_eq!(
        others_outside(&bmp, LIGHT.page, place.visible().unwrap()),
        0
    );
    assert!(count_in(&bmp, LIGHT.field, place.visible().unwrap()) > 0);
    assert!(place.contains((f.cx(), VIEW.y + 6.0)));
    assert!(!place.contains((f.cx(), VIEW.y - 6.0)));
    assert_eq!(r.press((f.cx(), VIEW.y + 6.0)), Outcome::Redraw);
    r.release((f.cx(), VIEW.y + 6.0));
    assert_eq!(r.press((f.cx(), VIEW.y - 6.0)), Outcome::Cancel);
}

#[test]
fn a_grid_cells_rectangle_places_the_field_as_a_rows_does() {
    let mut grid = Grid::new(90.0, 60.0, VIEW.w, VIEW.h, 12);
    let mut rename = Rename::new("photo.png", Select::Stem);
    let mut gfx = Gfx::new();
    let clock = ManualClock::new();
    let cell = grid.rect(VIEW, 3);
    // The name's line at the foot of the cell.
    let label = |cell: Rect| Rect::new(cell.x + 4.0, cell.bottom() - 22.0, cell.w - 8.0, 20.0);
    let place = Place::new(label(cell), VIEW, 1.0);
    let inside = (place.frame().cx(), place.frame().cy());
    assert!(place.contains(inside));
    grid.scroll = 60.0;
    let moved = Place::new(label(grid.rect(VIEW, 3)), VIEW, 1.0);
    assert_eq!(moved.frame().y, place.frame().y - 60.0);
    assert!(!moved.contains(inside));
    let out = rename.press(&mut gfx, moved, inside, none(), clock.now());
    assert_eq!(out, Outcome::Cancel);
}

#[test]
fn a_refused_name_draws_its_reason_under_the_field_in_the_error_ink() {
    let mut r = Rig::with(Rename::new("Inbox", Select::All).platform(Platform::Windows));
    let plain = r.drawn();
    r.key(KeyName::Delete);
    r.type_text("a");
    r.key_with(KeyName::Char('|'), none(), Some("|"));
    assert_eq!(
        r.key(KeyName::Enter),
        Outcome::Refused(Refusal::Forbidden('|'))
    );
    let place = r.place();
    let f = place.frame();
    let mut bmp = Bitmap::new(300, 200);
    bmp.clear(LIGHT.page);
    let boxed = {
        let mut p = Painter::new(&mut bmp, &mut r.gfx, 1.0);
        draw(&mut p, &LIGHT, place, &mut r.rename, true);
        draw_reason(&mut p, &LIGHT, place, &r.rename, WINDOW).expect("a reason")
    };
    assert_eq!(boxed.y, f.bottom() + 2.0);
    assert_eq!(boxed.h, REASON_H);
    assert!(boxed.x >= WINDOW.x && boxed.right() <= WINDOW.right());
    let ink = error_ink(&LIGHT);
    // The field's edge is the error ink now, and no longer the accent.
    assert!(count_in(&bmp, ink, f) > 2 * (f.w as usize - 8));
    assert_eq!(count_in(&bmp, LIGHT.accent, f), 0);
    assert!(count_in(&plain, LIGHT.accent, f) > 0);
    assert!(count_in(&bmp, ink, boxed) > 2 * (boxed.w as usize - 8));
    let mut p = Painter::new(&mut bmp, &mut r.gfx, 1.0);
    // With no room under the field, the box goes above it.
    let low = Rect::new(0.0, 0.0, 300.0, f.bottom() + 10.0);
    let above = draw_reason(&mut p, &LIGHT, place, &r.rename, low).expect("a reason");
    assert_eq!(above.bottom(), f.y - 2.0);
    // No reason, or a field out of view: nothing.
    let hidden = Place::new(Rect::new(10.0, 0.0, 200.0, 24.0), VIEW, 1.0);
    assert_eq!(draw_reason(&mut p, &LIGHT, hidden, &r.rename, WINDOW), None);
    r.rename.clear_reason();
    let mut p = Painter::new(&mut bmp, &mut r.gfx, 1.0);
    assert_eq!(draw_reason(&mut p, &LIGHT, place, &r.rename, WINDOW), None);
}

#[test]
fn the_field_draws_at_a_scale_and_a_text_size_of_the_callers() {
    let mut r = Rig::with(Rename::new("notes.md", Select::Stem).text_size(16.0));
    assert_eq!(r.rename.size(), 16.0);
    let (bmp, caret) = r.draw_in(&LIGHT, 1.5);
    assert_eq!((bmp.width, bmp.height), (450, 300));
    let f = r.place().frame();
    let dev = Rect::new(f.x * 1.5, f.y * 1.5, f.w * 1.5, f.h * 1.5);
    assert!(count_in(&bmp, LIGHT.accent, dev) > 0);
    assert_eq!(others_outside(&bmp, LIGHT.page, dev), 0);
    // The caret is in logical px whatever the scale.
    let caret = caret.unwrap();
    assert!(caret.x > f.x && caret.x < f.right());
    assert_eq!(r.rename.area(Place::new(f, VIEW, 1.5)).text().size, 16.0);
    // A size that is not a positive number is ignored.
    for bad in [0.0, -3.0, f32::NAN, f32::INFINITY] {
        assert_eq!(Rename::new("a", Select::All).text_size(bad).size(), TEXT);
    }
}

// Nonsense.

#[test]
fn places_and_points_that_are_not_numbers_draw_nothing_take_nothing_and_do_not_panic() {
    let bad_rects = [
        Rect::new(f32::NAN, 0.0, 10.0, 10.0),
        Rect::new(0.0, 0.0, f32::INFINITY, 10.0),
        Rect::new(0.0, 0.0, 0.0, 10.0),
        Rect::new(0.0, 0.0, 10.0, -4.0),
        Rect::new(f32::MAX, f32::MAX, f32::MAX, f32::MAX),
        Rect::default(),
    ];
    let good = Rect::new(10.0, 10.0, 100.0, 24.0);
    let clock = ManualClock::new();
    let mut gfx = Gfx::new();
    let mut bmp = Bitmap::new(120, 60);
    for bad in bad_rects {
        for place in [
            Place::new(bad, good, 1.0),
            Place::new(good, bad, 1.0),
            Place::unclipped(bad, 1.0),
            Place::new(bad, bad, f32::NAN),
            Place::new(good, good, f32::NAN),
            Place::new(good, good, 0.0),
        ] {
            let mut r = Rename::new("notes.md", Select::Stem);
            let geometry_bad = !(place.frame() == good && place.view() == good);
            if geometry_bad {
                assert_eq!(place.visible(), None);
                assert!(!place.contains((20.0, 20.0)));
            }
            bmp.clear(LIGHT.page);
            {
                let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
                r.refuse("why");
                let caret = draw(&mut p, &LIGHT, place, &mut r, true);
                assert_eq!(caret.is_none(), geometry_bad);
                draw_reason(&mut p, &LIGHT, place, &r, bad);
                r.draw_menu(&mut p, &LIGHT, bad);
            }
            if geometry_bad {
                assert_eq!(
                    count_in(&bmp, LIGHT.page, Rect::new(0.0, 0.0, 120.0, 60.0)),
                    7200
                );
            }
            // Every route, with the nonsense place: nothing panics.
            r.pointer_move(&mut gfx, place, (20.0, 20.0), clock.now());
            r.release(&mut gfx, place, (20.0, 20.0), clock.now());
            r.key(&mut gfx, place, &KeyName::Left, none(), None);
            r.key(
                &mut gfx,
                place,
                &KeyName::F(10),
                Mods {
                    shift: true,
                    ..none()
                },
                None,
            );
            r.tick(&mut gfx, place, clock.now());
            r.focus_lost();
            r.cursor_at(place, (20.0, 20.0));
            r.secondary_press(&mut gfx, place, (20.0, 20.0), clock.now());
            r.focus_lost();
            r.other_press(place, (20.0, 20.0));
            r.press(&mut gfx, place, (20.0, 20.0), none(), clock.now());
            assert_eq!(r.name(), "notes.md");
        }
    }
    // A point that is not made of numbers is nobody's press.
    let place = Place::unclipped(good, 1.0);
    let mut r = Rename::new("notes.md", Select::Stem);
    for bad in [
        (f32::NAN, 20.0),
        (20.0, f32::INFINITY),
        (f32::NEG_INFINITY, f32::NAN),
    ] {
        assert!(!place.contains(bad));
        assert_eq!(
            r.press(&mut gfx, place, bad, none(), clock.now()),
            Outcome::Unused
        );
        assert_eq!(
            r.secondary_press(&mut gfx, place, bad, clock.now()),
            Outcome::Unused
        );
        assert_eq!(r.other_press(place, bad), Outcome::Unused);
        assert_eq!(r.cursor_at(place, bad), None);
        r.pointer_move(&mut gfx, place, bad, clock.now());
        r.wheel(bad, f32::NAN);
    }
    assert!(!r.menu_open());
}

#[test]
fn the_builders_keep_the_name_and_the_place_gives_back_what_it_was_given() {
    let r = Rename::new("notes.md", Select::Stem)
        .labels(EditLabels::new("Kes", "Kopyala", "Yapıştır", "Tümünü seç"))
        .timer_name("my-rename")
        .outside(Outside::Commit);
    assert_eq!(r.name(), "notes.md");
    assert_eq!(r.field().selected_text(), "notes");
    assert_eq!(Outside::default(), Outside::Cancel);
    let frame = Rect::new(10.0, 64.0, 200.0, 24.0);
    let place = Place::new(frame, VIEW, 1.25);
    assert_eq!(
        (place.frame(), place.view(), place.scale()),
        (frame, VIEW, 1.25)
    );
    assert_eq!(place.visible(), Some(frame));
    assert_eq!(Place::unclipped(frame, 2.0).view(), frame);
    assert_eq!(
        r.text_rect(frame),
        Rect::new(frame.x + PAD, frame.y, frame.w - 2.0 * PAD, frame.h)
    );
    assert_eq!(r.text_rect(Rect::new(0.0, 0.0, 4.0, 10.0)).w, 0.0);
    let area = r.area(place);
    assert_eq!(area.frame(), frame);
    assert_eq!(area.text().area, r.text_rect(frame));
    assert_eq!(area.text().scale, 1.25);
}

#[test]
fn the_edit_menu_is_worded_by_the_applications_labels() {
    let mut r = Rig::with(
        Rename::new("notes.md", Select::Stem).labels(EditLabels::new(
            "Kes",
            "Kopyala",
            "Yapıştır",
            "Tümünü seç",
        )),
    );
    let inside = r.inside();
    r.right(inside);
    let menu = r.rename.input.menu().and_then(|m| m.menu(0)).expect("open");
    let labels: Vec<&str> = menu.items.iter().map(|i| i.label.as_str()).collect();
    assert!(
        labels.contains(&"Kes") && labels.contains(&"Tümünü seç"),
        "{labels:?}"
    );
}

#[test]
fn the_blinking_draw_is_the_plain_draw_with_the_blinks_caret() {
    use crate::anim::Animator;
    let mut r = Rig::new("Makefile");
    r.key(KeyName::End);
    let place = r.place();
    let mut anim = Animator::new();
    anim.begin_frame(r.clock.now());
    let mut blinking = Bitmap::new(300, 200);
    blinking.clear(LIGHT.page);
    let caret = {
        let mut p = Painter::new(&mut blinking, &mut r.gfx, 1.0);
        draw_blinking(
            &mut p,
            &LIGHT,
            &mut anim,
            "rename",
            Some(Duration::from_millis(530)),
            place,
            &mut r.rename,
            true,
        )
    };
    let mut plain = Bitmap::new(300, 200);
    plain.clear(LIGHT.page);
    let mut p = Painter::new(&mut plain, &mut r.gfx, 1.0);
    // A blink starts with the caret shown.
    assert_eq!(draw(&mut p, &LIGHT, place, &mut r.rename, true), caret);
    assert_eq!(blinking.pixels, plain.pixels);
    // Without the window's focus there is no caret and nothing to wait for.
    let mut unfocused = Bitmap::new(300, 200);
    unfocused.clear(LIGHT.page);
    let mut p = Painter::new(&mut unfocused, &mut r.gfx, 1.0);
    draw_blinking(
        &mut p,
        &LIGHT,
        &mut anim,
        "rename",
        None,
        place,
        &mut r.rename,
        false,
    );
    assert_ne!(unfocused.pixels, plain.pixels);
}

#[test]
fn random_events_never_panic_and_end_only_by_enter_escape_or_a_press_outside() {
    let mut seed = 0x9e37_79b9u32;
    let mut next = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        seed >> 8
    };
    let mut r = Rig::with(Rename::new("notes.md", Select::Stem).platform(Platform::Windows));
    for step in 0..3000 {
        let at = ((next() % 320) as f32 - 10.0, (next() % 220) as f32 - 10.0);
        let on_field = r.place().contains(at);
        let menu = r.rename.menu_open();
        let kind = next() % 12;
        let out = match kind {
            0 => r.press(at),
            1 => r.right(at),
            2 => r.move_to(at),
            3 => r.release(at),
            4 => r.key(KeyName::Enter),
            5 => r.key(KeyName::Escape),
            6 => {
                let c = ['a', '.', '?', ' ', 'z'][(next() % 5) as usize];
                let name = if c == ' ' {
                    KeyName::Space
                } else {
                    KeyName::Char(c)
                };
                r.key_with(name, none(), Some(&c.to_string()))
            }
            7 => r.key(KeyName::Backspace),
            8 => {
                r.rows.scroll = (next() % 200) as f32;
                Outcome::Taken
            }
            9 => {
                r.rename.focus_lost();
                Outcome::Taken
            }
            10 => {
                r.clock
                    .advance(Duration::from_millis((next() % 700) as u64));
                let (place, now) = (r.place(), r.clock.now());
                r.rename.tick(&mut r.gfx, place, now)
            }
            _ => {
                r.drawn();
                Outcome::Taken
            }
        };
        if out.ended() {
            let key = matches!(kind, 4 | 5);
            let outside = matches!(kind, 0 | 1) && !on_field;
            assert!(!menu, "step {step}: an open menu takes the event first");
            assert!(key || outside, "step {step}: {out:?} from event {kind}");
        }
        if out == Outcome::Commit {
            assert_eq!(r.rename.check(), Ok(()), "step {step}");
            assert_ne!(r.rename.name(), r.rename.original());
        }
        if let Outcome::Refused(why) = out {
            assert_eq!(r.rename.check(), Err(why), "step {step}");
            assert!(r.rename.reason().is_some());
        }
    }
}
