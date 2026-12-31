//! Versioned, selected-page weights and optimizer state for bounded models.

mod format;
mod grouped;

pub use grouped::{Group, GroupRequest, GroupedError, GroupedPagedState};

use format::{
    decode_page, encode_page, Manifest, ManifestFormat, PageRecord, HEADER_BYTES,
    MANIFEST_MAX_BYTES,
};
use std::{error, fmt, io};

/// Largest number of independently versioned pages in one store.
pub const MAX_PAGES: u16 = 256;
/// Largest number of binary64 values in each of a page's two vectors.
pub const MAX_WIDTH: u32 = 65_536;

/// Format limits and identities used when creating and opening a store.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Profile {
    pub pages: u16,
    pub width: u32,
    pub training_id: [u8; 32],
    pub dataset_id: [u8; 32],
}

impl Profile {
    fn validate(self) -> Result<(), Error> {
        if (1..=MAX_PAGES).contains(&self.pages) && (1..=MAX_WIDTH).contains(&self.width) {
            Ok(())
        } else {
            Err(Error::InvalidProfile)
        }
    }

    fn width(self) -> usize {
        self.width as usize
    }

    fn weights_bytes(self) -> usize {
        HEADER_BYTES + self.width() * size_of::<f64>()
    }

    fn page_bytes(self) -> usize {
        self.weights_bytes() + self.width() * size_of::<f64>()
    }
}

/// Identity of an immutable logical revision. Only the two most recent banks
/// can be represented by the backing; the manifest selects the active bank.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PageAddress {
    page: u16,
    revision: u64,
}

impl PageAddress {
    pub fn page(self) -> u16 {
        self.page
    }

    pub fn revision(self) -> u64 {
        self.revision
    }

    /// Backings that use two banks alternate them for each page independently.
    pub fn bank(self) -> u64 {
        self.revision % 2
    }
}

/// Identity of a caller-defined update. A fingerprint identifies its inputs
/// within the bound training contract and dataset.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Request {
    pub sequence: u64,
    pub page: u16,
    pub fingerprint: [u8; 32],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Update {
    Committed,
    AlreadyCommitted,
}

/// Classification of an error at the sole publication boundary.
#[derive(Debug)]
pub enum PublicationError {
    /// The previously committed manifest is still authoritative.
    Refused(io::Error),
    /// The backing cannot say which manifest is authoritative.
    Uncertain(io::Error),
}

/// A trusted exclusive backing session. A fresh session must settle any
/// prior uncertain publication before it reports the authoritative manifest.
/// Implementations must return normally and serialize access to their store.
pub trait Backing {
    /// Read the full authoritative manifest, or report absence. Return its
    /// exact length and refuse a record that exceeds the provided buffer.
    fn read_manifest(&mut self, into: &mut [u8]) -> io::Result<Option<usize>>;
    /// Check the whole record extent and exactly fill the requested prefix.
    fn read_page(
        &mut self,
        address: PageAddress,
        file_len: usize,
        into: &mut [u8],
    ) -> io::Result<()>;
    /// Write a complete inactive bank. Success makes it safe to reference
    /// from the next manifest. A failure may leave an inactive partial bank.
    fn stage_page(&mut self, address: PageAddress, bytes: &[u8]) -> io::Result<()>;
    /// Replace the authoritative manifest and confirm publication.
    fn publish_manifest(&mut self, bytes: &[u8]) -> Result<(), PublicationError>;
}

#[derive(Debug)]
pub enum Error {
    InvalidProfile,
    ProfileMismatch,
    InvalidManifest,
    InvalidPage,
    PageIndex,
    Sequence,
    NonFinite,
    AlreadyInitialized,
    MissingManifest,
    Callback(&'static str),
    Backing(io::Error),
    PublicationRefused(io::Error),
    PublicationUncertain(io::Error),
    NeedsReopen,
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidProfile => formatter.write_str("invalid paged-state profile dimensions"),
            Self::ProfileMismatch => formatter.write_str("paged-state profile does not match"),
            Self::InvalidManifest => formatter.write_str("invalid paged-state manifest"),
            Self::InvalidPage => formatter.write_str("invalid paged-state page"),
            Self::PageIndex => formatter.write_str("page index outside the profile"),
            Self::Sequence => {
                formatter.write_str("invalid paged-state update sequence or identity")
            }
            Self::NonFinite => formatter.write_str("nonfinite paged-state value"),
            Self::AlreadyInitialized => {
                formatter.write_str("paged-state store already initialized")
            }
            Self::MissingManifest => formatter.write_str("paged-state manifest is absent"),
            Self::Callback(reason) => write!(formatter, "paged-state callback refused: {reason}"),
            Self::Backing(error) => write!(formatter, "paged-state backing I/O failed: {error}"),
            Self::PublicationRefused(error) => write!(formatter, "publication refused: {error}"),
            Self::PublicationUncertain(error) => {
                write!(formatter, "publication uncertain: {error}")
            }
            Self::NeedsReopen => formatter.write_str("paged-state handle requires reopen"),
        }
    }
}

impl error::Error for Error {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::Backing(error)
            | Self::PublicationRefused(error)
            | Self::PublicationUncertain(error) => Some(error),
            _ => None,
        }
    }
}

/// A selected-page store with an exclusive lease held by its backing.
pub struct PagedState<B> {
    backing: B,
    manifest: Manifest,
    uncertain: bool,
}

impl<B: Backing> PagedState<B> {
    /// Create a store by filling one initially zeroed page at a time.
    pub fn initialize(
        backing: B,
        profile: Profile,
        fill: impl FnMut(u16, &mut [f64], &mut [f64]) -> Result<(), &'static str>,
    ) -> Result<Self, Error> {
        Self::initialize_format(backing, profile, ManifestFormat::Selected, fill)
    }

    fn initialize_format(
        mut backing: B,
        profile: Profile,
        format: ManifestFormat,
        mut fill: impl FnMut(u16, &mut [f64], &mut [f64]) -> Result<(), &'static str>,
    ) -> Result<Self, Error> {
        profile.validate()?;
        if manifest_bytes(&mut backing)?.is_some() {
            return Err(Error::AlreadyInitialized);
        }
        let mut manifest = Manifest::empty(profile, format);
        let mut bytes = vec![0; profile.page_bytes()];
        let mut weights = vec![0.0; profile.width()];
        let mut optimizer = vec![0.0; profile.width()];
        for page in 0..profile.pages {
            weights.fill(0.0);
            optimizer.fill(0.0);
            fill(page, &mut weights, &mut optimizer).map_err(Error::Callback)?;
            let address = PageAddress { page, revision: 0 };
            let record = encode_page(address, &weights, &optimizer, &mut bytes)?;
            backing
                .stage_page(address, &bytes)
                .map_err(Error::Backing)?;
            manifest.pages.push(record);
        }
        backing
            .publish_manifest(&manifest.encode())
            .map_err(publication_error)?;
        Ok(Self {
            backing,
            manifest,
            uncertain: false,
        })
    }

    /// Open and validate the manifest. Pages are verified when selected.
    pub fn open(backing: B, profile: Profile) -> Result<Self, Error> {
        Self::open_format(backing, profile, ManifestFormat::Selected)
    }

    fn open_format(
        mut backing: B,
        profile: Profile,
        format: ManifestFormat,
    ) -> Result<Self, Error> {
        profile.validate()?;
        let bytes = manifest_bytes(&mut backing)?.ok_or(Error::MissingManifest)?;
        let manifest = Manifest::decode(&bytes, format)?;
        if manifest.profile != profile {
            return Err(Error::ProfileMismatch);
        }
        Ok(Self {
            backing,
            manifest,
            uncertain: false,
        })
    }

    /// Current acknowledged cursor. An uncertain handle requires reopen.
    pub fn cursor(&self) -> Result<u64, Error> {
        self.check_session()?;
        Ok(self.manifest.sequence())
    }

    /// Verify and lend one weights prefix. No optimizer bytes are requested.
    pub fn with_weights<T>(
        &mut self,
        page: u16,
        use_weights: impl FnOnce(&[f64]) -> T,
    ) -> Result<T, Error> {
        self.check_session()?;
        Ok(use_weights(&read_weights(
            &mut self.backing,
            &self.manifest,
            page,
        )?))
    }

    /// Run the update on the selected page, or acknowledge an exact duplicate
    /// of the most recent request without page I/O.
    pub fn update(
        &mut self,
        request: Request,
        apply: impl FnOnce(&mut [f64], &mut [f64]) -> Result<(), &'static str>,
    ) -> Result<Update, Error> {
        self.check_session()?;
        let identity = request.into();
        if self.manifest.last == Some(identity) {
            return Ok(Update::AlreadyCommitted);
        }
        if self.manifest.sequence().checked_add(1) != Some(request.sequence) {
            return Err(Error::Sequence);
        }
        let record = stage_update(&mut self.backing, &self.manifest, request.page, apply)?;

        let mut candidate = self.manifest.clone();
        candidate.last = Some(identity);
        candidate.pages[usize::from(request.page)] = record;
        self.publish(candidate)
    }

    fn publish(&mut self, candidate: Manifest) -> Result<Update, Error> {
        match self.backing.publish_manifest(&candidate.encode()) {
            Ok(()) => {
                self.manifest = candidate;
                Ok(Update::Committed)
            }
            Err(error) => {
                self.uncertain = matches!(error, PublicationError::Uncertain(_));
                Err(publication_error(error))
            }
        }
    }

    fn check_session(&self) -> Result<(), Error> {
        if self.uncertain {
            Err(Error::NeedsReopen)
        } else {
            Ok(())
        }
    }
}

fn read_weights(
    backing: &mut impl Backing,
    manifest: &Manifest,
    page: u16,
) -> Result<Vec<f64>, Error> {
    let (address, record) = page_record(manifest, page)?;
    let profile = manifest.profile;
    let bytes = read_page(backing, profile, address, profile.weights_bytes())?;
    let (weights, _) = decode_page(address, profile, record, &bytes, false)?;
    Ok(weights)
}

fn stage_update(
    backing: &mut impl Backing,
    manifest: &Manifest,
    page: u16,
    apply: impl FnOnce(&mut [f64], &mut [f64]) -> Result<(), &'static str>,
) -> Result<PageRecord, Error> {
    let (address, record) = page_record(manifest, page)?;
    let profile = manifest.profile;
    let mut bytes = read_page(backing, profile, address, profile.page_bytes())?;
    let (mut weights, mut optimizer) = decode_page(address, profile, record, &bytes, true)?;
    apply(&mut weights, &mut optimizer).map_err(Error::Callback)?;
    let revision = address.revision.checked_add(1).ok_or(Error::Sequence)?;
    let next = PageAddress {
        revision,
        ..address
    };
    let record = encode_page(next, &weights, &optimizer, &mut bytes)?;
    backing.stage_page(next, &bytes).map_err(Error::Backing)?;
    Ok(record)
}

fn page_record(manifest: &Manifest, page: u16) -> Result<(PageAddress, PageRecord), Error> {
    let record = *manifest
        .pages
        .get(usize::from(page))
        .ok_or(Error::PageIndex)?;
    Ok((
        PageAddress {
            page,
            revision: record.revision,
        },
        record,
    ))
}

fn read_page(
    backing: &mut impl Backing,
    profile: Profile,
    address: PageAddress,
    length: usize,
) -> Result<Vec<u8>, Error> {
    let mut bytes = vec![0; length];
    backing
        .read_page(address, profile.page_bytes(), &mut bytes)
        .map_err(Error::Backing)?;
    Ok(bytes)
}

fn publication_error(error: PublicationError) -> Error {
    match error {
        PublicationError::Refused(error) => Error::PublicationRefused(error),
        PublicationError::Uncertain(error) => Error::PublicationUncertain(error),
    }
}

fn manifest_bytes(backing: &mut impl Backing) -> Result<Option<Vec<u8>>, Error> {
    let mut bytes = vec![0; MANIFEST_MAX_BYTES];
    let length = backing.read_manifest(&mut bytes).map_err(Error::Backing)?;
    match length {
        None => Ok(None),
        Some(length) if length <= bytes.len() => {
            bytes.truncate(length);
            Ok(Some(bytes))
        }
        Some(_) => Err(Error::InvalidManifest),
    }
}
