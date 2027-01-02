mod manifest;

use super::{
    format::{decode_page, encode_page, PageRecord},
    publication_error, Backing, Error, PageAddress, Profile, PublicationError, Update, MAX_PAGES,
    MAX_WIDTH,
};
use manifest::{LastPair, Manifest, MAX_BYTES};

/// Shape and identities of a V3 router-and-experts store.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PairedProfile {
    pub experts: u16,
    pub router_width: u32,
    pub expert_width: u32,
    pub training_id: [u8; 32],
    pub dataset_id: [u8; 32],
}

impl PairedProfile {
    fn validate(self) -> Result<(), Error> {
        if (1..MAX_PAGES).contains(&self.experts)
            && (1..=MAX_WIDTH).contains(&self.router_width)
            && (1..=MAX_WIDTH).contains(&self.expert_width)
        {
            Ok(())
        } else {
            Err(Error::InvalidProfile)
        }
    }

    fn pages(self) -> u16 {
        self.experts + 1
    }

    fn is_expert(self, page: u16) -> bool {
        (1..=self.experts).contains(&page)
    }

    fn page_profile(self, page: u16) -> Profile {
        let width = if page == 0 {
            self.router_width
        } else {
            self.expert_width
        };
        Profile {
            pages: self.pages(),
            width,
            training_id: self.training_id,
            dataset_id: self.dataset_id,
        }
    }
}

/// Identity of one caller-defined sparse step.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PairedRequest {
    pub sequence: u64,
    pub fingerprint: [u8; 32],
}

/// An acknowledged sparse step and the expert page selected at that step.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PairedUpdate {
    pub outcome: Update,
    pub expert: u16,
}

/// A V3 store that stages the router and one expert under its backing lease.
pub struct PairedPagedState<B> {
    backing: B,
    manifest: Manifest,
    uncertain: bool,
}

impl<B: Backing> PairedPagedState<B> {
    /// Create a paired store with independent router and expert extents.
    pub fn initialize(
        mut backing: B,
        profile: PairedProfile,
        mut fill: impl FnMut(u16, &mut [f64], &mut [f64]) -> Result<(), &'static str>,
    ) -> Result<Self, Error> {
        profile.validate()?;
        if read_manifest(&mut backing)?.is_some() {
            return Err(Error::AlreadyInitialized);
        }
        let mut manifest = Manifest::empty(profile);
        for page in 0..profile.pages() {
            let extent = profile.page_profile(page);
            let mut contents = Page {
                address: PageAddress { page, revision: 0 },
                encoded: vec![0; extent.page_bytes()],
                weights: vec![0.0; extent.width()],
                optimizer: vec![0.0; extent.width()],
            };
            fill(page, &mut contents.weights, &mut contents.optimizer).map_err(Error::Callback)?;
            manifest.pages.push(contents.write(&mut backing)?);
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

    /// Open an authoritative V3 manifest under a fresh backing session.
    pub fn open(mut backing: B, profile: PairedProfile) -> Result<Self, Error> {
        profile.validate()?;
        let bytes = read_manifest(&mut backing)?.ok_or(Error::MissingManifest)?;
        let manifest = Manifest::decode(&bytes)?;
        if manifest.profile != profile {
            return Err(Error::ProfileMismatch);
        }
        Ok(Self {
            backing,
            manifest,
            uncertain: false,
        })
    }

    /// Return the acknowledged sparse step cursor.
    pub fn cursor(&self) -> Result<u64, Error> {
        if self.uncertain {
            Err(Error::NeedsReopen)
        } else {
            Ok(self.manifest.cursor())
        }
    }

    /// Verify and lend the current weights prefix of a router or expert page.
    pub fn with_weights<T>(
        &mut self,
        page: u16,
        use_weights: impl FnOnce(&[f64]) -> T,
    ) -> Result<T, Error> {
        self.cursor()?;
        let contents = self.read_page(page, false)?;
        Ok(use_weights(&contents.weights))
    }

    /// Select on the prior router, then transform the router and one expert.
    ///
    /// Each callback receives only its own page and the chosen expert index.
    /// Successful staging publishes a single V3 manifest. An exact duplicate
    /// recalls its expert and leaves the backing pages and callbacks untouched.
    pub fn update_pair(
        &mut self,
        request: PairedRequest,
        select: impl FnOnce(&[f64]) -> Result<u16, &'static str>,
        apply_router: impl FnOnce(u16, &mut [f64], &mut [f64]) -> Result<(), &'static str>,
        apply_expert: impl FnOnce(u16, &mut [f64], &mut [f64]) -> Result<(), &'static str>,
    ) -> Result<PairedUpdate, Error> {
        let cursor = self.cursor()?;
        if let Some(last) = self.manifest.last.filter(|last| last.request == request) {
            return Ok(PairedUpdate {
                outcome: Update::AlreadyCommitted,
                expert: last.expert,
            });
        }
        if cursor.checked_add(1) != Some(request.sequence) {
            return Err(Error::Sequence);
        }

        let mut router = self.read_page(0, true)?;
        let expert = select(&router.weights).map_err(Error::Callback)?;
        if !self.manifest.profile.is_expert(expert) {
            return Err(Error::PageIndex);
        }
        apply_router(expert, &mut router.weights, &mut router.optimizer)
            .map_err(Error::Callback)?;
        // Staging consumes the router buffers before the expert read.
        let router_record = router.write_next(&mut self.backing)?;
        let mut selected = self.read_page(expert, true)?;
        apply_expert(expert, &mut selected.weights, &mut selected.optimizer)
            .map_err(Error::Callback)?;
        let expert_record = selected.write_next(&mut self.backing)?;

        let mut candidate = self.manifest.clone();
        candidate.pages[0] = router_record;
        candidate.pages[usize::from(expert)] = expert_record;
        candidate.last = Some(LastPair { request, expert });
        match self.backing.publish_manifest(&candidate.encode()) {
            Ok(()) => {
                self.manifest = candidate;
                Ok(PairedUpdate {
                    outcome: Update::Committed,
                    expert,
                })
            }
            Err(error) => {
                self.uncertain = matches!(error, PublicationError::Uncertain(_));
                Err(publication_error(error))
            }
        }
    }

    fn read_page(&mut self, page: u16, full: bool) -> Result<Page, Error> {
        let record = *self
            .manifest
            .pages
            .get(usize::from(page))
            .ok_or(Error::PageIndex)?;
        let profile = self.manifest.profile.page_profile(page);
        let address = PageAddress {
            page,
            revision: record.revision,
        };
        let length = if full {
            profile.page_bytes()
        } else {
            profile.weights_bytes()
        };
        let mut encoded = vec![0; length];
        self.backing
            .read_page(address, profile.page_bytes(), &mut encoded)
            .map_err(Error::Backing)?;
        let (weights, optimizer) = decode_page(address, profile, record, &encoded, full)?;
        Ok(Page {
            address,
            encoded,
            weights,
            optimizer,
        })
    }
}

struct Page {
    address: PageAddress,
    encoded: Vec<u8>,
    weights: Vec<f64>,
    optimizer: Vec<f64>,
}

impl Page {
    fn write(mut self, backing: &mut impl Backing) -> Result<PageRecord, Error> {
        let record = encode_page(
            self.address,
            &self.weights,
            &self.optimizer,
            &mut self.encoded,
        )?;
        backing
            .stage_page(self.address, &self.encoded)
            .map_err(Error::Backing)?;
        Ok(record)
    }

    fn write_next(mut self, backing: &mut impl Backing) -> Result<PageRecord, Error> {
        self.address.revision = self
            .address
            .revision
            .checked_add(1)
            .ok_or(Error::Sequence)?;
        self.write(backing)
    }
}

fn read_manifest(backing: &mut impl Backing) -> Result<Option<Vec<u8>>, Error> {
    let mut encoded = vec![0; MAX_BYTES];
    match backing
        .read_manifest(&mut encoded)
        .map_err(Error::Backing)?
    {
        None => Ok(None),
        Some(length) if length <= MAX_BYTES => {
            encoded.truncate(length);
            Ok(Some(encoded))
        }
        Some(_) => Err(Error::InvalidManifest),
    }
}
