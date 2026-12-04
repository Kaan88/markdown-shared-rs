//! Glyph coverage from DirectWrite, Windows only (roadmap TS6): one glyph at a time, at the
//! size and quarter-pixel x phase the engine asks for, from the same font file and face (and
//! variable-font instance) parley chose. Shaping and positions stay the toolkit's; this module
//! only rasterises.
//!
//! Each glyph is a one-glyph `DWRITE_GLYPH_RUN` given to `IDWriteFactory3::CreateGlyphRunAnalysis`
//! with ClearType "natural symmetric" rendering (as Direct2D draws interface text), the font's
//! own grid fitting (`DWRITE_GRID_FIT_MODE_DEFAULT`, as native applications get it), and
//! ClearType or greyscale antialiasing as the engine's [`Subpixel`] says. Its 3x1 or 1x1 alpha
//! texture becomes the engine's three-byte mask. The blending numbers come from the analysis'
//! `GetAlphaBlendParams` with the system's rendering parameters (`CreateRenderingParams`, the
//! primary monitor's), read once per thread.
//!
//! The DirectWrite objects live in a per-thread cache: an isolated factory (so nothing is
//! registered with the process's shared one), an in-memory font file loader, the rendering
//! parameters, one font file per font blob, and one font face per blob, face index and
//! variable-font instance (up to 256 faces or files; past that they start over with a new
//! loader, which releases every file the old one held). A face DirectWrite refused is remembered
//! apart, up to 1024 of them, so it neither counts as a face nor is asked for again when the
//! faces start over. The font bytes are not copied: DirectWrite reads
//! parley's own blob, kept alive by a small COM object that owns a clone of it for as long as
//! DirectWrite holds the file. COM is not initialised:
//! `DWriteCreateFactory` does not need it. Engines stay `Send`, since they hold none of this.
//!
//! Every failure gives `None` (a face DirectWrite cannot load, a factory too old for in-memory
//! fonts or for variable instances, an error from any call, an empty texture), and the engine
//! then draws the glyph with its own rasteriser; nothing is reported. A thread whose factory
//! cannot be made leaves the next 1000 glyphs it is asked for to the toolkit and then tries
//! again. A thread that is being torn down, its cache already gone, gets `None` too.
//!
//! Deliberately not here: colour glyphs (the engine keeps them on its own path before asking
//! here), bold synthesis (the engine does none; oblique is a transform on the glyph run), sideways and vertical text,
//! monitor-specific rendering parameters, and blending (`native.rs`).

use super::Subpixel;
use super::native::Blend;
use parley::FontData;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::mem::ManuallyDrop;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_ISOLATED, DWRITE_FONT_AXIS_TAG, DWRITE_FONT_AXIS_VALUE,
    DWRITE_FONT_FACE_TYPE, DWRITE_FONT_FILE_TYPE, DWRITE_FONT_SIMULATIONS_NONE,
    DWRITE_GLYPH_OFFSET, DWRITE_GLYPH_RUN, DWRITE_GRID_FIT_MODE_DEFAULT, DWRITE_MATRIX,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_RENDERING_MODE1_NATURAL_SYMMETRIC,
    DWRITE_TEXT_ANTIALIAS_MODE_CLEARTYPE, DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE,
    DWRITE_TEXTURE_ALIASED_1x1, DWRITE_TEXTURE_CLEARTYPE_3x1, DWriteCreateFactory, IDWriteFactory,
    IDWriteFactory5, IDWriteFactory6, IDWriteFontFace, IDWriteFontFile,
    IDWriteInMemoryFontFileLoader, IDWriteRenderingParams, IDWriteRenderingParams1,
};
use windows::core::{BOOL, IUnknown, Interface, implement};

/// A glyph's coverage from DirectWrite, placed as the engine places its own: `left` and `top`
/// from the pen position (top up), `w` by `h` pixels of three bytes (red, green, blue coverage,
/// in the engine's channel order; three equal bytes for greyscale).
pub(super) struct Glyph {
    pub left: i32,
    pub top: i32,
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
    pub blend: Blend,
}

/// The largest size, in device px, rasterised here; larger glyphs (and their textures) are left
/// to the engine's own rasteriser, which has its own budget.
const MAX_SIZE: f32 = 1024.0;
/// The largest texture accepted, in pixels.
const MAX_PIXELS: i64 = 4 << 20;
/// Font faces (and font files) kept per thread before the caches start over.
const MAX_FACES: usize = 256;
/// Refused faces remembered per thread before that memory is emptied.
const MAX_REFUSED: usize = 1024;
/// Glyphs left to the toolkit after a thread's factory could not be made, before it is tried
/// again.
const RETRY_AFTER: u32 = 1000;

/// `glyph` of `font` at `size` device px, its pen `x_offset` px (0 to 1) right of a whole
/// pixel, in variable-font instance `coords` (parley's normalised coordinates, one per axis, in
/// F2Dot14; empty for the default instance), antialiased as `subpixel` says. `coords_key`
/// tells instances apart in the face cache. `None` when DirectWrite cannot draw it here.
#[cfg(test)]
pub(super) fn rasterize(
    font: &FontData,
    coords: &[i16],
    coords_key: u64,
    glyph: u16,
    size: f32,
    x_offset: f32,
    subpixel: Subpixel,
) -> Option<Glyph> {
    rasterize_slanted(font, coords, coords_key, glyph, size, x_offset, subpixel, 0)
}

/// [`rasterize`] with the outline sheared right by `skew` whole degrees (0: upright, and then
/// no transform is given to DirectWrite at all, so upright glyphs are drawn as before).
#[allow(clippy::too_many_arguments)] // the glyph and its rendering, as `rasterize` takes them
pub(super) fn rasterize_slanted(
    font: &FontData,
    coords: &[i16],
    coords_key: u64,
    glyph: u16,
    size: f32,
    x_offset: f32,
    subpixel: Subpixel,
    skew: i8,
) -> Option<Glyph> {
    if !(size.is_finite() && size > 0.0 && size <= MAX_SIZE && x_offset.is_finite()) {
        return None;
    }
    // `try_with`: a glyph drawn from another thread local's destructor, after this one is gone,
    // falls back instead of panicking.
    NATIVE
        .try_with(|cell| {
            let mut state = cell.borrow_mut();
            let native = state.get(Native::open)?;
            let glyph = native.rasterize(
                font, coords, coords_key, glyph, size, x_offset, subpixel, skew,
            );
            if native.broken {
                // Dropping it unregisters its loader; the next glyph opens a fresh cache.
                *state = State::Unopened;
            }
            glyph
        })
        .ok()
        .flatten()
}

thread_local! {
    static NATIVE: RefCell<State> = const { RefCell::new(State::Unopened) };
}

/// A thread's cache, made when first asked for. `T` is [`Native`] but in the tests.
enum State<T = Native> {
    Unopened,
    /// Opening failed; this many more glyphs are refused before the next try.
    Failed(u32),
    Open(T),
}

impl<T> State<T> {
    /// The open cache, opening it with `open` if it is not and no refusals are left to give.
    fn get(&mut self, open: impl FnOnce() -> Option<T>) -> Option<&mut T> {
        match self {
            State::Failed(left) if *left > 0 => {
                *left -= 1;
                return None;
            }
            State::Open(_) => {}
            _ => *self = open().map_or(State::Failed(RETRY_AFTER), State::Open),
        }
        match self {
            State::Open(open) => Some(open),
            _ => None,
        }
    }
}

/// One thread's DirectWrite objects.
struct Native {
    factory: IDWriteFactory5,
    factory6: Option<IDWriteFactory6>,
    loader: IDWriteInMemoryFontFileLoader,
    params: IDWriteRenderingParams,
    grey_contrast: f32,
    /// Faces by font blob, face index and instance.
    faces: HashMap<FaceKey, IDWriteFontFace>,
    /// The faces DirectWrite refused, so that it is not asked again.
    refused: HashSet<FaceKey>,
    /// The font file of each blob, with its type and face count, or `None` where DirectWrite
    /// refused it. The loader holds every file it made until it is released, so files are made
    /// once per blob and the loader is replaced when the caches start over.
    files: HashMap<u64, Option<File>>,
    /// Set when the loader could not be replaced (see `start_over`): the thread drops this
    /// cache and opens a new one.
    broken: bool,
}

/// A font blob's id, a face index in it and a variable-font instance's key.
type FaceKey = (u64, u32, u64);

/// A font file DirectWrite read: the file, its face type, and how many faces it holds.
#[derive(Clone)]
struct File {
    file: IDWriteFontFile,
    face_type: DWRITE_FONT_FACE_TYPE,
    faces: u32,
}

/// The owner DirectWrite keeps a counted reference to while it reads a font file from memory:
/// a clone of parley's font data, so the bytes stay where they are.
#[implement()]
struct Owner(#[allow(dead_code)] FontData); // held, never read

impl Native {
    fn open() -> Option<Native> {
        // SAFETY: plain object creation and queries through the windows crate's counted
        // interfaces; every out value is a live local.
        unsafe {
            let factory: IDWriteFactory5 =
                DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED).ok()?;
            let loader = factory.CreateInMemoryFontFileLoader().ok()?;
            factory.RegisterFontFileLoader(&loader).ok()?;
            let params = factory.CreateRenderingParams().ok()?;
            let grey_contrast = params
                .cast::<IDWriteRenderingParams1>()
                .map_or(Blend::DEFAULT.grey_contrast, |p| {
                    p.GetGrayscaleEnhancedContrast()
                });
            Some(Native {
                factory6: factory.cast().ok(),
                factory,
                loader,
                params,
                grey_contrast,
                faces: HashMap::new(),
                refused: HashSet::new(),
                files: HashMap::new(),
                broken: false,
            })
        }
    }

    fn face(
        &mut self,
        font: &FontData,
        coords: &[i16],
        coords_key: u64,
    ) -> Option<IDWriteFontFace> {
        let key = (font.data.id(), font.index, coords_key);
        if let Some(face) = self.faces.get(&key) {
            return Some(face.clone());
        }
        if self.refused.contains(&key) {
            return None;
        }
        // Files as well as faces: a refused face may have left its file behind.
        if (self.faces.len() >= MAX_FACES || self.files.len() >= MAX_FACES) && !self.start_over() {
            self.broken = true;
            return None;
        }
        let face = self.load(font, coords);
        if let Some(face) = &face {
            self.faces.insert(key, face.clone());
        } else {
            if self.refused.len() >= MAX_REFUSED {
                self.refused.clear();
            }
            self.refused.insert(key);
        }
        face
    }

    /// Empties the face and file caches and replaces the loader, which releases every font
    /// file (and so every blob) DirectWrite was holding. `false` when no loader is left
    /// registered with the factory (the old one was unregistered, no new one could be made, and
    /// the old one could not be registered again): this `Native` can then load no font and must
    /// be discarded.
    fn start_over(&mut self) -> bool {
        self.faces.clear();
        self.files.clear();
        // SAFETY: plain calls on live counted interfaces. The old loader was registered with
        // this factory; it is unregistered only here, and `self.loader` is left naming a loader
        // that is registered, or `false` is returned and the caller discards `self`.
        unsafe {
            let unregistered = self.factory.UnregisterFontFileLoader(&self.loader).is_ok();
            if let Ok(loader) = self.factory.CreateInMemoryFontFileLoader()
                && self.factory.RegisterFontFileLoader(&loader).is_ok()
            {
                self.loader = loader;
                true
            } else {
                // If the unregistering failed the old loader is still registered.
                !unregistered || self.factory.RegisterFontFileLoader(&self.loader).is_ok()
            }
        }
    }

    /// The font file of `font`'s blob, made the first time it is asked for.
    fn file(&mut self, font: &FontData) -> Option<File> {
        let id = font.data.id();
        if let Some(file) = self.files.get(&id) {
            return file.clone();
        }
        let file = self.read(font);
        self.files.insert(id, file.clone());
        file
    }

    fn read(&self, font: &FontData) -> Option<File> {
        let bytes: &[u8] = font.data.as_ref();
        let len = u32::try_from(bytes.len()).ok()?;
        let owner: IUnknown = Owner(font.clone()).into();
        let factory: &IDWriteFactory = &self.factory;
        // SAFETY: DirectWrite reads `len` bytes at `bytes`, which stay alive and unchanged as
        // long as it holds `owner` (a clone of the blob they are in). Out values are locals.
        unsafe {
            let file: IDWriteFontFile = self
                .loader
                .CreateInMemoryFontFileReference(factory, bytes.as_ptr().cast(), len, &owner)
                .ok()?;
            let (mut supported, mut faces) = (BOOL(0), 0u32);
            let mut file_type = DWRITE_FONT_FILE_TYPE::default();
            let mut face_type = DWRITE_FONT_FACE_TYPE::default();
            file.Analyze(
                &mut supported,
                &mut file_type,
                Some(&mut face_type),
                &mut faces,
            )
            .ok()?;
            supported.as_bool().then_some(File {
                file,
                face_type,
                faces,
            })
        }
    }

    fn load(&mut self, font: &FontData, coords: &[i16]) -> Option<IDWriteFontFace> {
        let File {
            file,
            face_type,
            faces,
        } = self.file(font)?;
        if font.index >= faces {
            return None;
        }
        let factory: &IDWriteFactory = &self.factory;
        // SAFETY: the file is a live counted reference; out values are locals.
        unsafe {
            if coords.iter().all(|&c| c == 0) {
                return factory
                    .CreateFontFace(
                        face_type,
                        &[Some(file)],
                        font.index,
                        DWRITE_FONT_SIMULATIONS_NONE,
                    )
                    .ok();
            }
            let values = axis_values(font.data.as_ref(), font.index, coords)?;
            let reference = self
                .factory6
                .as_ref()?
                .CreateFontFaceReference(&file, font.index, DWRITE_FONT_SIMULATIONS_NONE, &values)
                .ok()?;
            reference.CreateFontFace().ok()?.cast().ok()
        }
    }

    #[allow(clippy::too_many_arguments)] // the glyph and its rendering, as `rasterize` takes them
    fn rasterize(
        &mut self,
        font: &FontData,
        coords: &[i16],
        coords_key: u64,
        glyph: u16,
        size: f32,
        x_offset: f32,
        subpixel: Subpixel,
        skew: i8,
    ) -> Option<Glyph> {
        let face = self.face(font, coords, coords_key)?;
        // DirectWrite draws a missing glyph's box for an id past the last; the toolkit nothing.
        // SAFETY: a plain getter of a live face.
        if glyph >= unsafe { face.GetGlyphCount() } {
            return None;
        }
        let grey = subpixel == Subpixel::None;
        let (aa, texture, bpp) = if grey {
            (
                DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE,
                DWRITE_TEXTURE_ALIASED_1x1,
                1usize,
            )
        } else {
            (
                DWRITE_TEXT_ANTIALIAS_MODE_CLEARTYPE,
                DWRITE_TEXTURE_CLEARTYPE_3x1,
                3,
            )
        };
        let indices = [glyph];
        let advances = [0.0f32];
        let offsets = [DWRITE_GLYPH_OFFSET::default()];
        let run = DWRITE_GLYPH_RUN {
            // SAFETY: a copy of the face's pointer without a reference of its own, which
            // `ManuallyDrop` never releases; `face` outlives `run`.
            fontFace: unsafe {
                std::mem::transmute_copy::<IDWriteFontFace, ManuallyDrop<Option<IDWriteFontFace>>>(
                    &face,
                )
            },
            fontEmSize: size,
            glyphCount: 1,
            glyphIndices: indices.as_ptr(),
            glyphAdvances: advances.as_ptr(),
            glyphOffsets: offsets.as_ptr(),
            isSideways: BOOL(0),
            bidiLevel: 0,
        };
        // DirectWrite's y runs down, so a right lean is a negative `m21`.
        let slant = DWRITE_MATRIX {
            m11: 1.0,
            m12: 0.0,
            m21: -f32::from(skew).to_radians().tan(),
            m22: 1.0,
            dx: 0.0,
            dy: 0.0,
        };
        let transform = (skew != 0).then_some(&slant as *const DWRITE_MATRIX);
        // SAFETY: `run`, `slant` and the arrays they point to are live locals for these calls;
        // the texture buffer is exactly as long as the bounds ask for.
        unsafe {
            let analysis = self
                .factory
                .CreateGlyphRunAnalysis(
                    &run,
                    transform,
                    DWRITE_RENDERING_MODE1_NATURAL_SYMMETRIC,
                    DWRITE_MEASURING_MODE_NATURAL,
                    DWRITE_GRID_FIT_MODE_DEFAULT,
                    aa,
                    x_offset,
                    0.0,
                )
                .ok()?;
            let bounds = analysis.GetAlphaTextureBounds(texture).ok()?;
            let (w, h, top) = texture_extent(bounds.left, bounds.top, bounds.right, bounds.bottom)?;
            let mut alpha = vec![0u8; w as usize * h as usize * bpp];
            analysis
                .CreateAlphaTexture(texture, &bounds, &mut alpha)
                .ok()?;
            let (mut gamma, mut contrast, mut level) = (0.0f32, 0.0f32, 0.0f32);
            let blend = if analysis
                .GetAlphaBlendParams(&self.params, &mut gamma, &mut contrast, &mut level)
                .is_ok()
            {
                Blend {
                    gamma,
                    contrast,
                    grey_contrast: self.grey_contrast,
                    level,
                }
            } else {
                Blend::DEFAULT
            }
            .sane();
            let data = if grey {
                alpha.iter().flat_map(|&a| [a, a, a]).collect()
            } else {
                mask(&alpha, subpixel, blend.level)
            };
            Some(Glyph {
                left: bounds.left,
                top,
                w,
                h,
                data,
                blend,
            })
        }
    }
}

/// The width, height and (upward) top of a texture whose bounds are the given edges, or `None`
/// when it is empty, inverted, larger than [`MAX_PIXELS`], or its numbers do not fit: the
/// widths of two `i32` edges can be nearly 2^32 each, so the product is checked, and the top
/// is negated with a check since `i32::MIN` has no negation.
fn texture_extent(left: i32, top: i32, right: i32, bottom: i32) -> Option<(u32, u32, i32)> {
    let w = i64::from(right) - i64::from(left);
    let h = i64::from(bottom) - i64::from(top);
    if w <= 0 || h <= 0 || w.checked_mul(h)? > MAX_PIXELS {
        return None;
    }
    Some((
        u32::try_from(w).ok()?,
        u32::try_from(h).ok()?,
        top.checked_neg()?,
    ))
}

impl Drop for Native {
    fn drop(&mut self) {
        self.faces.clear();
        self.files.clear();
        // SAFETY: the loader was registered with this factory in `open`.
        let _ = unsafe { self.factory.UnregisterFontFileLoader(&self.loader) };
    }
}

/// A 3x1 ClearType texture (left, middle, right subpixel coverage) as the engine's red, green,
/// blue mask: as it is for RGB stripes, mirrored for BGR, and each channel mixed toward the
/// three's mean by `1 - level` (ClearType level).
fn mask(alpha: &[u8], subpixel: Subpixel, level: f32) -> Vec<u8> {
    let mut out = Vec::with_capacity(alpha.len());
    for t in alpha.as_chunks::<3>().0 {
        let t = if subpixel == Subpixel::Bgr {
            [t[2], t[1], t[0]]
        } else {
            *t
        };
        if level < 1.0 {
            let mean = (f32::from(t[0]) + f32::from(t[1]) + f32::from(t[2])) / 3.0;
            out.extend(t.map(|c| (f32::from(c) * level + mean * (1.0 - level)).round() as u8));
        } else {
            out.extend_from_slice(&t);
        }
    }
    out
}

/// parley's normalised coordinates of a variable-font instance as the user-space axis values
/// DirectWrite takes: for each axis, the value whose normalisation (`avar` included) is the
/// coordinate, found by bisection. `None` when the font has no such axes.
fn axis_values(bytes: &[u8], index: u32, coords: &[i16]) -> Option<Vec<DWRITE_FONT_AXIS_VALUE>> {
    use skrifa::MetadataProvider;
    let font = skrifa::FontRef::from_index(bytes, index).ok()?;
    let axes = font.axes();
    if axes.len() < coords.len() {
        return None;
    }
    let mut values = Vec::with_capacity(axes.len());
    for (i, axis) in axes.iter().enumerate() {
        let want = coords.get(i).copied().unwrap_or(0);
        let tag = axis.tag();
        let at = |v: f32| -> i32 {
            axes.location([(tag, v)])
                .coords()
                .get(i)
                .map_or(0, |c| i32::from(c.to_bits()))
        };
        let want = i32::from(want);
        let (mut lo, mut hi) = (axis.min_value(), axis.max_value());
        let mut value = axis.default_value();
        if want != 0 && lo < hi {
            for _ in 0..32 {
                let mid = (lo + hi) / 2.0;
                if at(mid) < want {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            value = if (at(lo) - want).abs() <= (at(hi) - want).abs() {
                lo
            } else {
                hi
            };
        }
        values.push(DWRITE_FONT_AXIS_VALUE {
            axisTag: DWRITE_FONT_AXIS_TAG(u32::from_le_bytes(tag.to_be_bytes())),
            value,
        });
    }
    Some(values)
}

#[cfg(test)]
#[path = "directwrite_tests.rs"]
mod tests;
