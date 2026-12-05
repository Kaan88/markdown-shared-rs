//! Windows test allocator that looks for a synthetic key in released byte buffers.
//! ReadProcessMemory observes physical bytes, including spare capacity that Rust code
//! may not read as initialized. Only the current test thread opts in.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ffi::c_void;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

#[link(name = "kernel32")]
// SAFETY: this is the Win32 declaration of ReadProcessMemory.
unsafe extern "system" {
    fn ReadProcessMemory(
        process: *mut c_void,
        address: *const c_void,
        buffer: *mut c_void,
        size: usize,
        read: *mut usize,
    ) -> i32;
}

struct Allocator;

#[global_allocator]
static ALLOCATOR: Allocator = Allocator;

// SAFETY: every allocation uses System. In audit mode realloc implements the same
// contract using a new allocation and copies the bytes before releasing the old one.
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller supplied a valid allocation layout.
        unsafe {
            if watching(layout) {
                System.alloc_zeroed(layout)
            } else {
                System.alloc(layout)
            }
        }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller supplied a valid allocation layout.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        observe_release(ptr, layout);
        // SAFETY: ptr and layout are the original System allocation.
        unsafe { System.dealloc(ptr, layout) };
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if !watching(layout) {
            // SAFETY: this forwards the caller's valid System reallocation request.
            return unsafe { System.realloc(ptr, layout, new_size) };
        }
        // SAFETY: realloc requires a valid new size for the original alignment.
        let new_layout = unsafe { Layout::from_size_align_unchecked(new_size, layout.align()) };
        // SAFETY: new_layout is nonempty and valid.
        let next = unsafe { System.alloc_zeroed(new_layout) };
        if !next.is_null() {
            // SAFETY: the buffers are disjoint and both contain at least this many bytes.
            // Copying as MaybeUninit preserves any uninitialized padding in the old block.
            unsafe {
                ptr.cast::<std::mem::MaybeUninit<u8>>()
                    .copy_to_nonoverlapping(next.cast(), layout.size().min(new_size));
                self.dealloc(ptr, layout);
            }
        }
        next
    }
}

const CHUNK: usize = 256;

#[derive(Clone, Copy)]
struct Watch {
    key: &'static [u8],
    matches: usize,
    unreadable: usize,
}

thread_local! {
    static ACTIVE: Cell<Option<Watch>> = const { Cell::new(None) };
}

fn watching(layout: Layout) -> bool {
    layout.align() == 1
        && ACTIVE
            .try_with(|active| active.get().is_some())
            .unwrap_or(false)
}

fn observe_release(ptr: *mut u8, layout: Layout) {
    if layout.align() != 1 {
        return;
    }
    let _ = ACTIVE.try_with(|active| {
        let Some(mut watch) = active.get() else {
            return;
        };
        let mut start = 0;
        let mut bytes = [0; CHUNK];
        while layout.size() - start >= watch.key.len() {
            let len = (layout.size() - start).min(CHUNK);
            let mut read = 0;
            // SAFETY: the current process still owns `ptr`, and this read stays inside the
            // allocation. `bytes` and `read` are valid writable destinations for the call.
            let ok = unsafe {
                ReadProcessMemory(
                    GetCurrentProcess(),
                    ptr.add(start).cast(),
                    bytes.as_mut_ptr().cast(),
                    len,
                    &mut read,
                )
            };
            if ok == 0 || read != len {
                watch.unreadable += 1;
                break;
            }
            if bytes[..len]
                .windows(watch.key.len())
                .any(|window| window == watch.key)
            {
                watch.matches += 1;
                break;
            }
            start += len - watch.key.len() + 1;
        }
        active.set(Some(watch));
    });
}

pub(crate) fn releases_containing<R>(key: &'static str, action: impl FnOnce() -> R) -> (R, usize) {
    assert!(!key.is_empty() && key.len() <= CHUNK);
    assert!(ACTIVE.get().is_none());
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            ACTIVE.set(None);
        }
    }
    ACTIVE.set(Some(Watch {
        key: key.as_bytes(),
        matches: 0,
        unreadable: 0,
    }));
    let reset = Reset;
    let result = action();
    let watch = ACTIVE.get().unwrap();
    drop(reset);
    assert_eq!(watch.unreadable, 0);
    (result, watch.matches)
}

#[test]
fn the_allocator_detects_an_unwiped_string_and_ignores_a_wiped_one() {
    const KEY: &str = "TK26: sample allocator sentinel";
    let plain = KEY.to_owned();
    let mut wiped = KEY.to_owned();
    assert_eq!(releases_containing(KEY, || drop(plain)).1, 1);
    assert_eq!(
        releases_containing(KEY, || {
            super::wipe_string(&mut wiped);
            drop(wiped);
        })
        .1,
        0
    );
}
