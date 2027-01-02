//! Every way a request can be refused. A refused call changes nothing.

use intel4004_simulator::Intel4004Error;

/// Why the model refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SimError {
    /// A ROM image of zero bytes.
    EmptyRom,
    /// A ROM image longer than the 256-byte ROM.
    RomTooLarge {
        /// The image length.
        bytes: usize,
    },
    /// A value that does not fit the 4-bit input port.
    ValueOutOfRange {
        /// The value offered.
        value: u8,
    },
    /// An input pin number outside `0..=3`.
    NoSuchPin {
        /// The pin number offered.
        bit: u8,
    },
    /// The program left the 256-byte ROM: a fetch, jump target, operand byte or `FIN` read
    /// past address `0xFF`. The spec gives no behaviour for this (README, "Spec gaps").
    Core(Intel4004Error),
}

impl std::fmt::Display for SimError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SimError::EmptyRom => write!(f, "the ROM image is empty"),
            SimError::RomTooLarge { bytes } => {
                write!(
                    f,
                    "the ROM image is {bytes} bytes; Ingot-4M's ROM holds 256"
                )
            }
            SimError::ValueOutOfRange { value } => {
                write!(f, "{value} does not fit a 4-bit port")
            }
            SimError::NoSuchPin { bit } => write!(f, "there is no input pin {bit}; use 0 to 3"),
            SimError::Core(e) => write!(f, "the program left the ROM: {e}"),
        }
    }
}

impl std::error::Error for SimError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SimError::Core(e) => Some(e),
            _ => None,
        }
    }
}
