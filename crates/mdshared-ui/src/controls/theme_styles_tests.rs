use crate::anim::{Animator, Clock, Id, ManualClock};
use crate::check::{self, Tick, TickShape, TickStyle, TickWell};
use crate::controls::surface::*;
use crate::controls::{ChoiceLook, button, checkbox, chip, field};
use crate::dropdown::{self, Dropdown};
use crate::gfx::{Face, Gfx, Painter, Rect, Rgb};
use crate::menu::{Item, Menu};
use crate::segments::{self, Segment, TabShape, TabStyle, UnderlineState};
use crate::theme::{DARK, LIGHT, Palette};
use crate::toggle::{self, Toggle, ToggleStyle};
use mdshared_text::Bitmap;

const BOX: Rect = Rect::new(40.0, 32.0, 100.0, 28.0);
const ROW: Rect = Rect::new(20.0, 24.0, 270.0, 42.0);
const AREA: Rect = Rect::new(0.0, 0.0, 320.0, 144.0);
const TICK: Rect = Rect::new(44.0, 38.0, 18.0, 18.0);
const SWITCH: Rect = Rect::new(44.0, 38.0, 38.0, 20.0);

fn render(pal: &Palette, draw: impl FnOnce(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new(AREA.w as u32, AREA.h as u32);
    bmp.clear(pal.page);
    draw(&mut Painter::new(&mut bmp, &mut Gfx::new(), 1.0));
    bmp
}

fn pixel(bmp: &Bitmap, x: usize, y: usize) -> Rgb {
    let at = (y * bmp.width as usize + x) * 4;
    [bmp.pixels[at + 2], bmp.pixels[at + 1], bmp.pixels[at]]
}

#[test]
fn default_styles_draw_the_same_pixels_as_the_existing_entry_points() {
    for pal in [&LIGHT, &DARK] {
        let a = render(pal, |p| {
            let look = button::Look {
                focused: true,
                hovered: true,
                ..Default::default()
            };
            button::draw(p, pal, BOX, "Go", button::Kind::Primary, look);
            checkbox::draw(
                p,
                pal,
                BOX.inset(4.0),
                "",
                checkbox::State::Mixed,
                ChoiceLook::default(),
            );
            let mut field = field::FramedField::new().with_placeholder("Find");
            field::draw(
                p,
                pal,
                BOX.inset(8.0),
                &mut field,
                field::Look::default(),
                true,
            );
            let choice = Dropdown::new([(0, "Choice")], 0);
            dropdown::draw_dropdown(
                p,
                pal,
                Rect::new(170.0, 20.0, 120.0, 30.0),
                &choice,
                dropdown::Look::default(),
            );
            toggle::draw_toggle(
                p,
                pal,
                SWITCH.inset(2.0),
                &Toggle::new(true),
                toggle::Look::default(),
            );
            check::draw_tick_state(p, pal, TICK, checkbox::State::Checked, Tick::new(true));
            segments::draw_segments_underline(
                p,
                pal,
                Rect::new(12.0, 72.0, 270.0, 42.0),
                &[Segment::from("Tab")],
                UnderlineState::default(),
            );
        });
        let b = render(pal, |p| {
            let look = button::Look {
                focused: true,
                hovered: true,
                ..Default::default()
            };
            button::draw_styled(
                p,
                pal,
                BOX,
                "Go",
                button::Kind::Primary,
                look,
                button::SurfaceStyle::default(),
            );
            checkbox::draw_styled(
                p,
                pal,
                BOX.inset(4.0),
                "",
                checkbox::State::Mixed,
                ChoiceLook::default(),
                TickStyle::default(),
                None,
            );
            let mut field = field::FramedField::new().with_placeholder("Find");
            field::draw_styled(
                p,
                pal,
                BOX.inset(8.0),
                &mut field,
                field::Look::default(),
                true,
                field::FrameStyle::default(),
                true,
            );
            let choice = Dropdown::new([(0, "Choice")], 0);
            dropdown::draw_dropdown_styled(
                p,
                pal,
                Rect::new(170.0, 20.0, 120.0, 30.0),
                &choice,
                dropdown::Look::default(),
                field::FrameStyle::default(),
                false,
            );
            toggle::draw_toggle_styled(
                p,
                pal,
                SWITCH.inset(2.0),
                &Toggle::new(true),
                toggle::Look::default(),
                ToggleStyle::default(),
                None,
            );
            check::draw_tick_styled(
                p,
                pal,
                TICK,
                checkbox::State::Checked,
                Tick::new(true),
                TickStyle::default(),
                None,
            );
            segments::draw_tabs_styled(
                p,
                pal,
                Rect::new(12.0, 72.0, 270.0, 42.0),
                &[Segment::from("Tab")],
                UnderlineState::default(),
                TabStyle::default(),
                None,
            );
        });
        assert_eq!(a.pixels, b.pixels);
    }
}

#[test]
fn selectable_chips_have_distinct_corners_and_tabs_share_the_same_hits() {
    for pal in [&LIGHT, &DARK] {
        let chip_pixels = |shape| {
            render(pal, |p| {
                chip::draw_choice(
                    p,
                    pal,
                    BOX,
                    "",
                    ChoiceLook::default(),
                    chip::ChoiceStyle {
                        selected: true,
                        shape,
                        ..Default::default()
                    },
                );
            })
        };
        let pill = chip_pixels(chip::Shape::Pill);
        let soft = chip_pixels(chip::Shape::SoftPill);
        let square = chip_pixels(chip::Shape::Rectangle(0.0));
        assert_ne!(pill.pixels, soft.pixels);
        assert_eq!(pixel(&pill, 40, 32), pal.page);
        assert_eq!(pixel(&square, 40, 32), pal.accent);
        assert_eq!(pixel(&pill, 90, 46), pal.accent);
        let tabs = [
            Segment::from("Overview"),
            Segment::from("Files").with_count(16),
        ];
        let state = UnderlineState {
            selected: Some(1),
            pressed: Some(1),
            ..Default::default()
        };
        let draw = |shape| {
            render(pal, |p| {
                let wanted = segments::underline_rects(p, ROW, &tabs);
                let got = segments::draw_tabs_styled(
                    p,
                    pal,
                    ROW,
                    &tabs,
                    state,
                    TabStyle {
                        shape,
                        motion: MotionStyle::Lively,
                        press: PressStyle::PressIn,
                        ..TabStyle::default()
                    },
                    None,
                );
                assert_eq!(wanted, got);
            })
        };
        assert_ne!(
            draw(TabShape::Underline).pixels,
            draw(TabShape::Pills).pixels
        );
    }
}

#[test]
fn outlined_and_soft_fields_share_focus_colours_with_drop_downs() {
    for pal in [&LIGHT, &DARK] {
        let frame = |style, focused| {
            render(pal, |p| {
                field::draw_frame(
                    p,
                    pal,
                    BOX,
                    style,
                    field::FrameState {
                        focused,
                        ..Default::default()
                    },
                );
            })
        };
        let outlined = frame(field::FrameStyle::Outlined(4.0), false);
        let soft = frame(field::FrameStyle::SoftFilled(4.0), false);
        assert_eq!(pixel(&outlined, 90, 44), pal.field);
        assert_eq!(pixel(&soft, 90, 44), pal.hover);
        let outlined = frame(field::FrameStyle::Outlined(4.0), true);
        let soft = frame(field::FrameStyle::SoftFilled(4.0), true);
        assert_eq!(pixel(&outlined, 90, 32), pal.accent);
        assert_ne!(pixel(&outlined, 90, 30), pal.page);
        assert_eq!(pixel(&soft, 90, 30), pal.accent);
        assert_eq!(pixel(&soft, 90, 29), pal.page);
        let choice = Dropdown::new([(0, "Choose")], 0);
        let drop = render(pal, |p| {
            dropdown::draw_dropdown_styled(
                p,
                pal,
                BOX,
                &choice,
                dropdown::Look {
                    focused: true,
                    ..Default::default()
                },
                field::FrameStyle::Outlined(4.0),
                false,
            );
        });
        assert_eq!(pixel(&drop, 90, 32), pixel(&outlined, 90, 32));
        assert_ne!(drop.pixels, outlined.pixels);
    }
}

#[test]
fn the_stroked_tick_draws_and_the_white_knob_slides_under_the_frame_clock() {
    for pal in [&LIGHT, &DARK] {
        let tick = TickStyle {
            shape: TickShape::Round,
            motion: MotionStyle::Subtle,
            ..TickStyle::default()
        };
        let toggle = ToggleStyle {
            filled: true,
            motion: MotionStyle::Lively,
            ..ToggleStyle::default()
        };
        let clock = ManualClock::new();
        let mut anim = Animator::new();
        anim.set_max_step(std::time::Duration::from_secs(1));
        let mut frame = |ms, state, reduced| {
            clock.advance_ms(ms);
            anim.set_system_reduced(reduced);
            anim.begin_frame(clock.now());
            let bmp = render(pal, |p| {
                check::draw_tick_styled(
                    p,
                    pal,
                    TICK,
                    state,
                    Tick::new(true),
                    tick,
                    Some((&mut anim, Id::new("tick"))),
                );
                toggle::draw_toggle_styled(
                    p,
                    pal,
                    Rect::new(100.0, SWITCH.y, SWITCH.w, SWITCH.h),
                    &Toggle::new(state == checkbox::State::Checked),
                    toggle::Look::default(),
                    toggle,
                    Some((&mut anim, Id::new("switch"))),
                );
            });
            (bmp, anim.end_frame().is_some())
        };
        let (off, more) = frame(0, checkbox::State::Unchecked, false);
        assert!(!more);
        let (start, more) = frame(0, checkbox::State::Checked, false);
        assert!(more && start.pixels == off.pixels);
        let (middle, more) = frame(20, checkbox::State::Checked, false);
        let (on, done) = frame(350, checkbox::State::Checked, false);
        assert!(more && !done && middle.pixels != off.pixels && middle.pixels != on.pixels);
        assert_eq!(pixel(&on, 44, 38), pal.page);
        assert_eq!(pixel(&on, 127, 47), [255; 3]);
        assert_eq!(pixel(&off, 110, 47), [255; 3]);
        assert_ne!(pixel(&on, 110, 47), [255; 3]);
        let (mixed, more) = frame(0, checkbox::State::Mixed, true);
        assert!(!more && mixed.pixels != on.pixels && mixed.pixels != off.pixels);
    }
}

#[test]
fn a_menu_reveal_keeps_its_resting_hits_and_resets_the_painter_transform() {
    for pal in [&LIGHT, &DARK] {
        let mut menu = Menu::new(
            vec![Item::new(0, "Rename"), Item::new(1, "Details")],
            55.0,
            58.0,
            false,
        );
        let rest = render(pal, |p| menu.draw_in(p, pal, AREA));
        let bounds = menu.rect();
        let exact = render(pal, |p| menu.draw_in_theme_motion(p, pal, AREA, 1.0, 1.0));
        assert_eq!(rest.pixels, exact.pixels);
        let blank = render(pal, |p| menu.draw_in_theme_motion(p, pal, AREA, 0.0, 0.0));
        let partial = render(pal, |p| {
            menu.draw_in_theme_motion(p, pal, AREA, 0.0, 0.5);
            assert_eq!(p.scale, 1.0);
            assert_eq!(p.origin(), (0, 0));
        });
        let a = (bounds.cx() as usize, bounds.y as usize - 2);
        assert_ne!(pixel(&partial, a.0, a.1), pixel(&blank, a.0, a.1));
        assert_eq!(menu.rect(), bounds);
        assert_ne!(rest.pixels, partial.pixels);
        assert!(
            menu.theme_motion_bounds()
                .contains(bounds.x, bounds.y - 5.0)
        );
        let mut drop = Dropdown::new([(0, "Rename"), (1, "Details")], 0);
        let closed = render(pal, |p| {
            dropdown::draw_dropdown_menu_styled(p, pal, &mut drop, AREA, 1.0, 1.0)
        });
        assert_eq!(closed.pixels, blank.pixels);
        drop.open_menu(BOX);
        let open = render(pal, |p| {
            dropdown::draw_dropdown_menu_styled(p, pal, &mut drop, AREA, 1.0, 1.0)
        });
        assert_ne!(open.pixels, blank.pixels);
    }
}

#[test]
fn invalid_rectangles_draw_nothing() {
    let blank = render(&LIGHT, |_| {});
    for r in [
        Rect::default(),
        Rect::new(f32::NAN, 0.0, 32.0, 32.0),
        Rect::new(0.0, 0.0, f32::INFINITY, 3.0),
    ] {
        let actual = render(&LIGHT, |p| {
            let surface = Surface {
                fill: Some(LIGHT.accent),
                finish: Finish::SoftDepth,
                ..Default::default()
            };
            assert_eq!(surface.draw(p, &LIGHT, r, Pose::default()), Rect::default());
            assert_eq!(surface.damage(r), Rect::default());
            top_light(p, r, 4.0, LIGHT.text, 1.0);
            field::draw_frame(
                p,
                &LIGHT,
                r,
                field::FrameStyle::SoftFilled(f32::NAN),
                field::FrameState::default(),
            );
            chip::draw_choice(
                p,
                &LIGHT,
                r,
                "Chip",
                ChoiceLook::default(),
                chip::ChoiceStyle::default(),
            );
            check::draw_tick_styled(
                p,
                &LIGHT,
                r,
                checkbox::State::Mixed,
                Tick::new(false),
                TickStyle {
                    shape: TickShape::Round,
                    ..Default::default()
                },
                None,
            );
            assert!(
                segments::draw_tabs_styled(
                    p,
                    &LIGHT,
                    r,
                    &[Segment::from("Tab")],
                    UnderlineState::default(),
                    TabStyle {
                        shape: TabShape::Pills,
                        ..Default::default()
                    },
                    None
                )
                .is_empty()
            );
        });
        assert_eq!(blank.pixels, actual.pixels);
    }
}

/// Light and dark at 100% and 150%. Each sheet shows the choices and their states.
#[test]
#[ignore = "writes four PNGs in target/specimen for visual review"]
fn theme_styles_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    for (name, pal) in [("light", &LIGHT), ("dark", &DARK)] {
        for (dpi, scale) in [(100, 1.0), (150, 1.5)] {
            let mut bmp = Bitmap::new((760.0 * scale) as u32, (620.0 * scale) as u32);
            bmp.clear(pal.page);
            let mut gfx = Gfx::new();
            paint_sheet(&mut Painter::new(&mut bmp, &mut gfx, scale), pal);
            bmp.write_png(&out.join(format!("theme-styles-{name}-{dpi}.png")))
                .unwrap();
        }
    }
}

fn heading(p: &mut Painter, pal: &Palette, x: f32, y: f32, label: &str) {
    p.text(Face::Semibold, 14.0, x, y, label, pal.text, 320.0);
}

fn paint_sheet(p: &mut Painter, pal: &Palette) {
    use button::{Kind, SurfaceStyle};
    use checkbox::State::{Checked, Mixed, Unchecked};
    heading(p, pal, 24.0, 24.0, "Press feedback and soft depth");
    for (row, (name, press)) in [
        ("Lift and sink", PressStyle::LiftAndSink),
        ("Press-in", PressStyle::PressIn),
        ("Clear fade", PressStyle::ClearFade),
        ("Faint", PressStyle::Faint),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 50.0 + row as f32 * 49.0;
        heading(p, pal, 24.0, y + 14.0, name);
        for (col, (label, state)) in [
            ("Rest", State::Rest),
            ("Hover", State::Hovered),
            ("Pressed", State::Pressed),
        ]
        .into_iter()
        .enumerate()
        {
            let r = Rect::new(166.0 + col as f32 * 106.0, y, 88.0, 28.0);
            button::draw_styled(
                p,
                pal,
                r,
                label,
                Kind::Primary,
                button::Look::default(),
                SurfaceStyle {
                    radius: Some(4.0),
                    finish: Finish::SoftDepth,
                    feedback: Some(press.pose(state, MotionStyle::Subtle, true)),
                },
            );
        }
    }
    for (i, (name, finish)) in [("Flat", Finish::Flat), ("Soft depth", Finish::SoftDepth)]
        .into_iter()
        .enumerate()
    {
        let r = Rect::new(516.0, 61.0 + i as f32 * 96.0, 190.0, 62.0);
        Surface {
            radius: 8.0,
            fill: Some(pal.pane),
            edge: Some(pal.line),
            finish,
            depth: Depth::Card,
        }
        .draw(p, pal, r, Pose::default());
        heading(p, pal, r.x + 16.0, r.cy(), name);
    }
    heading(p, pal, 24.0, 257.0, "Selectable chips");
    for (col, (shape, label)) in [
        (chip::Shape::Pill, "Pills"),
        (chip::Shape::SoftPill, "Soft pills"),
        (chip::Shape::Rectangle(4.0), "Rectangles"),
    ]
    .into_iter()
    .enumerate()
    {
        let r = Rect::new(24.0 + col as f32 * 114.0, 273.0, 100.0, 28.0);
        chip::draw_choice(
            p,
            pal,
            r,
            label,
            ChoiceLook::default(),
            chip::ChoiceStyle {
                shape,
                selected: true,
                ..Default::default()
            },
        );
        chip::draw_choice(
            p,
            pal,
            Rect::new(r.x, r.y + 37.0, r.w, r.h),
            label,
            ChoiceLook::default(),
            chip::ChoiceStyle {
                shape,
                ..Default::default()
            },
        );
    }
    heading(p, pal, 388.0, 257.0, "Underline and pill tabs");
    let tabs = [
        Segment::from("Overview"),
        Segment::from("Files").with_count(12),
    ];
    for (row, shape) in [TabShape::Underline, TabShape::Pills]
        .into_iter()
        .enumerate()
    {
        segments::draw_tabs_styled(
            p,
            pal,
            Rect::new(370.0, 268.0 + row as f32 * 43.0, 320.0, 42.0),
            &tabs,
            UnderlineState {
                selected: Some(1),
                ..Default::default()
            },
            TabStyle {
                shape,
                ..Default::default()
            },
            None,
        );
    }
    heading(p, pal, 24.0, 367.0, "Outlined and soft-filled controls");
    heading(p, pal, 405.0, 367.0, "Square and round tick boxes");
    let mut text = field::FramedField::new().with_placeholder("Search");
    let choices = Dropdown::new([(0, "Sort by size")], 0);
    for (row, style) in [
        field::FrameStyle::Outlined(4.0),
        field::FrameStyle::SoftFilled(4.0),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 385.0 + row as f32 * 44.0;
        field::draw_styled(
            p,
            pal,
            Rect::new(24.0, y, 158.0, 30.0),
            &mut text,
            field::Look {
                focused: true,
                ..Default::default()
            },
            false,
            style,
            false,
        );
        dropdown::draw_dropdown_styled(
            p,
            pal,
            Rect::new(204.0, y, 150.0, 30.0),
            &choices,
            dropdown::Look::default(),
            style,
            false,
        );
        let (shape, well) = if row == 0 {
            (TickShape::Square(4.0), TickWell::Outlined)
        } else {
            (TickShape::Round, TickWell::SoftFilled)
        };
        for (col, (state, label)) in [(Unchecked, "Empty"), (Checked, "Checked"), (Mixed, "Mixed")]
            .into_iter()
            .enumerate()
        {
            checkbox::draw_styled(
                p,
                pal,
                Rect::new(405.0 + col as f32 * 104.0, y, 96.0, 28.0),
                label,
                state,
                ChoiceLook::default(),
                TickStyle {
                    shape,
                    well,
                    finish: Finish::SoftDepth,
                    ..Default::default()
                },
                None,
            );
        }
    }
    heading(p, pal, 24.0, 483.0, "Filled switch");
    for (i, on) in [false, true].into_iter().enumerate() {
        toggle::draw_toggle_styled(
            p,
            pal,
            Rect::new(24.0 + 58.0 * i as f32, 504.0, 38.0, 20.0),
            &Toggle::new(on),
            toggle::Look::default(),
            ToggleStyle {
                filled: true,
                finish: Finish::SoftDepth,
                ..Default::default()
            },
            None,
        );
    }
    heading(p, pal, 208.0, 483.0, "Popup at rest");
    heading(p, pal, 445.0, 483.0, "Popup during reveal");
    let items = || vec![Item::new(0, "Open folder"), Item::new(1, "Properties")];
    Menu::new(items(), 208.0, 503.0, false).draw_in_theme_motion(
        p,
        pal,
        Rect::new(0.0, 0.0, 760.0, 620.0),
        1.0,
        1.0,
    );
    Menu::new(items(), 445.0, 503.0, false).draw_in_theme_motion(
        p,
        pal,
        Rect::new(0.0, 0.0, 760.0, 620.0),
        0.38,
        0.55,
    );
}
