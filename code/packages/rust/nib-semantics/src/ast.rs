//! The abstract syntax of Nib, in an arena.
//!
//! Every expression lives in one flat `Vec<Expr>` and refers to its children by
//! index (`ExprId`).  Two reasons, both about hostile input:
//!
//! 1. **No recursive drop.**  A left-associative chain of 100,000 `+` would be
//!    a 100,000-deep `Box` tree whose destructor recurses 100,000 frames.  A flat
//!    arena is freed by one loop.
//! 2. **Walkable without recursion.**  The checker and the interpreter follow
//!    the *left spine* of an operator chain with a loop (see `check.rs`,
//!    `interp.rs`), which is what N16 means by "a chain of 1024 operators must
//!    not need 1024 stack frames".
//!
//! The same structures serve as the *typed* program: the checker fills in each
//! expression's `ty`, resolves names to slots (`Var`) and calls to function
//! indices, and numbers every local variable.  The interpreter never looks at a
//! name string.

/// Index of an expression in the arena.
pub(crate) type ExprId = u32;

/// The four Nib types (N1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Ty {
    /// 0 to 15.
    U4,
    /// 0 to 255.
    U8,
    /// A decimal digit, 0 to 9.
    Bcd,
    /// `false` (0) or `true` (1).
    Bool,
}

impl Ty {
    /// The source spelling of the type.
    pub fn name(self) -> &'static str {
        match self {
            Ty::U4 => "u4",
            Ty::U8 => "u8",
            Ty::Bcd => "bcd",
            Ty::Bool => "bool",
        }
    }

    /// The largest value of the type: 15, 255, 9, 1.
    pub fn max(self) -> u8 {
        match self {
            Ty::U4 => 15,
            Ty::U8 => 255,
            Ty::Bcd => 9,
            Ty::Bool => 1,
        }
    }

    /// Storage cost in nibbles, as N12 counts statics: u8 is 2, the rest 1.
    pub(crate) fn nibbles(self) -> usize {
        if self == Ty::U8 {
            2
        } else {
            1
        }
    }
}

/// Binary operators.  `Add` is `+` and `AddWrap` is `+%`; they are separate
/// variants only so the AST remembers what was written.  Their values are
/// identical for `u4` and `u8` (N2), and `+%` is refused on `bcd` (N3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BinOp {
    Add,
    Sub,
    AddWrap,
    AddSat,
    And,
    Or,
    Xor,
    Shl,
    Shr,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    LogAnd,
    LogOr,
}

impl BinOp {
    /// True for the operators that may appear inside a literal-only
    /// subexpression (N1): `+ - +% +? & | ^ << >>`.  Comparisons and the
    /// logical operators may not.
    pub(crate) fn is_literal_operator(self) -> bool {
        !matches!(
            self,
            BinOp::Eq
                | BinOp::Ne
                | BinOp::Lt
                | BinOp::Gt
                | BinOp::Le
                | BinOp::Ge
                | BinOp::LogAnd
                | BinOp::LogOr
        )
    }
}

/// Where a name was resolved to.  `Unresolved` only exists before checking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Var {
    Unresolved,
    /// A slot in the current function's frame (parameters first).
    Local(u32),
    /// An index into the program's global table (consts and statics).
    Global(u32),
}

/// Marks a call whose callee has not been resolved yet.
pub(crate) const NO_CALLEE: u32 = u32::MAX;

#[derive(Clone, Debug)]
pub(crate) enum ExprKind {
    /// An integer literal token (decimal or hex), saturated at `u64::MAX`.
    Int(u64),
    /// `true` or `false`.
    Bool(bool),
    Name {
        name: String,
        var: Var,
    },
    Call {
        name: String,
        args: Vec<ExprId>,
        callee: u32,
    },
    /// `!e`
    Not(ExprId),
    /// `~e`
    BitNot(ExprId),
    Bin(BinOp, ExprId, ExprId),
}

#[derive(Clone, Debug)]
pub(crate) struct Expr {
    pub kind: ExprKind,
    /// True when this is a *literal-only subexpression* (N1): its leaves are all
    /// integer literal tokens and its operators are only `~` and the
    /// `is_literal_operator` binaries.  Computed bottom-up by the parser.
    pub lit: bool,
    /// True when the source wrapped this expression in parentheses.  Parentheses
    /// do not change meaning (N6) so nothing in v1 reads this; it is kept so the
    /// owner-pending mixed-precedence rule (N17, 14b) has what it needs.
    #[allow(dead_code)]
    pub parens: bool,
    /// Filled in by the checker.  `None` for a void call, and before checking.
    pub ty: Option<Ty>,
    /// Byte offset of the expression's first token, for messages.
    pub pos: u32,
}

#[derive(Clone, Debug)]
pub(crate) enum Stmt {
    Let {
        name: String,
        ty: Ty,
        init: ExprId,
        slot: u32,
        pos: u32,
    },
    Assign {
        name: String,
        value: ExprId,
        var: Var,
        pos: u32,
    },
    Return {
        value: ExprId,
    },
    For {
        name: String,
        ty: Ty,
        lo: ExprId,
        hi: ExprId,
        slot: u32,
        body: Vec<Stmt>,
        pos: u32,
    },
    If {
        cond: ExprId,
        then_block: Vec<Stmt>,
        else_block: Option<Vec<Stmt>>,
    },
    Expr {
        value: ExprId,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct Param {
    pub name: String,
    pub ty: Ty,
}

#[derive(Clone, Debug)]
pub(crate) struct Function {
    pub name: String,
    pub params: Vec<Param>,
    /// `None` for a void function.
    pub ret: Option<Ty>,
    pub body: Vec<Stmt>,
    /// Number of frame slots (parameters, `let`s and `for` variables).
    pub nslots: u32,
    pub pos: u32,
}

#[derive(Clone, Debug)]
pub(crate) struct Global {
    pub name: String,
    pub ty: Ty,
    pub is_const: bool,
    pub init: ExprId,
    pub pos: u32,
}

/// One top-level declaration, in source order.
#[derive(Clone, Debug)]
pub(crate) enum Item {
    Global(Global),
    Fn(Function),
}

/// The parser's output: an arena and the declarations in source order.
#[derive(Debug)]
pub(crate) struct Program {
    pub exprs: Vec<Expr>,
    pub items: Vec<Item>,
}
