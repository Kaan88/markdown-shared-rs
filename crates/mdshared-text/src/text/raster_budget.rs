//! Preflight the colour glyph geometry before handing the glyph to swash's renderer,
//! which allocates masks and bitmap resampling buffers internally.

use skrifa::MetadataProvider;
use swash::FontRef;
use swash::scale::outline::Outline;

fn fits(width: u32, height: u32, budget: usize) -> bool {
    width
        .checked_mul(height)
        .and_then(|n| n.checked_mul(4))
        .is_some_and(|n| n as usize <= budget)
}

pub(super) fn outline(glyph: &Outline, budget: usize) -> bool {
    // Bound the points themselves before zeno converts them to fixed-point coordinates.
    if !glyph
        .points()
        .iter()
        .all(|p| p.x.abs() <= 4096.0 && p.y.abs() <= 4096.0)
    {
        return false;
    }
    let bounds = glyph.bounds();
    fits(
        bounds.width().ceil() as u32 + 2,
        bounds.height().ceil() as u32 + 2,
        budget,
    )
}

pub(super) fn bitmap(font: FontRef<'_>, index: u32, glyph: u16, size: f32, budget: usize) -> bool {
    let Ok(font) = skrifa::FontRef::from_index(font.data, index) else {
        return false;
    };
    // The two libraries choose strikes in a different order, so inspect every strike
    // that can supply this glyph before asking swash to pick the closest one.
    let mut found = false;
    for glyph in font
        .bitmap_strikes()
        .iter()
        .filter_map(|strike| strike.get(skrifa::GlyphId::from(glyph)))
    {
        found = true;
        let ratio = size / glyph.ppem_y;
        let scaled_w = (glyph.width as f32 * ratio) as u32;
        let scaled_h = (glyph.height as f32 * ratio) as u32;
        if !ratio.is_finite()
            || ratio <= 0.0
            || !fits(glyph.width, glyph.height, budget)
            || !fits(scaled_w, scaled_h, budget)
            || !fits(scaled_w, glyph.height, budget)
        {
            return false;
        }
    }
    found
}
