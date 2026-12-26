//! # coding_adventures_aes — AES block cipher (FIPS 197)
//!
//! AES (Advanced Encryption Standard) is the most widely deployed symmetric
//! encryption algorithm in the world. Published by NIST in 2001 as FIPS 197,
//! it replaced DES and is used in TLS/HTTPS, WPA2/WPA3 WiFi, disk encryption
//! (BitLocker, LUKS, FileVault), VPNs, and virtually every secure protocol.
//!
//! Designed by Joan Daemen and Vincent Rijmen (Rijndael), AES is a
//! Substitution-Permutation Network (SPN) — a fundamentally different structure
//! from DES's Feistel network. All bytes of the state are transformed on every
//! round, not just half.
//!
//! ## Architecture
//!
//! ```text
//! plaintext (16 bytes)
//!      │
//! AddRoundKey(state, round_key[0])       ← XOR with first key material
//!      │
//! ┌── Nr-1 full rounds ──────────────────────────────────────────────┐
//! │   SubBytes   — non-linear S-box substitution (GF(2^8) inverse)   │
//! │   ShiftRows  — cyclic row shifts (diffusion across columns)       │
//! │   MixColumns — GF(2^8) matrix multiply (diffusion across rows)   │
//! │   AddRoundKey — XOR with round key                               │
//! └───────────────────────────────────────────────────────────────────┘
//!      │
//! SubBytes + ShiftRows + AddRoundKey     ← final round (no MixColumns)
//!      │
//! ciphertext (16 bytes)
//! ```
//!
//! The state is a 4×4 matrix of bytes, indexed `state[row][col]`.
//!
//! ## GF(2^8) Connection
//!
//! AES arithmetic lives in GF(2^8) with irreducible polynomial:
//!   p(x) = x^8 + x^4 + x^3 + x + 1  =  0x11B
//!
//! The S-box maps each byte to its multiplicative inverse in GF(2^8), followed
//! by an affine transformation over GF(2). This is the only non-linear step.
//!
//! ## Key Sizes and Round Counts
//!
//! ```text
//! Key size   Nk (words)   Nr (rounds)   Round keys
//! 128 bits      4             10          11 × 16 bytes
//! 192 bits      6             12          13 × 16 bytes
//! 256 bits      8             14          15 × 16 bytes
//! ```
//!
//! ## Example
//!
//! ```
//! # // This example needs the default `std` feature.
//! # #[cfg(not(feature = "std"))]
//! # fn main() {}
//! # #[cfg(feature = "std")]
//! # fn main() {
//! use coding_adventures_aes::{encrypt_block, decrypt_block};
//! let key = [
//!     0x2b, 0x7e, 0x15, 0x16, 0x28, 0xae, 0xd2, 0xa6,
//!     0xab, 0xf7, 0x15, 0x88, 0x09, 0xcf, 0x4f, 0x3c,
//! ];
//! let plain = [
//!     0x32, 0x43, 0xf6, 0xa8, 0x88, 0x5a, 0x30, 0x8d,
//!     0x31, 0x31, 0x98, 0xa2, 0xe0, 0x37, 0x07, 0x34,
//! ];
//! let ct = encrypt_block(&plain, &key).unwrap();
//! assert_eq!(decrypt_block(&ct, &key).unwrap(), plain);
//! # }
//! ```

#![cfg_attr(all(not(test), not(feature = "std")), no_std)]
#![deny(unsafe_code)]
// Without the default `std` feature the crate is `no_std` and offers only
// [`aes128_encrypt_block_fixed`] and [`aes128_decrypt_block_fixed`]: the table-based, all-key-size interface needs
// `std` for its lazily built tables.

use coding_adventures_zeroize::Zeroizing;
#[cfg(feature = "std")]
use gf256::Field;
#[cfg(feature = "std")]
use std::sync::OnceLock;

// ─────────────────────────────────────────────────────────────────────────────
// AES GF(2^8) field — polynomial 0x11B = x^8 + x^4 + x^3 + x + 1
//
// This is distinct from the Reed-Solomon polynomial 0x11D used by gf256's
// top-level functions. We use the parameterized `Field` struct.
// ─────────────────────────────────────────────────────────────────────────────

/// Lazily-initialized (SBOX, INV_SBOX) pair.
///
/// `OnceLock` provides thread-safe one-time initialization. Both tables are
/// computed together since INV_SBOX is just the inverse of SBOX.
#[cfg(feature = "std")]
static SBOXES: OnceLock<([u8; 256], [u8; 256])> = OnceLock::new();

/// Get a reference to the global SBOX pair, initializing if needed.
#[cfg(feature = "std")]
fn get_sboxes() -> &'static ([u8; 256], [u8; 256]) {
    SBOXES.get_or_init(build_sboxes)
}

/// The AES S-box (256 bytes). Publicly accessible after lazy init.
///
/// Access via the `sbox()` helper, or read `SBOX` static after calling any
/// encrypt/decrypt function (which triggers initialization).
///
/// `SBOX[0x00] == 0x63`, `SBOX[0x01] == 0x7c`, etc. (FIPS 197 Figure 7)
#[cfg(feature = "std")]
pub fn sbox() -> &'static [u8; 256] {
    &get_sboxes().0
}

/// The AES inverse S-box (256 bytes).
///
/// `INV_SBOX[SBOX[b]] == b` for all b in 0..256.
#[cfg(feature = "std")]
pub fn inv_sbox() -> &'static [u8; 256] {
    &get_sboxes().1
}

// ─────────────────────────────────────────────────────────────────────────────
// S-box generation
//
// SubBytes maps each byte b to:
//   1. inv = b^{-1} in GF(2^8)  (0 maps to 0)
//   2. affine transformation: each bit s_i = b_i XOR b_{(i+4)%8} XOR ... XOR c_i
//      where c = 0x63 = 0110_0011
//
// This two-step design makes the S-box resistant to linear and differential
// cryptanalysis: the GF inverse ensures non-linearity; the affine transform
// eliminates fixed points (no byte maps to itself).
// ─────────────────────────────────────────────────────────────────────────────

/// AES affine transformation over GF(2).
///
/// For each bit position i (0 = LSB, 7 = MSB):
///   s_i = b_i XOR b_{(i+4)%8} XOR b_{(i+5)%8} XOR b_{(i+6)%8} XOR b_{(i+7)%8} XOR c_i
/// where c = 0x63.
///
/// Implemented via byte rotation and XOR — equivalent to the circulant matrix
/// form in FIPS 197 Section 5.1.1.
fn affine_transform(b: u8) -> u8 {
    // Circular left rotations of b by 1,2,3,4 positions
    let rot = |x: u8, n: u32| x.rotate_left(n);
    b ^ rot(b, 1) ^ rot(b, 2) ^ rot(b, 3) ^ rot(b, 4) ^ 0x63
}

/// Build the AES S-box and inverse S-box.
///
/// For each byte b (0..255):
///   1. Compute the multiplicative inverse in GF(2^8) with polynomial 0x11B
///      (0 has no inverse; it maps to 0 by convention).
///   2. Apply the AES affine transformation.
///
/// The inverse S-box is: INV_SBOX[SBOX[b]] = b.
#[cfg(feature = "std")]
fn build_sboxes() -> ([u8; 256], [u8; 256]) {
    let field = Field::new(0x11B);
    let mut sbox = [0u8; 256];
    for b in 0u8..=255 {
        let inv = if b == 0 { 0 } else { field.inverse(b) };
        sbox[b as usize] = affine_transform(inv);
    }
    let mut inv_sbox = [0u8; 256];
    for b in 0u8..=255 {
        inv_sbox[sbox[b as usize] as usize] = b;
    }
    (sbox, inv_sbox)
}

// ─────────────────────────────────────────────────────────────────────────────
// Round constants (Rcon) for the key schedule
//
// Rcon[i] = 2^{i-1} in GF(2^8) for i = 1..10 (AES-128 needs 10, AES-256 needs 7).
// These are the first byte of a 4-byte word [Rcon_i, 0, 0, 0].
// They break symmetry in the key schedule so that no two round keys are equal.
// ─────────────────────────────────────────────────────────────────────────────

/// Precomputed Rcon values for the key schedule.
/// Index 0 is unused (NIST is 1-indexed); indices 1..14 cover AES-256.
///
/// Rcon[i] = x^{i-1} in GF(2^8) with polynomial 0x11B.
#[cfg(feature = "std")]
const RCON: [u8; 15] = [
    0x00, // index 0 unused
    0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1B, 0x36, 0x6C, 0xD8, 0xAB, 0x4D,
];

// ─────────────────────────────────────────────────────────────────────────────
// Key schedule: expand_key
// ─────────────────────────────────────────────────────────────────────────────

/// Expand a 16-, 24-, or 32-byte AES key into round keys.
///
/// Returns a `Vec` of (Nr+1) round keys, each a `[[u8; 4]; 4]` state matrix.
/// The round key at index 0 is used in the initial AddRoundKey;
/// round key Nr is used in the final AddRoundKey.
///
/// ## Key Schedule Algorithm (FIPS 197 Section 5.2)
///
/// - Nk = key length in 32-bit words (4, 6, or 8)
/// - Nr = number of rounds (10, 12, or 14)
/// - Total words needed = 4 × (Nr + 1)
/// - `W[i] = W[i-1] XOR W[i-Nk]` for i not a multiple of Nk
/// - `W[i] = SubWord(RotWord(W[i-1])) XOR Rcon[i/Nk] XOR W[i-Nk]` when i mod Nk == 0
/// - `W[i] = SubWord(W[i-1]) XOR W[i-Nk]` when Nk=8 and i mod Nk == 4
///
/// ## Errors
///
/// Returns `Err` if `key.len()` is not 16, 24, or 32.
#[cfg(feature = "std")]
pub fn expand_key(key: &[u8]) -> Result<Vec<[[u8; 4]; 4]>, String> {
    let key_len = key.len();
    if key_len != 16 && key_len != 24 && key_len != 32 {
        return Err(format!(
            "AES key must be 16, 24, or 32 bytes; got {}",
            key_len
        ));
    }

    let sb = &get_sboxes().0;

    let nk = key_len / 4;
    let nr = match nk {
        4 => 10,
        6 => 12,
        8 => 14,
        _ => unreachable!(),
    };
    let total_words = 4 * (nr + 1);

    // W is a flat list of 4-byte words
    let mut w: Vec<[u8; 4]> = Vec::with_capacity(total_words);
    for i in 0..nk {
        let mut word = [0u8; 4];
        word.copy_from_slice(&key[4 * i..4 * i + 4]);
        w.push(word);
    }

    for i in nk..total_words {
        let mut temp = w[i - 1];
        if i % nk == 0 {
            // RotWord: left-rotate the 4 bytes
            temp = [temp[1], temp[2], temp[3], temp[0]];
            // SubWord: apply S-box to each byte
            temp = [
                sb[temp[0] as usize],
                sb[temp[1] as usize],
                sb[temp[2] as usize],
                sb[temp[3] as usize],
            ];
            // XOR with round constant
            temp[0] ^= RCON[i / nk];
        } else if nk == 8 && i % nk == 4 {
            // Extra SubWord for AES-256
            temp = [
                sb[temp[0] as usize],
                sb[temp[1] as usize],
                sb[temp[2] as usize],
                sb[temp[3] as usize],
            ];
        }
        let prev = w[i - nk];
        w.push([
            prev[0] ^ temp[0],
            prev[1] ^ temp[1],
            prev[2] ^ temp[2],
            prev[3] ^ temp[3],
        ]);
    }

    // Pack into (Nr+1) round keys, each a 4×4 state (column-major layout).
    // state[row][col] = w[4*rk + col][row]
    let mut round_keys = Vec::with_capacity(nr + 1);
    for rk in 0..=nr {
        let mut state = [[0u8; 4]; 4];
        for col in 0..4 {
            let word = w[4 * rk + col];
            for row in 0..4 {
                state[row][col] = word[row];
            }
        }
        round_keys.push(state);
    }
    Ok(round_keys)
}

// ─────────────────────────────────────────────────────────────────────────────
// State manipulation helpers
// ─────────────────────────────────────────────────────────────────────────────

/// Convert 16 bytes to AES state (4×4 column-major matrix).
///
/// AES loads bytes column by column:
/// ```text
/// state[row][col] = block[row + 4*col]
///
/// block[0]  block[4]  block[8]  block[12]
/// block[1]  block[5]  block[9]  block[13]
/// block[2]  block[6]  block[10] block[14]
/// block[3]  block[7]  block[11] block[15]
/// ```
#[cfg(feature = "std")]
fn bytes_to_state(block: &[u8; 16]) -> [[u8; 4]; 4] {
    let mut state = [[0u8; 4]; 4];
    for col in 0..4 {
        for row in 0..4 {
            state[row][col] = block[row + 4 * col];
        }
    }
    state
}

/// Convert AES state back to 16 bytes (column-major).
#[cfg(feature = "std")]
fn state_to_bytes(state: &[[u8; 4]; 4]) -> [u8; 16] {
    let mut out = [0u8; 16];
    for col in 0..4 {
        for row in 0..4 {
            out[row + 4 * col] = state[row][col];
        }
    }
    out
}

/// XOR state with round key (AddRoundKey step).
#[cfg(feature = "std")]
fn add_round_key(state: &[[u8; 4]; 4], round_key: &[[u8; 4]; 4]) -> [[u8; 4]; 4] {
    let mut out = [[0u8; 4]; 4];
    for r in 0..4 {
        for c in 0..4 {
            out[r][c] = state[r][c] ^ round_key[r][c];
        }
    }
    out
}

/// Replace each byte with its S-box value (SubBytes step).
#[cfg(feature = "std")]
fn sub_bytes(state: &[[u8; 4]; 4]) -> [[u8; 4]; 4] {
    let sb = &get_sboxes().0;
    let mut out = [[0u8; 4]; 4];
    for r in 0..4 {
        for c in 0..4 {
            out[r][c] = sb[state[r][c] as usize];
        }
    }
    out
}

/// Inverse SubBytes — apply inverse S-box.
#[cfg(feature = "std")]
fn inv_sub_bytes(state: &[[u8; 4]; 4]) -> [[u8; 4]; 4] {
    let isb = &get_sboxes().1;
    let mut out = [[0u8; 4]; 4];
    for r in 0..4 {
        for c in 0..4 {
            out[r][c] = isb[state[r][c] as usize];
        }
    }
    out
}

/// Cyclically shift row i left by i positions (ShiftRows step).
///
/// Row 0: no shift
/// Row 1: shift left 1
/// Row 2: shift left 2
/// Row 3: shift left 3
///
/// This ensures that after MixColumns, each output column is a function of
/// all four input columns — providing diffusion across the full state.
#[cfg(feature = "std")]
fn shift_rows(state: &[[u8; 4]; 4]) -> [[u8; 4]; 4] {
    let mut out = [[0u8; 4]; 4];
    for r in 0..4 {
        for c in 0..4 {
            out[r][c] = state[r][(c + r) % 4];
        }
    }
    out
}

/// Inverse ShiftRows — shift row i right by i positions.
#[cfg(feature = "std")]
fn inv_shift_rows(state: &[[u8; 4]; 4]) -> [[u8; 4]; 4] {
    let mut out = [[0u8; 4]; 4];
    for r in 0..4 {
        for c in 0..4 {
            // shift right by r = take from (c + 4 - r) % 4
            out[r][c] = state[r][(c + 4 - r) % 4];
        }
    }
    out
}

/// Multiply b by x (= 2) in GF(2^8) with AES polynomial 0x11B.
/// Equivalent to left-shift by 1, XOR 0x1B if bit 7 was set.
#[inline]
#[cfg(feature = "std")]
fn xtime(b: u8) -> u8 {
    let hi = b & 0x80;
    let shifted = b << 1;
    if hi != 0 {
        shifted ^ 0x1B
    } else {
        shifted
    }
}

/// Apply MixColumns to one 4-byte column.
///
/// Multiplies by the AES MixColumns matrix over GF(2^8):
/// ```text
/// [2 3 1 1]   [s0]
/// [1 2 3 1] × [s1]
/// [1 1 2 3]   [s2]
/// [3 1 1 2]   [s3]
/// ```
/// where 2·x = xtime(x) and 3·x = xtime(x) XOR x.
#[cfg(feature = "std")]
fn mix_col(col: [u8; 4]) -> [u8; 4] {
    let [s0, s1, s2, s3] = col;
    [
        xtime(s0) ^ (xtime(s1) ^ s1) ^ s2 ^ s3,
        s0 ^ xtime(s1) ^ (xtime(s2) ^ s2) ^ s3,
        s0 ^ s1 ^ xtime(s2) ^ (xtime(s3) ^ s3),
        (xtime(s0) ^ s0) ^ s1 ^ s2 ^ xtime(s3),
    ]
}

/// Apply InvMixColumns to one 4-byte column.
///
/// Multiplies by the AES InvMixColumns matrix:
/// ```text
/// [14  11  13   9]
/// [ 9  14  11  13]
/// [13   9  14  11]
/// [11  13   9  14]
/// ```
#[cfg(feature = "std")]
fn inv_mix_col(col: [u8; 4]) -> [u8; 4] {
    let [s0, s1, s2, s3] = col;
    // Use Russian-peasant (xtime chain) to compute multiplications
    let mul = |a: u8, b: u8| -> u8 {
        // Russian peasant multiplication in GF(2^8) AES field
        let mut result = 0u8;
        let mut aa = a;
        let mut bb = b;
        for _ in 0..8 {
            if bb & 1 != 0 {
                result ^= aa;
            }
            let hi = aa & 0x80;
            aa <<= 1;
            if hi != 0 {
                aa ^= 0x1B;
            }
            bb >>= 1;
        }
        result
    };
    [
        mul(0x0e, s0) ^ mul(0x0b, s1) ^ mul(0x0d, s2) ^ mul(0x09, s3),
        mul(0x09, s0) ^ mul(0x0e, s1) ^ mul(0x0b, s2) ^ mul(0x0d, s3),
        mul(0x0d, s0) ^ mul(0x09, s1) ^ mul(0x0e, s2) ^ mul(0x0b, s3),
        mul(0x0b, s0) ^ mul(0x0d, s1) ^ mul(0x09, s2) ^ mul(0x0e, s3),
    ]
}

/// Apply MixColumns to all 4 columns of the state.
#[cfg(feature = "std")]
fn mix_columns(state: &[[u8; 4]; 4]) -> [[u8; 4]; 4] {
    let mut out = [[0u8; 4]; 4];
    for col in 0..4 {
        let column = [state[0][col], state[1][col], state[2][col], state[3][col]];
        let mixed = mix_col(column);
        for row in 0..4 {
            out[row][col] = mixed[row];
        }
    }
    out
}

/// Apply InvMixColumns to all 4 columns of the state.
#[cfg(feature = "std")]
fn inv_mix_columns(state: &[[u8; 4]; 4]) -> [[u8; 4]; 4] {
    let mut out = [[0u8; 4]; 4];
    for col in 0..4 {
        let column = [state[0][col], state[1][col], state[2][col], state[3][col]];
        let mixed = inv_mix_col(column);
        for row in 0..4 {
            out[row][col] = mixed[row];
        }
    }
    out
}

// ─────────────────────────────────────────────────────────────────────────────
// Fixed-memory AES-128 encryption boundary
//
// The compatibility implementation above is intentionally close to the FIPS
// pseudocode, but its Vec-backed key schedule and secret-indexed S-box are not
// suitable for record protection. This second path keeps the same mathematics
// while making ownership and address patterns explicit: every copied secret has
// one fixed wipe-on-drop owner, and SubBytes performs fixed-work arithmetic
// instead of a table lookup.
// ─────────────────────────────────────────────────────────────────────────────

/// Multiply two bytes in AES's GF(2^8) field without data-dependent control
/// flow or memory access.
///
/// Each of the eight iterations consumes one multiplier bit. Turning that bit
/// into either `0x00` or `0xff` selects the multiplicand with arithmetic rather
/// than a branch. Reduction by `x^8 + x^4 + x^3 + x + 1` uses the same mask
/// construction for the previous high bit.
#[inline(always)]
fn gf256_mul_fixed(mut left: u8, mut right: u8) -> u8 {
    let mut product = 0u8;
    for _ in 0..8 {
        let multiplier_mask = 0u8.wrapping_sub(right & 1);
        product ^= left & multiplier_mask;

        let reduction_mask = 0u8.wrapping_sub(left >> 7);
        left = (left << 1) ^ (0x1b & reduction_mask);
        right >>= 1;
    }
    product
}

/// The inverse in AES's field, without indexing a table.
///
/// In a field of 256 elements, every non-zero `x` has inverse `x^254`. The
/// fixed square-and-multiply chain below also maps zero to zero, matching the
/// FIPS convention.
#[inline(always)]
fn gf256_inverse_fixed(value: u8) -> u8 {
    let x2 = gf256_mul_fixed(value, value);
    let x4 = gf256_mul_fixed(x2, x2);
    let x8 = gf256_mul_fixed(x4, x4);
    let x16 = gf256_mul_fixed(x8, x8);
    let x32 = gf256_mul_fixed(x16, x16);
    let x64 = gf256_mul_fixed(x32, x32);
    let x128 = gf256_mul_fixed(x64, x64);

    let x6 = gf256_mul_fixed(x2, x4);
    let x14 = gf256_mul_fixed(x6, x8);
    let x30 = gf256_mul_fixed(x14, x16);
    let x62 = gf256_mul_fixed(x30, x32);
    let x126 = gf256_mul_fixed(x62, x64);
    gf256_mul_fixed(x126, x128)
}

/// Compute the AES S-box without indexing a table: the field inverse, then the
/// affine transform, the same rotation/XOR circuit the educational table
/// builder uses.
#[inline(always)]
fn sbox_fixed(value: u8) -> u8 {
    affine_transform(gf256_inverse_fixed(value))
}

/// The inverse S-box, the same two steps undone in the other order: first the
/// inverse affine transform of FIPS 197 section 5.3.2,
/// `rotl(v,1) ^ rotl(v,3) ^ rotl(v,6) ^ 0x05`, then the field inverse.
#[inline(always)]
fn inv_sbox_fixed(value: u8) -> u8 {
    gf256_inverse_fixed(value.rotate_left(1) ^ value.rotate_left(3) ^ value.rotate_left(6) ^ 0x05)
}

/// Double one byte in AES's field without branching on its high bit.
#[inline(always)]
fn xtime_fixed(value: u8) -> u8 {
    (value << 1) ^ (0x1b & 0u8.wrapping_sub(value >> 7))
}

/// Expand a 16-byte AES-128 key into eleven contiguous 16-byte round keys.
///
/// `generated` and its divisibility test are public key-size bookkeeping. The
/// only secret transform is `sbox_fixed`, whose instruction and address pattern
/// is independent of the byte value.
///
/// Always inlined: the optimized-IR gate admits no helper call inside an
/// audited boundary, and two boundaries share this function.
#[inline(always)]
fn expand_aes128_key_fixed(key: &[u8; 16], expanded: &mut [u8; 176], temp: &mut [u8; 4]) {
    expanded[..16].copy_from_slice(key);
    let mut generated = 16usize;
    let mut round_constant = 1u8;

    while generated < expanded.len() {
        temp.copy_from_slice(&expanded[generated - 4..generated]);
        if generated.is_multiple_of(16) {
            temp.rotate_left(1);
            for byte in temp.iter_mut() {
                *byte = sbox_fixed(*byte);
            }
            temp[0] ^= round_constant;
            round_constant = xtime_fixed(round_constant);
        }

        for &byte in temp.iter() {
            expanded[generated] = expanded[generated - 16] ^ byte;
            generated += 1;
        }
    }
}

#[inline(always)]
fn add_round_key_fixed(state: &mut [u8; 16], round_key: &[u8]) {
    for index in 0..16 {
        state[index] ^= round_key[index];
    }
}

#[inline(always)]
fn sub_bytes_fixed(state: &mut [u8; 16]) {
    for byte in state.iter_mut() {
        *byte = sbox_fixed(*byte);
    }
}

/// Rotate the three non-zero AES rows using one reusable protected scratch
/// block. AES's flat representation is column-major: index = `4*column+row`.
#[inline(always)]
fn shift_rows_fixed(state: &mut [u8; 16], scratch: &mut [u8; 16]) {
    scratch.copy_from_slice(state);

    state[1] = scratch[5];
    state[5] = scratch[9];
    state[9] = scratch[13];
    state[13] = scratch[1];

    state[2] = scratch[10];
    state[6] = scratch[14];
    state[10] = scratch[2];
    state[14] = scratch[6];

    state[3] = scratch[15];
    state[7] = scratch[3];
    state[11] = scratch[7];
    state[15] = scratch[11];
}

/// Apply the fixed AES MixColumns matrix to all four columns.
#[inline(always)]
fn mix_columns_fixed(state: &mut [u8; 16], column: &mut [u8; 4]) {
    for start in (0..16).step_by(4) {
        column.copy_from_slice(&state[start..start + 4]);
        let s0 = column[0];
        let s1 = column[1];
        let s2 = column[2];
        let s3 = column[3];

        state[start] = xtime_fixed(s0) ^ (xtime_fixed(s1) ^ s1) ^ s2 ^ s3;
        state[start + 1] = s0 ^ xtime_fixed(s1) ^ (xtime_fixed(s2) ^ s2) ^ s3;
        state[start + 2] = s0 ^ s1 ^ xtime_fixed(s2) ^ (xtime_fixed(s3) ^ s3);
        state[start + 3] = (xtime_fixed(s0) ^ s0) ^ s1 ^ s2 ^ xtime_fixed(s3);
    }
}

/// Encrypt exactly one block with AES-128 using fixed memory and caller-owned
/// output.
///
/// This boundary is deliberately narrower than [`encrypt_block`]: exact array
/// types admit only a 16-byte key and one 16-byte block, so there is no failure
/// path or algorithm negotiation. It performs no allocation. The copied state,
/// 176-byte expanded key, and all reusable scratch buffers live in
/// [`Zeroizing`] owners and are observably scrubbed on normal return and panic.
/// The borrowed plaintext and key remain caller-owned and are not wiped here.
///
/// SubBytes uses a fixed-work arithmetic circuit, not the compatibility path's
/// secret-indexed global S-box. The ciphertext is copied directly into
/// `output`, so it never crosses the ABI return slot by value.
///
/// This is only AES-128 block encryption. It does not authenticate data,
/// construct nonces, compose GHASH/AES-GCM, enforce TLS record limits, or
/// provide TLS or HTTPS.
// Keep one stable Rust-ABI symbol for the optimized-IR security gate. This is
// not a promised C ABI.
#[allow(unsafe_code)]
#[unsafe(export_name = "coding_adventures_aes128_encrypt_fixed_ir_audit")]
#[inline(never)]
pub fn aes128_encrypt_block_fixed(plaintext: &[u8; 16], key: &[u8; 16], output: &mut [u8; 16]) {
    let mut expanded = Zeroizing::new([0u8; 176]);
    let mut state = Zeroizing::new([0u8; 16]);
    let mut key_temp = Zeroizing::new([0u8; 4]);
    let mut row_scratch = Zeroizing::new([0u8; 16]);
    let mut column = Zeroizing::new([0u8; 4]);

    state.copy_from_slice(plaintext);
    expand_aes128_key_fixed(key, &mut expanded, &mut key_temp);
    add_round_key_fixed(&mut state, &expanded[..16]);

    for round in 1..10 {
        sub_bytes_fixed(&mut state);
        shift_rows_fixed(&mut state, &mut row_scratch);
        mix_columns_fixed(&mut state, &mut column);
        let start = round * 16;
        add_round_key_fixed(&mut state, &expanded[start..start + 16]);
    }

    sub_bytes_fixed(&mut state);
    shift_rows_fixed(&mut state, &mut row_scratch);
    add_round_key_fixed(&mut state, &expanded[160..176]);
    output.copy_from_slice(&state[..]);
}

#[inline(always)]
fn inv_sub_bytes_fixed(state: &mut [u8; 16]) {
    for byte in state.iter_mut() {
        *byte = inv_sbox_fixed(*byte);
    }
}

/// [`shift_rows_fixed`] undone: each row rotates the other way.
#[inline(always)]
fn inv_shift_rows_fixed(state: &mut [u8; 16], scratch: &mut [u8; 16]) {
    scratch.copy_from_slice(state);

    state[5] = scratch[1];
    state[9] = scratch[5];
    state[13] = scratch[9];
    state[1] = scratch[13];

    state[10] = scratch[2];
    state[14] = scratch[6];
    state[2] = scratch[10];
    state[6] = scratch[14];

    state[15] = scratch[3];
    state[3] = scratch[7];
    state[7] = scratch[11];
    state[11] = scratch[15];
}

/// Apply the inverse MixColumns matrix, whose entries are 14, 11, 13 and 9.
///
/// Each product is built from three doublings `2b`, `4b`, `8b`:
/// `9b = 8b ^ b`, `11b = 8b ^ 2b ^ b`, `13b = 8b ^ 4b ^ b`,
/// `14b = 8b ^ 4b ^ 2b`.
#[inline(always)]
fn inv_mix_columns_fixed(state: &mut [u8; 16], column: &mut [u8; 4]) {
    for start in (0..16).step_by(4) {
        column.copy_from_slice(&state[start..start + 4]);
        for row in 0..4 {
            let mut mixed = 0u8;
            for offset in 0..4 {
                let b = column[(row + offset) % 4];
                let b2 = xtime_fixed(b);
                let b4 = xtime_fixed(b2);
                let b8 = xtime_fixed(b4);
                // The coefficient depends on the position, which is public.
                mixed ^= match offset {
                    0 => b8 ^ b4 ^ b2,
                    1 => b8 ^ b2 ^ b,
                    2 => b8 ^ b4 ^ b,
                    _ => b8 ^ b,
                };
            }
            state[start + row] = mixed;
        }
    }
}

/// Decrypt exactly one block with AES-128, the inverse of
/// [`aes128_encrypt_block_fixed`] with the same boundary: a 16-byte key, one
/// block, caller-owned output, no allocation, no secret-indexed table, and
/// every copied secret wiped on return and on panic.
///
/// It decrypts one block only and authenticates nothing: whoever calls it must
/// check integrity themselves (key wrap does).
// Keep one stable Rust-ABI symbol for the optimized-IR security gate. This is
// not a promised C ABI.
#[allow(unsafe_code)]
#[unsafe(export_name = "coding_adventures_aes128_decrypt_fixed_ir_audit")]
#[inline(never)]
pub fn aes128_decrypt_block_fixed(ciphertext: &[u8; 16], key: &[u8; 16], output: &mut [u8; 16]) {
    let mut expanded = Zeroizing::new([0u8; 176]);
    let mut state = Zeroizing::new([0u8; 16]);
    let mut key_temp = Zeroizing::new([0u8; 4]);
    let mut row_scratch = Zeroizing::new([0u8; 16]);
    let mut column = Zeroizing::new([0u8; 4]);

    state.copy_from_slice(ciphertext);
    expand_aes128_key_fixed(key, &mut expanded, &mut key_temp);
    add_round_key_fixed(&mut state, &expanded[160..176]);

    // FIPS 197 section 5.3: the round keys in reverse.
    for round in (1..10).rev() {
        inv_shift_rows_fixed(&mut state, &mut row_scratch);
        inv_sub_bytes_fixed(&mut state);
        let start = round * 16;
        add_round_key_fixed(&mut state, &expanded[start..start + 16]);
        inv_mix_columns_fixed(&mut state, &mut column);
    }

    inv_shift_rows_fixed(&mut state, &mut row_scratch);
    inv_sub_bytes_fixed(&mut state);
    add_round_key_fixed(&mut state, &expanded[..16]);
    output.copy_from_slice(&state[..]);
}

// ─────────────────────────────────────────────────────────────────────────────
// Core block cipher
// ─────────────────────────────────────────────────────────────────────────────

/// Encrypt a single 128-bit (16-byte) block with AES.
///
/// Supports all three key sizes:
///   - 16 bytes (AES-128): 10 rounds
///   - 24 bytes (AES-192): 12 rounds
///   - 32 bytes (AES-256): 14 rounds
///
/// ## Algorithm (FIPS 197 Section 5.1)
///
/// ```text
/// AddRoundKey(state, round_key[0])
/// for round = 1 to Nr-1:
///   SubBytes → ShiftRows → MixColumns → AddRoundKey
/// SubBytes → ShiftRows → AddRoundKey  (final round: no MixColumns)
/// ```
///
/// ## Errors
///
/// Returns `Err` if `block.len() != 16` or key length is not 16, 24, or 32.
///
/// ## Example
///
/// ```
/// use coding_adventures_aes::encrypt_block;
/// let key: Vec<u8> = (0..16).collect();
/// let plain = [0u8; 16];
/// let ct = encrypt_block(&plain, &key).unwrap();
/// assert_eq!(ct.len(), 16);
/// ```
#[cfg(feature = "std")]
pub fn encrypt_block(block: &[u8; 16], key: &[u8]) -> Result<[u8; 16], String> {
    let round_keys = expand_key(key)?;
    let nr = round_keys.len() - 1;

    let mut state = bytes_to_state(block);
    state = add_round_key(&state, &round_keys[0]);

    for round_key in &round_keys[1..nr] {
        state = sub_bytes(&state);
        state = shift_rows(&state);
        state = mix_columns(&state);
        state = add_round_key(&state, round_key);
    }

    // Final round: no MixColumns
    state = sub_bytes(&state);
    state = shift_rows(&state);
    state = add_round_key(&state, &round_keys[nr]);

    Ok(state_to_bytes(&state))
}

/// Decrypt a single 128-bit (16-byte) block with AES.
///
/// Unlike DES (Feistel), AES decryption is NOT the same circuit as encryption.
/// It uses the inverse of each operation, applied in reverse:
/// InvShiftRows → InvSubBytes → AddRoundKey → InvMixColumns.
///
/// (Note: AddRoundKey is its own inverse since XOR is self-inverse.)
///
/// ## Errors
///
/// Returns `Err` if `block.len() != 16` or key length is not 16, 24, or 32.
#[cfg(feature = "std")]
pub fn decrypt_block(block: &[u8; 16], key: &[u8]) -> Result<[u8; 16], String> {
    let round_keys = expand_key(key)?;
    let nr = round_keys.len() - 1;

    let mut state = bytes_to_state(block);
    state = add_round_key(&state, &round_keys[nr]);

    for rnd in (1..nr).rev() {
        state = inv_shift_rows(&state);
        state = inv_sub_bytes(&state);
        state = add_round_key(&state, &round_keys[rnd]);
        state = inv_mix_columns(&state);
    }

    // Final round
    state = inv_shift_rows(&state);
    state = inv_sub_bytes(&state);
    state = add_round_key(&state, &round_keys[0]);

    Ok(state_to_bytes(&state))
}

// ─────────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────────

/// Known answers for the block that exists without `std`, so that
/// `cargo test --no-default-features` checks it too.
#[cfg(test)]
mod fixed_known_answers {
    use super::{aes128_decrypt_block_fixed, aes128_encrypt_block_fixed, sbox_fixed};

    fn check(key: u128, plain: u128, cipher: u128) {
        let mut out = [0u8; 16];
        aes128_encrypt_block_fixed(&plain.to_be_bytes(), &key.to_be_bytes(), &mut out);
        assert_eq!(out, cipher.to_be_bytes());
        let mut back = [0u8; 16];
        aes128_decrypt_block_fixed(&out, &key.to_be_bytes(), &mut back);
        assert_eq!(back, plain.to_be_bytes());
    }

    /// The two fixed S-boxes undo each other on every byte.
    #[test]
    fn inverse_sbox_undoes_the_sbox() {
        for value in 0..=255u8 {
            assert_eq!(super::inv_sbox_fixed(sbox_fixed(value)), value);
        }
    }

    #[test]
    fn fips_197_appendix_b() {
        check(
            0x2b7e1516_28aed2a6_abf71588_09cf4f3c,
            0x3243f6a8_885a308d_313198a2_e0370734,
            0x3925841d_02dc09fb_dc118597_196a0b32,
        );
    }

    #[test]
    fn fips_197_appendix_c1() {
        check(
            0x00010203_04050607_08090a0b_0c0d0e0f,
            0x00112233_44556677_8899aabb_ccddeeff,
            0x69c4e0d8_6a7b0430_d8cdb780_70b4c55a,
        );
    }
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;

    fn h(s: &str) -> Vec<u8> {
        let s = s.replace(' ', "");
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    fn h16(s: &str) -> [u8; 16] {
        let v = h(s);
        let mut arr = [0u8; 16];
        arr.copy_from_slice(&v);
        arr
    }

    // ─── FIPS 197 Known-Answer Tests ────────────────────────────────────────

    #[test]
    fn aes128_fips_appendix_b_encrypt() {
        // FIPS 197 Appendix B
        let key = h("2b7e151628aed2a6abf7158809cf4f3c");
        let plain = h16("3243f6a8885a308d313198a2e0370734");
        assert_eq!(
            encrypt_block(&plain, &key).unwrap(),
            h16("3925841d02dc09fbdc118597196a0b32")
        );
    }

    #[test]
    fn aes128_fips_appendix_b_decrypt() {
        let key = h("2b7e151628aed2a6abf7158809cf4f3c");
        let ct = h16("3925841d02dc09fbdc118597196a0b32");
        assert_eq!(
            decrypt_block(&ct, &key).unwrap(),
            h16("3243f6a8885a308d313198a2e0370734")
        );
    }

    #[test]
    fn aes128_appendix_c1() {
        // FIPS 197 Appendix C.1
        let key = h("000102030405060708090a0b0c0d0e0f");
        let plain = h16("00112233445566778899aabbccddeeff");
        assert_eq!(
            encrypt_block(&plain, &key).unwrap(),
            h16("69c4e0d86a7b0430d8cdb78070b4c55a")
        );
    }

    /// The fixed inverse cipher against the table-based one, which shares no
    /// code with it.
    #[test]
    fn aes128_fixed_decrypt_matches_legacy_across_varied_inputs() {
        let mut x = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        };
        for _ in 0..10_000 {
            let key: [u8; 16] = std::array::from_fn(|_| next());
            let block: [u8; 16] = std::array::from_fn(|_| next());
            let mut fixed = [0u8; 16];
            aes128_decrypt_block_fixed(&block, &key, &mut fixed);
            assert_eq!(fixed, decrypt_block(&block, &key).unwrap());
        }
    }

    #[test]
    fn aes128_fixed_matches_existing_fips_vector() {
        // Reuse the existing FIPS 197 Appendix C.1 oracle rather than
        // introducing a separately generated expected value.
        let key = h16("000102030405060708090a0b0c0d0e0f");
        let plain = h16("00112233445566778899aabbccddeeff");
        let expected = h16("69c4e0d86a7b0430d8cdb78070b4c55a");
        let mut output = [0u8; 16];

        aes128_encrypt_block_fixed(&plain, &key, &mut output);

        assert_eq!(output, expected);
    }

    #[test]
    fn aes128_fixed_sbox_matches_all_legacy_table_entries() {
        for input in 0u8..=255 {
            assert_eq!(sbox_fixed(input), sbox()[input as usize]);
        }
    }

    #[test]
    fn aes128_fixed_matches_legacy_across_varied_inputs() {
        for seed in 0u8..=63 {
            let key = core::array::from_fn(|index| {
                seed.wrapping_mul(17)
                    .wrapping_add((index as u8).wrapping_mul(29))
            });
            let plain = core::array::from_fn(|index| {
                seed.rotate_left((index % 8) as u32)
                    .wrapping_add((index as u8).wrapping_mul(11))
            });
            let mut fixed = [0u8; 16];

            aes128_encrypt_block_fixed(&plain, &key, &mut fixed);

            assert_eq!(fixed, encrypt_block(&plain, &key).unwrap());
        }
    }

    #[test]
    fn aes192_fips_appendix_c2_encrypt() {
        // FIPS 197 Appendix C.2
        let key = h("000102030405060708090a0b0c0d0e0f1011121314151617");
        let plain = h16("00112233445566778899aabbccddeeff");
        assert_eq!(
            encrypt_block(&plain, &key).unwrap(),
            h16("dda97ca4864cdfe06eaf70a0ec0d7191")
        );
    }

    #[test]
    fn aes192_fips_appendix_c2_decrypt() {
        let key = h("000102030405060708090a0b0c0d0e0f1011121314151617");
        let ct = h16("dda97ca4864cdfe06eaf70a0ec0d7191");
        assert_eq!(
            decrypt_block(&ct, &key).unwrap(),
            h16("00112233445566778899aabbccddeeff")
        );
    }

    #[test]
    fn aes256_fips_vector_encrypt() {
        // From spec / SE01
        let key = h("603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4");
        let plain = h16("6bc1bee22e409f96e93d7e117393172a");
        assert_eq!(
            encrypt_block(&plain, &key).unwrap(),
            h16("f3eed1bdb5d2a03c064b5a7e3db181f8")
        );
    }

    #[test]
    fn aes256_fips_vector_decrypt() {
        let key = h("603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4");
        let ct = h16("f3eed1bdb5d2a03c064b5a7e3db181f8");
        assert_eq!(
            decrypt_block(&ct, &key).unwrap(),
            h16("6bc1bee22e409f96e93d7e117393172a")
        );
    }

    #[test]
    fn aes256_fips_appendix_c3() {
        // FIPS 197 Appendix C.3
        let key = h("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f");
        let plain = h16("00112233445566778899aabbccddeeff");
        let ct = h16("8ea2b7ca516745bfeafc49904b496089");
        assert_eq!(encrypt_block(&plain, &key).unwrap(), ct);
        assert_eq!(decrypt_block(&ct, &key).unwrap(), plain);
    }

    // ─── S-box properties ────────────────────────────────────────────────────

    #[test]
    fn sbox_length() {
        assert_eq!(sbox().len(), 256);
    }

    #[test]
    fn inv_sbox_length() {
        assert_eq!(inv_sbox().len(), 256);
    }

    #[test]
    fn sbox_is_bijection() {
        // S-box must be a permutation (all 256 outputs distinct).
        let mut seen = [false; 256];
        for &v in sbox().iter() {
            seen[v as usize] = true;
        }
        assert!(seen.iter().all(|&s| s), "S-box is not a bijection");
    }

    #[test]
    fn inv_sbox_is_bijection() {
        let mut seen = [false; 256];
        for &v in inv_sbox().iter() {
            seen[v as usize] = true;
        }
        assert!(seen.iter().all(|&s| s), "INV_SBOX is not a bijection");
    }

    #[test]
    fn sbox_inv_sbox_inverse() {
        // INV_SBOX[SBOX[b]] == b for all b
        let sb = sbox();
        let isb = inv_sbox();
        for b in 0u8..=255 {
            assert_eq!(isb[sb[b as usize] as usize], b, "failed at b={}", b);
        }
    }

    #[test]
    fn sbox_known_values_fips197_figure7() {
        // Spot-check against FIPS 197 Figure 7
        assert_eq!(sbox()[0x00], 0x63);
        assert_eq!(sbox()[0x01], 0x7c);
        assert_eq!(sbox()[0xff], 0x16);
        assert_eq!(sbox()[0x53], 0xed);
    }

    #[test]
    fn inv_sbox_known_values() {
        assert_eq!(inv_sbox()[0x63], 0x00);
        assert_eq!(inv_sbox()[0x7c], 0x01);
    }

    #[test]
    fn sbox_no_fixed_points() {
        // No byte maps to itself (the affine constant 0x63 prevents this).
        for b in 0u8..=255 {
            assert_ne!(sbox()[b as usize], b, "Fixed point at {:#04x}", b);
        }
    }

    // ─── Key schedule tests ──────────────────────────────────────────────────

    #[test]
    fn expand_key_aes128_round_count() {
        let key: Vec<u8> = (0..16).collect();
        assert_eq!(expand_key(&key).unwrap().len(), 11); // Nr+1 = 11
    }

    #[test]
    fn expand_key_aes192_round_count() {
        let key: Vec<u8> = (0..24).collect();
        assert_eq!(expand_key(&key).unwrap().len(), 13); // Nr+1 = 13
    }

    #[test]
    fn expand_key_aes256_round_count() {
        let key: Vec<u8> = (0..32).collect();
        assert_eq!(expand_key(&key).unwrap().len(), 15); // Nr+1 = 15
    }

    #[test]
    fn expand_key_round_key_shape() {
        for key_len in [16usize, 24, 32] {
            let key: Vec<u8> = (0..key_len as u8).collect();
            let rks = expand_key(&key).unwrap();
            for rk in &rks {
                assert_eq!(rk.len(), 4);
                for row in rk {
                    assert_eq!(row.len(), 4);
                }
            }
        }
    }

    #[test]
    fn expand_key_first_round_key_equals_key() {
        // The first round key must equal the key bytes (column-major).
        let key = h("2b7e151628aed2a6abf7158809cf4f3c");
        let rks = expand_key(&key).unwrap();
        let rk0 = rks[0];
        let reconstructed: Vec<u8> = (0..4)
            .flat_map(|col| (0..4).map(move |row| rk0[row][col]))
            .collect();
        assert_eq!(reconstructed, key);
    }

    #[test]
    fn expand_key_different_keys_differ() {
        let rks1 = expand_key(&(0..16u8).collect::<Vec<_>>()).unwrap();
        let rks2 = expand_key(&(1..17u8).collect::<Vec<_>>()).unwrap();
        assert_ne!(rks1[0], rks2[0]);
    }

    #[test]
    fn expand_key_invalid_length() {
        assert!(expand_key(&(0..15u8).collect::<Vec<_>>()).is_err());
        assert!(expand_key(&(0..17u8).collect::<Vec<_>>()).is_err());
        assert!(expand_key(&(0..20u8).collect::<Vec<_>>()).is_err());
    }

    // ─── Round-trip tests ────────────────────────────────────────────────────

    #[test]
    fn roundtrip_aes128_fips_vector() {
        let key = h("2b7e151628aed2a6abf7158809cf4f3c");
        let plain = h16("3243f6a8885a308d313198a2e0370734");
        let ct = encrypt_block(&plain, &key).unwrap();
        assert_eq!(decrypt_block(&ct, &key).unwrap(), plain);
    }

    #[test]
    fn roundtrip_aes192() {
        let key = h("000102030405060708090a0b0c0d0e0f1011121314151617");
        for start in (0u8..=240).step_by(16) {
            let plain: [u8; 16] = core::array::from_fn(|i| start.wrapping_add(i as u8));
            let ct = encrypt_block(&plain, &key).unwrap();
            assert_eq!(decrypt_block(&ct, &key).unwrap(), plain);
        }
    }

    #[test]
    fn roundtrip_aes256() {
        let key = h("603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4");
        for start in (0u8..=240).step_by(16) {
            let plain: [u8; 16] = core::array::from_fn(|i| start.wrapping_add(i as u8));
            let ct = encrypt_block(&plain, &key).unwrap();
            assert_eq!(decrypt_block(&ct, &key).unwrap(), plain);
        }
    }

    #[test]
    fn roundtrip_all_zeros() {
        for key_len in [16usize, 24, 32] {
            let key = vec![0u8; key_len];
            let plain = [0u8; 16];
            let ct = encrypt_block(&plain, &key).unwrap();
            assert_eq!(decrypt_block(&ct, &key).unwrap(), plain);
        }
    }

    #[test]
    fn roundtrip_all_ff() {
        for key_len in [16usize, 24, 32] {
            let key = vec![0xFFu8; key_len];
            let plain = [0xFFu8; 16];
            let ct = encrypt_block(&plain, &key).unwrap();
            assert_eq!(decrypt_block(&ct, &key).unwrap(), plain);
        }
    }

    #[test]
    fn roundtrip_identity_key_and_plain() {
        for key_len in [16usize, 24, 32] {
            let key: Vec<u8> = (0..key_len as u8).collect();
            let plain: [u8; 16] = core::array::from_fn(|i| i as u8);
            let ct = encrypt_block(&plain, &key).unwrap();
            assert_eq!(decrypt_block(&ct, &key).unwrap(), plain);
        }
    }

    #[test]
    fn avalanche_effect() {
        // Changing one plaintext bit should change many output bytes.
        let key: Vec<u8> = (0..16).collect();
        let plain1 = [0u8; 16];
        let mut plain2 = [0u8; 16];
        plain2[0] = 0x01;
        let ct1 = encrypt_block(&plain1, &key).unwrap();
        let ct2 = encrypt_block(&plain2, &key).unwrap();
        let diff_bits: u32 = ct1
            .iter()
            .zip(ct2.iter())
            .map(|(&a, &b)| (a ^ b).count_ones())
            .sum();
        assert!(
            diff_bits > 32,
            "Only {} bits differ — poor diffusion",
            diff_bits
        );
    }

    // ─── Error handling ──────────────────────────────────────────────────────

    #[test]
    fn encrypt_wrong_key_length() {
        let plain = [0u8; 16];
        assert!(encrypt_block(&plain, &(0..10u8).collect::<Vec<_>>()).is_err());
        assert!(encrypt_block(&plain, &(0..20u8).collect::<Vec<_>>()).is_err());
    }

    #[test]
    fn decrypt_wrong_key_length() {
        let ct = [0u8; 16];
        assert!(decrypt_block(&ct, &(0..15u8).collect::<Vec<_>>()).is_err());
        assert!(decrypt_block(&ct, &(0..17u8).collect::<Vec<_>>()).is_err());
    }

    // ─── Additional edge cases ───────────────────────────────────────────────

    #[test]
    fn encrypt_is_deterministic() {
        let key: Vec<u8> = (0..16).collect();
        let plain = [0xABu8; 16];
        assert_eq!(
            encrypt_block(&plain, &key).unwrap(),
            encrypt_block(&plain, &key).unwrap()
        );
    }

    #[test]
    fn different_keys_different_ciphertext() {
        let plain = [0u8; 16];
        let key1: Vec<u8> = (0..16u8).collect();
        let key2: Vec<u8> = (1..17u8).collect();
        assert_ne!(
            encrypt_block(&plain, &key1).unwrap(),
            encrypt_block(&plain, &key2).unwrap()
        );
    }

    #[test]
    fn different_plaintexts_different_ciphertext() {
        let key: Vec<u8> = (0..16).collect();
        let ct1 = encrypt_block(&[0u8; 16], &key).unwrap();
        let ct2 = encrypt_block(&[1u8; 16], &key).unwrap();
        assert_ne!(ct1, ct2);
    }
}
