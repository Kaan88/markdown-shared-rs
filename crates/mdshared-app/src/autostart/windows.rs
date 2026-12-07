//! The registry values of `autostart` on Windows: read, write and remove a value of a key under
//! `HKEY_CURRENT_USER`. Keys are passed in, so a test uses a key of its own.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_NOEXPAND, RRF_RT_REG_BINARY, RRF_RT_REG_EXPAND_SZ,
    RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};

use super::Error;

/// The most bytes a value read here may hold: a command line is at most 32,767 UTF-16 units.
const MAX_VALUE: u32 = 1 << 17;

fn wide(text: &str) -> Vec<u16> {
    OsStr::new(text).encode_wide().chain(Some(0)).collect()
}

fn refused(what: &str, code: WIN32_ERROR) -> Error {
    Error::System(format!(
        "{what}: {}",
        std::io::Error::from_raw_os_error(code as i32)
    ))
}

/// The bytes of value `name` of `HKCU\key` read with `flags`, or `None` when it is not there, is
/// of another type, or is larger than [`MAX_VALUE`].
fn read(key: &str, name: &str, flags: u32) -> Option<Vec<u8>> {
    let (key, name) = (wide(key), wide(name));
    let mut size = 0u32;
    // SAFETY: both names are NUL-terminated and live through the call; a null data pointer with
    // a size pointer asks only for the size.
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            flags,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut size,
        )
    };
    if r != ERROR_SUCCESS || size > MAX_VALUE {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    // SAFETY: as above; the buffer is writable for `size` bytes, which is passed, and Windows
    // writes at most that (a value that grew since gives ERROR_MORE_DATA, read as `None`).
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            flags,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if r != ERROR_SUCCESS {
        return None;
    }
    buf.truncate(size as usize);
    Some(buf)
}

/// The string value `name` of `HKCU\key` (a `REG_EXPAND_SZ` is read as it is, not expanded), or
/// `None`. Text that is not valid UTF-16 is read with replacement characters.
pub(super) fn read_string(key: &str, name: &str) -> Option<String> {
    let bytes = read(
        key,
        name,
        RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND,
    )?;
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    Some(String::from_utf16_lossy(&units[..end]))
}

/// The binary value `name` of `HKCU\key`, or `None`.
pub(super) fn read_binary(key: &str, name: &str) -> Option<Vec<u8>> {
    read(key, name, RRF_RT_REG_BINARY)
}

/// Writes the string value `name` of `HKCU\key` (the key made when missing), or removes it for
/// `None`.
pub(super) fn set_string(key: &str, name: &str, data: Option<&str>) -> Result<(), Error> {
    let Some(data) = data else {
        return delete_value(key, name);
    };
    let (key_w, name_w, data_w) = (wide(key), wide(name), wide(data));
    let bytes =
        u32::try_from(data_w.len() * 2).map_err(|_| Error::Invalid("the value is too long"))?;
    // SAFETY: the key and value names are NUL-terminated; the data is the NUL-terminated UTF-16
    // string, `bytes` long; all live through the call.
    let r = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key_w.as_ptr(),
            name_w.as_ptr(),
            REG_SZ,
            data_w.as_ptr().cast(),
            bytes,
        )
    };
    if r == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(refused("the registry value could not be written", r))
    }
}

/// Removes the value `name` of `HKCU\key`; one that is not there (or a key that is not) is not an
/// error.
pub(super) fn delete_value(key: &str, name: &str) -> Result<(), Error> {
    let (key_w, name_w) = (wide(key), wide(name));
    // SAFETY: both names are NUL-terminated and live through the call.
    let r = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key_w.as_ptr(), name_w.as_ptr()) };
    if r == ERROR_SUCCESS || r == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(refused("the registry value could not be removed", r))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key of this test's own, never the real Run or StartupApproved key.
    fn test_key(what: &str) -> String {
        format!(
            r"Software\mdshared-test-autostart-{what}-{}",
            std::process::id()
        )
    }

    fn remove_key(key: &str) {
        use windows_sys::Win32::System::Registry::RegDeleteTreeW;
        let key = wide(key);
        // SAFETY: the name is NUL-terminated; it names the test's own key.
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key.as_ptr()) };
    }

    #[test]
    fn a_string_value_is_written_read_and_removed_in_a_key_of_the_tests_own() {
        let key = test_key("string");
        let data = r#""C:\Program Files\ä\x.exe" --tray"#;
        set_string(&key, "mdshared test", Some(data)).unwrap();
        assert_eq!(read_string(&key, "mdshared test").as_deref(), Some(data));
        assert_eq!(read_binary(&key, "mdshared test"), None);
        set_string(&key, "mdshared test", None).unwrap();
        assert_eq!(read_string(&key, "mdshared test"), None);
        set_string(&key, "mdshared test", None).unwrap();
        remove_key(&key);
        assert_eq!(read_string(&key, "absent"), None);
        delete_value(&key, "absent").unwrap();
    }
}
