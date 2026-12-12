use super::*;

#[test]
fn renders_the_showcase_at_both_themes_and_scales() {
    let doc = fixture("showcase.md");
    for (scale, theme) in [(1.0, LIGHT), (1.5, DARK)] {
        let rendered = render(
            &doc,
            &Options {
                width: 780.0,
                scale,
                theme,
                max_height: None,
                base_dir: None,
            },
        );
        assert!(rendered.bitmap.width >= 780, "{scale}");
        assert!(rendered.bitmap.height > 1000, "{scale}");
        assert!(rendered.content_height > 1000.0, "{scale}");
        assert!(!rendered.blocks.is_empty(), "{scale}");
        // The figure is the theme's background, not black or transparent.
        assert_eq!(
            background(&rendered, theme),
            (theme.bg[2], theme.bg[1], theme.bg[0]),
            "{scale}"
        );
    }
}

#[test]
fn a_table_cell_draws_its_inline_image() {
    // `cell_inline` rebuilds a cell from its leaves; it used to drop their image boxes, which
    // blanked math and images inside table cells.
    let dir = temp_dir("table-image");
    std::fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/md/assets/badge.png"),
        dir.join("badge.png"),
    )
    .unwrap();
    let doc = mdshared_md_core::parse("| Header |\n|---|\n| ![badge](badge.png) |\n");
    let rendered = render(
        &doc,
        &Options {
            width: 780.0,
            scale: 1.0,
            theme: LIGHT,
            max_height: None,
            base_dir: Some(dir.clone()),
        },
    );
    let blue = rendered
        .bitmap
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        // The frame is BGRA.
        .filter(|p| p[0] > 140 && p[2] < 40 && p[1] > 80)
        .count();
    assert!(blue > 1000, "badge pixels in the table: {blue}");
}

#[test]
fn a_checked_task_box_draws_in_the_accent_colour() {
    let doc = mdshared_md_core::parse("- [x] done\n- [ ] open\n");
    let rendered = render(&doc, &Options::light());
    let accent = LIGHT.accent;
    let drawn = rendered
        .bitmap
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .any(|p| p[0] == accent[2] && p[1] == accent[1] && p[2] == accent[0]);
    assert!(drawn, "the checked box is filled with the accent colour");
}

#[test]
fn max_height_clips_the_bitmap() {
    let mut src = String::new();
    for i in 0..200 {
        src.push_str(&format!("paragraph {i}\n\n"));
    }
    let doc = mdshared_md_core::parse(&src);
    let full = render(&doc, &Options::light());
    assert!(full.content_height > 500.0, "the page really was longer");
    let rendered = render(
        &doc,
        &Options {
            width: 780.0,
            scale: 1.0,
            theme: LIGHT,
            max_height: Some(200.0),
            base_dir: None,
        },
    );
    assert!(
        rendered.bitmap.height <= 230,
        "{} px",
        rendered.bitmap.height
    );
    assert!(rendered.content_height <= 230.0);
}

#[test]
fn an_empty_document_is_just_background() {
    let doc = mdshared_md_core::parse("");
    let rendered = render(&doc, &Options::default());
    assert!(rendered.blocks.is_empty());
    assert!(rendered.bitmap.height > 0);
    assert!(
        rendered
            .bitmap
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| p[0] == LIGHT.bg[2] && p[1] == LIGHT.bg[1] && p[2] == LIGHT.bg[0])
    );
}

fn write_red_png(path: &std::path::Path) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), 64, 64);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    let mut data = Vec::with_capacity(64 * 64 * 4);
    for _ in 0..64 * 64 {
        data.extend_from_slice(&[220, 30, 30, 255]);
    }
    writer.write_image_data(&data).unwrap();
}

/// A red picture of any size, so a test can say what the renderer drew of a big screenshot.
fn write_red_png_of(path: &std::path::Path, width: u32, height: u32) {
    write_picture(path, width, height, [220, 30, 30, 255]);
}

fn write_picture(path: &std::path::Path, width: u32, height: u32, rgba: [u8; 4]) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    let mut data = Vec::with_capacity(width as usize * height as usize * 4);
    for _ in 0..width * height {
        data.extend_from_slice(&rgba);
    }
    writer.write_image_data(&data).unwrap();
}

/// The bounding box of the red picture on a page, in device px, as
/// `(first column, last column, first row, last row)`.
fn red_box(bitmap: &mdshared_md_render::Bitmap) -> (u32, u32, u32, u32) {
    let mut span = (u32::MAX, 0, u32::MAX, 0);
    for (i, p) in bitmap.pixels.as_chunks::<4>().0.iter().enumerate() {
        if p[2] > 180 && p[0] < 80 && p[1] < 80 {
            let (x, y) = ((i as u32) % bitmap.width, (i as u32) / bitmap.width);
            span = (span.0.min(x), span.1.max(x), span.2.min(y), span.3.max(y));
        }
    }
    assert!(span.0 != u32::MAX, "no red picture on the page");
    span
}

fn columns(box_: (u32, u32, u32, u32)) -> u32 {
    box_.1 - box_.0 + 1
}

#[test]
fn an_html_image_honours_its_width_and_height() {
    let dir = temp_dir("image-attrs");
    write_red_png(&dir.join("red.png"));
    let red_pixels = |markdown: &str| {
        let doc = mdshared_md_core::parse(markdown);
        let options = Options {
            width: 400.0,
            scale: 1.0,
            theme: LIGHT,
            max_height: None,
            base_dir: Some(dir.clone()),
        };
        let mut renderer = DocumentRenderer::new();
        renderer.layout(&doc, &options);
        let view = renderer.view(&doc, &options, 0.0, 400.0);
        view.bitmap
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[2] > 180 && p[0] < 80 && p[1] < 80)
            .count() as f32
    };
    let natural = red_pixels("<img src=\"red.png\">\n");
    let half = red_pixels("<img src=\"red.png\" width=\"32\">\n");
    let wide = red_pixels("<img src=\"red.png\" width=\"128\" height=\"32\">\n");
    let huge = red_pixels("<img src=\"red.png\" width=\"5000\">\n");
    assert!(natural > 3500.0, "natural {natural}");
    assert!(
        (half / natural - 0.25).abs() < 0.05,
        "half {half} vs {natural}"
    );
    assert!(
        (wide / natural - 1.0).abs() < 0.1,
        "128x32 is as big as 64x64: {wide}"
    );
    // Clamped to the content width (about 400 minus margins), aspect kept, so far under 5000^2.
    assert!(huge > natural * 10.0 && huge < 400.0 * 400.0, "huge {huge}");
}

#[test]
fn a_picture_uses_the_source_for_the_colour_scheme() {
    let dir = temp_dir("picture");
    write_red_png(&dir.join("red.png"));
    let md = "<picture>\n<source media=\"(prefers-color-scheme: dark)\" srcset=\"red.png\">\n<img src=\"missing.png\" alt=\"x\">\n</picture>\n";
    let doc = mdshared_md_core::parse(md);
    let red = |theme| {
        let options = Options {
            width: 400.0,
            scale: 1.0,
            theme,
            max_height: None,
            base_dir: Some(dir.clone()),
        };
        let mut renderer = DocumentRenderer::new();
        renderer.layout(&doc, &options);
        let view = renderer.view(&doc, &options, 0.0, 300.0);
        view.bitmap
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[2] > 180 && p[0] < 80 && p[1] < 80)
            .count()
    };
    assert!(
        red(mdshared_md_render::DARK) > 1000,
        "dark theme should draw the dark source"
    );
    assert_eq!(
        red(LIGHT),
        0,
        "light theme falls back to the missing default"
    );
}

#[test]
fn table_spans_lay_out_and_hostile_spans_are_clamped() {
    let height = |markdown: &str| {
        let doc = mdshared_md_core::parse(markdown);
        let options = Options {
            width: 500.0,
            scale: 1.0,
            theme: LIGHT,
            max_height: None,
            base_dir: None,
        };
        let mut renderer = DocumentRenderer::new();
        renderer.layout(&doc, &options);
        let slice = renderer.view(&doc, &options, 0.0, 600.0);
        slice.total_height
    };
    let plain = height("<table><tr><td>a</td><td>b</td></tr><tr><td>c</td><td>d</td></tr></table>");
    let colspan = height(
        "<table><tr><td colspan=\"2\">a wide cell</td></tr><tr><td>c</td><td>d</td></tr></table>",
    );
    assert_eq!(plain, colspan, "a colspan row is as tall as a plain one");
    // A tall cell spanning two short rows makes them taller than the unspanned table.
    let tall = "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen";
    let narrow = height(&format!(
        "<table><tr><td rowspan=\"2\" width=\"10%\">{tall}</td><td>b</td></tr><tr><td>d</td></tr></table>"
    ));
    assert!(
        narrow > plain,
        "rowspan grows the rows it covers: {narrow} vs {plain}"
    );
    // Hostile values neither hang nor panic.
    let hostile = height(
        "<table><tr><td colspan=\"1000\" rowspan=\"65534\">x</td><td>y</td></tr><tr><td>z</td></tr></table>",
    );
    assert!(hostile > 0.0);
}

#[test]
fn a_png_on_disk_is_drawn_inline() {
    let dir = temp_dir("image-drawn");
    let path = dir.join("red.png");
    write_red_png(&path);
    let doc = mdshared_md_core::parse("![red](red.png)\n");
    let rendered = render(
        &doc,
        &Options {
            width: 400.0,
            scale: 1.0,
            theme: LIGHT,
            max_height: None,
            base_dir: Some(dir),
        },
    );
    let red = rendered
        .bitmap
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[2] > 180 && p[0] < 80 && p[1] < 80)
        .count();
    assert!(red > 1000, "red pixels: {red}");
    assert!(
        rendered.content_height > 60.0,
        "the image should take vertical space, content height {}",
        rendered.content_height
    );
}

#[test]
fn a_cached_frame_still_draws_its_images() {
    let dir = temp_dir("image-cached");
    let path = dir.join("red.png");
    write_red_png(&path);
    let doc = mdshared_md_core::parse("![red](red.png)\n");
    let options = Options {
        width: 400.0,
        scale: 1.0,
        theme: LIGHT,
        max_height: None,
        base_dir: Some(dir),
    };
    let mut renderer = DocumentRenderer::new();
    renderer.layout(&doc, &options);
    let first = renderer.view(&doc, &options, 0.0, 300.0);
    // The second frame reuses the cached block paints, which must still find the decoded image.
    let second = renderer.view(&doc, &options, 0.0, 300.0);
    let red = |pixels: &[u8]| {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[2] > 180 && p[0] < 80 && p[1] < 80)
            .count()
    };
    assert!(red(&first.bitmap.pixels) > 1000, "first frame has no image");
    assert!(
        red(&second.bitmap.pixels) > 1000,
        "cached frame lost the image"
    );
    assert_eq!(second.bitmap.pixels, first.bitmap.pixels);
}

#[test]
fn a_shifted_frame_matches_a_fresh_view() {
    let dir = temp_dir("frame-shift");
    let path = dir.join("red.png");
    write_red_png(&path);
    let doc = mdshared_md_core::parse(
        "# Title\n\n![red](red.png)\n\nText under the image.\n\n## Next\n\nMore text here.\n",
    );
    let options = Options {
        width: 420.0,
        scale: 1.0,
        theme: LIGHT,
        max_height: None,
        base_dir: Some(dir),
    };
    let mut renderer = DocumentRenderer::new();
    renderer.layout(&doc, &options);
    renderer.view_frame(&doc, &options, 0.0, 200.0);
    // Small steps reuse the shifted frame; the long jumps force a full repaint.
    for top in [37.0, 5.0, 300.0, 120.0, 0.0] {
        renderer.view_frame(&doc, &options, top, 200.0);
        let frame = renderer.frame().expect("frame");
        let fresh = render_slice(&doc, &options, frame.top, 200.0);
        assert_eq!(frame.bitmap.pixels, fresh.bitmap.pixels, "top {top}");
    }
}

#[test]
fn a_scrolling_frame_reports_the_band_and_shift() {
    let doc = fixture("showcase.md");
    let options = Options {
        width: 520.0,
        scale: 1.0,
        theme: LIGHT,
        max_height: None,
        base_dir: None,
    };
    let rows = 200.0;
    let mut renderer = DocumentRenderer::new();
    renderer.layout(&doc, &options);
    // The first frame is whole: a caller with no previous frame has nothing to reuse.
    let frame = renderer.view_frame(&doc, &options, 0.0, rows);
    assert_eq!(frame.band, None);
    assert_eq!(frame.shift, 0);
    let mut last = frame.bitmap.pixels.clone();
    let stride = frame.bitmap.width as usize * 4;
    let count = frame.bitmap.height as usize;
    for top in [40.0, 75.0, 30.0, 0.0, 120.0] {
        let frame = renderer.view_frame(&doc, &options, top, rows);
        let (shift, band) = (
            frame.shift,
            frame.band.expect("a small step keeps the frame"),
        );
        let (first, height) = (band.0 as usize, band.1 as usize);
        assert_ne!(shift, 0, "top {top} moved without saying so");
        assert!(
            first + height <= count,
            "top {top}: band {band:?} off the frame"
        );
        // What a window does with the band: move its copy of the previous frame, paste the band.
        let mut rebuilt = last.clone();
        let moved = shift.unsigned_abs() as usize;
        if shift > 0 {
            rebuilt.copy_within(moved * stride.., 0);
        } else {
            rebuilt.copy_within(0..(count - moved) * stride, moved * stride);
        }
        let start = first * stride;
        let end = start + height * stride;
        rebuilt[start..end].copy_from_slice(&frame.bitmap.pixels[start..end]);
        assert_eq!(rebuilt, frame.bitmap.pixels, "top {top}");
        last = frame.bitmap.pixels.clone();
    }
    // A jump of a whole viewport cannot be shifted, so it is reported as a whole frame.
    let frame = renderer.view_frame(&doc, &options, 900.0, rows);
    assert_eq!(frame.band, None);
    assert_eq!(frame.shift, 0);
    // The same view twice changed nothing, which an empty band says.
    let top = frame.top;
    let frame = renderer.view_frame(&doc, &options, top, rows);
    assert_eq!(frame.band, Some((0, 0)));
    assert_eq!(frame.shift, 0);
}

#[test]
fn a_slice_matches_the_same_rows_of_the_full_page() {
    let doc = fixture("showcase.md");
    let options = Options {
        width: 780.0,
        scale: 1.0,
        theme: LIGHT,
        max_height: None,
        base_dir: None,
    };
    let full = render(&doc, &options);
    assert!(full.bitmap.height > 700, "{}", full.bitmap.height);
    // Exercise the order that failed in CI: the source-hit test asks for the engine
    // after the whole-page render but before the slice. Fixture setup must already
    // have made that decision, so this call cannot change what the slice draws.
    engine_available();
    let slice = render_slice(&doc, &options, 200.0, 300.0);
    assert_eq!(slice.bitmap.width, full.bitmap.width);
    assert_eq!(slice.bitmap.height, 300);
    assert_eq!(slice.top, 200.0);
    assert!(
        (slice.total_height - full.content_height).abs() < 1.0,
        "{} vs {}",
        slice.total_height,
        full.content_height
    );
    let width = full.bitmap.width as usize;
    for row in 0..300usize {
        let full_start = (200 + row) * width * 4;
        let slice_start = row * width * 4;
        assert_eq!(
            &full.bitmap.pixels[full_start..full_start + width * 4],
            &slice.bitmap.pixels[slice_start..slice_start + width * 4],
            "row {row}"
        );
    }
}

#[test]
fn cached_scroll_frames_match_a_fresh_slice() {
    let doc = fixture("showcase.md");
    let options = Options {
        width: 780.0,
        scale: 1.0,
        theme: LIGHT,
        max_height: None,
        base_dir: None,
    };
    let mut renderer = DocumentRenderer::new();
    renderer.layout(&doc, &options);
    renderer.view(&doc, &options, 100.0, 300.0);
    let second = renderer.view(&doc, &options, 400.0, 300.0);
    let fresh = render_slice(&doc, &options, 400.0, 300.0);
    assert_eq!(second.bitmap.pixels, fresh.bitmap.pixels);
}

/// A page at 780 logical px gives a content column of 700 and a first-level list item's text
/// 674, so a 1600 x 900 screenshot under a bullet draws 674 wide today and 400 under the cap.
#[test]
fn a_picture_in_a_list_item_draws_at_400_when_the_cap_is_on() {
    let dir = temp_dir("list-picture-cap");
    write_red_png_of(&dir.join("shot.png"), 1600, 900);
    let doc = mdshared_md_core::parse("- hello\n\n  ![shot](shot.png)\n");
    let options = Options {
        width: 780.0,
        scale: 1.0,
        theme: LIGHT,
        max_height: None,
        base_dir: Some(dir),
    };
    let whole = render(&doc, &options);
    let whole_columns = columns(red_box(&whole.bitmap));
    assert!(
        whole_columns > 500,
        "without the cap the item's text column draws it wide: {whole_columns}"
    );
    let mut renderer = DocumentRenderer::new();
    renderer.set_list_picture_cap(true);
    let capped = renderer.page(&doc, &options);
    let box_ = red_box(&capped.bitmap);
    let drawn = columns(box_);
    assert!(
        (398..=402).contains(&drawn),
        "capped at 400 logical px, drew {drawn}"
    );
    let tall = box_.3 - box_.2 + 1;
    assert!(
        (223..=227).contains(&tall),
        "the aspect is kept, 16:9 at 400 wide is 225 tall, drew {tall}"
    );
    assert!(
        drawn < whole_columns,
        "the cap did draw it smaller: {drawn} against {whole_columns}"
    );
}

/// 64 px is under the cap and under the column, so the option must not move a pixel.
#[test]
fn a_picture_in_a_list_item_smaller_than_the_cap_is_unchanged() {
    let dir = temp_dir("list-picture-small");
    write_red_png(&dir.join("badge.png"));
    let doc = mdshared_md_core::parse("- hello\n\n  ![badge](badge.png)\n");
    let options = Options {
        width: 780.0,
        scale: 1.0,
        theme: LIGHT,
        max_height: None,
        base_dir: Some(dir),
    };
    let off = render(&doc, &options);
    let mut renderer = DocumentRenderer::new();
    renderer.set_list_picture_cap(true);
    let on = renderer.page(&doc, &options);
    assert_eq!(on.bitmap.pixels, off.bitmap.pixels);
}

/// At 520 logical px the content column is 440: one level of indent leaves 414, so the cap
/// binds there; two leave 388, under the cap, so the deeper picture draws as it always did.
#[test]
fn a_nested_picture_takes_the_smaller_of_its_item_width_and_the_cap() {
    let dir = temp_dir("list-picture-nested");
    write_red_png_of(&dir.join("shot.png"), 1600, 900);
    let shallow = mdshared_md_core::parse("- a\n\n  ![shot](shot.png)\n");
    let deep = mdshared_md_core::parse("- a\n\n  - b\n\n    ![shot](shot.png)\n");
    let options = Options {
        width: 520.0,
        scale: 1.0,
        theme: LIGHT,
        max_height: None,
        base_dir: Some(dir),
    };
    let mut renderer = DocumentRenderer::new();
    renderer.set_list_picture_cap(true);
    let capped = columns(red_box(&renderer.page(&shallow, &options).bitmap));
    assert!(
        (398..=402).contains(&capped),
        "one level in, min(414, 400) draws {capped}"
    );
    let deep_capped = renderer.page(&deep, &options);
    let deep_off = render(&deep, &options);
    assert_eq!(
        deep_capped.bitmap.pixels, deep_off.bitmap.pixels,
        "two levels in, 388 is under the cap and the page draws as before"
    );
    let deep_columns = columns(red_box(&deep_capped.bitmap));
    assert!(
        (386..=390).contains(&deep_columns),
        "two levels in the item's own width binds: {deep_columns}"
    );
}

/// The cap is about list items: a picture of its own paragraph, whatever the option, draws
/// the same page, and in a mixed page only the item's block gets shorter.
#[test]
fn a_top_level_picture_is_unchanged_by_the_cap() {
    let dir = temp_dir("list-picture-top");
    write_red_png_of(&dir.join("shot.png"), 1600, 900);
    let doc = mdshared_md_core::parse("![shot](shot.png)\n\n- hello\n\n  ![shot](shot.png)\n");
    let options = Options {
        width: 780.0,
        scale: 1.0,
        theme: LIGHT,
        max_height: None,
        base_dir: Some(dir),
    };
    let off = render(&doc, &options);
    let mut renderer = DocumentRenderer::new();
    renderer.set_list_picture_cap(true);
    let on = renderer.page(&doc, &options);
    assert_eq!(
        on.blocks[0].height, off.blocks[0].height,
        "the top-level picture's block is as tall as before"
    );
    let picture_off = columns(red_box(&off.bitmap));
    assert!(
        picture_off > 600,
        "the top-level picture is as wide as the column: {picture_off}"
    );
    assert!(
        on.blocks[1].height < off.blocks[1].height,
        "only the list item's block got shorter: {} against {}",
        on.blocks[1].height,
        off.blocks[1].height
    );
}

/// Every caller that does not turn the cap on draws what it drew: the one-shot `render`, a
/// fresh renderer's `page`, one told `false` in so many words, and one that toggled on and
/// back off again.
#[test]
fn the_cap_off_draws_exactly_as_before() {
    let dir = temp_dir("list-picture-off");
    write_red_png_of(&dir.join("shot.png"), 1600, 900);
    let doc = mdshared_md_core::parse(
        "![shot](shot.png)\n\n- [x] shot under a task\n\n  ![shot](shot.png)\n\n  - nested\n\n    ![shot](shot.png)\n",
    );
    let options = Options {
        width: 640.0,
        scale: 1.0,
        theme: LIGHT,
        max_height: None,
        base_dir: Some(dir),
    };
    let before = render(&doc, &options).bitmap.pixels;
    let fresh = DocumentRenderer::new().page(&doc, &options).bitmap.pixels;
    assert_eq!(fresh, before, "a fresh renderer without the option");
    let mut told_off = DocumentRenderer::new();
    told_off.set_list_picture_cap(false);
    assert_eq!(
        told_off.page(&doc, &options).bitmap.pixels,
        before,
        "the option set to false in so many words"
    );
    let mut toggled = DocumentRenderer::new();
    toggled.set_list_picture_cap(true);
    toggled.set_list_picture_cap(false);
    assert_eq!(
        toggled.page(&doc, &options).bitmap.pixels,
        before,
        "on and off again"
    );
}

/// A sheet for a person: a screenshot under a bullet, nested and not, beside one at the top
/// level, with the cap on, in both themes at scales 1 and 1.5, under `target/specimen/`.
#[test]
#[ignore]
fn list_pictures_sheet() {
    let dir = temp_dir("list-picture-sheet");
    write_red_png_of(&dir.join("shot.png"), 1600, 900);
    let doc = mdshared_md_core::parse(
        "# Screenshots under bullets\n\n![shot](shot.png)\n\nTop level, unchanged.\n\n- hello\n\n  ![shot](shot.png)\n\n  Capped at 400.\n\n  - nested\n\n    ![shot](shot.png)\n\n    Also capped, 24 px narrower than its parent's item.\n",
    );
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/specimen")
        .join(format!("list-pictures-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    for (name, theme, scale) in [
        ("light@1.0", LIGHT, 1.0),
        ("light@1.5", LIGHT, 1.5),
        ("dark@1.0", DARK, 1.0),
        ("dark@1.5", DARK, 1.5),
    ] {
        let mut renderer = DocumentRenderer::new();
        renderer.set_list_picture_cap(true);
        let rendered = renderer.page(
            &doc,
            &Options {
                width: 780.0,
                scale,
                theme,
                max_height: None,
                base_dir: Some(dir.clone()),
            },
        );
        let out = root.join(format!("{name}.png"));
        rendered.bitmap.write_png(&out).unwrap();
        eprintln!("specimen: {}", out.display());
    }
}

/// A click on the capped picture under a bullet names it, says the cap drew it small, and the
/// id gives the picture whole: 1600 x 900, whatever the page drew.
#[test]
fn a_click_on_a_capped_picture_names_it_and_gives_it_whole() {
    let dir = temp_dir("list-picture-hit");
    write_red_png_of(&dir.join("shot.png"), 1600, 900);
    let doc = mdshared_md_core::parse("- hello\n\n  ![shot](shot.png)\n");
    let options = Options {
        width: 780.0,
        scale: 1.0,
        theme: LIGHT,
        max_height: None,
        base_dir: Some(dir),
    };
    let mut renderer = DocumentRenderer::new();
    renderer.set_list_picture_cap(true);
    renderer.layout_exact(&doc, &options);
    let total = renderer.page_layout().unwrap().total_height();
    let view = renderer.view(&doc, &options, 0.0, total);
    let box_ = red_box(&view.bitmap);
    let hit = renderer
        .hit_test(
            &doc,
            &options,
            (box_.0 + box_.1) as f32 / 2.0,
            (box_.2 + box_.3) as f32 / 2.0,
        )
        .expect("a click on the picture");
    let image = hit.image.expect("the click names the picture");
    assert!(image.capped, "the cap drew it small, and the hit says so");
    let whole = renderer.image_pixels(image.id).expect("the picture whole");
    assert_eq!((whole.width, whole.height), (1600, 900));
}

#[test]
fn a_list_item_with_only_a_picture_can_be_hit_without_a_text_line() {
    let dir = temp_dir("image-only-list-item-hit");
    write_red_png_of(&dir.join("wide.png"), 800, 200);
    let doc = mdshared_md_core::parse("Intro\n\n- ![Shot](wide.png)\n");
    let options = Options {
        base_dir: Some(dir),
        ..Options::light()
    };
    let picture = doc
        .spans
        .iter()
        .find(|s| matches!(s.kind, mdshared_md_core::model::SpanKind::Image(_)))
        .unwrap();
    assert!(picture.start > 0);
    let mut renderer = DocumentRenderer::new();
    renderer.set_list_picture_cap(true);
    renderer.layout_exact(&doc, &options);
    let total = renderer.page_layout().unwrap().total_height();
    let view = renderer.view(&doc, &options, 0.0, total);
    let (left, right, top, bottom) = red_box(&view.bitmap);
    let y = (top + bottom) as f32 / 2.0;
    let hit = renderer
        .hit_test(&doc, &options, (left + right) as f32 / 2.0, y)
        .expect("a hit on the picture-only list item");
    assert_eq!(hit.offset, picture.start);
    assert!(!hit.on_text);
    assert_eq!(hit.link, None);
    let image = hit.image.expect("the hit names the picture");
    assert!(image.capped);
    let whole = renderer.image_pixels(image.id).unwrap();
    assert_eq!((whole.width, whole.height), (800, 200));
    assert!(
        renderer
            .hit_test(&doc, &options, right as f32 + 4.0, y)
            .is_none()
    );
}

#[test]
fn adjacent_inline_pictures_at_one_offset_each_report_their_own_link() {
    let dir = temp_dir("inline-picture-links");
    write_red_png(&dir.join("badge.png"));
    let options = Options {
        base_dir: Some(dir),
        ..Options::light()
    };
    let first = Some("https://example.com/first");
    let last = Some("https://example.com/last");
    for (before, after, links) in [
        ("Before", "after", [first, None, last]),
        ("לפני", "אחרי", [last, None, first]),
    ] {
        let doc = mdshared_md_core::parse(&format!(
            "{before} [![first](badge.png)](https://example.com/first)![plain](badge.png)[![last](badge.png)](https://example.com/last) {after}\n",
        ));
        let mut pictures = doc
            .spans
            .iter()
            .filter(|s| matches!(s.kind, mdshared_md_core::model::SpanKind::Image(_)));
        let offset = pictures.next().unwrap().start;
        assert_eq!(pictures.map(|s| s.start).collect::<Vec<_>>(), [offset; 2]);

        let mut renderer = DocumentRenderer::new();
        renderer.layout_exact(&doc, &options);
        let total = renderer.page_layout().unwrap().total_height();
        let view = renderer.view(&doc, &options, 0.0, total);
        let (left, right, top, bottom) = red_box(&view.bitmap);
        let y = (top + bottom) as f32 / 2.0;
        let dx = (right - left + 1) as f32 / links.len() as f32;
        for (i, link) in links.into_iter().enumerate() {
            let x = left as f32 + (i as f32 + 0.5) * dx;
            let hit = renderer.hit_test(&doc, &options, x, y).unwrap();
            assert!(hit.image.is_some(), "{before}, picture {i}");
            assert_eq!(
                hit.link.map(|link| doc.str(doc.links[link as usize].dest)),
                link,
                "{before}, picture {i}",
            );
        }
    }
}

#[test]
fn picture_boundaries_follow_painted_pixels_and_the_last_picture_wins_an_overlap() {
    let dir = temp_dir("picture-pixel-boundaries");
    write_picture(&dir.join("first.png"), 67, 21, [30, 30, 220, 255]);
    write_picture(&dir.join("second.png"), 66, 21, [30, 30, 220, 255]);
    write_red_png_of(&dir.join("plain.png"), 65, 21);
    let doc = mdshared_md_core::parse(
        "[**![first](first.png)**](https://example.com/first)[*![second](second.png)*](https://example.com/second)![plain](plain.png)[afterward](https://example.com/text)\n",
    );
    for scale in [1.0, 1.25] {
        let options = Options {
            base_dir: Some(dir.clone()),
            scale,
            ..Options::light()
        };
        let mut renderer = DocumentRenderer::new();
        renderer.layout_exact(&doc, &options);
        let total = renderer.page_layout().unwrap().total_height();
        let bitmap = renderer.view(&doc, &options, 0.0, total).bitmap;
        let (left, right, top, bottom) = red_box(&bitmap);
        let y = (top + bottom) as f32 / 2.0;
        let nested = renderer
            .hit_test(&doc, &options, left as f32 - 2.0, y)
            .expect("the second picture");
        assert!(nested.image.is_some());
        assert_eq!(
            nested.link.map(|i| doc.str(doc.links[i as usize].dest)),
            Some("https://example.com/second"),
        );
        for (x, y) in [(left, top), (left, bottom), (right, top), (right, bottom)] {
            let hit = renderer
                .hit_test(&doc, &options, x as f32, y as f32)
                .unwrap();
            assert!(hit.image.is_some(), "{scale} at {x},{y}");
            assert_eq!(hit.link, None, "{scale} at {x},{y}");
        }
        for (x, y) in [
            (right as f32 + 1.0, y),
            (left as f32 + 2.0, top as f32 - 1.0),
            (left as f32 + 2.0, bottom as f32 + 1.0),
        ] {
            let hit = renderer.hit_test(&doc, &options, x, y);
            assert!(
                hit.is_none_or(|hit| hit.image.is_none()),
                "{scale} at {x},{y}"
            );
        }
        let [r, g, b] = options.theme.accent;
        let text_is_linked = (top..=bottom).any(|y| {
            (right + 1..bitmap.width).any(|x| {
                let at = (y * bitmap.width + x) as usize * 4;
                bitmap.pixels[at..at + 3] == [b, g, r]
                    && renderer
                        .hit_test(&doc, &options, x as f32, y as f32)
                        .is_some_and(|hit| {
                            hit.image.is_none()
                                && hit.link.map(|i| doc.str(doc.links[i as usize].dest))
                                    == Some("https://example.com/text")
                        })
            })
        });
        assert!(
            text_is_linked,
            "the adjacent text follows its own link at scale {scale}"
        );
    }
}

#[test]
fn a_picture_at_a_disclosure_summary_offset_uses_its_own_block() {
    let dir = temp_dir("picture-before-summary");
    write_red_png(&dir.join("red.png"));
    let options = Options {
        base_dir: Some(dir),
        ..Options::light()
    };
    let doc = mdshared_md_core::parse(
        "- ![red](red.png)\n\n<details>\n<summary>Following summary</summary>\n\nBody.\n\n</details>\n",
    );
    let mut renderer = DocumentRenderer::new();
    renderer.layout_exact(&doc, &options);
    let total = renderer.page_layout().unwrap().total_height();
    let bitmap = renderer.view(&doc, &options, 0.0, total).bitmap;
    let (left, right, top, bottom) = red_box(&bitmap);
    let hit = renderer
        .hit_test(
            &doc,
            &options,
            (left + right) as f32 / 2.0,
            (top + bottom) as f32 / 2.0,
        )
        .unwrap();
    assert!(hit.image.is_some());
    assert_eq!(hit.offset as usize, doc.text.find("Following").unwrap());
    assert_eq!(hit.details, None);

    let rect = rects_of(&mut renderer, &doc, &options, "Following")[0];
    let summary = renderer
        .hit_test(&doc, &options, rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
        .unwrap();
    assert!(summary.image.is_none());
    let details = summary.details.expect("the disclosure's own summary");
    assert!(matches!(
        doc.blocks[details as usize].kind,
        mdshared_md_core::model::BlockKind::Details { .. },
    ));
}

/// The picture is a picture whatever the option: without the cap the same click says
/// `capped: false`, and a click on the item's text names no picture at all.
#[test]
fn a_click_on_a_picture_says_so_without_the_cap_and_text_says_nothing() {
    let dir = temp_dir("list-picture-hit-off");
    write_red_png_of(&dir.join("shot.png"), 1600, 900);
    let doc = mdshared_md_core::parse("- hello\n\n  ![shot](shot.png)\n");
    let options = Options {
        width: 780.0,
        scale: 1.0,
        theme: LIGHT,
        max_height: None,
        base_dir: Some(dir),
    };
    let mut renderer = DocumentRenderer::new();
    renderer.layout_exact(&doc, &options);
    let total = renderer.page_layout().unwrap().total_height();
    let view = renderer.view(&doc, &options, 0.0, total);
    let box_ = red_box(&view.bitmap);
    let hit = renderer
        .hit_test(
            &doc,
            &options,
            (box_.0 + box_.1) as f32 / 2.0,
            (box_.2 + box_.3) as f32 / 2.0,
        )
        .expect("a click on the picture");
    let image = hit.image.expect("the click names the picture");
    assert!(!image.capped, "nothing capped it");
    let hello = doc.text.find("hello").unwrap() as u32;
    let rect = renderer.selection_rects(&doc, &options, hello, hello + 5)[0];
    let text = renderer
        .hit_test(&doc, &options, rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
        .expect("a click on the item's text");
    assert!(
        text.image.is_none(),
        "text is not a picture: {:?}",
        text.image
    );
    // An id nothing laid out gives nothing.
    assert!(renderer.image_pixels(u32::MAX).is_none());
}
