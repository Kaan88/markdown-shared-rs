//! Win32 and WebView2 edge of the example: read native geometry and focus, grab the screen,
//! post a press to the parent, print windows with chosen flags, and ask WebView2 for its own
//! picture. Nothing here creates, moves or destroys a window; wry and the host do that.

use std::ffi::c_void;
use std::mem::size_of;
use std::num::NonZeroIsize;
use std::ptr::null_mut;

use mdshared_text::image::Image;
use webview2_com::CapturePreviewCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, ICoreWebView2,
};
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows::Win32::System::Com::{IStream, STATFLAG_NONAME, STREAM_SEEK_SET};
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, ClientToScreen, CreateCompatibleDC,
    CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, HDC,
    MapWindowPoints, RGBQUAD, ReleaseDC, SRCCOPY, SelectObject,
};
use windows_sys::Win32::Storage::Xps::PrintWindow;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GUITHREADINFO, GetClassNameW, GetClientRect, GetForegroundWindow,
    GetGUIThreadInfo, GetWindowRect, GetWindowThreadProcessId, IsChild, IsWindowVisible,
    PostMessageW, WM_LBUTTONDOWN, WM_LBUTTONUP,
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle, Win32WindowHandle};
use winit::window::Window;

/// A native window handle, as windows-sys names it.
pub(super) type Hwnd = HWND;

pub(super) fn composition_ready() -> bool {
    // SAFETY: DwmFlush takes no arguments and waits for submitted compositor changes.
    unsafe { DwmFlush() >= 0 }
}

/// `PrintWindow`'s flags, as the host's capture uses them.
pub(super) const PW_CLIENTONLY: u32 = 1;
pub(super) const PW_RENDERFULLCONTENT: u32 = 2;
/// The left button held, in a mouse message's wParam.
const MK_LBUTTON: usize = 1;

pub(super) fn parent(window: &Window) -> HWND {
    match window.window_handle().expect("parent handle").as_raw() {
        RawWindowHandle::Win32(h) => h.hwnd.get() as HWND,
        _ => panic!("expected a Win32 parent"),
    }
}

/// wry's container HWND as the handle the host registers.
pub(super) fn raw(container: windows::Win32::Foundation::HWND) -> RawWindowHandle {
    Win32WindowHandle::new(NonZeroIsize::new(container.0 as isize).expect("live container")).into()
}

pub(super) fn hwnd(container: windows::Win32::Foundation::HWND) -> HWND {
    container.0 as HWND
}

/// The child's window rectangle in the parent's client coordinates: left, top, right, bottom.
pub(super) fn rect_in_parent(child: HWND, parent: HWND) -> (i32, i32, i32, i32) {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Both windows live on this thread while the example runs; rect and the two
    // points are writable for the duration of their calls.
    unsafe {
        if GetWindowRect(child, &mut rect) == 0 {
            return (0, 0, 0, 0);
        }
        let mut pts = [
            POINT {
                x: rect.left,
                y: rect.top,
            },
            POINT {
                x: rect.right,
                y: rect.bottom,
            },
        ];
        MapWindowPoints(null_mut(), parent, pts.as_mut_ptr(), 2);
        (pts[0].x, pts[0].y, pts[1].x, pts[1].y)
    }
}

pub(super) fn visible(hwnd: HWND) -> bool {
    // SAFETY: A handle-only query.
    unsafe { IsWindowVisible(hwnd) != 0 }
}

fn class_of(hwnd: HWND) -> String {
    if hwnd.is_null() {
        return "(none)".into();
    }
    let mut buf = [0u16; 128];
    // SAFETY: buf is writable for its stated length.
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// One window under the container, for the report.
pub(super) struct Descendant {
    pub(super) hwnd: HWND,
    pub(super) class: String,
    pub(super) other_process: bool,
    pub(super) client: (i32, i32),
}

/// Every window under `container`, depth first, as Windows enumerates them.
pub(super) fn descendants(container: HWND) -> Vec<Descendant> {
    unsafe extern "system" fn each(hwnd: HWND, out: LPARAM) -> i32 {
        // SAFETY: `out` is the Vec passed below, alive and exclusively borrowed for the
        // duration of EnumChildWindows on this thread.
        let out = unsafe { &mut *(out as *mut Vec<HWND>) };
        out.push(hwnd);
        1
    }
    let mut found: Vec<HWND> = Vec::new();
    // SAFETY: The callback only pushes into `found`, which outlives the call.
    unsafe { EnumChildWindows(container, Some(each), &mut found as *mut _ as LPARAM) };
    // SAFETY: takes no argument and writes nothing; it answers this process's id.
    let me = unsafe { GetCurrentProcessId() };
    found
        .into_iter()
        .map(|hwnd| {
            let mut pid = 0u32;
            let mut rect = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            // SAFETY: Handle queries writing a u32 and a RECT that live for the calls.
            unsafe {
                GetWindowThreadProcessId(hwnd, &mut pid);
                GetClientRect(hwnd, &mut rect);
            }
            Descendant {
                hwnd,
                class: class_of(hwnd),
                other_process: pid != me,
                client: (rect.right, rect.bottom),
            }
        })
        .collect()
}

/// Where the keyboard is, read two ways.
pub(super) struct FocusState {
    /// `GetFocus` on this thread's (possibly attached) input queue.
    pub(super) local: String,
    pub(super) local_is_parent: bool,
    pub(super) local_in_child: bool,
    /// The focus of the foreground window's thread, from `GetGUIThreadInfo`.
    pub(super) foreground_focus: String,
    pub(super) foreground_focus_in_child: bool,
    pub(super) foreground_is_parent: bool,
}

pub(super) fn focus_state(parent: HWND, child: HWND) -> FocusState {
    let inside = |h: HWND| {
        // SAFETY: a handle-only query; a stale or foreign handle makes it answer 0.
        !h.is_null() && (h == child || unsafe { IsChild(child, h) } != 0)
    };
    // SAFETY: Handle-only queries and one GUITHREADINFO that lives for the call, with its
    // size set as the function requires.
    unsafe {
        let local = GetFocus();
        let fg = GetForegroundWindow();
        let mut info: GUITHREADINFO = std::mem::zeroed();
        info.cbSize = size_of::<GUITHREADINFO>() as u32;
        let thread = GetWindowThreadProcessId(fg, null_mut());
        let fg_focus = if thread != 0 && GetGUIThreadInfo(thread, &mut info) != 0 {
            info.hwndFocus
        } else {
            null_mut()
        };
        FocusState {
            local: class_of(local),
            local_is_parent: local == parent,
            local_in_child: inside(local),
            foreground_focus: class_of(fg_focus),
            foreground_focus_in_child: inside(fg_focus),
            foreground_is_parent: fg == parent,
        }
    }
}

/// Posts a left press and release to the parent at a client point in device pixels: what
/// winit turns into `MouseInput`, without moving the system's pointer or using `SendInput`.
pub(super) fn post_click(parent: HWND, x: i32, y: i32) {
    let lparam = ((y as u32 & 0xffff) << 16 | (x as u32 & 0xffff)) as LPARAM;
    // SAFETY: Posting to a live window on this thread; the message carries no pointer.
    unsafe {
        PostMessageW(parent, WM_LBUTTONDOWN, MK_LBUTTON, lparam);
        PostMessageW(parent, WM_LBUTTONUP, 0, lparam);
    }
}

/// The most pixels one capture may have: an 8K screen (7680 x 4320) fits, with room, and the
/// two copies made of it (the DIB and the RGBA) stay near 270 MB.
const MAX_CAPTURE_PIXELS: u64 = 1 << 25;
/// The longest PNG read back from WebView2's stream.
const MAX_PNG_BYTES: u64 = 64 << 20;
/// What `SelectObject` answers for a region that fails, `(HGDIOBJ)-1`; windows-sys has no name for it.
const HGDI_ERROR: isize = -1;

/// The bytes of a 32-bit DIB of `width` x `height`, or `None` when a side is not positive or
/// the picture is over [`MAX_CAPTURE_PIXELS`].
fn dib_len(width: i32, height: i32) -> Option<usize> {
    let (w, h) = (u64::try_from(width).ok()?, u64::try_from(height).ok()?);
    let pixels = w.checked_mul(h)?;
    if w == 0 || h == 0 || pixels > MAX_CAPTURE_PIXELS {
        return None;
    }
    usize::try_from(pixels.checked_mul(4)?).ok()
}

fn client_size(hwnd: HWND) -> Option<(i32, i32)> {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: rect is writable for the duration of the call.
    if unsafe { GetClientRect(hwnd, &mut rect) } == 0 || rect.right <= 0 || rect.bottom <= 0 {
        return None;
    }
    Some((rect.right, rect.bottom))
}

/// Runs `fill` on a fresh 32-bit top-down DIB of `width` × `height`, then returns it as opaque
/// RGBA. None when GDI refuses or `fill` reports failure.
fn with_dib(width: i32, height: i32, fill: impl FnOnce(HDC) -> bool) -> Option<Image> {
    let len = dib_len(width, height)?;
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
    let mut rgba = Vec::new();
    // An allocation that fails is a refusal, not an abort.
    rgba.try_reserve_exact(len).ok()?;
    // SAFETY: A local memory DC and DIB of the stated size (`len`, checked by `dib_len`); the
    // pixels are zeroed before `fill`, GDI is flushed before they are read, and the slice never
    // outlives the DIB. The DIB is selected into the DC only when `SelectObject` accepted it,
    // and then taken out again; the DC and the DIB are deleted on every path.
    let ok = unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let mut bits: *mut c_void = null_mut();
        let dib = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let mut ok = false;
        if let (false, Some(bits)) = (dib.is_null(), std::ptr::NonNull::new(bits.cast::<u8>())) {
            // Null (or HGDI_ERROR) when the DIB could not be selected: `fill` would draw
            // into the DC's 1x1 default bitmap, and what is read back would be zeros.
            let old = SelectObject(dc, dib);
            if !old.is_null() && old as isize != HGDI_ERROR {
                bits.as_ptr().write_bytes(0, len);
                ok = fill(dc);
                GdiFlush();
                if ok {
                    for p in std::slice::from_raw_parts(bits.as_ptr(), len)
                        .as_chunks::<4>()
                        .0
                    {
                        rgba.extend_from_slice(&[p[2], p[1], p[0], 255]);
                    }
                }
                SelectObject(dc, old);
            }
        }
        DeleteDC(dc);
        if !dib.is_null() {
            DeleteObject(dib);
        }
        ok
    };
    if ok {
        Image::new(width as u32, height as u32, rgba)
    } else {
        None
    }
}

/// The parent's client area as the screen shows it now (the desktop's composed pixels): the
/// reference the captures are compared with. Anything covering the window is in it too.
pub(super) fn screen_grab(parent: HWND) -> Option<Image> {
    let (width, height) = client_size(parent)?;
    let mut origin = POINT { x: 0, y: 0 };
    // SAFETY: origin is writable for the call.
    if unsafe { ClientToScreen(parent, &mut origin) } == 0 {
        // Left at (0, 0) it would grab the top-left of the screen, not the window.
        return None;
    }
    with_dib(width, height, |dc| {
        // SAFETY: The screen DC is released on the same path; the destination DC is live.
        unsafe {
            let screen = GetDC(null_mut());
            if screen.is_null() {
                return false;
            }
            let ok = BitBlt(
                dc,
                0,
                0,
                width,
                height,
                screen,
                origin.x,
                origin.y,
                SRCCOPY | CAPTUREBLT,
            ) != 0;
            ReleaseDC(null_mut(), screen);
            ok
        }
    })
}

/// `PrintWindow` of any window's client-sized area with the given flags.
pub(super) fn print_window(hwnd: HWND, flags: u32) -> Option<Image> {
    let (width, height) = client_size(hwnd)?;
    // SAFETY: A live window and a live memory DC with a bitmap of the client's size.
    with_dib(width, height, |dc| unsafe {
        PrintWindow(hwnd, dc, flags) != 0
    })
}

/// Asks WebView2 for a PNG of what its page shows (`ICoreWebView2::CapturePreview`). The
/// answer comes later on this thread, through the message loop: `done` gets the PNG's bytes
/// or the reason it failed.
pub(super) fn capture_preview(
    webview: &ICoreWebView2,
    done: impl FnOnce(Result<Vec<u8>, String>) + 'static,
) -> Result<(), String> {
    // SAFETY: A COM call on the thread that created the WebView2, which COM is initialized on;
    // the stream frees its memory when released.
    let stream: IStream =
        unsafe { CreateStreamOnHGlobal(Default::default(), true) }.map_err(|e| e.to_string())?;
    let read = stream.clone();
    let handler = CapturePreviewCompletedHandler::create(Box::new(move |result| {
        done(
            result
                .map_err(|e| e.to_string())
                .and_then(|()| read_stream(&read).map_err(|e| e.to_string())),
        );
        Ok(())
    }));
    // SAFETY: As above; the handler and stream are COM objects WebView2 keeps until it answers.
    unsafe {
        webview.CapturePreview(
            COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
            &stream,
            &handler,
        )
    }
    .map_err(|e| e.to_string())
}

/// The whole of `stream` from its start, or an error when it is empty or over
/// [`MAX_PNG_BYTES`], cannot be allocated, or is read short.
fn read_stream(stream: &IStream) -> windows::core::Result<Vec<u8>> {
    use windows::Win32::Foundation::{E_FAIL, E_OUTOFMEMORY};
    // SAFETY: COM calls on a live stream; `out` has `len` bytes of room, `len` fits the u32 the
    // call takes (checked), and `read` is written.
    unsafe {
        let mut stat = Default::default();
        stream.Stat(&mut stat, STATFLAG_NONAME)?;
        if stat.cbSize == 0 || stat.cbSize > MAX_PNG_BYTES {
            return Err(E_FAIL.into());
        }
        let len = stat.cbSize as usize;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut out = Vec::new();
        out.try_reserve_exact(len)
            .map_err(|_| windows::core::Error::from(E_OUTOFMEMORY))?;
        out.resize(len, 0u8);
        let mut read = 0u32;
        stream
            .Read(out.as_mut_ptr().cast(), len as u32, Some(&mut read))
            .ok()?;
        if read as usize != len {
            return Err(E_FAIL.into());
        }
        Ok(out)
    }
}

/// The WebView2 controller's bounds inside wry's container: width and height.
pub(super) fn controller_size(webview: &wry::WebView) -> Option<(i32, i32)> {
    use wry::WebViewExtWindows;
    let mut rect = windows::Win32::Foundation::RECT::default();
    // SAFETY: A COM query on the controller's own thread that writes one RECT.
    unsafe { webview.controller().Bounds(&mut rect) }.ok()?;
    Some((rect.right - rect.left, rect.bottom - rect.top))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_capture_over_the_cap_or_with_a_bad_side_is_refused() {
        assert_eq!(dib_len(2, 3), Some(24));
        assert!(dib_len(7680, 4320).is_some());
        assert_eq!(dib_len(0, 5), None);
        assert_eq!(dib_len(-4, 5), None);
        assert_eq!(dib_len(i32::MAX, i32::MAX), None);
        assert_eq!(dib_len(1 << 20, 1 << 20), None);
    }

    #[test]
    fn a_stream_is_read_whole_and_an_empty_one_is_an_error() {
        use windows::Win32::System::Com::IStream;
        // SAFETY: a stream on a fresh movable block, written and read on this thread.
        unsafe {
            let stream: IStream = CreateStreamOnHGlobal(Default::default(), true).unwrap();
            assert!(read_stream(&stream).is_err(), "empty");
            stream.Write(b"abc".as_ptr().cast(), 3, None).ok().unwrap();
            assert_eq!(read_stream(&stream).unwrap(), b"abc");
        }
    }
}
