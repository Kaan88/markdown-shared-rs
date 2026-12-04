//! Files dropped on the window, gathered into one drop (see
//! [`Config::file_drop_points`](super::Config::file_drop_points)).
//!
//! winit sends one event for each file of a drop and nothing marks the last. When the option is
//! on, the host puts each file here as it arrives and the loop takes the whole batch in
//! `about_to_wait`, which comes after every event of the turn. The point is read once, when the
//! first file arrives, because that is nearest to the moment of the drop.
//!
//! Deliberately not here: hover points (winit sends none while the system runs its drag loop),
//! and any clock; the batch is flushed by the loop turn, not by time.

use std::path::PathBuf;

/// One drop from the system: every file of it, together, and where it landed.
///
/// The struct is `non_exhaustive`: a field added later breaks no application.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct FileDrop {
    /// The files, in the order the system gave them. Never empty.
    pub paths: Vec<PathBuf>,
    /// Where the drop landed, logical px from the top-left of the window's client area, when
    /// the host could read it: on Windows when the cursor was inside the client area, `None`
    /// on Linux and macOS and when the cursor was outside.
    pub at: Option<(f32, f32)>,
}

/// The files of the drop that is arriving.
#[derive(Debug, Default)]
pub(super) struct DropBatch {
    paths: Vec<PathBuf>,
    at: Option<(f32, f32)>,
}

impl DropBatch {
    /// Adds a file. `point` is called only for the first file of a batch, and its answer is the
    /// batch's point.
    pub(super) fn push(&mut self, path: PathBuf, point: impl FnOnce() -> Option<(f32, f32)>) {
        if self.paths.is_empty() {
            self.at = point();
        }
        self.paths.push(path);
    }

    /// The batch as one drop, leaving it empty; `None` when no file came.
    pub(super) fn take(&mut self) -> Option<FileDrop> {
        if self.paths.is_empty() {
            return None;
        }
        Some(FileDrop {
            paths: std::mem::take(&mut self.paths),
            at: self.at.take(),
        })
    }
}

/// A cursor position in a client area as a logical point. `cursor` is the position from the
/// client area's top-left and `size` the client area's size, both device px; `scale` is device
/// px per logical px. A position outside the area, an empty area or a scale that is not a
/// positive number gives `None`.
// Only `read_point`'s Windows branch calls it; the tests run it everywhere.
#[cfg(any(windows, test))]
pub(super) fn client_point(cursor: (i32, i32), size: (i32, i32), scale: f64) -> Option<(f32, f32)> {
    let inside = cursor.0 >= 0 && cursor.1 >= 0 && cursor.0 < size.0 && cursor.1 < size.1;
    if !inside || !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    Some((
        (f64::from(cursor.0) / scale) as f32,
        (f64::from(cursor.1) / scale) as f32,
    ))
}

/// Where the cursor is in the client area of the window whose Win32 handle is `hwnd`, logical px.
/// Windows only; everywhere else `None` (Wayland gives no global pointer, and the macOS reader
/// is not written in this cut).
pub(super) fn read_point(hwnd: Option<isize>, scale: f64) -> Option<(f32, f32)> {
    #[cfg(windows)]
    {
        let (cursor, size) = crate::platform::cursor::cursor_in_client(hwnd?)?;
        client_point(cursor, size, scale)
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd, scale);
        None
    }
}

#[cfg(test)]
#[path = "file_drop_tests.rs"]
mod tests;
