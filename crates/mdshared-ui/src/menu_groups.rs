//! The optional block boundaries of an editable combo's menu. They take up space ahead
//! of the first option in each named block. The menu owns their geometry, so pointer hits,
//! keyboard reveal, painting and accessible option bounds agree as the list scrolls.
//! Deliberately not here: option identity, filtering and which keys move the highlight.

use super::{HEADING_H, Menu, rows};
use crate::gfx::{Painter, Rect};
use crate::theme::Palette;

impl<T: Clone> Menu<T> {
    pub(crate) fn set_option_groups(&mut self, groups: Vec<(usize, Option<String>)>) {
        self.option_groups = groups;
    }

    pub(super) fn option_group_width(&self, p: &mut Painter, width: f32) -> f32 {
        self.option_groups
            .iter()
            .filter_map(|(_, name)| name.as_deref())
            .fold(width, |w, name| w.max(rows::heading_width(p, name)))
    }

    pub(super) fn option_heading_h(&self, row: usize) -> f32 {
        let named = self
            .option_groups
            .binary_search_by_key(&row, |&(i, _)| i)
            .is_ok_and(|g| self.option_groups[g].1.is_some());
        if named { HEADING_H } else { 0.0 }
    }

    pub(super) fn clamped_scroll(&self, scroll: f32, max: f32) -> f32 {
        let max = max.max(0.0);
        let scroll = if scroll.is_nan() {
            0.0
        } else {
            scroll.clamp(0.0, max)
        };
        if self.option_groups.is_empty() {
            scroll.round().min(max)
        } else {
            scroll
        }
    }

    /// The scroll viewport between the menu's top and bottom padding.
    fn group_viewport(&self) -> Rect {
        let body = self.body_rect();
        Rect::new(
            body.x,
            body.y + self.look.pad,
            body.w,
            (body.h - 2.0 * self.look.pad).max(0.0),
        )
    }

    /// The natural top of the block's heading, or of its first option when unnamed.
    fn group_top(&self, group: usize) -> Option<f32> {
        let (row, name) = &self.option_groups[group];
        let y = self.rows.get(*row)?.y;
        Some(y - if name.is_some() { HEADING_H } else { 0.0 })
    }

    fn can_pin(&self, view: Rect) -> bool {
        view.h >= HEADING_H + self.look.row
    }

    /// The active block and the top of its pinned heading, including push-off.
    fn pinned_heading(&self, view: Rect) -> Option<(usize, f32)> {
        if !self.can_pin(view) || self.rows.is_empty() {
            return None;
        }
        let past = self.option_groups.partition_point(|&(row, ref name)| {
            self.rows
                .get(row)
                .is_some_and(|r| r.y - if name.is_some() { HEADING_H } else { 0.0 } <= view.y)
        });
        let active = past.checked_sub(1)?;
        self.option_groups[active].1.as_ref()?;
        let y = if past < self.option_groups.len() {
            self.group_top(past)
                .map_or(view.y, |next| view.y.min(next - HEADING_H))
        } else {
            view.y
        };
        Some((active, y))
    }

    /// The exposed part of the viewport. Inline headings occupy space between option
    /// rectangles, so only a pinned heading needs to cut into this rectangle.
    pub(crate) fn option_viewport(&self) -> Rect {
        if self.option_groups.is_empty() {
            return self.body_rect();
        }
        let view = self.group_viewport();
        let top = self
            .pinned_heading(view)
            .map_or(view.y, |(_, y)| y + HEADING_H);
        Rect::new(view.x, top, view.w, (view.bottom() - top).max(0.0))
    }

    pub(crate) fn exposed_page(&self) -> usize {
        let view = self.option_viewport();
        self.rows
            .iter()
            .filter(|r| r.h > 0.0 && r.y >= view.y && r.bottom() <= view.bottom())
            .count()
            .max(1)
    }

    /// Schedules reveal even at an endpoint if scrolling has moved it out of view.
    pub(crate) fn reveal_option(&mut self, option: usize) -> bool {
        if self.hover == Some(option) {
            if self.reveal == Some(option) || self.rows.is_empty() {
                return false;
            }
            let (off, row) = self.span(option, &self.look);
            let max = (self.content - self.rect.h).max(0.0);
            if self.option_reveal_scroll(option, off, row).clamp(0.0, max) == self.scroll {
                return false;
            }
        }
        self.highlight(option)
    }

    pub(super) fn option_reveal_scroll(&self, option: usize, off: f32, row: f32) -> f32 {
        let view = self.group_viewport();
        let start = off - self.look.pad;
        let group = self
            .option_groups
            .partition_point(|&(first, _)| first <= option);
        // A previous block's heading ends at this block's start. Only this block's
        // own heading can cover the option. To show the whole row in a named block,
        // its top must be at least a heading's height below the viewport's top.
        let cover = if self.can_pin(view) && group > 0 && self.option_groups[group - 1].1.is_some()
        {
            HEADING_H
        } else {
            0.0
        };
        let upper = start - cover;
        let lower = (start + row - view.h).min(upper);
        self.scroll.clamp(lower, upper)
    }

    pub(super) fn draw_option_headings(&self, p: &mut Painter, pal: &Palette) {
        if self.option_groups.is_empty() {
            return;
        }
        let view = self.group_viewport();
        let pinned = self.pinned_heading(view);
        let clip = p.clip(view);
        for (group, (_, name)) in self.option_groups.iter().enumerate() {
            let Some(name) = name else { continue };
            let y = match pinned {
                Some((active, y)) if active == group => y,
                _ => match self.group_top(group) {
                    Some(y) => y,
                    None => continue,
                },
            };
            if y + HEADING_H <= view.y || y >= view.bottom() {
                continue;
            }
            let band = Rect::new(view.x + 1.0, y, (view.w - 2.0).max(0.0), HEADING_H);
            let old = p.clip(band);
            self.fill_card(p, pal, band);
            rows::draw_heading(p, self.detail_ink(pal), self.rect, band.cy(), name);
            p.restore(old);
        }
        p.restore(clip);
    }
}
