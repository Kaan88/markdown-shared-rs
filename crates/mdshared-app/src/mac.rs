//! HMAC-SHA-256 (RFC 2104) for the crate's own use: the signature of a run's record
//! (`runs::seal`) and the proofs two instances of an application show each other
//! (`single::wire`). Both ran on code written here; the work is now the `hmac` and `sha2`
//! crates', and this is the one place that calls `hmac`.
//!
//! A message is given as parts, taken one after the other with nothing between them, so a caller
//! that signs more than one field of a length that varies has to mark where each one ends.
//!
//! Deliberately not here: the keys (`runs::key` and `single` keep their own), what the messages
//! mean, and anything public. An application that needs a signature names the crates itself.

use hmac::{Hmac, KeyInit, Mac};

fn over(key: &[u8], parts: &[&[u8]]) -> Hmac<sha2::Sha256> {
    // A key of any length is taken: a long one is hashed first, a short one is padded.
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(key).expect("HMAC takes any key length");
    for part in parts {
        mac.update(part);
    }
    mac
}

/// The signature of `parts`, one after the other, with `key`. A key of any length works, the
/// empty one too.
pub(crate) fn hmac_sha256(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    over(key, parts).finalize().into_bytes().into()
}

/// Whether `signature` is the one `key` gives `parts`, found in a time that does not depend on
/// where the two differ.
pub(crate) fn verify(key: &[u8], parts: &[&[u8]], signature: &[u8; 32]) -> bool {
    over(key, parts).verify_slice(signature).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex_text: &str) -> Vec<u8> {
        (0..hex_text.len() / 2)
            .map(|i| u8::from_str_radix(&hex_text[2 * i..2 * i + 2], 16).expect("hex"))
            .collect()
    }

    /// RFC 4231, test cases 1, 2, 3, 4, 6 and 7: a short key, a key shorter than the digest, a
    /// key of the block's length and more, and data over one block.
    #[test]
    fn hmac_sha256_gives_the_rfc_4231_vectors() {
        let cases: [(Vec<u8>, Vec<u8>, &str); 6] = [
            (
                vec![0x0b; 20],
                b"Hi There".to_vec(),
                "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7",
            ),
            (
                b"Jefe".to_vec(),
                b"what do ya want for nothing?".to_vec(),
                "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843",
            ),
            (
                vec![0xaa; 20],
                vec![0xdd; 50],
                "773ea91e36800e46854db8ebd09181a72959098b3ef8c122d9635514ced565fe",
            ),
            (
                bytes("0102030405060708090a0b0c0d0e0f10111213141516171819"),
                vec![0xcd; 50],
                "82558a389a443c0ea4cc819899f2083a85f0faa3e578f8077a2e3ff46729665b",
            ),
            (
                vec![0xaa; 131],
                b"Test Using Larger Than Block-Size Key - Hash Key First".to_vec(),
                "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54",
            ),
            (
                vec![0xaa; 131],
                b"This is a test using a larger than block-size key and a larger than \
                  block-size data. The key needs to be hashed before being used by the HMAC \
                  algorithm."
                    .to_vec(),
                "9b09ffa71b942fcb27635fbcd5b0e944bfdc63644f0713938a7f51535c3a35e2",
            ),
        ];
        for (key, data, expected) in &cases {
            assert_eq!(hmac_sha256(key, &[data])[..], bytes(expected));
            // The parts are one message, wherever it is cut.
            let (a, b) = data.split_at(data.len() / 3);
            assert_eq!(hmac_sha256(key, &[a, &[], b])[..], bytes(expected));
        }
        // A key of exactly one block is used as it is, and one byte more is hashed first.
        assert_ne!(
            hmac_sha256(&[1; 64], &[b"x"]),
            hmac_sha256(&[1; 65], &[b"x"])
        );
        assert_eq!(hmac_sha256(&[], &[]), hmac_sha256(&[0; 64], &[&[]]));
    }

    #[test]
    fn only_the_whole_signature_of_the_same_parts_and_key_is_accepted() {
        let (key, parts) = ([7u8; 32], [&b"one"[..], &b"two"[..]]);
        let good = hmac_sha256(&key, &parts);
        assert!(verify(&key, &parts, &good));
        // The parts are one message, wherever it is cut.
        assert!(verify(&key, &[b"onetwo"], &good));
        assert!(!verify(&[8; 32], &parts, &good));
        assert!(!verify(&key, &[b"two", b"one"], &good));
        for i in 0..32 {
            let mut changed = good;
            changed[i] ^= 1;
            assert!(!verify(&key, &parts, &changed), "byte {i}");
        }
    }
}
