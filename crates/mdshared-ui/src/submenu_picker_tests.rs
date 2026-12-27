//! Headless model and pixel tests for a picker in its normal cascade entry points.

use super::*;
use crate::anim::{Clock, ManualClock};
use crate::gfx::Gfx;
use crate::menu::Look;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const AREA: Rect = Rect::new(0.0, 0.0, 720.0, 420.0);
const ANCHOR: Rect = Rect::new(50.0, 30.0, 0.0, 0.0);

fn node(picker: FolderPicker<usize>) -> MarkedNode<usize> {
    MarkedNode::folder_picker(Item::new(99999, "Move to folder"), picker)
}

fn cascade(rows: &[(usize, &str, usize)]) -> Cascade<usize> {
    Cascade::new_marked(
        vec![node(FolderPicker::new(
            rows.iter()
                .map(|&(id, name, depth)| FolderRow::new(id, name, depth)),
            None,
            "Find a folder",
        ))],
        ANCHOR,
    )
}

fn open(c: &mut Cascade<usize>) {
    assert_eq!(c.key(&KeyName::Down), Outcome::Changed);
    assert_eq!(c.key(&KeyName::Right), Outcome::Changed);
    assert_eq!(c.folder_picker_level(), Some(1));
    assert_eq!(c.path(), &[0]);
    assert_eq!(c.focus(), 1);
}

fn query(c: &mut Cascade<usize>, text: &str) {
    c.menu_mut(1).unwrap().set_query(text);
}

fn ids(c: &Cascade<usize>) -> Vec<usize> {
    let level = c.menu(1).unwrap().picker.as_ref().unwrap();
    level
        .shown
        .iter()
        .map(|r| level.picker.items[r.id].id)
        .collect()
}

fn shown_with_depth(c: &Cascade<usize>) -> Vec<(usize, usize)> {
    let level = c.menu(1).unwrap().picker.as_ref().unwrap();
    level
        .shown
        .iter()
        .map(|r| (level.picker.items[r.id].id, r.depth))
        .collect()
}

fn place(c: &mut Cascade<usize>, area: Rect) {
    let mut bitmap = Bitmap::new(1, 1);
    let mut gfx = Gfx::new();
    c.place_in(&mut Painter::new(&mut bitmap, &mut gfx, 1.0), area);
}

fn shot(c: &mut Cascade<usize>, pal: &Palette, area: Rect, scale: f32) -> Bitmap {
    let mut bitmap = Bitmap::new((AREA.w * scale) as u32, (AREA.h * scale) as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bitmap, &mut gfx, scale);
    p.fill(AREA, pal.page);
    c.draw_in(&mut p, pal, area);
    bitmap
}

fn pixel(b: &Bitmap, x: usize, y: usize) -> &[u8] {
    let start = (y * b.width as usize + x) * 4;
    &b.pixels[start..start + 4]
}

fn crop(b: &Bitmap, r: Rect) -> Vec<u8> {
    (r.y as usize..r.bottom() as usize)
        .flat_map(|y| {
            let start = (y * b.width as usize + r.x as usize) * 4;
            b.pixels[start..start + r.w as usize * 4].iter().copied()
        })
        .collect()
}

fn many() -> Cascade<usize> {
    Cascade::new_marked(
        vec![node(FolderPicker::new(
            (0..36).map(|i| FolderRow::new(i, format!("Folder {i:02}"), 0)),
            None,
            "Find a folder",
        ))],
        ANCHOR,
    )
    .with_look(Look {
        row: 30.0,
        ..Look::ROUNDED
    })
}

#[test]
fn the_query_is_one_trimmed_case_insensitive_substring_with_literal_ampersands() {
    let mut c = cascade(&[
        (1, "North R&D   East Accounts", 0),
        (2, "R&D / East", 0),
        (3, "North r&d   east Accounts", 0),
        (4, "North R&D   East Accounts", 0),
    ])
    .access_keys(true);
    open(&mut c);
    query(&mut c, "  R&D   East ");
    assert_eq!(ids(&c), [1, 3, 4]);
    assert_eq!(
        c.menu(1).unwrap().items[0].label,
        "North R&D   East Accounts"
    );
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(1));
    c.key(&KeyName::Down);
    c.key(&KeyName::Down);
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(4));
}

#[test]
fn unicode_lowercase_expands_and_diacritic_folding_is_explicit_and_symmetric() {
    for fold in [false, true] {
        let p = FolderPicker::new(
            [
                FolderRow::new(1, "İSTANBUL", 0),
                FolderRow::new(2, "Café", 0),
                FolderRow::new(3, "Cafe\u{301}", 0),
                FolderRow::new(4, "Cafe", 0),
            ],
            None,
            "Search",
        );
        let p = if fold { p.fold_diacritics(true) } else { p };
        let mut c = Cascade::new_marked(vec![node(p)], ANCHOR);
        open(&mut c);
        query(&mut c, "i\u{307}st");
        assert_eq!(ids(&c), [1]);
        query(&mut c, "cafe");
        assert_eq!(ids(&c), if fold { vec![2, 3, 4] } else { vec![3, 4] });
        query(&mut c, "CAFÉ");
        assert_eq!(ids(&c), if fold { vec![2, 3, 4] } else { vec![2] });
        query(&mut c, "cafe\u{301}");
        assert_eq!(ids(&c), if fold { vec![2, 3, 4] } else { vec![3] });
    }
    let p = FolderPicker::new([FolderRow::new(1, "À", 0)], None, "")
        .fold_diacritics(true)
        .fold_diacritics(false);
    assert_eq!(p.keys, ["à"]);
}

#[test]
fn current_folders_promote_their_children_in_preorder_even_with_skipped_depths() {
    let rows = [
        (1, 0),
        (2, 1),
        (3, 2),
        (4, 2),
        (5, 1),
        (6, usize::MAX),
        (7, 0),
    ];
    let build = |current| {
        let p = FolderPicker::new(
            rows.iter()
                .map(|&(id, depth)| FolderRow::new(id, "Name", depth)),
            Some(&current),
            "",
        );
        let mut c = Cascade::new_marked(vec![node(p)], ANCHOR);
        open(&mut c);
        shown_with_depth(&c)
    };
    assert_eq!(build(1), [(2, 0), (3, 1), (4, 1), (5, 0), (6, 1), (7, 0)]);
    assert_eq!(build(2), [(1, 0), (3, 1), (4, 1), (5, 1), (6, 2), (7, 0)]);
    assert_eq!(
        build(8),
        [(1, 0), (2, 1), (3, 2), (4, 2), (5, 1), (6, 2), (7, 0)]
    );
}

#[test]
fn folds_limit_search_and_survive_clearing_the_query() {
    let mut c = cascade(&[(1, "Parent", 0), (2, "Needle", 1), (3, "Other", 0)]);
    open(&mut c);
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(1));
    assert_eq!(c.key(&KeyName::Left), Outcome::Changed);
    query(&mut c, "Needle");
    assert_eq!(c.matches(1), 0);
    assert_eq!(c.key(&KeyName::Enter), Outcome::Nothing);
    assert_eq!(c.key(&KeyName::Escape), Outcome::Changed);
    assert_eq!(ids(&c), [1, 3]);
    c.key(&KeyName::Right);
    assert_eq!(ids(&c), [1, 2, 3]);
    c.key(&KeyName::Right);
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(2));
    c.key(&KeyName::Left);
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(1));
    assert_eq!(c.depth(), 2);
}

#[test]
fn an_edit_with_the_same_matches_resets_scroll_and_selection_and_preserves_the_header() {
    let mut c = many();
    open(&mut c);
    query(&mut c, "Folder");
    place(&mut c, AREA);
    c.key(&KeyName::End);
    place(&mut c, AREA);
    let m = c.menu(1).unwrap();
    let header = m.filter_rect();
    let scrolled = m.scroll();
    assert!(scrolled > 0.0);
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(35));
    let composition = Preedit::new("temporary".into(), Some((0, 0)));
    assert_eq!(c.picker_preedit(composition), Outcome::Changed);
    assert_eq!(c.key(&KeyName::Enter), Outcome::Nothing);
    assert_eq!(c.key(&KeyName::Escape), Outcome::Nothing);
    assert_eq!(c.matches(1), 36);
    assert_eq!(c.menu(1).unwrap().scroll(), scrolled);
    c.picker_preedit(None);
    assert_eq!(c.key(&KeyName::Left), Outcome::Changed);
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(35));
    c.key(&KeyName::Right);
    assert_eq!(c.picker_commit(" "), Outcome::Changed);
    assert_eq!(c.matches(1), 36);
    assert_eq!(c.menu(1).unwrap().scroll(), 0.0);
    place(&mut c, AREA);
    assert_eq!(c.menu(1).unwrap().filter_rect(), header);
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(0));
}

#[test]
fn six_movement_keys_clamp_in_the_shown_list_using_the_body_page_size() {
    let mut c = many();
    open(&mut c);
    query(&mut c, "1");
    place(&mut c, AREA);
    let m = c.menu(1).unwrap();
    let header = m.row_rect(0).y - m.rect().y - m.look().pad;
    let page = ((m.rect().h - header - 2.0 * m.look().pad) / 30.0).floor() as usize;
    assert!(page > 1);
    let shown: Vec<_> = (0..36).filter(|i| i.to_string().contains('1')).collect();
    let last = shown.len() - 1;
    let mut at = 0usize;
    for key in [
        KeyName::Up,
        KeyName::Down,
        KeyName::PageDown,
        KeyName::PageDown,
        KeyName::End,
        KeyName::Down,
        KeyName::PageUp,
        KeyName::Up,
        KeyName::Home,
    ] {
        at = match key {
            KeyName::Up => at.saturating_sub(1),
            KeyName::Down => (at + 1).min(last),
            KeyName::PageUp => at.saturating_sub(page),
            KeyName::PageDown => (at + page).min(last),
            KeyName::Home => 0,
            KeyName::End => last,
            _ => unreachable!(),
        };
        assert_eq!(c.key(&key), Outcome::Changed);
        assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(shown[at]));
    }
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    c.key_typed(&KeyName::Home, shift, None, false);
    c.key_typed(&KeyName::Char('2'), Mods::default(), Some("2"), false);
    assert_eq!(c.menu(1).unwrap().query(), "2");
    query(&mut c, " 2");
    c.key(&KeyName::Left);
    c.key_typed(&KeyName::End, shift, None, false);
    assert_eq!(
        c.menu_mut(1)
            .unwrap()
            .filter_field_mut()
            .unwrap()
            .field()
            .selected_text(),
        "2"
    );
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(2));
}

#[test]
fn disclosure_clicks_preserve_scroll_except_for_clamping_to_the_new_end() {
    let area = Rect::new(0.0, 0.0, 720.0, 240.0);
    for tail in [0, 10] {
        let rows: Vec<_> = (0..27 + tail)
            .map(|i| (i, "Folder", usize::from((15..27).contains(&i))))
            .collect();
        let mut c = cascade(&rows);
        open(&mut c);
        place(&mut c, area);
        let m = c.menu(1).unwrap();
        let scroll = m.row_rect(14).y - m.row_rect(0).y;
        let anchor = m.row_rect(0);
        let card = m.rect();
        let pad = m.look().pad;
        assert!(c.wheel(anchor.cx(), anchor.cy(), scroll));

        let branch = c.menu(1).unwrap().row_rect(14);
        assert_eq!(c.click(branch.x + 6.0, branch.cy()), Outcome::Changed);
        place(&mut c, area);
        let m = c.menu(1).unwrap();
        let max = crate::menu::FILTER_H + 2.0 * pad + (15 + tail) as f32 * anchor.h - card.h;
        assert_eq!(m.scroll(), scroll.min(max));

        let branch = m.row_rect(14);
        assert_eq!(c.click(branch.x + 6.0, branch.cy()), Outcome::Changed);
        place(&mut c, area);
        assert_eq!(c.menu(1).unwrap().scroll(), scroll.min(max));
        assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(0));
    }
}

#[test]
fn a_query_or_fold_cannot_narrow_the_picker_or_move_the_field_sideways() {
    let longest = "Wide folder label ".repeat(10);
    let mut c = cascade(&[(1, "Parent", 0), (2, &longest, 1), (3, "Short", 0)]);
    c.anchor.x = 400.0;
    c.reset();
    let area = Rect::new(0.0, 0.0, 850.0, 420.0);
    open(&mut c);
    place(&mut c, area);
    let placement = |c: &Cascade<usize>| {
        let m = c.menu(1).unwrap();
        (m.rect().w, m.filter_rect().x, m.opened_left())
    };
    let wide = placement(&c);
    assert!(wide.0 > 260.0 && wide.2);
    for text in ["Short", "No match", ""] {
        query(&mut c, text);
        place(&mut c, area);
        assert_eq!(placement(&c), wide);
    }
    let branch = c.menu(1).unwrap().row_rect(0);
    assert_eq!(c.click(branch.x + 6.0, branch.cy()), Outcome::Changed);
    place(&mut c, area);
    assert_eq!(placement(&c), wide);
}

#[test]
fn a_fresh_tab_leaves_focus_to_the_caller_once_even_if_the_picker_then_closes() {
    let mut c = cascade(&[(1, "Folder", 0)]);
    let mut ordinary = Cascade::new_marked(vec![Item::new(1, "Ordinary").into()], ANCHOR);
    for shift in [false, true] {
        let mods = Mods {
            shift,
            ..Mods::default()
        };
        assert_eq!(
            ordinary.key_typed(&KeyName::Tab, mods, None, true),
            Outcome::Ignored
        );
        open(&mut c);
        assert_eq!(
            c.key_typed(&KeyName::Tab, mods, None, false),
            Outcome::Ignored
        );
        assert_eq!(
            c.key_typed(&KeyName::Tab, mods, None, true),
            Outcome::Nothing
        );
        c.close_after(0);
        assert_eq!(
            c.key_typed(&KeyName::Tab, mods, None, true),
            Outcome::Nothing
        );
        c.key(&KeyName::Down);
        assert_eq!(
            c.key_typed(&KeyName::Tab, mods, None, true),
            Outcome::Ignored
        );
    }
}

#[test]
fn typing_keeps_a_picker_near_the_bottom_in_place_until_the_area_changes() {
    let mut c = many();
    c.anchor.y = AREA.bottom() - 48.0;
    c.reset();
    open(&mut c);
    place(&mut c, AREA);
    let rects = |c: &Cascade<usize>| {
        let menu = c.menu(1).unwrap();
        (menu.rect(), menu.filter_rect())
    };
    let opening = rects(&c);
    assert!(opening.0.y < c.menu(0).unwrap().row_rect(0).y);
    for (text, matches) in [("Folder 3", 6), ("4", 1), ("x", 0)] {
        assert_eq!(c.picker_commit(text), Outcome::Changed);
        place(&mut c, AREA);
        assert_eq!(c.matches(1), matches);
        assert_eq!(rects(&c), opening);
    }

    let smaller = Rect::new(0.0, 0.0, AREA.w, 300.0);
    place(&mut c, smaller);
    let resized = rects(&c);
    assert_ne!(resized.0.y, opening.0.y);
    assert!(resized.0.bottom() <= smaller.bottom());
    assert_eq!(resized.0.h, smaller.h * 0.60);
    assert_eq!(c.key(&KeyName::Escape), Outcome::Changed);
    place(&mut c, smaller);
    assert_eq!(rects(&c), resized);
}

#[test]
fn scrolling_the_parent_menu_keeps_the_open_picker_in_place() {
    let mut c = many();
    let opener = c.nodes.remove(0);
    c.nodes
        .extend((0..24).map(|id| Item::new(id, "Command").into()));
    c.nodes.insert(6, opener);
    c.reset();
    place(&mut c, AREA);
    assert!(c.highlight(0, 6));
    assert_eq!(c.key(&KeyName::Right), Outcome::Changed);
    place(&mut c, AREA);

    let parent = c.menu(0).unwrap().rect();
    let old_row = c.menu(0).unwrap().row_rect(6);
    let old_picker = c.menu(1).unwrap().rect();
    assert!(c.wheel(parent.cx(), parent.cy(), 96.0));
    place(&mut c, AREA);
    assert_ne!(c.menu(0).unwrap().row_rect(6), old_row);
    assert_eq!(c.menu(1).unwrap().rect(), old_picker);
}

#[test]
fn placeholders_stale_hits_and_stale_highlights_cannot_choose_a_destination() {
    let p = FolderPicker::new([], None, "").when_empty("Choose another account");
    let mut empty = Cascade::new_marked(vec![node(p)], ANCHOR);
    assert_eq!(empty.picker_preedit(None), Outcome::Ignored);
    assert_eq!(empty.picker_commit("x"), Outcome::Ignored);
    open(&mut empty);
    place(&mut empty, AREA);
    let m = empty.menu(1).unwrap();
    let r = m.row_rect(0);
    assert_eq!(m.items[0].label, "Choose another account");
    assert!(!m.items[0].enabled);
    assert_eq!(empty.matches(1), 0);
    assert!(!empty.highlight(1, 0));
    assert_eq!(empty.click(r.cx(), r.cy()), Outcome::Nothing);
    assert_eq!(empty.key(&KeyName::Enter), Outcome::Nothing);
    assert!(!empty.refresh(&[0]));
    assert!(!empty.set_children(&[0], [Item::new(2, "Replacement")]));
    assert!(empty.take_wanted().is_empty());

    let mut c = cascade(&[(1, "Alpha", 0), (2, "Beta", 0)]);
    open(&mut c);
    place(&mut c, AREA);
    let old = c.menu(1).unwrap().row_rect(0);
    assert!(c.highlight(1, 1));
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(2));
    query(&mut c, "Beta");
    assert_eq!(c.click(old.cx(), old.cy()), Outcome::Nothing);
    assert!(!c.highlight(1, 1));
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(2));
    query(&mut c, "Missing");
    assert_eq!(c.menu(1).unwrap().items[0].label, "No folders");
    assert_eq!(c.key(&KeyName::Enter), Outcome::Nothing);
}

#[test]
fn a_disclosure_toggles_only_in_tree_mode_and_hover_does_not_replace_keyboard_selection() {
    let mut c = cascade(&[(1, "Parent", 0), (2, "Child", 1), (3, "Other", 0)]);
    open(&mut c);
    place(&mut c, AREA);
    let clock = ManualClock::new();
    let m = c.menu(1).unwrap();
    let a = m.row_rect(0);
    let b = m.row_rect(2);
    let field = m.filter_rect();
    assert_eq!(c.click(a.x + 6.0, a.cy()), Outcome::Changed);
    assert_eq!(ids(&c), [1, 3]);
    place(&mut c, AREA);
    let a = c.menu(1).unwrap().row_rect(0);
    assert_eq!(c.click(a.cx(), a.cy()), Outcome::Chosen(1));
    c.pointer(b.cx(), b.cy(), clock.now());
    c.pointer(field.cx(), field.cy(), clock.now());
    c.pointer(field.x - 15.0, field.cy(), clock.now());
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(1));
    query(&mut c, "Parent");
    place(&mut c, AREA);
    let a = c.menu(1).unwrap().row_rect(0);
    assert_eq!(c.click(a.x + 6.0, a.cy()), Outcome::Chosen(1));
    assert_eq!(c.depth(), 2);
}

#[test]
fn the_frosted_picker_marks_the_keyboard_row_that_enter_chooses() {
    let pal = Palette {
        text: [0; 3],
        muted: [0; 3],
        faint: [0; 3],
        accent: [0; 3],
        popup: [80; 3],
        hover: [0; 3],
        page: [80; 3],
        ..LIGHT
    };
    let mut c = cascade(&[(1, "First", 0), (2, "Second", 0)]).with_look(Look {
        glass: Some(crate::menu::Glass::DEFAULT),
        ..Look::ROUNDED
    });
    open(&mut c);
    shot(&mut c, &pal, AREA, 1.0);
    assert_eq!(c.key(&KeyName::Down), Outcome::Changed);
    let menu = c.menu(1).unwrap();
    let keyboard = menu.row_rect(1);
    let pointer = menu.row_rect(0);
    let clock = ManualClock::new();
    c.pointer(pointer.cx(), pointer.cy(), clock.now());
    let menu = c.menu(1).unwrap();
    assert_eq!(menu.hover, Some(1));
    assert_eq!(menu.picker.as_ref().unwrap().pointer, Some(0));
    let marked = shot(&mut c, &pal, AREA, 1.0);
    let has_mark = |r: Rect| {
        let x = r.cx() as usize;
        let y = r.bottom().round() as usize - 3;
        pixel(&marked, x, y)[..3] == [0; 3] && pixel(&marked, x, y + 1)[..3] == [255; 3]
    };
    assert!(has_mark(keyboard), "the keyboard row has the mark");
    assert!(!has_mark(pointer), "the pointer row has no keyboard mark");
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(2));
}

#[test]
fn fresh_escape_clears_raw_spaces_then_closes_just_the_level_and_repeat_is_taken() {
    let mut c = cascade(&[(1, "Alpha", 0)]);
    open(&mut c);
    c.key(&KeyName::Space);
    assert_eq!(c.menu(1).unwrap().query(), " ");
    assert_eq!(
        c.key_typed(&KeyName::Enter, Mods::default(), None, true),
        Outcome::Nothing
    );
    assert_eq!(
        c.key_typed(&KeyName::Escape, Mods::default(), None, true),
        Outcome::Nothing
    );
    assert_eq!(c.key(&KeyName::Escape), Outcome::Changed);
    assert_eq!(c.menu(1).unwrap().query(), "");
    assert_eq!(c.key(&KeyName::Escape), Outcome::Changed);
    assert_eq!(c.focus(), 0);
    assert_eq!(c.folder_picker_level(), None);
    assert_eq!(c.menu(0).unwrap().hover, Some(0));
    assert_eq!(
        c.key_typed(&KeyName::Escape, Mods::default(), None, true),
        Outcome::Nothing
    );
    assert_eq!(c.key(&KeyName::Escape), Outcome::Close);
}

#[test]
fn a_fixed_sequence_never_chooses_a_folder_outside_the_current_visible_matches() {
    let mut c = cascade(&[
        (1, "Alpha", 0),
        (2, "Beta", 1),
        (3, "Blue", 2),
        (4, "Beige", 1),
        (5, "Atlas", 0),
    ]);
    open(&mut c);
    let mut seed: u32 = 271828;
    for _ in 0..400 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let out = match (seed >> 16) % 10 {
            0..=2 => {
                query(&mut c, ["", "b", "missing"][((seed >> 16) % 10) as usize]);
                Outcome::Changed
            }
            3 => c.key(&KeyName::Left),
            4 => c.key(&KeyName::Right),
            5 => c.key(&KeyName::Up),
            6 => c.key(&KeyName::PageDown),
            7 => c.key(&KeyName::Enter),
            8 => c.key(&KeyName::End),
            _ => {
                place(&mut c, AREA);
                let r = c.menu(1).unwrap().row_rect(((seed >> 24) % 6) as usize);
                c.click(r.cx(), r.cy())
            }
        };
        if let Outcome::Chosen(id) = out {
            assert!(ids(&c).contains(&id));
        }
        assert_eq!(c.matches(1), ids(&c).len());
    }
}

#[test]
fn a_deep_chain_can_open_filter_place_and_drop_with_bounded_layout() {
    let count = 24_000;
    let p = FolderPicker::new(
        (0..count).map(|i| FolderRow::new(i, if i + 1 == count { "Deepest" } else { "Folder" }, i)),
        None,
        "",
    );
    let mut c = Cascade::new_marked(vec![node(p)], ANCHOR);
    open(&mut c);
    assert_eq!(c.matches(1), count);
    query(&mut c, "deepest");
    place(&mut c, AREA);
    let m = c.menu(1).unwrap();
    assert_eq!(shown_with_depth(&c), [(count - 1, count - 1)]);
    assert!(m.rect().w < AREA.w);
    let r = m.row_rect(0);
    assert!(indent(r, count) + DISCLOSURE + ICON <= r.w - LABEL_ROOM);
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(count - 1));
}

#[test]
fn a_capped_card_leaves_a_fixed_focused_header_above_a_selected_clipped_body() {
    for pal in [&LIGHT, &DARK] {
        for y in [0.0, AREA.h - 1.0] {
            let mut c = many();
            c.anchor = Rect::new(35.0, y, 0.0, 0.0);
            c.reset();
            open(&mut c);
            let a = shot(&mut c, pal, AREA, 1.0);
            let m = c.menu(1).unwrap();
            let card = m.rect();
            let header = m.filter_rect();
            let row = m.row_rect(0);
            assert!(m.filter_focused());
            assert_eq!(m.hover, Some(0));
            assert_eq!(card.h, AREA.h * 0.60);
            assert!(card.y >= AREA.y && card.bottom() <= AREA.bottom());
            assert_eq!(
                pixel(&a, (row.right() - 35.0) as usize, row.cy() as usize)[..3],
                [pal.hover[2], pal.hover[1], pal.hover[0]]
            );
            assert!(c.wheel(card.cx(), row.cy(), 300.0));
            let b = shot(&mut c, pal, AREA, 1.0);
            assert_eq!(crop(&a, header), crop(&b, header));
            assert_ne!(a.pixels, b.pixels);
            let m = c.menu(1).unwrap();
            let hidden = m.row_rect(0);
            assert_eq!(c.click(hidden.cx(), hidden.cy()), Outcome::Outside);
            c.key(&KeyName::End);
            let small = Rect::new(0.0, 0.0, AREA.w, 120.0);
            shot(&mut c, pal, small, 1.0);
            let m = c.menu(1).unwrap();
            assert!(m.row_rect(35).bottom() <= m.rect().bottom() + 0.5);
        }
    }
}

#[test]
fn an_indented_match_moves_its_ink_and_the_empty_row_uses_the_faint_ink() {
    let mut root = cascade(&[(2, "Needle", 0)]);
    let mut child = cascade(&[(1, "Parent", 0), (2, "Needle", 1)]);
    open(&mut root);
    open(&mut child);
    query(&mut root, "Needle");
    query(&mut child, "Needle");
    for pal in [&LIGHT, &DARK] {
        let a = shot(&mut root, pal, AREA, 1.0);
        let b = shot(&mut child, pal, AREA, 1.0);
        let r = root.menu(1).unwrap().row_rect(0);
        assert_eq!(r, child.menu(1).unwrap().row_rect(0));
        let ink_box = Rect::new(r.x + DISCLOSURE, r.y + 5.0, 70.0, r.h - 10.0);
        let moved = Rect::new(ink_box.x + INDENT, ink_box.y, ink_box.w, ink_box.h);
        assert_eq!(crop(&a, ink_box), crop(&b, moved));
        assert_ne!(crop(&a, ink_box), crop(&b, ink_box));
        query(&mut child, "None");
        let disabled = shot(&mut child, pal, AREA, 1.0);
        let recolored = Palette {
            faint: pal.accent,
            ..*pal
        };
        let other = shot(&mut child, &recolored, AREA, 1.0);
        let row = child.menu(1).unwrap().row_rect(0);
        assert_ne!(crop(&disabled, row), crop(&other, row));
        query(&mut child, "Needle");
    }
}

#[test]
fn a_card_shorter_than_its_header_or_with_invalid_sizes_has_no_row_hits() {
    let mut c = many();
    open(&mut c);
    for height in [0.0, 40.0, f32::INFINITY, f32::NAN] {
        let area = Rect::new(0.0, 0.0, 720.0, height);
        place(&mut c, area);
        let m = c.menu(1).unwrap();
        let row = m.row_rect(0);
        assert!(c.row_at(1, row.cx(), row.cy()).is_none());
        assert!(c.row_at(1, f32::NAN, 0.0).is_none());
    }
}

#[test]
#[cfg_attr(
    target_os = "macos",
    ignore = "fixed pixel hashes are recorded on Windows; macOS rasterizes the test font differently"
)]
fn an_ordinary_sibling_with_or_without_the_ordinary_filter_keeps_its_pixels() {
    use mdshared_app::update::sha256_hex;
    use mdshared_text::text::{Experiment, Subpixel};

    // Frames from 28700687, before folder pickers. Use the repository font and grayscale
    // rasterization so the comparison is independent of installed fonts and LCD settings.
    let cases = [
        (
            false,
            &LIGHT,
            1.0,
            "2e36b67b38a94af997154b59a3f1839f184420dd505489e14820bc153aeda126",
        ),
        (
            false,
            &LIGHT,
            1.5,
            "26ba858f8f6440ebe510380f4084895e116b5fef400d656b42b5b82912c28bd3",
        ),
        (
            false,
            &DARK,
            1.0,
            "548ef13d926e46668c378b0f9eba2732e6cd69bba29845285a200d33c1fd1d6a",
        ),
        (
            false,
            &DARK,
            1.5,
            "e5b7866710aa6da395d3265478c6773c85a583052553416d8a49b1bc64c08c7c",
        ),
        (
            true,
            &LIGHT,
            1.0,
            "31f56adb320714f63eb311328cdae281701fefa2fcf8cbe3818725a1d679eb8e",
        ),
        (
            true,
            &LIGHT,
            1.5,
            "e04958bb6be05347e9ef15d5139393c8f12cd2c21fb5eba2a18e40b200d574d7",
        ),
        (
            true,
            &DARK,
            1.0,
            "6c453e9ffa9cf20ba788ad1c5098a35193b7e9ebbd9969d8bc6c1e7bebfa0f8b",
        ),
        (
            true,
            &DARK,
            1.5,
            "87ff757b67ea1ae6b6a7709f296b3068b81a5a2cb6478eec88eccb22afb73863",
        ),
    ];
    let font = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../mdshared-text/testdata/fonts/fixed-regular.ttf");
    let fonts = mdshared_text::fixed_fonts(&[font.as_path()]).expect("the base test font loads");
    for (filtered, pal, scale, expected) in cases {
        let mut sibling = MarkedNode::submenu(
            Item::new(3, "Ordinary"),
            vec![
                Item::new(31, "East &West").into(),
                Item::new(32, "East").into(),
            ],
        );
        if filtered {
            sibling = sibling.with_filter("Search");
        }
        let picker = node(FolderPicker::new(
            [FolderRow::new(1, "Folder", 0)],
            None,
            "Find",
        ));
        let mut c = Cascade::new_marked(vec![sibling, picker], ANCHOR).access_keys(true);
        c.key(&KeyName::Down);
        c.key(&KeyName::Right);
        if filtered {
            c.key_typed(&KeyName::Char('W'), Mods::default(), Some("West"), false);
        }
        let mut gfx = Gfx::with_fonts(&fonts);
        gfx.set_directwrite(false);
        gfx.set_text_experiment(Experiment {
            subpixel: Some(Subpixel::None),
            ..Experiment::default()
        });
        let mut bitmap = Bitmap::new((AREA.w * scale) as u32, (AREA.h * scale) as u32);
        let mut p = Painter::new(&mut bitmap, &mut gfx, scale);
        p.fill(AREA, pal.page);
        c.draw_in(&mut p, pal, AREA);
        assert_eq!(
            sha256_hex(&bitmap.pixels),
            expected,
            "filtered={filtered}, dark={}, scale={scale}",
            pal.dark
        );
    }
}

/// Run with cargo test -p mdshared-ui folder_picker_specimen -- --ignored.
#[test]
#[ignore = "writes light and dark folder picker specimens"]
fn folder_picker_specimen() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    for (name, pal) in [("light", &LIGHT), ("dark", &DARK)] {
        for (scale, suffix) in [(1.0, "100"), (1.5, "150")] {
            let p = FolderPicker::new(
                [
                    (0, "Projects", 0),
                    (1, "Read later", 1),
                    (2, "R&D   East", 1),
                    (3, "Café", 2),
                    (4, "Archives", 0),
                ]
                .map(|(id, label, depth)| {
                    FolderRow::new(id, label, depth).with_icon(crate::glyph::FOLDER)
                }),
                None,
                "Find a folder",
            );
            let mut c = Cascade::new_marked(vec![node(p)], ANCHOR);
            open(&mut c);
            c.key(&KeyName::Down);
            shot(&mut c, pal, AREA, scale)
                .write_png(&out.join(format!("folder-picker-{name}-{suffix}.png")))
                .unwrap();
        }
    }
}

#[test]
fn enter_chooses_no_folder_the_scrollbar_took_out_of_view() {
    let mut c = many();
    open(&mut c);
    place(&mut c, AREA);
    let drag = |c: &mut Cascade<usize>| {
        let (_, thumb) = c.menu(1).unwrap().scrollbar().expect("36 folders scroll");
        let (x, y) = (thumb.cx(), thumb.cy());
        let now = std::time::Instant::now();
        assert!(c.bar_press(x, y, now).over);
        assert!(c.bar_pointer(x, y + 120.0).scrolled);
        assert!(c.bar_release(x, y + 120.0).over);
    };
    drag(&mut c);
    assert_eq!(c.key(&KeyName::Enter), Outcome::Nothing);
    assert_eq!(c.key(&KeyName::Down), Outcome::Changed);
    place(&mut c, AREA);
    assert!(
        matches!(c.key(&KeyName::Enter), Outcome::Chosen(_)),
        "a folder lit by the keys is chosen"
    );
    // A typed query still does not choose its first match once the bar scrolled it out of view.
    let mut c = many();
    open(&mut c);
    query(&mut c, "Folder");
    place(&mut c, AREA);
    drag(&mut c);
    assert_eq!(c.key(&KeyName::Enter), Outcome::Nothing);
}

#[test]
fn end_keys_at_the_ends_bring_a_scrolled_away_folder_selection_back_into_view() {
    let drag = |c: &mut Cascade<usize>, dy: f32| {
        let (_, thumb) = c.menu(1).unwrap().scrollbar().expect("36 folders scroll");
        let (x, y) = (thumb.cx(), thumb.cy());
        let now = std::time::Instant::now();
        assert!(c.bar_press(x, y, now).over);
        assert!(c.bar_pointer(x, y + dy).scrolled);
        assert!(c.bar_release(x, y + dy).over);
    };
    for key in [KeyName::Up, KeyName::Home, KeyName::PageUp] {
        let mut c = many();
        open(&mut c);
        place(&mut c, AREA);
        drag(&mut c, 120.0);
        assert!(c.menu(1).unwrap().lit_out_of_view());
        assert_eq!(c.key(&key), Outcome::Changed, "{key:?} brings row 0 back");
        place(&mut c, AREA);
        assert!(!c.menu(1).unwrap().lit_out_of_view(), "{key:?}");
    }
    for key in [KeyName::Down, KeyName::End, KeyName::PageDown] {
        let mut c = many();
        open(&mut c);
        place(&mut c, AREA);
        assert_eq!(c.key(&KeyName::End), Outcome::Changed);
        place(&mut c, AREA);
        drag(&mut c, -120.0);
        assert!(c.menu(1).unwrap().lit_out_of_view());
        assert_eq!(
            c.key(&key),
            Outcome::Changed,
            "{key:?} brings last row back"
        );
        place(&mut c, AREA);
        assert!(!c.menu(1).unwrap().lit_out_of_view(), "{key:?}");
    }
}

#[test]
fn a_query_typed_while_the_pickers_thumb_is_held_ends_the_drag_at_the_top() {
    let mut c = many();
    open(&mut c);
    place(&mut c, AREA);
    let (_, thumb) = c.menu(1).unwrap().scrollbar().expect("36 folders scroll");
    let (x, y) = (thumb.cx(), thumb.cy());
    assert!(c.bar_press(x, y, std::time::Instant::now()).over);
    assert!(c.bar_pointer(x, y + 120.0).scrolled);
    query(&mut c, "Folder");
    place(&mut c, AREA);
    assert_eq!(c.menu(1).unwrap().scroll(), 0.0);
    assert!(!c.bar_pointer(x, y + 130.0).scrolled, "no jump back");
    assert_eq!(c.menu(1).unwrap().scroll(), 0.0);
    assert!(c.bar_release(x, y + 130.0).over);
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(0));
}

#[test]
fn a_branch_folded_after_the_bar_was_used_does_not_make_enter_choose_the_unseen_folder() {
    let rows: Vec<_> = (0..40)
        .map(|i| (i, "Folder", usize::from((15..18).contains(&i))))
        .collect();
    let mut c = cascade(&rows);
    open(&mut c);
    place(&mut c, AREA);
    let (_, thumb) = c.menu(1).unwrap().scrollbar().expect("40 folders scroll");
    let (x, y) = (thumb.cx(), thumb.cy());
    assert!(c.bar_press(x, y, std::time::Instant::now()).over);
    // To where the branch shows and the selection, the first folder, does not.
    let mut by = 0.0;
    while c.menu(1).unwrap().row_rect(14).cy() > c.menu(1).unwrap().rect().cy() {
        by += 1.0;
        let _ = c.bar_pointer(x, y + by);
    }
    assert!(c.bar_release(x, y + by).over);
    let branch = c.menu(1).unwrap().row_rect(14);
    assert_eq!(c.click(branch.x + 6.0, branch.cy()), Outcome::Changed);
    // Before and after the rows have their new places.
    assert_eq!(c.key(&KeyName::Enter), Outcome::Nothing);
    place(&mut c, AREA);
    assert_eq!(c.key(&KeyName::Enter), Outcome::Nothing);
}
