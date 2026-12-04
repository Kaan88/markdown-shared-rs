//! Captures and manages the host-owned covers around a frame that changes child placement.
//! Placement planning and readiness state stay in the host.

use super::*;
use crate::host::cover::union;

impl Children {
    pub(in crate::host) fn set_cover(
        &mut self,
        id: Id,
        option: Option<CoverUntilReady>,
    ) -> Result<(), Error> {
        let child = self
            .children
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or(Error::UnknownChild)?;
        exposed(&mut self.exposed_cover, child.cover.configure(option));
        Ok(())
    }

    pub(in crate::host) fn cover_target(&self, id: Id) -> Option<(CoverTicket, DeviceBounds)> {
        self.children.iter().find(|c| c.id == id)?.cover.target()
    }

    pub(in crate::host) fn ready(&mut self, id: Id, ticket: CoverTicket) -> bool {
        let area = self
            .children
            .iter_mut()
            .find(|c| c.id == id)
            .and_then(|c| c.cover.ready(ticket));
        exposed(&mut self.exposed_cover, area);
        area.is_some()
    }

    pub(in crate::host) fn maintain_covers(&mut self, now: Instant) {
        for child in &mut self.children {
            exposed(
                &mut self.exposed_cover,
                child.cover.maintain(now, || child.native.is_visible()),
            );
        }
    }

    pub(in crate::host) fn cancel_covers(&mut self) {
        self.can_cover = false;
        for child in &mut self.children {
            exposed(&mut self.exposed_cover, child.cover.clear());
        }
    }

    pub(in crate::host) fn parent_presented(&mut self, visible: bool) {
        self.can_cover = visible;
    }

    pub(in crate::host) fn cover_deadline(&self) -> Option<Instant> {
        self.children
            .iter()
            .filter_map(|c| c.cover.deadline())
            .min()
    }

    pub(in crate::host) fn take_cover_damage(&mut self) -> Option<DeviceRect> {
        self.exposed_cover.take()
    }

    /// Capture every old picture before writing new pixels or showing any new cover.
    /// On a repeat move, the old cover stays in the composed capture until its successor
    /// has painted. Every placement that changes retires its previous cover, even on failure.
    pub(in crate::host) fn prepare_covers(&mut self, plan: &Plan, now: Instant) {
        let snapshots: Vec<_> = plan
            .covers
            .iter()
            .filter_map(|&(i, request)| {
                let child = &self.children[i];
                let native = child.native;
                if !native.is_visible() {
                    return None;
                }
                let bounds = bounds_from_rect(request.area)?;
                let mut image = native.capture(bounds, CaptureSource::Parent).ok()?;
                if let Some(previous) = child.cover.window() {
                    previous.preserve_pixels(bounds, &mut image);
                }
                has_old_pixels(&image, request).then_some((i, request, bounds, image))
            })
            .collect();
        let mut snapshots = snapshots.into_iter().peekable();
        let mut shown = false;
        for &(i, _) in &plan.changes {
            let child = &mut self.children[i];
            let replacement = if snapshots.peek().is_some_and(|&(owner, ..)| owner == i) {
                snapshots.next().and_then(|(_, request, bounds, image)| {
                    NativeCover::show(child.native, bounds, image, child.cover.window())
                        .map(|window| (request, window))
                })
            } else {
                None
            };
            let area = if let Some((request, window)) = replacement {
                shown = true;
                child.cover.start(child.id, request, now, window)
            } else {
                child.cover.clear()
            };
            exposed(&mut self.exposed_cover, area);
        }
        if shown && !NativeCover::flush() {
            for &(i, _) in &plan.changes {
                exposed(&mut self.exposed_cover, self.children[i].cover.clear());
            }
        }
    }
}

fn bounds_from_rect(r: DeviceRect) -> Option<DeviceBounds> {
    Some(DeviceBounds {
        x: r.0.try_into().ok()?,
        y: r.1.try_into().ok()?,
        width: (r.2 - r.0).try_into().ok()?,
        height: (r.3 - r.1).try_into().ok()?,
    })
}

/// PrintWindow can report success with an undrawn WebView2. Reject a capture with an
/// entirely black old slot. A genuinely black reader also falls back to the regular move.
fn has_old_pixels(image: &Image, request: Request) -> bool {
    let (x0, y0, x1, y1) = request.old;
    (y0..y1).any(|y| {
        (x0..x1).any(|x| {
            image
                .pixel(x - request.area.0, y - request.area.1)
                .is_some_and(|[r, g, b, _]| r != 0 || g != 0 || b != 0)
        })
    })
}

pub(super) fn exposed(damage: &mut Option<DeviceRect>, area: Option<DeviceRect>) {
    if let Some(area) = area {
        *damage = Some(damage.map_or(area, |old| union(old, area)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_plans_a_cover_only_for_the_opted_in_moving_child() {
        let mut children = Children::with_fakes(2);
        let ids = children.ids();
        let client = (90, 64);
        let slots = [
            Rect::new(0.0, 2.0, 18.0, 24.0),
            Rect::new(44.0, 5.0, 25.0, 20.0),
        ];
        for (id, slot) in ids.iter().copied().zip(slots) {
            children.place(id, slot, Visibility::Shown).unwrap();
        }
        let first = children.plan(1.0, client);
        children.settle(&first);
        children.parent_presented(true);
        children
            .set_cover(ids[0], Some(CoverUntilReady::default()))
            .unwrap();
        assert_eq!(children.set_cover(Id(0), None), Err(Error::UnknownChild));
        assert!(children.cover_target(ids[0]).is_none());
        assert!(!children.ready(ids[0], CoverTicket(ids[0], 1)));
        let next = [
            Rect::new(5.0, 1.0, 20.0, 23.0),
            Rect::new(37.0, 5.0, 30.0, 20.0),
        ];
        for (id, slot) in ids.iter().copied().zip(next) {
            children.place(id, slot, Visibility::Shown).unwrap();
        }
        let plan = children.plan(1.0, client);
        assert_eq!(plan.covers.len(), 1);
        assert_eq!(plan.covers[0].0, 0);
        assert_eq!(plan.covers[0].1.area, (0, 1, 25, 26));
        assert_eq!(plan.reveal.rects, [(5, 1, 25, 24), (37, 5, 67, 25)]);
        children.settle(&plan);
        assert!(!children.plan(1.0, client).has_covers());
        children.rescale();
        assert!(!children.plan(1.25, client).has_covers());
    }

    #[test]
    fn default_children_keep_the_pre_cover_plan_for_a_move_and_a_hide() {
        let mut children = Children::with_fakes(2);
        let ids = children.ids();
        let client = (150, 100);
        let old = Rect::new(10.0, 10.0, 10.0, 20.0);
        let new = Rect::new(20.0, 5.0, 15.0, 22.0);
        let other = Rect::new(80.0, 10.0, 15.0, 20.0);
        for (id, slot) in ids.iter().copied().zip([old, other]) {
            children.place(id, slot, Visibility::Shown).unwrap();
        }
        let first = children.plan(1.0, client);
        children.settle(&first);
        children.parent_presented(true);
        children.place(ids[0], new, Visibility::Shown).unwrap();
        children.place(ids[1], other, Visibility::Hidden).unwrap();
        let plan = children.plan(1.0, client);
        assert_eq!(
            plan,
            Plan::with_orders(
                vec![
                    (
                        0,
                        Some(Placement::resolve(old, Visibility::Shown, 1.0, client)),
                        Placement::resolve(new, Visibility::Shown, 1.0, client)
                    ),
                    (
                        1,
                        Some(Placement::resolve(other, Visibility::Shown, 1.0, client)),
                        Placement::Hidden
                    ),
                ],
                client,
                &[]
            )
        );
        assert_eq!(plan.reveal.rects, [(20, 5, 35, 27), (80, 10, 95, 30)]);
        assert_eq!(plan.reveal.lifted, [1]);
        assert!(plan.reveal.strips.is_empty());
        assert!(!plan.has_covers());
    }

    #[test]
    fn a_capture_with_only_black_in_the_old_slot_is_rejected() {
        let request = Request {
            area: (10, 10, 12, 11),
            old: (11, 10, 12, 11),
            target: DeviceBounds {
                x: 10,
                y: 10,
                width: 1,
                height: 1,
            },
        };
        let mut image = Image::new(2, 1, vec![255, 255, 255, 255, 0, 0, 0, 255]).unwrap();
        assert!(!has_old_pixels(&image, request));
        image.rgba[5] = 1;
        assert!(has_old_pixels(&image, request));
    }
}
