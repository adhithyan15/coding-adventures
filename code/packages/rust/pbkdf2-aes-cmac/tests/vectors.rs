//! Known answers.
//!
//! RFC 8018 and RFC 4615 give no vector for the two together. The published
//! values used here are the three commissioning-key (PSKc) answers of the
//! OpenThread unit test `tests/unit/test_pskc.cpp` (BSD-3-Clause, read at
//! commit `fa9767c48286cbc10dd7560454ee86c4bc753ba7`); the last is the one that
//! test calls the example in the specification. They are second-hand: the
//! specification itself was not read.
//!
//! The salt of a PSKc is `"Thread" || extended PAN id || network name`, the
//! iteration count 16384 and the output 16 bytes.
//!
//! The other values were computed by `reference/pbkdf2_openssl.py`: a PBKDF2
//! loop written separately, over OpenSSL's CMAC. It also reproduces the three
//! published values.

use coding_adventures_pbkdf2_aes_cmac::derive;

fn hex<const N: usize>(text: &str) -> [u8; N] {
    assert_eq!(text.len(), 2 * N);
    core::array::from_fn(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).expect("hex"))
}

fn pskc(passphrase: &[u8], extended_pan_id: [u8; 8], network_name: &str) -> [u8; 16] {
    let salt = [b"Thread", &extended_pan_id[..], network_name.as_bytes()].concat();
    let mut out = [0u8; 16];
    derive(passphrase, &salt, 16_384, &mut out).expect("within limits");
    out
}

/// The shortest passphrase the protocol allows.
#[test]
fn published_pskc_with_the_minimum_passphrase() {
    assert_eq!(
        pskc(b"123456", [1, 2, 3, 4, 5, 6, 7, 8], "OpenThread"),
        hex("44988e22cf652eeeccd1e4c01d0154f8")
    );
}

/// The longest one, 255 bytes.
#[test]
fn published_pskc_with_the_maximum_passphrase() {
    let passphrase: Vec<u8> = b"12345678".iter().copied().cycle().take(255).collect();
    assert_eq!(
        pskc(&passphrase, [1, 2, 3, 4, 5, 6, 7, 8], "OpenThread"),
        hex("9e81bd35a253762f80ee04ff2fa285e9")
    );
}

/// The example attributed to the specification.
#[test]
fn published_pskc_example() {
    assert_eq!(
        pskc(
            b"12SECRETPASSWORD34",
            [0, 1, 2, 3, 4, 5, 6, 7],
            "Test Network"
        ),
        hex("c3f59368445a1b6106be420a706d4cc9")
    );
}

/// Password bytes `0, 1, 2, ..` and salt bytes `0x80, 0x81, ..`.
fn cross_check<const N: usize>(password: usize, salt: usize, iterations: u32, expected: &str) {
    let password: Vec<u8> = (0..password).map(|i| i as u8).collect();
    let salt: Vec<u8> = (0..salt).map(|i| (0x80 + i) as u8).collect();
    let mut out = [0u8; N];
    derive(&password, &salt, iterations, &mut out).expect("within limits");
    assert_eq!(out, hex::<N>(expected), "{}/{}", password.len(), salt.len());
}

/// A 16-byte password, one byte of output, partial and several blocks, and the
/// largest inputs.
#[test]
fn agrees_with_the_separately_written_reference() {
    cross_check::<16>(16, 8, 1_000, "2a272eb57974aa1ca25b4bd82c16146b");
    cross_check::<1>(1, 8, 1_000, "0c");
    cross_check::<17>(15, 16, 1_001, "425bb30c9470dd76e75f23a04b2cad04bd");
    cross_check::<32>(
        17,
        33,
        1_000,
        "6d3a20be18800680681087d1568eed9f6d84c20d8ec9ddacfdd62e36ebe5002d",
    );
    cross_check::<48>(
        64,
        100,
        2_000,
        "4a61c51e3f48d36989bd2512a24a2da9a43ed9c4ac9a1c3f7387a7ecc422f6c5\
         2c75c93c44583488cf209a85109cf7a4",
    );
    cross_check::<64>(
        1_024,
        1_024,
        1_000,
        "74b4872c5e6f7900d8f61d29f8b465c42b6e59cf6a961ae831d9fe24184d0d9e\
         b4c4fbb576a3c4de3d6db30d721390a91369930f48c73f8cbeaab5a7256025b7",
    );
}
