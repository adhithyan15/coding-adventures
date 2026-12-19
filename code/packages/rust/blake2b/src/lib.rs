// blake2b -- BLAKE2b cryptographic hash function (RFC 7693), from scratch.
//
// BLAKE2b is a modern hash faster than MD5 on 64-bit hardware and as secure
// as SHA-3 against known attacks.  Output 1..64 bytes, optional key, salt,
// and personalization.  This crate is sequential-mode only; tree hashing,
// BLAKE2s, BLAKE2bp, BLAKE2sp, BLAKE2Xb, and BLAKE3 are out of scope
// (see `code/specs/HF06-blake2b.md`).
//
// Rust has native `u64` with `wrapping_add` and `rotate_right`, so the
// implementation reads a one-to-one transliteration of the RFC with no
// masking tricks.
//
// Key invariant and classic BLAKE2 off-by-one: the *last real block* is the
// one flagged `final`.  For messages whose byte length is an exact multiple
// of 128, we do NOT emit a spurious all-zero final block -- streaming flushes
// only when the buffer *strictly exceeds* 128 bytes, so at `digest()` time
// there is always something in the buffer to flag final (even if it's a
// full block).

#![forbid(unsafe_code)]

/// BLAKE2b block size in bytes.
pub const BLOCK_SIZE: usize = 128;
/// BLAKE2b maximum digest size in bytes.
pub const MAX_DIGEST: usize = 64;
/// BLAKE2b maximum key length in bytes.
pub const MAX_KEY: usize = 64;

// Initial Hash Values -- identical to SHA-512 (fractional parts of the square
// roots of the first eight primes).
const IV: [u64; 8] = [
    0x6A09_E667_F3BC_C908,
    0xBB67_AE85_84CA_A73B,
    0x3C6E_F372_FE94_F82B,
    0xA54F_F53A_5F1D_36F1,
    0x510E_527F_ADE6_82D1,
    0x9B05_688C_2B3E_6C1F,
    0x1F83_D9AB_FB41_BD6B,
    0x5BE0_CD19_137E_2179,
];

// Ten message-schedule permutations.  Rounds 10 and 11 reuse rows 0 and 1.
const SIGMA: [[usize; 16]; 10] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
    [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
    [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
    [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13],
    [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
    [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11],
    [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
    [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5],
    [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0],
];

// BLAKE2b quarter-round G.  Rotation constants (R1..R4) = (32, 24, 16, 63).
// All adds are wrapping -- the algorithm is defined over Z/2^64.
#[inline(always)]
fn mix(v: &mut [u64; 16], a: usize, b: usize, c: usize, d: usize, x: u64, y: u64) {
    v[a] = v[a].wrapping_add(v[b]).wrapping_add(x);
    v[d] = (v[d] ^ v[a]).rotate_right(32);
    v[c] = v[c].wrapping_add(v[d]);
    v[b] = (v[b] ^ v[c]).rotate_right(24);
    v[a] = v[a].wrapping_add(v[b]).wrapping_add(y);
    v[d] = (v[d] ^ v[a]).rotate_right(16);
    v[c] = v[c].wrapping_add(v[d]);
    v[b] = (v[b] ^ v[c]).rotate_right(63);
}

// Parse a 128-byte block as sixteen little-endian u64 words.
fn parse_block(block: &[u8; BLOCK_SIZE]) -> [u64; 16] {
    let mut m = [0u64; 16];
    for (i, word) in m.iter_mut().enumerate() {
        let start = i * 8;
        let bytes: [u8; 8] = block[start..start + 8].try_into().unwrap();
        *word = u64::from_le_bytes(bytes);
    }
    m
}

// Compression function F.  `t` is the 128-bit total byte count so far
// (including the bytes of the current block).  `is_final` must be true iff
// this is the last compression call; that triggers the v[14] inversion used
// to domain-separate the final block.
fn compress(h: &mut [u64; 8], block: &[u8; BLOCK_SIZE], t: u128, is_final: bool) {
    let m = parse_block(block);
    let mut v = [0u64; 16];
    v[..8].copy_from_slice(h);
    v[8..].copy_from_slice(&IV);

    // Fold the 128-bit counter into v[12..14].  Messages > 2^64 bytes are
    // not supported in practice, so the upper half usually stays zero.
    v[12] ^= t as u64;
    v[13] ^= (t >> 64) as u64;
    if is_final {
        v[14] ^= u64::MAX;
    }

    for i in 0..12 {
        let s = &SIGMA[i % 10];
        mix(&mut v, 0, 4, 8, 12, m[s[0]], m[s[1]]);
        mix(&mut v, 1, 5, 9, 13, m[s[2]], m[s[3]]);
        mix(&mut v, 2, 6, 10, 14, m[s[4]], m[s[5]]);
        mix(&mut v, 3, 7, 11, 15, m[s[6]], m[s[7]]);
        mix(&mut v, 0, 5, 10, 15, m[s[8]], m[s[9]]);
        mix(&mut v, 1, 6, 11, 12, m[s[10]], m[s[11]]);
        mix(&mut v, 2, 7, 8, 13, m[s[12]], m[s[13]]);
        mix(&mut v, 3, 4, 9, 14, m[s[14]], m[s[15]]);
    }

    // Davies-Meyer feed-forward: XOR both halves of v into the state.
    for i in 0..8 {
        h[i] ^= v[i] ^ v[i + 8];
    }
}

// Build the parameter-block-XOR-ed starting state.  Sequential mode only
// (fanout=1, depth=1).
fn initial_state(digest_size: u8, key_len: u8, salt: &[u8], personal: &[u8]) -> [u64; 8] {
    let mut p = [0u8; 64];
    p[0] = digest_size;
    p[1] = key_len;
    p[2] = 1; // fanout
    p[3] = 1; // depth
    if !salt.is_empty() {
        p[32..48].copy_from_slice(salt);
    }
    if !personal.is_empty() {
        p[48..64].copy_from_slice(personal);
    }

    let mut state = IV;
    for (i, word) in state.iter_mut().enumerate() {
        let bytes: [u8; 8] = p[i * 8..i * 8 + 8].try_into().unwrap();
        *word ^= u64::from_le_bytes(bytes);
    }
    state
}

/// Errors returned when options fail validation.
#[derive(Debug, PartialEq, Eq)]
pub enum Blake2bError {
    /// `digest_size` must be in 1..=64.
    InvalidDigestSize(usize),
    /// `key` length must be in 0..=64.
    KeyTooLong(usize),
    /// `salt` must be empty or exactly 16 bytes.
    InvalidSaltLen(usize),
    /// `personal` must be empty or exactly 16 bytes.
    InvalidPersonalLen(usize),
}

impl core::fmt::Display for Blake2bError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidDigestSize(n) => write!(f, "digest_size must be in [1, 64], got {n}"),
            Self::KeyTooLong(n) => write!(f, "key length must be in [0, 64], got {n}"),
            Self::InvalidSaltLen(n) => write!(f, "salt must be exactly 16 bytes (or empty), got {n}"),
            Self::InvalidPersonalLen(n) => {
                write!(f, "personal must be exactly 16 bytes (or empty), got {n}")
            }
        }
    }
}

impl std::error::Error for Blake2bError {}

/// BLAKE2b options builder.  All fields are optional; defaults are 64-byte
/// digest, unkeyed, no salt, no personalization.
#[derive(Clone, Default)]
pub struct Blake2bOptions<'a> {
    pub digest_size: Option<usize>,
    pub key: Option<&'a [u8]>,
    pub salt: Option<&'a [u8]>,
    pub personal: Option<&'a [u8]>,
}

impl<'a> Blake2bOptions<'a> {
    /// Zero-configured options equivalent to `Default::default()`.
    pub fn new() -> Self {
        Self::default()
    }
    pub fn digest_size(mut self, n: usize) -> Self {
        self.digest_size = Some(n);
        self
    }
    pub fn key(mut self, k: &'a [u8]) -> Self {
        self.key = Some(k);
        self
    }
    pub fn salt(mut self, s: &'a [u8]) -> Self {
        self.salt = Some(s);
        self
    }
    pub fn personal(mut self, p: &'a [u8]) -> Self {
        self.personal = Some(p);
        self
    }
}

fn validate(
    digest_size: usize,
    key: &[u8],
    salt: &[u8],
    personal: &[u8],
) -> Result<(), Blake2bError> {
    if !(1..=MAX_DIGEST).contains(&digest_size) {
        return Err(Blake2bError::InvalidDigestSize(digest_size));
    }
    if key.len() > MAX_KEY {
        return Err(Blake2bError::KeyTooLong(key.len()));
    }
    if !salt.is_empty() && salt.len() != 16 {
        return Err(Blake2bError::InvalidSaltLen(salt.len()));
    }
    if !personal.is_empty() && personal.len() != 16 {
        return Err(Blake2bError::InvalidPersonalLen(personal.len()));
    }
    Ok(())
}

/// Streaming BLAKE2b hasher.  `digest()` is non-destructive; repeated calls
/// return the same bytes and the hasher remains usable for further `update`.
#[derive(Clone, Debug)]
pub struct Blake2bHasher {
    state: [u64; 8],
    buffer: Vec<u8>,
    byte_count: u128,
    digest_size: usize,
}

impl Blake2bHasher {
    /// Construct a hasher with the given options.
    pub fn new(opts: &Blake2bOptions) -> Result<Self, Blake2bError> {
        let digest_size = opts.digest_size.unwrap_or(MAX_DIGEST);
        let key = opts.key.unwrap_or(&[]);
        let salt = opts.salt.unwrap_or(&[]);
        let personal = opts.personal.unwrap_or(&[]);
        validate(digest_size, key, salt, personal)?;

        let state = initial_state(digest_size as u8, key.len() as u8, salt, personal);

        // Keyed mode: prepend the key zero-padded to one full block.
        let buffer = if key.is_empty() {
            Vec::with_capacity(BLOCK_SIZE)
        } else {
            let mut b = vec![0u8; BLOCK_SIZE];
            b[..key.len()].copy_from_slice(key);
            b
        };

        Ok(Self {
            state,
            buffer,
            byte_count: 0,
            digest_size,
        })
    }

    /// Append bytes to the message.  Flushes full blocks except the latest:
    /// we always keep at least one byte in the buffer until `digest` so the
    /// final compression is the one flagged final.
    pub fn update(&mut self, data: &[u8]) -> &mut Self {
        self.buffer.extend_from_slice(data);
        while self.buffer.len() > BLOCK_SIZE {
            self.byte_count = self.byte_count.wrapping_add(BLOCK_SIZE as u128);
            let mut block = [0u8; BLOCK_SIZE];
            block.copy_from_slice(&self.buffer[..BLOCK_SIZE]);
            compress(&mut self.state, &block, self.byte_count, false);
            self.buffer.drain(..BLOCK_SIZE);
        }
        self
    }

    /// Finalize and return the digest.  Non-destructive: the hasher keeps
    /// its state, so `digest` can be called again or followed by more
    /// `update` calls.
    pub fn digest(&self) -> Vec<u8> {
        let mut state = self.state;
        let mut final_block = [0u8; BLOCK_SIZE];
        final_block[..self.buffer.len()].copy_from_slice(&self.buffer);
        let total = self.byte_count + self.buffer.len() as u128;
        compress(&mut state, &final_block, total, true);

        let mut out = [0u8; 64];
        for (i, word) in state.iter().enumerate() {
            out[i * 8..i * 8 + 8].copy_from_slice(&word.to_le_bytes());
        }
        out[..self.digest_size].to_vec()
    }

    /// Finalize and return the digest as lowercase hex.
    pub fn hex_digest(&self) -> String {
        bytes_to_hex(&self.digest())
    }

    /// Return an independent clone at this point in the stream.
    pub fn copy(&self) -> Self {
        self.clone()
    }
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

/// One-shot BLAKE2b.  Returns raw bytes of length `digest_size`.
pub fn blake2b(data: &[u8], opts: &Blake2bOptions) -> Result<Vec<u8>, Blake2bError> {
    let mut h = Blake2bHasher::new(opts)?;
    h.update(data);
    Ok(h.digest())
}

/// One-shot BLAKE2b returning lowercase hex.
pub fn blake2b_hex(data: &[u8], opts: &Blake2bOptions) -> Result<String, Blake2bError> {
    Ok(bytes_to_hex(&blake2b(data, opts)?))
}

#[cfg(test)]
mod tests;
