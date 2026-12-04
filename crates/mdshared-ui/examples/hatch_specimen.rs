//! A headless sheet for Purge's TK-12: `cargo run --release -p mdshared-ui --example
//! hatch_specimen`. Writes `hatch-{light,dark,hc-light,hc-dark}-{100,150,200}.png` under
//! `$CARGO_TARGET_DIR/specimen` (or `target/specimen`): hatched tiles in both slants, the legend
//! key, the weak band, drive bars and dashed frames, beside the CSS of the mockup's looks. No
//! window, clock, external assets or account is used.

use mdshared_text::Bitmap;
use mdshared_ui::gfx::{Face, Gfx, Hatch, Painter, Path, Rect, mix};
use mdshared_ui::theme::{DARK, LIGHT, Palette};
use mdshared_ui::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT, hatch_ink};

const W: f32 = 640.0;
const H: f32 = 400.0;

fn caption(p: &mut Painter, pal: &Palette, x: f32, y: f32, text: &str) {
    p.text(Face::Ui, 11.0, x, y, text, pal.muted, W - x - 12.0);
}

/// A Footprint tile: its colour, the mockup's `#0002` tint and 1px top line over the hatched
/// share `frac` from the bottom.
fn tile(p: &mut Painter, pal: &Palette, r: Rect, colour: [u8; 3], frac: f32, rising: bool) {
    p.rbox(r, 4.0, colour);
    let h = Rect::new(r.x, r.y + r.h * (1.0 - frac), r.w, r.h * frac);
    p.rbox_a(h, 0.0, [0, 0, 0], 0.13);
    p.fill(
        Rect::new(h.x, h.y, h.w, 1.0),
        mix(colour, [255, 255, 255], 0.53),
    );
    let look = hatch_ink(
        pal,
        pal.text == HIGH_CONTRAST_DARK.text || pal.text == HIGH_CONTRAST_LIGHT.text,
        Hatch::new([255, 255, 255]).alpha(0.27).rising(rising),
    );
    p.hatch(h, 0.0, look);
}

fn sheet(pal: &Palette, hc: bool, scale: f32) -> Bitmap {
    let mut bmp = Bitmap::new((W * scale) as u32, (H * scale) as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    p.fill(Rect::new(0.0, 0.0, W, H), pal.page);
    let ink = |h: Hatch| hatch_ink(pal, hc, h);
    let tint = mix(pal.accent, pal.page, 0.3);

    caption(
        &mut p,
        pal,
        16.0,
        8.0,
        "tiles: #0002 tint, 1px top line, hatch white .27, 7 / 1.5 (CSS 135deg = rising)",
    );
    tile(
        &mut p,
        pal,
        Rect::new(16.0, 28.0, 120.0, 90.0),
        tint,
        0.6,
        true,
    );
    tile(
        &mut p,
        pal,
        Rect::new(146.0, 28.0, 120.0, 90.0),
        tint,
        0.6,
        false,
    );
    // Two touching tiles join up into one set of stripes.
    let a = Rect::new(276.0, 28.0, 60.0, 90.0);
    let b = Rect::new(336.0, 28.0, 60.0, 90.0);
    for r in [a, b] {
        p.rbox(r, 0.0, tint);
        p.hatch(r, 0.0, ink(Hatch::new([255, 255, 255]).alpha(0.27)));
    }
    caption(&mut p, pal, 16.0, 122.0, "rising, falling");
    caption(&mut p, pal, 276.0, 122.0, "two touching tiles, no seam");

    // The legend key, the weak band and drive bars.
    caption(&mut p, pal, 16.0, 148.0, "key: muted 6 / 2, 22x10");
    let key = Rect::new(16.0, 168.0, 22.0, 10.0);
    p.frame(key, 2.0, pal.page, pal.muted);
    p.hatch(
        Rect::new(17.0, 169.0, 20.0, 8.0),
        1.0,
        ink(Hatch::new(pal.muted).pitch(6.0).stroke(2.0)),
    );
    caption(&mut p, pal, 44.0, 166.0, "estimated");

    caption(&mut p, pal, 220.0, 148.0, "bars: safe / weak / protected");
    for (i, (acc, weak)) in [(0.22, 0.04), (0.5, 0.25), (0.3, 0.6)]
        .into_iter()
        .enumerate()
    {
        let y = 168.0 + i as f32 * 20.0;
        let track = Rect::new(220.0, y, 300.0, 10.0);
        p.rbox(track, 3.0, pal.line);
        let w1 = 300.0 * acc;
        p.rbox(Rect::new(220.0, y, w1, 10.0), 3.0, pal.accent);
        let wb = Rect::new(220.0 + w1, y, 300.0 * weak, 10.0);
        p.hatch(wb, 0.0, ink(Hatch::new(pal.warn).pitch(5.0).stroke(2.0)));
    }

    // Dashed frames.
    caption(
        &mut p,
        pal,
        16.0,
        232.0,
        "frame_dashed: inset 10, radius 10, width 2, dash 6, gap 6, accent",
    );
    let zone = Rect::new(16.0, 252.0, 260.0, 120.0);
    p.frame_dashed(
        Rect::new(zone.x + 10.0, zone.y + 10.0, zone.w - 20.0, zone.h - 20.0),
        10.0,
        2.0,
        6.0,
        6.0,
        pal.accent,
    );
    p.frame_dashed(
        Rect::new(296.0, 252.0, 90.0, 50.0),
        0.0,
        1.0,
        4.0,
        3.0,
        pal.muted,
    );
    p.frame_dashed(
        Rect::new(400.0, 252.0, 130.9, 63.4),
        6.0,
        1.5,
        5.0,
        4.0,
        pal.text,
    );
    caption(&mut p, pal, 296.0, 308.0, "radius 0 / 4 / off-grid");
    let wave = Path::new()
        .move_to(300.0, 350.0)
        .curve_to((340.0, 320.0), (380.0, 380.0), 420.0, 350.0)
        .quad_to(450.0, 325.0, 480.0, 350.0);
    // A sub-pixel dash under the accent one: the ticks show it fades, not drops, below 1 px.
    p.stroke_path_dashed(&wave, 2.0, 0.75, 0.75, pal.text, 1.0);
    p.stroke_path_dashed(&wave, 2.0, 6.0, 4.0, pal.accent, 1.0);
    p.text(Face::Ui, 12.0, 100.0, 305.0, "Drop here", pal.text, 120.0);
    bmp
}

fn main() -> std::io::Result<()> {
    let root = std::env::var_os("CARGO_TARGET_DIR").map_or_else(
        || std::path::PathBuf::from("target"),
        std::path::PathBuf::from,
    );
    let dir = root.join("specimen");
    std::fs::create_dir_all(&dir)?;
    let pals = [
        ("light", &LIGHT, false),
        ("dark", &DARK, false),
        ("hc-light", &HIGH_CONTRAST_LIGHT, true),
        ("hc-dark", &HIGH_CONTRAST_DARK, true),
    ];
    for (name, pal, hc) in pals {
        for (scale, tag) in [(1.0, "100"), (1.5, "150"), (2.0, "200")] {
            let path = dir.join(format!("hatch-{name}-{tag}.png"));
            sheet(pal, hc, scale).write_png(&path)?;
            println!("{}", path.display());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "writes the specimen PNGs for visual review"]
    fn tk12_hatch_specimen() {
        super::main().unwrap();
    }
}
