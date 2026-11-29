//! The text-sharpness comparison sheet (roadmap TS2 to TS6), with no window:
//! `cargo run --release -p mdshared-ui --features term --example text_sheet [-- <out dir>]`.
//!
//! It draws the same interface text once per rendering option, side by side, so the owner can
//! decide the "Text sharpness" rows of `docs/ROADMAP.md` by looking. Each column is one option;
//! each panel holds the same things: a settings row (13 px), a menu item (13.5 px, the menu's
//! size, with a 12 px shortcut), two lines of body text (15 px), 11 and 12 px captions, and five
//! lines of a terminal grid in the monospace font (box drawing, digits and `il1|O0`). The panels
//! are drawn twice: dark text on the light palette, then light text on the dark palette. Under
//! them a strip shows one word of each column four times enlarged, pixel for pixel.
//!
//! One PNG per scale (100%, 125%, 150%), each pixel a device pixel: open it at 100% zoom.
//! They go to `<out dir>/text-100.png` and so on (by default `target/sheets` under the
//! repository), with a `README.txt` that says what each column is and the system's settings.
//!
//! The columns:
//!
//! - today: the painter as it is on `main`.
//! - TS2: the font size laid out at the whole device size nearest the scaled one (13 px at 125%
//!   is 16 device px, not 16.25), so it is hinted. Done here, by asking the painter for the
//!   logical size whose device size is whole; nothing in the library.
//! - TS3: glyphs of text under 14 px (at 100%; 14 times the scale in device px) on whole pixels
//!   instead of quarter pixels. The terminal grid already puts each character on a whole pixel.
//! - TS4: small light text on a dark ground (under 14 px at 100%): a) stem darkening, outlines
//!   widened by [`DARKEN`] device px; b) a separate blend table for light text (gamma and
//!   contrast [`LIGHT_BLEND`]; today's table gives light text no contrast boost).
//! - TS5: the system's ClearType settings as read on this machine: on/off and stripe order (as
//!   today), and the contrast (`SPI_GETFONTSMOOTHINGCONTRAST` / 1000 as the gamma) with
//!   DirectWrite's enhanced contrast and ClearType level. Then the same with BGR stripes and with
//!   greyscale, to show what those modes look like here.
//! - TS6: DirectWrite through Direct2D into a WIC bitmap, ClearType natural symmetric with the
//!   system's rendering parameters, in the same families and sizes (Windows only). Its terminal
//!   draws the box-drawing characters from the font; the toolkit's grid draws them as shapes.
//! - TS6 toolkit: the toolkit as it now is on Windows (TS6 done): its own layout, positions and
//!   terminal grid, with each glyph rasterised by DirectWrite and blended as DirectWrite blends
//!   (`Gfx::set_directwrite`, `CellFont::set_directwrite`). Every other column has DirectWrite
//!   off, so it shows what it showed before. Off Windows the column is today's.
//!
//! TS3 to TS5 use `TextEngine`'s hidden `Experiment` switches, through `Gfx::set_text_experiment`
//! and `CellFont::set_text_experiment`; they are not part of the supported API.

#[cfg(windows)]
#[path = "text_sheet/directwrite.rs"]
mod directwrite;

use mdshared_term::Screen;
use mdshared_text::text::Experiment;
use mdshared_text::{Bitmap, Subpixel};
use mdshared_ui::gfx::{Face, Gfx, Painter, Rect, Rgb};
use mdshared_ui::termview::{CellFont, Scheme, View, draw_screen};
use mdshared_ui::theme::{DARK, LIGHT, Palette};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// TS4a: how far stems of small light text are widened, in device px.
const DARKEN: f32 = 0.3;
/// TS4b: the gamma and contrast of small light text's own blend table.
const LIGHT_BLEND: (f32, f32) = (1.8, 0.5);
/// Text under this logical size counts as small (TS3, TS4).
const SMALL: f32 = 14.0;

/// Panel width, gap between panels, outer margin, in logical px.
const PANEL_W: f32 = 300.0;
const GAP: f32 = 12.0;
const MARGIN: f32 = 16.0;
/// The column labels' band, a section's title band and a section's panel height.
const LABEL_H: f32 = 70.0;
const TITLE_H: f32 = 30.0;
const PANEL_H: f32 = 300.0;
/// The terminal's lines and font size.
const TERM: [&str; 5] = [
    "┌─ cargo ───────────────┐",
    "│ il1|O0  0123456789    │",
    "│ fn main() { x != 0 }  │",
    "└───────────────────────┘",
    "$ ls ~/il1|O0 && echo ok",
];
const TERM_SIZE: f32 = 13.0;
/// The enlargement of the zoom strip.
const ZOOM: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Column {
    Today,
    Ts2,
    Ts3,
    Ts4Darken,
    Ts4Gamma,
    Ts5,
    Ts5Bgr,
    Ts5Grey,
    Ts6,
    Ts6Toolkit,
}

const COLUMNS: [Column; 10] = [
    Column::Today,
    Column::Ts2,
    Column::Ts3,
    Column::Ts4Darken,
    Column::Ts4Gamma,
    Column::Ts5,
    Column::Ts5Bgr,
    Column::Ts5Grey,
    Column::Ts6,
    Column::Ts6Toolkit,
];

impl Column {
    fn title(self) -> &'static str {
        match self {
            Column::Today => "today",
            Column::Ts2 => "TS2",
            Column::Ts3 => "TS3",
            Column::Ts4Darken => "TS4 a",
            Column::Ts4Gamma => "TS4 b",
            Column::Ts5 => "TS5",
            Column::Ts5Bgr => "TS5 BGR",
            Column::Ts5Grey => "TS5 grey",
            Column::Ts6 => "TS6",
            Column::Ts6Toolkit => "TS6 toolkit",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Column::Today => "main as it is",
            Column::Ts2 => "device size rounded",
            Column::Ts3 => "whole-pixel x, small text",
            Column::Ts4Darken => "light text: stem darkening",
            Column::Ts4Gamma => "light text: own gamma",
            Column::Ts5 => "system ClearType settings",
            Column::Ts5Bgr => "system settings, BGR order",
            Column::Ts5Grey => "system settings, greyscale",
            Column::Ts6 => "native DirectWrite",
            Column::Ts6Toolkit => "DirectWrite glyphs, our layout",
        }
    }

    /// The engine switches of this column at `scale`.
    fn experiment(self, scale: f32, sys: &System) -> Experiment {
        let small = SMALL * scale;
        let system = Experiment {
            blend: Some((sys.gamma, sys.enhanced_contrast)),
            cleartype_level: sys.level,
            subpixel: Some(sys.order),
            ..Experiment::default()
        };
        match self {
            Column::Today | Column::Ts2 | Column::Ts6 | Column::Ts6Toolkit => Experiment::default(),
            Column::Ts3 => Experiment {
                whole_pixel_below: small,
                ..Experiment::default()
            },
            Column::Ts4Darken => Experiment {
                light_below: small,
                darken: DARKEN,
                ..Experiment::default()
            },
            Column::Ts4Gamma => Experiment {
                light_below: small,
                light_blend: Some(LIGHT_BLEND),
                ..Experiment::default()
            },
            Column::Ts5 => system,
            Column::Ts5Bgr => Experiment {
                subpixel: Some(Subpixel::Bgr),
                ..system
            },
            Column::Ts5Grey => Experiment {
                subpixel: Some(Subpixel::None),
                ..system
            },
        }
    }

    /// The logical size to ask the painter for, for text of `size` at `scale`.
    fn size(self, size: f32, scale: f32) -> f32 {
        if self == Column::Ts2 {
            whole_device_size(size, scale)
        } else {
            size
        }
    }
}

/// The logical size whose device size (`size * scale` in f32, as the painter computes it) is
/// the whole number nearest `size * scale`.
fn whole_device_size(size: f32, scale: f32) -> f32 {
    let want = (size * scale).round();
    let mut s = want / scale;
    for _ in 0..16 {
        let d = s * scale;
        if d == want {
            break;
        }
        s = if d < want { s.next_up() } else { s.next_down() };
    }
    s
}

/// What TS5 follows: the stripe order (on/off included), the gamma, DirectWrite's enhanced
/// contrast and ClearType level; and a line for the README.
struct System {
    order: Subpixel,
    gamma: f32,
    enhanced_contrast: f32,
    level: f32,
    #[cfg(windows)]
    native: directwrite::System,
}

impl System {
    fn read() -> System {
        let order = mdshared_ui::platform::subpixel_order();
        #[cfg(windows)]
        {
            let native = directwrite::system();
            System {
                order,
                gamma: native.contrast.map_or(1.4, |c| c as f32 / 1000.0),
                enhanced_contrast: native.dwrite_enhanced_contrast.unwrap_or(0.5),
                level: native.dwrite_cleartype_level.unwrap_or(1.0),
                native,
            }
        }
        #[cfg(not(windows))]
        System {
            order,
            gamma: 1.4,
            enhanced_contrast: 0.5,
            level: 1.0,
        }
    }

    fn describe(&self) -> String {
        #[cfg_attr(not(windows), allow(unused_mut))] // only Windows appends its own settings
        let mut s = format!(
            "platform::subpixel_order(): {:?}\nTS5 uses: gamma {:.2}, enhanced contrast {:.2}, ClearType level {:.2}, order {:?}\n",
            self.order, self.gamma, self.enhanced_contrast, self.level, self.order
        );
        #[cfg(windows)]
        {
            let n = &self.native;
            let _ = write!(
                s,
                "SystemParametersInfo: font smoothing {:?}, type {:?} (2 = ClearType), contrast {:?}, orientation {:?} (1 = RGB, 0 = BGR)\n\
                 DirectWrite default rendering params: gamma {:?}, enhanced contrast {:?}, ClearType level {:?}, pixel geometry {:?}, rendering mode {:?}\n\
                 TS6 families: UI {:?}, mono {:?}\n",
                n.smoothing,
                n.smoothing_type,
                n.contrast,
                n.orientation,
                n.dwrite_gamma,
                n.dwrite_enhanced_contrast,
                n.dwrite_cleartype_level,
                n.dwrite_geometry,
                n.dwrite_mode,
                n.ui_family,
                n.mono_family
            );
        }
        s
    }
}

/// Where a column's text goes: the painter, or (TS6) a list for DirectWrite.
struct Ink {
    column: Column,
    scale: f32,
    #[cfg(windows)]
    ops: Vec<directwrite::Op>,
}

impl Ink {
    /// One line of text, as `Painter::text` draws it.
    #[allow(clippy::too_many_arguments)] // a drawing call: place and style
    fn text(&mut self, p: &mut Painter, face: Face, size: f32, x: f32, cy: f32, t: &str, c: Rgb) {
        if self.column == Column::Ts6 {
            #[cfg(windows)]
            self.ops.push(directwrite::Op {
                text: t.to_string(),
                mono: face == Face::Mono,
                weight: if face == Face::Semibold { 600 } else { 400 },
                size_dip: size,
                x: (x * self.scale).round() as i32 + p.origin().0,
                cy: cy * self.scale + p.origin().1 as f32,
                rgb: c,
            });
            return;
        }
        let size = self.column.size(size, self.scale);
        p.text(face, size, x, cy, t, c, f32::INFINITY);
    }
}

/// The places of the zoom strip's words in a panel: the logical rectangle around "hidden" of the
/// settings row, and around `il1|O0` of the terminal's second line.
struct Words {
    hidden: Rect,
    term: Rect,
}

/// Draws one panel at logical `(x0, y0)` in `pal`. Returns the zoom words' rectangles.
fn panel(
    p: &mut Painter,
    ink: &mut Ink,
    font: &mut CellFont,
    pal: &Palette,
    (x0, y0): (f32, f32),
) -> Words {
    let scale = p.scale;
    p.fill(Rect::new(x0, y0, PANEL_W, PANEL_H), pal.page);
    // The settings row.
    let row = Rect::new(x0 + 8.0, y0 + 10.0, PANEL_W - 16.0, 40.0);
    p.frame(row, 4.0, pal.pane, pal.line);
    let label_x = row.x + 12.0;
    ink.text(
        p,
        Face::Ui,
        13.0,
        label_x,
        row.cy(),
        "Show hidden files",
        pal.text,
    );
    ink.text(
        p,
        Face::Ui,
        13.0,
        row.x + 150.0,
        row.cy(),
        "Always · 1,024 items",
        pal.muted,
    );
    let before = p.measure(Face::Ui, 13.0, "Show ");
    let word = p.measure(Face::Ui, 13.0, "hidden");
    let hidden = Rect::new(label_x + before - 3.0, row.cy() - 10.0, word + 6.0, 20.0);
    // The menu item, hovered, in a popup.
    let popup = Rect::new(x0 + 8.0, y0 + 60.0, PANEL_W - 16.0, 36.0);
    p.frame(popup, 6.0, pal.popup, pal.popup_line);
    let item = Rect::new(popup.x + 4.0, popup.y + 4.0, popup.w - 8.0, 28.0);
    p.rbox(item, 4.0, pal.hover);
    ink.text(
        p,
        Face::Ui,
        13.5,
        item.x + 12.0,
        item.cy(),
        "Open recent…",
        pal.text,
    );
    ink.text(
        p,
        Face::Ui,
        12.0,
        item.right() - 90.0,
        item.cy(),
        "Ctrl+Shift+O",
        pal.muted,
    );
    // Body text.
    let body = y0 + 108.0;
    ink.text(
        p,
        Face::Ui,
        15.0,
        x0 + 12.0,
        body + 11.0,
        "The quick brown fox jumps over",
        pal.text,
    );
    ink.text(
        p,
        Face::Ui,
        15.0,
        x0 + 12.0,
        body + 33.0,
        "the lazy dog — 0123456789 (Wg).",
        pal.text,
    );
    // Captions.
    let cap = y0 + 160.0;
    ink.text(
        p,
        Face::Ui,
        11.0,
        x0 + 12.0,
        cap + 8.0,
        "11 px · Updated 3 minutes ago",
        pal.muted,
    );
    ink.text(
        p,
        Face::Ui,
        12.0,
        x0 + 12.0,
        cap + 26.0,
        "12 px · 4.2 MB of 16 GB free",
        pal.text,
    );
    // The terminal.
    let term_top = y0 + 200.0;
    let metrics = font.metrics(ink.column.size(TERM_SIZE, scale), scale);
    let (cw, ch) = metrics.cell_device();
    let area = Rect::new(
        x0 + 8.0,
        term_top,
        PANEL_W - 16.0,
        (TERM.len() as i32 * ch + 1) as f32 / scale,
    );
    let scheme = Scheme::from_palette(pal);
    let (ax, ay) = (
        (area.x * scale).round() as i32,
        (area.y * scale).round() as i32,
    );
    let term = Rect::new(
        (ax + 2 * cw) as f32 / scale - 1.0,
        (ay + ch) as f32 / scale,
        (6 * cw) as f32 / scale + 2.0,
        ch as f32 / scale,
    );
    if ink.column == Column::Ts6 {
        p.fill(area, scheme.background);
        #[cfg(windows)]
        for (r, line) in TERM.iter().enumerate() {
            for (c, chr) in line.chars().enumerate() {
                if chr == ' ' {
                    continue;
                }
                ink.ops.push(directwrite::Op {
                    text: chr.to_string(),
                    mono: true,
                    weight: 400,
                    size_dip: TERM_SIZE,
                    x: ax + c as i32 * cw + p.origin().0,
                    cy: (ay + r as i32 * ch) as f32 + ch as f32 / 2.0 + p.origin().1 as f32,
                    rgb: scheme.foreground,
                });
            }
        }
    } else {
        let (cols, rows) = metrics.grid_size(area);
        let mut screen = Screen::new(cols.max(1), rows.max(1), 0);
        screen.feed(TERM.join("\r\n").as_bytes());
        let view = View::new().cursor_shown(false).focused(false);
        draw_screen(p, font, &scheme, &metrics, area, &screen, None, view);
    }
    Words { hidden, term }
}

/// Copies device rectangle `src` of `bmp` to `(dx, dy)`, `ZOOM` times larger, nearest neighbour.
fn zoom(bmp: &mut Bitmap, (sx, sy, w, h): (i32, i32, i32, i32), (dx, dy): (i32, i32)) {
    let bw = bmp.width as i32;
    let bh = bmp.height as i32;
    for y in 0..h * ZOOM as i32 {
        for x in 0..w * ZOOM as i32 {
            let (fx, fy) = (sx + x / ZOOM as i32, sy + y / ZOOM as i32);
            let (tx, ty) = (dx + x, dy + y);
            if fx < 0 || fy < 0 || fx >= bw || fy >= bh || tx < 0 || ty < 0 || tx >= bw || ty >= bh
            {
                continue;
            }
            let from = ((fy * bw + fx) * 4) as usize;
            let to = ((ty * bw + tx) * 4) as usize;
            let px: [u8; 4] = bmp.pixels[from..from + 4].try_into().unwrap();
            bmp.pixels[to..to + 4].copy_from_slice(&px);
        }
    }
}

/// The device rectangle of a logical one, as the painter rounds it: x, y, width, height.
fn dev(r: Rect, scale: f32) -> (i32, i32, i32, i32) {
    let x0 = (r.x * scale).round() as i32;
    let y0 = (r.y * scale).round() as i32;
    let x1 = (r.right() * scale).round() as i32;
    let y1 = (r.bottom() * scale).round() as i32;
    (x0, y0, x1 - x0, y1 - y0)
}

/// How many pixels of each column's panels differ from today's, light and dark.
type Changed = Vec<(Column, usize, usize)>;

fn sheet(scale: f32, sys: &System) -> (Bitmap, Changed) {
    let n = COLUMNS.len() as f32;
    let width = 2.0 * MARGIN + n * PANEL_W + (n - 1.0) * GAP;
    let zoom_row = 20.0 * ZOOM as f32 + 26.0;
    let zoom_top = MARGIN + LABEL_H + 2.0 * (TITLE_H + PANEL_H + 8.0);
    let height = zoom_top + TITLE_H + 3.0 * zoom_row + MARGIN;
    let mut bmp = Bitmap::new(
        (width * scale).ceil() as u32,
        (height * scale).ceil() as u32,
    );
    let sheet_bg: Rgb = [0xd8, 0xd8, 0xd8];
    let label_ink: Rgb = [0x10, 0x10, 0x10];
    bmp.clear(sheet_bg);
    let mut labels = Gfx::new();
    labels.set_directwrite(false);
    let col_x = |i: usize| MARGIN + i as f32 * (PANEL_W + GAP);
    {
        let mut p = Painter::new(&mut bmp, &mut labels, scale);
        for (i, column) in COLUMNS.iter().enumerate() {
            let x = col_x(i);
            p.text(
                Face::Semibold,
                24.0,
                x,
                MARGIN + 18.0,
                column.title(),
                label_ink,
                PANEL_W,
            );
            p.text(
                Face::Ui,
                17.0,
                x,
                MARGIN + 48.0,
                column.subtitle(),
                label_ink,
                PANEL_W,
            );
        }
    }
    // Each panel's zoom words, light then dark, in logical px from the panel's corner.
    let mut words: [Vec<Words>; 2] = [Vec::new(), Vec::new()];
    for (section, (pal, title)) in [
        (LIGHT, "Dark text on the light palette"),
        (DARK, "Light text on the dark palette"),
    ]
    .iter()
    .enumerate()
    {
        let top = MARGIN + LABEL_H + section as f32 * (TITLE_H + PANEL_H + 8.0);
        {
            let mut p = Painter::new(&mut bmp, &mut labels, scale);
            p.text(
                Face::Semibold,
                20.0,
                MARGIN,
                top + TITLE_H / 2.0,
                title,
                label_ink,
                width,
            );
        }
        for (i, &column) in COLUMNS.iter().enumerate() {
            let mut gfx = Gfx::new();
            let mut font = CellFont::new();
            let native = column == Column::Ts6Toolkit;
            gfx.set_directwrite(native);
            font.set_directwrite(native);
            let experiment = column.experiment(scale, sys);
            gfx.set_text_experiment(experiment);
            font.set_text_experiment(experiment);
            let mut ink = Ink {
                column,
                scale,
                #[cfg(windows)]
                ops: Vec::new(),
            };
            let origin = (col_x(i), top + TITLE_H);
            let w = {
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                panel(&mut p, &mut ink, &mut font, pal, origin)
            };
            let local = |r: Rect| Rect::new(r.x - origin.0, r.y - origin.1, r.w, r.h);
            words[section].push(Words {
                hidden: local(w.hidden),
                term: local(w.term),
            });
            if column == Column::Ts6 {
                let r = dev(Rect::new(origin.0, origin.1, PANEL_W, PANEL_H), scale);
                #[cfg(windows)]
                if let Err(e) = directwrite::draw(
                    &mut bmp,
                    (r.0, r.1, r.2 as u32, r.3 as u32),
                    scale,
                    &ink.ops,
                    &sys.native,
                ) {
                    eprintln!("DirectWrite failed at {scale}: {e}");
                }
                #[cfg(not(windows))]
                {
                    let _ = r;
                    let mut p = Painter::new(&mut bmp, &mut labels, scale);
                    p.text(
                        Face::Semibold,
                        20.0,
                        origin.0 + 12.0,
                        origin.1 + 150.0,
                        "Windows only",
                        pal.text,
                        PANEL_W,
                    );
                }
            }
        }
    }
    // Pixels changed against today, per column and section.
    let mut changed = Vec::new();
    for (i, &column) in COLUMNS.iter().enumerate() {
        let mut counts = [0usize; 2];
        for (section, count) in counts.iter_mut().enumerate() {
            let top = MARGIN + LABEL_H + section as f32 * (TITLE_H + PANEL_H + 8.0) + TITLE_H;
            let a = dev(Rect::new(col_x(0), top, PANEL_W, PANEL_H), scale);
            let b = dev(Rect::new(col_x(i), top, PANEL_W, PANEL_H), scale);
            for y in 0..a.3.min(b.3) {
                for x in 0..a.2.min(b.2) {
                    let pa = (((a.1 + y) * bmp.width as i32 + a.0 + x) * 4) as usize;
                    let pb = (((b.1 + y) * bmp.width as i32 + b.0 + x) * 4) as usize;
                    *count += (bmp.pixels[pa..pa + 3] != bmp.pixels[pb..pb + 3]) as usize;
                }
            }
        }
        changed.push((column, counts[0], counts[1]));
    }
    // The zoom strip: "hidden" light, "hidden" dark, the terminal's il1|O0 dark.
    {
        let mut p = Painter::new(&mut bmp, &mut labels, scale);
        p.text(
            Face::Semibold,
            20.0,
            MARGIN,
            zoom_top + TITLE_H / 2.0,
            "Enlarged 4 times, nearest neighbour: \"hidden\" light, \"hidden\" dark, terminal il1|O0 dark",
            label_ink,
            width,
        );
    }
    for (row, (section, pick)) in [
        (0usize, (|w: &Words| w.hidden) as fn(&Words) -> Rect),
        (1, |w: &Words| w.hidden),
        (1, |w: &Words| w.term),
    ]
    .into_iter()
    .enumerate()
    {
        let top = MARGIN + LABEL_H + section as f32 * (TITLE_H + PANEL_H + 8.0) + TITLE_H;
        let dy = zoom_top + TITLE_H + row as f32 * zoom_row;
        for (i, w) in words[section].iter().enumerate() {
            let r = pick(w);
            let src = dev(Rect::new(col_x(i) + r.x, top + r.y, r.w, r.h), scale);
            let dst = (
                (col_x(i) * scale).round() as i32,
                (dy * scale).round() as i32,
            );
            zoom(&mut bmp, src, dst);
        }
    }
    (bmp, changed)
}

fn main() {
    let out = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/sheets"));
    std::fs::create_dir_all(&out).expect("the output directory");
    let sys = System::read();
    let mut readme = String::from(README_HEAD);
    readme.push_str("\nThis machine's settings, as read when the sheets were drawn:\n");
    readme.push_str(&sys.describe());
    readme.push_str(
        "\nPixels of each panel that differ from \"today\" (light section, dark section):\n",
    );
    for (scale, name) in [(1.0, "100"), (1.25, "125"), (1.5, "150")] {
        let (bmp, changed) = sheet(scale, &sys);
        let path = out.join(format!("text-{name}.png"));
        bmp.write_png(&path).expect("write the sheet");
        println!("{}", path.display());
        let _ = writeln!(readme, "  {name}%:");
        for (column, light, dark) in changed {
            let _ = writeln!(readme, "    {:<11} {light:>6} {dark:>6}", column.title());
        }
    }
    let path = out.join("README.txt");
    std::fs::write(&path, readme).expect("write the README");
    println!("{}", path.display());
    print!("{}", sys.describe());
}

const README_HEAD: &str = "\
Text-sharpness comparison sheets (docs/ROADMAP.md, \"Text sharpness\", TS2 to TS6)
================================================================================

text-100.png, text-125.png and text-150.png: one sheet per display scale. Every pixel of a
sheet is one device pixel. View them at 100% zoom, \"actual size\": in Windows Photos, the
\"View actual size\" button (Ctrl+0 fits instead); in another image viewer, 1:1. A browser or a
viewer that fits the image to the window scales it, and the scaling blurs exactly what the
sheet is about. The 125% and 150% sheets are what a 125% or 150% display shows, so on a 100%
display they look larger than an application would.

Each column draws the same panel twice: dark text on the light palette, then light text on the
dark palette. A panel holds a settings row (13 px label and value), a hovered menu item
(13.5 px, the menu's size, with a 12 px shortcut), two lines of body text (15 px), captions at
11 and 12 px, and five terminal lines in the monospace font at 13 px. At the foot, the word
\"hidden\" of each column's settings row (light, then dark) and the terminal's il1|O0 (dark) are
enlarged four times, nearest neighbour, so the differences show without zooming.

The column labels are drawn by the toolkit at large sizes, the same in every column; they are
not part of the comparison.

Columns
-------
today     The painter as it is on main: quarter-pixel glyph positions, vertical-only hinting
          at whole device sizes (TS1), gamma 1.4 and contrast 0.5, the system's stripe order.
TS2       The font size laid out at the whole device size nearest the scaled one: 13 px at
          125% is 16 device px instead of 16.25, 13 px at 150% is 20 instead of 19.5. Whole
          sizes are hinted (TS1); fractional ones are not. At 100% every size here is already
          whole except 13.5 px (the menu), which becomes 14, so the 100% sheet barely differs.
TS3       Glyphs of text under 14 px (at 100%; 14 x scale device px) placed on whole pixels
          instead of quarter pixels. Body text (15 px) keeps quarter pixels. The terminal grid
          already places every character on a whole pixel, so its lines do not change.
TS4 a     Small light text (under 14 px at 100%) on the dark palette: stem darkening, glyph
          outlines widened horizontally by 0.3 device px. Dark text is unchanged.
TS4 b     The same text through a separate blend table: gamma 1.8, contrast 0.5 applied on
          any ground (today's table gives light text gamma 1.4 and no contrast boost).
TS5       The system's ClearType settings: on/off and stripe order (today already follows
          these), plus the ClearType contrast (SPI_GETFONTSMOOTHINGCONTRAST / 1000 as the
          gamma) and DirectWrite's enhanced contrast and ClearType level (values below).
TS5 BGR   The same with blue-green-red stripes, to show that order on this screen.
TS5 grey  The same with greyscale antialiasing (ClearType off).
TS6       DirectWrite drawing the same strings through Direct2D into a WIC bitmap: ClearType,
          rendering mode natural symmetric, the system's gamma, enhanced contrast, ClearType
          level and pixel geometry, at the same logical sizes (DIPs, render target DPI 96 x
          scale) and in the same families. Lines are placed as the toolkit places its own
          (the line box centred on the same y, its top on a whole pixel), so line positions can
          differ by a pixel where DirectWrite's line height differs. Its terminal draws each
          character from the font at the same cells, including the box-drawing characters,
          which the toolkit's grid draws as shapes instead.
TS6 toolkit
          The toolkit as it is with TS6 done (on Windows, the default): the toolkit's own
          layout, glyph positions (quarter pixels), line heights and terminal grid with its
          box drawing as shapes, and each glyph's coverage from DirectWrite (ClearType natural
          symmetric, the font's grid fitting, the system's rendering parameters), blended as
          DirectWrite blends (its enhanced contrast and gamma correction). Every other column
          has DirectWrite turned off, so it shows what it showed before. Off Windows it is
          today's column.

How they were made: cargo run --release -p mdshared-ui --features term --example text_sheet
";
