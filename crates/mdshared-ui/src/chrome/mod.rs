//! The pieces of the title row every application with this look shares: its height, the window
//! caption buttons, the tab strip's widths and one tab's drawing, and the fill behind a button.
//! The caller owns the layout and hit recording; these functions take plain values and rectangles.
//!
//! Each sizing constant has a matching field on [`Metrics`] whose [`Default`] is today's values,
//! and every layout, hit-test and drawing function has a `*_with` counterpart that reads a
//! caller-supplied [`Metrics`] (and, for tabs, a [`TabStyle`] for vertical placement, icon,
//! close-button visibility and fills). The plain functions delegate with [`Metrics::DEFAULT`] and
//! [`TabStyle::DEFAULT`], so existing applications draw unchanged.
//!
//! Deliberately not here: a window loop, hit recording, tab reordering or drag state, or reading
//! a skin or theme file.

mod metrics;
pub use metrics::*;

use crate::anim::{Animator, AsId, Id, document};
use crate::gfx::{Face, Painter, Rect, Rgb, mix};
use crate::glyph;
use crate::theme::Palette;

/// The fill behind a button: pressed, hovered, toggled on, or none. `pressed` is "the press that
/// is held started on this button"; it only shows while the pointer is still over it.
pub fn button_fill(
    pal: &Palette,
    hovered: bool,
    pressed: bool,
    on: bool,
    open: bool,
) -> Option<Rgb> {
    if open || (pressed && hovered) {
        Some(pal.press)
    } else if hovered {
        Some(if on {
            mix(pal.on, pal.text, 0.06)
        } else {
            pal.hover
        })
    } else if on {
        Some(pal.on)
    } else {
        None
    }
}

/// The three window caption buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WinButton {
    Min,
    Max,
    Close,
}

/// The rectangle of caption button number `n` counted from the right edge (0 is the one at the
/// edge) of a title row whose right edge is `right`.
pub fn win_button_rect(right: f32, n: usize) -> Rect {
    win_button_rect_with(&Metrics::DEFAULT, right, n)
}

/// [`win_button_rect`] with caller-supplied [`Metrics`].
pub fn win_button_rect_with(metrics: &Metrics, right: f32, n: usize) -> Rect {
    Rect::new(
        right - (n as f32 + 1.0) * metrics.win_btn_w,
        0.0,
        metrics.win_btn_w,
        metrics.title_h,
    )
}

/// Which caption button contains `(x, y)` in a title row whose right edge is `right`, using
/// caller-supplied [`Metrics`]: 0 from the right is [`WinButton::Close`], 1 is [`WinButton::Max`],
/// 2 is [`WinButton::Min`].
pub fn win_button_at_with(metrics: &Metrics, right: f32, x: f32, y: f32) -> Option<WinButton> {
    if !right.is_finite() || !x.is_finite() || !y.is_finite() {
        return None;
    }
    for (n, kind) in [
        (0, WinButton::Close),
        (1, WinButton::Max),
        (2, WinButton::Min),
    ] {
        if win_button_rect_with(metrics, right, n).contains(x, y) {
            return Some(kind);
        }
    }
    None
}

/// Draws one caption button into `b`. `maximized` picks the restore glyph for `Max`.
pub fn draw_win_button(
    p: &mut Painter,
    pal: &Palette,
    kind: WinButton,
    b: Rect,
    maximized: bool,
    hovered: bool,
    pressed: bool,
) {
    draw_win_button_with(
        &Metrics::DEFAULT,
        p,
        pal,
        kind,
        b,
        maximized,
        hovered,
        pressed,
    );
}

/// [`draw_win_button`] with caller-supplied [`Metrics`].
#[allow(clippy::too_many_arguments)]
pub fn draw_win_button_with(
    metrics: &Metrics,
    p: &mut Painter,
    pal: &Palette,
    kind: WinButton,
    b: Rect,
    maximized: bool,
    hovered: bool,
    pressed: bool,
) {
    let g = match kind {
        WinButton::Close => glyph::WIN_CLOSE,
        WinButton::Max if maximized => glyph::WIN_RESTORE,
        WinButton::Max => glyph::WIN_MAX,
        WinButton::Min => glyph::WIN_MIN,
    };
    let pressed = pressed && hovered;
    let mut color = pal.text;
    if kind == WinButton::Close && hovered {
        p.fill(
            b,
            if pressed {
                mix(pal.danger, [0, 0, 0], 0.15)
            } else {
                pal.danger
            },
        );
        color = [255, 255, 255];
    } else if hovered {
        p.fill(b, if pressed { pal.press } else { pal.hover });
    }
    p.icon(g, metrics.win_btn_icon, b.cx(), b.cy(), color);
}

/// Derived horizontal tab geometry from [`Metrics`]. Keeps today's exact positions at
/// [`Metrics::DEFAULT`] (`icon_offset = 19.0`, `label_left = 34.0`, `close_size = 20.0`,
/// `close_offset = 29.0`, `close_reserve = 30.0`, `tiny_w = 64.0`, `natural_extra = 74.0`) while
/// scaling positions and reserved label width cleanly when `tab_icon_size` or `tab_close_size`
/// changes.
struct TabLayout {
    tab_h: f32,
    icon_offset: f32,
    label_left: f32,
    close_size: f32,
    close_offset: f32,
    close_reserve: f32,
    tiny_w: f32,
    natural_extra: f32,
}

impl TabLayout {
    /// Width below which a tab hides its label and centres its icon. When the tab cannot show a
    /// close button (`closable == false`), the threshold does not reserve close-button space.
    fn tiny_w_for(&self, closable: bool) -> f32 {
        if closable {
            self.tiny_w
        } else {
            self.label_left + LABEL_RIGHT_PAD
        }
    }
}

const ICON_LEFT_PAD: f32 = 12.5;
const ICON_LABEL_GAP: f32 = 8.5;
const CLOSE_RIGHT_PAD: f32 = 9.0;
const CLOSE_LABEL_GAP: f32 = 1.0;
const LABEL_RIGHT_PAD: f32 = 12.0;
const NATURAL_EXTRA_PAD: f32 = 10.0;

fn tab_layout(metrics: &Metrics) -> TabLayout {
    let top_inset = metrics.tab_top_inset.min(metrics.title_h);
    let tab_h = (metrics.title_h - top_inset).max(0.0);
    let icon_s = metrics.tab_icon_size;
    let close_size = metrics.tab_close_size.min(tab_h);
    let icon_offset = ICON_LEFT_PAD + icon_s / 2.0;
    let label_left = ICON_LEFT_PAD + icon_s + ICON_LABEL_GAP;
    let close_offset = close_size + CLOSE_RIGHT_PAD;
    let close_reserve = close_offset + CLOSE_LABEL_GAP;
    let tiny_w = label_left + close_reserve;
    let natural_extra = tiny_w + NATURAL_EXTRA_PAD;
    TabLayout {
        tab_h,
        icon_offset,
        label_left,
        close_size,
        close_offset,
        close_reserve,
        tiny_w,
        natural_extra,
    }
}

/// The width a tab with this label would like, before `tab_widths` fits them to the row.
pub fn tab_natural_width(p: &mut Painter, label: &str) -> f32 {
    tab_natural_width_with(&Metrics::DEFAULT, p, label)
}

/// [`tab_natural_width`] with caller-supplied [`Metrics`].
pub fn tab_natural_width_with(metrics: &Metrics, p: &mut Painter, label: &str) -> f32 {
    let layout = tab_layout(metrics);
    p.measure(Face::Semibold, metrics.tab_text_size, label) + layout.natural_extra
}

/// Widths for tabs that would like `natural` px each, fitting in `avail`: each between
/// `TAB_MIN` and `TAB_MAX`; when they do not fit, the widest are capped first (so short labels
/// keep their size), then all shrink evenly down to `TAB_FLOOR`.
pub fn tab_widths(natural: &[f32], avail: f32) -> Vec<f32> {
    let wants: Vec<f32> = natural
        .iter()
        .map(|w| w.clamp(TAB_MIN, TAB_MAX).round())
        .collect();
    let sum: f32 = wants.iter().sum();
    if sum <= avail || wants.is_empty() {
        return wants;
    }
    let fits = |cap: f32| wants.iter().map(|w| w.min(cap)).sum::<f32>() <= avail;
    let (mut lo, mut hi) = (TAB_FLOOR, TAB_MAX);
    if !fits(lo) {
        return vec![TAB_FLOOR; wants.len()];
    }
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let cap = lo.floor();
    wants.iter().map(|w| w.min(cap)).collect()
}

/// [`tab_widths`] with caller-supplied [`Metrics`].
///
/// If `metrics` has `tab_min < tab_floor` or `tab_max < tab_min`, the bounds are ordered as
/// `floor <= min <= max`. Each returned width stays within `floor..=max` (including when `floor`,
/// `min` or `max` are fractional). Non-finite entries in `natural` clamp to `min` (or `max` for
/// `+inf`), and a non-finite or non-positive `avail` returns `floor` for every tab.
pub fn tab_widths_with(metrics: &Metrics, natural: &[f32], avail: f32) -> Vec<f32> {
    if natural.is_empty() {
        return Vec::new();
    }
    let floor = metrics.tab_floor;
    let min = metrics.tab_min.max(floor);
    let max = metrics.tab_max.max(min);
    if !avail.is_finite() || avail <= 0.0 {
        return vec![floor; natural.len()];
    }
    let wants: Vec<f32> = natural
        .iter()
        .map(|&w| {
            if w.is_finite() {
                w.clamp(min, max).round().clamp(min, max)
            } else if w.is_sign_positive() && w.is_infinite() {
                max
            } else {
                min
            }
        })
        .collect();
    let sum: f32 = wants.iter().sum();
    if sum <= avail {
        return wants;
    }
    let fits = |cap: f32| wants.iter().map(|w| w.min(cap)).sum::<f32>() <= avail;
    let (mut lo, mut hi) = (floor, max);
    if !fits(lo) {
        return vec![floor; wants.len()];
    }
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let cap = lo.floor().clamp(floor, max);
    wants.iter().map(|w| w.min(cap)).collect()
}

/// What decides how one tab looks.
#[derive(Clone, Copy, Debug, Default)]
pub struct TabState {
    pub active: bool,
    /// The pointer is over the tab or its close button.
    pub hovered: bool,
    /// The tab is being dragged to a new place.
    pub dragging: bool,
    /// The file is gone: warning glyph, struck-through label.
    pub missing: bool,
    /// The next tab is quiet too (not active, not hovered), so a hairline separates the two.
    pub next_quiet: bool,
    pub close_hovered: bool,
    /// A press that started on this tab's close button is held.
    pub close_pressed: bool,
    /// The tab is pinned: a pin stands where the close button would, always shown, and
    /// pressing it unpins the tab.
    pub pinned: bool,
}

/// Where one drawn tab can be hit: the tab, and its close button when shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabDrawn {
    pub tab: Rect,
    pub close: Option<Rect>,
}

/// Computes the hit rectangles of one tab (the tab body and, when shown, its close or pin button)
/// without a [`Painter`]. [`draw_tab_with`] and [`draw_tab_animated_with`] use this exact geometry.
pub fn tab_rects_with(
    metrics: &Metrics,
    x: f32,
    w: f32,
    s: &TabState,
    style: &TabStyle<'_>,
) -> TabDrawn {
    let top_inset = metrics.tab_top_inset.min(metrics.title_h);
    let layout = tab_layout(metrics);
    let tab = Rect::new(x, style.y + top_inset, w, layout.tab_h);
    let cy = tab.cy();
    let show_close = style.closable && (s.active || s.hovered || s.pinned) && w >= layout.tiny_w;
    let close = show_close.then(|| {
        let cs = layout.close_size;
        Rect::new(x + w - layout.close_offset, cy - cs / 2.0, cs, cs)
    });
    TabDrawn { tab, close }
}

/// Draws the tab at `x`, `w` wide, in a title row `row_w` wide. The caller sets the clip that
/// cuts off tabs which do not fit and records the hits (the tab first, then the close button).
pub fn draw_tab(
    p: &mut Painter,
    pal: &Palette,
    x: f32,
    w: f32,
    row_w: f32,
    label: &str,
    s: &TabState,
) -> TabDrawn {
    draw_tab_with(
        &Metrics::DEFAULT,
        p,
        pal,
        x,
        w,
        row_w,
        label,
        s,
        &TabStyle::DEFAULT,
    )
}

/// [`draw_tab`] with caller-supplied [`Metrics`] and per-tab [`TabStyle`] overrides (vertical
/// placement `y`, icon, close-button visibility, active and row fills).
#[allow(clippy::too_many_arguments)]
pub fn draw_tab_with(
    metrics: &Metrics,
    p: &mut Painter,
    pal: &Palette,
    x: f32,
    w: f32,
    row_w: f32,
    label: &str,
    s: &TabState,
    style: &TabStyle<'_>,
) -> TabDrawn {
    let drawn_rects = tab_rects_with(metrics, x, w, s, style);
    let tab = drawn_rects.tab;
    let row_y = style.y;
    let row_bottom = row_y + metrics.title_h;
    if s.active {
        let active_fill = style.active_fill.unwrap_or(pal.bar);
        let r = metrics.tab_radius;
        // The active tab joins the bar: square bottom, outward curves where it meets it.
        let old = p.clip(Rect::new(0.0, row_y, row_w, metrics.title_h));
        // The box runs on below the row by its radius (and a device pixel, for the rounding), so
        // that its own bottom corners are cut off whole and do not nibble at the tab's sides just
        // above the bar.
        p.rbox(Rect::new(x, tab.y, w, tab.h + r + p.px()), r, active_fill);
        if r > 0.0 {
            for (cx, sq) in [(x - r, x - r), (x + w + r, x + w)] {
                let corner = Rect::new(sq, row_bottom - r, r, r);
                let circle = Rect::new(cx - r, row_bottom - 2.0 * r, 2.0 * r, 2.0 * r);
                let Some(row_fill) = style.row_fill else {
                    // What the row holds inside the curve stays: a frosted title row, or the
                    // hover fill of the tab beside this one. Its flat colour painted there
                    // would show as a small square between the two tabs.
                    p.fill_outside(corner, circle, r, active_fill);
                    continue;
                };
                let o2 = p.clip(corner);
                p.fill(corner, active_fill);
                p.rbox(circle, r, row_fill);
                p.restore(o2);
            }
        }
        p.restore(old);
    } else if s.hovered || s.dragging {
        p.rbox(
            Rect::new(
                x + 2.0,
                tab.y + 3.0,
                (w - 4.0).max(0.0),
                (tab.h - 6.0).max(0.0),
            ),
            metrics.tab_hover_radius,
            pal.hover,
        );
    } else if s.next_quiet {
        // A hairline between two quiet tabs.
        let px = p.px();
        let line_h = 16.0_f32.min(tab.h);
        p.fill(
            Rect::new(x + w - px, tab.cy() - line_h / 2.0, px, line_h),
            pal.line,
        );
    }
    let layout = tab_layout(metrics);
    let cy = tab.cy();
    let show_close = drawn_rects.close.is_some();
    let tiny = w < layout.tiny_w_for(style.closable);
    let icon_x = if tiny {
        x + w / 2.0
    } else {
        x + layout.icon_offset
    };
    let (g, gc) = if s.missing {
        (glyph::WARN, pal.warn)
    } else {
        let g = style.icon.unwrap_or(glyph::DOC);
        let gc = style
            .icon_color
            .unwrap_or(if s.active { pal.accent } else { pal.muted });
        (g, gc)
    };
    p.icon(g, metrics.tab_icon_size, icon_x, cy, gc);
    if !tiny {
        let tx = x + layout.label_left;
        let max = w
            - layout.label_left
            - if show_close {
                layout.close_reserve
            } else {
                LABEL_RIGHT_PAD
            };
        let (face, color) = if s.active {
            (Face::Semibold, pal.text)
        } else if s.hovered {
            (Face::Ui, pal.text)
        } else {
            (Face::Ui, pal.muted)
        };
        let color = if s.missing { pal.faint } else { color };
        let drawn = p.text(face, metrics.tab_text_size, tx, cy, label, color, max);
        if s.missing {
            let px = p.px().max(1.0);
            p.fill(Rect::new(tx, cy + 0.5, drawn, px), pal.faint);
        }
    }
    if let Some(b) = drawn_rects.close {
        if let Some(fill) = button_fill(pal, s.close_hovered, s.close_pressed, false, false) {
            p.rbox(b, metrics.close_radius, fill);
        }
        let (g, size) = if s.pinned {
            (glyph::PIN, 12.0)
        } else {
            (glyph::CLOSE, 8.5)
        };
        p.icon(
            g,
            size,
            b.cx(),
            b.cy(),
            if s.close_hovered { pal.text } else { pal.muted },
        );
    }
    drawn_rects
}

/// Computes the hit rectangle of the new-tab button after the last tab (which ended at `x`) in a
/// row whose top is `y`, without a [`Painter`].
pub fn new_tab_button_rect_with(metrics: &Metrics, x: f32, avail: f32, y: f32) -> Rect {
    let row_y = if y.is_finite() { y } else { 0.0 };
    let top_inset = metrics.tab_top_inset.min(metrics.title_h);
    let cy = row_y + top_inset + (metrics.title_h - top_inset).max(0.0) / 2.0;
    let btn = metrics.new_tab_btn;
    Rect::new(
        (x + 4.0).min(metrics.tabs_x + avail + 4.0),
        (cy - btn / 2.0).round(),
        btn,
        btn,
    )
}

/// Draws the new-tab button after the last tab (which ended at `x`) and returns its rectangle.
/// `avail` is the width the tabs had, so the button stays inside it when they are crowded.
pub fn draw_new_tab_button(
    p: &mut Painter,
    pal: &Palette,
    x: f32,
    avail: f32,
    hovered: bool,
    pressed: bool,
) -> Rect {
    draw_new_tab_button_with(&Metrics::DEFAULT, p, pal, x, avail, 0.0, hovered, pressed)
}

/// [`draw_new_tab_button`] with caller-supplied [`Metrics`] and row top `y`.
#[allow(clippy::too_many_arguments)]
pub fn draw_new_tab_button_with(
    metrics: &Metrics,
    p: &mut Painter,
    pal: &Palette,
    x: f32,
    avail: f32,
    y: f32,
    hovered: bool,
    pressed: bool,
) -> Rect {
    let b = new_tab_button_rect_with(metrics, x, avail, y);
    if let Some(fill) = button_fill(pal, hovered, pressed, false, false) {
        p.rbox(b, metrics.new_tab_radius, fill);
    }
    p.icon(glyph::PLUS, 12.0, b.cx(), b.cy() - 0.5, pal.text);
    b
}

// ---- with motion -------------------------------------------------------------------------------
//
// The hover look of each piece fades in and out by `anim::document::HOVER` (roadmap D4). A press
// shows at once, as on Windows. At rest each of these calls its plain function as it is, so a
// window that does not animate (or a frame after the fade) draws exactly what it drew before;
// only between the two ends is the hover look laid over the rest look at its opacity.

/// [`button_fill`] with motion: the fill to draw and its opacity, `None` for none. The hover
/// colour fades in over the rest look (none, or `on`); a press and an open menu are at once.
/// `id` names the button in `anim`.
#[allow(clippy::too_many_arguments)]
pub fn button_fill_animated(
    anim: &mut Animator,
    id: impl AsId,
    pal: &Palette,
    hovered: bool,
    pressed: bool,
    on: bool,
    open: bool,
) -> Option<(Rgb, f32)> {
    let t = anim.toggle(Id::new(id).with("hover"), hovered, document::HOVER);
    if open || (pressed && hovered) || t >= 1.0 || t <= 0.0 {
        // At the ends the look is the fade's, not the pointer's: on the frame a hover begins
        // (t = 0) it is still the rest look.
        let lit = if open || (pressed && hovered) {
            hovered
        } else {
            t > 0.0
        };
        // A press shows while the pointer is on the button only.
        return button_fill(pal, lit, pressed && hovered, on, open).map(|c| (c, 1.0));
    }
    let lit = button_fill(pal, true, false, on, false).unwrap_or(pal.hover);
    match button_fill(pal, false, false, on, false) {
        Some(rest) => Some((mix(rest, lit, t), 1.0)),
        None => Some((lit, t)),
    }
}

/// [`draw_win_button`] with motion: the hover fill (red for Close, its glyph turning white)
/// fades in and out. `id` names the button in `anim`.
#[allow(clippy::too_many_arguments)]
pub fn draw_win_button_animated(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    kind: WinButton,
    b: Rect,
    maximized: bool,
    hovered: bool,
    pressed: bool,
) {
    draw_win_button_animated_with(
        &Metrics::DEFAULT,
        p,
        pal,
        anim,
        id,
        kind,
        b,
        maximized,
        hovered,
        pressed,
    );
}

/// [`draw_win_button_animated`] with caller-supplied [`Metrics`].
#[allow(clippy::too_many_arguments)]
pub fn draw_win_button_animated_with(
    metrics: &Metrics,
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    kind: WinButton,
    b: Rect,
    maximized: bool,
    hovered: bool,
    pressed: bool,
) {
    let t = anim.toggle(Id::new(id).with("hover"), hovered, document::HOVER);
    if (pressed && hovered) || t >= 1.0 || t <= 0.0 {
        let lit = (pressed && hovered) || t > 0.0;
        return draw_win_button_with(metrics, p, pal, kind, b, maximized, lit, pressed);
    }
    let g = match kind {
        WinButton::Close => glyph::WIN_CLOSE,
        WinButton::Max if maximized => glyph::WIN_RESTORE,
        WinButton::Max => glyph::WIN_MAX,
        WinButton::Min => glyph::WIN_MIN,
    };
    let color = if kind == WinButton::Close {
        p.fill_a(b, pal.danger, t);
        mix(pal.text, [255, 255, 255], t)
    } else {
        p.fill_a(b, pal.hover, t);
        pal.text
    };
    p.icon(g, metrics.win_btn_icon, b.cx(), b.cy(), color);
}

/// [`draw_tab`] with motion: a quiet tab's hover fill and its label's colour fade in and out,
/// and the hairline beside it the other way. The active tab, a dragged one and the close
/// button's own hover are as [`draw_tab`] draws them; the close button shows while the tab is
/// hovered, at once. `id` names the tab in `anim` (its document, not its place, so a tab that
/// moves keeps its fade).
#[allow(clippy::too_many_arguments)]
pub fn draw_tab_animated(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    x: f32,
    w: f32,
    row_w: f32,
    label: &str,
    s: &TabState,
) -> TabDrawn {
    draw_tab_animated_with(
        &Metrics::DEFAULT,
        p,
        pal,
        anim,
        id,
        x,
        w,
        row_w,
        label,
        s,
        &TabStyle::DEFAULT,
    )
}

/// [`draw_tab_animated`] with caller-supplied [`Metrics`] and [`TabStyle`].
#[allow(clippy::too_many_arguments)]
pub fn draw_tab_animated_with(
    metrics: &Metrics,
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    x: f32,
    w: f32,
    row_w: f32,
    label: &str,
    s: &TabState,
    style: &TabStyle<'_>,
) -> TabDrawn {
    let quiet = !s.active && !s.dragging;
    let t = anim.toggle(Id::new(id).with("hover"), s.hovered, document::HOVER);
    // A quiet hovered tab at t = 0 (the frame its hover begins) takes the way below, which then
    // draws the rest look with the close button, shown at once.
    if !quiet || t >= 1.0 || (t <= 0.0 && !s.hovered) {
        let s = TabState {
            hovered: s.hovered || (quiet && t >= 1.0),
            ..*s
        };
        return draw_tab_with(metrics, p, pal, x, w, row_w, label, &s, style);
    }
    let drawn_rects = tab_rects_with(metrics, x, w, s, style);
    let tab = drawn_rects.tab;
    p.rbox_a(
        Rect::new(
            x + 2.0,
            tab.y + 3.0,
            (w - 4.0).max(0.0),
            (tab.h - 6.0).max(0.0),
        ),
        metrics.tab_hover_radius,
        pal.hover,
        t,
    );
    if s.next_quiet {
        let px = p.px();
        let line_h = 16.0_f32.min(tab.h);
        p.fill_a(
            Rect::new(x + w - px, tab.cy() - line_h / 2.0, px, line_h),
            pal.line,
            1.0 - t,
        );
    }
    let layout = tab_layout(metrics);
    let cy = tab.cy();
    let show_close = drawn_rects.close.is_some();
    let tiny = w < layout.tiny_w_for(style.closable);
    let icon_x = if tiny {
        x + w / 2.0
    } else {
        x + layout.icon_offset
    };
    let (g, gc) = if s.missing {
        (glyph::WARN, pal.warn)
    } else {
        let g = style.icon.unwrap_or(glyph::DOC);
        let gc = style.icon_color.unwrap_or(pal.muted);
        (g, gc)
    };
    p.icon(g, metrics.tab_icon_size, icon_x, cy, gc);
    if !tiny {
        let tx = x + layout.label_left;
        let max = w
            - layout.label_left
            - if show_close {
                layout.close_reserve
            } else {
                LABEL_RIGHT_PAD
            };
        let color = if s.missing {
            pal.faint
        } else {
            mix(pal.muted, pal.text, t)
        };
        let drawn = p.text(Face::Ui, metrics.tab_text_size, tx, cy, label, color, max);
        if s.missing {
            let px = p.px().max(1.0);
            p.fill(Rect::new(tx, cy + 0.5, drawn, px), pal.faint);
        }
    }
    if let Some(b) = drawn_rects.close {
        if let Some(fill) = button_fill(pal, s.close_hovered, s.close_pressed, false, false) {
            p.rbox(b, metrics.close_radius, fill);
        }
        let (g, size) = if s.pinned {
            (glyph::PIN, 12.0)
        } else {
            (glyph::CLOSE, 8.5)
        };
        p.icon(
            g,
            size,
            b.cx(),
            b.cy(),
            if s.close_hovered { pal.text } else { pal.muted },
        );
    }
    drawn_rects
}

/// [`draw_new_tab_button`] with motion: its hover fill fades in and out. `id` names it in
/// `anim`.
#[allow(clippy::too_many_arguments)]
pub fn draw_new_tab_button_animated(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    x: f32,
    avail: f32,
    hovered: bool,
    pressed: bool,
) -> Rect {
    draw_new_tab_button_animated_with(
        &Metrics::DEFAULT,
        p,
        pal,
        anim,
        id,
        x,
        avail,
        0.0,
        hovered,
        pressed,
    )
}

/// [`draw_new_tab_button_animated`] with caller-supplied [`Metrics`] and row top `y`.
#[allow(clippy::too_many_arguments)]
pub fn draw_new_tab_button_animated_with(
    metrics: &Metrics,
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    x: f32,
    avail: f32,
    y: f32,
    hovered: bool,
    pressed: bool,
) -> Rect {
    let fill = button_fill_animated(anim, id, pal, hovered, pressed, false, false);
    match fill {
        Some((_, a)) if a < 1.0 => {
            let b = new_tab_button_rect_with(metrics, x, avail, y);
            p.rbox_a(b, metrics.new_tab_radius, pal.hover, a);
            p.icon(glyph::PLUS, 12.0, b.cx(), b.cy() - 0.5, pal.text);
            b
        }
        _ => draw_new_tab_button_with(metrics, p, pal, x, avail, y, fill.is_some(), pressed),
    }
}

#[cfg(test)]
mod compat_tests;
#[cfg(test)]
mod tests;
