//! The flat combo drawing path from 487c9bf, for full-frame comparison in the same process.
//! The menu below keeps only the branches a flat combo uses, independently of Menu's layout
//! and drawing. Shared painter operations still use the current process's fonts and palette.

use super::*;

pub(super) fn field(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    combo: &mut ComboBox,
    look: Look,
    caret_on: bool,
) {
    if !usable(r) {
        return;
    }
    let hc = crate::controls::button::high_contrast(pal, look.high_contrast);
    let ink = error_ink(pal, hc);
    let edge = if look.disabled {
        pal.line
    } else if combo.error.is_some() {
        ink
    } else if look.focused {
        pal.accent
    } else if hc {
        pal.line
    } else {
        crate::tokens::legible(mix(pal.line, pal.text, 0.3), pal.field, 3.0)
    };
    p.frame(r, RADIUS, pal.field, edge);
    let a = combo.arrow_rect(r);
    let fill = Rect::new(
        a.x + 3.0,
        a.y + 3.0,
        (a.w - 6.0).max(0.0),
        (a.h - 6.0).max(0.0),
    );
    if !look.disabled {
        if combo.arrow_held {
            p.rbox(fill, 3.0, pal.press);
        } else if look.hovered_arrow {
            p.rbox(fill, 3.0, pal.hover);
        }
    }
    let chevron = if look.disabled {
        pal.faint
    } else if look.hovered_arrow || combo.arrow_held {
        pal.text
    } else {
        pal.muted
    };
    let icon = if combo.is_open() {
        glyph::UP
    } else {
        glyph::DOWN
    };
    p.icon(icon, 12.0, a.cx(), a.cy(), chevron);
    if look.focused && !look.disabled {
        crate::controls::field::focus_glow(p, r, edge, hc);
    }
    let colors = FieldColors {
        text: if look.disabled { pal.faint } else { pal.text },
        placeholder: if look.disabled { pal.faint } else { pal.muted },
        selection: pal.selection,
        caret: if look.disabled { pal.faint } else { pal.text },
    };
    let area = combo.text_rect(r);
    let focused = look.focused && !look.disabled;
    let ComboBox {
        field, placeholder, ..
    } = &mut *combo;
    field.draw(
        p,
        area,
        Face::Ui,
        TEXT,
        &colors,
        placeholder,
        focused,
        caret_on,
    );
    if let Some(message) = combo.error.as_deref() {
        let cy = r.bottom() + ERROR_H / 2.0;
        p.icon(glyph::WARN, 12.0, r.x + 7.0, cy, ink);
        p.text(
            Face::Ui,
            ERROR_TEXT,
            r.x + 17.0,
            cy,
            message,
            ink,
            (r.w - 17.0).max(0.0),
        );
    }
}

pub(super) fn popup(
    p: &mut Painter,
    pal: &Palette,
    field: Rect,
    area: Rect,
    combo: &ComboBox,
    scroll: f32,
) {
    if !combo.is_open() {
        return;
    }
    let label_lead = if combo.check { 40.0 } else { 14.0 };
    let mut width: f32 = 180.0;
    for &i in combo.shown() {
        let hint = combo.detail(i);
        let hint_width = if hint.is_empty() {
            0.0
        } else {
            p.measure(Face::Ui, 12.0, hint) + 28.0
        };
        width = width.max(
            label_lead + p.measure(Face::Ui, 13.5, &combo.suggestions()[i]) + hint_width + 16.0,
        );
    }
    let w = width.max(field.w).min(420.0).min(area.w - 8.0);
    let content = 10.0 + 32.0 * combo.shown().len() as f32;
    let anchor = Rect::new(field.x, field.y - 4.0, field.w, field.h + 8.0);
    let placed = crate::submenu::around_clear(w, content, anchor, area).rect;
    let card = Rect::new(placed.x.round(), placed.y.round(), w.round(), placed.h);
    let max = (content - card.h).max(0.0);
    let scroll = scroll.clamp(0.0, max).round().min(max);
    p.shadow_with(card, 8.0, pal.dark, 1.0);
    p.frame(card, 8.0, pal.popup, pal.popup_line);
    let old = p.clip(card);
    let mut y = card.y + 5.0 - scroll;
    for &i in combo.shown() {
        let row = Rect::new(card.x + 5.0, y, (card.w - 10.0).max(0.0), 32.0);
        y += 32.0;
        let lit = combo.highlighted() == Some(i);
        let strong = lit && combo.high_contrast;
        let ink = |c| if strong { pal.on_accent } else { c };
        if lit {
            p.rbox(row, 5.0, if strong { pal.accent } else { pal.hover });
        }
        let mut x = row.x + 9.0;
        if combo.check {
            let col = row.x + 18.0;
            if combo.value(i) == Some(combo.text()) {
                p.icon(glyph::CHECK, 14.0, col, row.cy(), ink(pal.accent));
            }
            x = col + 18.0;
        }
        let hint = combo.detail(i);
        let trailing = if hint.is_empty() {
            0.0
        } else {
            p.text_right(
                Face::Ui,
                12.0,
                row.right() - 10.0,
                row.cy(),
                hint,
                ink(pal.faint),
            ) + 18.0
        };
        p.text(
            Face::Ui,
            13.5,
            x,
            row.cy(),
            &combo.suggestions()[i],
            ink(pal.text),
            row.right() - x - trailing - 8.0,
        );
    }
    p.restore(old);
    if let Some((track, thumb)) = crate::scroll::scrollbar(card, content, card.h, scroll) {
        crate::scroll::draw_scrollbar(p, pal, track, thumb, false);
    }
}
