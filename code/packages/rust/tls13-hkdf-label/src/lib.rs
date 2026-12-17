//! Bounded, allocation-free TLS 1.3 `HKDF-Expand-Label` and `Derive-Secret`
//! composition.
//!
//! RFC 8446 section 7.1 domain-separates every TLS 1.3 HKDF expansion by
//! serializing a public output length, the fixed `"tls13 "` namespace plus a
//! caller label, and a public context. This crate owns that serialization and
//! composes it with the repository-owned fixed-memory HKDF boundary. The same
//! PRK-bound algorithm policy also enforces the exact transcript-hash and
//! output lengths for one `Derive-Secret` operation. It does not select a
//! cipher suite or compose a complete TLS key schedule.
//!
//! ```
//! use tls13_hkdf_label::HkdfLabel;
//!
//! let label = HkdfLabel::new(16, b"key", b"").unwrap();
//! let mut storage = [0u8; 13];
//! let encoded = label.encode(&mut storage).unwrap();
//!
//! assert_eq!(encoded, b"\x00\x10\x09tls13 key\x00");
//! ```

#![forbid(unsafe_code)]

use coding_adventures_hkdf::{hkdf_expand_fixed, HkdfError, HkdfPrk};
use core::fmt;

/// The namespace prepended to every caller label by RFC 8446 section 7.1.
pub const TLS13_LABEL_PREFIX: &[u8; 6] = b"tls13 ";

/// The shortest caller label that can produce the RFC-required seven-byte
/// prefixed label.
pub const MIN_LABEL_LENGTH: usize = 1;

/// The longest caller label after reserving six of the one-byte length's 255
/// values for [`TLS13_LABEL_PREFIX`].
pub const MAX_LABEL_LENGTH: usize = u8::MAX as usize - TLS13_LABEL_PREFIX.len();

/// The context is encoded behind a one-byte length.
pub const MAX_CONTEXT_LENGTH: usize = u8::MAX as usize;

/// `uint16 length`, two one-byte vector lengths, and the largest label and
/// context payloads.
pub const MAX_ENCODED_LENGTH: usize = 2 + 1 + u8::MAX as usize + 1 + u8::MAX as usize;

/// Stable, payload-free failures for TLS 1.3 HKDF label framing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HkdfLabelError {
    /// The RFC structure requires the prefixed label to contain at least seven
    /// bytes, so a caller label cannot be empty.
    EmptyLabel,
    /// Prefix plus caller label would not fit behind the one-byte length.
    LabelTooLong,
    /// Context would not fit behind the one-byte length.
    ContextTooLong,
    /// Caller-owned output cannot hold the complete encoding.
    OutputTooSmall,
}

impl fmt::Display for HkdfLabelError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let category = match self {
            Self::EmptyLabel => "TLS 1.3 HKDF label is empty",
            Self::LabelTooLong => "TLS 1.3 HKDF label exceeds its bound",
            Self::ContextTooLong => "TLS 1.3 HKDF context exceeds its bound",
            Self::OutputTooSmall => "TLS 1.3 HKDF label output is too small",
        };
        formatter.write_str(category)
    }
}

impl std::error::Error for HkdfLabelError {}

/// Stable failures for fixed-memory TLS 1.3 `HKDF-Expand-Label`.
#[derive(Debug, PartialEq, Eq)]
pub enum HkdfExpandLabelError {
    /// Caller output cannot be represented by the RFC's two-byte length.
    OutputLengthTooLarge,
    /// Public label or context framing failed.
    Framing(HkdfLabelError),
    /// Repository-owned fixed-memory HKDF expansion failed.
    Expand(HkdfError),
}

impl fmt::Display for HkdfExpandLabelError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutputLengthTooLarge => {
                formatter.write_str("TLS 1.3 HKDF output exceeds its framing bound")
            }
            Self::Framing(error) => write!(formatter, "TLS 1.3 HKDF framing failed: {error}"),
            Self::Expand(error) => write!(formatter, "TLS 1.3 HKDF expansion failed: {error}"),
        }
    }
}

impl std::error::Error for HkdfExpandLabelError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::OutputLengthTooLarge => None,
            Self::Framing(error) => Some(error),
            Self::Expand(error) => Some(error),
        }
    }
}

/// Stable failures for one fixed-memory TLS 1.3 `Derive-Secret` operation.
#[derive(Debug, PartialEq, Eq)]
pub enum DeriveSecretError {
    /// The supplied transcript hash is not exactly Hash.length bytes.
    TranscriptHashLengthMismatch { expected: usize, actual: usize },
    /// Caller-owned secret output is not exactly Hash.length bytes.
    OutputLengthMismatch { expected: usize, actual: usize },
    /// The underlying fixed-memory `HKDF-Expand-Label` operation failed.
    Expand(HkdfExpandLabelError),
}

impl fmt::Display for DeriveSecretError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TranscriptHashLengthMismatch { expected, actual } => write!(
                formatter,
                "TLS 1.3 transcript hash length {actual} does not match selected hash length {expected}"
            ),
            Self::OutputLengthMismatch { expected, actual } => write!(
                formatter,
                "TLS 1.3 derived secret length {actual} does not match selected hash length {expected}"
            ),
            Self::Expand(error) => write!(formatter, "TLS 1.3 secret derivation failed: {error}"),
        }
    }
}

impl std::error::Error for DeriveSecretError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::TranscriptHashLengthMismatch { .. } | Self::OutputLengthMismatch { .. } => None,
            Self::Expand(error) => Some(error),
        }
    }
}

/// Validated public inputs for one RFC 8446 `HkdfLabel` encoding.
///
/// Private fields make the length bounds an invariant rather than a convention.
/// The borrowed label and context are public protocol metadata, never secret
/// key material.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HkdfLabel<'a> {
    output_length: u16,
    label: &'a [u8],
    context: &'a [u8],
}

impl<'a> HkdfLabel<'a> {
    /// Validate the complete set of public framing inputs.
    pub fn new(
        output_length: u16,
        label: &'a [u8],
        context: &'a [u8],
    ) -> Result<Self, HkdfLabelError> {
        if label.len() < MIN_LABEL_LENGTH {
            return Err(HkdfLabelError::EmptyLabel);
        }
        if label.len() > MAX_LABEL_LENGTH {
            return Err(HkdfLabelError::LabelTooLong);
        }
        if context.len() > MAX_CONTEXT_LENGTH {
            return Err(HkdfLabelError::ContextTooLong);
        }

        Ok(Self {
            output_length,
            label,
            context,
        })
    }

    /// Return the public output length encoded in the first two bytes.
    #[must_use]
    pub const fn output_length(&self) -> u16 {
        self.output_length
    }

    /// Return the caller label without the fixed TLS namespace prefix.
    #[must_use]
    pub const fn label(&self) -> &'a [u8] {
        self.label
    }

    /// Return the public context bytes.
    #[must_use]
    pub const fn context(&self) -> &'a [u8] {
        self.context
    }

    /// Return the exact caller-owned storage required by [`Self::encode`].
    #[must_use]
    pub const fn encoded_len(&self) -> usize {
        2 + 1 + TLS13_LABEL_PREFIX.len() + self.label.len() + 1 + self.context.len()
    }

    /// Encode the RFC 8446 structure into caller-owned storage.
    ///
    /// Capacity is checked before the first write. On failure the complete
    /// output slice is unchanged. On success only the returned prefix is
    /// modified; any excess caller capacity is left untouched.
    pub fn encode<'output>(
        &self,
        output: &'output mut [u8],
    ) -> Result<&'output [u8], HkdfLabelError> {
        let encoded_len = self.encoded_len();
        if output.len() < encoded_len {
            return Err(HkdfLabelError::OutputTooSmall);
        }

        let prefixed_label_len = TLS13_LABEL_PREFIX.len() + self.label.len();
        let mut cursor = 0;

        output[cursor..cursor + 2].copy_from_slice(&self.output_length.to_be_bytes());
        cursor += 2;

        output[cursor] = prefixed_label_len as u8;
        cursor += 1;
        output[cursor..cursor + TLS13_LABEL_PREFIX.len()].copy_from_slice(TLS13_LABEL_PREFIX);
        cursor += TLS13_LABEL_PREFIX.len();
        output[cursor..cursor + self.label.len()].copy_from_slice(self.label);
        cursor += self.label.len();

        output[cursor] = self.context.len() as u8;
        cursor += 1;
        output[cursor..cursor + self.context.len()].copy_from_slice(self.context);

        Ok(&output[..encoded_len])
    }
}

/// Derive caller-owned output with TLS 1.3 `HKDF-Expand-Label`.
///
/// The public RFC 8446 `HkdfLabel` information is encoded into one fixed-size
/// stack buffer, then passed to repository-owned [`hkdf_expand_fixed`]. The
/// algorithm is carried by `prk`, so framing cannot choose a hash that
/// disagrees with Extract. The function performs no heap allocation.
///
/// Public length, label, and context failures occur before `output` changes.
/// The underlying fixed-memory HKDF boundary preserves that property for its
/// public failures and wipes caller output if an unexpected PRF failure occurs.
/// Successful output remains caller-owned.
///
/// This function does not select a cipher suite, compose a TLS key schedule,
/// process handshake or record state, or provide certificate or transport
/// authority.
///
/// # Example
///
/// ```
/// use coding_adventures_hkdf::{hkdf_extract_fixed, FixedHkdfHash};
/// use tls13_hkdf_label::hkdf_expand_label_fixed;
///
/// let prk = hkdf_extract_fixed(b"salt", b"ikm", FixedHkdfHash::Sha256).unwrap();
/// let mut output = [0u8; 16];
/// hkdf_expand_label_fixed(&prk, b"key", b"transcript hash", &mut output).unwrap();
/// ```
pub fn hkdf_expand_label_fixed(
    prk: &HkdfPrk,
    label: &[u8],
    context: &[u8],
    output: &mut [u8],
) -> Result<(), HkdfExpandLabelError> {
    let output_length =
        u16::try_from(output.len()).map_err(|_| HkdfExpandLabelError::OutputLengthTooLarge)?;
    let label =
        HkdfLabel::new(output_length, label, context).map_err(HkdfExpandLabelError::Framing)?;
    let mut info_storage = [0u8; MAX_ENCODED_LENGTH];
    let info = label
        .encode(&mut info_storage)
        .map_err(HkdfExpandLabelError::Framing)?;

    hkdf_expand_fixed(prk, info, output).map_err(HkdfExpandLabelError::Expand)
}

/// Derive one Hash.length TLS 1.3 secret from an already-computed transcript
/// hash.
///
/// RFC 8446 section 7.1 defines:
///
/// ```text
/// Derive-Secret(Secret, Label, Messages) =
///     HKDF-Expand-Label(Secret, Label, Transcript-Hash(Messages), Hash.length)
/// ```
///
/// This boundary deliberately accepts `transcript_hash`, not `Messages`. It
/// does not own transcript sequencing or hashing. The algorithm carried by the
/// wipe-on-drop `prk` determines the sole accepted transcript-hash and output
/// lengths: 32 bytes for SHA-256 or 48 bytes for SHA-384. Those public lengths
/// are checked before caller output changes, then the operation delegates to
/// [`hkdf_expand_label_fixed`] and inherits its stack-only framing and
/// unexpected-PRF output wipe.
///
/// This function is one key-schedule primitive. It does not label or retain
/// early, handshake, master, traffic, exporter, or resumption secret state and
/// does not provide handshake, record, certificate, transport, or HTTPS
/// authority.
///
/// # Example
///
/// ```
/// use coding_adventures_hkdf::{hkdf_extract_fixed, FixedHkdfHash};
/// use tls13_hkdf_label::derive_secret_from_transcript_hash_fixed;
///
/// let prk = hkdf_extract_fixed(b"salt", b"ikm", FixedHkdfHash::Sha256).unwrap();
/// let transcript_hash = [0x42; 32];
/// let mut secret = [0u8; 32];
/// derive_secret_from_transcript_hash_fixed(
///     &prk,
///     b"c hs traffic",
///     &transcript_hash,
///     &mut secret,
/// )
/// .unwrap();
/// ```
pub fn derive_secret_from_transcript_hash_fixed(
    prk: &HkdfPrk,
    label: &[u8],
    transcript_hash: &[u8],
    output: &mut [u8],
) -> Result<(), DeriveSecretError> {
    let expected = prk.algorithm().hash_len();
    if transcript_hash.len() != expected {
        return Err(DeriveSecretError::TranscriptHashLengthMismatch {
            expected,
            actual: transcript_hash.len(),
        });
    }
    if output.len() != expected {
        return Err(DeriveSecretError::OutputLengthMismatch {
            expected,
            actual: output.len(),
        });
    }

    hkdf_expand_label_fixed(prk, label, transcript_hash, output).map_err(DeriveSecretError::Expand)
}

#[cfg(test)]
mod tests;
