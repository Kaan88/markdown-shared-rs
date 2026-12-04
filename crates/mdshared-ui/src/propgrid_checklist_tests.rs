//! Tests of the checklist options of the property grid: a lead icon's tone per row, the
//! success, warning and error inks, and the high-contrast flag. The specimen is `cargo test -p
//! mdshared-ui propgrid_checklist_sheet -- --ignored`.
//!
//! Layout tests use numbers alone; pixel tests compare two renderings of the same grid, or the
//! colour a glyph is drawn in against the palette's, and take every limit from measured widths,
//! never from a font's.

use super::type_tests::{frozen_draw, frozen_measure, palettes};
use super::*;
use crate::cover::contrast;
use crate::gfx::Gfx;
use crate::glyph;
use crate::theme::{DARK, LIGHT};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;

const SENTENCE: &str =
    "Profile folder stays in AppData, and Purge leaves it for you to decide about later";
const LINE: f32 = 18.0;
const SIZE: f32 = 14.0;
const NOTE: f32 = 12.5;

/// The recipe of the module's "Checklist rows": three rows and a row with nothing before it.
fn checklist(size: Option<f32>) -> PropGrid {
    let mut g = PropGrid::new().with_note_size(NOTE);
    if let Some(s) = size {
        g = g.with_lead_icon_size(s);
    }
    let w = g.lead_width();
    let mut g = g.with_columns(w, 0.0);
    let a = g.row("", SENTENCE);
    let b = g.row("", "Uninstaller removes program files");
    let c = g.row("", "No user data in AppData");
    let d = g.row("", "Windows features it enabled are not Purge's to remove");
    g.set_lead_icon(a, Some(glyph::WARN));
    g.set_lead_tone(a, Some(Tone::Warning));
    g.set_note(a, "2.1 GB");
    g.set_lead_icon(b, Some(glyph::CHECK));
    g.set_lead_tone(b, Some(Tone::Success));
    g.set_note(b, "252 MB");
    g.set_lead_icon(c, Some(glyph::CHECK));
    g.set_lead_tone(c, Some(Tone::from(Severity::Success)));
    g.set_lead_icon(d, Some(glyph::INFO));
    g
}

fn numbers(g: &PropGrid, width: f32, lines: f32) -> Layout {
    let widths = vec![0.0; g.len()];
    let notes = vec![40.0; g.len()];
    g.layout_parts(8.0, 8.0, width, &widths, &notes, LINE, |_, _| lines * LINE)
}

// ---- The geometry the recipe relies on -------------------------------------------------------

#[test]
fn a_checklist_row_has_its_glyph_at_the_left_its_note_at_the_right_and_its_value_after_the_glyph() {
    for size in [None, Some(SIZE), Some(12.0)] {
        for width in [330.0, 280.0, 248.0, 120.0] {
            let g = checklist(size);
            let l = numbers(&g, width, 3.0);
            let lead_w = g.lead_width();
            assert_eq!(g.columns(), Some((lead_w, 0.0)));
            for i in 0..g.len() {
                let place = l.place(i).unwrap();
                let parts = g.parts(&l, i);
                assert_eq!(
                    place.value.x,
                    place.row.x + lead_w,
                    "value {size:?} {width}"
                );
                assert_eq!(place.row.h, 3.0 * LINE, "three lines tall");
                if let Some(lead) = parts.lead {
                    assert_eq!(lead.x, place.row.x, "the glyph is at the row's left");
                    assert_eq!(lead.cy(), place.label.cy(), "on the first line");
                    assert_eq!(lead.w, g.lead_icon_size());
                }
                if let Some(note) = parts.note {
                    assert_eq!(note.y, place.row.y);
                    assert_eq!(note.h, LINE);
                    assert!((note.right() - place.row.right()).abs() < 1e-3);
                }
            }
            // The last row has no note and the first has one: both have the same value column.
            assert!(g.parts(&l, 3).note.is_none());
            assert!(g.parts(&l, 0).note.is_some());
        }
    }
}

#[test]
fn a_row_with_no_lead_still_has_its_value_where_the_others_have_theirs() {
    let mut g = PropGrid::new().with_lead_icon_size(SIZE);
    let w = g.lead_width();
    g = g.with_columns(w, 0.0);
    let a = g.row("", "with");
    let b = g.row("", "without");
    g.set_lead_icon(a, Some(glyph::CHECK));
    let l = numbers(&g, 250.0, 1.0);
    assert_eq!(l.place(a).unwrap().value.x, l.place(b).unwrap().value.x);
    assert!(g.parts(&l, b).lead.is_none());
}

// ---- The figure is never elided in normal use ------------------------------------------------

#[test]
fn a_figure_of_one_short_quantity_is_drawn_whole_in_a_pane_of_280_px() {
    let mut bmp = Bitmap::new(4, 4);
    let mut gfx = Gfx::new();
    for scale in [1.0, 1.5] {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for figure in [
            "252 MB",
            "2.1 GB",
            "19 values",
            "9 keys",
            "1 task",
            "a few keys",
            "142 MB",
        ] {
            // 280 px pane, 16 px of card padding on each side.
            let mut g = PropGrid::new()
                .with_note_size(NOTE)
                .with_lead_icon_size(SIZE);
            let w = g.lead_width();
            g = g.with_columns(w, 0.0);
            let r = g.row("", SENTENCE);
            g.set_lead_icon(r, Some(glyph::CHECK));
            g.set_note(r, figure);
            let l = measure(&mut p, &LIGHT, &g, 16.0, 0.0, 280.0 - 32.0);
            let cell = g.parts(&l, r).note.unwrap();
            let own = p.measure(Face::Ui, NOTE, figure);
            assert!(
                cell.w >= own - 0.01,
                "{figure}: cell {} < text {own}",
                cell.w
            );
            assert_eq!(p.elide(Face::Ui, NOTE, figure, cell.w), figure, "{figure}");
        }
    }
}

#[test]
fn a_compound_figure_is_cut_with_an_ellipsis_only_at_the_note_share_and_never_runs_into_the_value()
{
    let mut bmp = Bitmap::new(4, 4);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let figure = "1,204 files \u{b7} 3.2 GB of leftovers in the profile folder";
    let mut g = PropGrid::new()
        .with_note_size(NOTE)
        .with_lead_icon_size(SIZE);
    let w = g.lead_width();
    g = g.with_columns(w, 0.0);
    let r = g.row("", SENTENCE);
    g.set_note(r, figure);
    let l = measure(&mut p, &LIGHT, &g, 0.0, 0.0, 248.0);
    let place = l.place(r).unwrap();
    let cell = g.parts(&l, r).note.unwrap();
    let column = place.row.right() - place.value.x;
    assert!(
        cell.w <= column * NOTE_SHARE + 1.0, // the layout rounds a width up to a whole pixel
        "{} of {column}",
        cell.w
    );
    let cut = p.elide(Face::Ui, NOTE, figure, cell.w);
    assert_ne!(cut, figure, "this one is too long on purpose");
    assert!(cut.ends_with('\u{2026}'));
    assert!(p.measure(Face::Ui, NOTE, &cut) <= cell.w + 0.01);
    assert!(
        cell.x >= place.value.right() - 0.01,
        "the note starts after the value's cell"
    );
}

// ---- Getters and the nonsense ----------------------------------------------------------------

#[test]
fn a_rows_lead_tone_is_none_until_set_and_set_with_and_none_round_trip() {
    let mut g = PropGrid::new();
    g.heading("H");
    let r = g.row("a", "b");
    assert_eq!(g.lead_tone(r), None);
    g.set_lead_tone(r, Some(Tone::Error));
    assert_eq!(g.lead_tone(r), Some(Tone::Error));
    g.set_lead_tone(r, None);
    assert_eq!(g.lead_tone(r), None);
    let g = g.with_lead_tone(r, Tone::Warning);
    assert_eq!(g.lead_tone(r), Some(Tone::Warning));
}

#[test]
fn a_heading_and_an_index_past_the_end_have_no_lead_tone_and_are_left_alone() {
    let mut g = PropGrid::new();
    let h = g.heading("H");
    g.row("a", "b");
    let before = g.clone();
    g.set_lead_tone(h, Some(Tone::Success));
    g.set_lead_tone(99, Some(Tone::Success));
    g.set_lead_tone(usize::MAX, None);
    assert_eq!(g, before);
    assert_eq!(g.lead_tone(h), None);
    assert_eq!(g.lead_tone(99), None);
    assert_eq!(PropGrid::new().lead_tone(0), None);
}

#[test]
fn high_contrast_is_off_by_default_and_follows_what_it_is_told() {
    let mut g = PropGrid::new();
    assert!(!g.high_contrast());
    g.set_high_contrast(true);
    assert!(g.high_contrast());
    g.set_high_contrast(false);
    assert!(!g.high_contrast());
}

#[test]
fn a_severity_has_the_tone_of_its_ink() {
    assert_eq!(Tone::from(Severity::Info), Tone::Accent);
    assert_eq!(Tone::from(Severity::Success), Tone::Success);
    assert_eq!(Tone::from(Severity::Warning), Tone::Warning);
    assert_eq!(Tone::from(Severity::Error), Tone::Error);
    for (_, pal) in palettes() {
        for sev in [
            Severity::Info,
            Severity::Success,
            Severity::Warning,
            Severity::Error,
        ] {
            assert_eq!(
                Tone::from(sev).colour(&pal),
                severity_colors(sev, &pal).ink,
                "{sev:?}"
            );
        }
    }
}

#[test]
fn the_old_tones_have_the_same_colour_with_or_without_the_high_contrast_flag() {
    for (_, pal) in palettes() {
        for t in [Tone::Text, Tone::Muted, Tone::Accent] {
            assert_eq!(t.ink(&pal, true), t.colour(&pal));
            assert_eq!(t.ink(&pal, false), t.colour(&pal));
        }
    }
}

#[test]
fn nonsense_widths_and_empty_grids_give_numbers_for_a_checklist() {
    let g = checklist(Some(SIZE));
    for width in [f32::NAN, f32::INFINITY, -5.0, 0.0, 1.0, 10.0, 40.0] {
        let l = numbers(&g, width, 2.0);
        for i in 0..g.len() {
            let place = l.place(i).unwrap();
            let parts = g.parts(&l, i);
            assert!(place.value.w >= 0.0 && place.value.w.is_finite(), "{width}");
            assert!(place.row.h.is_finite());
            if let Some(n) = parts.note {
                assert!(n.w >= 0.0 && n.w.is_finite());
                assert!(n.right() <= place.row.right() + 0.01);
            }
        }
    }
    assert!(numbers(&PropGrid::new(), 100.0, 1.0).places.is_empty());
}

#[test]
fn a_narrow_pane_leaves_the_glyph_and_the_note_inside_the_row_and_apart() {
    let mut bmp = Bitmap::new(4, 4);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let g = checklist(Some(SIZE));
    // Down to the room the glyph itself has: a pane narrower than `lead_width` has nowhere to
    // put the glyph in and the grid's existing arithmetic hangs it to the left of the row.
    for width in [248.0, 120.0, 60.0, g.lead_width()] {
        let l = measure(&mut p, &LIGHT, &g, 16.0, 0.0, width);
        for i in 0..g.len() {
            let place = l.place(i).unwrap();
            let parts = g.parts(&l, i);
            if let Some(n) = parts.note {
                assert!(n.right() <= place.row.right() + 0.01, "{width}");
                assert!(
                    n.x + 0.01 >= place.value.right().min(place.row.right()),
                    "{width}"
                );
            }
            if let Some(lead) = parts.lead {
                assert!(
                    lead.x >= place.row.x - 0.01,
                    "{width}: {lead:?} {:?}",
                    place.row
                );
            }
        }
    }
}

// ---- Pixels ----------------------------------------------------------------------------------

const PW: f32 = 280.0;
const PH: f32 = 170.0;

fn render(pal: &Palette, g: &PropGrid, scale: f32) -> (Bitmap, Layout) {
    let mut bmp = Bitmap::new((PW * scale) as u32, (PH * scale) as u32);
    let mut gfx = Gfx::new();
    let layout;
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, PW, PH), pal.pane);
        layout = measure(&mut p, pal, g, 16.0, 8.0, PW - 32.0);
        draw(&mut p, pal, g, &layout, false);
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

fn inside(d: (u32, u32), r: Rect, scale: f32) -> bool {
    let x = d.0 as f32;
    let y = d.1 as f32;
    x >= (r.x * scale).floor() - 1.0
        && x < (r.right() * scale).ceil() + 1.0
        && y >= (r.y * scale).floor() - 1.0
        && y < (r.bottom() * scale).ceil() + 1.0
}

/// A grid whose rows all have a check, none with a tone of its own.
fn ticks() -> PropGrid {
    let mut g = PropGrid::new()
        .with_lead_icon_size(SIZE)
        .with_note_size(NOTE);
    let w = g.lead_width();
    g = g.with_columns(w, 0.0);
    for (s, n) in [
        ("Uninstaller removes program files", "252 MB"),
        ("Profile folder stays", "2.1 GB"),
        ("No user data", ""),
    ] {
        let r = g.row("", s);
        g.set_lead_icon(r, Some(glyph::CHECK));
        g.set_note(r, n);
    }
    g
}

#[test]
fn a_grid_that_uses_no_new_option_draws_as_before_with_the_high_contrast_flag_on_or_off() {
    for (name, pal) in palettes() {
        for scale in [1.0, 1.5] {
            for hc_on in [false, true] {
                let mut g = super::type_tests::contact();
                g.set_high_contrast(hc_on);
                let mut a = Bitmap::new((330.0 * scale) as u32, (260.0 * scale) as u32);
                let mut b = Bitmap::new(a.width, a.height);
                let mut gfx = Gfx::new();
                {
                    let mut p = Painter::new(&mut a, &mut gfx, scale);
                    p.fill(Rect::new(0.0, 0.0, 330.0, 260.0), pal.page);
                    let l = measure(&mut p, &pal, &g, 8.0, 8.0, 300.0);
                    draw(&mut p, &pal, &g, &l, true);
                }
                {
                    let mut p = Painter::new(&mut b, &mut gfx, scale);
                    p.fill(Rect::new(0.0, 0.0, 330.0, 260.0), pal.page);
                    let l = frozen_measure(&mut p, &pal, &g, 8.0, 8.0, 300.0);
                    frozen_draw(&mut p, &pal, &g, &l, true);
                }
                assert!(diff(&a, &b).is_empty(), "{name} {scale} hc={hc_on}");
            }
        }
    }
}

#[test]
fn a_rows_own_lead_tone_draws_its_glyph_as_the_grid_wide_tone_does_and_touches_nothing_else() {
    for (name, pal) in palettes() {
        for scale in [1.0, 1.5] {
            for tone in [
                Tone::Success,
                Tone::Warning,
                Tone::Error,
                Tone::Accent,
                Tone::Text,
            ] {
                let base = ticks();
                let own = ticks().with_lead_tone(1, tone);
                let wide = ticks().with_lead_icon_tone(tone);
                let (b, l) = render(&pal, &base, scale);
                let (o, _) = render(&pal, &own, scale);
                let (w, _) = render(&pal, &wide, scale);
                let lead = own.parts(&l, 1).lead.unwrap();
                for d in diff(&b, &o) {
                    assert!(inside(d, lead, scale), "{name} {scale} {tone:?}: {d:?}");
                }
                // Inside that glyph's square the two agree; outside it the wide one differs.
                for d in diff(&o, &w) {
                    assert!(!inside(d, lead, scale), "{name} {scale} {tone:?}: {d:?}");
                }
            }
        }
    }
}

#[test]
fn a_rows_own_lead_tone_changes_the_glyph_when_the_ink_differs_from_muted() {
    for (name, pal) in palettes() {
        let (b, l) = render(&pal, &ticks(), 1.0);
        let (o, _) = render(&pal, &ticks().with_lead_tone(0, Tone::Success), 1.0);
        let differs = Tone::Success.colour(&pal) != pal.muted;
        assert_eq!(!diff(&b, &o).is_empty(), differs, "{name}");
        let _ = l;
    }
}

#[test]
fn taking_a_rows_lead_tone_away_restores_the_grids_pixel_for_pixel() {
    for (name, pal) in palettes() {
        for scale in [1.0, 1.5] {
            let plain = ticks().with_lead_icon_tone(Tone::Accent);
            let mut set = plain.clone().with_lead_tone(1, Tone::Error);
            let (a, _) = render(&pal, &plain, scale);
            set.set_lead_tone(1, None);
            let (b, _) = render(&pal, &set, scale);
            assert!(diff(&a, &b).is_empty(), "{name} {scale}");
        }
    }
}

/// The mean colour of the pixels in the glyph's square that are far from the pane: for a thick
/// enough stroke at 3x this is the ink.
fn inked(b: &Bitmap, r: Rect, scale: f32, pane: Rgb) -> Vec<[u8; 3]> {
    let mut out = Vec::new();
    for y in (r.y * scale) as u32..(r.bottom() * scale) as u32 {
        for x in (r.x * scale) as u32..(r.right() * scale) as u32 {
            let i = ((y * b.width + x) * 4) as usize;
            let c = [b.pixels[i + 2], b.pixels[i + 1], b.pixels[i]];
            if c != pane {
                out.push(c);
            }
        }
    }
    out
}

#[test]
fn a_palette_not_recognised_as_high_contrast_gets_the_high_contrast_ink_when_the_grid_is_told() {
    let other = [200, 30, 120];
    for base in [HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT] {
        let pal = Palette {
            accent: other,
            ..base
        };
        for sev in [Severity::Success, Severity::Warning, Severity::Error] {
            let tone = Tone::from(sev);
            let want = severity_colors_in(sev, &pal, true).ink;
            // The glyph in `tone` in a told grid is the glyph in a palette whose muted is that ink.
            let told = {
                let mut g = ticks().with_lead_tone(0, tone);
                g.set_high_contrast(true);
                g
            };
            let swapped = Palette { muted: want, ..pal };
            let (a, l) = render(&pal, &told, 1.0);
            let (b, _) = render(&swapped, &ticks(), 1.0);
            let lead = told.parts(&l, 0).lead.unwrap();
            for d in diff(&a, &b) {
                assert!(!inside(d, lead, 1.0), "{sev:?}: {d:?}");
            }
            let px = inked(&a, lead, 1.0, pal.pane);
            assert!(!px.is_empty());
            // The ink of the stroke's core is exactly the ink asked for.
            assert!(
                px.contains(&want),
                "{sev:?}: the ink {want:?} is in the glyph"
            );
        }
    }
}

#[test]
fn the_label_note_and_button_tones_take_the_severity_inks_too() {
    let pal = DARK;
    for tone in [Tone::Success, Tone::Warning, Tone::Error] {
        let ink = tone.colour(&pal);
        let mut g = PropGrid::new().with_note_size(14.0).with_note_tone(tone);
        let r = g.row("", "");
        g.set_note(r, "work");
        let swapped = Palette { muted: ink, ..pal };
        let plain = {
            let mut g = PropGrid::new().with_note_size(14.0);
            let r = g.row("", "");
            g.set_note(r, "work");
            g
        };
        let (a, _) = render(&pal, &g, 1.0);
        let (b, _) = render(&swapped, &plain, 1.0);
        assert!(diff(&a, &b).is_empty(), "{tone:?}");
    }
}

// ---- Contrast --------------------------------------------------------------------------------

#[test]
fn the_severity_inks_read_at_three_to_one_on_the_pane_the_page_and_the_popup() {
    let sets: [(&str, Palette); 4] = [
        ("light", LIGHT),
        ("dark", DARK),
        ("hc light", HIGH_CONTRAST_LIGHT),
        ("hc dark", HIGH_CONTRAST_DARK),
    ];
    for (name, pal) in sets {
        // The flag says the palette is a high-contrast one: it is not told of the two ordinary
        // palettes, whose danger ink is meant for their own surfaces (see the module doc).
        let flags: &[bool] = if name.starts_with("hc") {
            &[false, true]
        } else {
            &[false]
        };
        for &hc_flag in flags {
            for tone in [Tone::Success, Tone::Warning, Tone::Error, Tone::Accent] {
                let ink = tone.ink(&pal, hc_flag);
                for (gname, ground) in
                    [("pane", pal.pane), ("page", pal.page), ("popup", pal.popup)]
                {
                    let c = contrast(ink, ground);
                    assert!(c >= 3.0, "{name} hc={hc_flag} {tone:?} on {gname}: {c}");
                }
            }
        }
    }
}

// ---- Specimen --------------------------------------------------------------------------------

/// Purge's details pane, "What Purge expects": a 330 px card of the pane colour on the page,
/// the checklist of the mockup (a tick, a warning, a note), light, dark and both high-contrast
/// palettes, at 100% and 150%. Writes PNGs to `TK16_SPECIMEN_DIR`, else
/// `target/specimen`: `propgrid-checklist-<palette>-<100|150>.png`.
#[test]
#[ignore]
fn propgrid_checklist_sheet() {
    let out = std::env::var_os("TK16_SPECIMEN_DIR").map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen"),
        std::path::PathBuf::from,
    );
    std::fs::create_dir_all(&out).unwrap();
    let rows: [(&str, &str, &str, Tone, &str); 5] = [
        (
            "Uninstaller removes program files",
            "252 MB",
            glyph::CHECK,
            Tone::Success,
            "",
        ),
        (
            "Profile folder stays in AppData",
            "2.1 GB",
            glyph::WARN,
            Tone::Warning,
            "",
        ),
        (
            "Registry values and file associations may stay",
            "19 values",
            glyph::WARN,
            Tone::Warning,
            "",
        ),
        (
            "Background update task may stay",
            "1 task",
            glyph::WARN,
            Tone::Warning,
            "",
        ),
        (
            "Windows features it enabled are not Purge\u{2019}s to remove",
            "",
            glyph::INFO,
            Tone::Muted,
            "",
        ),
    ];
    let names = ["light", "dark", "hc-light", "hc-dark"];
    for (k, (_, pal)) in palettes().iter().enumerate() {
        for (scale, tag) in [(1.0f32, "100"), (1.5, "150")] {
            let (w, h) = (360.0f32, 230.0f32);
            let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            p.fill(Rect::new(0.0, 0.0, w, h), pal.page);
            let card = Rect::new(15.0, 10.0, 330.0, h - 20.0);
            p.fill(card, pal.pane);
            p.text(
                Face::Semibold,
                13.0,
                card.x + 16.0,
                card.y + 22.0,
                "What Purge expects",
                pal.text,
                200.0,
            );
            p.text(
                Face::Ui,
                11.5,
                card.right() - 16.0 - 130.0,
                card.y + 22.0,
                "from its record \u{b7} estimate",
                pal.muted,
                130.0,
            );
            let mut g = PropGrid::new()
                .with_lead_icon_size(14.0)
                .with_note_size(12.5)
                .with_row_pitch(21.0);
            let w = g.lead_width();
            g = g.with_columns(w, 0.0);
            for (t, n, glyph, tone, _) in rows {
                let r = g.row("", t);
                g.set_lead_icon(r, Some(glyph));
                if tone != Tone::Muted {
                    g.set_lead_tone(r, Some(tone));
                }
                g.set_note(r, n);
            }
            g.set_high_contrast(k >= 2);
            let l = measure(&mut p, pal, &g, card.x + 16.0, card.y + 40.0, card.w - 32.0);
            draw(&mut p, pal, &g, &l, false);
            bmp.write_png(&out.join(format!("propgrid-checklist-{}-{tag}.png", names[k])))
                .unwrap();
        }
    }
}
