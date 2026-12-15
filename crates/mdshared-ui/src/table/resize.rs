//! Optional ways to size a column without dragging it. The application owns header focus,
//! double-click recognition and the original column definitions.

use super::{HeaderHit, Rect, Table, clean};
use crate::keys::{KeyName, Mods};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Policy {
    Immediate,
    Deferred,
    SwitchOnResize,
    Last { floor: Option<usize> },
}

impl Policy {
    pub(super) fn grip(self) -> f32 {
        match self {
            Self::SwitchOnResize | Self::Last { .. } => 3.5,
            _ => super::EDGE_GRIP,
        }
    }
}

impl Table {
    /// Opt in at construction, before the first press. An edge press only takes hold:
    /// the first click of a double click no longer changes widths or flex. With `false`,
    /// resizing takes flex only from the resized column.
    ///
    /// With `true` the grip is seven pixels across. The first actual pointer or keyboard
    /// resize freezes displayed widths (including Name) and gives all spare space to the
    /// last shown column, following visibility and order changes. That column can also
    /// shrink to its minimum unless it was itself the last one sized: then its chosen
    /// width is a floor. Making it smaller cannot leave a gap. Resetting an edge restores its
    /// declared width but keeps that flex policy. Build a fresh table for a full reset.
    pub fn with_deferred_resize(mut self, flex_last: bool) -> Self {
        self.resize = if flex_last {
            Policy::SwitchOnResize
        } else {
            Policy::Deferred
        };
        self
    }

    pub(super) fn resize_to(&mut self, k: usize, width: f32) -> bool {
        let next = width.round().max(clean(self.columns[k].min));
        if !width.is_finite() || next.round() == self.spans[k].w {
            return false;
        }
        // A flexible last column can absorb the entire step. Commit only a visible
        // change, including the first-resize policy switch and saved widths.
        let mut candidate = self.clone();
        candidate.apply_resize(k, next);
        if candidate.spans == self.spans {
            return false;
        }
        *self = candidate;
        true
    }

    fn apply_resize(&mut self, k: usize, next: f32) {
        if self.resize == Policy::SwitchOnResize {
            for ((column, span), hidden) in
                self.columns.iter_mut().zip(&self.spans).zip(&self.hidden)
            {
                if !hidden {
                    column.width = span.w;
                }
            }
            self.resize = Policy::Last { floor: None };
        }
        if matches!(self.resize, Policy::Last { .. }) {
            let floor = self.shown().last().filter(|&last| last == k);
            self.resize = Policy::Last { floor };
        }
        self.set_width(k, next);
    }

    /// On a primary double click, call this **instead of** the second [`press`](Self::press).
    /// Use [`with_deferred_resize`](Self::with_deferred_resize) so the first press does
    /// not take flex or change the other columns' intrinsic widths.
    /// Restores just the hit edge's column, including its share of spare space, and lays
    /// out again. Pass the original declarations (before loading settings); matched by id
    /// so their order need not match the display. Returns the column index even if already
    /// at the default, to consume the click. None on a miss, during another gesture or
    /// without a matching default. As for [`hit`](Self::hit), clip sideways in the caller.
    pub fn reset_edge(
        &mut self,
        header: Rect,
        x: f32,
        y: f32,
        defaults: &[super::Column],
    ) -> Option<usize> {
        if self.drag.is_some()
            || self.title.is_some()
            || header.h <= 0.0
            || header.w <= 0.0
            || ![header.x, header.y, header.w, header.bottom(), x, y]
                .iter()
                .all(|v| v.is_finite())
        {
            return None;
        }
        let HeaderHit::Edge(k) = self.hit(header, x, y)? else {
            return None;
        };
        let column = &mut self.columns[k];
        let default = defaults.iter().find(|c| c.id == column.id)?;
        column.width = clean(default.width).max(clean(column.min));
        column.flex = clean(default.flex);
        if matches!(self.resize, Policy::Last { floor: Some(i) } if i == k) {
            self.resize = Policy::Last { floor: None };
        }
        self.layout(self.view_w);
        Some(k)
    }

    /// Shift+Left/Right on focused header `k` (the declared index) makes it narrower
    /// or wider by ten logical pixels from the displayed width. Like a drag this takes
    /// its flex. True when the width changed: redraw and save. A step stopped by the
    /// minimum does not take flex. Ignores other chords, missing, hidden and fixed
    /// columns, and keys while an edge or title is held.
    pub fn resize_key(&mut self, k: usize, key: &KeyName, mods: Mods) -> bool {
        if !mods.shift
            || mods.ctrl
            || mods.alt
            || mods.control
            || self.drag.is_some()
            || self.title.is_some()
            || !self.is_shown(k)
            || !self.columns[k].resizable
        {
            return false;
        }
        let delta = match key {
            KeyName::Left => -10.0,
            KeyName::Right => 10.0,
            _ => return false,
        };
        self.resize_to(k, self.spans[k].w + delta)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::{Column, Drag};

    const HEADER: Rect = Rect::new(20., 10., 400., 30.);
    const SHIFT: Mods = Mods {
        shift: true,
        ctrl: false,
        alt: false,
        control: false,
    };

    fn columns() -> Vec<Column> {
        vec![
            Column::new(7, "Name", 100.).min(60.).flex(1.),
            Column::new(2, "Date", 80.),
            Column::new(5, "Size", 60.).fixed(),
        ]
    }

    // The pre-L22 press and drag bodies. The existing chooser tests also check
    // the unmodified layout against old_spans, independently of these gestures.
    impl Table {
        fn old_press(&mut self, header: Rect, x: f32, y: f32) -> Option<HeaderHit> {
            let hit = self.hit(header, x, y)?;
            if let HeaderHit::Edge(k) = hit {
                for ((c, s), hidden) in self.columns.iter_mut().zip(&self.spans).zip(&self.hidden) {
                    if !hidden {
                        c.width = s.w;
                    }
                }
                self.columns[k].flex = 0.0;
                self.drag = Some(Drag {
                    column: k,
                    from_x: x,
                    from_w: self.columns[k].width,
                });
            }
            Some(hit)
        }
        fn old_drag(&mut self, x: f32) -> bool {
            let Some(d) = self.drag else {
                return false;
            };
            if !x.is_finite() {
                return false;
            }
            let c = &mut self.columns[d.column];
            let w = (d.from_w + (x - d.from_x)).round().max(clean(c.min));
            if !w.is_finite() || w == c.width {
                return false;
            }
            c.width = w;
            let before = self.spans.clone();
            self.layout(self.view_w);
            before != self.spans
        }
    }

    #[test]
    fn the_default_press_and_drag_keep_the_old_results_even_for_bad_positions() {
        for width in [-1., 0., 400.] {
            let mut t = Table::new(columns());
            t.layout(width);
            let mut old = t.clone();
            for x in [f32::NAN, -1., 20., 80., 284., f32::INFINITY] {
                assert_eq!(t.press(HEADER, x, 20.), old.old_press(HEADER, x, 20.));
                for at in [x, f32::NAN, f32::NEG_INFINITY, 121., -8., 280.] {
                    assert_eq!(t.drag(at), old.old_drag(at));
                    assert_eq!(t, old);
                }
                assert_eq!(t.release(), old.release());
            }
        }
    }

    #[test]
    fn a_double_click_restores_one_declared_width_and_its_flex_after_a_drag() {
        let mut t = Table::new(columns());
        t.layout(400.);
        t.toggle_sort(1);
        t.set_width(1, 100.);
        t.press(HEADER, 260., 20.);
        assert!(t.drag(180.));
        assert_eq!(t.reset_edge(HEADER, 180., 20., &columns()), None);
        t.release();
        let mut defaults = columns();
        defaults.reverse();
        assert_eq!(t.reset_edge(HEADER, 180., 20., &defaults), Some(0));
        assert_eq!(t.columns()[0], columns()[0]);
        assert_eq!(t.spans()[0].w, 240.);
        assert_eq!(t.spans()[1].w, 100.);
        assert_eq!(t.sort().unwrap().column, 2);
        t.layout(600.);
        assert_eq!(t.spans()[0].w, 440.);
    }

    #[test]
    fn keys_follow_the_displayed_width_and_respect_the_minimum_and_visibility() {
        let mut t = Table::new(columns());
        t.layout(400.);
        assert!(t.resize_key(0, &KeyName::Right, SHIFT));
        assert_eq!(t.spans()[0].w, 270.);
        assert_eq!(t.columns()[0].flex, 0.);
        t.set_width(0, 62.);
        assert!(t.resize_key(0, &KeyName::Left, SHIFT));
        assert_eq!(t.spans()[0].w, 60.);
        assert!(!t.resize_key(0, &KeyName::Left, SHIFT));
        t.set_shown(1, false);
        let old = t.clone();
        for k in [1, 2, usize::MAX] {
            assert!(!t.resize_key(k, &KeyName::Right, SHIFT));
        }
        assert!(!t.resize_key(0, &KeyName::Right, Mods::default()));
        assert!(!t.resize_key(
            0,
            &KeyName::Right,
            Mods {
                ctrl: true,
                ..SHIFT
            }
        ));
        assert!(!t.resize_key(0, &KeyName::Up, SHIFT));
        for (x, y) in [(140., 20.), (80., f32::NAN), (80., 40.), (50., 20.)] {
            assert_eq!(t.reset_edge(HEADER, x, y, &columns()), None);
        }
        assert_eq!(t.reset_edge(HEADER, 80., 20., &[]), None);
        assert_eq!(t, old);
    }

    #[test]
    fn first_click_then_double_click_never_bakes_spare_space_into_another_column() {
        let defaults = vec![
            Column::new(1, "One", 100.).flex(1.),
            Column::new(2, "Two", 100.).flex(1.),
        ];
        for last in [false, true] {
            let mut t = Table::new(defaults.clone()).with_deferred_resize(last);
            t.layout(400.);
            let before = t.clone();
            assert_eq!(t.press_movable(HEADER, 220., 20.), Some(HeaderHit::Edge(0)));
            assert!(!t.drag(220.));
            assert!(t.release());
            assert_eq!(t, before);
            assert_eq!(t.reset_edge(HEADER, 220., 20., &defaults), Some(0));
            assert_eq!(t, before);
            t.set_width(0, 120.);
            assert_eq!(t.press(HEADER, 140., 20.), Some(HeaderHit::Edge(0)));
            t.release();
            assert_eq!(t.reset_edge(HEADER, 140., 20., &defaults), Some(0));
            assert_eq!(t, before);
        }
    }

    #[test]
    fn a_filling_last_column_rejects_ineffective_keys_and_drags_without_switching_policy() {
        let mut t = Table::new(vec![
            Column::new(1, "Name", 100.).flex(1.),
            Column::new(2, "Date", 100.),
        ])
        .with_deferred_resize(true);
        t.layout(400.);
        for switched in [false, true] {
            if switched {
                assert!(t.resize_key(0, &KeyName::Left, SHIFT));
            }
            let before = t.clone();
            for _ in 0..3 {
                assert!(!t.resize_key(1, &KeyName::Left, SHIFT));
                assert_eq!(t, before);
            }
            assert_eq!(t.press(HEADER, 420., 20.), Some(HeaderHit::Edge(1)));
            assert!(!t.drag(405.));
            t.release();
            assert_eq!(t, before);
        }
        assert!(t.resize_key(1, &KeyName::Right, SHIFT));
        assert_eq!(t.width(), 410.);
        assert!(t.resize_key(1, &KeyName::Left, SHIFT));
        assert_eq!(t.width(), 400.);
        assert!(!t.resize_key(1, &KeyName::Left, SHIFT));
    }

    #[test]
    fn either_first_resize_freezes_name_and_follows_the_last_shown_column() {
        for keyboard in [true, false] {
            let mut cols = columns();
            cols.push(Column::new(6, "Last", 50.));
            let mut t = Table::new(cols).with_deferred_resize(true);
            t.layout(400.);
            t.set_shown(2, false);
            assert_eq!(t.spans()[0].w, 270.);
            assert_eq!(t.hit(HEADER, 373., 20.), Some(HeaderHit::Edge(1)));
            assert_eq!(t.hit(HEADER, 374., 20.), Some(HeaderHit::Title(3)));
            if keyboard {
                assert!(t.resize_key(1, &KeyName::Left, SHIFT));
            } else {
                t.press(HEADER, 370., 20.);
                assert!(t.drag(360.));
                t.release();
            }
            assert_eq!(t.columns()[0].width, 270.);
            assert_eq!(t.spans()[1].w, 70.);
            assert_eq!(t.spans()[3].w, 60.);
            assert_eq!(t.columns()[0].flex, 0.);
            assert_eq!(t.columns()[3].flex, 1.);
            assert!(t.resize_key(1, &KeyName::Right, SHIFT));
            assert!(t.resize_key(1, &KeyName::Right, SHIFT));
            assert_eq!(t.spans()[3].w, 40.);
            assert_eq!(t.width(), 400.);
            assert!(t.resize_key(1, &KeyName::Left, SHIFT));
            assert!(t.resize_key(1, &KeyName::Left, SHIFT));
            t.layout(500.);
            assert_eq!(t.spans()[0].w, 270.);
            assert_eq!(t.spans()[3].w, 160.);
            assert!(t.move_before(3, Some(1)));
            assert_eq!(t.columns()[1].flex, 1.);
            assert_eq!(t.columns()[3].flex, 0.);
            assert!(t.set_shown(1, false));
            assert_eq!(t.columns()[3].flex, 1.);
            assert_eq!(t.columns()[1].flex, 0.);
            assert_eq!(t.columns()[2].width, 60.);
        }
    }
}
