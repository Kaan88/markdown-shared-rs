//! Captures and manages the host-owned covers around a frame that changes child placement.
//! Placement planning and readiness state stay in the host.

use super::*;
use crate::host::cover::union;
use crate::host::frame::{Deadlines, Visibility as HostVisibility, next_wake};
use crate::host::presents::Sent;
use crate::host::timers::NamedTimers;
use winit::event::WindowEvent;

impl<T> Children<T> {
    pub(in crate::host) fn place_for_frame(
        &mut self,
        id: Id,
        slot: Rect,
        visibility: Visibility,
        final_placement: bool,
    ) -> Result<(), Error> {
        let child = self
            .children
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or(Error::UnknownChild)?;
        child.frame.queue(slot, visibility, final_placement);
        Ok(())
    }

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

    pub(in crate::host) fn before_wait(
        &mut self,
        now: Instant,
        deadlines: &Deadlines,
        timers: &NamedTimers,
        hidden: bool,
    ) -> Option<Instant> {
        self.before_wait_with(now, deadlines, timers, hidden, NativeChild::is_visible)
    }

    fn before_wait_with(
        &mut self,
        now: Instant,
        deadlines: &Deadlines,
        timers: &NamedTimers,
        hidden: bool,
        is_visible: impl Fn(NativeChild) -> bool,
    ) -> Option<Instant> {
        self.maintain_covers_with(now, is_visible);
        next_wake(deadlines, timers, hidden, self.cover_deadline())
    }

    pub(in crate::host) fn maintain_covers_with(
        &mut self,
        now: Instant,
        is_visible: impl Fn(NativeChild) -> bool,
    ) {
        for child in &mut self.children {
            exposed(
                &mut self.exposed_cover,
                child.cover.maintain(now, || is_visible(child.native)),
            );
        }
    }

    pub(in crate::host) fn cancel_covers(&mut self) {
        self.can_cover = false;
        for child in &mut self.children {
            exposed(&mut self.exposed_cover, child.cover.cancel());
        }
    }

    pub(in crate::host) fn cover_window_event(&mut self, event: &WindowEvent) {
        if matches!(event, WindowEvent::Resized(_) | WindowEvent::Occluded(true)) {
            self.cancel_covers();
        }
    }

    pub(in crate::host) fn hide_parent(&mut self, visibility: &mut HostVisibility) {
        visibility.set_app_hidden(true);
        self.cancel_covers();
    }

    pub(in crate::host) fn parent_presented(&mut self, sent: &Sent, on_screen: bool) {
        match sent {
            Sent::Done => self.can_cover = on_screen,
            Sent::Failed(_) => self.can_cover = false,
            Sent::Nothing => {}
        }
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

    /// Capture every required picture before showing a new window. Reuse a window that
    /// already covers the union on ordinary moves. A failed attempt starts a quiet interval.
    fn prepare_covers_with<P>(
        &mut self,
        plan: &Plan,
        clock: impl Fn() -> Instant,
        capture: impl Fn(&Child<T>, Request) -> Option<P>,
        show: impl Fn(&Child<T>, P) -> Option<T>,
        flush: impl FnOnce() -> bool,
    ) {
        let now = clock();
        let mut snapshots = Vec::new();
        let mut reused = Vec::new();
        for &(i, request) in &plan.covers {
            let child = &mut self.children[i];
            let released = child.cover.maintain(now, || true);
            exposed(&mut self.exposed_cover, released);
            if !request.final_placement && (released.is_some() || !child.cover.allow_move(now)) {
                continue;
            }
            if !request.final_placement && child.cover.contains(request.area) {
                reused.push((i, request.target));
            } else if let Some(pixels) = capture(child, request) {
                snapshots.push((i, request, pixels));
            } else {
                exposed(&mut self.exposed_cover, child.cover.capture_failed(clock()));
            }
        }
        for &(i, _) in &plan.changes {
            if !reused.iter().any(|&(owner, _)| owner == i)
                && !snapshots.iter().any(|&(owner, ..)| owner == i)
            {
                exposed(&mut self.exposed_cover, self.children[i].cover.clear());
            }
        }
        let mut shown = Vec::new();
        for (i, request, pixels) in snapshots {
            let child = &mut self.children[i];
            if let Some(window) = show(child, pixels) {
                exposed(&mut self.exposed_cover, child.cover.clear());
                shown.push((i, request, window));
            } else {
                exposed(&mut self.exposed_cover, child.cover.capture_failed(clock()));
                exposed(&mut self.exposed_cover, Some(request.area));
            }
        }
        if shown.is_empty() && reused.is_empty() {
            return;
        }
        let flushed = shown.is_empty() || flush();
        let ready_at = clock();
        for (i, target) in reused {
            let child = &mut self.children[i];
            exposed(
                &mut self.exposed_cover,
                child.cover.retarget(child.id, target, ready_at),
            );
        }
        for (i, request, window) in shown {
            let child = &mut self.children[i];
            let area = if flushed {
                child.cover.start(child.id, request, ready_at, window)
            } else {
                drop(window);
                exposed(
                    &mut self.exposed_cover,
                    child.cover.capture_failed(ready_at),
                );
                Some(request.area)
            };
            exposed(&mut self.exposed_cover, area);
        }
    }
}

impl Children {
    pub(in crate::host) fn prepare_covers(&mut self, plan: &Plan) {
        self.prepare_covers_with(
            plan,
            Instant::now,
            capture_cover,
            |child, (bounds, image)| {
                NativeCover::show(child.native, bounds, image, child.cover.window())
            },
            NativeCover::flush,
        );
    }
}

fn capture_cover(child: &Child<NativeCover>, request: Request) -> Option<(DeviceBounds, Image)> {
    let native = child.native;
    if !native.is_visible() {
        return None;
    }
    let bounds = bounds_from_rect(request.area)?;
    let mut image = native.capture(bounds, CaptureSource::Parent).ok()?;
    if !request.final_placement && child.cover.contains(request.old) {
        child.cover.window()?.preserve_pixels(bounds, &mut image);
    } else {
        let Placement::Shown(old) = child.frame.applied? else {
            return None;
        };
        let reader = native.capture(old, CaptureSource::Child).ok()?;
        // The parent surface under a child can still hold a previous cover's GDI pixels.
        // Only a separate child print may supply the old reader slot of a fresh cover.
        fresh_reader_pixels(&mut image, request, old, &reader)?;
        if !request.final_placement
            && let Some(previous) = child.cover.window()
        {
            previous.preserve_pixels(bounds, &mut image);
        }
    }
    has_old_pixels(&image, request).then_some((bounds, image))
}

fn copy_reader(
    image: &mut Image,
    request: Request,
    old: DeviceBounds,
    reader: &Image,
) -> Option<()> {
    if (reader.width, reader.height) != (old.width as u32, old.height as u32) {
        return None;
    }
    let (left, top, right, bottom) = request.old;
    let from_x = (i64::from(left) - i64::from(old.x)) as usize;
    let from_y = (i64::from(top) - i64::from(old.y)) as usize;
    let width = (right - left) as usize;
    let stride = reader.width as usize;
    let to_stride = image.width as usize;
    if from_x + width > stride || from_y + (bottom - top) as usize > reader.height as usize {
        return None;
    }
    for row in 0..(bottom - top) as usize {
        let from = ((from_y + row) * stride + from_x) * 4;
        let to = (((top - request.area.1) as usize + row) * to_stride
            + (left - request.area.0) as usize)
            * 4;
        image.rgba[to..to + width * 4].copy_from_slice(&reader.rgba[from..from + width * 4]);
    }
    Some(())
}

fn fresh_reader_pixels(
    image: &mut Image,
    request: Request,
    old: DeviceBounds,
    reader: &Image,
) -> Option<()> {
    copy_reader(image, request, old, reader)?;
    has_old_pixels(image, request).then_some(())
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
/// reader slot with less than one percent nonblack pixels, rounding up to a whole pixel.
fn has_old_pixels(image: &Image, request: Request) -> bool {
    let (x0, y0, x1, y1) = request.old;
    let mut needed = (u64::from(x1 - x0) * u64::from(y1 - y0)).div_ceil(100);
    needed != 0
        && (y0..y1).any(|y| {
            (x0..x1).any(|x| {
                if image
                    .pixel(x - request.area.0, y - request.area.1)
                    .is_some_and(|[r, g, b, _]| r != 0 || g != 0 || b != 0)
                {
                    needed -= 1;
                }
                needed == 0
            })
        })
}

pub(super) fn exposed(damage: &mut Option<DeviceRect>, area: Option<DeviceRect>) {
    if let Some(area) = area {
        *damage = Some(damage.map_or(area, |old| union(old, area)));
    }
}

#[cfg(test)]
#[path = "cover_burst_tests.rs"]
mod burst_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::{Clock, ManualClock};
    use std::cell::Cell;
    use std::time::Duration;
    use winit::dpi::PhysicalSize;

    struct Window(Rc<Cell<usize>>);

    impl Drop for Window {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    const CLIENT: (u32, u32) = (100, 100);
    const AREA: DeviceRect = (2, 3, 45, 33);

    fn setup(n: usize) -> (Children<Window>, Instant) {
        let mut children = Children::fake_children(n);
        for id in children.ids() {
            children
                .set_cover(id, Some(CoverUntilReady::default()))
                .unwrap();
            children
                .place(id, Rect::new(2.0, 3.0, 30.0, 30.0), Visibility::Shown)
                .unwrap();
        }
        let plan = children.plan(1.0, CLIENT);
        children.settle(&plan);
        children.parent_presented(&Sent::Done, true);
        (children, ManualClock::new().now())
    }

    fn move_child(children: &mut Children<Window>, i: usize, x: f32, width: f32) {
        let id = children.children[i].id;
        children
            .place(id, Rect::new(x, 3.0, width, 30.0), Visibility::Shown)
            .unwrap();
    }

    fn start_cover() -> (Children<Window>, Instant, Rc<Cell<usize>>) {
        let (mut children, now) = setup(1);
        let drops = Rc::new(Cell::new(0));
        move_child(&mut children, 0, 5.0, 40.0);
        let plan = children.plan(1.0, CLIENT);
        children.prepare_covers_with(
            &plan,
            || now,
            |_, req| Some(req.area),
            |_, area| {
                assert_eq!(area, AREA);
                Some(Window(drops.clone()))
            },
            || true,
        );
        children.settle(&plan);
        assert!(children.cover_target(children.ids()[0]).is_some());
        (children, now, drops)
    }

    fn assert_released(children: &mut Children<Window>, drops: &Cell<usize>) {
        assert_eq!(drops.get(), 1);
        assert_eq!(children.cover_deadline(), None);
        assert_eq!(children.take_cover_damage(), Some(AREA));
    }

    #[test]
    fn acknowledging_between_animation_frames_cannot_restart_capture_until_the_reader_is_still() {
        let (mut children, now, drops) = start_cover();
        let id = children.ids()[0];
        assert!(children.ready(id, children.cover_target(id).unwrap().0));
        assert_released(&mut children, &drops);

        for frame in 1..=12 {
            move_child(&mut children, 0, 5.0 + frame as f32, 40.0);
            let plan = children.plan(1.0, CLIENT);
            children.prepare_covers_with::<()>(
                &plan,
                || now + Duration::from_millis(16 * frame),
                |_, _| panic!("the previous acknowledgement must not permit a new capture"),
                |_, _| unreachable!(),
                || unreachable!(),
            );
            assert_eq!(children.cover_target(id), None);
            children.settle(&plan);
        }
        move_child(&mut children, 0, 18.0, 40.0);
        let plan = children.plan(1.0, CLIENT);
        children.prepare_covers_with(
            &plan,
            || now + Duration::from_millis(242),
            |_, _| Some(()),
            |_, _| Some(Window(drops.clone())),
            || true,
        );
        assert!(children.cover_target(id).is_some());
    }

    #[test]
    fn an_expired_cover_keeps_its_original_quiet_interval() {
        let (mut children, now, drops) = start_cover();
        let id = children.ids()[0];
        children
            .set_cover(
                id,
                Some(CoverUntilReady::default().with_timeout(Duration::from_millis(10))),
            )
            .unwrap();
        move_child(&mut children, 0, 8.0, 20.0);
        let plan = children.plan(1.0, CLIENT);
        children.prepare_covers_with::<()>(
            &plan,
            || now + Duration::from_millis(20),
            |_, _| unreachable!(),
            |_, _| unreachable!(),
            || unreachable!(),
        );
        children.settle(&plan);
        children.maintain_covers_with(now + Duration::from_millis(30), |_| true);
        assert_released(&mut children, &drops);
        move_child(&mut children, 0, 9.0, 20.0);
        let plan = children.plan(1.0, CLIENT);
        children.prepare_covers_with::<()>(
            &plan,
            || now + Duration::from_millis(35),
            |_, _| panic!("release must keep the burst's original interval"),
            |_, _| unreachable!(),
            || unreachable!(),
        );
    }

    #[test]
    fn a_move_in_the_turn_that_expires_a_cover_stays_uncovered() {
        let (mut children, now, drops) = start_cover();
        move_child(&mut children, 0, 8.0, 30.0);
        let plan = children.plan(1.0, CLIENT);
        children.prepare_covers_with::<()>(
            &plan,
            || now + Duration::from_millis(50),
            |_, _| panic!("the expiry turn must not replace the cover"),
            |_, _| unreachable!(),
            || unreachable!(),
        );
        assert_released(&mut children, &drops);
    }

    #[test]
    fn capture_and_compositor_wait_do_not_spend_the_new_cover_timeout() {
        let (mut children, _) = setup(1);
        let clock = ManualClock::new();
        let start = clock.now();
        move_child(&mut children, 0, 5.0, 40.0);
        let plan = children.plan(1.0, CLIENT);
        children.prepare_covers_with(
            &plan,
            || clock.now(),
            |_, _| {
                clock.advance_ms(45);
                Some(())
            },
            |_, _| Some(Window(Rc::new(Cell::new(0)))),
            || {
                clock.advance_ms(10);
                true
            },
        );
        assert_eq!(
            children.cover_deadline(),
            Some(start + Duration::from_millis(105))
        );
    }

    #[test]
    fn only_a_successful_visible_parent_present_enables_new_covers() {
        let (mut children, _) = setup(1);
        for (sent, on_screen, allowed) in [
            (Sent::Done, false, false),
            (Sent::Nothing, true, false),
            (Sent::Done, true, true),
            (Sent::Nothing, true, true),
            (Sent::Failed("present".into()), true, false),
        ] {
            children.parent_presented(&sent, on_screen);
            move_child(&mut children, 0, 5.0, 40.0);
            assert_eq!(children.plan(1.0, CLIENT).has_covers(), allowed);
        }
    }

    #[test]
    fn released_cover_damage_is_queued_and_presented_once_when_the_bitmap_still_fits() {
        use crate::host::{frame::Damage, run::released_cover_repaint};

        for (client, expected) in [
            (Some(CLIENT), Some(AREA)),
            (None, None),
            (Some((44, 100)), None),
        ] {
            let (mut children, _, _) = start_cover();
            let id = children.ids()[0];
            assert!(children.ready(id, children.cover_target(id).unwrap().0));
            let mut damage = Damage::default();
            assert_eq!(
                released_cover_repaint(&mut children, &mut damage, 2.0, || client),
                expected
            );
            assert_eq!(damage.device(2.0, CLIENT.0, CLIENT.1), Some(AREA));
            assert_eq!(
                released_cover_repaint(&mut children, &mut damage, 2.0, || unreachable!()),
                None
            );
        }
    }

    #[test]
    fn unregistering_drops_the_window_and_damages_its_area() {
        let (mut children, _, drops) = start_cover();
        assert!(children.remove(children.ids()[0]));
        assert_released(&mut children, &drops);
    }

    #[test]
    fn resizing_the_parent_releases_its_cover_and_invalidates_the_previous_present() {
        let (mut children, _, drops) = start_cover();
        children.cover_window_event(&WindowEvent::Resized(PhysicalSize::new(101, 100)));
        assert_released(&mut children, &drops);
        assert!(!children.can_cover);
    }

    #[test]
    fn occlusion_releases_the_cover_and_becoming_visible_alone_does_not_start_one() {
        let (mut children, _, drops) = start_cover();
        children.cover_window_event(&WindowEvent::Occluded(false));
        assert_eq!(drops.get(), 0);
        children.cover_window_event(&WindowEvent::Occluded(true));
        assert_released(&mut children, &drops);
        assert!(!children.can_cover);
    }

    #[test]
    fn hiding_the_parent_releases_its_cover() {
        let (mut children, _, drops) = start_cover();
        let mut visibility = HostVisibility::default();
        children.hide_parent(&mut visibility);
        assert!(visibility.app_hidden());
        assert_released(&mut children, &drops);
    }

    #[test]
    fn changing_scale_releases_the_cover() {
        let (mut children, _, drops) = start_cover();
        children.rescale();
        assert_released(&mut children, &drops);
    }

    #[test]
    fn the_cover_deadline_wakes_an_idle_loop_and_maintenance_drops_the_window() {
        let (mut children, now, drops) = start_cover();
        let at = now + Duration::from_millis(50);
        assert_eq!(
            children.before_wait_with(
                now,
                &Deadlines::default(),
                &NamedTimers::default(),
                false,
                |_| true,
            ),
            Some(at)
        );
        assert_eq!(
            children.before_wait_with(
                at,
                &Deadlines::default(),
                &NamedTimers::default(),
                false,
                |_| true
            ),
            None
        );
        assert_released(&mut children, &drops);
    }

    #[test]
    fn a_failed_apply_drops_the_prepared_cover_and_damages_its_area() {
        let (mut children, now, drops) = start_cover();
        move_child(&mut children, 0, 8.0, 20.0);
        let plan = children.plan(1.0, CLIENT);
        children.prepare_covers_with::<()>(
            &plan,
            || now,
            |_, _| panic!("contained move"),
            |_, _| unreachable!(),
            || unreachable!(),
        );
        children.apply_plan_with(plan, |_, _, _, _, _| false);
        assert_released(&mut children, &drops);
        assert!(children.children[0].frame.applied.is_none());
    }

    #[test]
    fn a_failed_flush_drops_the_new_window_and_damages_its_area() {
        let (mut children, now) = setup(1);
        let drops = Rc::new(Cell::new(0));
        move_child(&mut children, 0, 5.0, 40.0);
        let plan = children.plan(1.0, CLIENT);
        children.prepare_covers_with(
            &plan,
            || now,
            |_, _| Some(()),
            |_, _| Some(Window(drops.clone())),
            || false,
        );
        assert_released(&mut children, &drops);
    }

    #[test]
    fn a_failed_capture_clears_the_old_cover_and_never_shows_the_other_childs_picture_on_it() {
        let (mut children, now) = setup(2);
        let (first, second) = (children.children[0].id, children.children[1].id);
        let drops = Rc::new(Cell::new(0));
        move_child(&mut children, 0, 5.0, 40.0);
        let plan = children.plan(1.0, CLIENT);
        children.prepare_covers_with(
            &plan,
            || now,
            |_, _| Some(()),
            |_, _| Some(Window(drops.clone())),
            || true,
        );
        children.settle(&plan);
        move_child(&mut children, 0, 9.0, 48.0);
        move_child(&mut children, 1, 30.0, 40.0);
        let plan = children.plan(1.0, CLIENT);
        let other = Rc::new(Cell::new(0));
        children.prepare_covers_with(
            &plan,
            || now,
            |child, _| (child.id != first).then_some(child.id),
            |recipient, source| {
                assert_eq!(recipient.id, second);
                assert_eq!(recipient.id, source);
                Some(Window(other.clone()))
            },
            || true,
        );
        let ids = children.ids();
        assert!(children.cover_target(ids[0]).is_none());
        assert!(children.cover_target(ids[1]).is_some());
        assert_eq!(drops.get(), 1);
        assert_eq!(other.get(), 0);
        assert_eq!(children.take_cover_damage(), Some(AREA));
    }

    #[test]
    fn a_failed_show_retires_the_old_window_without_flushing() {
        let (mut children, now, drops) = start_cover();
        move_child(&mut children, 0, 8.0, 48.0);
        let plan = children.plan(1.0, CLIENT);
        children.prepare_covers_with(
            &plan,
            || now,
            |_, _| Some(()),
            |child, _| {
                assert!(child.cover.window().is_some());
                None
            },
            || panic!("no new cover to flush"),
        );
        assert_eq!(drops.get(), 1);
        assert_eq!(children.cover_deadline(), None);
        assert_eq!(children.take_cover_damage(), Some((2, 3, 56, 33)));
    }

    #[test]
    fn hiding_the_child_retires_its_cover_without_capturing() {
        let (mut children, now, drops) = start_cover();
        children
            .place(children.ids()[0], Rect::default(), Visibility::Hidden)
            .unwrap();
        let plan = children.plan(1.0, CLIENT);
        children.prepare_covers_with::<()>(
            &plan,
            || now,
            |_, _| panic!("hidden placement"),
            |_, _| unreachable!(),
            || unreachable!(),
        );
        assert_released(&mut children, &drops);
    }

    #[test]
    fn growth_replaces_the_window_but_keeps_the_same_burst_limit() {
        let (mut children, now, drops) = start_cover();
        move_child(&mut children, 0, 9.0, 48.0);
        let plan = children.plan(1.0, CLIENT);
        children.prepare_covers_with(
            &plan,
            || now + Duration::from_millis(40),
            |_, r| Some(r.area),
            |child, area| {
                assert!(child.cover.window().is_some());
                assert_eq!(area, (5, 3, 57, 33));
                Some(Window(drops.clone()))
            },
            || true,
        );
        assert_eq!(drops.get(), 1);
        assert_eq!(children.take_cover_damage(), Some(AREA));
        children.settle(&plan);
        for (elapsed, width) in [(80, 49.0), (120, 50.0)] {
            move_child(&mut children, 0, 9.0, width);
            let plan = children.plan(1.0, CLIENT);
            children.prepare_covers_with(
                &plan,
                || now + Duration::from_millis(elapsed),
                |_, _| Some(()),
                |_, _| Some(Window(drops.clone())),
                || true,
            );
            children.settle(&plan);
        }
        assert_eq!(
            children.cover_deadline(),
            Some(now + Duration::from_millis(150))
        );
    }

    #[test]
    fn contained_moves_only_reticket_and_stop_covering_after_three_timeouts() {
        let (mut children, now, drops) = start_cover();
        let id = children.ids()[0];
        let first = children.cover_target(id).unwrap().0;
        for (elapsed, x) in [(40, 6.0), (80, 8.0), (120, 10.0)] {
            move_child(&mut children, 0, x, 20.0);
            let plan = children.plan(1.0, CLIENT);
            children.prepare_covers_with::<()>(
                &plan,
                || now + Duration::from_millis(elapsed),
                |_, _| panic!("contained move captured"),
                |_, _| unreachable!(),
                || unreachable!(),
            );
            children.settle(&plan);
            assert_ne!(children.cover_target(id).unwrap().0, first);
            assert_eq!(children.cover_target(id).unwrap().1.x, x as i32);
            assert_eq!(drops.get(), 0);
        }
        assert_eq!(
            children.cover_deadline(),
            Some(now + Duration::from_millis(150))
        );
        assert!(!children.ready(id, first));
        children.maintain_covers_with(now + Duration::from_millis(150), |_| true);
        assert_released(&mut children, &drops);
        for (elapsed, x) in [(160, 11.0), (201, 12.0)] {
            move_child(&mut children, 0, x, 20.0);
            let plan = children.plan(1.0, CLIENT);
            children.prepare_covers_with::<()>(
                &plan,
                || now + Duration::from_millis(elapsed),
                |_, _| panic!("animation should remain uncovered"),
                |_, _| unreachable!(),
                || unreachable!(),
            );
            children.settle(&plan);
        }
        move_child(&mut children, 0, 13.0, 20.0);
        let plan = children.plan(1.0, CLIENT);
        children.prepare_covers_with(
            &plan,
            || now + Duration::from_millis(252),
            |_, _| Some(()),
            |_, _| Some(Window(drops.clone())),
            || true,
        );
        assert!(children.cover_target(id).is_some());
    }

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
        children.parent_presented(&Sent::Done, true);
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
        children.parent_presented(&Sent::Done, true);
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
            final_placement: false,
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

    #[test]
    fn stray_nonblack_pixels_must_fill_at_least_one_percent_of_the_old_slot() {
        let bounds = DeviceBounds {
            x: 0,
            y: 0,
            width: 200,
            height: 1,
        };
        let request = Request {
            final_placement: false,
            area: (0, 0, 201, 1),
            old: (0, 0, 200, 1),
            target: bounds,
        };
        let mut image = Image::new(201, 1, [0, 0, 0, 255].repeat(201)).unwrap();
        image.rgba[800] = 100; // Outside the reader.
        image.rgba[0] = 1;
        assert!(!has_old_pixels(&image, request));
        image.rgba[4] = 1;
        assert!(has_old_pixels(&image, request));
    }

    #[test]
    fn a_stale_parent_pixel_cannot_supply_an_omitted_reader() {
        let old = DeviceBounds {
            x: -1,
            y: 1,
            width: 2,
            height: 1,
        };
        let request = Request {
            final_placement: false,
            area: (0, 0, 2, 2),
            old: (0, 1, 1, 2),
            target: old,
        };
        let mut parent = Image::new(2, 2, [91, 92, 93, 255].repeat(4)).unwrap();
        let missing = Image::new(2, 1, [0, 0, 0, 255].repeat(2)).unwrap();
        assert!(has_old_pixels(&parent, request));
        assert_eq!(
            fresh_reader_pixels(&mut parent, request, old, &missing),
            None
        );
        assert_eq!(parent.pixel(0, 1), Some([0, 0, 0, 255]));
        let fresh = Image::new(2, 1, vec![1, 2, 3, 255, 4, 5, 6, 255]).unwrap();
        assert_eq!(
            fresh_reader_pixels(&mut parent, request, old, &fresh),
            Some(())
        );
        assert_eq!(parent.pixel(0, 1), Some([4, 5, 6, 255]));
        assert_eq!(parent.pixel(1, 1), Some([91, 92, 93, 255]));
    }
}
