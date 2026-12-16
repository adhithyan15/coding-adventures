//! # coding_adventures_hkdf
//!
//! HKDF (HMAC-based Extract-and-Expand Key Derivation Function) — RFC 5869.
//!
//! ## What Is HKDF?
//!
//! HKDF derives one or more cryptographically strong keys from a single piece of
//! input keying material (IKM). It is the standard key derivation function used in
//! TLS 1.3, Signal Protocol, WireGuard, and many other modern protocols.
//!
//! ## Why Do We Need Key Derivation?
//!
//! Raw key material — from a Diffie-Hellman exchange, a password, or a random
//! source — is not always suitable for direct use as a cryptographic key. It may
//! have non-uniform distribution, wrong length, or insufficient entropy
//! concentration. HKDF solves all three through a two-phase approach.
//!
//! ## Phase 1: Extract
//!
//! Extract takes the raw IKM and concentrates its entropy into a fixed-length
//! pseudorandom key (PRK):
//!
//! ```text
//! PRK = HMAC-Hash(salt, IKM)
//!
//! +------+     +------+
//! | salt |---->|      |
//! +------+     | HMAC |----> PRK (HashLen bytes)
//! | IKM  |---->|      |
//! +------+     +------+
//! ```
//!
//! The salt is the HMAC *key* and the IKM is the HMAC *message*. This ordering
//! follows RFC 5869 Section 2.2 exactly.
//!
//! ## Phase 2: Expand
//!
//! Expand produces as many output bytes as needed by chaining HMAC calls:
//!
//! ```text
//! T(0) = empty
//! T(i) = HMAC-Hash(PRK, T(i-1) || info || i)   for i = 1..N
//! OKM  = first L bytes of T(1) || T(2) || ... || T(N)
//! ```
//!
//! The counter byte is a single octet (0x01..0xFF), so the maximum output is
//! 255 × HashLen bytes.
//!
//! ## Example
//!
//! ```
//! use coding_adventures_hkdf::{hkdf, HashAlgorithm};
//!
//! let salt = b"my-salt";
//! let ikm = b"input-keying-material";
//! let info = b"application-context";
//! let okm = hkdf(salt, ikm, info, 32, HashAlgorithm::Sha256).unwrap();
//! assert_eq!(okm.len(), 32);
//! ```

use coding_adventures_blake2b::{blake2b as b2b_hash, Blake2bOptions};
use coding_adventures_hmac::{
    hmac, hmac_sha256, hmac_sha256_segments, hmac_sha384, hmac_sha384_segments, HmacError,
};
use coding_adventures_sha256::sha256;
use coding_adventures_sha512::sum512;
use coding_adventures_zeroize::{Zeroize, Zeroizing};

// ─── Hash Algorithm Selection ────────────────────────────────────────────────

/// Supported hash algorithms for HKDF.
///
/// Each variant carries the hash function's output length (HashLen) and
/// internal block size, which are needed by both Extract and Expand.
///
/// ## BLAKE2b variant
///
/// `Blake2b` uses BLAKE2b's native keyed-hash mode (Blake2b-MAC) as the
/// pseudorandom function (PRF) instead of HMAC-SHA-256/SHA-512.  BLAKE2b
/// in keyed mode is at least as secure as HMAC-BLAKE2b and is the
/// recommended construction when BLAKE2b is the underlying primitive.
///
/// The output length is fixed at **32 bytes** (256-bit) to match the PRK
/// size expected by the Signal Protocol stack built on this library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HashAlgorithm {
    /// SHA-256: 32-byte output, 64-byte block.
    Sha256,
    /// SHA-512: 64-byte output, 128-byte block.
    Sha512,
    /// BLAKE2b in keyed mode: 32-byte output.
    ///
    /// Keyed BLAKE2b serves as the PRF in place of HMAC.  The key (PRK in
    /// Extract, PRK again in Expand) is passed via BLAKE2b's built-in key
    /// parameter; no outer/inner-pad construction is needed.
    Blake2b,
}

impl HashAlgorithm {
    /// The output length of the hash function in bytes.
    ///
    /// This determines:
    /// - The length of the PRK from Extract
    /// - The size of each T(i) block in Expand
    /// - The default salt length when none is provided
    pub fn hash_len(self) -> usize {
        match self {
            HashAlgorithm::Sha256 => 32,
            HashAlgorithm::Sha512 => 64,
            HashAlgorithm::Blake2b => 32,
        }
    }

    /// Compute the PRF (HMAC or keyed-BLAKE2b) for this algorithm.
    ///
    /// For SHA-256 and SHA-512 this wraps the RFC 2104 HMAC construction.
    /// For BLAKE2b this uses the algorithm's native keyed-hash mode, which
    /// produces an equivalent pseudorandom function without the extra
    /// inner/outer padding steps.
    fn prf(self, key: &[u8], message: &[u8]) -> Vec<u8> {
        match self {
            HashAlgorithm::Sha256 => {
                hmac(|d| sha256(d).to_vec(), 64, key, message)
            }
            HashAlgorithm::Sha512 => {
                hmac(|d| sum512(d).to_vec(), 128, key, message)
            }
            HashAlgorithm::Blake2b => {
                // BLAKE2b-keyed: key is 1–64 bytes, output 32 bytes.
                // If key is empty (e.g. zero-salt case) we fall back to
                // an unkeyed hash over key||message to stay deterministic.
                let opts = if key.is_empty() {
                    // Treat as unkeyed hash of zero-salt||message.
                    // Concatenate a 32-byte zero key prefix with the message
                    // so behaviour is consistent with the HMAC zero-key path.
                    let mut data = vec![0u8; 32];
                    data.extend_from_slice(message);
                    return b2b_hash(&data, &Blake2bOptions::new().digest_size(32))
                        .expect("blake2b digest_size=32 is always valid");
                } else {
                    // Clamp key to 64 bytes maximum (BLAKE2b limit).
                    let key_bytes = if key.len() > 64 { &key[..64] } else { key };
                    Blake2bOptions::new()
                        .key(key_bytes)
                        .digest_size(32)
                };
                b2b_hash(message, &opts)
                    .expect("blake2b key/digest_size are within valid ranges")
            }
        }
    }

    /// Backward-compatible alias used internally.
    fn hmac(self, key: &[u8], message: &[u8]) -> Vec<u8> {
        self.prf(key, message)
    }
}

/// Repository-owned fixed-output hashes admitted by the fixed-memory Extract
/// and Expand boundaries.
///
/// This is deliberately separate from [`HashAlgorithm`]. The legacy enum also
/// contains allocation-backed compatibility algorithms that are not admitted
/// for production TLS secret handling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixedHkdfHash {
    /// HMAC-SHA-256 with a 32-byte PRK.
    Sha256,
    /// HMAC-SHA-384 with a 48-byte PRK.
    Sha384,
}

impl FixedHkdfHash {
    /// The exact PRK and RFC 5869 default-salt length for this hash.
    pub const fn hash_len(self) -> usize {
        match self {
            Self::Sha256 => 32,
            Self::Sha384 => 48,
        }
    }

    /// HMAC's inner and outer hash block length for this algorithm.
    const fn block_len(self) -> usize {
        match self {
            Self::Sha256 => 64,
            Self::Sha384 => 128,
        }
    }

    /// Largest complete hash input representable by the FIPS length field.
    const fn max_message_bytes(self) -> u128 {
        match self {
            Self::Sha256 => u64::MAX as u128 / 8,
            Self::Sha384 => u128::MAX / 8,
        }
    }
}

/// Wipe-on-drop pseudorandom key produced by [`hkdf_extract_fixed`] or copied
/// from an already-derived exact-length value by [`HkdfPrk::import_exact`].
///
/// The owner uses one fixed 48-byte backing array and exposes only the selected
/// hash's 32-byte or 48-byte prefix. Debug formatting reports metadata, never
/// PRK bytes. Callers should retain this owner rather than copying its secret
/// slice into longer-lived storage.
pub struct HkdfPrk {
    algorithm: FixedHkdfHash,
    bytes: Zeroizing<[u8; 48]>,
}

/// Stable failure for importing an already-derived pseudorandom key.
///
/// The category deliberately omits the caller's length and bytes. The selected
/// algorithm's required length is public through [`FixedHkdfHash::hash_len`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HkdfPrkImportError {
    /// The borrowed input was not exactly the selected hash's output length.
    InvalidLength,
}

impl std::fmt::Display for HkdfPrkImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidLength => write!(
                f,
                "HKDF pseudorandom key must exactly match the selected hash length"
            ),
        }
    }
}

impl std::error::Error for HkdfPrkImportError {}

impl HkdfPrk {
    /// Import an already-derived pseudorandom key into fixed wipe-on-drop
    /// storage.
    ///
    /// `bytes` must be exactly [`FixedHkdfHash::hash_len`] bytes. Validation
    /// happens before any secret copy. Success copies that exact prefix into a
    /// zero-initialized 48-byte owner, so the unused SHA-256 tail remains zero.
    /// The borrowed source remains caller-owned and is not wiped here.
    ///
    /// This operation is deliberately **not** HKDF-Extract. It does not
    /// establish the input's entropy, provenance, or protocol suitability.
    /// Callers must use [`hkdf_extract_fixed`] for raw input keying material and
    /// reserve this boundary for values that are already valid pseudorandom
    /// keys, such as a hash-length TLS 1.3 secret produced by the reviewed key
    /// schedule. Importing arbitrary raw key material would be misuse.
    // Keep one uniquely named Rust-ABI symbol for the optimized-IR security
    // gate. This is not a promised C ABI; it prevents newer LLVM pipelines
    // from discarding the otherwise-unreferenced public method body.
    #[unsafe(export_name = "coding_adventures_hkdf_import_exact_ir_audit")]
    pub fn import_exact(
        algorithm: FixedHkdfHash,
        bytes: &[u8],
    ) -> Result<Self, HkdfPrkImportError> {
        if bytes.len() != algorithm.hash_len() {
            return Err(HkdfPrkImportError::InvalidLength);
        }

        let mut staging = Zeroizing::new([0u8; 48]);
        staging[..bytes.len()].copy_from_slice(bytes);
        Ok(Self {
            algorithm,
            // Copy into the caller-owned result slot rather than moving the
            // staging owner. The original staging storage must still drop and
            // scrub after that copy.
            bytes: Zeroizing::new(*staging),
        })
    }

    /// The hash algorithm bound to this PRK.
    pub const fn algorithm(&self) -> FixedHkdfHash {
        self.algorithm
    }

    /// Borrow the selected hash's exact PRK bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.algorithm.hash_len()]
    }
}

impl std::fmt::Debug for HkdfPrk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HkdfPrk")
            .field("algorithm", &self.algorithm)
            .field("length", &self.algorithm.hash_len())
            .finish_non_exhaustive()
    }
}

// ─── Error Type ──────────────────────────────────────────────────────────────

/// Errors that can occur during HKDF operations.
#[derive(Debug, PartialEq, Eq)]
pub enum HkdfError {
    /// The requested output length exceeds 255 × HashLen.
    ///
    /// The Expand phase uses a single-byte counter (0x01..0xFF), so it can
    /// produce at most 255 HMAC blocks of HashLen bytes each.
    OutputTooLong { requested: usize, maximum: usize },
    /// The requested output length is zero or negative.
    OutputTooShort,
    /// A fixed-output Extract or Expand input exceeds the selected hash's
    /// encoded message-length bound.
    InputTooLong,
    /// The fixed-output PRF rejected its key. Public Extract inputs cannot
    /// cause this because an omitted salt is replaced with HashLen zero bytes;
    /// this category preserves the underlying invariant without panicking.
    PrfRejectedKey,
}

impl std::fmt::Display for HkdfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HkdfError::OutputTooLong { requested, maximum } => {
                write!(
                    f,
                    "HKDF output length {requested} exceeds maximum {maximum} (255 * HashLen)"
                )
            }
            HkdfError::OutputTooShort => {
                write!(f, "HKDF output length must be positive")
            }
            HkdfError::InputTooLong => {
                write!(f, "HKDF input exceeds the selected hash length bound")
            }
            HkdfError::PrfRejectedKey => {
                write!(f, "HKDF pseudorandom function rejected its key")
            }
        }
    }
}

impl std::error::Error for HkdfError {}

// ─── Extract ─────────────────────────────────────────────────────────────────

fn map_fixed_hmac_error(error: HmacError) -> HkdfError {
    match error {
        HmacError::InputTooLong => HkdfError::InputTooLong,
        HmacError::EmptyKey => HkdfError::PrfRejectedKey,
    }
}

/// A borrowed fixed HMAC result that scrubs the original ABI result payload.
///
/// Protecting the borrowed array, rather than moving it into a second owner,
/// ensures the storage first written by HMAC is the storage that gets wiped.
struct FixedResultTag<'a, const N: usize>(&'a mut [u8; N]);

impl<const N: usize> Drop for FixedResultTag<'_, N> {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

fn copy_fixed_extract_tag<const N: usize>(
    result: &mut Result<[u8; N], HmacError>,
    prk: &mut [u8; 48],
) -> Result<(), HkdfError> {
    match result {
        Ok(tag) => {
            let tag = FixedResultTag(tag);
            prk[..N].copy_from_slice(&tag.0[..]);
            Ok(())
        }
        Err(HmacError::InputTooLong) => Err(HkdfError::InputTooLong),
        Err(HmacError::EmptyKey) => Err(HkdfError::PrfRejectedKey),
    }
}

/// Fixed-memory HKDF-Extract for repository-owned SHA-256 and SHA-384.
///
/// Implements RFC 5869 Section 2.2 without heap allocation:
///
/// ```text
/// PRK = HMAC-Hash(salt, IKM)
/// ```
///
/// An empty `salt` is replaced by exactly HashLen zero bytes. The algorithm is
/// selected explicitly through [`FixedHkdfHash`], and the returned [`HkdfPrk`]
/// wipes its fixed backing storage on drop. Temporary HMAC outputs are also
/// wipe-on-drop. The IKM is borrowed without allocating an aggregate input
/// buffer; the wiped hash state may retain one bounded partial block.
///
/// This function does not implement HKDF-Expand or a TLS key schedule.
pub fn hkdf_extract_fixed(
    salt: &[u8],
    ikm: &[u8],
    algorithm: FixedHkdfHash,
) -> Result<HkdfPrk, HkdfError> {
    let default_salt = [0u8; 48];
    let effective_salt = if salt.is_empty() {
        &default_salt[..algorithm.hash_len()]
    } else {
        salt
    };

    let mut prk = Zeroizing::new([0u8; 48]);
    match algorithm {
        FixedHkdfHash::Sha256 => {
            let mut result = hmac_sha256(effective_salt, ikm);
            copy_fixed_extract_tag(&mut result, &mut prk)?;
        }
        FixedHkdfHash::Sha384 => {
            let mut result = hmac_sha384(effective_salt, ikm);
            copy_fixed_extract_tag(&mut result, &mut prk)?;
        }
    }

    Ok(HkdfPrk {
        algorithm,
        // Copy into the caller-owned result slot so the original PRK staging
        // owner remains live long enough to scrub its own storage.
        bytes: Zeroizing::new(*prk),
    })
}

/// HKDF-Extract: concentrate entropy from IKM into a pseudorandom key.
///
/// Implements RFC 5869 Section 2.2:
///
/// ```text
/// PRK = HMAC-Hash(salt, IKM)
/// ```
///
/// If `salt` is empty, a string of `HashLen` zero bytes is used (per the RFC).
///
/// # Parameters
/// - `salt`: Optional salt value. Pass `&[]` for no salt.
/// - `ikm`: Input keying material.
/// - `algorithm`: Which hash function to use.
///
/// # Returns
/// The pseudorandom key (PRK), exactly `HashLen` bytes.
///
/// # Example
/// ```
/// use coding_adventures_hkdf::{hkdf_extract, HashAlgorithm};
/// let ikm = hex::decode("0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b").unwrap();
/// let salt = hex::decode("000102030405060708090a0b0c").unwrap();
/// let prk = hkdf_extract(&salt, &ikm, HashAlgorithm::Sha256);
/// assert_eq!(
///     hex::encode(&prk),
///     "077709362c2e32df0ddc3f0dc47bba6390b6c73bb50f9c3122ec844ad7c2b3e5"
/// );
/// ```
pub fn hkdf_extract(salt: &[u8], ikm: &[u8], algorithm: HashAlgorithm) -> Vec<u8> {
    // RFC 5869 Section 2.2: "if not provided, [salt] is set to a string
    // of HashLen zeros."
    //
    // When salt is empty, we create a vector of HashLen zero bytes.
    // HMAC will normalize this key to block_size bytes internally,
    // but the important thing is that we provide a deterministic,
    // non-empty key to HMAC.
    let effective_salt: Vec<u8>;
    let salt_ref = if salt.is_empty() {
        effective_salt = vec![0u8; algorithm.hash_len()];
        &effective_salt
    } else {
        salt
    };

    // Note: salt is the HMAC *key*, IKM is the *message*.
    // This follows RFC 5869 exactly.
    algorithm.hmac(salt_ref, ikm)
}

// ─── Expand ──────────────────────────────────────────────────────────────────

/// Return whether every inner HMAC input in fixed-memory Expand fits the
/// selected hash's encoded message-length field.
///
/// The HMAC stream first consumes one normalized key block, followed by the
/// logical message `T(i-1) || info || i`. Only blocks after the first include
/// `T(i-1)`, so a one-block expansion preserves the slightly larger valid
/// `info` boundary allowed by the standard. This public-length preflight occurs
/// before any caller output is changed.
fn fixed_expand_input_fits(algorithm: FixedHkdfHash, info_len: usize, block_count: usize) -> bool {
    let previous_len = if block_count > 1 {
        algorithm.hash_len()
    } else {
        0
    };
    let input_len = algorithm.block_len() as u128 + previous_len as u128 + info_len as u128 + 1;
    input_len <= algorithm.max_message_bytes()
}

/// A borrowed HMAC result tag that scrubs the original result storage on drop.
///
/// Protecting the borrowed array, rather than moving it into a second owner,
/// ensures the ABI return slot written by HMAC is the storage that gets wiped.
/// Copy one successful fixed-output HMAC block into caller output and the
/// wipe-on-drop previous-block owner. The tag remains in its original HMAC
/// result storage, which is scrubbed on every exit before its lifetime ends.
fn copy_fixed_expand_block<const N: usize>(
    result: &mut Result<[u8; N], HmacError>,
    previous: &mut [u8; 48],
    output: &mut [u8],
    written: usize,
    take: usize,
) -> Result<(), HmacError> {
    match result {
        Ok(tag) => {
            let tag = FixedResultTag(tag);
            output[written..written + take].copy_from_slice(&tag.0[..take]);
            previous[..N].copy_from_slice(&tag.0[..]);
            Ok(())
        }
        Err(HmacError::EmptyKey) => Err(HmacError::EmptyKey),
        Err(HmacError::InputTooLong) => Err(HmacError::InputTooLong),
    }
}

/// Fixed-memory HKDF-Expand for repository-owned SHA-256 and SHA-384.
///
/// Implements RFC 5869 Section 2.3 into caller-provided storage:
///
/// ```text
/// T(0) = empty
/// T(i) = HMAC-Hash(PRK, T(i-1) || info || i)
/// OKM  = first L bytes of T(1) || ... || T(N)
/// ```
///
/// The algorithm is bound to `prk`, preventing an Extract/Expand mismatch.
/// Borrowed message segments avoid an aggregate HMAC-message allocation, one
/// fixed 48-byte owner holds `T(i-1)`, and each temporary HMAC tag is wiped on
/// drop. The function itself allocates no heap storage. On success, `output`
/// belongs to the caller and is not wiped. Public length failures occur before
/// `output` changes; an unexpected HMAC failure wipes all caller output before
/// returning.
///
/// This function does not implement `HKDF-Expand-Label` or a TLS key schedule.
///
/// # Errors
///
/// Returns [`HkdfError::OutputTooShort`] when `output` is empty,
/// [`HkdfError::OutputTooLong`] when it exceeds 255 times HashLen, or
/// [`HkdfError::InputTooLong`] when an inner HMAC input would exceed the
/// selected hash's encoded message-length bound.
pub fn hkdf_expand_fixed(prk: &HkdfPrk, info: &[u8], output: &mut [u8]) -> Result<(), HkdfError> {
    let algorithm = prk.algorithm();
    let hash_len = algorithm.hash_len();
    let maximum = 255 * hash_len;

    if output.is_empty() {
        return Err(HkdfError::OutputTooShort);
    }
    if output.len() > maximum {
        return Err(HkdfError::OutputTooLong {
            requested: output.len(),
            maximum,
        });
    }

    let block_count = output.len().div_ceil(hash_len);
    if !fixed_expand_input_fits(algorithm, info.len(), block_count) {
        return Err(HkdfError::InputTooLong);
    }

    let mut previous = Zeroizing::new([0u8; 48]);
    let mut written = 0;

    for block_index in 0..block_count {
        let previous_block = if block_index == 0 {
            &[][..]
        } else {
            &previous[..hash_len]
        };
        let counter = [(block_index + 1) as u8];
        let segments = [previous_block, info, &counter[..]];
        let remaining = output.len() - written;
        let take = remaining.min(hash_len);

        let result = match algorithm {
            FixedHkdfHash::Sha256 => {
                let mut tag = hmac_sha256_segments(prk.as_bytes(), &segments);
                copy_fixed_expand_block(&mut tag, &mut previous, output, written, take)
            }
            FixedHkdfHash::Sha384 => {
                let mut tag = hmac_sha384_segments(prk.as_bytes(), &segments);
                copy_fixed_expand_block(&mut tag, &mut previous, output, written, take)
            }
        };

        if let Err(error) = result {
            output.zeroize();
            return Err(map_fixed_hmac_error(error));
        }
        written += take;
    }

    Ok(())
}

/// HKDF-Expand: derive output keying material from a pseudorandom key.
///
/// Implements RFC 5869 Section 2.3:
///
/// ```text
/// N = ceil(L / HashLen)
/// T(0) = empty
/// T(i) = HMAC-Hash(PRK, T(i-1) || info || i)   for i = 1..N
/// OKM  = first L bytes of T(1) || ... || T(N)
/// ```
///
/// # Parameters
/// - `prk`: Pseudorandom key (typically from `hkdf_extract`).
/// - `info`: Context string binding the derived key to its purpose.
/// - `length`: Desired output length in bytes. Must be 1..=255*HashLen.
/// - `algorithm`: Which hash function to use.
///
/// # Errors
/// Returns `HkdfError::OutputTooLong` if length > 255 * HashLen.
/// Returns `HkdfError::OutputTooShort` if length == 0.
///
/// # Example
/// ```
/// use coding_adventures_hkdf::{hkdf_expand, HashAlgorithm};
/// let prk = hex::decode(
///     "077709362c2e32df0ddc3f0dc47bba6390b6c73bb50f9c3122ec844ad7c2b3e5"
/// ).unwrap();
/// let info = hex::decode("f0f1f2f3f4f5f6f7f8f9").unwrap();
/// let okm = hkdf_expand(&prk, &info, 42, HashAlgorithm::Sha256).unwrap();
/// assert_eq!(
///     hex::encode(&okm),
///     "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865"
/// );
/// ```
pub fn hkdf_expand(
    prk: &[u8],
    info: &[u8],
    length: usize,
    algorithm: HashAlgorithm,
) -> Result<Vec<u8>, HkdfError> {
    let hash_len = algorithm.hash_len();
    let max_length = 255 * hash_len;

    // Validate output length.
    if length == 0 {
        return Err(HkdfError::OutputTooShort);
    }
    if length > max_length {
        return Err(HkdfError::OutputTooLong {
            requested: length,
            maximum: max_length,
        });
    }

    // Number of HMAC blocks needed: ceil(length / hash_len).
    let n = length.div_ceil(hash_len);

    // Build OKM block by block.
    //
    // Each block T(i) = HMAC-Hash(PRK, T(i-1) || info || counter_byte)
    // where PRK is the HMAC key and the concatenation is the HMAC message.
    // T(0) is the empty slice.
    let mut okm = Vec::with_capacity(n * hash_len);
    let mut t_prev: Vec<u8> = Vec::new(); // T(0) = empty

    for i in 1..=n {
        // Build the HMAC message: T(i-1) || info || counter_byte
        let mut message = Vec::with_capacity(t_prev.len() + info.len() + 1);
        message.extend_from_slice(&t_prev);
        message.extend_from_slice(info);
        // The counter is a single byte, 1-indexed. Since n <= 255 and
        // i starts at 1, the cast to u8 is always safe.
        message.push(i as u8);

        t_prev = algorithm.hmac(prk, &message);
        okm.extend_from_slice(&t_prev);
    }

    // Truncate to exactly the requested length.
    okm.truncate(length);
    Ok(okm)
}

// ─── Combined: Extract-then-Expand ──────────────────────────────────────────

/// HKDF: derive keying material from input keying material.
///
/// This is the standard "extract-then-expand" usage (RFC 5869 Section 2):
///
/// ```text
/// OKM = HKDF-Expand(HKDF-Extract(salt, IKM), info, L)
/// ```
///
/// # Parameters
/// - `salt`: Optional salt. Pass `&[]` for no salt.
/// - `ikm`: Input keying material.
/// - `info`: Context string.
/// - `length`: Desired output length in bytes.
/// - `algorithm`: Which hash function to use.
///
/// # Errors
/// Returns `HkdfError` if the output length is invalid.
///
/// # Example
/// ```
/// use coding_adventures_hkdf::{hkdf, HashAlgorithm};
/// // RFC 5869 Test Case 1
/// let ikm = hex::decode("0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b").unwrap();
/// let salt = hex::decode("000102030405060708090a0b0c").unwrap();
/// let info = hex::decode("f0f1f2f3f4f5f6f7f8f9").unwrap();
/// let okm = hkdf(&salt, &ikm, &info, 42, HashAlgorithm::Sha256).unwrap();
/// assert_eq!(
///     hex::encode(&okm),
///     "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865"
/// );
/// ```
pub fn hkdf(
    salt: &[u8],
    ikm: &[u8],
    info: &[u8],
    length: usize,
    algorithm: HashAlgorithm,
) -> Result<Vec<u8>, HkdfError> {
    let prk = hkdf_extract(salt, ikm, algorithm);
    hkdf_expand(&prk, info, length, algorithm)
}

// ─── Tests ───────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests;
