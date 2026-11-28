//! Fonts read from a fixed list of files, and from nowhere else: [`fixed_fonts`] and
//! [`FixedFonts`].
//!
//! [`shared_fonts`](crate::shared_fonts) is the system's collection: every family installed on
//! the machine, the families any process of the user installed for that user alone included, and
//! the system's fallback for each script. An application that must know which font draws its
//! text (an elevated process whose window is read as the truth about what it will do; Purge's
//! consent dialog is the first) cannot use it, because a font can draw any character as any
//! other. This module is the other way: the caller names the files, each is read once by the
//! path given, and the collection the layouts are made from holds those fonts and nothing else.
//!
//! The collection is fontique's with `system_fonts: false`, so the system's fonts are never
//! enumerated and no name, generic family (`sans-serif`, `emoji`) or script fallback resolves to
//! anything outside the list. A layout asks the families of the files in the order of the files
//! that brought them, and a character none of their fonts has is drawn as the `.notdef` glyph of
//! the first family's font for the layout's weight (parley takes the first font of the query
//! when none covers a cluster). [`FixedFonts::has_glyph`] answers, before anything is drawn,
//! whether that will happen, by walking the same query parley walks, so the caller can write
//! such a character some other way (Purge writes it as `\u{hex}`).
//!
//! Who owns what: the caller owns the list and the paths; this module owns the file data (read
//! whole into memory, never memory-mapped, never read again) and the collection made from it.
//! `mdshared_ui::gfx::Gfx::with_fonts` and the host's `Config::fonts` lay out with it.
//!
//! Deliberately not here: searching for a file by name or in a font folder, reading the
//! environment, a family list given by name, any fallback to the system's collection (an error is
//! an error, never a shorter list or the system's fonts), and drawing (that is
//! [`TextEngine`](crate::TextEngine), which draws whatever font a layout names and never looks a
//! font up itself).

use parley::fontique::{
    Attributes, Blob, Collection, CollectionOptions, FamilyId, FontStyle, FontWeight, FontWidth,
    QueryFamily, QueryStatus, SourceCache,
};
use parley::{FontContext, FontFamily, FontFamilyName};
use std::borrow::Cow;
use std::fmt;
use std::io::Read as _;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Fonts read from exactly the files given to [`fixed_fonts`], in that order, and from nowhere
/// else. Immutable once made. `Clone + Send + Sync`: a clone shares the file data and the
/// collection, so a serving thread can ask [`has_glyph`](Self::has_glyph) while a window thread
/// lays out with a [`font_context`](Self::font_context) of the same fonts.
#[derive(Clone)]
pub struct FixedFonts {
    inner: Arc<Inner>,
}

struct Inner {
    /// The paths as given, for a caller's checks and messages (`Debug` prints only their count).
    files: Vec<PathBuf>,
    /// The family names, each once, in the order of the files that brought them.
    names: Vec<String>,
    /// The same families as identifiers of `context`'s collection, in the same order.
    ids: Vec<FamilyId>,
    /// The collection the layouts clone. Behind a lock because fontique's query needs it
    /// mutably; [`FixedFonts::has_glyph`] is the only user.
    context: Mutex<FontContext>,
}

/// Why [`fixed_fonts`] made no fonts.
///
/// `#[non_exhaustive]`: a later reason is a new variant, which must not break a caller's
/// `match` (the toolkit's compatibility rule), so a match needs a `_` arm.
#[derive(Debug)]
#[non_exhaustive]
pub enum FixedFontsError {
    /// The file could not be opened or read (missing, no permission), or the path names
    /// something that is not a regular file (a folder, a pipe, a device), which is
    /// `ErrorKind::InvalidInput` and is never opened for reading.
    Read {
        file: PathBuf,
        error: std::io::Error,
    },
    /// The file was read and holds no font the collection could register: not a font, an empty
    /// file, a truncated or damaged font.
    NotAFont { file: PathBuf },
    /// The list is empty.
    Empty,
    /// The file is larger than [`MAX_FONT_FILE`] bytes; it was not read.
    TooLarge { file: PathBuf, len: u64 },
}

/// The largest font file [`fixed_fonts`] reads: 64 MiB. The fonts a dialog needs are a few
/// megabytes (Segoe UI is under 1 MB; the largest Windows fonts, the CJK collections, are about
/// 30 MB); the cap keeps a wrong path from filling the memory of the process that reads it.
pub const MAX_FONT_FILE: u64 = 64 << 20;

impl fmt::Display for FixedFontsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FixedFontsError::Read { file, error } => {
                write!(f, "cannot read the font file {}: {error}", file.display())
            }
            FixedFontsError::NotAFont { file } => {
                write!(f, "{} holds no font that can be used", file.display())
            }
            FixedFontsError::Empty => f.write_str("the list of font files is empty"),
            FixedFontsError::TooLarge { file, len } => write!(
                f,
                "the font file {} is {len} bytes, more than {MAX_FONT_FILE}",
                file.display()
            ),
        }
    }
}

impl std::error::Error for FixedFontsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            FixedFontsError::Read { error, .. } => Some(error),
            _ => None,
        }
    }
}

/// Reads each of `files` whole, once, by the path given, and registers its fonts in a collection
/// of their own, in the order of the list.
///
/// The path is opened as it is: nothing is searched for, no folder is added to it and nothing of
/// the environment is read (a relative path is relative to the process's current directory, as
/// for any `std::fs` call; a caller that must not depend on that passes full paths). The
/// collection is fontique's `Collection::new(CollectionOptions { shared: false, system_fonts:
/// false })` and each file goes through `Collection::register_fonts`; the system's collection is
/// never enumerated, [`add_fallbacks`](crate::add_fallbacks) is not applied, and no fallback or
/// generic family is set for anything.
///
/// A file may hold several fonts (a `.ttc`); its families are taken in the order of the fonts in
/// it. Two files of one family (a regular and a semibold) make one family with two weights, which
/// is how a layout's weight picks between them. Listing a file twice is allowed and changes
/// nothing.
///
/// Only a regular file is read: the path's metadata is asked first without opening it, so a
/// folder, a pipe or a device is [`FixedFontsError::Read`] with `ErrorKind::InvalidInput` and is
/// never opened; the opened handle is asked again. A file over [`MAX_FONT_FILE`] bytes is
/// [`FixedFontsError::TooLarge`], and at most that many bytes are ever read.
///
/// `Err` on the first file that fails, with that file named: never a shorter list, and never a
/// silent return to the system's collection. An empty list is [`FixedFontsError::Empty`].
pub fn fixed_fonts(files: &[&Path]) -> Result<FixedFonts, FixedFontsError> {
    fixed_fonts_capped(files, MAX_FONT_FILE)
}

/// Reads `file` whole if it is a regular file of at most `cap` bytes.
fn read_font_file(file: &Path, cap: u64) -> Result<Vec<u8>, FixedFontsError> {
    let read_error = |error| FixedFontsError::Read {
        file: file.to_path_buf(),
        error,
    };
    let check = |meta: std::fs::Metadata| {
        if !meta.is_file() {
            Err(read_error(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "not a regular file",
            )))
        } else if meta.len() > cap {
            Err(FixedFontsError::TooLarge {
                file: file.to_path_buf(),
                len: meta.len(),
            })
        } else {
            Ok(meta.len())
        }
    };
    check(std::fs::metadata(file).map_err(read_error)?)?;
    let handle = std::fs::File::open(file).map_err(read_error)?;
    let len = check(handle.metadata().map_err(read_error)?)?;
    let mut data = Vec::with_capacity(len as usize);
    // One byte more than the cap, so a file that grew after the check is still refused.
    handle
        .take(cap + 1)
        .read_to_end(&mut data)
        .map_err(read_error)?;
    if data.len() as u64 > cap {
        return Err(FixedFontsError::TooLarge {
            file: file.to_path_buf(),
            len: data.len() as u64,
        });
    }
    Ok(data)
}

/// [`fixed_fonts`] with the size cap as a parameter, so the tests can reach it with small files.
fn fixed_fonts_capped(files: &[&Path], cap: u64) -> Result<FixedFonts, FixedFontsError> {
    if files.is_empty() {
        return Err(FixedFontsError::Empty);
    }
    let mut collection = Collection::new(CollectionOptions {
        shared: false,
        system_fonts: false,
    });
    let mut names: Vec<String> = Vec::new();
    let mut ids: Vec<FamilyId> = Vec::new();
    for &file in files {
        let data = read_font_file(file, cap)?;
        let mut added = collection.register_fonts(Blob::new(Arc::new(data)), None);
        if added.is_empty() || added.iter().all(|(_, fonts)| fonts.is_empty()) {
            return Err(FixedFontsError::NotAFont {
                file: file.to_path_buf(),
            });
        }
        // fontique returns the families of one file in no particular order; the first font of
        // each in the file decides, so a collection file's order is kept.
        added.sort_by_key(|(_, fonts)| fonts.iter().map(|f| f.index()).min().unwrap_or(u32::MAX));
        for (id, _) in added {
            if ids.contains(&id) {
                continue;
            }
            let Some(name) = collection.family_name(id) else {
                continue;
            };
            names.push(name.to_string());
            ids.push(id);
        }
    }
    let context = FontContext {
        collection,
        source_cache: SourceCache::default(),
    };
    Ok(FixedFonts {
        inner: Arc::new(Inner {
            files: files.iter().map(|f| f.to_path_buf()).collect(),
            names,
            ids,
            context: Mutex::new(context),
        }),
    })
}

/// The weight a layout asks for, as [`FixedFonts::has_glyph`] takes it: a weight that is not a
/// number between 1 and 1000 is the regular weight, 400.
fn weight_of(weight: f32) -> FontWeight {
    if weight.is_finite() && (1.0..=1000.0).contains(&weight) {
        FontWeight::new(weight)
    } else {
        FontWeight::NORMAL
    }
}

impl FixedFonts {
    /// Whether a layout made with these fonts at `weight` draws `c` with a glyph of one of the
    /// files: the families in list order, in each the fonts the layout's own matching picks for
    /// `weight` and then the family's default font (so a character the semibold file lacks and
    /// the regular file of the same family has is `true` at 600, as parley draws it from the
    /// regular file), and those fonts' character maps. Nothing is shaped. `false` means a layout
    /// of `c` alone would draw `.notdef`.
    ///
    /// `weight` is what [`FontWeight`] takes (400 regular, 600 semibold); NaN, an infinity or a
    /// number outside 1 to 1000 asks for 400. The answer is about the character maps only: a
    /// shaper that draws a missing character some other way (a no-break space as a space, a
    /// default-ignorable character as nothing) is still `false` here, which errs on the side of
    /// escaping it.
    ///
    /// The answer is for `c` as a cluster of its own. Parley picks one font for a whole grapheme
    /// cluster (a letter and its combining marks): when no single font has every character of
    /// it, the first font that has part of it shapes it all, and the rest draws as `.notdef`.
    /// So `x` followed by U+20DD can be `true` for both characters here and still draw a
    /// `.notdef`; [`undrawn`](Self::undrawn) asks the layout itself and sees that. Use this one
    /// for single characters (the fixed characters a caller's own words are made of) and
    /// `undrawn` for a caller's lines.
    pub fn has_glyph(&self, weight: f32, c: char) -> bool {
        let mut context = self
            .inner
            .context
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let FontContext {
            collection,
            source_cache,
        } = &mut *context;
        let mut query = collection.query(source_cache);
        query.set_families(self.inner.ids.iter().copied().map(QueryFamily::Id));
        query.set_attributes(Attributes::new(
            FontWidth::NORMAL,
            FontStyle::Normal,
            weight_of(weight),
        ));
        let mut found = false;
        query.matches_with(|font| match font.charmap().and_then(|map| map.map(c)) {
            Some(glyph) if glyph != 0 => {
                found = true;
                QueryStatus::Stop
            }
            _ => QueryStatus::Continue,
        });
        found
    }

    /// The byte ranges of the clusters of `text` that a layout with these fonts at `weight` draws
    /// with a `.notdef` glyph (glyph 0) anywhere in them, in text order, adjacent ranges joined.
    /// Empty means every glyph of `text` comes from a font's character map.
    ///
    /// It lays `text` out with parley as `mdshared_ui::gfx::Gfx::with_fonts` does (these
    /// families, `weight`, no emoji runs) and reads the glyphs back, so it agrees with what is
    /// drawn even where [`has_glyph`](Self::has_glyph) cannot: inside a cluster that no single
    /// font covers. A hard line break is not reported. `weight` is taken as in `has_glyph`.
    /// A caller that escapes every character of each range gets a text this reports nothing
    /// for, as long as the escape is made of characters `has_glyph` says yes to.
    pub fn undrawn(&self, weight: f32, text: &str) -> Vec<Range<usize>> {
        use parley::{LayoutContext, StyleProperty};
        let mut out: Vec<Range<usize>> = Vec::new();
        if text.is_empty() {
            return out;
        }
        let layout = {
            let mut context = self
                .inner
                .context
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let mut layouts = LayoutContext::<[u8; 4]>::new();
            let mut b = layouts.ranged_builder(&mut context, text, 1.0, true);
            b.push_default(StyleProperty::FontFamily(self.families()));
            b.push_default(StyleProperty::FontSize(16.0));
            b.push_default(StyleProperty::FontWeight(weight_of(weight)));
            let mut layout = b.build(text);
            layout.break_all_lines(None);
            layout
        };
        let mut ranges: Vec<Range<usize>> = Vec::new();
        for line in layout.lines() {
            for run in line.runs() {
                for cluster in run.clusters() {
                    if !cluster.is_hard_line_break() && cluster.glyphs().any(|g| g.id == 0) {
                        ranges.push(cluster.text_range());
                    }
                }
            }
        }
        ranges.sort_by_key(|r| r.start);
        for r in ranges {
            match out.last_mut() {
                Some(last) if last.end >= r.start => last.end = last.end.max(r.end),
                _ => out.push(r),
            }
        }
        out
    }

    /// A font context for parley holding these fonts and nothing else: a copy of the collection
    /// (the file data is shared, not copied), with no system fonts, no fallback and no generic
    /// family. Lay out with [`families`](Self::families) as the family list. A change the caller
    /// makes to the copy (loading the system's fonts into it, say) changes no other copy and not
    /// these fonts.
    pub fn font_context(&self) -> FontContext {
        let context = self
            .inner
            .context
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        FontContext {
            collection: context.collection.clone(),
            source_cache: context.source_cache.clone(),
        }
    }

    /// The family list a layout with these fonts asks for: every family of the files, once, in
    /// the order of the files that brought them, each by its own name (never parsed as a CSS
    /// list, so a name with a comma or one that reads as a generic family is still that family),
    /// and nothing after them.
    pub fn families(&self) -> FontFamily<'static> {
        FontFamily::List(Cow::Owned(
            self.inner
                .names
                .iter()
                .map(|n| FontFamilyName::Named(Cow::Owned(n.clone())))
                .collect(),
        ))
    }

    /// The family names, each once, in the order of the files that brought them.
    pub fn family_names(&self) -> &[String] {
        &self.inner.names
    }

    /// The files, as they were given to [`fixed_fonts`].
    pub fn files(&self) -> &[PathBuf] {
        &self.inner.files
    }
}

impl fmt::Debug for FixedFonts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The number of files, not their paths: a path under a user's profile names the user,
        // and a `Debug` of a config ends up in logs.
        f.debug_struct("FixedFonts")
            .field("files", &self.inner.files.len())
            .field("families", &self.inner.names)
            .finish()
    }
}

#[cfg(test)]
#[path = "fixed_tests.rs"]
mod tests;
