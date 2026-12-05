//! Review regressions for TK-27, using whole-line Parley and the legacy selection as oracles.

use super::*;

#[test]
fn each_window_uses_the_direction_of_the_logical_line() {
    for (text, rtl) in [
        (
            format!(r#"{{"value":"{}"}}"#, "مرحبا אבגדה ".repeat(1500)),
            false,
        ),
        (
            format!(
                "\u{2066}ignored\u{2069} שלום {}",
                "Latin values ".repeat(1500)
            ),
            true,
        ),
    ] {
        let mut rig = Rig::new(1.0);
        rig.width = 721.0;
        let whole =
            rig.gfx
                .block_layout(Face::Mono, SIZE, [0; 3], rig.width, &text, Wrap::Anywhere);
        assert_eq!(whole.is_rtl(), rtl);
        let mut model = model(&text);
        let mut long = LongText::new();
        for window in reference(&text).into_iter().skip(1).take(2) {
            // Cache the same slice with its automatic direction. The windowed path
            // needs the enclosing direction even when this layout is already cached.
            let auto = rig.gfx.block_layout(
                Face::Mono,
                SIZE,
                [0; 3],
                rig.width,
                &text[window.clone()],
                Wrap::Anywhere,
            );
            assert_ne!(
                auto.is_rtl(),
                rtl,
                "the cut must land inside the opposite-direction run"
            );
            model.caret = window.start;
            let y = rig.caret(&mut long, &model).y;
            let rows = rig.near(&mut long, &model, y + 1.0);
            let row = rows
                .iter()
                .find(|row| row.range.start == window.start)
                .unwrap();
            let eager = whole
                .lines()
                .find(|row| row.text_range().contains(&window.start))
                .unwrap();
            assert_eq!(
                row.stops.iter().copied().fold(f32::INFINITY, f32::min) > 0.01,
                eager.metrics().offset > 0.01,
                "wrong alignment at byte {}",
                window.start
            );
        }
    }
}

#[test]
fn a_selected_blank_line_has_the_legacy_space_wide_band() {
    let text = format!("{}\r\n\r\nlast", "x".repeat(CAP * 5));
    let start = text.len() - "\r\nlast".len();
    let mut model = model(&text);
    model.anchor = start + 2;
    model.caret = start;
    let mut rig = Rig::new(1.0);
    let mut long = LongText::new();
    let height = rig.exact(&mut long, &model);
    let rect = rig.caret(&mut long, &model);
    let frame = Frame {
        top: f64::from(rect.y.round()),
        height,
    };
    rig.draw(&mut long, &model, frame, &LIGHT, true);
    let actual = rig.bitmap.pixels[..WIDTH as usize * 4].to_vec();

    let mut legacy_model = SelectableText::new();
    legacy_model.set_text("\r\nlast");
    legacy_model.anchor = 2;
    let area = Rect::new(0.0, 0.0, WIDTH, VIEW as f32);
    let mut painter = rig.paint();
    painter.fill(area, LIGHT.page);
    draw(
        &mut painter,
        &LIGHT,
        area,
        Face::Mono,
        SIZE,
        &legacy_model,
        true,
    );
    assert!(
        actual == rig.bitmap.pixels[..WIDTH as usize * 4],
        "the selected blank row should match the legacy band"
    );
}

#[test]
fn selecting_only_a_folded_terminator_marks_the_previous_row_end() {
    // The last grapheme occupies a whole window. CRLF has to be folded into
    // that row, with the selection band beginning at the caret before CRLF.
    let prefix = format!("{}é{}", "x".repeat(CAP * 5), "\u{301}".repeat(CAP / 2 - 1));
    let mut model = model(&format!("{prefix}\r\nlast"));
    model.caret = prefix.len();
    model.anchor = prefix.len() + 2;
    let mut rig = Rig::new(1.0);
    let mut long = LongText::new();
    let height = rig.exact(&mut long, &model);
    let rect = rig.caret(&mut long, &model);
    let frame = Frame {
        top: f64::from(rect.y.round()),
        height,
    };
    rig.draw(&mut long, &model, frame, &LIGHT, true);
    let actual = rig.bitmap.pixels[..WIDTH as usize * 4].to_vec();
    rig.draw(&mut long, &model, frame, &LIGHT, false);
    let mut painter = rig.paint();
    let space = *painter.caret_stops(Face::Mono, SIZE, " ").last().unwrap();
    painter.fill_a(Rect::new(rect.x, 0.0, space, rect.h), LIGHT.selection, 0.35);
    assert!(space > 1.0);
    assert!(
        actual == rig.bitmap.pixels[..WIDTH as usize * 4],
        "the selected CRLF should add a space-wide band at the row end"
    );
}
