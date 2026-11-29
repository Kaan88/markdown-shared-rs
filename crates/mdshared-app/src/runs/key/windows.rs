//! The Windows calls behind the signing key of the runs' records: random bytes from the system's
//! generator, and the Data Protection API, which encrypts a few bytes so that only the account
//! that protected them, on the computer it did so, reads them back. The caller owns the file the
//! protected bytes are kept in. Deliberately not here: where that file is, what the key is used
//! for, and any prompt (every call forbids the system's own).

use std::io;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{ERROR_INVALID_DATA, LocalFree, NTE_BAD_DATA};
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

/// What reading a protected blob back gave.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Unprotected {
    /// What [`protect`] was given.
    Plain(Vec<u8>),
    /// The bytes are not a blob the API can read at all: cut short, edited, or never one.
    Malformed,
}

/// How every blob of the Data Protection API begins: its version, 1, and the identifier of the
/// system's provider (`df9d8cd0-1501-11d1-8c7a-00c04fc297eb`), as they lie in memory.
const BLOB_HEAD: [u8; 20] = [
    0x01, 0x00, 0x00, 0x00, 0xD0, 0x8C, 0x9D, 0xDF, 0x01, 0x15, 0xD1, 0x11, 0x8C, 0x7A, 0x00, 0xC0,
    0x4F, 0xC2, 0x97, 0xEB,
];

/// Whether a failure of `CryptUnprotectData` with this code says the bytes themselves are bad.
/// Only the two codes the API gives for a blob it cannot parse or whose check fails count. Every
/// other failure (the account's master key is not to be had just now, the blob is another
/// account's, the system is out of something) says nothing about the bytes, and the caller must
/// not take the blob for rubbish.
fn says_malformed(code: Option<i32>) -> bool {
    code == Some(ERROR_INVALID_DATA as i32) || code == Some(NTE_BAD_DATA)
}

/// What [`protect`] was given; [`Unprotected::Malformed`] when `protected` does not begin as a
/// blob does or the API says its data is bad; `Err` when the system could not read it back for
/// any other reason, which says nothing about the bytes.
pub(super) fn unprotect(protected: &[u8]) -> io::Result<Unprotected> {
    // Bytes that do not begin as a blob does are not one, whatever the API would say of them
    // (for a few bytes it says "the parameter is incorrect", which it also says of other things).
    if !protected.starts_with(&BLOB_HEAD) {
        return Ok(Unprotected::Malformed);
    }
    let too_long = || io::Error::new(io::ErrorKind::InvalidInput, "too long to unprotect");
    let input = blob(protected).ok_or_else(too_long)?;
    let entropy = blob(ENTROPY).ok_or_else(too_long)?;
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
    if ok != 0 {
        return Ok(Unprotected::Plain(taken(out)));
    }
    let error = io::Error::last_os_error();
    if says_malformed(error.raw_os_error()) {
        Ok(Unprotected::Malformed)
    } else {
        Err(error)
    }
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
        assert_eq!(
            unprotect(&protected).expect("read back"),
            Unprotected::Plain(plain.to_vec())
        );
    }

    #[test]
    fn bytes_that_were_not_protected_or_were_changed_are_malformed() {
        let protected = protect(&[1u8; 32]).expect("protected");
        assert!(protected.starts_with(&BLOB_HEAD));
        let mut changed = protected.clone();
        let last = changed.len() - 1;
        changed[last] ^= 0x55;
        let mut headed = BLOB_HEAD.to_vec();
        headed.extend_from_slice(&[0xFF; 200]);
        let cases: [&[u8]; 9] = [
            &[],
            b"\0",
            b"not a protected blob at all",
            &[0xFF; 100],
            &[0u8; 4096],
            &BLOB_HEAD[..19],
            &changed,
            &protected[..protected.len() / 2],
            &headed,
        ];
        let got: Vec<String> = cases
            .iter()
            .map(|bytes| format!("{:?}", unprotect(bytes)))
            .collect();
        assert_eq!(got, vec!["Ok(Malformed)"; 9]);
        let empty = protect(&[]).expect("protected");
        assert_eq!(
            unprotect(&empty).expect("read back"),
            Unprotected::Plain(vec![])
        );
    }

    /// Only a failure that speaks of the bytes makes them malformed: a key that is not to be
    /// had now (`NTE_BAD_KEY_STATE`), a refusal, a parameter, or no code at all do not.
    #[test]
    fn only_the_codes_for_bad_data_say_the_bytes_are_malformed() {
        assert!(says_malformed(Some(13)));
        assert!(says_malformed(Some(0x8009_0005_u32 as i32)));
        for code in [
            0x8009_000B_u32 as i32,
            0x8009_0016_u32 as i32,
            5,
            87,
            8,
            1722,
            0,
            -1,
        ] {
            assert!(!says_malformed(Some(code)), "{code:#x}");
        }
        assert!(!says_malformed(None));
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
