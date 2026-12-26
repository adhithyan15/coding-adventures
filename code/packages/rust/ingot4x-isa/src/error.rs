//! Typed refusals. The model never panics on caller input: a bad width, a value of the wrong
//! shape and a misused domain are all errors.

use hw_proof::DomainFault;
use std::fmt;

/// Why a step (or a conversion) was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IsaError {
    /// The PC width is outside `MIN_WIDTH..=MAX_WIDTH`.
    BadWidth {
        /// The width asked for.
        width: usize,
    },
    /// A part of the state, or an input, has the wrong width.
    Shape {
        /// Which part.
        what: &'static str,
        /// The width it must have.
        expected: usize,
        /// The width it has.
        got: usize,
    },
    /// The state has the wrong number of fields (see `State::from_fields`).
    FieldCount {
        /// How many there must be.
        expected: usize,
        /// How many were given.
        got: usize,
    },
    /// The state has the right number of fields in all, but the wrong split between registers
    /// and stack slots (17 registers and 2 slots also make 25 fields). The step reads exactly
    /// 16 registers and 3 slots, so any other split is refused before it can index past one.
    SlotCount {
        /// `"regs"` or `"stack"`.
        what: &'static str,
        /// How many there must be.
        expected: usize,
        /// How many were given.
        got: usize,
    },
    /// More than 64 cases were given to a single bit-sliced evaluation.
    TooManyLanes {
        /// How many were given.
        got: usize,
    },
    /// A scalar input does not fit its architectural width. It is refused, never masked.
    OutOfRange {
        /// Which value.
        what: &'static str,
        /// The value given.
        got: u64,
        /// The largest value it may hold.
        max: u64,
    },
    /// An AIG edge names a node the graph does not have (it came from another graph).
    ForeignEdge {
        /// The node the edge names.
        node: usize,
        /// How many nodes the graph has.
        nodes: usize,
    },
    /// The domain recorded a fault while the step was built (a width mismatch inside the
    /// specification, or the symbolic AND budget).
    Domain(DomainFault),
}

impl fmt::Display for IsaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IsaError::BadWidth { width } => {
                write!(f, "PC width {width} is outside 8..=12")
            }
            IsaError::Shape {
                what,
                expected,
                got,
            } => write!(f, "{what} is {got} bits wide, expected {expected}"),
            IsaError::FieldCount { expected, got } => {
                write!(f, "a state has {expected} fields, got {got}")
            }
            IsaError::SlotCount {
                what,
                expected,
                got,
            } => write!(f, "a state has {expected} {what} entries, got {got}"),
            IsaError::TooManyLanes { got } => {
                write!(f, "{got} cases do not fit in 64 lanes")
            }
            IsaError::OutOfRange { what, got, max } => {
                write!(f, "{what} is {got}, the largest value is {max}")
            }
            IsaError::ForeignEdge { node, nodes } => {
                write!(f, "edge names node {node} of a graph with {nodes} nodes")
            }
            IsaError::Domain(fault) => write!(f, "the domain faulted: {fault}"),
        }
    }
}

impl std::error::Error for IsaError {}
