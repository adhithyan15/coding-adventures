//! Published test vectors, copied from the standards. None is computed by this
//! crate.
//!
//! * RFC 4493 section 4 (AES-CMAC).
//! * NIST CSRC "CMAC Mode for Authentication" examples, `AES_CMAC.pdf`,
//!   CMAC-AES128 (the examples SP 800-38B appendix D points to). Same key;
//!   example 3 has a 20-byte message where the RFC has 40.
//! * RFC 4615 section 4 (AES-CMAC-PRF-128).

use coding_adventures_aes_cmac::{aes_cmac, aes_cmac_prf_128, aes_cmac_verify, AesCmac, CmacError};

fn hex(text: &str) -> Vec<u8> {
    let digits: Vec<u8> = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_digit(16).expect("hex") as u8)
        .collect();
    digits.chunks(2).map(|p| p[0] << 4 | p[1]).collect()
}

fn block(text: &str) -> [u8; 16] {
    hex(text).try_into().expect("16 bytes")
}

const KEY: &str = "2b7e1516 28aed2a6 abf71588 09cf4f3c";
const MESSAGE: &str = "6bc1bee2 2e409f96 e93d7e11 7393172a
                       ae2d8a57 1e03ac9c 9eb76fac 45af8e51
                       30c81c46 a35ce411 e5fbc119 1a0a52ef
                       f69f2445 df4f9b17 ad2b417b e66c3710";

/// (message length, tag, source)
const CASES: [(usize, &str, &str); 5] = [
    (
        0,
        "bb1d6929 e9593728 7fa37d12 9b756746",
        "RFC 4493 ex. 1, NIST #1",
    ),
    (
        16,
        "070a16b4 6b4d4144 f79bdd9d d04a287c",
        "RFC 4493 ex. 2, NIST #2",
    ),
    (20, "7d85449e a6ea19c8 23a7bf78 837dfade", "NIST #3"),
    (40, "dfa66747 de9ae630 30ca3261 1497c827", "RFC 4493 ex. 3"),
    (
        64,
        "51f0bebf 7e3b9d92 fc497417 79363cfe",
        "RFC 4493 ex. 4, NIST #4",
    ),
];

#[test]
fn aes_cmac_vectors() {
    let key = block(KEY);
    let message = hex(MESSAGE);
    for (len, tag, source) in CASES {
        let tag = block(tag);
        assert_eq!(aes_cmac(&key, &message[..len]), tag, "{source}");
        assert_eq!(
            aes_cmac_verify(&key, &message[..len], &tag),
            Ok(()),
            "{source}"
        );
    }
}

/// Every two-piece and one-byte-at-a-time split of every vector.
#[test]
fn every_split_of_every_vector() {
    let key = block(KEY);
    let message = hex(MESSAGE);
    for (len, tag, source) in CASES {
        let message = &message[..len];
        for cut in 0..=len {
            let mut mac = AesCmac::new(&key);
            mac.update(&message[..cut]);
            mac.update(&[]);
            mac.update(&message[cut..]);
            assert_eq!(mac.finalize(), block(tag), "{source} cut {cut}");
        }
        let mut mac = AesCmac::new(&key);
        message.iter().for_each(|b| mac.update(&[*b]));
        assert_eq!(mac.verify(&block(tag)), Ok(()), "{source} bytewise");
    }
}

#[test]
fn every_single_bit_flip_of_every_tag_is_refused() {
    let key = block(KEY);
    let message = hex(MESSAGE);
    for (len, tag, source) in CASES {
        for bit in 0..128 {
            let mut bad = block(tag);
            bad[bit / 8] ^= 1 << (bit % 8);
            assert_eq!(
                aes_cmac_verify(&key, &message[..len], &bad),
                Err(CmacError::TagMismatch),
                "{source} bit {bit}"
            );
        }
    }
    assert_eq!(CmacError::TagMismatch.to_string(), "AES-CMAC tag mismatch");
}

#[test]
fn aes_cmac_prf_128_vectors() {
    let message = hex("00010203 04050607 08090a0b 0c0d0e0f 10111213");
    for (key, out) in [
        (
            "00010203 04050607 08090a0b 0c0d0e0f edcb",
            "84a348a4 a45d235b abfffc0d 2b4da09a",
        ),
        (
            "00010203 04050607 08090a0b 0c0d0e0f",
            "980ae87b 5f4c9c52 14f5b6a8 455e4c2d",
        ),
        (
            "00010203 04050607 0809",
            "290d9e11 2edb09ee 141fcf64 c0b72f3d",
        ),
    ] {
        assert_eq!(aes_cmac_prf_128(&hex(key), &message), block(out), "{key}");
    }
}
