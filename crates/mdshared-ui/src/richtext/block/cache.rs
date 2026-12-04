//! The cache of shaped blocks, [`RichLayouts`]: one per editor, owned by the caller.
//!
//! A block is shaped again only when its id, revision, wrap width, scale or style changes.
//! Memory is bounded the way [`Gfx`]'s label cache is: two generations, the current one and the
//! one it replaced when it filled up. Text bytes and a fixed charge per entry count toward
//! turnover. A block asked for again moves back, and a new revision replaces the cached
//! revisions at that width. A deleted block's layout goes on turnover or at
//! [`RichLayouts::forget`].

use super::BlockText;
use super::compose::{Composition, shape_composed};
use super::geometry::RichBlock;
use super::shape::shape;
use crate::gfx::Gfx;
use std::collections::BTreeMap;
use std::rc::Rc;

/// The turnover budget, measured in text bytes plus a charge for each entry.
const CACHE_BUDGET: usize = 1 << 20;
/// Charge each entry for having a layout and map entry even when its text is empty. This is
/// an accounting weight, not a measurement of the allocation.
const ENTRY_COST: usize = 1024;

/// What names a shaped block: the caller's id and revision, and the width and scale as bits (a
/// width or scale that cannot be used is one key, 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    id: u64,
    width: u32,
    revision: u64,
    scale: u32,
}

fn bits(v: f32) -> u32 {
    if v.is_nan() || v <= 0.0 {
        0
    } else {
        v.to_bits()
    }
}

impl Key {
    fn new(id: u64, revision: u64, width: f32, scale: f32) -> Self {
        Self {
            id,
            revision,
            width: bits(width),
            scale: bits(scale),
        }
    }
}

#[derive(Clone)]
struct Entry {
    block: Rc<RichBlock>,
    /// The digest of the block's style when it was shaped.
    style: u64,
    /// The text's length, to catch a caller that changed a text and not its revision.
    len: usize,
}

impl Entry {
    fn cost(&self) -> usize {
        self.len.saturating_add(ENTRY_COST)
    }
}

/// Drop prior revisions at this id and width, regardless of the scale they were shaped at.
/// The key order lets an insertion look only at entries for this id and width.
fn drop_revisions(entries: &mut BTreeMap<Key, Entry>, key: Key) -> usize {
    let lower = Key {
        revision: 0,
        scale: 0,
        ..key
    };
    let upper = Key {
        revision: u64::MAX,
        scale: u32::MAX,
        ..key
    };
    let stale: Vec<_> = entries
        .range(lower..=upper)
        .map(|(&k, _)| k)
        .filter(|k| k.revision != key.revision)
        .collect();
    stale
        .into_iter()
        .filter_map(|k| entries.remove(&k))
        .map(|e| e.cost())
        .sum()
}

/// The one composed block the cache keeps.
struct Slot {
    key: Key,
    style: u64,
    len: usize,
    comp: Composition,
    block: Rc<RichBlock>,
}

/// Shaped blocks, kept between frames. See the [module](self) for what makes one stale.
///
/// The caller promises that an id and a revision together name one text with one set of spans;
/// in a debug build, asking for the same key with a text of another length panics.
#[derive(Default)]
pub struct RichLayouts {
    current: BTreeMap<Key, Entry>,
    /// The text bytes plus the entry charges in `current`.
    bytes: usize,
    older: BTreeMap<Key, Entry>,
    /// The block an input method composes in, apart from the generations: it changes with every
    /// keystroke and is never worth keeping for later.
    slot: Option<Slot>,
    #[cfg(test)]
    shaped: usize,
}

impl RichLayouts {
    /// An empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// The block shaped at wrap width `width` (logical px; infinity for no wrap) and `scale`,
    /// from the cache when its id, revision, width, scale and `text`'s style are the ones it was
    /// shaped with, else shaped now through `gfx`'s fonts.
    ///
    /// A NaN or non-positive `width` or `scale` gives a block with no lines and height 0 (kept
    /// in the cache like any other). Shaping reads only `gfx`'s font contexts: its own caches are
    /// left alone.
    pub fn layout(
        &mut self,
        gfx: &mut Gfx,
        id: u64,
        revision: u64,
        width: f32,
        scale: f32,
        text: &BlockText<'_>,
    ) -> Rc<RichBlock> {
        let key = Key::new(id, revision, width, scale);
        let style = text.style.digest();
        let len = text.text.len();
        let found = match self.current.get(&key) {
            Some(e) => Some(e.clone()),
            None => self.older.remove(&key).inspect(|e| {
                self.bytes = self.bytes.saturating_add(e.cost());
                self.current.insert(key, e.clone());
            }),
        };
        if let Some(e) = found {
            if e.style == style {
                debug_assert_eq!(
                    e.len, len,
                    "block {id} revision {revision} was asked for with a text of another length"
                );
                return e.block;
            }
            self.bytes = self.bytes.saturating_sub(e.cost());
            self.current.remove(&key);
        }
        let freed = drop_revisions(&mut self.current, key);
        self.bytes = self.bytes.saturating_sub(freed);
        drop_revisions(&mut self.older, key);
        if self.bytes > CACHE_BUDGET {
            self.older = std::mem::take(&mut self.current);
            self.bytes = 0;
        }
        let usable = width > 0.0 && scale.is_finite() && scale > 0.0;
        let block = Rc::new(if usable {
            #[cfg(test)]
            {
                self.shaped += 1;
            }
            shape(gfx, width, scale, text)
        } else {
            RichBlock::nothing(len)
        });
        let entry = Entry {
            block: block.clone(),
            style,
            len,
        };
        self.bytes = self.bytes.saturating_add(entry.cost());
        self.current.insert(key, entry);
        block
    }

    /// The block shaped like [`layout`](Self::layout) with the input method's preedit in place
    /// of `comp.replace` (see [`Composition`] and the [module](super::compose) for how the
    /// composed block answers). The cache keeps one such block: the same key, style and
    /// composition give it again without shaping, and another composition, another block or
    /// [`end_composition`](Self::end_composition) drops it. The plain block stays cached and
    /// [`layout`](Self::layout) gives it again when the composition is over.
    ///
    /// A `comp` that names another block than `id` is ignored and the plain block is given. A
    /// `width` or `scale` that cannot be used gives a block with no lines, as `layout` does.
    #[allow(clippy::too_many_arguments)]
    pub fn compose(
        &mut self,
        gfx: &mut Gfx,
        id: u64,
        revision: u64,
        width: f32,
        scale: f32,
        text: &BlockText<'_>,
        comp: &Composition,
    ) -> Rc<RichBlock> {
        if comp.block != id {
            return self.layout(gfx, id, revision, width, scale, text);
        }
        let key = Key::new(id, revision, width, scale);
        let (style, len) = (text.style.digest(), text.text.len());
        if let Some(s) = &self.slot
            && s.key == key
            && s.style == style
            && s.len == len
            && s.comp == *comp
        {
            return s.block.clone();
        }
        let usable = width > 0.0 && scale.is_finite() && scale > 0.0;
        let block = Rc::new(if usable {
            #[cfg(test)]
            {
                self.shaped += 1;
            }
            shape_composed(gfx, width, scale, text, comp)
        } else {
            RichBlock::nothing(len)
        });
        self.slot = Some(Slot {
            key,
            style,
            len,
            comp: comp.clone(),
            block: block.clone(),
        });
        block
    }

    /// Drops the composed block [`compose`](Self::compose) kept: call it when the composition
    /// ends.
    pub fn end_composition(&mut self) {
        self.slot = None;
    }

    /// The block shaped with exactly this key, if the cache still has it, without a `Gfx`: for
    /// a question asked inside an event handler. It does not know the style, so it may give a
    /// block made for an older style at the same revision; a caller that changes the style
    /// changes the revision too, or asks through [`layout`](Self::layout).
    pub fn cached(&self, id: u64, revision: u64, width: f32, scale: f32) -> Option<Rc<RichBlock>> {
        let key = Key::new(id, revision, width, scale);
        self.current
            .get(&key)
            .or_else(|| self.older.get(&key))
            .map(|e| e.block.clone())
    }

    /// Drops every shaped block of `id`, whatever its revision, width and scale.
    pub fn forget(&mut self, id: u64) {
        if self.slot.as_ref().is_some_and(|s| s.key.id == id) {
            self.slot = None;
        }
        let mut freed = 0;
        self.current.retain(|k, e| {
            let keep = k.id != id;
            if !keep {
                freed += e.cost();
            }
            keep
        });
        self.bytes = self.bytes.saturating_sub(freed);
        self.older.retain(|k, _| k.id != id);
    }

    /// Drops every shaped block.
    pub fn clear(&mut self) {
        self.slot = None;
        self.current.clear();
        self.older.clear();
        self.bytes = 0;
    }

    /// How many blocks the cache holds, both generations.
    pub fn len(&self) -> usize {
        self.current.len() + self.older.len()
    }

    /// Whether the cache holds nothing.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// How many times a block was shaped (not served from the cache) since the cache was made.
    #[cfg(test)]
    pub(crate) fn shapes(&self) -> usize {
        self.shaped
    }
}
