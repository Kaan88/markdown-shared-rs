//! Overwrites owned heap buffers before releasing secret text. The volatile writes
//! survive optimization even when the allocator is the next user of the storage.
//! This does not cover copies made by the system, a caller or a dependency.

#[cfg(all(test, windows))]
#[path = "secret_memory/allocator.rs"]
pub(crate) mod allocator;

/// Replaces a validated range in an allocation with enough room for the result.
/// All movement stays in that allocation. On a shrink the vacated tail is erased.
pub(crate) fn replace_in_place(text: &mut String, a: usize, b: usize, inserted: &str) {
    assert!(a <= b && text.is_char_boundary(a) && text.is_char_boundary(b));
    let old_len = text.len();
    let suffix = a + inserted.len();
    let new_len = suffix + (old_len - b);
    assert!(new_len <= text.capacity());

    // SAFETY: both ends cut at char boundaries. We move complete UTF-8 sequences and
    // copy valid UTF-8. Every range below is within the initialized length when used.
    let bytes = unsafe { text.as_mut_vec() };
    if new_len > old_len {
        for slot in &mut bytes.spare_capacity_mut()[..new_len - old_len] {
            slot.write(0);
        }
        // SAFETY: the new length is within capacity and the added slots are initialized.
        unsafe { bytes.set_len(new_len) };
    }
    bytes.copy_within(b..old_len, suffix);
    bytes[a..suffix].copy_from_slice(inserted.as_bytes());
    if new_len < old_len {
        bytes.truncate(new_len);
        wipe_spare(text, old_len);
    }
}

/// The part of a string's allocation that is no longer live, up to `end` bytes.
pub(crate) fn wipe_spare(text: &mut String, end: usize) {
    let len = text.len();
    assert!(len <= end && end <= text.capacity());
    wipe_string_bytes(text, len, end);
}

/// Clears the string and overwrites its whole allocation, including spare capacity.
pub(crate) fn wipe_string(text: &mut String) {
    text.clear();
    wipe_spare(text, text.capacity());
}

/// Updates an owned copy of a protected value. A larger allocation is made before the
/// old one is erased and released. In-place updates erase any bytes past the new end.
pub(crate) fn update_string(text: &mut String, value: &str) {
    if value.len() <= text.capacity() {
        replace_in_place(text, 0, text.len(), value);
    } else {
        let replacement = value.to_owned();
        wipe_string(text);
        *text = replacement;
    }
}

fn wipe_string_bytes(text: &mut String, start: usize, end: usize) {
    #[cfg(test)]
    let address = text.as_ptr() as usize;
    // SAFETY: the vector's length stays as it was. Only spare capacity is written.
    let spare = unsafe { text.as_mut_vec() }.spare_capacity_mut();
    for byte in &mut spare[..end - start] {
        // SAFETY: this slot is exclusively borrowed and can hold an initialized byte.
        unsafe { std::ptr::write_volatile(byte, std::mem::MaybeUninit::new(0)) };
    }
    #[cfg(test)]
    if start < end {
        // SAFETY: all these slots were just initialized by the volatile writes above.
        let bytes = unsafe { std::slice::from_raw_parts(spare.as_ptr().cast::<u8>(), end - start) };
        audit::observe(address, start, bytes);
    }
}

/// An edit buffer with a fixed capacity while it holds secret text. Its creator either
/// fills it without growing it or hands its allocation directly to the field.
pub(crate) struct EditBuffer {
    pub(crate) text: String,
    wipe: bool,
}

impl EditBuffer {
    pub(crate) fn new(text: String, wipe: bool) -> Self {
        Self { text, wipe }
    }

    pub(crate) fn into_text(mut self) -> String {
        std::mem::take(&mut self.text)
    }
}

impl Drop for EditBuffer {
    fn drop(&mut self) {
        if self.wipe {
            wipe_string(&mut self.text);
        }
    }
}

/// The Rust-owned UTF-16 input to the macOS clipboard decoder.
#[cfg(target_os = "macos")]
pub(super) struct WideClipboard {
    pub(super) units: Vec<u16>,
    pub(super) wipe: bool,
}

#[cfg(target_os = "macos")]
impl Drop for WideClipboard {
    fn drop(&mut self) {
        if self.wipe {
            for unit in &mut self.units {
                // SAFETY: each slot is initialized and exclusively borrowed.
                unsafe { std::ptr::write_volatile(unit, 0) };
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod audit {
    use std::cell::RefCell;
    use std::ops::Range;

    pub(crate) struct Wipe {
        pub address: usize,
        pub range: Range<usize>,
    }

    thread_local! {
        static WIPES: RefCell<Option<Vec<Wipe>>> = const { RefCell::new(None) };
    }

    pub(super) fn observe(address: usize, start: usize, bytes: &[u8]) {
        WIPES.with_borrow_mut(|wipes| {
            if let Some(wipes) = wipes {
                assert!(bytes.iter().all(|&byte| byte == 0));
                wipes.push(Wipe {
                    address,
                    range: start..start + bytes.len(),
                });
            }
        });
    }

    pub(crate) fn during<R>(action: impl FnOnce() -> R) -> (R, Vec<Wipe>) {
        struct Stop;
        impl Drop for Stop {
            fn drop(&mut self) {
                WIPES.take();
            }
        }
        assert!(WIPES.replace(Some(Vec::new())).is_none());
        let _stop = Stop;
        (action(), WIPES.take().unwrap())
    }
}
