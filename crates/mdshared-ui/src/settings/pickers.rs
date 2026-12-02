//! Choice rows drawn as pictures on the inline page ([`Form::inline`]), and buttons with an
//! icon. A [`Row::Choice`] whose id the form was given is drawn as:
//!
//! - **theme cards** ([`Form::show_as_theme_cards`]): a card [`THEME_CARD_W`] by
//!   [`THEME_CARD_H`] for each option, a small picture of the scheme above a radio and the name,
//!   in lines of as many as fit, [`PICKER_GAP`] apart. The row stands on the page, not in its
//!   group's card, and has no label: the group's heading names it.
//! - **layout previews** ([`Form::show_as_layouts`]): one picture of a window's columns for each
//!   option, sharing the row's width, the option's name under it. The row is in the card and has
//!   no label.
//! - **colour swatches** ([`Form::show_as_swatches`]): a [`SWATCH`] px circle for each option at
//!   the right of the row, the chosen one ringed and ticked.
//!
//! Each picture is an option of the row: a click on it chooses it ([`Outcome::Changed`] with
//! [`Value::Choice`](super::Value::Choice), as a segment does), Left and Right move the choice,
//! Home and End go to the ends, Space and Enter take the next one round. Options beyond the
//! shorter of the row's options and the pictures are not drawn. The marks are ids kept through
//! [`Form::set_rows`]; a mark on a row that is not a choice draws nothing new.
//!
//! A [`Row::Action`] can show an icon before its word ([`Form::button_icon`]), in the dialog
//! and inline.
//!
//! A number row shown as a slider ([`Form::show_as_slider`]) shows its value inline too, after
//! the track and muted, as the kit draws it, where the dialog draws it before the track.
//!
//! Deliberately not here:
//! - pictures in the dialog: a form that is not inline draws these rows as it always has
//!   (segments or a dropdown), so a form built for both still works there;
//! - the kit's diagonal split of the System card: [`ThemeCard::split`] splits it down the
//!   middle;
//! - an "add a colour" swatch: a custom colour is a colour row ([`Form::show_as_colour`]);
//! - room for what does not fit: a column narrower than a theme card, or more swatches than
//!   the row holds, overflow it (and the part outside the column takes no clicks);
//! - colours of the application's own schemes: the caller describes each card
//!   ([`ThemePreview::new`], or [`ThemePreview::of`] a palette).

use super::{Form, Outcome, Row, Target};
use crate::gfx::{Face, Painter, Rect, Rgb, mix};
use crate::glyph;
use crate::theme::Palette as Colors;

/// A theme card's width.
pub const THEME_CARD_W: f32 = 154.0;
/// A theme card's height.
pub const THEME_CARD_H: f32 = 120.0;
/// The room between two theme cards, two layout previews, and between a row standing on the
/// page and a card under it.
pub const PICKER_GAP: f32 = 12.0;
/// A colour swatch's diameter.
pub const SWATCH: f32 = 26.0;
/// The room between two swatches.
pub const SWATCH_GAP: f32 = 8.0;
/// A layout preview's picture's height.
pub const LAYOUT_PREVIEW_H: f32 = 60.0;
const LAYOUT_PAD_Y: f32 = 12.0;
pub(super) const LAYOUT_LABEL: f32 = 16.0;
/// The width of an inline slider row's control, and of its value after the track.
pub(super) const INLINE_SLIDER_W: f32 = 260.0;
pub(super) const INLINE_SLIDER_VALUE_W: f32 = 40.0;

/// The colours of a small picture of a scheme: the window's ground, its title strip, the
/// content pane, and in the pane an accent line, a line of text and two of the line colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemePreview {
    ground: Rgb,
    title: Rgb,
    content: Rgb,
    accent: Rgb,
    text: Rgb,
    line: Rgb,
}

impl ThemePreview {
    pub fn new(ground: Rgb, title: Rgb, content: Rgb, accent: Rgb, text: Rgb, line: Rgb) -> Self {
        ThemePreview {
            ground,
            title,
            content,
            accent,
            text,
            line,
        }
    }

    /// The picture of a palette: its bar as the ground, its title, its page as the pane, its
    /// accent, its text and its line.
    pub fn of(pal: &Colors) -> ThemePreview {
        ThemePreview::new(pal.bar, pal.title, pal.page, pal.accent, pal.text, pal.line)
    }
}

/// One theme card: a name and its picture, or two pictures side by side (the System choice:
/// light and dark).
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeCard {
    name: String,
    left: ThemePreview,
    right: Option<ThemePreview>,
}

impl ThemeCard {
    pub fn new(name: impl Into<String>, look: ThemePreview) -> ThemeCard {
        ThemeCard {
            name: name.into(),
            left: look,
            right: None,
        }
    }

    /// A card whose picture is `left` in its left half and `right` in its right half.
    pub fn split(name: impl Into<String>, left: ThemePreview, right: ThemePreview) -> ThemeCard {
        ThemeCard {
            name: name.into(),
            left,
            right: Some(right),
        }
    }
}

/// One layout preview: the option's name and the window's columns as weights (a column of 2
/// is twice as wide as one of 1; a weight that is not a positive number counts as 1), one of
/// them tinted with the accent.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutPreview {
    label: String,
    columns: Vec<f32>,
    accent: Option<usize>,
}

impl LayoutPreview {
    pub fn new(label: impl Into<String>, columns: &[f32], accent: Option<usize>) -> Self {
        let columns = columns
            .iter()
            .map(|&w| if w.is_finite() && w > 0.0 { w } else { 1.0 })
            .collect();
        LayoutPreview {
            label: label.into(),
            columns,
            accent,
        }
    }
}

/// What a choice row is drawn as.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Picker {
    Themes(Vec<ThemeCard>),
    Layouts(Vec<LayoutPreview>),
    Swatches(Vec<Rgb>),
}

impl Picker {
    fn len(&self) -> usize {
        match self {
            Picker::Themes(v) => v.len(),
            Picker::Layouts(v) => v.len(),
            Picker::Swatches(v) => v.len(),
        }
    }
}

impl Form {
    fn mark_picker(&mut self, id: u32, picker: Picker) -> bool {
        self.pickers.retain(|(k, _)| *k != id);
        self.pickers.push((id, picker));
        self.laid = false;
        self.rows
            .iter()
            .any(|r| matches!(r, Row::Choice { id: k, .. } if *k == id))
    }

    /// Draws the choice row `id` as theme cards on the inline page (see the
    /// [module](self)), the `k`th card for the `k`th option. Returns whether the form has such
    /// a choice row now.
    pub fn show_as_theme_cards(&mut self, id: u32, cards: Vec<ThemeCard>) -> bool {
        self.mark_picker(id, Picker::Themes(cards))
    }

    /// Draws the choice row `id` as layout previews on the inline page. Returns whether the
    /// form has such a choice row now.
    pub fn show_as_layouts(&mut self, id: u32, previews: Vec<LayoutPreview>) -> bool {
        self.mark_picker(id, Picker::Layouts(previews))
    }

    /// Draws the choice row `id` as colour swatches on the inline page. Returns whether the
    /// form has such a choice row now.
    pub fn show_as_swatches(&mut self, id: u32, colours: Vec<Rgb>) -> bool {
        self.mark_picker(id, Picker::Swatches(colours))
    }

    /// Draws `glyph` (one of [`glyph`]'s paths, say [`glyph::PLAY`]) before the word of the
    /// action row `id`'s button; an empty path takes it away. Returns whether the form has
    /// such an action row now.
    pub fn button_icon(&mut self, id: u32, glyph: &'static str) -> bool {
        self.button_icons.retain(|(k, _)| *k != id);
        if !glyph.is_empty() {
            self.button_icons.push((id, glyph));
        }
        self.laid = false;
        self.rows
            .iter()
            .any(|r| matches!(r, Row::Action { id: k, .. } if *k == id))
    }

    pub(super) fn icon_of(&self, i: usize) -> Option<&'static str> {
        let id = self.rows.get(i)?.id()?;
        self.button_icons
            .iter()
            .find(|(k, _)| *k == id)
            .map(|(_, g)| *g)
    }

    /// Row `i`'s picker, when it is a choice drawn inline as one. A mark with no pictures (or
    /// a row with no options) is none: the row keeps its segments or dropdown.
    pub(super) fn picker(&self, i: usize) -> Option<&Picker> {
        self.inline?;
        if self.is_plain(i) {
            return None;
        }
        let Some(Row::Choice { id, options, .. }) = self.rows.get(i) else {
            return None;
        };
        self.pickers
            .iter()
            .find(|(k, _)| k == id)
            .map(|(_, p)| p)
            .filter(|p| p.len() > 0 && !options.is_empty())
    }

    /// How many options of choice row `i` the keys can reach: the pictures drawn, or all.
    pub(super) fn choice_len(&self, i: usize) -> usize {
        match self.picker(i) {
            Some(_) => self.picker_count(i),
            None => usize::MAX,
        }
    }

    /// How many options row `i`'s picker draws.
    fn picker_count(&self, i: usize) -> usize {
        match (self.picker(i), self.rows.get(i)) {
            (Some(p), Some(Row::Choice { options, .. })) => p.len().min(options.len()),
            _ => 0,
        }
    }

    /// Whether row `i` stands on the page outside its group's card (theme cards).
    pub(super) fn is_bare(&self, i: usize) -> bool {
        matches!(self.picker(i), Some(Picker::Themes(_)))
    }

    /// Whether row `i`'s picture takes the whole row, with no label.
    pub(super) fn is_wide_picker(&self, i: usize) -> bool {
        matches!(self.picker(i), Some(Picker::Themes(_) | Picker::Layouts(_)))
    }

    /// How many theme cards a line of the column holds.
    fn cards_per_line(&self) -> usize {
        let w = self.column.w;
        (((w + PICKER_GAP) / (THEME_CARD_W + PICKER_GAP)).floor() as usize).max(1)
    }

    /// Row `i`'s height inline when it is a picker that sets its own.
    pub(super) fn picker_height(&self, i: usize) -> Option<f32> {
        match self.picker(i)? {
            Picker::Themes(_) => {
                let n = self.picker_count(i);
                let lines = n.div_ceil(self.cards_per_line()).max(1) as f32;
                Some(lines * THEME_CARD_H + (lines - 1.0) * PICKER_GAP)
            }
            Picker::Layouts(_) => {
                Some(2.0 * LAYOUT_PAD_Y + LAYOUT_PREVIEW_H + 6.0 + self.layout_label())
            }
            Picker::Swatches(_) => None,
        }
    }

    /// The control of picker row `i`, laid out: the strip of swatches at the right, or the
    /// whole row inside its padding.
    pub(super) fn picker_control(&self, i: usize, r: Rect) -> Rect {
        match self.picker(i) {
            Some(Picker::Swatches(_)) => {
                let n = self.picker_count(i) as f32;
                let w = (n * SWATCH + (n - 1.0).max(0.0) * SWATCH_GAP).max(0.0);
                Rect::new(
                    (r.right() - 14.0 - w).round(),
                    (r.cy() - SWATCH / 2.0).round(),
                    w,
                    SWATCH,
                )
            }
            Some(Picker::Themes(_)) => r,
            Some(Picker::Layouts(_)) => Rect::new(
                r.x + 14.0,
                r.y + LAYOUT_PAD_Y,
                (r.w - 28.0).max(0.0),
                (r.h - 2.0 * LAYOUT_PAD_Y).max(0.0),
            ),
            None => Rect::default(),
        }
    }

    /// Option `k` of choice row `i` drawn as a picture (a theme card, a layout preview with
    /// its name, a swatch), as last laid out. Empty for another row, an option not drawn, or a
    /// form that is not inline.
    pub fn option_rect(&self, i: usize, k: usize) -> Rect {
        if k >= self.picker_count(i) {
            return Rect::default();
        }
        let c = self.control_rect(i);
        match self.picker(i) {
            Some(Picker::Swatches(_)) => {
                Rect::new(c.x + k as f32 * (SWATCH + SWATCH_GAP), c.y, SWATCH, SWATCH)
            }
            Some(Picker::Themes(_)) => {
                let per = self.cards_per_line();
                let (line, col) = ((k / per) as f32, (k % per) as f32);
                Rect::new(
                    c.x + col * (THEME_CARD_W + PICKER_GAP),
                    c.y + line * (THEME_CARD_H + PICKER_GAP),
                    THEME_CARD_W,
                    THEME_CARD_H,
                )
            }
            Some(Picker::Layouts(_)) => {
                let n = self.picker_count(i) as f32;
                let w = ((c.w - (n - 1.0) * PICKER_GAP) / n).max(0.0);
                Rect::new(c.x + k as f32 * (w + PICKER_GAP), c.y, w, c.h)
            }
            None => Rect::default(),
        }
    }

    /// The option of picker row `i` under `(x, y)`.
    pub(super) fn picker_target(&self, i: usize, x: f32, y: f32) -> Target {
        (0..self.picker_count(i))
            .find(|&k| self.option_rect(i, k).contains(x, y))
            .map_or(Target::Row(i), |k| Target::Segment(i, k))
    }

    /// Space or Enter on picker row `i`: the next option, round.
    pub(super) fn picker_activate(&mut self, i: usize) -> Outcome {
        self.pick_by(i, 1, true)
    }

    /// Draws picker row `i`'s options; `ring_on` rings the chosen one for the keyboard.
    pub(super) fn draw_picker(&self, p: &mut Painter, pal: &Colors, i: usize, ring_on: bool) {
        let Some(Row::Choice { value, .. }) = self.rows.get(i) else {
            return;
        };
        let hovered = |k: usize| self.hover == Some(Target::Segment(i, k));
        let fill = self.card_colour(pal);
        for k in 0..self.picker_count(i) {
            let r = self.option_rect(i, k);
            let on = k == *value;
            match self.picker(i) {
                Some(Picker::Themes(cards)) => {
                    draw_theme_card(p, pal, fill, r, &cards[k], on, hovered(k), on && ring_on)
                }
                Some(Picker::Layouts(v)) => draw_layout(
                    p,
                    pal,
                    fill,
                    r,
                    &v[k],
                    (on, hovered(k), on && ring_on),
                    self.layout_label(),
                ),
                Some(Picker::Swatches(v)) => {
                    draw_swatch(p, pal, fill, r, v[k], on, hovered(k), on && ring_on)
                }
                None => {}
            }
        }
    }
}

/// The focus ring: two px of accent, two px outside `r`.
fn focus_ring(p: &mut Painter, pal: &Colors, r: Rect, radius: f32, inside: Rgb) {
    p.rbox(r.inset(-4.0), radius + 4.0, pal.accent);
    p.rbox(r.inset(-2.0), radius + 2.0, inside);
}

#[allow(clippy::too_many_arguments)]
fn draw_theme_card(
    p: &mut Painter,
    pal: &Colors,
    fill: Rgb,
    r: Rect,
    card: &ThemeCard,
    on: bool,
    hovered: bool,
    ring_on: bool,
) {
    // The edge: the accent, two px of it, when chosen; for the keyboard a third px and a line
    // of the text colour inside it, all inside the card (a ring outside it would be cut off at
    // the column's edge).
    if on {
        p.rbox(r, 8.0, pal.accent);
        if ring_on {
            p.rbox(r.inset(3.0), 5.0, pal.text);
            p.rbox(r.inset(4.0), 4.0, fill);
        } else {
            p.rbox(r.inset(2.0), 6.0, fill);
        }
    } else {
        let edge = if hovered {
            mix(pal.line, pal.text, 0.3)
        } else {
            pal.line
        };
        p.frame(r, 8.0, fill, edge);
    }
    let tv = Rect::new(r.x + 7.0, r.y + 7.0, r.w - 14.0, 78.0);
    draw_preview(p, tv, &card.left);
    if let Some(right) = &card.right {
        let half = Rect::new(tv.cx().round(), tv.y, tv.right() - tv.cx().round(), tv.h);
        let old = p.clip(half);
        draw_preview(p, tv, right);
        p.restore(old);
    }
    // The radio and the name.
    let cy = tv.bottom() + 8.0 + 9.0;
    let dot = Rect::new(r.x + 11.0, cy - 8.0, 16.0, 16.0);
    if on {
        p.rbox(dot, 8.0, pal.accent);
        p.rbox(dot.inset(5.0), 3.0, pal.on_accent);
    } else {
        p.frame(dot, 8.0, pal.field, mix(pal.line, pal.text, 0.3));
    }
    p.text(
        Face::Ui,
        13.0,
        dot.right() + 8.0,
        cy,
        &card.name,
        pal.text,
        (r.right() - dot.right() - 16.0).max(0.0),
    );
}

/// The small picture of a scheme in `tv`.
fn draw_preview(p: &mut Painter, tv: Rect, c: &ThemePreview) {
    p.frame(tv, 5.0, c.title, mix(c.ground, [0, 0, 0], 0.12));
    let inner = tv.inset(1.0);
    let below = Rect::new(inner.x, inner.y + 14.0, inner.w, inner.h - 14.0);
    p.rbox(below, 4.0, c.ground);
    p.fill(Rect::new(below.x, below.y, below.w, 6.0), c.ground);
    let left = (inner.w * 0.22).round();
    let pane = Rect::new(inner.x + left, below.y + 4.0, inner.w - left, below.h - 4.0);
    p.rbox(pane, 4.0, c.content);
    let lines = [
        (c.accent, 0.4),
        (mix(c.content, c.text, 0.55), 0.8),
        (c.line, 0.6),
        (c.line, 0.7),
    ];
    let w = pane.w - 12.0;
    for (n, (colour, part)) in lines.into_iter().enumerate() {
        let y = pane.y + 6.0 + n as f32 * 9.0;
        p.rbox(
            Rect::new(pane.x + 6.0, y, (w * part).round(), 5.0),
            2.5,
            colour,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_layout(
    p: &mut Painter,
    pal: &Colors,
    fill: Rgb,
    r: Rect,
    preview: &LayoutPreview,
    (on, hovered, ring_on): (bool, bool, bool),
    label_h: f32,
) {
    let lv = Rect::new(r.x, r.y, r.w, LAYOUT_PREVIEW_H);
    if ring_on {
        focus_ring(p, pal, lv, 6.0, fill);
    }
    if on {
        p.rbox(lv, 6.0, pal.accent);
        p.rbox(lv.inset(2.0), 4.0, pal.page);
    } else {
        let edge = if hovered {
            mix(pal.line, pal.text, 0.3)
        } else {
            pal.line
        };
        p.frame(lv, 6.0, pal.page, edge);
    }
    let inner = lv.inset(5.0);
    let total: f32 = preview.columns.iter().sum();
    let gaps = 3.0 * (preview.columns.len() as f32 - 1.0).max(0.0);
    let mut x = inner.x;
    for (n, w) in preview.columns.iter().enumerate() {
        let cw = ((inner.w - gaps) * w / total).max(0.0);
        let colour = if preview.accent == Some(n) {
            mix(pal.pane, pal.accent, 0.3)
        } else {
            pal.pane
        };
        p.rbox(
            Rect::new(x.round(), inner.y, cw.round(), inner.h),
            2.0,
            colour,
        );
        x += cw + 3.0;
    }
    let label = Rect::new(r.x, lv.bottom() + 6.0, r.w, label_h);
    p.text_center(
        Face::Ui,
        12.0,
        label,
        &preview.label,
        if on { pal.text } else { pal.muted },
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_swatch(
    p: &mut Painter,
    pal: &Colors,
    fill: Rgb,
    r: Rect,
    colour: Rgb,
    on: bool,
    hovered: bool,
    ring_on: bool,
) {
    if on || ring_on {
        let ring = if ring_on { pal.accent } else { pal.text };
        p.rbox(r.inset(-4.0), SWATCH / 2.0 + 4.0, ring);
        p.rbox(r.inset(-2.0), SWATCH / 2.0 + 2.0, fill);
    } else if hovered {
        p.rbox(r.inset(-2.0), SWATCH / 2.0 + 2.0, mix(fill, pal.text, 0.25));
        p.rbox(r.inset(-1.0), SWATCH / 2.0 + 1.0, fill);
    }
    p.rbox(r, SWATCH / 2.0, colour);
    if on {
        p.icon(glyph::CHECK, 12.0, r.cx(), r.cy(), [255, 255, 255]);
    }
}
