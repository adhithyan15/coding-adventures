//! Typed refusals. Nothing in this crate panics on caller input: a wrongly shaped value, a
//! misused domain, a too-long shader and a bad line of assembly are all errors.

use hw_proof::DomainFault;
use std::fmt;

/// Why a step (or a conversion) was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IsaError {
    /// A part of the state, or an input, has the wrong width.
    Shape {
        /// Which part.
        what: &'static str,
        /// The width it must have.
        expected: usize,
        /// The width it has.
        got: usize,
    },
    /// More than 64 cases were given to a single bit-sliced evaluation.
    TooManyLanes {
        /// How many were given.
        got: usize,
    },
    /// The domain recorded a fault while the step was built.
    Domain(DomainFault),
}

impl fmt::Display for IsaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IsaError::Shape {
                what,
                expected,
                got,
            } => write!(f, "{what} is {got} bits wide, expected {expected}"),
            IsaError::TooManyLanes { got } => write!(f, "{got} cases do not fit in 64 lanes"),
            IsaError::Domain(fault) => write!(f, "the domain faulted: {fault}"),
        }
    }
}

impl std::error::Error for IsaError {}

/// Why a [`crate::image::ShaderImage`] could not be built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageError {
    /// More than 16 bytes: a 17th byte has no ROM address (spec section 4.3).
    TooLong {
        /// How many bytes were given.
        bytes: usize,
    },
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImageError::TooLong { bytes } => write!(
                f,
                "a shader of {bytes} bytes exceeds the budget of 16 instructions"
            ),
        }
    }
}

impl std::error::Error for ImageError {}

/// Why a line of assembly was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AsmError {
    /// The mnemonic is not one of the 21 defined ones.
    UnknownMnemonic {
        /// 1-based instruction number in the source.
        line: usize,
        /// The text found.
        text: String,
    },
    /// The wrong number of operands for the mnemonic.
    OperandCount {
        /// 1-based instruction number.
        line: usize,
        /// How many the mnemonic takes.
        expected: usize,
        /// How many were written.
        got: usize,
    },
    /// An operand that should be a register `r0..r3` is not.
    BadRegister {
        /// 1-based instruction number.
        line: usize,
        /// The text found.
        text: String,
    },
    /// An `LDI` immediate that is not a number in `0..=15`.
    BadImmediate {
        /// 1-based instruction number.
        line: usize,
        /// The text found.
        text: String,
    },
    /// An `RDS` selector that is not `X`, `Y`, `F` or `LANE`.
    BadSelector {
        /// 1-based instruction number.
        line: usize,
        /// The text found.
        text: String,
    },
    /// More than 16 instructions: reported against the budget.
    TooLong {
        /// How many instructions (= bytes) the source has.
        bytes: usize,
    },
}

impl fmt::Display for AsmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AsmError::UnknownMnemonic { line, text } => {
                write!(f, "instruction {line}: unknown mnemonic `{text}`")
            }
            AsmError::OperandCount {
                line,
                expected,
                got,
            } => write!(
                f,
                "instruction {line}: expected {expected} operands, got {got}"
            ),
            AsmError::BadRegister { line, text } => {
                write!(f, "instruction {line}: `{text}` is not a register r0..r3")
            }
            AsmError::BadImmediate { line, text } => {
                write!(f, "instruction {line}: `{text}` is not an immediate 0..15")
            }
            AsmError::BadSelector { line, text } => {
                write!(f, "instruction {line}: `{text}` is not X, Y, F or LANE")
            }
            AsmError::TooLong { bytes } => write!(
                f,
                "{bytes} bytes against a budget of 16 instructions (spec section 4.3)"
            ),
        }
    }
}

impl std::error::Error for AsmError {}
