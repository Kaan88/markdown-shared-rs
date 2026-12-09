//! A vertical or horizontal radio group with at most one selected choice. The application
//! supplies the rows and gives the whole group one `focus::Focus` ID. Arrows wrap and skip
//! disabled choices. Deliberately not here: the group's heading, scrolling, or saving its value.

use super::{CHOICE_TEXT, ChoiceLook, LABEL_GAP, MARK_PAD, choice_width, mark, plain, sane};
use crate::focus::draw_ring;
use crate::gfx::{Face, Painter, Rect};
use crate::keys::{KeyName, Mods};
use crate::theme::Palette;

/// The logical height of one row. The last visible row may be shorter.
pub const ROW_H: f32 = 28.0;

/// The space between two side-by-side radio targets, in logical pixels.
pub const COLUMN_GAP: f32 = 8.0;

/// How the choices are arranged; either layout keeps the same keyboard order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Orientation {
    /// One choice per row from top to bottom.
    #[default]
    Vertical,
    /// Choices from left to right in one row, with gaps between targets.
    Horizontal,
}

/// One choice, in the caller's order. Keep that order stable during a pointer press.
#[derive(Clone, Copy, Debug)]
pub struct OptionItem<'a> {
    /// The label drawn beside the radio mark.
    pub label: &'a str,
    /// Whether the row is displayed but passed over by pointer and keyboard.
    pub disabled: bool,
}

/// The width of one radio mark and label, including small margins.
pub fn option_width(p: &mut Painter, label: &str) -> f32 {
    choice_width(p, label)
}

/// The widest option in a vertical group, or the sum of the widths and gaps in a horizontal
/// group. No options need no space.
pub fn natural_width(p: &mut Painter, items: &[OptionItem<'_>], orientation: Orientation) -> f32 {
    let widths = items.iter().map(|item| option_width(p, item.label));
    match orientation {
        Orientation::Vertical => widths.fold(0.0f32, f32::max),
        Orientation::Horizontal => {
            widths.sum::<f32>() + COLUMN_GAP * items.len().saturating_sub(1) as f32
        }
    }
}

/// This frame's measured choice rectangles, made with the same fonts the painter draws with.
/// The application keeps the layout, not the [`RadioGroup`]. Use it for drawing, pointer
/// events and accessibility so empty space after a label is never a hit.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    area: Rect,
    orientation: Orientation,
    targets: Vec<Rect>,
}

impl Layout {
    /// Measures choices into `area`. A final partially visible choice is clipped to the
    /// available width or height, and choices entirely outside it get no rectangle.
    pub fn new(
        p: &mut Painter,
        area: Rect,
        items: &[OptionItem<'_>],
        orientation: Orientation,
    ) -> Self {
        if !sane(area) {
            return Self {
                orientation,
                ..Self::default()
            };
        }
        let mut targets = Vec::new();
        let mut x = area.x;
        for (i, item) in items.iter().enumerate() {
            let available = match orientation {
                Orientation::Vertical => row_rect(area, i),
                Orientation::Horizontal => {
                    Some(Rect::new(x, area.y, area.right() - x, area.h.min(ROW_H)))
                        .filter(|r| sane(*r))
                }
            };
            let Some(mut r) = available else { break };
            r.w = r.w.min(option_width(p, item.label));
            targets.push(r);
            x = r.right() + COLUMN_GAP;
        }
        Self {
            area,
            orientation,
            targets,
        }
    }

    /// The layout area given to [`Self::new`], or an empty rectangle if it was invalid.
    pub fn area(&self) -> Rect {
        self.area
    }

    /// The arrangement used to measure these choices.
    pub fn orientation(&self) -> Orientation {
        self.orientation
    }

    /// The drawn rectangle of choice `i`, or `None` if that choice is outside the area.
    pub fn rect(&self, i: usize) -> Option<Rect> {
        self.targets.get(i).copied()
    }

    /// The enabled choice whose measured box and label contain the point. The blank space
    /// after the label and the gaps between choices are not hits. Pass the measured list.
    pub fn hit(&self, items: &[OptionItem<'_>], x: f32, y: f32) -> Option<usize> {
        self.targets
            .iter()
            .zip(items)
            .position(|(r, item)| !item.disabled && r.contains(x, y))
    }
}

/// The chosen index and a possibly held press, with no saved geometry or copy of the choices.
#[derive(Clone, Copy, Debug, Default)]
pub struct RadioGroup {
    selected: Option<usize>,
    held: Option<usize>,
}

/// Lets go of a press the window lost: [`cancel`](Self::cancel).
impl crate::press::LetGo for RadioGroup {
    fn let_go(&mut self) -> bool {
        let held = self.held.is_some();
        self.cancel();
        held
    }
}

impl RadioGroup {
    /// A group with `selected` chosen, or `None` if there is no value yet. A missing index
    /// draws no selection; a disabled choice can be displayed as selected.
    pub fn new(selected: Option<usize>) -> Self {
        Self {
            selected,
            held: None,
        }
    }

    /// The selected index, as set or last chosen; the caller owns the list this indexes.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Sets the selected index from the caller and drops any press (such as after replacing
    /// the choices).
    pub fn set_selected(&mut self, selected: Option<usize>) {
        self.selected = selected;
        self.cancel();
    }

    /// The row that gets the focus ring, or `None` if all choices are disabled or absent.
    /// Register the group with `Focus` only when this gives a row.
    pub fn focus_row(&self, items: &[OptionItem<'_>]) -> Option<usize> {
        self.selected
            .filter(|&i| items.get(i).is_some_and(|item| !item.disabled))
            .or_else(|| items.iter().position(|item| !item.disabled))
    }

    /// Holds the enabled row under the pointer, and returns its index; `None` off the group.
    pub fn press(&mut self, r: Rect, items: &[OptionItem<'_>], x: f32, y: f32) -> Option<usize> {
        self.held = hit(r, items, x, y);
        self.held
    }

    /// Holds the enabled choice under the pointer using the measured layout, or no choice.
    pub fn press_in(
        &mut self,
        layout: &Layout,
        items: &[OptionItem<'_>],
        x: f32,
        y: f32,
    ) -> Option<usize> {
        self.held = layout.hit(items, x, y);
        self.held
    }

    /// Chooses the held row only if the button went up on that same enabled row. The returned
    /// index may already have been selected. A release elsewhere changes nothing.
    pub fn release(&mut self, r: Rect, items: &[OptionItem<'_>], x: f32, y: f32) -> Option<usize> {
        self.release_hit(hit(r, items, x, y))
    }

    /// Selects only if a measured-layout press was held on the same enabled choice.
    pub fn release_in(
        &mut self,
        layout: &Layout,
        items: &[OptionItem<'_>],
        x: f32,
        y: f32,
    ) -> Option<usize> {
        self.release_hit(layout.hit(items, x, y))
    }

    fn release_hit(&mut self, hit: Option<usize>) -> Option<usize> {
        let i = self.held.take()?;
        if hit != Some(i) {
            return None;
        }
        self.selected = Some(i);
        Some(i)
    }

    /// Drops a held press without changing the selection.
    ///
    /// One call lets go of every such widget: this is the widget's
    /// [`press::LetGo`](crate::press::LetGo), for the list an application gives
    /// [`press::let_go_all`](crate::press::let_go_all) on a lost press, a lost keyboard and a
    /// change of scale.
    pub fn cancel(&mut self) {
        self.held = None;
    }

    /// Pass keys here while the group has focus. Left and Up choose the preceding enabled row,
    /// Right and Down the next, wrapping at the ends. Home and End choose the first and last.
    /// With no enabled current choice, a forward arrow starts at the first, a backward arrow at
    /// the last. Space chooses the focus row; other keys (including Tab) are left to the caller.
    /// The returned index may already have been selected.
    pub fn key(&mut self, items: &[OptionItem<'_>], key: &KeyName, mods: Mods) -> Option<usize> {
        if !plain(mods) {
            return None;
        }
        let current = self
            .selected
            .filter(|&i| items.get(i).is_some_and(|item| !item.disabled));
        let enabled = |item: &OptionItem<'_>| !item.disabled;
        let next = match key {
            KeyName::Left | KeyName::Up => current
                .and_then(|i| items[..i].iter().rposition(enabled))
                .or_else(|| items.iter().rposition(enabled)),
            KeyName::Right | KeyName::Down => current
                .and_then(|i| items[i + 1..].iter().position(enabled).map(|j| i + 1 + j))
                .or_else(|| items.iter().position(enabled)),
            KeyName::Home => items.iter().position(enabled),
            KeyName::End => items.iter().rposition(enabled),
            KeyName::Space => self.focus_row(items),
            _ => None,
        }?;
        self.cancel();
        self.selected = Some(next);
        Some(next)
    }
}

/// The rectangle of row `i` inside the group's rectangle. Returns `None` for an invalid group
/// rectangle or a row below it. The caller's list determines whether that row exists.
pub fn row_rect(r: Rect, i: usize) -> Option<Rect> {
    let offset = i as f32 * ROW_H;
    (sane(r) && offset < r.h).then(|| Rect::new(r.x, r.y + offset, r.w, (r.h - offset).min(ROW_H)))
}

/// The enabled row under this point, including its label, or `None` if outside or disabled.
pub fn hit(r: Rect, items: &[OptionItem<'_>], x: f32, y: f32) -> Option<usize> {
    if !sane(r) || !r.contains(x, y) {
        return None;
    }
    let i = ((y - r.y) / ROW_H) as usize;
    items.get(i).filter(|item| !item.disabled).map(|_| i)
}

/// Draws the group's visible rows; group focus appears on [`RadioGroup::focus_row`] alone.
/// Supply the hovered row from [`hit`]. The model supplies the held row. The `hovered` and
/// `pressed` fields of `look` are ignored; its other fields describe the group as a whole.
/// For measured targets (or a horizontal group), use [`draw_in`] instead.
pub fn draw(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    items: &[OptionItem<'_>],
    group: &RadioGroup,
    hovered: Option<usize>,
    look: ChoiceLook,
) {
    draw_choices(p, pal, |i| row_rect(r, i), items, group, hovered, look);
}

/// Draws a measured group. Use [`Layout::hit`] to get `hovered`, and give the same layout to
/// [`RadioGroup::press_in`] and [`RadioGroup::release_in`].
pub fn draw_in(
    p: &mut Painter,
    pal: &Palette,
    layout: &Layout,
    items: &[OptionItem<'_>],
    group: &RadioGroup,
    hovered: Option<usize>,
    look: ChoiceLook,
) {
    draw_choices(p, pal, |i| layout.rect(i), items, group, hovered, look);
}

fn draw_choices(
    p: &mut Painter,
    pal: &Palette,
    rect_at: impl Fn(usize) -> Option<Rect>,
    items: &[OptionItem<'_>],
    group: &RadioGroup,
    hovered: Option<usize>,
    look: ChoiceLook,
) {
    for (i, item) in items.iter().enumerate() {
        let Some(row) = rect_at(i) else { break };
        let look = ChoiceLook {
            hovered: hovered == Some(i),
            pressed: group.held == Some(i),
            disabled: look.disabled || item.disabled,
            ..look
        };
        let clip = p.clip(row);
        if look.hovered && !look.disabled {
            p.rbox(row, 5.0, look.fill(pal));
        }
        let m = mark(row);
        if sane(m) {
            let selected = group.selected == Some(i);
            let edge = if selected && !look.disabled {
                pal.accent
            } else {
                look.edge(pal)
            };
            p.frame(m, m.w / 2.0, look.fill(pal), edge);
            if selected {
                let dot = m.inset(m.w / 4.0);
                p.rbox(
                    dot,
                    dot.w / 2.0,
                    if look.disabled { pal.faint } else { pal.accent },
                );
            }
        }
        let x = m.right() + LABEL_GAP;
        p.text(
            Face::Ui,
            CHOICE_TEXT,
            x,
            row.cy(),
            item.label,
            look.ink(pal),
            (row.right() - x - MARK_PAD).max(0.0),
        );
        p.restore(clip);
    }
    // The ring extends into the next row; a hover drawn there must not cover it.
    if look.focused
        && !look.disabled
        && let Some(row) = group.focus_row(items).and_then(rect_at)
    {
        draw_ring(p, pal, row, 5.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        controls::tests::{PALETTES, pixel},
        focus::Focus,
        gfx::Gfx,
    };
    use mdshared_text::Bitmap;

    const ITEMS: [OptionItem<'_>; 3] = [
        OptionItem {
            label: "Inbox",
            disabled: false,
        },
        OptionItem {
            label: "Shared",
            disabled: true,
        },
        OptionItem {
            label: "All mail",
            disabled: false,
        },
    ];
    const R: Rect = Rect::new(8.0, 8.0, 120.0, 3.0 * ROW_H);

    #[test]
    fn one_tab_stop_reaches_all_enabled_choices_by_arrow_and_skips_disabled_rows() {
        let mut focus = Focus::new();
        focus.begin_frame();
        focus.add(0);
        focus.add(1);
        focus.end_frame();
        assert!(focus.tab(false));
        assert!(focus.ring_visible(0));
        let mut g = RadioGroup::new(None);
        let mods = Mods::default();
        assert_eq!(g.focus_row(&ITEMS), Some(0));
        assert_eq!(g.key(&ITEMS, &KeyName::Space, mods), Some(0));
        assert_eq!(g.key(&ITEMS, &KeyName::Right, mods), Some(2));
        assert_eq!(g.key(&ITEMS, &KeyName::Down, mods), Some(0));
        assert_eq!(g.key(&ITEMS, &KeyName::Left, mods), Some(2));
        assert_eq!(g.key(&ITEMS, &KeyName::Home, mods), Some(0));
        assert_eq!(g.key(&ITEMS, &KeyName::End, mods), Some(2));
        assert_eq!(g.key(&ITEMS, &KeyName::Tab, mods), None);
        assert!(focus.tab(false));
        assert!(focus.ring_visible(1));
        g.set_selected(Some(1));
        assert_eq!(g.key(&ITEMS, &KeyName::Up, mods), Some(2));
        assert_eq!(g.selected(), Some(2));
        assert_eq!(g.key(&[], &KeyName::Down, mods), None);
        assert_eq!(g.focus_row(&ITEMS[1..2]), None);
    }

    #[test]
    fn pointer_chooses_only_on_the_same_enabled_row_and_respects_clipping() {
        let mut g = RadioGroup::default();
        assert_eq!(g.press(R, &ITEMS, 90.0, 42.0), None);
        assert_eq!(g.press(R, &ITEMS, 90.0, 20.0), Some(0));
        assert_eq!(g.release(R, &ITEMS, 90.0, 70.0), None);
        assert_eq!(g.selected(), None);
        assert_eq!(g.press(R, &ITEMS, 90.0, 70.0), Some(2));
        g.cancel();
        assert_eq!(g.release(R, &ITEMS, 90.0, 70.0), None);
        assert_eq!(g.press(R, &ITEMS, 90.0, 70.0), Some(2));
        assert_eq!(g.release(R, &ITEMS, 90.0, 70.0), Some(2));
        let short = Rect::new(R.x, R.y, R.w, ROW_H + 3.0);
        assert_eq!(row_rect(short, 1).unwrap().h, 3.0);
        assert!(row_rect(short, 2).is_none());
        assert_eq!(hit(short, &ITEMS, 10.0, short.bottom()), None);
        assert_eq!(hit(R, &ITEMS, f32::NAN, 25.0), None);
    }

    #[test]
    fn only_the_selected_radio_has_a_dot_and_a_disabled_selection_keeps_a_quiet_dot() {
        let mut gfx = Gfx::new();
        for pal in PALETTES {
            let mut render = |chosen| {
                let mut bmp = Bitmap::new(144, 108);
                bmp.clear(pal.page);
                draw(
                    &mut Painter::new(&mut bmp, &mut gfx, 1.0),
                    &pal,
                    R,
                    &ITEMS,
                    &RadioGroup::new(chosen),
                    None,
                    ChoiceLook::default(),
                );
                bmp
            };
            let bmp = render(Some(2));
            assert_eq!(pixel(&bmp, 21, 22), pal.field);
            assert_eq!(pixel(&bmp, 21, 50), pal.field);
            assert_eq!(pixel(&bmp, 21, 78), pal.accent);
            assert_eq!(pixel(&render(Some(1)), 21, 50), pal.faint);
            assert!((36..80).any(|x| (13..30).any(|y| pixel(&bmp, x, y) != pal.page)));
        }
    }

    #[test]
    fn hovering_the_next_radio_does_not_paint_over_the_keyboard_ring() {
        let items = [ITEMS[0], ITEMS[2]];
        let pal = PALETTES[0];
        let mut bmp = Bitmap::new(144, 108);
        bmp.clear(pal.page);
        let mut gfx = Gfx::new();
        draw(
            &mut Painter::new(&mut bmp, &mut gfx, 1.0),
            &pal,
            R,
            &items,
            &RadioGroup::new(Some(0)),
            Some(1),
            ChoiceLook {
                focused: true,
                ..ChoiceLook::default()
            },
        );
        assert_eq!(pixel(&bmp, 100, 37), pal.accent);
        assert_eq!(pixel(&bmp, 100, 44), pal.hover);
    }

    #[test]
    fn measured_rows_exclude_trailing_space_and_horizontal_gaps_and_clip_the_last_choice() {
        let mut bmp = Bitmap::new(480, 160);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.5);
        let area = Rect::new(8.0, 8.0, 280.0, 3.0 * ROW_H);
        let vertical = Layout::new(&mut p, area, &ITEMS, Orientation::Vertical);
        assert_eq!(vertical.orientation(), Orientation::Vertical);
        assert_eq!(vertical.area(), area);
        let first = vertical.rect(0).unwrap();
        assert_eq!(first.w, option_width(&mut p, ITEMS[0].label));
        assert_eq!(vertical.hit(&ITEMS, first.right() + 3.0, first.cy()), None);
        let widest = (0..ITEMS.len())
            .map(|i| vertical.rect(i).unwrap().w)
            .fold(0.0, f32::max);
        assert_eq!(natural_width(&mut p, &ITEMS, Orientation::Vertical), widest);
        let horizontal = Layout::new(&mut p, area, &ITEMS, Orientation::Horizontal);
        let [a, b, c] = [0, 1, 2].map(|i| horizontal.rect(i).unwrap());
        assert_eq!(a.cy(), c.cy());
        assert_eq!(b.x - a.right(), COLUMN_GAP);
        assert_eq!(horizontal.hit(&ITEMS, a.right() + 2.0, a.cy()), None);
        assert_eq!(horizontal.hit(&ITEMS, b.cx(), b.cy()), None);
        assert_eq!(horizontal.hit(&ITEMS, c.cx(), c.cy()), Some(2));
        assert_eq!(
            c.right() - area.x,
            natural_width(&mut p, &ITEMS, Orientation::Horizontal)
        );
        assert_eq!(natural_width(&mut p, &[], Orientation::Horizontal), 0.0);

        let mut g = RadioGroup::new(Some(0));
        assert_eq!(g.press_in(&horizontal, &ITEMS, c.cx(), c.cy()), Some(2));
        assert_eq!(g.release_in(&horizontal, &ITEMS, a.cx(), a.cy()), None);
        assert_eq!(g.press_in(&horizontal, &ITEMS, c.cx(), c.cy()), Some(2));
        assert_eq!(g.release_in(&horizontal, &ITEMS, c.cx(), c.cy()), Some(2));
        assert_eq!(g.key(&ITEMS, &KeyName::Right, Mods::default()), Some(0));

        let short = Rect::new(a.x, a.y, b.x - a.x + 5.0, ROW_H);
        let clipped = Layout::new(&mut p, short, &ITEMS, Orientation::Horizontal);
        assert_eq!(clipped.rect(1).unwrap().w, 5.0);
        assert!(clipped.rect(2).is_none());
        assert_eq!(
            Layout::new(&mut p, Rect::default(), &ITEMS, Orientation::Vertical).rect(0),
            None
        );
    }

    #[test]
    fn horizontal_radio_pixels_at_both_scales_keep_the_pressed_circle_legible() {
        use crate::cover::contrast;

        let mut gfx = Gfx::new();
        let items = [ITEMS[0], ITEMS[2]];
        for pal in PALETTES {
            for scale in [1.0, 1.5] {
                let mut bmp = Bitmap::new(320, 75);
                bmp.clear(pal.page);
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                let layout = Layout::new(
                    &mut p,
                    Rect::new(8.0, 8.0, 200.0, ROW_H),
                    &items,
                    Orientation::Horizontal,
                );
                let a = layout.rect(0).unwrap();
                let b = layout.rect(1).unwrap();
                let mut g = RadioGroup::new(Some(0));
                assert_eq!(g.press_in(&layout, &items, b.cx(), b.cy()), Some(1));
                draw_in(
                    &mut p,
                    &pal,
                    &layout,
                    &items,
                    &g,
                    Some(1),
                    ChoiceLook::default(),
                );
                let px = |x: f32| (x * scale).round() as usize;
                let sample = |x, y| pixel(&bmp, px(x), px(y));
                assert_eq!(sample(mark(a).cx(), a.cy()), pal.accent);
                let m = mark(b);
                let fill = sample(m.cx(), m.cy());
                assert_eq!(fill, pal.press);
                let edge = sample(m.cx(), m.y);
                assert!(
                    contrast(edge, fill) >= 3.0,
                    "{edge:?} on {fill:?} at scale {scale}"
                );
                assert_eq!(sample(a.right() + 3.0, a.cy()), pal.page);
            }
        }
    }
}
