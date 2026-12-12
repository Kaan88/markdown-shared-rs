use super::{Gfx, Painter, Rect, Shade};
use crate::check::{self, Tick};
use crate::controls::{ChoiceLook, button, checkbox, chip, field};
use crate::dropdown::{self, Dropdown};
use crate::menu::{Item, Menu};
use crate::segments::{self, Segment, UnderlineState};
use crate::theme::Palette;
use crate::toggle::{self, Toggle};
use mdshared_text::{Bitmap, decode_png_rgba, fixed_fonts, text::Subpixel};
use std::path::Path;

fn render_pre_opt_in_controls(pal: &Palette, scale: f32) -> Bitmap {
    let font_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../mdshared-text/testdata/fonts");
    let regular = font_dir.join("fixed-regular.ttf");
    let semibold = font_dir.join("fixed-semibold.ttf");
    let mut gfx = Gfx::with_fonts(&fixed_fonts(&[&regular, &semibold]).unwrap());
    gfx.set_directwrite(false);
    gfx.engine.set_subpixel(Subpixel::None);
    let area = Rect::new(0.0, 0.0, 320.0, 160.0);
    let mut bmp = Bitmap::new((area.w * scale) as u32, (area.h * scale) as u32);
    bmp.clear(pal.page);
    let p = &mut Painter::new(&mut bmp, &mut gfx, scale);
    button::draw(
        p,
        pal,
        Rect::new(10.0, 10.0, 64.0, 28.0),
        "Open",
        button::Kind::Primary,
        button::Look {
            focused: true,
            hovered: true,
            ..Default::default()
        },
    );
    checkbox::draw(
        p,
        pal,
        Rect::new(84.0, 10.0, 82.0, 28.0),
        "Mixed",
        checkbox::State::Mixed,
        ChoiceLook::default(),
    );
    chip::draw(
        p,
        pal,
        Rect::new(172.0, 10.0, 68.0, 28.0),
        &chip::Chip::new("Chip").removable(),
        ChoiceLook::default(),
    );
    toggle::draw_toggle(
        p,
        pal,
        Rect::new(250.0, 13.0, 40.0, 20.0),
        &Toggle::new(true),
        toggle::Look::default(),
    );
    check::draw_tick_state(
        p,
        pal,
        Rect::new(295.0, 15.0, 16.0, 16.0),
        checkbox::State::Checked,
        Tick::new(true),
    );
    let mut field = field::FramedField::new().with_placeholder("Find");
    field::draw(
        p,
        pal,
        Rect::new(10.0, 47.0, 110.0, 29.0),
        &mut field,
        field::Look {
            focused: true,
            ..Default::default()
        },
        true,
    );
    let choice = Dropdown::new([(0, "Choice")], 0);
    dropdown::draw_dropdown(
        p,
        pal,
        Rect::new(135.0, 47.0, 105.0, 29.0),
        &choice,
        dropdown::Look {
            hovered: true,
            ..Default::default()
        },
    );
    segments::draw_segments_underline(
        p,
        pal,
        Rect::new(0.0, 84.0, 142.0, 42.0),
        &[Segment::from("Tab").with_count(12)],
        UnderlineState {
            selected: Some(0),
            ..Default::default()
        },
    );
    Menu::new(
        vec![Item::new(0, "Open"), Item::new(1, "Details")],
        151.0,
        84.0,
        false,
    )
    .draw_in(p, pal, area);
    let shaded = Rect::new(252.0, 89.0, 49.0, 29.0);
    p.soft_shadow(shaded, 4.0, &[Shade::new(0.0, 4.0, 10.0, 0.5)], 1.0);
    p.rbox(shaded, 4.0, pal.pane);
    bmp
}

#[test]
fn the_default_controls_match_the_pre_opt_in_goldens_at_both_scales() {
    // These four frames were rendered from d6d2fa48, before any of the theme styles
    // or their shared drawing refactors. The test fonts and grey masks fix the text pixels
    // independently of the desktop's fonts and subpixel setting.
    const LIGHT_100: &[u8] =
        include_bytes!("../../testdata/theme-default-golden/theme-default-light-100.png");
    const LIGHT_150: &[u8] =
        include_bytes!("../../testdata/theme-default-golden/theme-default-light-150.png");
    const DARK_100: &[u8] =
        include_bytes!("../../testdata/theme-default-golden/theme-default-dark-100.png");
    const DARK_150: &[u8] =
        include_bytes!("../../testdata/theme-default-golden/theme-default-dark-150.png");
    for (pal, scale, encoded) in [
        (&crate::theme::LIGHT, 1.0, LIGHT_100),
        (&crate::theme::LIGHT, 1.5, LIGHT_150),
        (&crate::theme::DARK, 1.0, DARK_100),
        (&crate::theme::DARK, 1.5, DARK_150),
    ] {
        let (mut expected, width, height) = decode_png_rgba(encoded).unwrap();
        for pixel in expected.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        let actual = render_pre_opt_in_controls(pal, scale);
        assert_eq!((actual.width, actual.height), (width, height));
        assert_eq!(actual.pixels.len(), expected.len());
        let changed = actual
            .pixels
            .iter()
            .zip(expected)
            .position(|(a, b)| *a != b);
        assert_eq!(
            changed, None,
            "first differing byte at scale {scale}, dark={}",
            pal.dark
        );
    }
}
