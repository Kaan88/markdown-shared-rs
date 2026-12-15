//! Side panes: the title row of a pane, a selectable row, and the splitter on its inner edge.
//! Pure drawing and geometry; the caller records the hits and keeps the scroll state.
//!
//! Each sizing constant has a matching field on [`Metrics`] whose [`Default`] is today's values,
//! and every layout, hit-test and drawing function has a `*_with` counterpart that reads a
//! caller-supplied [`Metrics`]. The plain functions delegate with [`Metrics::DEFAULT`], so
//! existing applications draw unchanged.
//!
//! Deliberately not here: scroll state, hit recording, selection models or drag handling.

use crate::gfx::{Face, Painter, Rect, Rgb};
use crate::theme::Palette;
use crate::tokens::Sizes;

/// Row pitch and height in a pane's list.
pub const ROW: f32 = 30.0;
pub const ROW_H: f32 = 28.0;
/// The pane title row.
pub const HEAD: f32 = 40.0;

const DEFAULT_HEAD_TEXT_SIZE: f32 = 11.0;
const DEFAULT_HEAD_PAD_X: f32 = 16.0;
const DEFAULT_HEAD_RIGHT_RESERVE: f32 = 60.0;
const DEFAULT_SWITCH_ICON_SIZE: f32 = 15.0;
const DEFAULT_SWITCH_RADIUS: f32 = 5.0;
const DEFAULT_ROW_RADIUS: f32 = 5.0;
const DEFAULT_ACCENT_W: f32 = 3.0;
const DEFAULT_ACCENT_INSET: f32 = 7.0;
const DEFAULT_ACCENT_RADIUS: f32 = 1.5;
const DEFAULT_SPLITTER_HIT_W: f32 = 6.0;

fn positive(v: f32, fallback: f32) -> f32 {
    if v.is_finite() && v > 0.0 {
        v
    } else {
        fallback
    }
}

fn non_neg(v: f32, fallback: f32) -> f32 {
    if v.is_finite() && v >= 0.0 {
        v
    } else {
        fallback
    }
}

/// Sizes and corner radii for a side pane's title row, head switches, list rows and inner
/// splitter, in logical pixels.
///
/// [`Metrics::DEFAULT`] (and [`Default::default`]) holds the toolkit's built-in constants
/// ([`ROW`], [`ROW_H`], [`HEAD`], [`SWITCH_H`], [`SWITCH_ICON_W`], [`HEAD_ACTION`], and the
/// default paddings, radii and splitter hit width). Non-finite or out-of-range values passed to
/// the builders are ignored and keep the previous value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    row_pitch: f32,
    row_h: f32,
    head_h: f32,
    head_text_size: f32,
    head_pad_x: f32,
    head_right_reserve: f32,
    switch_h: f32,
    switch_icon_w: f32,
    switch_pad: f32,
    switch_left: f32,
    switch_text_size: f32,
    switch_icon_size: f32,
    switch_radius: f32,
    head_action: f32,
    row_radius: f32,
    accent_w: f32,
    accent_inset: f32,
    accent_radius: f32,
    splitter_hit_w: f32,
}

impl Metrics {
    /// The toolkit's built-in pane sizes and radii.
    pub const DEFAULT: Metrics = Metrics {
        row_pitch: ROW,
        row_h: ROW_H,
        head_h: HEAD,
        head_text_size: DEFAULT_HEAD_TEXT_SIZE,
        head_pad_x: DEFAULT_HEAD_PAD_X,
        head_right_reserve: DEFAULT_HEAD_RIGHT_RESERVE,
        switch_h: SWITCH_H,
        switch_icon_w: SWITCH_ICON_W,
        switch_pad: SWITCH_PAD,
        switch_left: SWITCH_LEFT,
        switch_text_size: SWITCH_TEXT,
        switch_icon_size: DEFAULT_SWITCH_ICON_SIZE,
        switch_radius: DEFAULT_SWITCH_RADIUS,
        head_action: HEAD_ACTION,
        row_radius: DEFAULT_ROW_RADIUS,
        accent_w: DEFAULT_ACCENT_W,
        accent_inset: DEFAULT_ACCENT_INSET,
        accent_radius: DEFAULT_ACCENT_RADIUS,
        splitter_hit_w: DEFAULT_SPLITTER_HIT_W,
    };

    /// Starts from [`Metrics::DEFAULT`].
    pub const fn new() -> Metrics {
        Metrics::DEFAULT
    }

    /// Builds pane metrics from a [`crate::tokens::Sizes`], taking `row`, `row_pitch`, `radius`
    /// (for both list rows and head switches) and `text_small` (for switch labels) from `sizes`,
    /// and keeping pane-only fields at [`Metrics::DEFAULT`].
    ///
    /// `Metrics::from_sizes(&Sizes::DEFAULT)` equals [`Metrics::DEFAULT`]. Non-finite or
    /// out-of-range fields in `sizes` fall back to the default.
    pub fn from_sizes(sizes: &Sizes) -> Metrics {
        Metrics::DEFAULT.with_sizes(sizes)
    }

    /// Applies the shared row, pitch, radius and small-text fields from `sizes` onto `self`,
    /// leaving pane-only fields unchanged. Pitch is applied before height so growing both through
    /// `Sizes` works while preserving `row_h <= row_pitch`.
    pub fn with_sizes(self, sizes: &Sizes) -> Self {
        self.with_row_pitch(sizes.row_pitch)
            .with_row_h(sizes.row)
            .with_row_radius(sizes.radius)
            .with_switch_radius(sizes.radius)
            .with_switch_text_size(sizes.text_small)
    }

    /// Sets the vertical pitch between consecutive list rows (must be finite and positive).
    /// Enforces `row_h <= row_pitch` by clamping `row_h` down if it exceeds the new pitch.
    pub fn with_row_pitch(mut self, row_pitch: f32) -> Self {
        self.row_pitch = positive(row_pitch, self.row_pitch);
        if self.row_h > self.row_pitch {
            self.row_h = self.row_pitch;
        }
        self
    }

    /// Sets the drawn height of each list row (must be finite and positive), clamped to
    /// `<= row_pitch` so rows cannot overlap. Call [`Metrics::with_row_pitch`] first when growing
    /// both.
    pub fn with_row_h(mut self, row_h: f32) -> Self {
        self.row_h = positive(row_h, self.row_h).min(self.row_pitch);
        self
    }

    /// Sets the pane title row height (must be finite and positive).
    pub fn with_head_h(mut self, head_h: f32) -> Self {
        self.head_h = positive(head_h, self.head_h);
        self
    }

    /// Sets the font size of the plain pane title (must be finite and positive).
    pub fn with_head_text_size(mut self, head_text_size: f32) -> Self {
        self.head_text_size = positive(head_text_size, self.head_text_size);
        self
    }

    /// Sets the left inset of the plain pane title (must be finite and non-negative).
    pub fn with_head_pad_x(mut self, head_pad_x: f32) -> Self {
        self.head_pad_x = non_neg(head_pad_x, self.head_pad_x);
        self
    }

    /// Sets the width kept free at the right of the plain pane title (must be finite and
    /// non-negative).
    pub fn with_head_right_reserve(mut self, head_right_reserve: f32) -> Self {
        self.head_right_reserve = non_neg(head_right_reserve, self.head_right_reserve);
        self
    }

    /// Sets the hit height of a head switch (must be finite and positive).
    pub fn with_switch_h(mut self, switch_h: f32) -> Self {
        self.switch_h = positive(switch_h, self.switch_h);
        self
    }

    /// Sets the width of an icon-only head switch (must be finite and positive).
    pub fn with_switch_icon_w(mut self, switch_icon_w: f32) -> Self {
        self.switch_icon_w = positive(switch_icon_w, self.switch_icon_w);
        self
    }

    /// Sets the horizontal padding inside a labelled head switch (must be finite and
    /// non-negative).
    pub fn with_switch_pad(mut self, switch_pad: f32) -> Self {
        self.switch_pad = non_neg(switch_pad, self.switch_pad);
        self
    }

    /// Sets the left inset before the first head switch (must be finite and non-negative).
    pub fn with_switch_left(mut self, switch_left: f32) -> Self {
        self.switch_left = non_neg(switch_left, self.switch_left);
        self
    }

    /// Sets the font size of head switch labels (must be finite and positive).
    pub fn with_switch_text_size(mut self, switch_text_size: f32) -> Self {
        self.switch_text_size = positive(switch_text_size, self.switch_text_size);
        self
    }

    /// Sets the icon size of icon-only head switches (must be finite and positive).
    pub fn with_switch_icon_size(mut self, switch_icon_size: f32) -> Self {
        self.switch_icon_size = positive(switch_icon_size, self.switch_icon_size);
        self
    }

    /// Sets the corner radius of a head switch's hover/pressed pill (must be finite and
    /// non-negative).
    pub fn with_switch_radius(mut self, switch_radius: f32) -> Self {
        self.switch_radius = non_neg(switch_radius, self.switch_radius);
        self
    }

    /// Sets the width kept free at the right of the head for its action button (must be finite
    /// and non-negative).
    pub fn with_head_action(mut self, head_action: f32) -> Self {
        self.head_action = non_neg(head_action, self.head_action);
        self
    }

    /// Sets the corner radius of a list row's selection or hover fill (must be finite and
    /// non-negative).
    pub fn with_row_radius(mut self, row_radius: f32) -> Self {
        self.row_radius = non_neg(row_radius, self.row_radius);
        self
    }

    /// Sets the width of the selected-row accent bar (must be finite and non-negative).
    pub fn with_accent_w(mut self, accent_w: f32) -> Self {
        self.accent_w = non_neg(accent_w, self.accent_w);
        self
    }

    /// Sets the top and bottom inset of the selected-row accent bar (must be finite and
    /// non-negative).
    pub fn with_accent_inset(mut self, accent_inset: f32) -> Self {
        self.accent_inset = non_neg(accent_inset, self.accent_inset);
        self
    }

    /// Sets the corner radius of the selected-row accent bar (must be finite and non-negative).
    pub fn with_accent_radius(mut self, accent_radius: f32) -> Self {
        self.accent_radius = non_neg(accent_radius, self.accent_radius);
        self
    }

    /// Sets the total width of the splitter's drag hit rectangle (must be finite and positive).
    pub fn with_splitter_hit_w(mut self, splitter_hit_w: f32) -> Self {
        self.splitter_hit_w = positive(splitter_hit_w, self.splitter_hit_w);
        self
    }

    /// Vertical pitch between consecutive list rows.
    pub const fn row_pitch(&self) -> f32 {
        self.row_pitch
    }

    /// Drawn height of each list row.
    pub const fn row_h(&self) -> f32 {
        self.row_h
    }

    /// Pane title row height.
    pub const fn head_h(&self) -> f32 {
        self.head_h
    }

    /// Plain pane title font size.
    pub const fn head_text_size(&self) -> f32 {
        self.head_text_size
    }

    /// Plain pane title left inset.
    pub const fn head_pad_x(&self) -> f32 {
        self.head_pad_x
    }

    /// Width kept free at the right of the plain pane title.
    pub const fn head_right_reserve(&self) -> f32 {
        self.head_right_reserve
    }

    /// Head switch hit height.
    pub const fn switch_h(&self) -> f32 {
        self.switch_h
    }

    /// Icon-only head switch width.
    pub const fn switch_icon_w(&self) -> f32 {
        self.switch_icon_w
    }

    /// Horizontal padding inside a labelled head switch.
    pub const fn switch_pad(&self) -> f32 {
        self.switch_pad
    }

    /// Left inset before the first head switch.
    pub const fn switch_left(&self) -> f32 {
        self.switch_left
    }

    /// Head switch label font size.
    pub const fn switch_text_size(&self) -> f32 {
        self.switch_text_size
    }

    /// Icon-only head switch icon size.
    pub const fn switch_icon_size(&self) -> f32 {
        self.switch_icon_size
    }

    /// Head switch hover/pressed corner radius.
    pub const fn switch_radius(&self) -> f32 {
        self.switch_radius
    }

    /// Width kept free at the right of the head for its action button.
    pub const fn head_action(&self) -> f32 {
        self.head_action
    }

    /// List row fill corner radius.
    pub const fn row_radius(&self) -> f32 {
        self.row_radius
    }

    /// Selected-row accent bar width.
    pub const fn accent_w(&self) -> f32 {
        self.accent_w
    }

    /// Selected-row accent bar top and bottom inset.
    pub const fn accent_inset(&self) -> f32 {
        self.accent_inset
    }

    /// Selected-row accent bar corner radius.
    pub const fn accent_radius(&self) -> f32 {
        self.accent_radius
    }

    /// Total width of the splitter drag hit rectangle.
    pub const fn splitter_hit_w(&self) -> f32 {
        self.splitter_hit_w
    }

    /// The top title-row strip of `pane`.
    pub fn head_rect(&self, pane: Rect) -> Rect {
        Rect::new(
            pane.x,
            pane.y,
            pane.w.max(0.0),
            self.head_h.min(pane.h.max(0.0)),
        )
    }

    /// The body rectangle of `pane` below its title row.
    pub fn body_rect(&self, pane: Rect) -> Rect {
        let h = (pane.h - self.head_h).max(0.0);
        Rect::new(pane.x, pane.y + self.head_h, pane.w.max(0.0), h)
    }
}

impl Default for Metrics {
    fn default() -> Metrics {
        Metrics::DEFAULT
    }
}

impl From<&Sizes> for Metrics {
    fn from(sizes: &Sizes) -> Metrics {
        Metrics::from_sizes(sizes)
    }
}

impl From<Sizes> for Metrics {
    fn from(sizes: Sizes) -> Metrics {
        Metrics::from_sizes(&sizes)
    }
}

/// Fills the pane's title row (the top `HEAD` px of `r` are the title; the fill covers all of
/// `r`, as the pane background) and writes `title` in it.
pub fn draw_head(p: &mut Painter, pal: &Palette, r: Rect, title: &str) {
    draw_head_with(&Metrics::DEFAULT, p, pal, r, title);
}

/// [`draw_head`] with caller-supplied [`Metrics`].
pub fn draw_head_with(metrics: &Metrics, p: &mut Painter, pal: &Palette, r: Rect, title: &str) {
    p.fill(r, pal.pane);
    p.text(
        Face::Semibold,
        metrics.head_text_size,
        r.x + metrics.head_pad_x,
        r.y + metrics.head_h / 2.0,
        title,
        pal.muted,
        r.w - metrics.head_right_reserve,
    );
}

/// One switch of a pane's head: a face the pane can show instead of the one it shows.
#[derive(Clone, Copy)]
pub struct Switch<'a> {
    pub icon: &'a str,
    pub label: &'a str,
    /// The face shown now.
    pub lit: bool,
    /// The fill behind the switch (hovered, pressed), from the caller's own pointer state.
    pub fill: Option<Rgb>,
}

/// Height of a switch's hit target, and the width of one that is an icon alone.
pub const SWITCH_H: f32 = 28.0;
pub const SWITCH_ICON_W: f32 = 32.0;
const SWITCH_PAD: f32 = 8.0;
const SWITCH_LEFT: f32 = 8.0;
const SWITCH_TEXT: f32 = 12.0;
/// Room kept at a head's right edge for the button that belongs to the face shown (28 wide, 10
/// from the edge). It is kept whatever the face, so the switches do not move between faces.
pub const HEAD_ACTION: f32 = 38.0;

/// The hit rectangles of a head's switches for the widths of their labels: text with a gap round
/// each when `labels`, icons alone otherwise. The first starts at the left of `r`.
pub fn switch_rects(label_w: &[f32], r: Rect, labels: bool) -> Vec<Rect> {
    let mut x = r.x + SWITCH_LEFT;
    label_w
        .iter()
        .map(|w| {
            let w = if labels {
                w + 2.0 * SWITCH_PAD
            } else {
                SWITCH_ICON_W
            };
            let b = Rect::new(x, r.y + (HEAD - SWITCH_H) / 2.0, w, SWITCH_H);
            x += w;
            b
        })
        .collect()
}

/// [`switch_rects`] with caller-supplied [`Metrics`]. Non-finite or negative label widths are
/// treated as `0.0`.
pub fn switch_rects_with(metrics: &Metrics, label_w: &[f32], r: Rect, labels: bool) -> Vec<Rect> {
    let mut x = r.x + metrics.switch_left;
    label_w
        .iter()
        .map(|&w| {
            let w = if labels {
                let lw = if w.is_finite() { w.max(0.0) } else { 0.0 };
                lw + 2.0 * metrics.switch_pad
            } else {
                metrics.switch_icon_w
            };
            let b = Rect::new(
                x,
                r.y + (metrics.head_h - metrics.switch_h) / 2.0,
                w,
                metrics.switch_h,
            );
            x += w;
            b
        })
        .collect()
}

/// Whether labelled switches fit a head `width` wide beside the button of the face shown;
/// icons alone do below that.
pub fn switch_labels_fit(label_w: &[f32], width: f32) -> bool {
    let need: f32 = label_w.iter().map(|w| w + 2.0 * SWITCH_PAD).sum();
    SWITCH_LEFT + need + HEAD_ACTION <= width
}

/// [`switch_labels_fit`] with caller-supplied [`Metrics`]. Returns `false` if `width` is `NaN`
/// or any label width is non-finite; negative label widths are treated as `0.0`.
pub fn switch_labels_fit_with(metrics: &Metrics, label_w: &[f32], width: f32) -> bool {
    if width.is_nan() {
        return false;
    }
    let mut need = 0.0_f32;
    for &w in label_w {
        if !w.is_finite() {
            return false;
        }
        need += w.max(0.0) + 2.0 * metrics.switch_pad;
    }
    metrics.switch_left + need + metrics.head_action <= width
}

/// Which head switch contains `(x, y)` for the given label widths and pane rectangle, using
/// caller-supplied [`Metrics`].
pub fn switch_at_with(
    metrics: &Metrics,
    label_w: &[f32],
    r: Rect,
    labels: bool,
    x: f32,
    y: f32,
) -> Option<usize> {
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    switch_rects_with(metrics, label_w, r, labels)
        .iter()
        .position(|b| b.contains(x, y))
}

/// Fills the pane as [`draw_head`] does and puts `switches` in the title row in place of its
/// word: their names while they fit beside the button of the face shown, their icons alone
/// when they do not. The lit one is in the text colour with an accent line under it. Returns
/// each switch's rectangle, in order, for the caller to record as hits; the button on the right
/// is the caller's.
pub fn draw_head_switches(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    switches: &[Switch],
) -> Vec<Rect> {
    draw_head_switches_with(&Metrics::DEFAULT, p, pal, r, switches)
}

/// [`draw_head_switches`] with caller-supplied [`Metrics`].
pub fn draw_head_switches_with(
    metrics: &Metrics,
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    switches: &[Switch],
) -> Vec<Rect> {
    p.fill(r, pal.pane);
    let widths: Vec<f32> = switches
        .iter()
        .map(|s| p.measure(Face::Semibold, metrics.switch_text_size, s.label))
        .collect();
    let labels = switch_labels_fit_with(metrics, &widths, r.w);
    let rects = switch_rects_with(metrics, &widths, r, labels);
    for (s, b) in switches.iter().zip(&rects) {
        if let Some(fill) = s.fill {
            p.rbox(*b, metrics.switch_radius, fill);
        }
        let color = if s.lit { pal.text } else { pal.muted };
        if labels {
            p.text(
                Face::Semibold,
                metrics.switch_text_size,
                b.x + metrics.switch_pad,
                b.cy(),
                s.label,
                color,
                (b.w - 2.0 * metrics.switch_pad).max(0.0),
            );
        } else {
            p.icon(s.icon, metrics.switch_icon_size, b.cx(), b.cy(), color);
        }
        if s.lit {
            let (x, w) = if labels {
                (
                    b.x + metrics.switch_pad,
                    (b.w - 2.0 * metrics.switch_pad).max(0.0),
                )
            } else {
                (b.x + 6.0, (b.w - 12.0).max(0.0))
            };
            p.fill(Rect::new(x, r.y + metrics.head_h - 4.0, w, 2.0), pal.accent);
        }
    }
    rects
}

/// The rectangle of list row `index` inside `list` at vertical scroll offset `scroll`, using
/// caller-supplied [`Metrics`].
pub fn row_rect_with(metrics: &Metrics, list: Rect, index: usize, scroll: f32) -> Rect {
    let scroll = if scroll.is_finite() { scroll } else { 0.0 };
    Rect::new(
        list.x,
        list.y + index as f32 * metrics.row_pitch - scroll,
        list.w.max(0.0),
        metrics.row_h,
    )
}

/// Which row in a list of `count` rows inside `list` (scrolled by `scroll`) contains `(x, y)`,
/// using caller-supplied [`Metrics`]. Points in the gap between `row_h` and `row_pitch` or
/// outside `list` return `None`.
pub fn row_at_with(
    metrics: &Metrics,
    list: Rect,
    count: usize,
    scroll: f32,
    x: f32,
    y: f32,
) -> Option<usize> {
    if count == 0 || !scroll.is_finite() || !x.is_finite() || !y.is_finite() {
        return None;
    }
    if !list.contains(x, y) {
        return None;
    }
    let rel = y - list.y + scroll;
    if rel < 0.0 {
        return None;
    }
    let index = (rel / metrics.row_pitch).floor() as usize;
    if index >= count {
        return None;
    }
    let in_row = rel - index as f32 * metrics.row_pitch;
    (in_row < metrics.row_h).then_some(index)
}

/// The background of a list row: the selected look (with the accent bar), the hover or pressed
/// fill, or nothing.
pub fn draw_row_fill(
    p: &mut Painter,
    pal: &Palette,
    row: Rect,
    hovered: bool,
    pressed: bool,
    selected: bool,
) {
    draw_row_fill_with(&Metrics::DEFAULT, p, pal, row, hovered, pressed, selected);
}

/// [`draw_row_fill`] with caller-supplied [`Metrics`].
#[allow(clippy::too_many_arguments)]
pub fn draw_row_fill_with(
    metrics: &Metrics,
    p: &mut Painter,
    pal: &Palette,
    row: Rect,
    hovered: bool,
    pressed: bool,
    selected: bool,
) {
    if selected {
        p.rbox(row, metrics.row_radius, pal.on);
        let accent_h = (row.h - 2.0 * metrics.accent_inset).max(0.0);
        if metrics.accent_w > 0.0 && accent_h > 0.0 {
            p.rbox(
                Rect::new(
                    row.x,
                    row.y + metrics.accent_inset,
                    metrics.accent_w,
                    accent_h,
                ),
                metrics.accent_radius,
                pal.accent,
            );
        }
    } else if hovered {
        p.rbox(
            row,
            metrics.row_radius,
            if pressed { pal.press } else { pal.hover },
        );
    }
}

/// Computes the drag hit rectangle of a pane's inner splitter without a [`Painter`], at display
/// scale `scale`. Matches [`draw_splitter_with`].
pub fn splitter_rect_with(metrics: &Metrics, r: Rect, right_edge: bool, scale: f32) -> Rect {
    let px = if scale.is_finite() && scale > 0.0 {
        1.0 / scale
    } else {
        1.0
    };
    let x = if right_edge { r.right() - px } else { r.x };
    Rect::new(
        x - metrics.splitter_hit_w / 2.0,
        r.y,
        metrics.splitter_hit_w,
        r.h,
    )
}

/// The splitter on a pane's inner edge, and the hairline that marks it. `right_edge` is true for
/// a pane on the left (whose inner edge is its right side). Returns the rectangle to hit-test
/// for the drag.
pub fn draw_splitter(p: &mut Painter, pal: &Palette, r: Rect, right_edge: bool, hot: bool) -> Rect {
    draw_splitter_with(&Metrics::DEFAULT, p, pal, r, right_edge, hot)
}

/// [`draw_splitter`] with caller-supplied [`Metrics`].
pub fn draw_splitter_with(
    metrics: &Metrics,
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    right_edge: bool,
    hot: bool,
) -> Rect {
    let px = p.px();
    let x = if right_edge { r.right() - px } else { r.x };
    if hot {
        p.fill(Rect::new(x - px, r.y, 3.0 * px, r.h), pal.accent);
    } else {
        p.fill(Rect::new(x, r.y, px, r.h), pal.line);
    }
    Rect::new(
        x - metrics.splitter_hit_w / 2.0,
        r.y,
        metrics.splitter_hit_w,
        r.h,
    )
}

#[cfg(test)]
#[path = "pane_metrics_tests.rs"]
mod metrics_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::Gfx;
    use crate::theme::LIGHT;
    use mdshared_text::Bitmap;

    const NAMES: [&str; 3] = ["Files", "Functions", "Notes"];

    fn switches(lit: usize) -> Vec<Switch<'static>> {
        NAMES
            .iter()
            .enumerate()
            .map(|(i, label)| Switch {
                icon: crate::glyph::FOLDER,
                label,
                lit: i == lit,
                fill: None,
            })
            .collect()
    }

    fn widths() -> Vec<f32> {
        let mut bmp = Bitmap::new(8, 8);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        NAMES
            .iter()
            .map(|n| p.measure(Face::Semibold, SWITCH_TEXT, n))
            .collect()
    }

    fn head(width: f32, lit: usize) -> (Bitmap, Vec<Rect>) {
        let mut bmp = Bitmap::new(width as u32, HEAD as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        let r = Rect::new(0.0, 0.0, width, HEAD);
        let rects = draw_head_switches(&mut p, &LIGHT, r, &switches(lit));
        (bmp, rects)
    }

    fn pixel(bmp: &Bitmap, x: usize, y: usize) -> [u8; 4] {
        let at = (y * bmp.width as usize + x) * 4;
        bmp.pixels[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn names_show_while_they_fit_beside_the_button_and_icons_alone_below() {
        let w = widths();
        let full: f32 = w.iter().map(|w| w + 16.0).sum::<f32>() + SWITCH_LEFT + HEAD_ACTION;
        // The plan's "about 210" was measured with Segoe UI, Windows's interface font. Other
        // systems draw these names in their own fonts (DejaVu Sans on a bare Linux needs 231
        // px), so there the number only has to fall between the two widths drawn below, which
        // keeps both sides of the rule seen on every system.
        #[cfg(windows)]
        assert!(
            (200.0..=215.0).contains(&full),
            "the names need {full} px: the plan's 'about 210'"
        );
        assert!(
            160.0 < full && full < 300.0,
            "the names need {full} px: between the narrow head and the wide one"
        );
        assert!(switch_labels_fit(&w, 300.0));
        assert!(switch_labels_fit(&w, full));
        assert!(!switch_labels_fit(&w, full - 1.0));
        assert!(!switch_labels_fit(&w, 160.0));
        let (_, wide) = head(300.0, 0);
        let (_, narrow) = head(160.0, 0);
        assert!(wide.iter().all(|b| b.w > SWITCH_ICON_W), "{wide:?}");
        assert!(narrow.iter().all(|b| b.w == SWITCH_ICON_W), "{narrow:?}");
    }

    #[test]
    fn the_switches_stay_clear_of_the_button_and_of_each_other_at_every_width() {
        for width in 160..=520 {
            let width = width as f32;
            let (_, rects) = head(width, 1);
            assert_eq!(rects.len(), 3);
            for pair in rects.windows(2) {
                assert!(pair[0].right() <= pair[1].x, "{width}: {pair:?}");
            }
            let last = rects.last().unwrap();
            assert!(last.right() <= width - HEAD_ACTION, "{width}: {last:?}");
            assert!(rects[0].x >= 0.0);
            assert!(
                rects
                    .iter()
                    .all(|b| b.h == SWITCH_H && b.y >= 0.0 && b.bottom() <= HEAD)
            );
        }
    }

    #[test]
    fn only_the_lit_switch_has_the_accent_line_under_it() {
        for width in [160.0, 300.0] {
            for lit in 0..3 {
                let (bmp, rects) = head(width, lit);
                let mut reference = Bitmap::new(4, 4);
                let mut gfx = Gfx::new();
                Painter::new(&mut reference, &mut gfx, 1.0)
                    .fill(Rect::new(0.0, 0.0, 4.0, 4.0), LIGHT.accent);
                let accent = pixel(&reference, 1, 1);
                let y = (HEAD - 3.5) as usize;
                for (i, b) in rects.iter().enumerate() {
                    let marked = pixel(&bmp, b.cx() as usize, y) == accent;
                    assert_eq!(marked, i == lit, "width {width}, lit {lit}, switch {i}");
                }
            }
        }
    }

    #[test]
    fn the_plain_head_draws_a_title_and_no_switch_line() {
        let mut bmp = Bitmap::new(300, HEAD as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        draw_head(&mut p, &LIGHT, Rect::new(0.0, 0.0, 300.0, HEAD), "FILES");
        let mut reference = Bitmap::new(4, 4);
        Painter::new(&mut reference, &mut gfx, 1.0)
            .fill(Rect::new(0.0, 0.0, 4.0, 4.0), LIGHT.accent);
        let accent = pixel(&reference, 1, 1);
        let y = (HEAD - 3.5) as usize;
        assert!((0..300).all(|x| pixel(&bmp, x, y) != accent));
        // The word is where it was: muted ink at the left, not a switch's box.
        let ink = (16..60).any(|x| (8..32).any(|y| pixel(&bmp, x, y) != pixel(&bmp, 299, 0)));
        assert!(ink);
    }
}
