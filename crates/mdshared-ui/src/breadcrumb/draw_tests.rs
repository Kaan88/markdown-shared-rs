//! Pixel-level drawing tests, accessibility (`a11y`) tests, and the `#[ignore]`d visual specimen
//! sheet for [`PathBar`] (H4, M4, M7, M8, L2, L3).

use mdshared_text::Bitmap;

use crate::gfx::{Face, Gfx, Painter, Rect, Rgb};
use crate::glyph;
use crate::menu::Item;
use crate::theme;
use crate::tokens::{self, Sizes};

use super::{
    Completion, DrawLook, ExtraRow, FocusTarget, HEIGHT, Overflow, PathBar, Segment, Separator,
    draw_pathbar, draw_pathbar_popup,
};

fn local_bar() -> PathBar<String> {
    PathBar::new()
        .with_segments([
            Segment::new("C:\\", "C:\\".to_string()).with_icon(glyph::DRIVE),
            Segment::new("Users", "C:\\Users".to_string()),
            Segment::new("kaan", "C:\\Users\\kaan".to_string()),
            Segment::new("Projects", "C:\\Users\\kaan\\Projects".to_string()),
            Segment::new("mdfile", "C:\\Users\\kaan\\Projects\\mdfile".to_string()),
        ])
        .with_edit_text("C:\\Users\\kaan\\Projects\\mdfile")
}

fn remote_bar() -> PathBar<String> {
    PathBar::new()
        .with_segments([
            Segment::new("sftp://prod", "sftp://prod/".to_string()).with_icon(glyph::GLOBE),
            Segment::new("srv", "sftp://prod/srv".to_string()),
            Segment::new("www", "sftp://prod/srv/www".to_string()),
            Segment::new("releases", "sftp://prod/srv/www/releases".to_string()),
            Segment::new(
                "2026-04",
                "sftp://prod/srv/www/releases/2026-04".to_string(),
            ),
        ])
        .with_separator(Separator::Slash)
        .with_overflow(Overflow::Scroll)
        .with_up(true)
        .with_star(true)
}

fn pixel_rgb(bmp: &Bitmap, x: u32, y: u32) -> Rgb {
    let i = ((y * bmp.width + x) * 4) as usize;
    [bmp.pixels[i + 2], bmp.pixels[i + 1], bmp.pixels[i]]
}

fn count_diff_pixels(a: &Bitmap, b: &Bitmap, r: Rect) -> usize {
    let x0 = (r.x.floor().max(0.0) as u32).min(a.width);
    let y0 = (r.y.floor().max(0.0) as u32).min(a.height);
    let x1 = (r.right().ceil().max(0.0) as u32).min(a.width);
    let y1 = (r.bottom().ceil().max(0.0) as u32).min(a.height);
    let mut n = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            if pixel_rgb(a, x, y) != pixel_rgb(b, x, y) {
                n += 1;
            }
        }
    }
    n
}

fn count_matching_color(bmp: &Bitmap, r: Rect, target: Rgb, tol: i16) -> usize {
    let x0 = (r.x.floor().max(0.0) as u32).min(bmp.width);
    let y0 = (r.y.floor().max(0.0) as u32).min(bmp.height);
    let x1 = (r.right().ceil().max(0.0) as u32).min(bmp.width);
    let y1 = (r.bottom().ceil().max(0.0) as u32).min(bmp.height);
    let mut n = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            let c = pixel_rgb(bmp, x, y);
            if (c[0] as i16 - target[0] as i16).abs() <= tol
                && (c[1] as i16 - target[1] as i16).abs() <= tol
                && (c[2] as i16 - target[2] as i16).abs() <= tol
            {
                n += 1;
            }
        }
    }
    n
}

fn count_non_color(bmp: &Bitmap, r: Rect, bg: Rgb) -> usize {
    let x0 = (r.x.floor().max(0.0) as u32).min(bmp.width);
    let y0 = (r.y.floor().max(0.0) as u32).min(bmp.height);
    let x1 = (r.right().ceil().max(0.0) as u32).min(bmp.width);
    let y1 = (r.bottom().ceil().max(0.0) as u32).min(bmp.height);
    let mut n = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            if pixel_rgb(bmp, x, y) != bg {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn hover_drop_target_star_and_error_produce_expected_palette_pixels() {
    let mut gfx = Gfx::new();
    let pal = theme::LIGHT;
    let area = Rect::new(8.0, 8.0, 560.0, HEIGHT);

    // 1. Resting vs hovered segment -> pal.hover fills inside hovered segment rect.
    let mut rest = local_bar();
    let mut bmp_rest = Bitmap::new(600, 60);
    let layout = {
        let mut p = Painter::new(&mut bmp_rest, &mut gfx, 1.0);
        p.bmp.clear(pal.page);
        let l = rest.layout(&mut p, area);
        draw_pathbar(&mut p, &pal, &l, &mut rest, DrawLook::default(), false);
        l
    };
    let seg1 = layout.segment_rect(1).unwrap();

    let mut hovered = local_bar();
    hovered.pointer_move(&layout, seg1.cx(), seg1.cy());
    let mut bmp_hover = Bitmap::new(600, 60);
    {
        let mut p = Painter::new(&mut bmp_hover, &mut gfx, 1.0);
        p.bmp.clear(pal.page);
        draw_pathbar(
            &mut p,
            &pal,
            &layout,
            &mut hovered,
            DrawLook::default(),
            false,
        );
    }
    assert!(
        count_matching_color(&bmp_hover, seg1, pal.hover, 2) > 50,
        "hovered segment should paint pal.hover inside its rect"
    );
    assert!(count_diff_pixels(&bmp_rest, &bmp_hover, seg1) > 50);

    // 2. Drop target highlights segment 2 with accent border/fill.
    let seg2 = layout.segment_rect(2).unwrap();
    let mut bmp_drop = Bitmap::new(600, 60);
    {
        let mut p = Painter::new(&mut bmp_drop, &mut gfx, 1.0);
        p.bmp.clear(pal.page);
        draw_pathbar(
            &mut p,
            &pal,
            &layout,
            &mut rest,
            DrawLook {
                drop_target: Some(2),
                ..Default::default()
            },
            false,
        );
    }
    assert!(
        count_matching_color(&bmp_drop, seg2, pal.accent, 6) > 12,
        "drop target segment should paint pal.accent border pixels"
    );
    assert!(count_diff_pixels(&bmp_rest, &bmp_drop, seg2) > 40);

    // 3. Starred vs unstarred paints accent pixels inside star_rect.
    let mut unstarred = remote_bar();
    let mut starred = remote_bar().with_starred(true);
    let mut bmp_u = Bitmap::new(600, 60);
    let mut bmp_s = Bitmap::new(600, 60);
    let star_rect = {
        let mut p = Painter::new(&mut bmp_u, &mut gfx, 1.0);
        p.bmp.clear(pal.page);
        let l = unstarred.layout(&mut p, area);
        draw_pathbar(&mut p, &pal, &l, &mut unstarred, DrawLook::default(), false);
        l.star_rect().unwrap()
    };
    {
        let mut p = Painter::new(&mut bmp_s, &mut gfx, 1.0);
        p.bmp.clear(pal.page);
        let l = starred.layout(&mut p, area);
        draw_pathbar(&mut p, &pal, &l, &mut starred, DrawLook::default(), false);
    }
    assert_eq!(count_matching_color(&bmp_u, star_rect, pal.accent, 4), 0);
    assert!(
        count_matching_color(&bmp_s, star_rect, pal.accent, 4) > 20,
        "starred icon must fill with pal.accent"
    );

    // 4. Error message paints inside message_rect and tints frame border with error ink.
    let mut err_bar = local_bar();
    err_bar.begin_edit();
    err_bar.set_error("No such folder");
    let mut bmp_err = Bitmap::new(600, 80);
    let msg_rect = {
        let mut p = Painter::new(&mut bmp_err, &mut gfx, 1.0);
        p.bmp.clear(pal.page);
        let l = err_bar.layout(&mut p, area);
        draw_pathbar(&mut p, &pal, &l, &mut err_bar, DrawLook::default(), true);
        l.message_rect().expect("message_rect present")
    };
    assert!(count_non_color(&bmp_err, msg_rect, pal.page) > 40);
}

// H4 pixel check: with fit_content(true), remaining_rect stays untouched pal.page background.
#[test]
fn fit_content_leaves_remaining_rect_pixels_completely_untouched() {
    let mut gfx = Gfx::new();
    let pal = theme::LIGHT;
    let mut bar = local_bar()
        .with_up(true)
        .with_star(true)
        .with_fit_content(true);
    let area = Rect::new(8.0, 8.0, 740.0, HEIGHT);
    let mut bmp = Bitmap::new(760, 56);
    let layout = {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.bmp.clear(pal.page);
        let l = bar.layout(&mut p, area);
        draw_pathbar(&mut p, &pal, &l, &mut bar, DrawLook::default(), false);
        l
    };
    let rem = layout.remaining_rect();
    assert!(rem.w > 80.0);
    // Inset 1 px left to avoid any 1px anti-aliased fringe from the right frame border.
    let clean_rem = Rect::new(rem.x + 1.0, rem.y, (rem.w - 1.0).max(0.0), rem.h);
    assert_eq!(
        count_non_color(&bmp, clean_rem, pal.page),
        0,
        "remaining_rect must not contain any painted bar pixels"
    );
}

// M8 pixel check: scroll indicators draw visible pixels in LIGHT, DARK, HC light and HC dark.
#[test]
fn scroll_indicators_render_visible_pixels_in_standard_and_high_contrast_themes() {
    let mut gfx = Gfx::new();
    let area = Rect::new(8.0, 8.0, 260.0, HEIGHT);

    for (name, pal, hc) in [
        ("light", theme::LIGHT, false),
        ("dark", theme::DARK, false),
        ("hc_light", tokens::HIGH_CONTRAST_LIGHT, true),
        ("hc_dark", tokens::HIGH_CONTRAST_DARK, true),
    ] {
        let mut bar = remote_bar();
        let mut bmp = Bitmap::new(300, 56);
        let (sl, sr) = {
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            p.bmp.clear(pal.page);
            let l0 = bar.layout(&mut p, area);
            // Pan slightly left so BOTH leading and trailing indicators are active.
            let view = l0.scroll_view_rect();
            bar.wheel(&l0, view.cx(), view.cy(), 0.0, 48.0);
            let l = bar.layout(&mut p, area);
            draw_pathbar(
                &mut p,
                &pal,
                &l,
                &mut bar,
                DrawLook {
                    high_contrast: hc,
                    ..Default::default()
                },
                false,
            );
            (
                l.scroll_left_rect().expect("scroll_left_rect"),
                l.scroll_right_rect().expect("scroll_right_rect"),
            )
        };
        assert!(
            count_non_color(&bmp, sl, pal.field) >= 12,
            "{name}: leading scroll indicator must paint visible divider + chevron pixels"
        );
        assert!(
            count_non_color(&bmp, sr, pal.field) >= 12,
            "{name}: trailing scroll indicator must paint visible divider + chevron pixels"
        );
    }
}

// L2 pixel check: changing PathBar::sizes changes rendered pixels inside segments.
#[test]
fn larger_sizes_produces_visibly_different_rendered_pixels() {
    let mut gfx = Gfx::new();
    let pal = theme::LIGHT;
    let area = Rect::new(8.0, 8.0, 620.0, HEIGHT);

    let mut small = local_bar().with_sizes(Sizes::DEFAULT);
    let mut large = local_bar().with_sizes(Sizes::DEFAULT.scaled(1.35));

    let mut bmp_small = Bitmap::new(640, 56);
    let mut bmp_large = Bitmap::new(640, 56);
    {
        let mut p = Painter::new(&mut bmp_small, &mut gfx, 1.0);
        p.bmp.clear(pal.page);
        let l = small.layout(&mut p, area);
        draw_pathbar(&mut p, &pal, &l, &mut small, DrawLook::default(), false);
    }
    {
        let mut p = Painter::new(&mut bmp_large, &mut gfx, 1.0);
        p.bmp.clear(pal.page);
        let l = large.layout(&mut p, area);
        draw_pathbar(&mut p, &pal, &l, &mut large, DrawLook::default(), false);
    }
    assert!(count_diff_pixels(&bmp_small, &bmp_large, area) > 200);
}

#[cfg(feature = "a11y")]
mod a11y_tests {
    use mdshared_text::Bitmap;

    use crate::a11y::{self, Tree};
    use crate::gfx::{Gfx, Painter, Rect};
    use crate::keys::Mods;
    use crate::menu::Item;
    use crate::theme;

    use super::{local_bar, remote_bar};
    use crate::breadcrumb::{A11yTarget, Completion, FocusTarget, HEIGHT, draw_pathbar_popup};

    fn approx_measure(_index: usize, label: &str, _is_last: bool) -> f32 {
        label.chars().count() as f32 * 8.0
    }

    fn finish_tree(
        tree: &mut Tree,
        nodes: crate::breadcrumb::PathBarNodes,
    ) -> accesskit::TreeUpdate {
        let mut kids = vec![nodes.bar];
        if let Some(p) = nodes.popup {
            kids.push(p.popup);
        }
        tree.add(tree.root(), a11y::window("Test", 1.0, kids));
        tree.end(nodes.focus)
    }

    // L3: Collapsed bar children are emitted in exact visual left-to-right order (Segment0,
    // Chevron0, Overflow, trailing segments..., Star), NOT Overflow before Segment0.
    #[test]
    fn a11y_children_follow_visual_left_to_right_order_when_collapsed() {
        let bar = local_bar().with_up(true).with_star(true);
        let narrow = bar.layout_with(Rect::new(0.0, 0.0, 290.0, HEIGHT), approx_measure);
        assert!(narrow.overflow_rect().is_some());
        assert!(narrow.segment_rect(0).is_some());

        let mut tree = Tree::new(a11y::id("Root"));
        tree.begin();
        let nodes = bar.a11y(&mut tree, &narrow, "Address", "Path");
        let update = finish_tree(&mut tree, nodes);
        let bar_node = update
            .nodes
            .iter()
            .find(|(id, _)| *id == nodes.bar)
            .map(|(_, n)| n)
            .expect("bar node");
        let kids = bar_node.children();

        let targets: Vec<A11yTarget> = kids
            .iter()
            .filter_map(|&cid| bar.a11y_target(&narrow, "Path", cid))
            .collect();
        assert_eq!(targets[0], A11yTarget::Up);
        assert_eq!(targets[1], A11yTarget::Segment(0));
        assert_eq!(targets[2], A11yTarget::Chevron(0));
        assert_eq!(targets[3], A11yTarget::Overflow);
        assert_eq!(*targets.last().unwrap(), A11yTarget::Star);
    }

    // M4: Collapsed focused segment focuses Overflow in a11y, and vanished chevron popup is omitted.
    #[test]
    fn a11y_reconciles_collapsed_focus_and_omits_vanished_chevron_popup() {
        let mut bar = local_bar();
        let wide = bar.layout_with(Rect::new(0.0, 0.0, 680.0, HEIGHT), approx_measure);
        let narrow = bar.layout_with(Rect::new(0.0, 0.0, 240.0, HEIGHT), approx_measure);
        assert!(narrow.hidden_segments().contains(&2));

        let ch2 = wide.chevron_rect(2).unwrap();
        let req = match bar.press(&wide, ch2.cx(), ch2.cy()) {
            crate::breadcrumb::Outcome::Event(crate::breadcrumb::Event::ChevronOpened(_, r)) => r,
            other => panic!("expected ChevronOpened, got {other:?}"),
        };
        assert!(bar.set_menu_items(&wide, req, vec![Item::new("sub".into(), "sub")]));
        bar.set_focused_item(Some(FocusTarget::Segment(2)));

        let mut tree = Tree::new(a11y::id("Root"));
        tree.begin();
        let nodes = bar.a11y(&mut tree, &narrow, "Address", "Path");
        assert!(
            nodes.popup.is_none(),
            "chevron popup for collapsed segment 2 must be omitted from a11y"
        );
        assert_eq!(
            nodes.focus,
            a11y::id("PathOverflow"),
            "focus on collapsed segment must map to Overflow in a11y"
        );
    }

    // M7: Open FieldInput context menu is exposed via a11y::cascade with precedence over the
    // completion popup, and a11y_target maps its rows to EditMenuRow.
    #[test]
    fn a11y_exposes_field_edit_menu_with_precedence_over_completions() {
        let mut gfx = Gfx::new();
        let mut bar = local_bar();
        let area = Rect::new(0.0, 0.0, 500.0, HEIGHT);

        bar.begin_edit();
        let layout = bar.layout_with(area, approx_measure);
        let req = bar.completion_request().unwrap();
        assert!(bar.set_completions(req, vec![Completion::new("C:\\Users")]));
        assert!(bar.is_completion_open());

        assert_eq!(
            bar.edit_menu_key(&layout, &mut gfx, 1.0, Mods::default(), false),
            crate::breadcrumb::Outcome::Redraw
        );
        {
            let mut bmp = Bitmap::new(600, 300);
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            draw_pathbar_popup(
                &mut p,
                &theme::LIGHT,
                &layout,
                &mut bar,
                Rect::new(0.0, 0.0, 600.0, 300.0),
            );
        }

        let mut tree = Tree::new(a11y::id("Root"));
        tree.begin();
        let nodes = bar.a11y(&mut tree, &layout, "Address", "Path");
        let popup = nodes.popup.expect("edit menu cascade popup in a11y");
        assert_eq!(popup.popup, a11y::id("PathEditMenu"));

        let update = finish_tree(&mut tree, nodes);
        let menu_node = update
            .nodes
            .iter()
            .find(|(id, _)| *id == popup.popup)
            .map(|(_, n)| n)
            .expect("edit menu node");
        assert!(!menu_node.children().is_empty());
        let first_row = menu_node.children()[0];
        assert_eq!(
            bar.a11y_target(&layout, "Path", first_row),
            Some(A11yTarget::EditMenuRow { level: 0, row: 0 })
        );
        assert_eq!(
            bar.a11y_target(&layout, "Path", a11y::id("PathField")),
            Some(A11yTarget::Field)
        );
    }

    // M8: ScrollLeft and ScrollRight buttons are exposed in a11y and resolve via a11y_target.
    #[test]
    fn a11y_exposes_scroll_indicator_buttons() {
        let mut bar = remote_bar();
        let area = Rect::new(0.0, 0.0, 260.0, HEIGHT);
        let l0 = bar.layout_with(area, approx_measure);
        let view = l0.scroll_view_rect();
        bar.wheel(&l0, view.cx(), view.cy(), 0.0, 48.0);
        let l = bar.layout_with(area, approx_measure);

        let mut tree = Tree::new(a11y::id("Root"));
        tree.begin();
        let nodes = bar.a11y(&mut tree, &l, "Remote path", "Rem");
        let _ = finish_tree(&mut tree, nodes);
        assert_eq!(
            bar.a11y_target(&l, "Rem", a11y::id("RemScrollLeft")),
            Some(A11yTarget::ScrollLeft)
        );
        assert_eq!(
            bar.a11y_target(&l, "Rem", a11y::id("RemScrollRight")),
            Some(A11yTarget::ScrollRight)
        );
    }

    // Round 2 M4: Direct checked activation via activate_a11y for chevron menu rows, overflow
    // menu rows, completion suggestions, extra row, scroll buttons, and edit menu rows.
    #[test]
    fn a11y_activate_dispatches_menu_rows_completions_extra_row_and_edit_menu_rows() {
        let mut gfx = Gfx::new();
        let mut bar = local_bar();
        let area = Rect::new(0.0, 0.0, 560.0, HEIGHT);
        let layout = bar.layout_with(area, approx_measure);

        // 1. Chevron MenuRow activation + disabled/out-of-bounds rejection.
        let req = match bar.activate_a11y(&layout, A11yTarget::Chevron(0)) {
            crate::breadcrumb::Outcome::Event(crate::breadcrumb::Event::ChevronOpened(_, r)) => r,
            other => panic!("expected ChevronOpened, got {other:?}"),
        };
        assert_eq!(
            bar.activate_a11y(&layout, A11yTarget::MenuRow(0)),
            crate::breadcrumb::Outcome::Unused,
            "disabled Loading placeholder row must not activate"
        );
        assert!(bar.set_menu_items(&layout, req, vec![Item::new("Users".into(), "Users")]));
        assert_eq!(
            bar.activate_a11y(&layout, A11yTarget::MenuRow(9)),
            crate::breadcrumb::Outcome::Unused,
            "out-of-bounds row must be rejected"
        );
        assert_eq!(
            bar.activate_a11y(&layout, A11yTarget::MenuRow(0)),
            crate::breadcrumb::Outcome::Event(crate::breadcrumb::Event::MenuItemChosen(
                "C:\\".into(),
                "Users".into()
            ))
        );

        // 2. Completion MenuRow and ExtraRow activation.
        bar.begin_edit_with("C:\\Pr");
        let edit_l = bar.layout_with(area, approx_measure);
        let c_req = bar.completion_request().unwrap();
        assert!(bar.set_completions(c_req, vec![Completion::new("C:\\Projects")]));
        bar.set_extra_row(Some(
            crate::breadcrumb::ExtraRow::new("Search for 'Pr'").with_value("Pr"),
        ));
        assert_eq!(
            bar.activate_a11y(&edit_l, A11yTarget::MenuRow(1)),
            crate::breadcrumb::Outcome::Event(crate::breadcrumb::Event::ExtraRowActivated(
                "Pr".into()
            ))
        );
        bar.begin_edit_with("C:\\Pr");
        let c_req2 = bar.completion_request().unwrap();
        assert!(bar.set_completions(c_req2, vec![Completion::new("C:\\Projects")]));
        assert_eq!(
            bar.activate_a11y(&edit_l, A11yTarget::MenuRow(0)),
            crate::breadcrumb::Outcome::Event(crate::breadcrumb::Event::Submitted(
                "C:\\Projects".into()
            ))
        );

        // 3. EditMenuRow activation (Select All in FieldInput context menu).
        bar.begin_edit_with("C:\\Draft");
        bar.key(
            &edit_l,
            &crate::keys::KeyName::End,
            Mods::default(),
            None,
            false,
        );
        assert!(!bar.field().has_selection());
        assert_eq!(
            bar.edit_menu_key(&edit_l, &mut gfx, 1.0, Mods::default(), false),
            crate::breadcrumb::Outcome::Redraw
        );
        let select_all_row = bar
            .field_input()
            .menu()
            .and_then(|c| c.menu(0))
            .and_then(|m| {
                m.items
                    .iter()
                    .position(|it| it.id == crate::textfield::ContextAction::SelectAll)
            })
            .expect("SelectAll row");
        assert_eq!(
            bar.activate_a11y(
                &edit_l,
                A11yTarget::EditMenuRow {
                    level: 0,
                    row: select_all_row
                }
            ),
            crate::breadcrumb::Outcome::Redraw
        );
        assert!(!bar.field_input().menu_open());
        assert_eq!(bar.field().selected_text(), "C:\\Draft");
    }

    // Round 2 H2 + M1 in a11y: a11y focus agrees with reconciled visible scroll focus, and
    // omits an overflow popup whose hidden range changed after resize.
    #[test]
    fn a11y_matches_visible_scroll_focus_and_omits_stale_overflow_menu_after_resize() {
        let mut rbar = remote_bar();
        let area = Rect::new(0.0, 0.0, 220.0, HEIGHT);
        let l_end = rbar.layout_with(area, approx_measure);
        rbar.set_focused_item(Some(FocusTarget::Segment(4)));
        let view = l_end.scroll_view_rect();
        rbar.wheel(&l_end, view.cx(), view.cy(), 0.0, 5000.0);
        let l_start = rbar.layout_with(area, approx_measure);
        assert!(l_start.segment_rect(4).is_none());

        let mut tree = Tree::new(a11y::id("Root"));
        tree.begin();
        let nodes = rbar.a11y(&mut tree, &l_start, "Remote", "Rem");
        let focused_target = rbar.a11y_target(&l_start, "Rem", nodes.focus);
        assert!(
            matches!(focused_target, Some(A11yTarget::Segment(i)) if l_start.segment_rect(i).is_some()),
            "a11y focus must match a visible segment, got {focused_target:?}"
        );

        // M1: Overflow menu omitted from a11y when hidden range changed.
        let mut bar = local_bar();
        let l1 = bar.layout_with(Rect::new(0.0, 0.0, 360.0, HEIGHT), approx_measure);
        let l2 = bar.layout_with(Rect::new(0.0, 0.0, 170.0, HEIGHT), approx_measure);
        assert_ne!(l1.hidden_segments(), l2.hidden_segments());
        let ov = l1.overflow_rect().unwrap();
        bar.press(&l1, ov.cx(), ov.cy());
        let mut tree2 = Tree::new(a11y::id("Root"));
        tree2.begin();
        let nodes2 = bar.a11y(&mut tree2, &l2, "Address", "Path");
        assert!(
            nodes2.popup.is_none(),
            "stale overflow menu with changed hidden range must be omitted from a11y"
        );
    }

    // Round 3 M2: activate_a11y for Star and Up respects open chevron menu AND open FieldInput
    // edit menu precedence (dismisses popup, never toggles Star or emits UpPressed).
    #[test]
    fn a11y_activate_star_and_up_respects_chevron_and_edit_menu_precedence() {
        let mut gfx = Gfx::new();
        let mut bar = local_bar().with_up(true).with_star(true);
        let area = Rect::new(0.0, 0.0, 680.0, HEIGHT);
        let layout = bar.layout_with(area, approx_measure);
        let ch0 = layout.chevron_rect(0).unwrap();

        // With chevron menu open: activate_a11y(Star) dismisses menu, does NOT toggle Star.
        bar.press(&layout, ch0.cx(), ch0.cy());
        assert!(bar.is_popup_open());
        assert_eq!(
            bar.activate_a11y(&layout, A11yTarget::Star),
            crate::breadcrumb::Outcome::Redraw
        );
        assert!(!bar.is_popup_open());
        assert!(!bar.is_starred());

        // With chevron menu open: activate_a11y(Up) dismisses menu, does NOT emit UpPressed.
        bar.press(&layout, ch0.cx(), ch0.cy());
        assert_eq!(
            bar.activate_a11y(&layout, A11yTarget::Up),
            crate::breadcrumb::Outcome::Redraw
        );
        assert!(!bar.is_popup_open());

        // With FieldInput edit menu open: activate_a11y(Star / Up) dismisses edit menu only.
        bar.begin_edit();
        let edit_l = bar.layout_with(area, approx_measure);
        assert_eq!(
            bar.edit_menu_key(&edit_l, &mut gfx, 1.0, Mods::default(), false),
            crate::breadcrumb::Outcome::Redraw
        );
        assert!(bar.field_input().menu_open());
        assert_eq!(
            bar.activate_a11y(&edit_l, A11yTarget::Star),
            crate::breadcrumb::Outcome::Redraw
        );
        assert!(!bar.field_input().menu_open());
        assert!(!bar.is_starred());

        assert_eq!(
            bar.edit_menu_key(&edit_l, &mut gfx, 1.0, Mods::default(), false),
            crate::breadcrumb::Outcome::Redraw
        );
        assert_eq!(
            bar.activate_a11y(&edit_l, A11yTarget::Up),
            crate::breadcrumb::Outcome::Redraw
        );
        assert!(!bar.field_input().menu_open());
        assert!(bar.is_editing());
    }
}

/// Visual specimen sheet for a person to judge: renders light and dark themes at scale 1.0 and
/// 1.5 showing mdfile's breadcrumb bar (wide, collapsed with overflow menu, open chevron menu,
/// drop target, edit mode with completions + extra row + error) and Inbound's bar (Up + Scroll
/// with explicit leading overflow indicator + Star + adjacent filter box using `fit_content`).
///
/// Run with: `cargo test -p mdshared-ui --lib breadcrumb_sheet -- --ignored`
#[test]
#[ignore]
fn breadcrumb_sheet() {
    use std::path::PathBuf;

    let out_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out_dir).expect("create target/specimen");

    for (scale, suffix) in [(1.0_f32, ""), (1.5_f32, "-150")] {
        let w = 1120.0_f32;
        let h = 760.0_f32;
        let mut gfx = Gfx::new();
        let mut bmp = Bitmap::new((w * scale).round() as u32, (h * scale).round() as u32);
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            for (col, pal) in [theme::LIGHT, theme::DARK].iter().enumerate() {
                let ox = col as f32 * (w / 2.0);
                let col_rect = Rect::new(ox, 0.0, w / 2.0, h);
                p.fill(col_rect, pal.page);

                let pad = 20.0;
                let bw = w / 2.0 - pad * 2.0;
                let mut y = 20.0;

                // 1. mdfile: wide breadcrumbs with hover + drop target.
                p.text(
                    Face::Semibold,
                    11.5,
                    ox + pad,
                    y + 6.0,
                    "mdfile: wide breadcrumbs (drop target on Projects)",
                    pal.muted,
                    bw,
                );
                y += 18.0;
                let mut b1 = local_bar();
                let l1 = b1.layout(&mut p, Rect::new(ox + pad, y, bw, HEIGHT));
                if let Some(r) = l1.segment_rect(1) {
                    b1.pointer_move(&l1, r.cx(), r.cy());
                }
                draw_pathbar(
                    &mut p,
                    pal,
                    &l1,
                    &mut b1,
                    DrawLook {
                        drop_target: Some(3),
                        ..Default::default()
                    },
                    false,
                );
                y += HEIGHT + 18.0;

                // 2. mdfile: narrow collapsed with focus ring on "…"
                p.text(
                    Face::Semibold,
                    11.5,
                    ox + pad,
                    y + 6.0,
                    "mdfile: narrow collapse middle (\"…\" focused)",
                    pal.muted,
                    bw,
                );
                y += 18.0;
                let mut b2 = local_bar();
                b2.set_focused_item(Some(FocusTarget::Overflow));
                let l2 = b2.layout(&mut p, Rect::new(ox + pad, y, 250.0, HEIGHT));
                draw_pathbar(
                    &mut p,
                    pal,
                    &l2,
                    &mut b2,
                    DrawLook {
                        focused: true,
                        ring_visible: true,
                        ..Default::default()
                    },
                    false,
                );
                y += HEIGHT + 18.0;

                // 3. Inbound: Up + Scroll (leading overflow indicator) + Star + adjacent filter box.
                p.text(
                    Face::Semibold,
                    11.5,
                    ox + pad,
                    y + 6.0,
                    "Inbound: Up + Scroll (leading indicator) + Star + filter",
                    pal.muted,
                    bw,
                );
                y += 18.0;
                let filter_w = 136.0;
                let gap = 8.0;
                let mut b3 = remote_bar().with_starred(true);
                let l3 = b3.layout(&mut p, Rect::new(ox + pad, y, bw - filter_w - gap, HEIGHT));
                draw_pathbar(&mut p, pal, &l3, &mut b3, DrawLook::default(), false);
                let filter_r = Rect::new(l3.used_rect().right() + gap, y, filter_w, HEIGHT);
                p.frame(filter_r, 5.0, pal.field, pal.line);
                p.icon(
                    glyph::SEARCH,
                    12.0,
                    filter_r.x + 12.0,
                    filter_r.cy(),
                    pal.muted,
                );
                p.text(
                    Face::Ui,
                    12.0,
                    filter_r.x + 24.0,
                    filter_r.cy(),
                    "Filter…",
                    pal.muted,
                    filter_w - 30.0,
                );
                y += HEIGHT + 18.0;

                // 4. Inbound fit_content: short path leaving genuine remaining_rect for inline control.
                p.text(
                    Face::Semibold,
                    11.5,
                    ox + pad,
                    y + 6.0,
                    "Inbound: fit_content + remaining_rect (no overlap)",
                    pal.muted,
                    bw,
                );
                y += 18.0;
                let mut b4 = PathBar::<String>::new()
                    .with_segments([
                        Segment::new("s3://media", "s3://media/".to_string())
                            .with_icon(glyph::GLOBE),
                        Segment::new("2026", "s3://media/2026".to_string()),
                    ])
                    .with_separator(Separator::Slash)
                    .with_up(true)
                    .with_star(true)
                    .with_fit_content(true);
                let l4 = b4.layout(&mut p, Rect::new(ox + pad, y, bw, HEIGHT));
                draw_pathbar(&mut p, pal, &l4, &mut b4, DrawLook::default(), false);
                let rem = l4.remaining_rect();
                if rem.w > 24.0 {
                    let adj = Rect::new(rem.x + 8.0, rem.y, (rem.w - 8.0).max(0.0), rem.h);
                    p.frame(adj, 5.0, pal.field, pal.line);
                    p.text(
                        Face::Ui,
                        12.0,
                        adj.x + 10.0,
                        adj.cy(),
                        "Caller control in remaining_rect",
                        pal.muted,
                        adj.w - 16.0,
                    );
                }
                y += HEIGHT + 18.0;

                // 5. mdfile: open chevron menu (async populated)
                p.text(
                    Face::Semibold,
                    11.5,
                    ox + pad,
                    y + 6.0,
                    "mdfile: open chevron menu",
                    pal.muted,
                    bw,
                );
                y += 18.0;
                let mut b5 = local_bar();
                let l5 = b5.layout(&mut p, Rect::new(ox + pad, y, bw, HEIGHT));
                if let Some(ch) = l5.chevron_rect(1)
                    && let super::Outcome::Event(super::Event::ChevronOpened(_, req)) =
                        b5.press(&l5, ch.cx(), ch.cy())
                {
                    b5.set_menu_items(
                        &l5,
                        req,
                        vec![
                            Item::new("Desktop".into(), "Desktop").icon(glyph::FOLDER),
                            Item::new("Documents".into(), "Documents").icon(glyph::FOLDER),
                            Item::new("Projects".into(), "Projects").icon(glyph::FOLDER),
                        ],
                    );
                }
                draw_pathbar(&mut p, pal, &l5, &mut b5, DrawLook::default(), false);
                draw_pathbar_popup(&mut p, pal, &l5, &mut b5, col_rect);
                y += HEIGHT + 115.0;

                // 6. Edit mode with completions + extra row + error message.
                p.text(
                    Face::Semibold,
                    11.5,
                    ox + pad,
                    y + 6.0,
                    "Edit mode: completions + extra row + error",
                    pal.muted,
                    bw,
                );
                y += 18.0;
                let mut b6 = local_bar();
                b6.begin_edit_with("C:\\Users\\kaan\\Pr");
                b6.set_error("No such folder");
                if let Some(req) = b6.completion_request() {
                    b6.set_completions(
                        req,
                        vec![
                            Completion::new("C:\\Users\\kaan\\Projects").with_icon(glyph::FOLDER),
                            Completion::new("C:\\Users\\kaan\\Presentations")
                                .with_icon(glyph::FOLDER),
                        ],
                    );
                }
                b6.set_extra_row(Some(
                    ExtraRow::new("Search for 'Pr'")
                        .with_icon(glyph::SEARCH)
                        .with_hint("Enter"),
                ));
                let l6 = b6.layout(&mut p, Rect::new(ox + pad, y, bw, HEIGHT));
                draw_pathbar(
                    &mut p,
                    pal,
                    &l6,
                    &mut b6,
                    DrawLook {
                        focused: true,
                        ..Default::default()
                    },
                    true,
                );
                draw_pathbar_popup(&mut p, pal, &l6, &mut b6, col_rect);
            }
        }
        let path = out_dir.join(format!("breadcrumb{suffix}.png"));
        bmp.write_png(&path).expect("write specimen png");
    }
}
