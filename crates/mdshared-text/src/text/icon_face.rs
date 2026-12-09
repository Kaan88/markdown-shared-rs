//! Single Windows icons through the shared font collection and the text engine's rasterizer.
//! The caller supplies the code point and places and colours the returned coverage mask.
//! Deliberately not here: installing fonts, text layout, or choosing a substitute drawing.

use super::TextEngine;

#[cfg(windows)]
use {
    parley::FontContext,
    parley::fontique::{QueryFamily, QueryFont, QueryStatus},
    std::collections::HashMap,
    std::sync::OnceLock,
    swash::scale::image::Image,
    swash::{CacheKey, FontRef, GlyphId},
};

#[cfg(windows)]
const FAMILIES: [&str; 2] = ["Segoe Fluent Icons", "Segoe MDL2 Assets"];
#[cfg(windows)]
const MAX_DEVICE_SIZE: f32 = 256.0;
#[cfg(windows)]
const MAX_MASK_BYTES: usize = 512 << 10;
#[cfg(windows)]
const MAX_MASKS: usize = 512;

#[derive(Default)]
pub(super) struct SystemIcons {
    #[cfg(windows)]
    face: OnceLock<Option<Face>>,
    #[cfg(windows)]
    masks: IconMasks,
}

#[cfg(windows)]
#[derive(Default)]
struct IconMasks {
    entries: HashMap<(GlyphId, u16), Option<Mask>>,
    bytes: usize,
}

impl SystemIcons {
    pub(super) fn clear_masks(&mut self) {
        #[cfg(windows)]
        {
            self.masks = IconMasks::default();
        }
    }
}

#[cfg(windows)]
impl IconMasks {
    fn get_or_raster(
        &mut self,
        key: (GlyphId, u16),
        rasterize: impl FnOnce() -> Option<Mask>,
    ) -> Option<&Mask> {
        if !self.entries.contains_key(&key) {
            let mask = rasterize();
            let bytes = mask.as_ref().map_or(0, |mask| mask.coverage.len());
            if self.bytes + bytes > MAX_MASK_BYTES || self.entries.len() >= MAX_MASKS {
                *self = Self::default();
            }
            self.bytes += bytes;
            self.entries.insert(key, mask);
        }
        self.entries.get(&key)?.as_ref()
    }
}

#[cfg(windows)]
struct Face {
    name: &'static str,
    font: QueryFont,
    offset: u32,
    key: CacheKey,
}

#[cfg(windows)]
impl Face {
    fn select(context: &mut FontContext, families: &[&'static str]) -> Option<Self> {
        let mut query = context.collection.query(&mut context.source_cache);
        // Ask for one named family at a time so we know which supplied the face. A query
        // without generic or script fallbacks cannot substitute an unrelated symbol font.
        for &name in families {
            query.set_families([QueryFamily::Named(name)]);
            let mut face = None;
            query.matches_with(|font| {
                if let Some(reference) =
                    FontRef::from_index(font.blob.as_ref(), font.index as usize)
                    && font.charmap().is_some()
                {
                    face = Some(Self {
                        name,
                        font: font.clone(),
                        offset: reference.offset,
                        key: reference.key,
                    });
                    return QueryStatus::Stop;
                }
                QueryStatus::Continue
            });
            if face.is_some() {
                return face;
            }
        }
        None
    }

    fn glyph(&self, code: char) -> Option<GlyphId> {
        if code == '\0' {
            return None;
        }
        GlyphId::try_from(self.font.charmap()?.map(code)?)
            .ok()
            .filter(|&id| id != 0)
    }
}

#[cfg(windows)]
struct Mask {
    width: usize,
    coverage: Box<[u8]>,
}

#[cfg(windows)]
impl Mask {
    /// Keeps the box of the ink itself so zero padding cannot shift the icon off centre.
    fn from_image(mut image: Image) -> Option<Self> {
        let (w, h) = (
            image.placement.width as usize,
            image.placement.height as usize,
        );
        let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
        for (y, row) in image.data.chunks_exact(w).enumerate() {
            for (x, &coverage) in row.iter().enumerate() {
                if coverage != 0 {
                    left = left.min(x);
                    top = top.min(y);
                    right = right.max(x + 1);
                    bottom = y + 1;
                }
            }
        }
        if right == 0 {
            return None;
        }
        let width = right - left;
        let bytes = width * (bottom - top);
        if bytes > MAX_MASK_BYTES {
            return None;
        }
        for y in top..bottom {
            image
                .data
                .copy_within(y * w + left..y * w + right, (y - top) * width);
        }
        image.data.truncate(bytes);
        Some(Self {
            width,
            coverage: image.data.into_boxed_slice(),
        })
    }
}

impl TextEngine {
    /// The installed Windows icon family this engine uses. Tries Segoe Fluent Icons first,
    /// then Segoe MDL2 Assets if the first cannot be opened. Returns `None` off Windows or
    /// when both families are unavailable. The first call remembers the choice for this engine.
    pub fn system_icon_family(&self) -> Option<&'static str> {
        #[cfg(windows)]
        {
            self.system_icon_face().map(|face| face.name)
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    /// Whether `code` maps to a glyph in the selected [`system_icon_family`](Self::system_icon_family).
    /// NUL (`'\0'`), an absent family or a missing code point gives `false`. The caller can
    /// then supply its own substitute.
    pub fn has_system_icon(&self, code: char) -> bool {
        #[cfg(windows)]
        {
            self.system_icon_face()
                .and_then(|face| face.glyph(code))
                .is_some()
        }
        #[cfg(not(windows))]
        {
            let _ = code;
            false
        }
    }

    /// Renders the installed icon glyph at `size` device pixels, rounded to the nearest whole
    /// pixel. The result is its ink width and tightly packed rows of grayscale coverage bytes.
    /// The mask is cached by glyph and rounded size. NUL, missing or empty glyphs, sizes rounding
    /// outside 1 to 256 device pixels, and non-finite sizes return `None`.
    pub fn system_icon_mask_dev(&mut self, code: char, size: f32) -> Option<(usize, &[u8])> {
        #[cfg(windows)]
        {
            let size = size.round();
            if !(1.0..=MAX_DEVICE_SIZE).contains(&size) {
                return None;
            }
            let face = self.system_icons.face.get_or_init(load_face).as_ref()?;
            let glyph = face.glyph(code)?;
            let key = (glyph, size as u16);
            let mask = self.system_icons.masks.get_or_raster(key, || {
                let font = FontRef {
                    data: face.font.blob.as_ref(),
                    offset: face.offset,
                    key: face.key,
                };
                let mut scaler = self.scaler.builder(font).size(size).hint(true).build();
                if scaler.scale_outline_into(glyph, &mut self.vertical.linear) {
                    self.vertical
                        .render(swash::zeno::Format::Alpha, swash::zeno::Vector::ZERO)
                        .and_then(Mask::from_image)
                } else {
                    None
                }
            })?;
            Some((mask.width, &mask.coverage))
        }
        #[cfg(not(windows))]
        {
            let _ = (code, size);
            None
        }
    }

    /// The number of cached system icon masks, including remembered rasterization failures.
    /// This count is separate from [`CacheStats`](super::CacheStats) and is zero off Windows.
    /// It can be used to check whether releasing painter caches freed the icon masks.
    #[doc(hidden)]
    pub fn system_icon_cache_len(&self) -> usize {
        #[cfg(windows)]
        {
            self.system_icons.masks.entries.len()
        }
        #[cfg(not(windows))]
        {
            0
        }
    }

    #[cfg(windows)]
    fn system_icon_face(&self) -> Option<&Face> {
        self.system_icons.face.get_or_init(load_face).as_ref()
    }
}

#[cfg(windows)]
fn load_face() -> Option<Face> {
    Face::select(&mut crate::shared_fonts(), &FAMILIES)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn the_first_loadable_family_wins_and_mdl2_can_supply_the_face_on_its_own() {
        use parley::fontique::{Collection, CollectionOptions};

        let mut context = crate::shared_fonts();
        let fluent = Face::select(&mut context, &FAMILIES[..1]);
        let mdl2 = Face::select(&mut context, &FAMILIES[1..]);
        let engine = TextEngine::new(4096);
        assert_eq!(
            engine.system_icon_family(),
            fluent.as_ref().or(mdl2.as_ref()).map(|f| f.name)
        );

        let mut isolated = FontContext {
            collection: Collection::new(CollectionOptions {
                system_fonts: false,
                ..Default::default()
            }),
            source_cache: Default::default(),
        };
        assert!(Face::select(&mut isolated, &FAMILIES).is_none());
        let Some(mdl2) = mdl2 else {
            eprintln!("Skipping the MDL2-only check: Segoe MDL2 Assets is unavailable");
            return;
        };
        // These are private, in-memory collections. No system font is added or removed.
        isolated.collection.register_fonts(mdl2.font.blob, None);
        let fallback = Face::select(&mut isolated, &FAMILIES).expect("MDL2 is loadable on its own");
        assert_eq!(fallback.name, FAMILIES[1]);
        assert!(fallback.glyph('\u{E74D}').is_some());
        assert!(fallback.glyph('\u{10FFFF}').is_none());
        if let Some(fluent) = fluent {
            isolated.collection.register_fonts(fluent.font.blob, None);
            assert_eq!(
                Face::select(&mut isolated, &FAMILIES).unwrap().name,
                FAMILIES[0]
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn an_icon_mask_is_reused_at_the_same_rounded_size_and_released_with_the_cache() {
        let mut engine = TextEngine::new(4096);
        let code = '\u{E74D}';
        if engine.system_icon_family().is_none() {
            eprintln!("Skipping the icon cache check: neither Segoe icon family is available");
            return;
        }
        assert!(engine.has_system_icon(code));
        for absent in ['\0', '\u{F0000}', '\u{10FFFF}'] {
            assert!(!engine.has_system_icon(absent));
            assert!(engine.system_icon_mask_dev(absent, 16.0).is_none());
        }
        for size in [f32::NAN, f32::INFINITY, 0.0, -1.0, 0.1, 257.0] {
            assert!(engine.system_icon_mask_dev(code, size).is_none(), "{size}");
        }
        assert_eq!(engine.system_icon_cache_len(), 0);
        let (w, mask) = engine.system_icon_mask_dev(code, 16.0).unwrap();
        let ptr = mask.as_ptr();
        let pixels = mask.to_vec();
        assert_eq!(
            engine.system_icon_mask_dev(code, 16.2).unwrap().1.as_ptr(),
            ptr
        );
        assert_eq!(engine.system_icon_cache_len(), 1);
        assert_eq!(engine.stats.entries, 0);
        assert_eq!(engine.stats.bytes, 0);
        assert_eq!(engine.stats.hits + engine.stats.misses, 0);
        engine.clear_cache();
        assert_eq!(engine.system_icon_cache_len(), 0);
        assert_eq!(engine.system_icons.masks.bytes, 0);
        assert_eq!(
            engine.system_icon_mask_dev(code, 16.0),
            Some((w, pixels.as_slice()))
        );
    }

    #[cfg(windows)]
    fn mask_with_bytes(bytes: usize) -> Mask {
        Mask {
            width: bytes.min(256),
            coverage: vec![255; bytes].into_boxed_slice(),
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_513th_icon_cache_entry_clears_every_prior_entry() {
        let mut cache = IconMasks::default();
        for glyph in 0..512 {
            assert!(
                cache
                    .get_or_raster((glyph, 16), || Some(mask_with_bytes(1)))
                    .is_some()
            );
        }
        assert_eq!(cache.entries.len(), 512);
        assert_eq!(cache.bytes, 512);
        assert!(
            cache
                .get_or_raster((0, 16), || panic!("a hit at capacity rasterized"))
                .is_some()
        );
        assert!(
            cache
                .get_or_raster((512, 16), || Some(mask_with_bytes(1)))
                .is_some()
        );
        assert_eq!(cache.entries.len(), 1);
        assert!(cache.entries.contains_key(&(512, 16)));
        assert_eq!(cache.bytes, 1);
    }

    #[cfg(windows)]
    #[test]
    fn exceeding_512_kib_of_icon_coverage_clears_every_prior_entry() {
        let mut cache = IconMasks::default();
        for glyph in [1, 2] {
            assert!(
                cache
                    .get_or_raster((glyph, 256), || Some(mask_with_bytes(256 * 1024)))
                    .is_some()
            );
        }
        assert_eq!(cache.entries.len(), 2);
        assert_eq!(cache.bytes, 512 * 1024);
        assert!(
            cache
                .get_or_raster((3, 16), || Some(mask_with_bytes(1)))
                .is_some()
        );
        assert_eq!(cache.entries.len(), 1);
        assert!(cache.entries.contains_key(&(3, 16)));
        assert_eq!(cache.bytes, 1);
    }

    #[cfg(windows)]
    #[test]
    fn a_failed_icon_rasterization_is_remembered_at_its_size() {
        let mut cache = IconMasks::default();
        assert!(cache.get_or_raster((1, 16), || None).is_none());
        assert_eq!(cache.entries.len(), 1);
        assert_eq!(cache.bytes, 0);
        assert!(
            cache
                .get_or_raster((1, 16), || panic!("retried a failed rasterization"))
                .is_none()
        );
        assert!(
            cache
                .get_or_raster((1, 17), || Some(mask_with_bytes(1)))
                .is_some()
        );
        assert_eq!(cache.entries.len(), 2);
    }

    #[cfg(not(windows))]
    #[test]
    fn the_windows_icon_face_is_unavailable_off_windows() {
        let mut engine = TextEngine::new(4096);
        assert_eq!(engine.system_icon_family(), None);
        assert!(!engine.has_system_icon('\u{E74D}'));
        assert_eq!(engine.system_icon_mask_dev('\u{E74D}', 16.0), None);
        assert_eq!(engine.system_icon_cache_len(), 0);
    }
}
