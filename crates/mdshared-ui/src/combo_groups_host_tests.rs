//! Hosted acceptance tests. Keeping these under `combo::input::host` makes them part of
//! the host-only and combined-feature CI runs.

use super::*;
use crate::combo::groups_tests::atlas;
use crate::textfield::Preedit;

fn grouped() -> ComboBox {
    ComboBox::default().with_groups(atlas())
}

#[test]
fn arrows_and_endpoints_visit_only_options_in_display_order() {
    let mut c = grouped();
    c.field_mut().set_text("atlas");
    c.edited(FIELD);
    // Exercise the hosted gate and the standalone key separately with the same expected order.
    let mut hosted = Rig::with(grouped());
    assert_eq!(hosted.typ("atlas"), InputOutcome::Edited);
    hosted.place();
    for (key, index, moved) in [
        (KeyName::Down, 1, true),
        (KeyName::Down, 0, true),
        (KeyName::Down, 2, true),
        (KeyName::Down, 2, false),
        (KeyName::Up, 0, true),
        (KeyName::Up, 1, true),
        (KeyName::Up, 1, false),
        (KeyName::End, 2, true),
        (KeyName::Home, 1, true),
    ] {
        assert_eq!(
            c.key(FIELD, &key, Mods::default(), None, false),
            if moved {
                Outcome::Redraw
            } else {
                Outcome::None
            }
        );
        assert_eq!(
            hosted.key(key),
            if moved {
                InputOutcome::Redraw
            } else {
                InputOutcome::Taken
            }
        );
        for c in [&c, &hosted.combo] {
            assert_eq!(c.highlighted(), Some(index));
            assert_eq!(c.field().caret(), (5, 5));
            assert_eq!(c.text(), "atlas");
        }
    }
    c.edited(FIELD);
    hosted.combo.edited(FIELD);
    assert_eq!(
        c.key(FIELD, &KeyName::Up, Mods::default(), None, false),
        Outcome::Redraw
    );
    assert_eq!(hosted.key(KeyName::Up), InputOutcome::Redraw);
    assert_eq!(c.highlighted(), Some(2));
    assert_eq!(hosted.combo.highlighted(), Some(2));
    assert_eq!(hosted.key(KeyName::Enter), InputOutcome::Chosen(2));
    assert_eq!(hosted.combo.text(), "more-power");

    let mut unnamed = Rig::with(ComboBox::default().with_groups([
        ("Local", vec![("Ollama", "")]),
        ("", vec![("Atlas", ""), ("Atlas Pro", "")]),
    ]));
    unnamed.typ("atlas");
    assert_eq!(unnamed.key(KeyName::End), InputOutcome::Redraw);
    assert_eq!(unnamed.combo.highlighted(), Some(2));
    assert_eq!(unnamed.combo.field().caret(), (5, 5));
}

fn wheel(dy: f32) -> Event {
    Event::Wheel {
        dx: 0.0,
        dy: -dy,
        precise: true,
    }
}

#[test]
fn a_heading_owns_the_pointer_but_never_chooses_an_option() {
    let providers = (0..18)
        .map(|i| (format!("Atlas {i}"), format!("id-{i}")))
        .collect::<Vec<_>>();
    let mut rig = Rig::with(ComboBox::default().with_groups([
        ("Local", providers[..14].to_vec()),
        ("Hosted", providers[14..].to_vec()),
    ]));
    rig.key(KeyName::F(4));
    rig.place();
    let card = rig.combo.menu().unwrap().rect();
    let heading = (card.cx(), card.y + 10.0);
    let row = rig.row_at(0);
    let pointer = |rig: &mut Rig, (x, y)| rig.send(Event::PointerMove { x, y });
    assert_eq!(pointer(&mut rig, row), InputOutcome::Redraw);
    let over = rig
        .combo
        .menu_mut()
        .unwrap()
        .route_pointer(heading.0, heading.1);
    assert!(over.over && over.changed);
    assert_eq!(rig.combo.highlighted(), None);
    assert_eq!(pointer(&mut rig, heading), InputOutcome::Taken);
    for (from, to) in [
        (heading, heading),
        (heading, row),
        (row, heading),
        (row, (0.0, 0.0)),
    ] {
        assert_eq!(rig.left(from), InputOutcome::Redraw);
        let release = rig.release(to);
        assert!(matches!(
            release,
            InputOutcome::Taken | InputOutcome::Redraw
        ));
        assert!(rig.combo.is_open() && rig.focused);
        assert!(rig.combo.text().is_empty());
    }
    assert_eq!(rig.left(row), InputOutcome::Redraw);
    rig.send(Event::PressLost {
        button: Button::Left,
    });
    assert_eq!(rig.release(row), InputOutcome::Unused);
    assert!(rig.combo.is_open());
    assert_eq!(pointer(&mut rig, heading), InputOutcome::Redraw);
    assert_eq!(rig.send(wheel(64.0)), InputOutcome::Redraw);
    let row = rig.row_at(2);
    assert_eq!(rig.left(heading), InputOutcome::Redraw);
    assert_eq!(
        rig.combo.highlighted(),
        None,
        "the pinned heading has no row"
    );
    assert!(
        rig.release(row).taken(),
        "the heading owns the release after moving"
    );
    assert!(rig.combo.is_open());
    assert_eq!(rig.left(row), InputOutcome::Redraw);
    assert_eq!(
        rig.release(row),
        InputOutcome::Chosen(2),
        "wheel geometry is live before drawing"
    );
    rig.key(KeyName::F(4));
    rig.place();
    assert_eq!(rig.press(heading, Button::Right), InputOutcome::Redraw);
    assert!(!rig.combo.is_open() && !rig.input.menu_open());
}

#[test]
fn grouped_host_input_keeps_editing_focus_and_damage_contracts() {
    let models = (0..18)
        .map(|i| (format!("Atlas {i}"), format!("id-{i}")))
        .collect::<Vec<_>>();
    let mut rig = Rig::with(
        ComboBox::default()
            .with_groups([("Hosted", models)])
            .with_undo(),
    );
    let before = rig.combo.before(&rig.input);
    let (commit, _) = rig.route_at(FIELD, true, Event::Text("atlas".into()));
    assert_eq!(commit, InputOutcome::Edited);
    assert_eq!(
        rig.combo.damage(&rig.input, FIELD, before, true),
        Damage::All
    );
    assert_eq!(rig.combo.text(), "atlas");
    rig.place();
    assert_eq!(rig.key(KeyName::End), InputOutcome::Redraw);
    assert_eq!(rig.combo.highlighted(), Some(17));
    assert_eq!(rig.combo.field().caret(), (5, 5));
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    assert_eq!(
        rig.key_with(KeyName::Home, shift, false),
        InputOutcome::Redraw
    );
    assert_eq!(rig.combo.field().selection_for_export(), Some("atlas"));
    let caret = rig.combo.field().caret();
    assert_eq!(rig.key(KeyName::Home), InputOutcome::Redraw);
    assert_eq!(rig.combo.highlighted(), Some(0));
    assert_eq!(rig.combo.field().caret(), caret);
    assert_eq!(
        rig.key_with(KeyName::PageDown, shift, false),
        InputOutcome::Taken
    );
    assert_eq!(rig.combo.highlighted(), Some(0));
    rig.place();
    let before = rig.combo.before(&rig.input);
    let o = rig.send(wheel(65.0));
    assert_eq!(o, InputOutcome::Redraw);
    let popup = rig.combo.menu().unwrap().drawn_bounds();
    assert_eq!(
        rig.combo.damage(&rig.input, FIELD, before, o.redraw()),
        Damage::Rects([rig.combo.damage_rect(FIELD), None, Some(popup), None, None])
    );
    rig.send(wheel(9999.0));
    let before = rig.combo.before(&rig.input);
    let o = rig.send(wheel(1.0));
    assert_eq!(o, InputOutcome::Taken);
    assert_eq!(
        rig.combo.damage(&rig.input, FIELD, before, o.redraw()),
        Damage::Nothing
    );

    rig.send(Event::MenuKey {
        mods: Mods::default(),
        repeat: false,
    });
    assert!(rig.input.menu_open() && !rig.combo.is_open());
    rig.key(KeyName::F(4));
    assert!(rig.input.menu_open() && !rig.combo.is_open());
    rig.key(KeyName::Escape);
    assert!(!rig.input.menu_open());
    rig.key(KeyName::F(4));
    assert_eq!(rig.key(KeyName::Escape), InputOutcome::Redraw);
    assert_eq!(
        rig.key_with(KeyName::Escape, Mods::default(), true),
        InputOutcome::Taken
    );
    rig.key(KeyName::F(4));
    assert_eq!(rig.key(KeyName::Tab), InputOutcome::Unused);
    assert!(!rig.combo.is_open());
    rig.key(KeyName::F(4));
    rig.key(KeyName::Home);
    assert_eq!(rig.key(KeyName::Enter), InputOutcome::Chosen(0));
    assert_eq!(rig.combo.text(), "id-0");
    assert!(rig.combo.field_mut().undo());
    assert_eq!(rig.combo.text(), "atlas");

    // Editing to zero matches reports Edited and preserves the managed input's committed text.
    rig.combo.set_text("");
    rig.route_at(
        FIELD,
        true,
        Event::Preedit(Some(Preedit {
            text: "absent".into(),
            cursor: None,
        })),
    );
    let (o, _) = rig.route_at(FIELD, true, Event::Text("absent".into()));
    assert_eq!(o, InputOutcome::Edited);
    assert_eq!(rig.combo.text(), "absent");
    assert!(!rig.combo.is_open());
    assert_eq!(rig.key(KeyName::F(4)), InputOutcome::Redraw);
    assert_eq!(rig.key(KeyName::Enter), InputOutcome::Entered);
    assert_eq!(rig.combo.text(), "absent");
}
