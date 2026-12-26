//! The other side of the comparison.
//!
//! [`ReferenceDecoder`] is deliberately small: a case (which says the format
//! and size) and the file bytes in, pixels out. That is all a committed file,
//! an external program, or a wrapper around another library needs, so new
//! oracles are new implementations and never a change to this trait.

use gallery_corpus::manifest::read_verified;
use gallery_corpus::{ByteStore, Case, CorpusError};
use pixel_container::PixelContainer;

use crate::pnm::{self, PnmError};

/// What the reference says about a file.
#[derive(Clone, Debug, PartialEq)]
pub enum Reference {
    /// An undamaged file with these pixels.
    Image(PixelContainer),
    /// The reference reports damage, or rejects the file, and gives no
    /// complete picture.
    Damaged,
    /// The reference reports damage but still produced a picture of the
    /// stated size (`djpeg` with warnings).
    DamagedImage(PixelContainer),
}

/// Why the reference could not answer. Never read as agreement: the verdict is
/// [`crate::Verdict::Inconclusive`], which fails the run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReferenceError {
    /// The tool or data is not available.
    Unavailable,
    /// The tool claimed success but also wrote a warning, so its answer is
    /// not trusted.
    Warned,
    /// The stored reference could not be read or did not match its digest.
    Corpus(CorpusError),
    /// The reference output was not understood.
    Pnm(PnmError),
    /// The reference gave a picture of a different size than the case states.
    Size,
}

impl std::fmt::Display for ReferenceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable => f.write_str("reference unavailable"),
            Self::Warned => f.write_str("reference wrote a warning"),
            Self::Corpus(error) => write!(f, "{error}"),
            Self::Pnm(error) => write!(f, "bad reference output: {error:?}"),
            Self::Size => f.write_str("reference size disagrees with the case"),
        }
    }
}

impl std::error::Error for ReferenceError {}

/// An independent decoder.
pub trait ReferenceDecoder {
    /// The reference pixels for `input`, which is the verified file of `case`.
    fn reference(&self, case: &Case, input: &[u8]) -> Result<Reference, ReferenceError>;

    /// Whether the pixels are the stored ones that the known list's `pixels`
    /// ceilings were measured against.
    ///
    /// Another decoder, or another version of one, rounds a little differently,
    /// so a number below a ceiling says nothing about the codec under test
    /// unless this is true. Defaults to `false`; a larger number is refused
    /// either way.
    fn is_stored(&self) -> bool {
        false
    }
}

/// Reference pixels committed beside the corpus, written by an independent
/// decoder when the fixture was made.
pub struct CommittedReference<'a> {
    store: &'a dyn ByteStore,
    max_bytes: usize,
    max_pixels: u64,
}

impl<'a> CommittedReference<'a> {
    /// Reads references from `store` within the given limits.
    pub fn new(store: &'a dyn ByteStore, max_bytes: usize, max_pixels: u64) -> Self {
        Self {
            store,
            max_bytes,
            max_pixels,
        }
    }
}

impl ReferenceDecoder for CommittedReference<'_> {
    fn reference(&self, case: &Case, _input: &[u8]) -> Result<Reference, ReferenceError> {
        let bytes = read_verified(
            self.store,
            &case.reference,
            &case.reference_sha256,
            self.max_bytes,
        )
        .map_err(ReferenceError::Corpus)?;
        let image = pnm::parse(&bytes, self.max_pixels).map_err(ReferenceError::Pnm)?;
        if (image.width, image.height) != (case.width, case.height) {
            return Err(ReferenceError::Size);
        }
        Ok(Reference::Image(image))
    }

    fn is_stored(&self) -> bool {
        true
    }
}
