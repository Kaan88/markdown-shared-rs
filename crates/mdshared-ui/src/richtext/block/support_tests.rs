//! What the tests of this module share: a `Gfx` over the repository's own test fonts, a style, and
//! the list of every caret stop of a block.

use super::{Affinity, BlockStyle, BlockText, Caret, InlineBox, RichBlock, RichLayouts, Span};
use crate::gfx::Gfx;
use mdshared_text::fixed_fonts;
use std::path::{Path, PathBuf};
use std::rc::Rc;

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../mdshared-text/testdata/fonts")
        .join(name)
}

/// A `Gfx` whose fonts are the three test files, the same on every system.
pub(super) fn gfx() -> Gfx {
    let files = [
        data("fixed-regular.ttf"),
        data("fixed-semibold.ttf"),
        data("fixed-symbol.ttf"),
    ];
    let paths: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    Gfx::with_fonts(&fixed_fonts(&paths).expect("the test fonts load"))
}

/// A 16 px block style with dark text and blue links.
pub(super) fn style() -> BlockStyle {
    BlockStyle::new(16.0, [10, 10, 10], [0, 0, 200])
}

/// `text` in `style()` shaped at `width` and scale 1 by a cache of its own.
pub(super) fn shaped(gfx: &mut Gfx, text: &str, width: f32) -> Rc<RichBlock> {
    RichLayouts::new().layout(gfx, 1, 1, width, 1.0, &BlockText::new(text, style()))
}

/// Every caret stop of `block`: both edges of every cell of every line, with the line it is on.
pub(super) fn stops(block: &RichBlock) -> Vec<(usize, Caret)> {
    let mut out = Vec::new();
    for (k, cells) in block.cells.iter().enumerate() {
        for (stop, _) in cells.stops() {
            out.push((
                k,
                Caret {
                    offset: stop.byte,
                    affinity: Affinity::of(stop.affinity),
                },
            ));
        }
    }
    out
}

/// Whether two coordinates are the same place, to a fiftieth of a pixel.
pub(super) fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.02
}

/// `text` shaped through `layouts` as block 1 at `width` and scale 1, with these spans and boxes.
pub(super) fn styled(
    gfx: &mut Gfx,
    text: &str,
    spans: &[Span],
    boxes: &[InlineBox],
    width: f32,
) -> Rc<RichBlock> {
    let t = BlockText::new(text, style()).spans(spans).boxes(boxes);
    RichLayouts::new().layout(gfx, 1, 1, width, 1.0, &t)
}

/// Checks, for every stop of `block` a caret can stand at (not the one after a line break, which
/// is the next line's), that hitting the middle of its own rectangle gives a caret at the same
/// place (the same x on the same line: the two sides of a box or of a change of style can differ
/// in height); and with `same_offset`, the same offset. Several stops of mixed-direction text can
/// share one place, so the place is the claim and the offset is asked only of text in one
/// direction.
pub(super) fn every_stop_round_trips(block: &RichBlock, same_offset: bool) {
    for (k, c) in stops(block) {
        if c.offset > block.lines()[k].content_end {
            continue;
        }
        let r = block.caret_rect(c);
        let hit = block.hit_test(r.x, r.y + r.h / 2.0);
        let back = block.caret_rect(hit);
        assert!(
            near(back.x, r.x) && block.line_of(hit) == block.line_of(c),
            "stop {c:?} on line {k} is at {r:?}; hitting it gave {hit:?}, which is at {back:?}"
        );
        if same_offset {
            assert_eq!(hit.offset, c.offset, "stop {c:?} on line {k}");
        }
    }
}

/// The offsets of `text` that are character boundaries, 0 to its length.
pub(super) fn boundaries(text: &str) -> Vec<usize> {
    (0..=text.len())
        .filter(|&i| text.is_char_boundary(i))
        .collect()
}
