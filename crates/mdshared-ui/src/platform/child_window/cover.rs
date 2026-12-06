//! An owned Win32 sibling that paints a still picture. The host decides when it is needed
//! and how long it lives. The window has no focus or input handling.

use std::cell::Cell;
use std::mem::size_of;
use std::ptr::null_mut;
use std::rc::Rc;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{GetLastError, HWND, LPARAM, LRESULT, SetLastError, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint, GdiFlush, HDC,
    PAINTSTRUCT, RDW_INVALIDATE, RDW_UPDATENOW, RGBQUAD, RedrawWindow, SetDIBitsToDevice,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GW_HWNDPREV, GWL_STYLE, GWLP_USERDATA,
    GetWindow, GetWindowLongPtrW, GetWindowLongW, HTTRANSPARENT, HWND_TOP, MA_NOACTIVATE,
    RegisterClassW, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowLongW,
    SetWindowPos, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCHITTEST, WM_PAINT, WM_PRINTCLIENT,
    WNDCLASSW, WS_CHILD, WS_CLIPSIBLINGS, WS_EX_NOACTIVATE,
};
use windows_sys::w;

use super::{DeviceBounds, Image, NativeChild};
use crate::child_window::capture_len;

struct Pixels {
    // PrintWindow's RGBA is converted in place to the DIB's BGRA before the window sees it.
    image: Image,
    painted: Cell<bool>,
}

pub(crate) struct NativeCover {
    hwnd: HWND,
    area: DeviceBounds,
    pixels: Box<Pixels>,
    clip: Rc<SiblingClip>,
}

/// GDI drawing by a lower sibling can overwrite a cover unless the lower window clips
/// siblings above it. Keep the borrowed child's original style outside the cover's lifetime.
/// The host owns the bit it adds while covered. Apps should wait for release before setting it.
struct SiblingClip {
    child: NativeChild,
    added: bool,
}

impl SiblingClip {
    fn new(child: NativeChild) -> Option<Self> {
        let (hwnd, _) = child.handles().ok()?;
        let flag = WS_CLIPSIBLINGS as i32;
        // SAFETY: hwnd belongs to this thread. Preserve every other style bit. Recheck
        // the borrowed window after WM_STYLECHANGING, which can run its own procedure.
        unsafe {
            let style = GetWindowLongW(hwnd, GWL_STYLE);
            let added = style & flag == 0;
            if added {
                SetWindowLongW(hwnd, GWL_STYLE, style | flag);
                child.handles().ok()?;
                if GetWindowLongW(hwnd, GWL_STYLE) & flag == 0 {
                    return None;
                }
            }
            Some(Self { child, added })
        }
    }
}

impl Drop for SiblingClip {
    fn drop(&mut self) {
        if self.added
            && let Ok((hwnd, _)) = self.child.handles()
        {
            // SAFETY: hwnd still resolves on our thread. Remove only the bit we added.
            unsafe {
                let style = GetWindowLongW(hwnd, GWL_STYLE);
                SetWindowLongW(hwnd, GWL_STYLE, style & !(WS_CLIPSIBLINGS as i32));
            }
        }
    }
}

impl NativeCover {
    pub(crate) fn show(
        child: &NativeChild,
        area: DeviceBounds,
        mut image: Image,
        previous: Option<&Self>,
    ) -> Option<Self> {
        if !child.is_visible()
            || image.width != area.width as u32
            || image.height != area.height as u32
            || capture_len(area.width, area.height) != Some(image.rgba.len())
        {
            return None;
        }
        for pixel in image.rgba.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        static CLASS: OnceLock<u16> = OnceLock::new();
        let class = *CLASS.get_or_init(|| {
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(window_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: null_mut(),
                hIcon: null_mut(),
                hCursor: null_mut(),
                hbrBackground: null_mut(),
                lpszMenuName: null_mut(),
                lpszClassName: w!("MdsharedChildCover"),
            };
            // SAFETY: The class name and procedure live for the process, and the class
            // holds no brush, menu, icons or other borrowed resources.
            unsafe { RegisterClassW(&wc) }
        });
        if class == 0 {
            return None;
        }
        let clip = match previous {
            Some(old) => Rc::clone(&old.clip),
            None => Rc::new(SiblingClip::new(*child)?),
        };
        let (reader, parent) = child.handles().ok()?;
        // SAFETY: parent belongs to this thread, the class is our registered atom, and the
        // cover is created hidden, with no control id or creation data.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                class as usize as _,
                w!(""),
                WS_CHILD | WS_CLIPSIBLINGS,
                area.x,
                area.y,
                area.width,
                area.height,
                parent,
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        if hwnd.is_null() {
            return None;
        }
        let cover = Self {
            hwnd,
            area,
            pixels: Box::new(Pixels {
                image,
                painted: Cell::new(false),
            }),
            clip,
        };
        // SAFETY: These windows are on this thread. The pixels stay in their box through
        // every paint until Drop clears the pointer. The new window may itself be the
        // reader's previous sibling; when so, use the sibling just above the new window.
        // Paint over the previous cover until the caller removes it.
        let shown = unsafe {
            SetLastError(0);
            let old = SetWindowLongPtrW(
                hwnd,
                GWLP_USERDATA,
                (&*cover.pixels as *const Pixels) as isize,
            );
            if old == 0 && GetLastError() != 0 {
                DestroyWindow(hwnd);
                return None;
            }
            let mut above = GetWindow(reader, GW_HWNDPREV);
            while !above.is_null() && (above == hwnd || previous.is_some_and(|p| p.hwnd == above)) {
                above = GetWindow(above, GW_HWNDPREV);
            }
            let after = if above.is_null() { HWND_TOP } else { above };
            SetWindowPos(
                hwnd,
                after,
                area.x,
                area.y,
                area.width,
                area.height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            ) != 0
                && RedrawWindow(hwnd, null_mut(), null_mut(), RDW_INVALIDATE | RDW_UPDATENOW) != 0
        };
        (shown && cover.pixels.painted.get()).then_some(cover)
    }

    /// Gives the compositor a chance to show the painted cover before the bounds adapter runs.
    pub(crate) fn flush() -> bool {
        // SAFETY: These functions take no pointers or handles and flush this thread's writes.
        unsafe { GdiFlush() != 0 && DwmFlush() >= 0 }
    }

    /// The old cover already owns the pixels displayed in its area. Put them over the new
    /// capture where the two covers intersect, regardless of PrintWindow's sibling order.
    pub(crate) fn preserve_pixels(&self, area: DeviceBounds, image: &mut Image) {
        if image.width != area.width as u32
            || image.height != area.height as u32
            || capture_len(area.width, area.height) != Some(image.rgba.len())
        {
            return;
        }
        let old = self.area;
        let (x0, y0) = (old.x.max(area.x), old.y.max(area.y));
        let x1 = old
            .x
            .saturating_add(old.width)
            .min(area.x.saturating_add(area.width));
        let y1 = old
            .y
            .saturating_add(old.height)
            .min(area.y.saturating_add(area.height));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let w = (x1 - x0) as usize;
        for y in y0..y1 {
            let from = ((y - old.y) as usize * old.width as usize + (x0 - old.x) as usize) * 4;
            let to = ((y - area.y) as usize * area.width as usize + (x0 - area.x) as usize) * 4;
            let source = self.pixels.image.rgba[from..from + w * 4]
                .as_chunks::<4>()
                .0;
            let dest = image.rgba[to..to + w * 4].as_chunks_mut::<4>().0;
            for (&[b, g, r, a], out) in source.iter().zip(dest) {
                *out = [r, g, b, a];
            }
        }
    }
}

impl Drop for NativeCover {
    fn drop(&mut self) {
        // SAFETY: The cover belongs to this thread. If the parent already destroyed it,
        // the HWND no longer carries our pointer. Clear the pointer before freeing the box.
        unsafe {
            if GetWindowLongPtrW(self.hwnd, GWLP_USERDATA)
                == (&*self.pixels as *const Pixels) as isize
            {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                DestroyWindow(self.hwnd);
            }
        }
    }
}

// SAFETY: Registered with Win32 for this class. A live cover sets its own user-data pointer
// on this thread, and clears it before dropping its storage.
unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_ERASEBKGND => 1,
        WM_PAINT | WM_PRINTCLIENT => {
            // SAFETY: hwnd is the window receiving the message; the pointer is either zero
            // or the live box set by NativeCover. BeginPaint and EndPaint share one local
            // PAINTSTRUCT. In WM_PRINTCLIENT, wp is the caller's output DC.
            unsafe {
                let pixels = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Pixels).as_ref();
                if msg == WM_PAINT {
                    let mut paint: PAINTSTRUCT = std::mem::zeroed();
                    let dc = BeginPaint(hwnd, &mut paint);
                    if let Some(pixels) = pixels {
                        pixels.painted.set(paint_image(dc, &pixels.image));
                    }
                    EndPaint(hwnd, &paint);
                } else if let Some(pixels) = pixels {
                    paint_image(wp as HDC, &pixels.image);
                }
            }
            0
        }
        // SAFETY: Pass the unhandled message through with its original Win32 arguments.
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

fn paint_image(dc: HDC, image: &Image) -> bool {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: image.width as i32,
            biHeight: -(image.height as i32),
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
    // SAFETY: The image owns exactly the top-down 32-bit rows described by the header.
    // The DC is borrowed for this paint and GDI only reads the pixel bytes.
    unsafe {
        SetDIBitsToDevice(
            dc,
            0,
            0,
            image.width,
            image.height,
            0,
            0,
            0,
            image.height,
            image.rgba.as_ptr().cast(),
            &info,
            DIB_RGB_COLORS,
        ) > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::child_window::Placement;
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{ClientToScreen, GetDC, GetPixel, ReleaseDC};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GA_PARENT, GW_HWNDNEXT, GetAncestor, GetForegroundWindow, IsWindow, IsWindowVisible,
        WS_CLIPCHILDREN, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE, WindowFromPoint,
    };

    struct Parent(HWND);

    impl Drop for Parent {
        fn drop(&mut self) {
            // SAFETY: This test owns the parent and created it on this thread.
            unsafe { DestroyWindow(self.0) };
        }
    }

    #[test]
    #[ignore = "requires a Windows desktop to paint real child windows"]
    fn a_cover_paints_its_pixels_above_the_reader_and_does_not_take_input() {
        // SAFETY: The built-in classes need no registration. The test owns these
        // windows and creates them on this thread. The parent is shown without activation.
        let (parent, reader, focus, foreground) = unsafe {
            let parent = Parent(CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!(""),
                WS_POPUP | WS_CLIPCHILDREN,
                24,
                24,
                160,
                100,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            ));
            assert!(!parent.0.is_null());
            let reader = CreateWindowExW(
                0,
                w!("BUTTON"),
                w!(""),
                WS_CHILD | WS_VISIBLE,
                10,
                10,
                64,
                48,
                parent.0,
                null_mut(),
                null_mut(),
                null_mut(),
            );
            assert!(!reader.is_null());
            assert_ne!(
                SetWindowPos(
                    parent.0,
                    HWND_TOP,
                    24,
                    24,
                    160,
                    100,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW
                ),
                0
            );
            (parent, reader, GetFocus(), GetForegroundWindow())
        };
        let child = NativeChild {
            hwnd: reader as isize,
            parent: parent.0 as isize,
        };
        let area = DeviceBounds {
            x: 8,
            y: 7,
            width: 108,
            height: 59,
        };
        let mut pixels = Vec::new();
        for y in 0..area.height {
            for x in 0..area.width {
                pixels.extend_from_slice(&[x as u8, y as u8, 113, 255]);
            }
        }
        let image = Image::new(area.width as u32, area.height as u32, pixels).unwrap();
        let cover = NativeCover::show(&child, area, image.clone(), None).expect("painted cover");
        let next = DeviceBounds {
            x: area.x + 4,
            ..area
        };
        let mut capture =
            Image::new(image.width, image.height, vec![80; image.rgba.len()]).unwrap();
        cover.preserve_pixels(next, &mut capture);
        assert_eq!(capture.pixel(0, 0), image.pixel(4, 0));
        assert_eq!(capture.pixel(image.width - 1, 0), Some([80; 4]));
        let replacement = NativeCover::show(&child, next, capture, Some(&cover))
            .expect("replacement painted over the previous cover");
        let replaced = cover.hwnd;
        drop(cover);
        let hwnd = replacement.hwnd;
        assert!(child.apply(
            Placement::Shown(DeviceBounds {
                x: 20,
                y: 15,
                width: 68,
                height: 50
            }),
            true,
            None,
            true,
        ));
        // SAFETY: The replacement and reader still belong to this thread. These calls
        // query their state or repaint the reader.
        unsafe {
            assert_eq!(IsWindow(replaced), 0);
            assert_eq!(GetAncestor(hwnd, GA_PARENT), parent.0);
            assert_eq!(GetWindow(hwnd, GW_HWNDNEXT), reader);
            assert_ne!(IsWindowVisible(hwnd), 0);
            assert_eq!(GetFocus(), focus);
            assert_eq!(GetForegroundWindow(), foreground);
            assert_ne!(
                GetWindowLongW(reader, GWL_STYLE) as u32 & WS_CLIPSIBLINGS,
                0
            );
            RedrawWindow(
                reader,
                null_mut(),
                null_mut(),
                RDW_INVALIDATE | RDW_UPDATENOW,
            );
        }
        assert!(NativeCover::flush());
        // SAFETY: The replacement is on this thread. ClientToScreen fills only this POINT.
        // The test samples one screen pixel over its own reader and releases the DC once.
        let sample = unsafe {
            let mut p = POINT { x: 21, y: 14 };
            assert_ne!(ClientToScreen(hwnd, &mut p), 0);
            assert_eq!(
                WindowFromPoint(p),
                reader,
                "the actual desktop hit reaches the reader"
            );
            let dc = GetDC(null_mut());
            assert!(!dc.is_null());
            let sample = GetPixel(dc, p.x, p.y);
            ReleaseDC(null_mut(), dc);
            sample
        };
        let [r, g, b, _] = image.pixel(25, 14).unwrap();
        assert_eq!(sample, u32::from_le_bytes([r, g, b, 0]));
        drop(replacement);
        // SAFETY: These are handle-only queries. The reader is still live on this thread.
        unsafe {
            assert_eq!(IsWindow(hwnd), 0);
            assert_eq!(
                GetWindowLongW(reader, GWL_STYLE) as u32 & WS_CLIPSIBLINGS,
                0
            );
        }
    }
}
