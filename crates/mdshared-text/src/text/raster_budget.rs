//! Preflight the colour glyph geometry before handing the glyph to swash's renderer,
//! which allocates masks and bitmap resampling buffers internally.

use swash::scale::outline::Outline;
use swash::{FontRef, tag_from_bytes};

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

pub(super) fn bitmap(font: FontRef<'_>, glyph: u16, size: f32, budget: usize) -> Option<u32> {
    let (index, ppem, (width, height)) = if sbix_offset(font).is_some_and(|offset| offset != 0) {
        let sbix = font.table(tag_from_bytes(b"sbix"))?;
        let (index, ppem, png) = select(sbix, 4, size, |entry| {
            let base = u32_at(entry, 0)? as usize;
            let ppem = u16_at(sbix, base)?;
            let mut record = sbix_record(sbix, base, glyph)?;
            if record.get(4..8)? == b"dupe" {
                record = sbix_record(sbix, base, u16_at(record, 8)?)?;
            }
            (record.get(4..8)? == b"png ").then_some((ppem, &record[8..]))
        })?;
        (index, ppem, png_dimensions(png)?)
    } else {
        let cblc = font.table(tag_from_bytes(b"CBLC"))?;
        let cbdt = font.table(tag_from_bytes(b"CBDT"))?;
        if cblc.as_ptr() == cbdt.as_ptr()
            || [cblc.as_ptr(), cbdt.as_ptr()].contains(&font.data.as_ptr())
        {
            return None;
        }
        let (index, ppem, (depth, index_table)) = select(cblc, 48, size, |entry| {
            if !(u16_at(entry, 40)?..=u16_at(entry, 42)?).contains(&glyph) {
                return None;
            }
            Some((
                u16::from(entry[45]),
                (entry[46], cblc_subtable(cblc, entry, glyph)?),
            ))
        })?;
        (
            index,
            ppem,
            cbdt_dimensions(cbdt, index_table, glyph, depth)?,
        )
    };
    let ratio = size / f32::from(ppem);
    let scaled_w = (width as f32 * ratio) as u32;
    let scaled_h = (height as f32 * ratio) as u32;
    (ppem != 0
        && width > 0
        && height > 0
        && fits(width, height, budget)
        && fits(scaled_w, scaled_h, budget)
        && fits(scaled_w, height, budget))
    .then_some(index)
}

fn png_dimensions(png: &[u8]) -> Option<(u32, u32)> {
    Some((u32_at(png, 16)?, u32_at(png, 20)?))
}

fn sbix_offset(font: FontRef<'_>) -> Option<u32> {
    // Swash prefers sbix when the directory supplies a nonzero offset. It can
    // still select that table when its declared end lies past the font data.
    let directory = font.data.get(font.offset as usize..)?;
    let mut high = usize::from(u16_at(directory, 4)?);
    let mut low = 0;
    while low < high {
        let mid = (low + high) / 2;
        let record = directory.get(12 + mid * 16..)?.first_chunk::<16>()?;
        match b"sbix".as_slice().cmp(&record[..4]) {
            std::cmp::Ordering::Less => high = mid,
            std::cmp::Ordering::Greater => low = mid + 1,
            std::cmp::Ordering::Equal => {
                let start = u32_at(record, 8)?;
                start.checked_add(u32_at(record, 12)?)?;
                return Some(start);
            }
        }
    }
    None
}

fn u16_at(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_be_bytes(
        bytes.get(offset..)?.first_chunk().copied()?,
    ))
}

fn u32_at(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        bytes.get(offset..)?.first_chunk().copied()?,
    ))
}

/// Swash 0.2's `BestFit` uses the first covering strike at or above the requested
/// size, or the last covering strike if all are smaller. Pass the checked index back
/// to Swash so it decodes precisely the record read here.
fn select<T>(
    table: &[u8],
    stride: usize,
    size: f32,
    mut record: impl FnMut(&[u8]) -> Option<(u16, T)>,
) -> Option<(u32, u16, T)> {
    let mut best = None;
    let count = u32_at(table, 4)? as usize;
    for (i, entry) in table.get(8..)?.chunks_exact(stride).take(count).enumerate() {
        if let Some((ppem, data)) = record(entry) {
            best = Some((i as u32, ppem, data));
            if ppem >= size as u16 {
                break;
            }
        }
    }
    best
}

fn sbix_record(table: &[u8], base: usize, glyph: u16) -> Option<&[u8]> {
    let slot = base.checked_add(4 + usize::from(glyph) * 4)?;
    let start = u32_at(table, slot)?.checked_add(base as u32)? as usize;
    let end = u32_at(table, slot.checked_add(4)?)?.checked_add(base as u32)? as usize;
    table.get(start..end)
}

fn cblc_subtable<'a>(table: &'a [u8], strike: &[u8], glyph: u16) -> Option<(u16, &'a [u8])> {
    let start = u32_at(strike, 0)? as usize;
    let array = table.get(start..)?;
    for entry in array
        .as_chunks::<8>()
        .0
        .iter()
        .take(u32_at(strike, 8)? as usize)
    {
        let first = u16_at(entry, 0)?;
        if glyph < first {
            break;
        }
        if glyph <= u16_at(entry, 2)? {
            return Some((
                first,
                array.get(u32_at(entry, 4)? as usize..).unwrap_or(&[]),
            ));
        }
    }
    None
}

fn cbdt_dimensions(
    data: &[u8],
    (first, index): (u16, &[u8]),
    glyph: u16,
    depth: u8,
) -> Option<(u32, u32)> {
    let position = usize::from(glyph - first);
    let image_offset = u32_at(index, 4)?;
    let (offset, extent) = match u16_at(index, 0)? {
        1 => (u32_at(index, 8 + position * 4)?, None),
        2 => {
            index.get(12..20)?; // The strike's big metrics, also read by Swash.
            let size = u32_at(index, 8)?;
            (size.checked_mul(position as u32)?, Some(size as usize))
        }
        3 => (u32::from(u16_at(index, 8 + position * 2)?), None),
        4 => {
            let (start, end) = sparse_offset(index, glyph)?;
            (u32::from(start), Some(usize::from(end - start)))
        }
        _ => return None,
    };
    let record = data.get(image_offset.checked_add(offset)? as usize..)?;
    let record = record.get(..extent.unwrap_or(record.len()))?;
    match u16_at(index, 2)? as u8 {
        format @ (1 | 6) if depth == 32 => {
            let metrics = if format == 1 { 5 } else { 8 };
            let width = u32::from(*record.get(1)?);
            let height = u32::from(*record.first()?);
            let len = (width * height * 4) as usize;
            record.get(metrics..)?.get(..len)?;
            Some((width, height))
        }
        format @ (17..=19) => {
            let metrics = [5, 8, 0][usize::from(format - 17)];
            let len = u32_at(record, metrics)? as usize;
            png_dimensions(record.get(metrics + 4..)?.get(..len)?)
        }
        _ => None,
    }
}

fn sparse_offset(index: &[u8], glyph: u16) -> Option<(u16, u16)> {
    let count = u32_at(index, 8)? as usize;
    let pairs = index.get(12..)?.as_chunks::<4>().0;
    let records = pairs.get(..count)?;
    let target = records
        .binary_search_by_key(&glyph, |pair| u16::from_be_bytes([pair[0], pair[1]]))
        .ok()?;
    let expected = (
        u16_at(&pairs[target], 2)?,
        u16_at(pairs.get(target + 1)?, 2)?,
    );
    // The record array follows the count in the font. The pinned decoder starts
    // at the count itself. Only use a strike if that search reaches the same data.
    (swash_sparse_offset(index, glyph, count)? == expected).then_some(expected)
}

fn swash_sparse_offset(index: &[u8], glyph: u16, count: usize) -> Option<(u16, u16)> {
    let (mut lo, mut hi) = (0usize, count);
    while lo < hi {
        let mid = lo.checked_add(hi)? / 2;
        let pair = mid.checked_mul(4)?.checked_add(8)?;
        match glyph.cmp(&u16_at(index, pair)?) {
            std::cmp::Ordering::Less => hi = mid,
            std::cmp::Ordering::Greater => {
                // Swash 0.2.10 advances to mid + mid in this branch. A search which
                // repeats or skips past the glyph must not reach its decoder.
                let next = mid.checked_add(mid)?;
                if next <= lo {
                    return None;
                }
                lo = next;
            }
            std::cmp::Ordering::Equal => {
                let offset = u16_at(index, pair.checked_add(2)?)?;
                let end = u16_at(index, pair.checked_add(6)?)?;
                return (end > offset).then_some((offset, end));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use swash::scale::{ScaleContext, StrikeWith};

    fn font(tables: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
        let mut bytes = vec![0; 12 + tables.len() * 16];
        bytes[..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
        bytes[4..6].copy_from_slice(&(tables.len() as u16).to_be_bytes());
        for (i, &(tag, table)) in tables.iter().enumerate() {
            let at = 12 + i * 16;
            let start = bytes.len() as u32;
            bytes[at..at + 4].copy_from_slice(tag);
            bytes[at + 8..at + 12].copy_from_slice(&start.to_be_bytes());
            bytes[at + 12..at + 16].copy_from_slice(&(table.len() as u32).to_be_bytes());
            bytes.extend_from_slice(table);
        }
        bytes
    }

    fn pixel_png() -> Vec<u8> {
        crate::image::encode_png(&crate::image::Image::new(1, 1, vec![21, 76, 41, 255]).unwrap())
    }

    fn sbix_strike(ppem: u16, png: &[u8]) -> Vec<u8> {
        let mut strike = Vec::new();
        strike.extend_from_slice(&ppem.to_be_bytes());
        strike.extend_from_slice(&72u16.to_be_bytes());
        // Three glyphs plus the terminal offset occupy 20 bytes.
        for offset in [20, 20, 30, 38 + png.len() as u32] {
            strike.extend_from_slice(&offset.to_be_bytes());
        }
        strike.extend_from_slice(b"\0\0\0\0dupe\0\x02");
        strike.extend_from_slice(b"\0\0\0\0png ");
        strike.extend_from_slice(png);
        strike
    }

    #[test]
    fn swash_can_draw_a_duplicate_only_sbix_glyph_at_the_checked_strike() {
        let png = pixel_png();
        let strike = sbix_strike(16, &png);
        let mut sbix = [0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 12].to_vec();
        sbix.extend_from_slice(&strike);
        let bytes = font(&[(b"sbix", &sbix)]);
        let font = FontRef::from_index(&bytes, 0).unwrap();
        let checked = bitmap(font, 1, 16.0, 64).unwrap();
        let mut context = ScaleContext::new();
        let mut scaler = context.builder(font).size(16.0).build();
        let reference = scaler.scale_color_bitmap(1, StrikeWith::BestFit).unwrap();
        let image = scaler
            .scale_color_bitmap(1, StrikeWith::Index(checked))
            .unwrap();
        assert_eq!(image.data, reference.data);
        assert_eq!(image.data, [21, 76, 41, 255]);
    }

    #[test]
    fn an_unused_oversized_strike_does_not_veto_the_selected_sbix_glyph() {
        let png = pixel_png();
        let mut large = png.clone();
        large[16..20].copy_from_slice(&65_536u32.to_be_bytes());
        let fitting = sbix_strike(16, &png);
        let too_large = sbix_strike(24, &large);
        let mut sbix = [0, 1, 0, 0, 0, 0, 0, 2, 0, 0, 0, 16].to_vec();
        sbix.extend_from_slice(&(16 + fitting.len() as u32).to_be_bytes());
        sbix.extend_from_slice(&fitting);
        sbix.extend_from_slice(&too_large);
        let bytes = font(&[(b"sbix", &sbix)]);
        let font = FontRef::from_index(&bytes, 0).unwrap();
        assert_eq!(bitmap(font, 2, 16.0, 64), Some(0));
        assert_eq!(bitmap(font, 2, 17.0, 64), None);
    }

    fn cbdt_font(png: &[u8], sbix: Option<&[u8]>) -> Vec<u8> {
        let mut record = vec![1, 1, 0, 1, 1];
        record.extend_from_slice(&(png.len() as u32).to_be_bytes());
        record.extend_from_slice(png);
        let index = [0, 1, 0, 17, 0, 0, 0, 4, 0, 0, 0, 0];
        cbdt_fixture(&record, &index, (1, 1), 32, sbix)
    }

    fn cbdt_fixture(
        record: &[u8],
        index: &[u8],
        (first, last): (u16, u16),
        depth: u8,
        sbix: Option<&[u8]>,
    ) -> Vec<u8> {
        let mut cblc = vec![0; 64];
        cblc[0..4].copy_from_slice(&0x0003_0000u32.to_be_bytes());
        cblc[4..8].copy_from_slice(&1u32.to_be_bytes());
        cblc[8..12].copy_from_slice(&56u32.to_be_bytes());
        cblc[16..20].copy_from_slice(&1u32.to_be_bytes());
        for offset in [48, 56] {
            cblc[offset..offset + 2].copy_from_slice(&first.to_be_bytes());
            cblc[offset + 2..offset + 4].copy_from_slice(&last.to_be_bytes());
        }
        cblc[52..56].copy_from_slice(&[16, 16, depth, 1]);
        cblc[60..64].copy_from_slice(&8u32.to_be_bytes());
        cblc.extend_from_slice(index);
        let mut cbdt = vec![0, 3, 0, 0];
        cbdt.extend_from_slice(record);
        let mut tables = vec![(b"CBDT", cbdt.as_slice()), (b"CBLC", cblc.as_slice())];
        if let Some(sbix) = sbix {
            tables.push((b"sbix", sbix));
        }
        font(&tables)
    }

    #[test]
    fn a_sparse_cbdt_strike_must_reach_the_same_record_without_stalling() {
        let record = [1, 1, 0, 1, 1, 21, 76, 41, 255];
        // The decoder reads the zero high half of the count as glyph zero and
        // would keep searching at index zero. The standard record has glyph one.
        let stuck = [0, 4, 0, 1, 0, 0, 0, 4, 0, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 9];
        let bytes = cbdt_fixture(&record, &stuck, (1, 1), 32, None);
        assert!(bitmap(FontRef::from_index(&bytes, 0).unwrap(), 1, 16.0, 64).is_none());

        // With two records, the decoder starts at the first standard record.
        let agreeing = [
            0, 4, 0, 1, 0, 0, 0, 4, 0, 0, 0, 2, 0, 1, 0, 0, 0, 2, 0, 9, 0, 0, 0, 18,
        ];
        let records = record.repeat(2);
        let bytes = cbdt_fixture(&records, &agreeing, (1, 2), 32, None);
        assert_eq!(checked_and_original(&bytes, 1, 16.0), [21, 76, 41, 255]);
    }

    #[test]
    fn a_sparse_cbdt_record_is_refused_when_swash_would_decode_a_different_range() {
        // Both lookups find glyph zero. Swash uses 1..8 and the font says 8..17.
        let index = [0, 4, 0, 1, 0, 0, 0, 4, 0, 0, 0, 1, 0, 0, 0, 8, 0, 0, 0, 17];
        assert_eq!(swash_sparse_offset(&index, 0, 1), Some((1, 8)));
        let record = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 0, 1, 1, 21, 76, 41, 255];
        let bytes = cbdt_fixture(&record, &index, (0, 0), 32, None);
        assert!(bitmap(FontRef::from_index(&bytes, 0).unwrap(), 0, 16.0, 64).is_none());
    }

    #[test]
    fn byte_aligned_cbdt_colours_match_swash_before_and_after_resize() {
        for (format, metrics) in [(1, 5), (6, 8)] {
            let mut record = vec![0; metrics];
            record[..4].copy_from_slice(&[2, 2, 0, 2]);
            record.extend_from_slice(&[
                21, 76, 41, 255, 17, 63, 49, 240, 92, 31, 100, 233, 5, 71, 255, 255,
            ]);
            let index = [0, 1, 0, format, 0, 0, 0, 4, 0, 0, 0, 0];
            let bytes = cbdt_fixture(&record, &index, (1, 1), 32, None);
            assert_eq!(checked_and_original(&bytes, 1, 16.0), record[metrics..]);
            assert_eq!(checked_and_original(&bytes, 1, 32.0).len(), 64);
            let font = FontRef::from_index(&bytes, 0).unwrap();
            assert!(bitmap(font, 1, 32.0, 63).is_none());
            let short = cbdt_fixture(&record[..record.len() - 1], &index, (1, 1), 32, None);
            assert!(bitmap(FontRef::from_index(&short, 0).unwrap(), 1, 16.0, 64).is_none());
            let wrong_depth = cbdt_fixture(&record, &index, (1, 1), 8, None);
            assert!(bitmap(FontRef::from_index(&wrong_depth, 0).unwrap(), 1, 16.0, 64).is_none());
        }
    }

    fn checked_and_original(bytes: &[u8], glyph: u16, size: f32) -> Vec<u8> {
        let font = FontRef::from_index(bytes, 0).unwrap();
        let index = bitmap(font, glyph, size, 64).unwrap();
        let mut context = ScaleContext::new();
        let mut scaler = context.builder(font).size(size).build();
        let checked = scaler
            .scale_color_bitmap(glyph, StrikeWith::Index(index))
            .unwrap();
        let original = scaler
            .scale_color_bitmap(glyph, StrikeWith::BestFit)
            .unwrap();
        assert_eq!(checked.data, original.data);
        checked.data
    }

    #[test]
    fn cbdt_geometry_comes_from_the_png_even_when_the_metrics_disagree() {
        let mut png = pixel_png();
        let bytes = cbdt_font(&png, None);
        let font_ref = FontRef::from_index(&bytes, 0).unwrap();
        let index = bitmap(font_ref, 1, 16.0, 64).unwrap();
        let mut context = ScaleContext::new();
        let mut scaler = context.builder(font_ref).size(16.0).build();
        assert_eq!(
            scaler
                .scale_color_bitmap(1, StrikeWith::Index(index))
                .unwrap()
                .data,
            [21, 76, 41, 255]
        );
        png[16..20].copy_from_slice(&65_536u32.to_be_bytes());
        let bytes = cbdt_font(&png, None);
        assert!(bitmap(FontRef::from_index(&bytes, 0).unwrap(), 1, 16.0, 64).is_none());
    }

    #[test]
    fn a_truncated_sbix_directory_entry_cannot_select_an_unchecked_strike() {
        let png = pixel_png();
        let mut sbix = [0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 12].to_vec();
        sbix.extend_from_slice(&sbix_strike(16, &png));
        let mut bytes = cbdt_font(&png, Some(&sbix));
        bytes[56..60].copy_from_slice(&(sbix.len() as u32 + 1).to_be_bytes());
        let font = FontRef::from_index(&bytes, 0).unwrap();
        assert!(font.table(tag_from_bytes(b"sbix")).is_none());
        assert_eq!(font.color_strikes().len(), 1);
        assert_eq!(bitmap(font, 1, 16.0, 64), None);
    }
}
