// ============================================================================
// ChaCha20-Poly1305 — Authenticated Encryption (RFC 8439)
// ============================================================================
//
// This crate implements ChaCha20-Poly1305 AEAD from scratch in pure Rust.
// It combines two primitives designed by Daniel J. Bernstein:
//
//   1. **ChaCha20** — a stream cipher built from ARX (Add, Rotate, XOR)
//      operations on 32-bit words. No lookup tables, no timing side channels.
//
//   2. **Poly1305** — a one-time MAC that computes a 16-byte authentication
//      tag using polynomial evaluation modulo the prime 2^130 - 5.
//
// Together they form an Authenticated Encryption with Associated Data (AEAD)
// scheme used in TLS 1.3, WireGuard, SSH, and Chrome/Android.
//
// ## Why ChaCha20 instead of AES?
//
// AES relies on hardware AES-NI instructions for speed and resistance to
// cache-timing attacks. ChaCha20 is fast in *pure software* on any CPU —
// it uses only additions, rotations, and XORs (no S-boxes, no lookup tables).
//
// ============================================================================

#![deny(unsafe_code)]

use coding_adventures_zeroize::{Zeroize, Zeroizing};
use core::fmt;

// ============================================================================
// Section 1: ChaCha20 Stream Cipher
// ============================================================================
//
// ChaCha20 generates a pseudorandom keystream by scrambling a 4x4 matrix
// of 32-bit words through 20 rounds of quarter-round operations.
//
// The state matrix layout:
//
//   ┌──────────┬──────────┬──────────┬──────────┐
//   │ const[0] │ const[1] │ const[2] │ const[3] │  "expand 32-byte k"
//   ├──────────┼──────────┼──────────┼──────────┤
//   │ key[0]   │ key[1]   │ key[2]   │ key[3]   │  256-bit key
//   ├──────────┼──────────┼──────────┼──────────┤
//   │ key[4]   │ key[5]   │ key[6]   │ key[7]   │  (continued)
//   ├──────────┼──────────┼──────────┼──────────┤
//   │ counter  │ nonce[0] │ nonce[1] │ nonce[2] │  32-bit counter + 96-bit nonce
//   └──────────┴──────────┴──────────┴──────────┘
//
// ============================================================================

/// The four 32-bit constants that form the first row of the ChaCha20 state.
/// They spell out "expand 32-byte k" in ASCII — a nothing-up-my-sleeve number
/// chosen by Bernstein to fill the state deterministically.
const CONSTANTS: [u32; 4] = [0x61707865, 0x3320646e, 0x79622d32, 0x6b206574];

/// Stable failures for the fixed-memory ChaCha20 boundary.
///
/// These categories retain no key, nonce, counter, input, output, or length
/// values.
#[derive(Debug, PartialEq, Eq)]
pub enum FixedChaCha20Error {
    /// Caller-owned output must have exactly the input length.
    OutputLengthMismatch,
    /// The requested blocks would exceed ChaCha20's 32-bit counter space.
    CounterExhausted,
}

impl fmt::Display for FixedChaCha20Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutputLengthMismatch => {
                formatter.write_str("ChaCha20 output length must equal input length")
            }
            Self::CounterExhausted => {
                formatter.write_str("ChaCha20 request exceeds the 32-bit block counter")
            }
        }
    }
}

impl std::error::Error for FixedChaCha20Error {}

/// Wipe-on-drop ownership for one key-derived ChaCha20 word state.
struct SecretWords([u32; 16]);

impl core::ops::Deref for SecretWords {
    type Target = [u32; 16];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl core::ops::DerefMut for SecretWords {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

#[allow(unsafe_code)]
#[unsafe(export_name = "coding_adventures_chacha20_secret_words_wipe_ir_audit")]
#[inline(never)]
fn wipe_secret_words(words: &mut [u32; 16]) {
    for word in words {
        word.zeroize();
    }
}

impl Drop for SecretWords {
    fn drop(&mut self) {
        wipe_secret_words(&mut self.0);
    }
}

/// Read a 32-bit little-endian word from a byte slice.
///
/// ChaCha20 works with 32-bit words stored in little-endian byte order.
/// For example, bytes [0x04, 0x03, 0x02, 0x01] become the word 0x01020304.
fn read_u32_le(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ])
}

/// Write a 32-bit little-endian word into a byte slice.
fn write_u32_le(data: &mut [u8], offset: usize, value: u32) {
    let bytes = value.to_le_bytes();
    data[offset..offset + 4].copy_from_slice(&bytes);
}

/// The ChaCha20 quarter round — the fundamental mixing operation.
///
/// It takes four 32-bit words (a, b, c, d) from the state and scrambles
/// them through four ARX steps:
///
///   a += b;  d ^= a;  d <<<= 16    (big rotation — coarse mixing)
///   c += d;  b ^= c;  b <<<= 12    (medium rotation)
///   a += b;  d ^= a;  d <<<= 8     (small rotation)
///   c += d;  b ^= c;  b <<<= 7     (smallest rotation)
///
/// The rotation amounts (16, 12, 8, 7) were chosen by Bernstein to
/// maximize diffusion: after a few quarter rounds, every output bit
/// depends on every input bit.
///
/// Rust's `wrapping_add` ensures we get modular 32-bit arithmetic
/// without overflow panics.
fn quarter_round(state: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    state[a] = state[a].wrapping_add(state[b]);
    state[d] ^= state[a];
    state[d] = state[d].rotate_left(16);

    state[c] = state[c].wrapping_add(state[d]);
    state[b] ^= state[c];
    state[b] = state[b].rotate_left(12);

    state[a] = state[a].wrapping_add(state[b]);
    state[d] ^= state[a];
    state[d] = state[d].rotate_left(8);

    state[c] = state[c].wrapping_add(state[d]);
    state[b] ^= state[c];
    state[b] = state[b].rotate_left(7);
}

/// Generate one 64-byte ChaCha20 keystream block.
///
/// The 20 rounds consist of 10 iterations, each performing:
///   - 4 "column" quarter rounds (down the columns of the 4x4 matrix)
///   - 4 "diagonal" quarter rounds (along the diagonals)
///
/// After all rounds, the original state is added back (mod 2^32) to
/// prevent an attacker from inverting the rounds.
// Index loops here mirror RFC 8439's block function (indexing the 16-word state
// and its serialization offsets `i*4`); keeping them indexed matches the spec.
#[allow(clippy::needless_range_loop)]
fn chacha20_block_into(key: &[u8; 32], nonce: &[u8; 12], counter: u32, output: &mut [u8; 64]) {
    // --- Initialize the 4x4 state matrix ---
    let mut state = SecretWords([0; 16]);

    // Row 0: constants
    state[0] = CONSTANTS[0];
    state[1] = CONSTANTS[1];
    state[2] = CONSTANTS[2];
    state[3] = CONSTANTS[3];

    // Row 1-2: key (8 words = 32 bytes)
    for i in 0..8 {
        state[4 + i] = read_u32_le(key, i * 4);
    }

    // Row 3: counter + nonce
    state[12] = counter;
    state[13] = read_u32_le(nonce, 0);
    state[14] = read_u32_le(nonce, 4);
    state[15] = read_u32_le(nonce, 8);

    // --- Save original state for the final addition ---
    let original = SecretWords(state.0);

    // --- 20 rounds (10 double-rounds) ---
    for _ in 0..10 {
        // Column rounds
        quarter_round(&mut state, 0, 4, 8, 12);
        quarter_round(&mut state, 1, 5, 9, 13);
        quarter_round(&mut state, 2, 6, 10, 14);
        quarter_round(&mut state, 3, 7, 11, 15);

        // Diagonal rounds
        quarter_round(&mut state, 0, 5, 10, 15);
        quarter_round(&mut state, 1, 6, 11, 12);
        quarter_round(&mut state, 2, 7, 8, 13);
        quarter_round(&mut state, 3, 4, 9, 14);
    }

    // --- Add original state back ---
    for i in 0..16 {
        state[i] = state[i].wrapping_add(original[i]);
    }

    // --- Serialize to 64 bytes (little-endian) ---
    for i in 0..16 {
        write_u32_le(output, i * 4, state[i]);
    }
}

fn chacha20_block(key: &[u8; 32], nonce: &[u8; 12], counter: u32) -> [u8; 64] {
    let mut output = [0u8; 64];
    chacha20_block_into(key, nonce, counter, &mut output);
    output
}

/// XOR input with the RFC 8439 ChaCha20 keystream into caller-owned output.
///
/// This fixed-memory boundary performs no allocation. It validates the exact
/// output length and the complete 32-bit block-counter range before changing
/// `output`, then derives through one reusable wipe-on-drop 64-byte keystream
/// owner. Both key-derived 16-word block states are wiped on every return.
/// The key and nonce remain caller-owned.
///
/// The number of rounds and every arithmetic operation are independent of key
/// and input-byte values. Loop counts depend only on the public input length.
/// This function is only the ChaCha20 stream primitive; it provides no
/// authentication and must not be used as an AEAD by itself. The caller must
/// also ensure that a key, nonce, and counter position are never reused.
///
/// # Errors
///
/// Returns [`FixedChaCha20Error::OutputLengthMismatch`] if the caller-owned
/// output does not exactly match the input length. Returns
/// [`FixedChaCha20Error::CounterExhausted`] if the requested blocks would wrap
/// the 32-bit counter. Either failure leaves `output` unchanged.
#[allow(unsafe_code)]
#[unsafe(export_name = "coding_adventures_chacha20_xor_fixed_ir_audit")]
pub fn chacha20_xor_fixed(
    input: &[u8],
    key: &[u8; 32],
    nonce: &[u8; 12],
    initial_counter: u32,
    output: &mut [u8],
) -> Result<(), FixedChaCha20Error> {
    if output.len() != input.len() {
        return Err(FixedChaCha20Error::OutputLengthMismatch);
    }

    let block_count = input.len().div_ceil(64) as u128;
    let available_blocks = u128::from(u32::MAX - initial_counter) + 1;
    if block_count > available_blocks {
        return Err(FixedChaCha20Error::CounterExhausted);
    }

    let mut keystream = Zeroizing::new([0u8; 64]);
    let mut offset = 0;
    let mut counter = initial_counter;
    while offset < input.len() {
        chacha20_block_into(key, nonce, counter, &mut keystream);
        let block_length = (input.len() - offset).min(64);
        for index in 0..block_length {
            output[offset + index] = input[offset + index] ^ keystream[index];
        }
        offset += block_length;
        if offset < input.len() {
            counter += 1;
        }
    }

    Ok(())
}

/// ChaCha20 stream cipher encryption (and decryption — they're the same).
///
/// ChaCha20 is a stream cipher: it generates a pseudorandom keystream
/// and XORs it with the plaintext. Since XOR is its own inverse,
/// encryption and decryption are the same operation.
///
/// For messages longer than 64 bytes, we generate multiple keystream
/// blocks by incrementing the counter. The last block may be partial.
pub fn chacha20_encrypt(
    plaintext: &[u8],
    key: &[u8; 32],
    nonce: &[u8; 12],
    counter: u32,
) -> Vec<u8> {
    let mut output = vec![0u8; plaintext.len()];
    let mut offset = 0;
    let mut current_counter = counter;

    while offset < plaintext.len() {
        let block = Zeroizing::new(chacha20_block(key, nonce, current_counter));
        current_counter = current_counter.wrapping_add(1);

        let remaining = plaintext.len() - offset;
        let bytes_to_process = remaining.min(64);

        for i in 0..bytes_to_process {
            output[offset + i] = plaintext[offset + i] ^ block[i];
        }

        offset += bytes_to_process;
    }

    output
}

// ============================================================================
// Section 2: Poly1305 Message Authentication Code
// ============================================================================
//
// Poly1305 is a one-time MAC: given a 32-byte key and a message, it produces
// a 16-byte authentication tag. "One-time" means each key must be used for
// exactly one message — reusing a key completely breaks security.
//
// The math: treat 16-byte message chunks as numbers and evaluate a polynomial
// modulo p = 2^130 - 5:
//
//   acc = 0
//   for each chunk c:
//     acc = (acc + c_with_0x01) * r  mod  p
//   tag = (acc + s) mod 2^128
//
// For the arithmetic, we need numbers up to about 130 bits. Rust's u128 can
// hold 128 bits, but we need 130+ bits for intermediate values. We use a
// pair of u128 values to represent a 256-bit intermediate during multiplication,
// or we can use a simpler approach: since r is clamped to have certain bits
// zero, the product fits within manageable bounds.
//
// Our approach: represent the accumulator as five 26-bit limbs, which allows
// us to use u64 arithmetic for multiplication without overflow. However, for
// clarity and correctness, we'll use a simpler approach with u128 and careful
// modular reduction.
//
// ============================================================================

// The prime modulus for Poly1305: p = 2^130 - 5.
//
// Since this doesn't fit in a u128 (which holds up to 2^128 - 1), we
// represent it conceptually and handle the modular arithmetic carefully.

/// Read a 128-bit little-endian value from a byte slice (up to 17 bytes).
/// Returns the value as a (high, low) pair where high holds overflow bits.
fn read_le_bytes_to_u128(data: &[u8]) -> u128 {
    let mut result: u128 = 0;
    for (i, &byte) in data.iter().enumerate() {
        result |= (byte as u128) << (i * 8);
    }
    result
}

/// Multiply two 130-bit values and reduce modulo 2^130 - 5.
///
/// Since r is at most 124 bits (after clamping) and acc is at most 131 bits,
/// their product can be up to 255 bits. We need to handle this carefully.
///
/// We split the accumulator into 5 limbs of 26 bits each and use u64
/// multiplication to avoid overflow. This is the standard approach used
/// in production Poly1305 implementations.
///
/// However, for educational clarity, we use a different approach: we represent
/// numbers as (high_2_bits, low_128_bits) and perform modular arithmetic
/// using the identity: 2^130 ≡ 5 (mod p).
///
/// Any number n can be written as n = n_high * 2^130 + n_low, and then
/// n mod p = n_low + n_high * 5 (mod p).
fn mod_multiply(a_lo: u128, a_hi: u8, r: u128) -> (u128, u8) {
    // We need to compute (a * r) mod (2^130 - 5).
    // a = a_hi * 2^128 + a_lo, where a_hi is at most 3 (2 bits).
    // r is at most 124 bits (after clamping).
    //
    // a * r = a_lo * r + a_hi * r * 2^128
    //
    // We compute a_lo * r using 128-bit multiplication with carry.

    // Split r and a_lo into 64-bit halves for multiplication
    let r_lo = r as u64 as u128;
    let r_hi = (r >> 64) as u64 as u128;

    let al_lo = a_lo as u64 as u128;
    let al_hi = (a_lo >> 64) as u64 as u128;

    // Compute a_lo * r in four 64x64->128 multiplications
    let t0 = al_lo * r_lo;
    let t1 = al_lo * r_hi;
    let t2 = al_hi * r_lo;
    let t3 = al_hi * r_hi;

    // Combine:
    // result = t0 + (t1 + t2) << 64 + t3 << 128
    let (mid, carry1) = t1.overflowing_add(t2);
    let carry1 = if carry1 { 1u128 << 64 } else { 0 };

    let (lo, carry2) = t0.overflowing_add(mid << 64);
    let hi = t3 + (mid >> 64) + carry1 + if carry2 { 1u128 } else { 0 };

    // Now add a_hi * r * 2^128
    let a_hi_r = (a_hi as u128) * r;
    let (hi, _) = hi.overflowing_add(a_hi_r);

    // We have a 256-bit result in (hi, lo).
    // Reduce modulo 2^130 - 5 using the identity: 2^130 ≡ 5 (mod p).
    //
    // Split into: value = bits[0..130) + bits[130..256) * 2^130
    // reduced = bits[0..130) + bits[130..256) * 5
    reduce_mod_p(lo, hi)
}

/// Reduce a 256-bit value (lo, hi) modulo 2^130 - 5.
///
/// The key insight: since p = 2^130 - 5, we have 2^130 ≡ 5 (mod p).
/// So any value can be split at the 130-bit boundary and the upper part
/// is multiplied by 5 and added to the lower part.
fn reduce_mod_p(lo: u128, hi: u128) -> (u128, u8) {
    // Extract bits [0..128) and [128..130) from lo
    let lo_128 = lo;
    // Extract bits [128..130) from lo and all of hi to form the upper part
    // The 256-bit number is: hi * 2^128 + lo
    // We want to split at bit 130:
    //   lower_130 = (lo & ((1<<130)-1))      -- but 130 bits doesn't fit in u128
    //   upper = (hi * 2^128 + lo) >> 130
    //
    // lower_130 = lo[0..128] + hi[0..2] * 2^128 (the low 130 bits)
    // upper_126 = hi >> 2 (the bits above 130)
    //
    // Wait, let me reconsider. The 256-bit value is hi:lo where:
    //   bit 0..127 = lo
    //   bit 128..255 = hi
    //
    // Split at bit 130:
    //   lower = bits 0..129 = lo[0..127] | hi[0..1] << 128
    //   upper = bits 130..255 = hi >> 2

    let lower_128 = lo_128;
    let lower_hi2 = (hi & 0x3) as u8; // bits 128-129
    // lower_130 = lower_hi2 * 2^128 + lower_128

    let upper = hi >> 2; // bits 130 and above

    // reduced = lower_130 + upper * 5
    let product = upper * 5;
    let (new_lo, carry) = lower_128.overflowing_add(product);
    let mut new_hi = lower_hi2 + if carry { 1 } else { 0 };

    // If new_hi >= 4, we have bits above 130 again — reduce once more
    // (at most one more reduction needed since upper*5 is much smaller)
    if new_hi >= 4 {
        let overflow = (new_hi >> 2) as u128;
        new_hi &= 0x3;
        let (new_lo2, carry2) = new_lo.overflowing_add(overflow * 5);
        if carry2 {
            new_hi += 1;
        }
        return (new_lo2, new_hi);
    }

    (new_lo, new_hi)
}

/// Add two 130-bit values represented as (lo: u128, hi: u8).
fn add_130(a_lo: u128, a_hi: u8, b_lo: u128, b_hi: u8) -> (u128, u8) {
    let (lo, carry) = a_lo.overflowing_add(b_lo);
    let hi = a_hi + b_hi + if carry { 1 } else { 0 };
    (lo, hi)
}

const POLY1305_MASK_26: u64 = (1 << 26) - 1;
const POLY1305_HIBIT: u64 = 1 << 24;

const POLY_R0: usize = 0;
const POLY_R1: usize = 1;
const POLY_R2: usize = 2;
const POLY_R3: usize = 3;
const POLY_R4: usize = 4;
const POLY_S1: usize = 5;
const POLY_S2: usize = 6;
const POLY_S3: usize = 7;
const POLY_S4: usize = 8;
const POLY_H0: usize = 9;
const POLY_H1: usize = 10;
const POLY_H2: usize = 11;
const POLY_H3: usize = 12;
const POLY_H4: usize = 13;
const POLY_PAD0: usize = 14;
const POLY_PAD1: usize = 15;
const POLY_PAD2: usize = 16;
const POLY_PAD3: usize = 17;
const POLY_D0: usize = 18;
const POLY_D1: usize = 19;
const POLY_D2: usize = 20;
const POLY_D3: usize = 21;
const POLY_D4: usize = 22;
const POLY_CARRY: usize = 23;

/// Wipe-on-drop ownership for Poly1305's clamped key limbs, accumulator,
/// addition pad, multiplication products, and carry workspace.
struct SecretPoly1305State([u64; 24]);

#[allow(unsafe_code)]
#[unsafe(export_name = "coding_adventures_poly1305_state_wipe_ir_audit")]
#[inline(never)]
fn wipe_poly1305_state(words: &mut [u64; 24]) {
    for word in words {
        word.zeroize();
    }
}

impl Drop for SecretPoly1305State {
    fn drop(&mut self) {
        wipe_poly1305_state(&mut self.0);
    }
}

fn read_u32_le_from_block(block: &[u8; 16], offset: usize) -> u64 {
    u64::from(u32::from_le_bytes([
        block[offset],
        block[offset + 1],
        block[offset + 2],
        block[offset + 3],
    ]))
}

fn initialize_poly1305_state(state: &mut SecretPoly1305State, key: &[u8; 32]) {
    state.0[POLY_R0] = u64::from(read_u32_le(key, 0)) & 0x3ff_ffff;
    state.0[POLY_R1] = (u64::from(read_u32_le(key, 3)) >> 2) & 0x3ff_ff03;
    state.0[POLY_R2] = (u64::from(read_u32_le(key, 6)) >> 4) & 0x3ff_c0ff;
    state.0[POLY_R3] = (u64::from(read_u32_le(key, 9)) >> 6) & 0x3f0_3fff;
    state.0[POLY_R4] = (u64::from(read_u32_le(key, 12)) >> 8) & 0x00f_ffff;

    state.0[POLY_S1] = state.0[POLY_R1] * 5;
    state.0[POLY_S2] = state.0[POLY_R2] * 5;
    state.0[POLY_S3] = state.0[POLY_R3] * 5;
    state.0[POLY_S4] = state.0[POLY_R4] * 5;

    state.0[POLY_PAD0] = u64::from(read_u32_le(key, 16));
    state.0[POLY_PAD1] = u64::from(read_u32_le(key, 20));
    state.0[POLY_PAD2] = u64::from(read_u32_le(key, 24));
    state.0[POLY_PAD3] = u64::from(read_u32_le(key, 28));
}

/// Absorb one already-padded Poly1305 block with a caller-selected high bit.
///
/// `hibit` is `1 << 24` for a complete 16-byte message block and zero for the
/// final partial block, whose explicit `0x01` byte is already present in
/// `block`. The arithmetic schedule and instruction count do not depend on
/// key, message-byte, or accumulator values.
#[allow(unsafe_code)]
#[unsafe(export_name = "coding_adventures_poly1305_process_block_ir_audit")]
#[inline(never)]
fn process_poly1305_block(state: &mut SecretPoly1305State, block: &[u8; 16], hibit: u64) {
    state.0[POLY_H0] += read_u32_le_from_block(block, 0) & POLY1305_MASK_26;
    state.0[POLY_H1] += (read_u32_le_from_block(block, 3) >> 2) & POLY1305_MASK_26;
    state.0[POLY_H2] += (read_u32_le_from_block(block, 6) >> 4) & POLY1305_MASK_26;
    state.0[POLY_H3] += (read_u32_le_from_block(block, 9) >> 6) & POLY1305_MASK_26;
    state.0[POLY_H4] += (read_u32_le_from_block(block, 12) >> 8) | hibit;

    state.0[POLY_D0] = state.0[POLY_H0] * state.0[POLY_R0]
        + state.0[POLY_H1] * state.0[POLY_S4]
        + state.0[POLY_H2] * state.0[POLY_S3]
        + state.0[POLY_H3] * state.0[POLY_S2]
        + state.0[POLY_H4] * state.0[POLY_S1];
    state.0[POLY_D1] = state.0[POLY_H0] * state.0[POLY_R1]
        + state.0[POLY_H1] * state.0[POLY_R0]
        + state.0[POLY_H2] * state.0[POLY_S4]
        + state.0[POLY_H3] * state.0[POLY_S3]
        + state.0[POLY_H4] * state.0[POLY_S2];
    state.0[POLY_D2] = state.0[POLY_H0] * state.0[POLY_R2]
        + state.0[POLY_H1] * state.0[POLY_R1]
        + state.0[POLY_H2] * state.0[POLY_R0]
        + state.0[POLY_H3] * state.0[POLY_S4]
        + state.0[POLY_H4] * state.0[POLY_S3];
    state.0[POLY_D3] = state.0[POLY_H0] * state.0[POLY_R3]
        + state.0[POLY_H1] * state.0[POLY_R2]
        + state.0[POLY_H2] * state.0[POLY_R1]
        + state.0[POLY_H3] * state.0[POLY_R0]
        + state.0[POLY_H4] * state.0[POLY_S4];
    state.0[POLY_D4] = state.0[POLY_H0] * state.0[POLY_R4]
        + state.0[POLY_H1] * state.0[POLY_R3]
        + state.0[POLY_H2] * state.0[POLY_R2]
        + state.0[POLY_H3] * state.0[POLY_R1]
        + state.0[POLY_H4] * state.0[POLY_R0];

    state.0[POLY_CARRY] = state.0[POLY_D0] >> 26;
    state.0[POLY_H0] = state.0[POLY_D0] & POLY1305_MASK_26;
    state.0[POLY_D1] += state.0[POLY_CARRY];
    state.0[POLY_CARRY] = state.0[POLY_D1] >> 26;
    state.0[POLY_H1] = state.0[POLY_D1] & POLY1305_MASK_26;
    state.0[POLY_D2] += state.0[POLY_CARRY];
    state.0[POLY_CARRY] = state.0[POLY_D2] >> 26;
    state.0[POLY_H2] = state.0[POLY_D2] & POLY1305_MASK_26;
    state.0[POLY_D3] += state.0[POLY_CARRY];
    state.0[POLY_CARRY] = state.0[POLY_D3] >> 26;
    state.0[POLY_H3] = state.0[POLY_D3] & POLY1305_MASK_26;
    state.0[POLY_D4] += state.0[POLY_CARRY];
    state.0[POLY_CARRY] = state.0[POLY_D4] >> 26;
    state.0[POLY_H4] = state.0[POLY_D4] & POLY1305_MASK_26;
    state.0[POLY_H0] += state.0[POLY_CARRY] * 5;
    state.0[POLY_CARRY] = state.0[POLY_H0] >> 26;
    state.0[POLY_H0] &= POLY1305_MASK_26;
    state.0[POLY_H1] += state.0[POLY_CARRY];
}

#[allow(unsafe_code)]
#[unsafe(export_name = "coding_adventures_poly1305_finalize_ir_audit")]
#[inline(never)]
fn finalize_poly1305(state: &mut SecretPoly1305State, output: &mut [u8; 16]) {
    state.0[POLY_CARRY] = state.0[POLY_H1] >> 26;
    state.0[POLY_H1] &= POLY1305_MASK_26;
    state.0[POLY_H2] += state.0[POLY_CARRY];
    state.0[POLY_CARRY] = state.0[POLY_H2] >> 26;
    state.0[POLY_H2] &= POLY1305_MASK_26;
    state.0[POLY_H3] += state.0[POLY_CARRY];
    state.0[POLY_CARRY] = state.0[POLY_H3] >> 26;
    state.0[POLY_H3] &= POLY1305_MASK_26;
    state.0[POLY_H4] += state.0[POLY_CARRY];
    state.0[POLY_CARRY] = state.0[POLY_H4] >> 26;
    state.0[POLY_H4] &= POLY1305_MASK_26;
    state.0[POLY_H0] += state.0[POLY_CARRY] * 5;
    state.0[POLY_CARRY] = state.0[POLY_H0] >> 26;
    state.0[POLY_H0] &= POLY1305_MASK_26;
    state.0[POLY_H1] += state.0[POLY_CARRY];

    state.0[POLY_D0] = state.0[POLY_H0] + 5;
    state.0[POLY_CARRY] = state.0[POLY_D0] >> 26;
    state.0[POLY_D0] &= POLY1305_MASK_26;
    state.0[POLY_D1] = state.0[POLY_H1] + state.0[POLY_CARRY];
    state.0[POLY_CARRY] = state.0[POLY_D1] >> 26;
    state.0[POLY_D1] &= POLY1305_MASK_26;
    state.0[POLY_D2] = state.0[POLY_H2] + state.0[POLY_CARRY];
    state.0[POLY_CARRY] = state.0[POLY_D2] >> 26;
    state.0[POLY_D2] &= POLY1305_MASK_26;
    state.0[POLY_D3] = state.0[POLY_H3] + state.0[POLY_CARRY];
    state.0[POLY_CARRY] = state.0[POLY_D3] >> 26;
    state.0[POLY_D3] &= POLY1305_MASK_26;
    state.0[POLY_D4] = state.0[POLY_H4]
        .wrapping_add(state.0[POLY_CARRY])
        .wrapping_sub(1 << 26);

    let select_reduced = (state.0[POLY_D4] >> 63).wrapping_sub(1);
    let select_original = !select_reduced;
    state.0[POLY_H0] = (state.0[POLY_H0] & select_original) | (state.0[POLY_D0] & select_reduced);
    state.0[POLY_H1] = (state.0[POLY_H1] & select_original) | (state.0[POLY_D1] & select_reduced);
    state.0[POLY_H2] = (state.0[POLY_H2] & select_original) | (state.0[POLY_D2] & select_reduced);
    state.0[POLY_H3] = (state.0[POLY_H3] & select_original) | (state.0[POLY_D3] & select_reduced);
    state.0[POLY_H4] = (state.0[POLY_H4] & select_original) | (state.0[POLY_D4] & select_reduced);

    state.0[POLY_D0] = ((state.0[POLY_H0] | (state.0[POLY_H1] << 26)) & 0xffff_ffff)
        .wrapping_add(state.0[POLY_PAD0]);
    state.0[POLY_D1] = (((state.0[POLY_H1] >> 6) | (state.0[POLY_H2] << 20)) & 0xffff_ffff)
        .wrapping_add(state.0[POLY_PAD1])
        .wrapping_add(state.0[POLY_D0] >> 32);
    state.0[POLY_D2] = (((state.0[POLY_H2] >> 12) | (state.0[POLY_H3] << 14)) & 0xffff_ffff)
        .wrapping_add(state.0[POLY_PAD2])
        .wrapping_add(state.0[POLY_D1] >> 32);
    state.0[POLY_D3] = (((state.0[POLY_H3] >> 18) | (state.0[POLY_H4] << 8)) & 0xffff_ffff)
        .wrapping_add(state.0[POLY_PAD3])
        .wrapping_add(state.0[POLY_D2] >> 32);

    output[0..4].copy_from_slice(&(state.0[POLY_D0] as u32).to_le_bytes());
    output[4..8].copy_from_slice(&(state.0[POLY_D1] as u32).to_le_bytes());
    output[8..12].copy_from_slice(&(state.0[POLY_D2] as u32).to_le_bytes());
    output[12..16].copy_from_slice(&(state.0[POLY_D3] as u32).to_le_bytes());
}

/// Compute a Poly1305 tag into caller-owned fixed memory.
///
/// This boundary performs no allocation. It uses the standard five 26-bit
/// limb construction, one reusable 16-byte block, and a fixed arithmetic
/// schedule for every admitted block. The conditional reduction is expressed
/// as mask selection rather than a branch on key-derived accumulator values.
/// All clamped key limbs, accumulator limbs, addition-pad words, multiplication
/// products, and carry workspace are retained in one wipe-on-drop owner. The
/// original one-time key and message remain caller-owned.
///
/// Poly1305 is a one-time authenticator: callers must never reuse `key` for a
/// different message. This primitive does not reserve keys, compare tags,
/// encrypt data, compose ChaCha20-Poly1305 AEAD, or authorize TLS record use.
#[allow(unsafe_code)]
#[unsafe(export_name = "coding_adventures_poly1305_mac_fixed_ir_audit")]
pub fn poly1305_mac_fixed(message: &[u8], key: &[u8; 32], output: &mut [u8; 16]) {
    let mut state = SecretPoly1305State([0; 24]);
    initialize_poly1305_state(&mut state, key);

    let mut block = Zeroizing::new([0u8; 16]);
    let mut offset = 0;
    while message.len() - offset >= 16 {
        block.copy_from_slice(&message[offset..offset + 16]);
        process_poly1305_block(&mut state, &block, POLY1305_HIBIT);
        offset += 16;
    }

    let remaining = message.len() - offset;
    if remaining != 0 {
        block.fill(0);
        block[..remaining].copy_from_slice(&message[offset..]);
        block[remaining] = 1;
        process_poly1305_block(&mut state, &block, 0);
    }

    finalize_poly1305(&mut state, output);
}

/// Compute a Poly1305 MAC tag for a message.
///
/// The key is split into two halves:
///   - r (bytes 0-15): the multiplier, with certain bits "clamped" to zero
///   - s (bytes 16-31): added at the end to hide the internal state
///
/// Clamping r ensures it has a specific algebraic structure that makes
/// the MAC provably secure.
pub fn poly1305_mac(message: &[u8], key: &[u8; 32]) -> [u8; 16] {
    // --- Extract and clamp r ---
    let mut r_bytes = [0u8; 16];
    r_bytes.copy_from_slice(&key[0..16]);

    // Clamp: clear specific bits to constrain r's algebraic properties
    r_bytes[3] &= 0x0f;
    r_bytes[7] &= 0x0f;
    r_bytes[11] &= 0x0f;
    r_bytes[15] &= 0x0f;
    r_bytes[4] &= 0xfc;
    r_bytes[8] &= 0xfc;
    r_bytes[12] &= 0xfc;

    let r = read_le_bytes_to_u128(&r_bytes);

    // --- Extract s (last 16 bytes, little-endian) ---
    let s = read_le_bytes_to_u128(&key[16..32]);

    // --- Process message in 16-byte chunks ---
    let mut acc_lo: u128 = 0;
    let mut acc_hi: u8 = 0;

    let mut i = 0;
    while i < message.len() {
        let end = (i + 16).min(message.len());
        let chunk = &message[i..end];
        let chunk_len = chunk.len();

        // Convert chunk to little-endian number and append 0x01 byte.
        // The 0x01 byte ensures all-zero chunks still contribute.
        let mut n_lo = read_le_bytes_to_u128(chunk);
        let mut n_hi: u8 = 0;

        // Place the 0x01 bit at position (chunk_len * 8)
        if chunk_len < 16 {
            n_lo |= 1u128 << (chunk_len * 8);
        } else {
            // chunk_len == 16, so bit 128
            n_hi = 1;
        }

        // acc = (acc + n) * r mod p
        let (sum_lo, sum_hi) = add_130(acc_lo, acc_hi, n_lo, n_hi);
        let (new_lo, new_hi) = mod_multiply(sum_lo, sum_hi, r);
        acc_lo = new_lo;
        acc_hi = new_hi;

        i += 16;
    }

    // --- Finalize: tag = (acc + s) mod 2^128 ---
    // We add s (a 128-bit value) and take only the low 128 bits.
    let tag = acc_lo.wrapping_add(s);

    // Convert tag to 16 bytes (little-endian)
    tag.to_le_bytes()
}

// ============================================================================
// Section 3: AEAD — Authenticated Encryption with Associated Data
// ============================================================================
//
// The AEAD construction (RFC 8439 Section 2.8) ties ChaCha20 and Poly1305
// together:
//
//   1. Derive a one-time Poly1305 key from ChaCha20(key, nonce, counter=0)
//   2. Encrypt plaintext with ChaCha20 starting at counter=1
//   3. Build MAC input: AAD || pad || ciphertext || pad || lengths
//   4. Compute tag = Poly1305(poly_key, mac_input)
//
// ============================================================================

/// Stable failures for the fixed-memory ChaCha20-Poly1305 AEAD boundary.
///
/// These categories retain no key, nonce, plaintext, ciphertext, tag,
/// associated-data, output, or observed-length values.
#[derive(Debug, PartialEq, Eq)]
pub enum FixedAeadError {
    /// Caller-owned output must have exactly the input length.
    OutputLengthMismatch,
    /// An input length cannot be represented by RFC 8439's 64-bit encoding.
    LengthOverflow,
    /// The plaintext or ciphertext would exceed ChaCha20 counter space.
    CounterExhausted,
    /// The supplied authentication tag did not match.
    AuthenticationFailed,
}

impl fmt::Display for FixedAeadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutputLengthMismatch => {
                formatter.write_str("AEAD output length must equal input length")
            }
            Self::LengthOverflow => {
                formatter.write_str("AEAD input length exceeds the RFC 8439 encoding")
            }
            Self::CounterExhausted => {
                formatter.write_str("AEAD request exceeds the ChaCha20 block counter")
            }
            Self::AuthenticationFailed => formatter.write_str("AEAD authentication failed"),
        }
    }
}

impl std::error::Error for FixedAeadError {}

fn validate_aead_request_lengths(
    input_length: usize,
    output_length: usize,
    aad_length: usize,
) -> Result<(u64, u64), FixedAeadError> {
    if output_length != input_length {
        return Err(FixedAeadError::OutputLengthMismatch);
    }

    let aad_length = u64::try_from(aad_length).map_err(|_| FixedAeadError::LengthOverflow)?;
    let input_length_u64 =
        u64::try_from(input_length).map_err(|_| FixedAeadError::LengthOverflow)?;

    let block_count = (input_length as u128).div_ceil(64);
    if block_count > u128::from(u32::MAX) {
        return Err(FixedAeadError::CounterExhausted);
    }

    Ok((aad_length, input_length_u64))
}

fn map_fixed_chacha20_error(error: FixedChaCha20Error) -> FixedAeadError {
    match error {
        FixedChaCha20Error::OutputLengthMismatch => FixedAeadError::OutputLengthMismatch,
        FixedChaCha20Error::CounterExhausted => FixedAeadError::CounterExhausted,
    }
}

fn derive_poly1305_key_into(key: &[u8; 32], nonce: &[u8; 12], output: &mut [u8; 32]) {
    let mut block = Zeroizing::new([0u8; 64]);
    chacha20_block_into(key, nonce, 0, &mut block);
    output.copy_from_slice(&block[..32]);
}

fn absorb_padded_aead_segment(state: &mut SecretPoly1305State, block: &mut [u8; 16], data: &[u8]) {
    let mut offset = 0;
    while data.len() - offset >= 16 {
        block.copy_from_slice(&data[offset..offset + 16]);
        process_poly1305_block(state, block, POLY1305_HIBIT);
        offset += 16;
    }

    let remaining = data.len() - offset;
    if remaining != 0 {
        block.fill(0);
        block[..remaining].copy_from_slice(&data[offset..]);
        process_poly1305_block(state, block, POLY1305_HIBIT);
    }
}

fn poly1305_aead_tag_fixed(
    aad: &[u8],
    ciphertext: &[u8],
    aad_length: u64,
    ciphertext_length: u64,
    poly1305_key: &[u8; 32],
    output: &mut [u8; 16],
) {
    let mut state = SecretPoly1305State([0; 24]);
    initialize_poly1305_state(&mut state, poly1305_key);

    let mut block = Zeroizing::new([0u8; 16]);
    absorb_padded_aead_segment(&mut state, &mut block, aad);
    absorb_padded_aead_segment(&mut state, &mut block, ciphertext);

    block[..8].copy_from_slice(&aad_length.to_le_bytes());
    block[8..].copy_from_slice(&ciphertext_length.to_le_bytes());
    process_poly1305_block(&mut state, &block, POLY1305_HIBIT);
    finalize_poly1305(&mut state, output);
}

#[allow(unsafe_code)]
#[unsafe(export_name = "coding_adventures_chacha20_poly1305_tag_equal_ir_audit")]
#[inline(never)]
fn tags_equal_constant_time(computed: &[u8; 16], supplied: &[u8; 16]) -> bool {
    let mut difference = 0u8;
    for index in 0..16 {
        difference |= computed[index] ^ supplied[index];
    }
    difference == 0
}

/// Encrypt and authenticate into exact caller-owned fixed memory.
///
/// This is the allocation-free RFC 8439 section 2.8 composition. It derives
/// the one-time Poly1305 key from ChaCha20 counter zero, encrypts with counter
/// one and above, and authenticates the exact padded AAD/ciphertext layout and
/// 64-bit little-endian lengths. The one-time key, its source block, Poly1305
/// state, and reusable MAC block are wiped on return. The original key, nonce,
/// plaintext, associated data, ciphertext, and tag remain caller-owned.
///
/// All public length and counter-range failures are checked before either
/// output changes. Callers must still guarantee unique key/nonce pairs.
/// This function does not reserve nonces, own traffic keys, enforce a TLS
/// record limit, frame records, or provide a TLS transport.
#[allow(unsafe_code)]
#[unsafe(export_name = "coding_adventures_chacha20_poly1305_encrypt_fixed_ir_audit")]
pub fn aead_encrypt_fixed(
    plaintext: &[u8],
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    ciphertext: &mut [u8],
    tag: &mut [u8; 16],
) -> Result<(), FixedAeadError> {
    let (aad_length, plaintext_length) =
        validate_aead_request_lengths(plaintext.len(), ciphertext.len(), aad.len())?;

    let mut poly1305_key = Zeroizing::new([0u8; 32]);
    derive_poly1305_key_into(key, nonce, &mut poly1305_key);

    chacha20_xor_fixed(plaintext, key, nonce, 1, ciphertext).map_err(map_fixed_chacha20_error)?;
    poly1305_aead_tag_fixed(
        aad,
        ciphertext,
        aad_length,
        plaintext_length,
        &poly1305_key,
        tag,
    );
    Ok(())
}

/// Authenticate and decrypt into exact caller-owned fixed memory.
///
/// The complete RFC 8439 tag is recomputed and all 16 bytes are compared with
/// a fixed schedule before any plaintext is released. Authentication failure,
/// output-length mismatch, encoded-length overflow, and counter exhaustion
/// leave `plaintext` unchanged. The recomputed tag and every key-derived
/// temporary have wipe-on-drop ownership.
///
/// Callers must still guarantee unique key/nonce pairs and must not treat this
/// primitive as TLS record framing, nonce reservation, record-limit policy, or
/// transport composition.
#[allow(unsafe_code)]
#[unsafe(export_name = "coding_adventures_chacha20_poly1305_decrypt_fixed_ir_audit")]
pub fn aead_decrypt_fixed(
    ciphertext: &[u8],
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    tag: &[u8; 16],
    plaintext: &mut [u8],
) -> Result<(), FixedAeadError> {
    let (aad_length, ciphertext_length) =
        validate_aead_request_lengths(ciphertext.len(), plaintext.len(), aad.len())?;

    let mut poly1305_key = Zeroizing::new([0u8; 32]);
    derive_poly1305_key_into(key, nonce, &mut poly1305_key);

    let mut computed_tag = Zeroizing::new([0u8; 16]);
    poly1305_aead_tag_fixed(
        aad,
        ciphertext,
        aad_length,
        ciphertext_length,
        &poly1305_key,
        &mut computed_tag,
    );
    if !tags_equal_constant_time(&computed_tag, tag) {
        return Err(FixedAeadError::AuthenticationFailed);
    }

    chacha20_xor_fixed(ciphertext, key, nonce, 1, plaintext).map_err(map_fixed_chacha20_error)
}

/// Pad data length to a 16-byte boundary.
fn pad16(length: usize) -> Vec<u8> {
    let remainder = length % 16;
    if remainder == 0 {
        Vec::new()
    } else {
        vec![0u8; 16 - remainder]
    }
}

/// Encode a number as 8 bytes little-endian (le64).
fn le64(value: u64) -> [u8; 8] {
    value.to_le_bytes()
}

/// Build the Poly1305 MAC input for AEAD (RFC 8439 Section 2.8).
///
///   AAD || pad16(AAD) || ciphertext || pad16(CT) || le64(len_AAD) || le64(len_CT)
fn build_mac_data(aad: &[u8], ciphertext: &[u8]) -> Vec<u8> {
    let mut data = Vec::new();
    data.extend_from_slice(aad);
    data.extend(pad16(aad.len()));
    data.extend_from_slice(ciphertext);
    data.extend(pad16(ciphertext.len()));
    data.extend_from_slice(&le64(aad.len() as u64));
    data.extend_from_slice(&le64(ciphertext.len() as u64));
    data
}

/// AEAD encryption: encrypt plaintext and produce an authentication tag.
///
/// Returns (ciphertext, tag) where tag is 16 bytes.
pub fn aead_encrypt(
    plaintext: &[u8],
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
) -> (Vec<u8>, [u8; 16]) {
    // Step 1: Generate one-time Poly1305 key using counter=0
    let poly_block = Zeroizing::new(chacha20_block(key, nonce, 0));
    let mut poly_key = Zeroizing::new([0u8; 32]);
    poly_key.copy_from_slice(&poly_block[0..32]);

    // Step 2: Encrypt plaintext with ChaCha20 starting at counter=1
    let ciphertext = chacha20_encrypt(plaintext, key, nonce, 1);

    // Step 3: Build MAC input and compute tag
    let mac_data = build_mac_data(aad, &ciphertext);
    let tag = poly1305_mac(&mac_data, &poly_key);

    (ciphertext, tag)
}

/// AEAD decryption: verify the tag and decrypt the ciphertext.
///
/// Returns `Some(plaintext)` if the tag is valid, or `None` if
/// authentication fails (ciphertext was tampered with).
pub fn aead_decrypt(
    ciphertext: &[u8],
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    tag: &[u8; 16],
) -> Option<Vec<u8>> {
    // Step 1: Generate one-time Poly1305 key
    let poly_block = Zeroizing::new(chacha20_block(key, nonce, 0));
    let mut poly_key = Zeroizing::new([0u8; 32]);
    poly_key.copy_from_slice(&poly_block[0..32]);

    // Step 2: Recompute the tag
    let mac_data = build_mac_data(aad, ciphertext);
    let computed_tag = poly1305_mac(&mac_data, &poly_key);

    // Step 3: Constant-time tag comparison
    let mut diff = 0u8;
    for i in 0..16 {
        diff |= computed_tag[i] ^ tag[i];
    }
    if diff != 0 {
        return None;
    }

    // Step 4: Decrypt
    Some(chacha20_encrypt(ciphertext, key, nonce, 1))
}

// ============================================================================
// Section 4: HChaCha20 + XChaCha20-Poly1305 AEAD
// ============================================================================
//
// The standard ChaCha20-Poly1305 AEAD uses a 96-bit (12-byte) nonce, which is
// dangerously short for random-nonce systems: the birthday bound on accidental
// reuse is only 2^48 messages.  XChaCha20-Poly1305 extends the nonce to 192
// bits (24 bytes) via a two-step construction:
//
//   1. HChaCha20(key, nonce[0..16]) -> 32-byte subkey
//   2. Run standard ChaCha20-Poly1305 with
//        chacha_key   = subkey
//        chacha_nonce = 0x00000000 || nonce[16..24]      (12 bytes)
//
// HChaCha20 is the ChaCha20 round function over a modified initial state:
// the 32-bit counter and 96-bit nonce are replaced by a single 128-bit nonce.
// After 20 rounds, the output is *NOT* added back to the original state;
// instead, we take state[0..4] and state[12..15] (32 bytes total) as the
// subkey.  That "no feed-forward" property is what makes HChaCha20 a PRF
// under the assumption that ChaCha20's round function is a pseudorandom
// permutation.
//
// Reference: draft-irtf-cfrg-xchacha (Arciszewski),
//            §2.2 (HChaCha20), §2.3 (XChaCha20-Poly1305), §A (test vectors).

/// HChaCha20 -- derive a 32-byte subkey from (key, 16-byte nonce).
///
/// Used as the first stage of XChaCha20-Poly1305 and of XChaCha20 on its
/// own.  Unlike `chacha20_block`, HChaCha20 does *not* add the original
/// state back after the 20 rounds -- instead it takes four words from
/// row 0 and four words from row 3 of the post-round state.  Those are
/// the rows that do NOT contain the key, which is what breaks any
/// trivial relationship between input and output.
pub fn hchacha20_subkey(key: &[u8; 32], nonce16: &[u8; 16]) -> [u8; 32] {
    let mut state = SecretWords([0; 16]);

    // Row 0: the four ChaCha20 constants ("expand 32-byte k").
    state[0] = CONSTANTS[0];
    state[1] = CONSTANTS[1];
    state[2] = CONSTANTS[2];
    state[3] = CONSTANTS[3];

    // Rows 1-2: 256-bit key.
    for i in 0..8 {
        state[4 + i] = read_u32_le(key, i * 4);
    }

    // Row 3: the full 128-bit input nonce (no counter in HChaCha20).
    for i in 0..4 {
        state[12 + i] = read_u32_le(nonce16, i * 4);
    }

    // 20 rounds, identical to ChaCha20's column/diagonal double-rounds.
    for _ in 0..10 {
        quarter_round(&mut state, 0, 4, 8, 12);
        quarter_round(&mut state, 1, 5, 9, 13);
        quarter_round(&mut state, 2, 6, 10, 14);
        quarter_round(&mut state, 3, 7, 11, 15);

        quarter_round(&mut state, 0, 5, 10, 15);
        quarter_round(&mut state, 1, 6, 11, 12);
        quarter_round(&mut state, 2, 7, 8, 13);
        quarter_round(&mut state, 3, 4, 9, 14);
    }

    // NO feed-forward.  Take state[0..4] (row 0, post-round) plus
    // state[12..16] (row 3, post-round) as the 32-byte subkey.
    let mut subkey = [0u8; 32];
    for i in 0..4 {
        write_u32_le(&mut subkey, i * 4, state[i]);
        write_u32_le(&mut subkey, 16 + i * 4, state[12 + i]);
    }
    subkey
}

/// XChaCha20 stream cipher -- 256-bit key + 192-bit (24-byte) nonce.
///
/// Derives a subkey via HChaCha20 using the first 16 bytes of the nonce,
/// then runs standard ChaCha20 with subkey and the 12-byte nonce
/// `[0, 0, 0, 0] || nonce[16..24]`.  Starting counter is caller-chosen.
pub fn xchacha20_encrypt(
    plaintext: &[u8],
    key: &[u8; 32],
    nonce24: &[u8; 24],
    counter: u32,
) -> Vec<u8> {
    let mut n16 = [0u8; 16];
    n16.copy_from_slice(&nonce24[0..16]);
    let subkey = Zeroizing::new(hchacha20_subkey(key, &n16));

    let mut n12: [u8; 12] = core::array::from_fn(|_| u8::default());
    // First 4 bytes of the ChaCha20 nonce are zeroed; last 8 bytes come
    // from the second half of the 24-byte XChaCha20 nonce.
    n12[4..12].copy_from_slice(&nonce24[16..24]);

    chacha20_encrypt(plaintext, &subkey, &n12, counter)
}

/// XChaCha20-Poly1305 AEAD encryption.
///
/// Returns `(ciphertext, 16-byte tag)`.  Matches the construction in
/// draft-irtf-cfrg-xchacha §2.3: derive a subkey with HChaCha20, then
/// run the RFC 8439 AEAD with that subkey and a 12-byte chacha nonce
/// of `[0,0,0,0] || nonce24[16..24]`.
pub fn xchacha20_poly1305_aead_encrypt(
    plaintext: &[u8],
    key: &[u8; 32],
    nonce24: &[u8; 24],
    aad: &[u8],
) -> (Vec<u8>, [u8; 16]) {
    let mut n16 = [0u8; 16];
    n16.copy_from_slice(&nonce24[0..16]);
    let subkey = Zeroizing::new(hchacha20_subkey(key, &n16));

    let mut n12: [u8; 12] = core::array::from_fn(|_| u8::default());
    n12[4..12].copy_from_slice(&nonce24[16..24]);

    aead_encrypt(plaintext, &subkey, &n12, aad)
}

/// XChaCha20-Poly1305 AEAD decryption.
///
/// Returns `Some(plaintext)` on a valid tag, or `None` on any
/// authentication failure.  Tag comparison is constant-time (delegated
/// to `aead_decrypt`).
pub fn xchacha20_poly1305_aead_decrypt(
    ciphertext: &[u8],
    key: &[u8; 32],
    nonce24: &[u8; 24],
    aad: &[u8],
    tag: &[u8; 16],
) -> Option<Vec<u8>> {
    let mut n16 = [0u8; 16];
    n16.copy_from_slice(&nonce24[0..16]);
    let subkey = Zeroizing::new(hchacha20_subkey(key, &n16));

    let mut n12: [u8; 12] = core::array::from_fn(|_| u8::default());
    n12[4..12].copy_from_slice(&nonce24[16..24]);

    aead_decrypt(ciphertext, &subkey, &n12, aad, tag)
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests;
