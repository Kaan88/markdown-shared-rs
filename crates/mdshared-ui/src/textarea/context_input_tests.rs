//! Regression tests for access keys, the opening point, and keyboard routing.

use super::*;

#[test]
fn shared_access_keys_cycle_enabled_rows_until_enter_and_a_unique_key_chooses() {
    for tree in [false, true] {
        let mut r = Rig::new("body");
        let choices = ContextSection::new()
            .item(Item::new(20, "&First"))
            .item(Item::new(21, "&Fault").enabled(false))
            .item(Item::new(22, "&Fourth"))
            .item(Item::new(23, "&Quick"))
            .item(Item::new(24, "&Quiet").enabled(false));
        let after = if tree { vec![writing("")] } else { vec![] };
        configure(&mut r, vec![choices], after);
        r.a.open_context_menu_at((50.0, 35.0));
        for (key, index) in [('f', 0), ('F', 2), ('f', 0), ('F', 2)] {
            assert_eq!(r.key(KeyName::Char(key), none()), Outcome::Redraw);
            assert!(r.a.menu_open());
            assert_eq!(root(&r).hover, Some(index));
        }
        assert_eq!(r.key(KeyName::Enter, none()), Outcome::AppMenu(22));
        r.a.open_context_menu_at((50.0, 35.0));
        assert_eq!(r.key(KeyName::Char('q'), none()), Outcome::AppMenu(23));
    }
}

#[test]
fn duplicate_mnemonics_do_not_open_a_parent_until_it_is_chosen_and_cycle_in_children() {
    let mut r = Rig::new("");
    configure(
        &mut r,
        vec![
            ContextSection::new()
                .submenu(
                    Item::new(20, "&Tools"),
                    vec![Item::new(21, "&Code"), Item::new(22, "&Compile")],
                )
                .item(Item::new(23, "&Text")),
        ],
        vec![],
    );
    r.a.open_context_menu_at((50.0, 35.0));
    assert_eq!(r.key(KeyName::Char('t'), none()), Outcome::Redraw);
    assert_eq!(root(&r).hover, Some(0));
    assert!(child(&r).is_none());
    assert_eq!(r.key(KeyName::Space, none()), Outcome::Redraw);
    assert_eq!(child(&r).unwrap().hover, Some(0));
    assert_eq!(r.key(KeyName::Char('c'), none()), Outcome::Redraw);
    assert_eq!(child(&r).unwrap().hover, Some(1));
    assert_eq!(r.key(KeyName::Enter, none()), Outcome::AppMenu(22));
}

#[test]
fn configured_edit_rows_have_mnemonics_and_hints_but_stock_rows_keep_plain_labels() {
    let mut r = Rig::new("abc");
    let cfg = ACTIONS
        .into_iter()
        .enumerate()
        .fold(ContextMenu::new(vec![], vec![]), |menu, (i, action)| {
            menu.report_edit(action, i as u32, Some(true))
        });
    let labels = ["&Undo", "&Redo", "Cu&t", "&Copy", "&Paste", "Select &all"];
    let rows: Vec<_> = labels.into_iter().zip(EDIT_HINTS).collect();
    r.a.set_context_menu(Some(cfg));
    for (i, key) in ['u', 'r', 't', 'c', 'p', 'a'].into_iter().enumerate() {
        r.key(KeyName::F(10), shift());
        assert_eq!(
            root(&r)
                .items
                .iter()
                .map(|row| (row.label.as_str(), row.hint.as_str()))
                .collect::<Vec<_>>(),
            rows,
        );
        assert_eq!(
            r.key(KeyName::Char(key), none()),
            Outcome::AppMenu(i as u32)
        );
    }
    r.a.set_context_menu(None);
    r.key(KeyName::F(10), shift());
    let stock = r.a.menu().unwrap().menu(0).unwrap();
    assert_eq!(
        stock
            .items
            .iter()
            .map(|row| row.label.as_str())
            .collect::<Vec<_>>(),
        ["Undo", "Redo", "Cut", "Copy", "Paste", "Select all"],
    );
    assert!(stock.items.iter().all(|row| row.hint.is_empty()));
    assert_eq!(r.key(KeyName::Char('a'), none()), Outcome::Taken);
    assert!(r.a.menu_open());
}

#[test]
fn explicit_edit_labels_win_even_when_the_word_equals_the_default() {
    let mut r = Rig::with(
        TextArea::with_text("abc")
            .undo_labels("&Geri al", "Redo")
            .labels(EditLabels::new("&Kes", "Copy", "&Yapıştır", "Tümünü seç")),
    );
    let cfg = ContextMenu::new(vec![], vec![])
        .report_edit(MenuAction::Undo, 1, Some(true))
        .report_edit(MenuAction::Redo, 2, Some(true));
    r.a.set_context_menu(Some(cfg.clone()));
    r.key(KeyName::F(10), shift());
    assert_eq!(
        root(&r)
            .items
            .iter()
            .map(|row| row.label.as_str())
            .collect::<Vec<_>>(),
        [
            "&Geri al",
            "Redo",
            "&Kes",
            "Copy",
            "&Yapıştır",
            "Tümünü seç"
        ],
    );
    assert_eq!(root(&r).items[0].hint, EDIT_HINTS[0]);
    assert_eq!(r.key(KeyName::Char('u'), none()), Outcome::Taken);
    assert_eq!(r.key(KeyName::Char('r'), none()), Outcome::Taken);
    assert_eq!(r.key(KeyName::Char('g'), none()), Outcome::AppMenu(1));

    // Overriding one group leaves the other group's default mnemonics assigned.
    let mut r = Rig::with(TextArea::with_text("abc").undo_labels("&Annuler", "Rétablir"));
    r.a.set_context_menu(Some(cfg));
    r.key(KeyName::F(10), shift());
    assert_eq!(root(&r).items[2].label, "Cu&t");
}

#[test]
fn right_presses_can_configure_the_word_before_routing_or_replace_the_opening_afterwards() {
    fn for_word(text: &str, offset: usize) -> ContextMenu {
        let (range, id) = if offset < 4 { (0..4, 20) } else { (5..10, 21) };
        let section =
            ContextSection::new().item(Item::new(id, format!("Replace {}", &text[range])));
        ContextMenu::new(vec![section], vec![])
    }

    for before in [false, true] {
        let mut r = Rig::new("beta alpha");
        let mut reference = Rig::new(r.a.text());
        reference.a.set_caret(7);
        let alpha = center(reference.caret_rect());
        reference.a.set_caret(2);
        let beta = center(reference.caret_rect());

        r.a.set_context_menu(Some(for_word(r.a.text(), 7)));
        assert_eq!(right_press(&mut r, alpha), Outcome::Focus);
        show(&mut r, &LIGHT, 1.0);
        assert_eq!(root(&r).items[0].label, "Replace alpha");
        let hit = r.a.hit_test(&mut r.gfx, r.area, beta).unwrap();
        assert_eq!(hit, 2);
        assert_eq!(r.a.caret(), (7, 7));
        if before {
            r.a.set_context_menu(Some(for_word(r.a.text(), hit)));
            assert_eq!(root(&r).items[0].label, "Replace alpha");
        }
        assert_eq!(right_press(&mut r, beta), Outcome::Focus);
        assert_eq!(r.a.caret(), (2, 2));
        if !before {
            assert_eq!(root(&r).items[0].label, "Replace alpha");
            r.a.set_context_menu(Some(for_word(r.a.text(), r.a.caret().0)));
            assert_eq!(root(&r).items[0].label, "Replace alpha");
            assert_eq!(r.a.open_context_menu_at(beta), Outcome::Redraw);
        }
        show(&mut r, &LIGHT, 1.0);
        assert_eq!(root(&r).items[0].label, "Replace beta");
        let option = center(root(&r).row_rect(0));
        assert_eq!(r.press(option, none()), Outcome::Taken);
        assert_eq!(r.release(option), Outcome::AppMenu(20));
    }
}

#[test]
fn a_left_press_on_the_text_dismisses_the_popup_without_moving_the_caret() {
    let mut r = Rig::new("beta alpha");
    r.a.select_range(5..10);
    configure(&mut r, vec![spelling(1)], vec![]);
    r.a.open_context_menu_at((120.0, 85.0));
    show(&mut r, &LIGHT, 1.0);
    let point = (3.0, 3.0);
    assert_eq!(r.a.hit_test(&mut r.gfx, r.area, point), Some(0));
    assert_eq!(r.press(point, none()), Outcome::Redraw);
    assert!(!r.a.menu_open());
    assert_eq!(r.release(point), Outcome::Unused);
    assert_eq!(r.a.selection(), 5..10);
    assert_eq!(r.a.text(), "beta alpha");
}

#[test]
fn hit_test_matches_the_pending_scroll_of_a_press_without_applying_it() {
    let text = "café on every line\n".repeat(40);
    let mut r = Rig::new(&text);
    r.area.rect.h = 70.0;
    r.a.set_caret(text.len() - 5);
    r.a.reveal = true;
    let before = (r.a.caret(), r.a.scroll);
    let at = (4.0, 4.0);
    let offset = r.a.hit_test(&mut r.gfx, r.area, at).unwrap();
    assert!(offset > text.len() / 2 && text.is_char_boundary(offset));
    assert_eq!((r.a.caret(), r.a.scroll), before);
    assert!(r.a.reveal);
    assert!(!r.a.menu_open());
    assert!(!r.a.can_undo());
    for at in [
        (-1.0, 4.0),
        (4.0, 70.0),
        (f32::NAN, 4.0),
        (4.0, f32::INFINITY),
    ] {
        assert_eq!(r.a.hit_test(&mut r.gfx, r.area, at), None);
    }
    let invalid = super::super::test_util::sized(1.0, 1.0);
    assert_eq!(r.a.hit_test(&mut r.gfx, invalid, (0.0, 0.0)), None);
    assert_eq!(right_press(&mut r, at), Outcome::Focus);
    assert_eq!(r.a.caret(), (offset, offset));
}

#[test]
fn a_point_over_the_scrollbar_hits_the_text_under_the_track_like_a_right_press() {
    let mut r = Rig::new(&"first line\n".repeat(30));
    r.area.rect.h = 85.0;
    let y = r.caret_rect().cy();
    let (down, _) = r.a.bars(&mut r.gfx, r.area);
    let (track, _) = down.expect("the text needs a scrollbar");
    let at = (track.cx(), y);
    assert!(track.contains(at.0, at.1));
    let offset = "first line".len();
    assert_eq!(r.a.hit_test(&mut r.gfx, r.area, at), Some(offset));
    assert_eq!(r.a.caret(), (0, 0));
    assert_eq!(right_press(&mut r, at), Outcome::Focus);
    assert_eq!(r.a.caret(), (offset, offset));
}

#[test]
fn a_keyboard_opening_clamps_to_the_top_and_left_when_the_area_is_scrolled_offscreen() {
    for tree in [false, true] {
        let mut r = Rig::new("abc");
        r.area.rect.x = -85.0;
        r.area.rect.y = -110.0;
        configure(
            &mut r,
            vec![],
            if tree { vec![writing("")] } else { vec![] },
        );
        assert_eq!(r.key(KeyName::F(10), shift()), Outcome::Redraw);
        show(&mut r, &LIGHT, 1.0);
        let placed = root(&r).rect();
        assert_eq!((placed.x, placed.y), (WINDOW.x + 4.0, WINDOW.y + 4.0));
        assert!(placed.right() <= WINDOW.right() - 4.0);
        assert!(placed.bottom() <= WINDOW.bottom() - 4.0);
    }
}

#[test]
fn activation_uses_the_root_highlight_during_a_pending_submenu_close() {
    for key in [KeyName::Enter, KeyName::Space, KeyName::Char('r')] {
        let mut r = Rig::new("abc");
        configure(
            &mut r,
            vec![ContextSection::new().item(Item::new(20, "&Root command"))],
            vec![writing("")],
        );
        r.a.open_context_menu_at((50.0, 35.0));
        assert_eq!(r.key(KeyName::Char('w'), none()), Outcome::Redraw);
        show(&mut r, &LIGHT, 1.0);
        let child_point = center(child(&r).unwrap().row_rect(0));
        r.drag(child_point);
        assert_eq!(child(&r).unwrap().hover, Some(0));
        let root_point = center(root(&r).row_rect(0));
        r.drag(root_point);
        assert_eq!(root(&r).hover, Some(0));
        assert!(r.a.deadline().is_some());
        assert!(child(&r).is_some());
        assert_eq!(r.key(key, none()), Outcome::AppMenu(20));
        assert!(!r.a.menu_open());
        assert_eq!(r.a.deadline(), None);
    }
}

#[test]
fn an_unmatched_letter_leaves_the_submenu_opening_on_its_deadline() {
    let mut r = Rig::new("");
    configure(&mut r, vec![], vec![writing("")]);
    r.a.open_context_menu_at((50.0, 35.0));
    show(&mut r, &LIGHT, 1.0);
    let parent = center(root(&r).row_rect(6));
    let clock = ManualClock::new();
    r.a.pointer_move(&mut r.gfx, r.area, parent, clock.now());
    let deadline = r.a.deadline();
    assert_eq!(deadline, Some(clock.now() + DELAY));
    assert_eq!(r.key(KeyName::Char('q'), none()), Outcome::Taken);
    assert_eq!(r.a.deadline(), deadline);
    assert!(child(&r).is_none());
    clock.advance(DELAY);
    assert_eq!(r.a.tick(&mut r.gfx, r.area, clock.now()), Outcome::Redraw);
    assert!(child(&r).is_some());
}

#[test]
fn enter_space_and_unmatched_letters_on_padding_keep_the_submenu_close_pending() {
    for key in [KeyName::Enter, KeyName::Space, KeyName::Char('q')] {
        let mut r = Rig::new("");
        configure(&mut r, vec![], vec![writing("")]);
        r.a.open_context_menu_at((50.0, 35.0));
        assert_eq!(r.key(KeyName::Char('w'), none()), Outcome::Redraw);
        show(&mut r, &LIGHT, 1.0);
        let rect = root(&r).rect();
        let clock = ManualClock::new();
        r.a.pointer_move(
            &mut r.gfx,
            r.area,
            (rect.x + 1.0, rect.y + 1.0),
            clock.now(),
        );
        assert_eq!(root(&r).hover, None);
        let deadline = r.a.deadline();
        assert_eq!(deadline, Some(clock.now() + DELAY));
        assert_eq!(r.key(key, none()), Outcome::Taken);
        assert_eq!(r.a.deadline(), deadline);
        assert!(child(&r).is_some());
        clock.advance(DELAY);
        assert_eq!(r.a.tick(&mut r.gfx, r.area, clock.now()), Outcome::Redraw);
        assert!(r.a.menu_open() && child(&r).is_none());
    }
}

#[test]
fn home_and_end_highlight_the_first_and_last_enabled_rows_in_both_forms() {
    for tree in [false, true] {
        let mut r = Rig::new("");
        let first = ContextSection::new()
            .item(Item::new(20, "Disabled first").enabled(false))
            .item(Item::new(21, "First"));
        let last = ContextSection::new()
            .item(Item::new(22, "Last"))
            .item(Item::new(23, "Disabled last").enabled(false));
        let mut after = if tree { vec![writing("")] } else { vec![] };
        after.push(last);
        configure(&mut r, vec![first], after);
        r.a.open_context_menu_at((50.0, 35.0));
        assert_eq!(r.key(KeyName::End, none()), Outcome::Redraw);
        assert_eq!(root(&r).hover, Some(root(&r).items.len() - 2));
        assert_eq!(r.key(KeyName::Home, none()), Outcome::Redraw);
        assert_eq!(root(&r).hover, Some(1));
        assert_eq!(r.key(KeyName::Enter, none()), Outcome::AppMenu(21));
        r.a.open_context_menu_at((50.0, 35.0));
        assert_eq!(r.key(KeyName::End, none()), Outcome::Redraw);
        assert_eq!(r.key(KeyName::Enter, none()), Outcome::AppMenu(22));
    }
}

#[test]
fn plain_key_events_can_pass_repeat_without_cycling_or_choosing_menu_rows() {
    let mut r = Rig::new("abc");
    configure(
        &mut r,
        vec![
            ContextSection::new()
                .item(Item::new(20, "&First"))
                .item(Item::new(21, "&Fourth"))
                .item(Item::new(22, "&Quick")),
        ],
        vec![],
    );
    r.a.open_context_menu_at((50.0, 35.0));
    let send = |r: &mut Rig, key, repeat| {
        r.a.key_with_repeat(&mut r.gfx, r.area, &key, none(), None, repeat)
    };
    assert_eq!(send(&mut r, KeyName::Char('f'), false), Outcome::Redraw);
    for key in [
        KeyName::Enter,
        KeyName::Space,
        KeyName::Char('f'),
        KeyName::Char('q'),
    ] {
        assert_eq!(send(&mut r, key, true), Outcome::Taken);
        assert_eq!(root(&r).hover, Some(0));
    }
    assert_eq!(send(&mut r, KeyName::Down, true), Outcome::Redraw);
    assert_eq!(send(&mut r, KeyName::Enter, false), Outcome::AppMenu(21));
    r.a.set_caret(3);
    assert_eq!(send(&mut r, KeyName::Backspace, true), Outcome::Edited);
    assert_eq!(r.a.text(), "ab");
}

#[test]
fn repeats_of_the_choosing_letter_space_and_enter_do_not_edit_after_dismissal() {
    for (key, typed, inserted) in [
        (KeyName::Char('c'), "c", "c"),
        (KeyName::Space, " ", " "),
        (KeyName::Enter, "\r", "\n"),
    ] {
        let mut r = Rig::new("abc");
        r.a.set_caret(3);
        r.a.set_context_menu(Some(ContextMenu::new(vec![], vec![]).report_edit(
            MenuAction::Copy,
            20,
            Some(true),
        )));
        r.a.open_context_menu_at_with((50.0, 35.0), &mut r.clip);
        if !matches!(key, KeyName::Char(_)) {
            assert_eq!(r.key(KeyName::Down, none()), Outcome::Redraw);
        }
        let mut send = |repeat| {
            r.a.key_with_repeat(&mut r.gfx, r.area, &key, none(), Some(typed), repeat)
        };
        assert_eq!(send(false), Outcome::AppMenu(20));
        for _ in 0..3 {
            assert_eq!(send(true), Outcome::Taken, "held {key:?}");
        }
        assert_eq!(send(false), Outcome::Edited, "a fresh {key:?}");
        assert_eq!(send(true), Outcome::Edited);
        assert_eq!(r.a.text(), format!("abc{inserted}{inserted}"));
    }
}

#[test]
fn repeats_of_the_stock_menu_choosing_key_keep_the_text_selected() {
    for (key, typed, inserted) in [(KeyName::Enter, "\r", "\n"), (KeyName::Space, " ", " ")] {
        let mut r = Rig::new("abc");
        assert_eq!(r.key(KeyName::F(10), shift()), Outcome::Redraw);
        assert_eq!(r.key(KeyName::End, none()), Outcome::Redraw);
        assert_eq!(r.a.menu().unwrap().menu(0).unwrap().hover, Some(5));
        let send = |r: &mut Rig, repeat| {
            r.a.key_with_repeat(&mut r.gfx, r.area, &key, none(), Some(typed), repeat)
        };
        assert_eq!(send(&mut r, false), Outcome::Redraw);
        assert!(!r.a.menu_open());
        assert_eq!(r.a.selection(), 0..3);
        for _ in 0..3 {
            assert_eq!(send(&mut r, true), Outcome::Taken, "held {key:?}");
        }
        assert_eq!(r.a.text(), "abc");
        assert_eq!(r.a.selection(), 0..3);
        assert_eq!(send(&mut r, false), Outcome::Edited);
        assert_eq!(r.a.text(), inserted);
    }
}

#[test]
fn another_held_key_can_repeat_but_only_a_fresh_key_ends_menu_repeat_suppression() {
    let mut r = Rig::new("abc");
    r.a.set_caret(3);
    configure(
        &mut r,
        vec![ContextSection::new().item(Item::new(20, "&Command"))],
        vec![],
    );
    r.a.open_context_menu_at_with((50.0, 35.0), &mut r.clip);
    let send = |r: &mut Rig, key, typed, repeat| {
        r.a.key_with_repeat(&mut r.gfx, r.area, &key, none(), Some(typed), repeat)
    };
    assert_eq!(
        send(&mut r, KeyName::Char('c'), "c", false),
        Outcome::AppMenu(20)
    );
    assert_eq!(send(&mut r, KeyName::Left, "", true), Outcome::Redraw);
    assert_eq!(send(&mut r, KeyName::Char('c'), "c", true), Outcome::Taken);
    assert_eq!(r.a.text(), "abc");
    assert_eq!(send(&mut r, KeyName::Right, "", false), Outcome::Redraw);
    assert_eq!(send(&mut r, KeyName::Char('c'), "c", true), Outcome::Edited);
    assert_eq!(r.a.text(), "abcc");
}

#[test]
fn a_release_chooses_only_after_a_press_inside_the_same_configured_popup() {
    let mut r = Rig::new("alpha beta");
    r.a.set_context_menu(Some(ContextMenu::new(vec![], vec![]).report_edit(
        MenuAction::Cut,
        20,
        None,
    )));
    assert_eq!(r.press((1.0, 8.0), none()), Outcome::Focus);
    assert_eq!(r.drag((75.0, 8.0)), Outcome::Redraw);
    let selected = r.a.selection();
    assert!(!selected.is_empty());
    assert!(r.a.is_dragging());
    assert_eq!(r.key(KeyName::F(10), shift()), Outcome::Redraw);
    show(&mut r, &LIGHT, 1.0);
    assert!(root(&r).items[2].enabled);
    let cut = center(root(&r).row_rect(2));
    assert_eq!(
        r.release(cut),
        Outcome::Taken,
        "the press started in the text"
    );
    assert!(r.a.menu_open());
    assert_eq!(r.a.selection(), selected);

    let at = (r.area.rect.x + 16.0, r.area.rect.y + 16.0);
    assert_eq!(r.press(cut, none()), Outcome::Taken);
    r.a.open_context_menu_at_with(at, &mut r.clip);
    show(&mut r, &LIGHT, 1.0);
    assert_eq!(
        r.release(cut),
        Outcome::Taken,
        "the press belonged to the old popup"
    );
    assert!(r.a.menu_open());
    assert_eq!(r.a.selection(), selected);

    assert_eq!(r.press(cut, none()), Outcome::Taken);
    assert_eq!(r.release(cut), Outcome::AppMenu(20));
    assert!(!r.a.menu_open());
    assert_eq!(r.a.text(), "alpha beta");
}

#[test]
fn duplicate_command_ids_keep_the_first_in_menu_order_and_leave_later_edits_disabled() {
    let before = ContextSection::new()
        .submenu(
            Item::new(20, "&Tools"),
            vec![Item::new(21, "&Check"), Item::new(21, "Duplicate child")],
        )
        .item(Item::new(23, "Disabled first").enabled(false));
    let after = ContextSection::new()
        .item(Item::new(22, "Duplicate of Redo"))
        .item(Item::new(23, "Duplicate of disabled first"))
        .submenu(
            Item::new(24, "Empty after filtering"),
            vec![Item::new(21, "Duplicate")],
        )
        .item(Item::new(20, "&Quick"));
    let config = ContextMenu::new(vec![before], vec![after])
        .report_edit(MenuAction::Undo, 21, Some(true))
        .report_edit(MenuAction::Redo, 22, Some(true))
        .report_edit(MenuAction::Copy, 22, Some(true));
    let mut r = Rig::new("abc");
    r.typed("x");
    assert!(r.a.can_undo());
    r.a.set_context_menu(Some(config));
    r.key(KeyName::F(10), shift());
    let rows = &root(&r).items;
    assert_eq!(
        rows.iter()
            .map(|row| row.label.as_str())
            .collect::<Vec<_>>(),
        [
            "&Tools",
            "Disabled first",
            "&Undo",
            "&Redo",
            "Cu&t",
            "&Copy",
            "&Paste",
            "Select &all",
            "&Quick"
        ],
    );
    assert!(!rows[2].enabled && rows[3].enabled && !rows[5].enabled);
    assert_eq!(r.key(KeyName::Char('u'), none()), Outcome::Taken);
    assert_eq!(r.a.text(), "xabc", "a conflicted Undo never edits the area");
    assert_eq!(r.key(KeyName::Char('r'), none()), Outcome::AppMenu(22));
    r.key(KeyName::F(10), shift());
    assert_eq!(r.key(KeyName::Char('t'), none()), Outcome::Redraw);
    assert_eq!(child(&r).unwrap().items.len(), 1);
    assert_eq!(r.key(KeyName::Char('c'), none()), Outcome::AppMenu(21));
    r.key(KeyName::F(10), shift());
    assert_eq!(r.key(KeyName::Char('q'), none()), Outcome::AppMenu(20));
}
