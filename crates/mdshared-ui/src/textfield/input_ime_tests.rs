// Included in `input_tests::host`, sharing its field rig and reduced-event helpers.

fn send_managed(r: &mut Rig, focused: bool, event: Event) -> (FieldOutcome, bool) {
    let now = r.clock.now();
    r.input.route_managed(
        &mut r.field,
        &mut r.gfx,
        r.area,
        focused,
        Mods::default(),
        now,
        &event,
    )
}

#[test]
fn managed_ime_commits_once_and_cancels_without_replacing_the_selection() {
    let Some(mut r) = Rig::new("keep") else {
        return;
    };
    let preedit = || Event::Preedit(Preedit::new("か".into(), Some((0, 3))));
    r.field.select_all();
    assert_eq!(
        send_managed(&mut r, true, preedit()).0,
        FieldOutcome::Redraw
    );
    assert_eq!(r.field.selected_text(), "keep");
    assert_eq!(
        send_managed(&mut r, true, Event::Text("\x07".into())).0,
        FieldOutcome::Redraw
    );
    assert_eq!(r.field.selected_text(), "keep");
    assert!(r.field.preedit().is_none());

    send_managed(&mut r, true, preedit());
    assert_eq!(
        send_managed(&mut r, true, Event::ImeDisabled),
        (FieldOutcome::Unused, true)
    );
    assert!(r.field.preedit().is_none());
    assert_eq!(r.field.selected_text(), "keep");

    send_managed(&mut r, true, preedit());
    // Losing the OS window's focus does not change which field owns text input.
    assert_eq!(
        send_managed(&mut r, true, Event::Focus(false)),
        (FieldOutcome::Unused, false)
    );
    assert!(r.field.preedit().is_some());
    assert_eq!(r.field.selected_text(), "keep");
    send_managed(&mut r, true, Event::Preedit(None)); // winit clears before a commit.
    assert_eq!(
        send_managed(&mut r, true, Event::Text("家".into())).0,
        FieldOutcome::Edited
    );
    assert_eq!(
        send_managed(&mut r, true, Event::ImeDisabled).0,
        FieldOutcome::Unused
    );
    assert_eq!(r.field.text(), "家");
    assert_eq!(r.field.caret(), (3, 3));

    send_managed(&mut r, true, preedit());
    assert_eq!(
        send_managed(&mut r, false, Event::Focus(true)),
        (FieldOutcome::Unused, true)
    );
    assert!(
        r.field.preedit().is_none(),
        "text focus moved to another field"
    );

    let at = r.at(0);
    send_managed(&mut r, true, preedit());
    send_managed(&mut r, true, press(at.0, at.1, Button::Right));
    assert!(r.input.menu_open());
    assert!(r.field.preedit().is_none());
    assert_eq!(send_managed(&mut r, true, preedit()).0, FieldOutcome::Taken);
    assert_eq!(
        send_managed(&mut r, true, Event::Text("家".into())).0,
        FieldOutcome::Taken
    );
    assert_eq!(r.field.text(), "家");
}

#[test]
fn a_managed_field_accepts_an_unnamed_non_combining_dead_key_sequence_and_emoji() {
    let Some(mut r) = Rig::new("a") else {
        return;
    };
    r.field.clear();
    let unnamed = |text: Option<&str>| {
        Event::Key(KeyPress {
            name: None,
            mods: Mods::default(),
            text: text.map(str::to_owned),
            repeat: false,
        })
    };
    // Pressing the dead ^ alone produces no text. The x cannot combine with it,
    // so the keyboard then supplies both characters in the one event.
    assert_eq!(
        send_managed(&mut r, true, unnamed(None)).0,
        FieldOutcome::Unused
    );
    assert!(r.field.is_empty());
    assert_eq!(
        send_managed(&mut r, true, unnamed(Some("^x"))).0,
        FieldOutcome::Edited
    );
    let emoji = unnamed(Some("👩‍💻"));
    assert_eq!(route(&mut r, true, emoji.clone()).0, FieldOutcome::Unused);
    assert_eq!(
        send_managed(&mut r, false, emoji.clone()).0,
        FieldOutcome::Unused
    );
    assert_eq!(send_managed(&mut r, true, emoji).0, FieldOutcome::Edited);
    assert_eq!(r.field.text(), "^x👩‍💻");
}
