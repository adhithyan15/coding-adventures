//! # `ConvertError`: why a conversion refused
//!
//! Every refusal of spec 5.1 step 8 is a **distinct variant**, so a caller
//! (and a test) can tell "this design uses a latch" from "this design has two
//! clocks" without parsing a message. The `Display` text says in plain words
//! what was refused and what to change.
//!
//! ## What an error may contain
//!
//! Names come from an untrusted netlist, so an error never carries one
//! verbatim. Every echoed name is cut to 32 bytes and escaped to printable
//! ASCII by [`escape_token`] (the same rule the reader uses), which stops a
//! hostile instance name from forging a log line (CWE-117) or turning one
//! refusal into megabytes of output. Messages that come from
//! `gate-netlist-format` are already sanitised there and are at most 1,024
//! characters.
//!
//! ```text
//!   refusal kind                   variant
//!   ----------------------------   ---------------------------------
//!   latch / tri-state / inout      Latch / Tristate / InoutPort
//!   name declared twice            DuplicateDeclaration
//!   CLK not a top input            ClockNotTopInput
//!   two clock ids                  MultipleClocks
//!   clock read as data             ClockUsedAsData
//!   R or S depends on a flop       ResetNotStateIndependent
//!   name grammar / length          BadName
//!   loop / second driver / undriven  CombinationalLoop / MultipleDrivers /
//!                                    UndrivenRead / UndrivenOutput
//!   a limit                        LimitExceeded / FlattenLimit
//! ```

use crate::error::{escape_token, HnlfError};
use std::fmt;

/// Which name a [`ConvertError::BadName`] is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NameKind {
    /// The design (top module) name.
    Top,
    /// An input port.
    InputPort,
    /// An output port.
    OutputPort,
    /// A symbol: the flattened name of a flop's Q net.
    Symbol,
}

impl NameKind {
    fn what(self) -> &'static str {
        match self {
            NameKind::Top => "design",
            NameKind::InputPort => "input port",
            NameKind::OutputPort => "output port",
            NameKind::Symbol => "symbol",
        }
    }
}

/// How a name is wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NameProblem {
    /// Not `[A-Za-z_][A-Za-z0-9_.$]*` (or empty).
    Grammar,
    /// Longer than the name-length limit (at most 256 bytes).
    TooLong,
}

/// Why `from_netlist` or `to_netlist` refused. See the module documentation
/// for what an error may contain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConvertError {
    // ---- the HNL side: flatten and validate (spec 5.1 step 1) -----------
    /// `flatten()` failed (unknown top, unknown module, recursion, width
    /// mismatch, a broken connection). The text is `gate-netlist-format`'s
    /// sanitised message.
    Flatten(String),
    /// `flatten()` or `validate()` refused on one of `gate-netlist-format`'s
    /// resource limits (`MAX_FLAT_CELLS`, `MAX_FLAT_BITS`, `MAX_HIER_DEPTH`,
    /// `MAX_FLAT_WORK`, `MAX_FLAT_BYTES`, `MAX_MODULES`, name and width
    /// limits). A flattened net name above 256 bytes lands here, since
    /// `validate` sees it first.
    FlattenLimit(String),
    /// `validate()` reported an error that has no variant of its own (the
    /// structural rules R2 to R7, duplicate declarations, R11). The
    /// text is the first error, in `gate-netlist-format`'s words.
    Invalid(String),
    /// `validate()` rule R8: a net bit has more than one driver.
    MultipleDrivers(String),
    /// `validate()` rule R9: a cell or flop reads a net bit nothing drives.
    UndrivenRead(String),
    /// `validate()` rule R10: the cells form a combinational loop.
    CombinationalLoop(String),

    // ---- step 8: outside v1 ----------------------------------------------
    /// An `inout` port. A bidirectional pin has no single driver.
    InoutPort { port: String },
    /// A port or net name declared twice in one module (a net that shadows a
    /// port, two ports, or two nets of one name). `flatten` resolves such a
    /// clash silently (first declaration wins), so the conversion refuses it
    /// instead of letting an accident of the flattener decide the design.
    DuplicateDeclaration { module: String, name: String },
    /// A `DLATCH`: level-sensitive, a combinational loop in disguise.
    Latch { instance: String },
    /// A `TBUF`: a tri-state driver has no single driver.
    Tristate { instance: String },
    /// A cell type that is none of the cells, flops and constants of v1.
    /// (Unreachable after `flatten`, which resolves every type; kept so the
    /// conversion is total instead of trusting that.)
    UnsupportedCell { instance: String, cell_type: String },
    /// A flop's `CLK` pin is not driven directly by a top-level input bit.
    ClockNotTopInput { instance: String },
    /// Two flops use different clock inputs.
    MultipleClocks { instance: String },
    /// The clock input is read by something other than a `CLK` pin: a cell
    /// input, a `D`, `R` or `S` pin, or an output port. `pin` says which
    /// (`"output"` for an output port bit).
    ClockUsedAsData { instance: String, pin: String },
    /// An `R` or `S` pin whose value depends on a flop output or the clock.
    ResetNotStateIndependent { instance: String, pin: String },

    // ---- names (step 7) ---------------------------------------------------
    /// A name that does not match the grammar or is too long. `name` is the
    /// escaped 32-byte echo.
    BadName {
        kind: NameKind,
        problem: NameProblem,
        name: String,
    },

    // ---- structure the format cannot express -------------------------------
    /// An output port bit that nothing drives (HNL only warns, R13).
    UndrivenOutput { port: String, bit: u32 },
    /// A flop whose `Q` pin is unconnected has no net, so it has no name for
    /// the symbol that spec 1.7 requires.
    FlopWithoutQNet { instance: String },
    /// Two flops, or two cells, have the same flattened instance name, so the
    /// bytewise order of spec 5.1 would not be total and the output would
    /// depend on the order of the input.
    DuplicateInstanceName { name: String },
    /// A count or size above a limit: `what` names it, `value` is the
    /// offending number and `limit` the bound.
    LimitExceeded {
        what: &'static str,
        value: u64,
        limit: u64,
    },
    /// `to_netlist`: an input or output port name starts with the reserved
    /// prefix `hnlf_`, which every generated net uses.
    ReservedName { port: String },
    /// An internal consistency check failed on a netlist that `flatten` and
    /// `validate` had accepted. Unreachable by design; reported instead of
    /// panicking.
    Malformed(String),
    /// A `Limits` above its ceiling, or the final HNLF validation of the
    /// value (the backstop: whatever the conversion builds must pass the
    /// crate's own validator).
    Hnlf(HnlfError),
}

impl ConvertError {
    /// Escape and cut a name for an error value.
    pub(crate) fn echo(name: &str) -> String {
        escape_token(name.as_bytes())
    }

    /// Classify the first error of a `validate()` report. The report's
    /// messages begin with the rule id (`R8: ...`); the three rules the
    /// format cares about most get their own variants.
    pub(crate) fn from_report(first: &str) -> ConvertError {
        let rule = first.split(':').next().unwrap_or("");
        match rule {
            "R8" => ConvertError::MultipleDrivers(first.to_string()),
            "R9" => ConvertError::UndrivenRead(first.to_string()),
            "R10" => ConvertError::CombinationalLoop(first.to_string()),
            // A flattened name or width above `gate-netlist-format`'s limits
            // (for example a net name of 301 bytes from nested instances).
            "LIMIT" => ConvertError::FlattenLimit(first.to_string()),
            _ => ConvertError::Invalid(first.to_string()),
        }
    }
}

impl fmt::Display for ConvertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use ConvertError::*;
        match self {
            Flatten(m) => write!(f, "hnlf convert: flatten failed: {m}"),
            FlattenLimit(m) => write!(f, "hnlf convert: flatten limit: {m}"),
            Invalid(m) => write!(f, "hnlf convert: the netlist is invalid: {m}"),
            MultipleDrivers(m) => write!(f, "hnlf convert: a net bit has several drivers: {m}"),
            UndrivenRead(m) => write!(f, "hnlf convert: a pin reads an undriven net bit: {m}"),
            CombinationalLoop(m) => write!(f, "hnlf convert: combinational loop: {m}"),
            InoutPort { port } => write!(
                f,
                "hnlf convert: inout port `{port}` is outside HNLF v1 (no single driver); keep the design in HNL JSON"
            ),
            Latch { instance } => write!(
                f,
                "hnlf convert: DLATCH `{instance}` is outside HNLF v1 (a latch is a combinational loop in disguise); use a DFF"
            ),
            DuplicateDeclaration { module, name } => write!(
                f,
                "hnlf convert: module `{module}` declares `{name}` more than once (a port or net name may be declared once); rename one"
            ),
            Tristate { instance } => write!(
                f,
                "hnlf convert: TBUF `{instance}` is outside HNLF v1 (a tri-state driver has no single driver)"
            ),
            UnsupportedCell { instance, cell_type } => write!(
                f,
                "hnlf convert: instance `{instance}` has cell type `{cell_type}`, which HNLF v1 does not have"
            ),
            ClockNotTopInput { instance } => write!(
                f,
                "hnlf convert: the CLK pin of `{instance}` is not driven directly by a top-level input (gated and derived clocks are outside v1)"
            ),
            MultipleClocks { instance } => write!(
                f,
                "hnlf convert: `{instance}` uses a different clock input than the first flop (HNLF v1 has exactly one clock)"
            ),
            ClockUsedAsData { instance, pin } => write!(
                f,
                "hnlf convert: the clock input is read by pin `{pin}` of `{instance}`; the clock may only reach CLK pins"
            ),
            ResetNotStateIndependent { instance, pin } => write!(
                f,
                "hnlf convert: pin `{pin}` of `{instance}` depends on a flop or the clock; R and S must be functions of the non-clock inputs only"
            ),
            BadName { kind, problem, name } => {
                let why = match problem {
                    NameProblem::Grammar => "does not match [A-Za-z_][A-Za-z0-9_.$]*",
                    NameProblem::TooLong => "is longer than the name limit",
                };
                write!(f, "hnlf convert: {} name `{name}` {why}; names are never rewritten", kind.what())
            }
            UndrivenOutput { port, bit } => write!(
                f,
                "hnlf convert: output `{port}` bit {bit} is not driven by anything"
            ),
            FlopWithoutQNet { instance } => write!(
                f,
                "hnlf convert: the Q pin of flop `{instance}` is unconnected, so it has no net name for its symbol"
            ),
            DuplicateInstanceName { name } => write!(
                f,
                "hnlf convert: two flops or two cells are both named `{name}`; the canonical order needs distinct names"
            ),
            LimitExceeded { what, value, limit } => write!(
                f,
                "hnlf convert: {what} is {value}, above the limit {limit}"
            ),
            ReservedName { port } => write!(
                f,
                "hnlf convert: port name `{port}` uses the reserved prefix `hnlf_` that generated nets carry"
            ),
            Malformed(m) => write!(f, "hnlf convert: internal inconsistency: {m}"),
            Hnlf(e) => write!(f, "hnlf convert: {e}"),
        }
    }
}

impl std::error::Error for ConvertError {}
