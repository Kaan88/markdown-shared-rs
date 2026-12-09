//! Native child windows in a [`host`](crate::host) layout. The application creates and owns
//! each child, lays out its slot in logical pixels and decides when it is covered. The host
//! places the child before presenting the frame and returns focus on a press in the main window.
//! Before a child leaves its rectangle or comes into one, the host puts the frame's own pixels
//! for that rectangle on screen (Windows), so what shows there as it moves is this frame's
//! picture: what the application drew under the slot, not older pixels. A child the application
//! primes itself can opt out of that, for good or for one frame ([`PresentOrder`]).
//! On Windows it can also take a still picture for the application's scrim or transition.
//! An opted-in child can keep its old picture over a move until it draws at the new size
//! ([`CoverUntilReady`]).
//! Deliberately not here: creating the application's children, browser policy, forwarding keys, drawing the
//! overlay, or choosing the order of overlapping native children. On macOS and X11, hide or park
//! any child that intersects a painted overlay and paint a placeholder in its slot. Lay out
//! field edit menus and popups before testing their final bounds against the child slots.
//! A [native context menu](crate::host::Cx::show_native_context_menu) goes above shown children.

use std::time::Duration;

use crate::gfx::Rect;

#[cfg(all(target_os = "linux", feature = "host-gtk"))]
pub use crate::platform::child_window::X11ChildContainer;

/// Native child operations the host's window backend supports. Query the window with
/// [`Cx::child_window_capabilities`](crate::host::Cx::child_window_capabilities).
/// The default has no supported operations.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    /// The host can register and place a native child in a layout slot.
    pub embedding: bool,
    /// A child can stay visible to its engine while placed outside the parent's client area.
    pub parking: bool,
    /// The host can synchronously capture a shown child for an overlay or transition.
    pub synchronous_capture: bool,
    /// The host can write the frame's pixels directly to the window before moving a child.
    pub reveal: bool,
    /// The host can keep a still picture over a child while it draws at its new size.
    pub move_cover: bool,
}

/// A child registered with a host. The value is not a native handle and is not reused in the
/// process: not by another host, nor by a later run of the host, so an id that outlived its
/// host names nothing anywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Id(pub(crate) u64);

/// What the host does around a child's move in a frame where the child leaves or enters a
/// rectangle: the child's setting, kept with [`Cx::set_child_present_order`](crate::host::Cx::set_child_present_order),
/// or for one frame with [`Cx::keep_child_order_this_frame`](crate::host::Cx::keep_child_order_this_frame).
///
/// The default, [`Reveal`](Self::Reveal), is the order of 2026-12-03 ("a child leaving or entering
/// its slot no longer shows the window's old pixels"): draw, plan, reveal, move, present. An
/// application that paints the child itself before it shows or moves it can choose
/// [`MoveThenPresent`](Self::MoveThenPresent), the order before that: draw, move, present, with
/// no reveal for this child. It is per child: the other children of the frame keep theirs, and
/// a reveal written for one of them still leaves this child's own pixels alone.
///
/// [`RevealWithStrips`](Self::RevealWithStrips) also refreshes the strips the child exposes
/// when moving or shrinking. It is the only order that sets `SWP_NOCOPYBITS`, and it does
/// so when the plan includes a strip for the child.
/// A window without the reveal capability uses [`MoveThenPresent`](Self::MoveThenPresent)
/// for every child.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PresentOrder {
    /// Write the frame's pixels for the rectangle the child leaves or enters straight into the
    /// window before the child moves, then move it, then present. The regular present
    /// refreshes the exposed strip after a move or shrink.
    #[default]
    Reveal,
    /// Move the child, then present: nothing is written for this child before it moves.
    MoveThenPresent,
    /// Use the usual reveal and also refresh the strips exposed by a move or shrink. This
    /// works with or without a bounds adapter. When the move exposes a strip, the host
    /// suppresses Windows' normal bit copy so a plain native child repaints its client area.
    RevealWithStrips,
}

/// Keep a still picture over a visible child while it moves or resizes. Configure this per
/// child with [`Cx::set_child_cover`](crate::host::Cx::set_child_cover). The default timeout is
/// 50 ms. The application can release the cover sooner once the child has drawn at its new size.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CoverUntilReady {
    pub(crate) timeout: Duration,
}

impl CoverUntilReady {
    /// Sets the time allowed for the child to draw before the host releases the cover.
    /// Zero disables the cover. Durations above one second are clamped to one second.
    /// The duration applies to subsequent moves.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout.min(Duration::from_secs(1));
        self
    }
}

impl Default for CoverUntilReady {
    fn default() -> Self {
        Self {
            timeout: Duration::from_millis(50),
        }
    }
}

/// The readiness ticket for one covered placement. Keep it with the child's request to draw at
/// the target size and give it back with that child's id. A later covered move has a new ticket.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CoverTicket(pub(crate) Id, pub(crate) u64);

/// How to show the child in a frame.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Visibility {
    /// Show the child in its slot, unless the slot is empty or outside the client area.
    Shown,
    /// Hide the native window without changing its bounds.
    #[default]
    Hidden,
    /// Keep the child shown at the size of the slot, but move it just outside the client area.
    /// This lets an engine such as WebView2 keep working under an overlay or when its
    /// slot scrolls wholly out of view. In the latter case submit `Parked`, not `Shown`.
    /// An empty slot hides it instead.
    Parked,
}

/// The rectangle a native child receives, in **device pixels** relative to its parent's client
/// area. Both edges were rounded separately; the size is always positive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceBounds {
    /// Left edge, in device pixels.
    pub x: i32,
    /// Top edge, in device pixels.
    pub y: i32,
    /// Width, in device pixels.
    pub width: i32,
    /// Height, in device pixels.
    pub height: i32,
}

/// Optional OS adapter for a native child with its own size API. A plain HWND needs no adapter.
/// For example, wry's `set_bounds` must size both the container HWND and the WebView2 controller
/// inside it. The application keeps owning the child and gives the host a shared adapter.
/// Prefer a [`Weak`](std::rc::Weak) reference to the engine in the adapter, so registration
/// cannot keep the engine alive after its parent window closes.
pub trait SetBounds {
    /// Move and size the native child and its contents synchronously, using **physical**
    /// positions and sizes. Do not change focus, visibility or z-order. Return false on failure;
    /// the host then attempts to hide the child rather than leave it at the wrong place.
    fn set_device_bounds(&self, bounds: DeviceBounds) -> bool;

    /// Tell an engine with its own visibility state when it is shown or hidden. Parking counts
    /// as shown; a failed move counts as hidden. Do not change focus or z-order. The default
    /// does nothing; the host still manages the native window's visibility.
    fn set_visible(&self, _shown: bool) {}
}

/// What Windows should print to make a picture of a shown child.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaptureSource {
    /// Print the child's own client area. The host prints with full content
    /// (`PW_RENDERFULLCONTENT`), so a WebView2 container gave its real page in the
    /// `webview_child` example on Windows 11; without that flag it prints black. A child that
    /// paints neither way gives an empty picture: prefer [`Parent`](Self::Parent) when unsure.
    Child,
    /// Print the composed parent's client area and keep only the child's slot. Use this for
    /// compositor-drawn children such as WebView2, before the scrim is presented. The slot
    /// must lie wholly in the parent.
    #[default]
    Parent,
}

/// Why the host could not register, place or capture a child.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// This backend or registration method does not support the requested operation.
    Unsupported,
    /// The host was not configured to manage native children.
    Disabled,
    /// The handle is not a live, direct child on the host window's thread.
    InvalidWindow,
    /// This native window is already registered.
    AlreadyRegistered,
    /// The process has exhausted the supply of child ids.
    TooManyChildren,
    /// The child is no longer registered, its native view detached, or the id is foreign.
    UnknownChild,
    /// A placement may only be submitted during the host's draw.
    NotDrawing,
    /// The child does not have a visible, applied placement to capture.
    NotShown,
    /// The capture could not be made, or it would exceed the capture size limit.
    CaptureFailed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Placement {
    Hidden,
    Parked(DeviceBounds),
    Shown(DeviceBounds),
}

impl Placement {
    pub(crate) fn resolve(
        slot: Rect,
        visibility: Visibility,
        scale: f32,
        client: (u32, u32),
    ) -> Self {
        if visibility == Visibility::Hidden
            || !scale.is_finite()
            || scale <= 0.0
            || slot.w <= 0.0
            || slot.h <= 0.0
            || client.0 == 0
            || client.1 == 0
        {
            return Self::Hidden;
        }
        let edge = |v: f32| {
            let n = f64::from((v * scale).round());
            (f64::from(i32::MIN)..=f64::from(i32::MAX))
                .contains(&n)
                .then_some(n as i32)
        };
        let (Some(x), Some(y), Some(right), Some(bottom)) = (
            edge(slot.x),
            edge(slot.y),
            edge(slot.right()),
            edge(slot.bottom()),
        ) else {
            return Self::Hidden;
        };
        let (Some(width), Some(height)) = (right.checked_sub(x), bottom.checked_sub(y)) else {
            return Self::Hidden;
        };
        if width <= 0 || height <= 0 {
            return Self::Hidden;
        }
        let bounds = DeviceBounds {
            x,
            y,
            width,
            height,
        };
        if visibility == Visibility::Parked {
            // Put the far edges at the client origin so the child stays parked even while the
            // OS resizes the parent, before the next toolkit frame.
            return Self::Parked(DeviceBounds {
                x: -width,
                y: -height,
                ..bounds
            });
        }
        if right <= 0
            || bottom <= 0
            || i64::from(x) >= i64::from(client.0)
            || i64::from(y) >= i64::from(client.1)
        {
            Self::Hidden
        } else {
            // Do not resize a partly clipped child; the parent clips it without reflowing it.
            Self::Shown(bounds)
        }
    }
}

/// The application's last slot, not a layout: a scale change gives it new physical bounds even
/// when the application doesn't submit it again. The last applied bounds avoid idle moves.
#[derive(Default)]
pub(crate) struct Frame {
    pending: Option<(Rect, Visibility, bool)>,
    last: Option<(Rect, Visibility)>,
    pub(crate) applied: Option<Placement>,
    /// Shown when its placement was forgotten by [`Self::surface_moved`]: still mapped, so
    /// placing it again must not map it or tell its adapter it was shown.
    pub(crate) kept_visible: bool,
}

impl Frame {
    pub(crate) fn queue(&mut self, slot: Rect, visibility: Visibility, final_placement: bool) {
        self.pending = Some((slot, visibility, final_placement));
    }

    pub(crate) fn rescale(&mut self) {
        self.pending = self.pending.or(self
            .last
            .map(|(slot, visibility)| (slot, visibility, false)));
    }

    /// The parent moved under the child: forget the applied placement (a hidden child stays
    /// hidden) and queue the last slot again, so the next plan applies it anew.
    #[cfg(any(target_os = "macos", all(target_os = "linux", feature = "host-gtk")))]
    pub(crate) fn parent_changed(&mut self) {
        // macOS: the same backing-pixel rectangle can move in points when the backing scale or
        // an unflipped parent's height changes. X11: the shadow's margin, the content's size
        // or its corners changed, which move or cut the child inside the surface.
        if self.applied != Some(Placement::Hidden) {
            self.applied = None;
        }
        self.rescale();
    }

    /// X11: the surface moved under the child (the shadow's margin, the content's size or its
    /// corners changed). As [`Self::parent_changed`], but a child that was shown is remembered
    /// as shown ([`Self::kept_visible`]), so the next placement only moves and cuts it.
    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    pub(crate) fn surface_moved(&mut self) {
        self.kept_visible |= self.applied.is_some_and(|p| p != Placement::Hidden);
        self.parent_changed();
    }

    pub(crate) fn take_submission(
        &mut self,
        scale: f32,
        client: (u32, u32),
    ) -> Option<(Placement, bool)> {
        let (slot, visibility, final_placement) = self.pending.take()?;
        self.last = Some((slot, visibility));
        let next = Placement::resolve(slot, visibility, scale, client);
        (final_placement || Some(next) != self.applied).then_some((next, final_placement))
    }
}

#[cfg(any(windows, test))]
const MAX_CAPTURE_BYTES: usize = 64 * 1024 * 1024;

/// Bounds the full native bitmap: PrintWindow receives a whole-client destination.
#[cfg(any(windows, test))]
pub(crate) fn capture_len(w: i32, h: i32) -> Option<usize> {
    if w <= 0 || h <= 0 {
        return None;
    }
    let n = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    (n <= MAX_CAPTURE_BYTES).then_some(n)
}

/// Copies a checked crop of a top-down native bitmap as opaque RGBA.
#[cfg(any(windows, test))]
pub(crate) fn crop_rgba(bgra: &[u8], width: i32, crop: DeviceBounds, rgba: &mut Vec<u8>) {
    for y in crop.y..crop.y + crop.height {
        let start = (y as usize * width as usize + crop.x as usize) * 4;
        let row = &bgra[start..start + crop.width as usize * 4];
        for &[b, g, r, _] in row.as_chunks::<4>().0 {
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placement(frame: &mut Frame, scale: f32, client: (u32, u32)) -> Option<Placement> {
        frame
            .take_submission(scale, client)
            .map(|(placement, _)| placement)
    }
    use crate::gfx::{Gfx, Painter};
    use crate::layout::{Flex, Item};
    use mdshared_text::Bitmap;

    #[test]
    fn adjacent_slots_match_the_painter_at_each_scale_and_can_swap() {
        let slots = Flex::row().layout(
            Rect::new(0.3, 1.2, 134.9, 53.7),
            &[Item::flex(1.0), Item::flex(1.0)],
        );
        let mut bmp = Bitmap::new(512, 512);
        let mut gfx = Gfx::new();
        let mut first = Frame::default();
        let mut second = Frame::default();
        for (i, scale) in [1.0, 1.25, 1.5, 2.0].into_iter().enumerate() {
            let p = Painter::new(&mut bmp, &mut gfx, scale);
            let at = |slot| {
                let Placement::Shown(b) =
                    Placement::resolve(slot, Visibility::Shown, scale, (512, 512))
                else {
                    panic!("slot should be shown");
                };
                assert_eq!((b.x, b.y, b.x + b.width, b.y + b.height), p.dev_rect(slot));
                b
            };
            let (left, right) = (at(slots[0]), at(slots[1]));
            assert_eq!(left.x + left.width, right.x);
            let (a, b) = if i % 2 == 0 {
                (left, right)
            } else {
                (right, left)
            };
            first.queue(slots[i % 2], Visibility::Shown, false);
            second.queue(slots[1 - i % 2], Visibility::Shown, false);
            first.applied = placement(&mut first, scale, (512, 512));
            second.applied = placement(&mut second, scale, (512, 512));
            assert_eq!(first.applied, Some(Placement::Shown(a)));
            assert_eq!(second.applied, Some(Placement::Shown(b)));
        }
    }

    #[test]
    fn visibility_does_not_clip_a_partially_visible_child_or_reflow_a_parked_one() {
        let r = Rect::new(-5.0, 10.0, 30.0, 12.0);
        let b = DeviceBounds {
            x: -10,
            y: 20,
            width: 60,
            height: 24,
        };
        let at = |visibility| Placement::resolve(r, visibility, 2.0, (100, 50));
        assert_eq!(at(Visibility::Shown), Placement::Shown(b));
        assert_eq!(at(Visibility::Hidden), Placement::Hidden);
        assert_eq!(
            at(Visibility::Parked),
            Placement::Parked(DeviceBounds {
                x: -60,
                y: -24,
                ..b
            })
        );
        for r in [
            Rect::new(50.0, 0.0, 10.0, 10.0),
            Rect::new(-5.0, 0.0, 5.0, 5.0),
        ] {
            assert_eq!(
                Placement::resolve(r, Visibility::Shown, 2.0, (100, 50)),
                Placement::Hidden
            );
        }
    }

    #[test]
    fn nonsense_and_empty_or_subpixel_slots_hide_instead_of_leaving_old_bounds_on_screen() {
        for (r, s, client) in [
            (Rect::new(f32::NAN, 0.0, 2.0, 2.0), 1.0, (10, 10)),
            (Rect::new(0.0, 0.0, f32::INFINITY, 2.0), 1.0, (10, 10)),
            (Rect::new(0.0, 0.0, 0.0, 2.0), 1.0, (10, 10)),
            (Rect::new(0.0, 0.0, -1.0, 2.0), 1.0, (10, 10)),
            (Rect::new(0.0, 0.0, 0.1, 2.0), 1.0, (10, 10)),
            (Rect::new(-2e9, 0.0, 3e9, 2.0), 1.0, (10, 10)),
            (Rect::new(0.0, 0.0, 2.0, 2.0), f32::NAN, (10, 10)),
            (Rect::new(0.0, 0.0, 2.0, 2.0), 0.0, (10, 10)),
            (Rect::new(0.0, 0.0, 2.0, 2.0), 1.0, (0, 10)),
        ] {
            for vis in [Visibility::Shown, Visibility::Parked] {
                assert_eq!(Placement::resolve(r, vis, s, client), Placement::Hidden);
            }
        }
    }

    #[test]
    fn the_last_piece_wins_and_an_unmentioned_or_unchanged_child_is_left_alone() {
        let slot = Rect::new(2.0, 4.0, 17.0, 15.0);
        let shown = Placement::Shown(DeviceBounds {
            x: 2,
            y: 4,
            width: 17,
            height: 15,
        });
        let mut frame = Frame::default();
        let change = |frame: &mut Frame| placement(frame, 1.0, (100, 100));
        assert!(change(&mut frame).is_none());
        frame.queue(slot, Visibility::Hidden, false);
        frame.queue(slot, Visibility::Shown, false);
        assert!(
            frame.applied.is_none(),
            "the old placement is still in force while drawing"
        );
        assert_eq!(change(&mut frame), Some(shown));
        frame.applied = Some(shown);
        assert!(change(&mut frame).is_none());
        frame.queue(slot, Visibility::Shown, false);
        assert!(change(&mut frame).is_none());
        frame.queue(slot, Visibility::Hidden, false);
        assert_eq!(change(&mut frame), Some(Placement::Hidden));
        assert_eq!(
            frame.applied,
            Some(shown),
            "failure does not claim a change was applied"
        );
        frame.queue(slot, Visibility::Hidden, false);
        assert_eq!(
            change(&mut frame),
            Some(Placement::Hidden),
            "a later frame can retry"
        );
    }

    #[test]
    fn a_scale_change_reapplies_the_last_slot_without_another_submission() {
        let mut frame = Frame::default();
        frame.queue(Rect::new(10.0, 20.0, 20.0, 30.0), Visibility::Shown, false);
        frame.applied = placement(&mut frame, 1.0, (100, 100));
        assert_eq!(
            frame.applied,
            Some(Placement::Shown(DeviceBounds {
                x: 10,
                y: 20,
                width: 20,
                height: 30
            }))
        );
        frame.rescale();
        assert_eq!(
            placement(&mut frame, 1.5, (150, 150)),
            Some(Placement::Shown(DeviceBounds {
                x: 15,
                y: 30,
                width: 30,
                height: 45
            }))
        );
        frame.rescale();
        frame.queue(Rect::default(), Visibility::Hidden, false);
        assert_eq!(
            placement(&mut frame, 1.5, (150, 150)),
            Some(Placement::Hidden)
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_parent_change_reapplies_a_slot_even_if_its_backing_pixels_are_unchanged() {
        let mut frame = Frame::default();
        frame.queue(Rect::new(10.0, 20.0, 20.0, 30.0), Visibility::Shown, false);
        let applied = placement(&mut frame, 2.0, (200, 200));
        assert!(matches!(applied, Some(Placement::Shown(_))));
        frame.applied = applied;
        frame.parent_changed();
        assert_eq!(placement(&mut frame, 2.0, (200, 220)), applied);
    }

    #[test]
    fn a_capture_is_bounded_and_a_crop_keeps_top_down_opaque_rgba_pixels() {
        assert_eq!(CaptureSource::default(), CaptureSource::Parent);
        assert_eq!(capture_len(0, 2), None);
        assert_eq!(capture_len(i32::MAX, i32::MAX), None);
        assert_eq!(capture_len(4096, 4096), Some(MAX_CAPTURE_BYTES));
        assert_eq!(capture_len(4096, 4097), None);
        let bgra = [1, 2, 3, 0, 4, 5, 6, 99, 7, 8, 9, 0, 10, 11, 12, 0];
        let mut rgba = Vec::new();
        crop_rgba(
            &bgra,
            2,
            DeviceBounds {
                x: 1,
                y: 0,
                width: 1,
                height: 2,
            },
            &mut rgba,
        );
        assert_eq!(rgba, [6, 5, 4, 255, 12, 11, 10, 255]);
    }
}
