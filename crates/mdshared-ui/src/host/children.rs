//! The host's borrowed children: collect placement while painting, apply it once before present.
//!
//! A frame in which a child's placement changes runs in three steps (see
//! [`draw_place_present`](super::run::draw_place_present)): [`Children::plan`] works out every
//! change and what it uncovers or covers ([`Reveal`]), [`Children::reveal`] puts this frame's
//! pixels for those rectangles on screen, and [`Children::apply_plan`] moves the children. A
//! frame with no change plans nothing, reveals nothing and allocates nothing.

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use mdshared_text::Bitmap;
use mdshared_text::image::Image;
use winit::raw_window_handle::RawWindowHandle;
use winit::window::Window;

use crate::child_window::{
    CaptureSource, DeviceBounds, Error, Frame, Id, Placement, SetBounds, Visibility,
};
use crate::frost;
use crate::gfx::Rect;
use crate::platform::child_window::NativeChild;

/// The last id handed out by any host in this process. Ids are never reused, not even by
/// another host or a later run of the host: an old [`Id`] then names nothing, rather than a
/// child registered with a host that started after it.
static LAST_ID: AtomicU64 = AtomicU64::new(0);

struct Child {
    id: Id,
    native: NativeChild,
    adapter: Option<Rc<dyn SetBounds>>,
    frame: Frame,
}

pub(super) struct Children {
    enabled: bool,
    children: Vec<Child>,
}

impl Children {
    pub(super) fn new(enabled: bool) -> Self {
        Self {
            enabled,
            children: Vec::new(),
        }
    }

    pub(super) fn register(
        &mut self,
        window: &Window,
        raw: RawWindowHandle,
        adapter: Option<Rc<dyn SetBounds>>,
    ) -> Result<Id, Error> {
        let native = NativeChild::new(window, raw, self.enabled)?;
        if self.children.iter().any(|c| c.native == native) {
            return Err(Error::AlreadyRegistered);
        }
        let id = self.issue()?;
        self.children.push(Child {
            id,
            native,
            adapter,
            frame: Frame::default(),
        });
        Ok(id)
    }

    /// The next id, unique in the process; [`Error::TooManyChildren`] when they have run out.
    fn issue(&mut self) -> Result<Id, Error> {
        LAST_ID
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |last| {
                last.checked_add(1)
            })
            .map(|last| Id(last + 1))
            .map_err(|_| Error::TooManyChildren)
    }

    pub(super) fn remove(&mut self, id: Id) -> bool {
        if let Some(i) = self.children.iter().position(|c| c.id == id) {
            self.children.remove(i);
            true
        } else {
            false
        }
    }

    pub(super) fn place(
        &mut self,
        id: Id,
        slot: Rect,
        visibility: Visibility,
    ) -> Result<(), Error> {
        let child = self
            .children
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or(Error::UnknownChild)?;
        child.frame.queue(slot, visibility);
        Ok(())
    }

    pub(super) fn capture(&self, id: Id, source: CaptureSource) -> Result<Image, Error> {
        let child = self
            .children
            .iter()
            .find(|c| c.id == id)
            .ok_or(Error::UnknownChild)?;
        let Some(Placement::Shown(bounds)) = child.frame.applied else {
            return Err(Error::NotShown);
        };
        child.native.capture(bounds, source)
    }

    pub(super) fn rescale(&mut self) {
        for child in &mut self.children {
            child.frame.rescale();
        }
    }

    /// Takes every child's submission of this frame and works out which placements change, and
    /// what the window must show before they do ([`Plan::new`]). Nothing moves yet. A frame
    /// with no change gives an empty plan, which allocates nothing.
    pub(super) fn plan(&mut self, scale: f32, client: (u32, u32)) -> Plan {
        let mut changes = Vec::new();
        for (i, child) in self.children.iter_mut().enumerate() {
            if let Some(to) = child.frame.take_change(scale, client) {
                changes.push((i, child.frame.applied, to));
            }
        }
        let moves = changes.clone();
        let mut plan = Plan::new(changes, client);
        if moves.iter().any(|&(_, from, to)| is_visible_move(from, to)) {
            let occupied: Vec<(usize, DeviceBounds)> = self
                .children
                .iter()
                .enumerate()
                .filter_map(|(i, c)| match c.frame.applied {
                    Some(Placement::Shown(b)) => Some((i, b)),
                    _ => None,
                })
                .collect();
            // The children whose strip is not refreshed: none on this branch. A per-child
            // opt-out passes its list here (docs/features/barbican-child-present-order.md).
            plan.add_strips(&moves, &occupied, client, &[]);
        }
        plan
    }

    /// Puts this frame's pixels for `plan`'s [`Reveal`] rectangles straight into the window,
    /// before any child moves: without the window's usual clip around its children, except
    /// that every visible child that is not leaving the client area keeps its own pixels
    /// (Windows; nothing elsewhere, where no child registers). `key` takes the frosted
    /// chrome's flat colour out, as the present does. Nothing at all for a plan that reveals
    /// nothing. `Some(ok)` is the platform's answer when a reveal ran (false when a call or a
    /// piece failed); `None` when there was nothing to reveal or no child to reveal through.
    pub(super) fn reveal(
        &self,
        plan: &Plan,
        bmp: &Bitmap,
        key: Option<&frost::Key>,
    ) -> Option<bool> {
        if plan.reveal.is_empty() {
            return None;
        }
        let any = self.children.first()?;
        let native = |&i: &usize| self.children.get(i).map(|c| c.native);
        let mut ok = true;
        if !plan.reveal.rects.is_empty() {
            let pieces: Vec<_> = plan
                .reveal
                .rects
                .iter()
                .filter_map(|&r| super::frame::rect_pixels(bmp, r, key))
                .collect();
            let lifted: Vec<NativeChild> = plan.reveal.lifted.iter().filter_map(native).collect();
            ok &= any.native.reveal(&lifted, &pieces);
        }
        if !plan.reveal.strips.is_empty() {
            // The strips lie under the children that are shrinking or moving, so those are
            // lifted out of the clip for this write (and only this one).
            let pieces: Vec<_> = plan
                .reveal
                .strips
                .iter()
                .filter_map(|&(_, r)| super::frame::rect_pixels(bmp, r, key))
                .collect();
            let mut owners: Vec<usize> = plan.reveal.strips.iter().map(|&(i, _)| i).collect();
            owners.dedup();
            let lifted: Vec<NativeChild> = owners.iter().filter_map(native).collect();
            ok &= any.native.reveal(&lifted, &pieces);
        }
        Some(ok)
    }

    /// Moves the children as `plan` says, in registration order. A failed move records no
    /// placement, so a later frame tries again.
    pub(super) fn apply_plan(&mut self, plan: Plan) {
        let strips = plan.reveal.strips;
        for (i, placement) in plan.changes {
            let Some(child) = self.children.get_mut(i) else {
                continue;
            };
            let was_visible = child.frame.applied.is_some_and(|p| p != Placement::Hidden);
            // A child whose strip was just written must not have its old pixels copied to
            // its new place: the strip is part of them.
            let copy = !strips.iter().any(|&(owner, _)| owner == i);
            child.frame.applied = child
                .native
                .apply(placement, was_visible, child.adapter.as_deref(), copy)
                .then_some(placement);
        }
    }

    /// A list of `n` children that name no window: enough to plan with, not to place.
    #[cfg(test)]
    pub(super) fn with_fakes(n: usize) -> Self {
        let mut c = Self::new(false);
        for k in 0..n {
            let id = c.issue().expect("an id");
            c.children.push(Child {
                id,
                native: NativeChild::fake(k as isize + 1),
                adapter: None,
                frame: Frame::default(),
            });
        }
        c
    }

    #[cfg(test)]
    pub(super) fn ids(&self) -> Vec<Id> {
        self.children.iter().map(|c| c.id).collect()
    }

    /// Records `plan`'s placements as applied, as a successful `apply_plan` would.
    #[cfg(test)]
    pub(super) fn settle(&mut self, plan: &Plan) {
        for &(i, to) in &plan.changes {
            self.children[i].frame.applied = Some(to);
        }
    }

    pub(super) fn focus_parent(&self) {
        // A press in the main window did not hit a child. Do not take focus from any other
        // window, and do not call SetFocus at all when the parent already has it.
        self.children.iter().any(|c| c.native.focus_parent());
    }

    pub(super) fn any(&self) -> bool {
        !self.children.is_empty()
    }

    pub(super) fn focused(&self) -> Option<Id> {
        self.children
            .iter()
            .find(|c| c.native.has_focus())
            .map(|c| c.id)
    }
}

/// The changes of one frame: which child (by its place in registration order) goes where, and
/// what the window must show before they move.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Plan {
    changes: Vec<(usize, Placement)>,
    pub(super) reveal: Reveal,
}

/// The window's own pixels to put on screen before children move, so that what the
/// compositor shows between the move and the frame's present is this frame's picture rather
/// than whatever the window last held there.
///
/// The window's present clips its children out (winit gives the window `WS_CLIPCHILDREN`), so
/// the pixels under a shown child are never written while it is there: they are whatever was
/// drawn there before the child came, which can be seconds old. When the child leaves, the
/// compositor can show those old pixels for one frame before the present after the move lands.
/// When a child enters a rectangle, the present after the move skips it, so until the child's
/// own content is drawn (a WebView2 takes a frame or more) the old pixels show through it.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Reveal {
    /// Device rectangles (x0, y0, x1, y1) cut to the client area, in the order of the changes.
    pub(super) rects: Vec<(u32, u32, u32, u32)>,
    /// The children (place in registration order) leaving the client area this frame, which
    /// are not kept out of the reveal: their pixels are about to go.
    pub(super) lifted: Vec<usize>,
    /// The strips of old rectangles that visible children uncover by moving or shrinking,
    /// each with its child (place in registration order): device rectangles cut to the client
    /// area, in the order of the changes. Written after `rects`, with the owner lifted out of
    /// the clip. See [`strip`](super::strip).
    pub(super) strips: Vec<(usize, (u32, u32, u32, u32))>,
}

impl Reveal {
    /// Whether nothing at all is to be written.
    pub(super) fn is_empty(&self) -> bool {
        self.rects.is_empty() && self.strips.is_empty()
    }
}

/// Whether a child goes from one shown rectangle to a different one: the case whose old
/// rectangle's uncovered part is refreshed.
fn is_visible_move(from: Option<Placement>, to: Placement) -> bool {
    matches!((from, to), (Some(Placement::Shown(a)), Placement::Shown(b)) if a != b)
}

impl Plan {
    /// The plan for `changes`: for each, the child's place in registration order, the
    /// placement in force (`None` before the first) and the new one. `client` is the client
    /// area in device px.
    ///
    /// Which rectangles are revealed, and why:
    ///
    /// * A child leaving the client area (shown, then hidden or parked) reveals its old
    ///   rectangle, and is lifted out of the clip there, since nothing of its own pixels is
    ///   needed again: a hidden child is repainted when shown, and a parked one sits wholly
    ///   outside the client, so a later move back has nothing to copy and repaints too.
    /// * A child coming into the client area or moving within it reveals its new rectangle.
    ///   It is not yet there (a moving child is still at its old place and keeps its pixels
    ///   there), so this writes only where the window's own pixels will lie under it.
    /// * A moving child's old rectangle is not revealed whole: it is still under the child,
    ///   and Windows moves a child by copying its pixels from the old place to the new one, so
    ///   writing over them would copy the window's picture into the child. `Plan::new` leaves
    ///   the part the move uncovers to [`Plan::add_strips`], which writes it and has the host
    ///   move that child with `SWP_NOCOPYBITS` (a native child; an adapter's own move copies
    ///   nothing of a compositor-drawn child).
    /// * Parked to hidden, hidden to parked, and parked to parked show nothing in the client
    ///   area: nothing is revealed.
    pub(super) fn new(
        changes: Vec<(usize, Option<Placement>, Placement)>,
        client: (u32, u32),
    ) -> Plan {
        let mut plan = Plan {
            changes: Vec::new(),
            reveal: Reveal::default(),
        };
        if changes.is_empty() {
            return plan;
        }
        let rect = |b: DeviceBounds| device_rect(b, client);
        for (i, from, to) in changes {
            let old = match from {
                Some(Placement::Shown(b)) => Some(b),
                _ => None,
            };
            let new = match to {
                Placement::Shown(b) => Some(b),
                _ => None,
            };
            if let (Some(b), None) = (old, new)
                && let Some(r) = rect(b)
            {
                plan.reveal.rects.push(r);
                plan.reveal.lifted.push(i);
            }
            if let Some(b) = new.filter(|&b| old != Some(b)) {
                plan.reveal.rects.extend(rect(b));
            }
            plan.changes.push((i, to));
        }
        plan
    }

    /// Adds, for each of `changes` that moves a child from one shown rectangle to another, the
    /// strip of the old rectangle that the move uncovers ([`strip::exposed`]): old without
    /// new, and without the rectangles of `occupied` (every child's shown rectangle now, by
    /// place in registration order; the mover's own is skipped). Children in `skip` get no
    /// strip (the opt-out). Rectangles are device px; `client` cuts them to the window.
    pub(super) fn add_strips(
        &mut self,
        changes: &[(usize, Option<Placement>, Placement)],
        occupied: &[(usize, DeviceBounds)],
        client: (u32, u32),
        skip: &[usize],
    ) {
        for &(i, from, to) in changes {
            let (Some(Placement::Shown(old)), Placement::Shown(new)) = (from, to) else {
                continue;
            };
            if old == new || skip.contains(&i) {
                continue;
            }
            let Some(old) = device_rect(old, client) else {
                continue;
            };
            let others: Vec<_> = occupied
                .iter()
                .filter(|&&(j, _)| j != i)
                .filter_map(|&(_, b)| device_rect(b, client))
                .collect();
            let strips = super::strip::exposed(old, device_rect(new, client), &others);
            self.reveal
                .strips
                .extend(strips.into_iter().map(|r| (i, r)));
        }
    }

    /// The children that change, in order, with where each goes.
    #[cfg(test)]
    pub(super) fn placements_for_test(&self) -> Vec<(usize, Placement)> {
        self.changes.clone()
    }

    /// Whether any placement changes.
    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }
}

/// `b` as device x0, y0, x1, y1 cut to a client area of `client` device px; `None` when nothing
/// of it is inside.
fn device_rect(b: DeviceBounds, client: (u32, u32)) -> Option<(u32, u32, u32, u32)> {
    let clamp = |v: i64, max: u32| v.clamp(0, i64::from(max)) as u32;
    let (x0, y0) = (i64::from(b.x), i64::from(b.y));
    let (x1, y1) = (x0 + i64::from(b.width), y0 + i64::from(b.height));
    let r = (
        clamp(x0, client.0),
        clamp(y0, client.1),
        clamp(x1, client.0),
        clamp(y1, client.1),
    );
    (r.0 < r.2 && r.1 < r.3).then_some(r)
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroIsize;

    use winit::raw_window_handle::{HandleError, HasWindowHandle, Win32WindowHandle, WindowHandle};

    use super::*;

    #[test]
    fn ids_are_not_reused_by_another_host_or_after_one_is_removed() {
        let (mut a, mut b) = (Children::new(false), Children::new(false));
        let ids = [
            a.issue(),
            b.issue(),
            a.issue(),
            Children::new(false).issue(),
        ]
        .map(|id| id.expect("ids are left"));
        for (i, x) in ids.iter().enumerate() {
            for y in &ids[i + 1..] {
                assert_ne!(x, y, "{ids:?}");
            }
        }
    }

    fn at(x: i32, y: i32, width: i32, height: i32) -> DeviceBounds {
        DeviceBounds {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn a_child_leaving_reveals_its_old_rectangle_and_is_lifted_out_of_the_clip() {
        let client = (200, 100);
        for to in [Placement::Hidden, Placement::Parked(at(-40, -30, 40, 30))] {
            let plan = Plan::new(
                vec![(3, Some(Placement::Shown(at(10, 20, 40, 30))), to)],
                client,
            );
            assert_eq!(plan.reveal.rects, [(10, 20, 50, 50)], "{to:?}");
            assert_eq!(plan.reveal.lifted, [3]);
            assert_eq!(plan.changes, [(3, to)]);
        }
    }

    #[test]
    fn a_child_entering_reveals_its_new_rectangle_and_keeps_every_clip() {
        let client = (200, 100);
        for from in [
            None,
            Some(Placement::Hidden),
            Some(Placement::Parked(at(-40, -30, 40, 30))),
        ] {
            let to = Placement::Shown(at(10, 20, 40, 30));
            let plan = Plan::new(vec![(0, from, to)], client);
            assert_eq!(plan.reveal.rects, [(10, 20, 50, 50)], "{from:?}");
            assert!(plan.reveal.lifted.is_empty());
            assert_eq!(plan.changes, [(0, to)]);
        }
    }

    #[test]
    fn a_moving_child_reveals_only_its_new_rectangle_so_its_own_pixels_can_be_copied() {
        let plan = Plan::new(
            vec![(
                1,
                Some(Placement::Shown(at(0, 0, 40, 30))),
                Placement::Shown(at(20, 10, 50, 30)),
            )],
            (200, 100),
        );
        assert_eq!(plan.reveal.rects, [(20, 10, 70, 40)]);
        assert!(plan.reveal.lifted.is_empty(), "the child keeps its pixels");
    }

    #[test]
    fn changes_that_show_nothing_in_the_client_area_reveal_nothing() {
        let parked = Placement::Parked(at(-40, -30, 40, 30));
        for (from, to) in [
            (Some(parked), Placement::Hidden),
            (Some(Placement::Hidden), parked),
            (None, parked),
            (None, Placement::Hidden),
            (Some(parked), Placement::Parked(at(-60, -30, 60, 30))),
        ] {
            let plan = Plan::new(vec![(0, from, to)], (200, 100));
            assert_eq!(plan.reveal, Reveal::default(), "{from:?} -> {to:?}");
            assert!(!plan.is_empty());
        }
        let none = Plan::new(Vec::new(), (200, 100));
        assert!(none.is_empty());
        assert_eq!(none, Plan::default());
    }

    #[test]
    fn revealed_rectangles_are_cut_to_the_client_area_and_left_out_when_wholly_outside() {
        let client = (100, 50);
        let shown = |b| Placement::Shown(b);
        let plan = Plan::new(
            vec![
                (0, None, shown(at(-10, 40, 30, 30))),
                (1, Some(shown(at(90, -5, 40, 20))), Placement::Hidden),
                (2, None, shown(at(100, 0, 10, 10))),
                (
                    3,
                    None,
                    shown(at(i32::MAX - 1, i32::MAX - 1, i32::MAX, i32::MAX)),
                ),
                (
                    4,
                    Some(shown(at(i32::MIN, i32::MIN, 1, 1))),
                    Placement::Hidden,
                ),
            ],
            client,
        );
        assert_eq!(plan.reveal.rects, [(0, 40, 20, 50), (90, 0, 100, 15)]);
        assert_eq!(plan.reveal.lifted, [1]);
        assert_eq!(plan.changes.len(), 5);
        assert!(
            Plan::new(vec![(0, None, shown(at(0, 0, 9, 9)))], (0, 0))
                .reveal
                .rects
                .is_empty()
        );
    }

    /// Several children at once against a plain second computation: each leaving child's old
    /// rectangle and each arriving or moving child's new one, in the order of the changes.
    #[test]
    fn many_changes_reveal_what_a_plain_rule_says_in_order() {
        let mut seed = 0x2545_f491_u32;
        let mut next = |n: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) % n
        };
        let client = (120, 80);
        for _ in 0..200 {
            let mut pick = || match next(3) {
                0 => Placement::Hidden,
                1 => Placement::Parked(at(-20, -20, 20, 20)),
                _ => Placement::Shown(at(
                    next(160) as i32 - 20,
                    next(120) as i32 - 20,
                    1 + next(60) as i32,
                    1 + next(60) as i32,
                )),
            };
            let changes: Vec<_> = (0..4)
                .map(|i| (i, Some(pick()), pick()))
                .filter(|(_, from, to)| *from != Some(*to))
                .collect();
            let plan = Plan::new(changes.clone(), client);
            let (mut rects, mut lifted) = (Vec::new(), Vec::new());
            for &(i, from, to) in &changes {
                let cut = |b: DeviceBounds| {
                    let x0 = b.x.clamp(0, 120) as u32;
                    let y0 = b.y.clamp(0, 80) as u32;
                    let x1 = (b.x + b.width).clamp(0, 120) as u32;
                    let y1 = (b.y + b.height).clamp(0, 80) as u32;
                    (x0 < x1 && y0 < y1).then_some((x0, y0, x1, y1))
                };
                match (from, to) {
                    (Some(Placement::Shown(a)), Placement::Shown(b)) => {
                        rects.extend(cut(b).filter(|_| a != b))
                    }
                    (Some(Placement::Shown(a)), _) => {
                        if let Some(r) = cut(a) {
                            rects.push(r);
                            lifted.push(i);
                        }
                    }
                    (_, Placement::Shown(b)) => rects.extend(cut(b)),
                    _ => {}
                }
            }
            assert_eq!(plan.reveal.rects, rects, "{changes:?}");
            assert_eq!(plan.reveal.lifted, lifted, "{changes:?}");
            assert_eq!(plan.changes.len(), changes.len());
        }
    }

    fn shown(x: i32, y: i32, w: i32, h: i32) -> Placement {
        Placement::Shown(at(x, y, w, h))
    }

    #[test]
    fn a_move_or_shrink_between_shown_rectangles_adds_the_strip_it_uncovers() {
        let client = (200, 100);
        let mut plan = Plan::new(
            vec![(1, Some(shown(10, 10, 40, 30)), shown(30, 10, 40, 30))],
            client,
        );
        plan.add_strips(
            &[(1, Some(shown(10, 10, 40, 30)), shown(30, 10, 40, 30))],
            &[(1, at(10, 10, 40, 30))],
            client,
            &[],
        );
        assert_eq!(
            plan.reveal.rects,
            [(30, 10, 70, 40)],
            "the new rectangle, as before"
        );
        assert_eq!(plan.reveal.strips, [(1, (10, 10, 30, 40))]);
        assert!(plan.reveal.lifted.is_empty());
        assert!(!plan.reveal.is_empty());
    }

    #[test]
    fn only_a_move_between_two_shown_rectangles_has_a_strip() {
        let client = (200, 100);
        let parked = Placement::Parked(at(-40, -30, 40, 30));
        let old = shown(10, 10, 40, 30);
        for (from, to) in [
            (None, old),
            (Some(Placement::Hidden), old),
            (Some(parked), old),
            (Some(old), Placement::Hidden),
            (Some(old), parked),
            (Some(old), old),
            (Some(old), shown(0, 0, 100, 100)),
        ] {
            let changes = vec![(0, from, to)];
            let mut plan = Plan::new(changes.clone(), client);
            let before = plan.reveal.rects.clone();
            plan.add_strips(&changes, &[(0, at(10, 10, 40, 30))], client, &[]);
            assert!(plan.reveal.strips.is_empty(), "{from:?} -> {to:?}");
            assert_eq!(plan.reveal.rects, before);
        }
    }

    #[test]
    fn a_child_in_the_skip_list_gets_no_strip_and_the_others_do() {
        let client = (200, 100);
        let changes = vec![
            (0, Some(shown(0, 0, 40, 30)), shown(0, 0, 20, 30)),
            (1, Some(shown(100, 0, 40, 30)), shown(100, 0, 20, 30)),
        ];
        let occupied = [(0, at(0, 0, 40, 30)), (1, at(100, 0, 40, 30))];
        let mut plan = Plan::new(changes.clone(), client);
        plan.add_strips(&changes, &occupied, client, &[0]);
        assert_eq!(plan.reveal.strips, [(1, (120, 0, 140, 30))]);
        let mut plan = Plan::new(changes.clone(), client);
        plan.add_strips(&changes, &occupied, client, &[0, 1]);
        assert!(plan.reveal.strips.is_empty());
        assert_eq!(
            plan.reveal.rects,
            [(0, 0, 20, 30), (100, 0, 120, 30)],
            "the new rectangles, as before"
        );
    }

    #[test]
    fn no_live_window_is_needed_to_check_the_opt_in_or_unsupported_backend() {
        struct NoWindow;
        impl HasWindowHandle for NoWindow {
            fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
                Err(HandleError::Unavailable)
            }
        }

        let raw = Win32WindowHandle::new(NonZeroIsize::MIN).into();
        if cfg!(windows) {
            assert_eq!(
                NativeChild::new(&NoWindow, raw, false),
                Err(Error::Disabled)
            );
            assert_eq!(
                NativeChild::new(&NoWindow, raw, true),
                Err(Error::InvalidWindow)
            );
        } else {
            for enabled in [false, true] {
                assert_eq!(
                    NativeChild::new(&NoWindow, raw, enabled),
                    Err(Error::Unsupported)
                );
            }
        }
        let mut children = Children::new(false);
        assert!(!children.remove(Id(1)));
        assert_eq!(
            children.place(Id(1), Rect::default(), Visibility::Hidden),
            Err(Error::UnknownChild)
        );
        assert_eq!(
            children.capture(Id(1), CaptureSource::Child),
            Err(Error::UnknownChild)
        );
        children.rescale();
        let plan = children.plan(1.0, (100, 100));
        assert!(plan.is_empty());
        children.reveal(&plan, &Bitmap::new(1, 1), None);
        children.apply_plan(plan);
        assert!(!children.any());
        assert!(children.focused().is_none());
        children.focus_parent();
    }
}
