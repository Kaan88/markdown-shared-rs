//! Tests for [`crate::search`]: ranking, the groups, the keys, the pointer, placement, the drawing
//! in four palettes at two scales, the lifts out of the palette, the menu and the keycaps, and a
//! seeded random input sequence against a plain model. No test depends on a font's pixel widths:
//! they compare against the rectangles the module reports and the palette's colours at points
//! that are geometry alone.
//!
//! The sheets: `cargo test --release -p mdshared-ui search_sheet -- --ignored` writes
//! `search-*.png` under `target/specimen/`, or under `TK23_SPECIMEN_DIR` when that is set.

use super::*;
use crate::gfx::{Face, Gfx, Painter, mix};
use crate::menu::Look as MenuLook;
use crate::textfield::{FieldInput, FieldOutcome};
use crate::theme::{DARK, LIGHT, Palette};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;
use std::cell::RefCell;

pub(super) const WIN: Rect = Rect::new(0.0, 0.0, 900.0, 600.0);
pub(super) const FIELD: Rect = Rect::new(250.0, 6.0, 400.0, 28.0);
pub(super) const NONE: Mods = Mods {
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
const PALETTES: [Palette; 4] = [LIGHT, DARK, HIGH_CONTRAST_LIGHT, HIGH_CONTRAST_DARK];

thread_local! {
    static GFX: RefCell<Gfx> = RefCell::new(Gfx::new());
}

fn draw_cut_test(s: &mut Search, scale: f32) {
    let mut bmp = Bitmap::new((900.0 * scale) as u32, (600.0 * scale) as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    draw_search_list(&mut p, &LIGHT, s, FIELD, WIN, &mut |_, _, _| false);
}

fn cut_test_search(scale: f32) -> Search {
    let mut s = Search::default().with_width(400.0);
    s.set_results(
        (0..30)
            .map(|i| Found::new(i, 0, format!("{i} {}", "long title ".repeat(40))))
            .collect(),
    );
    s.open(FIELD, WIN);
    draw_cut_test(&mut s, scale);
    s
}

#[test]
fn a_current_row_needs_keyboard_navigation_before_it_offers_a_tooltip() {
    for scale in [1.0, 1.25, 1.5] {
        let mut s = cut_test_search(scale);
        assert!(s.cut_tooltip().is_none());
        let _ = s.key(&KeyName::Down, NONE);
        draw_cut_test(&mut s, scale);
        assert!(s.cut_tooltip().unwrap().text.starts_with("1 "));
        let _ = s.route_pointer(1.0, 1.0);
        assert!(s.cut_tooltip().is_none());
        let _ = s.key(&KeyName::Down, NONE);
        draw_cut_test(&mut s, scale);
        assert!(s.cut_tooltip().is_some());
        s.set_results(vec![Found::new(50, 0, "replacement ".repeat(100))]);
        draw_cut_test(&mut s, scale);
        assert!(s.cut_tooltip().is_none());
    }
}

#[test]
fn replacing_results_gives_a_new_tooltip_identity_and_clears_keyboard_intent() {
    for scale in [1.0, 1.25, 1.5] {
        let mut s = cut_test_search(scale);
        let row = s.row_rect(0).unwrap();
        let _ = s.route_pointer(row.x + 20.0, row.cy());
        draw_cut_test(&mut s, scale);
        let before = s.cut_tooltip().unwrap().key;
        s.set_results(vec![Found::new(900, 0, "different ".repeat(100))]);
        draw_cut_test(&mut s, scale);
        let row = s.row_rect(0).unwrap();
        let _ = s.route_pointer(row.x + 20.0, row.cy());
        draw_cut_test(&mut s, scale);
        assert_ne!(before, s.cut_tooltip().unwrap().key);
    }
}

#[test]
fn scrolling_retargets_the_tooltip_to_the_row_under_the_pointer() {
    for scale in [1.0, 1.25, 1.5] {
        let mut s = cut_test_search(scale);
        let row = s.row_rect(1).unwrap();
        let x = row.x + 20.0;
        let y = row.cy();
        let _ = s.route_pointer(x, y);
        draw_cut_test(&mut s, scale);
        assert!(s.cut_tooltip().unwrap().text.starts_with("1 "));
        let _ = s.route_wheel(x, y, ROW_H * 3.0);
        draw_cut_test(&mut s, scale);
        assert!(s.cut_tooltip().is_some());
        let tip = s.cut_tooltip().unwrap();
        assert!(tip.text.starts_with("4 "));
        assert!(tip.anchor.contains(x, y));
    }
}

#[test]
fn closing_a_search_forgets_the_cut_answers() {
    for scale in [1.0, 1.25, 1.5] {
        let mut s = cut_test_search(scale);
        assert!(s.cut(0).unwrap().0.title);
        s.close();
        assert!(s.cut(0).is_none());
    }
}

#[test]
fn a_partially_visible_row_anchors_its_tooltip_inside_the_list() {
    for scale in [1.0, 1.25, 1.5] {
        let mut s = cut_test_search(scale);
        let row = s.row_rect(0).unwrap();
        let _ = s.route_pointer(row.x + 20.0, row.cy());
        let _ = s.route_wheel(row.x + 20.0, row.cy(), ROW_H / 2.0);
        draw_cut_test(&mut s, scale);
        let tip = s.cut_tooltip().unwrap();
        assert!(tip.anchor.y >= s.list.y);
        assert!(tip.anchor.bottom() <= s.list.bottom());
    }
}

#[test]
fn a_partially_visible_keyboard_current_row_anchors_inside_the_list() {
    for scale in [1.0, 1.25, 1.5] {
        let mut s = cut_test_search(scale);
        let _ = s.key(&KeyName::Down, NONE);
        draw_cut_test(&mut s, scale);
        let _ = s.set_scroll(f64::from(ROW_H * 1.5));
        draw_cut_test(&mut s, scale);
        let row = s.row_rect(1).unwrap();
        assert!(row.y < s.list.y);
        let tip = s.cut_tooltip().unwrap();
        assert_eq!(tip.anchor.y, s.list.y);
        assert!(tip.anchor.bottom() <= s.list.bottom());
    }
}

#[test]
fn a_new_result_generation_restarts_the_tooltip_delay() {
    use crate::anim::{Clock, ManualClock};
    use std::time::Duration;
    for scale in [1.0, 1.25, 1.5] {
        let mut s = cut_test_search(scale);
        let row = s.row_rect(0).unwrap();
        let _ = s.route_pointer(row.x + 20.0, row.cy());
        draw_cut_test(&mut s, scale);
        let clock = ManualClock::new();
        let mut tip = crate::tooltip::Tooltip::new().with_delay(Duration::from_secs(1));
        s.update_cut_tooltip(&mut tip, clock.now());
        clock.advance(Duration::from_secs(1));
        assert!(tip.tick(clock.now()));
        s.set_results(vec![Found::new(50, 0, "replacement ".repeat(100))]);
        draw_cut_test(&mut s, scale);
        let row = s.row_rect(0).unwrap();
        let _ = s.route_pointer(row.x + 20.0, row.cy());
        draw_cut_test(&mut s, scale);
        assert!(s.update_cut_tooltip(&mut tip, clock.now()));
        assert!(tip.shown().is_none());
        assert!(tip.waiting().is_some());
        assert!(!tip.tick(clock.now()));
        clock.advance(Duration::from_secs(1));
        assert!(tip.tick(clock.now()));
        s.set_groups(vec![(0, "group".into())]);
        assert!(s.update_cut_tooltip(&mut tip, clock.now()));
        assert!(tip.shown().is_none());
    }
}

#[test]
fn the_drawn_ellipsis_agrees_with_the_cut_answer() {
    for scale in [1.0, 1.25, 1.5] {
        let title = "A long title for an ellipsis ".repeat(30);
        let mut s = Search::default().with_width(400.0);
        s.set_results(vec![Found::new(1, 0, &title)]);
        s.open(FIELD, WIN);
        draw_cut_test(&mut s, scale);
        let row = s.row_rect(0).unwrap();
        let room = (row.right() - s.right_inset() - 12.0 - (row.x + 14.0)).max(0.0);
        let mut gfx = Gfx::new();
        let mut scratch = Bitmap::new(1, 1);
        let shown = Painter::new(&mut scratch, &mut gfx, scale).elide(Face::Ui, 13.5, &title, room);
        assert!(shown.ends_with('…'));
        assert!(s.cut(0).unwrap().0.title);
        let mut a = Bitmap::new((900.0 * scale) as u32, (600.0 * scale) as u32);
        let mut b = Bitmap::new((900.0 * scale) as u32, (600.0 * scale) as u32);
        draw_search_list(
            &mut Painter::new(&mut a, &mut gfx, scale),
            &LIGHT,
            &mut s,
            FIELD,
            WIN,
            &mut |_, _, _| false,
        );
        let mut reference = Search::default().with_width(400.0);
        reference.set_results(vec![Found::new(1, 0, shown)]);
        reference.open(FIELD, WIN);
        draw_search_list(
            &mut Painter::new(&mut b, &mut gfx, scale),
            &LIGHT,
            &mut reference,
            FIELD,
            WIN,
            &mut |_, _, _| false,
        );
        assert!(!reference.cut(0).unwrap().0.title);
        assert_eq!(a.pixels, b.pixels);
    }
}

#[test]
fn reporting_cut_keeps_marked_title_pixels_unchanged() {
    for scale in [1.0, 1.25, 1.5] {
        for max in [0.0, 40.0, 300.0] {
            let mut old = Bitmap::new(600, 100);
            let mut new = Bitmap::new(600, 100);
            let mut gfx = Gfx::new();
            let label = "A marked search title that may be cut";
            let marks = [0, 2, 3, 10];
            {
                let mut p = Painter::new(&mut old, &mut gfx, scale);
                let mut x = 5.0;
                let end = x + max;
                let mut run = String::new();
                let mut hi = false;
                let mut at = 0;
                let flush = |p: &mut Painter, run: &mut String, hi: bool, x: &mut f32| {
                    if !run.is_empty() && end - *x > 0.0 {
                        *x += p.text(
                            if hi { Face::Semibold } else { Face::Ui },
                            13.5,
                            *x,
                            20.0,
                            run,
                            LIGHT.text,
                            end - *x,
                        );
                    }
                    run.clear();
                };
                for (i, ch) in label.chars().enumerate() {
                    let next = marks.get(at) == Some(&(i as u32));
                    if next {
                        at += 1;
                    }
                    if next != hi {
                        flush(&mut p, &mut run, hi, &mut x);
                        hi = next;
                    }
                    run.push(ch);
                }
                flush(&mut p, &mut run, hi, &mut x);
            }
            {
                let mut p = Painter::new(&mut new, &mut gfx, scale);
                crate::palette::draw_marked_with_cut(
                    &mut p,
                    5.0,
                    20.0,
                    label,
                    &marks,
                    max,
                    (Face::Ui, 13.5, LIGHT.text),
                    (Face::Semibold, LIGHT.text),
                );
            }
            assert_eq!(old.pixels, new.pixels);
        }
    }
}

#[test]
fn cut_results_offer_the_whole_text_for_the_hovered_or_current_row() {
    for scale in [1.0, 1.25, 1.5] {
        let mut s = Search::default().with_width(400.0);
        let long = "A very long result title ".repeat(20);
        let detail = "A very long detail ".repeat(20);
        s.set_results(vec![
            Found::new(1, 0, &long).detail("short").marks(vec![0, 1, 4]),
            Found::new(2, 0, "short").detail(&detail),
            Found::new(3, 0, "short").detail("short"),
        ]);
        s.open(FIELD, WIN);
        assert!(s.cut(0).is_none());
        let mut bmp = Bitmap::new((900.0 * scale) as u32, (600.0 * scale) as u32);
        let mut gfx = Gfx::new();
        let mut draw = |s: &mut Search| {
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            draw_search_list(&mut p, &LIGHT, s, FIELD, WIN, &mut |_, _, _| false);
        };
        draw(&mut s);
        assert_eq!(
            s.cut(0),
            Some((
                Cut {
                    title: true,
                    detail: false
                },
                long.as_str(),
                "short"
            ))
        );
        let row = s.row_rect(0).unwrap();
        let _ = s.route_pointer(row.x + 20.0, row.cy());
        draw(&mut s);
        let tip = s.cut_tooltip().unwrap();
        assert_eq!(tip.key.index, 0);
        assert_eq!(tip.text, format!("{long}\nshort"));
        let now = crate::anim::Clock::now(&crate::anim::ManualClock::new());
        let mut tooltip = crate::tooltip::Tooltip::new().with_delay(std::time::Duration::ZERO);
        tooltip.hover(now, Some(tip.into_over()));
        assert!(tooltip.tick(now));
        assert_eq!(tooltip.shown().unwrap().text, format!("{long}\nshort"));
        assert!(s.close());
        assert!(s.cut_tooltip().is_none());
        s.open(FIELD, WIN);
        draw(&mut s);
        let row = s.row_rect(1).unwrap();
        let _ = s.route_pointer(row.x + 20.0, row.cy());
        draw(&mut s);
        assert_eq!(
            s.cut(1).unwrap().0,
            Cut {
                title: false,
                detail: true
            }
        );
        assert_eq!(s.cut_tooltip().unwrap().text, format!("short\n{detail}"));
        let row = s.row_rect(2).unwrap();
        let _ = s.route_pointer(row.x + 20.0, row.cy());
        draw(&mut s);
        assert!(s.cut_tooltip().is_none());
        s.set_results(vec![]);
        assert!(s.cut(0).is_none());
    }
}

/// Lays `s` out under [`FIELD`] in [`WIN`] at scale 1.
pub(super) fn lay(s: &mut Search) {
    lay_at(s, FIELD, WIN, 1.0);
}

fn lay_at(s: &mut Search, field: Rect, area: Rect, scale: f32) {
    GFX.with(|g| s.layout(&mut g.borrow_mut(), field, area, scale));
}

pub(super) fn found(i: u32, group: u8) -> Found {
    Found::new(i, group, format!("Result {i}"))
        .detail(format!("detail {i}"))
        .action(Action::new(100 + i, "Open"))
}

/// `n` results, in groups of three, each with one action.
pub(super) fn results(n: u32) -> Vec<Found> {
    (0..n).map(|i| found(i, (i / 3) as u8)).collect()
}

pub(super) fn groups() -> Vec<(u8, String)> {
    (0..80u8).map(|g| (g, format!("Group {g}"))).collect()
}

/// An open search with `n` results, laid out.
pub(super) fn search(n: u32) -> Search {
    let mut s = Search::default();
    s.set_groups(groups());
    s.set_results(results(n));
    s.open(FIELD, WIN);
    lay(&mut s);
    s
}

fn key(s: &mut Search, k: KeyName) -> Outcome {
    s.key(&k, NONE)
}

fn click(s: &mut Search, x: f32, y: f32) -> Outcome {
    let o = s.press(FIELD, x, y);
    if o != Outcome::Redraw {
        return o;
    }
    s.release(x, y)
}

pub(super) fn point(r: Rect) -> (f32, f32) {
    (r.x + 24.0, r.cy())
}

pub(super) fn lcg(seed: &mut u64) -> u64 {
    *seed = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    *seed >> 33
}

// ---- ranking ----------------------------------------------------------------------------------

#[test]
fn typing_ranks_by_fuzzy_score_and_marks_what_matched() {
    let titles = [
        "Mozilla Firefox",
        "Fire Starter",
        "Notepad",
        "File Explorer",
    ];
    let r = rank("fire", titles, 10);
    // "Fire Starter" starts with the query, so it is first; "Notepad" does not match at all.
    let order: Vec<usize> = r.iter().map(|x| x.index).collect();
    assert_eq!(order.first(), Some(&1));
    assert!(!order.contains(&2));
    for x in &r {
        let t: Vec<char> = titles[x.index].chars().collect();
        let word: String = x.marks.iter().map(|&m| t[m as usize]).collect();
        assert!(
            word.to_lowercase().chars().eq("fire".chars()),
            "{} marks {word}",
            titles[x.index]
        );
    }
}

#[test]
fn an_empty_query_keeps_everything_in_order_and_a_limit_cuts() {
    let titles = ["b", "a", "c"];
    let r = rank("  ", titles, 10);
    assert_eq!(r.iter().map(|x| x.index).collect::<Vec<_>>(), [0, 1, 2]);
    assert!(r.iter().all(|x| x.marks.is_empty()));
    assert_eq!(rank("", titles, 2).len(), 2);
    assert!(rank("", titles, 0).is_empty());
    assert!(rank("zzz", titles, 5).is_empty());
    assert!(rank("x", Vec::<&str>::new(), 5).is_empty());
}

#[test]
fn ranking_takes_nonsense_without_panicking() {
    let long = "x".repeat(10_000);
    let q: String = (0..500)
        .map(|i| char::from_u32(0x4e00 + i).unwrap())
        .collect();
    for query in ["", &long, &q, "\0\u{202e}", "İi"] {
        let _ = rank(
            query,
            [long.as_str(), "", "İstanbul", "\u{1f600}"],
            usize::MAX,
        );
    }
}

/// Typed text reaches the field through its input, and every keystroke ranks and sets again: the
/// text and the caret equal what was typed however the results change.
#[test]
fn typing_edits_the_field_and_each_edit_asks_for_a_new_ranking() {
    let titles = [
        "Mozilla Firefox",
        "Fire Starter",
        "Notepad",
        "File Explorer",
    ];
    let mut s = Search::default();
    s.open(FIELD, WIN);
    let mut input = FieldInput::new();
    let typed = "fire";
    for (n, ch) in typed.char_indices() {
        let o = input.text(s.field_mut().field_mut(), &ch.to_string());
        assert_eq!(o, FieldOutcome::Edited);
        assert_eq!(s.edited(), Outcome::Edited);
        let ranked = rank(s.text(), titles, 10);
        s.set_results(
            ranked
                .iter()
                .map(|r| Found::new(r.index as u32, 0, titles[r.index]).marks(r.marks.clone()))
                .collect(),
        );
        assert_eq!(s.text(), &typed[..=n]);
        assert_eq!(s.field().field().caret(), (n + 1, n + 1));
    }
    assert!(s.results().len() >= 2 && s.results().len() < 4);
    assert_eq!(s.results()[0].title, "Fire Starter");
}

#[test]
fn typing_into_a_closed_search_opens_it() {
    let mut s = Search::default();
    assert!(!s.is_open());
    let mut input = FieldInput::new();
    input.text(s.field_mut().field_mut(), "a");
    assert_eq!(s.edited(), Outcome::Edited);
    assert!(s.is_open());
}

// ---- groups and the lines ----------------------------------------------------------------------

#[test]
fn a_heading_goes_in_where_a_labelled_group_begins_and_nowhere_else() {
    let mut s = Search::default();
    s.set_groups(vec![
        (1, "Programs".into()),
        (2, String::new()),
        (3, "History".into()),
    ]);
    s.set_results(vec![
        found(0, 1),
        found(1, 1),
        found(2, 2),
        found(3, 3),
        found(4, 1),
    ]);
    // Group 2 has an empty label, so no heading; group 1 comes twice, so two headings.
    assert_eq!(
        s.lines(),
        [
            Line::Heading(1),
            Line::Row(0),
            Line::Row(1),
            Line::Row(2),
            Line::Heading(3),
            Line::Row(3),
            Line::Heading(1),
            Line::Row(4)
        ]
    );
    s.open(FIELD, WIN);
    lay(&mut s);
    assert!(s.heading_rect(0).is_some());
    assert!(s.heading_rect(2).is_none());
    assert!(s.heading_rect(4).is_some());
    assert_eq!(s.group_label(1), Some("Programs"));
    assert_eq!(s.group_label(2), None);
    // Every line is the same kind of entry in the sections, in order.
    for (i, l) in s.lines().iter().enumerate() {
        let e = s.entry_of(i).unwrap();
        assert_eq!(
            matches!(l, Line::Heading(_)),
            matches!(e, crate::sections::Entry::Heading(_))
        );
    }
}

#[test]
fn a_label_is_kept_as_given_and_never_changed_to_upper_case() {
    let mut s = Search::default();
    s.set_groups(vec![(0, "Programlar ve ilerleme".into())]);
    assert_eq!(s.group_label(0), Some("Programlar ve ilerleme"));
}

#[test]
fn set_results_puts_the_cursor_on_the_first_row_and_the_action_at_zero_and_leaves_the_text() {
    let mut s = search(10);
    let mut input = FieldInput::new();
    input.text(s.field_mut().field_mut(), "abc");
    s.set_results(vec![
        found(7, 0)
            .action(Action::new(2, "B"))
            .action(Action::new(3, "C")),
        found(8, 0),
    ]);
    assert_eq!(s.current(), Some((7, 0)));
    key(&mut s, KeyName::Tab);
    key(&mut s, KeyName::Down);
    assert_eq!(s.current(), Some((8, 0)));
    s.set_results(results(4));
    assert_eq!(s.current_index(), Some(0));
    assert_eq!(s.current(), Some((0, 0)));
    assert_eq!(s.text(), "abc");
    s.set_results(Vec::new());
    assert_eq!(s.current(), None);
}

#[test]
fn no_more_results_than_the_most_are_kept() {
    let mut s = Search::default();
    s.set_results(results(MAX_RESULTS as u32 + 50));
    assert_eq!(s.results().len(), MAX_RESULTS);
}

// ---- keys --------------------------------------------------------------------------------------

#[test]
fn down_and_up_wrap_and_pass_over_headings() {
    let mut s = search(7);
    // Rows 0..2 are group 0, 3..5 group 1, 6 group 2: headings in between.
    let mut seen = vec![s.current_index().unwrap()];
    for _ in 0..7 {
        assert_eq!(key(&mut s, KeyName::Down), Outcome::Redraw);
        seen.push(s.current_index().unwrap());
    }
    assert_eq!(seen, [0, 1, 2, 3, 4, 5, 6, 0]);
    assert_eq!(key(&mut s, KeyName::Up), Outcome::Redraw);
    assert_eq!(s.current_index(), Some(6));
}

#[test]
fn two_hundred_results_wrap_to_the_first_and_the_current_row_stays_inside_the_list() {
    let mut s = search(200);
    for step in 0..199 {
        key(&mut s, KeyName::Down);
        lay(&mut s);
        let r = s.row_rect(s.current_index().unwrap()).unwrap();
        let l = s.list_rect();
        assert!(
            r.y >= l.y - 0.01 && r.bottom() <= l.bottom() + 0.01,
            "step {step}: {r:?} outside {l:?}"
        );
    }
    assert_eq!(s.current_index(), Some(199));
    key(&mut s, KeyName::Down);
    assert_eq!(s.current_index(), Some(0));
    lay(&mut s);
    let r = s.row_rect(0).unwrap();
    assert!(r.y >= s.list_rect().y - 0.01);
    key(&mut s, KeyName::Up);
    assert_eq!(s.current_index(), Some(199));
}

#[test]
fn page_keys_move_a_page_and_stop_at_the_ends() {
    let mut s = search(100);
    key(&mut s, KeyName::PageDown);
    let a = s.current_index().unwrap();
    assert!(a > 3, "a page is several rows: {a}");
    for _ in 0..40 {
        key(&mut s, KeyName::PageDown);
    }
    assert_eq!(s.current_index(), Some(99));
    key(&mut s, KeyName::PageUp);
    assert!(s.current_index().unwrap() < 99);
    for _ in 0..40 {
        key(&mut s, KeyName::PageUp);
    }
    assert_eq!(s.current_index(), Some(0));
}

#[test]
fn home_end_and_the_editing_keys_are_never_taken() {
    let mut s = search(5);
    for k in [
        KeyName::Home,
        KeyName::End,
        KeyName::Backspace,
        KeyName::Delete,
        KeyName::Char('a'),
    ] {
        assert_eq!(key(&mut s, k), Outcome::Unused);
    }
    for mods in [
        Mods { ctrl: true, ..NONE },
        Mods { alt: true, ..NONE },
        Mods {
            control: true,
            ..NONE
        },
    ] {
        for k in [KeyName::Down, KeyName::Enter, KeyName::Escape, KeyName::Tab] {
            assert_eq!(s.key(&k, mods), Outcome::Unused, "{k:?} {mods:?}");
        }
    }
    assert_eq!(s.current_index(), Some(0));
    assert!(s.is_open());
}

#[test]
fn a_preedit_keeps_every_key_for_the_field() {
    let mut s = search(5);
    let pre = crate::textfield::Preedit::new("か".into(), None);
    s.field_mut().field_mut().set_preedit(pre);
    for k in [
        KeyName::Up,
        KeyName::Down,
        KeyName::Enter,
        KeyName::Escape,
        KeyName::Tab,
    ] {
        assert_eq!(key(&mut s, k), Outcome::Unused);
    }
    assert!(s.is_open());
    assert_eq!(s.current_index(), Some(0));
}

#[test]
fn enter_runs_the_current_action_and_the_list_stays_open() {
    let mut s = search(4);
    let run = |found, action| Outcome::Run { found, action };
    assert_eq!(key(&mut s, KeyName::Enter), run(0, 100));
    key(&mut s, KeyName::Down);
    assert_eq!(key(&mut s, KeyName::Enter), run(1, 101));
    assert!(s.is_open());
    s.set_results(Vec::new());
    assert_eq!(key(&mut s, KeyName::Enter), Outcome::Unused);
}

#[test]
fn a_disabled_row_can_be_current_and_enter_runs_nothing_on_it() {
    let mut s = Search::default();
    s.set_results(vec![found(0, 0).disabled("Protected"), found(1, 0)]);
    s.open(FIELD, WIN);
    lay(&mut s);
    assert_eq!(s.current(), Some((0, 0)));
    assert_eq!(key(&mut s, KeyName::Enter), Outcome::Taken);
    assert_eq!(s.shown_actions(0), 0);
    assert!(s.action_rect(0, 0).is_none());
    // It has no actions to step to, so Tab and Right leave it.
    assert_eq!(key(&mut s, KeyName::Tab), Outcome::Unused);
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Unused);
    // A click on it chooses nothing.
    let (x, y) = point(s.row_rect(0).unwrap());
    assert_eq!(s.press(FIELD, x, y), Outcome::Redraw);
    assert_eq!(s.release(x, y), Outcome::Redraw);
}

pub(super) fn three_actions() -> Search {
    let mut s = Search::default();
    s.set_results(vec![
        Found::new(1, 0, "One")
            .action(Action::new(10, "A"))
            .action(Action::new(11, "B"))
            .action(Action::new(12, "C")),
        Found::new(2, 0, "Two").action(Action::new(20, "A")),
    ]);
    s.open(FIELD, WIN);
    lay(&mut s);
    s
}

#[test]
fn tab_walks_the_actions_and_leaves_the_search_from_the_last() {
    let mut s = three_actions();
    let run = |action| Outcome::Run { found: 1, action };
    assert_eq!(key(&mut s, KeyName::Enter), run(10));
    assert_eq!(key(&mut s, KeyName::Tab), Outcome::Redraw);
    assert_eq!(key(&mut s, KeyName::Enter), run(11));
    assert_eq!(key(&mut s, KeyName::Tab), Outcome::Redraw);
    assert_eq!(key(&mut s, KeyName::Enter), run(12));
    // From the last the cursor goes back to the field and Tab is the caller's.
    assert_eq!(key(&mut s, KeyName::Tab), Outcome::Unused);
    assert_eq!(s.current(), Some((1, 0)));
    assert!(!s.action_focus());
    // Escape inside the actions returns to the field, and the list stays open.
    key(&mut s, KeyName::Tab);
    key(&mut s, KeyName::Tab);
    assert_eq!(s.current(), Some((1, 2)));
    assert_eq!(key(&mut s, KeyName::Escape), Outcome::Redraw);
    assert_eq!(s.current(), Some((1, 0)));
    assert!(s.is_open());
}

#[test]
fn shift_tab_and_left_step_back_and_leave_at_the_field() {
    let mut s = three_actions();
    assert_eq!(s.key(&KeyName::Tab, SHIFT), Outcome::Unused);
    key(&mut s, KeyName::Tab);
    key(&mut s, KeyName::Tab);
    assert_eq!(s.key(&KeyName::Tab, SHIFT), Outcome::Redraw);
    assert_eq!(s.current(), Some((1, 1)));
    assert_eq!(key(&mut s, KeyName::Left), Outcome::Redraw);
    assert_eq!(s.current(), Some((1, 0)));
    assert!(!s.action_focus());
    assert_eq!(key(&mut s, KeyName::Left), Outcome::Unused);
}

#[test]
fn a_row_with_one_action_leaves_tab_and_right_to_the_caller() {
    let mut s = three_actions();
    key(&mut s, KeyName::Down);
    assert_eq!(s.current(), Some((2, 0)));
    assert_eq!(key(&mut s, KeyName::Tab), Outcome::Unused);
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Unused);
}

#[test]
fn right_enters_the_actions_only_with_the_caret_at_the_end_and_no_selection() {
    let mut s = three_actions();
    let mut input = FieldInput::new();
    input.text(s.field_mut().field_mut(), "abc");
    // The caret is at the end after typing.
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Redraw);
    assert_eq!(s.current(), Some((1, 1)));
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Redraw);
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Taken);
    assert_eq!(s.current(), Some((1, 2)));
    key(&mut s, KeyName::Escape);
    // Mid-text: the key is the field's.
    let tf = |s: &mut Search, k: KeyName, m: Mods| {
        s.field_mut().field_mut().handle_key(&k, m, None, false);
    };
    tf(&mut s, KeyName::Left, NONE);
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Unused);
    // With a selection (to the end): Unused as well.
    tf(&mut s, KeyName::End, NONE);
    tf(&mut s, KeyName::Left, SHIFT);
    assert!(s.field().field().has_selection());
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Unused);
}

#[test]
fn action_column_arrows_follow_screen_order_from_the_query() {
    let mut s = three_actions().with_action_column(true);
    let mut input = FieldInput::new();
    input.text(s.field_mut().field_mut(), "abc");
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Redraw);
    assert_eq!(s.current(), Some((1, 2)));
    assert_eq!(key(&mut s, KeyName::Left), Outcome::Taken);
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Redraw);
    assert_eq!(s.current(), Some((1, 1)));
    assert_eq!(key(&mut s, KeyName::Left), Outcome::Redraw);
    assert_eq!(s.current(), Some((1, 2)));
    key(&mut s, KeyName::Right);
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Redraw);
    assert_eq!(s.current(), Some((1, 0)));
    assert!(s.action_focus());
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Taken);
    assert_eq!(key(&mut s, KeyName::Left), Outcome::Redraw);
    assert_eq!(s.current(), Some((1, 1)));
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Redraw);
    assert_eq!(key(&mut s, KeyName::Escape), Outcome::Redraw);
    assert!(!s.action_focus());
    s.field_mut()
        .field_mut()
        .handle_key(&KeyName::Left, NONE, None, false);
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Unused);
    assert_eq!(key(&mut s, KeyName::Left), Outcome::Unused);
}

#[test]
fn action_column_tab_walks_left_to_right_and_leaves_from_the_primary() {
    let mut s = three_actions().with_action_column(true);
    for action in [2, 1, 0] {
        assert_eq!(key(&mut s, KeyName::Tab), Outcome::Redraw);
        assert_eq!(s.current(), Some((1, action)));
        assert!(s.action_focus());
    }
    assert_eq!(key(&mut s, KeyName::Tab), Outcome::Unused);
    assert!(!s.action_focus());
}

#[test]
fn action_column_shift_tab_walks_from_the_primary_back_to_the_query() {
    let mut s = three_actions().with_action_column(true);
    for _ in 0..3 {
        assert_eq!(key(&mut s, KeyName::Right), Outcome::Redraw);
    }
    assert_eq!(s.current(), Some((1, 0)));
    assert!(s.action_focus());
    for action in [1, 2] {
        assert_eq!(s.key(&KeyName::Tab, SHIFT), Outcome::Redraw);
        assert_eq!(s.current(), Some((1, action)));
        assert!(s.action_focus());
    }
    assert_eq!(s.key(&KeyName::Tab, SHIFT), Outcome::Redraw);
    assert_eq!(s.current(), Some((1, 0)));
    assert!(!s.action_focus());
    assert_eq!(s.key(&KeyName::Tab, SHIFT), Outcome::Unused);
}

#[test]
fn action_column_tab_leaves_from_the_primary_reached_by_right() {
    let mut s = three_actions().with_action_column(true);
    for _ in 0..3 {
        assert_eq!(key(&mut s, KeyName::Right), Outcome::Redraw);
    }
    assert_eq!(s.current(), Some((1, 0)));
    assert!(s.action_focus());
    assert_eq!(key(&mut s, KeyName::Tab), Outcome::Unused);
    assert_eq!(s.current(), Some((1, 0)));
    assert!(!s.action_focus());
}

#[test]
fn action_column_tab_can_focus_a_rows_only_action() {
    let mut s = three_actions().with_action_column(true);
    key(&mut s, KeyName::Down);
    assert_eq!(key(&mut s, KeyName::Tab), Outcome::Redraw);
    assert_eq!(s.current(), Some((2, 0)));
    assert!(s.action_focus());
    assert_eq!(s.key(&KeyName::Tab, SHIFT), Outcome::Redraw);
    assert!(!s.action_focus());
}

#[test]
fn action_column_left_keeps_the_only_action_focused() {
    let mut s = three_actions().with_action_column(true);
    key(&mut s, KeyName::Down);
    assert_eq!(key(&mut s, KeyName::Tab), Outcome::Redraw);
    assert_eq!(key(&mut s, KeyName::Left), Outcome::Taken);
    assert!(s.action_focus());
    assert_eq!(
        key(&mut s, KeyName::Enter),
        Outcome::Run {
            found: 2,
            action: 20,
        }
    );
}

#[test]
fn escape_closes_and_empties_and_a_second_escape_leaves() {
    let mut s = search(3);
    let mut input = FieldInput::new();
    input.text(s.field_mut().field_mut(), "abc");
    assert_eq!(key(&mut s, KeyName::Escape), Outcome::Closed);
    assert!(!s.is_open());
    assert_eq!(s.text(), "");
    assert_eq!(key(&mut s, KeyName::Escape), Outcome::Leave);
    assert!(!s.is_open());
}

#[test]
fn a_closed_search_opens_on_down_or_up_and_leaves_other_keys_alone() {
    let mut s = search(3);
    s.close();
    assert_eq!(key(&mut s, KeyName::Enter), Outcome::Unused);
    assert_eq!(key(&mut s, KeyName::Tab), Outcome::Unused);
    assert_eq!(key(&mut s, KeyName::Down), Outcome::Opened);
    assert!(s.is_open());
    assert_eq!(s.current_index(), Some(0));
    s.close();
    assert_eq!(key(&mut s, KeyName::Up), Outcome::Opened);
}

#[test]
fn the_empty_states_buttons_are_stops_of_tab_and_right_and_enter_presses_one() {
    let mut s = Search::default();
    s.set_empty(Some(
        Empty::new("Nothing matches")
            .button(7, "Scan a folder")
            .button(8, "Clear")
            .button(9, "Dropped"),
    ));
    assert_eq!(s.empty().unwrap().buttons.len(), MAX_BUTTONS);
    s.open(FIELD, WIN);
    lay(&mut s);
    assert!(s.showing_empty());
    assert_eq!(key(&mut s, KeyName::Enter), Outcome::Unused);
    assert_eq!(key(&mut s, KeyName::Tab), Outcome::Redraw);
    assert_eq!(key(&mut s, KeyName::Enter), Outcome::Button(7));
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Redraw);
    assert_eq!(key(&mut s, KeyName::Enter), Outcome::Button(8));
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Taken);
    assert_eq!(key(&mut s, KeyName::Left), Outcome::Redraw);
    assert_eq!(s.button_focus(), Some(0));
    assert_eq!(key(&mut s, KeyName::Tab), Outcome::Redraw);
    assert_eq!(key(&mut s, KeyName::Tab), Outcome::Unused);
    assert_eq!(s.button_focus(), None);
    // Right from the field with the caret at the end goes to the first button.
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Redraw);
    assert_eq!(s.button_focus(), Some(0));
    assert_eq!(s.key(&KeyName::Tab, SHIFT), Outcome::Redraw);
    assert_eq!(s.button_focus(), None);
    assert_eq!(key(&mut s, KeyName::Escape), Outcome::Closed);
}

#[test]
fn a_click_on_an_empty_state_button_gives_its_id_and_a_slide_off_gives_none() {
    let mut s = Search::default();
    s.set_empty(Some(
        Empty::new("Nothing").button(7, "Scan").button(8, "Clear"),
    ));
    s.open(FIELD, WIN);
    lay(&mut s);
    let b0 = s.button_rect(0).unwrap();
    let b1 = s.button_rect(1).unwrap();
    assert!(s.card().contains(b0.cx(), b0.cy()) && s.card().contains(b1.cx(), b1.cy()));
    assert!(b0.right() <= b1.x);
    assert_eq!(click(&mut s, b0.cx(), b0.cy()), Outcome::Button(7));
    assert_eq!(click(&mut s, b1.cx(), b1.cy()), Outcome::Button(8));
    assert_eq!(s.press(FIELD, b0.cx(), b0.cy()), Outcome::Redraw);
    assert_eq!(s.release(b1.cx(), b1.cy()), Outcome::Redraw);
    assert!(s.button_rect(2).is_none());
}

#[test]
fn with_no_results_and_no_empty_state_nothing_is_shown() {
    let mut s = Search::default();
    s.open(FIELD, WIN);
    lay(&mut s);
    assert_eq!(s.card().w, 0.0);
    assert!(!s.owns(Rect::default(), 450.0, 60.0));
    assert!(s.is_open());
}

// ---- the pointer -------------------------------------------------------------------------------

#[test]
fn owns_is_the_field_and_the_card_and_not_a_pixel_beside_them() {
    let s = search(5);
    let c = s.card();
    assert!(c.w > 0.0);
    assert!(s.owns(FIELD, FIELD.x + 1.0, FIELD.cy()));
    assert!(s.owns(FIELD, c.cx(), c.cy()));
    assert!(!s.owns(FIELD, FIELD.x - 1.0, FIELD.cy()));
    assert!(!s.owns(FIELD, FIELD.right(), FIELD.cy()));
    assert!(!s.owns(FIELD, c.x - 1.0, c.cy()));
    assert!(!s.owns(FIELD, c.cx(), c.bottom() + 1.0));
    let mut closed = search(5);
    closed.close();
    assert!(!closed.owns(FIELD, c.cx(), c.cy()));
    assert!(closed.owns(FIELD, FIELD.cx(), FIELD.cy()));
}

#[test]
fn a_press_beside_the_field_closes_the_list_and_is_outside_and_a_press_on_the_field_is_not() {
    let mut s = search(5);
    assert_eq!(s.press(FIELD, FIELD.x - 5.0, FIELD.cy()), Outcome::Outside);
    assert!(!s.is_open());
    assert!(Outcome::Outside.taken());
    // Closed, the same press is nobody's.
    assert_eq!(s.press(FIELD, FIELD.x - 5.0, FIELD.cy()), Outcome::Unused);
    let mut s = search(5);
    assert_eq!(s.press(FIELD, FIELD.cx(), FIELD.cy()), Outcome::Focus);
    assert!(s.is_open());
    // A press in the page below the card is outside, too.
    assert_eq!(s.press(FIELD, 5.0, 590.0), Outcome::Outside);
    // Closed, a press on the field is still the field's.
    assert_eq!(s.press(FIELD, FIELD.cx(), FIELD.cy()), Outcome::Focus);
}

#[test]
fn a_press_and_release_on_one_row_runs_its_default_action_and_on_two_rows_runs_nothing() {
    let mut s = search(6);
    let (x, y) = point(s.row_rect(1).unwrap());
    assert_eq!(
        click(&mut s, x, y),
        Outcome::Run {
            found: 1,
            action: 101
        }
    );
    assert_eq!(s.current_index(), Some(1), "the press made it current");
    let (x2, y2) = point(s.row_rect(4).unwrap());
    assert_eq!(s.press(FIELD, x2, y2), Outcome::Redraw);
    assert_eq!(s.release(x, y), Outcome::Redraw);
    assert!(s.is_open());
    // A release with nothing held is nobody's.
    assert_eq!(s.release(x, y), Outcome::Unused);
}

#[test]
fn a_press_lost_between_the_press_and_the_release_runs_nothing() {
    let mut s = search(6);
    let (x, y) = point(s.row_rect(2).unwrap());
    assert_eq!(s.press(FIELD, x, y), Outcome::Redraw);
    assert!(s.cancel());
    assert_eq!(s.release(x, y), Outcome::Unused);
    assert!(s.is_open());
    assert!(!s.cancel(), "nothing left to drop");
}

#[test]
fn a_click_on_an_action_runs_that_action_and_not_the_default() {
    let mut s = three_actions();
    // The current row shows all of them.
    let b = s.action_rect(0, 2).expect("current row shows every action");
    assert_eq!(
        click(&mut s, b.cx(), b.cy()),
        Outcome::Run {
            found: 1,
            action: 12
        }
    );
    assert_eq!(s.current(), Some((1, 2)));
    // Their places do not overlap, and the keycap is right of them.
    let a0 = s.action_rect(0, 0).unwrap();
    let a1 = s.action_rect(0, 1).unwrap();
    assert!(a0.right() <= a1.x && a1.right() <= b.x);
    let cap = s.keycap_rect().unwrap();
    assert!(b.right() <= cap.x);
    assert!(s.row_rect(0).unwrap().right() >= cap.right());
}

#[test]
fn action_column_aligns_primaries_across_groups_and_keeps_pointer_hits() {
    for scale in [1.0, 1.25, 1.5] {
        for count in [4, 30] {
            let mut s = Search::default().with_action_column(true);
            s.set_groups(groups());
            s.set_results(
                (0..count)
                    .map(|i| {
                        let label = if i % 2 == 0 { "Open" } else { "Open item" };
                        let mut f = Found::new(i, (i / 2) as u8, format!("Result {i}"))
                            .action(Action::new(100 + i, label));
                        for k in 1..=(i % 4) {
                            f = f.action(Action::new(1000 + k, "Extra"));
                        }
                        f
                    })
                    .collect(),
            );
            s.open(FIELD, WIN);
            lay_at(&mut s, FIELD, WIN, scale);
            let primary = s.action_rect(0, 0).unwrap();
            for i in 0..4 {
                let a = s.action_rect(i, 0).unwrap();
                assert_eq!(a.x, primary.x);
                assert_eq!(a.right(), primary.right());
                for k in 1..=i {
                    assert!(s.action_rect_any(i, k).unwrap().right() < a.x);
                }
            }
            let target = s.action_rect(2, 0).unwrap();
            assert_eq!(s.press(FIELD, target.cx(), target.cy()), Outcome::Redraw);
            assert_eq!(s.action_rect(2, 0).unwrap().x, primary.x);
            assert_eq!(
                s.release(target.cx(), target.cy()),
                Outcome::Run {
                    found: 2,
                    action: 102
                }
            );
            let extra = s.action_rect(2, 2).unwrap();
            assert_eq!(
                click(&mut s, extra.cx(), extra.cy()),
                Outcome::Run {
                    found: 2,
                    action: 1002
                }
            );
        }
    }
}

#[test]
fn action_column_cut_tracks_the_actions_actually_shown() {
    for scale in [1.0, 1.25, 1.5] {
        let mut s = Search::default().with_width(400.0).with_action_column(true);
        let results = vec![
            found(0, 0),
            Found::new(1, 0, "Medium length title for item")
                .detail("Medium length detail for item")
                .action(Action::new(10, "Open"))
                .action(Action::new(11, "An exceptionally long extra action label")),
        ];
        s.set_results(results.clone());
        let mut default = Search::default().with_width(400.0);
        default.set_results(results);
        default.open(FIELD, WIN);
        draw_cut_test(&mut default, scale);
        s.open(FIELD, WIN);
        draw_cut_test(&mut s, scale);
        let before = s.cut(1).unwrap().0;
        assert_ne!(before, default.cut(1).unwrap().0);
        let row = s.row_rect(1).unwrap();
        let _ = s.route_pointer(row.x + 20.0, row.cy());
        draw_cut_test(&mut s, scale);
        let after = s.cut(1).unwrap().0;
        assert_eq!(
            before,
            Cut {
                title: false,
                detail: false
            }
        );
        assert!(after.title || after.detail);
        assert!(s.cut_tooltip().is_some());
        let _ = s.route_pointer(5.0, 590.0);
        draw_cut_test(&mut s, scale);
        assert_eq!(s.cut(1).unwrap().0, before);
    }
}

#[test]
fn a_hovered_row_shows_all_its_actions_and_others_only_the_first() {
    let mut s = Search::default();
    s.set_results(vec![
        found(0, 0).action(Action::new(5, "B")),
        found(1, 0).action(Action::new(6, "B")),
        found(2, 0).action(Action::new(7, "B")),
    ]);
    s.open(FIELD, WIN);
    lay(&mut s);
    assert_eq!(s.shown_actions(0), 2, "the current row");
    assert_eq!(s.shown_actions(2), 1);
    let (x, y) = point(s.row_rect(2).unwrap());
    let o = s.route_pointer(x, y);
    assert!(o.over && o.changed);
    assert_eq!(s.hover().0, Some(2));
    assert_eq!(s.shown_actions(2), 2);
    assert!(s.action_rect(2, 1).is_some());
    // Off the card the hover goes and the point is not the card's.
    let o = s.route_pointer(5.0, 590.0);
    assert!(!o.over && o.changed);
    assert_eq!(s.shown_actions(2), 1);
    assert!(!s.route_pointer(f32::NAN, 3.0).over);
}

#[test]
fn the_wheel_scrolls_the_rows_over_the_card_and_not_the_footer() {
    let mut s = search(100);
    s.set_footer(Some(
        Footer::new().key("Enter", "run").note("Every action asks"),
    ));
    lay(&mut s);
    let c = s.card();
    let footer = s.footer_rect();
    assert_eq!(footer.h, FOOTER_H);
    assert_eq!(footer.bottom(), c.bottom());
    assert_eq!(s.scroll(), 0.0);
    let o = s.route_wheel(c.cx(), c.cy(), 120.0);
    assert!(o.over && o.changed);
    assert!(s.scroll() > 100.0);
    lay(&mut s);
    assert_eq!(s.footer_rect(), footer, "the footer does not move");
    // Off the card nothing is taken.
    assert!(!s.route_wheel(5.0, 590.0, 120.0).over);
    // Back past the top stops at the top, and a NaN turn changes nothing.
    let _ = s.route_wheel(c.cx(), c.cy(), -1.0e9);
    assert_eq!(s.scroll(), 0.0);
    let _ = s.route_wheel(c.cx(), c.cy(), f32::NAN);
    assert_eq!(s.scroll(), 0.0);
}

#[test]
fn the_scrollbar_is_dragged_with_the_thumb_and_a_press_in_the_track_goes_to_it() {
    let mut s = search(100);
    let (_, thumb) = s.bar().expect("a hundred rows overflow");
    assert_eq!(s.press(FIELD, thumb.cx(), thumb.cy()), Outcome::Redraw);
    let o = s.route_pointer(thumb.cx(), thumb.cy() + 80.0);
    assert!(o.over && o.changed);
    assert!(s.scroll() > 0.0);
    assert_eq!(s.release(thumb.cx(), thumb.cy() + 80.0), Outcome::Redraw);
    lay(&mut s);
    let (track, thumb2) = s.bar().unwrap();
    let y = track.bottom() - 6.0;
    assert!(y > thumb2.bottom());
    let before = s.scroll();
    s.press(FIELD, track.cx(), y);
    s.release(track.cx(), y);
    assert!(s.scroll() > before);
    assert_eq!(s.current_index(), Some(0), "the bar moves no cursor");
}

#[test]
fn losing_the_keyboard_closes_the_list_and_drops_a_press() {
    let mut s = search(4);
    let (x, y) = point(s.row_rect(1).unwrap());
    s.press(FIELD, x, y);
    assert!(s.focus_lost());
    assert!(!s.is_open());
    assert_eq!(s.release(x, y), Outcome::Unused);
    assert!(!s.focus_lost());
}

// ---- placement ---------------------------------------------------------------------------------

fn intersects(a: Rect, b: Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

#[test]
fn the_card_never_covers_the_field_and_stays_inside_the_area_for_any_field() {
    let mut seed = 7u64;
    for _ in 0..200 {
        let area = Rect::new(
            (lcg(&mut seed) % 40) as f32,
            (lcg(&mut seed) % 40) as f32,
            320.0 + (lcg(&mut seed) % 900) as f32,
            260.0 + (lcg(&mut seed) % 700) as f32,
        );
        let w = 100.0 + (lcg(&mut seed) % 200) as f32;
        let field = Rect::new(
            area.x + (lcg(&mut seed) % (area.w as u64 - w as u64)) as f32,
            area.y + (lcg(&mut seed) % (area.h as u64 - 30)) as f32,
            w,
            28.0,
        );
        let mut s = Search::default();
        s.set_groups(groups());
        s.set_results(results(1 + (lcg(&mut seed) % 90) as u32));
        s.set_footer(Some(Footer::new().key("Enter", "run")));
        s.open(field, area);
        lay_at(&mut s, field, area, 1.0);
        let c = s.card();
        assert!(c.w > 0.0 && c.h > 0.0, "{area:?} {field:?}");
        assert!(
            c.x >= area.x - 0.01
                && c.y >= area.y - 0.01
                && c.right() <= area.right() + 0.01
                && c.bottom() <= area.bottom() + 0.01,
            "{c:?} not in {area:?}"
        );
        let room_below = area.bottom() - field.bottom();
        let room_above = field.y - area.y;
        if room_below.max(room_above) > 160.0 {
            assert!(!intersects(c, field), "{c:?} covers {field:?}");
        }
        assert!(c.h <= MAX_H + 0.5);
        // The list and footer are inside the card.
        let l = s.list_rect();
        assert!(l.x >= c.x && l.right() <= c.right() && l.y >= c.y && l.bottom() <= c.bottom());
        assert!(s.footer_rect().y >= l.bottom());
    }
}

#[test]
fn a_field_near_the_bottom_puts_the_card_above_it_and_a_wide_card_is_cut_to_the_area() {
    let area = Rect::new(0.0, 0.0, 500.0, 600.0);
    let field = Rect::new(100.0, 560.0, 300.0, 28.0);
    let mut s = Search::default();
    s.set_results(results(30));
    s.open(field, area);
    lay_at(&mut s, field, area, 1.0);
    let c = s.card();
    assert!(c.bottom() <= field.y + 0.01, "above the field: {c:?}");
    assert_eq!(c.w.round(), (area.w - 2.0 * MARGIN).round());
    let mut s = Search::default().with_width(300.0);
    s.set_results(results(3));
    s.open(FIELD, WIN);
    lay_at(&mut s, FIELD, WIN, 1.0);
    assert_eq!(s.card().w, 300.0);
    assert_eq!(Search::default().with_width(f32::NAN).width(), WIDTH);
    assert_eq!(Search::default().with_width(5.0).width(), WIDTH);
}

#[test]
fn the_card_is_centred_on_the_field_where_there_is_room() {
    let s = search(5);
    assert!((s.card().cx() - FIELD.cx()).abs() <= 1.0);
    assert!(s.card().y >= FIELD.bottom());
    assert_eq!(s.card().w, WIDTH.min(WIN.w - 2.0 * MARGIN));
}

#[test]
fn nonsense_rectangles_and_events_lay_out_nothing_and_panic_nowhere() {
    let nan = f32::NAN;
    let bad = [
        Rect::new(nan, 0.0, 10.0, 10.0),
        Rect::new(0.0, 0.0, 0.0, 0.0),
        Rect::new(0.0, 0.0, -5.0, 3.0),
        Rect::new(f32::INFINITY, 0.0, 10.0, 10.0),
    ];
    for b in bad {
        let mut s = Search::default();
        s.set_results(results(5));
        s.open(b, b);
        lay_at(&mut s, b, WIN, 1.0);
        lay_at(&mut s, FIELD, b, 1.0);
        lay_at(&mut s, FIELD, WIN, f32::NAN);
        assert_eq!(s.press(b, nan, 0.0), Outcome::Unused);
        let _ = s.press(b, 3.0, 3.0);
        let _ = s.release(nan, nan);
        let _ = s.route_pointer(nan, nan);
        let _ = s.route_wheel(nan, nan, nan);
        let _ = s.owns(b, nan, nan);
        let _ = s.row_rect(999);
        let _ = s.action_rect(999, 999);
    }
    // A search with nothing at all takes every key.
    let mut s = Search::default();
    let all = [
        KeyName::Down,
        KeyName::Up,
        KeyName::Enter,
        KeyName::Tab,
        KeyName::PageDown,
        KeyName::Right,
        KeyName::Left,
        KeyName::Escape,
    ];
    for k in &all {
        let _ = s.key(k, NONE);
    }
    s.open(FIELD, WIN);
    for k in &all {
        let _ = s.key(k, NONE);
    }
}

// ---- drawing -----------------------------------------------------------------------------------

fn bitmap(scale: f32) -> Bitmap {
    Bitmap::new((WIN.w * scale) as u32, (WIN.h * scale) as u32)
}

fn at(b: &Bitmap, x: f32, y: f32, scale: f32) -> [u8; 3] {
    let (xi, yi) = ((x * scale) as usize, (y * scale) as usize);
    let o = (yi * b.width as usize + xi) * 4;
    [b.pixels[o + 2], b.pixels[o + 1], b.pixels[o]]
}

fn no_pictures() -> impl FnMut(&mut Painter<'_>, Rect, u64) -> bool {
    |_, _, _| false
}

pub(super) fn shot(s: &mut Search, pal: &Palette, scale: f32, focused: bool) -> Bitmap {
    let mut bmp = bitmap(scale);
    bmp.clear(pal.page);
    GFX.with(|g| {
        let mut g = g.borrow_mut();
        let mut p = Painter::new(&mut bmp, &mut g, scale);
        let mut none = no_pictures();
        draw_search(&mut p, pal, s, FIELD, WIN, focused, false, &mut none);
    });
    bmp
}

#[test]
fn the_card_is_drawn_in_every_palette_at_both_scales_with_the_current_row_lit() {
    for pal in PALETTES {
        for scale in [1.0f32, 1.5] {
            let mut s = search(8);
            key(&mut s, KeyName::Down);
            let b = shot(&mut s, &pal, scale, true);
            let c = s.card();
            // The card's inside is the popup colour away from any row.
            assert_eq!(at(&b, c.x + 8.0, c.bottom() - 2.0, scale), pal.popup);
            // The current row is lit with the selected colour left of its lead, and another one
            // is not.
            let cur = s.row_rect(1).unwrap();
            let other = s.row_rect(3).unwrap();
            assert_eq!(at(&b, cur.x + 6.0, cur.cy(), scale), pal.on);
            assert_eq!(at(&b, other.x + 6.0, other.cy(), scale), pal.popup);
            // The accent bar stands at the row's left edge.
            assert_eq!(at(&b, cur.x + 1.0, cur.cy(), scale), pal.accent);
            // A heading's row is not lit.
            let h = s.heading_rect(0).unwrap();
            assert_eq!(at(&b, h.x + 4.0, h.cy(), scale), pal.popup);
            assert!(c.y > FIELD.bottom());
        }
    }
}

#[test]
fn only_the_rows_in_view_are_laid_out_and_drawn() {
    let mut s = search(500);
    let _ = shot(&mut s, &LIGHT, 1.0, true);
    assert_eq!(s.drawn_rows(), s.visible().len());
    assert!(
        s.drawn_rows() > 4 && s.drawn_rows() < 20,
        "{}",
        s.drawn_rows()
    );
    let _ = s.route_wheel(s.card().cx(), s.card().cy(), 3000.0);
    let _ = shot(&mut s, &LIGHT, 1.0, true);
    assert_eq!(s.drawn_rows(), s.visible().len());
    assert!(s.drawn_rows() < 20);
}

#[test]
fn the_footer_and_its_pixels_are_the_same_before_and_after_a_scroll() {
    let footer = Footer::new()
        .key("Enter", "run")
        .key("Esc", "close")
        .note("Asks first");
    let mut s = search(100);
    s.set_footer(Some(footer));
    let a = shot(&mut s, &LIGHT, 1.0, true);
    let f = s.footer_rect();
    let _ = s.route_wheel(s.card().cx(), s.card().cy(), 700.0);
    let b = shot(&mut s, &LIGHT, 1.0, true);
    assert_eq!(s.footer_rect(), f);
    for y in (f.y as u32)..(f.bottom() as u32) {
        for x in (f.x as u32)..(f.right() as u32) {
            let o = ((y * 900 + x) * 4) as usize;
            assert_eq!(a.pixels[o..o + 4], b.pixels[o..o + 4], "{x},{y}");
        }
    }
    // The footer's top edge is the popup's line.
    assert_eq!(at(&a, f.cx(), f.y, 1.0), LIGHT.popup_line);
    // Its keys drew caps (ink beyond the plain fill).
    let inked =
        (f.x as u32..(f.x + 120.0) as u32).any(|x| at(&a, x as f32, f.cy(), 1.0) != LIGHT.popup);
    assert!(inked);
}

#[test]
fn the_current_rows_enter_keycap_is_drawn_where_the_module_says() {
    for pal in PALETTES {
        let mut s = search(4);
        let b = shot(&mut s, &pal, 1.0, true);
        let cap = s.keycap_rect().unwrap();
        // Inside the cap, off its text, is the keycap fill.
        let fill = mix(pal.popup, pal.text, 0.07);
        assert_eq!(at(&b, cap.x + 3.0, cap.cy(), 1.0), fill);
        // The cap is on the current row, and a row that is not current draws no cap: no run
        // of fill-coloured pixels. A lone text pixel can match the fill by chance (it did on
        // macOS), so only a run of three or more counts as a cap.
        assert_eq!(cap.cy(), s.row_rect(0).unwrap().cy());
        let r = s.row_rect(2).unwrap();
        let (mut run, mut longest) = (0, 0);
        for x in r.x as u32..r.right() as u32 {
            run = if at(&b, x as f32, r.cy(), 1.0) == fill {
                run + 1
            } else {
                0
            };
            longest = longest.max(run);
        }
        assert!(longest < 3, "dark {} run {longest}", pal.dark);
    }
}

#[test]
fn matches_in_a_title_change_the_row_and_nothing_outside_it() {
    let mut plain = Search::default();
    plain.set_results(vec![Found::new(0, 0, "Mozilla Firefox")]);
    plain.open(FIELD, WIN);
    let mut marked = Search::default();
    marked.set_results(vec![
        Found::new(0, 0, "Mozilla Firefox").marks(vec![8, 9, 10, 11]),
    ]);
    marked.open(FIELD, WIN);
    let a = shot(&mut plain, &LIGHT, 1.0, true);
    let b = shot(&mut marked, &LIGHT, 1.0, true);
    assert_ne!(a.pixels, b.pixels);
    let r = plain.row_rect(0).unwrap();
    for y in 0..600u32 {
        for x in 0..900u32 {
            let o = ((y * 900 + x) * 4) as usize;
            if a.pixels[o..o + 4] != b.pixels[o..o + 4] {
                assert!(r.contains(x as f32, y as f32), "{x},{y} outside the row");
            }
        }
    }
}

fn marked_run(draw: impl FnOnce(&mut Painter<'_>)) -> Vec<u8> {
    let mut bmp = Bitmap::new(300, 40);
    bmp.clear(LIGHT.popup);
    let mut g = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut g, 1.0);
    draw(&mut p);
    bmp.pixels
}

/// The marked runs are semibold runs after the plain ones, in the colours given: drawn by
/// `draw_marked` the same as by hand.
#[test]
fn draw_marked_is_runs_of_the_two_faces_one_after_the_other() {
    let pal = LIGHT;
    let by_lift = |marks: &'static [u32]| {
        marked_run(|p| {
            crate::palette::draw_marked(
                p,
                10.0,
                20.0,
                "Mozilla",
                marks,
                250.0,
                (Face::Ui, 13.5, pal.text),
                (Face::Semibold, pal.accent),
            )
        })
    };
    let by_hand = marked_run(|p| {
        let mut x = 10.0;
        x += p.text(Face::Ui, 13.5, x, 20.0, "Mo", pal.text, 240.0);
        x += p.text(Face::Semibold, 13.5, x, 20.0, "zil", pal.accent, 240.0);
        p.text(Face::Ui, 13.5, x, 20.0, "la", pal.text, 240.0);
    });
    assert!(by_lift(&[2, 3, 4]) == by_hand);
    assert!(by_lift(&[]) != by_hand);
    // No positions is one plain run.
    let plain = marked_run(|p| {
        p.text(Face::Ui, 13.5, 10.0, 20.0, "Mozilla", pal.text, 250.0);
    });
    assert!(by_lift(&[]) == plain);
    // Positions past the label, out of order or repeated draw something and do not panic.
    let _ = by_lift(&[99, 3, 3]);
}

/// The old private `palette::draw_label`, copied: the lift draws the palette's labels as it did.
#[allow(clippy::too_many_arguments)]
fn old_draw_label(
    p: &mut Painter,
    x: f32,
    cy: f32,
    label: &str,
    positions: &[u32],
    max: f32,
    color: crate::gfx::Rgb,
    accent: crate::gfx::Rgb,
) {
    if positions.is_empty() {
        p.text(Face::Ui, 13.5, x, cy, label, color, max);
        return;
    }
    let mut x = x;
    let end = x + max;
    let mut run = String::new();
    let mut run_hi = false;
    let mut at = 0usize;
    let flush = |p: &mut Painter, run: &mut String, hi: bool, x: &mut f32| {
        if run.is_empty() {
            return;
        }
        let (face, c) = if hi {
            (Face::Semibold, accent)
        } else {
            (Face::Ui, color)
        };
        let room = end - *x;
        if room > 0.0 {
            *x += p.text(face, 13.5, *x, cy, run, c, room);
        }
        run.clear();
    };
    for (i, ch) in label.chars().enumerate() {
        let hi = positions.get(at) == Some(&(i as u32));
        if hi {
            at += 1;
        }
        if hi != run_hi {
            flush(p, &mut run, run_hi, &mut x);
            run_hi = hi;
        }
        run.push(ch);
    }
    flush(p, &mut run, run_hi, &mut x);
}

#[test]
fn the_palettes_label_drawing_is_the_old_drawing_pixel_for_pixel() {
    let pal = DARK;
    for (label, marks, max) in [
        ("Open recent file", vec![0u32, 1, 5, 6, 7], 260.0),
        ("Open recent file", vec![], 260.0),
        (
            "A very long label that will be cut off here",
            vec![2, 3, 30, 31],
            120.0,
        ),
        ("İstanbul ve çay", vec![0, 1, 2], 200.0),
    ] {
        let draw = |new: bool, scale: f32| {
            let mut bmp = Bitmap::new((300.0 * scale) as u32, (40.0 * scale) as u32);
            bmp.clear(pal.popup);
            let mut g = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut g, scale);
            if new {
                crate::palette::draw_marked(
                    &mut p,
                    10.0,
                    20.0,
                    label,
                    &marks,
                    max,
                    (Face::Ui, 13.5, pal.text),
                    (Face::Semibold, pal.accent),
                );
            } else {
                old_draw_label(&mut p, 10.0, 20.0, label, &marks, max, pal.text, pal.accent);
            }
            bmp.pixels
        };
        for scale in [1.0, 1.5] {
            assert!(
                draw(true, scale) == draw(false, scale),
                "{label} at {scale}"
            );
        }
    }
}

/// The card's frame, lifted out of the menu: what the menu drew is what `draw_card` draws, for
/// the rounded look, the flat one and a soft shadow.
#[test]
fn the_menus_card_frame_is_the_old_inline_drawing_pixel_for_pixel() {
    let mut soft = MenuLook::ROUNDED;
    soft.soft_shadow = true;
    for pal in PALETTES {
        for look in [MenuLook::ROUNDED, MenuLook::FLAT, soft] {
            let r = Rect::new(30.0, 20.0, 120.0, 80.0);
            let draw = |new: bool| {
                let mut bmp = Bitmap::new(200, 140);
                bmp.clear(pal.page);
                let mut g = Gfx::new();
                let mut p = Painter::new(&mut bmp, &mut g, 1.0);
                if new {
                    crate::menu::draw_card(&mut p, &pal, r, &look);
                } else {
                    if look.shadow {
                        if look.soft_shadow {
                            let k = look.soft_strength(&pal);
                            p.soft_shadow(r, look.radius, &crate::gfx::Shade::POPUP, k);
                        } else {
                            p.shadow_with(r, look.radius, pal.dark, look.shadow_strength);
                        }
                    }
                    p.frame(r, look.radius, pal.popup, pal.popup_line);
                }
                bmp.pixels
            };
            assert!(draw(true) == draw(false));
        }
    }
}

#[test]
fn the_keycap_width_is_the_extent_draw_keycaps_covers() {
    let pal = LIGHT;
    for keys in [
        "Enter",
        "Ctrl+K",
        "Ctrl+Shift+F",
        "↑+↓",
        "Ctrl+K, Ctrl+F",
        "Esc",
    ] {
        let mut bmp = Bitmap::new(400, 40);
        bmp.clear(pal.popup);
        let mut g = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut g, 1.0);
        let w = crate::overlay::keycaps_width(&mut p, keys);
        let row = Rect::new(0.0, 4.0, 300.0, 32.0);
        crate::overlay::draw_keycaps(&mut p, &pal, row, keys);
        let left = row.right() - 12.0 - w;
        // The first cap's frame is at `left`: the point before it is the plain fill, the point
        // on it is not.
        let px = |x: f32| {
            let o = ((20 * 400) + x as usize) * 4;
            [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
        };
        assert_eq!(px(left - 1.0), pal.popup, "{keys}: left of the first cap");
        assert_ne!(px(left + 1.0), pal.popup, "{keys}: on the first cap");
        assert_eq!(px(row.right() - 12.0 + 1.0), pal.popup, "{keys}: right");
        assert_ne!(px(row.right() - 12.0 - 2.0), pal.popup);
    }
    let mut bmp = Bitmap::new(10, 10);
    let mut g = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut g, 1.0);
    assert_eq!(crate::overlay::keycaps_width(&mut p, ""), 0.0);
}

#[test]
fn a_picture_lead_is_drawn_by_the_callers_closure_and_falls_back_to_its_tile() {
    let mut s = Search::default();
    s.set_results(vec![
        Found::new(0, 0, "A").lead(Lead::Picture {
            key: 42,
            initial: "A".into(),
            fill: [200, 10, 10],
        }),
        Found::new(1, 0, "B").lead(Lead::Picture {
            key: 43,
            initial: "B".into(),
            fill: [10, 200, 10],
        }),
        Found::new(2, 0, "C").lead(Lead::Tile {
            text: "C".into(),
            fill: [10, 10, 200],
        }),
        Found::new(3, 0, "D").lead(Lead::Glyph(crate::glyph::RECENT)),
    ]);
    s.open(FIELD, WIN);
    let mut asked = Vec::new();
    let mut bmp = bitmap(1.0);
    bmp.clear(LIGHT.page);
    GFX.with(|g| {
        let mut g = g.borrow_mut();
        let mut p = Painter::new(&mut bmp, &mut g, 1.0);
        let mut pics = |p: &mut Painter<'_>, r: Rect, key: u64| {
            asked.push(key);
            if key == 42 {
                p.fill(r, [1, 2, 3]);
                true
            } else {
                false
            }
        };
        draw_search(&mut p, &LIGHT, &mut s, FIELD, WIN, true, false, &mut pics);
    });
    assert_eq!(asked, [42, 43], "the closure is asked for pictures only");
    let lead = |i: usize| {
        let r = s.row_rect(i).unwrap();
        (r.x + 10.0 + LEAD / 2.0, r.cy())
    };
    let (x, y) = lead(0);
    assert_eq!(at(&bmp, x, y, 1.0), [1, 2, 3], "the picture");
    // The tiles are their fill at a point left of the initial, inside the square.
    let (x, y) = lead(1);
    assert_eq!(at(&bmp, x - 10.0, y, 1.0), [10, 200, 10], "the tile of B");
    let (x, y) = lead(2);
    assert_eq!(at(&bmp, x - 10.0, y, 1.0), [10, 10, 200], "the tile of C");
}

#[test]
fn a_disabled_row_shows_its_reason_where_the_actions_go() {
    let mut a = Search::default();
    a.set_results(vec![found(0, 0), found(1, 0)]);
    a.open(FIELD, WIN);
    let mut b = Search::default();
    b.set_results(vec![found(0, 0), found(1, 0).disabled("Protected")]);
    b.open(FIELD, WIN);
    let sa = shot(&mut a, &LIGHT, 1.0, true);
    let sb = shot(&mut b, &LIGHT, 1.0, true);
    assert_ne!(sa.pixels, sb.pixels);
    // Row 0 is unchanged: the same pixels.
    let r0 = b.row_rect(0).unwrap();
    for y in (r0.y as u32)..(r0.bottom() as u32) {
        for x in (r0.x as u32)..(r0.right() as u32) {
            let o = ((y * 900 + x) * 4) as usize;
            assert_eq!(sa.pixels[o..o + 4], sb.pixels[o..o + 4]);
        }
    }
    assert!(b.action_rect(1, 0).is_none());
}

#[test]
fn the_empty_state_draws_its_emblem_and_its_buttons_in_every_palette() {
    for pal in PALETTES {
        let mut s = Search::default();
        s.set_empty(Some(
            Empty::new("Nothing matches")
                .button(1, "Scan")
                .button(2, "Clear"),
        ));
        s.set_footer(Some(Footer::new().key("Esc", "close")));
        s.open(FIELD, WIN);
        let b = shot(&mut s, &pal, 1.0, true);
        let c = s.card();
        assert!(c.h > 100.0 && c.h < 260.0, "{}", c.h);
        assert_eq!(at(&b, c.x + 8.0, c.y + 8.0, 1.0), pal.popup);
        let e = s.button_rect(0).unwrap();
        assert!(e.y > c.y + 80.0 && e.bottom() < s.footer_rect().y);
        assert_eq!(s.drawn_rows(), 0);
        let none = shot(&mut Search::default(), &pal, 1.0, true);
        assert_ne!(none.pixels, b.pixels);
    }
}

#[test]
fn the_presence_draw_is_the_plain_draw_at_one_and_the_field_alone_at_zero_and_stays_in_bounds() {
    let pal = LIGHT;
    let go = |t: Option<f32>| {
        let mut s = search(6);
        let mut bmp = bitmap(1.0);
        bmp.clear(pal.page);
        GFX.with(|g| {
            let mut g = g.borrow_mut();
            let mut p = Painter::new(&mut bmp, &mut g, 1.0);
            let mut none = no_pictures();
            match t {
                Some(t) => draw_search_presence(
                    &mut p, &pal, &mut s, FIELD, WIN, true, false, &mut none, t,
                ),
                None => draw_search(&mut p, &pal, &mut s, FIELD, WIN, true, false, &mut none),
            }
        });
        (bmp.pixels, s.presence_bounds())
    };
    let (plain, _) = go(None);
    let (gone, _) = go(Some(0.0));
    assert!(go(Some(1.0)).0 == plain);
    assert!(gone != plain);
    for t in [0.1, 0.5] {
        let (px, bounds) = go(Some(t));
        for y in 0..600u32 {
            for x in 0..900u32 {
                let o = ((y * 900 + x) * 4) as usize;
                if px[o..o + 4] != gone[o..o + 4] {
                    assert!(bounds.contains(x as f32, y as f32), "{x},{y} at {t}");
                }
            }
        }
    }
    assert_eq!(Search::default().presence_bounds(), Rect::default());
}

#[test]
fn drawing_nonsense_does_not_panic() {
    let mut s = Search::default();
    s.set_groups(vec![(0, "G".into())]);
    s.set_results(vec![
        Found::new(0, 0, "").marks(vec![5, 1, 1, u32::MAX]),
        Found::new(1, 0, "x".repeat(5000))
            .detail("y".repeat(5000))
            .mono_title(),
        Found::new(2, 0, "\u{1f600}\u{202e}")
            .action(Action::new(0, ""))
            .disabled(""),
    ]);
    s.set_footer(Some(
        Footer::new()
            .key("", "")
            .key("+", "+")
            .note("n".repeat(900)),
    ));
    s.open(FIELD, WIN);
    for pal in PALETTES {
        for scale in [1.0, 1.5] {
            let _ = shot(&mut s, &pal, scale, false);
        }
    }
    let mut tiny = Bitmap::new(8, 8);
    GFX.with(|g| {
        let mut g = g.borrow_mut();
        let mut p = Painter::new(&mut tiny, &mut g, 1.0);
        let nan = Rect::new(f32::NAN, 1.0, 5.0, 5.0);
        let mut none = no_pictures();
        draw_search(&mut p, &LIGHT, &mut s, nan, nan, true, true, &mut none);
        let zero = Rect::default();
        draw_search_list(&mut p, &LIGHT, &mut s, zero, zero, &mut none);
    });
}

// ---- a seeded random sequence against a plain model --------------------------------------------

struct Model {
    open: bool,
    ids: Vec<u32>,
    acts: Vec<usize>,
    dis: Vec<bool>,
    cur: Option<usize>,
    action: usize,
}

impl Model {
    fn count(&self) -> usize {
        match self.cur {
            Some(c) if !self.dis[c] => self.acts[c],
            _ => 0,
        }
    }

    /// What the model says the search's `current()` is.
    fn current(&self) -> Option<(u32, usize)> {
        let c = self.cur?;
        Some((self.ids[c], self.action.min(self.acts[c].saturating_sub(1))))
    }

    fn key(&mut self, k: &KeyName, shift: bool) -> Outcome {
        let n = self.ids.len();
        if !self.open {
            return match k {
                KeyName::Down | KeyName::Up => {
                    self.open = true;
                    self.cur = (n > 0).then_some(0);
                    self.action = 0;
                    Outcome::Opened
                }
                KeyName::Escape => Outcome::Leave,
                _ => Outcome::Unused,
            };
        }
        match k {
            KeyName::Down | KeyName::Up => {
                self.action = 0;
                if n > 0 {
                    let c = self.cur.unwrap_or(0);
                    self.cur = Some(if *k == KeyName::Down {
                        (c + 1) % n
                    } else {
                        (c + n - 1) % n
                    });
                }
                Outcome::Redraw
            }
            KeyName::Enter => match self.cur {
                None => Outcome::Unused,
                Some(c) if self.dis[c] || self.acts[c] == 0 => Outcome::Taken,
                Some(c) => Outcome::Run {
                    found: self.ids[c],
                    action: 1000 * self.ids[c] + self.action as u32,
                },
            },
            KeyName::Tab if !shift => {
                if self.action + 1 < self.count() {
                    self.action += 1;
                    Outcome::Redraw
                } else {
                    self.action = 0;
                    Outcome::Unused
                }
            }
            KeyName::Tab | KeyName::Left => {
                if self.action > 0 {
                    self.action -= 1;
                    Outcome::Redraw
                } else {
                    Outcome::Unused
                }
            }
            KeyName::Right => {
                if self.action > 0 {
                    if self.action + 1 < self.count() {
                        self.action += 1;
                        Outcome::Redraw
                    } else {
                        Outcome::Taken
                    }
                } else if self.count() >= 2 {
                    self.action = 1;
                    Outcome::Redraw
                } else {
                    Outcome::Unused
                }
            }
            KeyName::Escape => {
                if self.action > 0 {
                    self.action = 0;
                    Outcome::Redraw
                } else {
                    self.open = false;
                    if n == 0 {
                        Outcome::Leave
                    } else {
                        Outcome::Closed
                    }
                }
            }
            _ => Outcome::Unused,
        }
    }

    fn press_outside(&mut self) -> Outcome {
        if !self.open {
            return Outcome::Unused;
        }
        self.open = false;
        self.action = 0;
        if self.ids.is_empty() {
            Outcome::Unused
        } else {
            Outcome::Outside
        }
    }
}

fn random_results(seed: &mut u64) -> (Vec<Found>, Model) {
    let n = (lcg(seed) % 9) as u32;
    let mut model = Model {
        open: true,
        ids: Vec::new(),
        acts: Vec::new(),
        dis: Vec::new(),
        cur: (n > 0).then_some(0),
        action: 0,
    };
    let mut out = Vec::new();
    let mut group = 0u8;
    for i in 0..n {
        if lcg(seed).is_multiple_of(3) {
            group += 1;
        }
        let acts = (lcg(seed) % 4) as usize;
        let dis = lcg(seed).is_multiple_of(5);
        let mut f = Found::new(i, group, format!("R{i}"));
        for a in 0..acts {
            f = f.action(Action::new(1000 * i + a as u32, "x"));
        }
        if dis {
            f = f.disabled("no");
        }
        model.ids.push(i);
        model.acts.push(acts);
        model.dis.push(dis);
        out.push(f);
    }
    (out, model)
}

#[test]
fn a_random_sequence_of_keys_and_new_results_follows_a_plain_model() {
    let keys = [
        KeyName::Down,
        KeyName::Up,
        KeyName::Enter,
        KeyName::Tab,
        KeyName::Right,
        KeyName::Left,
        KeyName::Escape,
        KeyName::Home,
    ];
    let mut invisible_escape = 0;
    let mut invisible_outside = 0;
    for seed0 in 1..=12u64 {
        let mut seed = seed0;
        let mut s = Search::default();
        s.set_groups(groups());
        let (r, mut m) = random_results(&mut seed);
        s.set_results(r);
        s.open(FIELD, WIN);
        for step in 0..400 {
            match lcg(&mut seed) % 13 {
                0 => {
                    let (r, mut fresh) = random_results(&mut seed);
                    s.set_results(r);
                    fresh.open = m.open;
                    m = fresh;
                }
                1 => {
                    s.open(FIELD, WIN);
                    m.open = true;
                    m.cur = (!m.ids.is_empty()).then_some(0);
                    m.action = 0;
                }
                2 => {
                    if m.open && m.ids.is_empty() {
                        invisible_outside += 1;
                    }
                    let expect = m.press_outside();
                    let got = s.press(FIELD, 5.0, 590.0);
                    assert_eq!(got, expect, "seed {seed0} step {step}: outside press");
                }
                _ => {
                    let k = &keys[(lcg(&mut seed) % keys.len() as u64) as usize];
                    let shift = *k == KeyName::Tab && lcg(&mut seed).is_multiple_of(2);
                    if m.open && m.ids.is_empty() && *k == KeyName::Escape {
                        invisible_escape += 1;
                    }
                    let expect = m.key(k, shift);
                    let got = s.key(k, if shift { SHIFT } else { NONE });
                    assert_eq!(got, expect, "seed {seed0} step {step}: {k:?}");
                }
            }
            assert_eq!(s.is_open(), m.open, "seed {seed0} step {step}");
            assert_eq!(s.current(), m.current(), "seed {seed0} step {step}");
        }
    }
    assert!(invisible_escape > 0 && invisible_outside > 0);
}

/// The wrap and the headings, against a plain loop over random group sizes: from every row, Down
/// and Up land on the row a loop over the row numbers does, and a heading is never current.
#[test]
fn wrap_and_headings_agree_with_a_plain_loop_over_random_group_sizes() {
    let mut seed = 99u64;
    for _ in 0..30 {
        let groups_n = 1 + (lcg(&mut seed) % 6) as usize;
        let mut rows = Vec::new();
        for g in 0..groups_n {
            for _ in 0..(1 + lcg(&mut seed) % 5) {
                let i = rows.len() as u32;
                rows.push(found(i, g as u8));
            }
        }
        let n = rows.len();
        let mut s = Search::default();
        s.set_groups(groups());
        s.set_results(rows);
        s.open(FIELD, WIN);
        lay(&mut s);
        for start in 0..n {
            for (k, delta) in [(KeyName::Down, 1usize), (KeyName::Up, n - 1)] {
                s.set_results(s.results().to_vec());
                for _ in 0..start {
                    key(&mut s, KeyName::Down);
                }
                assert_eq!(s.current_index(), Some(start));
                key(&mut s, k);
                assert_eq!(s.current_index(), Some((start + delta) % n));
                assert!(s.row_rect(s.current_index().unwrap()).is_some());
            }
        }
    }
}

// ---- the sheet ---------------------------------------------------------------------------------

/// Where the sheets go: `TK23_SPECIMEN_DIR`, else `target/specimen/`.
fn sheet_dir() -> std::path::PathBuf {
    let dir = std::env::var_os("TK23_SPECIMEN_DIR").map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen"),
        std::path::PathBuf::from,
    );
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn tile(name: &str, fill: [u8; 3]) -> Lead {
    Lead::Tile {
        text: name.chars().take(2).collect(),
        fill,
    }
}

pub(super) type SheetState = (&'static str, Search, Option<(f32, f32)>);

fn sheet_search(text: &str) -> Search {
    let mut s = Search::new(
        crate::controls::field::FramedField::new()
            .with_icon(crate::glyph::SEARCH)
            .with_placeholder("Search programs, history, settings…"),
    );
    s.field_mut().field_mut().set_text(text);
    s
}

fn path_marks(title: &str) -> Vec<u32> {
    rank("firefox", [title], 1)
        .pop()
        .map(|r| r.marks)
        .unwrap_or_default()
}

/// Purge's title-row search as the mockup draws it: the idle list, the typed list with five
/// groups, a mono title, a disabled row, the current row with all its actions and a hovered one,
/// and the empty state, in four palettes at 100 % and 150 %.
pub(super) fn sheet_states() -> Vec<SheetState> {
    let g = |n: &str| n.to_string();
    let footer = Footer::new()
        .key("↑+↓", "move")
        .key("Enter", "run")
        .key("Tab", "other actions")
        .key("Esc", "close")
        .note("Every action still asks you to confirm")
        .note_glyph(crate::glyph::SHIELD);
    let groups = vec![
        (0, g("Recent searches")),
        (1, g("Suggested")),
        (2, g("Programs")),
        (3, g("Leftovers · open review")),
        (4, g("History")),
        (5, g("Pages and settings")),
        (6, g("Commands")),
    ];
    let mut idle = sheet_search("");
    idle.set_groups(groups.clone());
    let mut rows = Vec::new();
    for (i, t) in ["firefox", "docker", "quarantine"].iter().enumerate() {
        rows.push(
            Found::new(i as u32, 0, *t)
                .lead(Lead::Glyph(crate::glyph::RECENT))
                .action(Action::new(1, "Search")),
        );
    }
    for (i, (t, d)) in [
        (
            "Scan a folder…",
            "Look for leftovers of a folder, program or shortcut",
        ),
        ("Empty quarantine…", "History"),
        ("Check for interrupted cleanups", "History"),
    ]
    .iter()
    .enumerate()
    {
        rows.push(
            Found::new(10 + i as u32, 1, *t)
                .detail(*d)
                .lead(Lead::Glyph(crate::glyph::SEARCH))
                .action(Action::new(2, "Run")),
        );
    }
    idle.set_results(rows);

    let mut typing = sheet_search("firefox");
    typing.set_groups(groups);
    let ranked = |t: &str| {
        rank("firefox", [t], 1)
            .pop()
            .map(|r| r.marks)
            .unwrap_or_default()
    };
    let prog = |id: u32, name: &str, fill: [u8; 3], detail: &str| {
        Found::new(id, 2, name)
            .marks(ranked(name))
            .detail(detail)
            .lead(tile(name, fill))
            .action(Action::new(1, "Uninstall…").glyph(crate::glyph::DELETE))
            .action(Action::new(2, "Scan leftovers").glyph(crate::glyph::SEARCH))
            .action(Action::new(3, "Open folder").glyph(crate::glyph::FOLDER))
            .action(Action::new(4, "Show in list"))
    };
    typing.set_results(vec![
        prog(
            20,
            "Mozilla Firefox",
            [0xe0, 0x6a, 0x2b],
            "Mozilla · 214 MB · leftovers: 8 items",
        ),
        prog(
            21,
            "Firefox Developer Edition",
            [0x3b, 0x6f, 0xd0],
            "Mozilla · 231 MB · leftovers: not scanned",
        ),
        Found::new(
            30,
            3,
            "C:\\Users\\Sample\\AppData\\Roaming\\Mozilla\\Firefox",
        )
        .mono_title()
        .marks(path_marks(
            r"C:\Users\Sample\AppData\Roaming\Mozilla\Firefox",
        ))
        .detail("Leftovers of Mozilla Firefox · Likely · 84 MB")
        .lead(Lead::Glyph(crate::glyph::FOLDER))
        .action(Action::new(5, "Show in review")),
        Found::new(31, 3, "HKCU\\Software\\Mozilla\\Firefox")
            .mono_title()
            .detail("Leftovers of Mozilla Firefox · Protected · 1 key")
            .lead(Lead::Glyph(crate::glyph::LOCK))
            .disabled("Protected: Purge never removes it"),
        Found::new(40, 4, "Put back the Mozilla Firefox cleanup…")
            .detail("3 Dec · 8 items moved · 2.7 MB · files until 2 Jan")
            .lead(Lead::Glyph(crate::glyph::UNDO))
            .action(Action::new(6, "Put back…"))
            .action(Action::new(7, "Open in History")),
        Found::new(50, 5, "Use window backdrop")
            .detail("Settings · Appearance")
            .lead(Lead::Glyph(crate::glyph::GEAR))
            .action(Action::new(8, "Open")),
        Found::new(60, 6, "Scan a folder named “firefox”…")
            .detail("Look for leftovers of a folder, program or shortcut")
            .lead(Lead::Glyph(crate::glyph::DOWNLOAD))
            .action(Action::new(9, "Run")),
    ]);

    let mut none = sheet_search("photoshp");
    none.set_empty(Some(
        Empty::new("Nothing matches “photoshp”")
            .button(1, "Scan a folder named “photoshp”…")
            .button(2, "Clear"),
    ));
    let mut states = Vec::new();
    for (name, s, hover) in [
        ("idle", idle, None),
        ("typing", typing, Some(1)),
        ("empty", none, None),
    ] {
        let mut s = s;
        s.set_footer(Some(footer.clone()));
        s.open(FIELD, WIN);
        states.push((name, s, hover.map(|h: usize| (h as f32, 0.0))));
    }
    states
}

#[test]
#[ignore]
fn search_sheet() {
    let dir = sheet_dir();
    let area = Rect::new(0.0, 0.0, 1000.0, 640.0);
    let field = Rect::new(310.0, 6.0, 380.0, 28.0);
    for (pal, theme) in [
        (&LIGHT, "light"),
        (&DARK, "dark"),
        (&HIGH_CONTRAST_LIGHT, "hc-light"),
        (&HIGH_CONTRAST_DARK, "hc-dark"),
    ] {
        for (scale, sfx) in [(1.0f32, "100"), (1.5, "150")] {
            for (name, mut s, hover) in sheet_states() {
                s.open(field, area);
                GFX.with(|g| s.layout(&mut g.borrow_mut(), field, area, scale));
                if let Some((row, _)) = hover {
                    let r = s.row_rect(row as usize).unwrap();
                    let _ = s.route_pointer(r.x + 60.0, r.cy());
                }
                let mut bmp = Bitmap::new((area.w * scale) as u32, (area.h * scale) as u32);
                bmp.clear(pal.page);
                GFX.with(|g| {
                    let mut g = g.borrow_mut();
                    let mut p = Painter::new(&mut bmp, &mut g, scale);
                    // The title row.
                    p.fill(Rect::new(0.0, 0.0, area.w, 40.0), pal.title);
                    p.icon(crate::glyph::DELETE, 14.0, 22.0, 20.0, pal.text);
                    p.text(Face::Semibold, 12.5, 38.0, 20.0, "Purge", pal.text, 120.0);
                    let mut pics = no_pictures();
                    draw_search(&mut p, pal, &mut s, field, area, true, true, &mut pics);
                });
                let path = dir.join(format!("search-{name}-{theme}@{sfx}.png"));
                bmp.write_png(&path).unwrap();
            }
        }
    }
}

#[test]
fn a_hovered_noncurrent_action_keeps_its_press_time_hit_box() {
    let mut s = search(4);
    let row = s.row_rect(3).unwrap();
    let _ = s.route_pointer(row.cx(), row.cy());
    let b = s.action_rect(3, 0).unwrap();
    let x = b.right() - 1.0;
    assert_eq!(s.press(FIELD, x, b.cy()), Outcome::Redraw);
    assert_eq!(
        s.release(x, b.cy()),
        Outcome::Run {
            found: 3,
            action: 103
        }
    );
}

#[test]
fn an_invisible_list_does_not_take_an_outside_press() {
    let mut s = search(0);
    assert_eq!(s.press(FIELD, 5.0, 500.0), Outcome::Unused);
    assert!(!s.is_open());
}

#[test]
fn escape_leaves_an_invisible_list_when_the_text_is_empty() {
    let mut s = search(0);
    assert_eq!(key(&mut s, KeyName::Escape), Outcome::Leave);
    assert!(!s.is_open());
}

#[test]
fn replacing_empty_button_labels_remeasures_their_widths() {
    let mut s = search(0);
    s.set_empty(Some(Empty::new("Empty").button(1, "A")));
    lay(&mut s);
    let before = s.button_rect(0).unwrap().w;
    s.set_empty(Some(Empty::new("Empty").button(1, "A much longer button")));
    lay(&mut s);
    assert!(s.button_rect(0).unwrap().w > before);
}

#[test]
fn high_contrast_flag_draws_a_legible_current_and_hover_frame() {
    let mut s = search(2);
    assert!(!s.high_contrast());
    s = s.with_high_contrast(true);
    assert!(s.high_contrast());
    let pal = crate::tokens::Tokens::from_system_colors(&crate::tokens::SystemColors {
        window: [0, 0, 0],
        window_text: [255, 255, 255],
        highlight: [255, 255, 0],
        highlight_text: [0, 0, 0],
        hot_light: [255, 255, 0],
        gray_text: [255, 255, 255],
        button_face: [0, 0, 0],
        button_text: [255, 255, 255],
    })
    .palette;
    let row = s.row_rect(1).unwrap();
    let _ = s.route_pointer(row.cx(), row.cy());
    let b = shot(&mut s, &pal, 1.0, true);
    let current = s.row_rect(0).unwrap();
    assert_eq!(at(&b, current.cx(), current.y, 1.0), pal.text);
    assert_eq!(at(&b, row.cx(), row.y, 1.0), pal.text);
    assert!(crate::cover::contrast(pal.text, pal.popup) >= 7.0);
    s.set_high_contrast(false);
    assert!(!s.high_contrast());
}

#[test]
fn a_visible_list_before_first_layout_keeps_its_escape_and_outside_press_behavior() {
    for with_empty in [false, true] {
        let mut s = Search::default();
        if with_empty {
            s.set_empty(Some(Empty::new("No results")));
        } else {
            s.set_results(results(1));
        }
        s.open(FIELD, WIN);
        assert_eq!(key(&mut s, KeyName::Escape), Outcome::Closed);
        s.open(FIELD, WIN);
        assert_eq!(s.press(FIELD, 5.0, 500.0), Outcome::Outside);
        assert!(!s.is_open());
    }
}

#[test]
fn an_action_release_after_scrolling_the_row_does_not_run() {
    let mut s = search(30);
    let b = s.action_rect(0, 0).unwrap();
    let (x, y) = (b.cx(), b.cy());
    assert_eq!(s.press(FIELD, x, y), Outcome::Redraw);
    let c = s.card();
    assert!(s.route_wheel(c.cx(), c.cy(), 45.0).changed);
    assert_ne!(
        s.release(x, y),
        Outcome::Run {
            found: 0,
            action: 100
        }
    );
}

#[test]
fn an_action_runs_when_released_at_its_new_position_after_the_row_becomes_current() {
    let mut s = search(4);
    let row = s.row_rect(3).unwrap();
    let _ = s.route_pointer(row.cx(), row.cy());
    let before = s.action_rect(3, 0).unwrap();
    assert_eq!(s.press(FIELD, before.cx(), before.cy()), Outcome::Redraw);
    let after = s.action_rect(3, 0).unwrap();
    let x = after.x + 1.0;
    assert!(after.contains(x, after.cy()));
    assert!(!before.contains(x, after.cy()));
    assert_eq!(
        s.release(x, after.cy()),
        Outcome::Run {
            found: 3,
            action: 103
        }
    );
}
