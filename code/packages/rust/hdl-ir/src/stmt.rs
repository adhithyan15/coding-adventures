//! HIR statement nodes — the body of a Process.
//!
//! Statements are sequential within a Process. Their semantics depend on
//! whether the enclosing Process uses a sensitivity list (Verilog `always @`)
//! or explicit `wait` suspensions (VHDL `process ... wait ...`). The
//! simulation VM implements both execution models.
//!
//! JSON uses a `"kind"` discriminator matching the Python reference impl.
//!
//! ## Statement kinds
//!
//! | Kind | Meaning |
//! |---|---|
//! | `Blocking` | `=` in Verilog, `:=` for variables in VHDL — immediate update |
//! | `Nonblocking` | `<=` — deferred to next delta cycle |
//! | `If` / `Case` | Conditional branching |
//! | `For` / `While` / `Repeat` / `Forever` | Loops |
//! | `Wait` / `Delay` / `Event` | Simulation-time suspension |
//! | `Assert` / `Report` | Verification and logging |
//! | `Null` / `Return` / `Disable` / `ExprStmt` | Misc |

use crate::expr::Expr;
use crate::provenance::Provenance;

// ---------------------------------------------------------------------------
// CaseItem
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct CaseItem {
    pub choices: Vec<Expr>,
    pub body: Vec<Stmt>,
}

// ---------------------------------------------------------------------------
// Event (for EventStmt)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    pub edge: String, // "posedge" | "negedge" | "change"
    pub expr: Expr,
}

// ---------------------------------------------------------------------------
// Stmt enum
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    Blocking {
        target: Expr,
        rhs: Expr,
        delay: Option<Box<Expr>>,
        provenance: Option<Provenance>,
    },
    Nonblocking {
        target: Expr,
        rhs: Expr,
        delay: Option<Box<Expr>>,
        provenance: Option<Provenance>,
    },
    If {
        cond: Expr,
        then_branch: Vec<Stmt>,
        else_branch: Vec<Stmt>,
        provenance: Option<Provenance>,
    },
    Case {
        expr: Expr,
        case_kind: String,
        items: Vec<CaseItem>,
        default: Option<Vec<Stmt>>,
        provenance: Option<Provenance>,
    },
    For {
        init: Box<Stmt>,
        cond: Expr,
        step: Box<Stmt>,
        body: Vec<Stmt>,
        provenance: Option<Provenance>,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
        provenance: Option<Provenance>,
    },
    Repeat {
        count: Expr,
        body: Vec<Stmt>,
        provenance: Option<Provenance>,
    },
    Forever {
        body: Vec<Stmt>,
        provenance: Option<Provenance>,
    },
    Wait {
        on: Vec<Expr>,
        until: Option<Box<Expr>>,
        for_: Option<Box<Expr>>,
        provenance: Option<Provenance>,
    },
    Delay {
        amount: Expr,
        body: Vec<Stmt>,
        provenance: Option<Provenance>,
    },
    Event {
        events: Vec<Edge>,
        body: Vec<Stmt>,
        provenance: Option<Provenance>,
    },
    Assert {
        cond: Expr,
        message: Option<Box<Expr>>,
        severity: String,
        provenance: Option<Provenance>,
    },
    Report {
        message: Expr,
        severity: String,
        provenance: Option<Provenance>,
    },
    Disable {
        target: String,
        provenance: Option<Provenance>,
    },
    Return {
        value: Option<Box<Expr>>,
        provenance: Option<Provenance>,
    },
    Null {
        provenance: Option<Provenance>,
    },
    ExprStmt {
        expr: Expr,
        provenance: Option<Provenance>,
    },
}
