//! Pure-Rust FIPS 180-4 SHA-256 and Castagnoli CRC32C checksums (`AUD10`).
//!
//! Zero external crate dependencies: keeps `audio-project-bundle` fully
//! self-contained on `origin/main` with zero unanalyzed dependencies.

use crate::budget::WorkBudget;
use crate::error::BundleError;

const BLOCK_LEN: usize = 64;

const SHA256_INIT: [u32; 8] = [
    0x6a09_e667,
    0xbb67_ae85,
    0x3c6e_f372,
    0xa54f_f53a,
    0x510e_527f,
    0x9b05_688c,
    0x1f83_d9ab,
    0x5be0_cd19,
];

const SHA256_K: [u32; 64] = [
    0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5, 0x3956_c25b, 0x59f1_11f1, 0x923f_82a4,
    0xab1c_5ed5, 0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3, 0x72be_5d74, 0x80de_b1fe,
    0x9bdc_06a7, 0xc19b_f174, 0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc, 0x2de9_2c6f,
    0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da, 0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7,
    0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967, 0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc,
    0x5338_0d13, 0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85, 0xa2bf_e8a1, 0xa81a_664b,
    0xc24b_8b70, 0xc76c_51a3, 0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070, 0x19a4_c116,
    0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5, 0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
    0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208, 0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7,
    0xc671_78f2,
];

/// Streaming FIPS 180-4 SHA-256 hasher.
#[derive(Debug, Clone)]
pub struct Sha256Hasher {
    state: [u32; 8],
    buffer: [u8; BLOCK_LEN],
    buffer_len: usize,
    total_bytes: u64,
}

impl Default for Sha256Hasher {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256Hasher {
    /// Initialize a new FIPS 180-4 SHA-256 context.
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: SHA256_INIT,
            buffer: [0u8; BLOCK_LEN],
            buffer_len: 0,
            total_bytes: 0,
        }
    }

    fn compress(state: &mut [u32; 8], block: &[u8; BLOCK_LEN]) {
        let mut w = [0u32; 64];
        for (i, word) in w[..16].iter_mut().enumerate() {
            let off = i * 4;
            *word = u32::from_be_bytes([
                block[off],
                block[off + 1],
                block[off + 2],
                block[off + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }

    /// Feed a slice of bytes into the SHA-256 state.
    pub fn update(&mut self, data: &[u8]) {
        self.total_bytes = self.total_bytes.saturating_add(data.len() as u64);
        let mut offset = 0usize;

        if self.buffer_len > 0 {
            let take = (BLOCK_LEN - self.buffer_len).min(data.len());
            self.buffer[self.buffer_len..self.buffer_len + take]
                .copy_from_slice(&data[..take]);
            self.buffer_len += take;
            offset += take;
            if self.buffer_len == BLOCK_LEN {
                let block = self.buffer;
                Self::compress(&mut self.state, &block);
                self.buffer_len = 0;
            }
        }

        while offset + BLOCK_LEN <= data.len() {
            let mut block = [0u8; BLOCK_LEN];
            block.copy_from_slice(&data[offset..offset + BLOCK_LEN]);
            Self::compress(&mut self.state, &block);
            offset += BLOCK_LEN;
        }

        if offset < data.len() {
            let rem = data.len() - offset;
            self.buffer[..rem].copy_from_slice(&data[offset..]);
            self.buffer_len = rem;
        }
    }

    /// Finalize padding and return the 32-byte digest without mutating `self`.
    #[must_use]
    pub fn finalize(&self) -> [u8; 32] {
        let mut state = self.state;
        let mut block = [0u8; BLOCK_LEN];
        block[..self.buffer_len].copy_from_slice(&self.buffer[..self.buffer_len]);
        block[self.buffer_len] = 0x80;
        let mut len = self.buffer_len + 1;

        if len > 56 {
            Self::compress(&mut state, &block);
            block = [0u8; BLOCK_LEN];
            len = 0;
        }
        let _ = len;

        let bit_len = self.total_bytes.wrapping_mul(8);
        block[56..64].copy_from_slice(&bit_len.to_be_bytes());
        Self::compress(&mut state, &block);

        let mut out = [0u8; 32];
        for (i, word) in state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }
}

/// Compute the 32-byte FIPS 180-4 SHA-256 digest of `data`.
#[must_use]
pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    let mut h = Sha256Hasher::new();
    h.update(data);
    h.finalize()
}

/// Compute the 32-byte FIPS 180-4 SHA-256 digest of `data`, charging `budget`
/// upfront (`1 + ceil(len / 64)` work units).
pub fn sha256_bytes_budgeted(data: &[u8], budget: &mut WorkBudget) -> Result<[u8; 32], BundleError> {
    let blocks = (data.len() as u64).div_ceil(BLOCK_LEN as u64).max(1);
    budget.charge(blocks)?;
    Ok(sha256_bytes(data))
}

/// Encode a 32-byte digest as canonical 64-character lowercase hexadecimal.
#[must_use]
pub fn encode_hex_lower(digest: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &b in digest {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Decode a strict 64-character lowercase hexadecimal SHA-256 string.
pub fn decode_hex_digest(hex: &str) -> Result<[u8; 32], BundleError> {
    if hex.len() != 64 {
        return Err(BundleError::InvalidInput {
            field: "sha256",
            reason: format!("expected 64 lowercase hex chars, got {}", hex.len()),
        });
    }
    let bytes = hex.as_bytes();
    let mut out = [0u8; 32];
    for i in 0..32 {
        let hi = decode_lower_hex_nibble(bytes[i * 2])?;
        let lo = decode_lower_hex_nibble(bytes[i * 2 + 1])?;
        out[i] = (hi << 4) | lo;
    }
    Ok(out)
}

#[inline]
fn decode_lower_hex_nibble(b: u8) -> Result<u8, BundleError> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        _ => Err(BundleError::InvalidInput {
            field: "sha256",
            reason: "digest must be strict lowercase hex [0-9a-f]".to_string(),
        }),
    }
}

/// Compute lowercase hexadecimal FIPS 180-4 SHA-256 digest of `data`.
#[must_use]
pub fn sha256_hex(data: &[u8]) -> String {
    encode_hex_lower(&sha256_bytes(data))
}

/// Compute lowercase hexadecimal SHA-256 of `data`, charging `budget`.
pub fn sha256_hex_budgeted(data: &[u8], budget: &mut WorkBudget) -> Result<String, BundleError> {
    let digest = sha256_bytes_budgeted(data, budget)?;
    budget.charge_alloc(64)?;
    Ok(encode_hex_lower(&digest))
}

const fn build_crc32c_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0x82f6_3b78;
            } else {
                crc >>= 1;
            }
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

const CRC32C_TABLE: [u32; 256] = build_crc32c_table();

/// Update a running Castagnoli CRC32C state (uninverted; initialize with `0xffff_ffff`, finish with `!crc`).
#[must_use]
pub fn crc32c_update(mut crc: u32, data: &[u8]) -> u32 {
    for &b in data {
        let idx = ((crc ^ u32::from(b)) & 0xff) as usize;
        crc = (crc >> 8) ^ CRC32C_TABLE[idx];
    }
    crc
}

/// Compute Castagnoli CRC32C over `data` (polynomial `0x82F63B78`, reflected).
#[must_use]
pub fn crc32c(data: &[u8]) -> u32 {
    !crc32c_update(0xffff_ffff_u32, data)
}

/// Compute Castagnoli CRC32C over `data`, charging `budget`.
pub fn crc32c_budgeted(data: &[u8], budget: &mut WorkBudget) -> Result<u32, BundleError> {
    let work = (data.len() as u64).div_ceil(64).max(1);
    budget.charge(work)?;
    Ok(crc32c(data))
}
