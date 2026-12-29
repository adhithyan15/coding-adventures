//! BVM26 section 5: one error taxonomy for every language.
//!
//! A driver never guesses a physical cause. "The board refused the run while
//! reading register 0xD0" is what is known; "the sensor is unplugged" is not.
//!
//! Every error says whether the board may have **acted**:
//!
//! | `effect` | meaning |
//! | --- | --- |
//! | `not_sent` | nothing reached the board |
//! | `unknown` | it may have |

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// The kind of a [`DeviceError`] (BVM26's kind table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Config,
    UnsupportedBoard,
    RuleTooLarge,
    Busy,
    Closed,
    ScheduleExhausted,
    BoardRefused,
    BoardFault,
    BoardFeatureDisagreement,
    WrongChip,
    Calibration,
    NotReady,
    ReadingOutOfRange,
    ConfigLost,
    MalformedReading,
    Link,
    BoardReset,
    BoardUnsafe,
    Internal,
}

/// Name, effect and message of each kind, in the order of the enum. A test
/// compares names and effects with the K1 API fixture.
const KINDS: [(&str, Effect, &str); 19] = [
    (
        "config",
        Effect::NotSent,
        "a bad option, value, pin, bus, address or double claim",
    ),
    (
        "unsupported_board",
        Effect::NotSent,
        "the board cannot do this",
    ),
    (
        "rule_too_large",
        Effect::NotSent,
        "the module is too large for the board",
    ),
    ("busy", Effect::NotSent, "something else occupies the board"),
    ("closed", Effect::NotSent, "the device or session is closed"),
    (
        "schedule_exhausted",
        Effect::NotSent,
        "the schedule ran out of tick numbers",
    ),
    (
        "board_refused",
        Effect::Unknown,
        "the board refused the run",
    ),
    (
        "board_fault",
        Effect::Unknown,
        "the board reported a fault of its own",
    ),
    (
        "board_feature_disagreement",
        Effect::NotSent,
        "the board refused what its own feature set promised",
    ),
    (
        "wrong_chip",
        Effect::Unknown,
        "the chip id is not the expected part",
    ),
    (
        "calibration",
        Effect::Unknown,
        "the calibration block is unusable",
    ),
    (
        "not_ready",
        Effect::Unknown,
        "the part did not become ready",
    ),
    (
        "reading_out_of_range",
        Effect::Unknown,
        "the reading cannot be converted or is out of range",
    ),
    (
        "config_lost",
        Effect::Unknown,
        "the part's configuration no longer matches",
    ),
    (
        "malformed_reading",
        Effect::Unknown,
        "the board returned data of the wrong type or length",
    ),
    ("link", Effect::Unknown, "the link to the board failed"),
    (
        "board_reset",
        Effect::Unknown,
        "the board restarted or another host took the session",
    ),
    (
        "board_unsafe",
        Effect::NotSent,
        "a reset failed: power-cycle the board",
    ),
    ("internal", Effect::Unknown, "a defect in this library"),
];

impl ErrorKind {
    /// Every kind, in the order of BVM26's table.
    pub const ALL: [ErrorKind; 19] = [
        Self::Config,
        Self::UnsupportedBoard,
        Self::RuleTooLarge,
        Self::Busy,
        Self::Closed,
        Self::ScheduleExhausted,
        Self::BoardRefused,
        Self::BoardFault,
        Self::BoardFeatureDisagreement,
        Self::WrongChip,
        Self::Calibration,
        Self::NotReady,
        Self::ReadingOutOfRange,
        Self::ConfigLost,
        Self::MalformedReading,
        Self::Link,
        Self::BoardReset,
        Self::BoardUnsafe,
        Self::Internal,
    ];

    /// The kind's name, as every language spells it.
    pub const fn name(self) -> &'static str {
        KINDS[self as usize].0
    }

    /// Whether the board may have acted.
    pub const fn effect(self) -> Effect {
        KINDS[self as usize].1
    }

    /// A sentence for a person.
    pub const fn message(self) -> &'static str {
        KINDS[self as usize].2
    }
}

/// Whether the board may have acted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    NotSent,
    Unknown,
}

impl Effect {
    pub const fn name(self) -> &'static str {
        match self {
            Self::NotSent => "not_sent",
            Self::Unknown => "unknown",
        }
    }
}

/// How the `RESET_VM` sent after `board_fault` or `internal` ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetOutcome {
    Ok,
    Failed,
}

/// Which request a board error answered (BVM26's board code table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerTo {
    /// `PROGRAM_BEGIN`, `PROGRAM_CHUNK` or `PROGRAM_END`.
    Upload,
    /// `RUN`.
    Run,
    /// Anything else.
    Any,
}

/// BVM26's board code table: which kind a BVM01 error code is, given what it
/// answered.
///
/// A row for `upload` or `run` overrides the `any` row of the same code, and
/// **anything with no row is `board_fault`**, the kind that assumes the least.
pub fn classify_board_code(code: u16, answer: AnswerTo) -> ErrorKind {
    use AnswerTo::{Run, Upload};
    use ErrorKind as K;
    let specific = match (code, answer) {
        (0x0100, Upload) => Some(K::BoardFeatureDisagreement),
        (0x0101, Run) => Some(K::BoardRefused),
        (0x0200, Upload) => Some(K::Internal),
        (0x0200, Run) => Some(K::BoardRefused),
        (0x0204, Run) => Some(K::BoardRefused),
        (0x0210 | 0x0214 | 0x0216, Upload) => Some(K::Internal),
        (0x0211 | 0x0219 | 0x021A, Upload) => Some(K::Busy),
        (0x0212, Upload) => Some(K::BoardReset),
        (0x0213 | 0x0215 | 0x0217, Upload) => Some(K::Link),
        (0x0218, Run) => Some(K::BoardReset),
        (0x0221, Run) => Some(K::Internal),
        _ => None,
    };
    if let Some(kind) = specific {
        return kind;
    }
    match code {
        0x0001 | 0x0005 => K::Link,
        0x0002 | 0x0003 => K::UnsupportedBoard,
        0x0004 | 0x0102 | 0x0201..=0x0203 => K::Internal,
        0x0006 | 0x0101 => K::Busy,
        0x0007 | 0x0008 => K::BoardReset,
        _ => K::BoardFault,
    }
}

/// One failure, with what is known about it. A field that does not apply is
/// `None`, never zero or empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceError {
    pub kind: ErrorKind,
    /// The driver: `bme280`, `lsm6dsox`.
    pub part: Option<&'static str>,
    pub bus: Option<u8>,
    pub address: Option<u8>,
    pub pin: Option<u8>,
    /// `open`, `read`, `set`, `close`, `state` or `transact`.
    pub operation: Option<&'static str>,
    /// The failing step of the transaction, in words.
    pub step: Option<String>,
    pub board_code: Option<u16>,
    /// The bytecode offset the board reported.
    pub offset: Option<u32>,
    /// The bytes read, for `reading_out_of_range` and `malformed_reading`.
    pub raw: Option<Vec<u8>>,
    pub reset: Option<ResetOutcome>,
    /// What this error says beyond the kind, for a person.
    pub detail: Option<&'static str>,
}

impl DeviceError {
    pub fn new(kind: ErrorKind) -> Self {
        Self {
            kind,
            part: None,
            bus: None,
            address: None,
            pin: None,
            operation: None,
            step: None,
            board_code: None,
            offset: None,
            raw: None,
            reset: None,
            detail: None,
        }
    }

    /// The same, saying why.
    pub fn because(kind: ErrorKind, detail: &'static str) -> Self {
        let mut error = Self::new(kind);
        error.detail = Some(detail);
        error
    }

    pub const fn effect(&self) -> Effect {
        self.kind.effect()
    }

    /// The sentence for a person: the kind's, or the more specific one.
    pub fn message(&self) -> &'static str {
        self.detail.unwrap_or_else(|| self.kind.message())
    }
}

impl fmt::Display for DeviceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind.name(), self.message())?;
        if let Some(step) = &self.step {
            write!(f, " ({step})")?;
        }
        Ok(())
    }
}

impl core::error::Error for DeviceError {}
