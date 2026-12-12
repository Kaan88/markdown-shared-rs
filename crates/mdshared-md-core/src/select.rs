//! What a double or a triple click selects on the page: a word, or the innermost block. Offsets
//! are into `Document::text`; mdview's page and the preview pane of an editor share them.

use crate::model::Document;

/// The word (or run of spaces, or single punctuation mark) at `offset`, within its block.
pub fn word_range(doc: &Document, offset: u32) -> (u32, u32) {
    click_range(doc, offset, 2, None)
}

/// The innermost block at `offset`, trailing whitespace left out.
pub fn block_range(doc: &Document, offset: u32) -> (u32, u32) {
    click_range(doc, offset, 3, None)
}

/// The caret, word, or block text selected by a single, double, or triple click.
/// Pass the block that owns a picture to keep word and block selection inside it when its
/// offset also belongs to another block. With no block supplied, the text offset finds the
/// block as in [`word_range`] and [`block_range`].
pub fn click_range(doc: &Document, offset: u32, clicks: u32, block: Option<u32>) -> (u32, u32) {
    if clicks <= 1 {
        return (offset, offset);
    }
    let (lo, hi) = block_bounds(doc, offset, block);
    if clicks == 2 {
        let offset = if block.is_some() {
            offset.clamp(lo as u32, hi as u32)
        } else {
            offset
        };
        return word_between(&doc.text, offset, lo, hi);
    }
    let trimmed = doc.text.get(lo..hi).map_or(0, |s| s.trim_end().len());
    (lo as u32, (lo + trimmed) as u32)
}

fn word_between(text: &str, offset: u32, lo: usize, hi: usize) -> (u32, u32) {
    let mut pos = (offset as usize).clamp(lo, hi);
    while !text.is_char_boundary(pos) {
        pos -= 1;
    }
    let class = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            0
        } else if c.is_whitespace() {
            1
        } else {
            2
        }
    };
    // At the end of a line, the character before the caret is the one meant.
    let c = match text[pos..hi].chars().next() {
        Some(c) => c,
        None => match text[lo..pos].chars().next_back() {
            Some(c) => {
                pos -= c.len_utf8();
                c
            }
            None => return (offset, offset),
        },
    };
    let kind = class(c);
    if kind == 2 {
        return (pos as u32, (pos + c.len_utf8()) as u32);
    }
    let start = text[lo..pos]
        .char_indices()
        .rev()
        .take_while(|&(_, ch)| class(ch) == kind)
        .last()
        .map_or(pos, |(i, _)| lo + i);
    let end = text[pos..hi]
        .char_indices()
        .find(|&(_, ch)| class(ch) != kind)
        .map_or(hi, |(i, _)| pos + i);
    (start as u32, end as u32)
}

/// The byte range of the given block, the block at the offset, or the whole text.
fn block_bounds(doc: &Document, offset: u32, block: Option<u32>) -> (usize, usize) {
    let len = doc.text.len();
    let block = block
        .or_else(|| doc.block_at(offset))
        .or_else(|| offset.checked_sub(1).and_then(|o| doc.block_at(o)));
    let (lo, hi) = block
        .and_then(|b| doc.blocks.get(b as usize))
        .map_or((0, len), |b| (b.text.start as usize, b.text.end as usize));
    let hi = hi.min(len);
    let lo = lo.min(hi);
    let lo = (0..=lo)
        .rev()
        .find(|&i| doc.text.is_char_boundary(i))
        .unwrap_or(0);
    let hi = (hi..=len)
        .find(|&i| doc.text.is_char_boundary(i))
        .unwrap_or(len);
    (lo, hi)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_block_can_share_an_offset_with_the_following_word() {
        let doc = crate::parse("![shot](shot.png)\n\nFollowing words.\n");
        let offset = doc.text.find("Following").unwrap() as u32;
        assert_eq!(doc.blocks[0].text.start, offset);
        assert_eq!(doc.blocks[0].text.end, offset);
        assert_eq!(word_range(&doc, offset), (offset, offset + 9));
        assert_eq!(block_range(&doc, offset), (offset, offset + 16));
        for clicks in [1, 2, 3] {
            assert_eq!(click_range(&doc, offset, clicks, Some(0)), (offset, offset));
        }
    }
}
