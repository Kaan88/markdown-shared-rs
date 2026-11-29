//! The Windows calls behind the signing key of the runs' records: random bytes from the system's
//! generator, and the Data Protection API, which encrypts a few bytes so that only the account
//! that protected them, on the computer it did so, reads them back. The caller owns the file the
//! protected bytes are kept in. Deliberately not here: where that file is, what the key is used
//! for, and any prompt (every call forbids the system's own).

use std::io;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    ProcessPrng,
};

/// Mixed into the protection, so a blob another program of the same account protected for its own
/// use is not read as this key.
const ENTROPY: &[u8] = b"mdshared runs record key v1";

/// A view of `bytes` in the shape the API takes; `None` for more than it can count. The API reads
/// through the pointer and never writes, though its type is `*mut`.
fn blob(bytes: &[u8]) -> Option<CRYPT_INTEGER_BLOB> {
    Some(CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(bytes.len()).ok()?,
        pbData: bytes.as_ptr().cast_mut(),
    })
}

/// The bytes the system handed back in `out`, copied, and its allocation freed.
fn taken(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    if out.pbData.is_null() {
        return Vec::new();
    }
    // SAFETY: the call that filled `out` succeeded, so `pbData` points to `cbData` bytes the
    // system allocated for the caller; they are only read here, before they are freed.
    let bytes = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize) }.to_vec();
    // SAFETY: `pbData` came from the system's `LocalAlloc` (the API's contract), is freed once,
    // and is not used after this line.
    unsafe { LocalFree(out.pbData.cast()) };
    bytes
}

/// Fills `out` with bytes from the system's generator.
pub(super) fn random(out: &mut [u8]) -> io::Result<()> {
    // SAFETY: the pointer and the length are those of one live, writable slice.
    let ok = unsafe { ProcessPrng(out.as_mut_ptr(), out.len()) };
    if ok == 0 {
        return Err(io::Error::other("the system gave no random bytes"));
    }
    Ok(())
}

/// `plain` protected for this account on this computer.
pub(super) fn protect(plain: &[u8]) -> io::Result<Vec<u8>> {
    let too_long = || io::Error::new(io::ErrorKind::InvalidInput, "too long to protect");
    let input = blob(plain).ok_or_else(too_long)?;
    let entropy = blob(ENTROPY).ok_or_else(too_long)?;
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: `input` and `entropy` point to live slices of the lengths they state, which the
    // call only reads; the description, the reserved pointer and the prompt may be null; `out`
    // is a live blob the call fills on success.
    let ok = unsafe {
        CryptProtectData(
            &input,
            null(),
            &entropy,
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(taken(out))
}

/// What [`protect`] was given, or `None` when `protected` is not a blob this account protected
/// here with [`ENTROPY`].
pub(super) fn unprotect(protected: &[u8]) -> Option<Vec<u8>> {
    let input = blob(protected)?;
    let entropy = blob(ENTROPY)?;
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: as in `protect`; the description is not asked for (null), so nothing else is
    // allocated for the caller.
    let ok = unsafe {
        CryptUnprotectData(
            &input,
            null_mut(),
            &entropy,
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    };
    (ok != 0).then(|| taken(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_protected_reads_back_and_is_not_kept_in_the_clear() {
        let plain = [7u8; 32];
        let protected = protect(&plain).expect("protected");
        assert_ne!(protected, plain);
        assert!(!protected.windows(plain.len()).any(|w| w == plain));
        assert_eq!(unprotect(&protected).as_deref(), Some(&plain[..]));
    }

    #[test]
    fn bytes_that_were_not_protected_or_were_changed_do_not_read_back() {
        assert_eq!(unprotect(&[]), None);
        assert_eq!(unprotect(b"not a protected blob at all"), None);
        let mut protected = protect(&[1u8; 32]).expect("protected");
        let last = protected.len() - 1;
        protected[last] ^= 0x55;
        assert_eq!(unprotect(&protected), None);
        assert_eq!(protect(&[]).ok().and_then(|p| unprotect(&p)), Some(vec![]));
    }

    #[test]
    fn random_bytes_differ_from_call_to_call_and_an_empty_slice_is_taken() {
        let (mut a, mut b) = ([0u8; 32], [0u8; 32]);
        random(&mut a).expect("random");
        random(&mut b).expect("random");
        assert_ne!(a, b);
        assert_ne!(a, [0u8; 32]);
        random(&mut []).expect("nothing asked");
    }
}
