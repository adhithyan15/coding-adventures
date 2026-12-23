//! Security bounds, scalar validators, and fail-closed error taxonomy for
//! `audio-project-bundle` (`AUD10`).
//!
//! Every public constructor, parser, serializer, path validator, and recovery
//! routine enforces upfront resource limits and checked arithmetic:
//!
//! - **CWE-20 (Improper Input Validation)**: Non-finite floats, NUL/control
//!   characters, malformed timecodes, and empty/invalid identifiers fail closed.
//! - **CWE-22 (Path Traversal)**: Strict relative path containment rejects
//!   `..`, `.`, leading/trailing slashes, backslashes, UNC paths, Windows drive
//!   prefixes, NTFS Alternate Data Streams, reserved Windows device names, and
//!   symlink/junction bundle metadata.
//! - **CWE-190 / CWE-191 (Integer Overflow / Underflow)**: Checked `u64` and
//!   `usize` arithmetic on every offset, count, length, and budget calculation.
//! - **CWE-400 / CWE-674 / CWE-1333**: Upfront caps on manifest bytes, asset
//!   counts, JSON nesting (`MAX_JSON_DEPTH = 32` iterative), journal entries,
//!   EDL/label bounds, cumulative `WorkBudget` / `MAX_ALLOC_BYTES`, and zero
//!   regular expressions.

use std::error::Error;
use std::fmt;

/// Canonical manifest schema identifier.
pub const SCHEMA_VERSION: &str = "aud10-project-bundle-v1";

/// Maximum serialized JSON manifest size in bytes (**CWE-400**: `16 MiB`).
pub const MAX_MANIFEST_BYTES: usize = 16_777_216;

/// Maximum asset/clip references in one project manifest (**CWE-400**: `16,384`).
pub const MAX_ASSETS: usize = 16_384;

/// Maximum JSON container nesting depth (**CWE-674**: `32`).
pub const MAX_JSON_DEPTH: usize = 32;

/// Maximum decoded JSON string length in bytes (**CWE-400**: `64 KiB`).
pub const MAX_JSON_STRING_BYTES: usize = 65_536;

/// Maximum elements in one JSON array (**CWE-400**: `65,536`).
pub const MAX_JSON_ARRAY_LEN: usize = 65_536;

/// Maximum keys in one JSON object (**CWE-400**: `65,536`).
pub const MAX_JSON_OBJECT_KEYS: usize = 65_536;

/// Maximum JSON structural/scalar tokens per parse (**CWE-400**: `2,097,152`).
pub const MAX_JSON_TOKENS: usize = 2_097_152;

/// Maximum canonical relative path length in UTF-8 bytes (**CWE-22 / CWE-400**: `512`).
pub const MAX_PATH_BYTES: usize = 512;

/// Maximum `/` segments in a canonical relative path (**CWE-22 / CWE-400**: `32`).
pub const MAX_PATH_SEGMENTS: usize = 32;

/// Maximum UTF-8 byte length of a single relative path segment (**CWE-22 / CWE-400**: `128`).
pub const MAX_SEGMENT_BYTES: usize = 128;

/// Maximum byte length of an `asset_id` identifier (**CWE-20**: `128`).
pub const MAX_ASSET_ID_BYTES: usize = 128;

/// Maximum byte length of a `project_name` (**CWE-20**: `256`).
pub const MAX_PROJECT_NAME_BYTES: usize = 256;

/// Maximum logical referenced clip byte size (**CWE-400**: `1 GiB`).
pub const MAX_ASSET_BYTES: u64 = 1_073_741_824;

/// Maximum declared track count in a manifest (**CWE-400**: `4,096`).
pub const MAX_TRACKS: u32 = 4_096;

/// Minimum supported audio sample rate in Hertz (`8,000` Hz).
pub const MIN_SAMPLE_RATE_HZ: u32 = 8_000;

/// Maximum supported audio sample rate in Hertz (`384,000` Hz).
pub const MAX_SAMPLE_RATE_HZ: u32 = 384_000;

/// Maximum entries in an autosave / recovery journal (**CWE-400**: `65,536`).
pub const MAX_JOURNAL_ENTRIES: usize = 65_536;

/// Maximum serialized recovery journal byte length (**CWE-400**: `32 MiB`).
pub const MAX_JOURNAL_BYTES: usize = 33_554_432;

/// Maximum payload bytes in a single journal entry (**CWE-400**: `64 KiB`).
pub const MAX_JOURNAL_PAYLOAD_BYTES: usize = 65_536;

/// Maximum CMX 3600 EDL input byte length (**CWE-400**: `4 MiB`).
pub const MAX_EDL_BYTES: usize = 4_194_304;

/// Maximum edit events in one CMX 3600 EDL document (**CWE-400**: `16,384`).
pub const MAX_EDL_EVENTS: usize = 16_384;

/// Maximum byte length of a single CMX 3600 EDL line (**CWE-400**: `1,024`).
pub const MAX_EDL_LINE_BYTES: usize = 1_024;

/// Maximum Audacity label track `.txt` byte length (**CWE-400**: `4 MiB`).
pub const MAX_LABEL_BYTES: usize = 4_194_304;

/// Maximum entries in an Audacity label track (**CWE-400**: `65,536`).
pub const MAX_LABELS: usize = 65_536;

/// Maximum UTF-8 byte length of one Audacity label text (**CWE-400**: `1,024`).
pub const MAX_LABEL_TEXT_BYTES: usize = 1_024;

/// Maximum finite timestamp in seconds for Audacity labels (`1.0e9` s).
pub const MAX_LABEL_TIME_SEC: f64 = 1.0e9;

/// Flush-to-Zero (FTZ) canonicalization threshold for Audacity timestamps (`1.0e-30`).
pub const SUBNORMAL_THRESHOLD: f64 = 1.0e-30;

/// Maximum cumulative CPU work budget units per [`crate::WorkBudget`] (**CWE-400 / CWE-407**).
pub const MAX_WORK_BUDGET: u64 = 268_435_456;

/// Maximum cumulative tracked heap allocation bytes per [`crate::WorkBudget`] (**CWE-400 / CWE-789**).
pub const MAX_ALLOC_BYTES: u64 = 67_108_864;

/// Fail-closed error taxonomy for `audio-project-bundle` (`AUD10`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BundleError {
    /// Invalid scalar, empty identifier, non-finite float, or semantic violation (**CWE-20**).
    InvalidInput {
        field: &'static str,
        reason: String,
    },
    /// Checked integer addition, subtraction, or size conversion overflowed (**CWE-190 / CWE-191**).
    ArithmeticOverflow { context: &'static str },
    /// Structural, byte-size, or allocation cap exceeded (**CWE-400 / CWE-674**).
    LimitExceeded {
        limit: &'static str,
        actual: u64,
        max: u64,
    },
    /// Path containment or symlink/junction metadata rule violated (**CWE-22**).
    PathViolation { reason: &'static str },
    /// Duplicate key in a JSON object or duplicate `asset_id`/`rel_path` in manifest (**CWE-20**).
    DuplicateKey { key: String },
    /// Syntactically invalid, truncated, or trailing-garbage JSON (**CWE-20**).
    MalformedJson { offset: usize, reason: &'static str },
    /// SHA-256 or CRC32C digest mismatch on clip verification or journal replay (**CWE-345**).
    ChecksumMismatch { seq: u64 },
    /// Non-monotonic or out-of-sequence journal entry number.
    SequenceError { expected: u64, actual: u64 },
    /// Malformed CMX 3600 EDL or Audacity label track input (**CWE-20**).
    MalformedExchange { line: usize, reason: &'static str },
    /// Caller's [`crate::WorkBudget`] exhausted (**CWE-400 / CWE-407**).
    WorkBudgetExhausted { requested: u64, remaining: u64 },
}

impl fmt::Display for BundleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput { field, reason } => {
                write!(f, "invalid input '{field}': {reason}")
            }
            Self::ArithmeticOverflow { context } => {
                write!(f, "arithmetic overflow during {context}")
            }
            Self::LimitExceeded { limit, actual, max } => {
                write!(f, "{limit} exceeded: {actual} > {max}")
            }
            Self::PathViolation { reason } => {
                write!(f, "path containment violation: {reason}")
            }
            Self::DuplicateKey { key } => {
                write!(f, "duplicate key '{key}'")
            }
            Self::MalformedJson { offset, reason } => {
                write!(f, "malformed JSON at byte {offset}: {reason}")
            }
            Self::ChecksumMismatch { seq } => {
                write!(f, "checksum mismatch at sequence {seq}")
            }
            Self::SequenceError { expected, actual } => {
                write!(f, "sequence error: expected {expected}, got {actual}")
            }
            Self::MalformedExchange { line, reason } => {
                write!(f, "malformed interchange at line {line}: {reason}")
            }
            Self::WorkBudgetExhausted {
                requested,
                remaining,
            } => {
                write!(
                    f,
                    "work budget exhausted: requested {requested}, remaining {remaining}"
                )
            }
        }
    }
}

impl Error for BundleError {}

/// Validate a sample rate in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]` (`[8000, 384000]`).
pub fn validate_sample_rate(sample_rate_hz: u32) -> Result<u32, BundleError> {
    if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&sample_rate_hz) {
        return Err(BundleError::InvalidInput {
            field: "sample_rate_hz",
            reason: format!(
                "{sample_rate_hz} Hz out of range [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}]"
            ),
        });
    }
    Ok(sample_rate_hz)
}

/// Validate a canonical `asset_id` (`1..=MAX_ASSET_ID_BYTES`, ASCII `[A-Za-z0-9_.-]`).
pub fn validate_asset_id(asset_id: &str) -> Result<(), BundleError> {
    if asset_id.is_empty() {
        return Err(BundleError::InvalidInput {
            field: "asset_id",
            reason: "must be non-empty".to_string(),
        });
    }
    if asset_id.len() > MAX_ASSET_ID_BYTES {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_ASSET_ID_BYTES",
            actual: asset_id.len() as u64,
            max: MAX_ASSET_ID_BYTES as u64,
        });
    }
    if !asset_id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
    {
        return Err(BundleError::InvalidInput {
            field: "asset_id",
            reason: "only ASCII [A-Za-z0-9_.-] allowed".to_string(),
        });
    }
    if asset_id == "." || asset_id == ".." {
        return Err(BundleError::InvalidInput {
            field: "asset_id",
            reason: "dot segments are forbidden as asset_id".to_string(),
        });
    }
    Ok(())
}

/// Return `true` if `ch` is a control character or Unicode BIDI / invisible format spoofing character (**CWE-451**).
#[must_use]
pub fn is_forbidden_control_or_bidi(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch,
            '\u{00AD}'
                | '\u{061C}'
                | '\u{180E}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{206F}'
                | '\u{FEFF}'
                | '\u{FFF9}'..='\u{FFFB}'
        )
}

/// Validate a project name (`1..=MAX_PROJECT_NAME_BYTES`, no control or BIDI format characters).
pub fn validate_project_name(name: &str) -> Result<(), BundleError> {
    if name.is_empty() {
        return Err(BundleError::InvalidInput {
            field: "project_name",
            reason: "must be non-empty".to_string(),
        });
    }
    if name.len() > MAX_PROJECT_NAME_BYTES {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_PROJECT_NAME_BYTES",
            actual: name.len() as u64,
            max: MAX_PROJECT_NAME_BYTES as u64,
        });
    }
    if name.chars().any(is_forbidden_control_or_bidi) {
        return Err(BundleError::InvalidInput {
            field: "project_name",
            reason: "control or Unicode BIDI/format characters are forbidden".to_string(),
        });
    }
    Ok(())
}
