//! A table's rows: the fill behind a row (hovered, pressed or selected, in one of two selected
//! looks) and a column of check boxes for picking rows. Both are opt-in helpers beside the
//! header; a table that does not call them draws exactly what it drew before.

use super::{Align, Column, HeaderHit, Table};
use crate::check::{self, Tick};
use crate::controls::checkbox::State;
use crate::gfx::{Painter, Rect, Rgb};
use crate::press_feedback::{Feel, Part, PressFeedback};
use crate::theme::Palette;

/// The width of a check box column: the box and room on each side.
pub const CHECK_COLUMN_W: f32 = 36.0;
/// How far the selected mark stays from the top and bottom of a row (see [`mark_rect`]).
pub const MARK_INSET: f32 = 7.0;
/// The width of the selected mark at a row's left edge.
pub const MARK_W: f32 = 3.0;

/// How a selected row is drawn.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
#[non_exhaustive]
pub enum Selection {
    /// The palette's `selection`, the text-selection colour, over the whole row.
    #[default]
    Fill,
    /// The selected row's fill (`on`) with a [`MARK_W`] accent mark at the left edge, as the
    /// rows of a pane ([`crate::pane::draw_row_fill`]) and the kit's lists draw it, but square
    /// (fill and mark), as table rows sit flush. Under high contrast the fill is the accent and
    /// the mark `on_accent` ([`crate::tokens::selected`]); draw the row's text in that pair's
    /// text colour then, and its check with [`draw_check_in_row`].
    Marked,
}

/// The state of a row, from the caller's own: the pointer and the selection.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct RowState {
    /// The row is in the selection.
    pub selected: bool,
    /// The pointer is over it.
    pub hovered: bool,
    /// A press on it is held (drawn only while it is also hovered).
    pub pressed: bool,
    /// The palette is a high-contrast one; see [`crate::tokens::selected`].
    pub high_contrast: bool,
}

/// Draws the background of one row in `row`: when selected, the look `selection` names;
/// otherwise the hover fill (`hover`, `press` while pressed) when hovered, or nothing. The
/// corners are square, as table rows sit flush. Draws nothing in a rectangle that is not
/// finite or has no area, and changes no state.
pub fn draw_row_fill(
    p: &mut Painter,
    pal: &Palette,
    row: Rect,
    state: RowState,
    selection: Selection,
) {
    if !sane(row) {
        return;
    }
    if state.selected {
        match selection {
            Selection::Fill => p.fill(row, pal.selection),
            Selection::Marked => {
                let (fill, ink) = crate::tokens::selected(pal, state.high_contrast);
                let mark = if on_accent(pal, state) {
                    ink
                } else {
                    pal.accent
                };
                p.fill(row, fill);
                p.fill(mark_rect(row), mark);
            }
        }
    } else if state.hovered {
        p.fill(row, if state.pressed { pal.press } else { pal.hover });
    }
}

/// [`draw_row_fill`] with the row's fill rounded by `radius` logical px at its corners (the
/// look of a file list whose rows are pills: 5). A `radius` of 0, or one that is negative or not
/// a number, is [`draw_row_fill`] exactly, square. The radius is held to half the row's shorter
/// side. The accent mark of [`Selection::Marked`] is the same square bar at the left, inset from
/// the row's top and bottom by [`MARK_INSET`], so it stays inside the rounded fill for a radius
/// up to that inset. Why a function and not a [`Selection`] variant: a variant holding a radius
/// would take `Eq` and `Hash` from that enum. Draws nothing in a rectangle that is not finite
/// or has no area.
pub fn draw_row_fill_rounded(
    p: &mut Painter,
    pal: &Palette,
    row: Rect,
    state: RowState,
    selection: Selection,
    radius: f32,
) {
    if !radius.is_finite() || radius <= 0.0 {
        return draw_row_fill(p, pal, row, state, selection);
    }
    if !sane(row) {
        return;
    }
    let radius = radius.min(row.w / 2.0).min(row.h / 2.0);
    if state.selected {
        match selection {
            Selection::Fill => p.rbox(row, radius, pal.selection),
            Selection::Marked => {
                let (fill, ink) = crate::tokens::selected(pal, state.high_contrast);
                let mark = if on_accent(pal, state) {
                    ink
                } else {
                    pal.accent
                };
                p.rbox(row, radius, fill);
                p.fill(mark_rect(row), mark);
            }
        }
    } else if state.hovered {
        p.rbox(
            row,
            radius,
            if state.pressed { pal.press } else { pal.hover },
        );
    }
}

/// [`draw_row_fill_rounded`] with a press feedback ([`PressFeedback`]): the row's hover and press
/// are shown by `feedback` from `feel` and not by `state.hovered` and `state.pressed`.
///
/// With [`PressFeedback::Standard`] it is [`draw_row_fill_rounded`], pixel for pixel (a `radius`
/// of 0 is [`draw_row_fill`]), and `feel` is not read. With another kind the row is drawn as
/// selected or plain with no hover fill, in the rectangle [`PressFeedback::begin`] answers (a
/// lift moves it up 1 px; its shadow is drawn first), and the row's wash, 0.55 of a button's,
/// is laid over it, cut where it would take `pal.text` (or the ink of a marked row) under 4.5:1
/// on the row's ground, on the page or the pane. **Returns the rectangle to draw the cells in**:
/// the row's own width and height, moved up with the fill. A press-in scales the fill (0.992)
/// and not the cells, which [`Table::cell`] lays out across the row's own width, so a cell's
/// text keeps its place and a scaled fill is under half a percent narrower at each end than
/// the row it holds. The accent mark of a [`Selection::Marked`] row moves with the fill.
/// Draws nothing, and answers `row`, for a rectangle that is not finite or has no area.
#[allow(clippy::too_many_arguments)] // the arguments of `draw_row_fill_rounded` and the press
pub fn draw_row_fill_feedback(
    p: &mut Painter,
    pal: &Palette,
    row: Rect,
    state: RowState,
    selection: Selection,
    radius: f32,
    feedback: PressFeedback,
    feel: Feel,
) -> Rect {
    if feedback.is_standard() || !sane(row) {
        draw_row_fill_rounded(p, pal, row, state, selection, radius);
        return row;
    }
    let radius = if radius.is_finite() {
        radius.clamp(0.0, row.w.min(row.h) / 2.0)
    } else {
        0.0
    };
    let moved = feedback.begin(p, pal, row, radius, Part::Row, false, feel);
    let rest = RowState {
        hovered: false,
        pressed: false,
        ..state
    };
    draw_row_fill_rounded(p, pal, moved, rest, selection, radius);
    feedback.finish_reading(
        p,
        pal,
        moved,
        radius,
        Part::Row,
        false,
        feel,
        &reading(pal, state, selection),
        false,
    );
    PressFeedback::layout(row, moved)
}

/// The grounds a row's text is read on and the ink it is drawn in, for a row that is washed: a
/// selected row's own fill, or, for a plain one, the page and the pane it may sit on.
pub(crate) fn reading(pal: &Palette, state: RowState, selection: Selection) -> Vec<(Rgb, Rgb)> {
    if state.selected {
        match selection {
            Selection::Fill => vec![(pal.selection, pal.text)],
            Selection::Marked => vec![crate::tokens::selected(pal, state.high_contrast)],
        }
    } else {
        vec![(pal.page, pal.text), (pal.pane, pal.text)]
    }
}

/// The accent mark of a [`Selection::Marked`] row: [`MARK_W`] wide (no wider than the row) at
/// its left edge, [`MARK_INSET`] clear of its top and bottom (a quarter of the height in a low
/// row).
pub fn mark_rect(row: Rect) -> Rect {
    let inset = MARK_INSET.min(row.h / 4.0).max(0.0);
    Rect::new(
        row.x,
        row.y + inset,
        MARK_W.min(row.w).max(0.0),
        (row.h - 2.0 * inset).max(0.0),
    )
}

/// A column for check boxes: `id`, no title, [`CHECK_COLUMN_W`] wide, fixed (no flex, no
/// drag of its edge), not sortable, its content centred.
pub fn check_column(id: u32) -> Column {
    Column::new(id, "", CHECK_COLUMN_W)
        .min(CHECK_COLUMN_W)
        .fixed()
        .unsortable()
        .align(Align::Center)
}

/// The box of a check in `cell` (a row's or the header's cell of a check column, from
/// [`super::Table::cell`]): [`check::TICK`] square, centred, on whole logical pixels. The whole cell is the click target ([`check_hit`]); this is only where it is drawn.
pub fn check_box(cell: Rect) -> Rect {
    let x = (cell.x + (cell.w - check::TICK) / 2.0).round();
    let y = (cell.y + (cell.h - check::TICK) / 2.0).round();
    Rect::new(x, y, check::TICK, check::TICK)
}

/// Whether a press at `(x, y)` is on the check of `cell`: anywhere in the cell, so a row's
/// check is easy to hit. NaN is never on it. In the header, call `Table::press` first and
/// ignore this when it is on an edge: a column's resize grip reaches into its neighbour.
pub fn check_hit(cell: Rect, x: f32, y: f32) -> bool {
    sane(cell) && cell.contains(x, y)
}

/// Draws a check box in `cell` with [`check::draw_tick`], at [`check_box`]. For the header's
/// "all rows" box, give it the header's cell of the same column, after
/// [`super::draw_header`]. Draws nothing in a cell that is not finite or has no area.
pub fn draw_check(p: &mut Painter, pal: &Palette, cell: Rect, tick: Tick) {
    if sane(cell) {
        check::draw_tick(p, pal, check_box(cell), tick);
    }
}

/// Draws the header's "all rows" box in `cell` for `state`, with [`check::draw_tick_state`] at
/// [`check_box`]: off, on, or mixed for some rows ticked. It is [`draw_check`] with a third
/// look, and `tick.on` is ignored. Call it after [`super::draw_header`] (or the styled one), and
/// use it in any cell. Draws nothing in a cell that is not finite or has no area. Which state
/// the rows are in is the caller's to say; so is what a press does.
pub fn draw_header_check(p: &mut Painter, pal: &Palette, cell: Rect, state: State, tick: Tick) {
    if sane(cell) {
        check::draw_tick_state(p, pal, check_box(cell), state, tick);
    }
}

/// Whether a press at `(x, y)` is on the header box of column `k` of `table`, whose header is
/// drawn at `header` (`header.x` is the table's left edge). True anywhere in that header cell
/// except where the press would take hold of a column's edge: a resizable left neighbour's grip
/// reaches [`super::EDGE_GRIP`] into the cell. False while an edge is in hand, outside the
/// header's height, for a column that does not exist and for NaN. Ask this before
/// [`Table::press`]: a press where it is true sorts nothing and resizes nothing, so the caller
/// need not pass it on.
pub fn header_check_hit(table: &Table, header: Rect, k: usize, x: f32, y: f32) -> bool {
    check_hit(table.cell(header, k), x, y)
        && k < table.columns().len()
        && table.dragging().is_none()
        && !matches!(table.hit(header, x, y), Some(HeaderHit::Edge(_)))
}

/// [`draw_check`] for a check in a row drawn with [`draw_row_fill`]: on a
/// [`Selection::Marked`] row that is selected under high contrast (filled with the accent)
/// the box takes `on_accent` where it would take the accent, so it still shows; elsewhere it
/// is [`draw_check`].
pub fn draw_check_in_row(
    p: &mut Painter,
    pal: &Palette,
    cell: Rect,
    tick: Tick,
    state: RowState,
    selection: Selection,
) {
    if state.selected && selection == Selection::Marked && on_accent(pal, state) {
        let swapped = Palette {
            accent: pal.on_accent,
            on_accent: pal.accent,
            ..*pal
        };
        draw_check(p, &swapped, cell, tick);
    } else {
        draw_check(p, pal, cell, tick);
    }
}

/// Whether a selected marked row is filled with the accent: [`crate::tokens::selected`]'s
/// own test for high contrast.
fn on_accent(pal: &Palette, state: RowState) -> bool {
    use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
    state.high_contrast || *pal == HIGH_CONTRAST_LIGHT || *pal == HIGH_CONTRAST_DARK
}

fn sane(r: Rect) -> bool {
    [r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) && r.w > 0.0 && r.h > 0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::{Gfx, Rgb};
    use crate::table::{HEADER_H, Table, draw_header};
    use crate::theme::{DARK, LIGHT};
    use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
    use mdshared_text::Bitmap;

    const ROW: Rect = Rect::new(10.0, 10.0, 200.0, 32.0);

    fn pixel(bmp: &Bitmap, x: usize, y: usize) -> Rgb {
        let i = 4 * (y * bmp.width as usize + x);
        [bmp.pixels[i + 2], bmp.pixels[i + 1], bmp.pixels[i]]
    }

    fn render(pal: &Palette, state: RowState, selection: Selection, scale: f32) -> Bitmap {
        let mut gfx = Gfx::new();
        let mut bmp = Bitmap::new((220.0 * scale) as u32, (52.0 * scale) as u32);
        bmp.clear(pal.page);
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        draw_row_fill(&mut p, pal, ROW, state, selection);
        bmp
    }

    const SELECTED: RowState = RowState {
        selected: true,
        hovered: false,
        pressed: false,
        high_contrast: false,
    };

    #[test]
    fn a_marked_row_is_the_on_fill_with_an_accent_mark_and_a_plain_one_the_selection_colour() {
        for pal in [LIGHT, DARK] {
            for scale in [1.0, 1.5] {
                let s = |v: f32| (v * scale) as usize;
                let marked = render(&pal, SELECTED, Selection::Marked, scale);
                assert_eq!(pixel(&marked, s(100.0), s(26.0)), pal.on);
                assert_eq!(pixel(&marked, s(11.0), s(26.0)), pal.accent);
                assert_eq!(pixel(&marked, s(11.0), s(12.0)), pal.on, "clear of the top");
                assert_eq!(pixel(&marked, s(12.0), s(26.0)), pal.accent);
                assert_eq!(pixel(&marked, s(14.0), s(26.0)), pal.on, "3 px wide");
                assert_eq!(
                    pixel(&marked, s(11.0), s(40.0)),
                    pal.on,
                    "clear of the bottom"
                );
                assert_eq!(pixel(&marked, s(5.0), s(26.0)), pal.page);
                let fill = render(&pal, SELECTED, Selection::Fill, scale);
                for x in [11.0, 100.0] {
                    assert_eq!(pixel(&fill, s(x), s(26.0)), pal.selection);
                }
                assert_eq!(Selection::default(), Selection::Fill);
            }
        }
        // Under high contrast the fill is the accent and the mark the text on it.
        for (pal, hc) in [
            (HIGH_CONTRAST_LIGHT, false),
            (HIGH_CONTRAST_DARK, false),
            (DARK, true),
        ] {
            let state = RowState {
                high_contrast: hc,
                ..SELECTED
            };
            let bmp = render(&pal, state, Selection::Marked, 1.0);
            assert_eq!(pixel(&bmp, 100, 26), pal.accent);
            assert_eq!(pixel(&bmp, 11, 26), pal.on_accent);
            // The check in such a row swaps accent and on_accent; elsewhere it is draw_check.
            let cell = Rect::new(4.0, 4.0, CHECK_COLUMN_W, 30.0);
            let tick = Tick::new(true);
            let mut gfx = Gfx::new();
            let (mut a, mut b) = (Bitmap::new(50, 40), Bitmap::new(50, 40));
            let swapped = Palette {
                accent: pal.on_accent,
                on_accent: pal.accent,
                ..pal
            };
            draw_check_in_row(
                &mut Painter::new(&mut a, &mut gfx, 1.0),
                &pal,
                cell,
                tick,
                state,
                Selection::Marked,
            );
            draw_check(
                &mut Painter::new(&mut b, &mut gfx, 1.0),
                &swapped,
                cell,
                tick,
            );
            assert_eq!(a.pixels, b.pixels);
            let (mut c, mut d) = (Bitmap::new(50, 40), Bitmap::new(50, 40));
            draw_check_in_row(
                &mut Painter::new(&mut c, &mut gfx, 1.0),
                &pal,
                cell,
                tick,
                state,
                Selection::Fill,
            );
            draw_check(&mut Painter::new(&mut d, &mut gfx, 1.0), &pal, cell, tick);
            assert_eq!(c.pixels, d.pixels);
        }
    }

    #[test]
    fn an_unselected_row_takes_the_hover_or_press_fill_or_nothing() {
        for pal in [LIGHT, DARK, HIGH_CONTRAST_LIGHT] {
            for selection in [Selection::Fill, Selection::Marked] {
                let hover = RowState {
                    hovered: true,
                    ..RowState::default()
                };
                assert_eq!(
                    pixel(&render(&pal, hover, selection, 1.0), 11, 26),
                    pal.hover
                );
                let press = RowState {
                    pressed: true,
                    ..hover
                };
                assert_eq!(
                    pixel(&render(&pal, press, selection, 1.0), 11, 26),
                    pal.press
                );
                let rest = render(&pal, RowState::default(), selection, 1.0);
                assert!(
                    rest.pixels
                        .chunks(4)
                        .all(|c| [c[2], c[1], c[0]] == pal.page)
                );
            }
        }
    }

    #[test]
    fn the_mark_fits_low_and_empty_rows_and_nonsense_draws_nothing() {
        assert_eq!(mark_rect(ROW), Rect::new(10.0, 17.0, 3.0, 18.0));
        assert_eq!(
            mark_rect(Rect::new(0.0, 0.0, 2.0, 12.0)),
            Rect::new(0.0, 3.0, 2.0, 6.0)
        );
        let r = mark_rect(Rect::new(0.0, 0.0, -4.0, -4.0));
        assert!(r.w == 0.0 && r.h == 0.0);
        let mut gfx = Gfx::new();
        let mut bmp = Bitmap::new(40, 40);
        bmp.clear(LIGHT.page);
        let before = bmp.pixels.clone();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        for r in [
            Rect::new(f32::NAN, 0.0, 10.0, 10.0),
            Rect::new(0.0, 0.0, 0.0, 10.0),
            Rect::new(0.0, 0.0, f32::INFINITY, 10.0),
        ] {
            draw_row_fill(&mut p, &LIGHT, r, SELECTED, Selection::Marked);
            draw_check(&mut p, &LIGHT, r, Tick::new(true));
            assert!(!check_hit(r, 1.0, 1.0));
        }
        assert_eq!(bmp.pixels, before);
    }

    #[test]
    fn a_check_column_is_fixed_and_its_box_is_centred_in_whole_pixels() {
        let c = check_column(9);
        assert_eq!(
            (c.id, c.title.as_str(), c.width, c.min),
            (9, "", CHECK_COLUMN_W, CHECK_COLUMN_W)
        );
        assert!(!c.sortable && !c.resizable && c.flex == 0.0 && c.align == Align::Center);
        let mut t = Table::new(vec![
            check_column(9),
            Column::new(1, "Name", 100.0).flex(1.0),
        ]);
        t.layout(400.0);
        let cell = t.cell(ROW, 0);
        assert_eq!(cell.w, CHECK_COLUMN_W);
        let b = check_box(cell);
        assert_eq!(b, Rect::new(20.0, 18.0, check::TICK, check::TICK));
        // Against a second way: the centre of the box is the centre of the cell, to a half pixel.
        assert!((b.cx() - cell.cx()).abs() <= 0.5 && (b.cy() - cell.cy()).abs() <= 0.5);
        assert!(check_hit(cell, cell.x + 1.0, cell.y + 1.0));
        assert!(!check_hit(cell, cell.right() + 1.0, cell.cy()));
        assert!(!check_hit(cell, f32::NAN, cell.cy()));
        // A press on its edge does not take hold of it.
        let header = Rect::new(ROW.x, 0.0, 400.0, HEADER_H);
        let edge = t.cell(header, 0).right();
        assert_ne!(
            t.hit(header, edge, 10.0),
            Some(crate::table::HeaderHit::Edge(0))
        );
    }

    #[test]
    fn draw_check_is_draw_tick_at_the_box() {
        let cell = Rect::new(4.0, 4.0, CHECK_COLUMN_W, 30.0);
        for pal in [LIGHT, DARK] {
            for tick in [
                Tick::new(true),
                Tick::new(false),
                Tick::disabled(true),
                Tick::new(true).with_focus(),
            ] {
                let mut gfx = Gfx::new();
                let mut a = Bitmap::new(50, 40);
                let mut b = Bitmap::new(50, 40);
                a.clear(pal.page);
                b.clear(pal.page);
                draw_check(&mut Painter::new(&mut a, &mut gfx, 1.0), &pal, cell, tick);
                check::draw_tick(
                    &mut Painter::new(&mut b, &mut gfx, 1.0),
                    &pal,
                    check_box(cell),
                    tick,
                );
                assert_eq!(a.pixels, b.pixels);
            }
        }
    }

    /// The sheet: a header with a check column and rows at rest, hovered, ticked and selected in
    /// both looks, light, dark and high-contrast dark, at scale 1 and 1.5. Writes `target/specimen/table-rows.png`
    /// and `table-rows-150.png`. Run with `cargo test -p mdshared-ui table_rows_sheet --
    /// --ignored`.
    #[test]
    #[ignore]
    fn table_rows_sheet() {
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
        std::fs::create_dir_all(&out).unwrap();
        let hovered = RowState {
            hovered: true,
            ..RowState::default()
        };
        for (scale, file) in [(1.0, "table-rows.png"), (1.5, "table-rows-150.png")] {
            let (w, h) = (440.0, 720.0);
            let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            let mut t = Table::new(vec![
                check_column(0),
                Column::new(1, "From", 120.0).flex(1.0),
                Column::new(2, "Subject", 160.0),
            ]);
            t.layout(w - 24.0);
            for (k, pal) in [&LIGHT, &DARK, &HIGH_CONTRAST_DARK].into_iter().enumerate() {
                let oy = k as f32 * h / 3.0;
                p.fill(Rect::new(0.0, oy, w, h / 3.0), pal.page);
                let header = Rect::new(12.0, oy + 12.0, w - 24.0, HEADER_H);
                draw_header(&mut p, pal, &t, header, None, false);
                draw_check(&mut p, pal, t.cell(header, 0), Tick::new(false));
                let rows = [
                    (
                        "Ivo Petrak",
                        "Lunch on Wednesday",
                        RowState::default(),
                        Selection::Marked,
                    ),
                    ("Ada Fernwood", "The agenda", hovered, Selection::Marked),
                    ("Hana Ito", "Venue quotes", SELECTED, Selection::Marked),
                    ("Delia Marsh", "Hiring plan", SELECTED, Selection::Marked),
                    (
                        "Robin Ashgrove",
                        "Old look: selection fill",
                        SELECTED,
                        Selection::Fill,
                    ),
                ];
                for (i, (from, subject, state, sel)) in rows.into_iter().enumerate() {
                    let row = Rect::new(12.0, header.bottom() + i as f32 * 32.0, w - 24.0, 32.0);
                    draw_row_fill(&mut p, pal, row, state, sel);
                    draw_check_in_row(
                        &mut p,
                        pal,
                        t.cell(row, 0),
                        Tick::new(state.selected),
                        state,
                        sel,
                    );
                    let ink = if state.selected && (sel == Selection::Fill || on_accent(pal, state))
                    {
                        pal.on_accent
                    } else {
                        pal.text
                    };
                    crate::table::draw_cell_text(&mut p, t.cell(row, 1), Align::Left, from, ink);
                    crate::table::draw_cell_text(&mut p, t.cell(row, 2), Align::Left, subject, ink);
                }
            }
            bmp.write_png(&out.join(file)).unwrap();
        }
    }
}
