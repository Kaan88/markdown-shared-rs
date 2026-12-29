//! What an application says about several windows: the key that names one ([`WindowKey`]), where
//! a window opens ([`OpenAt`]) and why one did not open ([`OpenError`]). The calls that use them
//! are on [`Cx`](super::Cx) (`cx_windows.rs`), the options on [`Config`](super::Config).
//!
//! Deliberately not here: which windows are open and who owns whom (`desk.rs`), and anything
//! that touches the system but [`OpenError`]'s text.

use mdshared_app::sister::Rect as ScreenRect;

/// Names one window of the host for as long as the loop runs. The window [`run`](super::run)
/// opened is [`WindowKey::FIRST`]; [`Cx::open_window`](super::Cx::open_window) gives every later
/// one a key of its own. A key is never given twice, so one kept after its window closed names
/// nothing, and every call with it does nothing.
///
/// Keys are ordered by when their windows were opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowKey(pub(super) u64);

impl WindowKey {
    /// The window [`run`](super::run) opened.
    pub const FIRST: WindowKey = WindowKey(1);
    /// No window: what [`Cx::window_key`](super::Cx::window_key) answers in a call that comes to
    /// the application while none of its windows is open.
    pub const NONE: WindowKey = WindowKey(0);
}

/// Where a window opens ([`Config::open_at`](super::Config::open_at)). A window that would lie
/// partly outside the work area of its monitor is moved inside, and made smaller when it is
/// larger. Wayland lets no window choose its place: there every one opens where the compositor
/// puts it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum OpenAt {
    /// Where the system puts it: the default of a window without an owner.
    System,
    /// Centred over its owner, on the owner's monitor and at its scale: the default of a window
    /// with an owner. Without one, as [`System`](OpenAt::System).
    Owner,
    /// In the middle of the work area of the monitor it would open on, or of its owner's.
    Centre,
    /// Its top-left corner at `(x, y)` on the desktop, in physical screen px. On no monitor at
    /// all: where the system puts it.
    At { x: i32, y: i32 },
    /// Where a settings value of [`window_state`](crate::window_state) says it was
    /// ([`Cx::restore_place`](super::Cx::restore_place)). One that does not read counts as not
    /// given: over the owner, or where the system puts it.
    Saved(String),
}

/// Why [`Cx::open_window`](super::Cx::open_window) opened no window. Nothing is left of the
/// attempt: the windows that are open go on, and the next call may succeed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum OpenError {
    /// The system made no window; its message.
    Window(String),
    /// The window could not be kept in the background
    /// ([`Config::background`](super::Config::background)).
    Background,
    /// The window's accessibility adapter could not be made.
    Access,
    /// The window's drawing surface could not be made; softbuffer's message.
    Surface(String),
    /// The owner named by [`Config::owned_by`](super::Config::owned_by) or
    /// [`Config::modal_to`](super::Config::modal_to) is not open.
    NoOwner,
    /// Asked at a moment when no window can be made: during `draw` or `accessibility`, or after
    /// [`Cx::exit`](super::Cx::exit). Ask from an event, a message or a timer.
    NotNow,
    /// The host runs GTK beside it (`run_gtk`, `run_gtk_native`) and keeps to one window.
    OneWindow,
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::Window(e) => write!(f, "no window: {e}"),
            OpenError::Background => f.write_str("the window could not be kept in the background"),
            OpenError::Access => f.write_str("no accessibility adapter"),
            OpenError::Surface(e) => write!(f, "no surface: {e}"),
            OpenError::NoOwner => f.write_str("the owner window is not open"),
            OpenError::NotNow => f.write_str("a window cannot be opened during this call"),
            OpenError::OneWindow => f.write_str("the GTK host has one window"),
        }
    }
}

impl std::error::Error for OpenError {}

/// The rectangle of a window of `size` device px centred over `over` (its owner, or the work
/// area itself), made no larger than `work` and moved to lie inside it.
pub(super) fn centred(over: ScreenRect, size: (u32, u32), work: ScreenRect) -> ScreenRect {
    let mid = |at: i32, len: u32| i64::from(at) + i64::from(len) / 2;
    let (w, h) = (size.0.max(1), size.1.max(1));
    let x = mid(over.x, over.w) - i64::from(w) / 2;
    let y = mid(over.y, over.h) - i64::from(h) / 2;
    inside((x, y), (w, h), work)
}

/// The rectangle of `size` at `at`, made no larger than `work` and moved to lie inside it. A
/// work area with no size changes nothing.
pub(super) fn inside(at: (i64, i64), size: (u32, u32), work: ScreenRect) -> ScreenRect {
    let to_i32 = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    if work.w == 0 || work.h == 0 {
        return ScreenRect {
            x: to_i32(at.0),
            y: to_i32(at.1),
            w: size.0.max(1),
            h: size.1.max(1),
        };
    }
    let (w, h) = (size.0.clamp(1, work.w), size.1.clamp(1, work.h));
    let fit = |v: i64, from: i32, room: u32, len: u32| {
        let from = i64::from(from);
        to_i32(v.clamp(from, from + i64::from(room - len)))
    };
    ScreenRect {
        x: fit(at.0, work.x, work.w, w),
        y: fit(at.1, work.y, work.h, h),
        w,
        h,
    }
}

/// A logical size in device px at `scale`, at least one pixel a side.
pub(super) fn device_size(size: (f32, f32), scale: f64) -> (u32, u32) {
    let scale = f64::from(super::input::clean_scale(scale));
    let side = |v: f32| (f64::from(v) * scale).round().max(1.0) as u32;
    (side(size.0), side(size.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: ScreenRect = ScreenRect {
        x: 0,
        y: 0,
        w: 1920,
        h: 1040,
    };

    fn rect(x: i32, y: i32, w: u32, h: u32) -> ScreenRect {
        ScreenRect { x, y, w, h }
    }

    #[test]
    fn a_window_opens_with_its_middle_on_the_middle_of_its_owner() {
        let owner = rect(400, 200, 1000, 600);
        assert_eq!(centred(owner, (400, 200), WORK), rect(700, 400, 400, 200));
        // Odd differences: within a pixel of the middle.
        let odd = centred(owner, (401, 201), WORK);
        assert!((odd.x - 700).abs() <= 1 && (odd.y - 400).abs() <= 1);
        // Larger than its owner: it stands out evenly on both sides.
        assert_eq!(centred(owner, (1200, 800), WORK), rect(300, 100, 1200, 800));
    }

    #[test]
    fn a_window_over_an_owner_at_the_edge_is_moved_onto_the_work_area() {
        let corner = rect(-300, 900, 400, 300);
        assert_eq!(centred(corner, (600, 400), WORK), rect(0, 640, 600, 400));
        // On a monitor to the left of the primary one the coordinates are negative.
        let left = rect(-1920, 0, 1920, 1040);
        assert_eq!(
            centred(rect(-1900, 10, 300, 200), (500, 400), left),
            rect(-1920, 0, 500, 400)
        );
    }

    #[test]
    fn a_window_larger_than_the_work_area_is_made_to_fit_it() {
        assert_eq!(inside((50, 50), (4000, 3000), WORK), WORK);
        // No work area is known: the place asked for, and never a side of zero.
        let none = rect(0, 0, 0, 0);
        assert_eq!(inside((-70, 12), (0, 30), none), rect(-70, 12, 1, 30));
        assert_eq!(
            inside((i64::MAX, i64::MIN), (10, 10), none),
            rect(i32::MAX, i32::MIN, 10, 10)
        );
    }

    #[test]
    fn a_logical_size_becomes_device_pixels_and_nonsense_scales_count_as_one() {
        assert_eq!(device_size((400.0, 200.0), 1.5), (600, 300));
        assert_eq!(device_size((400.0, 200.0), f64::NAN), (400, 200));
        assert_eq!(device_size((0.0, -4.0), 1.0), (1, 1));
        assert_eq!(device_size((f32::NAN, 3.0), 1.0), (1, 3));
    }

    #[test]
    fn every_reason_reads_as_a_sentence_of_its_own() {
        let all = [
            OpenError::Window("a".into()),
            OpenError::Background,
            OpenError::Access,
            OpenError::Surface("b".into()),
            OpenError::NoOwner,
            OpenError::NotNow,
            OpenError::OneWindow,
        ];
        let mut texts: Vec<String> = all.iter().map(ToString::to_string).collect();
        assert_eq!(texts[0], "no window: a");
        assert_eq!(texts[3], "no surface: b");
        texts.sort();
        texts.dedup();
        assert_eq!(texts.len(), all.len());
    }

    #[test]
    fn keys_are_ordered_by_opening_and_none_is_before_the_first() {
        assert!(WindowKey::NONE < WindowKey::FIRST);
        assert!(WindowKey::FIRST < WindowKey(2));
    }
}
