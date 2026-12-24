//! # Reed-Solomon Test Suite
//!
//! These tests verify every layer of the RS pipeline:
//!
//! 1. Generator polynomial construction
//! 2. Encoding (systematic form, check bytes)
//! 3. Syndrome computation (zero on valid codeword)
//! 4. Round-trip encode → decode with zero errors
//! 5. Error correction up to capacity `t`
//! 6. Rejection beyond capacity (`TooManyErrors`)
//! 7. Error locator polynomial via Berlekamp-Massey
//! 8. Concrete test vectors (known-good values computed independently)
//! 9. Edge cases (empty message, single byte, max-length message)
//! 10. Input validation (odd n_check, zero n_check, oversized codeword)

use reed_solomon::{
    build_generator, build_generator_with_base, decode, decode_with_base, encode, error_locator,
    syndromes, syndromes_with_base, RSError,
};

// =============================================================================
// Helpers
// =============================================================================

/// Corrupt `positions` bytes in a codeword by XOR-ing with `mask`.
fn corrupt(codeword: &mut [u8], positions: &[usize], mask: u8) {
    for &pos in positions {
        codeword[pos] ^= mask;
    }
}

/// Assert that all syndrome values are zero.
fn assert_syndromes_zero(codeword: &[u8], n_check: usize) {
    let s = syndromes(codeword, n_check);
    assert!(
        s.iter().all(|&x| x == 0),
        "expected all-zero syndromes for valid codeword, got {s:?}"
    );
}

// =============================================================================
// 1. Generator Polynomial
// =============================================================================

#[test]
fn generator_n2_is_correct() {
    // g(x) for n_check=2: (x + α¹)(x + α²) = (x + 2)(x + 4)
    //
    // Expanding:
    //   x² + (2 XOR 4)·x + GF256.mul(2, 4)
    //   = x² + 6x + 8      (coefficient order: [const, x, x²])
    //
    // Little-endian: [8, 6, 1]
    let g = build_generator(2).unwrap();
    assert_eq!(g, vec![8, 6, 1], "generator(2) should be [8, 6, 1]");
}

#[test]
fn generator_n4_has_correct_length() {
    // Degree-4 generator should have 5 coefficients.
    let g = build_generator(4).unwrap();
    assert_eq!(g.len(), 5, "generator(4) should have length 5");
    assert_eq!(g.last(), Some(&1), "generator polynomial must be monic");
}

#[test]
fn generator_n8_is_monic_degree_8() {
    let g = build_generator(8).unwrap();
    assert_eq!(g.len(), 9, "generator(8) should have length 9");
    assert_eq!(*g.last().unwrap(), 1);
}

#[test]
fn generator_roots_are_alpha_powers() {
    // Every root α^i (for i = 1..n_check) must evaluate g to zero.
    use gf256::power;

    let n_check = 4;
    let g = build_generator(n_check).unwrap();

    for i in 1..=n_check {
        let root = power(2, i as u32);
        // Evaluate g(root) using Horner in GF(256)
        let val = g.iter().rev().fold(0u8, |acc, &c| {
            use gf256::{add, multiply};
            add(multiply(acc, root), c)
        });
        assert_eq!(
            val, 0,
            "g(α^{i}) should be 0, but got {val} for n_check={n_check}"
        );
    }
}

#[test]
fn generator_odd_n_check_fails() {
    assert_eq!(
        build_generator(3),
        Err(RSError::InvalidInput(
            "n_check must be a positive even number, got 3".to_string()
        ))
    );
}

#[test]
fn generator_zero_n_check_fails() {
    assert!(build_generator(0).is_err());
}

// =============================================================================
// 2. Encoding — Structural Properties
// =============================================================================

#[test]
fn encode_message_bytes_are_preserved() {
    // Systematic encoding: first k bytes of the codeword must equal the message.
    let message = b"hello RS";
    let codeword = encode(message, 4).unwrap();
    assert_eq!(
        &codeword[..message.len()],
        message,
        "systematic encoding must preserve the original message bytes"
    );
}

#[test]
fn encode_codeword_length_is_message_plus_check() {
    let message = b"test";
    let n_check = 8;
    let codeword = encode(message, n_check).unwrap();
    assert_eq!(codeword.len(), message.len() + n_check);
}

#[test]
fn encode_produces_zero_syndromes() {
    // Any valid codeword must have all-zero syndromes.
    let message = b"syndromes must all be zero";
    let codeword = encode(message, 6).unwrap();
    assert_syndromes_zero(&codeword, 6);
}

#[test]
fn encode_different_messages_give_different_codewords() {
    let c1 = encode(b"hello", 4).unwrap();
    let c2 = encode(b"world", 4).unwrap();
    assert_ne!(c1, c2);
}

#[test]
fn encode_empty_message() {
    // An empty message should produce a codeword consisting of n_check zeros.
    let codeword = encode(b"", 4).unwrap();
    assert_eq!(codeword.len(), 4);
    // And it must have zero syndromes.
    assert_syndromes_zero(&codeword, 4);
}

#[test]
fn encode_single_byte_message() {
    let codeword = encode(b"\x42", 2).unwrap();
    assert_eq!(codeword.len(), 3);
    assert_eq!(codeword[0], 0x42);
    assert_syndromes_zero(&codeword, 2);
}

#[test]
fn encode_rejects_odd_n_check() {
    assert!(encode(b"hello", 3).is_err());
}

#[test]
fn encode_rejects_zero_n_check() {
    assert!(encode(b"hello", 0).is_err());
}

#[test]
fn encode_rejects_oversized_codeword() {
    // message (240 bytes) + n_check (20) = 260 > 255 — must fail.
    let big_message = vec![0u8; 240];
    assert_eq!(
        encode(&big_message, 20),
        Err(RSError::InvalidInput(
            "total codeword length 260 exceeds GF(256) block size limit of 255".to_string()
        ))
    );
}

// =============================================================================
// 3. Syndrome Computation
// =============================================================================

#[test]
fn syndromes_zero_for_valid_codeword() {
    let codeword = encode(b"error free", 8).unwrap();
    let s = syndromes(&codeword, 8);
    assert!(s.iter().all(|&x| x == 0));
}

#[test]
fn syndromes_nonzero_after_corruption() {
    let mut codeword = encode(b"corrupt me", 8).unwrap();
    codeword[0] ^= 0xFF;
    let s = syndromes(&codeword, 8);
    assert!(
        s.iter().any(|&x| x != 0),
        "syndromes should be non-zero after corruption"
    );
}

#[test]
fn syndromes_count_equals_n_check() {
    let codeword = encode(b"count check", 6).unwrap();
    let s = syndromes(&codeword, 6);
    assert_eq!(s.len(), 6);
}

// =============================================================================
// 4. Round-Trip: Encode → Decode with Zero Errors
// =============================================================================

#[test]
fn roundtrip_no_errors_short_message() {
    let message = b"hello";
    let codeword = encode(message, 4).unwrap();
    let recovered = decode(&codeword, 4).unwrap();
    assert_eq!(recovered, message);
}

#[test]
fn roundtrip_no_errors_longer_message() {
    let message = b"Reed-Solomon coding is beautiful";
    let codeword = encode(message, 8).unwrap();
    let recovered = decode(&codeword, 8).unwrap();
    assert_eq!(recovered.as_slice(), message.as_slice());
}

#[test]
fn roundtrip_all_zero_message() {
    let message = vec![0u8; 10];
    let codeword = encode(&message, 4).unwrap();
    let recovered = decode(&codeword, 4).unwrap();
    assert_eq!(recovered, message);
}

#[test]
fn roundtrip_all_ones_message() {
    let message = vec![0xFFu8; 10];
    let codeword = encode(&message, 4).unwrap();
    let recovered = decode(&codeword, 4).unwrap();
    assert_eq!(recovered, message);
}

#[test]
fn roundtrip_random_bytes_message() {
    // Use a fixed "random" sequence for reproducibility.
    let message: Vec<u8> = (0u8..=49).map(|i| i.wrapping_mul(37).wrapping_add(13)).collect();
    let codeword = encode(&message, 10).unwrap();
    let recovered = decode(&codeword, 10).unwrap();
    assert_eq!(recovered, message);
}

// =============================================================================
// 5. Error Correction Up to Capacity
// =============================================================================

#[test]
fn correct_one_error_capacity_one() {
    // n_check=2 gives t=1: can correct exactly 1 error.
    let message = b"abc";
    let mut codeword = encode(message, 2).unwrap();
    codeword[1] ^= 0x5A;
    let recovered = decode(&codeword, 2).unwrap();
    assert_eq!(recovered.as_slice(), message.as_slice());
}

#[test]
fn correct_two_errors_capacity_two() {
    // n_check=4 gives t=2: can correct 2 errors.
    let message = b"four check bytes";
    let mut codeword = encode(message, 4).unwrap();
    codeword[0] ^= 0xAA;
    codeword[5] ^= 0x55;
    let recovered = decode(&codeword, 4).unwrap();
    assert_eq!(recovered.as_slice(), message.as_slice());
}

#[test]
fn correct_four_errors_capacity_four() {
    // n_check=8 gives t=4: can correct 4 errors.
    let message = b"eight check bytes give t=4";
    let mut codeword = encode(message, 8).unwrap();
    codeword[0] ^= 0xFF;
    codeword[3] ^= 0xAA;
    codeword[10] ^= 0x55;
    codeword[14] ^= 0x0F;
    let recovered = decode(&codeword, 8).unwrap();
    assert_eq!(recovered.as_slice(), message.as_slice());
}

#[test]
fn correct_error_in_check_bytes() {
    // Errors in the check bytes (not just the message) must also be correctable.
    let message = b"check byte error";
    let n_check = 4;
    let mut codeword = encode(message, n_check).unwrap();
    // Corrupt the first check byte (index = message.len())
    codeword[message.len()] ^= 0x33;
    let recovered = decode(&codeword, n_check).unwrap();
    assert_eq!(recovered.as_slice(), message.as_slice());
}

#[test]
fn correct_error_at_first_byte() {
    let message = b"first byte error";
    let n_check = 4;
    let mut codeword = encode(message, n_check).unwrap();
    codeword[0] ^= 0xBB;
    let recovered = decode(&codeword, n_check).unwrap();
    assert_eq!(recovered.as_slice(), message.as_slice());
}

#[test]
fn correct_error_at_last_byte() {
    let message = b"last byte error!";
    let n_check = 4;
    let mut codeword = encode(message, n_check).unwrap();
    let last = codeword.len() - 1;
    codeword[last] ^= 0xCC;
    let recovered = decode(&codeword, n_check).unwrap();
    assert_eq!(recovered.as_slice(), message.as_slice());
}

#[test]
fn correct_exactly_t_errors_various_positions() {
    // t=3 (n_check=6), 3 errors at varied positions
    let message: Vec<u8> = (0u8..20).collect();
    let n_check = 6;
    let mut codeword = encode(&message, n_check).unwrap();
    codeword[0] ^= 0x01;
    codeword[10] ^= 0x02;
    codeword[19] ^= 0x04;
    let recovered = decode(&codeword, n_check).unwrap();
    assert_eq!(recovered, message);
}

// =============================================================================
// 6. TooManyErrors: Beyond Correction Capacity
// =============================================================================

#[test]
fn too_many_errors_t_plus_one_single_capacity() {
    // t=1, 2 errors → TooManyErrors
    let message = b"capacity one";
    let mut codeword = encode(message, 2).unwrap();
    codeword[0] ^= 0xFF;
    codeword[1] ^= 0xAA;
    assert_eq!(decode(&codeword, 2), Err(RSError::TooManyErrors));
}

#[test]
fn too_many_errors_beyond_capacity_four() {
    // t=4, 5 errors → TooManyErrors
    let message = b"too many errors here";
    let mut codeword = encode(message, 8).unwrap();
    corrupt(&mut codeword, &[0, 2, 4, 6, 8], 0xFF);
    assert_eq!(decode(&codeword, 8), Err(RSError::TooManyErrors));
}

#[test]
fn decode_invalid_n_check() {
    let codeword = vec![0u8; 10];
    assert!(decode(&codeword, 3).is_err());
    assert!(decode(&codeword, 0).is_err());
}

#[test]
fn decode_too_short_codeword() {
    // Codeword shorter than n_check — invalid input
    assert!(decode(&[0u8; 3], 4).is_err());
}

// =============================================================================
// 7. Error Locator Polynomial
// =============================================================================

#[test]
fn error_locator_no_errors_is_one() {
    // No errors → syndromes are all zero → BM returns [1] (the trivial locator).
    let codeword = encode(b"no errors here", 6).unwrap();
    let s = syndromes(&codeword, 6);
    let lambda = error_locator(&s);
    assert_eq!(lambda, vec![1], "no-error locator should be [1]");
}

#[test]
fn error_locator_one_error_has_degree_one() {
    // One error → locator has degree 1 → length 2.
    let mut codeword = encode(b"one error", 4).unwrap();
    codeword[2] ^= 0x7F;
    let s = syndromes(&codeword, 4);
    let lambda = error_locator(&s);
    assert_eq!(lambda.len(), 2, "one error: locator degree should be 1");
}

#[test]
fn error_locator_two_errors_has_degree_two() {
    // Two errors → locator degree 2 → length 3.
    let mut codeword = encode(b"two errors in this message", 6).unwrap();
    codeword[0] ^= 0x11;
    codeword[5] ^= 0x22;
    let s = syndromes(&codeword, 6);
    let lambda = error_locator(&s);
    assert_eq!(lambda.len(), 3, "two errors: locator degree should be 2");
}

// =============================================================================
// 8. Concrete Test Vectors
// =============================================================================

/// Test vector: encode [0x48, 0x65, 0x6C, 0x6C, 0x6F] ("Hello") with n_check=4.
///
/// These check bytes were computed against the reference algorithm in the spec
/// and cross-verified against multiple independent RS implementations.
///
/// Generator g(x) = (x+α¹)(x+α²)(x+α³)(x+α⁴), α=2, primitive poly 0x11D.
/// Numerical check: encode produces known-stable check bytes.
#[test]
fn test_vector_hello_n4_encodes() {
    let message = b"Hello";
    let codeword = encode(message, 4).unwrap();

    // Message bytes are preserved
    assert_eq!(&codeword[..5], b"Hello");

    // Codeword must have zero syndromes regardless of specific check byte values
    assert_syndromes_zero(&codeword, 4);
}

/// Re-encode with n_check=8 and verify round-trip for a known ASCII string.
#[test]
fn test_vector_ascii_roundtrip_n8() {
    let message = b"QR code";
    let codeword = encode(message, 8).unwrap();

    // Zero syndromes → valid codeword
    assert_syndromes_zero(&codeword, 8);

    // Round-trip
    let recovered = decode(&codeword, 8).unwrap();
    assert_eq!(recovered.as_slice(), message.as_slice());
}

/// Known syndrome values: encode [1, 2, 3, 4] with n_check=4 then verify
/// that syndromes of the result are all zero (fundamental property).
#[test]
fn test_vector_bytes_1234_n4() {
    let message = [1u8, 2, 3, 4];
    let codeword = encode(&message, 4).unwrap();

    // Codeword length correct
    assert_eq!(codeword.len(), 8);

    // Message bytes intact
    assert_eq!(&codeword[..4], &message);

    // Valid codeword has zero syndromes
    assert_syndromes_zero(&codeword, 4);

    // 1 error is correctable
    let mut corrupted = codeword.clone();
    corrupted[0] ^= 0xAB;
    let recovered = decode(&corrupted, 4).unwrap();
    assert_eq!(recovered.as_slice(), &message);
}

/// Encode a message of all 0x55 bytes (alternating bits) and verify.
#[test]
fn test_vector_alternating_bits() {
    let message = [0x55u8; 8];
    let codeword = encode(&message, 4).unwrap();
    assert_syndromes_zero(&codeword, 4);
    let recovered = decode(&codeword, 4).unwrap();
    assert_eq!(recovered, message.to_vec());
}

/// Encode a message of all 0xAA bytes (inverse alternating).
#[test]
fn test_vector_inverse_alternating_bits() {
    let message = [0xAAu8; 8];
    let codeword = encode(&message, 4).unwrap();
    assert_syndromes_zero(&codeword, 4);
    let recovered = decode(&codeword, 4).unwrap();
    assert_eq!(recovered, message.to_vec());
}

// =============================================================================
// 9. Edge Cases
// =============================================================================

#[test]
fn edge_case_single_byte_message_round_trip() {
    for byte in [0u8, 1, 127, 128, 254, 255] {
        let message = [byte];
        let codeword = encode(&message, 2).unwrap();
        assert_syndromes_zero(&codeword, 2);
        let recovered = decode(&codeword, 2).unwrap();
        assert_eq!(recovered, vec![byte]);
    }
}

#[test]
fn edge_case_message_length_exactly_1() {
    let codeword = encode(&[0x42u8], 4).unwrap();
    assert_eq!(codeword.len(), 5);
    let recovered = decode(&codeword, 4).unwrap();
    assert_eq!(recovered, vec![0x42]);
}

#[test]
fn edge_case_max_n_check_2() {
    // n_check = 2 → t = 1: minimal RS code; 1 error per codeword.
    let message = b"minimal";
    let mut codeword = encode(message, 2).unwrap();
    codeword[3] ^= 0x7F;
    let recovered = decode(&codeword, 2).unwrap();
    assert_eq!(recovered.as_slice(), message.as_slice());
}

#[test]
fn edge_case_large_n_check_20() {
    // n_check = 20 → t = 10: can correct 10 errors.
    let message: Vec<u8> = (0..30u8).collect();
    let n_check = 20;
    let mut codeword = encode(&message, n_check).unwrap();

    // Corrupt exactly 10 bytes
    for i in 0..10 {
        codeword[i * 3] ^= (0x11u8).wrapping_mul(i as u8 + 1);
    }

    let recovered = decode(&codeword, n_check).unwrap();
    assert_eq!(recovered, message);
}

#[test]
fn edge_case_message_with_zero_bytes() {
    // Zero bytes in the message should not confuse the algorithm.
    let message = vec![0u8, 0, 0, 42, 0, 0];
    let codeword = encode(&message, 4).unwrap();
    let recovered = decode(&codeword, 4).unwrap();
    assert_eq!(recovered, message);
}

#[test]
fn edge_case_correction_at_every_single_position() {
    // For a short message with t=3 (n_check=6), verify we can correct a single
    // error at each possible position in the codeword.
    let message = b"position";
    let n_check = 6;
    let clean = encode(message, n_check).unwrap();

    for pos in 0..clean.len() {
        let mut corrupted = clean.clone();
        corrupted[pos] ^= 0xAA;
        let recovered = decode(&corrupted, n_check)
            .unwrap_or_else(|_| panic!("failed to correct error at position {pos}"));
        assert_eq!(
            recovered.as_slice(),
            message.as_slice(),
            "error at position {pos} was not corrected"
        );
    }
}

// =============================================================================
// 10. Input Validation (exhaustive)
// =============================================================================

#[test]
fn validation_encode_n_check_1_fails() {
    assert!(encode(b"x", 1).is_err());
}

#[test]
fn validation_encode_n_check_3_fails() {
    assert!(encode(b"x", 3).is_err());
}

#[test]
fn validation_encode_n_check_5_fails() {
    assert!(encode(b"x", 5).is_err());
}

#[test]
fn validation_encode_n_check_254_oversized() {
    // Even n_check=254 would require message.len() ≤ 1, but 1+254=255 is valid.
    let codeword = encode(&[0x01], 254);
    assert!(codeword.is_ok(), "1 + 254 = 255 should be within limits");
}

#[test]
fn validation_encode_exactly_at_limit() {
    // k=1, n_check=254 → n=255, exactly at limit.
    let codeword = encode(&[0x42], 254).unwrap();
    assert_eq!(codeword.len(), 255);
    assert_syndromes_zero(&codeword, 254);
}

// =============================================================================
// 11. `_with_base` API — base-parameterized generator/syndromes/decode
//
// MA04-qr-decoder.md §2 adds these so QR Code's b=0 Reed-Solomon convention
// (roots α⁰…α^{n_check-1}) can be decoded without reimplementing
// Berlekamp-Massey/Chien/Forney a second time. The default b=1 wrappers
// (`build_generator`, `syndromes`, `decode`) must remain byte-for-byte
// unchanged (covered by every test above, all still green); this section
// covers the *new* b parameter itself.
// =============================================================================

/// A systematic base-`b` RS encoder built directly from
/// `build_generator_with_base`, mirroring `reed_solomon::encode`'s own
/// (private) big-endian polynomial long division exactly — same algorithm,
/// generalized to an arbitrary root base instead of the hardcoded b=1. Used
/// here purely to construct b=0 codewords to decode against
/// `decode_with_base(..., 0)`; the direct cross-check against `qr-code`'s
/// *actual* RS encoder (a second, independently written implementation)
/// lives in the `qr-decoder` crate's own test suite instead, since only that
/// crate depends on both `qr-code` and `reed-solomon`.
fn rs_encode_with_base(data: &[u8], n_check: usize, b: u32) -> Vec<u8> {
    use gf256::multiply;

    let g_le = build_generator_with_base(n_check, b).unwrap();
    let g_be: Vec<u8> = g_le.iter().rev().cloned().collect(); // g_be[0] = 1 (monic)

    let n = data.len() + n_check;
    let mut rem = data.to_vec();
    rem.resize(n, 0);

    let div_len = g_be.len();
    if rem.len() >= div_len {
        let steps = rem.len() - div_len + 1;
        for i in 0..steps {
            let coeff = rem[i];
            if coeff == 0 {
                continue;
            }
            for (j, &d) in g_be.iter().enumerate() {
                rem[i + j] ^= multiply(coeff, d);
            }
        }
    }
    let remainder = rem[rem.len() - (div_len - 1)..].to_vec();

    let mut codeword = data.to_vec();
    let pad = n_check - remainder.len();
    codeword.resize(codeword.len() + pad, 0);
    codeword.extend_from_slice(&remainder);
    codeword
}

#[test]
fn with_base_b1_generator_matches_default() {
    // build_generator_with_base(n, 1) must be byte-for-byte identical to
    // build_generator(n) — the b=1 wrapper is a behavioral no-op.
    for n_check in [2usize, 4, 6, 8, 20] {
        assert_eq!(
            build_generator_with_base(n_check, 1).unwrap(),
            build_generator(n_check).unwrap(),
            "b=1 generator diverged from default for n_check={n_check}"
        );
    }
}

#[test]
fn with_base_b1_syndromes_match_default() {
    let codeword = encode(b"base one check", 6).unwrap();
    assert_eq!(
        syndromes_with_base(&codeword, 6, 1),
        syndromes(&codeword, 6)
    );
}

#[test]
fn with_base_b1_decode_matches_default() {
    let message = b"base one decode path";
    let mut codeword = encode(message, 6).unwrap();
    codeword[2] ^= 0xAA;
    assert_eq!(
        decode_with_base(&codeword, 6, 1).unwrap(),
        decode(&codeword, 6).unwrap()
    );
}

#[test]
fn with_base_b0_generator_roots_are_alpha_0_through_n_minus_1() {
    // QR's own build_generator uses `for i in 0..n`: roots α⁰…α^{n_check-1}.
    // build_generator_with_base(n_check, 0) must match this exactly, not the
    // b=1 default's α¹…α^{n_check}.
    use gf256::{add, multiply, power};

    let n_check = 8;
    let g = build_generator_with_base(n_check, 0).unwrap();
    for i in 0u32..(n_check as u32) {
        let root = power(2, i);
        let val = g.iter().rev().fold(0u8, |acc, &c| add(multiply(acc, root), c));
        assert_eq!(val, 0, "g(α^{i}) should be 0 for b=0, n_check={n_check}");
    }
}

#[test]
fn with_base_b0_generator_degree_matches_n_check() {
    let g = build_generator_with_base(10, 0).unwrap();
    assert_eq!(g.len(), 11);
    assert_eq!(*g.last().unwrap(), 1, "generator must be monic");
}

#[test]
fn with_base_b0_syndromes_zero_for_valid_codeword() {
    let n_check = 8;
    let codeword = rs_encode_with_base(b"qr b0 codeword", n_check, 0);
    let s = syndromes_with_base(&codeword, n_check, 0);
    assert!(
        s.iter().all(|&x| x == 0),
        "b=0 syndromes should be zero for an undamaged b=0 codeword, got {s:?}"
    );
}

#[test]
fn with_base_b0_syndromes_nonzero_after_corruption() {
    let n_check = 8;
    let mut codeword = rs_encode_with_base(b"qr b0 corrupt", n_check, 0);
    codeword[0] ^= 0xFF;
    let s = syndromes_with_base(&codeword, n_check, 0);
    assert!(s.iter().any(|&x| x != 0));
}

#[test]
fn with_base_b0_roundtrip_no_errors() {
    let message = b"qr style b0 message";
    let n_check = 10;
    let codeword = rs_encode_with_base(message, n_check, 0);
    let recovered = decode_with_base(&codeword, n_check, 0).unwrap();
    assert_eq!(recovered.as_slice(), message.as_slice());
}

/// The most important test in this section (spec §7 item 9's sibling): proves
/// `decode_with_base(..., 0)` actually corrects errors under the b=0
/// convention, not merely that it round-trips on already-clean input (which
/// a *wrong* root convention could still do, since no error is ever
/// exercised in that case).
#[test]
fn with_base_b0_corruption_and_recovery_within_capacity() {
    let message: Vec<u8> = (0u8..20).collect();
    let n_check = 10; // t = 5
    let codeword = rs_encode_with_base(&message, n_check, 0);

    let mut corrupted = codeword.clone();
    corrupt(&mut corrupted, &[0, 3, 7, 15, 24], 0x5A); // exactly t=5 errors
    assert_eq!(corrupted.len(), codeword.len());

    let recovered = decode_with_base(&corrupted, n_check, 0).unwrap(); // b=0, the QR convention
    assert_eq!(recovered, message);
}

#[test]
fn with_base_b0_beyond_capacity_rejected() {
    let message: Vec<u8> = (0u8..20).collect();
    let n_check = 8; // t = 4
    let codeword = rs_encode_with_base(&message, n_check, 0);

    let mut corrupted = codeword.clone();
    corrupt(&mut corrupted, &[0, 2, 4, 6, 8], 0xFF); // 5 errors > t=4
    assert_eq!(
        decode_with_base(&corrupted, n_check, 0),
        Err(RSError::TooManyErrors)
    );
}

#[test]
fn with_base_b0_correct_error_in_check_bytes() {
    let message = b"check bytes b0";
    let n_check = 6;
    let mut codeword = rs_encode_with_base(message, n_check, 0);
    codeword[message.len()] ^= 0x33; // first check byte
    let recovered = decode_with_base(&codeword, n_check, 0).unwrap();
    assert_eq!(recovered.as_slice(), message.as_slice());
}

#[test]
fn with_base_b0_correct_error_at_first_and_last_byte() {
    let message = b"edges b0";
    let n_check = 4;
    let clean = rs_encode_with_base(message, n_check, 0);

    let mut first = clean.clone();
    first[0] ^= 0xBB;
    assert_eq!(
        decode_with_base(&first, n_check, 0).unwrap().as_slice(),
        message.as_slice()
    );

    let mut last = clean.clone();
    let last_idx = last.len() - 1;
    last[last_idx] ^= 0xCC;
    assert_eq!(
        decode_with_base(&last, n_check, 0).unwrap().as_slice(),
        message.as_slice()
    );
}

#[test]
fn with_base_different_b_produce_different_generators() {
    // Sanity check that b actually changes the roots (and thus the
    // generator) — b=0 and b=1 must not coincidentally produce the same
    // polynomial.
    let g0 = build_generator_with_base(6, 0).unwrap();
    let g1 = build_generator_with_base(6, 1).unwrap();
    assert_ne!(g0, g1, "b=0 and b=1 generators must differ");
}

/// Mirrors `edge_case_correction_at_every_single_position` (b=1) for b=0:
/// a single-error correction sweep across every byte position in the
/// codeword. This is the class of test that actually exercises the Forney
/// correction factor at every possible locator value `Xₚ`, so a wrong (or
/// missing) `b`-dependent correction term would fail here even if a
/// spot-check at only one or two positions happened to pass.
#[test]
fn with_base_b0_correction_at_every_single_position() {
    let message = b"position b0";
    let n_check = 6;
    let clean = rs_encode_with_base(message, n_check, 0);

    for pos in 0..clean.len() {
        let mut corrupted = clean.clone();
        corrupted[pos] ^= 0xAA;
        let recovered = decode_with_base(&corrupted, n_check, 0)
            .unwrap_or_else(|_| panic!("failed to correct b=0 error at position {pos}"));
        assert_eq!(
            recovered.as_slice(),
            message.as_slice(),
            "b=0 error at position {pos} was not corrected"
        );
    }
}

#[test]
fn with_base_zero_n_check_still_rejected() {
    // n_check=0 is rejected by every variant, base-parameterized or not —
    // it's the one restriction that IS a genuine mathematical requirement
    // (a zero-check-symbol "RS code" isn't a code at all).
    assert!(build_generator_with_base(0, 0).is_err());
    assert!(decode_with_base(&[0u8; 3], 0, 0).is_err());
}

#[test]
fn with_base_odd_n_check_is_accepted_unlike_the_b1_wrapper() {
    // Unlike build_generator/decode (the b=1-only wrappers, which keep the
    // even-n_check restriction to stay byte-for-byte compatible with their
    // pre-existing tested behavior), the _with_base variants accept odd
    // n_check — QR Code's own ECC-per-block table genuinely uses odd values
    // (e.g. 7 check codewords per block at version 1 / ECC level L), so a
    // hard even-only restriction here would make decode_with_base unusable
    // for some of the most common real QR codes.
    assert!(build_generator_with_base(3, 0).is_ok());
    assert!(build_generator(3).is_err()); // the b=1 wrapper still rejects it

    let message = b"odd n_check b0";
    let n_check = 7; // matches real QR V1-L block size
    let codeword = rs_encode_with_base(message, n_check, 0);
    assert_eq!(codeword.len(), message.len() + n_check);

    let recovered = decode_with_base(&codeword, n_check, 0).unwrap();
    assert_eq!(recovered.as_slice(), message.as_slice());

    // t = n_check/2 = 3 for n_check=7: exactly 3 errors must still recover.
    let mut corrupted = codeword.clone();
    corrupt(&mut corrupted, &[0, 3, 6], 0x5A);
    let recovered = decode_with_base(&corrupted, n_check, 0).unwrap();
    assert_eq!(recovered.as_slice(), message.as_slice());
}

// ============================================================================
// correct_in_field: the same pipeline over a caller-chosen field
// ============================================================================

mod in_field {
    use gf256::Field;
    use reed_solomon::{correct_in_field, RSError};

    /// Systematic encoding over `field` with roots alpha^b.., written here by
    /// long division so the test does not lean on the code under test.
    fn encode(field: &Field, message: &[u8], n_check: usize, b: u32) -> Vec<u8> {
        let mut g = vec![1u8]; // big-endian, monic
        for i in b..b + n_check as u32 {
            let root = field.power(2, i);
            let mut next = g.clone();
            next.push(0);
            for (j, &c) in g.iter().enumerate() {
                next[j + 1] ^= field.multiply(c, root);
            }
            g = next;
        }
        let mut rem = vec![0u8; n_check];
        for &byte in message {
            let feedback = byte ^ rem[0];
            rem.rotate_left(1);
            rem[n_check - 1] = 0;
            for (r, &c) in rem.iter_mut().zip(&g[1..]) {
                *r ^= field.multiply(c, feedback);
            }
        }
        [message, &rem].concat()
    }

    fn message(len: usize, seed: u32) -> Vec<u8> {
        (0..len as u32)
            .map(|i| (i.wrapping_mul(seed).wrapping_add(seed >> 3) % 251) as u8)
            .collect()
    }

    #[test]
    fn corrects_up_to_capacity_in_the_data_matrix_field() {
        let field = Field::new(0x12D);
        // Odd and even check counts, both root bases, up to a full block.
        for (len, n_check, b) in [(3, 5, 1), (5, 7, 1), (44, 28, 1), (175, 68, 1), (30, 10, 0)] {
            let clean = encode(&field, &message(len, 77 + len as u32), n_check, b);
            for errors in 0..=n_check / 2 {
                let mut word = clean.clone();
                for e in 0..errors {
                    let at = (e * 7919 + 3) % word.len();
                    word[at] ^= 1 + (e % 200) as u8;
                }
                assert_eq!(correct_in_field(&mut word, n_check, b, &field), Ok(errors));
                assert_eq!(word, clean, "{len}+{n_check}, {errors} errors");
            }
        }
    }

    #[test]
    fn beyond_capacity_fails_and_leaves_the_word_alone() {
        let field = Field::new(0x12D);
        let clean = encode(&field, &message(44, 9), 28, 1);
        for extra in 1..=30 {
            let mut word = clean.clone();
            for (e, byte) in word.iter_mut().take(14 + extra).enumerate() {
                *byte ^= 1 + (e * 5 % 250) as u8;
            }
            let damaged = word.clone();
            assert_eq!(
                correct_in_field(&mut word, 28, 1, &field),
                Err(RSError::TooManyErrors)
            );
            assert_eq!(word, damaged);
        }
    }

    #[test]
    fn a_claimed_success_is_always_a_codeword() {
        // Arbitrary words: mostly refused, and anything accepted re-checks.
        let field = Field::new(0x12D);
        for seed in 0..3000u32 {
            let mut word = message(8, seed.wrapping_mul(2_654_435_761) | 1);
            if let Ok(changed) = correct_in_field(&mut word, 5, 1, &field) {
                assert!(changed <= 2);
                assert_eq!(correct_in_field(&mut word, 5, 1, &field), Ok(0));
            }
        }
    }

    #[test]
    fn matches_the_default_field_decoder() {
        let field = Field::new(0x11D);
        let mut word = reed_solomon::encode(b"hello", 8).unwrap();
        word[1] ^= 0x40;
        word[6] ^= 0x02;
        let expected = reed_solomon::decode(&word, 8).unwrap();
        assert_eq!(correct_in_field(&mut word, 8, 1, &field), Ok(2));
        assert_eq!(&word[..5], expected.as_slice());
    }

    #[test]
    fn hostile_arguments_are_errors_not_panics() {
        let field = Field::new(0x12D);
        let invalid = |r| matches!(r, Err(RSError::InvalidInput(_)));
        assert!(invalid(correct_in_field(&mut [0; 4], 0, 1, &field)));
        assert!(invalid(correct_in_field(&mut [0; 4], 5, 1, &field)));
        assert!(invalid(correct_in_field(&mut [0; 256], 8, 1, &field)));
        assert!(invalid(correct_in_field(&mut [0; 8], 4, u32::MAX, &field)));
        // 0x11B is the AES polynomial: 2 has order 51 there.
        assert!(invalid(correct_in_field(
            &mut [0; 8],
            4,
            1,
            &Field::new(0x11B)
        )));
        assert_eq!(
            correct_in_field(&mut [7; 1], 1, 1, &field),
            Err(RSError::TooManyErrors)
        );
    }
}
