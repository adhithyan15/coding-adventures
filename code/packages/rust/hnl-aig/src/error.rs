//! # Why an import is refused (finding `HW01`)
//!
//! VER18 section 3.1: every input the cut model cannot encode exactly is a
//! finding `HW01`, "never a silent approximation, never a partial import".
//! So [`crate::import`] returns either a complete [`crate::CutAig`] or one of
//! the variants below, and there is nothing in between: the AIG under
//! construction is dropped on every error path.
//!
//! ## One variant per refusal
//!
//! A caller (the receipt writer, a test, a human) must be able to tell *why*
//! a design was refused without parsing prose, so each refusal is its own
//! variant and carries the numbers that locate it (a flop index, a cell
//! index, an id). The [`fmt::Display`] text is one line of printable ASCII.
//!
//! ```text
//!   what the importer re-checks itself (spec 3.1, "itself" rows)    variant
//!   -------------------------------------------------------------  -------------------------
//!   a cell reads an id >= its own (a loop, or past the end)        ForwardRead
//!   a cell has the wrong number of pins for its kind               CellArity
//!   the clock is not an input id                                   ClockNotAnInput
//!   two flops use different clock ids                              SecondClock
//!   the clock reaches a non-CLK pin or an output                   ClockUsedAsData
//!   an R or S cone reaches a flop Q                                ControlNotStateIndependent
//!   a flop's R/S pins disagree with its kind                       FlopPinsDisagreeWithKind
//!   an id (flop pin, output bit, symbol) past the last id          *OutOfRange
//!   a size above the limits the caller allows                      TooLarge
//!   a name used twice (ports; symbols)                             Duplicate*
//!   a port name or symbol name over the length limit               TooLarge / SymbolNameTooLong
//! ```
//!
//! ## Unknown cell kinds
//!
//! Spec 3.1 says an unlisted cell type "is rejected as unknown". In HNLF the
//! kinds are the closed enums [`hnl_flat::CellKind`] and
//! [`hnl_flat::FlopKind`], so an unknown kind cannot be *written down* in a
//! [`hnl_flat::FlatNetlist`]. The cell table in `lower` is an exhaustive
//! `match` with no wildcard arm: if `hnl-flat` ever adds a kind, this crate
//! stops compiling, which is the strongest form of "fails closed" (a runtime
//! refusal could be shipped; a build failure cannot).
//!
//! ## Echoed text
//!
//! Names come from hostile input. Before a name goes into an error it is
//! escaped and cut to [`hnl_flat::MAX_ECHO`] bytes by
//! [`hnl_flat::escape_token`], so a message is short, one line and ASCII.

use std::fmt;

/// Where a clock id was found where only a `CLK` pin may read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClockSite {
    /// An input pin of cell `cell`.
    CellPin { cell: usize },
    /// The `D` pin of flop `flop`.
    FlopD { flop: usize },
    /// The `R` pin of flop `flop`.
    FlopR { flop: usize },
    /// The `S` pin of flop `flop`.
    FlopS { flop: usize },
    /// A bit of the output port with this (escaped) name.
    Output { port: String },
}

/// Which asynchronous control pin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlPin {
    /// The asynchronous reset.
    R,
    /// The asynchronous set.
    S,
}

/// A refused import. See the module documentation for the table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportError {
    /// An [`crate::ImportLimits`] field is above the format's ceiling.
    LimitAboveCeiling { field: &'static str },
    /// A count or size is above the limit the caller allows.
    TooLarge {
        what: &'static str,
        got: u64,
        max: u64,
    },
    /// A port of width 0.
    PortWidthZero { port: String },
    /// A port name used twice (inputs and outputs share one namespace).
    DuplicatePortName { name: String },
    /// An output bit reads an id that does not exist.
    OutputIdOutOfRange { port: String, id: u32 },
    /// A flop kind and its `r` / `s` pins disagree (`DFF_R` without `r`...).
    FlopPinsDisagreeWithKind { flop: usize },
    /// A flop pin (`D`, `R` or `S`) reads an id that does not exist.
    FlopPinOutOfRange { flop: usize, id: u32 },
    /// A `CLK` pin that is not an input id.
    ClockNotAnInput { flop: usize, id: u32 },
    /// A `CLK` pin that differs from the first flop's: a second clock.
    SecondClock { flop: usize, id: u32 },
    /// The clock id read by something other than a `CLK` pin.
    ClockUsedAsData { site: ClockSite },
    /// A cell with the wrong number of input pins for its kind.
    CellArity { cell: usize },
    /// A cell reading an id that is not smaller than its own (a
    /// combinational cycle, or an id past the end).
    ForwardRead { cell: usize, id: u32 },
    /// An `R` or `S` pin whose cone reaches a flop output.
    ControlNotStateIndependent {
        flop: usize,
        pin: ControlPin,
        id: u32,
    },
    /// A port name that is empty or outside `[A-Za-z_][A-Za-z0-9_.$]*`.
    BadPortName { port: String },
    /// The design name is empty or outside `[A-Za-z_][A-Za-z0-9_.$]*`.
    BadTopName,
    /// A `StateSymbols` view and a `CutAig` come from netlists with different
    /// flop counts.
    NetlistMismatch {
        symbols_flops: usize,
        cut_flops: usize,
    },
    /// A symbol on an id outside the flop and cell range.
    SymbolIdOutOfRange { id: u32 },
    /// Two symbols with the same `(name, bit)`.
    DuplicateSymbol { name: String, bit: u32 },
    /// Symbol ids not strictly increasing (so two on one id, or out of order).
    SymbolOrder { id: u32 },
    /// A symbol name longer than the limit.
    SymbolNameTooLong { id: u32 },
    /// A symbol name that is empty or outside `[A-Za-z_][A-Za-z0-9_.$]*`.
    BadSymbolName { id: u32 },
    /// A symbol bit at or above the maximum port width.
    SymbolBitOutOfRange { id: u32, bit: u32 },
    /// No symbol has this `(name, bit)`.
    SymbolNotFound { name: String, bit: u32 },
    /// The symbol resolves to an id that is not a flop (a cell: a wire).
    SymbolNotState { id: u32 },
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use ImportError::*;
        match self {
            LimitAboveCeiling { field } => write!(f, "limit {field} is above the format ceiling"),
            TooLarge { what, got, max } => write!(f, "{what} is {got}, above the limit {max}"),
            PortWidthZero { port } => write!(f, "port {port} has width 0"),
            DuplicatePortName { name } => write!(f, "port name {name} is used twice"),
            OutputIdOutOfRange { port, id } => {
                write!(f, "output {port} reads id {id}, which does not exist")
            }
            FlopPinsDisagreeWithKind { flop } => {
                write!(f, "flop {flop}: R and S pins do not match its kind")
            }
            FlopPinOutOfRange { flop, id } => {
                write!(f, "flop {flop} reads id {id}, which does not exist")
            }
            ClockNotAnInput { flop, id } => {
                write!(f, "flop {flop}: clock id {id} is not an input id")
            }
            SecondClock { flop, id } => {
                write!(f, "flop {flop}: clock id {id} is a second clock")
            }
            ClockUsedAsData { site } => match site {
                ClockSite::CellPin { cell } => write!(f, "the clock feeds a pin of cell {cell}"),
                ClockSite::FlopD { flop } => write!(f, "the clock feeds the D pin of flop {flop}"),
                ClockSite::FlopR { flop } => write!(f, "the clock feeds the R pin of flop {flop}"),
                ClockSite::FlopS { flop } => write!(f, "the clock feeds the S pin of flop {flop}"),
                ClockSite::Output { port } => write!(f, "the clock feeds output {port}"),
            },
            CellArity { cell } => write!(f, "cell {cell} has the wrong number of pins"),
            ForwardRead { cell, id } => {
                write!(f, "cell {cell} reads id {id}, not smaller than its own id")
            }
            ControlNotStateIndependent { flop, pin, id } => {
                let p = match pin {
                    ControlPin::R => 'R',
                    ControlPin::S => 'S',
                };
                write!(f, "flop {flop}: pin {p} (id {id}) depends on a flop output")
            }
            SymbolIdOutOfRange { id } => write!(f, "symbol on id {id}, outside flops and cells"),
            DuplicateSymbol { name, bit } => write!(f, "symbol {name}[{bit}] is used twice"),
            BadPortName { port } => write!(f, "port name {port} is illegal"),
            BadTopName => write!(f, "the design name is illegal"),
            NetlistMismatch {
                symbols_flops,
                cut_flops,
            } => write!(
                f,
                "symbols come from a netlist with {symbols_flops} flops, the cut has {cut_flops}"
            ),
            SymbolOrder { id } => write!(f, "symbol on id {id} is not in increasing id order"),
            SymbolNameTooLong { id } => write!(f, "symbol on id {id} has a name that is too long"),
            BadSymbolName { id } => write!(f, "symbol on id {id} has an illegal name"),
            SymbolBitOutOfRange { id, bit } => {
                write!(
                    f,
                    "symbol on id {id} has bit {bit}, above the port width limit"
                )
            }
            SymbolNotFound { name, bit } => write!(f, "no symbol {name}[{bit}]"),
            SymbolNotState { id } => write!(f, "symbol id {id} is a cell, not a flop"),
        }
    }
}

impl std::error::Error for ImportError {}

/// A caller handed [`crate::CutAig::step64`] a vector of the wrong length.
///
/// Like `hnl_flat::MachineError`, this fails closed instead of padding: a
/// missing input word read as 0 could turn a wiring mistake into a false
/// "agree" in a differential test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeError {
    /// `i` does not hold one word per primary input.
    InputLength { expected: usize, got: usize },
    /// `s` does not hold one word per flop.
    StateLength { expected: usize, got: usize },
}

impl fmt::Display for ShapeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ShapeError::InputLength { expected, got } => {
                write!(f, "input vector has {got} words, expected {expected}")
            }
            ShapeError::StateLength { expected, got } => {
                write!(f, "state vector has {got} words, expected {expected}")
            }
        }
    }
}

impl std::error::Error for ShapeError {}
