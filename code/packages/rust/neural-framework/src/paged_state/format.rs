use super::{Error, PageAddress, Profile, Request, MAX_PAGES};
use coding_adventures_sha256::sha256;

const VERSION: u16 = 1;
const PAGE_MAGIC: &[u8; 8] = b"NVPAGE01";
const MANIFEST_MAGIC: &[u8; 8] = b"NVSTATE1";
const NO_REQUEST: u16 = u16::MAX;
pub(super) const HEADER_BYTES: usize = 24;
const MANIFEST_HEADER: usize = 122;
const PAGE_RECORD_BYTES: usize = 72;
const DIGEST_BYTES: usize = 32;
pub(super) const MANIFEST_MAX_BYTES: usize =
    MANIFEST_HEADER + PAGE_RECORD_BYTES * MAX_PAGES as usize + DIGEST_BYTES;

#[derive(Clone, Copy)]
pub(super) struct PageRecord {
    pub revision: u64,
    pub(super) weights_digest: [u8; 32],
    pub(super) page_digest: [u8; 32],
}

#[derive(Clone)]
pub(super) struct Manifest {
    pub profile: Profile,
    pub last: Option<Request>,
    pub pages: Vec<PageRecord>,
}

impl Manifest {
    pub fn empty(profile: Profile) -> Self {
        Self {
            profile,
            last: None,
            pages: Vec::with_capacity(usize::from(profile.pages)),
        }
    }

    pub fn sequence(&self) -> u64 {
        self.last.map_or(0, |request| request.sequence)
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(manifest_length(self.profile.pages));
        out.extend(MANIFEST_MAGIC);
        out.extend(VERSION.to_le_bytes());
        out.extend(self.profile.pages.to_le_bytes());
        out.extend(self.profile.width.to_le_bytes());
        out.extend(self.sequence().to_le_bytes());
        out.extend(self.profile.training_id);
        out.extend(self.profile.dataset_id);
        out.extend(
            self.last
                .map_or(NO_REQUEST, |request| request.page)
                .to_le_bytes(),
        );
        out.extend(self.last.map_or([0; 32], |request| request.fingerprint));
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
            .split_last_chunk::<DIGEST_BYTES>()
            .ok_or(Error::InvalidManifest)?;
        if sha256(body) != *digest {
            return Err(Error::InvalidManifest);
        }
        let mut input = body;
        if take::<8>(&mut input)? != *MANIFEST_MAGIC
            || u16::from_le_bytes(take(&mut input)?) != VERSION
        {
            return Err(Error::InvalidManifest);
        }
        let pages = u16::from_le_bytes(take(&mut input)?);
        let width = u32::from_le_bytes(take(&mut input)?);
        let sequence = u64::from_le_bytes(take(&mut input)?);
        let training_id = take(&mut input)?;
        let dataset_id = take(&mut input)?;
        let last_page = u16::from_le_bytes(take(&mut input)?);
        let fingerprint = take(&mut input)?;
        let profile = Profile {
            pages,
            width,
            training_id,
            dataset_id,
        };
        profile.validate().map_err(|_| Error::InvalidManifest)?;
        if encoded.len() != manifest_length(pages) {
            return Err(Error::InvalidManifest);
        }
        let last = match (sequence, last_page) {
            (0, NO_REQUEST) if fingerprint == [0; 32] => None,
            (1.., page) if page < pages => Some(Request {
                sequence,
                page,
                fingerprint,
            }),
            _ => return Err(Error::InvalidManifest),
        };
        let mut page_records = Vec::with_capacity(usize::from(pages));
        let mut total = 0u64;
        for _ in 0..pages {
            let revision = u64::from_le_bytes(take(&mut input)?);
            let weights_digest = take(&mut input)?;
            let page_digest = take(&mut input)?;
            total = total.checked_add(revision).ok_or(Error::InvalidManifest)?;
            page_records.push(PageRecord {
                revision,
                weights_digest,
                page_digest,
            });
        }
        if total != sequence
            || last.is_some_and(|request| page_records[usize::from(request.page)].revision == 0)
        {
            return Err(Error::InvalidManifest);
        }
        Ok(Self {
            profile,
            last,
            pages: page_records,
        })
    }
}

fn manifest_length(pages: u16) -> usize {
    MANIFEST_HEADER + PAGE_RECORD_BYTES * usize::from(pages) + DIGEST_BYTES
}

pub(super) fn take<const N: usize>(input: &mut &[u8]) -> Result<[u8; N], Error> {
    let (value, rest) = input
        .split_first_chunk::<N>()
        .ok_or(Error::InvalidManifest)?;
    *input = rest;
    Ok(*value)
}

fn header(address: PageAddress, width: usize) -> [u8; HEADER_BYTES] {
    let mut header = [0; HEADER_BYTES];
    header[..8].copy_from_slice(PAGE_MAGIC);
    header[8..10].copy_from_slice(&VERSION.to_le_bytes());
    header[10..12].copy_from_slice(&address.page.to_le_bytes());
    header[12..16].copy_from_slice(&(width as u32).to_le_bytes());
    header[16..].copy_from_slice(&address.revision.to_le_bytes());
    header
}

pub(super) fn encode_page(
    address: PageAddress,
    weights: &[f64],
    optimizer: &[f64],
    encoded: &mut [u8],
) -> Result<PageRecord, Error> {
    encoded[..HEADER_BYTES].copy_from_slice(&header(address, weights.len()));
    for (value, word) in weights
        .iter()
        .chain(optimizer)
        .zip(encoded[HEADER_BYTES..].as_chunks_mut::<8>().0)
    {
        if !value.is_finite() {
            return Err(Error::NonFinite);
        }
        *word = value.to_le_bytes();
    }
    let weights_end = HEADER_BYTES + std::mem::size_of_val(weights);
    Ok(PageRecord {
        revision: address.revision,
        weights_digest: sha256(&encoded[..weights_end]),
        page_digest: sha256(encoded),
    })
}

pub(super) fn decode_page(
    address: PageAddress,
    profile: Profile,
    record: PageRecord,
    encoded: &[u8],
    full: bool,
) -> Result<(Vec<f64>, Vec<f64>), Error> {
    if !encoded.starts_with(&header(address, profile.width()))
        || sha256(&encoded[..profile.weights_bytes()]) != record.weights_digest
        || (full && sha256(encoded) != record.page_digest)
    {
        return Err(Error::InvalidPage);
    }
    let (weights, optimizer) =
        encoded[HEADER_BYTES..].split_at(profile.weights_bytes() - HEADER_BYTES);
    Ok((decode_floats(weights)?, decode_floats(optimizer)?))
}

fn decode_floats(bytes: &[u8]) -> Result<Vec<f64>, Error> {
    let mut values = Vec::with_capacity(bytes.len() / size_of::<f64>());
    for word in bytes.as_chunks::<8>().0 {
        let value = f64::from_le_bytes(*word);
        if !value.is_finite() {
            return Err(Error::NonFinite);
        }
        values.push(value);
    }
    Ok(values)
}
