//! Windows volume enumeration, probing and change notifications.
//!
//! - [`enumerate_fast`] calls `GetLogicalDrives` and `GetDriveTypeW` only (no blocking I/O).
//! - [`probe_volume`] and [`probe_path`] run on worker threads with `SetThreadErrorMode`
//!   suppressing modal media dialogs, querying `WNetGetConnectionW`,
//!   `GetVolumeNameForVolumeMountPointW`, `GetVolumeInformationW`, `GetDiskFreeSpaceExW` and
//!   `GetVolumePathNameW`.
//! - [`Watcher`] creates a hidden top-level Win32 message window on its own STA thread to hear
//!   `WM_DEVICECHANGE` (`DBT_DEVICEARRIVAL`, `DBT_DEVICEREMOVECOMPLETE`, `DBT_DEVNODES_CHANGED`)
//!   and `SHChangeNotifyRegister` drive/media/network/free-space notifications.

use std::cell::Cell;
use std::ffi::OsString;
use std::io;
use std::mem::size_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::sync::Condvar;
use std::sync::{Arc, Mutex};
use std::thread;

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_CLASS_ALREADY_EXISTS, ERROR_CONNECTION_UNAVAIL, ERROR_MORE_DATA, HANDLE,
    HWND, LPARAM, LRESULT, MAX_PATH, NO_ERROR, WAIT_OBJECT_0, WPARAM,
};
use windows_sys::Win32::NetworkManagement::WNet::WNetGetConnectionW;
use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
    GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
};
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::System::Diagnostics::Debug::{
    SEM_FAILCRITICALERRORS, SEM_NOOPENFILEERRORBOX, SetThreadErrorMode,
};
use windows_sys::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent};
use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
use windows_sys::Win32::UI::Shell::{
    CSIDL_DRIVES, ILFree, SHCNE_DRIVEADD, SHCNE_DRIVEADDGUI, SHCNE_DRIVEREMOVED, SHCNE_FREESPACE,
    SHCNE_MEDIAINSERTED, SHCNE_MEDIAREMOVED, SHCNE_NETSHARE, SHCNE_NETUNSHARE,
    SHCNRF_InterruptLevel, SHCNRF_NewDelivery, SHCNRF_ShellLevel, SHChangeNotification_Lock,
    SHChangeNotification_Unlock, SHChangeNotifyDeregister, SHChangeNotifyEntry,
    SHChangeNotifyRegister, SHGetPathFromIDListW, SHGetSpecialFolderLocation,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CreateWindowExW, DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE,
    DBT_DEVNODES_CHANGED, DBT_DEVTYP_VOLUME, DBTF_MEDIA, DBTF_NET, DEV_BROADCAST_HDR,
    DEV_BROADCAST_VOLUME, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA,
    GetClassInfoExW, GetWindowLongPtrW, IsWindow, MSG, MsgWaitForMultipleObjects, PM_REMOVE,
    PeekMessageW, PostMessageW, PostQuitMessage, QS_ALLINPUT, RegisterClassW, SetWindowLongPtrW,
    TranslateMessage, WM_APP, WM_DESTROY, WM_DEVICECHANGE, WM_NCCREATE, WM_QUIT, WNDCLASSEXW,
    WNDCLASSW, WS_OVERLAPPED,
};

use super::worker::{leading_drive_letter, unc_share_root};
use super::{
    EventInbox, Kind, ProbeStatus, Space, Volume, VolumeEvent, decode_drive_mask, drive_letter_of,
    windows_drive_root,
};

// `GetDriveTypeW` return values from the Windows SDK.
const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;
const DRIVE_CDROM: u32 = 5;
const DRIVE_RAMDISK: u32 = 6;

/// Shell change notification window message delivered by `SHChangeNotifyRegister`.
const WM_SHNOTIFY: u32 = WM_APP + 1;
/// Posted by `Watcher::drop` to close the hidden message window cleanly.
const WM_QUIT_WATCH: u32 = WM_APP + 2;

fn wide_str(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn wide_path(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn from_wide_nul(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn path_from_wide_nul(buf: &[u16]) -> PathBuf {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    PathBuf::from(OsString::from_wide(&buf[..end]))
}

fn drive_kind(drive_type: u32) -> Kind {
    match drive_type {
        DRIVE_FIXED => Kind::Fixed,
        DRIVE_REMOVABLE => Kind::Removable,
        DRIVE_REMOTE => Kind::Network,
        DRIVE_CDROM => Kind::Optical,
        DRIVE_RAMDISK => Kind::RamDisk,
        _ => Kind::Unknown,
    }
}

fn drive_type_of(root_wide: &[u16]) -> Kind {
    // SAFETY: `root_wide` is NUL-terminated UTF-16 and live for the duration of the call.
    drive_kind(unsafe { GetDriveTypeW(root_wide.as_ptr()) })
}

/// Suppresses modal critical-error popups ("Insert a disk into drive D:") on the current worker
/// thread and restores the previous thread error mode on drop.
struct ErrorModeGuard {
    old: u32,
    active: bool,
}

impl ErrorModeGuard {
    fn suppress() -> ErrorModeGuard {
        let mut old: u32 = 0;
        // SAFETY: `old` is valid writable storage for one `u32`.
        let ok = unsafe {
            SetThreadErrorMode(SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX, &mut old)
        };
        ErrorModeGuard {
            old,
            active: ok != 0,
        }
    }
}

impl Drop for ErrorModeGuard {
    fn drop(&mut self) {
        if self.active {
            // SAFETY: restores the mode returned by `SetThreadErrorMode` on this same thread.
            unsafe {
                SetThreadErrorMode(self.old, std::ptr::null_mut());
            }
        }
    }
}

/// Fast, non-blocking drive enumeration using `GetLogicalDrives` and `GetDriveTypeW`.
pub(crate) fn enumerate_fast() -> Vec<Volume> {
    // SAFETY: `GetLogicalDrives` takes no arguments and returns a 26-bit drive bitmask.
    let mask = unsafe { GetLogicalDrives() };
    decode_drive_mask(mask)
        .into_iter()
        .filter_map(|letter| {
            let root = windows_drive_root(letter)?;
            let root_wide = [letter as u16, b':' as u16, b'\\' as u16, 0];
            let kind = drive_type_of(&root_wide);
            Some(Volume::fast(root, kind))
        })
        .collect()
}

/// Queries the remote UNC target of a Windows drive letter (`"Z:"`) through `WNetGetConnectionW`.
/// Returns `Some("\\server\share")` for active and remembered (`ERROR_CONNECTION_UNAVAIL`)
/// mappings.
fn wnet_connection(letter: char) -> Option<String> {
    let local = [letter.to_ascii_uppercase() as u16, b':' as u16, 0];
    let mut len: u32 = 512;
    let mut buf = vec![0u16; len as usize];
    // SAFETY: `local` is NUL-terminated UTF-16; `buf` has capacity `len` UTF-16 code units.
    let mut ret = unsafe { WNetGetConnectionW(local.as_ptr(), buf.as_mut_ptr(), &mut len) };
    if ret == ERROR_MORE_DATA && len > 0 && len <= 32_768 {
        buf.resize(len as usize, 0);
        // SAFETY: `buf` was resized to the required `len` UTF-16 code units.
        ret = unsafe { WNetGetConnectionW(local.as_ptr(), buf.as_mut_ptr(), &mut len) };
    }
    if ret == NO_ERROR || ret == ERROR_CONNECTION_UNAVAIL {
        let target = from_wide_nul(&buf);
        if !target.trim().is_empty() {
            return Some(target);
        }
    }
    None
}

/// Queries `GetVolumeNameForVolumeMountPointW` for `root_wide` (which must end with a backslash).
fn volume_guid(root_wide: &[u16]) -> Option<String> {
    let mut buf = [0u16; 128];
    // SAFETY: `root_wide` is NUL-terminated UTF-16 and `buf` holds 128 UTF-16 units.
    let ok = unsafe {
        GetVolumeNameForVolumeMountPointW(root_wide.as_ptr(), buf.as_mut_ptr(), buf.len() as u32)
    };
    if ok == 0 {
        return None;
    }
    let guid = from_wide_nul(&buf);
    (!guid.trim().is_empty()).then_some(guid)
}

/// Queries volume label and file system name via `GetVolumeInformationW`.
fn volume_information(root_wide: &[u16]) -> Option<(Option<String>, Option<String>)> {
    let mut label = [0u16; MAX_PATH as usize + 1];
    let mut fs_name = [0u16; MAX_PATH as usize + 1];
    // SAFETY: `root_wide` is NUL-terminated UTF-16; both output buffers have their exact lengths.
    let ok = unsafe {
        GetVolumeInformationW(
            root_wide.as_ptr(),
            label.as_mut_ptr(),
            label.len() as u32,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            fs_name.as_mut_ptr(),
            fs_name.len() as u32,
        )
    };
    if ok == 0 {
        return None;
    }
    let label = from_wide_nul(&label);
    let fs_name = from_wide_nul(&fs_name);
    Some((
        (!label.is_empty()).then_some(label),
        (!fs_name.is_empty()).then_some(fs_name),
    ))
}

/// Queries free and total bytes via `GetDiskFreeSpaceExW`.
fn disk_space(path_wide: &[u16]) -> Option<Space> {
    let mut available: u64 = 0;
    let mut total: u64 = 0;
    let mut free: u64 = 0;
    // SAFETY: `path_wide` is NUL-terminated UTF-16; all three out-pointers are valid locals.
    let ok =
        unsafe { GetDiskFreeSpaceExW(path_wide.as_ptr(), &mut available, &mut total, &mut free) };
    if ok == 0 {
        return None;
    }
    Some(Space {
        total,
        available,
        free,
    })
}

/// Ensures a Windows volume root path ends with a backslash, as required by
/// `GetVolumeNameForVolumeMountPointW` and `GetVolumeInformationW`.
fn ensure_trailing_backslash(path: &Path) -> PathBuf {
    let mut units: Vec<u16> = path.as_os_str().encode_wide().collect();
    if units.last().copied() != Some(b'\\' as u16) && units.last().copied() != Some(b'/' as u16) {
        units.push(b'\\' as u16);
    }
    PathBuf::from(OsString::from_wide(&units))
}

/// Probes a single volume's slow metadata on a worker thread, replacing all cached identity and
/// metadata fields with fresh results (absent values are cleared).
pub(crate) fn probe_volume(mut vol: Volume) -> Volume {
    let _guard = ErrorModeGuard::suppress();
    let root = ensure_trailing_backslash(&vol.root);
    let root_wide = wide_path(&root);

    let detected_kind = drive_type_of(&root_wide);
    let mut fresh_kind = if detected_kind != Kind::Unknown {
        detected_kind
    } else {
        vol.kind
    };
    let letter = drive_letter_of(&root).or(vol.letter);

    // Query mapped network target (classifies mapped drives as remote; absent clears stale UNC).
    let fresh_remote = if let Some(ch) = letter {
        wnet_connection(ch)
    } else {
        unc_share_root(&root)
    };
    if fresh_remote.is_some() {
        fresh_kind = Kind::Network;
    }

    // Query volume GUID path (succeeds on local volumes/mount points; absent clears stale GUID).
    let fresh_guid = volume_guid(&root_wide);

    let info = volume_information(&root_wide);
    let space = disk_space(&root_wide);

    vol.letter = letter;
    vol.kind = fresh_kind;
    vol.remote_target = fresh_remote;
    vol.guid = fresh_guid;
    vol.identity_confirmed = vol.guid.is_some() || vol.remote_target.is_some();
    vol.label = info.as_ref().and_then(|(label, _)| label.clone());
    vol.file_system = info.as_ref().and_then(|(_, fs_name)| fs_name.clone());
    vol.space = space;
    vol.status = if info.is_some() || space.is_some() {
        ProbeStatus::Ready
    } else {
        ProbeStatus::Unavailable
    };
    vol
}

/// Resolves the volume mount point containing `path` through `GetVolumePathNameW`.
fn volume_path_name(path: &Path) -> Option<PathBuf> {
    let path_wide = wide_path(path);
    let initial = path_wide.len().max(MAX_PATH as usize + 1).min(32_768);
    let mut buf = vec![0u16; initial];
    // SAFETY: `path_wide` is NUL-terminated UTF-16 and `buf` has `buf.len()` writable UTF-16 units.
    let ok = unsafe { GetVolumePathNameW(path_wide.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
    if ok != 0 {
        let root = path_from_wide_nul(&buf);
        if !root.as_os_str().is_empty() {
            return Some(root);
        }
    }
    None
}

/// Probes the volume containing an arbitrary file or folder `path` on a worker thread.
pub(crate) fn probe_path(path: &Path) -> Volume {
    let _guard = ErrorModeGuard::suppress();

    let resolved_root = volume_path_name(path)
        .or_else(|| {
            // Walk up to an existing ancestor if `path` itself does not exist yet.
            let mut cur = path.parent();
            while let Some(parent) = cur {
                if let Some(root) = volume_path_name(parent) {
                    return Some(root);
                }
                cur = parent.parent();
            }
            None
        })
        .or_else(|| unc_share_root(path).map(|u| PathBuf::from(format!("{u}\\"))))
        .or_else(|| leading_drive_letter(path).and_then(windows_drive_root));

    let Some(root) = resolved_root else {
        return Volume {
            root: path.to_path_buf(),
            letter: None,
            kind: Kind::Unknown,
            label: None,
            file_system: None,
            space: None,
            guid: None,
            remote_target: None,
            identity_confirmed: false,
            status: ProbeStatus::Unavailable,
        };
    };

    let root = ensure_trailing_backslash(&root);
    let root_wide = wide_path(&root);
    let kind = if unc_share_root(&root).is_some() {
        Kind::Network
    } else {
        drive_type_of(&root_wide)
    };

    let mut vol = probe_volume(Volume::fast(root.clone(), kind));

    // Query `GetDiskFreeSpaceExW` on `path` itself (or its parent if it is a file) so NTFS
    // directory mount points and per-folder quotas are reflected accurately.
    let space_target = if path.is_dir() {
        Some(path)
    } else {
        path.parent().filter(|p| !p.as_os_str().is_empty())
    };
    if let Some(target) = space_target {
        let target_wide = wide_path(target);
        if let Some(sp) = disk_space(&target_wide) {
            vol.space = Some(sp);
            vol.status = ProbeStatus::Ready;
        }
    }

    vol
}

// -----------------------------------------------------------------------------------------------
// Hidden-window change watcher (`WM_DEVICECHANGE` + `SHChangeNotifyRegister`)
// -----------------------------------------------------------------------------------------------

struct WindowState {
    inbox: Arc<EventInbox>,
    sh_notify_id: Cell<u32>,
    last_drive_mask: Cell<u32>,
}

/// Registers the hidden watcher window class once per copy of this module in the process.
fn register_class() -> io::Result<u16> {
    static CLASS: Mutex<u16> = Mutex::new(0);
    let mut atom = CLASS.lock().unwrap_or_else(|e| e.into_inner());
    if *atom != 0 {
        return Ok(*atom);
    }
    let name = wide_str(&format!(
        "mdshared-volumes-watch-{:x}",
        wnd_proc as *const () as usize
    ));
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        lpszClassName: name.as_ptr(),
        // SAFETY: an all-zero `WNDCLASSW` is valid for unset fields.
        ..unsafe { std::mem::zeroed() }
    };
    // SAFETY: `wc` and `name` remain alive for the duration of `RegisterClassW`.
    let made = unsafe { RegisterClassW(&wc) };
    if made != 0 {
        *atom = made;
        return Ok(made);
    }
    let err = io::Error::last_os_error();
    if err.raw_os_error() != Some(ERROR_CLASS_ALREADY_EXISTS as i32) {
        return Err(err);
    }
    // SAFETY: `WNDCLASSEXW` is zero-initialized with `cbSize` set; `name` is NUL-terminated.
    let (found, info) = unsafe {
        let mut info: WNDCLASSEXW = std::mem::zeroed();
        info.cbSize = size_of::<WNDCLASSEXW>() as u32;
        (
            GetClassInfoExW(std::ptr::null_mut(), name.as_ptr(), &mut info),
            info,
        )
    };
    let ours =
        info.lpfnWndProc.map(|p| p as *const () as usize) == Some(wnd_proc as *const () as usize);
    if found == 0 || !ours {
        return Err(io::Error::other(
            "the volumes watcher window class is owned by another procedure",
        ));
    }
    *atom = found as u16;
    Ok(*atom)
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        // SAFETY: for `WM_NCCREATE`, `lparam` points to the `CREATESTRUCTW` passed to
        // `CreateWindowExW`, whose `lpCreateParams` is our `Box::into_raw(WindowState)`.
        let cs = unsafe { &*(lparam as *const CREATESTRUCTW) };
        if !cs.lpCreateParams.is_null() {
            // SAFETY: associates the window with its `WindowState` pointer.
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize) };
        }
        // SAFETY: forwards `WM_NCCREATE` to `DefWindowProcW`.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    // SAFETY: reads the pointer stored during `WM_NCCREATE` (zero before creation or after destroy).
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WindowState };
    if ptr.is_null() {
        // SAFETY: default handling when no state is attached.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `ptr` lives until after the message loop exits on this thread, and is cleared in
    // `WM_DESTROY` before the loop terminates.
    let state = unsafe { &*ptr };

    let handled = catch_unwind(AssertUnwindSafe(|| match msg {
        WM_DEVICECHANGE => {
            handle_device_change(state, wparam, lparam);
            true
        }
        WM_SHNOTIFY => {
            handle_sh_notify(state, wparam, lparam);
            true
        }
        WM_QUIT_WATCH => {
            // The owning thread performs all teardown after `GetMessageW` returns, under the
            // handle lock, so `DestroyWindow` is never raced with `Drop`.
            // SAFETY: ends the message loop on this thread.
            unsafe { PostQuitMessage(0) };
            true
        }
        WM_DESTROY => {
            deregister_shell_notify(state);
            // SAFETY: detaches `WindowState` and ends the message loop on this thread if the
            // window was destroyed externally (for example, during session shutdown).
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                PostQuitMessage(0);
            }
            true
        }
        _ => false,
    }));

    match handled {
        Ok(true) => 1,
        Ok(false) | Err(_) => {
            // SAFETY: forwards unhandled messages to `DefWindowProcW`.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

fn deregister_shell_notify(state: &WindowState) {
    let id = state.sh_notify_id.replace(0);
    if id != 0 {
        // SAFETY: `id` is a live registration handle returned by `SHChangeNotifyRegister`.
        unsafe { SHChangeNotifyDeregister(id) };
    }
}

fn handle_device_change(state: &WindowState, wparam: WPARAM, lparam: LPARAM) {
    let event = wparam as u32;
    match event {
        DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE => {
            let arrived = event == DBT_DEVICEARRIVAL;
            if lparam != 0 {
                // SAFETY: for `DBT_DEVICEARRIVAL` / `DBT_DEVICEREMOVECOMPLETE`, a non-null
                // `lparam` points to a `DEV_BROADCAST_HDR`.
                let hdr = unsafe { &*(lparam as *const DEV_BROADCAST_HDR) };
                if hdr.dbch_devicetype == DBT_DEVTYP_VOLUME
                    && (hdr.dbch_size as usize) >= size_of::<DEV_BROADCAST_VOLUME>()
                {
                    // SAFETY: `dbch_devicetype == DBT_DEVTYP_VOLUME` and `dbch_size` covers
                    // `DEV_BROADCAST_VOLUME`.
                    let vol = unsafe { &*(lparam as *const DEV_BROADCAST_VOLUME) };
                    let media = (vol.dbcv_flags & DBTF_MEDIA) != 0;
                    let network = (vol.dbcv_flags & DBTF_NET) != 0;
                    // SAFETY: `GetLogicalDrives` takes no arguments; update cached mask only
                    // after we know we are handling the explicit volume broadcast.
                    state.last_drive_mask.set(unsafe { GetLogicalDrives() });
                    let letters = decode_drive_mask(vol.dbcv_unitmask);
                    if letters.is_empty() {
                        push_arrival_or_removal(&state.inbox, arrived, None, media, network);
                    } else {
                        for letter in letters {
                            let root = windows_drive_root(letter);
                            push_arrival_or_removal(&state.inbox, arrived, root, media, network);
                        }
                    }
                    return;
                }
            }
            // Non-volume arrival/removal or null lparam: diff against the previous drive mask
            // BEFORE storing the new mask so arrivals/removals are never lost.
            emit_drive_mask_diff(state);
        }
        DBT_DEVNODES_CHANGED => {
            // Fires for any PnP device (mice, USB hubs, etc.). Only emit events if the logical
            // drive bitmask actually changed, catching virtual/mapped drives without spam.
            emit_drive_mask_diff(state);
        }
        _ => {}
    }
}

/// Computes `(added, removed)` drive letters between two Windows 26-bit logical drive bitmasks.
pub(crate) fn diff_drive_masks(prev_mask: u32, now_mask: u32) -> (Vec<char>, Vec<char>) {
    let added = decode_drive_mask(now_mask & !prev_mask);
    let removed = decode_drive_mask(prev_mask & !now_mask);
    (added, removed)
}

fn emit_drive_mask_diff(state: &WindowState) {
    // SAFETY: `GetLogicalDrives` takes no arguments.
    let now_mask = unsafe { GetLogicalDrives() };
    let prev_mask = state.last_drive_mask.get();
    emit_drive_mask_diff_with(&state.inbox, prev_mask, now_mask, |root| {
        let w = wide_path(root);
        drive_type_of(&w) == Kind::Network
    });
    state.last_drive_mask.set(now_mask);
}

pub(crate) fn emit_drive_mask_diff_with(
    inbox: &EventInbox,
    prev_mask: u32,
    now_mask: u32,
    is_network: impl Fn(&Path) -> bool,
) {
    let (added, removed) = diff_drive_masks(prev_mask, now_mask);
    for letter in added {
        let root = windows_drive_root(letter);
        let network = root.as_deref().is_some_and(&is_network);
        inbox.push(VolumeEvent::Arrived {
            root,
            media: false,
            network,
        });
    }
    for letter in removed {
        inbox.push(VolumeEvent::Removed {
            root: windows_drive_root(letter),
            media: false,
            network: false,
        });
    }
}

fn push_arrival_or_removal(
    inbox: &EventInbox,
    arrived: bool,
    root: Option<PathBuf>,
    media: bool,
    network: bool,
) {
    if arrived {
        inbox.push(VolumeEvent::Arrived {
            root,
            media,
            network,
        });
    } else {
        inbox.push(VolumeEvent::Removed {
            root,
            media,
            network,
        });
    }
}

fn handle_sh_notify(state: &WindowState, wparam: WPARAM, lparam: LPARAM) {
    let mut ppidl: *mut *mut ITEMIDLIST = std::ptr::null_mut();
    let mut event_id: i32 = 0;
    // SAFETY: `SHCNRF_NewDelivery` passes the change-notification handle in `wparam` and the
    // sending process id in `lparam` to `SHChangeNotification_Lock`.
    let lock = unsafe {
        SHChangeNotification_Lock(wparam as HANDLE, lparam as u32, &mut ppidl, &mut event_id)
    };
    if lock.is_null() {
        return;
    }

    let path = if !ppidl.is_null() {
        // SAFETY: `SHChangeNotification_Lock` returned a valid array of up to two PIDL pointers.
        let pidl1 = unsafe { *ppidl };
        if !pidl1.is_null() {
            let mut buf = [0u16; MAX_PATH as usize + 1];
            // SAFETY: `pidl1` is valid while `lock` is held, and `buf` holds at least `MAX_PATH`
            // UTF-16 code units as required by `SHGetPathFromIDListW`.
            let ok = unsafe { SHGetPathFromIDListW(pidl1, buf.as_mut_ptr()) };
            if ok != 0 {
                let p = path_from_wide_nul(&buf);
                (!p.as_os_str().is_empty()).then_some(p)
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    // SAFETY: unlocks the handle returned by `SHChangeNotification_Lock`.
    unsafe { SHChangeNotification_Unlock(lock) };

    let ev = event_id as u32;
    if (ev & (SHCNE_DRIVEADD | SHCNE_DRIVEADDGUI)) != 0 {
        // SAFETY: updates cached mask after handling an explicit drive arrival.
        state.last_drive_mask.set(unsafe { GetLogicalDrives() });
        let network = path.as_deref().is_some_and(|p| {
            let w = wide_path(&ensure_trailing_backslash(p));
            drive_type_of(&w) == Kind::Network
        });
        state.inbox.push(VolumeEvent::Arrived {
            root: path,
            media: false,
            network,
        });
    } else if (ev & SHCNE_DRIVEREMOVED) != 0 {
        // SAFETY: updates cached mask after handling an explicit drive removal.
        state.last_drive_mask.set(unsafe { GetLogicalDrives() });
        state.inbox.push(VolumeEvent::Removed {
            root: path,
            media: false,
            network: false,
        });
    } else if (ev & SHCNE_MEDIAINSERTED) != 0 {
        state.inbox.push(VolumeEvent::Arrived {
            root: path,
            media: true,
            network: false,
        });
    } else if (ev & SHCNE_MEDIAREMOVED) != 0 {
        state.inbox.push(VolumeEvent::Removed {
            root: path,
            media: true,
            network: false,
        });
    } else if (ev & SHCNE_NETSHARE) != 0 {
        // SAFETY: updates cached mask after handling a network share arrival.
        state.last_drive_mask.set(unsafe { GetLogicalDrives() });
        state.inbox.push(VolumeEvent::Arrived {
            root: path,
            media: false,
            network: true,
        });
    } else if (ev & SHCNE_NETUNSHARE) != 0 {
        // SAFETY: updates cached mask after handling a network share removal.
        state.last_drive_mask.set(unsafe { GetLogicalDrives() });
        state.inbox.push(VolumeEvent::Removed {
            root: path,
            media: false,
            network: true,
        });
    } else if (ev & SHCNE_FREESPACE) != 0 {
        state.inbox.push(VolumeEvent::Changed { root: path });
    }
}

fn register_shell_notify(hwnd: HWND) -> u32 {
    let mut drives_pidl: *mut ITEMIDLIST = std::ptr::null_mut();
    // SAFETY: `SHGetSpecialFolderLocation` allocates a PIDL for `CSIDL_DRIVES` ("This PC"),
    // which we free with `ILFree` below.
    let hr = unsafe {
        SHGetSpecialFolderLocation(std::ptr::null_mut(), CSIDL_DRIVES as i32, &mut drives_pidl)
    };
    let entry = if hr >= 0 && !drives_pidl.is_null() {
        SHChangeNotifyEntry {
            pidl: drives_pidl,
            fRecursive: 0,
        }
    } else {
        SHChangeNotifyEntry {
            pidl: std::ptr::null_mut(),
            fRecursive: 1,
        }
    };
    let events = (SHCNE_DRIVEADD
        | SHCNE_DRIVEADDGUI
        | SHCNE_DRIVEREMOVED
        | SHCNE_MEDIAINSERTED
        | SHCNE_MEDIAREMOVED
        | SHCNE_NETSHARE
        | SHCNE_NETUNSHARE
        | SHCNE_FREESPACE) as i32;
    let sources = SHCNRF_InterruptLevel | SHCNRF_ShellLevel | SHCNRF_NewDelivery;
    // SAFETY: `hwnd` is a valid window on this thread and `entry` lives for the call.
    let reg_id = unsafe { SHChangeNotifyRegister(hwnd, sources, events, WM_SHNOTIFY, 1, &entry) };
    if !drives_pidl.is_null() {
        // SAFETY: `drives_pidl` was allocated by `SHGetSpecialFolderLocation`.
        unsafe { ILFree(drives_pidl) };
    }
    reg_id
}

struct WindowHandle {
    hwnd: isize,
    closed: bool,
}

/// Manual-reset Win32 event shared between [`Watcher`] and its STA thread so shutdown wakes
/// `MsgWaitForMultipleObjects` directly and never depends on `PostMessageW` succeeding.
struct ShutdownEvent(HANDLE);

// SAFETY: a Win32 Event kernel object is thread-safe for `SetEvent` and
// `MsgWaitForMultipleObjects`, and `CloseHandle` runs only once when the last `Arc` drops.
unsafe impl Send for ShutdownEvent {}
// SAFETY: see above.
unsafe impl Sync for ShutdownEvent {}

impl ShutdownEvent {
    fn new() -> io::Result<Arc<ShutdownEvent>> {
        // SAFETY: creates an unnamed manual-reset, initially non-signaled event.
        let handle = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Arc::new(ShutdownEvent(handle)))
    }

    fn signal(&self) {
        // SAFETY: `self.0` is a live Event handle owned by `Arc<ShutdownEvent>`.
        unsafe {
            SetEvent(self.0);
        }
    }

    fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for ShutdownEvent {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` is owned exclusively by this `ShutdownEvent` (last `Arc` dropped).
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

#[cfg(test)]
struct ExitGuard(Arc<(Mutex<bool>, Condvar)>);

#[cfg(test)]
impl Drop for ExitGuard {
    fn drop(&mut self) {
        let mut done = self.0.0.lock().unwrap_or_else(|e| e.into_inner());
        *done = true;
        self.0.1.notify_all();
    }
}

pub(crate) struct Watcher {
    inbox: Arc<EventInbox>,
    handle: Arc<Mutex<WindowHandle>>,
    shutdown: Arc<ShutdownEvent>,
    #[cfg(test)]
    exited: Arc<(Mutex<bool>, Condvar)>,
}

impl Watcher {
    /// Spawns the hidden-window STA thread and returns immediately without blocking on Win32
    /// window creation or `SHChangeNotifyRegister` (which talks to Explorer). If background setup
    /// fails or the message loop exits unexpectedly, [`VolumeEvent::WatcherFailed`] is pushed and
    /// `wake` is called.
    pub(crate) fn start(wake: Box<dyn Fn() + Send + Sync>) -> io::Result<Watcher> {
        let shutdown = ShutdownEvent::new()?;
        let thread_shutdown = shutdown.clone();
        let inbox = EventInbox::new(wake);
        let thread_inbox = inbox.clone();
        let handle = Arc::new(Mutex::new(WindowHandle {
            hwnd: 0,
            closed: false,
        }));
        let thread_handle = handle.clone();
        #[cfg(test)]
        let exited = Arc::new((Mutex::new(false), Condvar::new()));
        #[cfg(test)]
        let thread_exited = exited.clone();

        thread::Builder::new()
            .name("mdshared-vol-watch".into())
            .spawn(move || {
                #[cfg(test)]
                let _exit_guard = ExitGuard(thread_exited);

                // SAFETY: initializes COM STA on this dedicated thread for Shell change
                // notifications; balanced with `CoUninitialize` on exit if succeeded.
                let com_hr =
                    unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) };
                let com_init = com_hr >= 0;

                let class = match register_class() {
                    Ok(atom) => atom,
                    Err(_) => {
                        thread_inbox.push(VolumeEvent::WatcherFailed);
                        if com_init {
                            // SAFETY: matches successful `CoInitializeEx` on this thread.
                            unsafe { CoUninitialize() };
                        }
                        return;
                    }
                };

                // SAFETY: `GetLogicalDrives` takes no arguments.
                let initial_mask = unsafe { GetLogicalDrives() };
                let state_ptr = Box::into_raw(Box::new(WindowState {
                    inbox: thread_inbox.clone(),
                    sh_notify_id: Cell::new(0),
                    last_drive_mask: Cell::new(initial_mask),
                }));
                let title = wide_str("");
                // SAFETY: hidden top-level `WS_OVERLAPPED` window (not `HWND_MESSAGE`) so it
                // receives `WM_DEVICECHANGE` broadcasts; `state_ptr` is freed after teardown.
                let hwnd = unsafe {
                    CreateWindowExW(
                        0,
                        class as usize as *const u16,
                        title.as_ptr(),
                        WS_OVERLAPPED,
                        0,
                        0,
                        0,
                        0,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        state_ptr.cast(),
                    )
                };
                if hwnd.is_null() {
                    // SAFETY: window creation failed, so nothing else holds `state_ptr`.
                    drop(unsafe { Box::from_raw(state_ptr) });
                    thread_inbox.push(VolumeEvent::WatcherFailed);
                    if com_init {
                        // SAFETY: matches successful `CoInitializeEx` on this thread.
                        unsafe { CoUninitialize() };
                    }
                    return;
                }

                // Publish `hwnd` unless the caller already dropped `Watcher` before window
                // creation finished.
                let already_closed = {
                    let mut h = thread_handle.lock().unwrap_or_else(|e| e.into_inner());
                    if h.closed {
                        true
                    } else {
                        h.hwnd = hwnd as isize;
                        false
                    }
                };

                if !already_closed {
                    // Best-effort shell registration; even if Explorer is absent, `WM_DEVICECHANGE`
                    // still works.
                    let sh_id = register_shell_notify(hwnd);
                    // SAFETY: `state_ptr` lives on this thread until after teardown below.
                    unsafe { (*state_ptr).sh_notify_id.set(sh_id) };

                    let closed_during_reg = thread_handle
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .closed;
                    if !closed_during_reg {
                        let event_handle = thread_shutdown.raw();
                        // Wait on BOTH the manual-reset shutdown event and window messages so
                        // shutdown never depends on `PostMessageW` succeeding.
                        loop {
                            // SAFETY: `event_handle` is owned by `thread_shutdown` for this loop.
                            let wait = unsafe {
                                MsgWaitForMultipleObjects(
                                    1,
                                    &event_handle,
                                    0,
                                    INFINITE,
                                    QS_ALLINPUT,
                                )
                            };
                            if wait == WAIT_OBJECT_0 {
                                break;
                            }
                            if wait != WAIT_OBJECT_0 + 1 {
                                // `WAIT_FAILED` or unexpected return: exit and report failure if
                                // not explicitly closed.
                                break;
                            }
                            let mut quit = false;
                            // SAFETY: drains all queued messages for this thread.
                            unsafe {
                                let mut msg: MSG = std::mem::zeroed();
                                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE)
                                    != 0
                                {
                                    if msg.message == WM_QUIT {
                                        quit = true;
                                        break;
                                    }
                                    TranslateMessage(&msg);
                                    DispatchMessageW(&msg);
                                }
                            }
                            if quit {
                                break;
                            }
                        }
                    }
                }

                // Single-owner teardown on EVERY exit path: clear `hwnd` under `thread_handle`
                // BEFORE destroying the window so `Drop` can never post to a destroyed or
                // recycled `HWND`.
                let was_closed = {
                    let mut h = thread_handle.lock().unwrap_or_else(|e| e.into_inner());
                    h.hwnd = 0;
                    h.closed
                };

                // SAFETY: called on the creating thread after `hwnd` was unpublished above;
                // deregisters shell notifications, detaches `GWLP_USERDATA`, destroys the window
                // if still alive, and frees `state_ptr` once no further messages can arrive.
                unsafe {
                    deregister_shell_notify(&*state_ptr);
                    if IsWindow(hwnd) != 0 {
                        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                        DestroyWindow(hwnd);
                    }
                    drop(Box::from_raw(state_ptr));
                    if com_init {
                        CoUninitialize();
                    }
                }

                if !was_closed {
                    thread_inbox.push(VolumeEvent::WatcherFailed);
                }
            })?;

        Ok(Watcher {
            inbox,
            handle,
            shutdown,
            #[cfg(test)]
            exited,
        })
    }

    pub(crate) fn take(&self) -> Vec<VolumeEvent> {
        self.inbox.take()
    }

    #[cfg(test)]
    pub(crate) fn exit_signal(&self) -> Arc<(Mutex<bool>, Condvar)> {
        self.exited.clone()
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.inbox.close();
        let mut h = self.handle.lock().unwrap_or_else(|e| e.into_inner());
        h.closed = true;
        // Signal the manual-reset shutdown event first so `MsgWaitForMultipleObjects` always
        // wakes even if `PostMessageW` fails or the message queue is full.
        self.shutdown.signal();
        if h.hwnd != 0 {
            // SAFETY: `h.hwnd` is guaranteed alive while we hold `self.handle`, because the
            // owning thread acquires `self.handle` and clears `h.hwnd = 0` before calling
            // `DestroyWindow`. Kept as an extra nudge alongside `self.shutdown.signal()`.
            unsafe {
                PostMessageW(h.hwnd as HWND, WM_QUIT_WATCH, 0, 0);
            }
        }
    }
}
