//! `ITaskbarList3` by hand: windows-sys has the functions but not COM interfaces, so the one
//! method used is called through the object's table of functions.

use std::ffi::c_void;
use std::io;

use mdshared_text::image::Image;
use windows_sys::Win32::Foundation::{HWND, RPC_E_CHANGED_MODE};
use windows_sys::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetSystemMetrics, HICON, SM_CXSMICON,
};
use windows_sys::core::{GUID, HRESULT};

const CLSID_TASKBAR_LIST: GUID = GUID::from_u128(0x56FDF344_FD6D_11D0_958A_006097C9A090);
const IID_ITASKBAR_LIST3: GUID = GUID::from_u128(0xEA1AFB91_9E28_4B86_90E9_9E9F8A5EEFAF);

/// The start of `ITaskbarList3`'s table, in the order of ShObjIdl_core.h: IUnknown's three,
/// ITaskbarList's five, ITaskbarList2's one, then ITaskbarList3's up to `SetOverlayIcon`.
#[repr(C)]
struct Vtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    hr_init: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    _list: [usize; 4],
    _list2: [usize; 1],
    _list3: [usize; 9],
    set_overlay_icon: unsafe extern "system" fn(*mut c_void, HWND, HICON, *const u16) -> HRESULT,
}

pub(super) struct TaskbarList {
    this: *mut c_void,
    /// Whether this made COM ready on the thread and so undoes it when dropped.
    uninit: bool,
}

/// The side of a small icon, the overlay's size, in pixels.
pub(super) fn small_icon_px() -> u32 {
    // SAFETY: a plain metric.
    unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 256) as u32
}

fn check(hr: HRESULT) -> io::Result<()> {
    if hr < 0 {
        Err(io::Error::from_raw_os_error(hr))
    } else {
        Ok(())
    }
}

impl TaskbarList {
    pub(super) fn new() -> io::Result<TaskbarList> {
        // SAFETY: COM is made ready on this thread; a thread already in another apartment
        // (RPC_E_CHANGED_MODE) can still make the object, and then nothing is undone.
        let hr = unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) };
        let uninit = hr >= 0;
        if hr < 0 && hr != RPC_E_CHANGED_MODE {
            return Err(io::Error::from_raw_os_error(hr));
        }
        let mut this: *mut c_void = std::ptr::null_mut();
        // SAFETY: the GUIDs are the shell's; `this` receives an interface pointer or stays null.
        let hr = unsafe {
            CoCreateInstance(
                &CLSID_TASKBAR_LIST,
                std::ptr::null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_ITASKBAR_LIST3,
                &mut this,
            )
        };
        let list = TaskbarList { this, uninit };
        check(hr)?;
        if list.this.is_null() {
            return Err(io::Error::other("the taskbar list was not made"));
        }
        // SAFETY: a live ITaskbarList3; HrInit is called once before the other methods.
        check(unsafe { (list.vtbl().hr_init)(list.this) })?;
        Ok(list)
    }

    fn vtbl(&self) -> &Vtbl {
        // SAFETY: a COM object starts with a pointer to its table, which lives as long as it.
        unsafe { &**self.this.cast::<*const Vtbl>() }
    }

    pub(super) fn set_overlay(
        &mut self,
        hwnd: HWND,
        icon: Option<&Image>,
        label: &str,
    ) -> io::Result<()> {
        let handle = match icon {
            Some(image) => {
                let h = crate::tray::win::hicon(image);
                if h.is_null() {
                    return Err(io::Error::other("the overlay icon could not be made"));
                }
                h
            }
            None => std::ptr::null_mut(),
        };
        let wide: Vec<u16> = label
            .encode_utf16()
            .filter(|&c| c != 0)
            .chain(Some(0))
            .collect();
        // SAFETY: a live ITaskbarList3; the shell copies the icon, so it is destroyed after.
        let hr = unsafe { (self.vtbl().set_overlay_icon)(self.this, hwnd, handle, wide.as_ptr()) };
        if !handle.is_null() {
            // SAFETY: made above and not used again.
            unsafe { DestroyIcon(handle) };
        }
        check(hr)
    }
}

impl Drop for TaskbarList {
    fn drop(&mut self) {
        if !self.this.is_null() {
            // SAFETY: the reference CoCreateInstance gave, released once.
            unsafe { (self.vtbl().release)(self.this) };
        }
        if self.uninit {
            // SAFETY: pairs the CoInitializeEx in `new` that succeeded, on the same thread
            // (`Overlay` is not Send).
            unsafe { CoUninitialize() };
        }
    }
}
