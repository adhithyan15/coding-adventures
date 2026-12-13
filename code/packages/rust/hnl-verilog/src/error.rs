//! # Errors: closed kinds, numbers, and a bounded echo
//!
//! The writer stops at the **first** problem and returns one value. A failure
//! is always a [`VerilogError`], never a panic: every index the emitter uses
//! is into a list whose length `FlatNetlist::validate_with` has just fixed
//! (spec section 6).
//!
//! ## Why the echo is capped
//!
//! An error is output, and a netlist can come from a hostile file. If an
//! error printed a whole 256-byte name, or printed raw bytes, a hostile name
//! could forge log lines or smuggle terminal escapes. So a name that appears
//! in an error is cut to 32 bytes and escaped to printable ASCII by
//! `hnl_flat::escape_token`, the same helper the HNLF reader uses.

use std::fmt;

use hnl_flat::{escape_token, HnlfError};

/// Every way [`crate::write_verilog_with`] can fail. The enum is closed on
/// purpose: a caller can `match` it exhaustively, and a new failure is a
/// visible, versioned change rather than a free-form string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VerilogError {
    /// `WriteOptions::limits` has a field above its hard ceiling (hnl-flat
    /// spec 3.1). The wrapped error names the field.
    BadLimits(HnlfError),
    /// `WriteOptions::max_bytes` is above [`crate::MAX_BYTES_CEILING`].
    MaxBytesAboveCeiling {
        /// The value the caller asked for.
        max_bytes: u64,
    },
    /// `WriteOptions::module_name` does not match the HNLF name grammar
    /// `[A-Za-z_][A-Za-z0-9_.$]*`, or is longer than `limits.max_name_len`.
    /// The token is the name, capped and escaped.
    BadModuleName {
        /// At most 32 bytes of the name, escaped to printable ASCII.
        token: String,
    },
    /// The netlist is not valid under the limits (the HNLF reader would
    /// refuse it), or is over a limit. Nothing was written.
    Invalid(HnlfError),
    /// A name holds a byte that could end or corrupt an escaped identifier:
    /// whitespace, a control byte, a byte outside printable ASCII, or no
    /// byte at all (spec 3.1). `FlatNetlist::validate_with` already refuses
    /// every such name; this is the independent second check.
    NameNotEscapable {
        /// Which kind of name: `"top"`, `"module"`, `"port"` or `"symbol"`.
        what: &'static str,
        /// At most 32 bytes of the name, escaped to printable ASCII.
        token: String,
    },
    /// `WriteOptions::strict_async` is set and an asynchronous pin of a flop
    /// is not provably glitch-free (spec 2.2). Nothing was written.
    AsyncNotHazardFree {
        /// The flop's Q id (the id its output has in the HNLF file).
        flop: u32,
        /// The pin: `"R"` or `"S"`.
        pin: &'static str,
        /// Which rule it broke.
        why: Hazard,
    },
    /// The Verilog text would be longer than `WriteOptions::max_bytes`.
    OutputTooLarge {
        /// The budget that was exceeded.
        limit: u64,
    },
}

/// Why `strict_async` refused a pin (spec 2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hazard {
    /// The pin is driven by a cell other than `BUF`/`NOT`: a cone that can
    /// glitch. (HNLF already refuses a flop output on `R` or `S`.)
    Cone,
    /// A `DFF_RS` takes `R` and `S` from the same input bit, so one input
    /// change releases both together: a race in Verilog and in silicon.
    SharedSource,
}

impl VerilogError {
    /// Build a `NameNotEscapable`, capping and escaping the echo.
    pub(crate) fn not_escapable(what: &'static str, name: &str) -> Self {
        VerilogError::NameNotEscapable {
            what,
            token: escape_token(name.as_bytes()),
        }
    }

    /// Build a `BadModuleName`, capping and escaping the echo.
    pub(crate) fn bad_module_name(name: &str) -> Self {
        VerilogError::BadModuleName {
            token: escape_token(name.as_bytes()),
        }
    }
}

impl fmt::Display for VerilogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VerilogError::BadLimits(e) => write!(f, "limits above the hard ceiling: {e}"),
            VerilogError::MaxBytesAboveCeiling { max_bytes } => {
                write!(f, "max_bytes {max_bytes} is above the ceiling")
            }
            VerilogError::BadModuleName { token } => {
                write!(f, "module name is not a legal name: '{token}'")
            }
            VerilogError::Invalid(e) => write!(f, "netlist is not valid: {e}"),
            VerilogError::NameNotEscapable { what, token } => {
                write!(
                    f,
                    "{what} name cannot be written as an escaped identifier: '{token}'"
                )
            }
            VerilogError::AsyncNotHazardFree { flop, pin, why } => {
                let why = match why {
                    Hazard::Cone => "driven by logic other than BUF/NOT of one input",
                    Hazard::SharedSource => "R and S come from the same input bit",
                };
                write!(f, "flop {flop} pin {pin} is not hazard-free: {why}")
            }
            VerilogError::OutputTooLarge { limit } => {
                write!(f, "Verilog output would exceed {limit} bytes")
            }
        }
    }
}

impl std::error::Error for VerilogError {}

#[cfg(test)]
mod tests {
    use super::*;
    use hnl_flat::{FlatNetlist, Limits};

    #[test]
    fn every_error_has_a_bounded_ascii_message() {
        let limits_err = Limits {
            max_cells: u64::MAX,
            ..Limits::default()
        }
        .validate()
        .unwrap_err();
        let invalid = FlatNetlist {
            top: "1".into(),
            ..FlatNetlist::default()
        }
        .validate()
        .unwrap_err();
        let long = format!("a\n\u{1b}é{}", "x".repeat(500));
        let all = [
            VerilogError::BadLimits(limits_err),
            VerilogError::MaxBytesAboveCeiling { max_bytes: 7 },
            VerilogError::bad_module_name(&long),
            VerilogError::Invalid(invalid),
            VerilogError::not_escapable("symbol", &long),
            VerilogError::OutputTooLarge { limit: 9 },
            VerilogError::AsyncNotHazardFree {
                flop: 12,
                pin: "R",
                why: Hazard::Cone,
            },
            VerilogError::AsyncNotHazardFree {
                flop: 12,
                pin: "S",
                why: Hazard::SharedSource,
            },
        ];
        for e in all {
            let m = e.to_string();
            assert!(m.is_ascii(), "{m}");
            assert!(!m.contains('\n') && !m.contains('\u{1b}'), "{m}");
            assert!(m.len() < 300, "{m}");
            // `Error` is implemented, so `?` into a `Box<dyn Error>` works.
            let _: Box<dyn std::error::Error> = Box::new(e);
        }
    }

    #[test]
    fn the_messages_say_what_failed() {
        assert!(VerilogError::MaxBytesAboveCeiling { max_bytes: 7 }
            .to_string()
            .contains('7'));
        assert!(VerilogError::OutputTooLarge { limit: 9 }
            .to_string()
            .contains('9'));
        let h = VerilogError::AsyncNotHazardFree {
            flop: 12,
            pin: "S",
            why: Hazard::Cone,
        }
        .to_string();
        assert!(h.contains("flop 12") && h.contains("pin S"), "{h}");
        assert!(VerilogError::not_escapable("port", "a b")
            .to_string()
            .contains("port"));
    }
}
