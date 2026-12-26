//! Published known answers. **None was read from the specification itself**:
//! every value below is copied second hand from open projects that quote it.
//!
//! Hash and keyed hash, Zigbee specification annex C.5 and C.6:
//! * A = `dresden-elektronik/phoscon-zbstack`, `test/test_crypto_hash.c` at
//!   `eb53a8b541b9` (BSD-3-Clause), "R23.1" Annex C: C.5.1 to C.5.4, C.5.6,
//!   C.6.1, C.6.2.
//! * B = `ARyaskov/panweave`, `panweave-security/src/mmo.rs` at
//!   `9b925f7a92a9` (Apache-2.0): all of the above and C.5.5.
//! * `tinygo-org/wireless`, `zigbee/security/security_test.go` at
//!   `dd35022ea136`, agrees on C.5.1, C.5.2 and C.6.1.
//!
//! C.5.5 rests on B alone.
//!
//! Install codes (each source is named at its vector). The first is described
//! by its source as the specification's own example; the others are vendor or
//! project examples, not specification vectors. No 6-byte or 12-byte code with
//! a published link key was found: those lengths are tested against this
//! crate's reference code only.

use coding_adventures_aes_mmo::{
    aes_mmo_hash, keyed_hash, keyed_hash_verify, AesMmo, InstallCode, InstallCodeError, MmoError,
};

fn hex(text: &str) -> Vec<u8> {
    let digits: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    assert!(digits.len().is_multiple_of(2));
    digits
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

/// `0, 1, 2, ...` from `from`, wrapping at 256.
fn counting(from: u8, len: usize) -> Vec<u8> {
    (0..len).map(|i| from.wrapping_add(i as u8)).collect()
}

#[test]
fn annex_c5_hashes() {
    for (name, message, digest) in [
        ("C.5.1", vec![0xc0], "ae3a102a28d43ee0d4a09e22788b206c"),
        (
            "C.5.2",
            counting(0xc0, 16),
            "a7977e88bc0b61e8210827109a228f2d",
        ),
        // The last short padding and the first long one.
        (
            "C.5.3",
            counting(0, 8191),
            "24ec2fe75bbffcb34789bc0610e7f165",
        ),
        (
            "C.5.4",
            counting(0, 8192),
            "dc6b0687f09f8607131c170b3bd31591",
        ),
        (
            "C.5.5",
            counting(0, 8201),
            "72c9b15e178aa843e4a16c58e33643a3",
        ),
        (
            "C.5.6",
            counting(0, 8202),
            "bc9828d59b2aa323daf20be5f2e66511",
        ),
    ] {
        assert_eq!(
            aes_mmo_hash(&message).unwrap().to_vec(),
            hex(digest),
            "{name}"
        );
        // The same in uneven pieces.
        let mut hash = AesMmo::new();
        for piece in message.chunks(37) {
            hash.update(piece);
        }
        assert_eq!(hash.finalize().unwrap().to_vec(), hex(digest), "{name}");
    }
}

#[test]
fn annex_c6_keyed_hashes() {
    for (name, key, message, out) in [
        (
            "C.6.1",
            counting(0x40, 16),
            vec![0xc0],
            "4512807bf94cb3400f0e2c25fb76e999",
        ),
        // A 32-byte key, hashed to a block first.
        (
            "C.6.2",
            counting(0x40, 32),
            counting(0xc0, 16),
            "a3b0079984bf1557f74a0d6387e0a11a",
        ),
    ] {
        let expected: [u8; 16] = hex(out).try_into().unwrap();
        assert_eq!(*keyed_hash(&key, &message).unwrap(), expected, "{name}");
        assert_eq!(keyed_hash_verify(&key, &message, &expected), Ok(()));
        assert_eq!(
            keyed_hash_verify(&key, b"other", &expected),
            Err(MmoError::TagMismatch)
        );
    }
    // C.6.2 also prints the hashed-down key.
    assert_eq!(
        aes_mmo_hash(&counting(0x40, 32)).unwrap().to_vec(),
        hex("22f40cbe1566accfeb7777e1c4a9bb43")
    );
}

#[test]
fn install_codes_give_their_link_keys() {
    for (code, key) in [
        // Code and CRC: Silicon Labs documentation, "Installation Code CRC".
        // Link key: nrfconnect/sdk-nrf pull request 31199 at 9c88cdf87288,
        // `aes_mmo_vectors.h`, which calls it the Zigbee specification's
        // example.
        (
            "83FED3407A939723A5C639B26916D505 C3B5",
            "66B6900981E1EE3CA4206B6B861C02BB",
        ),
        // Silicon Labs documentation, installation-code derived link key
        // example.
        (
            "88776655443322111122334455667788 D490",
            "FA8081CAAA41D5ADE9B5658799268B88",
        ),
        // zsmartsystems/com.zsmartsystems.zigbee at 42ba4d6922c6, `MmoHashTest.java`
        // (EPL-1.0): two 8-byte codes.
        ("1122334455667788 4AF7", "41618FC0C83B0E14A589954B16E31466"),
        ("83FED3407A939738 C552", "A833A77434F3BFBD7A7AB97942149287"),
    ] {
        let parsed = InstallCode::parse(&hex(code)).unwrap();
        assert_eq!(parsed.link_key().to_vec(), hex(key), "{code}");
    }
}

#[test]
fn a_mistyped_code_gives_no_key() {
    // The first code above with its CRC bytes swapped.
    assert_eq!(
        InstallCode::parse(&hex("83FED3407A939723A5C639B26916D505 B5C3")).err(),
        Some(InstallCodeError::Crc)
    );
    // The code without its CRC.
    assert_eq!(
        InstallCode::parse(&hex("83FED3407A939723A5C639B26916D505")).err(),
        Some(InstallCodeError::Length)
    );
    assert_eq!(
        InstallCode::parse(&[]).err(),
        Some(InstallCodeError::Length)
    );
}
