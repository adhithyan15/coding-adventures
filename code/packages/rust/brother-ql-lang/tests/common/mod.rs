//! Shared job builders. The builder here is test code and deliberately does
//! not use the crate's table to write bytes: the literal bytes are the oracle.
#![allow(dead_code)]

use brother_ql_lang::{Expectations, Loaded, ModelLimits, QlValidator};
use command_stream::validate::{JobSummary, JobValidator, ValidationError};

pub const CUPS_JOB: &[u8] = include_bytes!("../fixtures/ql800-hello-cups.bin");
pub const IOKIT_JOB: &[u8] = include_bytes!("../fixtures/ql800-hello-iokit.bin");

pub const MODEL: ModelLimits = ModelLimits::QL_800;

pub const HARDWARE: Expectations = Expectations {
    model: MODEL,
    loaded: Some(Loaded::continuous(62)),
    pages: 1,
};

/// Offsets into a job built by [`job`].
pub const AT_INIT: usize = 400;
pub const AT_SWITCH: usize = 402;
pub const AT_INFO: usize = 406;
pub const AT_VARIOUS: usize = 419;
pub const AT_EVERY: usize = 423;
pub const AT_EXPANDED: usize = 427;
pub const AT_MARGIN: usize = 431;
pub const AT_LINES: usize = 436;

/// One raster line with black dots on stream pins 12 and 707 (the edges of
/// 62 mm tape).
pub fn line() -> [u8; 93] {
    let mut l = [0u8; 93];
    l[..3].copy_from_slice(&[0x67, 0x00, 0x5A]);
    l[3 + 1] = 0x08;
    l[3 + 88] = 0x10;
    l
}

/// A job of `pages` pages of `lines` lines, as the hardware takes it.
pub fn job(pages: u32, lines: u32) -> Vec<u8> {
    let mut v = vec![0u8; 400];
    v.extend_from_slice(&[0x1B, 0x40]);
    for page in 0..pages {
        v.extend_from_slice(&[0x1B, 0x69, 0x61, 0x01]);
        v.extend_from_slice(&[0x1B, 0x69, 0x7A, 0x86, 0x0A, 0x3E, 0x00]);
        v.extend_from_slice(&lines.to_le_bytes());
        v.extend_from_slice(&[u8::from(page > 0), 0x00]);
        v.extend_from_slice(&[0x1B, 0x69, 0x4D, 0x40, 0x1B, 0x69, 0x41, 0x01]);
        v.extend_from_slice(&[0x1B, 0x69, 0x4B, 0x08, 0x1B, 0x69, 0x64, 0x23, 0x00]);
        for _ in 0..lines {
            v.extend_from_slice(&line());
        }
        v.push(if page + 1 == pages { 0x1A } else { 0x0C });
    }
    v
}

pub fn validate(
    expect: Expectations,
    bytes: &[u8],
    chunk: usize,
) -> Result<JobSummary, ValidationError> {
    let mut v = QlValidator::new(expect);
    for c in bytes.chunks(chunk.max(1)) {
        v.push(c)?;
    }
    v.finish()
}
