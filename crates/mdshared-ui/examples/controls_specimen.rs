//! A headless K4 contact sheet: `cargo run -p mdshared-ui --example controls_specimen`.
//! Writes the four palettes at 100% and 150% under `$CARGO_TARGET_DIR/specimen` (or
//! `target/specimen`). No window, clock, external assets or account is used.

use mdshared_text::{Bitmap, image::Image};
use mdshared_ui::controls::{
    ChoiceLook,
    button::{self, Kind, Look},
    checkbox::{self, State},
    chip::{self, Chip},
    display::{self, Avatar, AvatarLook, Axis, Badge, Radius},
    field::{self, FramedField},
    icon_button::{self, IconButton},
    menu_button::{self, SplitLook},
    radio::{self, OptionItem, RadioGroup},
};
use mdshared_ui::gfx::{Face, Gfx, Painter, Rect};
use mdshared_ui::menu::{Item, Menu};
use mdshared_ui::overlay::Bubble;
use mdshared_ui::theme::{DARK, LIGHT, Palette};
use mdshared_ui::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_ui::{glyph, picture::Picture};

const W: f32 = 900.0;
const H: f32 = 1100.0;
const M: f32 = 22.0;
const COL: f32 = 120.0;

fn title(p: &mut Painter, pal: &Palette, x: f32, y: f32, text: &str) {
    p.text(Face::Semibold, 14.0, x, y, text, pal.text, W - x - M);
}

fn caption(p: &mut Painter, pal: &Palette, x: f32, y: f32, text: &str) {
    p.text(Face::Ui, 11.0, x, y, text, pal.muted, W - x - M);
}

fn button_states(high_contrast: bool) -> [Look; 7] {
    let base = Look {
        high_contrast,
        ..Look::default()
    };
    [
        base,
        Look {
            hovered: true,
            ..base
        },
        Look {
            hovered: true,
            pressed: true,
            ..base
        },
        Look {
            focused: true,
            ..base
        },
        Look {
            disabled: true,
            ..base
        },
        Look { open: true, ..base },
        Look {
            default: true,
            ..base
        },
    ]
}

fn buttons(p: &mut Painter, pal: &Palette, high_contrast: bool) {
    let states = button_states(high_contrast);
    title(p, pal, M, 43.0, "Push buttons");
    for (column, caption_text) in [
        "Rest",
        "Hover",
        "Pressed",
        "Keyboard focus",
        "Disabled",
        "Open",
        "Default",
    ]
    .into_iter()
    .enumerate()
    {
        let x = M + COL * column as f32;
        caption(p, pal, x, 64.0, caption_text);
        for (row, (label, kind)) in ["Save", "Cancel", "Details", "Delete"]
            .into_iter()
            .zip(Kind::ALL)
            .enumerate()
        {
            let r = Rect::new(x, 75.0 + 40.0 * row as f32, 104.0, button::HEIGHT);
            button::draw(p, pal, r, label, kind, states[column]);
        }
    }

    title(p, pal, M, 248.0, "Icon, menu and split buttons");
    let tip = IconButton::new(glyph::SEARCH, "Search notes");
    for (i, look) in states.into_iter().enumerate() {
        let x = M + COL * i as f32;
        if i < 5 {
            let r = tip.rect(x, 264.0);
            icon_button::draw(p, pal, r, tip.icon(), look);
        }
        let menu_r = Rect::new(x, 310.0, 104.0, button::HEIGHT);
        menu_button::draw(p, pal, menu_r, "Sort by", Kind::Secondary, look);
        let split = Rect::new(x, 350.0, 104.0, button::HEIGHT);
        let base = states[0];
        let (main, chevron) = match i {
            4 => (look, look),
            5 => (base, look),
            _ => (look, base),
        };
        menu_button::draw_split(
            p,
            pal,
            split,
            "Run",
            Kind::Primary,
            SplitLook { main, chevron },
        );
    }
    // Give the overlays their own row so neither covers any state in the matrix.
    caption(p, pal, M, 400.0, "Icon tooltip");
    let tip_anchor = tip.rect(M, 414.0);
    icon_button::draw(p, pal, tip_anchor, tip.icon(), states[1]);
    Bubble::tip(p, tip.name(), tip_anchor, W, H).draw(p, pal);
    caption(p, pal, 264.0, 400.0, "Split chevron hover / pressed");
    for (x, look) in [(264.0, states[1]), (384.0, states[2])] {
        let r = Rect::new(x, 414.0, 104.0, button::HEIGHT);
        menu_button::draw_split(
            p,
            pal,
            r,
            "Run",
            Kind::Primary,
            SplitLook {
                main: states[0],
                chevron: look,
            },
        );
    }
    caption(p, pal, 622.0, 400.0, "Open menu");
    let menu_anchor = Rect::new(622.0, 414.0, 104.0, button::HEIGHT);
    menu_button::draw(p, pal, menu_anchor, "Sort by", Kind::Secondary, states[5]);
    let mut menu = menu_button::menu_under(
        Menu::new(
            vec![Item::new(0, "Name"), Item::new(1, "Size")],
            0.0,
            0.0,
            false,
        ),
        menu_anchor,
    )
    .min_width(menu_anchor.w);
    menu.set_high_contrast(high_contrast);
    menu.highlight(0);
    menu.draw_in(p, pal, Rect::new(M, 380.0, W - 2.0 * M, 150.0));
}

fn fields(p: &mut Painter, pal: &Palette, high_contrast: bool) {
    title(p, pal, M, 420.0, "Framed text fields");
    for (i, label) in [
        "Placeholder + leading icon",
        "Focus + clear hover",
        "Clear held",
        "Plain text",
        "Validation error",
        "Disabled",
    ]
    .into_iter()
    .enumerate()
    {
        let x = M + (i % 3) as f32 * 282.0;
        let y = 444.0 + (i / 3) as f32 * 60.0;
        let r = Rect::new(x, y, 254.0, field::HEIGHT);
        caption(p, pal, x, y - 7.0, label);
        let mut f = FramedField::new().with_placeholder("Search the inbox");
        if i != 3 {
            f = f.with_icon(glyph::SEARCH);
        }
        if i != 0 {
            f.field_mut().set_text("Weekly digest");
        }
        if i == 4 {
            f.set_error("Choose a valid search term");
        }
        field::draw(
            p,
            pal,
            r,
            &mut f,
            field::Look {
                focused: i == 1,
                hovered_clear: i == 1,
                pressed_clear: i == 2,
                disabled: i == 5,
                high_contrast,
            },
            true,
        );
    }
}

fn choices(p: &mut Painter, pal: &Palette, high_contrast: bool, photo: &mut Picture) {
    let base = ChoiceLook {
        high_contrast,
        ..ChoiceLook::default()
    };
    let hover = ChoiceLook {
        hovered: true,
        ..base
    };
    let focus = ChoiceLook {
        focused: true,
        ..base
    };
    let disabled = ChoiceLook {
        disabled: true,
        ..base
    };
    title(p, pal, M, 564.0, "Labelled check boxes");
    for (i, (label, state, look)) in [
        ("Unchecked", State::Unchecked, base),
        ("Checked", State::Checked, base),
        ("Mixed", State::Mixed, base),
        ("Hover", State::Checked, hover),
        (
            "Pressed",
            State::Unchecked,
            ChoiceLook {
                pressed: true,
                ..hover
            },
        ),
        ("Focus", State::Mixed, focus),
        ("Disabled", State::Checked, disabled),
    ]
    .into_iter()
    .enumerate()
    {
        checkbox::draw(
            p,
            pal,
            Rect::new(M + COL * i as f32, 577.0, 108.0, 28.0),
            label,
            state,
            look,
        );
    }

    title(p, pal, M, 625.0, "Radio groups");
    let choices = [
        OptionItem {
            label: "Selected + focus",
            disabled: false,
        },
        OptionItem {
            label: "Disabled",
            disabled: true,
        },
        OptionItem {
            label: "Hovered",
            disabled: false,
        },
    ];
    let r = Rect::new(M, 642.0, 160.0, 3.0 * radio::ROW_H);
    radio::draw(
        p,
        pal,
        r,
        &choices,
        &RadioGroup::new(Some(0)),
        Some(2),
        focus,
    );
    let r = Rect::new(M + 170.0, 642.0, 145.0, 3.0 * radio::ROW_H);
    let alternate = [
        OptionItem {
            label: "Rest",
            disabled: false,
        },
        OptionItem {
            label: "Disabled + set",
            disabled: true,
        },
        OptionItem {
            label: "Pressed",
            disabled: false,
        },
    ];
    let mut group = RadioGroup::new(Some(1));
    group.press(r, &alternate, r.cx(), r.y + 2.5 * radio::ROW_H);
    radio::draw(p, pal, r, &alternate, &group, Some(2), base);

    caption(p, pal, M, 746.0, "Horizontal radio group");
    let time = [
        OptionItem {
            label: "Day",
            disabled: false,
        },
        OptionItem {
            label: "Week",
            disabled: false,
        },
        OptionItem {
            label: "Month",
            disabled: false,
        },
    ];
    let horizontal = radio::Layout::new(
        p,
        Rect::new(M, 754.0, 315.0, radio::ROW_H),
        &time,
        radio::Orientation::Horizontal,
    );
    radio::draw_in(
        p,
        pal,
        &horizontal,
        &time,
        &RadioGroup::new(Some(1)),
        None,
        base,
    );

    title(p, pal, 346.0, 625.0, "Chips");
    for (i, (label, look)) in [
        ("Label only", base),
        ("Removable", base),
        ("Hover", hover),
        ("Held", hover),
        ("Focus", focus),
        ("Disabled", disabled),
    ]
    .into_iter()
    .enumerate()
    {
        let mut chip = Chip::new(label);
        if i != 0 {
            chip = chip.removable();
        }
        let r = Rect::new(
            346.0 + 118.0 * (i % 2) as f32,
            642.0 + 35.0 * (i / 2) as f32,
            114.0,
            chip::HEIGHT,
        );
        if i == 3 {
            let a = chip.remove_rect(r).unwrap();
            chip.press(r, a.cx(), a.cy());
        }
        chip::draw(p, pal, r, &chip, look);
    }

    title(p, pal, 600.0, 625.0, "Dashboard tile");
    let r = Rect::new(600.0, 642.0, 266.0, 144.0);
    display::draw_card(p, pal, r, high_contrast);
    let content = display::card_content(r);
    title(p, pal, content.x, content.y + 9.0, "Shared inbox");
    for (i, (badge, accent)) in [
        (Badge::Label("New"), false),
        (Badge::Count(1_234), true),
        (Badge::Count(0), false),
    ]
    .into_iter()
    .enumerate()
    {
        let w = display::badge_width(p, badge);
        display::draw_badge(
            p,
            pal,
            Rect::new(
                content.x + 72.0 * i as f32,
                content.y + 26.0,
                w,
                display::BADGE_H,
            ),
            badge,
            accent,
        );
    }
    title(p, pal, 600.0, 805.0, "Status chips");
    status_chips(p, pal, Rect::new(600.0, 822.0, 266.0, 80.0), high_contrast);
    display::draw_divider(
        p,
        pal,
        Rect::new(content.x, 705.0, content.w, 8.0),
        Axis::Horizontal,
    );
    display::draw_divider(
        p,
        pal,
        Rect::new(content.x + 114.0, 722.0, 8.0, 44.0),
        Axis::Vertical,
    );
    display::draw_avatar(
        p,
        pal,
        Rect::new(content.x, 722.0, 42.0, 42.0),
        Avatar::Initials("AL"),
    );
    caption(p, pal, content.x + 48.0, 743.0, "Initials");
    display::draw_avatar(
        p,
        pal,
        Rect::new(content.x + 142.0, 722.0, 42.0, 42.0),
        Avatar::Picture(photo),
    );
    caption(p, pal, content.x + 191.0, 743.0, "Picture");
}

/// Square program tiles, under the rest of the page: three
/// sizes and three corners with a publisher's fill and white ink, the 24 px picture at each
/// size (one clone per size), and the letter `initial` takes from a name.
fn tiles(p: &mut Painter, pal: &Palette, high_contrast: bool) {
    let look = |radius| {
        AvatarLook::new()
            .radius(radius)
            .fill([0x1f, 0x6f, 0xeb])
            .ink([255, 255, 255])
            .high_contrast(high_contrast)
    };
    title(p, pal, M, 806.0, "Program tiles (TK-19)");
    let mut x = M;
    for radius in [Radius::Share(0.23), Radius::Round, Radius::Px(4.0)] {
        for (i, side) in [22.0, 28.0, 40.0].into_iter().enumerate() {
            let r = Rect::new(x, 846.0 - side / 2.0, side, side);
            let name = ["visual", "7-Zip", "Qt"][i];
            let text = display::initial(name);
            display::draw_avatar_with(p, pal, r, Avatar::Initials(&text), look(radius));
            let mut pic = tile_picture();
            let r = Rect::new(x, 898.0 - side / 2.0, side, side);
            display::draw_avatar_with(p, pal, r, Avatar::Picture(&mut pic), look(radius));
            x += side + 8.0;
        }
        x += 40.0;
    }
    let mut x = M;
    for name in ["Word", "\u{df}eta", "(x86) tool", "\u{65e5}\u{672c}"] {
        let text = display::initial(name);
        let r = Rect::new(x, 928.0, 40.0, 40.0);
        let hc = look(Radius::Share(0.23));
        display::draw_avatar_with(p, pal, r, Avatar::Initials(&text), hc);
        x += 48.0;
    }
    caption(
        p,
        pal,
        x + 4.0,
        948.0,
        "initial() of Word, ss-eta, (x86) tool, nihon",
    );
}

fn tile_picture() -> Picture {
    let mut rgba = Vec::new();
    for y in 0..24u32 {
        for x in 0..24u32 {
            rgba.extend_from_slice(&[(x * 10) as u8, (y * 10) as u8, 120, 255]);
        }
    }
    display::avatar_picture(Image::new(24, 24, rgba).unwrap()).unwrap()
}

fn photo() -> Picture {
    let (w, h) = (64, 48);
    let mut rgba = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let dx: i32 = x as i32 - 32;
            let dy: i32 = y as i32 - 17;
            let shade = if dx * dx + dy * dy < 80 {
                [249, 208, 161, 255]
            } else if y > 29 && (dx * dx) * 2 + (y as i32 - 47).pow(2) < 530 {
                [46, 69, 124, 255]
            } else {
                [25, 137 + y as u8, 142, 255]
            };
            rgba.extend_from_slice(&shade);
        }
    }
    display::avatar_picture(Image::new(w, h, rgba).unwrap()).unwrap()
}

/// The six status chip tones, each with its own glyph (outline with none), and one elided in
/// a narrow rectangle, in three rows in `area`.
fn status_chips(p: &mut Painter, pal: &Palette, area: Rect, high_contrast: bool) {
    use display::{StatusBadge, StatusTone};
    let chips = [
        StatusBadge::new("Clean", StatusTone::Success).glyph(glyph::CHECK),
        StatusBadge::new("Likely", StatusTone::Warning).glyph(glyph::WARN),
        StatusBadge::new("live", StatusTone::Info).glyph(glyph::INFO),
        StatusBadge::new("User data", StatusTone::Error).glyph(glyph::WARN),
        StatusBadge::new("Undone", StatusTone::Neutral).glyph(glyph::UNDO),
        StatusBadge::new("Standard user", StatusTone::Outline),
    ];
    let (mut x, mut y) = (area.x, area.y);
    for (i, chip) in chips.into_iter().enumerate() {
        let w = display::status_badge_width(p, chip);
        if i == 3 {
            (x, y) = (area.x, y + 24.0);
        }
        let r = Rect::new(x, y, w, display::STATUS_BADGE_H);
        display::draw_status_badge(p, pal, r, chip, high_contrast);
        x += w + 6.0;
    }
    let long =
        StatusBadge::new("Signed by Mozilla Corporation", StatusTone::Success).glyph(glyph::CHECK);
    let r = Rect::new(area.x, y + 24.0, 70.0, display::STATUS_BADGE_H);
    display::draw_status_badge(p, pal, r, long, high_contrast);
}

fn sheet(scale: f32) -> Bitmap {
    let mut bmp = Bitmap::new((2.0 * W * scale) as u32, (2.0 * H * scale) as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    let mut photo = photo();
    for (i, (name, pal)) in [
        ("Light", LIGHT),
        ("Dark", DARK),
        ("High contrast light", HIGH_CONTRAST_LIGHT),
        ("High contrast dark", HIGH_CONTRAST_DARK),
    ]
    .into_iter()
    .enumerate()
    {
        let (x, y) = ((i % 2) as f32 * W, (i / 2) as f32 * H);
        let old = p.offset(x, y);
        let r = Rect::new(0.0, 0.0, W, H);
        let clip = p.clip(r);
        p.fill(r, pal.page);
        p.text(Face::Semibold, 19.0, M, 22.0, name, pal.text, W - 2.0 * M);
        buttons(&mut p, &pal, i >= 2);
        p.offset(0.0, 116.0);
        fields(&mut p, &pal, i >= 2);
        choices(&mut p, &pal, i >= 2, &mut photo);
        tiles(&mut p, &pal, i >= 2);
        p.restore(clip);
        p.restore_offset(old);
    }
    bmp
}

fn main() -> std::io::Result<()> {
    let root = std::env::var_os("CARGO_TARGET_DIR").map_or_else(
        || std::path::PathBuf::from("target"),
        std::path::PathBuf::from,
    );
    let dir = root.join("specimen");
    std::fs::create_dir_all(&dir)?;
    for (scale, name) in [(1.0, "k4-controls.png"), (1.5, "k4-controls-150.png")] {
        let path = dir.join(name);
        sheet(scale).write_png(&path)?;
        println!("{}", path.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "writes the specimen PNGs for visual review"]
    fn k4_controls_specimen() {
        super::main().unwrap();
    }
}
