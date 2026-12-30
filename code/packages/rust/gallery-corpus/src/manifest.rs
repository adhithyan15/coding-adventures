//! The corpus manifest: one tab-separated line per case.
//!
//! ```text
//! id  format  input  input_sha256  reference  reference_sha256  width  height  supported  twin
//! ```
//!
//! | column | meaning |
//! |---|---|
//! | `id` | unique name of the case, `[A-Za-z0-9._-]` |
//! | `format` | `jpeg`, `gif` or `png` |
//! | `input` | the file an independent encoder wrote |
//! | `reference` | the pixels an independent decoder read from it (PNM) |
//! | `supported` | `yes`: refusing this file is a bug; `no`: a typed refusal is fine |
//! | `twin` | `-`, or the id of the same picture encoded without restart markers |
//!
//! Lines starting with `#` and empty lines are ignored.

use std::collections::{BTreeMap, BTreeSet};

use coding_adventures_sha256::sha256_hex;

use crate::store::{check_name, read_bounded, ByteStore, StoreError};

/// The formats of P0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Format {
    /// JPEG (IC04).
    Jpeg,
    /// GIF, first frame (IC07).
    Gif,
    /// PNG.
    Png,
}

impl Format {
    /// The manifest spelling.
    pub fn name(self) -> &'static str {
        match self {
            Self::Jpeg => "jpeg",
            Self::Gif => "gif",
            Self::Png => "png",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "jpeg" => Some(Self::Jpeg),
            "gif" => Some(Self::Gif),
            "png" => Some(Self::Png),
            _ => None,
        }
    }
}

/// Whether a file is known to be a good one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Validity {
    /// Every case of a manifest: it was written by someone who knows. A
    /// reference that calls such a file damaged is broken.
    Known,
    /// A file found in the wild, whose headers were read but which may be
    /// damaged. A reference that calls it damaged is telling us something.
    Unknown,
}

/// One corpus case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Case {
    /// Unique id.
    pub id: String,
    /// File format of the input.
    pub format: Format,
    /// Store name of the encoded file.
    pub input: String,
    /// Lower-case hex SHA-256 of the input.
    pub input_sha256: String,
    /// Store name of the reference pixels.
    pub reference: String,
    /// Lower-case hex SHA-256 of the reference.
    pub reference_sha256: String,
    /// Expected width.
    pub width: u32,
    /// Expected height.
    pub height: u32,
    /// Whether the decoders are required to read this file.
    pub supported: bool,
    /// The restart-free encoding of the same picture, if there is one.
    pub twin: Option<String>,
    /// [`Validity::Known`] for every case read from a manifest.
    pub validity: Validity,
}

/// Maximums applied while reading a manifest and its files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ManifestLimits {
    /// Bytes of manifest text.
    pub max_manifest_bytes: usize,
    /// Number of cases.
    pub max_cases: usize,
    /// Width and height of a case.
    pub max_dimension: u32,
    /// Bytes of one input or reference file.
    pub max_file_bytes: usize,
}

impl Default for ManifestLimits {
    fn default() -> Self {
        Self {
            max_manifest_bytes: 1 << 20,
            max_cases: 4096,
            max_dimension: 4096,
            max_file_bytes: 1 << 26,
        }
    }
}

/// Why a manifest was refused. Lines are numbered from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManifestError {
    /// The text is over `max_manifest_bytes`.
    TooLong,
    /// The bytes are not UTF-8.
    NotUtf8,
    /// More than `max_cases` cases.
    TooManyCases,
    /// A line does not have ten columns.
    Columns { line: usize },
    /// A column holds a value outside its grammar.
    Field { line: usize, column: &'static str },
    /// Two cases share an id.
    DuplicateId { line: usize },
    /// `twin` names no case of the same format.
    UnknownTwin { line: usize },
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLong => f.write_str("manifest too long"),
            Self::NotUtf8 => f.write_str("manifest is not UTF-8"),
            Self::TooManyCases => f.write_str("manifest has too many cases"),
            Self::Columns { line } => write!(f, "manifest line {line}: wrong column count"),
            Self::Field { line, column } => write!(f, "manifest line {line}: bad {column}"),
            Self::DuplicateId { line } => write!(f, "manifest line {line}: duplicate id"),
            Self::UnknownTwin { line } => write!(f, "manifest line {line}: unknown twin"),
        }
    }
}

impl std::error::Error for ManifestError {}

/// Why a manifest or one of its files could not be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CorpusError {
    /// The store failed.
    Store(StoreError),
    /// The manifest was refused.
    Manifest(ManifestError),
    /// A file does not have the digest the manifest promises.
    DigestMismatch,
}

impl std::fmt::Display for CorpusError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Store(error) => write!(f, "corpus store: {error}"),
            Self::Manifest(error) => write!(f, "corpus: {error}"),
            Self::DigestMismatch => f.write_str("corpus file digest mismatch"),
        }
    }
}

impl std::error::Error for CorpusError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Store(error) => Some(error),
            Self::Manifest(error) => Some(error),
            Self::DigestMismatch => None,
        }
    }
}

/// An id is a safe name with no slash.
pub fn valid_id(id: &str) -> bool {
    !id.contains('/') && check_name(id).is_ok()
}

fn valid_digest(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A parsed, validated manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    cases: Vec<Case>,
}

impl Manifest {
    /// The cases in manifest order.
    pub fn cases(&self) -> &[Case] {
        &self.cases
    }

    /// The case with this id.
    pub fn case(&self, id: &str) -> Option<&Case> {
        self.cases.iter().find(|case| case.id == id)
    }

    /// Parses manifest bytes.
    pub fn parse(bytes: &[u8], limits: &ManifestLimits) -> Result<Self, ManifestError> {
        if bytes.len() > limits.max_manifest_bytes {
            return Err(ManifestError::TooLong);
        }
        let text = std::str::from_utf8(bytes).map_err(|_| ManifestError::NotUtf8)?;
        let mut cases: Vec<Case> = Vec::new();
        let mut lines: Vec<usize> = Vec::new();
        let mut ids = BTreeSet::new();
        for (line, content) in (1..).zip(text.lines()) {
            if content.is_empty() || content.starts_with('#') {
                continue;
            }
            if cases.len() >= limits.max_cases {
                return Err(ManifestError::TooManyCases);
            }
            let case = parse_line(line, content, limits)?;
            if !ids.insert(case.id.clone()) {
                return Err(ManifestError::DuplicateId { line });
            }
            cases.push(case);
            lines.push(line);
        }
        // A map, not a scan per case: the twin check stays n log n.
        let formats: BTreeMap<&str, Format> = cases
            .iter()
            .map(|case| (case.id.as_str(), case.format))
            .collect();
        for (case, &line) in cases.iter().zip(&lines) {
            if let Some(twin) = &case.twin {
                if formats.get(twin.as_str()) != Some(&case.format) {
                    return Err(ManifestError::UnknownTwin { line });
                }
            }
        }
        Ok(Self { cases })
    }

    /// Reads and parses the manifest stored under `name`.
    pub fn load(
        store: &dyn ByteStore,
        name: &str,
        limits: &ManifestLimits,
    ) -> Result<Self, CorpusError> {
        let bytes =
            read_bounded(store, name, limits.max_manifest_bytes).map_err(CorpusError::Store)?;
        Self::parse(&bytes, limits).map_err(CorpusError::Manifest)
    }
}

fn parse_line(line: usize, content: &str, limits: &ManifestLimits) -> Result<Case, ManifestError> {
    let columns: Vec<&str> = content.split('\t').collect();
    let &[id, format, input, input_sha256, reference, reference_sha256, width, height, supported, twin] =
        columns.as_slice()
    else {
        return Err(ManifestError::Columns { line });
    };
    let bad = |column| ManifestError::Field { line, column };
    let dimension = |text: &str, column| {
        text.parse::<u32>()
            .ok()
            .filter(|&value| value >= 1 && value <= limits.max_dimension)
            .ok_or(bad(column))
    };
    if !valid_id(id) {
        return Err(bad("id"));
    }
    check_name(input).map_err(|_| bad("input"))?;
    check_name(reference).map_err(|_| bad("reference"))?;
    if !valid_digest(input_sha256) {
        return Err(bad("input_sha256"));
    }
    if !valid_digest(reference_sha256) {
        return Err(bad("reference_sha256"));
    }
    Ok(Case {
        validity: Validity::Known,
        id: id.to_string(),
        format: Format::parse(format).ok_or(bad("format"))?,
        input: input.to_string(),
        input_sha256: input_sha256.to_string(),
        reference: reference.to_string(),
        reference_sha256: reference_sha256.to_string(),
        width: dimension(width, "width")?,
        height: dimension(height, "height")?,
        supported: match supported {
            "yes" => true,
            "no" => false,
            _ => return Err(bad("supported")),
        },
        twin: match twin {
            "-" => None,
            other if valid_id(other) => Some(other.to_string()),
            _ => return Err(bad("twin")),
        },
    })
}

/// Reads `name` and refuses it unless it has the promised digest.
///
/// A fixture that changed on disk, or a store that lies, must not quietly
/// become the new truth.
pub fn read_verified(
    store: &dyn ByteStore,
    name: &str,
    sha256: &str,
    max_len: usize,
) -> Result<Vec<u8>, CorpusError> {
    let bytes = read_bounded(store, name, max_len).map_err(CorpusError::Store)?;
    if sha256_hex(&bytes) == sha256 {
        Ok(bytes)
    } else {
        Err(CorpusError::DigestMismatch)
    }
}
