//! Acceptance tests for named groups in an editable combo box. The ignored specimen runs
//! with `cargo test -p mdshared-ui combo_groups_specimen -- --ignored`.

use super::*;
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use crate::tokens::Tokens;
use mdshared_text::Bitmap;

const FIELD: Rect = Rect::new(20.0, 20.0, 220.0, HEIGHT);
const AREA: Rect = Rect::new(0.0, 0.0, 420.0, 340.0);
// The reference uses the published heading height and the pinned rounded menu's row and pad.
const HEAD: f32 = 26.0;
const ROW: f32 = 32.0;
const INSET: f32 = 5.0;

#[path = "combo_groups_flat_reference.rs"]
mod flat_reference;

type AtlasGroup = (&'static str, Vec<(&'static str, &'static str)>);

pub(super) fn atlas() -> [AtlasGroup; 2] {
    [
        (
            "Local",
            vec![("My Atlas", "a-first"), ("Atlas Mini", "low-power")],
        ),
        ("Hosted", vec![("Atlas Pro", "more-power")]),
    ]
}

fn key(c: &mut ComboBox, key: KeyName) -> Outcome {
    c.key(FIELD, &key, Mods::default(), None, false)
}

fn filter(c: &mut ComboBox, query: &str) -> Outcome {
    c.field_mut().set_text(query);
    c.edited(FIELD)
}

fn painted(area: Rect, scale: f32, pal: &Palette, draw: impl FnOnce(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new(
        (area.w * scale).ceil() as u32,
        (area.h * scale).ceil() as u32,
    );
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    p.fill(area, pal.page);
    draw(&mut p);
    bmp
}

fn render(c: &mut ComboBox, area: Rect, scale: f32, pal: &Palette) -> Bitmap {
    painted(area, scale, pal, |p| draw_combo_menu(p, pal, c, area))
}

fn point(r: Rect) -> (f32, f32) {
    (r.cx(), r.cy())
}

fn place(c: &mut ComboBox, area: Rect) {
    let mut bmp = Bitmap::new(1, 1);
    let mut gfx = Gfx::new();
    c.menu_mut()
        .unwrap()
        .place_in(&mut Painter::new(&mut bmp, &mut gfx, 1.0), area);
}

fn area_for_view(field: Rect, height: f32) -> Rect {
    Rect::new(
        0.0,
        0.0,
        AREA.w,
        field.bottom() + MENU_GAP + 4.0 + 2.0 * INSET + height,
    )
}

fn assert_rows(c: &ComboBox, offsets: &[f32]) {
    let m = c.menu().unwrap();
    assert_eq!(m.items.iter().map(|i| i.id).collect::<Vec<_>>(), c.shown());
    let y = m.rect().y + INSET - m.scroll();
    let expected = offsets.iter().map(|off| y + off).collect::<Vec<_>>();
    let actual = (0..m.items.len())
        .map(|i| m.row_rect(i).y)
        .collect::<Vec<_>>();
    assert_eq!(actual, expected, "row offsets with heading space included");
}

// The heading treatment from the pinned menu's marked-row painter, on an opaque card.
fn heading_reference(p: &mut Painter, pal: &Palette, card: Rect, top: f32, name: &str) {
    let band = Rect::new(card.x + 1.0, top, card.w - 2.0, HEAD);
    let old = p.clip(band);
    p.fill(band, pal.popup);
    p.text(
        Face::Semibold,
        11.0,
        card.x + 14.0,
        band.cy(),
        name,
        pal.muted,
        card.w - 28.0,
    );
    p.restore(old);
}

fn cut(bmp: &Bitmap, r: Rect, scale: f32) -> Vec<u8> {
    let px = |n: f32| (n * scale).round() as usize;
    (px(r.y)..px(r.bottom()))
        .flat_map(|y| {
            let start = y * bmp.width as usize;
            bmp.pixels[(start + px(r.x)) * 4..(start + px(r.right())) * 4]
                .iter()
                .copied()
        })
        .collect()
}

fn assert_inline(c: &mut ComboBox, headings: &[(f32, &str)]) {
    let image = render(c, AREA, 1.0, &LIGHT);
    let card = c.menu().unwrap().rect();
    let expected = painted(AREA, 1.0, &LIGHT, |p| {
        for &(offset, name) in headings {
            heading_reference(p, &LIGHT, card, card.y + INSET + offset, name);
        }
    });
    for &(off, name) in headings {
        let band = Rect::new(card.x + 2.0, card.y + INSET + off, card.w - 14.0, HEAD);
        assert!(
            cut(&image, band, 1.0) == cut(&expected, band, 1.0),
            "heading {name} at {off}"
        );
    }
}

#[test]
fn grouped_search_preserves_membership_and_orders_matches_within_each_block() {
    let mut setter = ComboBox::new(["old"]);
    setter.set_suggestions_with_groups(atlas());
    for mut c in [ComboBox::default().with_groups(atlas()), setter] {
        assert_eq!(filter(&mut c, "atlas"), Outcome::Opened);
        assert_eq!(c.matches("atlas"), [1, 2, 0]);
        assert_eq!(c.shown(), [1, 0, 2]);
        assert_inline(&mut c, &[(0.0, "Local"), (HEAD + 2.0 * ROW, "Hosted")]);
        assert_rows(&c, &[HEAD, HEAD + ROW, 2.0 * HEAD + 2.0 * ROW]);
        filter(&mut c, "pOwEr");
        assert_eq!(c.matches("pOwEr"), [1, 2]);
        assert_eq!(c.shown(), [1, 2]);
        assert_inline(&mut c, &[(0.0, "Local"), (HEAD + ROW, "Hosted")]);
        assert!(c.matches("hosted").is_empty());
    }
}

#[test]
fn only_named_blocks_with_visible_options_get_heading_space() {
    let mut c = ComboBox::default().with_groups([
        ("Empty", vec![]),
        ("Local", vec![("", "orphan"), ("One", "")]),
        (" \t", vec![("Two", "two-id")]),
        ("Local", vec![("Three", "")]),
    ]);
    assert_eq!(c.suggestions(), ["One", "Two", "Three"]);
    assert_eq!(c.value(1), Some("two-id"));
    assert!(c.matches("orphan").is_empty());
    filter(&mut c, "three");
    assert_eq!(c.shown(), [2]);
    assert_inline(&mut c, &[(0.0, "Local")]);
    assert_rows(&c, &[HEAD]);
    key(&mut c, KeyName::Down);
    assert_eq!(filter(&mut c, "no match"), Outcome::Closed);
    assert_eq!(c.highlighted(), None);
    assert_eq!(c.text(), "no match");
    assert_eq!(key(&mut c, KeyName::F(4)), Outcome::Opened);
    assert_eq!(c.shown(), [0, 1, 2]);
    assert_inline(&mut c, &[(0.0, "Local"), (HEAD + 2.0 * ROW, "Local")]);
    assert_rows(&c, &[HEAD, HEAD + ROW, 2.0 * HEAD + 2.0 * ROW]);

    let mut unnamed = ComboBox::default().with_groups([(" ", vec![("Two", "two-id")])]);
    unnamed.open(FIELD);
    place(&mut unnamed, AREA);
    assert_rows(&unnamed, &[0.0]);
    assert_eq!(key(&mut unnamed, KeyName::PageDown), Outcome::None);
    assert_eq!(unnamed.highlighted(), None);
}

#[test]
fn the_option_cap_and_an_exact_value_beyond_it_survive_grouping() {
    let first = (0..120)
        .map(|i| (format!("My Atlas {i}"), format!("id-{i}")))
        .collect::<Vec<_>>();
    let second = (120..240)
        .map(|i| (format!("Atlas {i}"), format!("id-{i}")))
        .collect::<Vec<_>>();
    let flat = ComboBox::default().with_details(first.iter().chain(&second).cloned());
    let mut c = ComboBox::default().with_groups([("Local", first), ("Hosted", second)]);
    filter(&mut c, "atlas");
    let mut membership = c.shown().to_vec();
    membership.sort_unstable();
    let mut expected = flat.matches("atlas");
    assert_eq!(expected.len(), MAX_ROWS);
    expected.sort_unstable();
    assert_eq!(membership, expected);
    assert_eq!(c.shown()[..80], (0..80).collect::<Vec<_>>());
    c.set_text("id-230");
    c.open(FIELD);
    assert_eq!(c.shown(), (31..231).collect::<Vec<_>>());
    assert_eq!(c.highlighted(), Some(230));
    place(&mut c, AREA);
    let offsets = (0..200)
        .map(|i| i as f32 * ROW + if i < 89 { HEAD } else { 2.0 * HEAD })
        .collect::<Vec<_>>();
    assert_rows(&c, &offsets);
    assert_eq!(key(&mut c, KeyName::Enter), Outcome::Committed);
    assert_eq!(c.take_chosen(), Some(230));
    assert_eq!(c.text(), "id-230");
}

#[test]
fn replacement_preserves_the_lit_value_and_cancels_the_old_press() {
    for filtered in [false, true] {
        let mut c = ComboBox::default().with_groups(atlas());
        if filtered {
            filter(&mut c, "atlas");
        } else {
            c.set_text("unmatched");
            c.open(FIELD);
        }
        place(&mut c, AREA);
        let which = c.shown().iter().position(|&i| i == 1).unwrap();
        let (x, y) = point(c.menu().unwrap().row_rect(which));
        assert_eq!(c.press(FIELD, x, y), Outcome::Redraw);
        assert_eq!(c.highlighted(), Some(1));
        c.set_suggestions_with_groups([
            ("Remote", vec![("Atlas Pro", "more-power"), ("Other", "")]),
            (
                "Local",
                vec![
                    ("Atlas Nano", "low-power"),
                    ("Atlas Duplicate", "low-power"),
                ],
            ),
        ]);
        assert_eq!(
            c.shown(),
            if filtered {
                &[0, 2, 3][..]
            } else {
                &[0, 1, 2, 3][..]
            }
        );
        assert_eq!(
            c.highlighted(),
            Some(2),
            "first displayed option of that value"
        );
        place(&mut c, AREA);
        assert_eq!(c.release(x, y), Outcome::Unused);
        assert_eq!(c.highlighted(), Some(2));
        let second = if filtered {
            HEAD + ROW
        } else {
            HEAD + 2.0 * ROW
        };
        assert_inline(&mut c, &[(0.0, "Remote"), (second, "Local")]);
        c.set_suggestions(["Atlas Plain", "Atlas Another"]);
        place(&mut c, AREA);
        assert_rows(&c, &[0.0, ROW]);
        assert_eq!(key(&mut c, KeyName::PageDown), Outcome::None);
    }
}

#[test]
fn page_keys_count_exposed_options_and_reveal_the_target() {
    let mut c = numbered(&[("Local", 12)]);
    c.open(FIELD);
    assert_eq!(key(&mut c, KeyName::PageDown), Outcome::Redraw);
    assert_eq!(c.highlighted(), Some(0));
    key(&mut c, KeyName::PageDown);
    assert_eq!(c.highlighted(), Some(1), "one row before first placement");
    key(&mut c, KeyName::Home);
    let area = area_for_view(FIELD, HEAD + 3.0 * ROW + 15.0);
    place(&mut c, area);
    key(&mut c, KeyName::PageDown);
    assert_eq!(c.highlighted(), Some(3));
    place(&mut c, area);
    assert_eq!(c.menu().unwrap().scroll(), 17.0);
    key(&mut c, KeyName::PageUp);
    assert_eq!(c.highlighted(), Some(0));
    place(&mut c, area);
    assert_eq!(c.menu().unwrap().scroll(), 0.0);
    assert_eq!(key(&mut c, KeyName::PageUp), Outcome::None);
    key(&mut c, KeyName::End);
    place(&mut c, area);
    assert_eq!(key(&mut c, KeyName::PageDown), Outcome::None);
    assert_eq!(c.highlighted(), Some(11));
    place(&mut c, area_for_view(FIELD, HEAD + ROW + 5.0));
    let m = c.menu().unwrap();
    assert_eq!(m.row_rect(11).bottom(), m.rect().bottom() - INSET);
    assert_eq!(key(&mut c, KeyName::PageDown), Outcome::None);
    filter(&mut c, "");
    assert_eq!(key(&mut c, KeyName::PageUp), Outcome::Redraw);
    assert_eq!(c.highlighted(), Some(11));

    // At this offset the next inline heading leaves only two whole options. A partial
    // row above and another below do not make the backwards page any larger.
    let mut c = numbered(&[("Local", 3), ("Hosted", 9)]);
    c.open(FIELD);
    place(&mut c, area);
    let (x, y) = point(c.menu().unwrap().rect());
    assert!(c.wheel(x, y, 43.0));
    c.menu_mut().unwrap().hover = Some(3);
    assert_eq!(key(&mut c, KeyName::PageUp), Outcome::Redraw);
    assert_eq!(c.highlighted(), Some(1));
}

fn numbered(groups: &[(&str, usize)]) -> ComboBox {
    let mut i = 0;
    ComboBox::default().with_groups(groups.iter().map(|&(name, count)| {
        let options = (0..count)
            .map(|_| {
                i += 1;
                (format!("Option {i}"), format!("id-{i}"))
            })
            .collect::<Vec<_>>();
        (name, options)
    }))
}

// Independently intersect option intervals with the viewport and subtract the active
// heading's interval. Performing the check through pointer routing also checks wheel-to-hit.
#[test]
fn a_heading_pins_is_pushed_off_and_releases_into_an_unnamed_block() {
    let groups = [("First", 6), ("Second", 3), ("", 6)];
    let mut c = numbered(&groups);
    c.open(FIELD);
    let mut offset = 0.0;
    let mut blocks = Vec::new();
    let mut options = Vec::new();
    for (name, count) in groups {
        let start = offset;
        if !name.is_empty() {
            offset += HEAD;
        }
        for _ in 0..count {
            options.push((offset, offset + ROW));
            offset += ROW;
        }
        blocks.push((start, offset, name));
    }
    let view = 120.0;
    place(&mut c, area_for_view(FIELD, view));
    let end = offset - view;
    let card = c.menu().unwrap().rect();
    let x = card.cx();
    let top = card.y + INSET;
    let b = blocks[1].0;
    let u = blocks[2].0;
    for s in [
        0.0,
        1.0,
        b - HEAD - 1.0,
        b - HEAD,
        b - HEAD + 1.0,
        b - 1.0,
        b,
        b + 1.0,
        u - HEAD - 1.0,
        u - HEAD,
        u - HEAD + 1.0,
        u - 1.0,
        u,
        u + 1.0,
        end,
        end + 1.0,
    ] {
        let dy = s - c.menu().unwrap().scroll();
        c.wheel(x, top + 1.0, dy);
        let s = s.min(end);
        assert_eq!(c.menu().unwrap().scroll(), s);
        let covered = blocks
            .iter()
            .find_map(|&(a, b, label)| {
                (a <= s && s < b && !label.is_empty()).then_some((s + HEAD).min(b))
            })
            .unwrap_or(s);
        for scan in 0..=view as u32 {
            let y = top + scan as f32 + 0.25;
            let in_content = y - top + s;
            let expected = (in_content >= covered && in_content < s + view)
                .then(|| {
                    options
                        .iter()
                        .position(|&(a, b)| a <= in_content && in_content < b)
                })
                .flatten();
            assert!(c.menu_mut().unwrap().route_pointer(x, y).over);
            assert_eq!(c.highlighted(), expected, "scroll {s}, y {y}");
        }
    }
    // The short view cannot pin. Its heading scrolls away and the last option is reachable.
    let mut short = numbered(&[("First", 6)]);
    let area = area_for_view(FIELD, ROW + 8.0);
    short.open(FIELD);
    place(&mut short, area);
    let top = short.menu().unwrap().rect().y + INSET;
    short.wheel(x, top + 1.0, HEAD + 1.0);
    short.pointer(x, top + 1.0);
    assert_eq!(short.highlighted(), Some(0));
    short.wheel(x, top + 1.0, 999.0);
    short.pointer(x, top + ROW);
    assert_eq!(short.highlighted(), Some(5));
}

fn long_label() -> String {
    "Österreich • İstanbul • 日本語 • São Paulo • Αθήνα • ".repeat(10)
}

#[test]
fn grouped_headings_draw_once_and_elide_inside_the_menu_at_fractional_scales() {
    let label = long_label();
    let second_top = HEAD + 8.0 * ROW;
    let area = Rect::new(0.0, 0.0, 310.0, AREA.h);
    for (pal, hc) in [
        (LIGHT, false),
        (DARK, false),
        (Tokens::high_contrast(true).palette, true),
    ] {
        for scale in [1.0, 1.25, 1.5] {
            for above in [false, true] {
                let field = if above {
                    Rect::new(FIELD.x, area.bottom() - HEIGHT - 20.0, FIELD.w, HEIGHT)
                } else {
                    FIELD
                };
                let mut c = numbered(&[(&label, 8), ("Second", 15)]);
                c.set_high_contrast(hc);
                c.open(field);
                place(&mut c, area);
                let card = c.menu().unwrap().rect();
                assert_eq!(c.menu().unwrap().opened_above(), above);
                assert!(card.w >= field.w && card.w <= area.w - 8.0);
                let y = card.y + INSET;
                let x = card.cx();
                assert_eq!(
                    if above {
                        field.y - card.bottom()
                    } else {
                        card.y - field.bottom()
                    },
                    MENU_GAP
                );
                let mid_push = second_top - HEAD / 2.0;
                for scroll in [0.0, 31.0, mid_push] {
                    let dy = scroll - c.menu().unwrap().scroll();
                    c.wheel(x, y + 1.0, dy);
                    // Light the option covered by the heading without scheduling a reveal.
                    c.menu_mut().unwrap().hover =
                        if scroll == mid_push { Some(7) } else { Some(0) };
                    let image = render(&mut c, area, scale, &pal);
                    let reference = painted(area, scale, &pal, |p| {
                        let old = p.clip(card.inset(INSET));
                        let top = if scroll == mid_push {
                            y - HEAD / 2.0
                        } else {
                            y
                        };
                        heading_reference(p, &pal, card, top, &label);
                        if scroll == mid_push {
                            heading_reference(p, &pal, card, y + HEAD / 2.0, "Second");
                        }
                        p.restore(old);
                        let content = 2.0 * INSET + 2.0 * HEAD + 23.0 * ROW;
                        let (track, thumb) =
                            crate::scroll::scrollbar(card, content, card.h, scroll).unwrap();
                        crate::scroll::draw_scrollbar(p, &pal, track, thumb, false);
                    });
                    let end = if scroll == mid_push {
                        y + HEAD * 1.5
                    } else {
                        y + HEAD
                    };
                    let band = Rect::new(card.x + INSET, y, card.w - 2.0 * INSET - 5.0, end - y);
                    assert!(
                        cut(&image, band, scale) == cut(&reference, band, scale),
                        "heading pixels at {scale}, scroll {scroll}, above {above}, dark {}, contrast {hc}",
                        pal.dark
                    );
                    let scroll_strip = Rect::new(card.right() - 6.0, y, 2.0, end - y);
                    if scroll == 0.0 {
                        let plain = cut(
                            &image,
                            Rect::new(card.right() - 10.0, y, 2.0, end - y),
                            scale,
                        );
                        assert_ne!(
                            cut(&image, scroll_strip, scale),
                            plain,
                            "the scrollbar is still visible"
                        );
                    }
                    c.pointer(x, end - 0.25);
                    assert_eq!(c.highlighted(), None);
                    c.pointer(x, end);
                    assert_eq!(
                        c.highlighted(),
                        Some(if scroll == mid_push { 8 } else { 0 })
                    );
                }
            }
        }
    }
}

#[test]
fn flat_combo_frames_and_popups_stay_pixel_identical_when_grouping_is_available() {
    let options = (0..12)
        .map(|i| (format!("Choice {i}"), format!("value-{i}")))
        .collect::<Vec<_>>();
    let mut c = ComboBox::default()
        .with_details(options.clone())
        .with_check(true);
    for pal in [LIGHT, DARK] {
        for scale in [1.0, 1.25, 1.5] {
            for (open, focused, error, scroll, above) in [
                (false, false, false, 0.0, false),
                (false, true, true, 0.0, false),
                (true, true, false, 0.0, false),
                (true, true, false, 61.0, true),
                (true, false, true, 93.0, true),
            ] {
                let field = if above {
                    Rect::new(FIELD.x, 270.0, FIELD.w, HEIGHT)
                } else {
                    FIELD
                };
                let look = Look {
                    focused,
                    hovered_arrow: !focused,
                    ..Look::default()
                };
                let frame = |c: &mut ComboBox| {
                    painted(AREA, scale, &pal, |p| {
                        draw_combo(p, &pal, field, c, look, true)
                    })
                };
                let prepare = |c: &mut ComboBox| {
                    c.set_text("value-1");
                    if error {
                        c.set_error("Choose another value");
                    } else {
                        c.clear_error();
                    }
                    if open {
                        c.open(field);
                        place(c, AREA);
                        let rect = c.menu().unwrap().rect();
                        c.wheel(rect.cx(), rect.cy(), scroll);
                    }
                };
                let full = |c: &mut ComboBox| {
                    painted(AREA, scale, &pal, |p| {
                        draw_combo(p, &pal, field, c, look, true);
                        draw_combo_menu(p, &pal, c, AREA);
                    })
                };
                prepare(&mut c);
                let reference = painted(AREA, scale, &pal, |p| {
                    flat_reference::field(p, &pal, field, &mut c, look, true);
                    flat_reference::popup(p, &pal, field, AREA, &c, scroll);
                });
                assert!(
                    full(&mut c).pixels == reference.pixels,
                    "flat frame at {scale}, open {open}, above {above}"
                );
                let flat_field = frame(&mut c);
                if open {
                    let m = c.menu().unwrap();
                    assert_eq!(m.opened_above(), above);
                    assert_eq!(m.scroll(), scroll);
                }
                c.set_suggestions_with_groups([("Choices", options.clone())]);
                prepare(&mut c);
                assert!(
                    frame(&mut c).pixels == flat_field.pixels,
                    "grouped field at {scale}"
                );
                let grouped = full(&mut c);
                if open {
                    let card = c.menu().unwrap().rect();
                    let band = Rect::new(
                        card.x + INSET,
                        card.y + INSET,
                        card.w - 2.0 * INSET - 5.0,
                        HEAD,
                    );
                    assert!(
                        cut(&grouped, band, scale) != cut(&reference, band, scale),
                        "grouped popup band at {scale}"
                    );
                } else {
                    assert!(
                        grouped.pixels == reference.pixels,
                        "closed grouped frame at {scale}"
                    );
                }
                c.set_suggestions_with_details(options.clone());
                prepare(&mut c);
                assert!(
                    full(&mut c).pixels == reference.pixels,
                    "cleared groups at {scale}"
                );
            }
        }
    }
}

#[cfg(feature = "a11y")]
mod a11y {
    use super::*;
    use crate::a11y::accesskit::{Action, NodeId, Role, TreeUpdate};
    use crate::a11y::{Tree, combo_list, id, item_id, window};

    fn nodes(c: &ComboBox) -> (TreeUpdate, Option<NodeId>) {
        let root = id("root");
        let mut tree = Tree::new(root);
        tree.begin();
        let popup = combo_list(&mut tree, c, "Choices", "choices").unwrap();
        tree.add(root, window("Window", 1.0, vec![popup.popup]));
        (tree.end(root), popup.active)
    }

    fn get(update: &TreeUpdate, id: NodeId) -> &crate::a11y::accesskit::Node {
        &update.nodes.iter().find(|(i, _)| *i == id).unwrap().1
    }

    #[test]
    fn flat_option_nodes_keep_their_ids_and_actions_across_grouped_navigation() {
        let options = (0..9)
            .map(|i| (format!("Atlas {i}"), format!("id-{i}")))
            .collect::<Vec<_>>();
        let mut flat = ComboBox::default().with_details(options.clone());
        let mut grouped = ComboBox::default().with_groups([
            ("Local", options[..5].to_vec()),
            ("Hosted", options[5..].to_vec()),
        ]);
        let list = id("choices");
        let area = area_for_view(FIELD, HEAD + 3.0 * ROW);
        for text in ["Atlas 0", "id-0"] {
            for c in [&mut flat, &mut grouped] {
                c.set_text(text);
                if text == "Atlas 0" {
                    // An explicit open on unmatched text starts in all mode, which a
                    // replacement preserves. Set the typed title without rebuilding.
                    c.set_text("unmatched");
                    c.open(FIELD);
                    c.field_mut().set_text(text);
                } else {
                    c.open(FIELD);
                }
                place(c, area);
            }
            let (before, _) = nodes(&flat);
            key(&mut grouped, KeyName::End);
            place(&mut grouped, area);
            let (after, active) = nodes(&grouped);
            assert_eq!(active, Some(item_id(list, 8)));
            assert_eq!(get(&after, list).role(), Role::ListBox);
            assert_eq!(get(&before, list).children(), get(&after, list).children());
            assert_eq!(after.nodes.len(), 11);
            let top = grouped.menu().unwrap().rect().y + INSET + HEAD;
            for (row, &i) in grouped.shown().iter().enumerate() {
                let id = item_id(list, i);
                let (a, b) = (get(&before, id), get(&after, id));
                assert_eq!(b.role(), Role::ListBoxOption);
                assert_eq!(b.label(), a.label());
                assert_eq!(b.is_selected(), a.is_selected());
                assert_eq!(b.is_selected(), Some(i == 0 && text == "Atlas 0"));
                assert_eq!(b.position_in_set(), Some(row));
                for action in [Action::Click, Action::ScrollIntoView, Action::Focus] {
                    assert!(a.supports_action(action) && b.supports_action(action));
                }
                if let Some(bounds) = b.bounds() {
                    assert!(
                        bounds.y0 >= f64::from(top),
                        "exposed bounds start below the sticky heading"
                    );
                }
            }
            assert!(get(&after, item_id(list, 8)).bounds().is_some());
        }

        let mut ranked = ComboBox::default().with_groups(atlas());
        filter(&mut ranked, "atlas");
        place(&mut ranked, area);
        let (update, _) = nodes(&ranked);
        assert_eq!(
            get(&update, list).children(),
            [1, 0, 2].map(|i| item_id(list, i))
        );
        for (row, i) in [1, 0, 2].into_iter().enumerate() {
            assert_eq!(get(&update, item_id(list, i)).position_in_set(), Some(row));
        }
    }
}

#[test]
#[ignore]
fn combo_groups_specimen() {
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target"),
        std::path::PathBuf::from,
    );
    let out = target.join("specimen");
    std::fs::create_dir_all(&out).unwrap();
    let label = long_label();
    for (name, pal) in [("light", LIGHT), ("dark", DARK)] {
        for (tag, scale) in [("100", 1.0), ("150", 1.5)] {
            let area = Rect::new(0.0, 0.0, 960.0, 268.0);
            let image = painted(area, scale, &pal, |p| {
                for (panel, (name, scroll)) in [
                    ("Local providers", 0.0),
                    ("Local providers", HEAD + 5.0 * ROW - 11.0),
                    (label.as_str(), 0.0),
                ]
                .into_iter()
                .enumerate()
                {
                    let x = 320.0 * panel as f32;
                    let area = Rect::new(x, 0.0, 320.0, area.h);
                    let field = Rect::new(x + FIELD.x, FIELD.y, FIELD.w, FIELD.h);
                    let mut c = numbered(&[(name, 5), ("Hosted providers", 8)])
                        .with_placeholder("Search providers");
                    c.open(field);
                    c.menu_mut().unwrap().place_in(p, area);
                    let card = c.menu().unwrap().rect();
                    c.wheel(card.cx(), card.cy(), scroll);
                    draw_combo(
                        p,
                        &pal,
                        field,
                        &mut c,
                        Look {
                            focused: true,
                            ..Look::default()
                        },
                        true,
                    );
                    draw_combo_menu(p, &pal, &mut c, area);
                }
            });
            image
                .write_png(&out.join(format!("tk29-combo-{name}-{tag}.png")))
                .unwrap();
        }
    }
}
