//! The system side of the host's native children. The application owns its HWNDs. The host
//! owns the temporary cover windows it creates over them.

use mdshared_text::image::Image;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::child_window::{CaptureSource, DeviceBounds, Error, Placement, SetBounds};

#[cfg(windows)]
use self::win::{apply, capture, focus_parent, has_focus, register, reveal};

#[cfg(windows)]
#[path = "child_window/cover.rs"]
mod cover;
#[cfg(windows)]
pub(crate) use cover::NativeCover;

#[cfg(not(windows))]
pub(crate) struct NativeCover;

#[cfg(not(windows))]
impl NativeCover {
    pub(crate) fn show(
        _: NativeChild,
        _: DeviceBounds,
        _: Image,
        _: Option<&Self>,
    ) -> Option<Self> {
        None
    }

    pub(crate) fn flush() -> bool {
        false
    }

    pub(crate) fn preserve_pixels(&self, _: DeviceBounds, _: &mut Image) {}
}

/// One rectangle of the window's own pixels to write: device x0, y0, x1, y1 in the parent's
/// client area, and its pixels, `0xAARRGGBB` in rows of `x1 - x0`.
pub(crate) type Piece = ((u32, u32, u32, u32), Vec<u32>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NativeChild {
    #[cfg(windows)]
    hwnd: isize,
    #[cfg(windows)]
    parent: isize,
}

impl NativeChild {
    /// A handle that names no window, for tests of the host's planning that never move it.
    #[cfg(test)]
    pub(crate) fn fake(n: isize) -> Self {
        #[cfg(not(windows))]
        let _ = n;
        Self {
            #[cfg(windows)]
            hwnd: n,
            #[cfg(windows)]
            parent: 0,
        }
    }

    pub(crate) fn new(
        window: &impl HasWindowHandle,
        raw: RawWindowHandle,
        enabled: bool,
    ) -> Result<Self, Error> {
        #[cfg(windows)]
        return register(window, raw, enabled);
        #[cfg(not(windows))]
        {
            let _ = (window, raw, enabled);
            Err(Error::Unsupported)
        }
    }

    pub(crate) fn apply(
        self,
        placement: Placement,
        was_visible: bool,
        adapter: Option<&dyn SetBounds>,
        copy_bits: bool,
    ) -> bool {
        #[cfg(windows)]
        return apply(self, placement, was_visible, adapter, copy_bits);
        #[cfg(not(windows))]
        {
            let _ = (placement, was_visible, adapter, copy_bits);
            false
        }
    }

    pub(crate) fn capture(
        self,
        bounds: DeviceBounds,
        source: CaptureSource,
    ) -> Result<Image, Error> {
        #[cfg(windows)]
        return capture(self, bounds, source);
        #[cfg(not(windows))]
        {
            let _ = (bounds, source);
            Err(Error::Unsupported)
        }
    }

    /// Writes `pieces` into the parent window's client area (this child's parent) straight
    /// away, without the clip around its children that the window's present has, except that
    /// every visible direct child of the parent that is not in `lifted` keeps its pixels. Then
    /// flushes GDI, so the writes reach the window before any child moves. A piece whose pixels
    /// do not fill its rectangle is skipped. `Some(false)` means a write or its setup failed.
    /// `None` means this child's handles did not resolve, so another child can supply the
    /// parent (or the platform has no native children).
    pub(crate) fn reveal(self, lifted: &[NativeChild], pieces: &[Piece]) -> Option<bool> {
        #[cfg(windows)]
        return reveal(self, lifted, pieces);
        #[cfg(not(windows))]
        {
            let _ = (lifted, pieces);
            None
        }
    }

    pub(crate) fn focus_parent(self) -> bool {
        #[cfg(windows)]
        return focus_parent(self);
        #[cfg(not(windows))]
        false
    }

    pub(crate) fn has_focus(self) -> bool {
        #[cfg(windows)]
        return has_focus(self);
        #[cfg(not(windows))]
        false
    }

    /// Whether the borrowed window still exists and can be shown through a cover.
    pub(crate) fn is_visible(self) -> bool {
        #[cfg(windows)]
        return win::is_visible(self);
        #[cfg(not(windows))]
        false
    }
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr::null_mut;

    use super::*;
    use crate::child_window::{capture_len, crop_rgba};
    use windows_sys::Win32::Foundation::{GetLastError, HWND, POINT, RECT, SetLastError};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_BITFIELDS, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC,
        CreateDIBSection, DCX_CACHE, DIB_RGB_COLORS, DeleteDC, DeleteObject, ERROR,
        ExcludeClipRect, GdiFlush, GetDCEx, HDC, MapWindowPoints, RGBQUAD, ReleaseDC, SRCCOPY,
        SelectObject,
    };
    use windows_sys::Win32::Storage::Xps::{PW_CLIENTONLY, PrintWindow};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GA_PARENT, GW_CHILD, GW_HWNDNEXT, GWL_STYLE, GetAncestor, GetClientRect,
        GetForegroundWindow, GetWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId,
        IsChild, IsIconic, IsWindowVisible, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOCOPYBITS,
        SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos, WS_CHILD,
    };

    const PW_RENDERFULLCONTENT: u32 = 2;

    pub(super) fn register(
        window: &impl HasWindowHandle,
        raw: RawWindowHandle,
        enabled: bool,
    ) -> Result<NativeChild, Error> {
        if !enabled {
            return Err(Error::Disabled);
        }
        let (RawWindowHandle::Win32(parent), RawWindowHandle::Win32(child)) = (
            window
                .window_handle()
                .map_err(|_| Error::InvalidWindow)?
                .as_raw(),
            raw,
        ) else {
            return Err(Error::InvalidWindow);
        };
        let child = NativeChild {
            hwnd: child.hwnd.get(),
            parent: parent.hwnd.get(),
        };
        child.handles().map(|_| child)
    }

    impl NativeChild {
        pub(super) fn handles(self) -> Result<(HWND, HWND), Error> {
            let hwnd = self.hwnd as HWND;
            let parent = self.parent as HWND;
            // SAFETY: These queries accept HWND values and return zero for a dead window. They
            // write no memory when the optional process id is null. Recheck identity and thread
            // before operating on either window.
            let valid = unsafe {
                let thread = GetCurrentThreadId();
                GetWindowThreadProcessId(hwnd, null_mut()) == thread
                    && GetWindowThreadProcessId(parent, null_mut()) == thread
                    && GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CHILD != 0
                    && GetAncestor(hwnd, GA_PARENT) == parent
            };
            if valid {
                Ok((hwnd, parent))
            } else {
                Err(Error::InvalidWindow)
            }
        }
    }

    fn contains_focus(hwnd: HWND) -> bool {
        // SAFETY: hwnd was checked on this thread. These calls only query the input queue.
        unsafe {
            let focus = GetFocus();
            focus == hwnd || (!focus.is_null() && IsChild(hwnd, focus) != 0)
        }
    }

    fn give_focus(parent: HWND) -> bool {
        // SAFETY: SetFocus targets the checked parent on this thread.
        unsafe {
            SetFocus(parent);
            GetFocus() == parent
        }
    }

    pub(super) fn focus_parent(child: NativeChild) -> bool {
        child
            .handles()
            .is_ok_and(|(hwnd, parent)| contains_focus(hwnd) && give_focus(parent))
    }

    pub(super) fn has_focus(child: NativeChild) -> bool {
        child.handles().is_ok_and(|(hwnd, parent)| {
            // SAFETY: This is a handle-only query. A thread may retain its last focused HWND
            // when another application's window is in front, so check foreground ownership too.
            let foreground = unsafe { GetForegroundWindow() };
            foreground == parent && contains_focus(hwnd)
        })
    }

    fn hide(hwnd: HWND) -> bool {
        // SAFETY: hwnd was checked on this thread. No activation, z-order or geometry change;
        // the insertion handle is ignored by SWP_NOZORDER.
        unsafe {
            SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_HIDEWINDOW,
            ) != 0
        }
    }

    pub(super) fn apply(
        child: NativeChild,
        placement: Placement,
        was_visible: bool,
        adapter: Option<&dyn SetBounds>,
        copy_bits: bool,
    ) -> bool {
        let bounds = match placement {
            Placement::Hidden => return conceal(child, adapter),
            Placement::Shown(b) | Placement::Parked(b) => b,
        };
        let Ok((hwnd, parent)) = child.handles() else {
            return false;
        };
        if matches!(placement, Placement::Parked(_)) && contains_focus(hwnd) {
            give_focus(parent);
            if child.handles().is_err() {
                return false;
            }
        }
        let mut flags = SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW;
        if !copy_bits {
            flags |= SWP_NOCOPYBITS;
        }
        if let Some(adapter) = adapter {
            if !adapter.set_device_bounds(bounds) {
                conceal(child, Some(adapter));
                return false;
            }
            if child.handles().is_err() {
                return false;
            }
            flags |= SWP_NOMOVE | SWP_NOSIZE;
        }
        // SAFETY: hwnd was checked, again after any adapter call. The rectangle has positive
        // device dimensions; the insertion handle is ignored by SWP_NOZORDER.
        if unsafe {
            SetWindowPos(
                hwnd,
                null_mut(),
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
                flags,
            )
        } != 0
        {
            if let Some(adapter) = adapter.filter(|_| !was_visible) {
                if child.handles().is_err() {
                    return false;
                }
                adapter.set_visible(true);
            }
            true
        } else {
            conceal(child, adapter);
            false
        }
    }

    fn conceal(child: NativeChild, adapter: Option<&dyn SetBounds>) -> bool {
        let Ok((hwnd, parent)) = child.handles() else {
            return false;
        };
        let focused = contains_focus(hwnd);
        if focused {
            give_focus(parent);
        }
        if let Some(adapter) = adapter {
            if focused && child.handles().is_err() {
                return false;
            }
            adapter.set_visible(false);
        }
        // Recheck only after a call that can run the application's window procedure.
        if (focused || adapter.is_some()) && child.handles().is_err() {
            return false;
        }
        hide(hwnd)
    }

    /// The most direct children of the parent looked at to keep their pixels: far more than a
    /// window has, and a bound on the walk.
    const MOST_CHILDREN: usize = 4096;

    /// A 32-bit top-down DIB's header with the colour masks softbuffer's own buffer uses, so a
    /// revealed pixel reaches the window exactly as the present's would, alpha byte included.
    #[repr(C)]
    struct MaskedInfo {
        header: BITMAPINFOHEADER,
        masks: [RGBQUAD; 3],
    }

    pub(super) fn reveal(
        any: NativeChild,
        lifted: &[NativeChild],
        pieces: &[Piece],
    ) -> Option<bool> {
        let (_, parent) = any.handles().ok()?;
        let lifted: Vec<HWND> = lifted
            .iter()
            .filter_map(|c| c.handles().ok().map(|(hwnd, _)| hwnd))
            .collect();
        // SAFETY: parent was checked on this thread. Without DCX_USESTYLE or DCX_CLIPCHILDREN
        // the cache DC does not clip the children out; it is released below on every path.
        let dc = unsafe { GetDCEx(parent, null_mut(), DCX_CACHE) };
        if dc.is_null() {
            return Some(false);
        }
        let mut ok = keep_children(dc, parent, &lifted);
        if ok {
            for piece in pieces {
                ok &= blit(dc, piece);
            }
        }
        // SAFETY: dc came from GetDCEx for parent above and is released once. GdiFlush sends
        // this thread's batched GDI calls now, before the caller moves any child.
        unsafe {
            GdiFlush();
            ReleaseDC(parent, dc);
        }
        Some(ok)
    }

    /// Takes every visible direct child of `parent` that is not in `lifted` out of `dc`'s clip,
    /// so a reveal leaves its pixels alone. False if the clip could not be set up.
    ///
    /// The memory DC test exercises coordinate mapping and clip exclusion. A failed
    /// `GetWindowRect`, the null-child check at the end of the walk, and the failed reveal
    /// when this function returns false are covered by code inspection alone.
    fn keep_children(dc: HDC, parent: HWND, lifted: &[HWND]) -> bool {
        // SAFETY: parent was checked on this thread. GetWindow, IsWindowVisible and
        // GetWindowRect query the window list and write only the local RECT. The walk is bounded.
        unsafe {
            let mut child = GetWindow(parent, GW_CHILD);
            let mut seen = 0;
            while !child.is_null() && seen < MOST_CHILDREN {
                if !lifted.contains(&child) && IsWindowVisible(child) != 0 {
                    let mut r = RECT {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    };
                    if GetWindowRect(child, &mut r) == 0 || !exclude_rect(dc, parent, r) {
                        return false;
                    }
                }
                child = GetWindow(child, GW_HWNDNEXT);
                seen += 1;
            }
            child.is_null()
        }
    }

    fn exclude_rect(dc: HDC, parent: HWND, mut rect: RECT) -> bool {
        // SAFETY: MapWindowPoints writes two POINTs into the local RECT, which has that
        // layout. ExcludeClipRect changes only the clip of dc. Both reject invalid handles.
        unsafe {
            // A zero offset can be a successful map, including when the client starts at (0, 0).
            SetLastError(0);
            let offset = MapWindowPoints(null_mut(), parent, (&raw mut rect).cast::<POINT>(), 2);
            (offset != 0 || GetLastError() == 0)
                && ExcludeClipRect(dc, rect.left, rect.top, rect.right, rect.bottom) != ERROR
        }
    }

    #[cfg(test)]
    #[test]
    fn a_kept_rectangle_reports_mapping_and_clipping_failures() {
        let rect = RECT {
            left: 0,
            top: 0,
            right: 1,
            bottom: 1,
        };
        // SAFETY: The memory DC has no backing window, stays on this thread and is deleted once.
        let dc = unsafe { CreateCompatibleDC(null_mut()) };
        assert!(!dc.is_null());
        let zero_offset = exclude_rect(dc, null_mut(), rect);
        let bad_mapping = exclude_rect(dc, isize::MIN as HWND, rect);
        // SAFETY: The DC came from CreateCompatibleDC above and is no longer used.
        unsafe { DeleteDC(dc) };
        assert!(
            zero_offset,
            "mapping screen coordinates to themselves is valid"
        );
        assert!(!bad_mapping);
        assert!(!exclude_rect(null_mut(), null_mut(), rect));
    }

    /// Copies one piece into `dc` the way softbuffer presents: a 32-bit DIB section with
    /// softbuffer's masks, selected into a memory DC, `BitBlt` with `SRCCOPY`.
    fn blit(dc: HDC, piece: &Piece) -> bool {
        let ((x0, y0, x1, y1), ref pixels) = *piece;
        let (Some(w), Some(h)) = (x1.checked_sub(x0), y1.checked_sub(y0)) else {
            return false;
        };
        let (Ok(x), Ok(y), Ok(wi), Ok(hi)) = (
            i32::try_from(x0),
            i32::try_from(y0),
            i32::try_from(w),
            i32::try_from(h),
        ) else {
            return false;
        };
        let len = w as usize * h as usize;
        if len == 0 || pixels.len() != len {
            return false;
        }
        let quad = |red, green, blue| RGBQUAD {
            rgbBlue: blue,
            rgbGreen: green,
            rgbRed: red,
            rgbReserved: 0,
        };
        let info = MaskedInfo {
            header: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: wi,
                biHeight: -hi,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_BITFIELDS,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            masks: [quad(0xff, 0, 0), quad(0, 0xff, 0), quad(0, 0, 0xff)],
        };
        // SAFETY: the memory DC is compatible with dc, which this thread holds. `info` is a
        // BITMAPINFOHEADER followed by the three masks BI_BITFIELDS reads. The DIB holds
        // exactly `len` 32-bit pixels (checked against `pixels` above), written before the
        // BitBlt reads them. The DC and the DIB are local, restored and freed on every path.
        unsafe {
            let mem = CreateCompatibleDC(dc);
            if mem.is_null() {
                return false;
            }
            let mut bits: *mut c_void = null_mut();
            let dib = CreateDIBSection(
                mem,
                (&raw const info).cast::<BITMAPINFO>(),
                DIB_RGB_COLORS,
                &mut bits,
                null_mut(),
                0,
            );
            let mut done = false;
            if !dib.is_null() && !bits.is_null() {
                let old = SelectObject(mem, dib);
                if !old.is_null() && old as isize != -1 {
                    bits.cast::<u32>()
                        .copy_from_nonoverlapping(pixels.as_ptr(), len);
                    done = BitBlt(dc, x, y, wi, hi, mem, 0, 0, SRCCOPY) != 0;
                    SelectObject(mem, old);
                }
            }
            DeleteDC(mem);
            if !dib.is_null() {
                DeleteObject(dib);
            }
            done
        }
    }

    pub(super) fn capture(
        child: NativeChild,
        bounds: DeviceBounds,
        source: CaptureSource,
    ) -> Result<Image, Error> {
        let (hwnd, parent) = child.handles()?;
        // SAFETY: hwnd was checked above. This only checks WS_VISIBLE on it and its ancestors.
        if unsafe { IsWindowVisible(hwnd) } == 0 {
            return Err(Error::NotShown);
        }
        let (target, crop) = match source {
            CaptureSource::Child => (hwnd, None),
            CaptureSource::Parent => (parent, Some(bounds)),
        };
        print(target, crop).ok_or(Error::CaptureFailed)
    }

    pub(super) fn is_visible(child: NativeChild) -> bool {
        child.handles().is_ok_and(|(hwnd, parent)| {
            // SAFETY: Both handles were checked and these calls only query their state.
            unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(parent) == 0 }
        })
    }

    fn print(hwnd: HWND, crop: Option<DeviceBounds>) -> Option<Image> {
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: hwnd was checked on this thread and rect is writable for the duration.
        if unsafe { GetClientRect(hwnd, &mut rect) } == 0 {
            return None;
        }
        let (width, height) = (rect.right, rect.bottom);
        let len = capture_len(width, height)?;
        let crop = crop.unwrap_or(DeviceBounds {
            x: 0,
            y: 0,
            width,
            height,
        });
        if crop.x < 0
            || crop.y < 0
            || crop.x.checked_add(crop.width)? > width
            || crop.y.checked_add(crop.height)? > height
        {
            return None;
        }
        let out_len = capture_len(crop.width, crop.height)?;
        let mut rgba = Vec::new();
        rgba.try_reserve_exact(out_len).ok()?;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbReserved: 0,
            }],
        };
        // SAFETY: CreateCompatibleDC with null uses the current screen. The DIB has a checked
        // size and 32-bit rows, so `len` is exactly its storage. We initialize it before printing
        // (a child can leave pixels untouched) and flush GDI before reading. The DC and bitmap
        // are local, restored and freed on each path, and the slice never outlives the DIB.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let mut bits: *mut c_void = null_mut();
            let dib = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let mut printed = false;
            if !dib.is_null() && !bits.is_null() {
                let old = SelectObject(dc, dib);
                if !old.is_null() && old as isize != -1 {
                    bits.cast::<u8>().write_bytes(0, len);
                    printed = PrintWindow(hwnd, dc, PW_CLIENTONLY | PW_RENDERFULLCONTENT) != 0;
                    GdiFlush();
                    if printed {
                        crop_rgba(
                            std::slice::from_raw_parts(bits.cast(), len),
                            width,
                            crop,
                            &mut rgba,
                        );
                    }
                    SelectObject(dc, old);
                }
            }
            DeleteDC(dc);
            if !dib.is_null() {
                DeleteObject(dib);
            }
            if !printed {
                return None;
            }
        }
        Image::new(crop.width as u32, crop.height as u32, rgba)
    }
}
