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

/// Builds [`ErrorKind`] from one table, so the name, the effect and the list
/// cannot disagree. A test compares it with the K1 API fixture.
macro_rules! error_kinds {
    ($($variant:ident $name:literal $effect:ident $message:literal;)*) => {
        /// The kind of a [`DeviceError`] (BVM26's kind table).
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum ErrorKind {
            $($variant,)*
        }

        impl ErrorKind {
            /// Every kind, in the order of BVM26's table.
            pub const ALL: &'static [ErrorKind] = &[$(Self::$variant),*];

            /// The kind's name, as every language spells it.
            pub const fn name(self) -> &'static str {
                match self { $(Self::$variant => $name,)* }
            }

            /// Whether the board may have acted.
            pub const fn effect(self) -> Effect {
                match self { $(Self::$variant => Effect::$effect,)* }
            }

            /// A sentence for a person.
            pub const fn message(self) -> &'static str {
                match self { $(Self::$variant => $message,)* }
            }
        }
    };
}

error_kinds! {
    Config "config" NotSent "a bad option, value, pin, bus, address or double claim";
    UnsupportedBoard "unsupported_board" NotSent "the board cannot do this";
    RuleTooLarge "rule_too_large" NotSent "the module is too large for the board";
    Busy "busy" NotSent "something else occupies the board";
    Closed "closed" NotSent "the device or session is closed";
    ScheduleExhausted "schedule_exhausted" NotSent "the schedule ran out of tick numbers";
    BoardRefused "board_refused" Unknown "the board refused the run";
    BoardFault "board_fault" Unknown "the board reported a fault of its own";
    BoardFeatureDisagreement "board_feature_disagreement" NotSent "the board refused what its own feature set promised";
    WrongChip "wrong_chip" Unknown "the chip id is not the expected part";
    Calibration "calibration" Unknown "the calibration block is unusable";
    NotReady "not_ready" Unknown "the part did not become ready";
    ReadingOutOfRange "reading_out_of_range" Unknown "the reading cannot be converted or is out of range";
    ConfigLost "config_lost" Unknown "the part's configuration no longer matches";
    MalformedReading "malformed_reading" Unknown "the board returned data of the wrong type or length";
    Link "link" Unknown "the link to the board failed";
    BoardReset "board_reset" Unknown "the board restarted or another host took the session";
    BoardUnsafe "board_unsafe" NotSent "a reset failed: power-cycle the board";
    Internal "internal" Unknown "a defect in this library";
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
    /// `open`, `read` or `transact`.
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
