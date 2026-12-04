//! The lifetime and device rectangle of one child's cover. The host supplies the time and
//! owns the native operations. This module does no window work and holds no application callback.

use std::time::{Duration, Instant};

use crate::child_window::{CoverTicket, CoverUntilReady, DeviceBounds, Id, Placement};

use super::children::device_rect;

pub(super) type DeviceRect = (u32, u32, u32, u32);

pub(super) fn union(a: DeviceRect, b: DeviceRect) -> DeviceRect {
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Request {
    pub(super) area: DeviceRect,
    pub(super) old: DeviceRect,
    pub(super) target: DeviceBounds,
    pub(super) final_placement: bool,
}

pub(super) struct Cover<T> {
    option: Option<CoverUntilReady>,
    active: Option<Active<T>>,
    serial: u64,
    burst: Option<Burst>,
}

struct Burst {
    limit: Instant,
    interval: Duration,
    last_move: Instant,
}

struct Active<T> {
    ticket: CoverTicket,
    request: Request,
    deadline: Instant,
    window: T,
}

impl<T> Default for Cover<T> {
    fn default() -> Self {
        Self {
            option: None,
            active: None,
            serial: 0,
            burst: None,
        }
    }
}

impl<T> Cover<T> {
    pub(super) fn configure(&mut self, option: Option<CoverUntilReady>) -> Option<DeviceRect> {
        self.option = option.filter(|o| !o.timeout.is_zero());
        if self.option.is_none() {
            self.burst = None;
            self.clear()
        } else {
            None
        }
    }

    pub(super) fn request(
        &self,
        from: Option<Placement>,
        to: Placement,
        client: (u32, u32),
        final_placement: bool,
    ) -> Option<Request> {
        self.option?;
        let (Some(Placement::Shown(old)), Placement::Shown(target)) = (from, to) else {
            return None;
        };
        if old == target && !final_placement {
            return None;
        }
        let old = device_rect(old, client)?;
        let new = device_rect(target, client)?;
        Some(Request {
            area: union(old, new),
            old,
            target,
            final_placement,
        })
    }

    /// Replaces the old cover after the new one has painted. The old rectangle is damaged
    /// even when the new union is smaller or lies somewhere else.
    pub(super) fn start(
        &mut self,
        id: Id,
        request: Request,
        now: Instant,
        window: T,
    ) -> Option<DeviceRect> {
        let released = self.clear();
        if let Some((serial, deadline)) = self.timing(now, request.final_placement) {
            self.serial = serial;
            self.active = Some(Active {
                ticket: CoverTicket(id, serial),
                request,
                deadline,
                window,
            });
        } else {
            return Some(released.map_or(request.area, |old| union(old, request.area)));
        }
        released
    }

    /// A rejected picture or failed native operation gets the same quiet interval as a
    /// released cover. The next move can still be placed normally.
    pub(super) fn capture_failed(&mut self, now: Instant) -> Option<DeviceRect> {
        self.burst = self.option.map(|o| Burst {
            limit: now,
            interval: o.timeout,
            last_move: now,
        });
        self.clear()
    }

    pub(super) fn target(&self) -> Option<(CoverTicket, DeviceBounds)> {
        self.active.as_ref().map(|a| (a.ticket, a.request.target))
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.active.as_ref().map(|a| a.deadline)
    }

    pub(super) fn window(&self) -> Option<&T> {
        self.active.as_ref().map(|a| &a.window)
    }

    /// Keep an active cover during a burst. Once it releases, wait for a full interval
    /// without another move before capturing again.
    pub(super) fn allow_move(&mut self, now: Instant) -> bool {
        let Some(burst) = self.burst.as_mut() else {
            return true;
        };
        if self.active.is_none() && now.saturating_duration_since(burst.last_move) >= burst.interval
        {
            self.burst = None;
            return true;
        }
        burst.last_move = now;
        self.active.is_some()
    }

    pub(super) fn contains(&self, area: DeviceRect) -> bool {
        self.active
            .as_ref()
            .is_some_and(|a| union(a.request.area, area) == a.request.area)
    }

    /// Keep the same native window and picture, but acknowledge only the new target.
    pub(super) fn retarget(
        &mut self,
        id: Id,
        target: DeviceBounds,
        now: Instant,
    ) -> Option<DeviceRect> {
        self.active.as_ref()?;
        let Some((serial, deadline)) = self.timing(now, false) else {
            return self.clear();
        };
        let active = self.active.as_mut().expect("the cover is still active");
        self.serial = serial;
        active.ticket = CoverTicket(id, serial);
        active.request.target = target;
        active.deadline = deadline;
        None
    }

    fn timing(&mut self, now: Instant, final_placement: bool) -> Option<(u64, Instant)> {
        let interval = self.option?.timeout;
        let serial = self.serial.checked_add(1)?;
        let deadline = now.checked_add(interval)?;
        if final_placement {
            self.burst = None;
            return Some((serial, deadline));
        }
        if self.burst.is_none() {
            self.burst = Some(Burst {
                limit: now.checked_add(interval * 3)?,
                interval,
                last_move: now,
            });
        }
        let burst = self.burst.as_mut()?;
        burst.last_move = now;
        Some((serial, deadline.min(burst.limit)))
    }

    pub(super) fn ready(&mut self, ticket: CoverTicket) -> Option<DeviceRect> {
        if self.target().is_some_and(|(active, _)| active == ticket) {
            self.clear()
        } else {
            None
        }
    }

    pub(super) fn maintain(
        &mut self,
        now: Instant,
        is_visible: impl FnOnce() -> bool,
    ) -> Option<DeviceRect> {
        if self.deadline().is_some_and(|at| now >= at || !is_visible()) {
            if let Some(burst) = self.burst.as_mut().filter(|burst| now >= burst.limit) {
                burst.last_move = now;
            }
            self.clear()
        } else {
            None
        }
    }

    pub(super) fn cancel(&mut self) -> Option<DeviceRect> {
        self.burst = None;
        self.clear()
    }

    pub(super) fn clear(&mut self) -> Option<DeviceRect> {
        self.active.take().map(|active| active.request.area)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::{Clock, ManualClock};
    use std::cell::Cell;
    use std::time::Duration;

    const ID: Id = Id(7);

    #[test]
    fn an_extreme_timeout_is_clamped_and_still_starts_a_cover() {
        let mut cover = Cover::default();
        cover.configure(Some(CoverUntilReady::default().with_timeout(Duration::MAX)));
        let request = request(&cover);
        let now = ManualClock::new().now();
        cover.start(ID, request, now, ());
        assert_eq!(cover.deadline(), Some(now + Duration::from_secs(1)));
    }
    const OLD: DeviceBounds = DeviceBounds {
        x: -4,
        y: 6,
        width: 16,
        height: 10,
    };
    const NEW: DeviceBounds = DeviceBounds {
        x: 8,
        y: 3,
        width: 24,
        height: 10,
    };
    const CLIENT: (u32, u32) = (30, 20);

    fn enabled<T>() -> Cover<T> {
        let mut cover = Cover::default();
        cover.configure(Some(CoverUntilReady::default()));
        cover
    }

    fn request<T>(cover: &Cover<T>) -> Request {
        cover
            .request(
                Some(Placement::Shown(OLD)),
                Placement::Shown(NEW),
                CLIENT,
                false,
            )
            .unwrap()
    }

    #[test]
    fn only_an_enabled_move_between_different_shown_slots_gets_a_cover() {
        let mut cover = Cover::<()>::default();
        let from = Some(Placement::Shown(OLD));
        let to = Placement::Shown(NEW);
        assert_eq!(cover.request(from, to, CLIENT, false), None);
        cover.configure(Some(CoverUntilReady::default()));
        assert!(cover.request(from, to, CLIENT, false).is_some());
        for (a, b) in [
            (None, to),
            (Some(Placement::Hidden), to),
            (from, Placement::Hidden),
            (from, Placement::Parked(NEW)),
            (Some(to), to),
        ] {
            assert_eq!(cover.request(a, b, CLIENT, false), None);
        }
        assert_eq!(cover.request(from, to, (0, 0), false), None);
        cover.configure(Some(
            CoverUntilReady::default().with_timeout(Duration::ZERO),
        ));
        assert_eq!(cover.request(from, to, CLIENT, false), None);
    }

    #[test]
    fn the_cover_is_the_bounding_rectangle_of_both_clipped_device_slots() {
        let cover = enabled::<()>();
        assert_eq!(
            request(&cover),
            Request {
                old: (0, 6, 12, 16),
                area: (0, 3, 30, 16),
                target: NEW,
                final_placement: false,
            }
        );
        // Compute the bounding rectangle separately by walking the actual covered pixels.
        let mut seed = 814_u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((seed >> 16) % 16) as i32
        };
        for _ in 0..200 {
            let mut bounds = || DeviceBounds {
                x: next() - 4,
                y: next() - 4,
                width: next() + 5,
                height: next() + 5,
            };
            let (a, b) = (bounds(), bounds());
            let contains = |r: DeviceBounds, x, y| {
                (r.x..r.x + r.width).contains(&x) && (r.y..r.y + r.height).contains(&y)
            };
            if a == b
                || [a, b]
                    .iter()
                    .any(|&r| !(0..20).any(|y| (0..30).any(|x| contains(r, x, y))))
            {
                continue;
            }
            let pixels: Vec<_> = (0..20)
                .flat_map(|y| (0..30).map(move |x| (x, y)))
                .filter(|&(x, y)| contains(a, x, y) || contains(b, x, y))
                .collect();
            let xs = || pixels.iter().map(|&(x, _)| x as u32);
            let ys = || pixels.iter().map(|&(_, y)| y as u32);
            let area = (
                xs().min().unwrap(),
                ys().min().unwrap(),
                xs().max().unwrap() + 1,
                ys().max().unwrap() + 1,
            );
            let from = Some(Placement::Shown(a));
            assert_eq!(
                cover
                    .request(from, Placement::Shown(b), CLIENT, false)
                    .unwrap()
                    .area,
                area
            );
        }
    }

    #[test]
    fn ready_releases_the_cover_and_cancels_its_deadline() {
        let clock = ManualClock::new();
        let mut cover = enabled();
        let request = request(&cover);
        assert_eq!(cover.start(ID, request, clock.now(), ()), None);
        let (ticket, target) = cover.target().unwrap();
        assert_eq!(target, NEW);
        assert_eq!(cover.ready(CoverTicket(Id(8), ticket.1)), None);
        assert_eq!(cover.ready(ticket), Some(request.area));
        assert_eq!(cover.ready(ticket), None);
        assert_eq!(cover.target(), None);
        assert_eq!(cover.deadline(), None);
    }

    #[test]
    fn the_deadline_releases_a_cover_without_a_ready_message() {
        let clock = ManualClock::new();
        let mut cover = enabled();
        let request = request(&cover);
        let start = clock.now();
        cover.start(ID, request, start, ());
        assert_eq!(cover.deadline(), Some(start + Duration::from_millis(50)));
        clock.advance(Duration::from_millis(49));
        assert_eq!(cover.maintain(clock.now(), || true), None);
        clock.advance(Duration::from_millis(1));
        assert_eq!(cover.maintain(clock.now(), || true), Some(request.area));
        assert_eq!(cover.deadline(), None);
    }

    #[test]
    fn a_second_move_replaces_the_union_and_restarts_the_timeout_with_a_new_ticket() {
        let clock = ManualClock::new();
        let mut cover = enabled();
        let first = request(&cover);
        cover.start(ID, first, clock.now(), ());
        let old_ticket = cover.target().unwrap().0;
        let next = DeviceBounds { y: 12, ..NEW };
        let second = cover
            .request(
                Some(Placement::Shown(NEW)),
                Placement::Shown(next),
                CLIENT,
                false,
            )
            .unwrap();
        assert_eq!(second.area, (8, 3, 30, 20));
        clock.advance(Duration::from_millis(35));
        cover.configure(Some(
            CoverUntilReady::default().with_timeout(Duration::from_millis(90)),
        ));
        assert_eq!(cover.start(ID, second, clock.now(), ()), Some(first.area));
        let (new_ticket, target) = cover.target().unwrap();
        assert_eq!(target, next);
        assert_ne!(old_ticket, new_ticket);
        assert_eq!(cover.ready(old_ticket), None);
        clock.advance(Duration::from_millis(89));
        assert_eq!(cover.maintain(clock.now(), || true), None);
        clock.advance(Duration::from_millis(1));
        assert_eq!(cover.maintain(clock.now(), || true), Some(second.area));
    }

    #[test]
    fn a_destroyed_or_hidden_child_disposes_of_its_cover_before_the_deadline() {
        struct Window<'a>(&'a Cell<bool>);
        impl Drop for Window<'_> {
            fn drop(&mut self) {
                self.0.set(true);
            }
        }

        let disposed = Cell::new(false);
        let mut cover = enabled();
        let request = request(&cover);
        let now = ManualClock::new().now();
        cover.start(ID, request, now, Window(&disposed));
        assert!(!disposed.get());
        assert_eq!(cover.maintain(now, || false), Some(request.area));
        assert!(disposed.get());
        assert_eq!(cover.deadline(), None);
    }

    #[test]
    fn disabling_cover_releases_it_and_an_old_ticket_cannot_release_a_later_cover() {
        let mut cover = enabled();
        let request = request(&cover);
        let now = ManualClock::new().now();
        cover.start(ID, request, now, ());
        let old = cover.target().unwrap().0;
        assert_eq!(cover.configure(None), Some(request.area));
        assert!(cover.target().is_none());
        cover.configure(Some(CoverUntilReady::default()));
        cover.start(ID, request, now, ());
        assert_eq!(cover.ready(old), None);
        assert_eq!(cover.ready(cover.target().unwrap().0), Some(request.area));
    }
}
