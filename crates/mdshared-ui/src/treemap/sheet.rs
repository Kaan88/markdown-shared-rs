//! The sheet of a Footprint treemap for a person to look at, comparable to Purge's mockup 09:
//! `TK11_SPECIMEN_DIR=<dir> cargo test --release -p mdshared-ui treemap_sheet -- --ignored`
//! writes `footprint-{light,dark,hc-light,hc-dark}-{100,150}.png` under `<dir>` (default
//! `target/specimen/tk11`). The programs are the mockup's own.

use super::*;
use crate::focus::draw_ring;
use crate::gfx::{Face, Gfx, Hatch, Painter, rgb};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT, hatch_ink};
use mdshared_text::Bitmap;

const TILES: [u32; 10] = [
    0x0F6CBD, 0x8764B8, 0xC239B3, 0xCA5010, 0x498205, 0x038387, 0x986F0B, 0x4F6BED, 0x3B3B3B,
    0xC4314B,
];

fn colour_of(publisher: &str) -> Rgb {
    let h = publisher.bytes().fold(0x811c_9dc5_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    rgb(TILES[h as usize % TILES.len()])
}

/// Name, publisher, megabytes, expected leftovers in megabytes (None: not known).
const PROGRAMS: [(&str, &str, f64, Option<f64>); 26] = [
    ("7-Zip 24.08 (x64)", "Igor Pavlov", 5.6, Some(3.0)),
    ("Adobe Acrobat Reader", "Adobe", 812.0, Some(0.0)),
    ("Audacity", "Audacity Team", 96.0, Some(18.0)),
    ("Discord", "Discord Inc.", 389.0, Some(1200.0)),
    ("Docker Desktop", "Docker Inc.", 3400.0, Some(6000.0)),
    ("GIMP 3.0.6", "The GIMP Team", 1300.0, Some(0.0)),
    ("Git", "The Git Development Community", 342.0, None),
    ("HandBrake", "The HandBrake Team", 88.0, Some(2.0)),
    ("KeePassXC", "KeePassXC Team", 61.0, Some(0.0)),
    (
        "Microsoft .NET Runtime 10.0.1",
        "Microsoft Corporation",
        74.0,
        None,
    ),
    ("Microsoft Edge", "Microsoft Corporation", 702.0, None),
    (
        "Microsoft Visual Studio Code",
        "Microsoft Corporation",
        412.0,
        Some(140.0),
    ),
    ("Mozilla Firefox", "Mozilla", 252.0, Some(2100.0)),
    ("Mozilla Thunderbird", "Mozilla", 268.0, Some(1400.0)),
    ("Notepad++ (64-bit x64)", "Notepad++ Team", 16.0, Some(1.0)),
    ("OBS Studio", "OBS Project", 364.0, Some(220.0)),
    ("Obsidian", "Obsidian", 412.0, None),
    ("paint.net", "dotPDN LLC", 205.0, Some(0.0)),
    (
        "Python 3.12.7 (64-bit)",
        "Python Software Foundation",
        112.0,
        Some(40.0),
    ),
    (
        "Python Launcher",
        "Python Software Foundation",
        1.3,
        Some(0.0),
    ),
    ("Signal", "Signal Messenger, LLC", 410.0, Some(900.0)),
    ("Spotify", "Spotify AB", 318.0, Some(1600.0)),
    ("VLC media player", "VideoLAN", 180.0, Some(0.0)),
    ("WinSCP", "Martin Prikryl", 98.0, Some(1.0)),
    (
        "Zoom Workplace",
        "Zoom Communications, Inc.",
        312.0,
        Some(19.0),
    ),
    ("Zotero", "Corporation for Digital Scholarship", 290.0, None),
];

fn size(mb: f64) -> String {
    if mb >= 1000.0 {
        format!("{:.1} GB", mb / 1000.0)
    } else if mb >= 10.0 {
        format!("{} MB", mb.round())
    } else {
        format!("{:.1} MB", mb)
    }
}

fn sheet(pal: &Palette, hc: bool, scale: f32) -> Bitmap {
    let (w, h) = (900.0_f32, 540.0_f32);
    let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    p.fill(Rect::new(0.0, 0.0, w, h), pal.page);
    let card = Rect::new(16.0, 16.0, w - 32.0, h - 32.0);
    p.rbox(card, 8.0, pal.pane);
    p.text(
        Face::Semibold,
        13.0,
        card.x + 14.0,
        card.y + 20.0,
        "Footprint",
        pal.text,
        300.0,
    );
    p.text(
        Face::Ui,
        12.0,
        card.x + 100.0,
        card.y + 20.0,
        "area is the disk space a program takes",
        pal.muted,
        500.0,
    );
    let map = Rect::new(
        card.x + 8.0,
        card.y + 40.0,
        card.w - 16.0,
        card.h - 40.0 - 44.0,
    );
    let items: Vec<(usize, f64)> = PROGRAMS.iter().enumerate().map(|(i, p)| (i, p.2)).collect();
    let opts = Options::new()
        .layout(Layout::Balanced { flip: 1.7 })
        .gap(3.0)
        .group_below(0.012)
        .snap(f64::from(1.0 / scale) as f32);
    let tiles = layout(map.inset(1.5), &items, &opts);
    let (selected, hovered, focused, inspected) = (12usize, 21usize, 20usize, 3usize);
    for t in &tiles {
        let (name, fill, hatch, label, value);
        match t.key {
            Some(k) => {
                let (n, publisher, mb, lo) = PROGRAMS[k];
                name = n.to_string();
                fill = tile_fill(pal, colour_of(publisher));
                hatch = lo.map_or(0.0, |lo| (lo / mb).min(1.0) as f32);
                label = name.as_str();
                value = size(mb);
            }
            None => {
                name = format!("{} smaller programs", t.count());
                fill = tile_fill(pal, rgb(0x3B3B3B));
                hatch = 0.0;
                label = name.as_str();
                value = size(t.weight);
            }
        }
        let look = TileLook::new(fill)
            .hatch(hatch)
            .label(label)
            .value(&value)
            .hover(t.key == Some(hovered))
            .selected(t.key == Some(selected))
            .inspected(t.key == Some(inspected))
            .band_line_inside_only(true)
            .high_contrast(hc)
            .min_label_share(0.09);
        draw_tile(&mut p, pal, t, &look);
    }
    if let Some(i) = position(&tiles, Some(focused)) {
        draw_ring(&mut p, pal, tiles[i].rect, 5.0);
    }
    // The legend row the application draws: the hatch key and a count.
    let y = card.bottom() - 22.0;
    let key = Rect::new(card.x + 14.0, y - 5.0, 22.0, 10.0);
    p.rbox(key, 2.0, pal.pane);
    p.hatch(
        key,
        2.0,
        hatch_ink(pal, hc, Hatch::new(pal.muted).pitch(6.0).stroke(2.0)),
    );
    p.outline(key, 2.0, pal.muted);
    p.text(
        Face::Ui,
        12.0,
        key.right() + 8.0,
        y,
        "Hatched: expected leftovers (estimate, clamped to the tile)",
        pal.muted,
        520.0,
    );
    p.text(
        Face::Ui,
        12.0,
        card.right() - 330.0,
        y,
        "Tiles under 1.2% of the total are grouped in one tile",
        pal.muted,
        316.0,
    );
    bmp
}

#[test]
#[ignore = "writes PNGs for a person to look at"]
fn treemap_sheet_footprint_in_four_palettes_at_two_scales() {
    let dir = std::env::var_os("TK11_SPECIMEN_DIR").map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen/tk11"),
        std::path::PathBuf::from,
    );
    std::fs::create_dir_all(&dir).unwrap();
    for (name, pal, hc) in [
        ("light", &crate::theme::LIGHT, false),
        ("dark", &crate::theme::DARK, false),
        ("hc-light", &HIGH_CONTRAST_LIGHT, true),
        ("hc-dark", &HIGH_CONTRAST_DARK, true),
    ] {
        for (scale, sfx) in [(1.0, "100"), (1.5, "150")] {
            sheet(pal, hc, scale)
                .write_png(&dir.join(format!("footprint-{name}-{sfx}.png")))
                .unwrap();
        }
    }
}
