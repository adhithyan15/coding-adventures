//! Published known answers: RFC 3394 section 4.1, and a selection of the NIST
//! CAVP vectors for SP 800-38F (second hand; see `data/cavp.rs`).
//!
//! RFC 3394 sections 4.2 to 4.6 use 192 and 256 bit key-encryption keys, which
//! this crate does not take.

#[path = "data/cavp.rs"]
mod cavp;

use coding_adventures_aes_keywrap::{AesKw, KeyWrapError};

fn hex(text: &str) -> Vec<u8> {
    let digits: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    assert!(digits.len().is_multiple_of(2));
    digits
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

fn kw(key: &str) -> AesKw {
    AesKw::new(&hex(key).try_into().unwrap())
}

#[test]
fn rfc_3394_section_4_1() {
    let kw = kw("000102030405060708090A0B0C0D0E0F");
    let plain = hex("00112233445566778899AABBCCDDEEFF");
    let expected = hex("1FA68B0A8112B447 AEF34BD8FB5A7B82 9D3E862371D2CFE5");

    let mut wrapped = [0u8; 24];
    assert_eq!(kw.wrap(&plain, &mut wrapped), Ok(()));
    assert_eq!(wrapped[..], expected[..]);

    let mut back = [0u8; 16];
    assert_eq!(kw.unwrap(&expected, &mut back), Ok(()));
    assert_eq!(back[..], plain[..]);
}

#[test]
fn cavp_wrap() {
    for (bits, count, key, plain, expected) in cavp::WRAP {
        let plain = hex(plain);
        assert_eq!(plain.len() * 8, *bits as usize);
        let mut wrapped = vec![0; plain.len() + 8];
        assert_eq!(kw(key).wrap(&plain, &mut wrapped), Ok(()));
        assert_eq!(wrapped, hex(expected), "{bits}/{count}");
    }
}

#[test]
fn cavp_unwrap_and_refuse() {
    let mut refused = 0;
    for (bits, count, key, wrapped, expected) in cavp::UNWRAP {
        let wrapped = hex(wrapped);
        let mut plain = vec![0x5a; wrapped.len() - 8];
        let outcome = kw(key).unwrap(&wrapped, &mut plain);
        match expected {
            Some(expected) => {
                assert_eq!(outcome, Ok(()), "{bits}/{count}");
                assert_eq!(plain, hex(expected), "{bits}/{count}");
            }
            None => {
                refused += 1;
                assert_eq!(outcome, Err(KeyWrapError::Integrity), "{bits}/{count}");
                assert!(plain.iter().all(|&b| b == 0), "{bits}/{count}");
            }
        }
    }
    assert!(refused > 0);
}

#[test]
fn wrong_lengths_write_nothing() {
    let kw = kw("000102030405060708090A0B0C0D0E0F");
    let input = [1u8; 48];
    for (plain, out, why) in [
        (0, 8, KeyWrapError::InputLength),
        (8, 16, KeyWrapError::InputLength),
        (17, 25, KeyWrapError::InputLength),
        (16, 23, KeyWrapError::OutputLength),
        (16, 32, KeyWrapError::OutputLength),
    ] {
        let mut buffer = vec![0x5a; out];
        assert_eq!(kw.wrap(&input[..plain], &mut buffer), Err(why), "{plain}");
        assert!(buffer.iter().all(|&b| b == 0x5a));
    }
    for (wrapped, out, why) in [
        (0, 0, KeyWrapError::InputLength),
        (7, 0, KeyWrapError::InputLength),
        (16, 8, KeyWrapError::InputLength),
        (25, 17, KeyWrapError::InputLength),
        (24, 15, KeyWrapError::OutputLength),
        (24, 24, KeyWrapError::OutputLength),
    ] {
        let mut buffer = vec![0x5a; out];
        assert_eq!(
            kw.unwrap(&input[..wrapped], &mut buffer),
            Err(why),
            "{wrapped}"
        );
        assert!(buffer.iter().all(|&b| b == 0x5a));
    }
}
