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

/// The three port built-ins of NIB00 N18.
///
/// | built-in                | signature       | effect                     |
/// |-------------------------|-----------------|----------------------------|
/// | `port_read(P)`          | `-> u4`         | read ROM port P            |
/// | `port_write(P, v)`      | `u4`, void      | write ROM port P           |
/// | `ram_port_write(P, v)`  | `u4`, void      | write RAM output port P    |
///
/// `P` is an integer literal, so it is range-checked at compile time (E29).
/// Like the conversions, they are recorded in the call node's `callee` field
/// with a reserved code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PortOp {
    Read,
    Write,
    RamWrite,
}

/// `callee` codes of the port built-ins: the three values below
/// [`BUILTIN_CALLEE_BASE`].
const PORT_CALLEE_BASE: u32 = BUILTIN_CALLEE_BASE - 3;

impl PortOp {
    pub(crate) fn from_name(name: &str) -> Option<PortOp> {
        match name {
            "port_read" => Some(PortOp::Read),
            "port_write" => Some(PortOp::Write),
            "ram_port_write" => Some(PortOp::RamWrite),
            _ => None,
        }
    }

    pub(crate) fn callee_code(self) -> u32 {
        PORT_CALLEE_BASE + self as u32
    }

    pub(crate) fn from_callee(code: u32) -> Option<PortOp> {
        match code.wrapping_sub(PORT_CALLEE_BASE) {
            0 => Some(PortOp::Read),
            1 => Some(PortOp::Write),
            2 => Some(PortOp::RamWrite),
            _ => None,
        }
    }

    /// Argument count, the selector included.
    pub(crate) fn arity(self) -> usize {
        match self {
            PortOp::Read => 1,
            PortOp::Write | PortOp::RamWrite => 2,
        }
    }

    /// The largest selector: 16 ROM chips, 4 RAM chips in bank 0.
    pub(crate) fn max_selector(self) -> u64 {
        match self {
            PortOp::Read | PortOp::Write => 15,
            PortOp::RamWrite => 3,
        }
    }

    /// `port_read` gives a `u4`; the writes are void.
    pub(crate) fn ret(self) -> Option<Ty> {
        match self {
            PortOp::Read => Some(Ty::U4),
            PortOp::Write | PortOp::RamWrite => None,
        }
    }
}

/// The four conversion built-ins of NIB00 N17 (decision 14a, accepted).
///
/// They are *total* functions between the integer types, which is why they are
/// the only conversions Nib has:
///
/// | built-in | signature  | value                         |
/// |----------|------------|-------------------------------|
/// | `lo`     | `u8 -> u4` | the low nibble, `x mod 16`    |
/// | `hi`     | `u8 -> u4` | the high nibble, `x div 16`   |
/// | `widen`  | `u4 -> u8` | the same integer              |
/// | `digit`  | `bcd -> u4`| the same integer (0 to 9)     |
///
/// They are ordinary *names* to the lexer and the parser (a call `lo(x)` parses
/// as any other call).  Only the checker knows them: it resolves a call to one
/// of these names after the user's functions (a user function can never have
/// the name, E11), and it records the choice in the call node's `callee` field
/// with a reserved code (see [`Builtin::callee_code`]) so the interpreter needs
/// no extra node kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Builtin {
    Lo,
    Hi,
    Widen,
    Digit,
}

/// `callee` codes of the built-ins: the four values just below [`NO_CALLEE`].
/// A real function index is bounded by the parser's declaration limit, which is
/// far below these.
const BUILTIN_CALLEE_BASE: u32 = u32::MAX - 4;

impl Builtin {
    /// The built-in called `name`, if there is one.  Case-sensitive.
    pub(crate) fn from_name(name: &str) -> Option<Builtin> {
        match name {
            "lo" => Some(Builtin::Lo),
            "hi" => Some(Builtin::Hi),
            "widen" => Some(Builtin::Widen),
            "digit" => Some(Builtin::Digit),
            _ => None,
        }
    }

    /// The reserved `callee` value that marks a call node as this built-in.
    pub(crate) fn callee_code(self) -> u32 {
        BUILTIN_CALLEE_BASE + self as u32
    }

    /// Inverse of [`Builtin::callee_code`]; `None` for a user function index.
    pub(crate) fn from_callee(code: u32) -> Option<Builtin> {
        match code.wrapping_sub(BUILTIN_CALLEE_BASE) {
            0 => Some(Builtin::Lo),
            1 => Some(Builtin::Hi),
            2 => Some(Builtin::Widen),
            3 => Some(Builtin::Digit),
            _ => None,
        }
    }

    /// The type of the one parameter.
    pub(crate) fn param(self) -> Ty {
        match self {
            Builtin::Lo | Builtin::Hi => Ty::U8,
            Builtin::Widen => Ty::U4,
            Builtin::Digit => Ty::Bcd,
        }
    }

    /// The result type.
    pub(crate) fn ret(self) -> Ty {
        match self {
            Builtin::Lo | Builtin::Hi | Builtin::Digit => Ty::U4,
            Builtin::Widen => Ty::U8,
        }
    }

    /// The value of the built-in on `x`, a number already in range for
    /// [`Builtin::param`].  The result is in range for [`Builtin::ret`]:
    /// `x & 15` and `x >> 4` of a byte are at most 15, and the identity
    /// conversions map 0..=15 and 0..=9 into 0..=255 and 0..=15.
    pub(crate) fn apply(self, x: u8) -> u8 {
        match self {
            Builtin::Lo => x & 0x0F,
            Builtin::Hi => x >> 4,
            Builtin::Widen | Builtin::Digit => x,
        }
    }
}

/// The precedence *level* of N6 for the three levels that may not be mixed
/// without parentheses (N17, 14b): 5 additive, 6 shift, 7 bitwise.  `None` for
/// every other operator.
pub(crate) fn mixable_level(op: BinOp) -> Option<u8> {
    match op {
        BinOp::Add | BinOp::Sub | BinOp::AddWrap | BinOp::AddSat => Some(5),
        BinOp::Shl | BinOp::Shr => Some(6),
        BinOp::And | BinOp::Or | BinOp::Xor => Some(7),
        _ => None,
    }
}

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
    /// do not change meaning (N6); the checker reads the flag for E23 (a
    /// parenthesised void call) and for E28, the mixed-precedence rule (N17, 14b),
    /// where a parenthesised operand is exempt.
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
