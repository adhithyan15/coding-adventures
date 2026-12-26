//! What the device answers inside a sealed record (sections 5.5 and 20).
//!
//! | type | message | fields |
//! |---|---|---|
//! | `0x30` | `Ok` | none |
//! | `0x31` | `Info` | kind, firmware version, capability bits, network state |
//! | `0x32` | `ScanPage` | state, page count, entries |
//! | `0x33` | `Status` | txn, phase, stage, error, warnings, confidence, seconds |
//! | `0x3F` | `Error` | code |
//!
//! Every other type byte is reserved and refused.

use core::fmt;

use crate::scan::ScanEntries;
use crate::tlv::{byte, fixed, parse, required, short, word, Writer};
use crate::values::{
    Capabilities, DetailConfidence, JoinStage, NetworkState, Phase, ScanState, Warnings,
};
use crate::{CodecError, Decoded, ProvisionError, MAX_MESSAGE_LEN};

const OK: u8 = 0x30;
const INFO: u8 = 0x31;
const SCAN_PAGE: u8 = 0x32;
const STATUS: u8 = 0x33;
const ERROR: u8 = 0x3F;

/// The most pages of one scan.
pub const MAX_PAGES: u8 = 4;
/// The longest commit fail-safe, in seconds.
pub const MAX_ROLLBACK_SECONDS: u16 = 120;

/// `Info`: what the device is.
///
/// `Debug` shows no byte of the two texts: they arrived from a peer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Info<'a> {
    /// 1 to 32 bytes.
    pub device_kind: &'a [u8],
    /// 1 to 32 bytes.
    pub firmware_version: &'a [u8],
    /// What it can do.
    pub capabilities: Capabilities,
    /// The state of its network.
    pub network_state: NetworkState,
}

impl fmt::Debug for Info<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Info(..)")
    }
}

fn text_ok(text: &[u8]) -> bool {
    (1..=32).contains(&text.len()) | flawed!(values_unchecked)
}

/// `ScanPage`: one page of the networks found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanPage<'a> {
    /// Running, done or failed.
    pub state: ScanState,
    /// Pages there are, 0 to [`MAX_PAGES`]; 0 unless done.
    pub page_count: u8,
    /// This page's networks; none when there is no page.
    pub entries: ScanEntries<'a>,
}

impl ScanPage<'_> {
    fn check(&self) -> Result<(), CodecError> {
        let counted = self.page_count <= MAX_PAGES
            && (self.state == ScanState::Done || self.page_count == 0)
            && (self.page_count != 0 || self.entries.is_empty());
        match counted | flawed!(accepts_bad_scan_pages) {
            true => Ok(()),
            false => Err(CodecError::Malformed),
        }
    }
}

/// `Status`: where an attempt stands. All seven fields are required, and they
/// must agree with each other (section 20.7):
///
/// | phase | error | stage | seconds |
/// |---|---|---|---|
/// | `Unknown` | none or `StorageCorrupt` | none | 0 |
/// | `Staged`, `Committed` | none | none | 0 |
/// | `Trying` | none | any | 0 |
/// | `AwaitingCommit` | none | none | 0 to 120 |
/// | `RolledBack` | some | any | 0 |
///
/// The confidence is `None` exactly when there is no error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status<'a> {
    /// The attempt.
    pub txn: &'a [u8; 16],
    /// Where it stands.
    pub phase: Phase,
    /// The join stage, if one is running or one failed.
    pub stage: Option<JoinStage>,
    /// The error, if any.
    pub error: Option<ProvisionError>,
    /// The warnings.
    pub warnings: Warnings,
    /// How the error is known.
    pub detail_confidence: DetailConfidence,
    /// Seconds until the trial is undone.
    pub rollback_seconds: u16,
}

impl Status<'_> {
    fn check(&self) -> Result<(), CodecError> {
        let (error, stage, seconds) = (self.error, self.stage, self.rollback_seconds);
        let quiet = error.is_none() && stage.is_none() && seconds == 0;
        let agrees = match self.phase {
            Phase::Unknown => {
                matches!(error, None | Some(ProvisionError::StorageCorrupt))
                    && stage.is_none()
                    && seconds == 0
            }
            Phase::Staged | Phase::Committed => quiet,
            Phase::Trying => error.is_none() && seconds == 0,
            Phase::AwaitingCommit => {
                error.is_none() && stage.is_none() && seconds <= MAX_ROLLBACK_SECONDS
            }
            Phase::RolledBack => error.is_some() && seconds == 0,
        };
        let known = error.is_none() == (self.detail_confidence == DetailConfidence::None);
        match (agrees && known) | flawed!(accepts_inconsistent_status) {
            true => Ok(()),
            false => Err(CodecError::Malformed),
        }
    }
}

/// The codes `Error` never carries: they belong to the handshake.
fn error_may_carry(code: ProvisionError) -> bool {
    !matches!(
        code,
        ProvisionError::AuthFailed | ProvisionError::NotArmed | ProvisionError::RateLimited
    ) | flawed!(any_code_in_error)
}

/// `Error`: the request was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ErrorReply {
    /// Why. Not `AuthFailed`, `NotArmed`, `RateLimited` or
    /// `Timeout(Response)`.
    pub code: ProvisionError,
}

/// One answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply<'a> {
    /// `0x30`.
    Ok,
    /// `0x31`.
    Info(Info<'a>),
    /// `0x32`.
    ScanPage(ScanPage<'a>),
    /// `0x33`.
    Status(Status<'a>),
    /// `0x3F`.
    Error(ErrorReply),
}

fn info(body: &[u8]) -> Result<Decoded<Reply<'_>>, CodecError> {
    let f = parse(body, [1, 2, 3, 4])?;
    let [kind, version, capabilities, state] = f.value;
    let value = Info {
        device_kind: required(kind)?,
        firmware_version: required(version)?,
        capabilities: Capabilities::from_bits(word(capabilities)?)?,
        network_state: NetworkState::from_wire(byte(state)?)?,
    };
    if !text_ok(value.device_kind) || !text_ok(value.firmware_version) {
        return Err(CodecError::Malformed);
    }
    Ok(Decoded {
        value: Reply::Info(value),
        skipped: f.skipped,
    })
}

fn scan_page(body: &[u8]) -> Result<Decoded<Reply<'_>>, CodecError> {
    let f = parse(body, [1, 2, 3])?;
    let [state, pages, entries] = f.value;
    let value = ScanPage {
        state: ScanState::from_wire(byte(state)?)?,
        page_count: byte(pages)?,
        entries: ScanEntries::from_bytes(required(entries)?)?,
    };
    value.check()?;
    Ok(Decoded {
        value: Reply::ScanPage(value),
        skipped: f.skipped.saturating_add(value.entries.skipped()),
    })
}

fn status(body: &[u8]) -> Result<Decoded<Reply<'_>>, CodecError> {
    let f = parse(body, [1, 2, 3, 4, 5, 6, 7])?;
    // The defect of PC-12: an absent field read as zero.
    let or_zero = |field| match field {
        None if flawed!(status_fields_optional) => Some(&[0u8, 0][..]),
        other => other,
    };
    let one = |field| match field {
        None if flawed!(status_fields_optional) => Some(&[0u8][..]),
        other => other,
    };
    let [txn, phase, stage, error, warnings, confidence, rollback] = f.value;
    let value = Status {
        txn: fixed(txn)?,
        phase: Phase::from_wire(byte(phase)?)?,
        stage: match byte(one(stage))? {
            0 => None,
            number => Some(JoinStage::from_wire(number)?),
        },
        error: match short(or_zero(error))? {
            0 => None,
            code => Some(ProvisionError::from_wire_code(code)?),
        },
        warnings: Warnings::from_bits(short(or_zero(warnings))?)?,
        detail_confidence: DetailConfidence::from_wire(byte(one(confidence))?)?,
        rollback_seconds: short(or_zero(rollback))?,
    };
    value.check()?;
    Ok(Decoded {
        value: Reply::Status(value),
        skipped: f.skipped,
    })
}

impl<'a> Reply<'a> {
    /// Read the plaintext of an answer, type byte included.
    pub fn decode(message: &'a [u8]) -> Result<Decoded<Self>, CodecError> {
        if (message.len() > MAX_MESSAGE_LEN) & !flawed!(no_size_limit) {
            return Err(CodecError::TooLarge);
        }
        let (&kind, body) = message.split_first().ok_or(CodecError::Malformed)?;
        match kind {
            OK => parse(body, []).map(|f| Decoded {
                value: Self::Ok,
                skipped: f.skipped,
            }),
            INFO => info(body),
            SCAN_PAGE => scan_page(body),
            STATUS => status(body),
            ERROR => {
                let f = parse(body, [1])?;
                let code = ProvisionError::from_wire_code(short(f.value[0])?)?;
                if !error_may_carry(code) {
                    return Err(CodecError::Malformed);
                }
                Ok(Decoded {
                    value: Self::Error(ErrorReply { code }),
                    skipped: f.skipped,
                })
            }
            _ => Err(CodecError::Malformed),
        }
    }

    /// Write the plaintext into `out` and give its length. A value that a
    /// decoder would refuse is refused here too.
    pub fn encode(&self, out: &mut [u8]) -> Result<usize, CodecError> {
        let mut w = Writer::new(out);
        match *self {
            Self::Ok => w.raw(&[OK])?,
            Self::Info(i) => {
                if !text_ok(i.device_kind) || !text_ok(i.firmware_version) {
                    return Err(CodecError::Malformed);
                }
                w.raw(&[INFO])?;
                w.field(1, i.device_kind)?;
                w.field(2, i.firmware_version)?;
                w.field(3, &i.capabilities.bits().to_be_bytes())?;
                w.field(4, &[i.network_state as u8])?;
            }
            Self::ScanPage(p) => {
                p.check()?;
                w.raw(&[SCAN_PAGE])?;
                w.field(1, &[p.state as u8])?;
                w.field(2, &[p.page_count])?;
                w.field(3, p.entries.as_bytes())?;
            }
            Self::Status(s) => {
                s.check()?;
                let error = match s.error {
                    None => 0,
                    Some(e) => e.wire_code().ok_or(CodecError::Malformed)?,
                };
                w.raw(&[STATUS])?;
                w.field(1, s.txn)?;
                w.field(2, &[s.phase as u8])?;
                w.field(3, &[s.stage.map_or(0, |stage| stage as u8)])?;
                w.field(4, &error.to_be_bytes())?;
                w.field(5, &s.warnings.bits().to_be_bytes())?;
                w.field(6, &[s.detail_confidence as u8])?;
                w.field(7, &s.rollback_seconds.to_be_bytes())?;
            }
            Self::Error(e) => {
                if !error_may_carry(e.code) {
                    return Err(CodecError::Malformed);
                }
                let code = e.code.wire_code().ok_or(CodecError::Malformed)?;
                w.raw(&[ERROR])?;
                w.field(1, &code.to_be_bytes())?;
            }
        }
        // Only a list full of long unknown fields can get here.
        match (w.len() > MAX_MESSAGE_LEN) & !flawed!(no_size_limit) {
            true => Err(CodecError::TooLarge),
            false => Ok(w.len()),
        }
    }
}
