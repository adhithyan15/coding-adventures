use super::{PairedProfile, PairedRequest};
use crate::paged_state::{
    format::{take, PageRecord},
    Error, MAX_PAGES,
};
use coding_adventures_sha256::sha256;

const MAGIC: &[u8; 8] = b"NVSTATE1";
const VERSION: u16 = 3;
const NO_EXPERT: u16 = u16::MAX;
const HEADER: usize = 126;
const RECORD: usize = 72;
const DIGEST: usize = 32;
pub(super) const MAX_BYTES: usize = manifest_length(MAX_PAGES);

#[derive(Clone, Copy)]
pub(super) struct LastPair {
    pub request: PairedRequest,
    pub expert: u16,
}

#[derive(Clone)]
pub(super) struct Manifest {
    pub profile: PairedProfile,
    pub last: Option<LastPair>,
    pub pages: Vec<PageRecord>,
}

impl Manifest {
    pub fn empty(profile: PairedProfile) -> Self {
        Self {
            profile,
            last: None,
            pages: Vec::with_capacity(usize::from(profile.pages())),
        }
    }

    pub fn cursor(&self) -> u64 {
        self.last.map_or(0, |last| last.request.sequence)
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(manifest_length(self.profile.pages()));
        out.extend(MAGIC);
        out.extend(VERSION.to_le_bytes());
        out.extend(self.profile.experts.to_le_bytes());
        out.extend(self.profile.router_width.to_le_bytes());
        out.extend(self.profile.expert_width.to_le_bytes());
        out.extend(self.cursor().to_le_bytes());
        out.extend(self.profile.training_id);
        out.extend(self.profile.dataset_id);
        out.extend(
            self.last
                .map_or(NO_EXPERT, |last| last.expert)
                .to_le_bytes(),
        );
        out.extend(self.last.map_or([0; 32], |last| last.request.fingerprint));
        for page in &self.pages {
            out.extend(page.revision.to_le_bytes());
            out.extend(page.weights_digest);
            out.extend(page.page_digest);
        }
        out.extend(sha256(&out));
        out
    }

    pub fn decode(encoded: &[u8]) -> Result<Self, Error> {
        let (body, digest) = encoded
            .split_last_chunk::<DIGEST>()
            .ok_or(Error::InvalidManifest)?;
        if sha256(body) != *digest {
            return Err(Error::InvalidManifest);
        }
        let mut input = body;
        if take::<8>(&mut input)? != *MAGIC || u16::from_le_bytes(take(&mut input)?) != VERSION {
            return Err(Error::InvalidManifest);
        }
        let experts = u16::from_le_bytes(take(&mut input)?);
        let router_width = u32::from_le_bytes(take(&mut input)?);
        let expert_width = u32::from_le_bytes(take(&mut input)?);
        let cursor = u64::from_le_bytes(take(&mut input)?);
        let profile = PairedProfile {
            experts,
            router_width,
            expert_width,
            training_id: take(&mut input)?,
            dataset_id: take(&mut input)?,
        };
        profile.validate().map_err(|_| Error::InvalidManifest)?;
        if encoded.len() != manifest_length(profile.pages()) {
            return Err(Error::InvalidManifest);
        }
        let last_expert = u16::from_le_bytes(take(&mut input)?);
        let fingerprint = take(&mut input)?;
        let last = match (cursor, last_expert) {
            (0, NO_EXPERT) if fingerprint == [0; 32] => None,
            (1.., expert) if profile.is_expert(expert) => Some(LastPair {
                request: PairedRequest {
                    sequence: cursor,
                    fingerprint,
                },
                expert,
            }),
            _ => return Err(Error::InvalidManifest),
        };

        let mut pages = Vec::with_capacity(usize::from(profile.pages()));
        let router = read_record(&mut input)?;
        if router.revision != cursor {
            return Err(Error::InvalidManifest);
        }
        pages.push(router);
        let mut expert_revisions = 0_u64;
        for _ in 0..experts {
            let record = read_record(&mut input)?;
            expert_revisions = expert_revisions
                .checked_add(record.revision)
                .ok_or(Error::InvalidManifest)?;
            pages.push(record);
        }
        if expert_revisions != cursor
            || last.is_some_and(|last| pages[usize::from(last.expert)].revision == 0)
        {
            return Err(Error::InvalidManifest);
        }
        Ok(Self {
            profile,
            last,
            pages,
        })
    }
}

fn read_record(input: &mut &[u8]) -> Result<PageRecord, Error> {
    Ok(PageRecord {
        revision: u64::from_le_bytes(take(input)?),
        weights_digest: take(input)?,
        page_digest: take(input)?,
    })
}

const fn manifest_length(pages: u16) -> usize {
    HEADER + RECORD * pages as usize + DIGEST
}
