//! A paragraph with more styled runs than the text layout can hold styles for (parley panics
//! past 65,535 of them): it is drawn, the runs past the limit in the paragraph's own style.

use mdshared_md_render::{DocumentRenderer, LIGHT, Options};

fn draws(source: &str) -> bool {
    let doc = mdshared_md_core::parse(source);
    let options = Options {
        width: 300.0,
        scale: 1.0,
        theme: LIGHT,
        max_height: None,
        base_dir: None,
    };
    let mut renderer = DocumentRenderer::new();
    let frame = renderer.view_frame_sized(&doc, &options, 0.0, (120, 40));
    !frame.bitmap.pixels.is_empty()
}

#[test]
fn a_paragraph_of_a_hundred_thousand_styled_runs_is_drawn() {
    for (run, count) in [
        ("*a* ", 65_536),
        ("*a* ", 100_000),
        ("`a` ", 70_000),
        ("[a](b) ", 70_000),
        ("*a*\n", 70_000),
        ("**a** \u{2764}\u{FE0F} ", 40_000),
    ] {
        assert!(draws(&run.repeat(count)), "{run:?} x {count}");
    }
}
