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

const PALETTES_AND_SCALES: [(&Palette, f32); 4] =
    [(&LIGHT, 1.0), (&LIGHT, 1.5), (&DARK, 1.0), (&DARK, 1.5)];

const BOX: Rect = Rect::new(40.0, 32.0, 100.0, 28.0);
const ROW: Rect = Rect::new(20.0, 24.0, 270.0, 42.0);
const AREA: Rect = Rect::new(0.0, 0.0, 320.0, 144.0);
const TICK: Rect = Rect::new(44.0, 38.0, 18.0, 18.0);
const SWITCH: Rect = Rect::new(44.0, 38.0, 38.0, 20.0);

fn render(pal: &Palette, draw: impl FnOnce(&mut Painter)) -> Bitmap {
    render_at(pal, 1.0, draw)
}

fn render_at(pal: &Palette, scale: f32, draw: impl FnOnce(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new((AREA.w * scale) as u32, (AREA.h * scale) as u32);
    bmp.clear(pal.page);
    draw(&mut Painter::new(&mut bmp, &mut Gfx::new(), scale));
    bmp
}

fn pixel(bmp: &Bitmap, x: usize, y: usize) -> Rgb {
    let at = (y * bmp.width as usize + x) * 4;
    [bmp.pixels[at + 2], bmp.pixels[at + 1], bmp.pixels[at]]
}

#[test]
fn default_styles_draw_the_same_pixels_as_the_existing_entry_points() {
    for (pal, scale) in PALETTES_AND_SCALES {
        let a = render_at(pal, scale, |p| {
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
        let b = render_at(pal, scale, |p| {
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
fn a_styled_default_marker_tracks_square_and_pill_faces_with_or_without_focus() {
    for (pal, scale) in PALETTES_AND_SCALES {
        for focused in [false, true] {
            let outset = if focused { 5.0 } else { 2.0 };
            let outer = BOX.inset(-outset);
            let top = (outer.y * scale).round() as usize;
            let corner_probe_x = ((outer.x + 4.0) * scale).round() as usize;
            let mut corner_inks = Vec::new();
            for (radius, expected_radius) in [
                (None, button::RADIUS),
                (Some(0.0), 0.0),
                (Some(99.0), BOX.h / 2.0),
            ] {
                let appearance = button::SurfaceStyle {
                    radius,
                    ..Default::default()
                };
                let look = button::Look {
                    focused,
                    ..Default::default()
                };
                let expected = render_at(pal, scale, |p| {
                    button::draw_styled(p, pal, BOX, "", button::Kind::Primary, look, appearance);
                    p.outline(outer, expected_radius + outset, pal.text);
                });
                let actual = render_at(pal, scale, |p| {
                    button::draw_styled(
                        p,
                        pal,
                        BOX,
                        "",
                        button::Kind::Primary,
                        button::Look {
                            default: true,
                            ..look
                        },
                        appearance,
                    );
                });
                assert!(
                    actual.pixels == expected.pixels,
                    "dark={}, scale={scale}, focused={focused}, radius={radius:?}",
                    pal.dark
                );
                let middle = (BOX.cx() * scale).round() as usize;
                assert_eq!(pixel(&actual, middle, top), pal.text);
                corner_inks.push(pixel(&actual, corner_probe_x, top));
            }
            assert_ne!(corner_inks[1], corner_inks[2]);
        }
    }
}

#[test]
fn the_popup_and_dropdown_click_the_painted_row_during_a_reveal() {
    use crate::submenu::Outcome as MenuOutcome;
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            let mut menu = Menu::new(
                vec![Item::new(0, "First"), Item::new(1, "Second")],
                40.0,
                48.0,
                false,
            );
            render_at(pal, scale, |p| {
                menu.draw_in_theme_motion(p, pal, AREA, 0.0, 0.6)
            });
            let second = menu.row_rect(1);
            let (x, y) = (second.cx(), second.y - 2.0);
            assert!(
                menu.row_rect(0).contains(x, y),
                "the probe must land on the first resting row"
            );
            assert!(menu.route_pointer(x, y).over);
            assert!(matches!(menu.click(x, y), MenuOutcome::Chosen(1)));

            // A fully hidden menu cannot choose even a row the keyboard had highlighted.
            render_at(pal, scale, |p| {
                menu.draw_in_theme_motion(p, pal, AREA, 0.0, 0.0)
            });
            assert!(menu.highlight(1));
            assert!(matches!(menu.click(x, y), MenuOutcome::Outside));
            assert!(matches!(menu.click(0.0, 0.0), MenuOutcome::Outside));
            render_at(pal, scale, |p| menu.draw_in(p, pal, AREA));
            assert!(matches!(menu.click(x, y), MenuOutcome::Chosen(0)));

            let mut drop = Dropdown::new([(0, "First"), (1, "Second")], 0);
            drop.open_menu(BOX).unwrap();
            render_at(pal, scale, |p| {
                dropdown::draw_dropdown_menu_styled(p, pal, &mut drop, AREA, 0.0, 0.6)
            });
            let menu = drop.menu().unwrap();
            let second = menu.row_rect(1);
            let (x, y) = (second.cx(), second.y - 2.0);
            assert!(menu.row_rect(0).contains(x, y));
            assert!(drop.route_pointer(x, y).over);
            assert!(matches!(drop.press(BOX, x, y), dropdown::Outcome::Redraw));
            assert!(matches!(
                drop.release(BOX, x, y),
                dropdown::Outcome::Changed(1)
            ));
        }
    }
}

#[test]
fn an_invisible_dropdown_dismisses_on_press_without_changing_the_choice() {
    for beneath_list in [false, true] {
        let mut drop = Dropdown::new([(0, "First"), (1, "Second")], 0);
        drop.open_menu(BOX).unwrap();
        render(&LIGHT, |p| {
            dropdown::draw_dropdown_menu_styled(p, &LIGHT, &mut drop, AREA, 0.0, 0.0)
        });
        let row = drop.menu().unwrap().row_rect(1);
        let (x, y) = if beneath_list {
            (row.cx(), row.cy())
        } else {
            (BOX.cx(), BOX.cy())
        };
        assert!(!drop.route_pointer(x, y).over);
        assert!(matches!(drop.press(BOX, x, y), dropdown::Outcome::Closed));
        assert!(matches!(drop.release(BOX, x, y), dropdown::Outcome::Unused));
        assert!(!drop.is_open());
        assert_eq!(drop.selected(), Some(0));
    }
}

#[test]
fn disabled_selected_chips_and_pill_tabs_use_the_full_highlight_pair_in_high_contrast() {
    use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};

    let draw = |pal: &Palette, scale, high_contrast, disabled| {
        render_at(pal, scale, |p| {
            chip::draw_choice(
                p,
                pal,
                BOX,
                "Selected",
                ChoiceLook {
                    disabled,
                    high_contrast,
                    ..Default::default()
                },
                chip::ChoiceStyle {
                    selected: true,
                    ..Default::default()
                },
            );
            segments::draw_tabs_styled(
                p,
                pal,
                Rect { y: 72.0, ..ROW },
                &[Segment::new("Selected").with_count(24).disabled(disabled)],
                UnderlineState {
                    selected: Some(0),
                    ..Default::default()
                },
                TabStyle {
                    shape: TabShape::Pills,
                    high_contrast,
                    ..Default::default()
                },
                None,
            );
        })
    };
    let system_like = Palette {
        accent: [0, 32, 80],
        on_accent: [255, 230, 130],
        ..LIGHT
    };
    for scale in [1.0, 1.5] {
        for (pal, flag) in [
            (&HIGH_CONTRAST_LIGHT, false),
            (&HIGH_CONTRAST_DARK, false),
            (&system_like, true),
        ] {
            let enabled = draw(pal, scale, flag, false);
            let disabled = draw(pal, scale, flag, true);
            assert!(
                disabled.pixels == enabled.pixels,
                "scale {scale}, palette {pal:?}"
            );
            for y in [BOX.y, 72.0] {
                assert!(
                    ((y * scale) as usize..((y + BOX.h) * scale) as usize).any(|y| {
                        (0..disabled.width as usize)
                            .any(|x| pixel(&disabled, x, y) == pal.on_accent)
                    })
                );
            }
        }
        assert!(
            draw(&LIGHT, scale, false, true).pixels != draw(&LIGHT, scale, false, false).pixels
        );
    }
}

#[test]
fn pill_tab_depth_paints_past_the_row_inside_its_reported_damage() {
    let row = Rect::new(20.0, 36.0, 270.0, 42.0);
    let tabs = [Segment::from("Layers").with_count(12)];
    let state = UnderlineState {
        selected: Some(0),
        hovered: Some(0),
        ..Default::default()
    };
    let style = TabStyle {
        shape: TabShape::Pills,
        finish: Finish::SoftDepth,
        press: PressStyle::LiftAndSink,
        motion: MotionStyle::Subtle,
        ..Default::default()
    };
    let damage = segments::styled_tabs_damage(row, style);
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            let draw = |style, clip| {
                render_at(pal, scale, |p| {
                    let hit = segments::underline_rects(p, row, &tabs);
                    if clip {
                        p.clip(damage);
                    }
                    assert_eq!(
                        segments::draw_tabs_styled(p, pal, row, &tabs, state, style, None),
                        hit
                    );
                })
            };
            let soft = draw(style, false);
            assert!(soft.pixels == draw(style, true).pixels);
            let flat = draw(
                TabStyle {
                    finish: Finish::Flat,
                    ..style
                },
                false,
            );
            let y = ((row.bottom() + 1.0) * scale) as usize;
            let outside = (0..soft.width as usize).any(|x| pixel(&soft, x, y) != pal.page);
            assert!(outside, "missing shadow outside the row at scale {scale}");
            assert!((0..flat.width as usize).all(|x| pixel(&flat, x, y) == pal.page));
        }
    }
}

#[test]
fn a_disabled_chip_keeps_selection_and_dims_only_its_label() {
    let selected = chip::ChoiceStyle {
        selected: true,
        ..Default::default()
    };
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            let draw = |look, style| {
                render_at(pal, scale, |p| {
                    chip::draw_choice(p, pal, BOX, "Selected", look, style);
                })
            };
            let disabled = ChoiceLook {
                disabled: true,
                ..Default::default()
            };
            let selected_disabled = draw(disabled, selected);
            let selected_enabled = draw(ChoiceLook::default(), selected);
            let unselected = draw(disabled, chip::ChoiceStyle::default());
            let (x, y) = (
                (BOX.cx() * scale) as usize,
                ((BOX.y + 3.0) * scale) as usize,
            );
            assert_eq!(pixel(&selected_disabled, x, y), pal.accent);
            assert_ne!(pixel(&unselected, x, y), pal.accent);
            assert!(selected_disabled.pixels != selected_enabled.pixels);
            let pointer = ChoiceLook {
                hovered: true,
                pressed: true,
                focused: true,
                ..disabled
            };
            let animated = chip::ChoiceStyle {
                finish: Finish::SoftDepth,
                feedback: Some(PressStyle::LiftAndSink.pose(
                    State::Hovered,
                    MotionStyle::Lively,
                    false,
                )),
                ..selected
            };
            assert!(draw(pointer, animated).pixels == selected_disabled.pixels);
        }
    }
}

#[test]
fn selectable_chips_have_distinct_corners_and_tabs_share_the_same_hits() {
    for (pal, scale) in PALETTES_AND_SCALES {
        let at = |bmp: &Bitmap, x, y| {
            pixel(
                bmp,
                (x as f32 * scale) as usize,
                (y as f32 * scale) as usize,
            )
        };
        let chip_pixels = |shape| {
            render_at(pal, scale, |p| {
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
        assert_eq!(at(&pill, 40, 32), pal.page);
        assert_eq!(at(&square, 40, 32), pal.accent);
        assert_eq!(at(&pill, 90, 46), pal.accent);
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
            render_at(pal, scale, |p| {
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
    for (pal, scale) in PALETTES_AND_SCALES {
        let at = |bmp: &Bitmap, x, y| {
            pixel(
                bmp,
                (x as f32 * scale) as usize,
                (y as f32 * scale) as usize,
            )
        };
        let frame = |style, focused| {
            render_at(pal, scale, |p| {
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
        assert_eq!(at(&outlined, 90, 44), pal.field);
        assert_eq!(at(&soft, 90, 44), pal.hover);
        let outlined = frame(field::FrameStyle::Outlined(4.0), true);
        let soft = frame(field::FrameStyle::SoftFilled(4.0), true);
        assert_eq!(at(&outlined, 90, 32), pal.accent);
        assert_ne!(at(&outlined, 90, 30), pal.page);
        assert_eq!(at(&soft, 90, 30), pal.accent);
        assert_eq!(at(&soft, 90, 29), pal.page);
        let choice = Dropdown::new([(0, "Choose")], 0);
        let drop = render_at(pal, scale, |p| {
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
        assert_eq!(at(&drop, 90, 32), at(&outlined, 90, 32));
        assert_ne!(drop.pixels, outlined.pixels);
    }
}

#[test]
fn the_stroked_tick_draws_and_the_white_knob_slides_under_the_frame_clock() {
    for (pal, scale) in PALETTES_AND_SCALES {
        let at = |bmp: &Bitmap, x, y| {
            pixel(
                bmp,
                (x as f32 * scale) as usize,
                (y as f32 * scale) as usize,
            )
        };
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
            let bmp = render_at(pal, scale, |p| {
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
        assert_eq!(at(&on, 44, 38), pal.page);
        assert_eq!(at(&on, 127, 47), [255; 3]);
        assert_eq!(at(&off, 110, 47), [255; 3]);
        assert_ne!(at(&on, 110, 47), [255; 3]);
        let (mixed, more) = frame(0, checkbox::State::Mixed, true);
        assert!(!more && mixed.pixels != on.pixels && mixed.pixels != off.pixels);
    }
}

#[test]
fn a_menu_reveal_keeps_its_resting_hits_and_resets_the_painter_transform() {
    for (pal, scale) in PALETTES_AND_SCALES {
        let mut menu = Menu::new(
            vec![Item::new(0, "Rename"), Item::new(1, "Details")],
            55.0,
            58.0,
            false,
        );
        let rest = render_at(pal, scale, |p| menu.draw_in(p, pal, AREA));
        let bounds = menu.rect();
        let exact = render_at(pal, scale, |p| {
            menu.draw_in_theme_motion(p, pal, AREA, 1.0, 1.0)
        });
        assert_eq!(rest.pixels, exact.pixels);
        let blank = render_at(pal, scale, |p| {
            menu.draw_in_theme_motion(p, pal, AREA, 0.0, 0.0)
        });
        let partial = render_at(pal, scale, |p| {
            menu.draw_in_theme_motion(p, pal, AREA, 0.0, 0.5);
            assert_eq!(p.scale, scale);
            assert_eq!(p.origin(), (0, 0));
        });
        let a = (
            (bounds.cx() * scale) as usize,
            ((bounds.y - 2.0) * scale) as usize,
        );
        assert_ne!(pixel(&partial, a.0, a.1), pixel(&blank, a.0, a.1));
        assert_eq!(menu.rect(), bounds);
        assert_ne!(rest.pixels, partial.pixels);
        assert!(
            menu.theme_motion_bounds()
                .contains(bounds.x, bounds.y - 5.0)
        );
        let mut drop = Dropdown::new([(0, "Rename"), (1, "Details")], 0);
        let closed = render_at(pal, scale, |p| {
            dropdown::draw_dropdown_menu_styled(p, pal, &mut drop, AREA, 1.0, 1.0)
        });
        assert_eq!(closed.pixels, blank.pixels);
        drop.open_menu(BOX);
        let open = render_at(pal, scale, |p| {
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
            let mut bmp = Bitmap::new((760.0 * scale) as u32, (714.0 * scale) as u32);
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
    heading(p, pal, 24.0, 638.0, "Default button outlines");
    for (col, (label, radius, focused)) in [
        ("Square", 0.0, false),
        ("Square · Focus", 0.0, true),
        ("Pill", 99.0, false),
        ("Pill · Focus", 99.0, true),
    ]
    .into_iter()
    .enumerate()
    {
        button::draw_styled(
            p,
            pal,
            Rect::new(24.0 + col as f32 * 164.0, 655.0, 140.0, 32.0),
            label,
            Kind::Primary,
            button::Look {
                focused,
                default: true,
                ..Default::default()
            },
            SurfaceStyle {
                radius: Some(radius),
                ..Default::default()
            },
        );
    }
}
