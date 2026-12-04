//! Acceptance 2, the rule behind Space and the assistive technology's Toggle: [`State::toggled`],
//! and the guarantee that the labelled check box still draws its mixed bar as it did.
//! `cargo test -p mdshared-ui checkbox::toggled_tests`.

use super::*;
use crate::controls::tests::{PALETTES, pixel};
use crate::focus::draw_ring;
use crate::gfx::Gfx;
use mdshared_text::Bitmap;

#[test]
fn toggled_covers_all_three_states_and_mixed_resolves_to_checked() {
    assert_eq!(State::Checked.toggled(), State::Unchecked);
    assert_eq!(State::Unchecked.toggled(), State::Checked);
    assert_eq!(State::Mixed.toggled(), State::Checked);
    // Twice from a mixed state is a plain unchecked one, never mixed again.
    assert_eq!(State::Mixed.toggled().toggled(), State::Unchecked);
}

#[test]
fn space_and_a_click_on_a_check_box_run_the_same_rule_as_toggled() {
    let r = Rect::new(10.0, 10.0, 120.0, 24.0);
    for start in [State::Unchecked, State::Checked, State::Mixed] {
        let mut by_key = CheckBox::new(start);
        assert!(by_key.key(&KeyName::Space, Mods::default()));
        let mut by_click = CheckBox::new(start);
        assert!(by_click.press(r, 20.0, r.cy()));
        assert!(by_click.release(r, 20.0, r.cy()));
        assert_eq!(by_key.state(), start.toggled());
        assert_eq!(by_click.state(), start.toggled());
    }
}

/// `draw` as it was before the bar moved into `check::mixed_bar`, kept to compare with.
fn old_draw(p: &mut Painter, pal: &Palette, r: Rect, label: &str, state: State, look: ChoiceLook) {
    if !sane(r) {
        return;
    }
    if look.focused && !look.disabled {
        draw_ring(p, pal, r, 5.0);
    }
    let clip = p.clip(r);
    if look.hovered && !look.disabled {
        p.rbox(r, 5.0, look.fill(pal));
    }
    let m = mark(r);
    if sane(m) {
        let active = state != State::Unchecked && !look.disabled;
        let ink = if active { pal.on_accent } else { look.ink(pal) };
        p.frame(
            m,
            4.0,
            if active { pal.accent } else { look.fill(pal) },
            if active { pal.accent } else { look.edge(pal) },
        );
        let size = m.w * 0.72;
        match state {
            State::Unchecked => {}
            State::Checked => p.icon(glyph::CHECK, size, m.cx(), m.cy(), ink),
            State::Mixed => p.rbox(
                Rect::new(m.cx() - size / 3.0, m.cy() - 1.0, size * 2.0 / 3.0, 2.0),
                1.0,
                ink,
            ),
        }
    }
    let x = m.right() + LABEL_GAP;
    p.text(
        Face::Ui,
        CHOICE_TEXT,
        x,
        r.cy(),
        label,
        look.ink(pal),
        (r.right() - x - MARK_PAD).max(0.0),
    );
    p.restore(clip);
}

#[test]
fn the_labelled_check_box_draws_every_state_as_the_old_code_did() {
    let mut gfx = Gfx::new();
    // An empty label, so no font width is involved.
    let r = Rect::new(8.0, 8.0, 100.0, 28.0);
    let base = ChoiceLook::default();
    let looks = [
        base,
        ChoiceLook {
            hovered: true,
            ..base
        },
        ChoiceLook {
            focused: true,
            ..base
        },
        ChoiceLook {
            disabled: true,
            ..base
        },
    ];
    for pal in PALETTES {
        for scale in [1.0, 1.5, 2.0] {
            for state in [State::Unchecked, State::Checked, State::Mixed] {
                for look in looks {
                    let mut render = |new: bool| {
                        let mut bmp = Bitmap::new(180, 90);
                        bmp.clear(pal.page);
                        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                        if new {
                            draw(&mut p, &pal, r, "", state, look);
                        } else {
                            old_draw(&mut p, &pal, r, "", state, look);
                        }
                        bmp
                    };
                    assert_eq!(
                        render(true).pixels,
                        render(false).pixels,
                        "{state:?} {look:?} at {scale}"
                    );
                }
            }
        }
    }
    // And the mixed bar is still there, not blank.
    let mut bmp = Bitmap::new(180, 45);
    bmp.clear(PALETTES[0].page);
    draw(
        &mut Painter::new(&mut bmp, &mut gfx, 1.0),
        &PALETTES[0],
        r,
        "",
        State::Mixed,
        base,
    );
    let m = mark(r);
    assert_eq!(
        pixel(&bmp, m.cx() as usize, m.cy() as usize),
        PALETTES[0].on_accent
    );
}
