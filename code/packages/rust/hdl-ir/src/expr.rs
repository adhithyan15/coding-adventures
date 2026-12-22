//! HIR expression nodes.
//!
//! Expressions appear on the right-hand side of assignments, as conditions
//! in `if`/`case`, as loop bounds, and as parameter values. Every expression
//! carries an optional provenance so diagnostics can cite the source line.
//!
//! The expression tree is a recursive enum (`Box<Expr>` for sub-expressions).
//! JSON uses a `"kind"` discriminator, matching the Python reference impl.
//!
//! ## Expression kinds
//!
//! ```text
//! Atomic:     Lit, NetRef, VarRef, PortRef
//! Composite:  Slice, Concat, Replication
//! Operators:  UnaryOp (NOT, NEG, AND_RED, …), BinaryOp (+, -, AND, OR, …)
//! Control:    Ternary (cond ? then : else)
//! Calls:      FunCall, SystemCall ($display, $time, …), Attribute ('event)
//! ```

use crate::provenance::Provenance;
use crate::types::Ty;

// ---------------------------------------------------------------------------
// Valid operator sets (validated at construction)
// ---------------------------------------------------------------------------

pub const UNARY_OPS: &[&str] = &[
    "NOT", "NEG", "POS", "AND_RED", "OR_RED", "XOR_RED",
    "NAND_RED", "NOR_RED", "XNOR_RED", "LOGIC_NOT",
];

pub const BINARY_OPS: &[&str] = &[
    "+", "-", "*", "/", "%", "**",
    "AND", "OR", "XOR", "NAND", "NOR", "XNOR",
    "<<", ">>", "<<<", ">>>",
    "<", "<=", ">", ">=", "==", "!=", "===", "!==",
    "&&", "||", "&", "|", "^",
];

// ---------------------------------------------------------------------------
// Literal value (scalar or bit-vector)
// ---------------------------------------------------------------------------

/// A literal value: integer, boolean, float, string, or bit-vector.
#[derive(Debug, Clone, PartialEq)]
pub enum LitValue {
    Int(i64),
    Bool(bool),
    Float(f64),
    Str(String),
    Bits(Vec<u8>),
}

// ---------------------------------------------------------------------------
// Expr enum — the complete expression tree
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    // --- Atomic ---
    Lit {
        value: LitValue,
        ty: Ty,
        provenance: Option<Provenance>,
    },
    NetRef {
        name: String,
        provenance: Option<Provenance>,
    },
    VarRef {
        name: String,
        provenance: Option<Provenance>,
    },
    PortRef {
        name: String,
        provenance: Option<Provenance>,
    },

    // --- Composite ---
    Slice {
        base: Box<Expr>,
        msb: u32,
        lsb: u32,
        provenance: Option<Provenance>,
    },
    Concat {
        parts: Vec<Expr>,
        provenance: Option<Provenance>,
    },
    Replication {
        count: Box<Expr>,
        body: Box<Expr>,
        provenance: Option<Provenance>,
    },

    // --- Operators ---
    Unary {
        op: String,
        operand: Box<Expr>,
        provenance: Option<Provenance>,
    },
    Binary {
        op: String,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        provenance: Option<Provenance>,
    },
    Ternary {
        cond: Box<Expr>,
        then_expr: Box<Expr>,
        else_expr: Box<Expr>,
        provenance: Option<Provenance>,
    },

    // --- Calls ---
    FunCall {
        name: String,
        args: Vec<Expr>,
        provenance: Option<Provenance>,
    },
    SystemCall {
        name: String,  // must start with '$'
        args: Vec<Expr>,
        provenance: Option<Provenance>,
    },
    Attr {
        base: Box<Expr>,
        name: String,
        args: Vec<Expr>,
        provenance: Option<Provenance>,
    },
}

// ---------------------------------------------------------------------------
// Constructors
// ---------------------------------------------------------------------------

impl Expr {
    pub fn int_lit(value: i64, width: u32) -> Self {
        Expr::Lit {
            value: LitValue::Int(value),
            ty: crate::types::Ty::vec(width),
            provenance: None,
        }
    }

    pub fn net_ref(name: impl Into<String>) -> Self {
        Expr::NetRef { name: name.into(), provenance: None }
    }

    pub fn port_ref(name: impl Into<String>) -> Self {
        Expr::PortRef { name: name.into(), provenance: None }
    }

    pub fn binary(op: impl Into<String>, lhs: Expr, rhs: Expr) -> Self {
        let op = op.into();
        debug_assert!(BINARY_OPS.contains(&op.as_str()), "unknown binary op: {op}");
        Expr::Binary { op, lhs: Box::new(lhs), rhs: Box::new(rhs), provenance: None }
    }

    pub fn unary(op: impl Into<String>, operand: Expr) -> Self {
        let op = op.into();
        debug_assert!(UNARY_OPS.contains(&op.as_str()), "unknown unary op: {op}");
        Expr::Unary { op, operand: Box::new(operand), provenance: None }
    }
}
