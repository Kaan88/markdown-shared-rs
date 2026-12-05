//! The drawing of [`Search`]: the field, the card with its rows, the current row's actions, the
//! footer and the empty state. Everything is drawn from the palette's colours and the model's
//! last layout; nothing here changes the model's state but the layout itself and the count of
//! rows drawn.

use super::{BUTTON_H, Empty, FOOTER_H, Footer, Found, LEAD, Lead, Line, Over, Search};
use crate::controls::button::high_contrast;
use crate::controls::field;
use crate::gfx::{Face, Painter, Rect, Rgb, mix};
use crate::glyph;
use crate::overlay::{draw_keycaps, keycaps_width};
use crate::palette::draw_marked_with_cut;
use crate::theme::Palette;

/// What the caller draws for a [`Lead::Picture`]: the lead's square and the picture's key; true
/// when it drew something, false for the tile to be drawn instead.
pub type Pictures<'a> = dyn FnMut(&mut Painter<'_>, Rect, u64) -> bool + 'a;

const TITLE: f32 = 13.5;
const MONO: f32 = 12.0;
const SMALL: f32 = 11.5;

/// Draws the field and, while the search is open, its card, last (over the page and everything
/// the application drew). `field` is the field's rectangle and `area` the window the card must
/// stay inside, both logical px; `focused` says whether the field has the keyboard (the ring and
/// the caret) and `caret_on` is the caret's blink phase
/// ([`TextField::blink_caret`](crate::textfield::TextField::blink_caret)). `pictures` draws a
/// [`Lead::Picture`]. The card is laid out here, so events after the draw use this frame's
/// places.
#[allow(clippy::too_many_arguments)] // drawing call: a model, its field, its area and its state
pub fn draw_search(
    p: &mut Painter,
    pal: &Palette,
    search: &mut Search,
    field_rect: Rect,
    area: Rect,
    focused: bool,
    caret_on: bool,
    pictures: &mut Pictures<'_>,
) {
    draw_field(p, pal, search, field_rect, focused, caret_on);
    draw_search_list(p, pal, search, field_rect, area, pictures);
}

fn draw_field(
    p: &mut Painter,
    pal: &Palette,
    search: &mut Search,
    field_rect: Rect,
    focused: bool,
    caret_on: bool,
) {
    field::draw(
        p,
        pal,
        field_rect,
        &mut search.field,
        field::Look {
            focused,
            ..field::Look::default()
        },
        caret_on,
    );
}

/// Draws the card alone (nothing while closed or with nothing to show): for an application
/// that draws the field itself, a pill in the title row for one.
pub fn draw_search_list(
    p: &mut Painter,
    pal: &Palette,
    search: &mut Search,
    field_rect: Rect,
    area: Rect,
    pictures: &mut Pictures<'_>,
) {
    let scale = 1.0 / p.px();
    search.layout_with(&mut |f, s, t| p.measure(f, s, t), scale, field_rect, area);
    search.drawn = 0;
    search.cuts = vec![None; search.results.len()];
    if search.card.w <= 0.0 {
        return;
    }
    draw_card(p, pal, search, pictures);
}

/// [`draw_search`] as the list opens or closes: `t` is how present it is, 0 gone and 1 there,
/// from [`Animator::presence`](crate::anim::Animator::presence) with
/// [`crate::anim::document::MENU`]. The field is drawn plainly; the card fades as a whole and
/// drops [`crate::menu::MENU_DROP`] px into place, as a menu does ([`crate::anim::pop`]). At 1 it
/// is [`draw_search`], pixel for pixel; at 0 the card is laid out and not drawn. The card's
/// whole reach at any `t` is [`Search::presence_bounds`].
#[allow(clippy::too_many_arguments)] // drawing call: a model, its field, its area and its state
pub fn draw_search_presence(
    p: &mut Painter,
    pal: &Palette,
    search: &mut Search,
    field_rect: Rect,
    area: Rect,
    focused: bool,
    caret_on: bool,
    pictures: &mut Pictures<'_>,
    t: f32,
) {
    draw_field(p, pal, search, field_rect, focused, caret_on);
    let scale = 1.0 / p.px();
    search.layout_with(&mut |f, s, t| p.measure(f, s, t), scale, field_rect, area);
    search.drawn = 0;
    search.cuts = vec![None; search.results.len()];
    if search.card.w <= 0.0 {
        return;
    }
    let bounds = search.presence_bounds();
    crate::anim::pop(p, bounds, t, (0.0, -crate::menu::MENU_DROP), |p| {
        draw_card(p, pal, search, pictures)
    });
}

impl Search {
    /// Everything the card touches at any `t` of [`draw_search_presence`], as last laid out: the
    /// card with its shadow, and the room its drop moves it through. Empty while the card is
    /// not shown.
    pub fn presence_bounds(&self) -> Rect {
        if self.card.w <= 0.0 {
            return Rect::default();
        }
        crate::anim::pop_bounds(self.card.inset(-18.0), (0.0, -crate::menu::MENU_DROP))
    }
}

fn draw_card(p: &mut Painter, pal: &Palette, s: &mut Search, pictures: &mut Pictures<'_>) {
    let look = s.look;
    crate::menu::draw_card(p, pal, s.card, &look);
    if s.footer_rect.w > 0.0 {
        draw_footer(p, pal, s);
    }
    if s.results.is_empty() {
        draw_empty(p, pal, s);
        return;
    }
    let clip = p.clip(s.list);
    let mut drawn = 0;
    for sec in s.sections.visible() {
        let r = s.sections.rect(s.list, sec);
        match s.lines.get(sec).copied() {
            Some(Line::Heading(g)) => {
                let label = s.label_of(g).unwrap_or("").to_string();
                if s.caps_headings {
                    draw_caps(p, r.x + 10.0, r.cy() + 3.0, &label, pal.muted, r.w - 20.0);
                } else {
                    p.text(
                        Face::Semibold,
                        11.0,
                        r.x + 10.0,
                        r.cy() + 3.0,
                        &label,
                        pal.muted,
                        r.w - 20.0,
                    );
                }
            }
            Some(Line::Row(i)) => {
                let cut = draw_row(p, pal, s, i, r, pictures);
                s.cuts[i] = Some(cut);
                drawn += 1;
            }
            None => {}
        }
    }
    p.restore(clip);
    s.drawn = drawn;
    if let Some((track, thumb)) = s.bar() {
        crate::scroll::draw_scrollbar(
            p,
            pal,
            track,
            thumb,
            matches!(s.over, Over::Bar) || matches!(s.held, super::Held::Bar(_)),
        );
    }
}

/// The size and the spacing between letters of a caps heading, in logical px.
const CAPS: f32 = 10.0;
const CAPS_TRACK: f32 = 0.8;

/// `label` in capitals, one letter at a time with [`CAPS_TRACK`] between them, from `x` at the
/// baseline row `y`, cut at `max` px with no ellipsis (a heading is short; a long one is
/// clipped, not elided, so its letters stay spaced). Returns the width drawn.
fn draw_caps(p: &mut Painter, x: f32, y: f32, label: &str, ink: Rgb, max: f32) -> f32 {
    let mut at = 0.0f32;
    let mut buf = [0u8; 4];
    for c in label.chars().flat_map(char::to_uppercase) {
        let g: &str = c.encode_utf8(&mut buf);
        let w = p.measure(Face::Semibold, CAPS, g);
        if at + w > max {
            break;
        }
        p.text(Face::Semibold, CAPS, x + at, y, g, ink, w + 2.0);
        at += w + CAPS_TRACK;
    }
    at
}

fn draw_row(
    p: &mut Painter,
    pal: &Palette,
    s: &Search,
    i: usize,
    r: Rect,
    pictures: &mut Pictures<'_>,
) -> super::Cut {
    let f: &Found = &s.results[i];
    let hc = high_contrast(pal, s.high_contrast);
    let current = s.current == Some(i);
    let hovered = matches!(s.over, Over::Row(j) | Over::Action(j, _) if j == i);
    let enabled = f.disabled.is_none();
    if current {
        if s.high_contrast {
            p.frame(r, 6.0, pal.popup, pal.text);
        } else if hc {
            p.frame(r, 6.0, pal.on, pal.accent);
        } else {
            p.rbox(r, 6.0, pal.on);
        }
        p.rbox(
            Rect::new(r.x, r.y + 10.0, 3.0, (r.h - 20.0).max(0.0)),
            1.5,
            pal.accent,
        );
    } else if hovered {
        if s.high_contrast {
            p.frame(r, 6.0, pal.popup, pal.text);
        } else {
            p.rbox(r, 6.0, mix(pal.popup, pal.text, 0.05));
        }
    }
    let (text, muted) = if enabled {
        (pal.text, pal.muted)
    } else {
        (pal.faint, pal.faint)
    };
    let mut x = r.x + 14.0;
    if let Some(lead) = &f.lead {
        let square = Rect::new(r.x + 10.0, r.cy() - LEAD / 2.0, LEAD, LEAD);
        draw_lead(p, square, lead, enabled, muted, pictures);
        x = r.x + 10.0 + LEAD + 10.0;
    }
    // The right side: the actions (or the reason), and the Enter keycap on the current row.
    let mut right = r.right() - s.right_inset();
    if s.action_column && !enabled {
        right -= s.keycap_w + 6.0;
    }
    if enabled {
        let shown = s.shown_actions(i);
        for (k, action) in f.actions.iter().enumerate().take(shown) {
            if let Some(b) = s.action_rect(i, k) {
                let held = matches!(s.held, super::Held::Action(j, l, _, _) if j == i && l == k);
                let hot = matches!(s.over, Over::Action(j, l) if j == i && l == k);
                let focus = current && s.action == k && (s.action > 0 || s.primary_focus);
                draw_button(
                    p,
                    pal,
                    b,
                    &action.label,
                    action.glyph,
                    ButtonLook {
                        primary: k == 0 && current,
                        hot,
                        held,
                        focus,
                        quiet: k == 0 && !current,
                        framed: false,
                    },
                );
                right = right.min(b.x);
            }
        }
        if current
            && !f.actions.is_empty()
            && let Some(c) = s.keycap_rect()
        {
            draw_keycaps(p, pal, Rect::new(c.x, c.y, c.w + 12.0, c.h), "Enter");
            right = right.min(s.action_rect(i, 0).map_or(c.x, |b| b.x.min(c.x)));
        }
    } else if let Some(reason) = &f.disabled {
        let max = (r.w * 0.4).max(60.0);
        let shown = p.elide(Face::Ui, 12.0, reason, max);
        let w = p.text_right(Face::Ui, 12.0, right, r.cy(), &shown, pal.muted);
        right -= w;
    }
    let max = (right - 12.0 - x).max(0.0);
    let two = !f.detail.is_empty();
    let ty = if two { r.cy() - 8.0 } else { r.cy() };
    let title = if f.mono {
        draw_marked_with_cut(
            p,
            x,
            ty,
            &f.title,
            &f.marks,
            max,
            (Face::Mono, MONO, text),
            (Face::Mono, if enabled { pal.accent } else { pal.faint }),
        )
    } else {
        draw_marked_with_cut(
            p,
            x,
            ty,
            &f.title,
            &f.marks,
            max,
            (Face::Ui, TITLE, text),
            (Face::Semibold, text),
        )
    };
    let detail = if two {
        let (_, cut) = p.text_with_cut(Face::Ui, SMALL, x, r.cy() + 9.0, &f.detail, muted, max);
        cut || max <= 0.0
    } else {
        false
    };
    super::Cut { title, detail }
}

fn draw_lead(
    p: &mut Painter,
    r: Rect,
    lead: &Lead,
    enabled: bool,
    muted: Rgb,
    pictures: &mut Pictures<'_>,
) {
    use crate::menu::Lead as Tile;
    match lead {
        Lead::Glyph(g) => p.icon(g, 14.0, r.cx(), r.cy(), muted),
        Lead::Tile { text, fill } => crate::menu::draw_lead(
            p,
            r,
            &Tile::Tile {
                text: text.clone(),
                fill: *fill,
            },
            enabled,
        ),
        Lead::Picture { key, initial, fill } => {
            if !pictures(p, r, *key) {
                crate::menu::draw_lead(
                    p,
                    r,
                    &Tile::Tile {
                        text: initial.clone(),
                        fill: *fill,
                    },
                    enabled,
                );
            }
        }
    }
}

/// How a button is drawn.
#[derive(Clone, Copy)]
struct ButtonLook {
    /// The current row's default action: full text colour, a fill.
    primary: bool,
    hot: bool,
    held: bool,
    /// The keyboard is on it (Tab or Right put it there): a ring.
    focus: bool,
    /// A row's default action while the row is not current: muted, no fill.
    quiet: bool,
    /// Drawn with a frame, so it reads as a button with no row under it (the empty state's).
    framed: bool,
}

fn draw_button(p: &mut Painter, pal: &Palette, b: Rect, label: &str, glyph: &str, l: ButtonLook) {
    let lift = match (l.held, l.hot, l.primary) {
        (true, _, _) => 0.16,
        (_, true, _) => 0.10,
        (_, _, true) => 0.07,
        _ => 0.0,
    };
    let fill = (lift > 0.0).then(|| mix(pal.popup, pal.text, lift));
    if l.framed {
        p.frame(
            b,
            5.0,
            fill.unwrap_or_else(|| mix(pal.popup, pal.text, 0.04)),
            pal.popup_line,
        );
    } else if let Some(fill) = fill {
        p.rbox(b, 5.0, fill);
    }
    if l.focus {
        p.frame(b, 5.0, fill.unwrap_or(pal.popup), pal.accent);
    }
    let ink = if l.quiet && !l.hot {
        pal.muted
    } else {
        pal.text
    };
    let ink = if l.primary || l.hot || l.focus {
        pal.text
    } else {
        ink
    };
    let mut left = b.x + 10.0;
    if !glyph.is_empty() {
        p.icon(glyph, 12.0, left + 6.0, b.cy(), ink);
        left += 18.0;
    }
    p.text(
        Face::Ui,
        12.0,
        left,
        b.cy(),
        label,
        ink,
        (b.right() - 10.0 - left).max(0.0),
    );
}

fn draw_empty(p: &mut Painter, pal: &Palette, s: &Search) {
    let Some(Empty { text, buttons }) = &s.empty else {
        return;
    };
    let body = s.body;
    let cx = body.cx();
    let emblem = Rect::new(cx - 20.0, body.y + 22.0, 40.0, 40.0);
    p.rbox(emblem, 20.0, mix(pal.popup, pal.text, 0.07));
    p.icon(glyph::SEARCH, 22.0, emblem.cx(), emblem.cy(), pal.muted);
    let shown = p.elide(Face::Ui, 13.0, text, (body.w - 32.0).max(0.0));
    let w = p.measure(Face::Ui, 13.0, &shown);
    p.text(
        Face::Ui,
        13.0,
        cx - w / 2.0,
        emblem.bottom() + 10.0 + 9.0,
        &shown,
        pal.text,
        body.w - 32.0,
    );
    for (k, (_, label)) in buttons.iter().enumerate() {
        let Some(b) = s.button_rects.get(k).copied() else {
            break;
        };
        let held = matches!(s.held, super::Held::Button(j) if j == k);
        let hot = matches!(s.over, Over::Button(j) if j == k);
        draw_button(
            p,
            pal,
            b,
            label,
            "",
            ButtonLook {
                primary: k == 0,
                hot,
                held,
                focus: s.button == Some(k),
                quiet: false,
                framed: true,
            },
        );
        debug_assert!(b.h == BUTTON_H);
    }
}

fn draw_footer(p: &mut Painter, pal: &Palette, s: &Search) {
    let Some(Footer {
        keys,
        note,
        note_glyph,
        ..
    }) = &s.footer
    else {
        return;
    };
    let f = s.footer_rect;
    debug_assert!(f.h == FOOTER_H);
    let px = p.px();
    if s.footer.as_ref().is_some_and(|f| f.shaded) && !high_contrast(pal, s.high_contrast) {
        draw_band(p, pal, s.card, f, s.look.radius);
    }
    p.fill(
        Rect::new(f.x + 1.0, f.y, f.w - 2.0, px.max(1.0)),
        pal.popup_line,
    );
    // The note at the right, with its glyph; the keys at the left in what room is left.
    let cy = f.cy() + 0.5;
    let mut note_x = f.right() - 12.0;
    if !note.is_empty() {
        let max = f.w * 0.45;
        let shown = p.elide(Face::Ui, SMALL, note, max);
        let w = p.text_right(Face::Ui, SMALL, note_x, cy, &shown, pal.muted);
        note_x -= w;
        if !note_glyph.is_empty() {
            p.icon(note_glyph, 12.0, note_x - 11.0, cy, pal.muted);
            note_x -= 18.0;
        }
    }
    let clip = p.clip(Rect::new(f.x, f.y, (note_x - 8.0 - f.x).max(0.0), f.h));
    let mut x = f.x + 12.0;
    for (k, what) in keys {
        let w = keycaps_width(p, k);
        draw_keycaps(p, pal, Rect::new(x, f.y, w + 12.0, f.h), k);
        x += w + 6.0;
        let tw = p.text(Face::Ui, SMALL, x, cy, what, pal.muted, f32::INFINITY);
        x += tw + 16.0;
    }
    p.restore(clip);
}

/// The fill of a shaded footer: the card's colour a little towards the text.
pub(super) fn band_fill(pal: &Palette) -> Rgb {
    mix(pal.popup, pal.text, 0.045)
}

/// The shaded band over `f`, inside the card's 1 px frame, with the card's bottom corners
/// (`radius` less that frame).
fn draw_band(p: &mut Painter, pal: &Palette, card: Rect, f: Rect, radius: f32) {
    let fill = band_fill(pal);
    let inner = Rect::new(
        f.x + 1.0,
        f.y,
        (f.w - 2.0).max(0.0),
        (card.bottom() - 1.0 - f.y).max(0.0),
    );
    let round = (radius - 1.0).max(0.0).min(inner.h / 2.0);
    p.rbox(inner, round, fill);
    // Square off the top: only the bottom corners follow the card.
    p.fill(
        Rect::new(inner.x, inner.y, inner.w, round.min(inner.h)),
        fill,
    );
}
