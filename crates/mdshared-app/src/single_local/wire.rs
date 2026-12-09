//! The bytes of one hand-over of `single_local`. Pure.
//!
//! A message is a header of [`HEADER`] bytes, `MDSL`, the version 1, and the length of the body
//! (`u32`, little-endian, at most [`MAX_BYTES`]); then the body: the application id's length
//! (`u16`) and bytes, the number of arguments (`u32`), and each argument's length (`u32`) and
//! bytes. The answer is one byte, [`TAKEN`] or [`REFUSED`].

use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};

use super::MAX_BYTES;

/// The length of the header.
pub(super) const HEADER: usize = 9;
const MAGIC: &[u8; 4] = b"MDSL";
const VERSION: u8 = 1;
/// The first instance's answer when it took the arguments.
pub(super) const TAKEN: u8 = b'+';
/// Its answer when it refused them.
pub(super) const REFUSED: u8 = b'-';

/// The whole message for `app_id` and `args`; `None` when the body would be longer than
/// [`MAX_BYTES`] (or the id longer than a `u16` holds).
pub(super) fn encode(app_id: &str, args: &[OsString]) -> Option<Vec<u8>> {
    let id = u16::try_from(app_id.len()).ok()?;
    let body_len = args.iter().try_fold(2 + app_id.len() + 4, |n, a| {
        n.checked_add(4)?.checked_add(a.as_bytes().len())
    })?;
    if body_len > MAX_BYTES {
        return None;
    }
    let mut out = Vec::with_capacity(HEADER + body_len);
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    out.extend_from_slice(&u32::try_from(body_len).ok()?.to_le_bytes());
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(app_id.as_bytes());
    out.extend_from_slice(&u32::try_from(args.len()).ok()?.to_le_bytes());
    for arg in args {
        let bytes = arg.as_bytes();
        out.extend_from_slice(&u32::try_from(bytes.len()).ok()?.to_le_bytes());
        out.extend_from_slice(bytes);
    }
    Some(out)
}

/// The body's length a header gives; `None` for another magic or version, or more than
/// [`MAX_BYTES`].
pub(super) fn body_len(header: &[u8; HEADER]) -> Option<usize> {
    let (magic, rest) = header.split_first_chunk::<4>()?;
    let (&version, len) = rest.split_first()?;
    let len = u32::from_le_bytes(len.try_into().ok()?) as usize;
    (magic == MAGIC && version == VERSION && len <= MAX_BYTES).then_some(len)
}

/// The arguments of a body sent for `app_id`; `None` for another application's id, a body that
/// ends early, or one with bytes left over.
pub(super) fn decode(body: &[u8], app_id: &str) -> Option<Vec<OsString>> {
    let mut rest = body;
    let mut take = |n: usize| -> Option<&[u8]> {
        let (head, tail) = rest.split_at_checked(n)?;
        rest = tail;
        Some(head)
    };
    let id_len = u16::from_le_bytes(take(2)?.try_into().ok()?) as usize;
    if take(id_len)? != app_id.as_bytes() {
        return None;
    }
    let count = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
    // Each argument takes at least its four bytes of length: a count beyond that is a lie.
    if count > body.len() / 4 {
        return None;
    }
    let mut args = Vec::with_capacity(count);
    for _ in 0..count {
        let len = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
        args.push(OsString::from_vec(take(len)?.to_vec()));
    }
    rest.is_empty().then_some(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(message: &[u8]) -> (&[u8; HEADER], &[u8]) {
        let (header, body) = message.split_first_chunk::<HEADER>().unwrap();
        (header, body)
    }

    #[test]
    fn a_message_reads_back_as_the_arguments_it_was_made_of() {
        let cases: [Vec<OsString>; 4] = [
            vec![],
            vec!["".into()],
            vec!["--tray".into(), "/a b/ç.txt".into()],
            vec![OsString::from_vec(vec![0xff, 0, b'\n', 0x80])],
        ];
        for args in cases {
            let message = encode("app.id", &args).unwrap();
            let (header, body) = split(&message);
            assert_eq!(body_len(header), Some(body.len()));
            assert_eq!(decode(body, "app.id"), Some(args));
        }
    }

    #[test]
    fn a_message_for_another_application_is_refused() {
        let message = encode("one", &["x".into()]).unwrap();
        let (_, body) = split(&message);
        assert_eq!(decode(body, "two"), None);
        assert_eq!(decode(body, "on"), None);
        assert_eq!(decode(body, "one"), Some(vec!["x".into()]));
    }

    #[test]
    fn a_header_of_another_form_or_too_large_a_claim_is_refused() {
        let message = encode("a", &[]).unwrap();
        let (header, _) = split(&message);
        let mut bad = *header;
        bad[0] = b'X';
        assert_eq!(body_len(&bad), None);
        let mut bad = *header;
        bad[4] = 2;
        assert_eq!(body_len(&bad), None);
        let mut bad = *header;
        bad[5..].copy_from_slice(&(MAX_BYTES as u32 + 1).to_le_bytes());
        assert_eq!(body_len(&bad), None);
        bad[5..].copy_from_slice(&(MAX_BYTES as u32).to_le_bytes());
        assert_eq!(body_len(&bad), Some(MAX_BYTES));
        assert_eq!(body_len(&[0; HEADER]), None);
    }

    #[test]
    fn a_body_that_ends_early_or_has_bytes_left_over_is_refused() {
        let message = encode("a", &["xyz".into(), "w".into()]).unwrap();
        let (_, body) = split(&message);
        for n in 0..body.len() {
            assert_eq!(decode(&body[..n], "a"), None, "{n}");
        }
        let mut longer = body.to_vec();
        longer.push(0);
        assert_eq!(decode(&longer, "a"), None);
        // A count of four billion arguments in a short body.
        let mut lying = body[..3].to_vec();
        lying.extend_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(decode(&lying, "a"), None);
        // An argument claiming four gigabytes.
        let mut huge = body[..7].to_vec();
        huge.extend_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(decode(&huge, "a"), None);
    }

    #[test]
    fn garbage_from_a_small_generator_never_panics_and_is_almost_always_refused() {
        let mut seed = 0x2545_f491_u64;
        let mut next = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as u8
        };
        for _ in 0..2000 {
            let len = usize::from(next()) % 64;
            let body: Vec<u8> = (0..len).map(|_| next()).collect();
            let _ = decode(&body, "a");
            let mut header = [0; HEADER];
            header.iter_mut().for_each(|b| *b = next());
            assert_eq!(body_len(&header), None);
        }
    }

    #[test]
    fn arguments_of_more_than_the_limit_are_not_encoded() {
        let at_limit = MAX_BYTES - (2 + 1 + 4 + 4);
        assert!(encode("a", &[OsString::from_vec(vec![b'x'; at_limit])]).is_some());
        assert!(encode("a", &[OsString::from_vec(vec![b'x'; at_limit + 1])]).is_none());
        assert!(encode(&"a".repeat(70_000), &[]).is_none());
    }
}
