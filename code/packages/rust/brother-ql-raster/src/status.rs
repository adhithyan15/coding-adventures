//! The 32-byte status reply in the stack's terms.
//!
//! The byte-level parser is `brother-ql-lang`'s (one parser of untrusted
//! device bytes, not two); this module names the fields.

use brother_ql_lang::{parse_status as parse_bytes, ModelLimits};
use printer_model::{DeviceState, PrinterStatus, Reason, ReasonKind, Severity, VendorStatus};

use crate::media_continuous;

pub const STATUS_BYTES: usize = 32;

/// Every error bit, information 1 in the low byte.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ErrorSet(pub u16);

/// Bit number to reason. Unused bits still stop a job.
const REASONS: [ReasonKind; 16] = [
    ReasonKind::MediaEmpty,
    ReasonKind::MediaEmpty,
    ReasonKind::CutterFault,
    ReasonKind::Other,
    ReasonKind::Busy,
    ReasonKind::PoweredOff,
    ReasonKind::HardwareFault,
    ReasonKind::HardwareFault,
    ReasonKind::MediaMismatch,
    ReasonKind::BufferFull,
    ReasonKind::CommunicationError,
    ReasonKind::BufferFull,
    ReasonKind::CoverOpen,
    ReasonKind::Other,
    ReasonKind::MediaJam,
    ReasonKind::HardwareFault,
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MediaKind {
    Continuous,
    DieCut,
    Other(u8),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LoadedMedia {
    pub kind: MediaKind,
    pub width_mm: u8,
    pub length_mm: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StatusKind {
    Reply,
    Completed,
    Error,
    TurnedOff,
    Notification,
    PhaseChange,
    Other(u8),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Receiving,
    Printing,
    Other(u8),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Notification {
    None,
    CoolingStarted,
    CoolingFinished,
    Other(u8),
}

/// A decoded reply; `raw` keeps every byte.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct QlStatus {
    pub raw: [u8; STATUS_BYTES],
    pub model_code: u8,
    pub errors: ErrorSet,
    pub media: Option<LoadedMedia>,
    pub kind: StatusKind,
    pub phase: Phase,
    pub notification: Notification,
    pub mode: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StatusError {
    Length { expected: usize, actual: usize },
    BadHeader,
}

/// Parses exactly 32 bytes.
pub fn parse_status(bytes: &[u8]) -> Result<QlStatus, StatusError> {
    if bytes.len() != STATUS_BYTES {
        return Err(StatusError::Length {
            expected: STATUS_BYTES,
            actual: bytes.len(),
        });
    }
    let parsed = parse_bytes(bytes).map_err(|_| StatusError::BadHeader)?;
    let raw = parsed.raw;
    Ok(decode(raw))
}

/// Names the fields of 32 bytes whose header is already known to be right.
fn decode(raw: [u8; STATUS_BYTES]) -> QlStatus {
    let media = match raw[11] {
        0 => None,
        kind => Some(LoadedMedia {
            kind: match kind {
                0x0A | 0x4A => MediaKind::Continuous,
                0x0B | 0x4B => MediaKind::DieCut,
                other => MediaKind::Other(other),
            },
            width_mm: raw[10],
            length_mm: raw[17],
        }),
    };
    QlStatus {
        raw,
        model_code: raw[4],
        errors: ErrorSet(u16::from_le_bytes([raw[8], raw[9]])),
        media,
        kind: match raw[18] {
            0 => StatusKind::Reply,
            1 => StatusKind::Completed,
            2 => StatusKind::Error,
            4 => StatusKind::TurnedOff,
            5 => StatusKind::Notification,
            6 => StatusKind::PhaseChange,
            other => StatusKind::Other(other),
        },
        phase: match raw[19] {
            0 => Phase::Receiving,
            1 => Phase::Printing,
            other => Phase::Other(other),
        },
        notification: match raw[22] {
            0 => Notification::None,
            3 => Notification::CoolingStarted,
            4 => Notification::CoolingFinished,
            other => Notification::Other(other),
        },
        mode: raw[15],
    }
}

/// Writes the fields back over `raw`, for simulated printers.
pub fn encode_status(s: &QlStatus) -> [u8; STATUS_BYTES] {
    let mut raw = s.raw;
    raw[0..3].copy_from_slice(&[0x80, 0x20, 0x42]);
    raw[4] = s.model_code;
    [raw[8], raw[9]] = s.errors.0.to_le_bytes();
    if flawed!(error_bytes_swapped) {
        raw.swap(8, 9);
    }
    let (kind, width, length) = match s.media {
        None => (0, raw[10], raw[17]),
        Some(m) => (
            match m.kind {
                // Keep the printer's own spelling if it already says so.
                MediaKind::Continuous if raw[11] == 0x4A => 0x4A,
                MediaKind::Continuous => 0x0A,
                MediaKind::DieCut if raw[11] == 0x4B => 0x4B,
                MediaKind::DieCut => 0x0B,
                MediaKind::Other(v) => v,
            },
            m.width_mm,
            m.length_mm,
        ),
    };
    (raw[11], raw[10], raw[17]) = (kind, width, length);
    raw[15] = s.mode;
    raw[18] = match s.kind {
        StatusKind::Reply => 0,
        StatusKind::Completed => 1,
        StatusKind::Error => 2,
        StatusKind::TurnedOff => 4,
        StatusKind::Notification => 5,
        StatusKind::PhaseChange => 6,
        StatusKind::Other(v) => v,
    };
    raw[19] = match s.phase {
        Phase::Receiving => 0,
        Phase::Printing => 1,
        Phase::Other(v) => v,
    };
    raw[22] = match s.notification {
        Notification::None => 0,
        Notification::CoolingStarted => 3,
        Notification::CoolingFinished => 4,
        Notification::Other(v) => v,
    };
    raw
}

/// The reply observed on a real QL-800, with `width_mm` of continuous tape
/// (0: nothing loaded).
pub fn idle_status(width_mm: u8) -> QlStatus {
    let mut raw = [0; STATUS_BYTES];
    raw[..6].copy_from_slice(&[0x80, 0x20, 0x42, 0x34, 0x38, 0x30]);
    raw[10] = width_mm;
    raw[11] = if width_mm == 0 { 0 } else { 0x0A };
    raw[14] = 0x15;
    raw[25] = 0x01;
    decode(raw)
}

/// The common status. A cooling notification adds a warning only for this
/// reply; the dialect remembers it until the printer says it has finished.
pub fn to_printer_status(s: &QlStatus, model: &ModelLimits) -> PrinterStatus {
    let mut status = PrinterStatus::default();
    for (bit, &kind) in REASONS.iter().enumerate() {
        let unused = [3, 6, 7, 11, 13].contains(&bit) && flawed!(unused_bits_masked);
        if s.errors.0 & (1 << bit) != 0 && !unused {
            status.reasons.insert(Reason {
                kind,
                severity: Severity::Error,
            });
        }
    }
    if s.kind == StatusKind::Error && s.errors.0 == 0 {
        status.reasons.insert(Reason {
            kind: ReasonKind::Other,
            severity: Severity::Error,
        });
    }
    if s.notification == Notification::CoolingStarted {
        status.reasons.insert(Reason {
            kind: ReasonKind::Cooling,
            severity: Severity::Warning,
        });
    }
    status.state = if status.has_error() {
        DeviceState::Stopped
    } else if s.phase == Phase::Printing {
        DeviceState::Processing
    } else {
        DeviceState::Idle
    };
    status.loaded_media = s
        .media
        .filter(|m| m.kind == MediaKind::Continuous)
        .and_then(|m| media_continuous(m.width_mm, model));
    status.vendor = VendorStatus::new("brother-ql", &s.raw);
    status
}
