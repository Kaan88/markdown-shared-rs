//! Tests of the property grid's typography options (sizes and tones of the labels, notes, lead
//! icons and button glyphs). The specimen is `cargo test -p mdshared-ui propgrid_type_sheet --
//! --ignored`, which writes `target/specimen/propgrid-type.png` and `propgrid-type-150.png`.
//!
//! Pixel tests compare two renderings, or look for where ink is, never for an exact colour in
//! anti-aliased text, and take every limit from the measured layout, not from a font's widths.

use super::*;
use crate::controls::icon_button::IconButton;
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use crate::tokens::Tokens;
use mdshared_text::Bitmap;

const ICO: &str = "M2 4h12v8H2zM2.5 4.5L8 9l5.5-4.5";
const COPY: &str = "M5 5h8v8H5zM3 11V3h8";

// ---- The grid as it was before the options, frozen -------------------------------------------

pub(super) fn frozen_measure(
    p: &mut Painter,
    pal: &Palette,
    grid: &PropGrid,
    x: f32,
    y: f32,
    width: f32,
) -> Layout {
    let widths: Vec<f32> = grid
        .entries
        .iter()
        .map(|e| {
            if e.heading {
                0.0
            } else {
                p.measure(Face::Ui, TEXT, &e.label)
            }
        })
        .collect();
    let notes: Vec<f32> = grid
        .entries
        .iter()
        .map(|e| {
            if has_note(e) {
                p.measure(Face::Ui, TEXT, note_line(e))
            } else {
                0.0
            }
        })
        .collect();
    let line_h = line_height(p);
    grid.layout_parts(x, y, width, &widths, &notes, line_h, |i, w| {
        let pal = &ink(pal, grid.entries[i].link, false);
        seltext::lines(p, pal, w, Face::Ui, TEXT, &grid.entries[i].value)
            .last()
            .map_or(0.0, |l| l.y + l.height)
    })
}

pub(super) fn frozen_draw(
    p: &mut Painter,
    pal: &Palette,
    grid: &PropGrid,
    layout: &Layout,
    focused: bool,
) {
    let px = 1.0 / p.scale.max(1.0);
    for place in &layout.places {
        let Some(e) = grid.entries.get(place.entry) else {
            continue;
        };
        let r = place.label;
        if e.heading {
            p.text(Face::Semibold, TEXT, r.x, r.cy(), &e.label, pal.text, r.w);
            p.fill(
                Rect::new(r.x, r.bottom() + HEADING_GAP / 2.0 - px, r.w, px),
                pal.line,
            );
            continue;
        }
        let label = e.label.lines().next().unwrap_or("");
        p.text(Face::Ui, TEXT, r.x, r.cy(), label, pal.muted, r.w);
        let v = place.value;
        let shows = focused && grid.active == Some(place.entry);
        match grid.overflow {
            Overflow::Wrap => {
                let pressed = e.link && grid.armed == Some(place.entry);
                let pal = &ink(pal, e.link, pressed);
                seltext::draw(p, pal, v, Face::Ui, TEXT, &e.value, shows);
                if e.link && (pressed || grid.hover == Some(place.entry)) {
                    let lines = seltext::lines(p, pal, v.w, Face::Ui, TEXT, &e.value);
                    underline_lines(p, v, e.value.text(), &lines, pal.text);
                }
            }
            Overflow::Ellipsis => {
                let first = e.value.text().lines().next().unwrap_or("");
                let text = p.elide(Face::Ui, TEXT, first, v.w);
                if shows && e.value.has_selection() {
                    let w = p.measure(Face::Ui, TEXT, &text).min(v.w);
                    p.fill_a(Rect::new(v.x, v.y, w, v.h), pal.selection, 0.35);
                }
                if e.link {
                    let pressed = grid.armed == Some(place.entry);
                    let c = ink(pal, true, pressed).text;
                    p.text(Face::Ui, TEXT, v.x, v.cy(), &text, c, v.w);
                    if pressed || grid.hover == Some(place.entry) {
                        let old = p.clip(v);
                        let all = 0..text.len();
                        p.underline_range(Face::Ui, TEXT, v.x, v.cy(), &text, all, c);
                        p.restore(old);
                    }
                } else {
                    p.text(Face::Ui, TEXT, v.x, v.cy(), &text, pal.text, v.w);
                }
            }
        }
        frozen_draw_parts(p, pal, grid, layout, place.entry);
    }
}

/// Draws the row parts of `entry` (a row without any draws nothing here): the lead icon and the
/// note in `pal.muted`, the note right aligned and elided to its cell, and the button as
/// [`icon_button::draw`] draws it, hovered while the pointer is over it and pressed while a press
/// that began on it is held.
fn frozen_draw_parts(
    p: &mut Painter,
    pal: &Palette,
    grid: &PropGrid,
    layout: &Layout,
    entry: usize,
) {
    let Some(e) = grid.entries.get(entry) else {
        return;
    };
    let parts = grid.parts(layout, entry);
    if let (Some(glyph), Some(r)) = (e.lead, parts.lead) {
        p.icon(glyph, LEAD_ICON, r.cx(), r.cy(), pal.muted);
    }
    if let Some(r) = parts.note.filter(|r| r.w > 0.0) {
        let text = p.elide(Face::Ui, TEXT, note_line(e), r.w);
        let w = p.measure(Face::Ui, TEXT, &text).min(r.w);
        p.text(Face::Ui, TEXT, r.right() - w, r.cy(), &text, pal.muted, r.w);
    }
    if let (Some(b), Some(r)) = (&e.button, parts.button.filter(|r| r.w > 0.0)) {
        let hovered = grid.btn_hover == Some(entry);
        let look = Look {
            hovered,
            pressed: hovered && grid.btn_armed == Some(entry),
            ..Look::default()
        };
        icon_button::draw(p, pal, r, b.icon(), look);
    }
}

/// The old arithmetic of the parts' rectangles, with the constants written out.
fn frozen_parts(g: &PropGrid, l: &Layout, entry: usize) -> RowParts {
    let place = l.place(entry).unwrap();
    let e = &g.entries[entry];
    let line = place.label;
    let mut out = RowParts::default();
    if e.lead.is_some() {
        out.lead = Some(Rect::new(line.x - 24.0, line.cy() - 8.0, 16.0, 16.0));
    }
    let end = place.row.right();
    let v_end = place.value.right().min(end);
    let mut right = end;
    if e.button.is_some() {
        let w = 20.0f32.min((end - v_end).max(0.0));
        let x = end - w;
        out.button = Some(Rect::new(x, line.cy() - 10.0, w, 20.0));
        right = (x - 8.0).max(v_end);
    }
    if !e.note.is_empty() {
        let x = (v_end + 8.0).min(right);
        out.note = Some(Rect::new(x, line.y, (right - x).max(0.0), line.h));
    }
    out
}

// ---- Fixtures ---------------------------------------------------------------------------------

/// A contact card: a heading and rows with a lead icon, a note and a button in every mixture.
pub(super) fn contact() -> PropGrid {
    let mut g = PropGrid::new();
    g.heading("Jane Doe");
    let a = g.row("Email", "jane@example.com");
    let b = g.row("Phone", "+90 555 000 11 22");
    let c = g.row("Home", "12 Long Street, Some Quarter, Ankara, Turkiye");
    let d = g.link_row("Site", "https://example.org/jane");
    g.row("Plain", "nothing extra");
    let mut g = g
        .with_lead_icon(a, ICO)
        .with_note(a, "work")
        .with_button(a, IconButton::new(COPY, "Copy email"))
        .with_lead_icon(b, ICO)
        .with_button(b, IconButton::new(COPY, "Copy phone"))
        .with_note(c, "home")
        .with_lead_icon(d, ICO);
    g.set_note(d, "web");
    g
}

/// mdmail's look: small muted labels, 12 px icons.
fn mdmail(g: PropGrid) -> PropGrid {
    g.with_label_size(11.0)
        .with_label_tone(Tone::Muted)
        .with_lead_icon_size(12.0)
        .with_lead_icon_tone(Tone::Muted)
        .with_button_icon_size(12.0)
        .with_button_icon_tone(Tone::Muted)
}

pub(super) fn hc(dark: bool) -> Palette {
    Tokens::high_contrast(dark).palette
}

const W: f32 = 300.0;
const H: f32 = 230.0;

fn bitmap(scale: f32) -> Bitmap {
    Bitmap::new(((W + 16.0) * scale) as u32, (H * scale) as u32)
}

type Rendered = (Bitmap, Layout);
type State = fn(&mut PropGrid, &Layout);

fn render(pal: &Palette, g: &PropGrid, scale: f32, width: f32, state: State) -> Rendered {
    let mut bmp = bitmap(scale);
    let mut gfx = Gfx::new();
    let mut g = g.clone();
    let layout;
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, W + 16.0, H), pal.page);
        layout = measure(&mut p, pal, &g, 8.0, 8.0, width);
        state(&mut g, &layout);
        draw(&mut p, pal, &g, &layout, true);
    }
    (bmp, layout)
}

fn rest(_: &mut PropGrid, _: &Layout) {}

fn button_pressed(g: &mut PropGrid, l: &Layout) {
    let r = g.parts(l, 1).button.unwrap();
    g.hover(l, r.cx(), r.cy());
    g.press(l, &[], r.cx(), r.cy(), Mods::default(), 1);
}

fn button_hovered(g: &mut PropGrid, l: &Layout) {
    let r = g.parts(l, 1).button.unwrap();
    g.hover(l, r.cx(), r.cy());
}

fn link_hovered(g: &mut PropGrid, l: &Layout) {
    let r = l.place(4).unwrap().value;
    g.hover(l, r.x + 2.0, r.cy());
}

fn old_render(pal: &Palette, g: &PropGrid, scale: f32, width: f32, state: State) -> Rendered {
    let mut bmp = bitmap(scale);
    let mut gfx = Gfx::new();
    let mut g = g.clone();
    let layout;
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, W + 16.0, H), pal.page);
        layout = frozen_measure(&mut p, pal, &g, 8.0, 8.0, width);
        state(&mut g, &layout);
        frozen_draw(&mut p, pal, &g, &layout, true);
    }
    (bmp, layout)
}

fn diff(a: &Bitmap, b: &Bitmap) -> Vec<(u32, u32)> {
    assert_eq!((a.width, a.height), (b.width, b.height));
    let mut out = Vec::new();
    for y in 0..a.height {
        for x in 0..a.width {
            let i = ((y * a.width + x) * 4) as usize;
            if a.pixels[i..i + 4] != b.pixels[i..i + 4] {
                out.push((x, y));
            }
        }
    }
    out
}

fn dev(r: Rect, scale: f32) -> (i32, i32, i32, i32) {
    (
        (r.x * scale).floor() as i32 - 1,
        (r.y * scale).floor() as i32 - 1,
        (r.right() * scale).ceil() as i32 + 1,
        (r.bottom() * scale).ceil() as i32 + 1,
    )
}

fn inside(d: (u32, u32), r: Rect, scale: f32) -> bool {
    let (x0, y0, x1, y1) = dev(r, scale);
    (d.0 as i32) >= x0 && (d.0 as i32) < x1 && (d.1 as i32) >= y0 && (d.1 as i32) < y1
}

/// The device rows between `y0` and `y1`, over the device columns `x0..x1`, that have a pixel
/// differing from the page by more than a little: where ink is, whatever its colour.
fn ink_rows(b: &Bitmap, pal: &Palette, x0: u32, x1: u32, y0: u32, y1: u32) -> Vec<u32> {
    let bg = pal.page;
    (y0..y1.min(b.height))
        .filter(|&y| {
            (x0..x1.min(b.width)).any(|x| {
                let i = ((y * b.width + x) * 4) as usize;
                let d = (b.pixels[i + 2] as i32 - bg[0] as i32).abs()
                    + (b.pixels[i + 1] as i32 - bg[1] as i32).abs()
                    + (b.pixels[i] as i32 - bg[2] as i32).abs();
                d > 90
            })
        })
        .collect()
}

fn painter_metrics(size: f32, scale: f32) -> (f32, f32) {
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    p.text_metrics(Face::Ui, size)
}

pub(super) fn palettes() -> Vec<(&'static str, Palette)> {
    vec![
        ("light", LIGHT),
        ("dark", DARK),
        ("hc light", hc(false)),
        ("hc dark", hc(true)),
    ]
}

/// A grid with a heading and one row (entry 1) that has a button.
fn headed_button() -> PropGrid {
    let mut g = PropGrid::new();
    g.heading("H");
    let r = g.row("Email", "jane@example.com");
    g.with_button(r, IconButton::new(COPY, "Copy"))
}

/// A grid with one row that has everything.
fn one_row() -> PropGrid {
    let mut g = PropGrid::new();
    let r = g.row("Email", "jane@example.com");
    g.with_lead_icon(r, ICO)
        .with_note(r, "work")
        .with_button(r, IconButton::new(COPY, "Copy"))
}

// ---- The default is unchanged ----------------------------------------------------------------

#[test]
fn a_grid_with_no_option_set_is_laid_out_and_drawn_pixel_for_pixel_as_before() {
    let states: [(&str, State); 4] = [
        ("rest", rest),
        ("button hovered", button_hovered),
        ("button pressed", button_pressed),
        ("link hovered", link_hovered),
    ];
    for (name, pal) in palettes() {
        for scale in [1.0, 1.5] {
            for overflow in [Overflow::Wrap, Overflow::Ellipsis] {
                for width in [W, 190.0, 60.0] {
                    for (state_name, state) in states {
                        let g = contact().with_overflow(overflow);
                        let (new, ln) = render(&pal, &g, scale, width, state);
                        let (old, lo) = old_render(&pal, &g, scale, width, state);
                        let what = format!("{name} {scale} {overflow:?} {width} {state_name}");
                        assert_eq!(ln, lo, "layout: {what}");
                        assert!(diff(&new, &old).is_empty(), "pixels: {what}");
                    }
                }
            }
        }
    }
}

#[test]
fn the_parts_keep_the_old_arithmetic_except_a_lead_in_a_narrow_column() {
    for width in [400.0, 200.0, 120.0, 40.0, 0.0] {
        let g = contact();
        let (_, l) = render(&LIGHT, &g, 1.0, width, rest);
        for i in 0..g.len() {
            let mut expected = frozen_parts(&g, &l, i);
            if l.label_w < g.lead_width()
                && let Some(lead) = &mut expected.lead
            {
                let place = l.place(i).unwrap();
                let side = lead
                    .w
                    .min(l.label_w)
                    .min(place.row.w)
                    .min((place.value.x - place.row.x).max(0.0));
                lead.x = place.row.x;
                lead.y = place.label.cy() - side / 2.0;
                lead.w = side;
                lead.h = side;
            }
            assert_eq!(g.parts(&l, i), expected, "entry {i} at {width}");
        }
    }
}

#[test]
fn layout_layout_parts_and_layout_styled_with_nothing_set_are_one_layout() {
    let g = contact();
    let labels = [0.0, 40.0, 44.0, 38.0, 30.0, 52.0];
    let notes = [0.0, 30.0, 0.0, 28.0, 25.0, 0.0];
    let value_h = |_: usize, w: f32| 17.0 + w / 100.0;
    for width in [300.0, 120.0, 0.0, f32::NAN] {
        let a = g.layout_parts(5.0, 6.0, width, &labels, &notes, 17.0, value_h);
        let m = RowMetrics::uniform(17.0);
        let b = g.layout_styled(5.0, 6.0, width, &labels, &notes, &m, value_h);
        // Whatever the label's and note's metrics say, nothing is sized, so they are ignored.
        let odd = RowMetrics {
            value: m.value,
            label: TextMetrics {
                height: 40.0,
                baseline: 30.0,
            },
            note: TextMetrics {
                height: 3.0,
                baseline: 1.0,
            },
        };
        let c = g.layout_styled(5.0, 6.0, width, &labels, &notes, &odd, value_h);
        assert_eq!(a, b);
        assert_eq!(a, c);
        let plain = PropGrid::new().layout(5.0, 6.0, width, &labels, 17.0, |_, _| 17.0);
        let plain2 = PropGrid::new().layout_parts(5.0, 6.0, width, &labels, &[], 17.0, |_, _| 17.0);
        assert_eq!(plain, plain2);
    }
}

#[test]
fn setting_each_option_to_what_it_already_is_changes_no_geometry() {
    let base = contact();
    let same = contact()
        .with_label_tone(Tone::Muted)
        .with_note_tone(Tone::Muted)
        .with_lead_icon_tone(Tone::Muted);
    for (name, pal) in palettes() {
        let (a, la) = render(&pal, &base, 1.0, W, rest);
        let (b, lb) = render(&pal, &same, 1.0, W, rest);
        assert_eq!(la, lb, "{name}");
        assert!(diff(&a, &b).is_empty(), "{name}");
    }
    // The sizes set to their defaults give the same boxes (the texts are then aligned on a
    // baseline, which the unsized drawing does not promise to the pixel, so only boxes compare).
    let sized = contact()
        .with_label_size(TEXT)
        .with_note_size(TEXT)
        .with_lead_icon_size(LEAD_ICON)
        .with_button_icon_size(icon_button::ICON);
    let (_, l0) = render(&LIGHT, &base, 1.0, W, rest);
    let (_, l1) = render(&LIGHT, &sized, 1.0, W, rest);
    assert_eq!(l0.label_w, l1.label_w);
    for i in 0..base.len() {
        assert_eq!(base.parts(&l0, i), sized.parts(&l1, i), "entry {i}");
        assert_eq!(l0.places[i].value.x, l1.places[i].value.x);
        assert_eq!(l0.places[i].value.w, l1.places[i].value.w);
    }
    assert_eq!(sized.lead_width(), LEAD_W);
    assert_eq!(sized.button_side(), BUTTON_SIZE);
}

// ---- The options: values, clamping, nonsense -------------------------------------------------

#[test]
fn the_getters_give_the_defaults_until_an_option_is_set() {
    let g = PropGrid::new();
    assert_eq!(g.label_size(), TEXT);
    assert_eq!(g.note_size(), TEXT);
    assert_eq!(g.lead_icon_size(), LEAD_ICON);
    assert_eq!(g.button_icon_size(), icon_button::ICON);
    assert_eq!(g.label_tone(), Tone::Muted);
    assert_eq!(g.note_tone(), Tone::Muted);
    assert_eq!(g.lead_icon_tone(), Tone::Muted);
    assert_eq!(g.button_icon_tone(), None);
    assert_eq!(g.lead_width(), LEAD_W);
    assert_eq!(g.button_side(), BUTTON_SIZE);
    assert_eq!(g, PropGrid::default());
    let g = g
        .with_label_size(11.0)
        .with_note_size(10.0)
        .with_lead_icon_size(12.0)
        .with_button_icon_size(14.0)
        .with_label_tone(Tone::Text)
        .with_note_tone(Tone::Accent)
        .with_lead_icon_tone(Tone::Text)
        .with_button_icon_tone(Tone::Accent);
    assert_eq!(
        (
            g.label_size(),
            g.note_size(),
            g.lead_icon_size(),
            g.button_icon_size()
        ),
        (11.0, 10.0, 12.0, 14.0)
    );
    assert_eq!(
        (
            g.label_tone(),
            g.note_tone(),
            g.lead_icon_tone(),
            g.button_icon_tone()
        ),
        (Tone::Text, Tone::Accent, Tone::Text, Some(Tone::Accent))
    );
}

#[test]
fn sizes_are_clamped_and_a_size_that_is_not_a_number_is_ignored() {
    let g = PropGrid::new()
        .with_label_size(1.0)
        .with_note_size(500.0)
        .with_lead_icon_size(-3.0)
        .with_button_icon_size(99.0);
    assert_eq!(g.label_size(), TEXT_MIN);
    assert_eq!(g.note_size(), TEXT_MAX);
    assert_eq!(g.lead_icon_size(), ICON_MIN);
    assert_eq!(g.button_icon_size(), ICON_MAX);
    // Not a number: nothing set stays unset, and a size already set is kept.
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let none = PropGrid::new()
            .with_label_size(bad)
            .with_note_size(bad)
            .with_lead_icon_size(bad)
            .with_button_icon_size(bad);
        assert_eq!(none, PropGrid::new());
        let kept = g
            .clone()
            .with_label_size(bad)
            .with_note_size(bad)
            .with_lead_icon_size(bad)
            .with_button_icon_size(bad);
        assert_eq!(kept, g);
    }
}

#[test]
fn a_tone_is_a_role_and_gives_the_colour_of_whatever_palette_it_is_asked_in() {
    for (name, pal) in palettes() {
        assert_eq!(Tone::Text.colour(&pal), pal.text, "{name}");
        assert_eq!(Tone::Muted.colour(&pal), pal.muted, "{name}");
        assert_eq!(Tone::Accent.colour(&pal), pal.accent, "{name}");
    }
    assert_ne!(Tone::Text.colour(&LIGHT), Tone::Text.colour(&DARK));
}

#[test]
fn text_metrics_grow_with_the_size_keep_the_baseline_inside_the_line_and_refuse_nonsense() {
    for scale in [1.0, 1.5] {
        let (h13, b13) = painter_metrics(13.0, scale);
        let (h20, b20) = painter_metrics(20.0, scale);
        let (h9, b9) = painter_metrics(9.0, scale);
        assert!(h9 < h13 && h13 < h20);
        assert!(b9 < b13 && b13 < b20);
        for (h, b) in [(h9, b9), (h13, b13), (h20, b20)] {
            assert!(b > 0.0 && b < h, "{b} in {h}");
        }
        let mut bmp = Bitmap::new(8, 8);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        // The grid's own line is the paragraph's, with its extra leading: never shorter.
        let lh = line_height(&mut p);
        assert!(lh >= h13 - 0.01, "{lh} against {h13}");
        for bad in [0.0, -4.0, f32::NAN, f32::INFINITY] {
            assert_eq!(p.text_metrics(Face::Ui, bad), (0.0, 0.0));
        }
    }
}

// ---- Each option alone ------------------------------------------------------------------------

#[test]
fn a_smaller_label_size_narrows_the_label_column_and_a_larger_one_widens_it() {
    let (_, base) = render(&LIGHT, &one_row(), 1.0, W, rest);
    let (_, small) = render(&LIGHT, &one_row().with_label_size(10.0), 1.0, W, rest);
    let (_, large) = render(&LIGHT, &one_row().with_label_size(18.0), 1.0, W, rest);
    assert!(small.label_w < base.label_w);
    assert!(large.label_w > base.label_w);
    // The column is the label as the painter measures it at that size, plus the lead room.
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    for (size, l) in [(10.0, &small), (18.0, &large)] {
        let want = (p.measure(Face::Ui, size, "Email") + LEAD_W).ceil();
        assert_eq!(l.label_w, want, "size {size}");
    }
}

#[test]
fn a_label_tone_changes_the_colour_of_the_labels_and_nothing_else() {
    for (name, pal) in palettes() {
        let (a, la) = render(&pal, &contact(), 1.0, W, rest);
        let (b, lb) = render(&pal, &contact().with_label_tone(Tone::Accent), 1.0, W, rest);
        assert_eq!(la, lb, "{name}");
        let d = diff(&a, &b);
        assert!(!d.is_empty(), "{name}: the labels changed colour");
        for px in d {
            assert!(
                la.places.iter().any(|p| inside(px, p.label, 1.0)),
                "{name}: {px:?} is outside every label"
            );
        }
        // The role is the palette's: a palette whose muted is the text colour draws the
        // default as the text tone does, and likewise for the accent.
        let mut plain = PropGrid::new();
        plain.row("Name", "notes.md");
        plain.row("Where", "a folder");
        for (tone, as_role) in [
            (
                Tone::Text,
                Palette {
                    muted: pal.text,
                    ..pal
                },
            ),
            (
                Tone::Accent,
                Palette {
                    muted: pal.accent,
                    ..pal
                },
            ),
        ] {
            let (x, _) = render(&as_role, &plain, 1.0, W, rest);
            let (y, _) = render(&pal, &plain.clone().with_label_tone(tone), 1.0, W, rest);
            assert!(diff(&x, &y).is_empty(), "{name} {tone:?}");
        }
    }
}

#[test]
fn a_note_size_changes_the_notes_width_so_the_value_beside_it_gets_the_difference() {
    let g = contact();
    let (_, base) = render(&LIGHT, &g, 1.0, W, rest);
    let (a, la) = render(&LIGHT, &g, 1.0, W, rest);
    let small_g = g.clone().with_note_size(9.0);
    let (b, small) = render(&LIGHT, &small_g, 1.0, W, rest);
    assert!(small.places[1].value.w > base.places[1].value.w);
    assert_eq!(small.label_w, base.label_w);
    let note = g.parts(&la, 1).note.unwrap();
    assert!(diff(&a, &b).iter().any(|&d| inside(d, note, 1.0)));
}

#[test]
fn a_note_tone_changes_the_colour_of_the_notes_and_nothing_else() {
    for (name, pal) in palettes() {
        let g = contact();
        let (a, la) = render(&pal, &g, 1.0, W, rest);
        let (b, lb) = render(&pal, &g.clone().with_note_tone(Tone::Accent), 1.0, W, rest);
        assert_eq!(la, lb);
        let notes: Vec<Rect> = (0..g.len()).filter_map(|i| g.parts(&la, i).note).collect();
        let d = diff(&a, &b);
        assert!(!d.is_empty(), "{name}");
        for px in d {
            assert!(notes.iter().any(|&r| inside(px, r, 1.0)), "{name}: {px:?}");
        }
        // The role is the palette's: Text in `pal` is what muted is in the palette whose muted
        // is the text colour (the label, muted, differs between the two and is left out).
        let mut one = PropGrid::new();
        let r = one.row("Name", "value");
        one.set_note(r, "work");
        let as_text = Palette {
            muted: pal.text,
            ..pal
        };
        let (x, _) = render(&as_text, &one, 1.0, W, rest);
        let (y, l) = render(&pal, &one.clone().with_note_tone(Tone::Text), 1.0, W, rest);
        for px in diff(&x, &y) {
            assert!(inside(px, l.places[0].label, 1.0), "{name}: {px:?}");
        }
    }
}

#[test]
fn a_lead_icon_size_widens_the_room_before_the_label_by_as_much_as_the_icon_grew() {
    let (_, base) = render(&LIGHT, &one_row(), 1.0, W, rest);
    for size in [8.0, 12.0, 16.0, 24.0, 32.0] {
        let g = one_row().with_lead_icon_size(size);
        assert_eq!(g.lead_width(), size + 8.0);
        let (_, l) = render(&LIGHT, &g, 1.0, W, rest);
        let lead = g.parts(&l, 0).lead.unwrap();
        assert_eq!((lead.w, lead.h), (size, size));
        let label = l.places[0].label;
        assert_eq!(lead.x, label.x - (size + 8.0));
        assert_eq!(lead.cy(), label.cy());
        // The label column grew by the difference of the room.
        assert_eq!(l.label_w - base.label_w, size - LEAD_ICON, "size {size}");
    }
}

#[test]
fn a_lead_icon_is_drawn_at_its_size_and_only_the_icon_changes_with_its_tone() {
    let g = one_row().with_lead_icon_size(24.0);
    for (name, pal) in palettes() {
        let (a, l) = render(&pal, &g, 1.0, W, rest);
        let (b, _) = render(
            &pal,
            &g.clone().with_lead_icon_tone(Tone::Accent),
            1.0,
            W,
            rest,
        );
        let lead = g.parts(&l, 0).lead.unwrap();
        let ds = diff(&a, &b);
        assert!(!ds.is_empty(), "{name}");
        for px in ds {
            assert!(inside(px, lead, 1.0), "{name}: {px:?} outside {lead:?}");
        }
        // The glyph is inked over more rows than the same glyph at 16 px is.
        let rows_of = |bmp: &Bitmap, r: Rect| {
            let (x0, y0, x1, y1) = dev(r, 1.0);
            ink_rows(bmp, &pal, x0 as u32, x1 as u32, y0 as u32, y1 as u32).len()
        };
        let (sixteen, l16) = render(&pal, &one_row(), 1.0, W, rest);
        let lead16 = one_row().parts(&l16, 0).lead.unwrap();
        assert!(rows_of(&a, lead) > rows_of(&sixteen, lead16), "{name}");
    }
}

#[test]
fn a_button_glyph_size_sets_the_hit_square_to_the_glyph_plus_pad_and_never_below_the_minimum() {
    let (_, base) = render(&LIGHT, &one_row(), 1.0, W, rest);
    for (size, side) in [
        (8.0, 20.0),
        (12.0, 20.0),
        (16.0, 20.0),
        (20.0, 24.0),
        (24.0, 28.0),
    ] {
        let g = one_row().with_button_icon_size(size);
        assert_eq!(g.button_side(), side, "size {size}");
        let (_, l) = render(&LIGHT, &g, 1.0, W, rest);
        let b = g.parts(&l, 0).button.unwrap();
        assert_eq!((b.w, b.h), (side, side));
        assert_eq!(b.right(), l.places[0].row.right());
        assert_eq!(b.cy(), l.places[0].label.cy());
        // The value gave the room up.
        let want = base.places[0].value.w - (side - BUTTON_SIZE);
        assert_eq!(l.places[0].value.w, want, "size {size}");
    }
}

#[test]
fn a_button_glyph_is_drawn_in_its_tone_and_the_box_keeps_its_looks() {
    let headed = headed_button().with_button_icon_size(24.0);
    let states: [State; 3] = [rest, button_hovered, button_pressed];
    for (name, pal) in palettes() {
        let mut corners = Vec::new();
        for state in states {
            let tone = |t: Tone| headed.clone().with_button_icon_tone(t);
            let (a, l) = render(&pal, &headed, 1.0, W, state);
            let (b, _) = render(&pal, &tone(Tone::Accent), 1.0, W, state);
            let (c, _) = render(&pal, &tone(Tone::Text), 1.0, W, state);
            let r = headed.parts(&l, 1).button.unwrap();
            let glyph = Rect::new(r.cx() - 12.0, r.cy() - 12.0, 24.0, 24.0);
            // Two tones differ, and only where the glyph is.
            let ds = diff(&b, &c);
            assert!(!ds.is_empty(), "{name}");
            for px in ds {
                assert!(inside(px, glyph, 1.0), "{name}: {px:?}");
            }
            // A pixel of the box's left edge, which the glyph (2 px in from it) does not reach.
            let (x, y) = (r.x as u32 + 1, r.cy() as u32);
            let i = ((y * a.width + x) * 4) as usize;
            corners.push(a.pixels[i..i + 3].to_vec());
        }
        assert_ne!(corners[0], corners[1], "{name}: hover shows in the box");
        assert_ne!(corners[0], corners[2], "{name}: press shows in the box");
    }
}

#[test]
fn a_button_glyph_without_size_or_tone_is_the_toolkits_own_icon_button() {
    for (name, pal) in palettes() {
        let g = headed_button();
        for state in [rest as State, button_hovered, button_pressed] {
            let (a, _) = render(&pal, &g, 1.0, W, state);
            let (b, _) = old_render(&pal, &g, 1.0, W, state);
            assert!(diff(&a, &b).is_empty(), "{name}");
        }
    }
}

// ---- mdmail's case ----------------------------------------------------------------------------

#[test]
fn mdmails_look_has_small_muted_labels_and_twelve_pixel_icons_with_a_usable_button() {
    let plain = contact();
    let g = mdmail(contact());
    assert_eq!(g.label_size(), 11.0);
    assert_eq!(g.lead_icon_size(), 12.0);
    assert_eq!(g.lead_width(), 20.0);
    assert_eq!(g.button_side(), BUTTON_SIZE);
    for (name, pal) in palettes() {
        let (_, l0) = render(&pal, &plain, 1.0, W, rest);
        let (_, l1) = render(&pal, &g, 1.0, W, rest);
        assert!(l1.label_w < l0.label_w, "{name}: labels are narrower");
        for i in [1, 2, 4] {
            let lead = g.parts(&l1, i).lead.unwrap();
            assert_eq!((lead.w, lead.h), (12.0, 12.0));
            let label = l1.places[i].label;
            assert_eq!(lead.x, label.x - 20.0);
            assert_eq!(lead.cy(), label.cy());
        }
        let b = g.parts(&l1, 1).button.unwrap();
        assert_eq!((b.w, b.h), (20.0, 20.0));
        // The labels are smaller, so no row is taller than the plain grid's.
        assert!(l1.height <= l0.height + 0.01, "{name}");
    }
}

#[test]
fn mdmails_look_is_the_size_options_with_the_tones_it_already_had() {
    for (name, pal) in palettes() {
        let (a, la) = render(&pal, &contact(), 1.0, W, rest);
        let (b, lb) = render(&pal, &mdmail(contact()), 1.0, W, rest);
        assert_ne!(la, lb);
        assert!(!diff(&a, &b).is_empty(), "{name}");
        // The labels and the lead icons are Muted either way: the sizes alone draw the same.
        let (c, lc) = render(
            &pal,
            &contact()
                .with_label_size(11.0)
                .with_lead_icon_size(12.0)
                .with_button_icon_size(12.0)
                .with_button_icon_tone(Tone::Muted),
            1.0,
            W,
            rest,
        );
        assert_eq!(lb, lc);
        assert!(diff(&b, &c).is_empty(), "{name}");
    }
}

#[test]
fn mdmails_twelve_pixel_icon_is_drawn_smaller_than_the_default_sixteen() {
    let pal = LIGHT;
    let mut spans = Vec::new();
    for size in [12.0, 16.0] {
        let g = one_row().with_lead_icon_size(size);
        let (a, l) = render(&pal, &g, 1.0, W, rest);
        let lead = g.parts(&l, 0).lead.unwrap();
        let (x0, y0, x1, y1) = dev(lead, 1.0);
        let rows = ink_rows(&a, &pal, x0 as u32, x1 as u32, y0 as u32, y1 as u32);
        spans.push(rows.len());
    }
    assert!(spans[0] < spans[1], "{spans:?}");
}

// ---- Mixed sizes in a row ---------------------------------------------------------------------

fn tm(height: f32, baseline: f32) -> TextMetrics {
    TextMetrics { height, baseline }
}

#[test]
fn a_row_is_as_tall_as_its_tallest_text_with_the_baselines_found_a_second_way() {
    let metrics = RowMetrics {
        value: tm(18.0, 14.0),
        label: tm(24.0, 19.0),
        note: tm(12.0, 9.0),
    };
    let mut g = PropGrid::new();
    g.row("Name", "value");
    let g = g.with_label_size(20.0);
    let l = g.layout_styled(0.0, 0.0, 300.0, &[40.0], &[], &metrics, |_, _| 18.0);
    let p = l.place(0).unwrap();
    // Ascent: max(14, 19) = 19; descent: max(18-14, 24-19) = 5; so the line is 24 and the value
    // (baseline at 14) sits 5 px down so that its baseline is at 19 like the label's.
    assert_eq!(p.label.h, 24.0);
    assert_eq!(p.value.y, 5.0);
    assert_eq!(p.value.y + 14.0, 19.0);
    assert_eq!(p.row.h, 24.0);
    assert_eq!(l.height, 24.0);

    // A note larger than the value counts only when it has a size set and a note.
    let mut g = PropGrid::new();
    let r = g.row("Name", "value");
    g.set_note(r, "n");
    let big_note = RowMetrics {
        note: tm(30.0, 24.0),
        ..metrics
    };
    let unsized_ = g.layout_styled(0.0, 0.0, 300.0, &[40.0], &[10.0], &big_note, |_, _| 18.0);
    assert_eq!(unsized_.places[0].label.h, 18.0);
    let sized = g.clone().with_note_size(24.0).layout_styled(
        0.0,
        0.0,
        300.0,
        &[40.0],
        &[10.0],
        &big_note,
        |_, _| 18.0,
    );
    // Ascent 24, descent max(4, 6) = 6.
    assert_eq!(sized.places[0].label.h, 30.0);
    assert_eq!(sized.places[0].value.y, 10.0);

    // A note's size set but no note on the row: the row is the value's line.
    let mut g = PropGrid::new();
    g.row("Name", "value");
    let l =
        g.with_note_size(24.0)
            .layout_styled(0.0, 0.0, 300.0, &[40.0], &[], &big_note, |_, _| 18.0);
    assert_eq!(l.places[0].label.h, 18.0);

    // Smaller texts than the value change nothing about the line.
    let small = RowMetrics {
        label: tm(12.0, 9.0),
        ..metrics
    };
    let mut g = PropGrid::new();
    g.row("Name", "value");
    let l = g
        .with_label_size(9.0)
        .layout_styled(0.0, 0.0, 300.0, &[30.0], &[], &small, |_, _| 18.0);
    assert_eq!(l.places[0].label.h, 18.0);
    assert_eq!(l.places[0].value.y, 0.0);
}

#[test]
fn a_wrapped_value_keeps_its_height_below_the_push_and_the_next_row_follows() {
    let metrics = RowMetrics {
        value: tm(18.0, 14.0),
        label: tm(24.0, 19.0),
        note: TextMetrics::default(),
    };
    let mut g = PropGrid::new();
    g.row("Name", "a long value");
    g.row("Next", "x");
    let g = g.with_label_size(20.0);
    let l = g.layout_styled(0.0, 10.0, 300.0, &[40.0, 40.0], &[], &metrics, |i, _| {
        if i == 0 { 54.0 } else { 18.0 }
    });
    let (a, b) = (l.places[0], l.places[1]);
    assert_eq!(a.value.h, 54.0);
    assert_eq!(a.row.h, 5.0 + 54.0);
    assert_eq!(b.row.y, 10.0 + 5.0 + 54.0 + ROW_GAP);
    assert_eq!(a.value.bottom(), a.row.bottom());
}

#[test]
fn an_icon_taller_than_the_text_makes_the_line_taller_and_the_text_stays_centred_in_it() {
    let metrics = RowMetrics::uniform(18.0);
    let mut g = PropGrid::new();
    let r = g.row("Name", "value");
    let g = g.with_lead_icon(r, ICO).with_lead_icon_size(30.0);
    let l = g.layout_styled(0.0, 0.0, 300.0, &[40.0], &[], &metrics, |_, _| 18.0);
    let p = l.place(0).unwrap();
    assert_eq!(p.label.h, 30.0);
    assert!(
        (p.value.y - 6.0).abs() < 0.001,
        "text centred: (30 - 18) / 2"
    );
    assert_eq!(g.parts(&l, 0).lead.unwrap().cy(), p.label.cy());
    // A button square counts the same way, only when its glyph has a size.
    let mut g2 = PropGrid::new();
    let r = g2.row("Name", "value");
    let g2 = g2.with_button(r, IconButton::new(COPY, "c"));
    let l2 = g2.layout_styled(0.0, 0.0, 300.0, &[40.0], &[], &metrics, |_, _| 18.0);
    assert_eq!(
        l2.places[0].label.h, 18.0,
        "the default button overhangs as it did"
    );
    let g3 = g2.with_button_icon_size(24.0);
    let l3 = g3.layout_styled(0.0, 0.0, 300.0, &[40.0], &[], &metrics, |_, _| 18.0);
    assert_eq!(l3.places[0].label.h, 28.0);
}

#[test]
fn the_label_value_and_note_ink_end_on_one_baseline_when_their_sizes_differ() {
    // Capitals with flat feet: the lowest inked row of each text is its baseline row.
    let mut g = PropGrid::new();
    let r = g.row("HIE", "HIE");
    g.set_note(r, "HIE");
    for (label, note) in [(20.0, 9.0), (9.0, 20.0), (10.0, 10.0), (24.0, 12.0)] {
        for scale in [1.0, 1.5] {
            let pal = LIGHT;
            let gg = g.clone().with_label_size(label).with_note_size(note);
            let (a, l) = render(&pal, &gg, scale, W, rest);
            let p = l.place(0).unwrap();
            let parts = gg.parts(&l, 0);
            let (y0, y1) = (
                (p.row.y * scale) as u32,
                (p.row.bottom() * scale).ceil() as u32 + 1,
            );
            let foot = |r: Rect| {
                let (x0, x1) = ((r.x * scale) as u32, (r.right() * scale).ceil() as u32);
                *ink_rows(&a, &pal, x0, x1, y0, y1).last().unwrap() as i32
            };
            let lf = foot(Rect::new(p.label.x, p.label.y, p.label.w, p.label.h));
            let vf = foot(Rect::new(p.value.x, p.value.y, 30.0, p.value.h));
            let nf = foot(parts.note.unwrap());
            let tol = 1;
            assert!((lf - vf).abs() <= tol, "label {label} {scale}: {lf} {vf}");
            assert!((nf - vf).abs() <= tol, "note {note} {scale}: {nf} {vf}");
        }
    }
}

#[test]
fn rows_of_mixed_sizes_stack_without_overlap_and_the_grid_height_is_the_last_row() {
    let g = mdmail(contact())
        .with_note_size(9.0)
        .with_lead_icon_size(24.0);
    for (name, pal) in palettes() {
        for scale in [1.0, 1.5] {
            let (_, l) = render(&pal, &g, scale, W, rest);
            let mut prev = f32::NEG_INFINITY;
            for p in &l.places {
                assert!(p.row.y >= prev, "{name}");
                assert!(p.label.h <= p.row.h + 0.001);
                assert!(p.value.y >= p.row.y && p.value.bottom() <= p.row.bottom() + 0.001);
                prev = p.row.bottom();
            }
            let last = l.places.last().unwrap();
            assert_eq!(l.height, last.row.bottom() - 8.0);
        }
    }
}

// ---- Narrow widths and nonsense ---------------------------------------------------------------

fn check_parts(g: &PropGrid, l: &Layout, what: &str) {
    for p in &l.places {
        let parts = g.parts(l, p.entry);
        for r in [parts.lead, parts.note, parts.button].into_iter().flatten() {
            assert!(r.w >= 0.0 && r.h >= 0.0, "{what}: {r:?}");
            assert!(r.x.is_finite() && r.y.is_finite(), "{what}");
        }
        let v_end = p.value.right().min(p.row.right());
        if let Some(b) = parts.button {
            assert!(b.right() <= p.row.right() + 0.001, "{what}");
            assert!(b.w <= g.button_side() + 0.001, "{what}");
            assert!(
                b.x + 0.001 >= v_end,
                "{what}: the button overlaps the value"
            );
            if let Some(n) = parts.note {
                assert!(n.right() <= b.x + 0.001, "{what}");
            }
        }
        if let Some(n) = parts.note {
            assert!(n.x + 0.001 >= v_end, "{what}: the note overlaps the value");
        }
        if let Some(lead) = parts.lead
            && p.label.w > 0.0
        {
            assert!(
                lead.right() <= p.label.x + 0.001,
                "{what}: lead past the label"
            );
        }
    }
}

#[test]
fn every_option_at_once_survives_widths_from_wide_to_nothing_and_nonsense() {
    let g = contact()
        .with_label_size(20.0)
        .with_label_tone(Tone::Text)
        .with_note_size(9.0)
        .with_note_tone(Tone::Accent)
        .with_lead_icon_size(28.0)
        .with_lead_icon_tone(Tone::Text)
        .with_button_icon_size(24.0)
        .with_button_icon_tone(Tone::Accent);
    let widths = [
        400.0,
        300.0,
        200.0,
        150.0,
        100.0,
        60.0,
        30.0,
        10.0,
        1.0,
        0.0,
        -5.0,
        f32::NAN,
        f32::INFINITY,
    ];
    for (name, pal) in palettes() {
        for overflow in [Overflow::Wrap, Overflow::Ellipsis] {
            for width in widths {
                for scale in [1.0, 1.5] {
                    let gg = g.clone().with_overflow(overflow);
                    let mut bmp = Bitmap::new(420, 300);
                    let mut gfx = Gfx::new();
                    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                    let l = measure(&mut p, &pal, &gg, 4.0, 4.0, width);
                    draw(&mut p, &pal, &gg, &l, true);
                    let what = format!("{name} {overflow:?} {width} {scale}");
                    check_parts(&gg, &l, &what);
                    for pl in &l.places {
                        assert!(
                            pl.row.h >= 0.0 && pl.label.h >= 0.0 && pl.value.h >= 0.0,
                            "{what}"
                        );
                    }
                    // Hit tests agree with the rectangles whatever the width.
                    for i in 0..gg.len() {
                        if let Some(b) = gg.parts(&l, i).button.filter(|b| b.w > 0.0) {
                            assert_eq!(gg.button_at(&l, b.cx(), b.cy()), Some(i), "{what}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_button_square_is_whole_in_a_roomy_grid_and_shrinks_to_the_room_in_a_cramped_one() {
    let g = contact()
        .with_button_icon_size(12.0)
        .with_lead_icon_size(12.0);
    let (_, wide) = render(&LIGHT, &g, 1.0, 400.0, rest);
    assert_eq!(g.parts(&wide, 1).button.unwrap().w, BUTTON_SIZE);
    let (_, tiny) = render(&LIGHT, &g, 1.0, 20.0, rest);
    assert!(g.parts(&tiny, 1).button.unwrap().w <= BUTTON_SIZE);
}

// ---- Hit testing after an icon resize ---------------------------------------------------------

#[test]
fn the_button_is_hit_exactly_over_its_square_after_the_glyph_is_resized() {
    for (size, side) in [(12.0, 20.0), (16.0, 20.0), (24.0, 28.0), (32.0, 36.0)] {
        let g = contact().with_button_icon_size(size);
        let (_, l) = render(&LIGHT, &g, 1.0, W, rest);
        let b = g.parts(&l, 1).button.unwrap();
        assert_eq!(b.w, side);
        let eps = 0.25;
        // Inside every edge, and just outside every edge.
        for (x, y, hit) in [
            (b.cx(), b.cy(), true),
            (b.x + eps, b.y + eps, true),
            (b.right() - eps, b.bottom() - eps, true),
            (b.x - eps, b.cy(), false),
            (b.right() + eps, b.cy(), false),
            (b.cx(), b.y - eps, false),
            (b.cx(), b.bottom() + eps, false),
        ] {
            let want = hit.then_some(1);
            assert_eq!(g.button_at(&l, x, y), want, "size {size} at ({x}, {y})");
        }
    }
}

#[test]
fn a_default_square_does_not_hit_where_a_larger_glyphs_square_does() {
    let small = contact();
    let big = contact().with_button_icon_size(24.0);
    let (_, ls) = render(&LIGHT, &small, 1.0, W, rest);
    let (_, lb) = render(&LIGHT, &big, 1.0, W, rest);
    let bs = small.parts(&ls, 1).button.unwrap();
    // 12 px left of the centre is outside a 20 px square and inside a 28 px one.
    assert_eq!(small.button_at(&ls, bs.cx() - 12.0, bs.cy()), None);
    let bb = big.parts(&lb, 1).button.unwrap();
    assert_eq!(big.button_at(&lb, bb.cx() - 12.0, bb.cy()), Some(1));
}

#[test]
fn a_press_and_release_on_a_resized_button_is_a_button_press_and_leaves_the_selection() {
    let mut g = contact().with_button_icon_size(24.0);
    let (_, l) = render(&LIGHT, &g, 1.0, W, rest);
    let b = g.parts(&l, 1).button.unwrap();
    // Near the corner of the larger square.
    let (x, y) = (b.x + 1.0, b.y + 1.0);
    assert!(g.hover(&l, x, y));
    assert!(g.press(&l, &[], x, y, Mods::default(), 1));
    assert_eq!(g.active(), None);
    g.release();
    assert_eq!(g.take_button_press(), Some(1));
    assert_eq!(g.take_button_press(), None);
    let over = g.button_over(&l, 1, 7u8).unwrap();
    assert_eq!(over.anchor, b);
    assert_eq!(over.text, "Copy email");
}

#[test]
fn a_press_on_a_resized_lead_icon_is_a_press_on_its_row_not_on_a_button() {
    let mut g = contact().with_lead_icon_size(28.0);
    let (_, l) = render(&LIGHT, &g, 1.0, W, rest);
    let lead = g.parts(&l, 1).lead.unwrap();
    assert_eq!(g.button_at(&l, lead.cx(), lead.cy()), None);
    let y = l.places[1].row.cy();
    assert_eq!(l.hit(lead.cx(), y), Some(1));
    assert!(g.press(&l, &[], lead.cx(), y, Mods::default(), 1));
    assert_eq!(g.active(), Some(1));
}

// ---- High contrast ----------------------------------------------------------------------------

#[test]
fn the_roles_follow_a_high_contrast_palette_and_draw_what_the_palette_says() {
    for dark in [false, true] {
        let pal = hc(dark);
        // A grid whose labels are Text in this palette is the default grid in the palette whose
        // muted is the text colour; likewise for the accent.
        let mut plain = PropGrid::new();
        plain.heading("Contact");
        plain.row("Email", "jane@example.com");
        plain.row("Phone", "+90 555 000 11 22");
        for (tone, as_role) in [
            (
                Tone::Text,
                Palette {
                    muted: pal.text,
                    ..pal
                },
            ),
            (
                Tone::Accent,
                Palette {
                    muted: pal.accent,
                    ..pal
                },
            ),
        ] {
            let (x, _) = render(&as_role, &plain, 1.0, W, rest);
            let (y, _) = render(&pal, &plain.clone().with_label_tone(tone), 1.0, W, rest);
            assert!(diff(&x, &y).is_empty(), "hc dark={dark} {tone:?}");
        }
        // Icons: a lead icon in Text here is the muted one in the palette whose muted is text;
        // the labels differ between the two (muted against text), the icon does not.
        let as_text = Palette {
            muted: pal.text,
            ..pal
        };
        let one = one_row().with_lead_icon_size(20.0);
        let (x, _) = render(&as_text, &one, 1.0, W, rest);
        let (y, l) = render(
            &pal,
            &one.clone().with_lead_icon_tone(Tone::Text),
            1.0,
            W,
            rest,
        );
        let lead = one.parts(&l, 0).lead.unwrap();
        for px in diff(&x, &y) {
            assert!(
                !inside(px, lead, 1.0),
                "hc dark={dark}: the icon differs at {px:?}"
            );
        }
        // Notes likewise, in a grid whose only muted text is the note.
        let mut n = PropGrid::new();
        let r = n.row("", "");
        n.set_note(r, "work");
        let n = n.with_note_size(14.0);
        let (x, _) = render(&as_text, &n, 1.0, W, rest);
        let (y, _) = render(&pal, &n.clone().with_note_tone(Tone::Text), 1.0, W, rest);
        assert!(diff(&x, &y).is_empty(), "hc dark={dark}: notes");
    }
    // The high-contrast palettes differ from the ordinary ones, so the above is not vacuous.
    assert_ne!(hc(false).muted, LIGHT.muted);
    assert_ne!(hc(true).muted, DARK.muted);
}

#[test]
fn the_button_glyph_tone_in_high_contrast_is_the_palettes_and_the_looks_still_show() {
    for dark in [false, true] {
        let pal = hc(dark);
        let headed = headed_button()
            .with_button_icon_size(14.0)
            .with_button_icon_tone(Tone::Text);
        let (a, l) = render(&pal, &headed, 1.0, W, rest);
        let (b, _) = render(&pal, &headed, 1.0, W, button_hovered);
        let r = headed.parts(&l, 1).button.unwrap();
        let ds = diff(&a, &b);
        assert!(!ds.is_empty(), "hover shows");
        for px in ds {
            assert!(inside(px, r, 1.0));
        }
        // Text in this palette is Accent in the palette whose accent is the text colour.
        let swapped = Palette {
            accent: pal.text,
            ..pal
        };
        let acc = headed.clone().with_button_icon_tone(Tone::Accent);
        let (x, _) = render(&swapped, &acc, 1.0, W, rest);
        let (y, _) = render(&pal, &headed, 1.0, W, rest);
        assert!(diff(&x, &y).is_empty(), "hc dark={dark}");
    }
}

// ---- Specimen ---------------------------------------------------------------------------------

/// The sheet: a contact card in the default styling (left) beside mdmail's (right), light, dark
/// and high contrast, at scale 1 and 1.5. Writes `target/specimen/propgrid-type.png` and
/// `propgrid-type-150.png`.
#[test]
#[ignore]
fn propgrid_type_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    for (scale, file) in [(1.0, "propgrid-type.png"), (1.5, "propgrid-type-150.png")] {
        let (w, h) = (700.0, 4.0 * 190.0);
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (k, (_, pal)) in palettes().iter().enumerate() {
            let oy = k as f32 * 190.0;
            p.fill(Rect::new(0.0, oy, w, 190.0), pal.page);
            for (c, g) in [contact(), mdmail(contact())].into_iter().enumerate() {
                let g = g.with_overflow(Overflow::Ellipsis);
                let x = 12.0 + c as f32 * 350.0;
                let l = measure(&mut p, pal, &g, x, oy + 10.0, 326.0);
                draw(&mut p, pal, &g, &l, true);
            }
        }
        bmp.write_png(&out.join(file)).unwrap();
    }
}
