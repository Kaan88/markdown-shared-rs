//! Drawing for the chrome: clipped, antialiased boxes and the page's own text path (parley lays
//! out, `mdshared_text::TextEngine` rasterizes with subpixel masks), so UI text and document text
//! look the same. Callers work in logical px; the painter multiplies by the display scale and
//! snaps box edges to device pixels.

use mdshared_text::{Bitmap, TextEngine, shared_fonts};
use parley::{
    Alignment, AlignmentOptions, FontContext, FontFamily, FontWeight, Layout, LayoutContext,
    LineHeight, OverflowWrap, StyleProperty,
};
use std::collections::HashMap;
use std::rc::Rc;

mod blurred;
pub use blurred::{Blurred, MAX_BLUR};
pub(crate) use blurred::{Spread, tinted_high, tinted_low};
mod covered;
mod fixed;
mod hatch;
mod icon_face;
mod ink;
#[cfg(test)]
pub(crate) use covered::{BANDS_LEFT_OUT, WHOLE_SHADOW};
mod painted;
mod rich;
mod rounding;
mod shapes;
mod shaping;
pub use hatch::Hatch;
pub(crate) use painted::prepare_image;
pub use shapes::{Along, Path};
pub(crate) use shapes::{ControlStroke, corner_cover};
mod shadow_scale;
pub use shadow_scale::{set_shadow_scale, shadow_scale};
mod soft;
mod turned;
pub use soft::{LIGHT_SHADOW, Shade, soft_bounds};

pub type Rgb = [u8; 3];
/// One run's brush, as [`TextEngine`] reads it and as [`crate::richtext`] wants it: red, green
/// and blue, and a fourth byte that is 255 for text on the baseline. `mdshared_text`'s
/// `RAISED` and `LOWERED` raise or lower the run; `MARKED` (a `<mark>`) only gives the run a
/// glyph run of its own, so a caller can find its box and draw a highlight behind it — no call
/// here draws that highlight. The same type as `mdshared_text::text::Brush`.
pub type Brush = [u8; 4];

pub const fn rgb(hex: u32) -> Rgb {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8]
}

/// `a` moved `t` of the way towards `b`.
pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let ch = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8;
    [ch(0), ch(1), ch(2)]
}

/// A rectangle in logical px.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn right(self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }
    pub fn cx(self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(self) -> f32 {
        self.y + self.h / 2.0
    }
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }
    /// Shrinks every side by `d` (grows when negative).
    pub fn inset(self, d: f32) -> Rect {
        Rect::new(
            self.x + d,
            self.y + d,
            (self.w - 2.0 * d).max(0.0),
            (self.h - 2.0 * d).max(0.0),
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Face {
    Ui,
    Semibold,
    /// Interface text in a fixed-width family ([`MONO_FAMILY`]): code, paths and anything that
    /// must line up in columns. It is the regular weight, and it is measured and elided like the
    /// other faces.
    Mono,
}

impl Face {
    /// The weight a layout of this face asks for: 600 for [`Semibold`](Face::Semibold), 400
    /// for the others. It is what [`mdshared_text::FixedFonts::has_glyph`] is asked with to know
    /// whether a [`Gfx::with_fonts`] draws a character in this face.
    pub fn weight(self) -> f32 {
        if self == Face::Semibold { 600.0 } else { 400.0 }
    }
}

/// Where a wrapped paragraph may break a line: what [`Painter::paragraph_wrapped`] and
/// [`Painter::paragraph_lines_wrapped`] are told.
///
/// [`Words`](Wrap::Words) is what [`Painter::paragraph`] has always done: lines break only where
/// a line may break between words (after a space, a hyphen, at a line break), so a word wider
/// than the column runs past its right edge, where the clip cuts it. [`Anywhere`](Wrap::Anywhere)
/// breaks the same way first, and then breaks a word that does not fit on a line of its own
/// between any two clusters (parley's `OverflowWrap::Anywhere`, as CSS's
/// `overflow-wrap: anywhere`), so a path such as `C:\Program Files\Mozilla Firefox\...` or a
/// registry key with no space for a long stretch stays inside its column. Neither changes the
/// text: the lines only say where it is broken.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Wrap {
    /// Break between words only; a word wider than the column overflows it.
    #[default]
    Words,
    /// Break between words, and inside a word that would overflow the column.
    Anywhere,
}

/// The interface's family list. On macOS the system's own (SF, which fontique reaches as the
/// generic `system-ui`), then Helvetica Neue.
const UI_FAMILY: &str = if cfg!(target_os = "macos") {
    "system-ui, Helvetica Neue, sans-serif"
} else {
    "Segoe UI Variable Text, Segoe UI, Inter, Noto Sans, Cantarell, DejaVu Sans, sans-serif"
};

/// The fixed-width family list of [`Face::Mono`], chosen the way the interface one is: the first
/// family installed wins, and the system's generic comes last. A family list that ends in a
/// generic names the colour emoji families before it, as [`mdshared_text::add_fallbacks`] asks;
/// no font file is shipped: these are the systems' own.
const MONO_FAMILY: &str = if cfg!(target_os = "macos") {
    "SF Mono, Menlo, Apple Color Emoji, monospace"
} else if cfg!(target_os = "windows") {
    "Cascadia Mono, Consolas, Courier New, Segoe UI Emoji, monospace"
} else {
    "DejaVu Sans Mono, Noto Sans Mono, Liberation Mono, Noto Color Emoji, monospace"
};

/// A stroked mask: coverage, one byte per device pixel, and where its top left corner sits
/// relative to the anchor used to rasterize it.
struct IconMask {
    left: i32,
    top: i32,
    width: usize,
    data: Vec<u8>,
}

/// Font contexts and the caches of labels, glyphs and settled control strokes. One per window.
pub struct Gfx {
    context_id: u64,
    fonts: FontContext,
    /// The family list of a [`Gfx::with_fonts`]: every face asks for it and for nothing else.
    /// `None` is [`Gfx::new`]'s system families.
    fixed: Option<FontFamily<'static>>,
    layouts: LayoutContext<Brush>,
    engine: TextEngine,
    cache: HashMap<u64, Rc<Layout<Brush>>>,
    /// The bytes of text the layouts in `cache` were made of: see [`MAX_CACHED_TEXT`].
    cache_text: usize,
    /// What `cache` held when it last filled up. A layout asked for again moves back into
    /// `cache`; the rest goes when `cache` fills up the next time. So a layout that is drawn
    /// every frame is never made twice, however large it is and whatever else comes and goes.
    cache_old: HashMap<u64, Rc<Layout<Brush>>>,
    icons: HashMap<u64, Rc<IconMask>>,
    control_strokes: shapes::ControlStrokes,
    /// The box of the pixels a line shows, by face, size and text: see `Painter::text_ink_center`.
    inks: HashMap<u64, Option<(i32, i32, i32, i32)>>,
}

/// The most layouts the cache of laid-out labels takes in before it is turned over: what it
/// holds is set aside, and of that only what is asked for again is kept (see `Gfx::cache_old`).
const MAX_CACHED_LAYOUTS: usize = 4000;

/// The most text, in bytes, the cached layouts may be made of before the cache is turned over. A
/// layout takes some fifty times its text in memory, and a text that changes at every key (a
/// long paragraph being typed into) adds a whole new layout each time: counted by entries alone,
/// four thousand of those are gigabytes. A megabyte of text keeps the cache to tens of megabytes
/// and is far more than a window's labels come to.
const MAX_CACHED_TEXT: usize = 1 << 20;

fn key(face: Face, size: f32, color: Rgb, wrap: f32, text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (face, size.to_bits(), color, wrap.to_bits(), text).hash(&mut h);
    h.finish()
}

/// The cache key of a layout that breaks by `mode` with line height `line` (a multiple of the
/// size): [`key`] itself for [`Wrap::Words`], so the labels and paragraphs drawn before `Wrap`
/// existed keep their keys; for [`Wrap::Anywhere`] a key that also hashes the mode, so the two
/// layouts of one text never share an entry, and the line height only when it is not
/// [`PARAGRAPH_LINE`], so a caller that never asks for another shares every entry it shared before.
fn layout_key_lined(
    face: Face,
    size: f32,
    color: Rgb,
    wrap: f32,
    text: &str,
    mode: Wrap,
    line: f32,
) -> u64 {
    use std::hash::{Hash, Hasher};
    match mode {
        // `layout_lined` is called with another line height only for `Wrap::Anywhere`.
        Wrap::Words => key(face, size, color, wrap, text),
        Wrap::Anywhere if line == PARAGRAPH_LINE => {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (face, size.to_bits(), color, wrap.to_bits(), text, mode).hash(&mut h);
            h.finish()
        }
        Wrap::Anywhere => {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (
                face,
                size.to_bits(),
                color,
                wrap.to_bits(),
                text,
                mode,
                line.to_bits(),
            )
                .hash(&mut h);
            h.finish()
        }
    }
}

/// The line height of a wrapped paragraph, as a multiple of the size.
pub(crate) const PARAGRAPH_LINE: f32 = 1.45;

impl Default for Gfx {
    fn default() -> Self {
        Gfx::new()
    }
}

impl Gfx {
    /// UI text follows the system's subpixel order (ClearType's on Windows), read once here.
    pub fn new() -> Gfx {
        let mut engine = TextEngine::new(2 << 20);
        engine.set_subpixel(crate::platform::subpixel_order());
        Gfx {
            context_id: Self::next_context_id(),
            fonts: shared_fonts(),
            fixed: None,
            layouts: LayoutContext::new(),
            engine,
            cache: HashMap::new(),
            cache_text: 0,
            cache_old: HashMap::new(),
            icons: HashMap::new(),
            control_strokes: shapes::ControlStrokes::default(),
            inks: HashMap::new(),
        }
    }

    fn next_context_id() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        NEXT.fetch_add(1, Ordering::Relaxed)
    }

    pub(crate) fn context_id(&self) -> u64 {
        self.context_id
    }

    /// Empties the caches of labels, icon and control masks, and rasterized glyphs, and gives
    /// their memory back: for a window that will not be drawn for a while. The fonts stay, so nothing
    /// is enumerated or read again; the next frame lays out and rasterizes what it draws and
    /// gives the same pixels. The window host calls it with `Config::release_when_hidden`
    /// (feature `host`); an application with a loop of its own, or with a second `Gfx` for
    /// measuring, calls it itself.
    pub fn release_caches(&mut self) {
        self.cache = HashMap::new();
        self.cache_text = 0;
        self.cache_old = HashMap::new();
        self.icons = HashMap::new();
        self.control_strokes = shapes::ControlStrokes::default();
        self.inks = HashMap::new();
        self.layouts = LayoutContext::new();
        self.engine.clear_cache();
    }

    /// A laid-out label. `size` is in device px; `wrap` is a device-px line width, or 0 for one
    /// line. Layouts are cached, since the chrome draws the same labels every frame.
    fn layout(
        &mut self,
        face: Face,
        size: f32,
        color: Rgb,
        wrap: f32,
        text: &str,
    ) -> Rc<Layout<Brush>> {
        self.layout_wrapped(face, size, color, wrap, text, Wrap::Words)
    }

    /// [`layout`](Self::layout), breaking lines by `mode` (see [`Wrap`]). With
    /// [`Wrap::Words`] it is `layout` exactly: the same cache entry and the same style.
    fn layout_wrapped(
        &mut self,
        face: Face,
        size: f32,
        color: Rgb,
        wrap: f32,
        text: &str,
        mode: Wrap,
    ) -> Rc<Layout<Brush>> {
        self.layout_lined(
            face,
            size,
            color,
            wrap,
            text,
            mode,
            PARAGRAPH_LINE,
            parley::BaseDirection::Auto,
        )
    }

    /// [`layout_wrapped`](Self::layout_wrapped) with the line height of a wrapped layout given
    /// as `line`, a multiple of the size. At [`PARAGRAPH_LINE`] it is `layout_wrapped` exactly.
    #[allow(clippy::too_many_arguments)] // a layout's whole style
    fn layout_lined(
        &mut self,
        face: Face,
        size: f32,
        color: Rgb,
        wrap: f32,
        text: &str,
        mode: Wrap,
        line: f32,
        direction: parley::BaseDirection,
    ) -> Rc<Layout<Brush>> {
        #[cfg(test)]
        crate::seltext::window_tests::lookup(text.len());
        let k = layout_key_lined(face, size, color, wrap, text, mode, line);
        let k = if direction == parley::BaseDirection::Auto {
            k
        } else {
            use std::hash::{Hash, Hasher};
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            (k, direction == parley::BaseDirection::Rtl).hash(&mut hash);
            hash.finish()
        };
        if let Some(l) = self.cache.get(&k) {
            return l.clone();
        }
        if let Some(l) = self.cache_old.remove(&k) {
            self.cache.insert(k, l.clone());
            self.cache_text = self.cache_text.saturating_add(text.len());
            return l;
        }
        if self.cache.len() > MAX_CACHED_LAYOUTS || self.cache_text > MAX_CACHED_TEXT {
            self.cache_old = std::mem::take(&mut self.cache);
            self.cache_text = 0;
        }
        #[cfg(test)]
        crate::seltext::window_tests::miss(text.len());
        let layout = self.shape_layout(face, size, color, wrap, text, mode, line, direction, false);
        self.cache.insert(k, layout.clone());
        self.cache_text = self.cache_text.saturating_add(text.len());
        layout
    }

    #[allow(clippy::too_many_arguments)] // a layout's whole style
    fn shape_layout(
        &mut self,
        face: Face,
        size: f32,
        color: Rgb,
        wrap: f32,
        text: &str,
        mode: Wrap,
        line: f32,
        direction: parley::BaseDirection,
        secret: bool,
    ) -> Rc<Layout<Brush>> {
        // Keep the shaping library's scratch data for a shown secret out of the
        // window's long-lived context, just as the resulting layout stays out of its cache.
        let mut temporary;
        let layouts = if secret {
            temporary = LayoutContext::new();
            &mut temporary
        } else {
            &mut self.layouts
        };
        let mut b = layouts.ranged_builder(&mut self.fonts, text, 1.0, true);
        b.set_base_direction(direction);
        let family = if face == Face::Mono {
            MONO_FAMILY
        } else {
            UI_FAMILY
        };
        match &self.fixed {
            Some(list) => b.push_default(StyleProperty::FontFamily(list.clone())),
            None => b.push_default(StyleProperty::FontFamily(FontFamily::from(family))),
        }
        b.push_default(StyleProperty::FontSize(size));
        b.push_default(StyleProperty::FontWeight(FontWeight::new(face.weight())));
        if wrap > 0.0 {
            b.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(
                line,
            )));
        }
        b.push_default(StyleProperty::Brush([color[0], color[1], color[2], 255]));
        if mode == Wrap::Anywhere {
            b.push_default(StyleProperty::OverflowWrap(OverflowWrap::Anywhere));
        }
        if self.fixed.is_none() {
            mdshared_text::push_emoji_runs(&mut b, text, family);
        }
        let mut layout = b.build(text);
        layout.break_all_lines(if wrap > 0.0 { Some(wrap) } else { None });
        layout.align(Alignment::Start, AlignmentOptions::default());
        Rc::new(layout)
    }

    /// Whether this painter's text is rasterised by DirectWrite (see
    /// [`TextEngine::directwrite`]). On by default on Windows
    /// ([`mdshared_text::text::directwrite_default`]); always `false` elsewhere.
    pub fn directwrite(&self) -> bool {
        self.engine.directwrite()
    }

    /// Switches this painter's glyphs between DirectWrite's (`true`, Windows only) and the
    /// toolkit's own rasteriser (`false`), for text drawn from now on (see
    /// [`TextEngine::set_directwrite`]). Measuring and layout do not change, only each glyph's
    /// pixels; what is on screen is the caller's to repaint. To choose for every painter at
    /// once, call [`mdshared_text::text::set_directwrite_default`] before making them.
    pub fn set_directwrite(&mut self, on: bool) {
        self.engine.set_directwrite(on);
    }

    /// Switches the text-sharpness comparison sheet's rendering candidates for this window's
    /// text (`examples/text_sheet.rs`). Not part of the supported API: see
    /// [`mdshared_text::text::Experiment`].
    #[doc(hidden)]
    pub fn set_text_experiment(&mut self, experiment: mdshared_text::text::Experiment) {
        self.engine.set_experiment(experiment);
    }

    /// How many laid-out labels the cache holds, for tests that check two calls share one.
    #[cfg(test)]
    pub(crate) fn cached_layouts(&self) -> usize {
        self.cache.len() + self.cache_old.len()
    }

    #[cfg(test)]
    pub(crate) fn cached_control_strokes(&self) -> usize {
        self.control_strokes.len()
    }

    /// The mask of an icon `side` device px across. The chrome draws the same few icons every
    /// frame, so each is stroked once per size.
    fn icon(&mut self, glyph: &str, side: f32) -> Rc<IconMask> {
        let k = key(Face::Ui, side, [0; 3], 0.0, glyph);
        if let Some(m) = self.icons.get(&k) {
            return m.clone();
        }
        if self.icons.len() > 500 {
            self.icons.clear();
        }
        let s = side / crate::glyph::GRID;
        let mut stroke = zeno::Stroke::new(crate::glyph::STROKE);
        stroke.cap(zeno::Cap::Round).join(zeno::Join::Round);
        let (data, at) = zeno::Mask::new(glyph)
            .style(stroke)
            .transform(Some(zeno::Transform::scale(s, s)))
            .render();
        let mask = Rc::new(IconMask {
            left: at.left,
            top: at.top,
            width: at.width as usize,
            data,
        });
        self.icons.insert(k, mask.clone());
        mask
    }
}

/// One wrapped line of [`Painter::paragraph`], as [`Painter::paragraph_lines`] reports it.
///
/// `range` is the line's byte range in the whole paragraph, `y` is the top of its line box from
/// the top of the paragraph, and `height` is the box's height, all in logical px. `stops` holds
/// the x of every character boundary in the line from its left edge, the start of the line first
/// and one entry after every char: `stops.len()` is `range`'s char count plus one.
///
/// `edges` has one entry per stop and says whether that stop is the edge of a cluster, a place
/// a caret may stand. A cluster is what parley shapes as one unit: a letter with its combining
/// accents, an emoji joined with zero-width joiners, a flag. The chars inside a cluster have
/// `edges[i] == false` and the x of the cluster's start, so they have no position of their own.
/// The first and the last stop of a line are always edges.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub range: std::ops::Range<usize>,
    pub y: f32,
    pub height: f32,
    pub stops: Vec<f32>,
    pub edges: Vec<bool>,
}

/// A rounded box in device px with the coverage [`Painter::rbox_a`] gives each pixel of it: the
/// same radius limits, the same band of antialiased corner pixels, the same curve.
#[derive(Clone, Copy)]
struct DevBox {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    rad: f32,
    band: i32,
}

impl DevBox {
    fn new(x0: i32, y0: i32, x1: i32, y1: i32, rad: f32) -> DevBox {
        let rad = rad
            .min(x1.saturating_sub(x0) as f32 / 2.0)
            .min(y1.saturating_sub(y0) as f32 / 2.0)
            .max(0.0);
        DevBox {
            x0,
            y0,
            x1,
            y1,
            rad,
            band: rad.ceil() as i32,
        }
    }

    /// How much of the pixel `(x, y)` the box covers, 0 to 1; 0 for an empty box.
    #[inline]
    fn cover(&self, x: i32, y: i32) -> f32 {
        if self.x1 <= self.x0 || self.y1 <= self.y0 {
            return 0.0;
        }
        if x < self.x0 || x >= self.x1 || y < self.y0 || y >= self.y1 {
            return 0.0;
        }
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let (x0, y0, x1, y1) = (
            self.x0 as f32,
            self.y0 as f32,
            self.x1 as f32,
            self.y1 as f32,
        );
        let qy = if fy < y0 + self.rad {
            y0 + self.rad - fy
        } else if fy > y1 - self.rad {
            fy - (y1 - self.rad)
        } else {
            0.0
        };
        if qy <= 0.0 || self.band == 0 || (x >= self.x0 + self.band && x < self.x1 - self.band) {
            return 1.0;
        }
        let qx = if fx < x0 + self.rad {
            x0 + self.rad - fx
        } else if fx > x1 - self.rad {
            fx - (x1 - self.rad)
        } else {
            0.0
        };
        (self.rad - qx.hypot(qy) + 0.5).clamp(0.0, 1.0)
    }
}

/// Draws into one bitmap with a clip rectangle. Coordinates are logical px.
pub struct Painter<'a> {
    pub bmp: &'a mut Bitmap,
    pub gfx: &'a mut Gfx,
    pub scale: f32,
    /// Device px: x0, y0, x1, y1.
    clip: (i32, i32, i32, i32),
    /// Device px added to everything drawn in logical px: see [`offset`](Painter::offset).
    origin: (i32, i32),
    /// The frosted chrome's key, for [`fade`](Painter::fade): see
    /// [`set_frost_key`](Painter::set_frost_key).
    frost: Option<crate::frost::Key>,
    /// True only inside [`rbox_a_over_chrome`](Painter::rbox_a_over_chrome): `span` then mixes
    /// over chrome pixels as the compositor will show them.
    over_chrome: bool,
    /// True only inside [`over_chrome_ink`](Painter::over_chrome_ink): text and icons are laid
    /// over translucent premultiplied pixels as such.
    ink_over_chrome: bool,
    /// Whether this painter is [`layered`](Painter::layered)
    /// ([`set_layered`](Painter::set_layered)). False in every window without layers, and
    /// then nothing changes.
    #[cfg(feature = "layers")]
    layered: bool,
}

/// The alpha of a pixel of a layered painter ([`Painter::layered`]) after a blend at `a` parts
/// of 256 over it: `a + (1 - a) * old`, rounded. An opaque pixel and frosted chrome keep theirs,
/// and the result is never the chrome's mark.
#[inline]
pub(crate) fn over_alpha(old: u8, a: u32) -> u8 {
    if old == 255 || old == crate::frost::MARK {
        return old;
    }
    crate::frost::avoid_mark(((255 * a + old as u32 * (256 - a) + 128) >> 8) as u8)
}

impl<'a> Painter<'a> {
    pub fn new(bmp: &'a mut Bitmap, gfx: &'a mut Gfx, scale: f32) -> Painter<'a> {
        let clip = (0, 0, bmp.width as i32, bmp.height as i32);
        Painter {
            bmp,
            gfx,
            scale,
            clip,
            origin: (0, 0),
            frost: None,
            over_chrome: false,
            ink_over_chrome: false,
            #[cfg(feature = "layers")]
            layered: false,
        }
    }

    /// Makes this painter [`layered`](Self::layered) for the rest of its life. The host does
    /// it for every painter it makes for a window with composition layers
    /// (`Config::layers`, while no backdrop key is in force), before the application draws,
    /// so that every frame and every damaged piece of such a window draws by one rule;
    /// `Cx::place_layer` does it too (`host::layers::paint_slot`), for a painter made
    /// elsewhere.
    #[cfg(feature = "layers")]
    pub(crate) fn set_layered(&mut self) {
        self.layered = true;
    }

    /// Whether this painter keeps the fourth byte of the pixels it blends into as the alpha
    /// of what has been drawn over a layer's slot, and blends by the one rule that makes
    /// that alpha and the colour agree.
    ///
    /// A slot's pixel starts as the ground colour at alpha 0. Its three colour bytes are
    /// always what the drawing looks like over the ground; its fourth says how much of the
    /// pixel is the toolkit's (0 nothing, 255 all), so that the host can take the ground out
    /// again and show the rest over the layer's content with its true alpha. So in a layered
    /// painter every blend that does not cover a pixel completely also raises that pixel's
    /// alpha, `a + (1 - a) * old`, unless the pixel is opaque already (255) or frosted
    /// chrome ([`crate::frost::MARK`]); text and icons are laid on such pixels with one
    /// coverage for the three channels, as inside [`over_chrome_ink`](Self::over_chrome_ink).
    ///
    /// And for every pixel of a layered painter, over a slot or not, opaque or not, two
    /// blends are made differently from a painter that is not layered: a flat blend rounds
    /// colour and alpha to the nearest level (not down), so that the two stay together over
    /// any number of blends laid on one another; and a shadow of ten boxes
    /// ([`shadow_with`](Self::shadow_with)) is one blend of the boxes' joint cover, rounded
    /// once, not ten blends that each round down. Both have to hold beside a slot as well as
    /// over it, or a shadow or a translucent fill that crosses a slot's edge, or is drawn
    /// over two frames or two damaged pieces of which only one holds a slot, would step
    /// where the rule changed. The price: a shadow in a window with layers is not the
    /// shadow of the same window without them (see `docs/features/j1-layers-core.md`).
    ///
    /// Always false without the feature `layers`, and false until
    /// [`set_layered`](Self::set_layered): every byte this painter writes is then what it
    /// always was.
    #[inline]
    pub(crate) fn layered(&self) -> bool {
        #[cfg(feature = "layers")]
        {
            self.layered
        }
        #[cfg(not(feature = "layers"))]
        {
            false
        }
    }

    /// The key the chrome is frosted with this frame (`Frost::key`), or `None`: then
    /// [`fade`](Self::fade), and so [`crate::anim::pop`], mixes a popup over frosted chrome as the
    /// compositor will show it ([`crate::anim::Snapshot::crossfade_keyed`]). Without it a popup
    /// that fades over frosted chrome is keyed out with the chrome until halfway, then opaque.
    /// The window host sets it; an application with its own loop sets it after making the
    /// `Painter`.
    pub fn set_frost_key(&mut self, key: Option<crate::frost::Key>) {
        self.frost = key;
    }

    pub fn frost_key(&self) -> Option<&crate::frost::Key> {
        self.frost.as_ref()
    }

    /// One device pixel, in logical px: the width of a hairline.
    pub fn px(&self) -> f32 {
        1.0 / self.scale
    }

    fn dev_x(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32 + self.origin.0
    }

    fn dev_y(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32 + self.origin.1
    }

    /// Moves everything drawn from now on by `dx, dy` logical px, on top of any offset already
    /// set, and returns the offset before, to be given back to
    /// [`restore_offset`](Self::restore_offset). The move is rounded to whole device pixels, so
    /// what is drawn moved is pixel for pixel what is drawn in place: text and box edges stay
    /// as sharp. For something that slides: a toast rising into place, a page coming in.
    ///
    /// It moves what is given in logical px, a [`clip`](Self::clip) set afterwards included.
    /// It does not move a clip already set, nor the calls that take device px
    /// ([`fill_dev`](Self::fill_dev), [`blit`](Self::blit)): those say where in the bitmap, and
    /// a caller that wants them moved adds [`origin`](Self::origin) itself.
    /// [`dev_rect`](Self::dev_rect) gives the moved rectangle.
    pub fn offset(&mut self, dx: f32, dy: f32) -> (i32, i32) {
        let old = self.origin;
        self.origin = (
            old.0 + (dx * self.scale).round() as i32,
            old.1 + (dy * self.scale).round() as i32,
        );
        old
    }

    pub fn restore_offset(&mut self, origin: (i32, i32)) {
        self.origin = origin;
    }

    /// The offset in force, in device px: zero unless [`offset`](Self::offset) set one.
    pub fn origin(&self) -> (i32, i32) {
        self.origin
    }

    /// Saves the pixels of `r` (cut to the clip) as they are now: before drawing something
    /// there that is to be faded ([`fade`](Self::fade)), or to keep the old content of a region
    /// that is about to change ([`crate::anim::PageTransition`]).
    pub fn snapshot(&self, r: Rect) -> crate::anim::Snapshot {
        let (x0, y0, x1, y1) = self.dev_rect(r);
        let c = self.clip;
        crate::anim::Snapshot::take(self.bmp, x0.max(c.0), y0.max(c.1), x1.min(c.2), y1.min(c.3))
    }

    /// Fades everything drawn since `under` was taken, in its rectangle, to `opacity` as one
    /// thing: at 1 it stays as drawn, at 0 it is gone, and at a half a popup's shadow, frame
    /// and text are half there together, with none of them showing through another. This is
    /// how a group of drawing calls gets an opacity in a painter that has no layers; the cost
    /// is a copy and a blend of the rectangle. See [`crate::anim::pop`] for the usual wrapper.
    pub fn fade(&mut self, under: &crate::anim::Snapshot, opacity: f32) {
        under.crossfade_keyed(self.bmp, opacity, self.frost.as_ref());
    }

    /// Restricts drawing to `r` (intersected with the bitmap) and returns the previous clip, to be
    /// given back to [`restore`](Self::restore).
    pub fn clip(&mut self, r: Rect) -> (i32, i32, i32, i32) {
        let old = self.clip;
        self.clip = (
            self.dev_x(r.x).max(old.0),
            self.dev_y(r.y).max(old.1),
            self.dev_x(r.right()).min(old.2),
            self.dev_y(r.bottom()).min(old.3),
        );
        old
    }

    /// [`clip`](Self::clip) in device px of the bitmap, as [`clip_dev`](Self::clip_dev) gives
    /// them; returns the previous clip for [`restore`](Self::restore).
    pub(crate) fn clip_to_dev(
        &mut self,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
    ) -> (i32, i32, i32, i32) {
        let old = self.clip;
        self.clip = (x0.max(old.0), y0.max(old.1), x1.min(old.2), y1.min(old.3));
        old
    }

    pub fn restore(&mut self, clip: (i32, i32, i32, i32)) {
        self.clip = clip;
    }

    #[inline]
    fn span(&mut self, y: i32, x0: i32, x1: i32, c: Rgb, a: f32) {
        let (x0, x1) = (x0.max(self.clip.0), x1.min(self.clip.2));
        if y < self.clip.1 || y >= self.clip.3 || x0 >= x1 || a <= 0.0 {
            return;
        }
        let o = (y as usize * self.bmp.width as usize + x0 as usize) * 4;
        let layered = self.layered();
        let row = &mut self.bmp.pixels[o..o + (x1 - x0) as usize * 4];
        if a >= 1.0 {
            let px = [c[2], c[1], c[0], 255];
            for d in row.as_chunks_mut::<4>().0 {
                d.copy_from_slice(&px);
            }
        } else if let Some(key) = self.frost.filter(|_| self.over_chrome) {
            // Over chrome pixels (alpha MARK): mix the keyed chrome with the opaque fill, as the
            // compositor will show it. A blend over an already premultiplied pixel also
            // composites alpha, using the same weights as the colour channels.
            // A NaN alpha draws nothing, as in the plain blend below.
            let mixed = if a.is_nan() {
                0
            } else {
                crate::anim::region::parts(a)
            };
            let new = [c[2], c[1], c[0], 255];
            let a = (a * 256.0) as u32;
            let ia = 256 - a;
            for d in row.as_chunks_mut::<4>().0 {
                if d[3] == crate::frost::MARK {
                    *d = crate::anim::region::mix_pixel(*d, new, mixed, Some(&key));
                } else {
                    d[0] = ((c[2] as u32 * a + d[0] as u32 * ia) >> 8) as u8;
                    d[1] = ((c[1] as u32 * a + d[1] as u32 * ia) >> 8) as u8;
                    d[2] = ((c[0] as u32 * a + d[2] as u32 * ia) >> 8) as u8;
                    if d[3] != 255 {
                        let alpha = ((255 * a + d[3] as u32 * ia) >> 8) as u8;
                        d[3] = crate::frost::avoid_mark(alpha);
                    }
                }
            }
        } else if layered {
            // One rule for every pixel of a layered painter, over a slot and beside it, so
            // that a fill that crosses a slot's edge has no step there: the alpha taken to
            // the nearest part of 256, and colour and alpha both rounded to the nearest
            // level. (The plain blend below cuts all three down, which over a slot would let
            // the colour fall behind the alpha a level with every blend laid on another.)
            let a = ((a * 256.0 + 0.5) as u32).min(256);
            let ia = 256 - a;
            for d in row.as_chunks_mut::<4>().0 {
                d[0] = ((c[2] as u32 * a + d[0] as u32 * ia + 128) >> 8) as u8;
                d[1] = ((c[1] as u32 * a + d[1] as u32 * ia + 128) >> 8) as u8;
                d[2] = ((c[0] as u32 * a + d[2] as u32 * ia + 128) >> 8) as u8;
                d[3] = over_alpha(d[3], a);
            }
        } else {
            let a = (a * 256.0) as u32;
            let ia = 256 - a;
            for d in row.as_chunks_mut::<4>().0 {
                d[0] = ((c[2] as u32 * a + d[0] as u32 * ia) >> 8) as u8;
                d[1] = ((c[1] as u32 * a + d[1] as u32 * ia) >> 8) as u8;
                d[2] = ((c[0] as u32 * a + d[2] as u32 * ia) >> 8) as u8;
            }
        }
    }

    pub fn fill(&mut self, r: Rect, c: Rgb) {
        self.rbox_a(r, 0.0, c, 1.0);
    }

    pub fn fill_a(&mut self, r: Rect, c: Rgb, a: f32) {
        self.rbox_a(r, 0.0, c, a);
    }

    /// [`fill_a`](Self::fill_a) that is continuous over frosted chrome: see
    /// [`rbox_a_over_chrome`](Self::rbox_a_over_chrome).
    pub fn fill_a_over_chrome(&mut self, r: Rect, c: Rgb, a: f32) {
        self.rbox_a_over_chrome(r, 0.0, c, a);
    }

    pub fn rbox(&mut self, r: Rect, radius: f32, c: Rgb) {
        self.rbox_a(r, radius, c, 1.0);
    }

    /// Fills the part of `r` that lies outside the rounded box `hole` of corner radius `radius`,
    /// and draws nothing inside it, so whatever is there stays (frosted chrome keeps its mark).
    /// Over one flat colour the pixels are those of filling `r` and then laying `hole` over it in
    /// that colour with [`rbox`](Self::rbox): the hole's cover is `rbox`'s own, cut to the 256
    /// steps a blend has before it is turned round. A pixel of frosted chrome the hole covers in
    /// part is mixed as [`rbox_a_over_chrome`](Self::rbox_a_over_chrome) does it, so the edge is
    /// smooth there too. For the curve at the foot of a tab.
    pub(crate) fn fill_outside(&mut self, r: Rect, hole: Rect, radius: f32, c: Rgb) {
        let (x0, y0, x1, y1) = self.dev_rect(r);
        let (hx0, hy0, hx1, hy1) = self.dev_rect(hole);
        let hole = DevBox::new(hx0, hy0, hx1, hy1, radius * self.scale);
        let was = std::mem::replace(&mut self.over_chrome, true);
        for y in y0.max(self.clip.1)..y1.min(self.clip.3) {
            for x in x0.max(self.clip.0)..x1.min(self.clip.2) {
                let inside = (hole.cover(x, y) * 256.0).floor() / 256.0;
                self.span(y, x, x + 1, c, 1.0 - inside);
            }
        }
        self.over_chrome = was;
    }

    /// A rounded rectangle with antialiased corners, blended at `alpha`.
    pub fn rbox_a(&mut self, r: Rect, radius: f32, c: Rgb, alpha: f32) {
        let (x0, y0, x1, y1) = (
            self.dev_x(r.x),
            self.dev_y(r.y),
            self.dev_x(r.right()),
            self.dev_y(r.bottom()),
        );
        self.rbox_dev(x0, y0, x1, y1, radius * self.scale, c, alpha);
    }

    /// [`rbox_a`](Self::rbox_a) for a fill that fades in or out over frosted chrome (a hover or
    /// selection row on a bar or pane that [`crate::frost`] makes see-through).
    ///
    /// Why a separate call: over a chrome pixel (alpha [`crate::frost::MARK`]) `rbox_a` at
    /// alpha below 1 keeps the mark, so the compositor still lets the backdrop through the
    /// fill, and at alpha 1 it writes an opaque pixel (alpha 255), so the fill suddenly stops
    /// letting it through: on Mica a hover fade darkens the tint for most of the fade and
    /// then jumps to a flat colour on the last frame. That is right for what it is for (a
    /// shadow or a dimming over chrome should stay see-through, an opaque button opaque) and
    /// is left exactly as it was.
    ///
    /// This call mixes a chrome pixel with the opaque fill as the compositor will show them
    /// (the chrome taken off the key and both premultiplied, as
    /// [`Snapshot::crossfade_keyed`](crate::anim::Snapshot::crossfade_keyed) does), so the
    /// fill lets the backdrop through less and less and is exactly the opaque `rbox_a(.., 1.0)`
    /// at alpha 1: no step. It needs the key ([`set_frost_key`](Self::set_frost_key)); with
    /// none, and over opaque pixels, it is `rbox_a` pixel for pixel. Over premultiplied
    /// pixels left by an earlier fill, it composites both colour and alpha.
    ///
    /// A chrome pixel it mixed is left premultiplied with its own alpha (below 255 and not
    /// 254), which [`crate::frost::key_out`] leaves alone. The ordinary text calls are wrong
    /// over it; draw a label or an icon on the fill inside
    /// [`over_chrome_ink`](Self::over_chrome_ink) (or with
    /// [`text_over_chrome`](Self::text_over_chrome) and
    /// [`icon_over_chrome`](Self::icon_over_chrome)), which lay ink over it correctly.
    pub fn rbox_a_over_chrome(&mut self, r: Rect, radius: f32, c: Rgb, alpha: f32) {
        let was = std::mem::replace(&mut self.over_chrome, true);
        self.rbox_a(r, radius, c, alpha);
        self.over_chrome = was;
    }

    /// Runs `draw`, in which every text and icon call of this painter ([`text`](Self::text) and
    /// its siblings, [`paragraph`](Self::paragraph), [`icon`](Self::icon),
    /// [`icon_rotated`](Self::icon_rotated)) can sit on a fill of
    /// [`rbox_a_over_chrome`](Self::rbox_a_over_chrome) or
    /// [`fill_a_over_chrome`](Self::fill_a_over_chrome), with no call to
    /// [`crate::frost::finish_premultiplied`].
    ///
    /// Why it is needed: such a fill leaves a pixel premultiplied with an alpha between 1 and 253
    /// (the chrome mixed with the fill, as the compositor will show them). Ordinary ink changes
    /// only the three colour bytes of a pixel and leaves its alpha, so over that pixel the ink
    /// is only as strong as the pixel's alpha (the backdrop shows through the letters) and its
    /// colour bytes can exceed the alpha, which is not a premultiplied colour at all.
    ///
    /// Inside the scope each pixel is treated by its alpha. At 255 (opaque, which is every pixel
    /// of a fill at alpha 1, of an opaque button, of everything not on chrome) the ink is the
    /// ordinary ink, byte for byte. At the chrome mark ([`crate::frost::MARK`]) it is the
    /// ordinary ink too, so ink on bare chrome still goes through the key pass as before. At any
    /// other alpha the ink is laid over the premultiplied pixel with one coverage for all three
    /// channels (so a ClearType mask gives grey edges there, as the premultiplied text of the
    /// terminal view does) and the alpha rises with the coverage; a result that lands on the
    /// mark is moved to 255. Outside the scope nothing changes, and calls inside it that draw no
    /// ink (fills, lines) draw as ever.
    ///
    /// Scopes nest, and the mode is restored when `draw` returns. Bare calls
    /// ([`text_over_chrome`](Self::text_over_chrome), [`icon_over_chrome`](Self::icon_over_chrome))
    /// cover the common one-label case. Layouts drawn by the rich text and field paths
    /// (`draw_rich`, text fields) are not covered.
    pub fn over_chrome_ink<R>(&mut self, draw: impl FnOnce(&mut Painter<'a>) -> R) -> R {
        let was = std::mem::replace(&mut self.ink_over_chrome, true);
        let out = draw(self);
        self.ink_over_chrome = was;
        out
    }

    /// [`text`](Self::text) for a label on an over-chrome fill: see
    /// [`over_chrome_ink`](Self::over_chrome_ink). Returns the width drawn.
    #[allow(clippy::too_many_arguments)] // as `text`
    pub fn text_over_chrome(
        &mut self,
        face: Face,
        size: f32,
        x: f32,
        cy: f32,
        text: &str,
        c: Rgb,
        max: f32,
    ) -> f32 {
        self.over_chrome_ink(|p| p.text(face, size, x, cy, text, c, max))
    }

    /// [`icon`](Self::icon) on an over-chrome fill: see [`over_chrome_ink`](Self::over_chrome_ink).
    pub fn icon_over_chrome(&mut self, glyph: &str, size: f32, cx: f32, cy: f32, c: Rgb) {
        self.over_chrome_ink(|p| p.icon(glyph, size, cx, cy, c));
    }

    #[allow(clippy::too_many_arguments)] // drawing call: a rectangle plus style, no natural grouping
    fn rbox_dev(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, rad: f32, c: Rgb, alpha: f32) {
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let rad = rad
            // each side measured as floats: a rectangle spanning most of the i32 range (a
            // nonsense slot) would overflow the integer subtraction; real sides are exact
            .min((x1 as f32 - x0 as f32) / 2.0)
            .min((y1 as f32 - y0 as f32) / 2.0)
            .max(0.0);
        let band = rad.ceil() as i32;
        for y in y0.max(self.clip.1)..y1.min(self.clip.3) {
            let fy = y as f32 + 0.5;
            let qy = if fy < y0 as f32 + rad {
                y0 as f32 + rad - fy
            } else if fy > y1 as f32 - rad {
                fy - (y1 as f32 - rad)
            } else {
                0.0
            };
            if qy <= 0.0 || band == 0 {
                self.span(y, x0, x1, c, alpha);
                continue;
            }
            self.span(y, x0 + band, x1 - band, c, alpha);
            for i in 0..band {
                for x in [x0 + i, x1 - 1 - i] {
                    let fx = x as f32 + 0.5;
                    let qx = if fx < x0 as f32 + rad {
                        x0 as f32 + rad - fx
                    } else if fx > x1 as f32 - rad {
                        fx - (x1 as f32 - rad)
                    } else {
                        0.0
                    };
                    let cover = (rad - qx.hypot(qy) + 0.5).clamp(0.0, 1.0);
                    self.span(y, x, x + 1, c, alpha * cover);
                    if x0 + i == x1 - 1 - i {
                        break;
                    }
                }
            }
        }
    }

    /// A filled box with a one-device-pixel outline.
    pub fn frame(&mut self, r: Rect, radius: f32, fill: Rgb, stroke: Rgb) {
        let (x0, y0, x1, y1) = (
            self.dev_x(r.x),
            self.dev_y(r.y),
            self.dev_x(r.right()),
            self.dev_y(r.bottom()),
        );
        let rad = radius * self.scale;
        self.rbox_dev(x0, y0, x1, y1, rad, stroke, 1.0);
        self.rbox_dev(
            x0 + 1,
            y0 + 1,
            x1 - 1,
            y1 - 1,
            (rad - 1.0).max(0.0),
            fill,
            1.0,
        );
    }

    /// `r` in device px, as the painter rounds it: x0, y0, x1, y1.
    pub fn dev_rect(&self, r: Rect) -> (i32, i32, i32, i32) {
        (
            self.dev_x(r.x),
            self.dev_y(r.y),
            self.dev_x(r.right()),
            self.dev_y(r.bottom()),
        )
    }

    /// A plain box in device px, blended at `alpha`, for marks the workspace reports in device px.
    pub fn fill_dev(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: Rgb, alpha: f32) {
        self.rbox_dev(x0, y0, x1, y1, 0.0, c, alpha);
    }

    /// A soft drop shadow around `r`, for popups: a few expanding translucent boxes. It is
    /// [`shadow_with`](Self::shadow_with) at strength 1.
    pub fn shadow(&mut self, r: Rect, radius: f32, dark: bool) {
        self.shadow_with(r, radius, dark, 1.0);
    }

    /// The shadow of [`shadow`](Self::shadow) drawn at strength `k`: each of its boxes is
    /// blended at `k` times the alpha, so 1 is that shadow, below 1 is lighter and above 1
    /// darker. It reaches as far at every strength, so a popup's bounds do not depend on it. `k`
    /// is held to 0..=4; 0, a negative number and NaN draw nothing.
    ///
    /// The shadow is ten rounded boxes, each growing by 1.4 px, blended one after another, the
    /// outermost first, each at a very small alpha: 0.010 on a light page and 0.024 on a dark
    /// one, times `k`. Every blend rounds to a whole level of 255, which throws away most of a
    /// small alpha and not evenly, so the shadow at `k` 0.5 is not exactly half as dark as the
    /// shadow at 1, nor the one at 2 twice as dark. That is the drawing every application's
    /// screenshots and pixel tests were made with, at whatever strength it passes (a menu
    /// [`Look`](crate::menu::Look)'s, for one), so for a given `k` it does not move by a level.
    ///
    /// The toolkit's shadow scale ([`set_shadow_scale`](super::set_shadow_scale)), called `s`
    /// here, acts on that drawing, not on `k`:
    ///
    /// - At an `s` of exactly 1, the default, the ten boxes are blended at `k` as above, pixel
    ///   for pixel, at any `k` from 0 to 4.
    /// - At an `s` of 0 nothing is drawn.
    /// - At any other `s` each pixel is given what the ten blends at `k` would leave it, `o`
    ///   (with each box's coverage of it as [`rbox_a`](Self::rbox_a) covers it), and is moved
    ///   the share `s` of the way from what it was, `g`, to that: `g + s (o - g)`, rounded once
    ///   (see `shadow_toward`). So at a scale of 0.7 the shadow darkens 70% as much as the
    ///   shadow at the same `k` darkens at scale 1, on a light page and a dark one alike, to
    ///   within the rounding of a level of 255, and the scales 0 and 1 are the ends of one
    ///   smooth range. A rectangle that is not finite draws nothing on this path.
    ///
    /// It honours the clip and the offset either way.
    ///
    /// In a [`layered`](Self::layered) painter (a window with composition layers) every pixel
    /// is given the ten boxes' joint cover instead, `1 - (1 - a)^n` for the `n` boxes that
    /// cover it at `a` each (with their coverage), blended once with black and rounded once,
    /// times the shadow scale. That is the shadow drawn straight over the layer's content too,
    /// so it does not step where it crosses a slot's edge, and a faint one whose boxes each
    /// round to nothing alone is still drawn. It is not the ten blends' shadow: about a sixth
    /// heavier on a light page, about a sixth to a quarter lighter on the dark palette's panes
    /// and nearly half lighter on a near-black one (`docs/features/j1-layers-core.md`).
    pub fn shadow_with(&mut self, r: Rect, radius: f32, dark: bool, k: f32) {
        if k.is_nan() || k <= 0.0 {
            return;
        }
        let steps = 10;
        let base: f32 = if dark { 0.024 } else { 0.010 };
        // The alpha of each box as the old drawing worked it out at `k`.
        let alpha = base * k.min(4.0);
        let s = Self::shadow_k();
        if alpha <= 0.0 || s <= 0.0 {
            return;
        }
        if self.layered() {
            // In a layered painter the shadow is one blend of the ten boxes' joint cover, on
            // every pixel (see above).
            self.shadow_toward(r, radius, alpha, s.min(1.0));
            return;
        }
        if s == 1.0 {
            for i in (1..=steps).rev() {
                let d = i as f32 * 1.4;
                let rr = Rect::new(r.x - d, r.y - d + 3.0, r.w + 2.0 * d, r.h + 2.0 * d);
                self.rbox_a(rr, radius + d, [0, 0, 0], alpha);
            }
            return;
        }
        self.shadow_toward(r, radius, alpha, s);
    }

    /// The ten blends of [`shadow_with`](Self::shadow_with) at the box alpha `alpha`, taken the
    /// share `t` of the way: each pixel goes from what is there, `g`, toward what the ten blends
    /// would leave, `o`, as `g + t (o - g)`, rounded once and held to 0..=255. `o` is worked out
    /// per colour channel with the old chain exactly as [`rbox_a`](Self::rbox_a) blends it (the
    /// outermost box first, each blend's alpha, `alpha` times the box's coverage of the pixel,
    /// cut to 1/256 steps and its result shifted down), so at a `t` of 1 this is the old drawing
    /// at that alpha pixel for pixel, and at any other `t` the darkening is `t` times what that
    /// drawing darkens, on a light page and a dark one alike.
    ///
    /// In a [`layered`](Self::layered) painter, on every pixel: the boxes' joint cover is
    /// worked out first, in floating point, and the pixel blended once toward black by it
    /// times `t`, colour and alpha rounded to the nearest level; a pixel is left alone only
    /// when that joint blend rounds to nothing (so a faint shadow is not lost box by box).
    ///
    /// A rectangle with a coordinate or size that is not finite draws nothing, as with
    /// [`soft_shadow`](Self::soft_shadow), and the device pixels are worked out with saturating
    /// arithmetic, so a huge box under an offset is cut to the clip and never overflows.
    fn shadow_toward(&mut self, r: Rect, radius: f32, alpha: f32, t: f32) {
        if ![r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) {
            return;
        }
        let steps = 10;
        let (scale, origin) = (self.scale, self.origin);
        // `dev_x` and `dev_y`, saturating: the same pixel for every box that fits an i32.
        let dev = |v: f32, o: i32| ((v * scale).round() as i32).saturating_add(o);
        let boxes: Vec<DevBox> = (1..=steps)
            .map(|i| {
                let d = i as f32 * 1.4;
                let rr = Rect::new(r.x - d, r.y - d + 3.0, r.w + 2.0 * d, r.h + 2.0 * d);
                DevBox::new(
                    dev(rr.x, origin.0),
                    dev(rr.y, origin.1),
                    dev(rr.right(), origin.0),
                    dev(rr.bottom(), origin.1),
                    (radius + d) * scale,
                )
            })
            .collect();
        // The largest box holds the others (they grow on every side but the offset is the same).
        let outer = boxes[steps - 1];
        let (x0, x1) = (outer.x0.max(self.clip.0), outer.x1.min(self.clip.2));
        let (y0, y1) = (outer.y0.max(self.clip.1), outer.y1.min(self.clip.3));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let layered = self.layered();
        for y in y0..y1 {
            let o = (y as usize * self.bmp.width as usize + x0 as usize) * 4;
            let row = &mut self.bmp.pixels[o..o + (x1 - x0) as usize * 4];
            for (i, d) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let x = x0 + i as i32;
                if layered {
                    // In a layered painter, over a slot and beside it alike (a shadow that
                    // crosses a slot's edge has no step there): what the ten boxes cover
                    // together, worked out first, blended once and rounded once. Ten small
                    // blends each lose a level on a dark ground, and a faint shadow's boxes
                    // each round to nothing alone.
                    let mut keep = 1.0f32;
                    for b in &boxes {
                        keep *= 1.0 - (alpha * b.cover(x, y)).clamp(0.0, 1.0);
                    }
                    let a = (((1.0 - keep) * t * 256.0 + 0.5) as u32).min(256);
                    if a != 0 {
                        for c in &mut d[..3] {
                            *c = ((*c as u32 * (256 - a) + 128) >> 8) as u8;
                        }
                        d[3] = over_alpha(d[3], a);
                    }
                    continue;
                }
                // Each box's blend as `span` makes it: the alpha in 1/256 steps, cut down.
                let mut keeps = [256u32; 10];
                let mut any = false;
                for (n, b) in boxes.iter().enumerate() {
                    let a = alpha * b.cover(x, y);
                    if a > 0.0 {
                        keeps[n] = 256 - (a * 256.0) as u32;
                        any |= keeps[n] != 256;
                    }
                }
                if !any {
                    continue;
                }
                for c in &mut d[..3] {
                    let g = *c as u32;
                    let mut v = g;
                    for &ia in keeps.iter().rev() {
                        v = (v * ia) >> 8;
                    }
                    let out = g as f32 + t * (v as f32 - g as f32);
                    *c = out.round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }

    /// A filled polygon (even-odd), antialiased by sampling each pixel on a 4 x 4 grid. For the
    /// logo's few small shapes; it tests every sample against every edge.
    pub fn polygon(&mut self, points: &[(f32, f32)], c: Rgb) {
        const GRID: i32 = 4;
        if points.len() < 3 {
            return;
        }
        let s = self.scale;
        let (ox, oy) = (self.origin.0 as f32, self.origin.1 as f32);
        let pts: Vec<(f32, f32)> = points
            .iter()
            .map(|&(x, y)| (x * s + ox, y * s + oy))
            .collect();
        let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for &(x, y) in &pts {
            (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
        }
        let inside = |px: f32, py: f32| {
            let mut odd = false;
            let mut a = pts[pts.len() - 1];
            for &b in &pts {
                if (a.1 > py) != (b.1 > py) && px < a.0 + (py - a.1) / (b.1 - a.1) * (b.0 - a.0) {
                    odd = !odd;
                }
                a = b;
            }
            odd
        };
        for y in y0.floor() as i32..y1.ceil() as i32 {
            for x in x0.floor() as i32..x1.ceil() as i32 {
                let mut hits = 0;
                for sy in 0..GRID {
                    for sx in 0..GRID {
                        let px = x as f32 + (sx as f32 + 0.5) / GRID as f32;
                        let py = y as f32 + (sy as f32 + 0.5) / GRID as f32;
                        hits += i32::from(inside(px, py));
                    }
                }
                self.span(y, x, x + 1, c, hits as f32 / (GRID * GRID) as f32);
            }
        }
    }

    /// Copies `src` rows `sy..sy + h` to device position `(dx, dy)`, clipped.
    pub fn blit(&mut self, src: &Bitmap, sy: i32, h: i32, dx: i32, dy: i32) {
        let x0 = dx.max(self.clip.0);
        let x1 = (dx + src.width as i32).min(self.clip.2);
        if x0 >= x1 {
            return;
        }
        let n = (x1 - x0) as usize * 4;
        for row in 0..h.min(src.height as i32 - sy) {
            let y = dy + row;
            if y < self.clip.1 || y >= self.clip.3 || sy + row < 0 {
                continue;
            }
            let s = ((sy + row) as usize * src.width as usize + (x0 - dx) as usize) * 4;
            let d = (y as usize * self.bmp.width as usize + x0 as usize) * 4;
            self.bmp.pixels[d..d + n].copy_from_slice(&src.pixels[s..s + n]);
            if self.layered() {
                // A copy covers what was there: its pixels are the toolkit's own, whatever
                // the source's fourth byte says (a bitmap never cleared has 0 there).
                for px in self.bmp.pixels[d..d + n].as_chunks_mut::<4>().0 {
                    if px[3] != crate::frost::MARK {
                        px[3] = 255;
                    }
                }
            }
        }
    }

    /// The width of one line of text, in logical px.
    pub fn measure(&mut self, face: Face, size: f32, text: &str) -> f32 {
        self.gfx.measure_at(face, size, text, self.scale)
    }

    /// `text` shortened with an ellipsis so it fits `max` logical px. Empty text stays empty,
    /// however narrow `max` is.
    pub fn elide(&mut self, face: Face, size: f32, text: &str, max: f32) -> String {
        if text.is_empty() || self.measure(face, size, text) <= max {
            return text.to_string();
        }
        // Trailing spaces and dots are dropped before the ellipsis, so "notes.md" never reads
        // "notes.…".
        let cut = |end: usize| {
            format!(
                "{}…",
                text[..end].trim_end_matches(|c: char| c.is_whitespace() || c == '.')
            )
        };
        let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
        let (mut lo, mut hi) = (0, ends.len());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if mid < ends.len() && self.measure(face, size, &cut(ends[mid])) <= max {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        cut(ends[lo])
    }

    fn draw_layout(&mut self, layout: &Layout<Brush>, x: f32, y: f32) {
        let (w, h) = (
            layout.width().ceil() as i32 + 2,
            layout.height().ceil() as i32 + 2,
        );
        let (x, y) = (x + self.origin.0 as f32, y + self.origin.1 as f32);
        let (xi, yi) = (x.floor() as i32, y.floor() as i32);
        let c = self.clip;
        if xi >= c.2 || yi >= c.3 || xi + w <= c.0 || yi + h <= c.1 {
            return;
        }
        let over = self.ink_over_chrome;
        self.lay(layout, x, y, None, over);
    }

    /// Hands a layout to the text engine at the device position `(x, y)`: the one place the
    /// painter does, so that the one rule of a layered painter ([`layered`](Self::layered))
    /// holds for every text call. `tint` draws every glyph in one colour; `over_chrome` asks
    /// for the ink of [`over_chrome_ink`](Self::over_chrome_ink).
    ///
    /// In a layered painter, and with `over_chrome`, each pixel is treated by its alpha: an
    /// opaque one and a frosted one get the plain ink, any other (a slot's open ground, an
    /// over-chrome fill) gets it with one coverage for the three channels and its alpha
    /// raised by it. Otherwise the ink is the plain ink everywhere, as it always was.
    pub(super) fn lay(
        &mut self,
        layout: &Layout<Brush>,
        x: f32,
        y: f32,
        tint: Option<Rgb>,
        over_chrome: bool,
    ) {
        let by_alpha = over_chrome || self.layered();
        let (engine, mark) = (&mut self.gfx.engine, crate::frost::MARK);
        match (by_alpha, tint) {
            (true, None) => {
                engine.draw_layout_clipped_over_chrome(self.bmp, layout, x, y, self.clip, mark)
            }
            (true, Some(rgb)) => engine.draw_layout_clipped_tinted_over_chrome(
                self.bmp, layout, x, y, self.clip, rgb, mark,
            ),
            (false, None) => engine.draw_layout_clipped(self.bmp, layout, x, y, self.clip),
            (false, Some(rgb)) => {
                engine.draw_layout_clipped_tinted(self.bmp, layout, x, y, self.clip, rgb)
            }
        }
    }

    /// One line of text starting at `x`, vertically centred on `cy`, elided to `max` logical px.
    /// Returns the width drawn.
    #[allow(clippy::too_many_arguments)] // drawing call: a rectangle plus style, no natural grouping
    pub fn text(
        &mut self,
        face: Face,
        size: f32,
        x: f32,
        cy: f32,
        text: &str,
        c: Rgb,
        max: f32,
    ) -> f32 {
        self.text_with_cut(face, size, x, cy, text, c, max).0
    }

    /// The same drawing as [`Self::text`], with whether it shortened the text.
    #[allow(clippy::too_many_arguments)] // the same arguments as text
    pub(crate) fn text_with_cut(
        &mut self,
        face: Face,
        size: f32,
        x: f32,
        cy: f32,
        text: &str,
        c: Rgb,
        max: f32,
    ) -> (f32, bool) {
        if text.is_empty() || max <= 0.0 {
            return (0.0, false);
        }
        let shown;
        let mut text = text;
        let cut = max.is_finite() && self.measure(face, size, text) > max;
        if cut {
            shown = self.elide(face, size, text, max);
            text = &shown;
        }
        let layout = self.gfx.layout(face, size * self.scale, c, 0.0, text);
        let y = (cy * self.scale - layout.height() / 2.0).round();
        self.draw_layout(&layout, (x * self.scale).round(), y);
        (layout.width() / self.scale, cut)
    }

    /// The height of one line of `face` text at `size`, and how far its baseline is below the
    /// line's top, both in logical px (the two numbers [`text`](Self::text) centres and rounds
    /// by). Measured on a line of "Ag", so it does not depend on what is drawn. A size that is
    /// not a positive number gives `(0.0, 0.0)`. For a caller that lines up texts of different
    /// sizes on one baseline.
    pub fn text_metrics(&mut self, face: Face, size: f32) -> (f32, f32) {
        if !(size.is_finite() && size > 0.0) {
            return (0.0, 0.0);
        }
        let layout = self
            .gfx
            .layout(face, size * self.scale, [0, 0, 0], 0.0, "Ag");
        let baseline = layout
            .lines()
            .next()
            .map_or(layout.height() * 0.8, |l| l.metrics().baseline);
        (layout.height() / self.scale, baseline / self.scale)
    }

    /// One line centred in `r`.
    pub fn text_center(&mut self, face: Face, size: f32, r: Rect, text: &str, c: Rgb) {
        let w = self.measure(face, size, text).min(r.w);
        self.text(face, size, r.x + (r.w - w) / 2.0, r.cy(), text, c, r.w);
    }

    /// One line ending at `right`.
    pub fn text_right(
        &mut self,
        face: Face,
        size: f32,
        right: f32,
        cy: f32,
        text: &str,
        c: Rgb,
    ) -> f32 {
        let w = self.measure(face, size, text);
        self.text(face, size, right - w, cy, text, c, f32::INFINITY);
        w
    }

    /// A 1 device px underline below the characters `range` (byte offsets) of `text`, which was
    /// or would be drawn by [`text`](Self::text) at `x` and `cy` with the same `face` and `size`.
    /// The position comes from the layout's baseline; the extent of the characters is measured as
    /// a prefix, so kerning across the boundary may move it by a fraction of a pixel.
    #[allow(clippy::too_many_arguments)] // drawing call: as `text`
    pub fn underline_range(
        &mut self,
        face: Face,
        size: f32,
        x: f32,
        cy: f32,
        text: &str,
        range: std::ops::Range<usize>,
        c: Rgb,
    ) {
        // An end inside a character is no range either (slicing there would panic).
        if range.start >= range.end
            || range.end > text.len()
            || !text.is_char_boundary(range.start)
            || !text.is_char_boundary(range.end)
        {
            return;
        }
        let before = self.measure(face, size, &text[..range.start]);
        let width = self.measure(face, size, &text[range.clone()]);
        let layout = self.gfx.layout(face, size * self.scale, c, 0.0, text);
        let top = (cy * self.scale - layout.height() / 2.0).round();
        let baseline = layout
            .lines()
            .next()
            .map_or(layout.height() * 0.8, |l| l.metrics().baseline);
        let y = (top + baseline.round() + 2.0) / self.scale;
        self.fill(Rect::new(x + before, y, width, 1.0 / self.scale), c);
    }

    /// A 1 device px line through the characters `range` (byte offsets) of `text`, which was or
    /// would be drawn by [`text`](Self::text) at `x` and `cy` with the same `face` and `size`: the
    /// mirror of [`underline_range`](Self::underline_range), for struck-out text. The line sits
    /// half the lower case's height above the baseline, taken as three tenths of the font size
    /// (the layout's metrics carry no x-height); the extent of the characters is measured as a
    /// prefix, so kerning across the boundary may move it by a fraction of a pixel. As with the
    /// underline, a range that is empty or past the end of `text` draws nothing, and its ends
    /// must be character boundaries.
    #[allow(clippy::too_many_arguments)] // drawing call: as `text`
    pub fn strikethrough_range(
        &mut self,
        face: Face,
        size: f32,
        x: f32,
        cy: f32,
        text: &str,
        range: std::ops::Range<usize>,
        c: Rgb,
    ) {
        // An end inside a character is no range either (slicing there would panic).
        if range.start >= range.end
            || range.end > text.len()
            || !text.is_char_boundary(range.start)
            || !text.is_char_boundary(range.end)
        {
            return;
        }
        let before = self.measure(face, size, &text[..range.start]);
        let width = self.measure(face, size, &text[range.clone()]);
        let layout = self.gfx.layout(face, size * self.scale, c, 0.0, text);
        let top = (cy * self.scale - layout.height() / 2.0).round();
        let baseline = layout
            .lines()
            .next()
            .map_or(layout.height() * 0.8, |l| l.metrics().baseline);
        let y = (top + baseline.round() - 0.3 * size * self.scale).round();
        self.fill(
            Rect::new(x + before, y / self.scale, width, 1.0 / self.scale),
            c,
        );
    }

    /// An icon from [`glyph`](crate::glyph), `size` logical px across, centred on a point.
    pub fn icon(&mut self, glyph: &str, size: f32, cx: f32, cy: f32, c: Rgb) {
        let side = size * self.scale;
        let mask = self.gfx.icon(glyph, side);
        self.blit_icon_mask(&mask, side, cx, cy, c);
    }

    /// Wrapped text in a column `w` wide starting at `(x, y)`. Returns the height used.
    #[allow(clippy::too_many_arguments)] // drawing call: a rectangle plus style, no natural grouping
    pub fn paragraph(
        &mut self,
        face: Face,
        size: f32,
        x: f32,
        y: f32,
        w: f32,
        text: &str,
        c: Rgb,
    ) -> f32 {
        self.paragraph_wrapped(face, size, x, y, w, text, c, Wrap::Words)
    }

    /// [`paragraph`](Self::paragraph), breaking its lines by `wrap`: with [`Wrap::Words`] it is
    /// `paragraph` exactly, and with [`Wrap::Anywhere`] a word wider than the column (a path, a
    /// registry key, a long URL) is broken between two clusters instead of running past the
    /// column's right edge. Returns the height used. The layouts of the two modes are cached
    /// apart, so a text drawn both ways is shaped twice.
    #[allow(clippy::too_many_arguments)] // as `paragraph`, and the wrap
    pub fn paragraph_wrapped(
        &mut self,
        face: Face,
        size: f32,
        x: f32,
        y: f32,
        w: f32,
        text: &str,
        c: Rgb,
        wrap: Wrap,
    ) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let layout = self.gfx.layout_wrapped(
            face,
            size * self.scale,
            c,
            (w * self.scale).max(1.0),
            text,
            wrap,
        );
        self.draw_layout(&layout, (x * self.scale).round(), (y * self.scale).round());
        layout.height() / self.scale
    }

    /// The height [`paragraph`](Self::paragraph) would use for `text` in a column `w` wide,
    /// without drawing it: what a caller needs to size a wrapped block before it is laid out.
    /// Empty text has no height. The column is taken as `paragraph` takes it: at least one
    /// device px, so a narrow, negative or NaN width gives one word per line instead of a panic,
    /// and an infinite width never wraps, so the text is one line.
    pub fn paragraph_height(&mut self, face: Face, size: f32, w: f32, text: &str) -> f32 {
        self.paragraph_height_wrapped(face, size, w, text, Wrap::Words)
    }

    /// The height [`paragraph_wrapped`](Self::paragraph_wrapped) would use with the same `wrap`:
    /// [`paragraph_height`](Self::paragraph_height) for [`Wrap::Words`], and for
    /// [`Wrap::Anywhere`] the height with the long words broken, which is never less.
    pub fn paragraph_height_wrapped(
        &mut self,
        face: Face,
        size: f32,
        w: f32,
        text: &str,
        wrap: Wrap,
    ) -> f32 {
        self.paragraph_metrics_wrapped(face, size, w, text, wrap).0
    }

    /// The wrapped lines of [`paragraph`](Self::paragraph), without drawing them, for a caller
    /// that must know where its text went: hit testing and a selection highlight.
    ///
    /// Give it the face, size, width, text and colour `paragraph` is given. Layouts are cached by
    /// all five, colour included, so with the same five this reads the very layout `paragraph`
    /// draws, from the cache, and the lines break exactly where the drawn text does; with another
    /// colour it shapes the text a second time. `width` is the column width in logical px, as
    /// `paragraph` takes it (zero or less is treated as one device px, as there). The first line
    /// starts at y = 0; `y` is the top of the line's box and `height` its height, both logical px.
    ///
    /// `range` is the line's byte range in `text`, and `stops` holds the x of every character
    /// boundary in that line from its left edge, in the order the text runs: one entry for the
    /// start of the line, one after each char, so `stops.len()` is the line's char count plus
    /// one. `stops` and `range` agree with the drawn glyph positions because they are read from
    /// the same parley layout's runs, not measured again. The chars inside a cluster (an accent
    /// after its letter, the parts of a joined emoji or a flag) get the x of the cluster's start
    /// and `false` in `edges`. Empty text gives no lines; a line that wraps after a space
    /// includes the space's width in its last stop.
    ///
    /// The work is linear in the length of the text.
    pub fn paragraph_lines(
        &mut self,
        face: Face,
        size: f32,
        width: f32,
        text: &str,
        c: Rgb,
    ) -> Vec<Line> {
        self.paragraph_lines_wrapped(face, size, width, text, c, Wrap::Words)
    }

    /// The wrapped lines of [`paragraph_wrapped`](Self::paragraph_wrapped) with the same `wrap`,
    /// as [`paragraph_lines`](Self::paragraph_lines) reports those of `paragraph`: with
    /// [`Wrap::Words`] it is `paragraph_lines` exactly. With [`Wrap::Anywhere`] a line may end
    /// inside a word; its `range` then ends where the next line's starts, as at any wrap without
    /// a line break, and the lines still join back into the text with nothing added.
    pub fn paragraph_lines_wrapped(
        &mut self,
        face: Face,
        size: f32,
        width: f32,
        text: &str,
        c: Rgb,
        wrap: Wrap,
    ) -> Vec<Line> {
        if text.is_empty() {
            return Vec::new();
        }
        let layout = self.gfx.layout_wrapped(
            face,
            size * self.scale,
            c,
            (width * self.scale).max(1.0),
            text,
            wrap,
        );
        layout_lines(&layout, text, self.scale)
    }

    /// The x offset of each character boundary of `text` (one entry per `char`, plus the end), in
    /// logical px, for carets and selections in a text field.
    pub fn caret_stops(&mut self, face: Face, size: f32, text: &str) -> Vec<f32> {
        self.gfx.caret_stops_at(face, size, text, self.scale)
    }
}

/// The [`Line`]s of `layout`, which was shaped from `text` at `scale` device px to a logical
/// one: what [`Painter::paragraph_lines_wrapped`] reports, also for a caller that shapes a
/// paragraph of a longer text on its own ([`crate::seltext::LongText`]).
pub(crate) fn layout_lines(layout: &Layout<Brush>, text: &str, scale: f32) -> Vec<Line> {
    let mut lines = Vec::with_capacity(layout.len());
    lines.extend(
        layout
            .lines()
            .filter_map(|line| layout_line(line, text, scale)),
    );
    lines
}

/// The stops of one interaction row, in the same coordinates as the whole layout's rows.
pub(crate) fn layout_line(line: parley::Line<'_, Brush>, text: &str, scale: f32) -> Option<Line> {
    let range = line.text_range();
    let metrics = line.metrics();
    let piece = text.get(range.clone())?;
    // The stop index of every char boundary of the line, by byte offset from its start,
    // so a cluster finds its stops without counting chars from the start of the line.
    let mut index = vec![usize::MAX; piece.len() + 1];
    let mut count = 0;
    for (b, _) in piece.char_indices() {
        index[b] = count;
        count += 1;
    }
    index[piece.len()] = count;
    let count = count + 1;
    // Device px, one entry per char boundary of the line, NaN until a run gives it.
    let mut xs = vec![f32::NAN; count];
    let mut edges = vec![true; count];
    // A run may appear as several glyph runs when its styles differ; its clusters are
    // all there once, on the first of them.
    let mut seen = None;
    for item in line.items() {
        let parley::PositionedLayoutItem::GlyphRun(run) = item else {
            continue;
        };
        if seen == Some(run.run().index()) {
            continue;
        }
        seen = Some(run.run().index());
        let rtl = run.run().is_rtl();
        let mut x = run.offset();
        for cluster in run.run().visual_clusters() {
            let at = cluster.text_range();
            let advance = cluster.advance();
            let (a, b) = (
                at.start.clamp(range.start, range.end) - range.start,
                at.end.clamp(range.start, range.end) - range.start,
            );
            x += advance;
            let (Some(&first), Some(&last)) = (index.get(a), index.get(b)) else {
                continue;
            };
            if first == usize::MAX || last == usize::MAX || last < first {
                continue;
            }
            let left = x - advance;
            // Where the text of this cluster starts and ends, in reading order: for
            // right-to-left text the first char is at the cluster's right edge.
            let (from, to) = if rtl {
                (left + advance, left)
            } else {
                (left, left + advance)
            };
            // The chars inside the cluster sit at its start and are no edge.
            for (i, slot) in xs[first..last].iter_mut().enumerate() {
                if slot.is_nan() {
                    *slot = from;
                }
                if i > 0 {
                    edges[first + i] = false;
                }
            }
            if xs[last].is_nan() {
                xs[last] = if first == last { from } else { to };
            }
        }
    }
    let left = (metrics.offset + metrics.inline_min_coord) / scale;
    let first_known = xs.iter().position(|x| !x.is_nan());
    match first_known {
        Some(i) => {
            let v = xs[i];
            for slot in &mut xs[..i] {
                *slot = v;
            }
        }
        None => {
            xs.fill(left * scale);
        }
    }
    for i in 1..xs.len() {
        if xs[i].is_nan() {
            xs[i] = xs[i - 1];
        }
    }
    edges[0] = true;
    edges[count - 1] = true;
    Some(Line {
        range,
        y: metrics.block_min_coord / scale,
        height: (metrics.block_max_coord - metrics.block_min_coord) / scale,
        stops: xs.into_iter().map(|x| x / scale).collect(),
        edges,
    })
}

mod metrics;

#[cfg(test)]
#[path = "gfx/hatch_tests.rs"]
mod hatch_tests;
#[cfg(all(test, feature = "layers"))]
#[path = "gfx/layered_tests.rs"]
mod layered_tests;

#[cfg(test)]
#[path = "gfx/over_chrome_ink_tests.rs"]
mod over_chrome_ink_tests;
#[cfg(test)]
#[path = "gfx/over_chrome_tests.rs"]
mod over_chrome_tests;
#[cfg(test)]
#[path = "gfx/theme_default_tests.rs"]
mod theme_default_tests;

#[cfg(test)]
#[path = "gfx/directwrite_tests.rs"]
mod directwrite_tests;
#[cfg(test)]
#[path = "gfx/italic_tests.rs"]
mod italic_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glyph;

    #[test]
    fn a_line_under_or_through_a_range_that_ends_inside_a_character_draws_nothing() {
        let mut gfx = Gfx::new();
        let mut bmp = Bitmap::new(60, 30);
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            let c: Rgb = [255, 255, 255];
            p.underline_range(Face::Ui, 13.0, 2.0, 15.0, "aé b", 2..3, c);
            p.strikethrough_range(Face::Ui, 13.0, 2.0, 15.0, "aé b", 1..2, c);
        }
        assert!(bmp.pixels.iter().all(|&b| b == 0), "nothing was drawn");
    }

    #[test]
    fn eliding_empty_text_to_a_negative_width_is_empty_text() {
        let mut gfx = Gfx::new();
        let mut bmp = Bitmap::new(8, 8);
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        assert_eq!(p.elide(Face::Ui, 13.0, "", -5.0), "");
        assert_eq!(p.elide(Face::Ui, 13.0, "", f32::NAN), "");
        assert_eq!(p.elide(Face::Ui, 13.0, "abc", -5.0), "…");
    }

    /// Every icon parses to the end, stays on its grid and puts ink on it.
    #[test]
    fn every_icon_draws_inside_its_square() {
        let mut gfx = Gfx::new();
        for (name, path) in glyph::ALL {
            let parsed = zeno::PathData::commands(path).count();
            let asked = path.bytes().filter(|b| b.is_ascii_alphabetic()).count();
            assert!(parsed >= asked, "{name}: {parsed} commands of {asked}");
            let m = gfx.icon(path, 64.0);
            let h = m.data.len() / m.width.max(1);
            assert!(m.width >= 32 || h >= 32, "{name} is {} by {h}", m.width);
            assert!(m.left >= 0 && m.top >= 0, "{name} starts outside");
            assert!(
                m.left + m.width as i32 <= 64 && m.top + h as i32 <= 64,
                "{name} ends outside"
            );
            assert!(m.data.contains(&255), "{name} has no ink");
        }
    }

    /// The sheet a person looks at: every icon at the sizes the apps use, in both themes.
    /// `cargo test -p mdshared-ui icon_sheet -- --ignored`, then open target/icons.png.
    #[test]
    #[ignore]
    fn icon_sheet() {
        let sizes = [8.5, 10.0, 13.0, 15.0, 16.0, 20.0, 32.0];
        let (cell, cols) = (180.0, 6);
        let rows = glyph::ALL.len().div_ceil(cols);
        let themes = [
            (rgb(0xfbfbfb), rgb(0x1f1f1f)),
            (rgb(0x1f1f1f), rgb(0xededed)),
        ];
        for (scale, file) in [(1.0, "icons.png"), (1.5, "icons-150.png")] {
            let mut bmp = Bitmap::new(
                (cell * cols as f32 * 2.0 * scale) as u32,
                (rows as f32 * 62.0 * scale) as u32,
            );
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            for (half, (bg, fg)) in themes.into_iter().enumerate() {
                let ox = half as f32 * cell * cols as f32;
                p.fill(
                    Rect::new(ox, 0.0, cell * cols as f32, rows as f32 * 62.0),
                    bg,
                );
                for (i, (name, path)) in glyph::ALL.iter().enumerate() {
                    let (x, y) = (ox + (i % cols) as f32 * cell, (i / cols) as f32 * 62.0);
                    let mut cx = x + 12.0;
                    for s in sizes {
                        p.icon(path, s, cx + s / 2.0, y + 22.0, fg);
                        cx += s + 6.0;
                    }
                    p.text(Face::Ui, 10.0, x + 12.0, y + 50.0, name, fg, cell);
                }
            }
            let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
            bmp.write_png(&out.join(file)).unwrap();
        }
    }

    /// A white page with `draw` on it, at the scale of one.
    fn marked(draw: impl FnOnce(&mut Painter<'_>)) -> Bitmap {
        let mut bmp = Bitmap::new(120, 48);
        let mut gfx = Gfx::new();
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            p.fill(Rect::new(0.0, 0.0, 120.0, 48.0), [255, 255, 255]);
            draw(&mut p);
        }
        bmp
    }

    /// The rows of `bmp` that hold `c` exactly, and on each the first and last column that does.
    fn rows_of(bmp: &Bitmap, c: [u8; 3]) -> Vec<(usize, usize, usize)> {
        let wanted = [c[2], c[1], c[0]];
        (0..bmp.height as usize)
            .filter_map(|y| {
                let cols: Vec<usize> = (0..bmp.width as usize)
                    .filter(|&x| {
                        let at = (y * bmp.width as usize + x) * 4;
                        bmp.pixels[at..at + 3] == wanted
                    })
                    .collect();
                Some((y, *cols.first()?, *cols.last()?))
            })
            .collect()
    }

    #[test]
    fn a_strikethrough_draws_a_line_where_the_underline_is_not() {
        let text = "struck out";
        let red = [255, 0, 0];
        let plain = |p: &mut Painter| {
            p.text(Face::Ui, 14.0, 12.0, 24.0, text, [0, 0, 0], 200.0);
        };
        let underline = marked(|p| {
            plain(p);
            p.underline_range(Face::Ui, 14.0, 12.0, 24.0, text, 0..text.len(), red);
        });
        let strike = marked(|p| {
            plain(p);
            p.strikethrough_range(Face::Ui, 14.0, 12.0, 24.0, text, 0..text.len(), red);
        });
        let under = rows_of(&underline, red);
        let through = rows_of(&strike, red);
        assert_eq!(under.len(), 1, "the underline is one device px: {under:?}");
        assert_eq!(through.len(), 1, "the strike is one device px: {through:?}");
        assert!(
            through[0].0 < under[0].0,
            "the strike is above the baseline: {through:?} against {under:?}"
        );
        // The same characters, so the same span: only its height differs.
        assert_eq!(
            (through[0].1, through[0].2),
            (under[0].1, under[0].2),
            "the strike crosses exactly what the underline runs under"
        );
        // An empty range draws nothing, as the underline does.
        let none = marked(|p| {
            p.strikethrough_range(Face::Ui, 14.0, 12.0, 24.0, text, 4..4, red);
        });
        assert!(rows_of(&none, red).is_empty());
    }

    /// Every kind of drawing the painter has, around the point 20, 16.
    fn scene(p: &mut Painter<'_>) {
        p.shadow(Rect::new(20.0, 16.0, 60.0, 30.0), 6.0, false);
        p.frame(
            Rect::new(20.0, 16.0, 60.0, 30.0),
            6.0,
            [240, 240, 240],
            [90, 90, 90],
        );
        p.rbox_a(Rect::new(24.5, 20.0, 12.0, 8.0), 3.0, [200, 30, 30], 0.6);
        p.text(Face::Ui, 13.0, 26.0, 31.0, "Offset", [10, 10, 10], 50.0);
        p.underline_range(Face::Ui, 13.0, 26.0, 31.0, "Offset", 0..3, [0, 0, 200]);
        p.icon(glyph::CHECK, 12.0, 70.0, 26.0, [0, 120, 0]);
        p.polygon(&[(60.0, 36.0), (72.0, 36.0), (66.0, 44.0)], [120, 0, 120]);
        p.paragraph(
            Face::Ui,
            10.0,
            22.0,
            34.0,
            30.0,
            "two lines of it",
            [60, 60, 60],
        );
        let old = p.clip(Rect::new(20.0, 16.0, 8.0, 30.0));
        p.fill(Rect::new(0.0, 40.0, 200.0, 3.0), [0, 0, 0]);
        p.restore(old);
    }

    #[test]
    fn an_offset_moves_everything_by_whole_device_pixels_and_changes_nothing_else() {
        for (scale, by, moved) in [
            (1.0, (7.0, 5.0), (7, 5)),
            (1.0, (-3.4, 0.0), (-3, 0)),
            (1.5, (4.0, 2.0), (6, 3)),
            (1.25, (0.0, 9.0), (0, 11)),
        ] {
            let (w, h) = (180u32, 110u32);
            let draw = |by: Option<(f32, f32)>| {
                let mut bmp = Bitmap::new(w, h);
                let mut gfx = Gfx::new();
                {
                    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                    p.fill(Rect::new(0.0, 0.0, 200.0, 200.0), [255, 255, 255]);
                    assert_eq!(p.origin(), (0, 0));
                    if let Some((dx, dy)) = by {
                        let before = p.offset(dx, dy);
                        assert_eq!(before, (0, 0));
                        assert_eq!(p.origin(), moved);
                        // What `dev_rect` gives is where the drawing lands.
                        let at = p.dev_rect(Rect::new(20.0, 16.0, 60.0, 30.0));
                        assert_eq!(at.0, (20.0 * scale).round() as i32 + moved.0);
                        assert_eq!(at.1, (16.0 * scale).round() as i32 + moved.1);
                        scene(&mut p);
                        p.restore_offset(before);
                        assert_eq!(p.origin(), (0, 0));
                    } else {
                        scene(&mut p);
                    }
                }
                bmp
            };
            let (still, shifted) = (draw(None), draw(Some(by)));
            assert_ne!(still.pixels, shifted.pixels, "{by:?} moved nothing");
            let px = |bmp: &Bitmap, x: i32, y: i32| {
                if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                    return [255, 255, 255, 255];
                }
                let o = (y as usize * w as usize + x as usize) * 4;
                [
                    bmp.pixels[o],
                    bmp.pixels[o + 1],
                    bmp.pixels[o + 2],
                    bmp.pixels[o + 3],
                ]
            };
            for y in 0..h as i32 {
                for x in 0..w as i32 {
                    assert_eq!(
                        px(&shifted, x, y),
                        px(&still, x - moved.0, y - moved.1),
                        "scale {scale}, by {by:?}, at {x},{y}"
                    );
                }
            }
        }
    }

    #[test]
    fn offsets_add_up_and_leave_device_pixel_calls_and_an_earlier_clip_alone() {
        let bmp = marked(|p| {
            let old = p.clip(Rect::new(0.0, 0.0, 50.0, 48.0));
            let first = p.offset(10.0, 0.0);
            let second = p.offset(5.0, 2.0);
            assert_eq!((first, second, p.origin()), ((0, 0), (10, 0), (15, 2)));
            // Logical: moved, and cut by the clip that was set before the offset.
            p.fill(Rect::new(30.0, 10.0, 20.0, 4.0), [255, 0, 0]);
            // Device: where it says.
            p.fill_dev(2, 30, 6, 34, [0, 0, 255], 1.0);
            p.restore_offset(second);
            p.restore_offset(first);
            p.restore(old);
        });
        assert_eq!(
            rows_of(&bmp, [255, 0, 0]),
            vec![(12, 45, 49), (13, 45, 49), (14, 45, 49), (15, 45, 49)]
        );
        assert_eq!(rows_of(&bmp, [0, 0, 255]).first(), Some(&(30, 2, 5)));
    }

    #[test]
    fn a_fade_gives_what_was_drawn_since_the_snapshot_one_opacity() {
        let bmp = marked(|p| {
            let r = Rect::new(10.0, 10.0, 40.0, 20.0);
            let under = p.snapshot(r);
            assert_eq!(under.rect(), (10, 10, 50, 30));
            // Two boxes that overlap: faded one by one the overlap would be darker.
            p.fill(Rect::new(10.0, 10.0, 30.0, 20.0), [0, 0, 0]);
            p.fill(Rect::new(20.0, 10.0, 30.0, 20.0), [0, 0, 0]);
            p.fade(&under, 0.5);
            // Cut to the clip.
            let old = p.clip(Rect::new(0.0, 0.0, 20.0, 15.0));
            assert_eq!(p.snapshot(r).rect(), (10, 10, 20, 15));
            p.restore(old);
        });
        let grey = rows_of(&bmp, [128, 128, 128]);
        assert_eq!(grey.len(), 20);
        assert!(grey.iter().all(|&(_, x0, x1)| (x0, x1) == (10, 49)));
        assert!(rows_of(&bmp, [0, 0, 0]).is_empty());
    }

    #[test]
    fn paragraph_lines_joins_back_into_the_text_and_covers_the_height_paragraph_draws() {
        let mut bmp = Bitmap::new(8, 8);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        let text = "The quick brown fox jumps over the lazy dog, and again, and again.";
        let lines = p.paragraph_lines(Face::Ui, 13.0, 120.0, text, [0, 0, 0]);
        assert!(
            lines.len() >= 3,
            "120 px wraps this text into {}",
            lines.len()
        );
        let mut at = 0;
        for l in &lines {
            assert_eq!(l.range.start, at, "the lines are contiguous");
            assert_eq!(
                l.stops.len(),
                text[l.range.clone()].chars().count() + 1,
                "one stop per char boundary: {:?}",
                l.range
            );
            assert!(
                l.stops.windows(2).all(|w| w[0] <= w[1]),
                "stops run left to right: {:?}",
                l.stops
            );
            at = l.range.end;
        }
        assert_eq!(at, text.len(), "every byte is on a line");
        assert_eq!(lines[0].y, 0.0, "the first line starts at the top");
        let bottom = lines.last().unwrap().y + lines.last().unwrap().height;
        let height = p.paragraph(Face::Ui, 13.0, 0.0, 0.0, 120.0, text, [0, 0, 0]);
        let count = (height / lines[0].height).round() as usize;
        assert_eq!(count, lines.len(), "{height} px of {lines:?} lines");
        assert!(
            (height - bottom).abs() < lines[0].height,
            "paragraph draws {height} px where the lines end at {bottom}"
        );
        assert!(
            p.paragraph_lines(Face::Ui, 13.0, 120.0, "", [0, 0, 0])
                .is_empty()
        );
    }

    /// `paragraph` now calls `paragraph_wrapped` with `Wrap::Words`: its pixels, its height, its
    /// lines and its cache entry are those of the code it had before, copied here.
    #[test]
    fn paragraph_draws_as_before_and_wrapped_by_words_is_the_same_paragraph() {
        let text = "Opening C:\\Program Files\\Mozilla Firefox\\uninstall\\helper.exe, a long \
                    word and some short ones; café 日本語";
        for scale in [1.0, 1.5] {
            for w in [60.0, 140.0, 400.0] {
                let draw = |f: &dyn Fn(&mut Painter) -> f32| {
                    let mut bmp = Bitmap::new((420.0 * scale) as u32, (200.0 * scale) as u32);
                    let mut gfx = Gfx::new();
                    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                    let h = f(&mut p);
                    let cached = gfx.cached_layouts();
                    (bmp.pixels, h, cached)
                };
                // The body `paragraph` had, word for word.
                let old = draw(&|p: &mut Painter| {
                    let layout = p.gfx.layout(
                        Face::Ui,
                        13.0 * p.scale,
                        [0, 0, 0],
                        (w * p.scale).max(1.0),
                        text,
                    );
                    p.draw_layout(&layout, (4.0 * p.scale).round(), (6.0 * p.scale).round());
                    layout.height() / p.scale
                });
                let now = draw(&|p: &mut Painter| {
                    p.paragraph(Face::Ui, 13.0, 4.0, 6.0, w, text, [0, 0, 0])
                });
                let words = draw(&|p: &mut Painter| {
                    p.paragraph_wrapped(Face::Ui, 13.0, 4.0, 6.0, w, text, [0, 0, 0], Wrap::Words)
                });
                assert!(
                    old.0 == now.0,
                    "scale {scale}, {w} wide: paragraph drew other pixels"
                );
                assert_eq!((old.1, old.2), (now.1, now.2));
                assert!(
                    now.0 == words.0,
                    "scale {scale}, {w} wide: Words is not paragraph"
                );
                assert_eq!((now.1, now.2), (words.1, words.2));

                let mut bmp = Bitmap::new(8, 8);
                let mut gfx = Gfx::new();
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                assert_eq!(
                    p.paragraph_lines(Face::Ui, 13.0, w, text, [0, 0, 0]),
                    p.paragraph_lines_wrapped(Face::Ui, 13.0, w, text, [0, 0, 0], Wrap::Words)
                );
                assert_eq!(
                    p.paragraph_height(Face::Ui, 13.0, w, text),
                    p.paragraph_height_wrapped(Face::Ui, 13.0, w, text, Wrap::Words)
                );
            }
        }
    }

    #[test]
    fn wrapped_anywhere_a_word_wider_than_the_column_breaks_inside_it_and_stays_in_the_column() {
        let key = "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\\
                   {ec8030f7-c20a-464f-9b0e-13a3a9e97384}";
        for scale in [1.0, 1.5] {
            for face in [Face::Ui, Face::Mono] {
                let mut bmp = Bitmap::new(300, 400);
                let mut gfx = Gfx::new();
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                let w = 120.0;
                let words = p.paragraph_lines(face, 12.0, w, key, [0, 0, 0]);
                let anywhere =
                    p.paragraph_lines_wrapped(face, 12.0, w, key, [0, 0, 0], Wrap::Anywhere);
                let right = |l: &Line| l.stops.iter().copied().fold(0.0, f32::max);
                assert!(
                    words.iter().any(|l| right(l) > w),
                    "{face:?} at {scale}: by words the key runs past the column"
                );
                assert!(anywhere.len() > words.len());
                let mut at = 0;
                for l in &anywhere {
                    assert_eq!(l.range.start, at, "the lines are contiguous");
                    assert!(right(l) <= w + 0.01, "{face:?} at {scale}: {l:?} past {w}");
                    at = l.range.end;
                }
                assert_eq!(at, key.len(), "every byte is on a line, none added");
                // The height measured is the height drawn, and the two modes are two cache
                // entries of one text.
                let measured = p.paragraph_height_wrapped(face, 12.0, w, key, Wrap::Anywhere);
                let drawn =
                    p.paragraph_wrapped(face, 12.0, 0.0, 0.0, w, key, [0, 0, 0], Wrap::Anywhere);
                assert!(
                    (measured - drawn).abs() < 1e-3,
                    "{measured} against {drawn}"
                );
                assert!(drawn > p.paragraph_height(face, 12.0, w, key));
            }
        }
        // Text whose words all fit breaks where it breaks by words; empty text is nothing.
        let mut bmp = Bitmap::new(8, 8);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        let short = "a few short words that wrap in a column of this width";
        assert_eq!(
            p.paragraph_lines(Face::Ui, 13.0, 120.0, short, [0, 0, 0]),
            p.paragraph_lines_wrapped(Face::Ui, 13.0, 120.0, short, [0, 0, 0], Wrap::Anywhere)
        );
        assert!(
            p.paragraph_lines_wrapped(Face::Ui, 13.0, 120.0, "", [0, 0, 0], Wrap::Anywhere)
                .is_empty()
        );
        assert_eq!(
            p.paragraph_wrapped(
                Face::Ui,
                13.0,
                0.0,
                0.0,
                120.0,
                "",
                [0, 0, 0],
                Wrap::Anywhere
            ),
            0.0
        );
        // Nonsense widths are taken as `paragraph` takes them, without a panic.
        for w in [f32::NAN, -5.0, 0.0, f32::INFINITY] {
            assert!(p.paragraph_height_wrapped(Face::Ui, 13.0, w, short, Wrap::Anywhere) > 0.0);
        }
        let before = gfx.cached_layouts();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.paragraph(Face::Ui, 13.0, 0.0, 0.0, 77.0, short, [0, 0, 0]);
        p.paragraph_wrapped(
            Face::Ui,
            13.0,
            0.0,
            0.0,
            77.0,
            short,
            [0, 0, 0],
            Wrap::Anywhere,
        );
        assert_eq!(gfx.cached_layouts(), before + 2, "one entry for each mode");
    }

    /// A long text that changes at every key adds a whole layout each time. The cache is
    /// emptied by the text it holds, not only by its number of entries, so it stays small.
    #[test]
    fn the_layout_cache_is_bounded_by_the_text_it_holds() {
        let mut gfx = Gfx::new();
        let long = "lorem ipsum dolor sit amet ".repeat(MAX_CACHED_TEXT / 8 / 27);
        let mut most = 0;
        for i in 0..40 {
            let text = format!("{long}{i}");
            let first = gfx.layout(Face::Ui, 13.0, [0, 0, 0], 300.0, &text);
            // The entry just made is there for the next call, which is the same layout.
            let again = gfx.layout(Face::Ui, 13.0, [0, 0, 0], 300.0, &text);
            assert!(Rc::ptr_eq(&first, &again));
            most = most.max(gfx.cached_layouts());
            assert!(gfx.cache_text <= MAX_CACHED_TEXT + text.len());
        }
        assert!(most <= 20, "{most} layouts of an eighth of the budget each");
        // One that is asked for at every frame is made once, although it is over the budget by
        // itself and other texts come and go around it.
        let mut gfx = Gfx::new();
        let large = "lorem ipsum dolor sit amet ".repeat(MAX_CACHED_TEXT / 27 + 1);
        let first = gfx.layout(Face::Ui, 13.0, [0, 0, 0], 300.0, &large);
        for i in 0..20 {
            gfx.layout(Face::Ui, 13.0, [0, 0, 0], 0.0, &format!("label {i}"));
            let again = gfx.layout(Face::Ui, 13.0, [0, 0, 0], 300.0, &large);
            assert!(Rc::ptr_eq(&first, &again), "made again at {i}");
            assert!(
                gfx.cached_layouts() <= 3,
                "the labels before the last are gone"
            );
        }
        // Short labels are still bounded by their number alone, as before.
        let mut gfx = Gfx::new();
        for i in 0..200 {
            gfx.layout(Face::Ui, 13.0, [0, 0, 0], 0.0, &i.to_string());
        }
        assert_eq!(gfx.cached_layouts(), 200);
        gfx.release_caches();
        assert_eq!((gfx.cached_layouts(), gfx.cache_text), (0, 0));
    }

    #[test]
    fn the_monospace_face_measures_every_character_alike_and_the_interface_face_does_not() {
        let mut bmp = Bitmap::new(8, 8);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        let four = p.measure(Face::Mono, 13.0, "WWMW");
        for s in ["iiii", "....", "0000", "abcd"] {
            let w = p.measure(Face::Mono, 13.0, s);
            assert!(
                (w - four).abs() < 0.01,
                "{s} measures {w} where four wide ones measure {four}"
            );
        }
        assert_ne!(
            p.measure(Face::Ui, 13.0, "iiii"),
            p.measure(Face::Ui, 13.0, "WWWW"),
            "the interface face is not fixed width"
        );
        // The family reaches the drawing: one word is not the same pixels in the two faces.
        let mono = marked(|p| {
            p.text(Face::Mono, 13.0, 12.0, 24.0, "code", [0, 0, 0], 200.0);
        });
        let ui = marked(|p| {
            p.text(Face::Ui, 13.0, 12.0, 24.0, "code", [0, 0, 0], 200.0);
        });
        assert_ne!(
            mono.pixels, ui.pixels,
            "the monospace family drew nothing new"
        );
    }

    /// The measured height is the height the drawing then uses, at both scales and widths.
    #[test]
    fn a_paragraphs_measured_height_is_the_height_it_draws() {
        for scale in [1.0, 1.5] {
            let mut bmp = Bitmap::new(200, 300);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            for w in [40.0, 90.0, 200.0] {
                let text = "a few words that need more than one line in most columns";
                let measured = p.paragraph_height(Face::Ui, 12.5, w, text);
                let drawn = p.paragraph(Face::Ui, 12.5, 4.0, 4.0, w, text, [0, 0, 0]);
                assert!(
                    (measured - drawn).abs() < 1e-3,
                    "at scale {scale}, {w} wide: measured {measured}, drew {drawn}"
                );
            }
            assert_eq!(p.paragraph_height(Face::Ui, 12.5, 100.0, ""), 0.0);
            // A width that is not a number still lays the words out one per line.
            assert!(p.paragraph_height(Face::Ui, 12.5, f32::NAN, "two words") > 0.0);
        }
    }

    /// Widths that are not ordinary numbers are measured as `paragraph` draws them: an infinite
    /// column is one line, and NaN, a negative or an infinitely negative one is one word a line.
    #[test]
    fn a_paragraphs_measured_height_agrees_with_the_drawing_at_odd_widths() {
        for scale in [1.0, 1.5] {
            let mut bmp = Bitmap::new(200, 300);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            let text = "a few words that need more than one line in most columns";
            for w in [f32::INFINITY, f32::NAN, -40.0, f32::NEG_INFINITY, 0.0] {
                let measured = p.paragraph_height(Face::Ui, 12.5, w, text);
                let drawn = p.paragraph(Face::Ui, 12.5, 4.0, 4.0, w, text, [0, 0, 0]);
                assert!(
                    (measured - drawn).abs() < 1e-3,
                    "at scale {scale}, {w} wide: measured {measured}, drew {drawn}"
                );
            }
            let one_line = p.paragraph_height(Face::Ui, 12.5, f32::INFINITY, text);
            let one_word = p.paragraph_height(Face::Ui, 12.5, 10_000.0, "a");
            assert!(
                (one_line - one_word).abs() < 1e-3,
                "an infinite column wrapped: {one_line} against one line's {one_word}"
            );
            assert!(p.paragraph_height(Face::Ui, 12.5, f32::NAN, text) > 2.0 * one_line);
        }
    }

    #[test]
    fn released_caches_are_empty_and_the_next_frame_draws_the_same_pixels() {
        let draw = |gfx: &mut Gfx| {
            let mut bmp = Bitmap::new(240, 80);
            let mut p = Painter::new(&mut bmp, gfx, 1.5);
            let all = Rect::new(0.0, 0.0, 160.0, 54.0);
            p.fill(all, [250, 245, 230]);
            p.text(
                Face::Ui,
                13.0,
                8.0,
                20.0,
                "Sözlük, a label",
                [20, 20, 20],
                120.0,
            );
            p.icon(crate::glyph::DOC, 16.0, 140.0, 30.0, [200, 0, 0]);
            bmp
        };
        let mut gfx = Gfx::new();
        // Nothing to release yet.
        gfx.release_caches();
        let first = draw(&mut gfx);
        assert!(!gfx.cache.is_empty() && !gfx.icons.is_empty());
        assert!(gfx.engine.stats.entries > 0);
        gfx.release_caches();
        assert_eq!((gfx.cache.capacity(), gfx.icons.capacity()), (0, 0));
        assert_eq!(gfx.cache_old.capacity(), 0);
        assert_eq!((gfx.engine.stats.entries, gfx.engine.stats.bytes), (0, 0));
        assert!(draw(&mut gfx).pixels == first.pixels);
    }
}
