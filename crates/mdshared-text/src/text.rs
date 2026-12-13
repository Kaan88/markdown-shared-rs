//! CPU text: parley shapes and lays out, swash rasterizes, this module blends. Ported from the
//! Phase 0 text spike (`spikes/text`), which the user accepted after the subpixel fix. The glyph
//! cache is byte-capped, and text uses subpixel masks in the order [`Subpixel`] names (RGB by
//! default), or greyscale coverage with `Subpixel::None`. Only the height of an outline is
//! grid-fitted; its horizontal geometry and parley's layout are left alone.
//!
//! On Windows glyphs are rasterised by DirectWrite by default instead (roadmap TS6, see
//! [`set_directwrite_default`] and [`TextEngine::set_directwrite`]), at the same positions and
//! blended as DirectWrite blends; colour glyphs, and any glyph DirectWrite cannot draw, keep
//! the toolkit's rasteriser. Layout never depends on which one draws.

use crate::bitmap::Bitmap;
use parley::{FontData, Layout, PositionedLayoutItem};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use swash::scale::image::Content;
use swash::scale::{Render, ScaleContext, Source, StrikeWith};
use swash::zeno::{Format, Placement, Vector};
use swash::{CacheKey, FontRef};

#[cfg(windows)]
mod directwrite;
mod experiment;
mod icon_face;
mod native;
mod raster_budget;
mod vertical;
#[doc(hidden)]
pub use experiment::Experiment;
use experiment::sane_blend;
use native::Blend;
pub use native::{DIRECTWRITE_ENV, directwrite_default, set_directwrite_default};
use vertical::{Vertical, can_hint_at_size};

pub type Brush = [u8; 4];

/// The fourth byte of a [`Brush`] is not alpha: it says where the run sits on the line. Anything
/// but these two is the baseline.
pub const RAISED: u8 = 254;
pub const LOWERED: u8 = 253;
/// `<mark>`: on the baseline, with a highlight behind it. A distinct brush also makes the marked
/// text a glyph run of its own, which is what the highlight is measured from.
pub const MARKED: u8 = 252;

/// How far a run with this brush is moved off the baseline, in the run's own font size: up 40%
/// for superscript, down 20% for subscript.
pub fn baseline_shift(brush: Brush, size: f32) -> f32 {
    match brush[3] {
        RAISED => (-0.4 * size).round(),
        LOWERED => (0.2 * size).round(),
        _ => 0.0,
    }
}

/// How glyph edges are antialiased: per colour channel for an LCD's subpixel stripes, or one
/// coverage value for all three.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Subpixel {
    /// Red, green, blue stripes from left to right, the common LCD layout (and the default).
    #[default]
    Rgb,
    /// Blue, green, red stripes: the same masks mirrored.
    Bgr,
    /// Greyscale antialiasing, for screens without a known stripe order (OLED, rotated panels,
    /// remote sessions) or when the system turns ClearType off.
    None,
}

impl Subpixel {
    /// zeno shifts each channel's outline by these fractions of a pixel. Channel 0 is red: moving
    /// the outline right by 0.3 samples it 0.3 px to the left, where an RGB panel's red stripe is.
    /// `[0.3, 0.0, -0.3]` is deliberate, because zeno's own `Format::Subpixel` was measured to
    /// swap red and blue against Qt.
    fn format(self) -> Format {
        match self {
            Subpixel::Rgb => Format::CustomSubpixel([0.3, 0.0, -0.3]),
            Subpixel::Bgr => Format::CustomSubpixel([-0.3, 0.0, 0.3]),
            Subpixel::None => Format::Alpha,
        }
    }
}

/// Per-channel preblend tables, so glyph coverage becomes colour without a separate gamma pass.
struct Lut(Box<[[u8; 256]; 8]>);

impl Lut {
    /// The gamma and contrast the text spike settled on.
    fn new(gamma: f32, contrast: f32) -> Self {
        Lut::build(gamma, contrast, true)
    }

    /// [`Lut::new`], with the contrast boost scaled by how dark the text is (`follow_ground`,
    /// today's table, where light text gets none) or the same for every colour (the separate
    /// light-text table of [`Experiment::light_blend`]).
    fn build(gamma: f32, contrast: f32, follow_ground: bool) -> Self {
        let mut table = Box::new([[0u8; 256]; 8]);
        for (bucket, tab) in table.iter_mut().enumerate() {
            let src = bucket as f32 / 7.0;
            let dst = 1.0 - src;
            let (ls, ld) = (src.powf(gamma), dst.powf(gamma));
            let adj = if follow_ground {
                contrast * ld
            } else {
                contrast
            };
            for (i, v) in tab.iter_mut().enumerate() {
                let raw = i as f32 / 255.0;
                let a = raw + (1.0 - raw) * adj * raw;
                let r = if (dst - src).abs() < 1.0 / 256.0 {
                    a
                } else {
                    let out = (ls * a + ld * (1.0 - a)).powf(1.0 / gamma);
                    (out - dst) / (src - dst)
                };
                *v = (r.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
        }
        Lut(table)
    }

    #[inline]
    fn channel(&self, c: u8) -> &[u8; 256] {
        &self.0[(c >> 5) as usize]
    }

    /// The three channels' tables for ink `brush`.
    #[inline]
    fn tables(&self, brush: Brush) -> [&[u8; 256]; 3] {
        [
            self.channel(brush[0]),
            self.channel(brush[1]),
            self.channel(brush[2]),
        ]
    }
}

/// What a table of the system's blend is made for: the ink, the blend's index in
/// `TextEngine::blends`, and whether the masks are greyscale.
type NativeKey = ([u8; 3], u8, bool);

/// How many inks' system-blend tables an engine keeps before it starts over.
const MAX_NATIVE_TABLES: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    font: u64,
    index: u32,
    glyph: u16,
    /// Exact device-size bits: a whole-pixel size and a nearby fraction can hint differently.
    size: u32,
    sub: u8,
    coords: u64,
    /// The synthetic slant parley asks for, in whole degrees (0 for upright text and for faces
    /// that have a real italic): the outline is sheared right by this angle, advances untouched.
    skew: i8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum GlyphPixels {
    Mask,
    StraightRgba,
    PremultipliedRgba,
}

struct Entry {
    left: i32,
    top: i32,
    w: u32,
    h: u32,
    stride: usize,
    pixels: GlyphPixels,
    data: Box<[u8]>,
    /// 0 for a glyph of the toolkit's rasteriser; otherwise DirectWrite drew it and this is one
    /// more than the index of its blend in `TextEngine::blends`.
    native: u8,
    /// The engine's tick when this glyph was last drawn, for least-recently-used eviction.
    last_used: u64,
}

impl Entry {
    fn new(
        place: Placement,
        pixels: GlyphPixels,
        data: Box<[u8]>,
        native: u8,
        last_used: u64,
    ) -> Option<Self> {
        let (w, h) = (place.width, place.height);
        i32::try_from(w).ok()?;
        i32::try_from(h).ok()?;
        let bpp = 3 + usize::from(pixels != GlyphPixels::Mask);
        let stride = (w as usize).checked_mul(bpp)?;
        if stride.checked_mul(h as usize)? != data.len() {
            return None;
        }
        Some(Self {
            left: place.left,
            top: place.top,
            w,
            h,
            stride,
            pixels,
            data,
            native,
            last_used,
        })
    }

    #[inline]
    fn origin(&self, gx: i32, gy: i32) -> (i64, i64) {
        (
            i64::from(gx) + i64::from(self.left),
            i64::from(gy) - i64::from(self.top),
        )
    }
}

/// Map slot and box overhead per cached glyph, so the cap bounds real memory.
const ENTRY_OVERHEAD: usize = 96;

/// Multiply-rotate hashing (the FxHash scheme) for the glyph key, which is a handful of integers
/// built by this module: SipHash's flood resistance buys nothing here and cost a visible share of
/// every cached glyph draw.
#[derive(Default)]
struct KeyHasher(u64);

impl Hasher for KeyHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(b as u64);
        }
    }
    #[inline]
    fn write_u8(&mut self, n: u8) {
        self.write_u64(n as u64);
    }
    #[inline]
    fn write_u16(&mut self, n: u16) {
        self.write_u64(n as u64);
    }
    #[inline]
    fn write_u32(&mut self, n: u32) {
        self.write_u64(n as u64);
    }
    #[inline]
    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
    #[inline]
    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
}

type GlyphMap = HashMap<Key, Entry, BuildHasherDefault<KeyHasher>>;

/// Statistics for the text glyph raster cache. System icon masks have their own allowance
/// of 512 entries and 512 KiB of coverage. That cache is cleared whole when a new entry would
/// exceed either allowance, and its entries, bytes, and lookups are outside these statistics.
#[derive(Default, Clone, Copy, Debug)]
pub struct CacheStats {
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
    pub bytes: usize,
    pub peak_bytes: usize,
    pub entries: usize,
}

impl CacheStats {
    pub fn hit_rate(&self) -> f32 {
        let total = self.hits + self.misses;
        if total == 0 {
            0.0
        } else {
            self.hits as f32 / total as f32
        }
    }
}

pub struct TextEngine {
    scaler: ScaleContext,
    vertical: Vertical,
    system_icons: icon_face::SystemIcons,
    fonts: HashMap<(u64, u32), (FontData, u32, CacheKey)>,
    map: GlyphMap,
    tick: u64,
    cap: usize,
    pub stats: CacheStats,
    lut: Lut,
    subpixel: Subpixel,
    experiment: Experiment,
    /// The blend table of small light text under [`Experiment::light_blend`].
    light_lut: Option<Lut>,
    /// Whether glyphs are rasterised by DirectWrite (always `false` off Windows).
    directwrite: bool,
    /// The distinct blends of DirectWrite's glyphs, which `Entry::native` points into.
    blends: Vec<Blend>,
    /// The per-channel tables of the system's blend, by ink, blend and greyscale.
    native_luts: Vec<(NativeKey, Box<[[u8; 256]; 3]>)>,
}

impl TextEngine {
    /// `cap` bounds the raster cache in bytes. The plan's hard cap is 4 MB. Text starts with
    /// [`Subpixel::Rgb`] masks, rasterised by DirectWrite if [`directwrite_default`] says so
    /// (on Windows, unless the application or the environment turned it off).
    /// System icon masks have their own allowance of 512 entries and 512 KiB of coverage.
    /// Their cache is cleared whole when a new entry would exceed either allowance, and
    /// its entries, bytes, and lookups are outside [`CacheStats`].
    pub fn new(cap: usize) -> Self {
        TextEngine {
            scaler: ScaleContext::new(),
            vertical: Vertical::default(),
            system_icons: icon_face::SystemIcons::default(),
            fonts: HashMap::new(),
            map: GlyphMap::default(),
            tick: 0,
            cap,
            stats: CacheStats::default(),
            lut: Lut::new(1.4, 0.5),
            subpixel: Subpixel::default(),
            experiment: Experiment::default(),
            light_lut: None,
            directwrite: directwrite_default(),
            blends: Vec::new(),
            native_luts: Vec::new(),
        }
    }

    /// Whether this engine rasterises glyphs with DirectWrite. Always `false` off Windows.
    pub fn directwrite(&self) -> bool {
        self.directwrite
    }

    /// Switches between DirectWrite's glyphs (`true`, Windows only; ignored elsewhere) and the
    /// toolkit's own rasteriser (`false`) for glyphs drawn from now on. Layout, positions and
    /// measurements do not change, only the pixels of each glyph. A change empties the glyph
    /// cache, as [`set_subpixel`](Self::set_subpixel) does; pixels already drawn are the
    /// caller's to repaint. The [`Experiment`] switches act on the toolkit's rasteriser only.
    pub fn set_directwrite(&mut self, on: bool) {
        let on = on && cfg!(windows);
        if on == self.directwrite {
            return;
        }
        self.directwrite = on;
        self.clear_glyphs();
    }

    /// An engine on the toolkit's own rasteriser whatever the default, for the tests of that
    /// rasteriser.
    #[cfg(test)]
    pub(crate) fn toolkit(cap: usize) -> Self {
        let mut engine = TextEngine::new(cap);
        engine.set_directwrite(false);
        engine
    }

    /// Empties the glyph cache.
    fn clear_glyphs(&mut self) {
        self.map.clear();
        self.stats.bytes = 0;
        self.stats.entries = 0;
    }

    /// The comparison sheet's switches in force (see [`Experiment`]); the default is today's.
    #[doc(hidden)]
    pub fn experiment(&self) -> Experiment {
        self.experiment
    }

    /// Switches the comparison sheet's rendering candidates for glyphs drawn from now on. Not
    /// part of the supported API (see [`Experiment`]). A change empties the glyph cache, as
    /// [`set_subpixel`](Self::set_subpixel) does; nonsense values fall back to today's.
    #[doc(hidden)]
    pub fn set_experiment(&mut self, experiment: Experiment) {
        if let Some(subpixel) = experiment.subpixel {
            self.set_subpixel(subpixel);
        }
        if experiment == self.experiment {
            return;
        }
        let (gamma, contrast) = experiment.blend.map_or((1.4, 0.5), sane_blend);
        self.lut = Lut::new(gamma, contrast);
        self.light_lut = experiment.light_blend.map(|b| {
            let (gamma, contrast) = sane_blend(b);
            Lut::build(gamma, contrast, false)
        });
        self.experiment = experiment;
        self.clear_glyphs();
    }

    pub fn subpixel(&self) -> Subpixel {
        self.subpixel
    }

    /// Switches the antialiasing mode for glyphs drawn from now on. A change empties the glyph
    /// cache, since every cached mask was rasterized for the old mode; pixels already drawn are
    /// the caller's to repaint.
    pub fn set_subpixel(&mut self, subpixel: Subpixel) {
        if subpixel == self.subpixel {
            return;
        }
        self.subpixel = subpixel;
        self.clear_glyphs();
    }

    /// Empties the glyph and system icon mask caches and gives their memory back, for a window
    /// that will not be drawn for a while. The next draw rasterizes what it needs again and draws
    /// the same pixels.
    /// [`CacheStats::bytes`] and [`CacheStats::entries`] go to zero; the counts of hits, misses
    /// and evictions and the peak stay.
    pub fn clear_cache(&mut self) {
        self.map = GlyphMap::default();
        self.system_icons.clear_masks();
        self.stats.bytes = 0;
        self.stats.entries = 0;
    }

    fn raster(
        &mut self,
        key: Key,
        font: &FontData,
        coords: impl Iterator<Item = i16> + Clone,
        size: f32,
    ) -> Option<Entry> {
        if !size.is_finite() || size <= 0.0 {
            return None;
        }
        let cache_key = (font.data.id(), font.index);
        let (data, offset, font_key) = match self.fonts.entry(cache_key) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let r = FontRef::from_index(font.data.as_ref(), font.index as usize)?;
                entry.insert((font.clone(), r.offset, r.key))
            }
        };
        let font_ref = FontRef {
            data: data.data.as_ref(),
            offset: *offset,
            key: *font_key,
        };
        let mut unhinted = self
            .scaler
            .builder(font_ref)
            .size(size)
            .hint(false)
            .normalized_coords(coords.clone())
            .build();
        let format = self.subpixel.format();
        let offset = Vector::new((key.sub & 3) as f32 / 4.0, 0.0);
        let darken = if key.sub & 4 != 0 {
            self.experiment.darken_px()
        } else {
            0.0
        };
        // Keep colour sources as they were. Only the monochrome fallback uses fitted outlines.
        let cap = self.cap.saturating_sub(ENTRY_OVERHEAD);
        let color = if unhinted.has_color_outlines()
            && unhinted
                .scale_color_outline(key.glyph)
                .is_some_and(|outline| raster_budget::outline(&outline, cap))
        {
            Render::new(&[Source::ColorOutline(0)])
                .format(format)
                .offset(offset)
                .render(&mut unhinted, key.glyph)
        } else {
            None
        };
        let color = color.or_else(|| {
            if !unhinted.has_color_bitmaps()
                || !raster_budget::bitmap(font_ref, font.index, key.glyph, size, cap)
            {
                return None;
            }
            unhinted.scale_color_bitmap(key.glyph, StrikeWith::BestFit)
        });
        if color.is_none()
            && self.directwrite
            && let Some(entry) = raster_native(
                &mut self.blends,
                self.subpixel,
                self.tick,
                key,
                font,
                coords.clone(),
                size,
            )
        {
            return Some(entry);
        }
        let image = if color.is_some() {
            color
        } else if unhinted.scale_outline_into(key.glyph, &mut self.vertical.linear) {
            let shear = if key.skew == 0 {
                0.0
            } else {
                f32::from(key.skew).to_radians().tan()
            };
            let fitted = if can_hint_at_size(font_ref, size)
                && self
                    .vertical
                    .draw_hinted(font_ref, font.index, key.glyph, size, coords)
            {
                self.vertical.fit(size, format, offset, shear)
            } else {
                None
            };
            if fitted.is_none() {
                // Upright (shear 0) leaves the outline alone.
                self.vertical.shear(shear);
            }
            if darken > 0.0 {
                // After a successful fit `linear` holds the fitted outline: widen that one.
                self.vertical.darken(darken);
                self.vertical.render(format, offset)
            } else {
                fitted.or_else(|| self.vertical.render(format, offset))
            }
        } else {
            None
        };
        let tick = self.tick;
        let Some(image) = image else {
            return Entry::new(
                Placement::default(),
                GlyphPixels::Mask,
                Box::new([]),
                0,
                tick,
            );
        };
        let (w, h) = (image.placement.width, image.placement.height);
        let count = (w as usize).checked_mul(h as usize)?;
        let channels = if image.content == Content::Mask { 1 } else { 4 };
        if count.checked_mul(channels)? != image.data.len() {
            return None;
        }
        let (pixels, data) = match image.content {
            Content::Color => {
                // Swash layers colour outlines onto transparent pixels, but bitmap strikes
                // carry straight RGBA. Keep the distinction until the glyph is composited.
                let pixels = if matches!(image.source, Source::ColorOutline(_)) {
                    GlyphPixels::PremultipliedRgba
                } else {
                    GlyphPixels::StraightRgba
                };
                (pixels, image.data.into_boxed_slice())
            }
            Content::SubpixelMask => {
                let mut data = Vec::new();
                data.try_reserve_exact(count.checked_mul(3)?).ok()?;
                let level = self.experiment.level();
                for pixel in image.data.as_chunks::<4>().0 {
                    if level < 1.0 {
                        let mean = (u32::from(pixel[0]) + u32::from(pixel[1]) + u32::from(pixel[2]))
                            as f32
                            / 3.0;
                        let mix = |c: u8| (c as f32 * level + mean * (1.0 - level)).round() as u8;
                        data.extend_from_slice(&[mix(pixel[0]), mix(pixel[1]), mix(pixel[2])]);
                    } else {
                        data.extend_from_slice(&pixel[..3]);
                    }
                }
                (GlyphPixels::Mask, data.into_boxed_slice())
            }
            Content::Mask => {
                let mut data = Vec::new();
                data.try_reserve_exact(count.checked_mul(3)?).ok()?;
                for &a in &image.data {
                    data.extend_from_slice(&[a, a, a]);
                }
                (GlyphPixels::Mask, data.into_boxed_slice())
            }
        };
        Entry::new(image.placement, pixels, data, 0, tick)
    }

    /// Called when the cache is over `cap`: drops the least recently drawn glyphs until it is at
    /// three quarters of the cap. Eviction is rare (a warm document fits in a fraction of the cap),
    /// so this sorts the entries by last use instead of keeping an LRU order on every draw, and the
    /// quarter of headroom keeps a cache at its cap from paying the sort on every miss.
    fn evict(&mut self) {
        if self.stats.bytes <= self.cap {
            return;
        }
        let target = self.cap - self.cap / 4;
        let mut order: Vec<(u64, Key)> = self.map.iter().map(|(k, e)| (e.last_used, *k)).collect();
        order.sort_unstable_by_key(|&(tick, _)| tick);
        for (_, key) in order {
            if self.stats.bytes <= target {
                break;
            }
            if let Some(entry) = self.map.remove(&key) {
                self.stats.bytes -= entry.data.len() + ENTRY_OVERHEAD;
                self.stats.evictions += 1;
                self.stats.entries -= 1;
            }
        }
    }

    /// Draws a laid-out block at `(ox, oy)`, in device px. Only glyphs are drawn; the caller draws
    /// chips, underlines and rules.
    pub fn draw_layout(&mut self, fb: &mut Bitmap, layout: &Layout<Brush>, ox: f32, oy: f32) {
        let clip = (0, 0, fb.width as i32, fb.height as i32);
        self.draw_layout_clipped(fb, layout, ox, oy, clip);
    }

    /// [`draw_layout`](Self::draw_layout) that touches only the pixels inside `clip`, given in
    /// device px as `(x0, y0, x1, y1)` (end-exclusive, intersected with the bitmap). The pixels it
    /// writes are exactly the ones an unclipped draw writes inside `clip`.
    pub fn draw_layout_clipped(
        &mut self,
        fb: &mut Bitmap,
        layout: &Layout<Brush>,
        ox: f32,
        oy: f32,
        clip: (i32, i32, i32, i32),
    ) {
        self.draw_runs(fb, layout, (ox, oy), clip, None, Ground::Opaque);
    }

    /// [`draw_layout_clipped`](Self::draw_layout_clipped) with every glyph in the colour `rgb`
    /// instead of its run's own brush (the brush's fourth byte, the baseline shift, is kept).
    /// The pixels are exactly those of a layout built with `rgb` as its brush, so one shaped
    /// layout can be drawn in any colour: a terminal's grid shapes each character once and
    /// draws it in whatever colour each cell asks for. The glyph cache does not depend on the
    /// colour, so a colour never drawn before costs no rasterizing.
    pub fn draw_layout_clipped_tinted(
        &mut self,
        fb: &mut Bitmap,
        layout: &Layout<Brush>,
        ox: f32,
        oy: f32,
        clip: (i32, i32, i32, i32),
        rgb: [u8; 3],
    ) {
        self.draw_runs(fb, layout, (ox, oy), clip, Some(rgb), Ground::Opaque);
    }

    /// Draws tinted glyphs as [`Self::draw_layout_clipped_tinted`] does on opaque pixels.
    /// On a premultiplied translucent destination, blends ink with a single coverage for
    /// all three channels so the edge composites correctly over an unknown backdrop. Colour
    /// glyphs use their own colours and alpha. Pixels with zero coverage are left alone.
    ///
    /// This is plain premultiplied blending: alpha can become 254. If using `mdshared-ui`'s
    /// frosted chrome key, keep marked chrome out of the destination and finish the drawn
    /// region with `mdshared_ui::frost::finish_premultiplied` before presenting it.
    #[allow(clippy::too_many_arguments)] // same coordinates and tint as the existing draw
    pub fn draw_layout_clipped_tinted_premultiplied(
        &mut self,
        fb: &mut Bitmap,
        layout: &Layout<Brush>,
        ox: f32,
        oy: f32,
        clip: (i32, i32, i32, i32),
        rgb: [u8; 3],
    ) {
        self.draw_runs(fb, layout, (ox, oy), clip, Some(rgb), Ground::Premultiplied);
    }

    /// Draws a layout in its own brushes onto a destination that may hold frosted chrome
    /// (pixels of alpha `mark`) and pixels that are premultiplied with an alpha below 255
    /// (what `mdshared_ui`'s over-chrome fills leave). Decided pixel by pixel: an opaque
    /// pixel (alpha 255) gets exactly the ink [`Self::draw_layout_clipped`] gives; a chrome
    /// pixel (alpha `mark`) too, so it stays chrome for the key pass; any other translucent
    /// pixel is blended premultiplied, with a single coverage for all three channels, so
    /// the ink is as strong over it as over an opaque pixel and the alpha rises with the
    /// coverage. A result whose alpha would be `mark` is made 255, so the key pass cannot
    /// take it for chrome. Needs no `finish_premultiplied` afterwards.
    pub fn draw_layout_clipped_over_chrome(
        &mut self,
        fb: &mut Bitmap,
        layout: &Layout<Brush>,
        ox: f32,
        oy: f32,
        clip: (i32, i32, i32, i32),
        mark: u8,
    ) {
        self.draw_runs(fb, layout, (ox, oy), clip, None, Ground::OverChrome(mark));
    }

    /// [`draw_layout_clipped_over_chrome`](Self::draw_layout_clipped_over_chrome) with every
    /// glyph in the colour `rgb`, as
    /// [`draw_layout_clipped_tinted`](Self::draw_layout_clipped_tinted) tints: on an opaque
    /// pixel and on a pixel of alpha `mark` the ink is the tinted draw's exactly; on any other
    /// pixel it is laid premultiplied with one coverage and the alpha rises with it.
    #[allow(clippy::too_many_arguments)] // the tinted draw's arguments and the mark
    pub fn draw_layout_clipped_tinted_over_chrome(
        &mut self,
        fb: &mut Bitmap,
        layout: &Layout<Brush>,
        ox: f32,
        oy: f32,
        clip: (i32, i32, i32, i32),
        rgb: [u8; 3],
        mark: u8,
    ) {
        self.draw_runs(
            fb,
            layout,
            (ox, oy),
            clip,
            Some(rgb),
            Ground::OverChrome(mark),
        );
    }

    /// The drawing of both: each run's brush, or `tint` in its place.
    fn draw_runs(
        &mut self,
        fb: &mut Bitmap,
        layout: &Layout<Brush>,
        (ox, oy): (f32, f32),
        clip: (i32, i32, i32, i32),
        tint: Option<[u8; 3]>,
        ground: Ground,
    ) {
        let clip = (
            clip.0.max(0),
            clip.1.max(0),
            clip.2.min(fb.width as i32),
            clip.3.min(fb.height as i32),
        );
        if clip.0 >= clip.2 || clip.1 >= clip.3 {
            return;
        }
        let grey = self.subpixel == Subpixel::None;
        for line in layout.lines() {
            let metrics = line.metrics();
            if oy + metrics.baseline + metrics.line_height < clip.1 as f32
                || oy + metrics.baseline - metrics.line_height > clip.3 as f32
            {
                continue;
            }
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                    continue;
                };
                let run = glyph_run.run();
                // Borrowed, not cloned: the font is only needed (and cloned once into `fonts`)
                // when a glyph misses the cache.
                let font = run.font();
                let size = run.font_size();
                let coords = run.normalized_coords();
                let coord_hash = coords.iter().fold(0u64, |h, c| {
                    (h ^ (c.to_bits() as u16 as u64)).wrapping_mul(0x0000_0100_0000_01b3)
                });
                // Parley's own suggestion for a requested italic the face lacks. Clamped so a
                // wild value cannot make an outline that the rasterisers refuse.
                let skew = glyph_run
                    .run()
                    .synthesis()
                    .skew()
                    .map_or(0, |d| d.round().clamp(-45.0, 45.0) as i8);
                let own = glyph_run.style().brush;
                let brush = tint.map_or(own, |c| [c[0], c[1], c[2], own[3]]);
                let shift = baseline_shift(brush, size);
                let whole = size < self.experiment.whole_pixel_below;
                let light = self.experiment.is_light_small(size, brush);
                let dark_bit = if light && self.experiment.darken_px() > 0.0 {
                    4
                } else {
                    0
                };
                for glyph in glyph_run.positioned_glyphs() {
                    let (x, y) = (ox + glyph.x, (oy + glyph.y).round() + shift);
                    let x = if whole { x.round() } else { x };
                    let floor_x = x.floor();
                    let sub = (((x - floor_x) * 4.0) as u8).min(3) | dark_bit;
                    let key = Key {
                        font: font.data.id(),
                        index: font.index,
                        glyph: glyph.id as u16,
                        size: size.to_bits(),
                        sub,
                        coords: coord_hash,
                        skew,
                    };
                    self.tick += 1;
                    let tick = self.tick;
                    if let Some(entry) = self.map.get_mut(&key) {
                        entry.last_used = tick;
                        self.stats.hits += 1;
                        let lut = match (&self.light_lut, light) {
                            (Some(light_lut), true) => light_lut,
                            _ => &self.lut,
                        };
                        let tables = tables_for(
                            entry,
                            brush,
                            lut,
                            &self.blends,
                            &mut self.native_luts,
                            grey,
                        );
                        blit(
                            fb,
                            clip,
                            entry,
                            (floor_x as i32, y as i32),
                            brush,
                            tables,
                            ground,
                        );
                        continue;
                    }
                    self.stats.misses += 1;
                    let Some(entry) =
                        self.raster(key, font, coords.iter().map(|c| c.to_bits()), size)
                    else {
                        continue;
                    };
                    self.stats.bytes += entry.data.len() + ENTRY_OVERHEAD;
                    self.stats.entries += 1;
                    self.stats.peak_bytes = self.stats.peak_bytes.max(self.stats.bytes);
                    self.map.insert(key, entry);
                    self.evict();
                    let Some(entry) = self.map.get(&key) else {
                        continue;
                    };
                    let lut = match (&self.light_lut, light) {
                        (Some(light_lut), true) => light_lut,
                        _ => &self.lut,
                    };
                    let tables =
                        tables_for(entry, brush, lut, &self.blends, &mut self.native_luts, grey);
                    blit(
                        fb,
                        clip,
                        entry,
                        (floor_x as i32, y as i32),
                        brush,
                        tables,
                        ground,
                    );
                }
            }
        }
    }
}

/// The glyph of `key` from DirectWrite, or `None` to draw it with the toolkit's rasteriser. Its
/// blend goes into `blends` (once), and the entry points at it.
#[cfg(windows)]
fn raster_native(
    blends: &mut Vec<Blend>,
    subpixel: Subpixel,
    tick: u64,
    key: Key,
    font: &FontData,
    coords: impl Iterator<Item = i16>,
    size: f32,
) -> Option<Entry> {
    let coords: Vec<i16> = coords.collect();
    let x = f32::from(key.sub & 3) / 4.0;
    let glyph = directwrite::rasterize_slanted(
        font, &coords, key.coords, key.glyph, size, x, subpixel, key.skew,
    )?;
    let native = match blends.iter().position(|b| *b == glyph.blend) {
        Some(i) => i,
        None if blends.len() < usize::from(u8::MAX) => {
            blends.push(glyph.blend);
            blends.len() - 1
        }
        None => return None,
    };
    Entry::new(
        Placement {
            left: glyph.left,
            top: glyph.top,
            width: glyph.w,
            height: glyph.h,
        },
        GlyphPixels::Mask,
        glyph.data.into_boxed_slice(),
        native as u8 + 1,
        tick,
    )
}

/// Off Windows there is no system rasteriser.
#[cfg(not(windows))]
fn raster_native(
    _blends: &mut Vec<Blend>,
    _subpixel: Subpixel,
    _tick: u64,
    _key: Key,
    _font: &FontData,
    _coords: impl Iterator<Item = i16>,
    _size: f32,
) -> Option<Entry> {
    None
}

/// The tables `entry` is blended through for ink `brush`: the engine's own (`lut`) for the
/// toolkit's glyphs, the system's blend for DirectWrite's, made the first time an ink is drawn
/// and kept in `native_luts`.
#[inline]
fn tables_for<'a>(
    entry: &Entry,
    brush: Brush,
    lut: &'a Lut,
    blends: &[Blend],
    native_luts: &'a mut Vec<(NativeKey, Box<[[u8; 256]; 3]>)>,
    grey: bool,
) -> [&'a [u8; 256]; 3] {
    if entry.native == 0 {
        return lut.tables(brush);
    }
    let key = ([brush[0], brush[1], brush[2]], entry.native, grey);
    let i = match native_luts.iter().position(|(k, _)| *k == key) {
        Some(i) => i,
        None => {
            if native_luts.len() >= MAX_NATIVE_TABLES {
                native_luts.clear();
            }
            let blend = blends
                .get(usize::from(entry.native) - 1)
                .copied()
                .unwrap_or(Blend::DEFAULT);
            native_luts.push((key, blend.tables(key.0, grey)));
            native_luts.len() - 1
        }
    };
    let t = &native_luts[i].1;
    [&t[0], &t[1], &t[2]]
}

/// What a glyph is blended onto.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ground {
    /// Opaque pixels: the ink replaces colour bytes only.
    Opaque,
    /// Every pixel with alpha below 255 is premultiplied.
    Premultiplied,
    /// Alpha 255 and the given chrome mark are as `Opaque`; any other alpha below 255 is
    /// premultiplied, and a result that lands on the mark becomes 255.
    OverChrome(u8),
}

impl Ground {
    /// Whether a pixel of alpha `a` takes the premultiplied blend.
    #[inline]
    fn premultiplied_at(self, a: u8) -> bool {
        match self {
            Ground::Opaque => false,
            Ground::Premultiplied => a < 255,
            Ground::OverChrome(mark) => a < 255 && a != mark,
        }
    }

    /// Moves a freshly blended pixel's alpha off the chrome mark.
    #[inline]
    fn unmark(self, d: &mut [u8; 4]) {
        if let Ground::OverChrome(mark) = self
            && d[3] == mark
        {
            d[3] = 255;
        }
    }
}

#[inline]
fn blit(
    fb: &mut Bitmap,
    clip: (i32, i32, i32, i32),
    entry: &Entry,
    (gx, gy): (i32, i32),
    brush: Brush,
    [lr, lg, lb]: [&[u8; 256]; 3],
    ground: Ground,
) {
    let (x0, y0) = entry.origin(gx, gy);
    let cs = x0.max(i64::from(clip.0));
    let ce = (x0 + i64::from(entry.w)).min(i64::from(clip.2));
    let rs = y0.max(i64::from(clip.1));
    let re = (y0 + i64::from(entry.h)).min(i64::from(clip.3));
    if ce <= cs || re <= rs {
        return;
    }
    let bpp = 3 + usize::from(entry.pixels != GlyphPixels::Mask);
    let dst_stride = fb.width as usize * 4;
    let mut so = (rs - y0) as usize * entry.stride + (cs - x0) as usize * bpp;
    let mut d0 = rs as usize * dst_stride + cs as usize * 4;
    let n = (ce - cs) as usize;
    for _ in rs..re {
        let src = &entry.data[so..so + n * bpp];
        let dst = &mut fb.pixels[d0..d0 + n * 4];
        so += entry.stride;
        d0 += dst_stride;
        if entry.pixels != GlyphPixels::Mask {
            for (s, d) in src
                .as_chunks::<4>()
                .0
                .iter()
                .zip(dst.as_chunks_mut::<4>().0.iter_mut())
            {
                let a = s[3] as u32;
                if a == 0 {
                    continue;
                }
                if ground.premultiplied_at(d[3]) {
                    if entry.pixels == GlyphPixels::PremultipliedRgba {
                        for (dst, src) in d.iter_mut().zip([s[2], s[1], s[0], s[3]]) {
                            let keep = (u32::from(*dst) * (255 - a) + 127) / 255;
                            *dst = src.saturating_add(keep as u8);
                        }
                    } else {
                        crate::bitmap::blend_premultiplied(d, [s[0], s[1], s[2]], s[3]);
                    }
                    ground.unmark(d);
                    continue;
                }
                let ia = 255 - a;
                // Keep the opaque drawing's historical interpretation of both colour sources.
                d[0] = ((s[2] as u32 * a + d[0] as u32 * ia + 127) / 255) as u8;
                d[1] = ((s[1] as u32 * a + d[1] as u32 * ia + 127) / 255) as u8;
                d[2] = ((s[0] as u32 * a + d[2] as u32 * ia + 127) / 255) as u8;
            }
        } else {
            for (s, d) in src
                .as_chunks::<3>()
                .0
                .iter()
                .zip(dst.as_chunks_mut::<4>().0.iter_mut())
            {
                if s[0] | s[1] | s[2] == 0 {
                    continue;
                }
                let (ar, ag, ab) = (
                    lr[s[0] as usize] as u32,
                    lg[s[1] as usize] as u32,
                    lb[s[2] as usize] as u32,
                );
                if ground.premultiplied_at(d[3]) {
                    // Collapse the effective subpixel mask; LCD fringes assume a known ground.
                    let a = ((ar + ag + ab + 1) / 3) as u8;
                    crate::bitmap::blend_premultiplied(d, [brush[0], brush[1], brush[2]], a);
                    ground.unmark(d);
                    continue;
                }
                d[0] = ((brush[2] as u32 * ab + d[0] as u32 * (255 - ab) + 127) / 255) as u8;
                d[1] = ((brush[1] as u32 * ag + d[1] as u32 * (255 - ag) + 127) / 255) as u8;
                d[2] = ((brush[0] as u32 * ar + d[2] as u32 * (255 - ar) + 127) / 255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_font_face_is_skipped_before_rasterizing() {
        let font = FontData::new(vec![0u8; 12].into(), 0);
        let size = 16.0_f32;
        let key = Key {
            font: font.data.id(),
            index: font.index,
            glyph: 1,
            size: size.to_bits(),
            sub: 0,
            coords: 0,
            skew: 0,
        };
        let mut engine = TextEngine::new(1 << 20);
        assert!(
            engine
                .raster(key, &font, std::iter::empty(), size)
                .is_none()
        );
    }

    #[test]
    fn a_glyph_position_past_the_largest_coordinate_is_clipped_away() {
        let glyph = Entry::new(
            Placement {
                width: 1,
                height: 1,
                left: 1,
                top: 1,
            },
            GlyphPixels::Mask,
            Box::new([255; 3]),
            0,
            0,
        )
        .unwrap();
        assert_eq!(
            glyph.origin(i32::MAX, i32::MIN),
            (i64::from(i32::MAX) + 1, i64::from(i32::MIN) - 1)
        );
    }

    #[test]
    fn a_large_em_can_still_have_a_small_drawable_glyph() {
        let font = FontData::new(
            include_bytes!("../testdata/fonts/fixed-regular.ttf")
                .to_vec()
                .into(),
            0,
        );
        let glyph = FontRef::from_index(font.data.as_ref(), 0)
            .unwrap()
            .charmap()
            .map('·');
        let size = 4200.0_f32;
        let key = Key {
            font: font.data.id(),
            index: 0,
            glyph,
            size: size.to_bits(),
            sub: 0,
            coords: 0,
            skew: 0,
        };
        let mut engine = TextEngine::new(4 << 20);
        let entry = engine.raster(key, &font, std::iter::empty(), size).unwrap();
        assert!(entry.data.iter().any(|&a| a != 0));
        assert_eq!(entry.stride, entry.w as usize * 3);
    }
    use parley::{Alignment, AlignmentOptions, FontFamily, LayoutContext, StyleProperty};

    /// A wrapped paragraph in the UI's sans face, `size` device px, `width` device px wide.
    pub(super) fn paragraph(text: &str, size: f32, width: f32, brush: Brush) -> Layout<Brush> {
        let mut fonts = crate::shared_fonts();
        let mut layouts = LayoutContext::<Brush>::new();
        let mut b = layouts.ranged_builder(&mut fonts, text, 1.0, true);
        b.push_default(StyleProperty::FontFamily(FontFamily::from(
            "Segoe UI, Noto Sans, DejaVu Sans, sans-serif",
        )));
        b.push_default(StyleProperty::FontSize(size));
        b.push_default(StyleProperty::Brush(brush));
        let mut layout = b.build(text);
        layout.break_all_lines(Some(width));
        layout.align(Alignment::Start, AlignmentOptions::default());
        layout
    }

    pub(super) const SAMPLE: &str = "The quick brown fox jumps over the lazy dog. Pack my box with five dozen \
        liquor jugs! 0123456789 (sphinx of black quartz, judge my vow) — Ünïcödé façade, 日本語. ";

    #[test]
    fn the_over_chrome_ground_blends_premultiplied_only_between_the_mark_and_opaque() {
        let g = Ground::OverChrome(254);
        assert!(g.premultiplied_at(0) && g.premultiplied_at(1) && g.premultiplied_at(253));
        assert!(!g.premultiplied_at(254) && !g.premultiplied_at(255));
        assert!(Ground::Premultiplied.premultiplied_at(254));
        assert!(!Ground::Opaque.premultiplied_at(0));
        let mut d = [1, 2, 3, 254];
        g.unmark(&mut d);
        assert_eq!(d, [1, 2, 3, 255]);
        let mut d = [1, 2, 3, 253];
        g.unmark(&mut d);
        assert_eq!(d, [1, 2, 3, 253]);
        Ground::Premultiplied.unmark(&mut d);
        assert_eq!(d[3], 253);
    }

    #[test]
    #[cfg(windows)]
    fn a_swash_colour_outline_keeps_its_premultiplied_edge_on_translucent_pixels() {
        let path = std::path::Path::new(&std::env::var_os("WINDIR").unwrap_or_default())
            .join("Fonts/seguiemj.ttf");
        let Ok(bytes) = std::fs::read(path) else {
            eprintln!("skipping colour outline test: Segoe UI Emoji is absent");
            return;
        };
        let font = FontData::new(bytes.into(), 0);
        let glyph = FontRef::from_index(font.data.as_ref(), 0)
            .unwrap()
            .charmap()
            .map('😀');
        let mut engine = TextEngine::new(1 << 20);
        let size = 32.0_f32;
        let entry = engine
            .raster(
                Key {
                    skew: 0,
                    font: font.data.id(),
                    index: 0,
                    glyph,
                    size: size.to_bits(),
                    sub: 0,
                    coords: 0,
                },
                &font,
                std::iter::empty(),
                size,
            )
            .unwrap();
        assert_eq!(entry.pixels, GlyphPixels::PremultipliedRgba);
        let mut bmp = Bitmap::new(entry.w, entry.h);
        let clip = (0, 0, entry.w as i32, entry.h as i32);
        let at = (-entry.left, entry.top);
        bmp.pixels.fill(0);
        blit(
            &mut bmp,
            clip,
            &entry,
            at,
            [0; 4],
            engine.lut.tables([0; 4]),
            Ground::Premultiplied,
        );
        let mut edges = 0;
        for (rgba, bgra) in entry
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .zip(bmp.pixels.as_chunks::<4>().0)
        {
            let [r, g, b, a] = *rgba;
            if (1..255).contains(&a) && r.max(g).max(b) > 0 {
                assert_eq!(*bgra, [b, g, r, a]);
                edges += 1;
            }
        }
        assert!(
            edges > 0,
            "the colour outline must exercise partial coverage"
        );
    }

    #[test]
    fn partial_glyph_coverage_composites_over_black_and_white_without_a_halo() {
        let lut = Lut(Box::new(std::array::from_fn(|_| {
            std::array::from_fn(|i| if i == 1 { 0 } else { i as u8 })
        })));
        let ink = [220, 200, 180];
        for (pixels, data, a) in [
            (GlyphPixels::Mask, vec![1, 1, 1, 32, 64, 96], 64),
            (
                GlyphPixels::StraightRgba,
                vec![0, 0, 0, 0, 220, 200, 180, 64],
                64,
            ),
        ] {
            let entry = Entry::new(
                Placement {
                    left: 0,
                    top: 0,
                    width: 2,
                    height: 1,
                },
                pixels,
                data.into_boxed_slice(),
                0,
                0,
            )
            .unwrap();
            let mut bmp = Bitmap::new(2, 1);
            bmp.pixels
                .copy_from_slice(&[21, 21, 21, 179, 21, 21, 21, 179]);
            blit(
                &mut bmp,
                (0, 0, 2, 1),
                &entry,
                (0, 0),
                [ink[0], ink[1], ink[2], 255],
                lut.tables([ink[0], ink[1], ink[2], 255]),
                Ground::Premultiplied,
            );
            assert_eq!(&bmp.pixels[..4], &[21, 21, 21, 179]);
            assert_eq!(
                bmp.pixels[7],
                179 + (76.0 * f64::from(a) / 255.0).round() as u8
            );
            for (bgr, fg) in ink.into_iter().rev().enumerate() {
                for desktop in [0.0, 255.0] {
                    let actual = f64::from(bmp.pixels[4 + bgr])
                        + f64::from(255 - bmp.pixels[7]) * desktop / 255.0;
                    let back = 21.0 + 76.0 * desktop / 255.0;
                    let expected = back + (f64::from(fg) - back) * f64::from(a) / 255.0;
                    assert!(
                        (actual - expected).abs() <= 1.0,
                        "{pixels:?}: {actual} vs {expected}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_clipped_draw_is_the_unclipped_draw_cropped() {
        let layout = paragraph(&SAMPLE.repeat(3), 17.0, 300.0, [20, 90, 200, 255]);
        let (w, h) = (360u32, layout.height().ceil() as u32 + 30);
        let background = |bm: &mut Bitmap| {
            // A non-uniform background, so a write outside the clip cannot hide.
            for (i, p) in bm.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                p.copy_from_slice(&[(i * 7) as u8, (i / 3) as u8, 200, 255]);
            }
        };
        let mut engine = TextEngine::new(4 << 20);
        let mut full = Bitmap::new(w, h);
        background(&mut full);
        engine.draw_layout(&mut full, &layout, 7.6, 11.0);
        let clips = [
            (0, 0, w as i32, h as i32),
            (13, 9, 141, 47),
            (-50, -50, 90, 4000),
            (200, 30, 9999, 60),
            (50, 50, 50, 80),
            (100, 100, 40, 40),
        ];
        for clip in clips {
            let mut clipped = Bitmap::new(w, h);
            background(&mut clipped);
            let before = clipped.pixels.clone();
            engine.draw_layout_clipped(&mut clipped, &layout, 7.6, 11.0, clip);
            for y in 0..h as i32 {
                for x in 0..w as i32 {
                    let o = (y as usize * w as usize + x as usize) * 4;
                    let inside = x >= clip.0 && x < clip.2 && y >= clip.1 && y < clip.3;
                    let want = if inside { &full.pixels } else { &before };
                    assert_eq!(
                        clipped.pixels[o..o + 4],
                        want[o..o + 4],
                        "clip {clip:?} at {x},{y}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_tinted_draw_is_the_draw_of_a_layout_built_in_that_colour() {
        let red = paragraph(SAMPLE, 15.0, 300.0, [200, 30, 30, 255]);
        let blue = paragraph(SAMPLE, 15.0, 300.0, [20, 60, 220, 255]);
        let (w, h) = (320u32, red.height().ceil() as u32 + 10);
        let mut engine = TextEngine::new(4 << 20);
        let clip = (0, 0, w as i32, h as i32);
        let mut want = Bitmap::new(w, h);
        want.clear([250, 245, 230]);
        engine.draw_layout_clipped(&mut want, &blue, 3.25, 2.0, clip);
        let mut got = Bitmap::new(w, h);
        got.clear([250, 245, 230]);
        engine.draw_layout_clipped_tinted(&mut got, &red, 3.25, 2.0, clip, [20, 60, 220]);
        assert!(got.pixels == want.pixels);
        // The masks were shared: the tinted draw rasterized nothing new.
        let misses = engine.stats.misses;
        engine.draw_layout_clipped_tinted(&mut got, &red, 3.25, 2.0, clip, [0, 160, 0]);
        assert_eq!(engine.stats.misses, misses);
    }

    #[test]
    fn a_cleared_cache_is_empty_and_draws_the_same_again() {
        let layout = paragraph(SAMPLE, 18.0, 600.0, [0, 0, 0, 255]);
        let mut engine = TextEngine::new(4 << 20);
        let draw = |engine: &mut TextEngine| {
            let mut fb = Bitmap::new(640, layout.height().ceil() as u32 + 10);
            fb.clear([255, 255, 255]);
            engine.draw_layout(&mut fb, &layout, 3.0, 5.0);
            fb
        };
        let first = draw(&mut engine);
        assert!(engine.stats.entries > 0 && engine.stats.bytes > 0);
        let misses = engine.stats.misses;
        engine.clear_cache();
        assert_eq!((engine.stats.entries, engine.stats.bytes), (0, 0));
        assert_eq!(engine.map.capacity(), 0);
        let again = draw(&mut engine);
        assert!(again.pixels == first.pixels);
        // The glyphs were rasterized again.
        assert!(engine.stats.misses > misses);
        // A cache never used clears too.
        TextEngine::new(0).clear_cache();
    }

    #[test]
    fn a_small_cache_stays_under_its_cap_and_draws_the_same() {
        let layouts: Vec<_> = [14.0, 18.0, 23.0, 31.0]
            .iter()
            .map(|&size| paragraph(&SAMPLE.repeat(2), size, 600.0, [0, 0, 0, 255]))
            .collect();
        let h = layouts
            .iter()
            .map(|l| l.height().ceil() as u32)
            .sum::<u32>()
            + 40;
        let draw_all = |engine: &mut TextEngine, check_cap: bool| {
            let mut fb = Bitmap::new(640, h);
            fb.clear([255, 255, 255]);
            let mut y = 5.0;
            for layout in &layouts {
                engine.draw_layout(&mut fb, layout, 3.3, y);
                y += layout.height().ceil() + 8.0;
                if check_cap {
                    assert!(engine.stats.bytes <= engine.cap, "{:?}", engine.stats);
                }
                assert_eq!(engine.stats.entries, engine.map.len());
            }
            fb
        };
        let mut roomy = TextEngine::new(16 << 20);
        let expected = draw_all(&mut roomy, true);
        assert_eq!(roomy.stats.evictions, 0);
        let total = roomy.stats.bytes;

        let cap = total * 2 / 3;
        let mut tight = TextEngine::new(cap);
        for _ in 0..3 {
            let got = draw_all(&mut tight, true);
            assert!(got.pixels == expected.pixels, "eviction changed the output");
        }
        assert!(tight.stats.evictions > 0);
        assert!(
            tight.stats.peak_bytes <= cap + 64 * 1024,
            "{:?}",
            tight.stats
        );

        // The glyphs drawn last are the ones kept: redrawing only the last layout hits.
        let mut fb = Bitmap::new(640, h);
        let misses = tight.stats.misses;
        tight.draw_layout(&mut fb, layouts.last().unwrap(), 3.3, 5.0);
        assert_eq!(tight.stats.misses, misses, "{:?}", tight.stats);
    }

    #[test]
    fn bgr_mirrors_the_rgb_masks_and_none_is_grey() {
        let layout = paragraph(SAMPLE, 15.0, 500.0, [40, 40, 40, 255]);
        let draw = |mode: Subpixel| {
            let mut engine = TextEngine::new(4 << 20);
            engine.set_subpixel(mode);
            assert_eq!(engine.subpixel(), mode);
            let mut fb = Bitmap::new(520, layout.height().ceil() as u32 + 10);
            fb.clear([255, 255, 255]);
            engine.draw_layout(&mut fb, &layout, 4.4, 3.0);
            fb
        };
        let (rgb, bgr, grey) = (
            draw(Subpixel::Rgb),
            draw(Subpixel::Bgr),
            draw(Subpixel::None),
        );
        let mut coloured = 0;
        for ((a, b), g) in rgb
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(bgr.pixels.as_chunks::<4>().0)
            .zip(grey.pixels.as_chunks::<4>().0)
        {
            // A grey brush on white: BGR's blue is RGB's red and the other way round.
            assert_eq!([a[2], a[1], a[0]], [b[0], b[1], b[2]]);
            assert!(g[0] == g[1] && g[1] == g[2], "greyscale pixel {g:?}");
            coloured += (a[0] != a[2]) as usize;
        }
        assert!(coloured > 100, "the RGB masks should have colour fringes");
        assert_ne!(rgb.pixels, grey.pixels);

        // Switching modes drops the masks cached for the old one.
        let mut engine = TextEngine::new(4 << 20);
        let mut fb = Bitmap::new(520, rgb.height);
        fb.clear([255, 255, 255]);
        engine.draw_layout(&mut fb, &layout, 4.4, 3.0);
        assert!(engine.stats.entries > 0);
        engine.set_subpixel(Subpixel::Bgr);
        assert_eq!((engine.stats.entries, engine.stats.bytes), (0, 0));
        fb.clear([255, 255, 255]);
        engine.draw_layout(&mut fb, &layout, 4.4, 3.0);
        assert!(fb.pixels == bgr.pixels);
    }

    /// Not a correctness test: `cargo test --release -p mdshared-text text_draw_speed -- --ignored
    /// --nocapture` prints the time per glyph of a warm-cache draw.
    #[test]
    #[ignore]
    fn text_draw_speed() {
        let text = SAMPLE.repeat(40);
        let layout = paragraph(&text, 16.0, 1100.0, [30, 30, 30, 255]);
        let mut fb = Bitmap::new(1200, layout.height().ceil() as u32 + 20);
        let mut engine = TextEngine::new(4 << 20);
        engine.draw_layout(&mut fb, &layout, 10.3, 5.0);
        let glyphs: usize = layout
            .lines()
            .flat_map(|l| l.items())
            .map(|i| match i {
                PositionedLayoutItem::GlyphRun(r) => r.positioned_glyphs().count(),
                _ => 0,
            })
            .sum();
        for _ in 0..3 {
            let n = 300;
            let t = std::time::Instant::now();
            for _ in 0..n {
                fb.clear([255, 255, 255]);
                engine.draw_layout(&mut fb, &layout, 10.3, 5.0);
            }
            let total = t.elapsed().as_secs_f64();
            let t = std::time::Instant::now();
            for _ in 0..n {
                fb.clear([255, 255, 255]);
            }
            let clear = t.elapsed().as_secs_f64();
            println!(
                "{glyphs} glyphs: {:.1} ns/glyph (draw only, clear subtracted)",
                (total - clear) / (n * glyphs) as f64 * 1e9
            );
        }
    }

    /// Not a correctness test: `cargo test --release -p mdshared-text text_miss_speed --
    /// --ignored --nocapture` prints the time of a page of text drawn by a new engine, every
    /// glyph a cache miss once (with `MDSHARED_DIRECTWRITE=0` or `1` to choose the rasteriser).
    #[test]
    #[ignore]
    fn text_miss_speed() {
        let text = SAMPLE.repeat(12);
        let layout = paragraph(&text, 15.0, 1100.0, [30, 30, 30, 255]);
        let mut fb = Bitmap::new(1200, layout.height().ceil() as u32 + 20);
        for round in 0..4 {
            let n = 20;
            let (mut misses, mut bytes) = (0, 0);
            let t = std::time::Instant::now();
            for _ in 0..n {
                let mut engine = TextEngine::new(4 << 20);
                fb.clear([255, 255, 255]);
                engine.draw_layout(&mut fb, &layout, 10.3, 5.0);
                misses = engine.stats.misses;
                bytes = engine.stats.bytes;
            }
            let total = t.elapsed().as_secs_f64() / n as f64;
            println!(
                "round {round}: {misses} misses: {:.2} ms per page, {:.1} us per miss, {bytes} cached bytes",
                total * 1e3,
                total / misses as f64 * 1e6
            );
        }
    }
}
