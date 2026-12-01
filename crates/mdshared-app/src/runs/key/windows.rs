//! The Windows calls behind the signing key of the runs' records: random bytes from the system's
//! generator, the Data Protection API, which encrypts a few bytes so that only the account
//! that protected them, on the computer it did so, reads them back, and who owns the file they
//! are kept in. The caller owns that file. Deliberately not here: where the file is, what the
//! key is used for, and any prompt (every call forbids the system's own).

use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{
    ERROR_INVALID_DATA, ERROR_NONE_MAPPED, ERROR_SUCCESS, GetLastError, LocalFree, NTE_BAD_DATA,
};
use windows_sys::Win32::Security::Authorization::{
    GetSecurityInfo, SE_FILE_OBJECT, SetNamedSecurityInfoW,
};
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    ProcessPrng,
};
use windows_sys::Win32::Security::{
    CheckTokenMembership, EqualSid, GetTokenInformation, LookupAccountSidW,
    OWNER_SECURITY_INFORMATION, PSID, SidTypeUser, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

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

/// Gives `use_sid` the security identifier of the user this process acts as, and says what it
/// answers. The identifier is good only inside the call, which is why the answer is a plain
/// `bool`: nothing that borrows it can be returned.
fn with_user(use_sid: impl FnOnce(PSID) -> bool) -> io::Result<bool> {
    let mut token = null_mut();
    // SAFETY: the process's own pseudo-handle needs no closing; `token` is live and is written
    // by the call.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the call succeeded, so `token` is a new handle that nothing else owns.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    // A `TOKEN_USER` and the identifier it points to, which is at most 68 bytes; whole `u64`s,
    // so the buffer is aligned for the struct.
    let mut buffer = [0u64; 32];
    let mut length = 0;
    // SAFETY: the handle is live; `buffer` is live, aligned and of the size passed, and
    // `length` is live. A buffer too small makes the call fail and write nothing past it.
    let ok = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size_of_val(&buffer) as u32,
            &mut length,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the call succeeded, so the buffer begins with a `TOKEN_USER`, whose `Sid`
    // points into the same buffer, which lives until after `use_sid` returns.
    let sid = unsafe { (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    Ok(use_sid(sid))
}

/// `path` as the system takes it, ended with a zero.
fn wide(path: &Path) -> io::Result<Vec<u16>> {
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    if wide.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    wide.push(0);
    Ok(wide)
}

/// Gives `ask` the identifier of the owner of the open file `file` (that very file, not whatever
/// its name has come to mean since it was opened), and says what it answers (a `bool`, so that
/// the identifier, good only inside the call, cannot escape).
fn with_owner_of_open(file: &std::fs::File, ask: impl FnOnce(PSID) -> bool) -> io::Result<bool> {
    with_owner_by(
        |owner, descriptor| {
            // SAFETY: the handle is live (borrowed from `file`) and was opened with read access,
            // which includes reading the owner; `owner` and `descriptor` are live and written by
            // the call; what is not asked for may be null.
            unsafe {
                GetSecurityInfo(
                    file.as_raw_handle(),
                    SE_FILE_OBJECT,
                    OWNER_SECURITY_INFORMATION,
                    owner,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    descriptor,
                )
            }
        },
        ask,
    )
}

/// Runs `get`, a call that writes the owner's identifier and the block that holds it and
/// returns an error code, then gives the identifier to `ask` and frees the block.
fn with_owner_by(
    get: impl FnOnce(*mut PSID, *mut *mut core::ffi::c_void) -> u32,
    ask: impl FnOnce(PSID) -> bool,
) -> io::Result<bool> {
    let mut owner: PSID = null_mut();
    let mut descriptor = null_mut();
    let code = get(&mut owner, &mut descriptor);
    if code != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(code as i32));
    }
    let answer = if owner.is_null() {
        Err(io::Error::other("the file has no owner"))
    } else {
        Ok(ask(owner))
    };
    // SAFETY: the call succeeded, so `descriptor` is its `LocalAlloc`ed block, which `owner`
    // points into; it is freed once, after the last use of `owner`.
    unsafe { LocalFree(descriptor) };
    answer
}

/// Whether `owner` is a user account (not a group, the system, a service, an alias or an
/// identifier that resolves to nothing). `Err` when the lookup failed for a reason that says
/// nothing about the identifier.
fn is_a_user(owner: PSID) -> io::Result<bool> {
    // Names are at most 256 characters (a domain's, 255); the buffers hold them whole.
    let (mut name, mut domain) = ([0u16; 512], [0u16; 512]);
    let (mut name_len, mut domain_len, mut kind) = (name.len() as u32, domain.len() as u32, 0);
    // SAFETY: `owner` is valid for the call, which only reads it; the buffers are live and of
    // the lengths passed, which the call lowers to what it wrote; `kind` is live and written.
    let ok = unsafe {
        LookupAccountSidW(
            null(),
            owner,
            name.as_mut_ptr(),
            &mut name_len,
            domain.as_mut_ptr(),
            &mut domain_len,
            &mut kind,
        )
    };
    if ok != 0 {
        return Ok(kind == SidTypeUser);
    }
    // SAFETY: reads the calling thread's last error, with no argument.
    match unsafe { GetLastError() } {
        // The identifier is nobody's: no account of that name exists (the user's own from
        // before a reinstall), which is an answer.
        ERROR_NONE_MAPPED => Ok(false),
        // Anything else (a domain controller that cannot be reached, a refused call) is the
        // system not saying, which is not "not a user".
        code => Err(io::Error::from_raw_os_error(code as i32)),
    }
}

/// Whether the token this process acts as holds `owner` among its groups (its SID history, the
/// Administrators, everyone it belongs to).
fn is_in_token(owner: PSID) -> bool {
    let mut member = 0;
    // SAFETY: a null token is the calling thread's own; `owner` is valid for the call, which
    // only reads it; `member` is live and written.
    let ok = unsafe { CheckTokenMembership(null_mut(), owner, &mut member) };
    ok != 0 && member != 0
}

/// Whether the open file `file` is another account's: its owner resolves to a user account, which
/// is not the user this process acts as and is not among the token's groups. Everything else
/// is not told to be another's, so it is counted as any unreadable key: the system and its
/// installer (the owner of a file an elevated process wrote), a group such as the
/// Administrators, an identifier that no longer resolves (the user's own from before a
/// reinstall) and one in the token's SID history. Otherwise such a key would never be set
/// aside and the account would stay unsigned for good. An error is the system not saying who
/// owns it, which is not an answer either way.
pub(super) fn another_accounts(file: &std::fs::File) -> io::Result<bool> {
    let mut lookup = Ok(false);
    let another = with_owner_of_open(file, |owner| {
        let is_user = with_user(|user| {
            // SAFETY: both identifiers are valid for the length of the call, which only reads them.
            unsafe { EqualSid(owner, user) != 0 }
        });
        match is_user {
            Ok(true) => return false,
            Ok(false) => {}
            // Who this process acts as could not be asked, so whether the owner is that user
            // is not known: the system not saying, like a lookup that fails.
            Err(e) => {
                lookup = Err(e);
                return false;
            }
        }
        lookup = is_a_user(owner);
        matches!(lookup, Ok(true)) && !is_in_token(owner)
    })?;
    lookup.map(|_| another)
}

/// Makes the user this process acts as the owner of the file `path`. An elevated process's
/// files are the administrators' otherwise, and [`another_accounts`] could not tell whose.
pub(super) fn own(path: &Path) -> io::Result<()> {
    let name = wide(path)?;
    let mut code = ERROR_SUCCESS;
    with_user(|user| {
        // SAFETY: `name` ends with a zero and `user` is a valid identifier, both through the
        // call, which only reads them; only the owner is set, so the other parts are null.
        code = unsafe {
            SetNamedSecurityInfoW(
                name.as_ptr().cast_mut(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION,
                user,
                null_mut(),
                null(),
                null(),
            )
        };
        true
    })?;
    if code != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(code as i32));
    }
    Ok(())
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

    /// A file made the user's own is the user's; the system's own programs, which belong to the
    /// system's installer (not a user account), are not told to be another account's; a file
    /// that is not there cannot be opened.
    #[test]
    fn a_file_is_told_from_another_accounts_by_its_owner() {
        let path =
            std::env::temp_dir().join(format!("mdshared-runs-key-owner-{}", std::process::id()));
        std::fs::write(&path, "x").expect("written");
        own(&path).expect("owned");
        let open = |p: &Path| std::fs::File::open(p).expect("opened");
        let user_is_owner = with_owner_of_open(&open(&path), |owner| {
            // SAFETY: both identifiers are valid for the length of the call.
            matches!(
                with_user(|user| unsafe { EqualSid(owner, user) != 0 }),
                Ok(true)
            )
        });
        assert!(user_is_owner.expect("asked"));
        assert!(!another_accounts(&open(&path)).expect("asked"));
        let system = std::env::var_os("SystemRoot").expect("the system's folder");
        let notepad = Path::new(&system).join("System32").join("notepad.exe");
        assert!(!another_accounts(&open(&notepad)).expect("asked"));
        std::fs::remove_file(&path).expect("removed");
        assert!(own(&path).is_err());
    }

    /// The user's own account is a user, and is in its own token; the Administrators are not a
    /// user; an identifier that is nobody's resolves to nothing.
    #[test]
    fn only_a_user_account_outside_the_token_counts_as_another() {
        let own_is_a_user = with_user(|u| is_a_user(u).expect("asked")).expect("asked");
        assert!(own_is_a_user);
        assert!(with_user(is_in_token).expect("asked"));
        // S-1-5-32-544, the Administrators: a group.
        let admins = sid_of(&[1, 5, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 32, 2, 0, 0]);
        assert!(!is_a_user(admins.as_ptr() as PSID).expect("asked"));
        // S-1-5-21-1-2-3-999999: a domain user identifier that no machine knows.
        let nobody = sid_of(&[
            1, 5, 0, 0, 0, 0, 0, 5, 21, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 63, 66, 15, 0,
        ]);
        assert!(!is_a_user(nobody.as_ptr() as PSID).expect("nobody's is an answer"));
    }

    /// A security identifier from its bytes, aligned for the system.
    fn sid_of(bytes: &[u8]) -> Vec<u32> {
        let mut words = vec![0u32; bytes.len().div_ceil(4)];
        for (i, b) in bytes.iter().enumerate() {
            words[i / 4] |= u32::from(*b) << (8 * (i % 4));
        }
        words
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
