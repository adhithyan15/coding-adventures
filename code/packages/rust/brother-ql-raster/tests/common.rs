//! Shared builders. The decoder here is written independently of the encoder:
//! it reads the bytes literally.
#![allow(dead_code)]

use brother_ql_raster::*;
use coding_adventures_test_bootstrap::prng::SplitMix64;
use print_raster::{Pixel, Raster, RasterLimits, RasterSpec};
use printer_dialect::testing::drain_encoder;
use printer_dialect::{DialectError, JobHeader, StreamDialect};
use printer_model::testing::ScriptedJob;
use printer_model::{DeviceAddress, DeviceIdentity, DeviceJob, JobTag, JobTicket};

pub fn identity() -> DeviceIdentity {
    DeviceIdentity::new(DeviceAddress::Usb {
        bus_path: printer_model::BoundedText::cut("1"),
    })
}

pub fn page(width: u32, height: u32) -> Raster {
    Raster::new(RasterSpec::mono(width, height, 300), RasterLimits::DEFAULT).unwrap()
}

pub fn random_page(rng: &mut SplitMix64, width: u32, height: u32) -> Raster {
    let mut p = page(width, height);
    for _ in 0..24 {
        p.fill_rect(
            rng.bounded(u64::from(width)) as i64,
            rng.bounded(u64::from(height)) as i64,
            1 + rng.bounded(5),
            1 + rng.bounded(3),
            Pixel::Mono(true),
        )
        .unwrap();
    }
    p
}

pub fn job(pages: Vec<Raster>) -> ScriptedJob {
    ScriptedJob::new(JobTag::new("t").unwrap(), pages)
}

/// The resolved medium for a tape width.
pub fn media(width_mm: u8) -> printer_dialect::ResolvedMedia {
    Ql800::new(ModelLimits::QL_800)
        .capabilities(&identity())
        .media
        .resolved
        .into_iter()
        .find(|r| Some(&r.media) == media_continuous(width_mm, &ModelLimits::QL_800).as_ref())
        .unwrap()
}

/// Encodes a whole job with output buffers of the given sizes.
pub fn encode(
    pages: &[Raster],
    ticket: &JobTicket,
    width_mm: u8,
    sizes: &[usize],
) -> Result<Vec<u8>, DialectError> {
    let specs: Vec<RasterSpec> = pages.iter().map(Raster::spec).collect();
    let mut j = job(pages.to_vec());
    let tag = *j.tag();
    let header = JobHeader {
        tag: &tag,
        page_count: j.page_count(),
        page_specs: &specs,
    };
    let mut encoder =
        Ql800::new(ModelLimits::QL_800).begin_job(&header, &media(width_mm), ticket)?;
    Ok(drain_encoder(&mut encoder, &mut j, sizes).expect("encoding failed"))
}

/// One decoded page: its declared line count, its lines and its terminator.
pub struct Decoded {
    pub declared: u32,
    pub first: bool,
    pub lines: Vec<Vec<u8>>,
    pub end: u8,
}

/// Reads the literal job layout.
pub fn decode(bytes: &[u8]) -> Option<Vec<Decoded>> {
    let mut at = 402;
    if bytes.get(..400)?.iter().any(|&b| b != 0) || bytes.get(400..402)? != [0x1B, 0x40] {
        return None;
    }
    let mut pages = Vec::new();
    while at < bytes.len() {
        // Raster mode, then print information.
        if bytes.get(at..at + 7)? != [0x1B, 0x69, 0x61, 0x01, 0x1B, 0x69, 0x7A] {
            return None;
        }
        let info = bytes.get(at + 7..at + 17)?;
        let declared = u32::from_le_bytes(info[4..8].try_into().ok()?);
        let first = info[8] == 0;
        at += 17;
        // ESC i x commands until the first raster line.
        while bytes.get(at)? == &0x1B {
            at += if bytes.get(at + 2)? == &b'd' { 5 } else { 4 };
        }
        let mut lines = Vec::new();
        while bytes.get(at)? == &0x67 {
            if bytes.get(at + 1..at + 3)? != [0x00, 0x5A] {
                return None;
            }
            lines.push(bytes.get(at + 3..at + 93)?.to_vec());
            at += 93;
        }
        let end = *bytes.get(at)?;
        at += 1;
        pages.push(Decoded {
            declared,
            first,
            lines,
            end,
        });
    }
    Some(pages)
}

/// Back from stream bits to page dots, for 62 mm tape.
pub fn dots_62(line: &[u8]) -> Vec<u32> {
    (0..720u32)
        .filter(|&bit| line[(bit / 8) as usize] & (0x80 >> (bit % 8)) != 0)
        .map(|bit| 707 - bit)
        .rev()
        .collect()
}
