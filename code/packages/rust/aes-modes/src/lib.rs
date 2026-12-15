//! # coding_adventures_aes_modes — AES Modes of Operation
//!
//! A block cipher like AES operates on fixed 128-bit (16-byte) blocks. To
//! encrypt messages of arbitrary length, you need a **mode of operation** —
//! a recipe that describes how to chain multiple block-cipher calls together.
//!
//! The choice of mode is critical for security:
//!
//! ```text
//! Mode   | Security          | Properties
//! -------|-------------------|--------------------------------------------
//! ECB    | BROKEN            | Each block encrypted independently.
//!        |                   | Identical plaintext → identical ciphertext.
//! -------|-------------------|--------------------------------------------
//! CBC    | Legacy (padding   | XOR with previous ciphertext before encrypt.
//!        | oracle attacks)   | Requires unpredictable IV.
//! -------|-------------------|--------------------------------------------
//! CTR    | Modern, secure    | Stream cipher: encrypt counter, XOR plaintext.
//!        |                   | Parallelizable, no padding needed.
//! -------|-------------------|--------------------------------------------
//! GCM    | Modern, secure +  | CTR + GHASH authentication tag.
//!        | authenticated     | Gold standard for TLS 1.3.
//! ```
//!
//! ## Public API
//!
//! - `ecb_encrypt(plaintext, key) -> ciphertext`
//! - `ecb_decrypt(ciphertext, key) -> plaintext`
//! - `cbc_encrypt(plaintext, key, iv) -> ciphertext`
//! - `cbc_decrypt(ciphertext, key, iv) -> plaintext`
//! - `ctr_encrypt(plaintext, key, nonce) -> ciphertext`
//! - `ctr_decrypt(ciphertext, key, nonce) -> plaintext`
//! - `gcm_encrypt(plaintext, key, iv, aad) -> (ciphertext, tag)`
//! - `gcm_decrypt(ciphertext, key, iv, aad, tag) -> plaintext`
//! - `ghash_multiply_fixed(x, h, output)`
//! - `ghash_fixed(h, aad, ciphertext, output) -> Result<(), GhashError>`
//! - `aes128_gcm_encrypt_fixed(plaintext, key, nonce, aad, ciphertext, tag)`
//! - `aes128_gcm_decrypt_fixed(ciphertext, key, nonce, aad, tag, plaintext)`

#![deny(unsafe_code)]

use coding_adventures_aes::{aes128_encrypt_block_fixed, decrypt_block, encrypt_block};
use coding_adventures_zeroize::{Zeroize, Zeroizing};
use core::fmt;

// ─────────────────────────────────────────────────────────────────────────────
// Constants
// ─────────────────────────────────────────────────────────────────────────────

/// AES block size in bytes. AES always operates on 128-bit = 16-byte blocks.
const BLOCK_SIZE: usize = 16;

// ─────────────────────────────────────────────────────────────────────────────
// PKCS#7 Padding
// ─────────────────────────────────────────────────────────────────────────────
//
// Block ciphers need input that is an exact multiple of the block size (16 bytes
// for AES). PKCS#7 padding fills the gap:
//
//   - If the plaintext is N bytes short of a full block, append N copies of
//     the byte N. Example: 3 bytes short → append [0x03, 0x03, 0x03].
//   - If already block-aligned, append a full block of 16 bytes each = 0x10.
//     This ensures unpadding is always unambiguous.
//
// To unpad: read the last byte N, verify last N bytes all equal N, strip them.

/// Apply PKCS#7 padding. Adds 1–16 bytes so the result length is a multiple of 16.
pub fn pkcs7_pad(data: &[u8]) -> Vec<u8> {
    let pad_len = BLOCK_SIZE - (data.len() % BLOCK_SIZE);
    let mut result = Vec::with_capacity(data.len() + pad_len);
    result.extend_from_slice(data);
    result.extend(std::iter::repeat_n(pad_len as u8, pad_len));
    result
}

/// Remove PKCS#7 padding. Returns an error if the padding is invalid.
pub fn pkcs7_unpad(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.is_empty() || !data.len().is_multiple_of(BLOCK_SIZE) {
        return Err("Invalid padded data: length must be a positive multiple of 16".into());
    }
    let pad_len = *data.last().unwrap() as usize;
    if !(1..=BLOCK_SIZE).contains(&pad_len) {
        return Err("Invalid PKCS#7 padding".into());
    }
    // Constant-time padding validation: accumulate differences with OR
    // so the loop always takes the same time regardless of which byte fails.
    let mut diff: u8 = 0;
    for &b in &data[data.len() - pad_len..] {
        diff |= b ^ (pad_len as u8);
    }
    if diff != 0 {
        return Err("Invalid PKCS#7 padding".into());
    }
    Ok(data[..data.len() - pad_len].to_vec())
}

// ─────────────────────────────────────────────────────────────────────────────
// XOR helper
// ─────────────────────────────────────────────────────────────────────────────

/// XOR two byte slices of equal length. Panics if lengths differ.
fn xor_bytes(a: &[u8], b: &[u8]) -> Vec<u8> {
    a.iter().zip(b.iter()).map(|(x, y)| x ^ y).collect()
}

// ─────────────────────────────────────────────────────────────────────────────
// ECB — Electronic Codebook Mode
// ─────────────────────────────────────────────────────────────────────────────
//
// The simplest mode: encrypt each 16-byte block independently.
//
//   C[i] = AES_encrypt(P[i], key)
//
// *** ECB IS INSECURE FOR REAL USE ***
//
// Identical plaintext blocks produce identical ciphertext blocks.
// The "ECB penguin" demonstrates this — encrypting a bitmap image in ECB
// mode reveals the image structure in the ciphertext.

/// Encrypt with AES in ECB mode (INSECURE — educational only).
///
/// Applies PKCS#7 padding, then encrypts each 16-byte block independently.
pub fn ecb_encrypt(plaintext: &[u8], key: &[u8]) -> Result<Vec<u8>, String> {
    let padded = pkcs7_pad(plaintext);
    let mut result = Vec::with_capacity(padded.len());

    for chunk in padded.chunks(BLOCK_SIZE) {
        let block: [u8; 16] = chunk.try_into().unwrap();
        let encrypted = encrypt_block(&block, key)?;
        result.extend_from_slice(&encrypted);
    }
    Ok(result)
}

/// Decrypt with AES in ECB mode (INSECURE — educational only).
pub fn ecb_decrypt(ciphertext: &[u8], key: &[u8]) -> Result<Vec<u8>, String> {
    if ciphertext.is_empty() || !ciphertext.len().is_multiple_of(BLOCK_SIZE) {
        return Err("ECB ciphertext must be a non-empty multiple of 16 bytes".into());
    }
    let mut result = Vec::with_capacity(ciphertext.len());

    for chunk in ciphertext.chunks(BLOCK_SIZE) {
        let block: [u8; 16] = chunk.try_into().unwrap();
        let decrypted = decrypt_block(&block, key)?;
        result.extend_from_slice(&decrypted);
    }
    pkcs7_unpad(&result)
}

// ─────────────────────────────────────────────────────────────────────────────
// CBC — Cipher Block Chaining Mode
// ─────────────────────────────────────────────────────────────────────────────
//
// CBC chains blocks together:
//   C[0] = AES_encrypt(P[0] XOR IV, key)
//   C[i] = AES_encrypt(P[i] XOR C[i-1], key)
//
// The IV must be unpredictable and never reused with the same key.
// Vulnerable to padding oracle attacks (POODLE, Lucky 13).

/// Encrypt with AES in CBC mode.
pub fn cbc_encrypt(plaintext: &[u8], key: &[u8], iv: &[u8]) -> Result<Vec<u8>, String> {
    if iv.len() != BLOCK_SIZE {
        return Err(format!("CBC IV must be 16 bytes, got {}", iv.len()));
    }
    let padded = pkcs7_pad(plaintext);
    let mut result = Vec::with_capacity(padded.len());
    let mut prev = iv.to_vec();

    for chunk in padded.chunks(BLOCK_SIZE) {
        let xored = xor_bytes(chunk, &prev);
        let block: [u8; 16] = xored.try_into().unwrap();
        let encrypted = encrypt_block(&block, key)?;
        result.extend_from_slice(&encrypted);
        prev = encrypted.to_vec();
    }
    Ok(result)
}

/// Decrypt with AES in CBC mode.
pub fn cbc_decrypt(ciphertext: &[u8], key: &[u8], iv: &[u8]) -> Result<Vec<u8>, String> {
    if iv.len() != BLOCK_SIZE {
        return Err(format!("CBC IV must be 16 bytes, got {}", iv.len()));
    }
    if ciphertext.is_empty() || !ciphertext.len().is_multiple_of(BLOCK_SIZE) {
        return Err("CBC ciphertext must be a non-empty multiple of 16 bytes".into());
    }
    let mut result = Vec::with_capacity(ciphertext.len());
    let mut prev = iv.to_vec();

    for chunk in ciphertext.chunks(BLOCK_SIZE) {
        let block: [u8; 16] = chunk.try_into().unwrap();
        let decrypted = decrypt_block(&block, key)?;
        let plain = xor_bytes(&decrypted, &prev);
        result.extend_from_slice(&plain);
        prev = chunk.to_vec();
    }
    pkcs7_unpad(&result)
}

// ─────────────────────────────────────────────────────────────────────────────
// CTR — Counter Mode
// ─────────────────────────────────────────────────────────────────────────────
//
// Turns a block cipher into a stream cipher:
//   keystream[i] = AES_encrypt(nonce || counter_i, key)
//   C[i] = P[i] XOR keystream[i]
//
// The nonce is 12 bytes, counter is 4-byte big-endian starting at 1.
// No padding needed. Encryption = decryption.
//
// CRITICAL: Never reuse a nonce with the same key.

/// Build a 16-byte CTR counter block: [nonce (12 bytes)] [counter (4 bytes BE)]
fn build_counter_block(nonce: &[u8], counter: u32) -> [u8; 16] {
    let mut block = [0u8; 16];
    block[..12].copy_from_slice(nonce);
    block[12..16].copy_from_slice(&counter.to_be_bytes());
    block
}

/// Encrypt with AES in CTR mode.
///
/// The nonce must be exactly 12 bytes and unique per message.
/// The output is the same length as the input (no padding).
pub fn ctr_encrypt(plaintext: &[u8], key: &[u8], nonce: &[u8]) -> Result<Vec<u8>, String> {
    if nonce.len() != 12 {
        return Err(format!("CTR nonce must be 12 bytes, got {}", nonce.len()));
    }
    let mut result = Vec::with_capacity(plaintext.len());
    let mut counter: u32 = 1;

    for chunk in plaintext.chunks(BLOCK_SIZE) {
        let counter_block = build_counter_block(nonce, counter);
        let keystream = encrypt_block(&counter_block, key)?;
        for (i, &byte) in chunk.iter().enumerate() {
            result.push(byte ^ keystream[i]);
        }
        counter = counter.wrapping_add(1);
    }
    Ok(result)
}

/// Decrypt with AES in CTR mode. Identical to encryption (stream cipher property).
pub fn ctr_decrypt(ciphertext: &[u8], key: &[u8], nonce: &[u8]) -> Result<Vec<u8>, String> {
    ctr_encrypt(ciphertext, key, nonce)
}

// ─────────────────────────────────────────────────────────────────────────────
// GCM — Galois/Counter Mode
// ─────────────────────────────────────────────────────────────────────────────
//
// CTR encryption + GHASH authentication tag. Provides authenticated encryption
// with associated data (AEAD). The gold standard for TLS 1.3.
//
// Architecture:
//   1. H = AES_encrypt(0^128, key)       — hash subkey
//   2. J0 = IV || 0x00000001              — initial counter
//   3. CTR-encrypt plaintext at J0+1
//   4. Tag = GHASH(H, AAD, CT) XOR AES_encrypt(J0, key)
//
// GF(2^128) multiplication uses reducing polynomial:
//   R = x^128 + x^7 + x^2 + x + 1    (high byte = 0xE1)

/// A stable, redacted failure from the fixed-memory GHASH boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GhashError {
    /// One input cannot be represented by GCM's 64-bit bit-length field.
    InputTooLong,
}

impl fmt::Display for GhashError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InputTooLong => formatter.write_str("GHASH input exceeds the supported length"),
        }
    }
}

impl std::error::Error for GhashError {}

/// Multiply two 128-bit values in GF(2^128) with the GCM reducing polynomial.
///
/// The reducing polynomial R has high byte 0xE1:
///   R = x^128 + x^7 + x^2 + x + 1
///
/// Algorithm (NIST SP 800-38D, Algorithm 1):
///   Z = 0, V = Y
///   for each bit i of X (MSB first):
///     if bit i is set: Z ^= V
///     carry = LSB of V
///     V >>= 1
///     if carry: `V[0] ^= 0xE1`
///
/// This fixed-memory boundary always performs 128 rounds and uses masks rather
/// than branches for both secret-derived decisions. Its product and working
/// multiplier are wiped on return, and the product is written into
/// caller-owned storage rather than crossing the ABI return slot by value.
#[allow(unsafe_code)]
#[unsafe(export_name = "coding_adventures_ghash_multiply_fixed_ir_audit")]
#[inline(never)]
pub fn ghash_multiply_fixed(x: &[u8; 16], h: &[u8; 16], output: &mut [u8; 16]) {
    let mut z = Zeroizing::new([0u8; 16]);
    let mut v = Zeroizing::new(*h);
    let mut bit_mask = Zeroizing::new([0u8; 1]);

    for i in 0..128 {
        let byte_idx = i / 8;
        let bit_idx = 7 - (i % 8);
        let bit = (x[byte_idx] >> bit_idx) & 1;
        bit_mask[0] = 0u8.wrapping_sub(bit);
        // LLVM can turn a known 0/255 mask into a branch that skips every XOR
        // when the input bit is zero. Hide that range through the owned byte's
        // address, retaining wipe-on-drop ownership of the opaque storage.
        // This is a best-effort optimizer barrier, not a constant-time promise:
        // the optimized-IR gate must still reject secret-dependent branches on
        // every compiler/target used for validation.
        core::hint::black_box(&mut bit_mask[0]);
        for j in 0..16 {
            z[j] ^= v[j] & bit_mask[0];
        }

        let carry = v[15] & 1;
        for j in (1..16).rev() {
            v[j] = (v[j] >> 1) | ((v[j - 1] & 1) << 7);
        }
        v[0] >>= 1;
        let reduction_mask = 0u8.wrapping_sub(carry);
        v[0] ^= 0xe1 & reduction_mask;
    }

    output.copy_from_slice(&z[..]);
}

fn ghash_bit_length(byte_length: usize) -> Result<u64, GhashError> {
    u64::try_from(byte_length)
        .ok()
        .and_then(|length| length.checked_mul(8))
        .ok_or(GhashError::InputTooLong)
}

fn ghash_absorb(h: &[u8; 16], data: &[u8], accumulator: &mut [u8; 16], block: &mut [u8; 16]) {
    for chunk in data.chunks(16) {
        block.zeroize();
        block[..chunk.len()].copy_from_slice(chunk);
        for index in 0..16 {
            block[index] ^= accumulator[index];
        }
        ghash_multiply_fixed(block, h, accumulator);
    }
}

/// Compute GHASH into caller-owned fixed storage.
///
/// Processes AAD and ciphertext through GF(2^128) polynomial evaluation:
///   `Y[0] = 0^128`
///   `Y[i] = (Y[i-1] XOR block[i]) * H`
///
/// Input sequence: AAD blocks (padded) || CT blocks (padded) || length block
///
/// Lengths are validated before `output` is changed. The accumulator and
/// reusable padded block are wiped on all normal and unwind exits. This
/// boundary performs no allocation, but it is only GHASH: it does not encrypt,
/// authenticate a complete GCM invocation, or manage keys and nonces.
#[allow(unsafe_code)]
#[unsafe(export_name = "coding_adventures_ghash_fixed_ir_audit")]
#[inline(never)]
pub fn ghash_fixed(
    h: &[u8; 16],
    aad: &[u8],
    ciphertext: &[u8],
    output: &mut [u8; 16],
) -> Result<(), GhashError> {
    let aad_bits = ghash_bit_length(aad.len())?;
    let ciphertext_bits = ghash_bit_length(ciphertext.len())?;

    ghash_fixed_validated(h, aad, ciphertext, aad_bits, ciphertext_bits, output);
    Ok(())
}

fn ghash_fixed_validated(
    h: &[u8; 16],
    aad: &[u8],
    ciphertext: &[u8],
    aad_bits: u64,
    ciphertext_bits: u64,
    output: &mut [u8; 16],
) {
    let mut accumulator = Zeroizing::new([0u8; 16]);
    let mut block = Zeroizing::new([0u8; 16]);
    ghash_absorb(h, aad, &mut accumulator, &mut block);
    ghash_absorb(h, ciphertext, &mut accumulator, &mut block);

    block.zeroize();
    block[..8].copy_from_slice(&aad_bits.to_be_bytes());
    block[8..].copy_from_slice(&ciphertext_bits.to_be_bytes());
    for index in 0..16 {
        block[index] ^= accumulator[index];
    }
    ghash_multiply_fixed(&block, h, &mut accumulator);
    output.copy_from_slice(&accumulator[..]);
}

/// Stable failures for the fixed-memory AES-128-GCM boundary.
///
/// These categories retain no key, nonce, plaintext, ciphertext, tag,
/// associated-data, output, or observed-length values.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FixedAes128GcmError {
    /// Caller-owned output must have exactly the input length.
    OutputLengthMismatch,
    /// An input length cannot be represented by GCM's 64-bit bit-length field.
    LengthOverflow,
    /// The plaintext or ciphertext would exceed GCM's 32-bit counter domain.
    CounterExhausted,
    /// The supplied authentication tag did not match.
    AuthenticationFailed,
}

impl fmt::Display for FixedAes128GcmError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutputLengthMismatch => {
                formatter.write_str("AES-128-GCM output length must equal input length")
            }
            Self::LengthOverflow => {
                formatter.write_str("AES-128-GCM input length exceeds the GCM encoding")
            }
            Self::CounterExhausted => {
                formatter.write_str("AES-128-GCM request exceeds the 32-bit block counter")
            }
            Self::AuthenticationFailed => formatter.write_str("AES-128-GCM authentication failed"),
        }
    }
}

impl std::error::Error for FixedAes128GcmError {}

const GCM_MAX_PAYLOAD_BLOCKS: u128 = u32::MAX as u128 - 1;

fn validate_fixed_aes128_gcm_lengths(
    input_length: usize,
    output_length: usize,
    aad_length: usize,
) -> Result<(u64, u64), FixedAes128GcmError> {
    if output_length != input_length {
        return Err(FixedAes128GcmError::OutputLengthMismatch);
    }

    let aad_bits = ghash_bit_length(aad_length)
        .map_err(|GhashError::InputTooLong| FixedAes128GcmError::LengthOverflow)?;
    let input_bits = ghash_bit_length(input_length)
        .map_err(|GhashError::InputTooLong| FixedAes128GcmError::LengthOverflow)?;
    let payload_blocks = (input_length as u128).div_ceil(BLOCK_SIZE as u128);
    if payload_blocks > GCM_MAX_PAYLOAD_BLOCKS {
        return Err(FixedAes128GcmError::CounterExhausted);
    }

    Ok((aad_bits, input_bits))
}

fn aes128_gcm_ctr_xor_fixed(input: &[u8], key: &[u8; 16], nonce: &[u8; 12], output: &mut [u8]) {
    let mut counter_block = Zeroizing::new([0u8; 16]);
    counter_block[..12].copy_from_slice(nonce);
    let mut keystream = Zeroizing::new([0u8; 16]);
    let mut offset = 0;
    let mut counter = 2u32;
    while offset < input.len() {
        counter_block[12..].copy_from_slice(&counter.to_be_bytes());
        aes128_encrypt_block_fixed(&counter_block, key, &mut keystream);
        let block_length = (input.len() - offset).min(BLOCK_SIZE);
        for index in 0..block_length {
            output[offset + index] = input[offset + index] ^ keystream[index];
        }
        offset += block_length;
        if offset < input.len() {
            counter = counter.wrapping_add(1);
        }
    }
}

fn aes128_gcm_tag_fixed(
    key: &[u8; 16],
    nonce: &[u8; 12],
    hash_subkey: &[u8; 16],
    aad: &[u8],
    ciphertext: &[u8],
    length_bits: (u64, u64),
    output: &mut [u8; 16],
) {
    let mut ghash_result = Zeroizing::new([0u8; 16]);
    ghash_fixed_validated(
        hash_subkey,
        aad,
        ciphertext,
        length_bits.0,
        length_bits.1,
        &mut ghash_result,
    );

    let mut j0 = Zeroizing::new([0u8; 16]);
    j0[..12].copy_from_slice(nonce);
    j0[15] = 1;
    let mut encrypted_j0 = Zeroizing::new([0u8; 16]);
    aes128_encrypt_block_fixed(&j0, key, &mut encrypted_j0);

    for index in 0..16 {
        output[index] = ghash_result[index] ^ encrypted_j0[index];
    }
}

#[allow(unsafe_code)]
#[unsafe(export_name = "coding_adventures_aes128_gcm_tag_equal_ir_audit")]
#[inline(never)]
fn aes128_gcm_tags_equal_fixed(computed: &[u8; 16], supplied: &[u8; 16]) -> bool {
    let mut difference = 0u8;
    for index in 0..16 {
        difference |= computed[index] ^ supplied[index];
    }
    difference == 0
}

/// Encrypt and authenticate with AES-128-GCM into exact caller-owned storage.
///
/// This allocation-free boundary accepts only the RFC 5116 96-bit nonce
/// profile. It validates all public lengths and the complete payload counter
/// range before changing either output, encrypts with `inc32(J0)` and above,
/// and authenticates the exact produced ciphertext. Key-derived temporaries
/// remain in wipe-on-drop fixed storage. The original key, nonce, plaintext,
/// associated data, ciphertext, and tag remain caller-owned.
///
/// Callers must guarantee unique key/nonce pairs. This primitive does not
/// reserve nonces, own traffic keys, enforce TLS record limits, frame records,
/// or provide a TLS transport.
#[allow(unsafe_code)]
#[unsafe(export_name = "coding_adventures_aes128_gcm_encrypt_fixed_ir_audit")]
pub fn aes128_gcm_encrypt_fixed(
    plaintext: &[u8],
    key: &[u8; 16],
    nonce: &[u8; 12],
    aad: &[u8],
    ciphertext: &mut [u8],
    tag: &mut [u8; 16],
) -> Result<(), FixedAes128GcmError> {
    let (aad_bits, plaintext_bits) =
        validate_fixed_aes128_gcm_lengths(plaintext.len(), ciphertext.len(), aad.len())?;

    let mut hash_subkey = Zeroizing::new([0u8; 16]);
    aes128_encrypt_block_fixed(&[0u8; 16], key, &mut hash_subkey);
    aes128_gcm_ctr_xor_fixed(plaintext, key, nonce, ciphertext);

    let mut computed_tag = Zeroizing::new([0u8; 16]);
    aes128_gcm_tag_fixed(
        key,
        nonce,
        &hash_subkey,
        aad,
        ciphertext,
        (aad_bits, plaintext_bits),
        &mut computed_tag,
    );
    tag.copy_from_slice(&computed_tag[..]);
    Ok(())
}

/// Authenticate and decrypt AES-128-GCM into exact caller-owned storage.
///
/// The complete tag is recomputed and compared with a fixed schedule before
/// any plaintext is released. Authentication failure and every public
/// preflight failure leave `plaintext` unchanged. The recomputed tag, hash
/// subkey, GHASH state, counters, and AES scratch all have fixed wipe-on-drop
/// ownership.
///
/// Callers must guarantee unique key/nonce pairs and must not treat this
/// primitive as TLS record framing, nonce reservation, record-limit policy, or
/// transport composition.
#[allow(unsafe_code)]
#[unsafe(export_name = "coding_adventures_aes128_gcm_decrypt_fixed_ir_audit")]
pub fn aes128_gcm_decrypt_fixed(
    ciphertext: &[u8],
    key: &[u8; 16],
    nonce: &[u8; 12],
    aad: &[u8],
    tag: &[u8; 16],
    plaintext: &mut [u8],
) -> Result<(), FixedAes128GcmError> {
    let (aad_bits, ciphertext_bits) =
        validate_fixed_aes128_gcm_lengths(ciphertext.len(), plaintext.len(), aad.len())?;

    let mut hash_subkey = Zeroizing::new([0u8; 16]);
    aes128_encrypt_block_fixed(&[0u8; 16], key, &mut hash_subkey);

    let mut computed_tag = Zeroizing::new([0u8; 16]);
    aes128_gcm_tag_fixed(
        key,
        nonce,
        &hash_subkey,
        aad,
        ciphertext,
        (aad_bits, ciphertext_bits),
        &mut computed_tag,
    );
    if !aes128_gcm_tags_equal_fixed(&computed_tag, tag) {
        return Err(FixedAes128GcmError::AuthenticationFailed);
    }

    aes128_gcm_ctr_xor_fixed(ciphertext, key, nonce, plaintext);
    Ok(())
}

/// Compatibility wrapper for the allocation-oriented educational GCM API.
fn ghash(h: &[u8; 16], aad: &[u8], ciphertext: &[u8]) -> [u8; 16] {
    let mut output = [0u8; 16];
    ghash_fixed(h, aad, ciphertext, &mut output)
        .expect("addressable Rust slices fit the GCM length fields");
    output
}

/// Increment the 32-bit counter in the last 4 bytes of a 16-byte block (BE).
fn increment_counter(block: &[u8; 16]) -> [u8; 16] {
    let mut result = *block;
    for i in (12..16).rev() {
        result[i] = result[i].wrapping_add(1);
        if result[i] != 0 {
            break;
        }
    }
    result
}

/// Encrypt with AES-GCM. Returns (ciphertext, 16-byte tag).
///
/// GCM provides authenticated encryption with associated data (AEAD):
/// - The plaintext is encrypted (confidentiality)
/// - Both ciphertext AND AAD are authenticated (integrity)
/// - AAD is authenticated but NOT encrypted (useful for headers/metadata)
pub fn gcm_encrypt(
    plaintext: &[u8],
    key: &[u8],
    iv: &[u8],
    aad: &[u8],
) -> Result<(Vec<u8>, [u8; 16]), String> {
    if iv.len() != 12 {
        return Err(format!("GCM IV must be 12 bytes, got {}", iv.len()));
    }

    // Step 1: H = AES_encrypt(0^128, key)
    let zero_block = [0u8; 16];
    let h = encrypt_block(&zero_block, key)?;

    // Step 2: J0 = IV || 0x00000001
    let mut j0 = [0u8; 16];
    j0[..12].copy_from_slice(iv);
    j0[15] = 1;

    // Step 3: CTR-encrypt starting at J0+1
    let mut ciphertext = Vec::with_capacity(plaintext.len());
    let mut counter = j0;
    for chunk in plaintext.chunks(BLOCK_SIZE) {
        counter = increment_counter(&counter);
        let keystream = encrypt_block(&counter, key)?;
        for (i, &byte) in chunk.iter().enumerate() {
            ciphertext.push(byte ^ keystream[i]);
        }
    }

    // Step 4: Tag = GHASH(H, AAD, CT) XOR AES_encrypt(J0, key)
    let ghash_result = ghash(&h, aad, &ciphertext);
    let enc_j0 = encrypt_block(&j0, key)?;
    let mut tag = [0u8; 16];
    for i in 0..16 {
        tag[i] = ghash_result[i] ^ enc_j0[i];
    }

    Ok((ciphertext, tag))
}

/// Decrypt with AES-GCM. Verifies the tag before returning plaintext.
///
/// Returns an error if the tag does not match (authentication failure).
/// This is critical: returning unauthenticated plaintext enables attacks.
pub fn gcm_decrypt(
    ciphertext: &[u8],
    key: &[u8],
    iv: &[u8],
    aad: &[u8],
    tag: &[u8; 16],
) -> Result<Vec<u8>, String> {
    if iv.len() != 12 {
        return Err(format!("GCM IV must be 12 bytes, got {}", iv.len()));
    }

    // Compute H and J0
    let zero_block = [0u8; 16];
    let h = encrypt_block(&zero_block, key)?;
    let mut j0 = [0u8; 16];
    j0[..12].copy_from_slice(iv);
    j0[15] = 1;

    // Verify tag BEFORE decrypting (constant-time comparison)
    let ghash_result = ghash(&h, aad, ciphertext);
    let enc_j0 = encrypt_block(&j0, key)?;
    let mut diff = 0u8;
    for i in 0..16 {
        diff |= (ghash_result[i] ^ enc_j0[i]) ^ tag[i];
    }
    if diff != 0 {
        return Err("GCM authentication failed: tag mismatch".into());
    }

    // CTR-decrypt
    let mut plaintext = Vec::with_capacity(ciphertext.len());
    let mut counter = j0;
    for chunk in ciphertext.chunks(BLOCK_SIZE) {
        counter = increment_counter(&counter);
        let keystream = encrypt_block(&counter, key)?;
        for (i, &byte) in chunk.iter().enumerate() {
            plaintext.push(byte ^ keystream[i]);
        }
    }

    Ok(plaintext)
}

// ─────────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests;
